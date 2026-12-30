//! The WAL transaction already owns a verified project scope. This step checks
//! each latest turn independently, before looking for matches in its text.
use super::*;

pub(super) struct Turn {
    session: String,
    position: i64,
    version: i64,
    body: [String; 2],
    verified: bool,
}

// Old host-generated error/status messages are not original assistant answers.
// In particular their presence does not prove an inference completed.
fn placeholder(s: &str) -> bool {
    let s = s.trim();
    s.starts_with("所选资料仅供本机使用。请取消选择 ")
        || s.starts_with("请先不关联画布，再在当前会话中打开 ")
        || s.starts_with("请用加号选择本次用于「")
        || s.starts_with("在主窗口打开 ChatGPT 后")
        || s.ends_with("当前草稿与本机文件不会自动上传，发前逐字确认。")
        || matches!(
        s,
        "已停止生成。"
            | "已创建任务"
            | "原画布不可用，请重新选择。"
            | "请点加号添加要提炼的资料，支持文本、Word、Excel、CSV 和 PDF。只在本机处理。"
            | "画布资料不可用，请重新选择。"
            | "请移除其他用途的附件，重新添加要提炼的文档。"
            | "前往当前项目的资料库，核对来源后开始本机提炼。你确认的知识才会生效，附件不会发送给 ChatGPT。"
            | "请在下方输入框核对本次文字后发送。"
            | "请先输入目标。"
            | "目标超过 500 字，请点消息下方的笔缩短后再提交。"
            | "你希望得到什么结果？可以补充一句，例如「把这些事项整理成待办清单」。"
            | "需要在画布中选择项目目录。可新建任务并选择画布，不会自动授权目录。"
            | "请选择要检查的项目目录。"
            | "当前画布不属于这个项目，请切换项目或移除画布。"
            | "所选版本已变化或需要单独引用。请重新选择输入。"
            | "如需云端生成，请在输入框选择 ChatGPT 套餐模型后发送。本机资料不会带入。"
            | "文件授权用途与目标不一致，请按新用途重新选择。"
            | "需要两个版本。请用加号依次添加原版和候选版。"
            | "请用加号选择一份源码快照，并在项目规则中填写新旧行为用例。"
            | "仅使用当前项目获准的输入，执行前会展示验收条件。"
            | "来源访问权限已失效。"
            | "ChatGPT 返回用量限制。请在 ChatGPT 查看额度，恢复后可直接重新发送。"
            | "当前账号暂时无法使用 ChatGPT 套餐。"
            | "请在设置中重新授权 ChatGPT 套餐。"
            | "ChatGPT 授权已过期，请在设置中重新授权。"
            | "ChatGPT 暂时无法响应，请检查网络后重试。"
            | "本轮请求已超时，请先核对模型任务记录。"
            | "任务已中断，请在本机文本记录中核对结果。"
            | "模型正在处理另一项请求，请稍后再试。"
            | "当前账号缺少协作所需的模型，请改为普通文本请求。"
            | "此项目禁止使用云端模型或设置了必须包含的文字，请核对项目规则。"
            | "已取消发送，草稿已保留。"
            | "本次输入不可用，请核对内容和长度。"
            | "项目、会话或模型已变化，请重新核对后发送。"
            | "会话已变化，请重新打开原会话。"
            | "复核未通过，可调整目标后继续。"
            | "本轮复核没有返回完整意见。"
            | "回复超过本机接收范围。"
            | "请求超时，请先核对模型任务记录。"
            | "连接已中断，请核对模型任务记录。不会自动重发。"
            | "请求未完成，请在模型任务记录中核对。"
            | "未生成可执行的项目计划。请明确需要整理的清单、资料检查或版本对比。"
    )
}

