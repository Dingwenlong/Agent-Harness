//! Durable, revision-checked local dispatch. Reading status never restarts a worker.
use super::*;
use crate::local_tasks::Output;
use record::parse;
const LIMIT: i64 = 4;

// Reuse the immutable CTSK 3 view's visibility predicate in point reads.
// The persisted view materializes unresolved effects for every project.
pub(super) fn status_query() -> (&'static str, &'static str) {
    let view = LIFECYCLE
        .split_once("CREATE VIEW project_status AS")
        .unwrap()
        .1;
    let query = view.split_once(';').unwrap().0;
    (query, query.split_once("WHERE ").unwrap().1)
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub(super) space: String,
    pub(super) id: String,
    pub(super) revision: i64,
    pub(super) op_key: String,
    pub(super) action: String,
    pub(super) goal: Option<String>,
    pub(super) hold: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) gate_guard: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) candidate: Option<crate::local_tasks::Source>,
}
fn one(n: rusqlite::Result<usize>) -> Result<()> {
    if n.map_err(db_error)? == 1 {
        Ok(())
    } else {
        Err(STALE)
    }
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().ok_or(DENIED)
}
fn number(v: &Value, k: &str) -> Result<i64> {
    v[k].as_i64().ok_or(DENIED)
}
fn now(db: &Connection) -> Result<i64> {
    db.query_row(
        "SELECT CAST(unixepoch('subsec')*1000 AS INTEGER)",
        [],
        |r| r.get(0),
    )
    .map_err(db_error)
}
pub(super) fn source(
    owner: &str,
    space: &str,
    id: &str,
    plan: Option<&str>,
    attempt: i64,
) -> (String, Value) {
    if attempt == 1 {
        return record::source_for(owner, space, id, plan);
    }
    let input = digest(&(owner, space, id, "input", attempt));
    (
        input.clone(),
        scope(
            owner,
            space,
            json!([{"resource_ref":input,"space_id":space,"revision":attempt,"policy_revision":1}]),
        ),
    )
}
pub(super) fn status(db: &Connection, owner: &str, space: &str, id: &str) -> Result<Value> {
    home(db, owner)?;
    let raw: String = db
        .query_row(
            "SELECT summary FROM project_status WHERE owner_id=? AND space_id=? AND task_id=?",
            [owner, space, id],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_error)?
        .ok_or(DENIED)?;
    parse(&raw)
}
pub(super) fn local_key(
    a: &crate::local_tasks::authority::ExecutionAuthority,
    owner: &str,
    d: &Draft,
    attempt: i64,
    execution: &str,
) -> crate::local_tasks::authority::RunKey {
    a.key(
        owner,
        &d.space,
        &d.id,
        &d.id,
        &dispatch::task_run_key(attempt, execution),
    )
    .session(&d.session)
}

