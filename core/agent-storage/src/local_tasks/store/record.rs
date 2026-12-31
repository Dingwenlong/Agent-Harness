//! Frozen inputs, one-shot local result and independent human decision.
use super::*;
use crate::local_tasks::Output;

pub(super) fn preview_digest(owner: &str, d: &Draft, prompt: &str, plan: Option<&str>) -> String {
    // Preserve the preview.8 digest exactly for ordinary tasks.
    let binding = ("task_space_v1", owner, d, prompt, "local_only", 1);
    match plan {
        Some(reference) => digest(&(binding, reference)),
        None => digest(&binding),
    }
}

pub(super) fn authorize(db: &Connection, owner: &str, d: &Draft, plan: Option<&str>) -> Result<()> {
    let valid: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM local_spaces JOIN visible_sessions USING(owner_id,space_id,session_id)
         WHERE owner_id=? AND space_id=? AND session_id=? AND revision=?)",
            params![owner, d.space, d.session, d.revision],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if !valid || (plan.is_some() && !plans::matches(db, owner, &d.space, &d.session, &d.id, plan)?)
    {
        return Err(DENIED);
    }
    if plan.is_none() && plans::reserved(db, owner, &d.id)? {
        return Err(CONFLICT);
    }
    Ok(())
}

fn source(owner: &str, d: &Draft, plan: Option<&str>) -> (String, Value) {
    source_for(owner, &d.space, &d.id, plan)
}

pub(super) fn source_for(
    owner: &str,
    space: &str,
    id: &str,
    plan: Option<&str>,
) -> (String, Value) {
    let input = digest(&(owner, space, id, "input"));
    // All attached snapshots are embedded in the same immutable, versioned
    // human message. A text-only task still has one authoritative source.
    let mut refs =
        vec![json!({"resource_ref":input,"space_id":space,"revision":1,"policy_revision":1})];
    if let Some(reference) = plan {
        refs.push(
            json!({"resource_ref":reference,"space_id":space,"revision":1,"policy_revision":1}),
        );
    }
    (input, scope(owner, space, Value::Array(refs)))
}

fn previous(db: &Connection, owner: &str, d: &Draft, expected: &str) -> Result<Option<Value>> {
    let prior: Option<(String, String)> = db
        .query_row(
            "SELECT space_id,submit_hash FROM tasks
        WHERE owner_id=? AND task_id=?",
            params![owner, d.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db_error)?;
    match prior {
        Some((space, hash)) if space == d.space && expected == hash => {
            Ok(Some(lifecycle::detail(db, owner, &d.space, &d.id)?))
        }
        Some(_) => Err(CONFLICT),
        None => Ok(None),
    }
}

pub(super) fn evidence(
    task: &str,
    space: &str,
    reference: &str,
    hash: &str,
    report: &str,
) -> Value {
    json!({"evidence_id":digest(&(task,reference,hash)),"kind":"deliverable",
        "task_id":task,"criterion_id":"review","acceptance_revision":1,
        "source":{"space_id":space,"resource_ref":reference,"revision":1,"policy_revision":1},
        "content_hash":hash,"report_hash":sha256(report.as_bytes())})
}

pub(super) fn message(
    db: &Connection,
    owner: &str,
    d: &Draft,
    reference: &str,
    role: &str,
    body: Value,
    local: &str,
) -> Result<()> {
    db.execute(
        "INSERT INTO messages(owner_id,space_id,session_id,message_id,turn_id,ordinal,role,
          body_json,privacy_mode,scope_json,operation_id,origin_device_id)
         VALUES(?1,?2,?3,?4,?5,(SELECT coalesce(max(ordinal),0)+1 FROM messages
          WHERE owner_id=?1 AND space_id=?2 AND session_id=?3),?6,?7,'local_only',?8,?4,?9)",
        params![
            owner,
            d.space,
            d.session,
            reference,
            d.id,
            role,
            body.to_string(),
            local,
            digest(&(owner, "device"))
        ],
    )
    .map_err(db_error)?;
    Ok(())
}

