//! Project artifact versions are addresses into the original immutable ledger.
//! Reading or linking one never dispatches a tool. Nothing here opens Studio.
use super::*;
use crate::local_tasks::hex;
use record::parse;
mod archive;
pub(super) mod batch;
mod inputs;
mod review;
#[cfg(test)]
mod tests;
pub(super) use archive::deliver;
pub(super) use inputs::{bind, draft_input, validate};
pub(super) use review::{contribute, evidence_digest};

fn field<'a>(entry: &'a Value, key: &str) -> Result<&'a str> {
    entry[key].as_str().ok_or(DENIED)
}
fn number(entry: &Value, key: &str) -> Result<i64> {
    entry[key].as_i64().ok_or(DENIED)
}
fn latest(db: &Connection, owner: &str, space: &str, id: &str) -> Result<i64> {
    db.query_row("SELECT coalesce(max(version),0) FROM deliverables WHERE owner_id=? AND space_id=? AND deliverable_id=?",
        [owner,space,id],|r|r.get(0)).map_err(db_error)
}

fn source_list(d: &Draft) -> Value {
    Value::Array(
        d.sources
            .iter()
            .map(|s| json!({"name":s.name,"hash":sha256(s.text.as_bytes())}))
            .collect(),
    )
}

fn metadata(mut result: Value) -> Value {
    if let Some(object) = result.as_object_mut() {
        for name in ["output", "evidence", "criterion", "sources"] {
            object.remove(name);
        }
    }
    result
}

fn snapshot_sql(columns: &'static str, predicate: &'static str, methods: bool) -> String {
    // The direct and batch paths must reject a missing inline receipt alike.
    // Test the immutable order inside this snapshot, with no query per row.
    let receipt = if methods {
        "AND (j.result_json IS NOT NULL OR NOT EXISTS(
            SELECT 1 FROM assignment_order h WHERE h.owner_id=d.owner_id AND h.space_id=d.space_id
              AND h.task_id=d.task_id AND h.run_id=r.execution_id AND h.method_count>0))"
    } else {
        ""
    };
    format!(
        "SELECT json_object('task',d.task_id,'hash',d.sha256,'scope',d.scope_json,'ref',d.resource_ref,
            'attempt',coalesce(a.attempt,d.version),'revision',a.task_revision,'slot',coalesce(a.slot,'main'),
            'seal',a.candidate_digest,'current',t.acceptance_revision,'outcome',t.outcome,
            'decision',t.evaluation_revision,'evidence',t.evidence_json,'session',t.session_id,
            'result',t.result_ref,'run',r.execution_id,'input',r.input_ref,'criterion',r.criterion,
            'request',r.request_hash,'primary',coalesce(j.result_ref,json_extract(j.result_json,'$.output_ref')),
            'journalHash',j.result_hash,'inline',j.result_json,
            'evaluation',t.evaluation_json,'headSeal',json_extract(t.grant_json,'$.candidate_digest')){columns}
         FROM deliverables d JOIN tasks t USING(owner_id,space_id,task_id)
         JOIN visible_sessions s USING(owner_id,space_id,session_id)
         LEFT JOIN artifact_outputs a ON a.owner_id=d.owner_id AND a.space_id=d.space_id
             AND a.deliverable_id=d.deliverable_id AND a.version=d.version AND a.task_id=d.task_id
         LEFT JOIN task_runs r ON r.owner_id=t.owner_id AND r.space_id=t.space_id AND r.task_id=t.task_id
             AND r.session_id=t.session_id AND r.attempt=coalesce(a.attempt,d.version)
         LEFT JOIN tool_journal j ON j.execution_id=r.execution_id AND j.owner_id=r.owner_id
             AND j.space_id=r.space_id AND j.session_id=r.session_id AND j.task_id=r.task_id
             AND j.scope_json=d.scope_json AND j.privacy_mode='local_only' AND j.state='completed'
         WHERE {predicate} {receipt}
           AND d.privacy_mode='local_only' AND d.state='ready' AND ({})",lifecycle::status_query().1)
}