pub(super) fn acquire_local(
    a: Option<&crate::local_tasks::authority::ExecutionAuthority>,
    tx: rusqlite::Transaction<'_>,
    owner: &str,
    d: &Draft,
) -> Result<Option<crate::local_tasks::authority::Lease>> {
    let Some(a) = a else {
        tx.commit().map_err(db_error)?;
        return Ok(None);
    };
    let (attempt,execution,revision):(i64,String,u64)=tx.query_row(
        "SELECT r.attempt,r.execution_id,g.gate_revision FROM task_runs r JOIN dispatch_gates g
         ON g.run_id=r.execution_id WHERE r.owner_id=? AND r.space_id=? AND r.task_id=? AND g.held=0",
        [owner,&d.space,&d.id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(db_error)?;
    let k = local_key(a, owner, d, attempt, &execution);
    a.acquire(&k, d.policy.unwrap_or(1) as u64, revision, None, || {
        tx.commit().map_err(db_error)
    })
    .map(Some)
}

pub(super) fn current(
    db: &Connection,
    owner: &str,
    space: &str,
    id: &str,
) -> Result<(Draft, String, String)> {
    let (body,execution,prompt,expected,attempt,local,session,grant,goal):(String,String,String,String,i64,String,String,String,String)=
        db.query_row("SELECT m.body_json,r.execution_id,r.criterion,r.request_hash,r.attempt,p.scope_json,p.session_id,p.grant_json,l.goal
            FROM project_status p JOIN task_runs r USING(owner_id,space_id,task_id,session_id)
            JOIN messages m ON m.owner_id=p.owner_id AND m.space_id=p.space_id AND m.session_id=p.session_id AND m.message_id=r.input_ref
            JOIN session_turns l ON l.owner_id=r.owner_id AND l.space_id=r.space_id AND l.session_id=r.session_id AND l.position=r.position AND l.version=r.version
            WHERE p.owner_id=? AND p.space_id=? AND p.task_id=? AND p.acceptance_revision=r.attempt
                AND m.scope_json=p.scope_json AND m.privacy_mode='local_only' AND m.role='human' AND m.deleted_at_ms IS NULL
                AND m.turn_id=p.task_id AND m.revision=1 AND m.message_id=json_extract(p.grant_json,'$.input')",
            [owner,space,id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?)))
            .optional().map_err(db_error)?.ok_or(DENIED)?;
    let d: Draft = serde_json::from_str(&body).map_err(|_| DENIED)?;
    let grant = parse(&grant)?;
    let (input, scope) = source(owner, space, id, None, attempt);
    if d.id != id
        || d.space != space
        || d.session != session
        || d.goal != goal
        || grant["input"] != input
        || grant["action"] != d.action
        || grant["task_mode"] != d.mode
        || scope.to_string() != local
        || record::preview_digest(owner, &d, &prompt, None) != expected
        // Existing checked-patch receipts predate the explicit verification label.
        || (criterion(&d)? != prompt && !(d.executor.as_deref()==Some("checked_patch") &&
            prompt=="以第一份为原版、第二份为候选版，生成统一差异补丁，标明增删行数。不运行测试，不写回原件。"))
    {
        return Err(DENIED);
    }
    record::authorize(db, owner, &d, None)?;
    Ok((d, execution, prompt))
}

fn history(db: &Connection, owner: &str, space: &str, id: &str) -> Result<Vec<Value>> {
    let mut stmt=db.prepare("SELECT json_object('attempt',r.attempt,'position',r.position,'version',r.version,
        'goal',l.goal,'criterion',r.criterion,'reason',r.reason,'state',j.state,'approval',a.state,
        'hash',coalesce(json_extract(j.result_json,'$.output_hash'),j.result_hash),'evidence',json_extract(m.body_json,'$.evidence'))
        FROM task_runs r JOIN tool_journal j USING(execution_id) JOIN approvals a USING(execution_id)
        JOIN session_turns l ON l.owner_id=r.owner_id AND l.space_id=r.space_id AND l.session_id=r.session_id AND l.position=r.position AND l.version=r.version
        LEFT JOIN messages m ON m.owner_id=r.owner_id AND m.space_id=r.space_id AND m.session_id=r.session_id AND m.message_id=coalesce(j.result_ref,json_extract(j.result_json,'$.output_ref'))
           AND m.privacy_mode='local_only' AND m.deleted_at_ms IS NULL AND m.scope_json=j.scope_json
        WHERE r.owner_id=? AND r.space_id=? AND r.task_id=? AND j.owner_id=r.owner_id AND j.space_id=r.space_id AND j.task_id=r.task_id
        ORDER BY r.attempt").map_err(db_error)?;
    let mut rows = stmt.query([owner, space, id]).map_err(db_error)?;
    let mut result = vec![];
    while let Some(r) = rows.next().map_err(db_error)? {
        result.push(parse(&r.get::<_, String>(0).map_err(db_error)?)?)
    }
    Ok(result)
}

pub(super) fn proof(d: &Draft, reference: &str, hash: &str, report: &str, version: i64) -> Value {
    let mut v = record::evidence(&d.id, &d.space, reference, hash, report);
    v["source"]["revision"] = json!(version);
    v["acceptance_revision"] = json!(version);
    v
}

pub(super) fn detail(db: &Connection, owner: &str, space: &str, id: &str) -> Result<Value> {
    let mut row = status(db, owner, space, id)?;
    outcomes::annotate(db, owner, space, id, &mut row)?;
    if row["managed"] != 1
        && row["state"] == "completed"
        && row["hash"] != ""
        && row["parent"].is_null()
    {
        return record::read(db, owner, space, id);
    }
    let (session,rule,budget):(String,String,String)=db.query_row("SELECT session_id,json_extract(acceptance_json,'$.criteria[0].rule.prompt'),coalesce(budget_json,'{}')
        FROM tasks WHERE owner_id=? AND space_id=? AND task_id=?",[owner,space,id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(db_error)?;
    row["session"] = json!(session);
    row["criterion"] = json!(rule);
    row["sources"] = json!([]);
    for key in ["output", "filename", "evidence"] {
        row[key] = json!("")
    }
    let mut stmt=db.prepare("SELECT summary FROM project_status WHERE owner_id=? AND space_id=? AND parent_task_id=? ORDER BY created_at_ms,task_id").map_err(db_error)?;
    let mut children = vec![];
    let mut rows = stmt.query([owner, space, id]).map_err(db_error)?;
    while let Some(r) = rows.next().map_err(db_error)? {
        let child = parse(&r.get::<_, String>(0).map_err(db_error)?)?;
        if outcomes::readable(db, owner, space, field(&child, "id")?).is_ok() {
            children.push(child);
        }
    }
    row["children"] = json!(children);
    let mut stmt=db.prepare("SELECT json_object('step',step,'name',tool_name,'state',state,'ordinal',call_ordinal)
        FROM tool_journal WHERE owner_id=? AND space_id=? AND task_id=? AND privacy_mode='local_only' ORDER BY step,call_ordinal LIMIT 128").map_err(db_error)?;
    let mut steps = vec![];
    let mut rows = stmt.query([owner, space, id]).map_err(db_error)?;
    while let Some(r) = rows.next().map_err(db_error)? {
        steps.push(parse(&r.get::<_, String>(0).map_err(db_error)?)?)
    }
    row["steps"] = json!(steps);
    if row["managed"] != 1 {
        return Ok(row);
    }
    let (d, execution, prompt) = current(db, owner, space, id)?;
    let attempt = number(&row, "attempt")?;
    let runs = history(db, owner, space, id)?;
    if row["goal"] != d.goal || prompt != rule || runs.len() != attempt as usize {
        return Err(DENIED);
    }
    row["runs"] = json!(runs);
    context::show(db, &mut row, &execution)?;
    context::knowledge::show(db, owner, &d, &execution, &mut row["routing"])?;
    if d.executor.as_deref() == Some("checked_patch")
        && row["state"] == "failed"
        && d.bindings.is_empty()
    {
        row["canCorrect"] = json!(projections::prefix(db, owner, &d) == Ok(0));
    }
    let budget = parse(&budget)?;
    row["limit"] = budget["limit"].clone();
    row["spent"] = budget["spent"].clone();
    row["modelLimit"] = budget["max_model_attempts"].clone();
    row["modelSpent"] = budget["model_spent"].clone();
    row["sources"] = Value::Array(
        d.sources
            .iter()
            .map(|s| json!({"name":s.name,"text":s.text,"hash":sha256(s.text.as_bytes())}))
            .collect(),
    );
    if row["state"] == "completed" {
        let (candidate,evidence,ref_id,expected,journal,raw):(String,String,String,String,String,Option<String>)=db.query_row(
            "SELECT m.body_json,t.evidence_json,m.message_id,json_extract(t.grant_json,'$.candidate_digest'),
                    j.result_hash,j.result_json
            FROM tasks t JOIN tool_journal j USING(owner_id,space_id,task_id,session_id)
            JOIN messages m USING(owner_id,space_id,session_id)
            WHERE t.owner_id=? AND t.space_id=? AND t.task_id=? AND j.execution_id=? AND j.state='completed'
            AND coalesce(j.result_ref,json_extract(j.result_json,'$.output_ref'))=t.result_ref
            AND m.message_id=t.result_ref AND m.role='assistant' AND m.turn_id=t.task_id
            AND m.scope_json=t.scope_json AND m.deleted_at_ms IS NULL AND m.privacy_mode='local_only'",
            params![owner,space,id,execution],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?)))
            .optional().map_err(db_error)?.ok_or(DENIED)?;
        let candidate = parse(&candidate)?;
        let hash = sha256(field(&candidate, "output")?.as_bytes());
        if let Some(raw) = raw {
            bots::method_receipts::verify(db, &execution, &ref_id, &hash, &journal, &raw)?;
        } else if journal != hash
            || bots::method_receipts::completion(db, &execution, &hash)?.is_some()
        {
            return Err(DENIED);
        }
        let fact = proof(&d, &ref_id, &hash, field(&candidate, "evidence")?, attempt);
        if digest(&candidate) != expected
            || row["hash"] != hash
            || !parse(&evidence)?.as_array().ok_or(DENIED)?.contains(&fact)
        {
            return Err(DENIED);
        }
        for key in ["output", "filename", "evidence"] {
            row[key] = candidate[key].clone()
        }
        row["artifacts"] = outcomes::for_task(db, owner, space, id, attempt)?;
    }
    Ok(row)
}

pub(super) fn op(
    db: &Connection,
    owner: &str,
    space: &str,
    id: &str,
    key: &str,
    kind: &str,
    fingerprint: &str,
) -> Result<()> {
    one(db.execute("INSERT INTO task_operations SELECT owner_id,space_id,task_id,?4,?5,?6,revision FROM tasks WHERE owner_id=?1 AND space_id=?2 AND task_id=?3",
        params![owner,space,id,key,kind,fingerprint]))?;
    event(
        db,
        owner,
        space,
        Some(id),
        &format!("task.{kind}.{}", digest(&key)),
        json!({"task_id":id,"operation":kind}),
    )
}

// Reserve an attempt and the exact confirmation in the same transaction as
// the trigger turn. No execution has happened when the queue commit returns.
pub(super) fn queue(
    executors: Executors,
    db: &Connection,
    owner: &str,
    d: &Draft,
    prompt: &str,
    hash: &str,
    attempt: i64,
    reason: &str,
) -> Result<()> {
    queue_bound(
        executors,
        db,
        owner,
        d,
        prompt,
        hash,
        attempt,
        reason,
        ("submit", hash),
    )
}

// The R1 receipt commits to the original protocol request. The approval,
// input, tool journal and route still bind the ordinary local preview.
pub(super) fn queue_r1(
    executors: Executors,
    db: &Connection,
    owner: &str,
    d: &Draft,
    prompt: &str,
    hash: &str,
    request_digest: &str,
) -> Result<()> {
    if !agent_proto::local_tasks::hex(request_digest, 64) {
        return Err(INVALID);
    }
    queue_bound(
        executors,
        db,
        owner,
        d,
        prompt,
        hash,
        1,
        "",
        ("r1.submit.v1", request_digest),
    )
}

pub(super) fn queue_bound(
    executors: Executors,
    db: &Connection,
    owner: &str,
    d: &Draft,
    prompt: &str,
    hash: &str,
    attempt: i64,
    reason: &str,
    submission: (&str, &str),
) -> Result<()> {
    transition::enabled(db, owner, &d.space)?;
    // The operation marker is inserted below. After that, freeze and
    // execution must recover this choice from the persisted origin.
    let route = if submission.0 == bots::assignment::MARKER {
        context::base_route(executors, db, owner, d)?
    } else {
        context::resolve(executors, db, owner, d)?
    };
    let model_limit = route["maxModelCalls"].as_i64().ok_or(INVALID)? * LIMIT;
    let (input, local) = source(owner, &d.space, &d.id, None, attempt);
    let (mut position, mut version) = sessions::latest(db, owner, &d.space, &d.session)?;
    if attempt == 1 {
        if db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM task_operations WHERE owner_id=? AND operation_key=?)",
                [owner, &d.id],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
        {
            return Err(CONFLICT);
        }
        sessions::completed(db, owner, d)?;
        let previous: Option<String> = db
            .query_row(
                "SELECT bound_task FROM linked_turns
            WHERE owner_id=? AND space_id=? AND session_id=? AND position=? AND version=?",
                params![owner, d.space, d.session, position, version - 1],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_error)?
            .flatten();
        one(db.execute("UPDATE tasks SET state='queued',budget_json=?4,
            grant_json=json_set(grant_json,'$.lifecycle',1,'$.related',?5) WHERE owner_id=?1 AND space_id=?2 AND task_id=?3",
            params![owner,d.space,d.id,json!({"attempts":{},"limit":LIMIT,"spent":0,"network":false,"max_model_attempts":model_limit,"model_spent":0}).to_string(),previous]))?;
        op(
            db,
            owner,
            &d.space,
            &d.id,
            &d.id,
            submission.0,
            submission.1,
        )?;
    } else {
        let current: Option<String> = db
            .query_row(
                "SELECT bound_task FROM linked_turns
            WHERE owner_id=? AND space_id=? AND session_id=? AND position=? AND version=?",
                params![owner, d.space, d.session, position, version],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        // A return from the task center can target an earlier hand-off. In
        // that case append a turn rather than overwriting the newest message.
        if current.as_ref() == Some(&d.id) {
            version += 1;
        } else {
            position += 1;
            version = 1;
        }
        one(db.execute(
            "INSERT INTO session_turns VALUES(?,?,?,?,?,?,'已提交修订',?,NULL)",
            params![
                owner,
                d.space,
                d.session,
                position,
                version,
                d.goal,
                sessions::refs(&d.sources).to_string()
            ],
        ))?;
        one(db.execute("UPDATE session_heads SET title=CASE WHEN ?4=1 THEN ?5 ELSE title END,summary=?6,
            generation=generation+1,touched=(SELECT max(touched)+1 FROM session_heads),last_write=NULL
            WHERE owner_id=?1 AND space_id=?2 AND session_id=?3 AND generation=?7 AND archived=0",
            params![owner,d.space,d.session,position,sessions::brief(&d.goal,32),sessions::brief(&d.goal,100),d.generation]))?;
        record::message(db, owner, d, &input, "human", json!(d), &local.to_string())?;
        let acceptance = json!({"revision":attempt,"scope":local,"criteria":[{"criterion_id":"review",
            "required":true,"kind":"human","scope":local,"rule":{"prompt":prompt}}]});
        one(db.execute(
            "UPDATE tasks SET state='queued',result_ref=NULL,revision=revision+1,goal=?4,
            acceptance_revision=?5,acceptance_json=?6,scope_json=?7,grant_json=json_set(
            json_remove(grant_json,'$.hold','$.hold_generation','$.reason','$.candidate_digest'),'$.input',?8)
            WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND outcome='pending'",
            params![
                owner,
                d.space,
                d.id,
                d.goal,
                attempt,
                acceptance.to_string(),
                local.to_string(),
                input
            ],
        ))?;
    }
    let execution = digest(&(owner, &d.space, &d.id, "local", attempt));
    // A reserved root is intentionally closed before registration. Only a
    // pending journal may be created until its assignment and claim exist.
    let delegated = submission.0 == "b2.assignment.v1";
    if delegated {
        dispatch::register(db, owner, d, &execution, "local")?;
    }
    let turn = digest(&(owner, &d.space, &d.session, position, version));
    let request = json!({"input":input,"attempt":attempt,"action":d.action,"preview":hash});
    one(db.execute("INSERT INTO tool_journal(execution_id,owner_id,space_id,task_id,session_id,turn_id,step,tool_call_id,
        tool_name,tool_version,request_json,request_hash,policy_revision,idempotency_key,state,privacy_mode,scope_json)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?1,?8,'project_local_v3',?9,?10,1,?1,'pending_approval','local_only',?11)",
        params![execution,owner,d.space,d.id,d.session,turn,attempt,d.action,request.to_string(),hash,local.to_string()]))?;
    let at = now(db)?;
    one(db.execute("INSERT INTO approvals(owner_id,space_id,approval_id,execution_id,actor_id,request_hash,
        policy_revision,challenge_hash,created_at_ms,expires_at_ms) VALUES(?1,?2,?3,?3,?1,?4,1,?5,?6,?6+120000)",
        params![owner,d.space,execution,hash,digest(&(&execution,hash)),at]))?;
    one(db.execute("UPDATE approvals SET state='approved',decided_at_ms=? WHERE execution_id=? AND state='pending'",params![at,execution]))?;
    one(db.execute("INSERT INTO task_runs(owner_id,space_id,task_id,session_id,position,version,attempt,execution_id,
        input_ref,request_hash,criterion,reason) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
        params![owner,d.space,d.id,d.session,position,version,attempt,execution,input,hash,prompt,reason]))?;
    if !delegated {
        dispatch::register(db, owner, d, &execution, "local")?;
    }
    context::freeze(executors, db, owner, d, &execution)
}

