//! Frozen inputs, one-shot local result and independent human decision.
use super::*;
use crate::local_tasks::Output;

fn preview_digest(owner: &str, d: &Draft, prompt: &str) -> String {
    digest(&("task_space_v1", owner, d, prompt, "local_only", 1))
}

fn authorize(db: &Connection, owner: &str, d: &Draft) -> Result<()> {
    let valid: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM local_spaces
         WHERE owner_id=? AND space_id=? AND session_id=? AND revision=?)",
            params![owner, d.space, d.session, d.revision],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if !valid || session(owner, &d.space) != d.session {
        return Err(DENIED);
    }
    Ok(())
}

fn source(owner: &str, d: &Draft) -> (String, Value) {
    let input = digest(&(owner, &d.space, &d.id, "input"));
    // All attached snapshots are embedded in the same immutable, versioned
    // human message. A text-only task still has one authoritative source.
    let refs = json!([{"resource_ref":input,"space_id":d.space,"revision":1,"policy_revision":1}]);
    (input, scope(owner, &d.space, refs))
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
            Ok(Some(read(db, owner, &d.space, &d.id)?))
        }
        Some(_) => Err(CONFLICT),
        None => Ok(None),
    }
}

fn evidence(task: &str, space: &str, reference: &str, hash: &str, report: &str) -> Value {
    json!({"evidence_id":digest(&(task,reference,hash)),"kind":"deliverable",
        "task_id":task,"criterion_id":"review","acceptance_revision":1,
        "source":{"space_id":space,"resource_ref":reference,"revision":1,"policy_revision":1},
        "content_hash":hash,"report_hash":sha256(report.as_bytes())})
}

fn save(
    db: &Connection,
    owner: &str,
    d: &Draft,
    prompt: &str,
    expected: &str,
    out: Output,
) -> Result<()> {
    let (input, scope) = source(owner, d);
    let hash = sha256(out.output.as_bytes());
    let output = digest(&(owner, &d.space, &d.id, "output"));
    let evidence = json!([evidence(&d.id, &d.space, &output, &hash, &out.evidence)]);
    let candidate = json!({"filename":out.filename,"output":out.output,"evidence":out.evidence});
    let acceptance = json!({"revision":1,"scope":scope,"criteria":[{"criterion_id":"review",
        "required":true,"kind":"human","scope":scope,"rule":{"prompt":prompt}}]});
    let grant = json!({"input":input,"action":d.action,"task_mode":d.mode,"space_revision":d.revision,
        "profile_revision":1,"policy_revision":1,"candidate_digest":digest(&candidate)});
    let budget =
        json!({"version":"task_space_v1","attempts":{},"max_model_attempts":0,"network":false});
    let local = scope.to_string();
    for (reference, role, body) in [
        (&input, "human", json!(d)),
        (&output, "assistant", candidate),
    ] {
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
    }
    db.execute(
        "INSERT INTO tasks(owner_id,space_id,task_id,session_id,root_space_id,root_task_id,
         submit_hash,goal,grant_json,state,result_ref,acceptance_json,evidence_json,budget_json,privacy_mode,scope_json)
         VALUES(?1,?2,?3,?4,?2,?3,?5,?6,?7,'completed',?8,?9,?10,?11,'local_only',?12)",
        params![owner,d.space,d.id,d.session,expected,d.goal,grant.to_string(),output,
            acceptance.to_string(),evidence.to_string(),budget.to_string(),local]
    ).map_err(db_error)?;
    db.execute(
        "INSERT INTO deliverables(owner_id,space_id,task_id,deliverable_id,version,resource_ref,
          sha256,state,privacy_mode,scope_json) VALUES(?1,?2,?3,?4,1,?4,?5,'ready','local_only',?6)",
        params![owner,d.space,d.id,output,hash,local]
    ).map_err(db_error)?;
    event(
        db,
        owner,
        &d.space,
        Some(&d.id),
        "task.completed",
        json!({"task_id":d.id,"revision":1,"state":"completed","outcome":"pending"}),
    )
}

fn parse(text: &str) -> Result<Value> {
    serde_json::from_str(text).map_err(|_| DENIED)
}

