use super::*;

pub fn scope(db: &Connection, owner: &str, space: &str, task: &str) -> Result<Option<Value>> {
    if !v9(db)? {
        return Ok(None);
    }
    db.query_row(
        "SELECT session_id,request_digest,approval_digest FROM history_attempts
        WHERE owner_id=? AND space_id=? AND task_id=? AND future_scope<>'none'",
        [owner, space, task],
        |row| {
            Ok(
                json!({"owner_id":owner,"privacy_mode":"conversation_reuse_v1",
            "space_id":space,"session_id":row.get::<_,String>(0)?,"task_id":task,
            "request_digest":row.get::<_,String>(1)?,"approval_digest":row.get::<_,String>(2)?}),
            )
        },
    )
    .optional()
    .map_err(db_error)
}

// Recover only an opaque reference. Replaying a request never reassembles
// context or bypasses the current project, account or registration.
pub fn lookup(
    db: &Connection,
    t: &Target,
    op_key: &str,
    request_digest: &str,
) -> Result<Option<String>> {
    t.check(db)?;
    sessions::head(db, t.owner, t.space, t.session)?;
    if !valid_id(op_key) || !hash(request_digest) {
        return Err(INVALID);
    }
    let row = db
        .query_row(
            "SELECT a.task_id,a.session_id,a.recipient,a.network_digest,
        a.request_digest,b.grant_revision FROM history_operations o
        JOIN history_attempts a USING(owner_id,space_id,op_ref)
        JOIN personal_text b USING(owner_id,space_id,session_id,task_id)
        JOIN personal_inference i USING(owner_id,space_id,task_id,request_digest)
        WHERE o.owner_id=? AND o.space_id=? AND o.registration_id=? AND o.action='send'
            AND o.op_key=? AND o.request_digest=a.request_digest AND o.result_ref=a.task_id",
            [t.owner, t.space, t.registration, op_key],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            },
        )
        .optional()
        .map_err(db_error)?;
    let Some((task, session, recipient, permit, request, valid)) = row else {
        return Ok(None);
    };
    if session != t.session
        || recipient != t.recipient()
        || valid != 1
        || !cloud::allowed(db, t.owner, t.space, t.session, &permit)?
    {
        return Err(ABSENT);
    }
    if request != request_digest {
        return Err(CONFLICT);
    }
    Ok(Some(task))
}

// Caller holds the dispatch write transaction. No capability can widen,
// disappear or be substituted between preview and insertion of these rows.
pub fn claim(
    db: &Connection,
    plan: &Plan,
    frozen: &Frozen,
    op_key: &str,
    task: &str,
) -> Result<Option<Value>> {
    let t = &plan.target;
    if db.is_autocommit() || !valid_id(task) || !frozen.enabled {
        return Err(DENIED);
    }
    if lookup(db, t, op_key, &frozen.request_digest)?.is_some() {
        return Err(CONFLICT);
    }
    if !cloud::allowed(db, t.owner, t.space, t.session, plan.permit)?
        || memory::remote_binding(db, t.owner, t.space, t.session)? != plan.preference_digest
    {
        return Err(STALE);
    }
    let fresh = prepare(db, plan, &frozen.options)?;
    if !fresh.enabled
        || fresh.request_digest != frozen.request_digest
        || fresh.approval_digest != frozen.approval_digest
        || fresh.wire != frozen.wire
    {
        return Err(STALE);
    }
    let grants = policy::grants(db, t)?;
    let [project, target, source] = grants.epochs();
    policy::inherit(db, t, &grants, op_key, &fresh.request_digest)?;
    let reference = op_ref(t.owner, t.space, t.registration, "send", op_key);
    db.execute(
        "INSERT INTO history_operations(owner_id,space_id,registration_id,action,op_key,
        op_ref,request_digest,expected_revision,result_ref) VALUES(?,?,?,'send',?,?,?,?,?)",
        params![
            t.owner,
            t.space,
            t.registration,
            op_key,
            reference,
            fresh.request_digest,
            fresh.generation,
            task
        ],
    )
    .map_err(db_error)?;
    db.execute("INSERT INTO history_attempts VALUES(
        ?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,1,?21,?22,?23,?24,?25)",
        params![t.owner,t.space,task,reference,t.session,fresh.generation,fresh.pos,fresh.version,t.recipient(),
          t.account_ref,t.auth_epoch,plan.config,plan.model,plan.permit,plan.preference_digest,project,target,source,
          fresh.read,fresh.future,fresh.parts.len(),digest(&fresh.parts),sha256(&fresh.wire),
          fresh.request_digest,fresh.approval_digest]).map_err(db_error)?;
    let mut insert = db
        .prepare("INSERT INTO history_sources VALUES(?,?,?,?,?,?,?,?,?,?,?)")
        .map_err(db_error)?;
    for r in fresh.parts {
        insert
            .execute(params![
                t.owner,
                t.space,
                task,
                r[0].as_i64(),
                r[1].as_str(),
                r[2].as_str(),
                r[3].as_i64(),
                r[4].as_i64(),
                r[5].as_str(),
                r[6].as_i64(),
                r[7].as_str()
            ])
            .map_err(db_error)?;
    }
    scope(db, t.owner, t.space, task)
}

