use super::*;

pub(super) struct Frozen<'a> {
    c: &'a Context,
    id: String,
    pub digest: String,
    pub expires: i64,
    pub cap: u64,
    pub state: String,
    pub actions: Vec<String>,
    pub(super) cursor: u64,
}

pub(super) fn one(rows: usize) -> Result<()> {
    if rows == 1 {
        Ok(())
    } else {
        Err(Error::Stale)
    }
}

/// All rounds of this root share the same cap, including unresolved claims.
pub(super) fn available(conn: &Connection, c: &Context, cap: u64) -> Result<u64> {
    let spent:u64=conn.query_row(
        "SELECT coalesce(sum(used_ms+reserved_ms),0) FROM project_status WHERE owner_id=? AND space_id=? AND task_id=?",
        params![c.key.owner_id,c.key.space_id,c.key.task_id],|r|r.get(0)).map_err(db)?;
    Ok(cap.saturating_sub(spent))
}

pub(super) fn source(conn: &Connection, c: &Context, revision: u64) -> Result<u64> {
    let k = &c.key;
    conn.query_row(
        "SELECT json_extract(t.grant_json,'$.project_budget_ms') FROM tasks t
         JOIN sessions s USING(owner_id,space_id,session_id) JOIN spaces w USING(owner_id,space_id)
         WHERE t.owner_id=?1 AND t.space_id=?2 AND t.task_id=?3 AND t.session_id=?4 AND t.revision=?5
           AND t.acceptance_revision=?6 AND t.state IN ('queued','running','waiting_approval','blocked')
           AND t.outcome='pending' AND t.root_task_id=t.task_id AND t.root_space_id=t.space_id
           AND t.review_json IS NULL AND s.state='open' AND s.policy_revision=?7 AND w.policy_revision=?7
           AND t.privacy_mode='local_only' AND s.privacy_mode='local_only' AND w.privacy_mode='local_only'
           AND w.deleted_at_ms IS NULL AND json_extract(t.grant_json,'$.project_actor')=?8
           AND json_extract(t.grant_json,'$.project_epoch')=?9
           AND json_extract(t.grant_json,'$.project_budget_ms') BETWEEN 1 AND 1200000
           AND json_extract(t.grant_json,'$.project_sealed') IS NULL",
        params![k.owner_id,k.space_id,k.task_id,c.session_id,revision,c.acceptance_revision,
            c.policy_revision,c.actor_id,c.execution_epoch],|r|r.get(0)).optional().map_err(db)?.ok_or(Error::Stale)
}

pub(super) fn authorized<'a>(conn: &Connection, c: &'a Context, id: &str) -> Result<Frozen<'a>> {
    c.validate()?;
    let k = &c.key;
    let (digest,expires,cap,state,actions,cursor):(String,i64,u64,String,String,u64)=conn.query_row(
        "SELECT plan_digest,expires_at_ms,budget_ms,state,actions_json,revision_cursor FROM project_plans
         WHERE owner_id=? AND space_id=? AND task_id=? AND session_id=? AND actor_id=? AND plan_id=?
           AND task_revision=? AND acceptance_revision=? AND execution_epoch=? AND policy_revision=? AND binding_digest=?",
        params![k.owner_id,k.space_id,k.task_id,c.session_id,c.actor_id,id,c.task_revision,
            c.acceptance_revision,c.execution_epoch,c.policy_revision,c.binding_digest],
        |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional().map_err(db)?.ok_or(Error::Denied)?;
    Ok(Frozen {
        c,
        id: id.into(),
        digest,
        expires,
        cap,
        state,
        actions: serde_json::from_str(&actions).map_err(db)?,
        cursor,
    })
}

pub(super) fn by_execution<'a>(
    conn: &Connection,
    c: &'a Context,
    execution: &str,
) -> Result<Frozen<'a>> {
    let id: String = conn
        .query_row(
            "SELECT plan_id FROM project_steps WHERE owner_id=? AND space_id=? AND execution_id=?",
            params![c.key.owner_id, c.key.space_id, execution],
            |r| r.get(0),
        )
        .optional()
        .map_err(db)?
        .ok_or(Error::Denied)?;
    authorized(conn, c, &id)
}

