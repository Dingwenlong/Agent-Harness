//! Deterministic local transformations over the exact snapshots in the draft.
use crate::studio::{self, modes::produce_from_materials};
use agent_proto::local_tasks::{
    checklist, planned_criterion, Draft, Output, Result, ToolPlan, INSPECT, SKILL,
};
use agent_proto::{
    sha256,
    workspace::{Material, ModeAction, TaskMode, Work},
};

const INPUT: &str = "ERR_INPUT_INVALID";
const PATCH: &str = "ERR_PATCH_INVALID";
const LIMIT: &str = "ERR_RESULT_LIMIT";
const INVALID: &str = "ERR_INVALID_REQUEST";
const MISSING: &str = "ERR_EXECUTOR_UNAVAILABLE";

/// The package hash is pinned by storage before and during execution.
pub fn package(executor: &str) -> Result<&'static str> {
    let packages = &studio::plugins::catalog().map_err(|_| MISSING)?.package;
    match executor {
        "poster" => Ok(&packages.poster),
        "inspect" => Ok(&packages.inspect),
        _ => Err(MISSING),
    }
}

fn inspect(d: &Draft) -> Result<Output> {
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

pub fn produce(d: &Draft) -> Result<Output> {
    produce_planned(d, None)
}

pub fn produce_planned(d: &Draft, plan: Option<&ToolPlan>) -> Result<Output> {
    planned_criterion(d, plan)?;
    if plan.is_none() {
        match d.executor.as_deref().unwrap_or("tool") {
            "tool" | "checked_patch" => {}
            "inspect" => return inspect(d),
            "poster" => return crate::poster::render(d),
            "skill" => return summarize(d),
            _ => return Err(MISSING),
        }
    }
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
    use super::*;
    use agent_proto::{
        local_tasks::{criterion, Source},
        workspace::PROJECT_BYTES,
    };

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
