//! Publication protocol. Claim the exact snapshot and consume its approval
//! before writing the archive. Recovery never reads a mutable working copy.
use super::*;

fn one(changed: rusqlite::Result<usize>) -> Result<()> {
    if changed.map_err(db_error)? == 1 {
        Ok(())
    } else {
        Err(STALE)
    }
}
fn head(db: &Connection, ctx: Context<'_>, slug: &str) -> Result<Option<i64>> {
    db.query_row(
        "SELECT version FROM skills WHERE owner_id=? AND space_id=? AND slug=? AND state='active'",
        [ctx.owner, ctx.space, slug],
        |r| r.get(0),
    )
    .optional()
    .map_err(db_error)
}
fn now(db: &Connection) -> Result<i64> {
    db.query_row(
        "SELECT CAST(unixepoch('subsec')*1000 AS INTEGER)",
        [],
        |r| r.get(0),
    )
    .map_err(db_error)
}

pub(super) fn draft(
    db: &Connection,
    ctx: Context<'_>,
    task: &str,
    name: Option<String>,
    checks: Vec<Check>,
) -> Result<Value> {
    let Context { owner, space, sid } = ctx;
    let trace = trace::extract(db, ctx, task)?;
    let name = name.unwrap_or_else(|| trace.title.to_owned());
    let slug = slug(ctx, &name)?;
    let previous = head(db, ctx, &slug)?;
    let at = now(db)?;
    let prior:Option<(i64,String,i64,String,String)>=db.query_row(
        "SELECT s.version,s.package_hash,a.expires_at_ms,j.session_id,s.state FROM skills s
         JOIN approvals a USING(owner_id,space_id,approval_id) JOIN tool_journal j USING(owner_id,space_id,execution_id)
         WHERE s.owner_id=? AND s.space_id=? AND s.slug=? AND s.state IN ('publishing','frozen')",
        [owner,space,&slug],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))
    ).optional().map_err(db_error)?;
    if let Some((version, hash, expires, session, state)) = prior {
        if state == "publishing" {
            return Err(CONFLICT);
        }
        let original = Context {
            sid: &session,
            ..ctx
        };
        let frozen = get(db, original, &slug, version, &hash, "frozen")?;
        if expires > at {
            if sid != session || task != frozen.task || checks != frozen.checks {
                return Err(CONFLICT);
            }
            frozen.verify(db, ctx)?;
            frozen.package(db, false, false)?;
            return Ok(frozen.preview(true));
        }
        cancel(db, original, &frozen, true)?;
    }
    let version:i64=db.query_row("SELECT coalesce(max(version),0)+1 FROM skills WHERE owner_id=? AND space_id=? AND slug=?",
        [owner,space,&slug],|r|r.get(0)).map_err(db_error)?;
    let mut search_tokens = format!("{} {} {}", name, trace.title, trace.steps.join(" "));
    for check in &checks {
        search_tokens.push(' ');
        search_tokens.push_str(check.instruction());
    }
    let skill = Snapshot::new(db, ctx, task, trace, name, version, previous, checks)?;
    let execution = skill.operation();
    let request = json!(&skill);
    let hash = digest(&request);
    let local = scope(
        owner,
        space,
        json!([{"space_id":space,"resource_ref":task,"revision":1,"policy_revision":1}]),
    );
    let acceptance =
        json!({"revision":1,"scope":local,"criteria":[{"criterion_id":"publish","kind":"human"}]});
    // A distinct journal root avoids modifying the reviewed task's execution
    // history, budget and outstanding-action projection.
    one(db.execute(
        "INSERT INTO tasks(owner_id,space_id,task_id,session_id,root_space_id,root_task_id,goal,grant_json,
          state,acceptance_json,privacy_mode,scope_json)
         VALUES(?1,?2,?3,?4,?2,?3,'发布本机技能',json_object('writer_protocol',4,'action','skill.publish'),
          'waiting_approval',?5,'local_only',?6)",
        params![owner,space,execution,sid,acceptance.to_string(),local.to_string()]))?;
    one(db.execute(
        "INSERT INTO tool_journal(execution_id,owner_id,space_id,task_id,session_id,turn_id,step,tool_call_id,
            tool_name,tool_version,request_json,request_hash,policy_revision,idempotency_key,state,privacy_mode,scope_json)
         VALUES(?1,?2,?3,?1,?4,?1,1,?1,'skill.publish','1',?5,?6,1,?1,'pending_approval','local_only',?7)",
        params![execution,owner,space,sid,request.to_string(),hash,local.to_string()]))?;
    one(db.execute(
        "INSERT INTO approvals(owner_id,space_id,approval_id,execution_id,actor_id,request_hash,
            policy_revision,challenge_hash,created_at_ms,expires_at_ms)
         VALUES(?1,?2,?3,?3,?1,?4,1,?5,?6,?6+120000)",
        params![
            owner,
            space,
            execution,
            hash,
            digest(&(&execution, at, &hash)),
            at
        ],
    ))?;
    one(db.execute(
        "INSERT INTO skills(owner_id,space_id,slug,version,package_hash,previous_active_version,
            approval_id,search_tokens,privacy_mode,scope_json)
         VALUES(?,?,?,?,?,?,?,?,'local_only',?)",
        params![
            owner,
            space,
            slug,
            version,
            skill.package_hash,
            previous,
            execution,
            search_tokens,
            local.to_string()
        ],
    ))?;
    skill.package(db, false, true)?;
    one(db.execute(
        "UPDATE skills SET state='frozen' WHERE approval_id=? AND state='draft'",
        [&execution],
    ))?;
    event(
        db,
        owner,
        space,
        Some(&execution),
        "skill.frozen",
        json!({"version":version,"digest":skill.package_hash}),
    )?;
    Ok(skill.preview(true))
}