pub(super) fn claimed<'a>(
    conn: &Connection,
    c: &'a Context,
    claim: &Claim,
    state: &str,
) -> Result<Frozen<'a>> {
    let p = by_execution(conn, c, &claim.execution_id)?;
    let ok:bool=conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_status WHERE execution_id=? AND intent_digest=? AND state=?)",
        params![claim.execution_id,claim.intent_digest,state],|r|r.get(0)).map_err(db)?;
    if !ok || claim.seal != digest(&(&claim.execution_id, &claim.intent_digest, &c.binding_digest))
    {
        return Err(Error::Stale);
    }
    Ok(p)
}

pub(super) fn read(conn: &Connection, c: &Context, execution: &str) -> Result<Snapshot> {
    let p = by_execution(conn, c, execution)?;
    conn.query_row(
        "SELECT x.state,x.approval,x.receipt_digest,x.reserved_ms,x.used_ms,a.challenge_hash,x.request_hash,
         x.action_key,x.plan_id,x.intent_digest,e.digest,t.revision,x.slot
         FROM project_status x JOIN tasks t USING(owner_id,space_id,task_id)
         LEFT JOIN approvals a USING(owner_id,space_id,execution_id)
         LEFT JOIN project_events e ON e.execution_id=x.execution_id AND e.kind='receipt' AND e.ordinal=1
         WHERE x.execution_id=? AND x.plan_id=?",
        params![execution,p.id],
        |r|Ok(Snapshot{slot:r.get(12)?,state:r.get(0)?,approval:r.get(1)?,receipt_digest:r.get(2)?,reserved_ms:r.get(3)?,
            used_ms:r.get(4)?,challenge_hash:r.get(5)?,request_hash:r.get(6)?,action_key:r.get(7)?,
            plan_id:r.get(8)?,intent_digest:r.get(9)?,dispatch_digest:r.get(10)?,task_revision:r.get(11)?})).map_err(db)
}

// A drift detected in the trusted source is itself a durable transition.
// Commit the fence before reporting stale, never while handling a SQL error.
pub(super) fn active<'t>(tx: Transaction<'t>, p: &Frozen<'_>, now: i64) -> Result<Transaction<'t>> {
    if p.state != "active" || now < 0 {
        return Err(Error::Stale);
    }
    let reason = if now >= p.expires {
        "expired"
    } else {
        match source(&tx, p.c, p.cursor) {
            Ok(cap) if cap == p.cap => return Ok(tx),
            Ok(_) | Err(Error::Stale) => "invalidated",
            Err(e) => return Err(e),
        }
    };
    fence(&tx, p, reason, now)?;
    tx.commit().map_err(db)?;
    Err(Error::Stale)
}

pub(super) fn permit(tx: &Transaction<'_>, p: &Frozen<'_>) -> Result<()> {
    let yes:bool=tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_status WHERE owner_id=?1 AND space_id=?2 AND plan_id=?3
         AND slot=0 AND state='completed' AND approval='consumed' AND tool_name='project.authorize'
         AND result_hash=?4 AND receipt_digest=?4)",
        params![p.c.key.owner_id,p.c.key.space_id,p.id,p.digest],|r|r.get(0)).map_err(db)?;
    if !yes {
        return Err(Error::Denied);
    }
    Ok(())
}

pub(super) fn busy(tx: &Transaction<'_>, c: &Context) -> Result<bool> {
    tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_status WHERE owner_id=? AND state IN ('dispatched','needs_review'))",
        [&c.key.owner_id],|r|r.get(0)).map_err(db)
}

