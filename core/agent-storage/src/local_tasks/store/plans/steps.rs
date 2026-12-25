//! One foreground run owns the snapshots and the only in-memory candidate.
//! Each tool is a pure function of these inputs. The model-facing projection
//! has no path, title, text, hash, arbitrary argument, or decision authority.
use super::*;
use crate::local_tasks::authority::{Background, ExecutionAuthority, RunKey};
use crate::local_tasks::Output;
use serde::Serialize;
use std::collections::HashSet;

const VERIFY: &str = "ERR_RESULT_INVALID";

#[derive(Serialize)]
struct Fact {
    action: &'static str,
    count: usize,
    extra: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    index: Option<usize>,
}

pub(in crate::local_tasks::store) struct Run {
    execution: Option<(ExecutionAuthority, RunKey)>,
    lifetime: events::Lifetime,
    dispatch: Option<String>,
    started: std::time::Instant,
    plan: Plan,
    draft: Draft,
    binding: String,
    facts: Vec<Fact>,
    // One original source index per distinct body, in first-occurrence order.
    representatives: Vec<usize>,
    candidate: Option<(Output, String)>,
}

pub(in crate::local_tasks::store) struct PlanRun {
    pub space: String,
    pub id: String,
    pub binding: String,
    pub step: i64,
    pub flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl PlanRun {
    pub(in crate::local_tasks::store) fn waiting(
        &self,
        db: &Connection,
        owner: &str,
    ) -> Result<bool> {
        let key = digest(&("model_call", owner, &self.binding, self.step));
        db.query_row(
            Run::RECEIPT,
            params![owner, self.space, self.id, self.binding, key, self.step],
            |r| r.get(0),
        )
        .map_err(db_error)
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        // Compatibility callers have no personal host to release the lease.
        if let Some((authority, key)) = &self.execution {
            authority.release_key(key);
        }
    }
}

impl Run {
    fn check_issuer(&self, caller: Option<&ExecutionAuthority>) -> Result<()> {
        if let Some((issuer, _)) = &self.execution {
            if !caller.is_some_and(|a| a.same_issuer(issuer)) {
                return Err(crate::local_tasks::authority::RELEASED);
            }
        }
        Ok(())
    }

    fn preflight(&self) -> Result<()> {
        if let Some((issuer, key)) = &self.execution {
            issuer.authorize(key, || Ok(()))?;
        }
        Ok(())
    }

    fn commit_claim(&self, tx: rusqlite::Transaction<'_>, charge: bool) -> Result<()> {
        let commit = || tx.commit().map_err(db_error);
        match &self.execution {
            Some((a, key)) if charge => a.charge(key, commit),
            Some((a, key)) => a.authorize(key, commit),
            None => commit(),
        }
    }
    pub(in crate::local_tasks::store) fn lifetime(
        &self,
        space: &str,
    ) -> Option<std::sync::Arc<std::sync::atomic::AtomicBool>> {
        (self.draft.space == space).then(|| self.lifetime.flag())
    }
    pub(in crate::local_tasks::store) fn owns(&self, space: &str, id: &str) -> bool {
        self.draft.space == space && self.draft.id == id
    }

    pub(in crate::local_tasks::store) fn dispatch_check(
        &self,
        db: &Connection,
        owner: &str,
        id: &str,
        release: bool,
    ) -> Result<()> {
        if self.dispatch.as_deref() != Some(id)
            || plans::production(db, owner, &self.draft, &self.binding)?.as_deref() != Some(id)
        {
            return Err(STALE);
        }
        record::authorize(db, owner, &self.draft, Some(&self.plan.reference))?;
        if release {
            authorized(db, owner, &self.draft)?;
            if self.started.elapsed().as_secs() >= 600 || self.facts.len() >= 6 {
                return Err(STALE);
            }
        }
        Ok(())
    }

    // A display hint only. Never settle the journal or relax the dispatch gate.
    // Any other unresolved effect (including a child callback) wins.
    pub(in crate::local_tasks::store) fn observation(&self) -> PlanRun {
        PlanRun {
            space: self.draft.space.clone(),
            id: self.draft.id.clone(),
            binding: self.binding.clone(),
            step: self.facts.len() as i64 + 1,
            flag: self.lifetime.flag(),
        }
    }

