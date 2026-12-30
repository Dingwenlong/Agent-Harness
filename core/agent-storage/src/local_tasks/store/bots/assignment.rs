//! An assignment is a reservation on the original checklist, never a second job.
use super::super::*;
use super::{live_config, methods, order, receipt, record_operation, Caller, Intent};
use crate::local_tasks::authority::ExecutionAuthority;
use rusqlite::Transaction;
use std::time::{Duration, Instant};

const ACTION: &str = "assignment.request";
#[cfg(test)]
mod tests;
pub(in crate::local_tasks::store) const MARKER: &str = "b2.assignment.v1";

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    action: String,
    bot_id: String,
    version: i64,
    expected: i64,
    session: String,
    generation: i64,
    goal: String,
    #[serde(default)]
    adopt: Vec<String>,
}

struct Frozen {
    draft: Draft,
    prompt: String,
    preview: String,
    bot: String,
    intent: String,
    expected: i64,
    disclosure: Value,
}

fn stage(
    executors: Executors,
    tx: &Transaction<'_>,
    owner: &str,
    ctx: &Caller,
    request: &Value,
) -> Result<Frozen> {
    ctx.check(tx, owner, ACTION, true)?;
    let space = ctx.project();
    let r: Request = serde_json::from_value(request.clone()).map_err(|_| INVALID)?;
    if r.action != ACTION
        || !valid_id(&r.bot_id)
        || !valid_id(&r.session)
        || r.goal.trim().is_empty()
        || order::learn(&r.goal)
        || r.goal.chars().count() > 500
        || r.goal.contains('\0')
        || r.expected < 1
        || r.version < 1
    {
        return Err(INVALID);
    }
    let live = live_config(tx, owner, space, &r.bot_id)?;
    let config = &live["config"];
    super::learning::require_methods(tx, config)?;
    if live["binding_rev"] != r.expected
        || live["version"] != r.version
        || config["route"] != json!({"channel":"local","meter":"local"})
        || config["actions"] != json!(["checklist"])
        || config["budget"]["max_calls"] != 1
    {
        return Err(STALE);
    }
    let mut skill_methods = methods(tx, owner, space, order::list(config)?)?;
    if config["method_evidence"] != digest(&skill_methods) {
        return Err(STALE);
    }
    let mut adopt = r.adopt.iter().collect::<std::collections::BTreeSet<_>>();
    if adopt.len() != r.adopt.len() || adopt.len() > 8 {
        return Err(INVALID);
    }
    for item in skill_methods.as_array_mut().ok_or(DENIED)? {
        if item["version"].is_string() {
            let used = adopt.remove(&item["digest"].as_str().ok_or(DENIED)?.to_owned());
            item["action"] = json!(if used { "adopt" } else { "view" });
        }
    }
    if !adopt.is_empty() {
        return Err(DENIED);
    }
    let (generation, raw) = sessions::head(tx, owner, space, &r.session)?;
    sessions::check_labels(tx, owner, space, &r.session)?;
    let tail = sessions::latest(tx, owner, space, &r.session)?;
    let saved = record::parse(&raw)?;
    if generation != r.generation
        || saved["goal"] != r.goal
        || saved["kind"] != ""
        || saved["sources"] != json!([])
        || !matches!(saved["model"].as_str(), Some("auto" | "local" | "chatgpt"))
    {
        return Err(STALE);
    }

    // One saved draft + tail identifies one business intent, including across
    // competing registrations. A new turn may repeat identical input.
    let intent = digest(&(
        "b2.intent.local.v1",
        &ctx.workspace,
        owner,
        space,
        &r.session,
        generation,
        tail,
        &r.goal,
    ))[..32]
        .to_string();
    let id = digest(&("b2.root.local.v1", &intent))[..32].to_string();
    let revision = tx
        .query_row(
            "SELECT revision FROM local_spaces WHERE owner_id=? AND space_id=?",
            [owner, space],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    let policy = context::profile(tx, owner, space)?.0;
    let written = Store::write_session_in(
        tx,
        owner,
        SessionWrite::checklist(space, &r.session, generation, &r.goal),
    )?;
    if written != generation.checked_add(1).ok_or(STALE)? {
        return Err(STALE);
    }
    let d = Draft {
        space: space.to_owned(),
        id,
        session: r.session,
        generation: Some(written),
        revision,
        policy: Some(policy),
        goal: r.goal,
        mode: "work".into(),
        action: "checklist".into(),
        sources: vec![],
        bindings: vec![],
        knowledge: vec![],
        executor: Some("tool".into()),
        delivery: None,
    };
    let prompt = criterion(&d)?;
    record::authorize(tx, owner, &d, None)?;
    sessions::pending(tx, owner, &d)?;
    outcomes::validate(tx, owner, &d)?;
    let route = context::base_route(executors, tx, owner, &d)?;
    if route.get("turn").is_some() || route["maxModelCalls"] != 0 {
        return Err(DENIED);
    }
    let preview = record::preview_digest(owner, &d, &prompt, None);
    let label: String = tx
        .query_row(
            "SELECT label FROM bot_profile WHERE owner_id=? AND bot_id=?",
            [owner, &r.bot_id],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    let disclosure = json!({"action":ACTION,"space":space,"session":d.session,"generation":generation,
        "project":super::queries::project(tx,owner,space)?,
        "draft_model":saved["model"],
        "tail":tail,"intent_id":intent,"bot_id":r.bot_id,"label":label,"member":live,
        "input":d.goal,"criterion":prompt,"policy":policy,"project_revision":revision,
        "route":route,"methods":skill_methods,"sources":[],"preview":preview,
        "max_attempts":1,"network":false,"fee":0,"acceptance":"human"});
    Ok(Frozen {
        draft: d,
        prompt,
        preview,
        bot: r.bot_id,
        intent,
        expected: r.expected,
        disclosure,
    })
}

pub(in crate::local_tasks::store) fn holder(a: &ExecutionAuthority) -> String {
    digest(&(
        "b2.holder.v1",
        a.workspace(),
        a.registration(),
        a.instance_epoch(),
        a.connection_id(),
    ))
}

impl Store {
    pub(super) fn assignment_prepare(
        &self,
        ctx: &Caller,
        key: &str,
        request: &Value,
        now: i64,
    ) -> Result<Intent> {
        let a = self.bot_authority(ctx)?;
        let _resources = gateway::prefetch(&self.db, &self.owner, ctx.project())?;
        let tx = self.db.unchecked_transaction().map_err(db_error)?;
        let disclosure = stage(self.executors, &tx, &self.owner, ctx, request)?.disclosure;
        let request_digest = order::request(&tx, &self.owner, ctx, key, &disclosure)?.0;
        tx.rollback().map_err(db_error)?;
        a.check()?;
        Ok(Intent {
            action: ACTION.into(),
            key: key.into(),
            request_digest,
            disclosure,
            expires_ms: now.checked_add(120_000).ok_or(INVALID)?,
            request: request.clone(),
            caller: ctx.clone(),
            connection: a.connection_id().into(),
            until: Instant::now() + Duration::from_secs(120),
            issued: now,
        })
    }

    pub(super) fn assignment_commit(
        &mut self,
        ctx: &Caller,
        p: Intent,
        decision: &str,
        now: i64,
    ) -> Result<Value> {
        let a = self.bot_authority(ctx)?;
        let owner = &self.owner;
        let hash = &p.request_digest;
        let _resources = gateway::prefetch(&self.db, owner, ctx.project())?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let saved = receipt(&tx, owner, ctx, ACTION, &p.key, hash)?;
        if !saved.is_null() {
            a.check()?;
            return Ok(saved);
        }
        if p.caller != *ctx
            || p.connection != a.connection_id()
            || now < p.issued
            || now >= p.expires_ms
            || Instant::now() >= p.until
        {
            return Err(STALE);
        }
        let f = stage(self.executors, &tx, owner, ctx, &p.request)?;
        let (request, evidence) = order::request(&tx, owner, ctx, &p.key, &f.disclosure)?;
        if f.disclosure != p.disclosure || request != *hash {
            return Err(STALE);
        }
        let op = record_operation(
            &tx, owner, ctx, ACTION, &p.key, hash, &f.bot, &f.intent, f.expected, decision, now,
        )?;
        let d = &f.draft;
        let assignment = digest(&("b2.assignment.local.v1", &f.intent))[..32].to_string();
        tx.execute(
            "INSERT INTO assignment_origin VALUES(?,?,?,?,?)",
            [owner.as_str(), &d.space, &d.id, &d.session, &assignment],
        )
        .map_err(db_error)?;
        record::prepare(&tx, owner, d, &f.prompt, &f.preview, None)?;
        outcomes::bind(&tx, owner, d)?;
        projections::consume(&tx, owner, d)?;
        lifecycle::queue_bound(
            self.executors,
            &tx,
            owner,
            d,
            &f.prompt,
            &f.preview,
            1,
            "",
            (MARKER, hash),
        )?;
        let execution: String = tx
            .query_row(
                "SELECT run_id FROM dispatch_gates WHERE owner_id=? AND space_id=?
            AND task_id=? AND held=0 AND kind='local' AND gate_revision=1",
                [owner.as_str(), &d.space, &d.id],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        order::insert(
            &tx,
            owner,
            &d.space,
            &d.id,
            &execution,
            &assignment,
            &f.disclosure,
        )?;
        let n=tx.execute("INSERT INTO assignment(owner_id,space_id,task_id,session_id,run_id,assignment_id,kind,bot_id,
            version,binding_rev,grant_epoch,profile_epoch,binding_epoch,project_epoch,intent_id,op_ref,request_digest,
            input_digest,acceptance_digest,evidence_digest,max_attempts,route,dependencies,dependency_digest)
            SELECT r.owner_id,r.space_id,r.task_id,r.session_id,?1,?2,'local',b.bot_id,v.version,b.binding_rev,b.grant_epoch,
                p.control_epoch,b.control_epoch,t.project_epoch,?3,?4,?5,ctsk9_sha256(r.goal),ctsk9_sha256(r.acceptance_json),
                ?6,1,json_extract(t.config_json,'$.route'),json_extract(t.config_json,'$.dependencies'),
                ctsk9_sha256(json_extract(t.config_json,'$.dependencies'))
            FROM tasks r JOIN bot_binding b USING(owner_id,space_id)
            JOIN bot_profile p USING(owner_id,bot_id)
            JOIN bot_binding_revision v USING(owner_id,space_id,bot_id,binding_rev)
            JOIN bot_trial t USING(owner_id,space_id,bot_id,trial_id)
            WHERE r.owner_id=?7 AND r.space_id=?8 AND r.task_id=?9 AND b.bot_id=?10 AND b.binding_rev=?11",
            params![execution,assignment,f.intent,op,hash,evidence,owner,d.space,d.id,f.bot,f.expected]).map_err(db_error)?;
        if n != 1 {
            return Err(STALE);
        }
        if let Some(items) = f.disclosure["methods"]
            .as_array()
            .filter(|m| m.iter().any(|x| x["version"].is_string()))
        {
            let actions = Value::Array(
                items
                    .iter()
                    .map(|x| x.get("action").cloned().unwrap_or(json!("check")))
                    .collect(),
            );
            let id = digest(&("method.selection.v1", &d.id, &assignment, hash, decision));
            tx.execute("INSERT INTO feedback_events(owner_id,space_id,task_id,event_id,event_type,payload_json,privacy_mode,scope_json)
                SELECT owner_id,space_id,task_id,?4,'method.selection',?5,'local_only',scope_json FROM tasks
                WHERE owner_id=?1 AND space_id=?2 AND task_id=?3",params![owner,d.space,d.id,id,json!({"actions":actions}).to_string()]).map_err(db_error)?;
        }
        if tx.execute("INSERT INTO assignment_claim SELECT owner_id,space_id,assignment_id,1,?1,?2,?3,profile_epoch,
            binding_epoch,gate_revision FROM bot_claimable WHERE owner_id=?4 AND space_id=?5 AND assignment_id=?6
            AND generation=0 AND gate_revision=1",
            params![holder(&a),decision,p.expires_ms,owner,d.space,assignment]).map_err(db_error)?!=1 {return Err(STALE)}
        let result = receipt(&tx, owner, ctx, ACTION, &p.key, hash)?;
        let worker = self.workers.reserve(&tx)?;
        lifecycle::begin(self.executors, &tx, owner, d, &execution, 1)?;
        let key = lifecycle::local_key(&a, owner, d, 1, &execution);
        a.acquire(&key, d.policy.ok_or(STALE)? as u64, 1, None, || {
            if Instant::now() >= p.until {
                return Err(STALE);
            }
            tx.commit().map_err(|_| "ERR_BOT_UNKNOWN")
        })?;
        events::notify();
        // A launch failure after commit keeps the durable receipt. Recovery
        // queries that receipt; it must never resubmit the same text.
        let permit = workers::Permit::new(a, key).map_err(|_| "ERR_BOT_UNKNOWN")?;
        self.workers
            .launch(
                self.executors,
                worker,
                owner.clone(),
                f.draft,
                execution,
                1,
                Some(permit),
            )
            .map_err(|_| "ERR_BOT_UNKNOWN")?;
        Ok(result)
    }
}

pub(in crate::local_tasks::store) fn verify_methods(
    methods: &Value,
    goal: &str,
    out: &mut crate::local_tasks::Output,
) -> Result<()> {
    use std::collections::BTreeSet;
    let (items, repeats) = agent_proto::local_tasks::checklist(goal)?;
    let actual: Vec<_> = out
        .output
        .lines()
        .filter_map(|s| s.strip_prefix("- [ ] "))
        .collect();
    let wanted = items.iter().collect::<BTreeSet<_>>();
    let found = actual.iter().collect::<BTreeSet<_>>();
    for item in methods.as_array().ok_or(DENIED)? {
        if item["version"].is_string() && item["body"].is_string() && item["checks"] == json!([]) {
            let mode = match item["action"].as_str() {
                Some("adopt") => "采用",
                Some("view") | None => "查看",
                _ => return Err(DENIED),
            };
            out.evidence.push_str(&format!(
                " {mode}本机指导「{}」v{} · 不执行脚本 · SHA-256 {}。",
                item["name"].as_str().ok_or(DENIED)?,
                item["version"].as_str().ok_or(DENIED)?,
                item["digest"].as_str().ok_or(DENIED)?
            ));
            continue;
        }
        let checks = item["checks"]
            .as_array()
            .filter(|c| !c.is_empty())
            .ok_or(DENIED)?;
        let mut report = Vec::new();
        for check in checks {
            report.push(match check.as_str() {
                Some("order") if items == actual => format!("顺序一致 {} 项", actual.len()),
                Some("duplicates") if actual.len() == found.len() && items.len() == found.len() => {
                    format!("已合并 {repeats} 项重复内容")
                }
                Some("coverage") if found == wanted => {
                    format!("覆盖 {}/{} 项", found.len(), wanted.len())
                }
                _ => return Err(DENIED),
            });
        }
        out.evidence.push_str(&format!(
            " 本机核对技能「{}」v{} · {} · SHA-256 {}。",
            item["name"].as_str().ok_or(DENIED)?,
            item["version"],
            report.join("，"),
            item["digest"].as_str().ok_or(DENIED)?
        ));
    }
    Ok(())
}

pub(in crate::local_tasks::store) fn reserved(
    db: &Connection,
    owner: &str,
    space: &str,
    id: &str,
) -> Result<bool> {
    match super::version(db)? {
        8 | 9 => return Ok(false),
        10 | 11 => {}
        _ => return Err(DENIED),
    }
    let (marker,assignment):(bool,bool)=db.query_row("SELECT
        EXISTS(SELECT 1 FROM task_operations WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND kind='b2.assignment.v1'),
        EXISTS(SELECT 1 FROM assignment_origin WHERE owner_id=?1 AND space_id=?2 AND task_id=?3)",
        [owner,space,id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db_error)?;
    if marker != assignment {
        return Err(DENIED);
    }
    Ok(marker)
}

pub(in crate::local_tasks::store) fn validate_step(
    db: &Connection,
    owner: &str,
    d: &Draft,
    run: &str,
    permit: Option<&workers::Permit>,
) -> Result<Option<Value>> {
    if !reserved(db, owner, &d.space, &d.id)? {
        return Ok(None);
    }
    let authority = permit.ok_or(DENIED)?.authority();
    let (bot,deps):(String,String)=db.query_row("SELECT a.bot_id,a.dependencies FROM assignment a
        JOIN bot_live_claim l USING(owner_id,space_id,task_id,run_id,assignment_id)
        JOIN assignment_claim c USING(owner_id,space_id,assignment_id,generation)
        JOIN task_operations o USING(owner_id,space_id,task_id)
        WHERE a.owner_id=? AND a.space_id=? AND a.task_id=? AND a.run_id=? AND c.holder=? AND a.kind='local'
          AND o.kind='b2.assignment.v1' AND o.operation_key=a.task_id AND o.fingerprint=a.request_digest",
        [owner,&d.space,&d.id,run,&holder(authority)],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db_error)?.ok_or(STALE)?;
    let live = live_config(db, owner, &d.space, &bot)?;
    super::learning::require_methods(db, &live["config"])?;
    let deps = record::parse(&deps)?;
    if live["config"]["dependencies"] != deps {
        return Err(STALE);
    }
    let mut checks = methods(db, owner, &d.space, order::list(&live["config"])?)?;
    if digest(&checks) != live["config"]["method_evidence"] {
        return Err(STALE);
    }
    if checks
        .as_array()
        .ok_or(DENIED)?
        .iter()
        .any(|x| x["version"].is_string())
    {
        let actions = super::method_receipts::selection(db, run)?;
        for (idx, item) in checks.as_array_mut().ok_or(DENIED)?.iter_mut().enumerate() {
            if item["version"].is_string() {
                item["action"] = actions[idx].clone();
            }
        }
    }
    Ok(Some(checks))
}

pub(super) fn read(db: &Connection, owner: &str, ctx: &Caller, request: &Value) -> Result<Value> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Query {
        action: String,
        bot_id: String,
        assignment_id: Option<String>,
        #[serde(default)]
        models: bool,
    }
    let q: Query = serde_json::from_value(request.clone()).map_err(|_| INVALID)?;
    let space = ctx.space.as_deref().ok_or(DENIED)?;
    if q.models && !ctx.enabled {
        return Err(DENIED);
    }
    if !valid_id(&q.bot_id)
        || !matches!(
            (q.action.as_str(), &q.assignment_id),
            ("assignment.get", Some(_)) | ("assignment.list", None)
        )
        || q.assignment_id.as_deref().is_some_and(|s| !valid_id(s))
    {
        return Err(INVALID);
    }
    // The model reader has the same content checks as a freshly resolved
    // cockpit row. Merge before the shared limit and keep legacy rows exact.
    let mut sql=String::from("SELECT a.assignment_id,a.task_id,a.version,a.binding_rev,json_extract(r.summary,'$.state'),
        r.outcome,r.revision,r.created_at_ms,0 FROM assignment a JOIN project_status r USING(owner_id,space_id,task_id,session_id)
        JOIN visible_sessions s USING(owner_id,space_id,session_id)
        WHERE a.owner_id=?1 AND a.space_id=?2 AND a.bot_id=?4 AND a.kind='local' AND s.archived=0
        AND (?5 IS NULL OR a.assignment_id=?5)");
    if q.models {
        sql.push_str(" UNION ALL SELECT assignment_id,task_id,version,binding_rev,state,outcome,revision,created_at_ms,1 FROM (");
        sql.push_str(dispatch::model::SELECT);
        sql.push_str(") WHERE bot_id=?4 AND (?5 IS NULL OR assignment_id=?5)");
    }
    sql.push_str(" ORDER BY 8 DESC,2 LIMIT 50");
    let mut stmt = db.prepare(&sql).map_err(db_error)?;
    let rows=stmt.query_map(params![owner,space,Option::<&str>::None,q.bot_id,q.assignment_id],|r| Ok((r.get::<_,bool>(8)?,json!({
        "assignment_id":r.get::<_,String>(0)?,"task_id":r.get::<_,String>(1)?,
        "version":r.get::<_,i64>(2)?,"binding_rev":r.get::<_,i64>(3)?,"state":r.get::<_,String>(4)?,
        "outcome":r.get::<_,String>(5)?,"revision":r.get::<_,i64>(6)?
    })))).map_err(db_error)?;
    let mut items = vec![];
    for row in rows {
        let (model, mut item) = row.map_err(db_error)?;
        let id = item["task_id"].as_str().ok_or(DENIED)?;
        if model {
            if q.assignment_id.is_some() {
                let receipt = center::model_receipt(db, owner, space, id)?;
                item["receipt"] = receipt;
            }
            item["kind"] = json!("bot_model");
            items.push(item);
        } else if projections::readable(db, owner, space, id).is_ok()
            && outcomes::readable(db, owner, space, id).is_ok()
        {
            items.push(item);
        }
    }
    if q.assignment_id.is_some() {
        items.pop().ok_or(DENIED)
    } else {
        Ok(json!({"items":items}))
    }
}
