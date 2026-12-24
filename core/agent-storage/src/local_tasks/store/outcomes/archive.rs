//! Append all files or message outputs in the same transaction as the journal result.
use super::*;

fn patch_report(d: &Draft, patch: &Value, hash: &str) -> Result<Value> {
    let mut output = format!(
        "# 变更报告\n\n{}\n\n{}\n\n补丁 SHA-256  {}\n\n",
        d.goal,
        field(patch, "evidence")?,
        hash
    );
    for (number, source) in d.sources.iter().enumerate() {
        output.push_str(&format!(
            "{} · {} · SHA-256  {}\n",
            number + 1,
            source.name,
            sha256(source.text.as_bytes())
        ));
    }
    if d.executor.as_deref() == Some("checked_patch") {
        output.push_str("\n核验范围以本次执行证据记录的用例为准，未写回原件。\n");
    } else {
        output.push_str("\n本报告基于两个本机快照和生成的差异，未编译、运行测试或写回原件。\n");
    }
    Ok(json!({"filename":"changes-report.md","output":output,
        "evidence":format!("已记录 {} 个输入版本及补丁摘要。", d.sources.len())}))
}

// The task revision here is the post-delivery revision, frozen before review.
// Rework appends a new version. Revising an accepted report starts a new task
// bound to that version and cannot replace someone else's newer output.
pub(in crate::local_tasks::store) fn deliver(
    db: &Connection,
    owner: &str,
    d: &Draft,
    attempt: i64,
    revision: i64,
    reference: &str,
    candidate: &Value,
) -> Result<()> {
    let local = lifecycle::source(owner, &d.space, &d.id, None, attempt)
        .1
        .to_string();
    let hash = sha256(field(candidate, "output")?.as_bytes());
    let primary = d.bindings.iter().find(|b| b.purpose == "revise");
    let (artifact, version) = match primary {
        Some(binding) => {
            let latest = latest(db, owner, &d.space, &binding.artifact)?;
            if latest != binding.version {
                // A new attempt of this same task can supersede its own unreviewed candidate.
                let previous:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM artifact_outputs WHERE owner_id=? AND space_id=?
                    AND deliverable_id=? AND version=? AND task_id=? AND attempt<?)",
                    params![owner,d.space,binding.artifact,latest,d.id,attempt],|r|r.get(0)).map_err(db_error)?;
                if !previous {
                    return Err(STALE);
                }
            }
            (
                binding.artifact.clone(),
                latest.checked_add(1).ok_or(STALE)?,
            )
        }
        None => (digest(&(owner, &d.space, &d.id, "deliverable")), attempt),
    };
    let mut outputs = vec![(
        artifact,
        version,
        "main",
        reference.to_owned(),
        candidate.clone(),
    )];
    if d.action == "patch" && d.delivery.is_none() {
        let report = patch_report(d, candidate, &hash)?;
        let reference = digest(&(owner, &d.space, &d.id, "report", attempt));
        record::message(
            db,
            owner,
            d,
            &reference,
            "assistant",
            report.clone(),
            &local,
        )?;
        let proof = lifecycle::proof(
            d,
            &reference,
            &sha256(field(&report, "output")?.as_bytes()),
            field(&report, "evidence")?,
            attempt,
        );
        if db
            .execute(
                "UPDATE tasks SET evidence_json=json_insert(evidence_json,'$[#]',json(?))
            WHERE owner_id=? AND space_id=? AND task_id=? AND state='completed' AND revision=?",
                params![proof.to_string(), owner, d.space, d.id, revision],
            )
            .map_err(db_error)?
            != 1
        {
            return Err(STALE);
        }
        outputs.push((
            digest(&(owner, &d.space, &d.id, "report")),
            attempt,
            "report",
            reference,
            report,
        ));
    }
    for (id, version, slot, reference, body) in &outputs {
        let hash = sha256(field(body, "output")?.as_bytes());
        db.execute("INSERT INTO deliverables(owner_id,space_id,task_id,deliverable_id,version,resource_ref,
            sha256,state,privacy_mode,scope_json) VALUES(?,?,?,?,?,?,?,'ready','local_only',?)",
            params![owner,d.space,d.id,id,version,reference,hash,local]).map_err(db_error)?;
        db.execute("INSERT INTO artifact_outputs(owner_id,space_id,deliverable_id,version,task_id,attempt,task_revision,slot,candidate_digest)
            VALUES(?,?,?,?,?,?,?,?,?)",params![owner,d.space,id,version,d.id,attempt,revision,slot,digest(body)]).map_err(db_error)?;
    }
    for (id, version, ..) in outputs {
        projections::enqueue(db, owner, &d.space, &d.id, &id, version)?;
    }
    Ok(())
}