    pub(in crate::local_tasks::store) fn waiting_for_receipt(
        &self,
        db: &Connection,
        owner: &str,
    ) -> bool {
        self.observation().waiting(db, owner).unwrap_or(false)
    }

    const RECEIPT: &'static str =
            "SELECT count(*)=1 AND coalesce(max(t.task_id=?3 AND t.state='running' AND t.outcome='pending'
             AND t.submit_hash=?4 AND j.execution_id=?5 AND j.state='dispatched'
             AND j.tool_name='model' AND j.tool_version='project_loop_call_v1'
             AND j.step=?6 AND j.parent_execution_id IS NULL
             AND json_extract(t.budget_json,'$.attempts.'||?6)=?5),0)
             FROM tasks t JOIN tool_journal j USING(owner_id,space_id,task_id)
             WHERE t.owner_id=?1 AND t.root_space_id=?2 AND t.root_task_id=?3
               AND (j.state IN ('dispatched','suspended','needs_review','partial')
                 OR (j.parent_execution_id IS NOT NULL AND j.state IN ('planned','pending_approval')))";
    fn fact(&self, action: &str) -> Option<&Fact> {
        self.facts.iter().find(|f| f.action == action)
    }

    fn allowed(&self) -> Vec<&'static str> {
        if self.fact("verify").is_some() {
            return vec!["finish", "stop"];
        }
        let Some(inspected) = self.fact("inspect") else {
            return vec!["inspect", "stop"];
        };
        let mut actions = Vec::new();
        if self.fact("measure").is_none() {
            actions.push("measure");
        }
        if inspected.extra > 0 && self.fact("dedupe").is_none() {
            actions.push("dedupe");
        }
        actions.push(if self.candidate.is_some() {
            "verify"
        } else {
            "prepare"
        });
        actions.push("stop");
        actions
    }

    fn progress(&self) -> Value {
        json!({"allowed":self.allowed(),"facts":self.facts})
    }

    fn units(&self) -> usize {
        self.draft.sources.len() + self.plan.tool.items.len()
    }

    fn body_index(&self, source: &Source) -> Result<usize> {
        self.representatives
            .iter()
            .position(|&i| self.draft.sources[i].text == source.text)
            .ok_or(VERIFY)
    }

    fn prepare(&self, executors: Executors, amendment: Option<&Fact>) -> Result<Output> {
        let option = |name| {
            self.fact(name)
                .or_else(|| amendment.filter(|f| f.action == name))
        };
        let mut effective = self.draft.clone();
        effective.sources = self
            .representatives
            .iter()
            .map(|&i| self.draft.sources[i].clone())
            .collect();
        let mut out = (executors.produce)(&effective, Some(&self.plan.tool))?;
        if let Some(group) = option("dedupe") {
            out.output.push_str("\n## 原始资料对应表\n\n");
            for (i, s) in self.draft.sources.iter().enumerate() {
                let number = self.body_index(s)? + 1;
                out.output
                    .push_str(&format!("- {}. {} · v1 → 正文 #{number}\n", i + 1, s.name));
            }
            out.evidence.push_str(&format!(
                " 按相同内容合并 {} 份，保留全部 {} 份资料的版本对应关系。",
                group.extra,
                self.units()
            ));
        }
        if let Some(m) = option("measure") {
            let unit = if self.draft.action == "checklist" {
                "项"
            } else {
                "行"
            };
            let selected = m
                .index
                .map_or_else(|| "原始输入".to_owned(), |n| format!("原始输入第 {n} 份"));
            let summary = format!("{selected}共 {} {unit}，{} 个字符。", m.count, m.extra);
            if self.draft.action != "patch" {
                out.output
                    .push_str(&format!("\n## 输入统计\n\n{summary}\n"));
            }
            out.evidence.push(' ');
            out.evidence.push_str(&summary);
        }
        if out.output.len() > 512 * 1024 {
            return Err("ERR_RESULT_LIMIT");
        }
        Ok(out)
    }

    // The kernel already requires complete coverage of the effective inputs.
    // Check the actual candidate and its mapping back to every original input.
    fn verify(&self) -> Result<usize> {
        let (out, hash) = self.candidate.as_ref().ok_or(VERIFY)?;
        if sha256(out.output.as_bytes()) != *hash {
            return Err(VERIFY);
        }
        let valid = match self.draft.action.as_str() {
            "checklist" => out
                .output
                .lines()
                .filter_map(|s| s.strip_prefix("- [ ] "))
                .eq(self.plan.tool.items.iter().map(String::as_str)),
            "report" | "review" => {
                let sections = self.representatives.iter().enumerate().all(|(i, &index)| {
                    let name = &self.draft.sources[index].name;
                    let n = i + 1;
                    let heading = if self.draft.action == "report" {
                        format!("## {n}. {name} · v1 · #{n}")
                    } else {
                        format!("## {name} · v1 · #{n}")
                    };
                    out.output.lines().any(|line| line == heading)
                });
                sections
                    && (self.fact("dedupe").is_none()
                        || self.draft.sources.iter().enumerate().all(|(i, s)| {
                            self.body_index(s).is_ok_and(|index| {
                                out.output.contains(&format!(
                                    "- {}. {} · v1 → 正文 #{}\n",
                                    i + 1,
                                    s.name,
                                    index + 1
                                ))
                            })
                        }))
            }
            "patch" => {
                let name = &self.draft.sources[0].name;
                let tab = if name.contains(' ') { "\t" } else { "" };
                out.output
                    .starts_with(&format!("--- a/{name}{tab}\n+++ b/{name}{tab}\n@@ -"))
                    && out
                        .output
                        .lines()
                        .skip(3)
                        .any(|s| s.starts_with(['+', '-']))
            }
            _ => false,
        };
        valid.then(|| self.units()).ok_or(VERIFY)
    }

    fn execute(
        &mut self,
        executors: Executors,
        action: &'static str,
        index: Option<usize>,
    ) -> Result<Fact> {
        let sources = &self.draft.sources;
        let (count, extra) = match action {
            "inspect" => {
                let unique = sources.iter().map(|s| &s.text).collect::<HashSet<_>>();
                (self.units(), sources.len() - unique.len())
            }
            "measure" if index.is_some() => {
                let text = &sources
                    .get(index.and_then(|n| n.checked_sub(1)).ok_or(INVALID)?)
                    .ok_or(INVALID)?
                    .text;
                (text.lines().count(), text.chars().count())
            }
            "measure" => {
                let items = &self.plan.tool.items;
                let lines = items.len()
                    + sources
                        .iter()
                        .map(|s| s.text.lines().count())
                        .sum::<usize>();
                let chars = items
                    .iter()
                    .chain(sources.iter().map(|s| &s.text))
                    .map(|s| s.chars().count())
                    .sum();
                (lines, chars)
            }
            "dedupe" => {
                let mut seen = HashSet::new();
                self.representatives
                    .retain(|&i| seen.insert(&sources[i].text));
                let n = self.representatives.len();
                (n, sources.len() - n)
            }
            "prepare" => {
                let out = self.prepare(executors, None)?;
                let size = (out.output.lines().count(), out.output.chars().count());
                let hash = sha256(out.output.as_bytes());
                self.candidate = Some((out, hash));
                size
            }
            "verify" => (self.verify()?, self.units()),
            _ => return Err(INVALID),
        };
        let fact = Fact {
            action,
            count,
            extra,
            index,
        };
        if self.candidate.is_some() && matches!(action, "measure" | "dedupe") {
            // The planner may revise a candidate after seeing its size. Rebuild
            // only in memory from the frozen inputs, never by editing the output
            // as text. Only the revised version can go through verify and finish.
            let out = self.prepare(executors, Some(&fact))?;
            let hash = sha256(out.output.as_bytes());
            self.candidate = Some((out, hash));
        }
        Ok(fact)
    }

    fn delivery(&mut self) -> Result<Output> {
        let (mut out, hash) = self.candidate.take().ok_or(VERIFY)?;
        if self.fact("verify").is_none() || sha256(out.output.as_bytes()) != hash {
            return Err(VERIFY);
        }
        let mut steps = Vec::new();
        for f in &self.facts {
            steps.push(match f.action {
                "inspect" => format!("检查输入（{} 份或项，重复 {}）", f.count, f.extra),
                "measure" => "统计规模".into(),
                "dedupe" => "归并正文".into(),
                "prepare" => format!("生成候选（{} 行，{} 字符）", f.count, f.extra),
                "verify" => format!("核对结构和覆盖（{}/{}）", f.count, f.extra),
                _ => return Err(INVALID),
            });
        }
        out.evidence.push_str(&format!(
            " ChatGPT 决策顺序为{} → 提交验收。",
            steps.join(" → ")
        ));
        Ok(out)
    }

    // The run itself was committed before the first decision. No external
    // effects occur here. Journal the chosen action in the same transaction
    // as any local change, before returning even a scalar to the caller.
    fn journal(
        &self,
        db: &Connection,
        owner: &str,
        action: &str,
        result: Value,
        state: &str,
    ) -> Result<()> {
        let step = self.facts.len() + 1;
        let id = digest(&("project_loop_v1", owner, &self.binding, step));
        let mut req = json!({"action":action,"step":step,"binding":self.binding});
        if let Some(index) = result.get("index") {
            req["index"] = index.clone();
        }
        db.execute(
            "INSERT INTO tool_journal(execution_id,owner_id,space_id,task_id,session_id,turn_id,
                step,tool_call_id,tool_name,tool_version,request_json,request_hash,policy_revision,
                idempotency_key,state,result_json,result_hash,privacy_mode,scope_json)
             SELECT ?1,owner_id,space_id,task_id,session_id,task_id,?2,?1,?3,'project_loop_v1',?4,?5,
                1,?1,?6,?7,?8,'local_only',scope_json FROM tasks
             WHERE owner_id=?9 AND space_id=?10 AND task_id=?11 AND submit_hash=?12",
            params![id,step,action,req.to_string(),digest(&req),state,result.to_string(),digest(&result),
                    owner,self.draft.space,self.draft.id,self.binding]
        ).map_err(db_error).and_then(|n| if n==1 {Ok(())} else {Err(STALE)})
    }
}

