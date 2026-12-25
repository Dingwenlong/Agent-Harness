//! A saved answer has one identity for its lifetime, including after rejection.
//! Its fixed operation id reserves the future local task key. The immutable
//! plan message id additionally commits to the exact accepted version.
use super::*;
use crate::local_tasks::{planned_criterion, PlanCopy, Source, ToolPlan};
mod steps;
pub(super) use steps::{PlanRun, Run};

const BLOCKED: &str = "ERR_PLAN_BLOCKED";

fn authorized(db: &Connection, owner: &str, d: &Draft) -> Result<()> {
    sessions::head(db, owner, &d.space, &d.session)?;
    transition::enabled(db, owner, &d.space)?;
    context::check_plan(db, owner, d)?;
    if d.policy != Some(context::plan_revision(db, owner, &d.space)?) {
        return Err(STALE);
    }
    Ok(())
}

// One-shot personal channels cannot be resumed by the ordinary local scheduler.
// Bind their original authorization event to a single identifiable production run.
pub(super) fn run_id(owner: &str, d: &Draft, binding: &str, kind: &str) -> String {
    digest(&(
        "plan_run_v1",
        owner,
        &d.space,
        &d.id,
        binding,
        kind,
        d.policy,
    ))
}

pub(super) fn production(
    db: &Connection,
    owner: &str,
    d: &Draft,
    binding: &str,
) -> Result<Option<String>> {
    let Some(policy) = d.policy else {
        return Ok(None);
    };
    let (kind,run):(String,String)=db.query_row("SELECT event_type,json_extract(payload_json,'$.run')
        FROM audit_logs WHERE owner_id=? AND space_id=? AND task_id=? AND privacy_mode='local_only'
        AND event_type IN ('plan.authorized','loop.started') AND json_extract(payload_json,'$.policy')=?
        AND json_extract(payload_json,'$.binding')=?",
        params![owner,d.space,d.id,policy,binding],|r|Ok((r.get(0)?,r.get(1)?)))
        .optional().map_err(db_error)?.ok_or(DENIED)?;
    if run != run_id(owner, d, binding, &kind) {
        return Err(DENIED);
    }
    Ok(Some(run))
}

pub(super) fn reserved(db: &Connection, owner: &str, id: &str) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM messages WHERE owner_id=? AND operation_id='plan:'||?)",
        params![owner, id],
        |r| r.get(0),
    )
    .map_err(db_error)
}

struct Plan {
    id: String,
    space: String,
    session: String,
    reference: String,
    copy: PlanCopy,
    tool: ToolPlan,
    state: Option<String>,
    submitted: Option<String>,
    last_tool: Option<String>,
    created: i64,
}

impl Plan {
    fn new(owner: &str, space: &str, sid: &str, copy: PlanCopy) -> Result<Self> {
        let tool = ToolPlan::parse(&copy)?;
        let (id, reference) = if session(owner, space) == sid {
            let id = digest(&("plan_v1", owner, space, &copy.origin))[..32].to_owned();
            let reference = digest(&("plan_v1", owner, space, &id, &copy, 1));
            (id, reference)
        } else {
            let id = digest(&("plan_v2", owner, space, sid, &copy.origin))[..32].to_owned();
            let reference = digest(&("plan_v2", owner, space, sid, &id, &copy, 1));
            (id, reference)
        };
        Ok(Self {
            id,
            space: space.to_owned(),
            session: sid.to_owned(),
            reference,
            copy,
            tool,
            state: None,
            submitted: None,
            last_tool: None,
            created: 0,
        })
    }

    fn row(&self) -> Value {
        let delivered = self.state.as_deref() == Some("completed");
        let mut row = json!({"id":self.id,"space":self.space,"session":self.session,"goal":self.copy.goal,
            "answer":self.copy.answer,"action":self.tool.action,"title":self.tool.title,
            "hash":sha256(self.copy.answer.as_bytes()),"delivered":delivered});
        if let Some(state) = self.state.as_deref().filter(|_| !delivered) {
            row["blocked"] = json!(true);
            row["interruption"] = json!(match state {
                "cancelled" => "cancelled",
                "failed" => "failed",
                "blocked" => "declined",
                _ => "interrupted",
            });
            if let Some(action) = &self.last_tool {
                row["lastTool"] = json!(action);
            }
        }
        row
    }

