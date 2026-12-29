//! Project only bounded, well-typed facts. Schema validation alone cannot
//! establish ownership of a source or bind a candidate to its evidence.
use super::*;

pub(super) struct Record {
    pub entry: Value,
    pub evidence: Value,
    pub scope: Value,
    pub decision: bool,
    pub history: bool,
}

pub(super) fn source(h: &Home<'_>, id: &str) -> Value {
    json!([{"space_id":h.space,"resource_ref":digest(&json!([h.owner,id,"input"])),
        "revision":1,"policy_revision":1}])
}

pub(super) fn inference_scope(tx: &Connection, h: &Home<'_>, id: &str) -> Result<Value> {
    if matches!(version(tx)?, 9 | 10 | 11) {
        if let Some(scope) = context::scope(tx, h.owner, &h.space, id)? {
            return Ok(scope);
        }
    }
    Ok(h.scope("local_only", source(h, id)))
}

pub(super) fn read(tx: &Connection, h: &Home<'_>, id: &str) -> Result<Record> {
    let refs = source(h, id);
    let scope = inference_scope(tx, h, id)?;
    let mut stmt = tx
        .prepare(
            "SELECT t.goal,i.model,i.answer,i.status,i.error_code,i.created_at_ms,t.outcome,
            t.budget_json,t.evidence_json,t.result_ref,i.config_revision,i.request_digest
         FROM personal_inference i JOIN personal_text p USING(owner_id,space_id,task_id)
         JOIN tasks t USING(owner_id,space_id,task_id)
         JOIN messages m ON m.owner_id=p.owner_id AND m.space_id=p.space_id
            AND m.message_id=p.message_id AND m.session_id=p.session_id
         WHERE i.owner_id=?1 AND i.space_id=?2 AND i.task_id=?3 AND i.scope_json=?4
            AND p.grant_revision=1 AND p.policy_revision=1 AND p.message_id=?5 AND p.session_id=?7
            AND p.intent_id=?3 AND p.operation_key=?3
            AND t.scope_json=?6 AND t.privacy_mode='sync_to_platform'
            AND m.scope_json=t.scope_json AND m.privacy_mode=t.privacy_mode
            AND m.revision=1 AND m.deleted_at_ms IS NULL AND m.role='human'
            AND t.goal=json_extract(m.body_json,'$.text') AND m.plan_json IS NULL
            AND length(cast(t.goal as blob)) BETWEEN 1 AND 16384
            AND length(cast(t.budget_json as blob))<=8192
            AND length(cast(t.evidence_json as blob))<=8192
            AND ((i.status='running' AND t.state='running')
              OR (i.status='completed' AND ((t.state='needs_review' AND t.outcome='pending')
                OR (t.state='completed' AND t.outcome IN ('accepted','rejected'))))
              OR (i.status IN ('interrupted','failed') AND t.state='failed')
              OR (i.status='stopped' AND t.state='cancelled'))",
        )
        .map_err(storage)?;
    let mut rows = stmt
        .query(params![
            h.owner,
            h.space,
            id,
            scope.to_string(),
            refs[0]["resource_ref"].as_str(),
            h.scope("sync_to_platform", refs.clone()).to_string(),
            h.session
        ])
        .map_err(storage)?;
    let row = rows.next().map_err(storage)?.ok_or(DENIED)?;
    let text: String = row.get(0).map_err(storage)?;
    let model: String = row.get(1).map_err(storage)?;
    let answer: Option<String> = row.get(2).map_err(storage)?;
    let status: String = row.get(3).map_err(storage)?;
    let error: Option<String> = row.get(4).map_err(storage)?;
    let created: i64 = row.get(5).map_err(storage)?;
    let outcome: String = row.get(6).map_err(storage)?;
    let budget: Value = serde_json::from_str(&row.get::<_, String>(7).map_err(storage)?)
        .map_err(|_| UNAVAILABLE)?;
    let evidence: Value = serde_json::from_str(&row.get::<_, String>(8).map_err(storage)?)
        .map_err(|_| UNAVAILABLE)?;
    let result: Option<String> = row.get(9).map_err(storage)?;
    let config: u64 = row.get(10).map_err(storage)?;
    let binding: String = row.get(11).map_err(storage)?;
    let account = budget["account_label"].as_str().ok_or(DENIED)?;
    let instructions = budget["instructions"].as_str().ok_or(DENIED)?;
    let permit = budget
        .get("project_permit")
        .map(|p| p.as_str().ok_or(DENIED))
        .transpose()?;
    let provider = vendor(account, instructions, permit)?;
    let decision_for = budget
        .get("decision_for")
        .map(|v| v.as_str().ok_or(DENIED))
        .transpose()?;
    let request = Claim {
        id,
        text: &text,
        model: &model,
        account,
        instructions,
        now_ms: created,
        decision_for,
        team: budget.get("team"),
    };
    let attempt = &budget["attempts"][id];
    let usage = &attempt["usage"];
    let current = request_digest(
        h,
        config,
        &request,
        permit,
        budget["context_digest"].as_str(),
    );
    let history = budget.get("history_v1").is_some();
    if history {
        let part = &budget["history_v1"];
        if !matches!(version(tx)?,9|10|11) || permit.is_some() || decision_for.is_some() || request.team.is_some() ||
            part["current"]!=current || !tx.query_row::<bool,_,_>(
             "SELECT EXISTS(SELECT 1 FROM history_attempts a JOIN history_operations o USING(owner_id,space_id,op_ref)
              WHERE a.owner_id=?1 AND a.space_id=?2 AND a.task_id=?3 AND a.session_id=?4 AND a.config_revision=?5
              AND a.model=?6 AND a.request_digest=?7 AND a.wire_digest=?8 AND a.approval_digest=?9
              AND a.preference_digest=?10 AND o.action='send' AND o.op_key=?3 AND o.request_digest=?7)",
              params![h.owner,h.space,id,h.session,config,model,binding,part["wire"].as_str(),
              part["approval"].as_str(),budget["context_digest"].as_str()], |r|r.get(0)).map_err(storage)? {
            return Err(DENIED)
        }
    } else if current != binding || scope != h.scope("local_only", refs) {
        return Err(DENIED);
    }
    if !(1..(1_i64 << 53) - 120_000).contains(&created)
        || !model.bytes().all(|b| {
            b.is_ascii_alphanumeric() || b"._:-".contains(&b) || (permit.is_some() && b == b'/')
        })
        || (permit.is_some()
            && (attempt["channel"] != "api_project"
                || attempt["provider"] != json!(provider)
                || attempt["auth_method"] != "api_key"
                || request.team.is_some()
                || decision_for.is_some()))
        || (permit.is_none() && attempt["channel"] != "chatgpt_plan")
        || budget["request_digest"] != binding
        || budget["deadline_ms"] != created + 120_000
        || attempt["config_revision"] != config
        || attempt["status"] != status
        || !["input", "output", "total"]
            .iter()
            .all(|k| usage.get(*k).is_some_and(|v| v.is_null() || v.is_u64()))
    {
        return Err(DENIED);
    }
    if let Some(value) = &answer {
        let hash = digest(&json!([id, value]));
        if result.as_ref() != Some(&hash)
            || evidence != json!([{"kind":"text","result_ref":hash,"scope":scope}])
        {
            return Err(DENIED);
        }
    }
    let link = request.team.cloned();
    let mut entry = json!({"id":id,"text":text,"model":model,"account":account,"answer":answer,"status":status,
        "error":error,"created_at_ms":created,"outcome":outcome,
        "response_info":ResponseInfo::project(&attempt["response_info"]),
        "input":usage["input"],"output":usage["output"],"total":usage["total"]});
    if let Some(link) = link {
        entry["team"] = link;
    }
    Ok(Record {
        entry,
        evidence,
        scope,
        decision: decision_for.is_some(),
        history,
    })
}
