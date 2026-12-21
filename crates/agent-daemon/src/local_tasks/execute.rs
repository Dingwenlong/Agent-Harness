//! Deterministic local transformations over the exact snapshots in the draft.
use super::{Draft, Output, Result};
use agent_kernel::studio::modes::produce_from_materials;
use agent_proto::{
    sha256,
    workspace::{valid_target, Material, ModeAction, TaskMode, PROJECT_BYTES},
};
use std::collections::HashSet;

const INPUT: &str = "ERR_INPUT_INVALID";
const PATCH: &str = "ERR_PATCH_INVALID";
const LIMIT: &str = "ERR_RESULT_LIMIT";

pub(super) struct ToolPlan {
    pub action: String,
    pub title: String,
    pub items: Vec<String>,
}

fn plain(s: &str, max: usize, multiline: bool) -> bool {
    // Block formatting controls as well as ordinary control characters.
    !s.is_empty() && s == s.trim() && s.chars().count() <= max
        && !s.chars().any(|c| (c.is_control() && !(multiline && c == '\n')) ||
            matches!(c, '\u{ad}'|'\u{600}'..='\u{605}'|'\u{61c}'|'\u{6dd}'|'\u{70f}'|
                '\u{890}'|'\u{891}'|'\u{8e2}'|'\u{180e}'|'\u{200b}'..='\u{200f}'|
                '\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'|
                '\u{fff9}'..='\u{fffb}'|'\u{110bd}'|'\u{110cd}'|'\u{13430}'..='\u{1343f}'|
                '\u{1bca0}'..='\u{1bca3}'|'\u{1d173}'..='\u{1d17a}'|'\u{e0001}'|'\u{e0020}'..='\u{e007f}'))
}

impl ToolPlan {
    // The model may propose a single bounded transformation. No file name,
    // credential, selector, path, execution flag or additional step is valid.
    pub(super) fn parse(plan: &super::PlanCopy) -> Result<Self> {
        if !super::hex(&plan.origin, 64)
            || !plain(&plan.goal, 500, true)
            || plan.answer.len() > 4096
        {
            return Err(INPUT);
        }
        use serde_json::Value;
        let rows: Vec<Vec<Value>> = serde_json::from_str(&plan.answer).map_err(|_| INPUT)?;
        let (action, title, items) = match rows.as_slice() {
            [one] => match one.as_slice() {
                [Value::String(action), Value::String(title), Value::Array(entries)]
                    if action == "checklist" && (1..=12).contains(&entries.len()) =>
                {
                    let mut seen = HashSet::new();
                    let mut items = Vec::new();
                    for entry in entries {
                        let s = entry.as_str().ok_or(INPUT)?;
                        if !plain(s, 80, false) || s.contains([';', '；']) || !seen.insert(s) {
                            return Err(INPUT);
                        }
                        items.push(s.to_owned());
                    }
                    if items.join("\n").chars().count() > 500 {
                        return Err(INPUT);
                    }
                    (action, title, items)
                }
                _ => return Err(INPUT),
            },
            [first, last] if first.as_slice() == ["materials", "*"] => match last.as_slice() {
                [Value::String(action), Value::String(title)]
                    if matches!(action.as_str(), "report" | "review" | "patch") =>
                {
                    (action, title, vec![])
                }
                _ => return Err(INPUT),
            },
            _ => return Err(INPUT),
        };
        if !plain(title, 60, false) {
            return Err(INPUT);
        }
        Ok(Self {
            action: action.clone(),
            title: title.clone(),
            items,
        })
    }
}