pub(super) fn first_acceptance(scope: &Value, prompt: &str) -> Value {
    json!({"revision":1,"scope":scope,"criteria":[{"criterion_id":"review",
        "required":true,"kind":"human","scope":scope,"rule":{"prompt":prompt}}]})
}

pub(super) fn prepare(
    db: &Connection,
    owner: &str,
    d: &Draft,
    prompt: &str,
    expected: &str,
    plan: Option<&str>,
) -> Result<()> {
    authorize(db, owner, d, plan)?;
    // All live submissions carry either a session generation or a verified plan.
    // The v1 migration fixture predates the per-project submission gate.
    if d.generation.is_some() || plan.is_some() {
        transition::enabled(db, owner, &d.space)?;
    }
    let (input, scope) = source(owner, d, plan);
    let acceptance = first_acceptance(&scope, prompt);
    let mut grant = json!({"input":input,"action":d.action,"task_mode":d.mode,"space_revision":d.revision,
        "profile_revision":1,"policy_revision":1,"writer_protocol":4});
    if let Some(reference) = plan {
        grant["plan_ref"] = json!(reference);
    }
    let budget =
        json!({"version":"task_space_v1","attempts":{},"max_model_attempts":0,"network":false});
    let local = scope.to_string();
    message(db, owner, d, &input, "human", json!(d), &local)?;
    db.execute(
        "INSERT INTO tasks(owner_id,space_id,task_id,session_id,root_space_id,root_task_id,
         submit_hash,goal,grant_json,state,acceptance_json,budget_json,privacy_mode,scope_json)
         VALUES(?1,?2,?3,?4,?2,?3,?5,?6,?7,'running',?8,?9,'local_only',?10)",
        params![
            owner,
            d.space,
            d.id,
            d.session,
            expected,
            d.goal,
            grant.to_string(),
            acceptance.to_string(),
            budget.to_string(),
            local
        ],
    )
    .map_err(db_error)?;
    Ok(())
}

pub(super) fn finish(
    db: &Connection,
    owner: &str,
    d: &Draft,
    expected: &str,
    plan: Option<&str>,
    out: Output,
) -> Result<()> {
    authorize(db, owner, d, plan)?;
    let local = source(owner, d, plan).1.to_string();
    let hash = sha256(out.output.as_bytes());
    let output = digest(&(owner, &d.space, &d.id, "output"));
    let evidence = json!([evidence(&d.id, &d.space, &output, &hash, &out.evidence)]);
    let candidate = json!({"filename":out.filename,"output":out.output,"evidence":out.evidence});
    let candidate_digest = digest(&candidate);
    message(db, owner, d, &output, "assistant", candidate, &local)?;
    if db
        .execute(
            "UPDATE tasks SET state='completed',result_ref=?1,evidence_json=?2,
           grant_json=json_set(grant_json,'$.candidate_digest',?3)
         WHERE owner_id=?4 AND space_id=?5 AND task_id=?6 AND submit_hash=?7
           AND state='running' AND revision=1 AND scope_json=?8",
            params![
                output,
                evidence.to_string(),
                candidate_digest,
                owner,
                d.space,
                d.id,
                expected,
                local
            ],
        )
        .map_err(db_error)?
        != 1
    {
        return Err(STALE);
    }
    db.execute(
        "INSERT INTO deliverables(owner_id,space_id,task_id,deliverable_id,version,resource_ref,
          sha256,state,privacy_mode,scope_json) VALUES(?1,?2,?3,?4,1,?4,?5,'ready','local_only',?6)",
        params![owner,d.space,d.id,output,hash,local]
    ).map_err(db_error)?;
    sessions::completed(db, owner, d)?;
    event(
        db,
        owner,
        &d.space,
        Some(&d.id),
        "task.completed",
        json!({"task_id":d.id,"revision":1,"state":"completed","outcome":"pending"}),
    )
}

pub(super) fn parse(text: &str) -> Result<Value> {
    serde_json::from_str(text).map_err(|_| DENIED)
}