pub(super) fn visible(
    db: &Connection,
    owner: &str,
    space: &str,
    session: &str,
    position: i64,
    version: i64,
) -> Result<Option<Turn>> {
    let row: Option<(String, String, Option<String>)> = db
        .query_row(
            "SELECT goal,response,bound_task FROM linked_turns
        WHERE owner_id=? AND space_id=? AND session_id=? AND position=? AND version=?
          AND json_type(refs)='array' AND json_array_length(refs)=0 AND linked=0",
            params![owner, space, session, position, version],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(db_error)?;
    let Some((goal, mut response, task)) = row else {
        return Ok(None);
    };
    // A legacy composer may have concatenated a quote after the new goal.
    // CTSK 8 cannot revalidate that quote's separate dependency chain.
    if goal.contains("\n\n> ") {
        return Ok(None);
    }
    if let Some(id) = &task {
        // A member's assignment is never an ordinary conversation source,
        // even when the local checklist has a valid completion receipt.
        if bots::assignment::reserved(db, owner, space, id)? {
            return Ok(None);
        }
        let valid:bool=db.query_row(
            "SELECT EXISTS(SELECT 1 FROM tasks t JOIN task_runs r USING(owner_id,space_id,task_id,session_id)
             JOIN tool_journal j USING(owner_id,space_id,task_id,session_id,execution_id)
             WHERE t.owner_id=? AND t.space_id=? AND t.session_id=? AND t.task_id=?
               AND r.position=? AND r.version=? AND t.acceptance_revision=r.attempt
               AND t.state='completed' AND t.outcome IN('pending','accepted')
               AND j.state='completed' AND j.result_hash IS NOT NULL)",
            params![owner,space,session,id,position,version],|r|r.get(0)).map_err(db_error)?;
        if !valid {
            return Ok(None);
        }
        let Ok((d, _, _)) = lifecycle::current(db, owner, space, id) else {
            return Ok(None);
        };
        if d.session != session
            || d.goal != goal
            || !d.sources.is_empty()
            || !d.bindings.is_empty()
            || !d.knowledge.is_empty()
            || outcomes::readable(db, owner, space, id).is_err()
        {
            return Ok(None);
        }
        let mut state = lifecycle::status(db, owner, space, id)?;
        outcomes::annotate(db, owner, space, id, &mut state)?;
        if state["withdrawn"] == true || state["invalidated"] == true {
            return Ok(None);
        }
        // A local run binds its request, never an assistant response.
        response.clear();
    } else if placeholder(&response) {
        response.clear();
    }
    Ok(Some(Turn {
        session: session.into(),
        position,
        version,
        body: [goal, response],
        verified: task.is_some(),
    }))
}

fn item(r: &TextRange, text: &Value, verified: bool) -> Value {
    json!({"position":r.position,"role":r.role,"version":r.version,
        "range":{"start":r.start,"end":r.end},"text":text,"local_only":true,
        "provenance":if verified{"verified"}else{"unverified"},
        "availability":"available","reason_code":if verified{"ok"}else{"source_unverified"}})
}

impl Turn {
    pub(super) fn into_goal(self) -> String {
        let [goal, _] = self.body;
        goal
    }

    pub(super) fn fragment(
        &self,
        db: &Connection,
        owner: &str,
        space: &str,
        role: usize,
        needle: &str,
    ) -> Result<Option<(Value, TextRange)>> {
        let body = &self.body[role];
        if body.trim().is_empty() {
            return Ok(None);
        }
        let Some(at) = body.find(needle) else {
            return Ok(None);
        };
        let units: Vec<u16> = body.encode_utf16().collect();
        let offset = body[..at].encode_utf16().count();
        let mut start = offset
            .saturating_sub(1024)
            .min(units.len().saturating_sub(4096));
        if (0xdc00..=0xdfff).contains(&units[start]) {
            start += 1
        }
        let mut end = units.len().min(start + 4096);
        if (0xd800..=0xdbff).contains(&units[end - 1]) {
            end -= 1
        }
        let mut r = TextRange {
            session: self.session.clone(),
            position: self.position,
            version: self.version,
            role: if role == 0 { "user" } else { "assistant" }.into(),
            start,
            end,
            digest: None,
        };
        let raw = match conversation::source_excerpt(db, owner, space, &r) {
            Ok(raw) => raw,
            Err(DENIED | STALE | INVALID) => return Ok(None),
            Err(e) => return Err(e),
        };
        r.digest = Some(raw["digest"].as_str().ok_or(HIDDEN)?.into());
        Ok(Some((item(&r, &raw["text"], self.verified), r)))
    }
}

pub(super) fn locate(
    db: &Connection,
    owner: &str,
    space: &str,
    r: &TextRange,
    key: &str,
) -> Result<Value> {
    let raw = conversation::source_excerpt(db, owner, space, r)?;
    let turn = visible(db, owner, space, &r.session, r.position, r.version)?.ok_or(HIDDEN)?;
    if r.role == "assistant" && turn.body[1].is_empty() {
        return Err(HIDDEN);
    }
    let mut result = item(r, &raw["text"], turn.verified);
    result["source_ref"] = json!(key);
    Ok(result)
}