fn tracked(db: &Connection, owner: &str, space: &str, task: &str) -> Result<bool> {
    if !v9(db)? {
        return Ok(false);
    }
    db.query_row("SELECT EXISTS(SELECT 1 FROM history_attempts WHERE owner_id=? AND space_id=? AND task_id=?)",
        [owner,space,task],|r|r.get(0)).map_err(db_error)
}

pub fn live(db: &Connection, owner: &str, space: &str, task: &str) -> Result<bool> {
    // Only the history transport polls this guard. A changed project or
    // missing claim cannot authorize an in-flight history transmission.
    if !v9(db)? {
        return Ok(false);
    }
    let mut q=db.prepare_cached("SELECT a.session_id,a.account_ref,a.auth_epoch,o.registration_id,
        a.read_scope,a.future_scope,a.source_count,a.manifest_digest,a.network_digest,a.preference_digest
        FROM history_frozen a JOIN history_operations o USING(owner_id,space_id,op_ref)
        JOIN personal_inference i USING(owner_id,space_id,task_id)
        WHERE a.owner_id=? AND a.space_id=? AND a.task_id=?
          AND i.status='running' AND i.request_digest=a.request_digest
          AND o.action='send' AND o.request_digest=a.request_digest AND o.result_ref=a.task_id").map_err(db_error)?;
    let mut rows = q.query([owner, space, task]).map_err(db_error)?;
    let Some(row) = rows.next().map_err(db_error)? else {
        return Ok(false);
    };
    let s = |idx| {
        row.get_ref(idx)
            .map_err(db_error)?
            .as_str()
            .map_err(|_| DENIED)
    };
    let session = s(0)?;
    if !cloud::allowed(db, owner, space, session, s(8)?)?
        || memory::remote_binding(db, owner, space, session)? != s(9)?
    {
        return Ok(false);
    }
    let t = Target {
        owner,
        space,
        session,
        account_ref: s(1)?,
        auth_epoch: row.get(2).map_err(db_error)?,
        registration: s(3)?,
    };
    source::Reader::new(db, t, s(4)?, s(5)?).validate_manifest(
        task,
        row.get(6).map_err(db_error)?,
        s(7)?,
        0,
    )?;
    Ok(true)
}

/// The dispatch ledger wraps this call in its settlement savepoint, so a
/// refused publication can still be accounted for without keeping the text.
pub fn settle(
    db: &Connection,
    owner: &str,
    space: &str,
    session: &str,
    task: &str,
    answer: &str,
) -> Result<Option<i64>> {
    if !tracked(db, owner, space, task)? {
        return Ok(None);
    }
    if db.is_autocommit()
        || answer.trim().is_empty()
        || answer.contains('\0')
        || !live(db, owner, space, task)?
    {
        return Err(STALE);
    }
    let (pos, future, generation, goal, message) = db
        .query_row(
            "SELECT a.tail_position+1,a.future_scope,a.draft_revision,t.goal,b.message_id
         FROM history_attempts a JOIN personal_text b USING(owner_id,space_id,session_id,task_id)
         JOIN tasks t USING(owner_id,space_id,session_id,task_id)
         JOIN personal_inference i USING(owner_id,space_id,task_id)
         WHERE a.owner_id=? AND a.space_id=? AND a.session_id=? AND a.task_id=?
           AND t.state='running' AND i.status='running'",
            [owner, space, session, task],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .map_err(db_error)?;
    if future != "none" {
        db.execute(
            "INSERT INTO history_turns VALUES(?,?,?,?,?,1,?,?,?,?,'completed')",
            params![
                owner,
                space,
                task,
                session,
                pos,
                message,
                sha256(goal.as_bytes()),
                sha256(answer.as_bytes()),
                digest(&(task, answer))
            ],
        )
        .map_err(db_error)?;
    }
    db.execute(
        "INSERT INTO session_turns VALUES(?,?,?,?,1,?,?,'[]',NULL)",
        params![owner, space, session, pos, goal, answer],
    )
    .map_err(db_error)?;
    if db.execute("UPDATE session_heads SET generation=generation+1,last_write=NULL,
            draft=json_set(draft,'$.goal',''),title=CASE WHEN ?5=1 THEN ?6 ELSE title END,summary=?7,
            touched=(SELECT max(touched)+1 FROM session_heads)
        WHERE owner_id=?1 AND space_id=?2 AND session_id=?3 AND generation=?4 AND archived=0",
        params![owner,space,session,generation,pos,sessions::brief(&goal,32),sessions::brief(&goal,100)])
        .map_err(db_error)?!=1{return Err(STALE)}
    Ok(Some(pos))
}
