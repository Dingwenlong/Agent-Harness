//! Handoffs pin a producing task, its decision, a version and a specific purpose.
//! Follow *all* ancestors at dispatch (including after restart). A withdrawn
//! parent does not erase prior work but it stops further use of the chain.
use super::*;
use crate::local_tasks::{OutcomeBinding, Source};
use std::collections::HashSet;

// Drafts have no producing task yet. Keep references instead of caching an
// unscoped second copy of the content in session_files.
pub(in crate::local_tasks::store) fn draft_input(
    db: &Connection,
    owner: &str,
    space: &str,
    action: &str,
    binding: &OutcomeBinding,
) -> Result<Source> {
    let value = read(db, owner, space, &binding.artifact, binding.version)?;
    if value["usable"] != true
        || value["hash"] != binding.hash
        || value["decision"] != binding.decision
    {
        return Err(DENIED);
    }
    let filename = if value["kind"] == "message" {
        "message.md"
    } else {
        field(&value, "filename")?
    };
    match binding.purpose.as_str() {
        "input" => (),
        "revise" if action == "report" && matches!(filename, "report.md" | "changes-report.md") => {
            if latest(db, owner, space, &binding.artifact)? != binding.version {
                return Err(STALE);
            }
        }
        _ => return Err(INVALID),
    }
    Ok(Source {
        name: filename.to_owned(),
        text: field(&value, "output")?.to_owned(),
    })
}

pub(super) fn available(
    db: &Connection,
    owner: &str,
    space: &str,
    task: &str,
    forbidden: Option<&str>,
) -> Result<bool> {
    let mut q=db.prepare("WITH RECURSIVE upstream(id) AS (
        SELECT ?3 UNION SELECT i.producer FROM upstream u JOIN artifact_inputs i ON i.task_id=u.id
         WHERE i.owner_id=?1 AND i.space_id=?2
        ) SELECT DISTINCT i.deliverable_id,i.version,i.producer,i.acceptance_revision,i.decision,i.sha256,i.proof
        FROM upstream u JOIN artifact_inputs i ON i.task_id=u.id WHERE i.owner_id=?1 AND i.space_id=?2")
        .map_err(db_error)?;
    let mut rows = q.query([owner, space, task]).map_err(db_error)?;
    let mut usable = true;
    while let Some(r) = rows.next().map_err(db_error)? {
        let text = |i| r.get::<_, String>(i).map_err(db_error);
        let value = |i| r.get::<_, i64>(i).map_err(db_error);
        if forbidden == Some(text(2)?.as_str()) {
            return Err(CONFLICT);
        }
        let prior = snapshot(db, owner, space, &text(0)?, value(1)?)?;
        if prior["usable"] != true
            || prior["task"] != text(2)?
            || prior["attempt"] != value(3)?
            || prior["decision"] != value(4)?
            || prior["hash"] != text(5)?
            || prior["proof"] != text(6)?
        {
            usable = false;
        }
    }
    Ok(usable)
}

fn resolve(db: &Connection, owner: &str, d: &Draft) -> Result<Vec<Value>> {
    if !matches!(d.delivery.as_deref(), None | Some("message"))
        || d.bindings.len() > d.sources.len()
        || (d.generation.is_none() && (!d.bindings.is_empty() || d.delivery.is_some()))
    {
        return Err(INVALID);
    }
    let mut selected = Vec::new();
    let mut indices = HashSet::new();
    let mut versions = HashSet::new();
    let mut revising = false;
    for binding in &d.bindings {
        let input = d.sources.get(binding.index).ok_or(INVALID)?;
        if !indices.insert(binding.index) || !versions.insert((&binding.artifact, binding.version))
        {
            return Err(INVALID);
        }
        let value = snapshot(db, owner, &d.space, &binding.artifact, binding.version)?;
        let producer = field(&value, "task")?;
        if producer == d.id {
            return Err(CONFLICT);
        }
        let filename = if value["kind"] == "message" {
            "message.md"
        } else {
            field(&value, "filename")?
        };
        if value["usable"] != true
            || value["hash"] != binding.hash
            || value["decision"] != binding.decision
            || value["output"] != input.text
            || input.name != filename
            || !available(db, owner, &d.space, producer, Some(&d.id))?
        {
            return Err(DENIED);
        }
        match binding.purpose.as_str() {
            "input" => {}
            "revise"
                if !revising
                    && d.action == "report"
                    && d.delivery.is_none()
                    && matches!(filename, "report.md" | "changes-report.md") =>
            {
                let latest = latest(db, owner, &d.space, &binding.artifact)?;
                if latest!=binding.version && !db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM artifact_outputs WHERE owner_id=? AND space_id=?
                        AND deliverable_id=? AND version=? AND task_id=?)",
                    params![owner,d.space,binding.artifact,latest,d.id],|r|r.get::<_,bool>(0)).map_err(db_error)?{
                    return Err(STALE)
                }
                revising = true;
            }
            _ => return Err(INVALID),
        }
        selected.push(value);
    }
    Ok(selected)
}

pub(in crate::local_tasks::store) fn validate(
    db: &Connection,
    owner: &str,
    d: &Draft,
) -> Result<()> {
    resolve(db, owner, d)?;
    Ok(())
}

pub(in crate::local_tasks::store) fn bind(db: &Connection, owner: &str, d: &Draft) -> Result<()> {
    let values = resolve(db, owner, d)?;
    for (binding, value) in d.bindings.iter().zip(values) {
        db.execute("INSERT INTO artifact_inputs(owner_id,space_id,task_id,ordinal,purpose,producer,acceptance_revision,
            decision,deliverable_id,version,sha256,proof) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
            params![owner,d.space,d.id,binding.index as i64,binding.purpose,field(&value,"task")?,number(&value,"attempt")?,
                binding.decision,binding.artifact,binding.version,binding.hash,field(&value,"proof")?]).map_err(db_error)?;
    }
    Ok(())
}