    fn draft(&self, _owner: &str, sources: Vec<Source>) -> Draft {
        let mode = match self.tool.action.as_str() {
            "checklist" | "report" => "work",
            _ => "coding",
        };
        Draft {
            bindings: vec![],
            knowledge: vec![],
            delivery: None,
            policy: None,
            executor: None,
            generation: None,
            id: self.id.clone(),
            space: self.space.clone(),
            session: self.session.clone(),
            revision: 1,
            mode: mode.to_owned(),
            action: self.tool.action.clone(),
            goal: self.copy.goal.clone(),
            sources,
        }
    }

    fn binding(&self, owner: &str, draft: &Draft) -> Result<(String, String)> {
        let prompt = planned_criterion(draft, Some(&self.tool))?;
        let expected = record::preview_digest(owner, draft, &prompt, Some(&self.reference));
        Ok((prompt, expected))
    }
}

fn load(db: &Connection, owner: &str, space: &str, id: Option<&str>) -> Result<Vec<Plan>> {
    load_batch(db, owner, Some(space), id)
}

fn load_batch(
    db: &Connection,
    owner: &str,
    selected: Option<&str>,
    id: Option<&str>,
) -> Result<Vec<Plan>> {
    // A pending intent is deliberately distinct from a newly saved answer.
    // Missing or invalid grants never turn an existing task into a fresh intent.
    let mut stmt = db
        .prepare(
            "SELECT m.message_id,m.turn_id,m.operation_id,json_extract(m.body_json,'$.origin'),
                json_extract(m.body_json,'$.goal'),m.plan_json,t.state,t.submit_hash,
                json_extract(t.grant_json,'$.plan_ref'),
                CASE WHEN t.state <> 'completed' THEN (
                    SELECT j.tool_name FROM tool_journal j
                    WHERE j.owner_id=t.owner_id AND j.space_id=t.space_id AND j.task_id=t.task_id
                      AND j.state='completed' AND j.tool_version='project_loop_v1'
                      AND j.tool_name IN ('inspect','measure','dedupe','prepare','verify')
                    ORDER BY j.step DESC LIMIT 1
                ) END,m.session_id,m.space_id,m.scope_json,m.created_at_ms
         FROM messages m LEFT JOIN tasks t
           ON t.owner_id=m.owner_id AND t.space_id=m.space_id AND t.task_id=m.turn_id
         WHERE m.owner_id=?1 AND (?2 IS NULL OR m.space_id=?2)
           AND EXISTS (SELECT 1 FROM visible_sessions v WHERE v.owner_id=m.owner_id
              AND v.space_id=m.space_id AND v.session_id=m.session_id)
           AND (t.task_id IS NULL OR t.session_id=m.session_id)
           AND m.privacy_mode='local_only' AND m.role='assistant' AND m.revision=1
           AND m.deleted_at_ms IS NULL AND m.operation_id GLOB 'plan:*'
           AND (?3 IS NULL OR m.operation_id='plan:'||?3) ORDER BY m.created_at_ms DESC,m.ordinal DESC",
        )
        .map_err(db_error)?;
    let mut rows = stmt.query(params![owner, selected, id]).map_err(db_error)?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next().map_err(db_error)? {
        let field = |i: usize| row.get::<_, String>(i).map_err(|_| DENIED);
        let space = field(11)?;
        if field(12)? != scope(owner, &space, json!([])).to_string() {
            continue;
        }
        let copy = PlanCopy {
            origin: field(3)?,
            goal: field(4)?,
            answer: field(5)?,
        };
        let mut plan = Plan::new(owner, &space, &field(10)?, copy).map_err(|_| DENIED)?;
        plan.created = row.get(13).map_err(db_error)?;
        plan.state = row.get(6).map_err(db_error)?;
        plan.submitted = row.get(7).map_err(db_error)?;
        plan.last_tool = row.get(9).map_err(db_error)?;
        if field(0)? != plan.reference
            || field(1)? != plan.id
            || field(2)? != format!("plan:{}", plan.id)
            || (plan.state.is_some() && (plan.submitted.is_none() || field(8)? != plan.reference))
        {
            return Err(DENIED);
        }
        entries.push(plan)
    }
    Ok(entries)
}

pub(super) struct Saved {
    pub id: String,
    pub space: String,
    pub session: String,
    pub reference: String,
    pub submitted: Option<String>,
    pub goal: String,
    pub action: String,
    pub created: i64,
}

pub(super) fn saved(db: &Connection, owner: &str, space: Option<&str>) -> Result<Vec<Saved>> {
    Ok(load_batch(db, owner, space, None)?
        .into_iter()
        .map(|p| Saved {
            id: p.id,
            space: p.space,
            session: p.session,
            reference: p.reference,
            submitted: p.submitted,
            goal: p.copy.goal,
            action: p.tool.action,
            created: p.created,
        })
        .collect())
}

