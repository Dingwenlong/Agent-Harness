//! A single user decision covers the entire candidate set at this attempt.
//! Only the active decision may create a learning contribution.
use super::*;

// Length-prefixed canonical ordering from phase-1/task.md. Do not include the
// review's own receipt in the seal over the deliverables the user reviewed.
pub(in crate::local_tasks::store) fn evidence_digest(
    owner: &str,
    space: &str,
    task: &str,
    attempt: i64,
    facts: &Value,
    entry: &Value,
) -> Result<(String, Vec<String>)> {
    let mut proofs: Vec<_> = facts
        .as_array()
        .ok_or(DENIED)?
        .iter()
        .filter(|f| f["kind"] == "deliverable" && f["acceptance_revision"] == attempt)
        .collect();
    proofs.sort_by_key(|v| v["evidence_id"].as_str());
    if proofs.is_empty() {
        return Err(DENIED);
    }
    if let Some(artifacts) = entry["artifacts"].as_array() {
        if artifacts.len() != proofs.len() || artifacts[0]["hash"] != entry["hash"] {
            return Err(DENIED);
        }
        for artifact in artifacts {
            if artifact["task"] != task
                || artifact["attempt"] != attempt
                || artifact["complete"] != true
                || !proofs.iter().any(|p| p["content_hash"] == artifact["hash"])
            {
                return Err(DENIED);
            }
        }
    } else if proofs.len() != 1 || proofs[0]["content_hash"] != entry["hash"] {
        return Err(DENIED);
    }
    let mut bytes = Vec::new();
    let mut add = |s: &str| {
        bytes.extend_from_slice(&(s.len() as u32).to_be_bytes());
        bytes.extend_from_slice(s.as_bytes());
    };
    add(owner);
    add(space);
    add(task);
    add(&attempt.to_string());
    let mut ids = Vec::new();
    for p in proofs {
        if p["task_id"] != task || p["criterion_id"] != "review" || p["source"]["space_id"] != space
        {
            return Err(DENIED);
        }
        let id = field(p, "evidence_id")?;
        add(id);
        add("review");
        add(space);
        add(field(&p["source"], "resource_ref")?);
        add(&number(&p["source"], "revision")?.to_string());
        add(&number(&p["source"], "policy_revision")?.to_string());
        add(field(p, "content_hash")?);
        ids.push(id.to_owned());
    }
    Ok((sha256(&bytes), ids))
}

pub(in crate::local_tasks::store) fn contribute(
    db: &Connection,
    owner: &str,
    entry: &Value,
    review: &str,
    local: &str,
) -> Result<()> {
    let Some(artifacts) = entry["artifacts"].as_array() else {
        return Ok(());
    };
    for item in artifacts {
        let id = field(item, "artifact")?;
        let version = number(item, "version")?;
        let space = field(item, "space")?;
        let task = field(item, "task")?;
        let key = digest(&(owner, space, id, version, review));
        let fact = json!({"artifact":id,"version":version,"task":task,"attempt":item["attempt"],"hash":item["hash"],
            "run":item["run"],"proof":item["proof"]});
        if db.execute("INSERT INTO evidence_candidates(owner_id,space_id,candidate_id,source_event_id,target_ref,
                signal,independence_key,evidence_json,privacy_mode,scope_json)
            SELECT owner_id,space_id,?1,?2,resource_ref,'verified_use',?3,?4,'local_only',?5
            FROM deliverables WHERE owner_id=?6 AND space_id=?7 AND deliverable_id=?8 AND version=?9 AND task_id=?10
                AND state='ready' AND privacy_mode='local_only' AND scope_json=?5",
            params![key,review,field(entry,"root")?,fact.to_string(),local,owner,space,id,version,task]).map_err(db_error)?!=1{return Err(DENIED)}
    }
    Ok(())
}

