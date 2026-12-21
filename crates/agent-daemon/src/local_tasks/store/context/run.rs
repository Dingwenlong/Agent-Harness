//! A unit can be charged only once. Every grant and dependency is checked
//! inside a short transaction, before calling a local executor outside SQLite.
use super::*;
use std::sync::{atomic::AtomicBool, Arc};
type Stop = Arc<AtomicBool>;
use crate::local_tasks::Output;
use agent_proto::workspace::{Material, Work};

fn claim(
    db: &Connection,
    stop: &Stop,
    owner: &str,
    d: &Draft,
    key: &str,
    n: usize,
    input: &str,
) -> Result<()> {
    let tx = workers::gate(db, key, stop)?;
    transition::enabled(&tx, owner, &d.space)?;
    record::authorize(&tx, owner, d, None)?;
    outcomes::validate(&tx, owner, d)?;
    projections::readable(&tx, owner, &d.space, &d.id)?;
    pinned(&tx, owner, d, key)?;
    let charged=tx.execute("UPDATE task_units AS u SET state='running',input_hash=?3,used=max_calls
        WHERE execution_id=?1 AND ordinal=?2 AND state='queued' AND used=0
          AND (dependency IS NULL OR EXISTS(SELECT 1 FROM task_units x WHERE x.execution_id=?1
              AND x.ordinal=u.dependency AND x.state='completed' AND x.output_hash=?3))
          AND EXISTS(SELECT 1 FROM task_runs r JOIN tasks t USING(owner_id,space_id,task_id)
              JOIN tool_journal j ON j.execution_id=r.execution_id
              WHERE r.execution_id=?1 AND t.acceptance_revision=r.attempt AND t.state='running'
              AND j.state='dispatched' AND t.outcome='pending' AND json_extract(t.grant_json,'$.hold') IS NULL)",
        params![key,n,input]).map_err(db_error)?;
    if charged != 1 {
        return Err(STALE);
    }
    // Reserve before inference. A crash cannot erase a spend or reset it
    // when the user revises the goal of the same root task.
    let calls: i64 = tx
        .query_row(
            "SELECT used FROM task_units WHERE execution_id=? AND ordinal=?",
            params![key, n],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if calls>0 && tx.execute("UPDATE tasks SET budget_json=json_set(budget_json,
        '$.model_spent',json_extract(budget_json,'$.model_spent')+?4)
        WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND state='running'
        AND json_extract(budget_json,'$.model_spent')+?4 <= json_extract(budget_json,'$.max_model_attempts')",
        params![owner,d.space,d.id,calls]).map_err(db_error)?!=1 {return Err("ERR_ATTEMPT_LIMIT")}
    tx.commit().map_err(db_error)
}
fn complete(
    db: &Connection,
    stop: &Stop,
    key: &str,
    n: usize,
    output: &str,
    evidence: &str,
) -> Result<String> {
    let hash = sha256(output.as_bytes());
    let tx = workers::gate(db, key, stop)?;
    if tx.execute("UPDATE task_units SET state='completed',output_hash=?,evidence=? WHERE execution_id=? AND ordinal=? AND state='running'",
        params![hash,evidence,key,n]).map_err(db_error)?!=1{return Err(STALE)}
    tx.commit().map_err(db_error)?;
    Ok(hash)
}

fn inspect(d: &Draft) -> Result<Output> {
    use agent_kernel::studio;
    studio::plugins::catalog().map_err(|_| MISSING)?;
    let materials = d
        .sources
        .iter()
        .enumerate()
        .map(|(i, s)| Material {
            id: (i + 1) as i64,
            version: 1,
            name: s.name.clone(),
            mime: "text/plain".into(),
            text: None,
            raster_base64: None,
            bytes: s.text.len() as i64,
            hash: sha256(s.text.as_bytes()),
        })
        .collect::<Vec<_>>();
    let product =
        studio::produce(Work::Inspect, "资料检查", &materials, &[]).map_err(|_| MISSING)?;
    Ok(Output {
        output: String::from_utf8(product.bytes).map_err(|_| INVALID)?,
        filename: "inspection.md".into(),
        evidence: format!(
            "{}，已核对 {} 份快照的元数据，未读取正文内容用于分类。",
            INSPECT,
            materials.len()
        ),
    })
}