pub(super) fn list(db: &Connection, owner: &str, space: &str) -> Result<Vec<Value>> {
    Ok(load(db, owner, space, None)?
        .into_iter()
        .map(|p| p.row())
        .collect())
}

pub(super) fn run_references(
    db: &Connection,
    owner: &str,
    space: &str,
) -> Result<std::collections::HashSet<(String, String, String)>> {
    Ok(load(db, owner, space, None)?
        .into_iter()
        .filter(|p| p.submitted.is_some())
        .map(|p| (p.id, p.session, p.reference))
        .collect())
}

pub(super) fn matches(
    db: &Connection,
    owner: &str,
    space: &str,
    sid: &str,
    id: &str,
    expected: Option<&str>,
) -> Result<bool> {
    let Some(reference) = expected else {
        return Ok(!reserved(db, owner, id)?);
    };
    Ok(load(db, owner, space, Some(id))?
        .iter()
        .any(|p| p.reference == reference && p.session == sid))
}
pub(super) fn belongs(
    db: &Connection,
    owner: &str,
    space: &str,
    sid: &str,
    id: &str,
) -> Result<bool> {
    Ok(get(db, owner, space, id)?.session == sid)
}

fn get(db: &Connection, owner: &str, space: &str, id: &str) -> Result<Plan> {
    load(db, owner, space, Some(id))?.pop().ok_or(DENIED)
}

pub(super) fn for_detail(db: &Connection, owner: &str, d: &Draft, key: &str) -> Result<Value> {
    let p = get(db, owner, &d.space, &d.id)?;
    if p.reference != key
        || p.session != d.session
        || p.copy.goal != d.goal
        || p.tool.action != d.action
        || p.state.as_deref() != Some("completed")
    {
        return Err(DENIED);
    }
    Ok(p.row())
}

impl Store {
    // Opaque snapshot for the trusted host. Never send project data to the model.
    pub fn planning_permit(&mut self) -> Result<Value> {
        self.planning_permit_for(None, None)
    }
    pub fn planning_permit_for(&mut self, space: Option<&str>, sid: Option<&str>) -> Result<Value> {
        let owner = &self.owner;
        let tx = self.db.transaction().map_err(db_error)?;
        let (space, id) = cloud::target(&tx, owner, space, sid)?;
        Ok(json!(cloud::permit(&tx, owner, &space, &id)?))
    }