// Re-read the authoritative versions for display and acceptance. Never use a
// filename, bytes, title or verdict supplied by the renderer as evidence.
pub(super) fn read(db: &Connection, owner: &str, space: &str, id: &str) -> Result<Value> {
    read_entry(db, owner, space, id, true)
}

// The v1 session migration verifies receipts before v4 views are installed.
pub(super) fn verify_legacy(db: &Connection, owner: &str, space: &str, id: &str) -> Result<()> {
    read_entry(db, owner, space, id, false).map(|_| ())
}

pub(super) fn verify_entry(
    owner: &str,
    space: &str,
    id: &str,
    row: &rusqlite::Row<'_>,
) -> Result<(Value, Draft, Value, String, Option<String>)> {
    let field = |n: usize| row.get::<_, String>(n).map_err(db_error);
    let result = parse(&field(0)?)?;
    let d: Draft = serde_json::from_str(&field(1)?).map_err(|_| DENIED)?;
    let candidate = parse(&field(2)?)?;
    let prompt = field(3)?;
    let hash = sha256(candidate["output"].as_str().ok_or(DENIED)?.as_bytes());
    let report = candidate["evidence"].as_str().ok_or(DENIED)?;
    let reference = digest(&(owner, space, id, "output"));
    let plan_ref = row.get::<_, Option<String>>(8).map_err(db_error)?;
    let plan = plan_ref.as_deref();
    if d.id != id
        || d.space != space
        || result["goal"] != d.goal
        || result["mode"] != d.mode
        || result["action"] != d.action
        || result["hash"] != hash
        || field(4)? != preview_digest(owner, &d, &prompt, plan)
        || field(5)? != source(owner, &d, plan).1.to_string()
        || parse(&field(6)?)?[0] != evidence(id, space, &reference, &hash, report)
        || field(7)? != digest(&candidate)
    {
        return Err(DENIED);
    }
    Ok((result, d, candidate, prompt, plan_ref))
}

fn read_entry(
    db: &Connection,
    owner: &str,
    space: &str,
    id: &str,
    include_withdrawn: bool,
) -> Result<Value> {
    const BASE: &str = "SELECT summary,draft,candidate,criterion,submit_hash,scope_json,evidence_json,
        json_extract(grant_json,'$.candidate_digest'),json_extract(grant_json,'$.plan_ref') FROM local_entries
        WHERE owner_id=?1 AND space_id=?2 AND task_id=?3";
    const WITHDRAWN: &str =
        " UNION ALL SELECT summary,draft,candidate,criterion,submit_hash,scope_json,evidence_json,
        json_extract(grant_json,'$.candidate_digest'),json_extract(grant_json,'$.plan_ref')
        FROM withdrawn_plan_entries WHERE owner_id=?1 AND space_id=?2 AND task_id=?3";
    let mut q = if include_withdrawn {
        db.prepare(&[BASE, WITHDRAWN].concat())
    } else {
        db.prepare(BASE)
    }
    .map_err(db_error)?;
    let mut rows = q.query(params![owner, space, id]).map_err(db_error)?;
    let row = rows.next().map_err(db_error)?.ok_or(DENIED)?;
    let (mut result, d, candidate, prompt, plan_ref) = verify_entry(owner, space, id, row)?;
    let field = |n: usize| row.get::<_, String>(n).map_err(db_error);
    let reference = digest(&(owner, space, id, "output"));
    let hash = result["hash"].clone();
    let plan = plan_ref.as_deref();
    authorize(db, owner, &d, plan)?;
    if let Some(key) = plan {
        result["plan"] = plans::for_detail(db, owner, &d, key)?;
        if let Some(run) = plans::production(db, owner, &d, &field(4)?)? {
            let status = if result["outcome"] == "inconclusive" {
                "withdrawn"
            } else {
                result["outcome"].as_str().ok_or(DENIED)?
            };
            let decision = match status {
                "pending" => 0,
                "accepted" | "rejected" => 1,
                "withdrawn" => 2,
                _ => return Err(DENIED),
            };
            let proof = digest(&(&parse(&field(6)?)?[0], parse(&field(5)?)?));
            result["artifacts"] = json!([{"space":space,"artifact":reference,"version":1,"hash":hash,
                "task":id,"attempt":1,"revision":1,"run":run,"kind":"file","filename":candidate["filename"],
                "goal":d.goal,"privacy":"local_only","status":status,"decision":decision,
                "complete":true,"usable":status=="accepted","proof":proof}]);
            result["root"] = json!(id);
        }
    }
    let sources: Vec<_> = d
        .sources
        .iter()
        .map(|s| json!({"name":s.name,"text":s.text,"hash":sha256(s.text.as_bytes())}))
        .collect();
    result["session"] = json!(d.session);
    result["criterion"] = json!(prompt);
    result["sources"] = json!(sources);
    for key in ["filename", "output", "evidence"] {
        result[key] = candidate[key].clone();
    }
    Ok(result)
}

