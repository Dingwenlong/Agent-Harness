//! Freeze a deterministic excerpt for inference while keeping the original
//! verified bytes in CodeProject for transformation and delivery.
use super::*;
use std::ops::Range;

pub(super) const BUDGET: usize = 6000;
const RADIUS: usize = 6;

fn identifiers(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty() && !s.starts_with(|c: char| c.is_numeric()))
        .filter(|s| {
            !matches!(
                *s,
                "let"
                    | "const"
                    | "var"
                    | "fn"
                    | "pub"
                    | "return"
                    | "function"
                    | "export"
                    | "import"
                    | "from"
            )
        })
}

// First best match wins, falling back to the first nonempty line.
fn anchor(lines: &[&str], terms: &HashSet<&str>) -> usize {
    let mut best = (0, 0);
    for (i, line) in lines.iter().enumerate() {
        let score = usize::from(!line.trim().is_empty())
            + identifiers(line)
                .filter(|s| terms.contains(s))
                .collect::<HashSet<_>>()
                .len();
        if score > best.0 {
            best = (score, i);
        }
    }
    best.1
}

struct Window<'a> {
    index: usize,
    lines: Vec<&'a str>,
    range: Range<usize>,
}

impl Window<'_> {
    fn set(&self, item: &mut Value, range: Range<usize>) {
        item["start_line"] = json!(range.start + 1);
        item["text"] = json!(self.lines[range].concat());
    }
}

pub(super) fn context(project: &CodeProject, goal: &str, rules: Vec<Value>) -> Result<String> {
    let mut terms: HashSet<_> = identifiers(goal).collect();
    for file in &project.files {
        if let Some(t) = project.targets.iter().find(|t| t.id == file.id) {
            let text = file.text.as_deref().ok_or(Error::Invalid)?;
            for line in text.lines().skip(t.start - 1).take(t.end - t.start + 1) {
                terms.extend(identifiers(line));
            }
        }
    }
    let mut inputs = Vec::new();
    let mut windows = Vec::new();
    for (index, file) in project.files.iter().enumerate() {
        let text = file.text.as_deref().ok_or(Error::Invalid)?;
        let mut item = json!({"name":file.name,"version":file.version});
        if text.len() <= 2048 && text.lines().count() <= 80 {
            item["text"] = json!(text);
        } else {
            let lines = text.split_inclusive('\n').collect::<Vec<_>>();
            let range = if let Some(t) = project.targets.iter().find(|t| t.id == file.id) {
                t.start - 1..t.end
            } else {
                let i = anchor(&lines, &terms);
                i..i + 1
            };
            let window = Window {
                index,
                lines,
                range,
            };
            window.set(&mut item, window.range.clone());
            windows.push(window);
        }
        inputs.push(item);
    }

    // Reserve every requested line and one anchor per large reference first.
    // Count encoded JSON bytes, including CRLF escaping and knowledge.
    let mut data = json!({"资料":inputs,"知识":rules});
    let mut bytes = data.to_string().len();
    if bytes > BUDGET {
        return Err(Error::Budget);
    }
    for _ in 0..RADIUS {
        for w in &mut windows {
            let item = &mut data["资料"][w.index];
            for before in [true, false] {
                let mut next = w.range.clone();
                if before && next.start > 0 {
                    next.start -= 1;
                } else if !before && next.end < w.lines.len() {
                    next.end += 1;
                } else {
                    continue;
                }
                let mut expanded = item.clone();
                w.set(&mut expanded, next.clone());
                let size = bytes - item.to_string().len() + expanded.to_string().len();
                if size <= BUDGET {
                    bytes = size;
                    w.range = next;
                    *item = expanded;
                }
            }
        }
    }
    Ok(data.to_string())
}