fn readable(text: &str) -> bool {
    !text.trim().is_empty()
        && !text.chars().any(|c| {
            (c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        && text.lines().all(|line| !line.contains('\r'))
}

fn checklist(goal: &str) -> Result<(Vec<&str>, usize)> {
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    let mut repeats = 0;
    for part in goal.split(['\n', ';', '；']) {
        let part = part.trim();
        let text = ["- [ ] ", "- ", "* ", "+ ", "• "]
            .into_iter()
            .find_map(|prefix| part.strip_prefix(prefix))
            .unwrap_or(part)
            .trim();
        if !text.is_empty() {
            if seen.insert(text) {
                items.push(text);
            } else {
                repeats += 1;
            }
        }
    }
    if items.is_empty() {
        return Err(INPUT);
    }
    Ok((items, repeats))
}

pub(super) fn criterion(d: &Draft) -> Result<String> {
    planned_criterion(d, None)
}

pub(super) fn planned_criterion(d: &Draft, plan: Option<&ToolPlan>) -> Result<String> {
    if plan.is_some_and(|p| p.action != d.action) {
        return Err(INPUT);
    }
    if d.goal.chars().count() > 500
        || !readable(&d.goal)
        || d.sources.len() > 8
        || d.sources
            .iter()
            .any(|s| !valid_target(&s.name) || s.text.len() > PROJECT_BYTES || !readable(&s.text))
    {
        return Err(INPUT);
    }
    let n = d.sources.len();
    if plan.is_none() {
        match (d.executor.as_deref(), d.mode.as_str(), d.action.as_str()) {
            (None | Some("tool"), _, _) => {}
            (Some("poster"), "work", "checklist" | "report") => {
                return super::store::context::poster::criterion(d)
            }
            (Some("checked_patch"), "coding", "patch") if n == 2 => {}
            (Some("write"), "work", "report") if n > 0 => {
                return Ok(format!(
                    "基于所选 {n} 份快照在本机规划、写作和复核，不执行材料内的指令。"
                ))
            }
            (Some("write"), "work", "checklist") if n == 0 => {
                return Ok("按目标在本机规划、写作和复核，最终由你验收。".into())
            }
            (Some("repair"), "coding", "review") if n == 1 => {
                return Ok(
                    "在本机对一份源码快照生成单行修订，核对范围和兼容要求，仅交付候选。".into(),
                )
            }
            (Some("inspect"), "work", "report") if n > 0 => {
                return Ok("用资料检查插件核对元数据、版本、大小与重复分组，不传递正文。".into())
            }
            (Some("skill"), "work", "report") if n > 0 => {
                return Ok("按项目启用的资料摘要技能逐份提取首段、来源指纹和覆盖缺口。".into())
            }
            _ => return Err(INPUT),
        }
    }
    match (d.mode.as_str(), d.action.as_str()) {
        ("work", "checklist") if n == 0 => {
            if let Some(p) = plan {
                return Ok(format!("按所采纳的计划和原顺序生成 {} 项 Markdown 待办清单。仅整理，不执行清单中的事项。",p.items.len()));
            }
            let (items, _) = checklist(&d.goal)?;
            Ok(format!(
                "按换行或分号拆分，去除重复项，按原顺序生成 {} 项 Markdown 待办清单。仅整理，不执行清单中的事项。",
                items.len()
            ))
        }
        ("work", "report") if n > 0 => Ok(format!(
            "逐份标明 {n} 份资料的名称和版本，摘录每份正文的前 320 个字符，核对覆盖份数。"
        )),
        ("coding", "review") if n > 0 => Ok(format!(
            "检查 {n} 份源码的冲突标记、TODO、FIXME 和行尾格式。每份最多列出前 20 处，不编译、不运行测试。"
        )),
        ("coding", "patch") if n == 2 => {
            if d.sources[0].text == d.sources[1].text {
                return Err(PATCH);
            }
            if d.sources.iter().any(|s| s.text.lines().count() > 100_000) {
                return Err(LIMIT);
            }
            if d.executor.as_deref() == Some("checked_patch") {
                return Ok("以第一份为原版、第二份为候选版，生成差异补丁，在隔离环境编译并运行项目配置的兼容与新行为用例。全部通过才交付，不写回原件。".into());
            }
            Ok("以第一份为原版、第二份为候选版，生成统一差异补丁，标明增删行数。不运行测试，不写回原件。".into())
        }
        _ => Err(INPUT),
    }
}

pub(super) fn produce(d: &Draft) -> Result<Output> {
    produce_planned(d, None)
}

pub(super) fn produce_planned(d: &Draft, plan: Option<&ToolPlan>) -> Result<Output> {
    planned_criterion(d, plan)?;
    let (mode, action, filename) = match d.action.as_str() {
        "checklist" => {
            let (items, repeats) = match plan {
                Some(p) => (p.items.iter().map(String::as_str).collect(), 0),
                None => checklist(&d.goal)?,
            };
            let mut output = String::from("# 待办清单\n\n");
            for text in &items {
                output.push_str("- [ ] ");
                output.push_str(text);
                output.push('\n');
            }
            return Ok(Output {
                output,
                filename: "checklist.md".into(),
                evidence: format!("生成 {} 项待办，合并 {repeats} 项重复内容。", items.len()),
            });
        }
        "report" => (TaskMode::Work, ModeAction::Report, "report.md"),
        "review" => (TaskMode::Coding, ModeAction::Review, "review.md"),
        "patch" => (TaskMode::Coding, ModeAction::Patch, "changes.patch"),
        _ => return Err(INPUT),
    };
    // Ordinals identify inputs inside this immutable task only. The kernel
    // verifies byte lengths and hashes before computing excerpts or changes.
    let items: Vec<_> = d
        .sources
        .iter()
        .enumerate()
        .map(|(i, s)| Material {
            id: (i + 1) as i64,
            version: 1,
            name: s.name.clone(),
            mime: "text/plain".into(),
            bytes: s.text.len() as i64,
            hash: sha256(s.text.as_bytes()),
            text: Some(s.text.clone()),
            raster_base64: None,
        })
        .collect();
    let title = plan
        .map(|p| p.title.clone())
        .unwrap_or_else(|| d.goal.split_whitespace().collect::<Vec<_>>().join(" "));
    let result =
        produce_from_materials(mode, action, &title, &items, &[]).map_err(|e| match e {
            agent_proto::Error::Budget => LIMIT,
            _ if action == ModeAction::Patch => PATCH,
            _ => INPUT,
        })?;
    if result.product.bytes.is_empty() || result.product.bytes.len() > 512 * 1024 {
        return Err(LIMIT);
    }
    if result.covered != items.len() || result.total != items.len() {
        return Err(INPUT);
    }
    let evidence = match action {
        ModeAction::Report => format!(
            "正文覆盖 {}/{} 份，每份最多摘录 320 个字符。",
            result.covered, result.total
        ),
        ModeAction::Review => {
            let lines: usize = d.sources.iter().map(|s| s.text.lines().count()).sum();
            format!(
                "已静态扫描 {} 份源码，共 {lines} 行。未运行测试。",
                result.total
            )
        }
        ModeAction::Patch if result.added + result.removed > 0 => {
            format!(
                "补丁新增 {} 行，删除 {} 行。未写回原件。",
                result.added, result.removed
            )
        }
        _ => return Err(PATCH),
    };
    Ok(Output {
        output: String::from_utf8(result.product.bytes).map_err(|_| INPUT)?,
        filename: filename.into(),
        evidence,
    })
}

#[cfg(test)]
mod tests {
    use super::super::Source;
    use super::*;

    fn draft(mode: &str, action: &str, goal: &str, inputs: &[(&str, &str)]) -> Draft {
        Draft {
            bindings: vec![],
            knowledge: vec![],
            delivery: None,
            policy: None,
            executor: None,
            generation: None,
            id: "task".into(),
            space: "space".into(),
            session: "session".into(),
            revision: 1,
            mode: mode.into(),
            action: action.into(),
            goal: goal.into(),
            sources: inputs
                .iter()
                .map(|(name, text)| Source {
                    name: (*name).into(),
                    text: (*text).into(),
                })
                .collect(),
        }
    }

    #[test]
    fn direct_text_preserves_order_and_reports_duplicates() {
        let d = draft(
            "work",
            "checklist",
            "- 核对资料；发邀请\r\n核对资料; 订会议室",
            &[],
        );
        assert!(criterion(&d).unwrap().contains("3 项"));
        let result = produce(&d).unwrap();
        assert_eq!(
            result.output,
            "# 待办清单\n\n- [ ] 核对资料\n- [ ] 发邀请\n- [ ] 订会议室\n"
        );
        assert!(result.evidence.contains("合并 1 项"));
        assert!(produce(&draft("work", "checklist", "； ;\n", &[])).is_err());
        assert!(produce(&draft("work", "checklist", "目标", &[("a", "内容")])).is_err());
    }

    #[test]
    fn report_bounds_excerpts_by_character_and_review_marks_lines() {
        let long = "中".repeat(321);
        let d = draft(
            "work",
            "report",
            "覆盖率",
            &[("表格.csv", &long), ("b", "ok")],
        );
        let report = produce(&d).unwrap();
        assert!(report
            .output
            .contains(&format!("> {}…\n", "中".repeat(320))));
        assert!(!report.output.contains(&long));
        assert!(report.evidence.contains("2/2"));
        let code = "a\n<<<<<<< ours\n// TODO\t";
        let review = produce(&draft("coding", "review", "检查", &[("a.ts", code)])).unwrap();
        assert!(review.output.contains("L2 · 疑似合并"));
        assert!(review.output.contains("L3 · 含 TODO"));
        assert!(review.evidence.contains("3 行"));
    }

    #[test]
    fn patch_only_compares_distinct_frozen_versions() {
        let mut d = draft(
            "coding",
            "patch",
            "比较",
            &[("a.ts", "old"), ("b.ts", "new\n")],
        );
        let patch = produce(&d).unwrap();
        assert!(patch.output.starts_with("--- a/a.ts\n+++ b/a.ts\n"));
        assert!(patch
            .output
            .contains("-old\n\\ No newline at end of file\n+new\n"));
        assert!(patch.evidence.contains("新增 1 行，删除 1 行"));
        d.sources[0].text = "new\n".into();
        assert_eq!(criterion(&d).unwrap_err(), PATCH);
        d.sources.pop();
        assert!(produce(&d).is_err());
    }

    #[test]
    fn invalid_snapshots_and_mode_mismatches_fail_before_execution() {
        for name in ["", "..", "NUL", "a/../b", "x\\y", "f\nx", "x:y"] {
            assert!(criterion(&draft("work", "report", "检查", &[(name, "x")])).is_err());
        }
        for text in [
            "",
            "  ",
            "x\0y",
            "x\u{202e}",
            "x\ry",
            &"a".repeat(PROJECT_BYTES + 1),
        ] {
            assert!(criterion(&draft("work", "report", "检查", &[("a", text)])).is_err());
        }
        assert!(criterion(&draft("work", "report", "检查", &[("a", "x"); 9])).is_err());
        assert!(criterion(&draft("work", "checklist", &"字".repeat(501), &[])).is_err());
        assert!(criterion(&draft("coding", "report", "检查", &[("a", "x")])).is_err());
    }
}
