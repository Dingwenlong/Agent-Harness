//! Pure, bounded transformations over frozen inputs. Never opens a path, invokes a
//! compiler, or infers the outcome of a test from the contents of a source file.
pub mod project;
use agent_proto::{sha256, workspace::*, Error, Result};
use std::collections::HashSet;
use std::fmt::Write;
use std::ops::Range;

pub fn produce_mode(
    d: &ModeDraft,
    items: &[Material],
    knowledge: &[Citation],
) -> Result<ModeOutput> {
    if !items.iter().map(|m| m.id).eq(d.inputs.iter().copied())
        || !knowledge.iter().map(|k| k.id).eq(d.atoms.iter().copied())
    {
        return Err(Error::Invalid);
    }
    produce_from_materials(d.task_mode, d.action, &d.title, items, knowledge)
}

/// Both Studio selections and project snapshots arrive here after their own
/// authorization and version checks. This transformation needs no view state.
pub fn produce_from_materials(
    mode: TaskMode,
    action: ModeAction,
    title: &str,
    items: &[Material],
    knowledge: &[Citation],
) -> Result<ModeOutput> {
    use ModeAction::*;
    match (mode, action) {
        (TaskMode::Work, Report) if (1..=64).contains(&items.len()) => {}
        (TaskMode::Coding, Review) if (1..=16).contains(&items.len()) => {}
        (TaskMode::Coding, Patch | VerifiedPatch) if items.len() == 2 => {}
        _ => return Err(Error::Invalid),
    }
    if knowledge.len() > 16
        || items.iter().map(|m| m.id).collect::<HashSet<_>>().len() != items.len()
        || knowledge.iter().map(|k| k.id).collect::<HashSet<_>>().len() != knowledge.len()
    {
        return Err(Error::Invalid);
    }
    for m in items {
        if let Some(s) = &m.text {
            if s.len() > 1_048_576 || s.contains('\0') {
                return Err(Error::Invalid);
            }
            if s.len() as i64 != m.bytes || sha256(s.as_bytes()) != m.hash {
                return Err(Error::Stale);
            }
        }
    }
    if matches!(action, Patch | VerifiedPatch) {
        // The caller must keep VerifiedPatch blocked until it has independent
        // evidence. A patch is exactly the same artifact in both cases.
        return patch(title, &items[0], &items[1]);
    }
    let mut body = format!("# {title}\n\n");
    let covered = match action {
        Report => report(&mut body, items),
        Review => review(&mut body, items)?,
        _ => unreachable!(),
    };
    if !knowledge.is_empty() {
        body.push_str("\n## 选定的知识依据\n\n");
        for k in knowledge {
            let _ = writeln!(
                body,
                "### {} · v{} · K{}\n\n{}\n\n来源 · {} · v{}\n",
                k.name, k.version, k.id, k.body, k.source, k.source_version
            );
        }
    }
    Ok(ModeOutput {
        product: super::document(&format!("{title}.md"), &body),
        covered,
        total: items.len(),
        added: 0,
        removed: 0,
    })
}

fn report(body: &mut String, items: &[Material]) -> usize {
    let covered = items
        .iter()
        .filter(|m| m.text.as_deref().is_some_and(|s| !s.trim().is_empty()))
        .count();
    let _ = writeln!(
        body,
        "正文覆盖 {covered}/{} · {} 份未覆盖\n\n逐份核对选中版本，仅摘录非空文本的前 320 个字符。\n",
        items.len(),
        items.len() - covered
    );
    for (i, m) in items.iter().enumerate() {
        let _ = writeln!(
            body,
            "## {}. {} · v{} · #{}\n",
            i + 1,
            m.name,
            m.version,
            m.id
        );
        match m.text.as_deref().map(str::trim) {
            Some("") => body.push_str("未覆盖 · 正文为空。\n\n"),
            None => {
                let _ = writeln!(body, "未覆盖 · {} 未提供可读取的文本。\n", m.mime);
            }
            Some(s) => {
                let mut chars = s.chars();
                let excerpt: String = chars.by_ref().take(320).collect();
                let suffix = if chars.next().is_some() { "…" } else { "" };
                let _ = writeln!(
                    body,
                    "已覆盖 · 摘录\n\n> {}{suffix}\n",
                    excerpt.replace('\n', "\n> ")
                );
            }
        }
    }
    covered
}