// Re-read the exact producer run, input, message, evidence and content.
// Pre-v4 tasks may have a real Run but no artifact manifest. Never manufacture
// approval or execution references for a legacy result that lacks a Run.
fn snapshot(db: &Connection, owner: &str, space: &str, id: &str, version: i64) -> Result<Value> {
    if !valid_id(space) || !hex(id, 64) || version < 1 {
        return Err(INVALID);
    }
    // No status summary is needed to verify an artifact. Apply the same
    // session and task visibility guards without joining the recovery log.
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    static SQL11: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let methods = cloud::version(db)? == 11;
    let cache = if methods { &SQL11 } else { &SQL };
    let sql = cache.get_or_init(|| {
        snapshot_sql(
            "",
            "d.owner_id=? AND d.space_id=? AND d.deliverable_id=? AND d.version=?",
            methods,
        )
    });
    let raw: String = db
        .query_row(sql, params![owner, space, id, version], |r| r.get(0))
        .optional()
        .map_err(db_error)?
        .ok_or(DENIED)?;
    let row = parse(&raw)?;
    let task = field(&row, "task")?;
    let attempt = number(&row, "attempt")?;
    let hash = field(&row, "hash")?;
    projections::readable(db, owner, space, task)?;
    if row["run"].is_null() {
        let old = record::read(db, owner, space, task)?;
        if version != 1 || row["ref"] != id || old["hash"] != hash || old["id"] != task {
            return Err(DENIED);
        }
        let sources: Vec<_> = old["sources"]
            .as_array()
            .ok_or(DENIED)?
            .iter()
            .map(|s| json!({"name":s["name"],"hash":s["hash"]}))
            .collect();
        if let Some(item) = old["artifacts"].get(0) {
            if item["artifact"] != id || item["decision"] != row["decision"] {
                return Err(DENIED);
            }
            let mut result = item.clone();
            result["sources"] = json!(sources);
            for name in ["output", "criterion", "evidence"] {
                result[name] = old[name].clone()
            }
            return Ok(result);
        }
        return Ok(
            json!({"space":space,"artifact":id,"version":version,"hash":hash,"task":task,"attempt":attempt,
            "run":null,"revision":null,"kind":"file","filename":old["filename"],"privacy":"local_only","goal":old["goal"],
            "status":old["outcome"],"decision":row["decision"],"complete":false,"usable":false,
            "output":old["output"],"evidence":old["evidence"],"criterion":old["criterion"],"sources":sources}),
        );
    }
    let (input, scope) = lifecycle::source(owner, space, task, None, attempt);
    let reference = field(&row, "ref")?;
    let read_message = |key: &str, role: &str| -> Result<String> {
        db.query_row("SELECT body_json FROM messages WHERE owner_id=? AND space_id=? AND session_id=? AND turn_id=?
            AND message_id=? AND role=? AND scope_json=? AND privacy_mode='local_only' AND revision=1 AND deleted_at_ms IS NULL",
            params![owner,space,field(&row,"session")?,task,key,role,scope.to_string()],|r|r.get(0))
            .optional().map_err(db_error)?.ok_or(DENIED)
    };
    verify_run(
        db,
        owner,
        space,
        id,
        version,
        &row,
        &read_message(&input, "human")?,
        &read_message(reference, "assistant")?,
        |task| context::knowledge::readable(db, owner, space, task),
        |digest| {
            db.query_row("SELECT EXISTS(SELECT 1 FROM feedback_events f WHERE owner_id=? AND space_id=?
            AND task_id=? AND event_type='task.review' AND json_extract(payload_json,'$.acceptance_revision')=?
            AND json_extract(payload_json,'$.outcome')='accepted' AND json_extract(payload_json,'$.evidence_digest')=?
            AND privacy_mode='local_only' AND scope_json=?)",params![owner,space,task,attempt,
                digest,scope.to_string()],|r|r.get(0)).map_err(db_error)
        },
    )
}
fn verify_run(
    db: &Connection,
    owner: &str,
    space: &str,
    id: &str,
    version: i64,
    row: &Value,
    human: &str,
    assistant: &str,
    knowledge: impl FnOnce(&str) -> Result<()>,
    approved: impl FnOnce(&str) -> Result<bool>,
) -> Result<Value> {
    let task = field(row, "task")?;
    let attempt = number(row, "attempt")?;
    let hash = field(row, "hash")?;
    let (input, scope) = lifecycle::source(owner, space, task, None, attempt);
    let reference = field(row, "ref")?;
    let d: Draft = serde_json::from_str(human).map_err(|_| DENIED)?;
    // Applies equally to a direct artifact read, batch metadata and every
    // ancestor of an inherited input. Ordinary batch rows do no extra I/O.
    if context::knowledge::tagged(&d) {
        knowledge(task)?;
    }
    let prompt = field(&row, "criterion")?;
    let body = parse(assistant)?;
    let evidence = field(&body, "evidence")?;
    let report = row["slot"] == "report";
    let primary = field(&row, "primary")?;
    let current = attempt == number(&row, "current")?;
    if let Some(inline) = row["inline"].as_str() {
        bots::method_receipts::verify(
            db,
            field(row, "run")?,
            reference,
            hash,
            field(row, "journalHash")?,
            inline,
        )?;
    } else if !report && row["journalHash"] != hash {
        return Err(DENIED);
    }
    let proof = lifecycle::proof(&d, reference, hash, evidence, attempt);
    if d.id != task
        || d.space != space
        || d.session != row["session"]
        || row["input"] != input
        || row["scope"] != scope.to_string()
        || row["request"] != record::preview_digest(owner, &d, prompt, None)
        || sha256(field(&body, "output")?.as_bytes()) != hash
        || (!row["seal"].is_null() && digest(&body) != row["seal"])
        || (!report && primary != reference)
        || (report && (primary == reference || d.action != "patch"))
        || (current && (row["result"] != primary || (!report && digest(&body) != row["headSeal"])))
        || !parse(field(&row, "evidence")?)?
            .as_array()
            .ok_or(DENIED)?
            .contains(&proof)
    {
        return Err(DENIED);
    }
    let status = if !current {
        "superseded"
    } else if row["outcome"] == "inconclusive" {
        "withdrawn"
    } else {
        field(&row, "outcome")?
    };
    let decision = if current {
        number(&row, "decision")?
    } else {
        0
    };
    if status == "accepted" {
        let evaluation = parse(field(&row, "evaluation")?)?;
        let valid = approved(field(&evaluation, "evidence_digest")?)?;
        if !valid || decision < 1 {
            return Err(DENIED);
        }
    }
    let filename = field(&body, "filename")?;
    Ok(
        json!({"space":space,"artifact":id,"version":version,"hash":hash,"task":task,"attempt":attempt,
        "revision":row["revision"],"run":row["run"],"kind":if filename.is_empty(){"message"}else{"file"},
        "filename":filename,"privacy":"local_only","goal":d.goal,"status":status,"decision":decision,
        "complete":true,"usable":status=="accepted","proof":digest(&(&proof,&scope)),
        "output":body["output"],"evidence":evidence,"criterion":prompt,"sources":source_list(&d)}),
    )
}

