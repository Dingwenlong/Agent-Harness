//! Single-project, read-only projection over the original owner-bound Store.
//! The private pipe carries native keys. Only the desktop host resolves them.
use super::*;
use agent_proto::local_tasks::{INSPECT, POSTER, SKILL};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

mod live;
pub use live::Anchor;
const PAGE: usize = 50;
const CHANGED: &str = "ERR_CONSOLE_STALE";

#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    group: String,
    mode: String,
    query: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    snapshot: String,
    offset: usize,
}

#[cfg(test)]
pub(super) fn all() -> Filter {
    Filter {
        group: "all".into(),
        mode: "all".into(),
        query: String::new(),
    }
}

#[cfg(test)]
pub(super) fn first(page: &Value) -> Cursor {
    Cursor {
        snapshot: page["snapshot"].as_str().unwrap().into(),
        offset: 0,
    }
}

pub(super) fn phase(row: &Value) -> (&'static str, &'static str) {
    let state = row["state"].as_str().unwrap_or("");
    if row["kind"] == "bot_model" && state == "needs_review" && row["outcome"] == "pending" {
        // Unlike interrupted local work this is a settled model answer.
        return ("acceptance", "acceptance");
    }
    if row["kind"] == "bot_model" && row["dispatchStage"] == "reconcile" {
        return ("attention", "reconcile");
    }
    if state == "needs_review" {
        if row["dispatchStage"] == "awaiting_takeover" {
            return ("attention", "awaiting_takeover");
        }
        if row["dispatchStage"] == "paused" {
            return ("attention", "paused");
        }
        return ("attention", "reconcile");
    }
    if row["outcome"] != "pending" || state == "cancelled" {
        return ("ended", "ended");
    }
    if row["invalidated"] == true {
        return ("attention", "invalidated");
    }
    if row["dispatchStage"] == "pausing" {
        return ("attention", "pausing");
    }
    if row["dispatchStage"] == "paused" {
        return ("attention", "paused");
    }
    if row["paused"] == 1 {
        return (
            "attention",
            if row["planTask"] == 1 {
                "paused"
            } else {
                "editing"
            },
        );
    }
    match state {
        "waiting_approval" => ("attention", "approval"),
        "failed" => ("attention", "failed"),
        "blocked" => ("attention", "blocked"),
        "queued" => ("active", "queued"),
        "running" if row["awaitingReceipt"] == true => ("active", "receipt"),
        "running" => ("active", "running"),
        "completed" if row["hash"] != "" => ("acceptance", "acceptance"),
        _ => ("attention", "reconcile"),
    }
}

fn title(action: &str) -> &'static str {
    match action {
        "report" => "资料覆盖报告",
        "patch" => "生成补丁",
        "review" => "源码检查",
        "checklist" => "整理清单",
        "model" => "模型任务",
        _ => "项目任务",
    }
}

// A leading slash, drive or multi-segment path is not a word separator.
fn title_separator(prefix: &str, rest: &str) -> bool {
    if !prefix.ends_with(char::is_alphanumeric) || !rest.starts_with(char::is_alphanumeric) {
        return false;
    }
    let word = rest.split_whitespace().next().unwrap_or_default();
    let Some((month, day)) = word.split_once('/') else {
        return !word.contains('\\');
    };
    // The first slash in YYYY/MM/DD is the only multi-segment exception.
    prefix.bytes().rev().take_while(u8::is_ascii_digit).count() == 4
        && month.len() == 2
        && matches!(month.parse::<u8>(), Ok(1..=12))
        && day.bytes().take_while(u8::is_ascii_digit).count() == 2
        && matches!(day[..2].parse::<u8>(), Ok(1..=31))
        && !day.contains(['/', '\\'])
}