impl Store {
    /// Search metadata only. Keep the authorized task projection and resolve
    /// plan grants once per snapshot. Opening a match still goes through read().
    pub fn files(&self) -> Result<Value> {
        use agent_proto::workspace::valid_target;

        let db = self.db.unchecked_transaction().map_err(db_error)?;
        let owner = &self.owner;
        home(&db, owner)?;
        // The original project_files view requires a journal result_ref.
        // A v11 method receipt stores its result inline, retaining the same
        // authorized message and artifact identity as an ordinary delivery.
        let additional = if self.schema_version()? == 11 {
            "UNION ALL SELECT p.owner_id,p.space_id,p.task_id,p.created_at_ms,o.body_json,i.body_json,p.grant_json,p.scope_json
             FROM project_status p JOIN task_runs r USING(owner_id,space_id,task_id,session_id)
             JOIN assignment_order h USING(owner_id,space_id,task_id)
             JOIN messages i ON i.owner_id=p.owner_id AND i.space_id=p.space_id AND i.session_id=p.session_id AND i.message_id=r.input_ref
             JOIN tool_journal j ON j.execution_id=h.run_id AND j.execution_id=r.execution_id AND j.state='completed'
             JOIN messages o ON o.owner_id=p.owner_id AND o.space_id=p.space_id AND o.session_id=p.session_id
              AND o.message_id=json_extract(j.result_json,'$.output_ref')
             WHERE r.attempt=p.acceptance_revision AND json_extract(p.summary,'$.state')='completed'
              AND i.deleted_at_ms IS NULL AND o.deleted_at_ms IS NULL AND i.scope_json=p.scope_json AND o.scope_json=p.scope_json
              AND i.privacy_mode='local_only' AND o.privacy_mode='local_only' AND h.method_count>0
              AND json_extract(p.summary,'$.hash')=json_extract(j.result_json,'$.output_hash')
              AND j.result_hash=ctsk9_sha256(j.result_json)"
        } else {
            ""
        };
        let mut q = db
            .prepare(&format!(
                "SELECT space_id,task_id,json_extract(candidate,'$.filename'),
                    (SELECT json_group_array(json_extract(s.value,'$.name') ORDER BY s.key)
                     FROM json_each(draft,'$.sources') s),
                    json_extract(grant_json,'$.plan_ref'),scope_json,json_extract(draft,'$.session'),
                    (SELECT session_id FROM tasks t WHERE t.owner_id=e.owner_id AND t.space_id=e.space_id AND t.task_id=e.task_id),
                    (SELECT acceptance_revision FROM tasks t WHERE t.owner_id=e.owner_id AND t.space_id=e.space_id AND t.task_id=e.task_id)
                 FROM (SELECT * FROM project_files {additional}
                       UNION ALL SELECT owner_id,space_id,task_id,created_at_ms,candidate,draft,grant_json,scope_json
                       FROM withdrawn_plan_entries) e
                 WHERE owner_id=?1 AND json_extract(draft,'$.space')=space_id
                   AND json_extract(draft,'$.id')=task_id AND json_extract(draft,'$.revision')=1
                   AND (json_extract(grant_json,'$.plan_ref') IS NOT NULL
                        OR NOT EXISTS(SELECT 1 FROM messages m
                        WHERE m.owner_id=e.owner_id AND m.operation_id='plan:'||e.task_id))
                 ORDER BY created_at_ms DESC,task_id"
            ))
            .map_err(db_error)?;
        let mut rows = q.query([owner]).map_err(db_error)?;
        let mut files = Vec::new();
        while let Some(row) = rows.next().map_err(db_error)? {
            let field = |i: usize| row.get::<_, String>(i).map_err(|_| DENIED);
            let space = field(0)?;
            let id = field(1)?;
            let plan = row.get::<_, Option<String>>(4).map_err(db_error)?;
            if !plans::matches(&db, owner, &space, &field(6)?, &id, plan.as_deref())? {
                continue;
            }
            let filename = field(2)?;
            if outcomes::readable(&db, owner, &space, &id).is_err() {
                continue;
            }
            if filename.is_empty() {
                // A message-only delivery is still visible in the artifact library.
                continue;
            }
            let sources: Vec<String> = serde_json::from_str(&field(3)?).map_err(|_| DENIED)?;
            let (_, expected_scope) = lifecycle::source(
                owner,
                &space,
                &id,
                plan.as_deref(),
                row.get(8).map_err(db_error)?,
            );
            if !valid_id(&space)
                || !valid_id(&id)
                || field(5)? != expected_scope.to_string()
                || field(6)? != field(7)?
                || !valid_target(&filename)
                || sources.len() > 8
                || !sources.iter().all(|name| valid_target(name))
            {
                return Err(DENIED);
            }
            files.push(json!({"space":space,"id":id,"filename":filename,"sources":sources}));
        }
        drop(rows);
        drop(q);
        db.commit().map_err(db_error)?;
        Ok(Value::Array(files))
    }