pub(super) fn register(
    tx: &Transaction<'_>,
    p: &Frozen<'_>,
    s: &Step,
    slot: usize,
    now: i64,
) -> Result<()> {
    let c = p.c;
    let k = &c.key;
    let request = s.request(&p.id, &p.digest);
    one(tx.execute(
        "INSERT INTO tool_journal(execution_id,owner_id,space_id,task_id,session_id,turn_id,step,tool_call_id,
         tool_name,tool_version,request_json,target_refs_json,request_hash,policy_revision,idempotency_key,privacy_mode,scope_json,created_at_ms)
         VALUES(?,?,?,?,?,?,?,?,?,'1',?,?,?,?,?,'local_only','{}',?) ON CONFLICT DO NOTHING",
        params![s.execution_id,k.owner_id,k.space_id,k.task_id,c.session_id,p.id,slot+1,s.action_key,s.stage,
        request.to_string(),request["target_refs"].to_string(),s.request_hash,c.policy_revision,s.action_key,now]).map_err(db)?)?;
    one(tx.execute(
        "INSERT INTO project_steps(owner_id,space_id,plan_id,execution_id,slot,action_key,ask,reserve_ms) VALUES(?,?,?,?,?,?,?,?)",
        params![k.owner_id,k.space_id,p.id,s.execution_id,slot,s.action_key,s.ask,s.reserve_ms]).map_err(db)?)?;
    if s.ask {
        one(tx.execute("UPDATE tool_journal SET state='pending_approval' WHERE execution_id=? AND state='planned'",
            [&s.execution_id]).map_err(db)?)?;
        let challenge = canonical_digest(
            &json!({"owner_id":k.owner_id,"space_id":k.space_id,"approval_id":s.execution_id,
            "actor_id":c.actor_id,"execution_id":s.execution_id,"request_hash":s.request_hash,"policy_revision":c.policy_revision,
            "expires_at_ms":p.expires}),
        )?;
        one(tx.execute(
            "INSERT INTO approvals(owner_id,space_id,approval_id,execution_id,actor_id,request_hash,policy_revision,
             challenge_hash,created_at_ms,expires_at_ms) VALUES(?,?,?,?,?,?,?,?,?,?)",
            params![k.owner_id,k.space_id,s.execution_id,s.execution_id,c.actor_id,s.request_hash,c.policy_revision,challenge,now,p.expires]).map_err(db)?)?;
    }
    publish(
        tx,
        p,
        Some(&s.execution_id),
        if s.ask { "pending_approval" } else { "planned" },
        "active",
        now,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn event(
    tx: &Transaction<'_>,
    c: &Context,
    claim: &Claim,
    ordinal: u8,
    kind: &str,
    value: &str,
    used: u64,
    now: i64,
) -> Result<()> {
    if !hash(value) || now < 0 {
        return Err(Error::Invalid);
    }
    one(tx.execute(
        "INSERT INTO project_events(owner_id,space_id,execution_id,generation,ordinal,kind,digest,used_ms,created_at_ms)
         VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT DO NOTHING",
        params![c.key.owner_id,c.key.space_id,claim.execution_id,c.execution_epoch,ordinal,kind,value,used,now]).map_err(db)?)
}

pub(super) fn settle(
    tx: &Transaction<'_>,
    p: &Frozen<'_>,
    claim: &Claim,
    state: &str,
    receipt: &str,
    used: u64,
    now: i64,
) -> Result<()> {
    let execution = &claim.execution_id;
    let allowed: bool = tx
        .query_row(
            "SELECT reserve_ms>=? FROM project_steps WHERE execution_id=?",
            params![used, execution],
            |r| r.get(0),
        )
        .map_err(db)?;
    if !allowed {
        return Err(Error::Budget);
    }
    event(tx, p.c, claim, 0, "receipt", receipt, used, now)?;
    one(tx.execute("UPDATE tool_journal SET state=?,result_hash=?,result_ref=? WHERE execution_id=? AND state='dispatched'",
        params![state,receipt,receipt,execution]).map_err(db)?)?;
    if state == "failed" {
        return fence(tx, p, "failed", now);
    }
    let done: usize = tx
        .query_row(
            "SELECT count(*) FROM project_status WHERE owner_id=? AND space_id=?
         AND plan_id=? AND slot>0 AND state IN ('completed','failed')",
            params![p.c.key.owner_id, p.c.key.space_id, p.id],
            |r| r.get(0),
        )
        .map_err(db)?;
    let status = if done != p.actions.len() {
        "active"
    } else {
        "completed"
    };
    publish(tx, p, Some(execution), state, status, now)
}

pub(super) fn fence(tx: &Transaction<'_>, p: &Frozen<'_>, reason: &str, now: i64) -> Result<()> {
    if p.state != "active" || now < 0 {
        return Err(Error::Stale);
    }
    let k = &p.c.key;
    let mut stmt=tx.prepare(
        "SELECT execution_id,state,approval FROM project_status WHERE owner_id=? AND space_id=? AND plan_id=?
         AND state IN ('planned','pending_approval','dispatched')").map_err(db)?;
    let pending = stmt
        .query_map(params![k.owner_id, k.space_id, p.id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(db)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db)?;
    for (id, state, approval) in pending {
        if matches!(approval.as_deref(), Some("pending" | "approved")) {
            let stale = if reason == "expired" {
                "expired"
            } else {
                "invalidated"
            };
            one(tx
                .execute(
                    "UPDATE approvals SET state=? WHERE execution_id=? AND state=?",
                    params![stale, id, approval],
                )
                .map_err(db)?)?;
        }
        let next = match (state.as_str(), reason) {
            ("dispatched", _) => "needs_review",
            (_, "cancelled") => "cancelled",
            ("pending_approval", "expired") => "expired",
            _ => "denied",
        };
        one(tx
            .execute(
                "UPDATE tool_journal SET state=? WHERE execution_id=? AND state=?",
                params![next, id, state],
            )
            .map_err(db)?)?;
    }
    publish(tx, p, None, reason, reason, now)
}

// A task revision, local audit and pending projection are one atomic change.
// Step completion does not constitute an accepted task.
pub(super) fn publish(
    tx: &Transaction<'_>,
    p: &Frozen<'_>,
    execution: Option<&str>,
    kind: &str,
    status: &str,
    now: i64,
) -> Result<()> {
    let k = &p.c.key;
    let waiting:bool=tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_status WHERE owner_id=? AND space_id=? AND plan_id=? AND approval='pending')",
        params![k.owner_id,k.space_id,p.id],|r|r.get(0)).map_err(db)?;
    let state = if status != "active" && busy(tx, p.c)? {
        "needs_review"
    } else if status == "cancelled" {
        "cancelled"
    } else if status != "active" {
        "blocked"
    } else if waiting {
        "waiting_approval"
    } else {
        "running"
    };
    one(tx
        .execute(
            "UPDATE project_plans SET state=?,revision_cursor=revision_cursor+1
         WHERE owner_id=? AND space_id=? AND plan_id=? AND revision_cursor=? AND state='active'",
            params![status, k.owner_id, k.space_id, p.id, p.cursor],
        )
        .map_err(db)?)?;
    let changed=tx.execute(
        "UPDATE tasks SET revision=revision+1,state=?1,outcome=CASE WHEN ?1='cancelled' THEN 'cancelled' ELSE 'pending' END
         WHERE owner_id=?2 AND space_id=?3 AND task_id=?4 AND session_id=?5 AND revision=?6
           AND acceptance_revision=?7 AND outcome='pending' AND state IN ('queued','waiting_approval','running','blocked')",
        params![state,k.owner_id,k.space_id,k.task_id,p.c.session_id,p.cursor,p.c.acceptance_revision]).map_err(db)?;
    // If an outside writer changed the task, fence the old plan without
    // overwriting that newer task or projecting an invented task revision.
    if changed == 0 && matches!(status, "invalidated" | "expired" | "cancelled") {
        let audit = digest(&("project.fence", k, &p.id, p.cursor));
        one(tx.execute("INSERT INTO audit_logs(owner_id,space_id,audit_id,task_id,event_type,payload_json,privacy_mode,scope_json,created_at_ms)
            VALUES(?,?,?,?,'project.fence',?,'local_only','{}',?)",
            params![k.owner_id,k.space_id,audit,k.task_id,json!({"state":status}).to_string(),now]).map_err(db)?)?;
        return Ok(());
    }
    one(changed)?;
    record(tx, p.c, execution, kind, p.cursor + 1, now)
}

pub(super) fn record(
    tx: &Transaction<'_>,
    c: &Context,
    execution: Option<&str>,
    kind: &str,
    revision: u64,
    now: i64,
) -> Result<()> {
    let k = &c.key;
    let id = digest(&("project", k, c.acceptance_revision, revision));
    let state: String = tx
        .query_row(
            "SELECT state FROM tasks WHERE owner_id=? AND space_id=? AND task_id=? AND revision=?",
            params![k.owner_id, k.space_id, k.task_id, revision],
            |r| r.get(0),
        )
        .map_err(db)?;
    let payload=json!({"state":state,"task_id":k.task_id,"acceptance_revision":c.acceptance_revision,"revision":revision,"event":kind}).to_string();
    let event = format!("project.{kind}");
    one(tx.execute(
        "INSERT INTO audit_logs(owner_id,space_id,audit_id,task_id,execution_id,event_type,payload_json,privacy_mode,scope_json,created_at_ms)
         VALUES(?,?,?,?,?,?,?,'local_only','{}',?)",
        params![k.owner_id,k.space_id,id,k.task_id,execution,event,payload,now]).map_err(db)?)?;
    one(tx.execute(
        "INSERT INTO event_outbox(owner_id,space_id,event_id,destination,audience,event_type,payload_json,privacy_mode,scope_json,created_at_ms)
         VALUES(?,?,?,'local','project',?,?,'local_only','{}',?)",
        params![k.owner_id,k.space_id,id,event,payload,now]).map_err(db)?)
}