fn summarize(d: &Draft) -> Result<Output> {
    let mut output = String::from("# 资料摘要\n");
    let mut truncated = 0;
    for (i, s) in d.sources.iter().enumerate() {
        let paragraph = s.text.trim().split("\n\n").next().ok_or(INVALID)?.trim();
        let excerpt = paragraph.chars().take(480).collect::<String>();
        let gap = excerpt != s.text.trim();
        truncated += usize::from(gap);
        output.push_str(&format!(
            "\n## {} · {}\n\n{}\n\n摘要依据 · {}{}\n",
            i + 1,
            s.name,
            excerpt,
            sha256(s.text.as_bytes()),
            if gap {
                " · 仅摘录首段，余文待核对"
            } else {
                ""
            }
        ));
    }
    Ok(Output {
        output,
        filename: "summary.md".into(),
        evidence: format!(
            "{SKILL}，共 {} 份来源，{truncated} 份为节选。",
            d.sources.len()
        ),
    })
}

fn verify(d: &Draft, candidate: &str, route: &Value, stop: &Stop) -> Result<String> {
    let base = d.sources.first().ok_or(INVALID)?;
    let cases = route["cases"].as_array().ok_or(INVALID)?;
    if cases.is_empty() {
        return Err("ERR_VERIFICATION_REQUIRED");
    }
    let results = crate::chief::project_cases(&base.name, &base.text, candidate, cases, stop)
        .map_err(|e| match e {
            agent_proto::Error::Invalid => "ERR_CASE_FAILED",
            _ => "ERR_VERIFIER_UNAVAILABLE",
        })?;
    if results["failed"].is_string() {
        return Err("ERR_CASE_FAILED");
    }
    Ok(format!(
        "QuickJS 隔离编译和候选行为验证，共 {} 例，其中旧版回归 {} 例。证据摘要 {}",
        cases.len(),
        cases.iter().filter(|c| c["keep"] == true).count(),
        digest(&results)
    ))
}

pub(in crate::local_tasks::store) fn execute(
    db: &Connection,
    owner: &str,
    d: &Draft,
    key: &str,
    stop: &Stop,
) -> Result<Output> {
    let route = pinned(db, owner, d, key)?;
    let initial = digest(d);
    claim(db, stop, owner, d, key, 1, &initial)?;
    let mut out = match d.executor.as_deref().unwrap_or("tool") {
        "tool" => produce(d)?,
        "inspect" => inspect(d)?,
        "poster" => poster::render(d)?,
        "skill" => summarize(d)?,
        "checked_patch" => {
            let mut patch = produce(d)?;
            let hash = complete(db, stop, key, 1, &patch.output, &patch.evidence)?;
            claim(db, stop, owner, d, key, 2, &hash)?;
            let evidence = verify(d, &d.sources[1].text, &route, stop)?;
            let checked = complete(db, stop, key, 2, &d.sources[1].text, &evidence)?;
            claim(db, stop, owner, d, key, 3, &checked)?;
            patch
                .evidence
                .push_str(&format!(" {evidence} 核验版本 SHA-256  {checked}"));
            complete(db, stop, key, 3, &patch.output, &patch.evidence)?;
            return Ok(patch);
        }
        _ => return Err(MISSING),
    };
    let required = route["required"].as_str().ok_or(DENIED)?;
    if !required.is_empty() && !out.output.contains(required) {
        return Err(RULE);
    }
    if let Some(entries) = route["knowledge"].as_array() {
        out.output.push_str("\n\n## 引用知识\n");
        for entry in entries {
            let field = |key: &str| entry[key].as_str().ok_or(DENIED);
            out.output.push_str(&format!(
                "\n- {} · v{}（{} · v{}，{}）\n  {}\n",
                field("name")?,
                entry["version"],
                field("filename")?,
                entry["sourceVersion"],
                field("location")?,
                field("body")?.replace('\n', "\n  ")
            ));
        }
        out.evidence
            .push_str(&format!(" 已固定 {} 条知识依据。", entries.len()));
    }
    complete(db, stop, key, 1, &out.output, &out.evidence)?;
    Ok(out)
}
