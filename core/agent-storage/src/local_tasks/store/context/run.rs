//! A unit can be charged only once. Every grant and dependency is checked
//! inside a short transaction, before calling a local executor outside SQLite.
use super::*;
use std::sync::{atomic::AtomicBool, Arc};
type Stop = Arc<AtomicBool>;
use crate::local_tasks::Output;

fn claim(
    executors: Executors,
    db: &Connection,
    stop: &Stop,
    owner: &str,
    d: &Draft,
    key: &str,
    n: usize,
    input: &str,
    permit: Option<&workers::Permit>,
) -> Result<(Value, Option<Value>)> {
    let (tx, _resources) = workers::claim(db, key, stop, permit, owner, d)?;
    let methods = bots::assignment::validate_step(&tx, owner, d, key, permit)?;
    transition::enabled(&tx, owner, &d.space)?;
    record::authorize(&tx, owner, d, None)?;
    outcomes::validate(&tx, owner, d)?;
    projections::readable(&tx, owner, &d.space, &d.id)?;
    let route = pinned(executors, &tx, owner, d, key)?;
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
    knowledge::claim(&tx, owner, d, key, &route)?;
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
    if let Some(p) = permit {
        p.commit(key, tx)?;
    } else {
        tx.commit().map_err(db_error)?;
    }
    events::notify();
    Ok((route, methods))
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
    events::notify();
    Ok(hash)
}

fn verify(
    executors: Executors,
    d: &Draft,
    candidate: &str,
    route: &Value,
    stop: &Stop,
) -> Result<String> {
    let base = d.sources.first().ok_or(INVALID)?;
    let cases = route["cases"].as_array().ok_or(INVALID)?;
    if cases.is_empty() {
        return Err("ERR_VERIFICATION_REQUIRED");
    }
    let results = (executors.verify_cases)(&base.name, &base.text, candidate, cases, stop)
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
    executors: Executors,
    db: &Connection,
    owner: &str,
    d: &Draft,
    key: &str,
    stop: &Stop,
    permit: Option<&workers::Permit>,
) -> Result<Output> {
    let initial = digest(d);
    let (route, methods) = claim(executors, db, stop, owner, d, key, 1, &initial, permit)?;
    let mut out = match d.executor.as_deref().unwrap_or("tool") {
        "tool" | "inspect" | "poster" | "skill" => (executors.produce)(d, None)?,
        "checked_patch" => {
            let mut patch = (executors.produce)(d, None)?;
            let hash = complete(db, stop, key, 1, &patch.output, &patch.evidence)?;
            claim(executors, db, stop, owner, d, key, 2, &hash, permit)?;
            let evidence = verify(executors, d, &d.sources[1].text, &route, stop)?;
            let checked = complete(db, stop, key, 2, &d.sources[1].text, &evidence)?;
            claim(executors, db, stop, owner, d, key, 3, &checked, permit)?;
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
    if let Some(policy) = route["knowledgePolicy"].as_array() {
        for (i, p) in policy.iter().enumerate() {
            if p["status"] != "used" {
                let reason = if p["status"] == "capacity" {
                    "容量不足"
                } else {
                    "不可用"
                };
                out.evidence
                    .push_str(&format!(" 第 {} 条可选引用因{}已略过。", i + 1, reason));
            }
        }
    }
    if let Some(entries) = route["knowledge"].as_array().filter(|x| !x.is_empty()) {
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
    if let Some(turn) = route.get("turn") {
        if let Some(name) = turn["skill"]["name"].as_str() {
            out.evidence.push_str(&format!(
                " 本机会话参考技能「{name}」v{}，未执行脚本。",
                turn["skill"]["version"]
            ));
        }
        if turn["preferences"]
            .as_array()
            .is_some_and(|v| v.iter().any(|s| s == "详细说明步骤与依据"))
        {
            out.evidence.push_str(&format!(
                " 已逐一核对 {} 份输入快照，输出 SHA-256  {}",
                d.sources.len(),
                sha256(out.output.as_bytes())
            ));
        }
    }
    let receipt = if let Some(methods) = methods {
        bots::assignment::verify_methods(&methods, &d.goal, &mut out)?;
        bots::method_receipts::completion(db, key, &sha256(out.output.as_bytes()))?
    } else {
        None
    };
    let result = receipt.as_ref().map_or(&out.output, |r| &r.raw);
    complete(db, stop, key, 1, result, &out.evidence)?;
    Ok(out)
}