// CTSK 4 has one active approval slot per execution. Preserve every field of
// the expired receipt in the local audit log before rotating that slot. Both
// writes share the transaction with the revision check and idempotency receipt.
fn renew(
    executors: Executors,
    db: &Connection,
    owner: &str,
    d: &Draft,
    execution: &str,
    key: &str,
) -> Result<()> {
    transition::enabled(db, owner, &d.space)?;
    outcomes::validate(db, owner, d)?;
    context::pinned(executors, db, owner, d, execution)?;
    let at = now(db)?;
    one(db.execute(
        "UPDATE approvals SET state='expired' WHERE owner_id=? AND space_id=?
        AND execution_id=? AND state='approved' AND expires_at_ms<=? AND consumed_at_ms IS NULL",
        params![owner, d.space, execution, at],
    ))?;
    let (old, hash, receipt):(String,String,String)=db.query_row(
        "SELECT approval_id,request_hash,json_object('owner_id',owner_id,'space_id',space_id,
        'approval_id',approval_id,'execution_id',execution_id,'actor_id',actor_id,'request_hash',request_hash,
        'policy_revision',policy_revision,'challenge_hash',challenge_hash,'state',state,'created_at_ms',created_at_ms,
        'expires_at_ms',expires_at_ms,'decided_at_ms',decided_at_ms,'consumed_at_ms',consumed_at_ms)
        FROM approvals WHERE execution_id=? AND state='expired'",[execution],
        |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(db_error)?;
    let fresh = digest(&(owner, execution, key, "renew"));
    event(
        db,
        owner,
        &d.space,
        Some(&d.id),
        &format!("task.expired.{old}"),
        parse(&receipt)?,
    )?;
    one(db.execute("DELETE FROM approvals WHERE owner_id=? AND space_id=? AND approval_id=? AND state='expired'
        AND execution_id=? AND consumed_at_ms IS NULL",params![owner,d.space,old,execution]))?;
    one(db.execute("INSERT INTO approvals(owner_id,space_id,approval_id,execution_id,actor_id,request_hash,
        policy_revision,challenge_hash,created_at_ms,expires_at_ms) VALUES(?1,?2,?3,?4,?1,?5,1,?6,?7,?7+120000)",
        params![owner,d.space,fresh,execution,hash,digest(&(&fresh,&hash)),at]))?;
    one(db.execute("UPDATE approvals SET state='approved',decided_at_ms=? WHERE execution_id=? AND state='pending'",
        params![at,execution]))?;
    one(db.execute(
        "UPDATE tasks SET revision=revision+1 WHERE owner_id=? AND space_id=? AND task_id=?
        AND state='queued' AND outcome='pending'",
        params![owner, d.space, d.id],
    ))
}

fn invalidate(db: &Connection, execution: &str) -> Result<()> {
    db.execute(
        "UPDATE task_units SET state='cancelled' WHERE execution_id=? AND state IN ('queued','running')",
        [execution],
    )
    .map_err(db_error)?;
    db.execute("UPDATE approvals SET state='invalidated' WHERE execution_id=? AND state IN ('pending','approved')",[execution]).map_err(db_error)?;
    db.execute("UPDATE tool_journal SET state='cancelled' WHERE execution_id=? AND state IN ('planned','pending_approval','dispatched')",[execution]).map_err(db_error)?;
    Ok(())
}

pub(super) fn begin(
    executors: Executors,
    db: &Connection,
    owner: &str,
    d: &Draft,
    execution: &str,
    attempt: i64,
) -> Result<()> {
    projections::readable(db, owner, &d.space, &d.id)?;
    outcomes::validate(db, owner, d)?;
    transition::enabled(db, owner, &d.space)?;
    context::pinned(executors, db, owner, d, execution)?;
    dispatch::ready(db, execution)?;
    let at = now(db)?;
    one(db.execute("UPDATE approvals SET state='consumed',consumed_at_ms=? WHERE execution_id=? AND state='approved' AND expires_at_ms>?",
        params![at,execution,at]))?;
    one(db.execute("UPDATE tool_journal SET state='dispatched' WHERE execution_id=? AND state='pending_approval'",[execution]))?;
    one(db.execute("UPDATE tasks SET state='running',revision=revision+1,
        budget_json=json_set(budget_json,'$.spent',json_extract(budget_json,'$.spent')+1,'$.attempts.'||?4,?5)
        WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND state='queued' AND outcome='pending'
        AND json_extract(budget_json,'$.spent')<min(?6,json_extract(budget_json,'$.limit'))
        AND json_extract(grant_json,'$.hold') IS NULL",params![owner,d.space,d.id,attempt,execution,LIMIT]))?;
    Ok(())
}

// No callback can update an attempt after its execution identity or revision changed.
pub(super) fn finish(
    executors: Executors,
    db: &Connection,
    owner: &str,
    d: &Draft,
    execution: &str,
    attempt: i64,
    revision: i64,
    result: Result<Output>,
) -> Result<()> {
    record::authorize(db, owner, d, None)?;
    let (_, local) = source(owner, &d.space, &d.id, None, attempt);
    let binding=db.query_row("SELECT EXISTS(SELECT 1 FROM tasks t JOIN task_runs r USING(owner_id,space_id,task_id,session_id)
        JOIN tool_journal j ON j.execution_id=r.execution_id WHERE t.owner_id=?1 AND t.space_id=?2 AND t.task_id=?3
        AND t.state='running' AND t.revision=?4 AND r.attempt=?5 AND t.acceptance_revision=r.attempt
        AND j.state='dispatched' AND r.execution_id=?6 AND t.scope_json=?7 AND t.goal=?8)",
        params![owner,d.space,d.id,revision,attempt,execution,local.to_string(),d.goal],|r|r.get::<_,bool>(0)).map_err(db_error)?;
    if !binding {
        return Err(STALE);
    }
    let mut out = match result.and_then(|out| {
        projections::readable(db, owner, &d.space, &d.id)?;
        outcomes::validate(db, owner, d)?;
        let route = context::pinned(executors, db, owner, d, execution)?;
        context::verify_units(db, d, execution, &route, &out)?;
        let required = route["required"].as_str().ok_or(DENIED)?;
        if !required.is_empty() && !out.output.contains(required) {
            return Err("ERR_PROJECT_RULE");
        }
        Ok(out)
    }) {
        Err(error) => {
            db.execute("UPDATE task_units SET state=CASE WHEN state='running' THEN 'failed' ELSE 'blocked' END,evidence=? WHERE execution_id=? AND state IN ('queued','running')",params![error,execution]).map_err(db_error)?;
            one(db.execute("UPDATE tool_journal SET state='failed',result_json=? WHERE execution_id=? AND state='dispatched'",
                params![json!({"error":error}).to_string(),execution]))?;
            one(db.execute("UPDATE tasks SET state='failed',revision=revision+1,grant_json=json_set(grant_json,'$.reason',?)
                WHERE owner_id=? AND space_id=? AND task_id=?",params![error,owner,d.space,d.id]))?;
            return Ok(());
        }
        Ok(value) => value,
    };
    if d.delivery.as_deref() == Some("message") {
        out.filename.clear();
    }
    let output = digest(&(owner, &d.space, &d.id, "output", attempt));
    let hash = sha256(out.output.as_bytes());
    let candidate = json!({"filename":out.filename,"output":out.output,"evidence":out.evidence});
    let fact = proof(d, &output, &hash, &out.evidence, attempt);
    record::message(
        db,
        owner,
        d,
        &output,
        "assistant",
        candidate.clone(),
        &local.to_string(),
    )?;
    let receipt = if d.action == "checklist" {
        bots::method_receipts::completion(db, execution, &hash)?
    } else {
        None
    };
    if let Some(receipt) = receipt {
        if receipt.reference != output {
            return Err(DENIED);
        }
        receipt.settle(db, execution)?;
    } else {
        one(db.execute("UPDATE tool_journal SET state='completed',result_ref=?,result_hash=? WHERE execution_id=? AND state='dispatched'",
            params![output,hash,execution]))?;
    }
    one(db.execute("UPDATE tasks SET state='completed',revision=revision+1,result_ref=?1,
        evidence_json=json_insert(evidence_json,'$[#]',json(?2)),grant_json=json_set(grant_json,'$.candidate_digest',?3)
        WHERE owner_id=?4 AND space_id=?5 AND task_id=?6 AND revision=?7",
        params![output,fact.to_string(),digest(&candidate),owner,d.space,d.id,revision]))?;
    outcomes::deliver(db, owner, d, attempt, revision + 1, &output, &candidate)?;
    event(
        db,
        owner,
        &d.space,
        Some(&d.id),
        &format!("task.completed.{attempt}"),
        json!({"task_id":d.id,"attempt":attempt,"state":"completed"}),
    )
}

fn link(db: &Connection, owner: &str, c: &Control, row: &Value) -> Result<()> {
    let target = c.goal.as_deref().filter(|s| valid_id(s)).ok_or(INVALID)?;
    let (generation, _) = sessions::head(db, owner, &c.space, target)?;
    if row["session"] == target || row["state"] == "needs_review" {
        return Err(DENIED);
    }
    let (last, _) = sessions::latest(db, owner, &c.space, target)?;
    let label = format!("引用任务 · {}", sessions::brief(field(row, "goal")?, 48));
    one(db.execute(
        "INSERT INTO session_turns VALUES(?,?,?,?,1,?,'查看原任务','[]',NULL)",
        params![owner, c.space, target, last + 1, label],
    ))?;
    one(db.execute(
        "INSERT INTO task_links VALUES(?,?,?,?,1,?)",
        params![owner, c.space, target, last + 1, c.id],
    ))?;
    one(db.execute("UPDATE session_heads SET generation=generation+1,last_write=NULL,touched=(SELECT max(touched)+1 FROM session_heads),
        title=CASE WHEN title='' THEN ?4 ELSE title END,summary=?4 WHERE owner_id=?1 AND space_id=?2 AND session_id=?3 AND generation=?5",
        params![owner,c.space,target,label,generation]))?;
    Ok(())
}

impl Store {
    pub fn receipt(&self, c: Control) -> Result<Value> {
        let active = self.workers.live_keys();
        let db = self.db.unchecked_transaction().map_err(db_error)?;
        let mut result = detail(&db, &self.owner, &c.space, &c.id)?;
        workers::Pool::project_at(&db, &self.owner, &mut result, &active);
        let stored: Option<String> = db
            .query_row(
                "SELECT fingerprint FROM task_operations WHERE owner_id=? AND operation_key=?",
                [&self.owner, &c.op_key],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_error)?;
        match stored {
            None => Ok(Value::Null),
            Some(hash) if hash == digest(&c) => Ok(result),
            _ => Err(CONFLICT),
        }
    }
    #[cfg(test)]
    pub fn control(&mut self, c: Control) -> Result<Value> {
        let advance = c.action == "advance";
        let value = self.control_async(c)?;
        if advance {
            self.workers.join()?;
            return self.detail(field(&value, "space")?, field(&value, "id")?);
        }
        Ok(value)
    }

    pub fn control_async(&mut self, c: Control) -> Result<Value> {
        if c.action == "amend" && c.goal.as_deref().is_some_and(bots::is_learn_command) {
            return Err(INVALID);
        }
        if !valid_id(&c.space) || !valid_id(&c.id) || !valid_id(&c.op_key) || c.revision < 1 {
            return Err(INVALID);
        }
        let owner = &self.owner;
        let key = [owner, &c.space, &c.id];
        let _resources = matches!(c.action.as_str(), "advance" | "amend" | "renew" | "correct")
            .then(|| gateway::prefetch(&self.db, owner, &c.space))
            .transpose()?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let mut row = detail(&tx, owner, &c.space, &c.id)?;
        self.workers.project(&tx, owner, &mut row);
        let fingerprint = digest(&c);
        let prior: Option<String> = tx
            .query_row(
                "SELECT fingerprint FROM task_operations WHERE owner_id=? AND operation_key=?",
                [owner, &c.op_key],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_error)?;
        if let Some(hash) = prior {
            return if hash == fingerprint {
                Ok(row)
            } else {
                Err(CONFLICT)
            };
        }
        if row["revision"] != c.revision || row["state"] == "needs_review" {
            return Err(STALE);
        }
        if (c.action == "correct") != c.candidate.is_some() {
            return Err(INVALID);
        }
        if c.action == "link" {
            link(&tx, owner, &c, &row)?;
            op(
                &tx,
                owner,
                &c.space,
                &c.id,
                &c.op_key,
                &c.action,
                &fingerprint,
            )?;
            tx.commit().map_err(db_error)?;
            return Ok(row);
        }
        if row["managed"] != 1 || row["outcome"] != "pending" {
            return Err(STALE);
        }
        let (mut d, execution, _) = current(&tx, owner, &c.space, &c.id)?;
        if !matches!(c.action.as_str(), "stop" | "recover")
            && bots::assignment::reserved(&tx, owner, &c.space, &c.id)?
        {
            return Err(DENIED);
        }
        let attempt = number(&row, "attempt")?;
        let (hold, dispatch_held): (Option<String>, bool) = tx
            .query_row(
                "SELECT json_extract(grant_json,'$.hold'), g.held IS 1 FROM tasks
            LEFT JOIN dispatch_gates g USING(owner_id,space_id,task_id)
            WHERE owner_id=? AND space_id=? AND task_id=?",
                key,
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(db_error)?;
        // A valid edit lease cannot supersede a closed dispatch gate. Check
        // before invalidating the previous approval or reserving a new attempt.
        if c.action == "amend"
            && !matches!(row["state"].as_str(), Some("completed" | "failed"))
            && dispatch_held
        {
            return Err(dispatch::HELD);
        }
        if (hold != c.hold && c.action != "recover") || c.action != "amend" && c.goal.is_some() {
            return Err(STALE);
        }
        // CTSK 3 handoffs have no frozen route to renew. They require a new
        // preview and execution identity while preserving the invalidated row.
        let handoff = row["state"] == "waiting_approval"
            && hold.is_none()
            && row["runs"]
                .as_array()
                .and_then(|runs| runs.last())
                .is_some_and(|r| r["approval"] == "invalidated" && r["state"] == "cancelled");
        let mut worker = None;
        let retiring = row["state"] == "running" && matches!(c.action.as_str(), "stop" | "amend");
        match c.action.as_str() {
            "pause" if hold.is_none() => {
                // The desktop inspected an active run before requesting an
                // edit lease. Recheck it under the same write transaction.
                if let Some(guard) = c.gate_guard.as_deref() {
                    dispatch::check_start(&tx, owner, &c.space, &c.id, &execution, Some(guard))?;
                }
                let generation = sessions::head(&tx, owner, &d.space, &d.session)?.0;
                one(tx.execute("UPDATE tasks SET grant_json=json_set(grant_json,'$.hold',?4,'$.hold_generation',?5),revision=revision+1
                    WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND state IN ('queued','running','completed','failed','blocked')",
                    params![owner,c.space,c.id,c.op_key,generation]))?;
            }
            "resume" | "recover" if hold.is_some() => {
                one(tx.execute("UPDATE tasks SET grant_json=json_remove(grant_json,'$.hold','$.hold_generation'),revision=revision+1
                    WHERE owner_id=? AND space_id=? AND task_id=?",key))?;
            }
            "stop" if hold.is_none() && row["state"] != "completed" => {
                invalidate(&tx, &execution)?;
                one(tx.execute("UPDATE tasks SET state='cancelled',outcome='cancelled',revision=revision+1
                    WHERE owner_id=? AND space_id=? AND task_id=? AND state IN ('queued','running','blocked','failed','waiting_approval')",key))?;
            }
            "advance" if hold.is_none() && row["state"] == "queued" => {
                dispatch::check_start(
                    &tx,
                    owner,
                    &c.space,
                    &c.id,
                    &execution,
                    c.gate_guard.as_deref(),
                )?;
                worker = Some(self.workers.reserve(&tx)?);
                begin(self.executors, &tx, owner, &d, &execution, attempt)?;
            }
            "correct" if hold.is_none() && row["state"] == "failed" => {
                if attempt >= LIMIT || number(&row, "spent")? >= number(&row, "limit")? {
                    return Err("ERR_ATTEMPT_LIMIT");
                }
                // A user-selected replacement can revise only a local candidate.
                // Never erase the identity of a board selection or artifact.
                if d.executor.as_deref() != Some("checked_patch")
                    || d.sources.len() != 2
                    || !d.bindings.is_empty()
                    || projections::prefix(&tx, owner, &d)? != 0
                {
                    return Err(DENIED);
                }
                let candidate = c.candidate.as_ref().ok_or(INVALID)?;
                if candidate.text == d.sources[1].text {
                    return Err(INVALID);
                }
                d.sources[1] = candidate.clone();
                d.generation = Some(sessions::head(&tx, owner, &d.space, &d.session)?.0);
                let prompt = criterion(&d)?;
                let hash = record::preview_digest(owner, &d, &prompt, None);
                queue(
                    self.executors,
                    &tx,
                    owner,
                    &d,
                    &prompt,
                    &hash,
                    attempt + 1,
                    "修正候选并复验",
                )?;
            }
            "renew" if hold.is_none() && !handoff && row["state"] == "waiting_approval" => {
                renew(self.executors, &tx, owner, &d, &execution, &c.op_key)?;
            }
            "amend" | "renew" if handoff || (c.action == "amend" && hold.is_some()) => {
                if attempt >= LIMIT || number(&row, "spent")? >= number(&row, "limit")? {
                    return Err("ERR_ATTEMPT_LIMIT");
                }
                let goal = if handoff && c.action == "renew" {
                    &d.goal
                } else {
                    c.goal.as_ref().ok_or(INVALID)?
                };
                if (goal == &d.goal) != handoff {
                    return Err(INVALID);
                }
                invalidate(&tx, &execution)?;
                d.goal = goal.clone();
                d.generation = Some(sessions::head(&tx, owner, &d.space, &d.session)?.0);
                if hold.is_some()
                    && !tx
                        .query_row(
                            "SELECT json_extract(grant_json,'$.hold_generation')=?4
                    FROM tasks WHERE owner_id=?1 AND space_id=?2 AND task_id=?3",
                            params![owner, c.space, c.id, d.generation],
                            |r| r.get::<_, bool>(0),
                        )
                        .map_err(db_error)?
                {
                    return Err(STALE);
                }
                let prompt = criterion(&d)?;
                outcomes::validate(&tx, owner, &d)?;
                let hash = record::preview_digest(owner, &d, &prompt, None);
                queue(
                    self.executors,
                    &tx,
                    owner,
                    &d,
                    &prompt,
                    &hash,
                    attempt + 1,
                    if handoff {
                        "升级后重新授权"
                    } else {
                        "用户修订"
                    },
                )?;
            }
            _ => return Err(STALE),
        }
        op(
            &tx,
            owner,
            &c.space,
            &c.id,
            &c.op_key,
            &c.action,
            &fingerprint,
        )?;
        let mut permit = None;
        let mut lease = None;
        if matches!(c.action.as_str(), "amend" | "correct") || c.action == "renew" && handoff {
            lease = acquire_local(self.authority.as_ref(), tx, owner, &d)?;
        } else if let Some(a) = self.authority.as_ref().filter(|_| worker.is_some()) {
            let k = local_key(a, owner, &d, attempt, &execution);
            let p = workers::Permit::new(a.clone(), k)?;
            p.commit(&execution, tx)?;
            permit = Some(p);
        } else {
            tx.commit().map_err(db_error)?;
        }
        if retiring || lease.is_some() {
            if let Some(a) = self.authority.as_ref() {
                a.release_key(&local_key(a, owner, &d, attempt, &execution));
            }
        }
        if retiring {
            self.workers.cancel(&execution);
        }
        if let Some(db) = worker {
            // The grant and budget debit committed before the worker can run.
            self.workers.launch(
                self.executors,
                db,
                owner.clone(),
                d,
                execution,
                attempt,
                permit,
            )?;
        }
        let mut out = self.detail(&c.space, &c.id)?;
        if let Some(l) = lease {
            out["foreground"] = json!(l);
        }
        Ok(out)
    }
}