// All root projections must authorize every completed attempt, even when
// the latest amendment has no result. A withdrawn decision invalidates
// downstream use without hiding otherwise authorized history.
fn available(db: &Connection, owner: &str, space: &str, task: &str) -> Result<bool> {
    projections::readable(db, owner, space, task)?;
    context::knowledge::readable(db, owner, space, task)?;
    inputs::available(db, owner, space, task, None)
}

pub(super) fn annotate(
    db: &Connection,
    owner: &str,
    space: &str,
    task: &str,
    row: &mut Value,
) -> Result<()> {
    if !available(db, owner, space, task)? {
        row["invalidated"] = json!(true);
    }
    if row["outcome"]=="inconclusive" && db.query_row(
        "SELECT EXISTS(SELECT 1 FROM feedback_events WHERE owner_id=?1 AND space_id=?2 AND task_id=?3
        AND event_type='task.review.retract' AND json_extract(payload_json,'$.acceptance_revision')=?4)",
        params![owner,space,task,row["attempt"].as_i64()],|r|r.get::<_,bool>(0)).map_err(db_error)?{
        row["withdrawn"]=json!(true);
    }
    Ok(())
}

pub(super) fn readable(db: &Connection, owner: &str, space: &str, task: &str) -> Result<()> {
    available(db, owner, space, task).map(|_| ())
}

pub(super) fn read(
    db: &Connection,
    owner: &str,
    space: &str,
    artifact: &str,
    version: i64,
) -> Result<Value> {
    let mut row = snapshot(db, owner, space, artifact, version)?;
    if !inputs::available(db, owner, space, field(&row, "task")?, None)? {
        row["usable"] = json!(false);
        row["invalidated"] = json!(true);
    }
    Ok(row)
}

pub(super) fn for_task(
    db: &Connection,
    owner: &str,
    space: &str,
    task: &str,
    attempt: i64,
) -> Result<Value> {
    let mut q = db
        .prepare(
            "SELECT d.deliverable_id,d.version FROM deliverables d
        LEFT JOIN artifact_outputs a USING(owner_id,space_id,task_id,deliverable_id,version)
        WHERE d.owner_id=? AND d.space_id=? AND d.task_id=? AND coalesce(a.attempt,d.version)=?
        ORDER BY coalesce(a.slot,'main')",
        )
        .map_err(db_error)?;
    let mut rows = q
        .query(params![owner, space, task, attempt])
        .map_err(db_error)?;
    let mut result = vec![];
    while let Some(row) = rows.next().map_err(db_error)? {
        result.push(metadata(read(
            db,
            owner,
            space,
            &row.get::<_, String>(0).map_err(db_error)?,
            row.get(1).map_err(db_error)?,
        )?));
    }
    Ok(Value::Array(result))
}

