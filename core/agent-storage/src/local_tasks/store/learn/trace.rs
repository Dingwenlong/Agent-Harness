//! Extract a reusable procedure from trusted tool identities, reviewed evidence
//! and execution order. Never put raw goals, attachments, model output, tool
//! arguments, code, account labels or a prior permission into a skill.
use super::*;
use agent_proto::local_tasks::{INSPECT, POSTER, SKILL};

pub(super) struct Trace {
    pub pinned: Value,
    pub title: &'static str,
    pub steps: Vec<&'static str>,
    pub seal: String,
}

fn procedure(tool: &str) -> Result<(&'static str, &'static str)> {
    Ok(match tool {
        "checklist" => (
            "待办整理",
            "按目标拆分可逐项核对的待办，合并重复事项，保留必要的先后顺序。",
        ),
        "report" => (
            "资料覆盖报告",
            "按原始顺序整理资料，逐项标注出处，单列缺失项和待确认项。",
        ),
        "patch" | "diff" => (
            "版本差异分析",
            "按原版、候选版的顺序对比差异，分别说明新增与移除内容，保留原件。",
        ),
        "review" => (
            "源码检查",
            "静态检查选定版本，列明问题位置、影响及需要人工复核的事项。",
        ),
        "explain" => (
            "变更说明",
            "只引用通过验证的版本，说明差异和仍需留意的限制。",
        ),
        "inspect" => ("输入核对", "核对本次输入的数量和格式，不足时先向用户确认。"),
        "measure" => ("范围核对", "统计候选结果的规模，核对是否超过交付要求。"),
        "dedupe" => (
            "重复项整理",
            "按内容合并重复项，同时保留每个原始来源的对应关系。",
        ),
        "prepare" => ("准备候选", "根据已确认的输入生成待核对的候选结果。"),
        "verify" => ("交付验证", "逐项核对验收条件和覆盖范围，明确标注未通过项。"),
        "finish" => ("提交验收", "汇总核对结果和证据，保留可追溯的交付版本。"),
        INSPECT => ("资料检查", "仅用所选版本的元数据核对大小和重复分组。"),
        POSTER => (
            "海报制作",
            "核对标题及封面使用权限，生成候选海报并检查版面。",
        ),
        SKILL => ("逐份摘要", "按来源分别列出摘要、证据和缺口，保留原始序号。"),
        "calculate" => (
            "计算复核",
            "确认运算对象、单位与顺序，计算并复核结果与精度。",
        ),
        "text_stats" => ("文本统计", "确认统计范围和计数单位，再核对文本统计结果。"),
        "group_items" => (
            "分组汇总",
            "核对分组规则，归类条目，验证分组总数与输入条目数一致。",
        ),
        "file_excerpt" => (
            "文件片段核验",
            "只核对获准片段，标明引用范围，避免从节选推断整份文件。",
        ),
        "list_directory" => (
            "授权清单核验",
            "按本次获准范围列出清单，区分未授权项和确实不存在的内容。",
        ),
        "knowledge_search" => (
            "已选知识检索",
            "限定已选知识，核查版本和适用条件，标注未找到依据的结论。",
        ),
        "tool_search" => (
            "工具发现",
            "按任务需求筛选可用工具，选择前核对权限和输入限制。",
        ),
        "answer" => (
            "文本回答",
            "围绕本次目标组织回答，列明依据，区分已知信息和待核实事项。",
        ),
        "criteria" => (
            "分工交付与复核",
            "先把目标拆成可独立核对的验收条件，明确每一条需要的证据。",
        ),
        "revise" => (
            "返工",
            "逐项核对未通过的原因和修改建议，修订后重新交付完整候选。",
        ),
        "recheck" => (
            "独立复核",
            "结合本机检查，按原验收条件逐项复核最终候选，再交由用户验收。",
        ),
        "answer_list" => (
            "分项回答",
            "先概括结论，再分条列出依据和行动项。检查每条是否回应原始问题。",
        ),
        "answer_code" => (
            "代码示例说明",
            "分开说明前提、示例与预期行为。代码块仅供阅读，注明未经实测的部分。",
        ),
        _ => return Err(DENIED),
    })
}