// Called only after read() has revalidated the producer and any inherited
// access to external resources. A candidate is not a memory or skill update.
pub(super) fn eligible(db: &Connection, owner: &str, value: &Value) -> Result<bool> {
    if value["usable"] != true {
        return Ok(false);
    }
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM active_artifact_evidence
        WHERE owner_id=? AND space_id=? AND json_extract(evidence_json,'$.task')=?
        AND json_extract(evidence_json,'$.artifact')=? AND json_extract(evidence_json,'$.version')=?
        AND json_extract(evidence_json,'$.hash')=? AND json_extract(evidence_json,'$.proof')=?)",
        params![
            owner,
            field(value, "space")?,
            field(value, "task")?,
            field(value, "artifact")?,
            number(value, "version")?,
            field(value, "hash")?,
            field(value, "proof")?
        ],
        |r| r.get(0),
    )
    .map_err(db_error)
}

pub(super) fn withdraw(db: &Connection, owner: &str, value: &Value, expected: i64) -> Result<()> {
    let task = field(value, "task")?;
    let space = field(value, "space")?;
    let attempt = number(value, "attempt")?;
    if expected < 1 || value["complete"] != true {
        return Err(DENIED);
    }
    let next = expected.checked_add(1).ok_or(INVALID)?;
    if value["status"] == "withdrawn" && value["decision"] == next {
        return Ok(());
    }
    if value["status"] != "accepted" || value["decision"] != expected {
        return Err(STALE);
    }
    let (source,raw,scope,revision,now):(String,String,String,i64,i64)=db.query_row(
        "SELECT f.event_id,t.evaluation_json,t.scope_json,t.revision,CAST(unixepoch('subsec')*1000 AS INTEGER)
        FROM tasks t JOIN feedback_events f USING(owner_id,space_id,task_id)
        WHERE t.owner_id=? AND t.space_id=? AND t.task_id=? AND t.state='completed'
          AND t.outcome='accepted' AND t.acceptance_revision=? AND t.evaluation_revision=?
          AND f.event_type='task.review' AND json_extract(f.payload_json,'$.outcome')='accepted'
          AND json_extract(f.payload_json,'$.acceptance_revision')=t.acceptance_revision
          AND json_extract(f.payload_json,'$.evidence_digest')=json_extract(t.evaluation_json,'$.evidence_digest')
          AND t.privacy_mode='local_only' AND f.privacy_mode='local_only' AND f.scope_json=t.scope_json",
        params![owner,space,task,attempt,expected],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))
        .optional().map_err(db_error)?.ok_or(STALE)?;
    let mut evaluation = parse(&raw)?;
    evaluation["outcome"] = json!("inconclusive");
    evaluation["evaluation_revision"] = json!(next);
    evaluation["evaluated_at_ms"] = json!(now);
    evaluation["checks"] = json!([{"criterion_id":"review","verdict":"unknown","evidence_ids":[]}]);
    let id = digest(&(owner, space, task, &source, "withdraw"));
    let receipt = json!({"task_id":task,"signal":"retract","retracts_event_id":source,
        "acceptance_revision":attempt,"evaluation_revision":next,"outcome":"inconclusive"});
    db.execute("INSERT INTO feedback_events(owner_id,space_id,task_id,event_id,event_type,payload_json,privacy_mode,scope_json)
        VALUES(?,?,?,?,'task.review.retract',?,'local_only',?)",
        params![owner,space,task,id,receipt.to_string(),scope]).map_err(db_error)?;
    if db.execute("UPDATE tasks SET outcome='inconclusive',evaluation_revision=?,evaluation_json=?,revision=revision+1
        WHERE owner_id=? AND space_id=? AND task_id=? AND revision=? AND acceptance_revision=? AND evaluation_revision=?
            AND state='completed' AND outcome='accepted'",
        params![next,evaluation.to_string(),owner,space,task,revision,attempt,expected]).map_err(db_error)?!=1{return Err(STALE)}
    bots::learning::workflow::reconcile(db, owner, Some(space))?;
    event(db, owner, space, Some(task), "task.review.retract", receipt)
}