#[derive(serde::Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
enum Command {
    List {
        space: String,
    },
    Page {
        space: String,
        after: Option<(i64, i64, String)>,
    },
    Read {
        space: String,
        artifact: String,
        version: i64,
        hash: String,
        decision: i64,
    },
    Withdraw {
        space: String,
        artifact: String,
        version: i64,
        hash: String,
        decision: i64,
    },
}

impl Store {
    pub fn outcomes(&mut self, input: Value) -> Result<Value> {
        let command: Command = serde_json::from_value(input).map_err(|_| INVALID)?;
        let owner = &self.owner;
        let writing = matches!(command, Command::Withdraw { .. });
        let tx = self
            .db
            .transaction_with_behavior(if writing {
                TransactionBehavior::Immediate
            } else {
                TransactionBehavior::Deferred
            })
            .map_err(db_error)?;
        home(&tx, owner)?;
        let paged = matches!(command, Command::Page { .. });
        let after = match &command {
            Command::Page { after, .. } => after.as_ref(),
            _ => None,
        }
        .cloned();
        if after
            .as_ref()
            .is_some_and(|(time, version, id)| *time < 0 || *version <= 0 || !hex(id, 64))
        {
            return Err(INVALID);
        }
        let result = match command {
            Command::List { space } | Command::Page { space, .. } => {
                if !valid_id(&space)||!tx.query_row("SELECT EXISTS(SELECT 1 FROM visible_sessions WHERE owner_id=? AND space_id=?)",
                    [owner,&space],|r|r.get::<_,bool>(0)).map_err(db_error)?{return Err(DENIED)}
                let mut q=tx.prepare("SELECT d.deliverable_id,d.version,d.created_at_ms FROM deliverables d
                    JOIN project_status p USING(owner_id,space_id,task_id)
                    WHERE d.owner_id=? AND d.space_id=? AND d.state='ready' AND d.privacy_mode='local_only'
                    AND (?3 IS NULL OR (d.created_at_ms,d.version)<(?3,?4)
                        OR ((d.created_at_ms,d.version)=(?3,?4) AND d.deliverable_id>?5))
                    ORDER BY d.created_at_ms DESC,d.version DESC,d.deliverable_id").map_err(db_error)?;
                let mut rows = q
                    .query(params![
                        owner,
                        space,
                        after.as_ref().map(|x| x.0),
                        after.as_ref().map(|x| x.1),
                        after.as_ref().map(|x| &x.2)
                    ])
                    .map_err(db_error)?;
                let mut last = Value::Null;
                let mut next = Value::Null;
                let mut entries = Vec::new();
                while let Some(r) = rows.next().map_err(db_error)? {
                    match read(
                        &tx,
                        owner,
                        &space,
                        &r.get::<_, String>(0).map_err(db_error)?,
                        r.get(1).map_err(db_error)?,
                    ) {
                        Ok(value) => {
                            if paged && entries.len() == 32 {
                                next = last;
                                break;
                            }
                            last = json!([
                                r.get::<_, i64>(2).map_err(db_error)?,
                                value["version"],
                                value["artifact"]
                            ]);
                            entries.push(metadata(value))
                        }
                        Err(DENIED) => continue,
                        Err(e) => return Err(e),
                    }
                }
                if paged {
                    json!({"entries":entries,"next":next})
                } else {
                    json!({"entries":entries})
                }
            }
            Command::Read {
                space,
                artifact,
                version,
                hash,
                decision,
            }
            | Command::Withdraw {
                space,
                artifact,
                version,
                hash,
                decision,
            } => {
                let mut value = read(&tx, owner, &space, &artifact, version)?;
                if !hex(&hash, 64) || value["hash"] != hash {
                    return Err(STALE);
                }
                if writing {
                    review::withdraw(&tx, owner, &value, decision)?;
                    value = read(&tx, owner, &space, &artifact, version)?;
                } else if value["decision"] != decision {
                    return Err(STALE);
                }
                value["learningEligible"] = json!(review::eligible(&tx, owner, &value)?);
                value
            }
        };
        tx.commit().map_err(db_error)?;
        Ok(result)
    }
}