fn passed(answer: &str, criteria: usize) -> bool {
    (1..=4).contains(&criteria)
        && answer.lines().count() == criteria
        && answer.lines().enumerate().all(|(n, row)| {
            let mut fields = row.split('|').map(str::trim);
            fields.next() == Some((n + 1).to_string().as_str())
                && fields.next() == Some("通过")
                && fields.next().is_some_and(|s| {
                    (2..=60).contains(&s.chars().count()) && s.chars().any(char::is_alphanumeric)
                })
                && fields.next().is_none()
        })
}

// The personal ledger reviews the team root, but only the final Sol candidate
// receives the human outcome. Validate its entire chain again at each load.
fn team(
    db: &Connection,
    ctx: Context<'_>,
    id: &str,
    link: &Value,
    records: &mut Vec<String>,
) -> Result<usize> {
    let root = link["root"]
        .as_str()
        .filter(|s| valid_id(s))
        .ok_or(DENIED)?;
    let step = link["step"]
        .as_u64()
        .filter(|s| matches!(s, 2 | 4 | 6 | 8))
        .ok_or(DENIED)? as usize;
    let mut statement = db.prepare(
        "SELECT t.task_id,t.goal,i.answer,i.model,i.request_digest,t.result_ref,
         json_extract(t.budget_json,'$.team'),json_extract(t.budget_json,'$.account_label'),
         t.state,t.outcome FROM tasks t
         JOIN personal_text p USING(owner_id,space_id,session_id,task_id)
         JOIN personal_inference i USING(owner_id,space_id,task_id)
         JOIN messages m USING(owner_id,space_id,session_id,message_id)
         WHERE t.owner_id=? AND t.space_id=? AND t.session_id=? AND json_extract(t.budget_json,'$.team.root')=?
         AND p.grant_revision=1 AND p.policy_revision=1 AND i.status='completed'
         AND m.deleted_at_ms IS NULL AND m.role='human' AND m.scope_json=t.scope_json
         AND t.privacy_mode='sync_to_platform' AND m.privacy_mode=t.privacy_mode
         AND json_extract(m.body_json,'$.text')=t.goal AND m.revision=1
         AND json_type(t.budget_json,'$.decision_for') IS NULL AND json_type(t.budget_json,'$.project_permit') IS NULL
         AND json_extract(t.budget_json,'$.attempts.'||t.task_id||'.channel')='chatgpt_plan'
         AND json_extract(t.budget_json,'$.request_digest')=i.request_digest
         ORDER BY json_extract(t.budget_json,'$.team.step') LIMIT 10"
    ).map_err(db_error)?;
    let mut rows = statement
        .query([ctx.owner, ctx.space, ctx.sid, root])
        .map_err(db_error)?;
    let mut previous = Value::Null;
    let mut account = None;
    let mut criteria = 0;
    let mut frozen = None;
    let mut check_key = None;
    for n in 1..=step + 1 {
        let row = rows.next().map_err(db_error)?.ok_or(DENIED)?;
        let text = |i| row.get::<_, String>(i).map_err(db_error);
        let (task, goal, answer) = (text(0)?, text(1)?, text(2)?);
        let current = record::parse(&text(6)?)?;
        let label = text(7)?;
        let candidate = n == step;
        if n == 1 {
            criteria = answer.lines().count();
            if let Some((_, raw)) = goal.split_once('\n') {
                let brief = record::parse(raw)?;
                if let Some(value) = brief.get("max_repairs") {
                    let repairs = value.as_u64().filter(|v| *v <= 2).ok_or(DENIED)? as usize;
                    if step > 2 + repairs * 2 {
                        return Err(DENIED);
                    }
                    frozen = Some((goal.clone(), answer.clone()));
                }
            }
        } else if let Some((brief, conditions)) = &frozen {
            if n % 2 == 0 {
                check_key = Some(agent_proto::team_candidate_key(
                    root, brief, conditions, &task, &answer,
                ));
            } else if current["gate"]["candidate"].as_str() != check_key.take().as_deref() {
                return Err(DENIED);
            }
        }
        if n > 1
            && n % 2 == 1
            && (current["gate"]["ok"] == true && passed(&answer, criteria)) != (n == step + 1)
        {
            return Err(DENIED);
        }
        let expected = if n == 1 {
            root.to_owned()
        } else {
            digest(&("chatgpt_team_v1", root, n))[..32].to_owned()
        };
        if task != expected
            || candidate != (task == id)
            || current["step"] != n
            || current["previous"] != previous
            || text(3)?
                != if n % 2 == 0 {
                    "gpt-6.2-sol"
                } else {
                    "gpt-6.3-astra"
                }
            || account.get_or_insert_with(|| label.clone()) != &label
            || text(5)? != digest(&(&task, &answer))
            || text(8)?
                != if candidate {
                    "completed"
                } else {
                    "needs_review"
                }
            || text(9)? != if candidate { "accepted" } else { "pending" }
        {
            return Err(DENIED);
        }
        previous = json!(digest(&(&task, &goal, &answer, &current)));
        records.push(digest(&(previous.clone(), text(4)?)));
    }
    if rows.next().map_err(db_error)?.is_some() {
        return Err(DENIED);
    }
    Ok(step / 2 - 1)
}