pub(super) fn cancel(
    db: &Connection,
    ctx: Context<'_>,
    skill: &Snapshot,
    expired: bool,
) -> Result<()> {
    let execution = skill.operation();
    let state = if expired { "expired" } else { "denied" };
    let at = now(db)?;
    one(db.execute(
        "UPDATE approvals SET state=?1,decided_at_ms=?2 WHERE execution_id=?3 AND state='pending'
        AND (?1='expired' OR ?2>=created_at_ms AND ?2<expires_at_ms)",
        params![state, at, execution],
    ))?;
    one(db.execute(
        "UPDATE tool_journal SET state=? WHERE execution_id=? AND state='pending_approval'",
        [state, &execution],
    ))?;
    one(db.execute(
        "UPDATE skills SET state='invalidated' WHERE approval_id=? AND state='frozen'",
        [&execution],
    ))?;
    one(db.execute(
        "UPDATE tasks SET state='cancelled',outcome='cancelled',revision=revision+1
        WHERE owner_id=? AND space_id=? AND task_id=? AND state='waiting_approval'",
        [ctx.owner, ctx.space, &execution],
    ))?;
    event(
        db,
        ctx.owner,
        ctx.space,
        Some(&execution),
        "skill.cancelled",
        json!({"reason":state}),
    )
}

pub(super) fn claim(db: &Connection, ctx: Context<'_>, skill: &Snapshot) -> Result<()> {
    skill.verify(db, ctx)?;
    skill.package(db, false, false)?;
    if head(db, ctx, &skill.slug)? != skill.previous_active_version {
        return Err(STALE);
    }
    let key = skill.operation();
    let at = now(db)?;
    one(db.execute(
        "UPDATE approvals SET state='approved',decided_at_ms=?1 WHERE execution_id=?2
        AND state='pending' AND ?1>=created_at_ms AND ?1<expires_at_ms",
        params![at, key],
    ))?;
    one(db.execute(
        "UPDATE skills SET state='approved' WHERE approval_id=? AND state='frozen'",
        [&key],
    ))?;
    one(db.execute("UPDATE approvals SET state='consumed',consumed_at_ms=? WHERE execution_id=? AND state='approved'",params![at,key]))?;
    one(db.execute("UPDATE tool_journal SET state='dispatched' WHERE execution_id=? AND state='pending_approval'",[&key]))?;
    one(db.execute(
        "UPDATE skills SET state='publishing',publish_id=?1,archive_ref=?2
        WHERE approval_id=?1 AND state='approved'",
        params![key, skill.archive()],
    ))?;
    one(db.execute(
        "UPDATE tasks SET state='running',revision=revision+1
        WHERE owner_id=? AND space_id=? AND task_id=? AND state='waiting_approval'",
        [ctx.owner, ctx.space, &key],
    ))?;
    event(
        db,
        ctx.owner,
        ctx.space,
        Some(&key),
        "skill.claimed",
        json!({"digest":skill.package_hash}),
    )
}

