//! A saved answer has one identity for its lifetime, including after rejection.
//! Its fixed operation id reserves the future local task key. The immutable
//! plan message id additionally commits to the exact accepted version.
use super::*;
use crate::local_tasks::{
    execute::{planned_criterion, produce_planned, ToolPlan},
    PlanCopy, Source,
};
mod steps;
pub(super) use steps::Run;

const BLOCKED: &str = "ERR_PLAN_BLOCKED";

fn authorized(db: &Connection, owner: &str, d: &Draft) -> Result<()> {
    transition::enabled(db, owner, &d.space)?;
    context::check_plan(db, owner, d)?;
    if d.policy != Some(context::plan_revision(db, owner, &d.space)?) {
        return Err(STALE);
    }
    Ok(())
}

// One-shot personal channels cannot be resumed by the ordinary local scheduler.
// Bind their original authorization event to a single identifiable production run.
fn run_id(owner: &str, d: &Draft, binding: &str, kind: &str) -> String {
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
    reference: String,
    copy: PlanCopy,
    tool: ToolPlan,
    state: Option<String>,
    submitted: Option<String>,
    last_tool: Option<String>,
}

impl Plan {
    fn new(owner: &str, space: &str, copy: PlanCopy) -> Result<Self> {
        let tool = ToolPlan::parse(&copy)?;
        let id = digest(&("plan_v1", owner, space, &copy.origin))[..32].to_owned();
        let reference = digest(&("plan_v1", owner, space, &id, &copy, 1));
        Ok(Self {
            id,
            space: space.to_owned(),
            reference,
            copy,
            tool,
            state: None,
            submitted: None,
            last_tool: None,
        })
    }

    fn row(&self) -> Value {
        let delivered = self.state.as_deref() == Some("completed");
        let mut row = json!({"id":self.id,"space":self.space,"goal":self.copy.goal,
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

    fn draft(&self, owner: &str, sources: Vec<Source>) -> Draft {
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
            session: session(owner, &self.space),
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
                ) END
         FROM messages m LEFT JOIN tasks t
           ON t.owner_id=m.owner_id AND t.space_id=m.space_id AND t.task_id=m.turn_id
         WHERE m.owner_id=?1 AND m.space_id=?2 AND m.session_id=?3 AND m.scope_json=?4
           AND m.privacy_mode='local_only' AND m.role='assistant' AND m.revision=1
           AND m.deleted_at_ms IS NULL AND m.operation_id GLOB 'plan:*'
           AND (?5 IS NULL OR m.operation_id='plan:'||?5) ORDER BY m.ordinal DESC",
        )
        .map_err(db_error)?;
    let mut rows = stmt
        .query(params![
            owner,
            space,
            session(owner, space),
            scope(owner, space, json!([])).to_string(),
            id
        ])
        .map_err(db_error)?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next().map_err(db_error)? {
        let field = |i: usize| row.get::<_, String>(i).map_err(|_| DENIED);
        let copy = PlanCopy {
            origin: field(3)?,
            goal: field(4)?,
            answer: field(5)?,
        };
        let mut plan = Plan::new(owner, space, copy).map_err(|_| DENIED)?;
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

pub(super) fn list(db: &Connection, owner: &str, space: &str) -> Result<Vec<Value>> {
    Ok(load(db, owner, space, None)?
        .into_iter()
        .map(|p| p.row())
        .collect())
}

pub(super) fn completed_refs(
    db: &Connection,
    owner: &str,
    space: &str,
) -> Result<std::collections::HashMap<String, String>> {
    Ok(load(db, owner, space, None)?
        .into_iter()
        .filter(|p| p.state.as_deref() == Some("completed"))
        .map(|p| (p.id, p.reference))
        .collect())
}

fn get(db: &Connection, owner: &str, space: &str, id: &str) -> Result<Plan> {
    if home(db, owner)? != space {
        return Err(DENIED);
    }
    load(db, owner, space, Some(id))?.pop().ok_or(DENIED)
}

pub(super) fn for_detail(db: &Connection, owner: &str, d: &Draft, key: &str) -> Result<Value> {
    let p = get(db, owner, &d.space, &d.id)?;
    if p.reference != key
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
    pub(in crate::local_tasks) fn planning_permit(&mut self) -> Result<Value> {
        let owner = &self.owner;
        let tx = self.db.transaction().map_err(db_error)?;
        let space = home(&tx, owner)?;
        transition::enabled(&tx, owner, &space)?;
        let (_, generation) = transition::gate(&tx, owner, &space)?;
        let id = session(owner, &space);
        sessions::head(&tx, owner, &space, &id)?;
        let (revision, profile) = context::profile(&tx, owner, &space)?;
        if profile.no_model || !profile.required.is_empty() {
            return Err("ERR_PROJECT_RULE");
        }
        Ok(json!(digest(&(owner, space, id, revision, generation))))
    }

    pub(in crate::local_tasks) fn save_plan(&mut self, copy: PlanCopy) -> Result<Value> {
        let owner = &self.owner;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let space = home(&tx, owner)?;
        let plan = Plan::new(owner, &space, copy)?;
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
            params![owner,space,session(owner,&space),plan.reference,plan.id,body.to_string(),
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

    pub(in crate::local_tasks) fn preview_plan(
        &self,
        space: &str,
        id: &str,
        sources: Vec<Source>,
    ) -> Result<Value> {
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

    pub(in crate::local_tasks) fn submit_plan(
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
        tx.commit().map_err(db_error)?;

        // The operation is now consumed. Never redispatch after a crash or
        // lost reply, even if no deliverable is visible on the next open.
        let output = produce_planned(&d, Some(&plan.tool));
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