pub(super) fn extract(db: &Connection, ctx: Context<'_>, id: &str) -> Result<Trace> {
    let trace = one(db, ctx, id)?;
    ancestry::parents(db, ctx, &trace.pinned)?;
    Ok(trace)
}

pub(super) fn one(db: &Connection, ctx: Context<'_>, id: &str) -> Result<Trace> {
    let Context { owner, space, sid } = ctx;
    if !valid_id(id) {
        return Err(INVALID);
    }
    ctx.authorize(db)?;
    let (kind,revision,attempt,evidence,evaluation):(String,i64,i64,String,String)=db.query_row(
        "SELECT t.privacy_mode,t.revision,t.acceptance_revision,t.evidence_json,t.evaluation_json
         FROM tasks t JOIN task_writers w USING(owner_id,space_id,task_id)
         WHERE t.owner_id=? AND t.space_id=? AND t.session_id=? AND t.task_id=?
           AND t.parent_task_id IS NULL AND t.state='completed' AND t.outcome='accepted'
           AND w.writer='core' AND t.evaluation_revision=1 AND t.result_ref IS NOT NULL
           AND NOT EXISTS(SELECT 1 FROM unsettled_roots u WHERE u.owner_id=t.owner_id AND u.space_id=t.space_id AND u.task_id=t.task_id)",
        [owner,space,sid,id],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))
    ).optional().map_err(db_error)?.ok_or(DENIED)?;
    let facts = record::parse(&evidence)?;
    let review = record::parse(&evaluation)?;
    let mut tools = Vec::<String>::new();
    let mut records = Vec::<String>::new();
    let local = kind == "local_only";
    // Ordinary publication cannot represent a model member's delivery
    // proof or a CTSK 10 member's untracked method dependencies.
    let member = bots::assignment::reserved(db, owner, space, id)?;
    if member && (!local || !bots::learning::installed(db)?) {
        return Err(DENIED);
    }
    let mut action = String::from("answer");
    let mut revisions = None;
    let mut pinned = Value::Null;
    if local {
        let entry = lifecycle::detail(db, owner, space, id)?;
        // This publisher cannot preserve a B3 dependency on a local memory.
        if !entry["routing"]["turn"]["learning"].is_null() || (member && entry["managed"] != 1) {
            return Err(DENIED);
        }
        pinned = entry["routing"]["turn"]["skill"].clone();
        let (proof, _) = outcomes::evidence_digest(owner, space, id, attempt, &facts, &entry)?;
        let reviewed=db.query_row(
            "SELECT EXISTS(SELECT 1 FROM feedback_events WHERE owner_id=? AND space_id=? AND task_id=?
                AND event_type='task.review' AND privacy_mode='local_only'
                AND json_extract(payload_json,'$.outcome')='accepted'
                AND json_extract(payload_json,'$.evidence_digest')=?
                AND json_extract(payload_json,'$.hash')=?)",
            params![owner,space,id,proof,entry["hash"].as_str().ok_or(DENIED)?],|r|r.get::<_,bool>(0)
        ).map_err(db_error)?;
        if !reviewed
            || entry["invalidated"] == true
            || entry["outcome"] != "accepted"
            || review["evidence_digest"] != proof
            || review["checks"][0]["verdict"] != "pass"
        {
            return Err(DENIED);
        }
        action = entry["action"].as_str().ok_or(DENIED)?.into();
        if entry["managed"] == 1 {
            let (d, execution, _) = lifecycle::current(db, owner, space, id)?;
            if member {
                if !pinned.is_null() {
                    return Err(DENIED);
                }
                pinned = ancestry::assigned(db, ctx, &execution)?;
                if !pinned.is_null() {
                    records.push(digest(&pinned));
                }
            }
            outcomes::validate(db, owner, &d)?;
            let text = |key: &str| entry[key].as_str().map(str::to_owned).ok_or(DENIED);
            context::verify_units(
                db,
                &d,
                &execution,
                &entry["routing"],
                &crate::local_tasks::Output {
                    output: text("output")?,
                    filename: text("filename")?,
                    evidence: text("evidence")?,
                },
            )?;
            let mut stmt=db.prepare("SELECT unit,u.input_hash,u.output_hash,u.state,a.state
              FROM task_units u JOIN approvals a USING(execution_id) WHERE u.execution_id=? ORDER BY ordinal").map_err(db_error)?;
            let mut rows = stmt.query([execution]).map_err(db_error)?;
            while let Some(r) = rows.next().map_err(db_error)? {
                let field = |i| r.get::<_, String>(i).map_err(db_error);
                if field(3)? != "completed" || field(4)? != "consumed" {
                    return Err(DENIED);
                }
                tools.push(field(0)?);
                records.push(digest(&(field(1)?, field(2)?)));
            }
            if tools.is_empty() {
                return Err(DENIED);
            }
        }
    } else {
        let permit = cloud::permit(db, owner, space, sid)?;
        if !cloud::allowed(db, owner, space, sid, &permit)? {
            return Err(DENIED);
        }
        let (answer, result, receipt, budget): (String, String, String,String) = db
            .query_row(
                "SELECT i.answer,t.result_ref,i.request_digest,t.budget_json
             FROM tasks t JOIN personal_text p USING(owner_id,space_id,task_id,session_id)
             JOIN personal_inference i USING(owner_id,space_id,task_id)
             JOIN messages m USING(owner_id,space_id,session_id,message_id)
             WHERE t.owner_id=? AND t.space_id=? AND t.session_id=? AND t.task_id=?
             AND instr(t.goal,'Centaurus · 复盘建议 v1'||char(10))<>1
             AND json_type(t.budget_json,'$.history_v1') IS NULL
             AND json_extract(i.scope_json,'$.privacy_mode')='local_only'
             AND p.grant_revision=1 AND p.policy_revision=1 AND i.status='completed'
             AND m.deleted_at_ms IS NULL AND m.role='human' AND m.scope_json=t.scope_json
             AND t.privacy_mode='sync_to_platform' AND m.privacy_mode=t.privacy_mode
             AND json_extract(m.body_json,'$.text')=t.goal AND m.revision=1
             AND i.scope_json=json_extract(t.evaluation_json,'$.scope')
             AND json_extract(t.budget_json,'$.request_digest')=i.request_digest
             AND json_type(t.budget_json,'$.decision_for') IS NULL
             AND ((json_extract(t.budget_json,'$.project_permit')=? AND json_type(t.budget_json,'$.team') IS NULL
             AND json_extract(t.budget_json,'$.account_label') IN ('Claude','Gemini','DeepSeek')
             AND json_extract(t.budget_json,'$.attempts.'||t.task_id||'.channel')='api_project'
             AND json_extract(t.budget_json,'$.attempts.'||t.task_id||'.auth_method')='api_key')
             OR (json_type(t.budget_json,'$.project_permit') IS NULL
             AND json_extract(t.budget_json,'$.account_label') GLOB 'ChatGPT [0-9][0-9][0-9][0-9]'
             AND json_extract(t.budget_json,'$.attempts.'||t.task_id||'.channel')='chatgpt_plan'))",
                [owner, space, sid, id, &permit],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?,r.get(3)?)),
            )
            .optional()
            .map_err(db_error)?
            .ok_or(DENIED)?;
        if review["checks"][0]["passed"] != true
            || review["checks"][0]["kind"] != "human"
            || review["task_id"] != id
            || review["evidence_digest"] != digest(&facts)
            || facts[0]["result_ref"] != result
            || result != digest(&json!([id, answer]))
        {
            return Err(DENIED);
        }
        if let Some(link) = record::parse(&budget)?.get("team") {
            revisions = Some(team(db, ctx, id, link, &mut records)?);
        }
        if answer.contains("```") {
            action = "answer_code".into()
        } else if answer
            .lines()
            .filter(|line| line.trim_start().starts_with("- "))
            .take(2)
            .count()
            == 2
        {
            action = "answer_list".into()
        }
        records.push(receipt);
    }

    // Use only the current accepted attempt. Previous failed runs are not a recipe.
    let mut stmt = db
        .prepare(
            "SELECT j.tool_name,j.tool_version,j.request_hash,j.result_hash,j.state,
          j.step,j.result_json,a.state,r.state FROM tool_journal j
          LEFT JOIN approvals a USING(owner_id,space_id,execution_id)
          LEFT JOIN api_rounds r ON r.owner_id=j.owner_id AND r.space_id=j.space_id
            AND r.task_id=j.task_id AND r.round=j.step
        WHERE j.owner_id=? AND j.space_id=? AND j.session_id=? AND j.task_id=?
        AND (j.tool_version!='project_local_v3' OR j.step=?)
        ORDER BY j.step,j.call_ordinal,j.execution_id LIMIT 65",
        )
        .map_err(db_error)?;
    let mut rows = stmt
        .query(params![owner, space, sid, id, attempt])
        .map_err(db_error)?;
    while let Some(r) = rows.next().map_err(db_error)? {
        let field = |i| r.get::<_, String>(i).map_err(db_error);
        if field(4)? != "completed" || records.len() >= 64 {
            return Err(DENIED);
        }
        let (tool, version) = (field(0)?, field(1)?);
        records.push(digest(&(&tool, &version, field(2)?, field(3)?)));
        match (local, version.as_str(), tool.as_str()) {
            (true, "project_local_v3", _) if tool == action && !tools.is_empty() => {}
            (true, "project_loop_call_v1", "model") => {}
            (true, "project_loop_v1", _) => tools.push(tool),
            (
                false,
                "1",
                "calculate" | "text_stats" | "group_items" | "file_excerpt" | "list_directory"
                | "knowledge_search" | "tool_search",
            ) => {
                if field(7)? != "consumed"
                    || field(8)? != "tool"
                    || r.get::<_, usize>(5).map_err(db_error)? != tools.len() + 1
                    || digest(&record::parse(&field(6)?)?) != field(3)?
                {
                    return Err(DENIED);
                }
                tools.push(tool)
            }
            _ => return Err(DENIED),
        }
    }
    if !local {
        // The final answer must immediately follow these exact acknowledged
        // tool calls. A pre-CTSK6 one-shot text answer has no round table rows.
        let (count, answer): (usize, Option<usize>) = db
            .query_row(
                "SELECT count(*),max(CASE WHEN state='answer' THEN round END) FROM api_rounds
               WHERE owner_id=? AND space_id=? AND task_id=?",
                [owner, space, id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(db_error)?;
        if (count != 0 || !tools.is_empty()) && (count != tools.len() + 1 || answer != Some(count))
        {
            return Err(DENIED);
        }
    }
    if let Some(count) = revisions {
        if !tools.is_empty() {
            return Err(DENIED);
        }
        tools.extend(["criteria".to_owned(), action.clone()]);
        for _ in 0..count {
            tools.push("revise".to_owned());
        }
        tools.push("recheck".to_owned());
    } else if tools.is_empty() {
        tools.push(action.clone())
    }
    let title = procedure(if local { &action } else { &tools[0] })?.0;
    let mut steps = Vec::new();
    for name in &tools {
        let tool = if local && name == "prepare" {
            &action
        } else {
            name
        };
        steps.push(procedure(tool)?.1);
    }
    let seal = digest(&(
        owner, space, sid, id, revision, attempt, &review, &facts, &records, &tools,
    ));
    Ok(Trace {
        title,
        steps,
        seal,
        pinned,
    })
}