impl Store {
    pub fn controlled_plan(&self) -> bool {
        self.active.as_ref().is_some_and(|r| r.dispatch.is_some())
    }
    pub fn loop_source(&mut self, space: &str, id: &str) -> Result<Value> {
        if self.active.is_some() {
            return Err(BLOCKED);
        }
        self.loop_ref = None;
        let tx = self.db.unchecked_transaction().map_err(db_error)?;
        let p = get(&tx, &self.owner, space, id)?;
        if p.state.is_some() {
            return Err(BLOCKED);
        }
        let mut draft = p.draft(&self.owner, vec![]);
        draft.policy = Some(context::plan_revision(&tx, &self.owner, space)?);
        authorized(&tx, &self.owner, &draft)?;
        self.loop_ref = Some(digest(&(&p.reference, draft.policy)));
        Ok(json!({"origin":p.copy.origin,"hash":sha256(p.copy.answer.as_bytes())}))
    }

    pub fn loop_start(&mut self, space: &str, id: &str, sources: Vec<Source>) -> Result<Value> {
        self.start_loop(space, id, sources, false)
    }

    pub fn start_loop(
        &mut self,
        space: &str,
        id: &str,
        sources: Vec<Source>,
        controlled: bool,
    ) -> Result<Value> {
        let authority = self.authority.clone();
        let mut progress =
            self.start_loop_bound(space, id, sources, controlled, authority, None)?;
        if let Some((issuer, key)) = self.active.as_ref().and_then(|run| run.execution.as_ref()) {
            if let Some(lease) = issuer.lease(key) {
                progress["foreground"] = json!(lease);
            }
        }
        Ok(progress)
    }