// The goal and attachments are separate fields. Never search the unredacted
// tail, including paths with spaces, quoted material or a pasted second line.
pub(super) fn short_title(goal: &str) -> String {
    let line = goal
        .split(['\r', '\n', '\u{2028}', '\u{2029}'])
        .next()
        .unwrap_or("");
    let lower = line.to_ascii_lowercase();
    let mut end = line.len();
    for marker in [
        "附件正文",
        "附件内容",
        "文件正文",
        "文件内容",
        "附件：",
        "附件:",
        "[附件]",
        "【附件】",
        "正文：",
        "正文:",
        "file:",
        "https://",
        "http://",
        "bearer ",
        "token=",
        "api_key",
        "api-key",
        "password=",
        "密码",
        "私钥",
        "```",
        "<!",
        "</",
        "<script",
        "\u{202e}",
    ] {
        if let Some(pos) = lower.find(marker) {
            end = end.min(pos)
        }
    }
    for (pos, delimiter) in line.match_indices(['<', '{']) {
        let rest = &line[pos + 1..];
        if delimiter == "{" && rest.trim_start().starts_with(['"', '\''])
            || delimiter == "<"
                && rest.starts_with(|c: char| c.is_ascii_alphabetic())
                && rest.contains('>')
        {
            end = end.min(pos);
            break;
        }
    }
    for marker in ["sk-", "aiza"] {
        if let Some((pos, _)) = lower
            .match_indices(marker)
            .find(|(pos, _)| !lower[..*pos].ends_with(|c: char| c.is_ascii_alphanumeric()))
        {
            end = end.min(pos);
        }
    }
    for (pos, slash) in line.match_indices(['/', '\\']) {
        let prefix = &line[..pos];
        if slash == "/" && title_separator(prefix, &line[pos + 1..]) {
            continue;
        }
        // Remove a drive prefix too. Truncating here also covers UNC paths.
        let drive = prefix.ends_with(':')
            && prefix
                .bytes()
                .rev()
                .nth(1)
                .is_some_and(|b| b.is_ascii_alphabetic());
        end = end.min(if drive { pos - 2 } else { pos });
        break;
    }
    let clean =
        line[..end].trim_end_matches(|c: char| c.is_whitespace() || "「【（(\"'`".contains(c));
    let safe: String = clean
        .chars()
        .filter(|c| {
            !matches!(*c,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                && (!c.is_control() || c.is_whitespace())
        })
        .collect();
    let visible = safe
        .split(|c: char| !c.is_ascii_alphanumeric())
        .find(|s| s.len() >= 28)
        .and_then(|token| safe.split_once(token))
        .map_or(safe.as_str(), |(prefix, _)| prefix);
    sessions::brief(visible, 48)
}

#[test]
fn short_title_keeps_labels_but_never_includes_the_sensitive_tail() {
    for (goal, expected) in [
        (
            "复核 Task-19 的 UI/UX 原型\n第二行",
            "复核 Task-19 的 UI/UX 原型",
        ),
        ("对比 A/B 方案 [附件] 明细", "对比 A/B 方案"),
        ("整理中文/英文术语对照表", "整理中文/英文术语对照表"),
        ("核对线上/线下清单", "核对线上/线下清单"),
        ("梳理 2026/12/22 周报", "梳理 2026/12/22 周报"),
        ("复核 <首页> 文案", "复核 <首页> 文案"),
        ("核对 {金额} 字段", "核对 {金额} 字段"),
        ("附件前 <script>private</script>", "附件前"),
        ("复核 <div id=\"hidden\">内容", "复核"),
        ("复核 { \"private\": \"内容\" }", "复核"),
        ("核对 /home/资料/明细", "核对"),
        ("核对 2026/12/22/private", "核对 2026"),
        ("核对凭据 sk-example", "核对凭据"),
        ("检查 C:/Users/name/report.md", "检查"),
        ("检查/home/person/report", "检查"),
        ("回看提交 0123456789abcdef0123456789abcdef", "回看提交"),
    ] {
        assert_eq!(short_title(goal), expected);
    }
}

// No free-form unit names, failure messages, model payloads or evidence text.
pub(super) fn step_name(name: &str, plan: bool) -> &'static str {
    match name {
        "diff" => "生成差异",
        "verify" if plan => "核验覆盖范围",
        "verify" => "编译与行为验证",
        "explain" => "生成变更说明",
        INSPECT => "检查资料版本",
        SKILL => "逐份摘要",
        POSTER => "制作海报",
        "inspect" => "核对输入",
        "measure" => "统计规模",
        "dedupe" => "合并重复内容",
        "prepare" => "生成候选",
        "finish" => "提交验收",
        "stop" => "停止执行",
        "model" => "请求模型决策",
        other => title(other),
    }
}