    pub fn save_plan(&mut self, copy: PlanCopy) -> Result<Value> {
        self.save_plan_for(copy, None, None)
    }
    pub fn save_plan_for(
        &mut self,
        copy: PlanCopy,
        space: Option<&str>,
        sid: Option<&str>,
    ) -> Result<Value> {
        let owner = &self.owner;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let (space, sid) = cloud::target(&tx, owner, space, sid)?;
        let plan = Plan::new(owner, &space, &sid, copy)?;
        if reserved(&tx, owner, &plan.id)? {
            let old = get(&tx, owner, &space, &plan.id)?;
            return if old.copy == plan.copy {
                Ok(old.row())
            } else {
                Err(CONFLICT)
            };
        }
        let occupied: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM tasks WHERE owner_id=? AND task_id=?)",
                params![owner, plan.id],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        if occupied {
            return Err(CONFLICT);
        }
        let body = json!({"goal":plan.copy.goal,"origin":plan.copy.origin});
        tx.execute(
            "INSERT INTO messages(owner_id,space_id,session_id,message_id,turn_id,ordinal,role,
               body_json,plan_json,privacy_mode,scope_json,operation_id,origin_device_id)
             VALUES(?1,?2,?3,?4,?5,(SELECT coalesce(max(ordinal),0)+1 FROM messages
               WHERE owner_id=?1 AND space_id=?2 AND session_id=?3),'assistant',?6,?7,'local_only',?8,'plan:'||?5,?9)",
            params![owner,space,sid,plan.reference,plan.id,body.to_string(),
                plan.copy.answer,scope(owner,&space,json!([])).to_string(),digest(&(owner,"device"))]
        ).map_err(db_error)?;
        event(
            &tx,
            owner,
            &space,
            None,
            "plan.saved",
            json!({"plan_id":plan.id,"revision":1}),
        )?;
        let saved = get(&tx, owner, &space, &plan.id)?.row();
        tx.commit().map_err(db_error)?;
        Ok(saved)
    }

    pub fn preview_plan(&self, space: &str, id: &str, sources: Vec<Source>) -> Result<Value> {
        let tx = self.db.unchecked_transaction().map_err(db_error)?;
        let plan = get(&tx, &self.owner, space, id)?;
        match plan.state.as_deref() {
            Some("completed") => return Err(CONFLICT),
            Some(_) => return Err(BLOCKED),
            None => (),
        }
        let mut d = plan.draft(&self.owner, sources);
        d.policy = Some(context::plan_revision(&tx, &self.owner, space)?);
        authorized(&tx, &self.owner, &d)?;
        let (prompt, binding) = plan.binding(&self.owner, &d)?;
        tx.commit().map_err(db_error)?;
        Ok(json!({"digest":binding,"criterion":prompt}))
    }

    pub fn submit_plan(
        &mut self,
        space: &str,
        id: &str,
        sources: Vec<Source>,
        expected: &str,
    ) -> Result<Value> {
        let owner = &self.owner;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let plan = get(&tx, owner, space, id)?;
        let mut d = plan.draft(owner, sources);
        // A receipt lookup uses the frozen policy, even if today's settings
        // would not allow another execution. Legacy drafts have no policy.
        d.policy = if plan.submitted.is_some() {
            tx.query_row("SELECT json_extract(m.body_json,'$.policy') FROM tasks t JOIN messages m
                USING(owner_id,space_id,session_id) WHERE t.owner_id=? AND t.space_id=? AND t.task_id=?
                AND m.message_id=json_extract(t.grant_json,'$.input') AND m.turn_id=t.task_id AND m.role='human'
                AND m.deleted_at_ms IS NULL AND m.privacy_mode='local_only'",
                [owner,space,id],|r|r.get(0)).optional().map_err(db_error)?.ok_or(DENIED)?
        } else {
            Some(context::plan_revision(&tx, owner, space)?)
        };
        let (prompt, binding) = plan.binding(owner, &d)?;
        if let Some(prior) = &plan.submitted {
            if prior != expected || prior != &binding {
                return Err(CONFLICT);
            }
            return if plan.state.as_deref() == Some("completed") {
                record::read(&tx, owner, space, id)
            } else {
                Err(BLOCKED)
            };
        }
        if expected != binding {
            return Err(STALE);
        }
        authorized(&tx, owner, &d)?;
        record::prepare(&tx, owner, &d, &prompt, expected, Some(&plan.reference))?;
        event(
            &tx,
            owner,
            space,
            Some(id),
            "plan.authorized",
            json!({"task_id":id,"revision":1,"binding":binding,"policy":d.policy,
                "run":run_id(owner,&d,&binding,"plan.authorized")}),
        )?;
        if let Some(a) = self.authority.as_ref() {
            let key = a
                .key(
                    owner,
                    space,
                    id,
                    id,
                    &run_id(owner, &d, &binding, "plan.authorized"),
                )
                .session(&d.session);
            let lease = a.acquire(&key, d.policy.unwrap_or(1) as u64, 0, None, || {
                tx.commit().map_err(db_error)
            })?;
            // Synchronous one-step plans have no follow-up claim to renew.
            a.release(&lease.run_ref, lease.control_epoch)?;
        } else {
            tx.commit().map_err(db_error)?;
        }

        // The operation is now consumed. Never redispatch after a crash or
        // lost reply, even if no deliverable is visible on the next open.
        let output = (self.executors.produce)(&d, Some(&plan.tool));
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let current = get(&tx, owner, space, id)?;
        if current.reference != plan.reference
            || current.state.as_deref() != Some("running")
            || current.submitted.as_deref() != Some(expected)
        {
            return Err(DENIED);
        }
        let out = match output.and_then(|out| {
            authorized(&tx, owner, &d)?;
            Ok(out)
        }) {
            Ok(value) => value,
            Err(error) => {
                tx.execute(
                    "UPDATE tasks SET state='failed' WHERE owner_id=? AND space_id=? AND task_id=?",
                    params![owner, space, id],
                )
                .map_err(db_error)?;
                event(
                    &tx,
                    owner,
                    space,
                    Some(id),
                    "plan.failed",
                    json!({"task_id":id,"error":error}),
                )?;
                tx.commit().map_err(db_error)?;
                return Err(error);
            }
        };
        record::finish(&tx, owner, &d, expected, Some(&plan.reference), out)?;
        let result = record::read(&tx, owner, space, id)?;
        tx.commit().map_err(db_error)?;
        Ok(result)
    }
}