// Re-read the authoritative versions for display and acceptance. Never use a
// filename, bytes, title or verdict supplied by the renderer as evidence.
fn read(db: &Connection, owner: &str, space: &str, id: &str) -> Result<Value> {
    let mut q = db
        .prepare(
            "SELECT summary,draft,candidate,criterion,submit_hash,scope_json,evidence_json,
        json_extract(grant_json,'$.candidate_digest') FROM local_entries
        WHERE owner_id=? AND space_id=? AND task_id=?",
        )
        .map_err(db_error)?;
    let mut rows = q.query(params![owner, space, id]).map_err(db_error)?;
    let row = rows.next().map_err(db_error)?.ok_or(DENIED)?;
    let field = |n: usize| row.get::<_, String>(n).map_err(db_error);
    let mut result = parse(&field(0)?)?;
    let d: Draft = serde_json::from_str(&field(1)?).map_err(|_| DENIED)?;
    let candidate = parse(&field(2)?)?;
    let prompt = field(3)?;
    let hash = sha256(candidate["output"].as_str().ok_or(DENIED)?.as_bytes());
    let report = candidate["evidence"].as_str().ok_or(DENIED)?;
    let reference = digest(&(owner, space, id, "output"));
    if d.id != id
        || d.space != space
        || result["goal"] != d.goal
        || result["mode"] != d.mode
        || result["action"] != d.action
        || result["hash"] != hash
        || field(4)? != preview_digest(owner, &d, &prompt)
        || field(5)? != source(owner, &d).1.to_string()
        || parse(&field(6)?)?[0] != evidence(id, space, &reference, &hash, report)
        || field(7)? != digest(&candidate)
    {
        return Err(DENIED);
    }
    authorize(db, owner, &d)?;
    let sources: Vec<_> = d
        .sources
        .iter()
        .map(|s| json!({"name":s.name,"text":s.text,"hash":sha256(s.text.as_bytes())}))
        .collect();
    result["criterion"] = json!(prompt);
    result["sources"] = json!(sources);
    for key in ["filename", "output", "evidence"] {
        result[key] = candidate[key].clone();
    }
    Ok(result)
}

impl Store {
    pub(in crate::local_tasks) fn preview(&self, d: &Draft) -> Result<Value> {
        let prompt = criterion(d)?;
        authorize(&self.db, &self.owner, d)?;
        Ok(json!({"digest":preview_digest(&self.owner,d,&prompt),"criterion":prompt}))
    }

    pub(in crate::local_tasks) fn submit(&mut self, d: &Draft, expected: &str) -> Result<Value> {
        let owner = &self.owner;
        let prompt = criterion(d)?;
        authorize(&self.db, owner, d)?;
        let binding = preview_digest(owner, d, &prompt);
        if let Some(old) = previous(&self.db, owner, d, &binding)? {
            return if expected == binding {
                Ok(old)
            } else {
                Err(CONFLICT)
            };
        }
        if binding != expected {
            return Err(STALE);
        }
        // This path admits only bounded, deterministic transformations of
        // frozen bytes. Never move model, filesystem or plugin I/O here.
        let out = produce(d)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        authorize(&tx, owner, d)?;
        if let Some(old) = previous(&tx, owner, d, expected)? {
            return Ok(old);
        }
        save(&tx, owner, d, &prompt, expected, out)?;
        let result = read(&tx, owner, &d.space, &d.id)?;
        tx.commit().map_err(db_error)?;
        Ok(result)
    }

    pub(in crate::local_tasks) fn detail(&self, space: &str, id: &str) -> Result<Value> {
        let tx = self.db.unchecked_transaction().map_err(db_error)?;
        let result = read(&tx, &self.owner, space, id)?;
        tx.commit().map_err(db_error)?;
        Ok(result)
    }

    pub(in crate::local_tasks) fn review(
        &mut self,
        space: &str,
        id: &str,
        revision: i64,
        hash: &str,
        accept: bool,
    ) -> Result<Value> {
        let owner = &self.owner;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let entry = read(&tx, owner, space, id)?;
        let outcome = if accept { "accepted" } else { "rejected" };
        if revision != 1 || entry["hash"] != hash {
            return Err(STALE);
        }
        if entry["outcome"] == outcome {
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
        let item = &facts[0];
        let mut bytes = Vec::new();
        for field in [
            owner,
            space,
            id,
            "1",
            item["evidence_id"].as_str().ok_or(DENIED)?,
            "review",
            space,
            item["source"]["resource_ref"].as_str().ok_or(DENIED)?,
            "1",
            "1",
            hash,
        ] {
            bytes.extend_from_slice(&(field.len() as u32).to_be_bytes());
            bytes.extend_from_slice(field.as_bytes());
        }
        let proof = sha256(&bytes);
        let decision = digest(&(owner, space, id, revision, hash, accept));
        let receipt = json!({"review_id":decision,"task_id":id,"acceptance_revision":1,
            "criterion_id":"review","evidence_digest":proof,"hash":hash,"outcome":outcome});
        let evaluation = json!({"task_id":id,"acceptance_revision":1,"evaluation_revision":1,
            "outcome":outcome,"scope":parse(&local)?,"evaluated_at_ms":now,"evidence_digest":proof,
            "checks":[{"criterion_id":"review","verdict":if accept {"pass"}else{"fail"},
                "evidence_ids":[item["evidence_id"],decision]}]});
        facts.as_array_mut().ok_or(DENIED)?.push(json!({"evidence_id":decision,"kind":"review",
            "task_id":id,"criterion_id":"review","acceptance_revision":1,"content_hash":digest(&receipt),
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
        event(
            &tx,
            owner,
            space,
            Some(id),
            "task.review",
            json!({"task_id":id,"revision":2,"outcome":outcome}),
        )?;
        let result = read(&tx, owner, space, id)?;
        tx.commit().map_err(db_error)?;
        Ok(result)
    }
}