pub(super) fn failure(reason: &Value) -> Option<&'static str> {
    Some(match reason.as_str()? {
        "ERR_CASE_FAILED" => "编译或行为用例未通过",
        "ERR_PROJECT_RULE" => "未满足项目规则",
        "ERR_VERIFIER_UNAVAILABLE" => "验证器不可用",
        "ERR_EXECUTOR_UNAVAILABLE" => "执行工具不可用",
        "ERR_ATTEMPT_LIMIT" => "已达尝试上限",
        "ERR_SOURCE_STALE" | "ERR_SCOPE_INVALID" => "输入或授权已失效",
        "ERR_RESULT_INVALID" => "结果未通过核验",
        "ERR_RESULT_LIMIT" => "结果超过大小限制",
        _ => return None,
    })
}

// The current execution owns the unit ordinals. A plan's model and local
// operation may share a step number, so preserve both in their actual order.
pub(super) fn steps(db: &Connection, owner: &str, space: &str, row: &Value) -> Result<Vec<Value>> {
    let plan = row["planTask"] == 1;
    let sql = if plan {
        "SELECT j.step,j.tool_name,j.state,NULL,j.tool_version,j.result_hash IS NOT NULL
         FROM tool_journal j JOIN tasks t USING(owner_id,space_id,task_id,session_id)
         WHERE j.owner_id=?1 AND j.space_id=?2 AND j.task_id=?3 AND j.privacy_mode='local_only'
           AND j.scope_json=t.scope_json AND j.parent_execution_id IS NULL
           AND j.tool_version IN ('project_loop_v1','project_loop_call_v1')
           AND json_extract(j.request_json,'$.binding')=t.submit_hash
         ORDER BY j.step,j.tool_name='model' DESC LIMIT 12"
    } else {
        "SELECT u.ordinal,u.unit,u.state,u.dependency,NULL,u.output_hash IS NOT NULL
         FROM task_runs r JOIN tasks t USING(owner_id,space_id,task_id,session_id)
         JOIN task_units u USING(execution_id)
         WHERE r.owner_id=?1 AND r.space_id=?2 AND r.task_id=?3 AND r.attempt=t.acceptance_revision
         ORDER BY u.ordinal"
    };
    let mut stmt = db.prepare_cached(sql).map_err(db_error)?;
    let rows = stmt
        .query_map([owner, space, row["id"].as_str().ok_or(DENIED)?], |r| {
            let name = r.get::<_, String>(1)?;
            let state = r.get::<_, String>(2)?;
            let version = match name.as_str() {
                INSPECT | SKILL | POSTER => Some("1.0.0".to_owned()),
                _ => r.get::<_, Option<String>>(4)?,
            };
            Ok(
                json!({"ordinal":r.get::<_,i64>(0)?, "name":step_name(&name,plan),
            "state":state, "dependency":r.get::<_,Option<i64>>(3)?,
            "model":name=="model", "version":version, "verifiedOutput":state=="completed" && r.get::<_,bool>(5)?}),
            )
        })
        .map_err(db_error)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_error)
}

const ROOTS: &str = include_str!("console.sql");

fn usage(db: &Connection, owner: &str, space: &str, id: &str) -> Result<(Value, i64, Option<i64>)> {
    db.query_row("SELECT json_object('attempts',json_extract(t.budget_json,'$.spent'),
        'limit',json_extract(t.budget_json,'$.limit'),'reserved',json_extract(t.budget_json,'$.model_spent'),
        'modelLimit',json_extract(t.budget_json,'$.max_model_attempts')),
        t.evaluation_revision,json_extract(e.route,'$.revision')
        FROM tasks t LEFT JOIN task_runs r ON r.owner_id=t.owner_id AND r.space_id=t.space_id
        AND r.task_id=t.task_id AND r.attempt=t.acceptance_revision
        LEFT JOIN execution_routes e ON e.execution_id=r.execution_id
        WHERE t.owner_id=?1 AND t.space_id=?2 AND t.task_id=?3",
        [owner,space,id],|r|Ok((r.get::<_,String>(0)?,r.get(1)?,r.get(2)?)))
        .map_err(db_error).and_then(|(raw,d,p)|Ok((record::parse(&raw)?,d,p)))
}

pub(super) fn label(row: &Value, id: &str, owner: &str, space: &str) -> Result<String> {
    let mut label = short_title(row["goal"].as_str().unwrap_or_default());
    if label.is_empty() {
        let code = digest(&(owner, space, id));
        label = format!(
            "{} · {}",
            title(row["action"].as_str().ok_or(DENIED)?),
            &code[..8]
        );
    }

    Ok(label)
}