    // Only the private plan host supplies this capability. A serialized
    // "controlled" flag can never create a background grant.
    pub fn start_background_loop(
        &mut self,
        space: &str,
        id: &str,
        sources: Vec<Source>,
        controlled: bool,
        authority: ExecutionAuthority,
        background: Background,
    ) -> Result<(Value, Option<String>)> {
        let progress = self.start_loop_bound(
            space,
            id,
            sources,
            controlled,
            Some(authority),
            Some(background),
        )?;
        let run = self.active.as_ref().and_then(|r| r.dispatch.clone());
        Ok((progress, run))
    }

    fn start_loop_bound(
        &mut self,
        space: &str,
        id: &str,
        sources: Vec<Source>,
        controlled: bool,
        authority: Option<ExecutionAuthority>,
        background: Option<Background>,
    ) -> Result<Value> {
        if self.active.is_some() {
            return Err(BLOCKED);
        }
        let challenge = self.loop_ref.take().ok_or(DENIED)?;
        let owner = &self.owner;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let plan = get(&tx, owner, space, id)?;
        let reference = plan.reference.clone();
        let mut draft = plan.draft(owner, sources);
        if background
            .as_ref()
            .is_some_and(|b| b.id != id || b.session != draft.session || b.remaining != 6)
        {
            return Err(DENIED);
        }
        draft.policy = Some(context::plan_revision(&tx, owner, space)?);
        if challenge != digest(&(&reference, draft.policy)) {
            return Err(STALE);
        }
        if plan.state.is_some() {
            return Err(BLOCKED);
        }
        authorized(&tx, owner, &draft)?;
        let mut prompt = planned_criterion(&draft, Some(&plan.tool))?;
        prompt.push_str(" 多步执行需核对候选结构和输入覆盖，可附输入统计。");
        if matches!(draft.action.as_str(), "report" | "review") {
            prompt.push_str(" 相同正文可合并处理，须保留每份资料与正文的对应关系。");
        }
        let binding = record::preview_digest(owner, &draft, &prompt, Some(&reference));
        record::prepare(&tx, owner, &draft, &prompt, &binding, Some(&reference))?;
        event(
            &tx,
            owner,
            space,
            Some(id),
            "loop.started",
            json!({"task_id":id,"max_steps":6,"binding":binding,"policy":draft.policy,
                "run":run_id(owner,&draft,&binding,"loop.started")}),
        )?;
        let run_id = run_id(owner, &draft, &binding, "loop.started");
        let dispatch = controlled.then(|| run_id.clone());
        if let Some(key) = &dispatch {
            dispatch::register(&tx, owner, &draft, key, "loop")?
        }
        let execution = if let Some(authority) = authority {
            let key = authority
                .key(owner, space, id, id, &run_id)
                .session(&draft.session);
            let revision = u64::try_from(draft.policy.ok_or(STALE)?).map_err(|_| STALE)?;
            authority.acquire(&key, revision, u64::from(controlled), background, || {
                tx.commit().map_err(db_error)
            })?;
            Some((authority, key))
        } else {
            tx.commit().map_err(db_error)?;
            None
        };

        let run = Run {
            execution,
            dispatch,
            started: std::time::Instant::now(),
            lifetime: events::Lifetime::default(),
            plan,
            representatives: (0..draft.sources.len()).collect(),
            draft,
            binding,
            facts: vec![],
            candidate: None,
        };
        let progress = run.progress();
        if let Some((issuer, _)) = &run.execution {
            self.authority = Some(issuer.clone());
        }
        self.active = Some(run);
        Ok(progress)
    }

