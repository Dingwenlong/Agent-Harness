//! Acceptance rechecks the original work, including the frozen review
//! methods. It does not spend a new lease or depend on who is on duty now.
use super::*;

pub(in crate::local_tasks::store) fn check(
    db: &Connection,
    owner: &str,
    d: &Draft,
    run: &str,
    entry: &Value,
) -> Result<()> {
    if d.action != "checklist" || entry["attempt"] != 1 || entry["managed"] != 1 {
        return Err(DENIED);
    }
    // Verify the immutable handoff and the approved configuration at that
    // version. A later binding or a replacement method is not evidence.
    let (assignment,raw,seal,bot):(String,String,String,String)=db.query_row(
        "SELECT a.assignment_id,tr.config_json,v.config_digest,a.bot_id
          FROM assignment a
          JOIN assignment_origin z USING(owner_id,space_id,task_id,session_id,assignment_id)
          JOIN tasks t USING(owner_id,space_id,task_id,session_id)
          JOIN task_operations m USING(owner_id,space_id,task_id)
          JOIN bot_operation o USING(owner_id,space_id,bot_id,op_ref)
          JOIN assignment_claim c ON c.owner_id=a.owner_id AND c.space_id=a.space_id
             AND c.assignment_id=a.assignment_id AND c.generation=1
             AND c.decision_digest=o.decision_digest AND c.profile_epoch=a.profile_epoch
             AND c.binding_epoch=a.binding_epoch AND c.gate_revision=1
          JOIN bot_binding_revision v USING(owner_id,space_id,bot_id,binding_rev,version)
          JOIN bot_trial tr USING(owner_id,space_id,bot_id,trial_id)
         WHERE a.owner_id=?1 AND a.space_id=?2 AND a.task_id=?3 AND a.session_id=?4 AND a.run_id=?5
           AND a.kind='local' AND a.max_attempts=1 AND t.privacy_mode='local_only'
           AND m.kind='b2.assignment.v1' AND m.operation_key=t.task_id AND m.fingerprint=a.request_digest
           AND o.action='assignment.request' AND o.target_id=a.intent_id AND o.request_digest=a.request_digest
           AND a.input_digest=ctsk9_sha256(t.goal) AND a.acceptance_digest=ctsk9_sha256(t.acceptance_json)
           AND tr.config_digest=v.config_digest AND tr.channel='local'
           AND a.route=json_extract(tr.config_json,'$.route')
           AND a.dependencies=json_extract(tr.config_json,'$.dependencies')
           AND a.dependency_digest=ctsk9_sha256(a.dependencies)
           AND a.dependencies=(SELECT json_group_array(json(x.spec) ORDER BY x.ordinal)
                FROM assignment_dependency x WHERE x.owner_id=a.owner_id AND x.space_id=a.space_id
                 AND x.assignment_id=a.assignment_id)",
        params![owner,d.space,d.id,d.session,run],
        |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
    ).optional().map_err(db_error)?.ok_or(DENIED)?;
    // A sealed CTSK 10 trial has no "methods" field. On 11 recheck
    // current grants before reading even the original integer methods.
    if version(db)? == 11
        && !db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM assignment_method_current
                  WHERE owner_id=? AND space_id=? AND task_id=? AND run_id=?)",
                [owner, &d.space, &d.id, run],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
    {
        return Err(STALE);
    }
    let config = record::parse(&raw)?;
    if digest(&config) != seal {
        return Err(STALE);
    }
    let deps = order::list(&config)?;
    // The signed SQL view checks scope and explicit denials, but cannot
    // validate a shared method's original two promotion witnesses. Use the
    // assignment's own recipient, not today's binding. Only sealed B2 trials
    // have no ordered methods. Promotion reads exclusively non-member roots.
    if config.get("methods").is_some() {
        order::check_scope(db, owner, &d.space, &bot, deps)?;
    }
    if config["method_evidence"] != digest(&methods(db, owner, &d.space, deps)?) {
        return Err(STALE);
    }
    // A reservation or a queued unit is not a completed call. Compare the
    // actual per-key receipt and step with the independently verified output.
    let mut hash = entry["hash"].as_str().ok_or(DENIED)?.to_owned();
    if let Some(receipt) = method_receipts::completion(db, run, &hash)? {
        hash = receipt.hash();
        let raw: String = db
            .query_row(
                "SELECT result_json FROM tool_journal WHERE execution_id=?",
                [run],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        method_receipts::verify(
            db,
            run,
            &receipt.reference,
            entry["hash"].as_str().ok_or(DENIED)?,
            &hash,
            &raw,
        )?;
    }
    let ok:bool=db.query_row(
        "SELECT EXISTS(SELECT 1 FROM assignment_attempt x
           JOIN assignment_claim c USING(owner_id,space_id,assignment_id,generation)
           JOIN tool_journal j ON j.owner_id=x.owner_id AND j.space_id=x.space_id
             AND j.execution_id=x.execution_key AND j.request_hash=x.request_hash
           JOIN task_units u ON u.execution_id=j.execution_id
          WHERE x.owner_id=?1 AND x.space_id=?2 AND x.assignment_id=?3
            AND x.call_kind='tool' AND x.round=0 AND x.execution_key=?4 AND x.generation=1
            AND j.task_id=?5 AND j.session_id=?6 AND j.tool_name='checklist' AND j.tool_version='project_local_v3'
            AND j.state='completed' AND j.result_hash=?7
            AND u.ordinal=1 AND u.unit='checklist' AND u.mode='work' AND u.state='completed'
            AND u.dependency IS NULL AND u.used=0 AND u.max_calls=0
            AND u.input_hash=?8 AND u.output_hash=?7 AND u.evidence=?9)
         AND (SELECT count(*) FROM task_units WHERE execution_id=?4)=1
         AND (SELECT count(*) FROM assignment_attempt WHERE owner_id=?1 AND space_id=?2 AND assignment_id=?3)=1",
        params![owner,d.space,assignment,run,d.id,d.session,hash,digest(d),entry["evidence"].as_str()],
        |r|r.get(0),
    ).map_err(db_error)?;
    if !ok {
        return Err(DENIED);
    }
    Ok(())
}