fn review(body: &mut String, items: &[Material]) -> Result<usize> {
    body.push_str("只读检查选中的文本快照。按行查找冲突标记、TODO / FIXME、行尾空白及末行换行缺失。每份文件最多列出前 20 处。\n\n未编译、未运行测试，也未写回项目。\n\n");
    for m in items {
        let s = m.text.as_deref().ok_or(Error::Invalid)?;
        let _ = writeln!(
            body,
            "## {} · v{} · #{}\n\nSHA-256 · {}\n",
            m.name, m.version, m.id, m.hash
        );
        let mut count = 0;
        let mut lines = 0;
        for (i, raw) in s.split_inclusive('\n').enumerate() {
            lines = i + 1;
            let trimmed = raw.trim_start();
            let mut note = |message: &str| {
                count += 1;
                if count <= 20 {
                    let _ = writeln!(body, "- L{lines} · {message}");
                }
            };
            if ["<<<<<<<", "=======", ">>>>>>>"]
                .iter()
                .any(|tag| trimmed.starts_with(tag))
            {
                note("疑似合并冲突标记");
            }
            if raw.contains("TODO") || raw.contains("FIXME") {
                note("含 TODO 或 FIXME 标记");
            }
            if raw.trim_end_matches(['\r', '\n']).ends_with([' ', '\t']) {
                note("行尾存在空格或制表符");
            }
            if !raw.ends_with('\n') {
                note("末行缺少换行符");
            }
        }
        let _ = writeln!(body, "\n扫描 {lines} 行，命中 {count} 处。\n");
    }
    Ok(items.len())
}

pub fn patch(title: &str, base: &Material, candidate: &Material) -> Result<ModeOutput> {
    if !valid_target(&base.name) {
        return Err(Error::Invalid);
    }
    let a = base.text.as_deref().ok_or(Error::Invalid)?;
    let b = candidate.text.as_deref().ok_or(Error::Invalid)?;
    if a == b {
        return Err(Error::Invalid);
    }
    Ok(render_patch(title, &base.name, &changes(a, b)?))
}

// Only called with a validated base name or validated indexed project path.
fn render_patch(title: &str, name: &str, edits: &[Edit<'_>]) -> ModeOutput {
    let tab = if name.contains(' ') { "\t" } else { "" };
    let mut diff = format!("--- a/{name}{tab}\n+++ b/{name}{tab}\n");
    let mut hunks: Vec<Range<usize>> = Vec::new();
    let mut added = 0;
    let mut removed = 0;
    for (i, (tag, _)) in edits.iter().enumerate() {
        match tag {
            '+' => added += 1,
            '-' => removed += 1,
            _ => continue,
        }
        let start = i.saturating_sub(3);
        let end = (i + 4).min(edits.len());
        if let Some(last) = hunks.last_mut().filter(|r| r.end >= start) {
            last.end = end;
        } else {
            hunks.push(start..end);
        }
    }

    let (mut cursor, mut old, mut new) = (0, 0, 0);
    for h in hunks {
        let slice = &edits[h.clone()];
        old += h.start - cursor;
        new += h.start - cursor;
        let from = slice.iter().filter(|(tag, _)| *tag != '+').count();
        let to = slice.iter().filter(|(tag, _)| *tag != '-').count();
        let _ = writeln!(
            diff,
            "@@ -{},{from} +{},{to} @@",
            old + usize::from(from != 0),
            new + usize::from(to != 0)
        );
        for (tag, line) in slice {
            diff.push(*tag);
            diff.push_str(line);
            if !line.ends_with('\n') {
                diff.push_str("\n\\ No newline at end of file\n");
            }
        }
        old += from;
        new += to;
        cursor = h.end;
    }
    ModeOutput {
        product: Product {
            name: format!("{title}.patch"),
            mime: "text/x-diff".into(),
            bytes: diff.into_bytes(),
        },
        covered: 2,
        total: 2,
        added,
        removed,
    }
}

type Edit<'a> = (char, &'a str);