    // Keep external request accounting separate from the local decision and its tool step.
    // Only this connection's original, live capability may acknowledge a pending call.
    pub fn mark_loop(
        &mut self,
        space: &str,
        id: &str,
        stage: &str,
        step: Option<i64>,
    ) -> Result<Value> {
        let run = self.active.as_ref().ok_or(BLOCKED)?;
        run.check_issuer(self.authority.as_ref())?;
        if run.draft.space != space || run.draft.id != id {
            return Err(DENIED);
        }
        let owner = &self.owner;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        if matches!(stage, "request" | "sending") {
            run.preflight()?;
        }
        if let Some(key) = &run.dispatch {
            match stage {
                "pause" | "resume" => return Err(DENIED),
                "request" | "sending" => {
                    if run.started.elapsed().as_secs() >= 600 {
                        return Err(STALE);
                    }
                    dispatch::ready(&tx, key)?;
                    if stage == "sending" {
                        if !run.waiting_for_receipt(&tx, owner) {
                            return Err(STALE);
                        }
                        run.dispatch_check(&tx, owner, key, true)?;
                        run.commit_claim(tx, false)?;
                        return Ok(json!(true));
                    }
                }
                _ => {}
            }
        }
        if matches!(stage, "pause" | "resume") {
            if stage == "resume" {
                authorized(&tx, owner, &run.draft)?;
                record::authorize(&tx, owner, &run.draft, Some(&run.plan.reference))?;
            }
            let sql = if stage == "pause" {
                "UPDATE tasks SET grant_json=json_set(grant_json,'$.hold','loop') WHERE owner_id=? AND space_id=? AND task_id=? AND state='running'"
            } else {
                "UPDATE tasks SET grant_json=json_remove(grant_json,'$.hold') WHERE owner_id=? AND space_id=? AND task_id=? AND state='running'"
            };
            if tx.execute(sql, [owner, space, id]).map_err(db_error)? != 1 {
                return Err(STALE);
            }
        } else {
            let step = step
                .filter(|n| *n == run.facts.len() as i64 + 1 && *n <= 6)
                .ok_or(STALE)?;
            let token = digest(&("model_call", owner, &run.binding, step));
            if stage == "request" {
                authorized(&tx, owner, &run.draft)?;
                record::authorize(&tx, owner, &run.draft, Some(&run.plan.reference))?;
                let req = json!({"binding":run.binding,"step":step});
                if tx.execute("UPDATE tasks SET budget_json=json_set(budget_json,'$.max_model_attempts',6,'$.attempts.'||?4,?5)
                    WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND state='running'
                    AND json_extract(grant_json,'$.hold') IS NULL AND json_extract(budget_json,'$.attempts.'||?4) IS NULL",
                    params![owner,space,id,step,token]).map_err(db_error)?!=1{return Err(STALE)}
                if tx.execute("INSERT INTO tool_journal(execution_id,owner_id,space_id,task_id,session_id,turn_id,
                    step,tool_call_id,tool_name,tool_version,request_json,request_hash,policy_revision,idempotency_key,state,privacy_mode,scope_json)
                    SELECT ?1,owner_id,space_id,task_id,session_id,task_id,?2,?1,'model','project_loop_call_v1',?3,?4,1,?1,
                    'dispatched','local_only',scope_json FROM tasks WHERE owner_id=?5 AND space_id=?6 AND task_id=?7 AND submit_hash=?8",
                    params![token,step,req.to_string(),digest(&req),owner,space,id,run.binding]).map_err(db_error)?!=1{return Err(STALE)}
            } else if matches!(stage, "completed" | "failed") {
                let result = json!({"state":stage});
                if tx.execute("UPDATE tool_journal SET state=?1,result_json=?2,result_hash=?3
                    WHERE execution_id=?4 AND state='dispatched' AND owner_id=?5 AND space_id=?6 AND task_id=?7",
                    params![stage,result.to_string(),digest(&result),token,owner,space,id]).map_err(db_error)?!=1{return Err(STALE)}
            } else {
                return Err(INVALID);
            }
        }
        // The pending dispatch key was consumed exactly once at "request".
        // Its matching result may settle after a disconnect or a revocation.
        if matches!(stage, "completed" | "failed") {
            tx.commit().map_err(db_error)?;
        } else {
            run.commit_claim(tx, stage == "request")?;
        }
        Ok(json!(true))
    }

    pub fn loop_step(
        &mut self,
        space: &str,
        id: &str,
        action: &str,
        reason: Option<&str>,
    ) -> Result<Value> {
        let active = self.active.as_ref().ok_or(BLOCKED)?;
        active.check_issuer(self.authority.as_ref())?;
        if active.draft.id != id || active.draft.space != space {
            return Err(DENIED);
        }
        let owner = &self.owner;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        // A second writer cannot pause or revoke the plan between checking its
        // permissions and publishing this step. Stop remains available on hold.
        if action != "stop" {
            if let Err(error) = active.preflight() {
                // No model receipt is outstanding here. A denied finish
                // cannot keep the single plan slot occupied indefinitely.
                self.active.take();
                return Err(error);
            }
            if let Some(key) = &active.dispatch {
                dispatch::ready(&tx, key)?;
            }
            authorized(&tx, owner, &active.draft)?;
            record::authorize(&tx, owner, &active.draft, Some(&active.plan.reference))?;
            let blocked: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM tasks t
                WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND (json_extract(grant_json,'$.hold') IS NOT NULL
                    OR EXISTS(SELECT 1 FROM unsettled_roots WHERE owner_id=?1 AND space_id=?2 AND task_id=?3)))",
                params![owner,space,id],|r|r.get(0)).map_err(db_error)?;
            if blocked {
                return Err(BLOCKED);
            }
        }
        // Once consumed, invalid replies or journal failures cannot grant a retry.
        let mut run = self.active.take().ok_or(BLOCKED)?;
        let current = get(&tx, owner, space, id)?;
        if current.reference != run.plan.reference
            || current.state.as_deref() != Some("running")
            || current.submitted.as_deref() != Some(&run.binding)
        {
            return Err(STALE);
        }
        // The only parameter is a one-based position in this exact frozen
        // source list. A model never supplies a file name, path or body.
        let (action, index) = match action.strip_prefix("measure:") {
            Some(s) if matches!(s.as_bytes(), [b'1'..=b'8']) => {
                let n = (s.as_bytes()[0] - b'0') as usize;
                if n > run.draft.sources.len() {
                    return Err(INVALID);
                }
                ("measure", Some(n))
            }
            Some(_) => return Err(INVALID),
            None => (action, None),
        };
        let allowed = run
            .allowed()
            .into_iter()
            .find(|a| *a == action)
            .ok_or(INVALID)?;
        if allowed != "stop" && reason.is_some() {
            return Err(INVALID);
        }
        let reply = match allowed {
            "stop" => {
                let (state, outcome) = match reason {
                    Some("failed") => ("failed", "pending"),
                    Some("declined") => ("blocked", "pending"),
                    None => ("cancelled", "cancelled"),
                    _ => return Err(INVALID),
                };
                tx.execute("UPDATE tasks SET state=?,outcome=?,grant_json=json_remove(grant_json,'$.hold') WHERE owner_id=? AND space_id=? AND task_id=?",
                    params![state,outcome,owner,space,id]).map_err(db_error)?;
                run.journal(&tx, owner, allowed, json!({"state":state}), "completed")?;
                event(
                    &tx,
                    owner,
                    space,
                    Some(id),
                    "loop.stopped",
                    json!({"task_id":id,"state":state}),
                )?;
                json!({"stopped":true})
            }
            "finish" => {
                let out = run.delivery()?;
                record::finish(
                    &tx,
                    owner,
                    &run.draft,
                    &run.binding,
                    Some(&run.plan.reference),
                    out,
                )?;
                let task = record::read(&tx, owner, space, id)?;
                run.journal(
                    &tx,
                    owner,
                    allowed,
                    json!({"hash":task["hash"]}),
                    "completed",
                )?;
                json!({"task":task})
            }
            _ => {
                let fact = match run.execute(self.executors, allowed, index) {
                    Ok(f) => f,
                    Err(code) => {
                        tx.execute("UPDATE tasks SET state='failed' WHERE owner_id=? AND space_id=? AND task_id=?",
                            params![owner,space,id]).map_err(db_error)?;
                        run.journal(&tx, owner, allowed, json!({"error":code}), "failed")?;
                        event(
                            &tx,
                            owner,
                            space,
                            Some(id),
                            "loop.failed",
                            json!({"task_id":id,"error":code}),
                        )?;
                        run.commit_claim(tx, false)?;
                        return Err(code);
                    }
                };
                run.journal(&tx, owner, allowed, json!(fact), "completed")?;
                run.facts.push(fact);
                run.commit_claim(tx, false)?;
                let progress = run.progress();
                self.active = Some(run);
                return Ok(progress);
            }
        };
        // In particular, losing a lease must not turn the kernel's cleanup
        // "stop" into a persistent cancellation of this task.
        run.commit_claim(tx, false)?;
        Ok(reply)
    }
}