pub(super) fn dispatch_phase(r: &rusqlite::Row<'_>, row: &mut Value) -> Result<()> {
    if matches!(row["state"].as_str(), Some("running" | "queued"))
        && r.get::<_, Option<bool>>("dispatch_held")
            .map_err(db_error)?
            == Some(true)
    {
        row["dispatchStage"] = json!(if row["awaitingReceipt"] == true
            || r.get::<_, bool>("dispatch_busy").map_err(db_error)?
        {
            "pausing"
        } else {
            "paused"
        });
    }
    Ok(())
}
fn summary(r: &rusqlite::Row<'_>, row: &Value, label: &str) -> Result<Value> {
    let id = &row["id"];
    let (group, stage) = phase(row);
    let latest = if let Some(ordinal) = r.get::<_, Option<i64>>(6).map_err(db_error)? {
        let name: String = r.get(7).map_err(db_error)?;
        json!({"ordinal":ordinal,"name":step_name(&name,row["planTask"]==1),"state":r.get::<_,String>(8).map_err(db_error)?})
    } else {
        Value::Null
    };
    Ok(
        json!({"id":id,"title":label,"created":row["created"],"mode":row["mode"],
                "revision":row["revision"],"attempt":row["attempt"],"state":row["state"],"outcome":row["outcome"],
                "stage":stage,"group":group,"invalidated":row["invalidated"]==true,"withdrawn":row["withdrawn"]==true,
                "failure":failure(&row["reason"]),"latest":latest,"done":r.get::<_,i64>(4).map_err(db_error)?,
                "total":r.get::<_,Option<i64>>(5).map_err(db_error)?}),
    )
}

fn details(
    store: &Store,
    db: &Connection,
    owner: &str,
    space: &str,
    id: &str,
    row: &Value,
) -> Result<Value> {
    let units = steps(db, owner, space, &row)?;
    let (mut usage, decision, policy) = usage(db, owner, space, id)?;
    let mut evidence = Vec::new();
    if row["state"] == "completed" && row["hash"] != "" {
        let attempt = row["attempt"].as_i64().ok_or(DENIED)?;
        let items = outcomes::for_task(db, owner, space, id, attempt)?;
        for item in items.as_array().ok_or(DENIED)? {
            let hash = item["hash"]
                .as_str()
                .filter(|h| agent_proto::local_tasks::hex(h, 64))
                .ok_or(DENIED)?;
            let kind = if item["kind"] == "message" {
                "文字回复"
            } else if item["filename"] == "changes-report.md" {
                "变更报告"
            } else {
                title(row["action"].as_str().ok_or(DENIED)?)
            };
            evidence.push(json!({"kind":kind,"version":item["version"],"attempt":item["attempt"],
                        "digest":hash,"usable":item["usable"]==true,"complete":item["complete"]==true}));
        }
    }
    if row["planTask"] == 1 && !units.is_empty() {
        usage["requests"] = json!(units.iter().filter(|s| s["model"] == true).count());
        usage["actions"] = json!(units.iter().filter(|s| s["model"] == false).count());
    }
    Ok(
        json!({"steps":units,"usage":usage,"evidence":evidence,"dispatch":store.dispatch_view(db,space,id,row)?,"decision":decision,"policy":policy}),
    )
}

impl Store {
    pub fn console_snapshot(
        &self,
        space: &str,
        filter: Filter,
        cursor: Option<Cursor>,
    ) -> Result<Value> {
        self.console_read(space, filter, cursor, None, None)
    }

    pub fn console_detail(
        &self,
        space: &str,
        filter: Filter,
        cursor: Cursor,
        id: &str,
    ) -> Result<Value> {
        if !valid_id(id) {
            return Err(DENIED);
        }
        self.console_read(space, filter, Some(cursor), Some(id), None)
    }