    pub fn preview(&self, d: &Draft) -> Result<Value> {
        if bots::is_learn_command(&d.goal) {
            return Err(INVALID);
        }
        let prompt = criterion(d)?;
        authorize(&self.db, &self.owner, d, None)?;
        sessions::pending(&self.db, &self.owner, d)?;
        outcomes::validate(&self.db, &self.owner, d)?;
        let _resources = d
            .generation
            .map(|_| gateway::prefetch(&self.db, &self.owner, &d.space))
            .transpose()?;
        let mut routing = context::resolve(self.executors, &self.db, &self.owner, d)?;
        let base = preview_digest(&self.owner, d, &prompt, None);
        let challenge = context::challenge(
            self.executors,
            d,
            projections::binding(&self.db, &self.owner, d, &base)?,
            routing.get("turn").cloned(),
        )?;
        let challenge = context::knowledge::bind(challenge, &routing);
        routing
            .as_object_mut()
            .ok_or(DENIED)?
            .remove("knowledgeLibrary");
        let checklist: Vec<_> = routing["units"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|unit| console::step_name(unit["unit"].as_str().unwrap_or_default(), false))
            .collect();
        Ok(json!({"digest":challenge,"criterion":prompt,"routing":routing,"checklist":checklist}))
    }

    pub fn submit(&mut self, d: &Draft, expected: &str) -> Result<Value> {
        if bots::is_learn_command(&d.goal) {
            return Err(INVALID);
        }
        let owner = &self.owner;
        let prompt = criterion(d)?;
        authorize(&self.db, owner, d, None)?;
        let binding = preview_digest(owner, d, &prompt, None);
        // The preliminary challenge and the admission transaction must
        // validate the same detached package bytes against their own WAL view.
        let _resources = d
            .generation
            .map(|_| gateway::prefetch(&self.db, owner, &d.space))
            .transpose()?;
        let executors = self.executors;
        let approval = |db: &Connection, stored: bool| -> Result<String> {
            let base = context::challenge(
                executors,
                d,
                projections::binding(db, owner, d, &binding)?,
                context::turn(db, owner, d)?,
            )?;
            if stored {
                return context::knowledge::receipt(db, owner, d, base);
            }
            if context::knowledge::tagged(d) {
                let route = context::resolve(executors, db, owner, d)?;
                return Ok(context::knowledge::bind(base, &route));
            }
            Ok(base)
        };
        if let Some(old) = previous(&self.db, owner, d, &binding)? {
            return if expected == approval(&self.db, true)? {
                Ok(old)
            } else {
                Err(CONFLICT)
            };
        }
        if approval(&self.db, false)? != expected {
            return Err(STALE);
        }
        if d.generation.is_some() {
            let tx = self
                .db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db_error)?;
            if let Some(old) = previous(&tx, owner, d, &binding)? {
                return if expected == approval(&tx, true)? {
                    Ok(old)
                } else {
                    Err(CONFLICT)
                };
            }
            if approval(&tx, false)? != expected {
                return Err(STALE);
            }
            sessions::pending(&tx, owner, d)?;
            prepare(&tx, owner, d, &prompt, &binding, None)?;
            outcomes::bind(&tx, owner, d)?;
            projections::consume(&tx, owner, d)?;
            lifecycle::queue(self.executors, &tx, owner, d, &prompt, &binding, 1, "")?;
            // Recheck the exact persisted selection. Studio has its own WAL
            // and may have changed between preview and freezing the route.
            if context::knowledge::tagged(d) && approval(&tx, true)? != expected {
                return Err(STALE);
            }
            let mut result = lifecycle::detail(&tx, owner, &d.space, &d.id)?;
            if let Some(lease) = lifecycle::acquire_local(self.authority.as_ref(), tx, owner, d)? {
                result["foreground"] = json!(lease);
            }
            return Ok(result);
        }
        // This path admits only bounded, deterministic transformations of
        // frozen bytes. Never move model, filesystem or plugin I/O here.
        transition::enabled(&self.db, owner, &d.space)?;
        outcomes::validate(&self.db, owner, d)?;
        context::resolve(self.executors, &self.db, owner, d)?;
        if binding != expected {
            return Err(STALE);
        }
        let out = (self.executors.produce)(d, None)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        authorize(&tx, owner, d, None)?;
        transition::enabled(&tx, owner, &d.space)?;
        context::resolve(self.executors, &tx, owner, d)?;
        if let Some(old) = previous(&tx, owner, d, expected)? {
            return Ok(old);
        }
        sessions::pending(&tx, owner, d)?;
        transition::enabled(&tx, owner, &d.space)?;
        prepare(&tx, owner, d, &prompt, expected, None)?;
        finish(&tx, owner, d, expected, None, out)?;
        let result = read(&tx, owner, &d.space, &d.id)?;
        tx.commit().map_err(db_error)?;
        Ok(result)
    }

    pub fn detail(&self, space: &str, id: &str) -> Result<Value> {
        let active = self.workers.live_keys();
        let tx = self.db.unchecked_transaction().map_err(db_error)?;
        let mut result = lifecycle::detail(&tx, &self.owner, space, id)?;
        // A new desktop can match the exact run selected in an independent
        // read-only view. Ordinary desktop tasks keep their original shape.
        if let Some(a) = &self.authority {
            if result["managed"] == 1
                && result["attempt"] == 1
                && result["action"] == "checklist"
                && result["state"] == "completed"
            {
                let (d, execution, _) = lifecycle::current(&tx, &self.owner, space, id)?;
                if checklist::original(&tx, &self.owner, &d, &execution)? {
                    result["runtimeRun"] =
                        json!(lifecycle::local_key(a, &self.owner, &d, 1, &execution).run_ref);
                }
            }
        }
        self.project_progress(&mut result, &active);
        tx.commit().map_err(db_error)?;
        Ok(result)
    }

    pub fn review(
        &mut self,
        space: &str,
        id: &str,
        revision: i64,
        hash: &str,
        accept: bool,
    ) -> Result<Value> {
        let owner = &self.owner;
        // Both decisions rebuild the session's evidence, including older
        // accepted roots that may depend on directory-derived skills.
        let _resources = gateway::prefetch(&self.db, owner, space)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let entry = lifecycle::detail(&tx, &self.owner, space, id)?;
        let outcome = if accept { "accepted" } else { "rejected" };
        if entry["state"] != "completed" || entry["paused"] == 1 || entry["hash"] != hash {
            return Err(STALE);
        }
        if entry["outcome"] == outcome && entry["revision"].as_i64() == revision.checked_add(1) {
            return Ok(entry);
        }
        if entry["outcome"] != "pending" || entry["revision"] != revision {
            return Err(STALE);
        }
        let (raw, local, now): (String, String, i64) = tx
            .query_row(
                "SELECT evidence_json,scope_json,CAST(unixepoch('subsec')*1000 AS INTEGER)
             FROM tasks WHERE owner_id=? AND space_id=? AND task_id=?",
                params![owner, space, id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(db_error)?;
        let mut facts = parse(&raw)?;
        let attempt = entry["attempt"].as_i64().unwrap_or(1);
        if accept {
            let delegated = bots::assignment::reserved(&tx, owner, space, id)?;
            if delegated || entry["managed"] == 1 {
                let (draft, run, _) = lifecycle::current(&tx, owner, space, id)?;
                outcomes::validate(&tx, owner, &draft)?;
                if delegated {
                    bots::review::check(&tx, owner, &draft, &run, &entry)?;
                }
            }
        }
        let (proof, mut evidence_ids) =
            outcomes::evidence_digest(owner, space, id, attempt, &facts, &entry)?;
        let decision = digest(&(owner, space, id, revision, hash, accept));
        evidence_ids.push(decision.clone());
        let receipt = json!({"review_id":decision,"task_id":id,"acceptance_revision":attempt,
            "criterion_id":"review","evidence_digest":proof,"hash":hash,"outcome":outcome,
            "candidate_set":digest(&entry["artifacts"])});
        let evaluation = json!({"task_id":id,"acceptance_revision":attempt,"evaluation_revision":1,
            "outcome":outcome,"scope":parse(&local)?,"evaluated_at_ms":now,"evidence_digest":proof,
            "checks":[{"criterion_id":"review","verdict":if accept {"pass"}else{"fail"},
                "evidence_ids":evidence_ids}]});
        facts.as_array_mut().ok_or(DENIED)?.push(json!({"evidence_id":decision,"kind":"review",
            "task_id":id,"criterion_id":"review","acceptance_revision":attempt,"content_hash":digest(&receipt),
            "source":{"space_id":space,"resource_ref":decision,"revision":1,"policy_revision":1}}));
        tx.execute(
            "INSERT INTO feedback_events(owner_id,space_id,task_id,event_id,event_type,payload_json,privacy_mode,scope_json)
             VALUES(?,?,?,?,'task.review',?,'local_only',?)",
            params![owner,space,id,decision,receipt.to_string(),local]).map_err(db_error)?;
        if tx.execute(
            "UPDATE tasks SET outcome=?1,evidence_json=?2,evaluation_revision=1,evaluation_json=?3,revision=revision+1
             WHERE owner_id=?4 AND space_id=?5 AND task_id=?6 AND revision=?7 AND state='completed' AND outcome='pending'",
            params![outcome,facts.to_string(),evaluation.to_string(),owner,space,id,revision]
        ).map_err(db_error)?!=1 {return Err(STALE)}
        if accept {
            outcomes::contribute(&tx, owner, &entry, &decision, &local)?;
        }
        memory::record_review(
            &tx,
            owner,
            space,
            entry["session"].as_str().ok_or(DENIED)?,
            id,
        )?;
        event(
            &tx,
            owner,
            space,
            Some(id),
            "task.review",
            json!({"task_id":id,"revision":revision+1,"outcome":outcome}),
        )?;
        let result = lifecycle::detail(&tx, &self.owner, space, id)?;
        tx.commit().map_err(db_error)?;
        Ok(result)
    }
}