pub(super) fn complete(
    db: &mut Connection,
    ctx: Context<'_>,
    slug: &str,
    version: i64,
    hash: &str,
) -> Result<Value> {
    let Context { owner, space, .. } = ctx;
    // A second connection may concurrently recover the same intent. Serialize
    // only the bounded local file installation and pointer CAS, never the UI.
    let _resources = gateway::prefetch(db, owner, space)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let skill = match get(&tx, ctx, slug, version, hash, "publishing") {
        Err(STALE) => return Ok(active(&tx, ctx, slug, version, hash)?.preview(true)),
        other => other?,
    };
    let key = skill.operation();
    let install = || -> Result<()> {
        if head(&tx, ctx, slug)? != skill.previous_active_version {
            return Err(STALE);
        }
        skill.verify(&tx, ctx)?;
        skill.package(&tx, true, true)
    };
    if let Err(e) = install() {
        // The desktop may be in maintenance, or its proof may have expired
        // during the second read. Leave the consumed intent pending. Missing
        // or changed entries in a verified snapshot still invalidate below.
        if e == gateway::NO_SNAPSHOT {
            return Err(e);
        }
        // Corrupt or stale bytes can never be activated by reopening. Keep
        // the former active version and the consumed receipt for inspection.
        one(tx.execute(
            "UPDATE skills SET state='invalidated' WHERE publish_id=? AND state='publishing'",
            [&key],
        ))?;
        one(tx.execute(
            "UPDATE tool_journal SET state='failed' WHERE execution_id=? AND state='dispatched'",
            [&key],
        ))?;
        one(tx.execute("UPDATE tasks SET state='failed',revision=revision+1 WHERE owner_id=? AND space_id=? AND task_id=? AND state='running'",[owner,space,&key]))?;
        event(
            &tx,
            owner,
            space,
            Some(&key),
            "skill.failed",
            json!({"digest":hash}),
        )?;
        tx.commit().map_err(db_error)?;
        return Err(e);
    }
    if let Some(old) = skill.previous_active_version {
        one(tx.execute("UPDATE skills SET state='archived' WHERE owner_id=? AND space_id=? AND slug=? AND version=? AND state='active'",
            params![owner,space,slug,old]))?;
        tx.execute(
            "DELETE FROM learned_selection WHERE owner_id=? AND space_id=? AND slug=?",
            [owner, space, slug],
        )
        .map_err(db_error)?;
    }
    one(tx.execute(
        "UPDATE skills SET state='active' WHERE publish_id=? AND state='publishing'",
        [&key],
    ))?;
    one(tx.execute("UPDATE tool_journal SET state='completed',result_ref=?,result_hash=? WHERE execution_id=? AND state='dispatched'",
        params![skill.archive(),hash,key]))?;
    one(tx.execute("UPDATE tasks SET state='completed',revision=revision+1,result_ref=? WHERE owner_id=? AND space_id=? AND task_id=? AND state='running'",
        params![skill.archive(),owner,space,key]))?;
    event(
        &tx,
        owner,
        space,
        Some(&key),
        "skill.published",
        json!({"digest":hash,"version":version}),
    )?;
    tx.commit().map_err(db_error)?;
    Ok(skill.preview(true))
}

pub(super) fn recover(db: &mut Connection, owner: &str) -> Result<()> {
    let pending = {
        let mut stmt=db.prepare("SELECT s.space_id,j.session_id,s.slug,s.version,s.package_hash FROM skills s
          JOIN tool_journal j ON j.execution_id=s.publish_id WHERE s.owner_id=? AND s.state='publishing' AND j.tool_name='skill.publish'")
          .map_err(db_error)?;
        let rows = stmt
            .query_map([owner], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })
            .map_err(db_error)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_error)?
    };
    for (space, sid, slug, v, hash) in pending {
        let ctx = Context {
            owner,
            space: &space,
            sid: &sid,
        };
        if let Err(e) = complete(db, ctx, &slug, v, &hash) {
            if e == gateway::NO_SNAPSHOT {
                continue;
            }
            if db.query_row("SELECT EXISTS(SELECT 1 FROM skills WHERE owner_id=? AND space_id=? AND slug=? AND version=? AND state='publishing')",
                params![owner,space,slug,v],|r|r.get::<_,bool>(0)).map_err(db_error)?{return Err(e)}
        }
    }
    Ok(())
}