    fn console_read(
        &self,
        space: &str,
        filter: Filter,
        cursor: Option<Cursor>,
        detail: Option<&str>,
        watch: Option<&mut Option<events::Watch>>,
    ) -> Result<Value> {
        let offset = cursor.as_ref().map_or(0, |c| c.offset);
        if !matches!(
            filter.group.as_str(),
            "all" | "active" | "attention" | "acceptance" | "ended"
        ) || !matches!(filter.mode.as_str(), "all" | "work" | "coding")
            || filter.query.chars().count() > 48
            || filter.query.chars().any(char::is_control)
            || offset % PAGE != 0
            || cursor
                .as_ref()
                .is_some_and(|c| !agent_proto::local_tasks::hex(&c.snapshot, 64))
        {
            return Err(INVALID);
        }
        let owner = &self.owner;
        let _resources = self
            .workers
            .directory
            .as_ref()
            .map(|_| gateway::prefetch(&self.db, owner, space))
            .transpose()?;
        let live = self.console_lifetimes(space);
        let active = self.workers.live_keys();
        let db = self.db.unchecked_transaction().map_err(db_error)?;
        home(&db, owner)?;
        transition::authorize(&db, owner, space)?;
        let generation = transition::gate(&db, owner, space)?.1;
        let at: i64 = db
            .query_row(
                "SELECT CAST(unixepoch('subsec')*1000 AS INTEGER)",
                [],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        let mut stmt = db.prepare_cached(ROOTS).map_err(db_error)?;
        let mut roots = stmt.query([owner.as_str(), space]).map_err(db_error)?;
        let mut counts = json!({"all":0,"attention":0,"active":0,"acceptance":0,"ended":0});
        let mut page = Vec::new();
        // Stream one compact fingerprint. No per-root digests, step fetches,
        // or retained history, even when requesting a later page.
        let mut seal = Sha256::new();
        seal.update(digest(&(owner, space, generation, &filter)));
        let mut plans = None;
        let mut selected = None;
        let query = filter.query.trim().to_lowercase();
        while let Some(r) = roots.next().map_err(db_error)? {
            let raw = r.get::<_, String>(0).map_err(db_error)?;
            let mut row = record::parse(&raw)?;
            let inherited: bool = r.get(1).map_err(db_error)?;
            match self.project_root(&db, &mut row, &active, inherited) {
                Ok(()) => (),
                Err(UNAVAILABLE) => return Err(UNAVAILABLE),
                Err(_) => continue,
            }
            dispatch_phase(r, &mut row)?;
            self.annotate_recovery(&db, &mut row)?;
            let id = row["id"].as_str().ok_or(DENIED)?;
            if row["planTask"] == 1 {
                if plans.is_none() {
                    plans = Some(plans::run_references(&db, owner, space)?)
                }
                let key = (
                    id.to_owned(),
                    r.get(2).map_err(db_error)?,
                    r.get(3).map_err(db_error)?,
                );
                if !plans.as_ref().is_some_and(|p| p.contains(&key)) {
                    continue;
                }
            }
            if filter.mode != "all" && row["mode"] != filter.mode {
                continue;
            }
            let label = label(&row, id, owner, space)?;
            if !query.is_empty() && !label.to_lowercase().contains(&query) {
                continue;
            }
            let (group, stage) = phase(&row);
            for key in ["all", group] {
                counts[key] = json!(counts[key].as_u64().ok_or(DENIED)? + 1);
            }
            seal.update(raw.as_bytes());
            seal.update(r.get::<_, String>(9).map_err(db_error)?);
            seal.update(stage);
            seal.update([
                u8::from(row["invalidated"] == true),
                u8::from(row["withdrawn"] == true),
            ]);
            if filter.group != "all" && filter.group != group {
                continue;
            }
            let pos = counts[&filter.group].as_u64().ok_or(DENIED)? as usize - 1;
            if pos < offset || page.len() == PAGE {
                continue;
            }
            page.push(summary(r, &row, &label)?);
            if detail == Some(id) {
                selected = Some(row)
            }
        }
        drop(roots);
        drop(stmt);
        let mut snapshot = format!("{:x}", seal.finalize());
        if let Some(out) = watch {
            if let Some(mark) = events::Head::read(&db, owner, space)? {
                let ids = page
                    .iter()
                    .map(|row| row["id"].as_str().unwrap().to_owned())
                    .collect();
                let w = events::Watch::new(self, space, mark, at, ids, live, None)?;
                w.check(&db)?;
                snapshot = w.seal(&filter);
                *out = Some(w);
            }
        }
        if cursor.as_ref().is_some_and(|c| c.snapshot != snapshot) || offset > 0 && page.is_empty()
        {
            return Err(CHANGED);
        }
        if let Some(id) = detail {
            let row = selected.ok_or(DENIED)?;
            return details(self, &db, owner, space, id, &row);
        }
        let count = counts[&filter.group].as_u64().ok_or(DENIED)? as usize;
        Ok(
            json!({"snapshot":snapshot,"at":at,"counts":counts,"rows":page,"offset":offset,
            "more":offset+page.len()<count}),
        )
    }
}