fn changes<'a>(before: &'a str, after: &'a str) -> Result<Vec<Edit<'a>>> {
    // split_inclusive retains both the CR in CRLF and a missing final newline.
    let lines = |s: &'a str| s.split_inclusive('\n').take(100_001).collect::<Vec<_>>();
    let a = lines(before);
    let b = lines(after);
    if a.len().max(b.len()) > 100_000 {
        return Err(Error::Budget);
    }
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[start..]
        .iter()
        .rev()
        .zip(b[start..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let mut result = Vec::with_capacity(a.len() + b.len());
    result.extend(a[..start].iter().map(|s| (' ', *s)));
    let old = &a[start..a.len() - tail];
    let new = &b[start..b.len() - tail];
    if let Some(middle) = shortest_edits(old, new) {
        result.extend(middle);
    } else {
        // For a very large rewrite, emit one exact replacement rather than
        // allocating an unbounded trace. Never truncate either version.
        result.extend(old.iter().map(|s| ('-', *s)));
        result.extend(new.iter().map(|s| ('+', *s)));
    }
    result.extend(a[a.len() - tail..].iter().map(|s| (' ', *s)));
    Ok(result)
}

// Bounded Myers search on the changed middle. At distance d, index i
// represents i removals and d-i insertions; each cell stores the furthest x.
fn shortest_edits<'a>(a: &[&'a str], b: &[&'a str]) -> Option<Vec<Edit<'a>>> {
    fn predecessor(prev: &[usize], i: usize) -> usize {
        if i == 0 || (i < prev.len() && prev[i] > prev[i - 1]) {
            i
        } else {
            i - 1
        }
    }

    const MAX_DISTANCE: usize = 768;
    if a.is_empty() || b.is_empty() || a.len().abs_diff(b.len()) > MAX_DISTANCE {
        return None;
    }
    let mut budget = 8 * 1024 * 1024usize;
    let mut trace = vec![vec![0usize]];
    for distance in 1..=MAX_DISTANCE.min(a.len() + b.len()) {
        let prev = trace.last()?;
        let mut current = Vec::with_capacity(distance + 1);
        for mut i in 0..=distance {
            let p = predecessor(prev, i);
            let mut x = prev[p] + i - p;
            let mut y = x + distance - 2 * i;
            while x < a.len() && y < b.len() {
                budget = budget.checked_sub(a[x].len().min(b[y].len()))?;
                if a[x] != b[y] {
                    break;
                }
                x += 1;
                y += 1;
            }
            if x == a.len() && y == b.len() {
                let mut reverse = Vec::new();
                for step in trace.iter().rev() {
                    let p = predecessor(step, i);
                    let from_x = step[p] + i - p;
                    while x > from_x {
                        x -= 1;
                        y -= 1;
                        reverse.push((' ', a[x]));
                    }
                    if p == i {
                        y -= 1;
                        reverse.push(('+', b[y]));
                    } else {
                        x -= 1;
                        reverse.push(('-', a[x]));
                    }
                    i = p;
                }
                reverse.reverse();
                return Some(reverse);
            }
            current.push(x);
        }
        trace.push(current);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(id: i64, name: &str, text: &str) -> Material {
        Material {
            id,
            name: name.into(),
            version: id,
            mime: "text/plain".into(),
            bytes: text.len() as i64,
            hash: sha256(text.as_bytes()),
            text: Some(text.into()),
            raster_base64: None,
        }
    }

    fn draft(task_mode: TaskMode, action: ModeAction, inputs: Vec<i64>) -> ModeDraft {
        ModeDraft {
            key: "test-mode-1".into(),
            board: 1,
            revision: 1,
            task_mode,
            action,
            title: "版本核对".into(),
            inputs,
            atoms: vec![],
            after: None,
        }
    }

    #[test]
    fn report_counts_nonempty_text_and_names_each_missing_version() {
        let mut items: Vec<_> = (1..=40)
            .map(|id| file(id, "表格.csv", "销售额,100"))
            .collect();
        items[7] = file(8, "空白.csv", "   \n");
        items[28].mime = "application/pdf".into();
        items[28].text = None;
        let d = draft(TaskMode::Work, ModeAction::Report, (1..=40).collect());
        let result = produce_mode(&d, &items, &[]).unwrap();
        assert_eq!((result.covered, result.total), (38, 40));
        let text = String::from_utf8(result.product.bytes).unwrap();
        assert!(text.contains("正文覆盖 38/40"));
        assert!(text.contains("空白.csv · v8"));
        assert!(text.contains("application/pdf 未提供可读取的文本"));
        assert_eq!(text.matches("销售额,100").count(), 38);
    }

    #[test]
    fn review_identifies_the_file_and_actual_lines_without_claiming_a_test() {
        let items = [file(
            1,
            "main.rs",
            "fn main() {\r\n    // TODO \r\n<<<<<<< ours\r\n}",
        )];
        let d = draft(TaskMode::Coding, ModeAction::Review, vec![1]);
        let out = produce_mode(&d, &items, &[]).unwrap();
        let body = String::from_utf8(out.product.bytes).unwrap();
        for marker in [
            "main.rs · v1",
            "L2 · 含 TODO",
            "L2 · 行尾",
            "L3 · 疑似合并",
            "L4 · 末行",
            "未运行测试",
        ] {
            assert!(body.contains(marker), "{marker}");
        }
    }

    #[test]
    fn invalid_scope_and_corrupt_text_are_rejected() {
        let mut items = [file(1, "a.rs", "a"), file(2, "b.rs", "b")];
        let mut d = draft(TaskMode::Work, ModeAction::Patch, vec![1, 2]);
        assert!(produce_mode(&d, &items, &[]).is_err());
        d.task_mode = TaskMode::Coding;
        d.inputs.swap(0, 1);
        assert!(produce_mode(&d, &items, &[]).is_err());
        d.inputs.swap(0, 1);
        items[1].text = Some("c".into());
        assert!(matches!(produce_mode(&d, &items, &[]), Err(Error::Stale)));
    }

    #[test]
    fn patch_keeps_raw_lines_and_only_targets_the_baseline() {
        let items = [
            file(1, "版本一.rs", "头部\r\n旧值"),
            file(2, "candidate.rs", "头部\r\n新值\r\n"),
        ];
        for action in [ModeAction::Patch, ModeAction::VerifiedPatch] {
            let d = draft(TaskMode::Coding, action, vec![1, 2]);
            let out = produce_mode(&d, &items, &[]).unwrap();
            assert_eq!((out.added, out.removed), (1, 1));
            assert_eq!(out.product.mime, "text/x-diff");
            assert_eq!(out.product.name, "版本核对.patch");
            assert_eq!(
                String::from_utf8(out.product.bytes).unwrap(),
                "--- a/版本一.rs\n+++ b/版本一.rs\n@@ -1,2 +1,2 @@\n 头部\r\n-旧值\n\\ No newline at end of file\n+新值\r\n"
            );
        }
    }

    #[test]
    fn hunks_use_three_context_lines_and_apply_offsets() {
        let a = file(1, "base.txt", "1\n2\n3\n4\n5\n6\n7\n8\n9\n");
        let b = file(2, "next.txt", "A\n1\n2\n3\n4\n5\n6\n7\n8\nB\n");
        let result = patch("title", &a, &b).unwrap();
        assert_eq!((result.added, result.removed), (2, 1));
        assert_eq!(
            String::from_utf8(result.product.bytes).unwrap(),
            "--- a/base.txt\n+++ b/base.txt\n@@ -1,3 +1,4 @@\n+A\n 1\n 2\n 3\n@@ -6,4 +7,4 @@\n 6\n 7\n 8\n-9\n+B\n"
        );
        assert!(patch("title", &a, &a).is_err());
        for name in [
            "../x",
            "a\\b",
            "a\tb",
            "C:evil",
            "a\n+++ b/z",
            ".git",
            "NUL.txt",
        ] {
            assert!(patch("title", &file(1, name, "a"), &b).is_err(), "{name}");
        }
    }

    #[test]
    fn edits_reconstruct_both_inputs_including_repeated_lines_and_broad_rewrites() {
        let mut words = vec![String::new()];
        for i in 1..64 {
            let mut word = words[(i - 1) / 2].clone();
            word.push_str(if i % 2 == 0 { "A\n" } else { "B\n" });
            words.push(word);
        }
        words.extend(["a\n".repeat(900), "b\n".repeat(900)]);
        for a in &words {
            for b in &words {
                let edits = changes(a, b).unwrap();
                for (skip, original) in [('+', a), ('-', b)] {
                    let recovered: String = edits
                        .iter()
                        .filter(|(t, _)| *t != skip)
                        .map(|(_, s)| *s)
                        .collect();
                    assert_eq!(&recovered, original);
                }
            }
        }
    }
}
