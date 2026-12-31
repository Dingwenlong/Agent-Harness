//! Project task DTOs and deterministic validation of the frozen request.
//! Acceptance text participates in the persisted preview digest.
use crate::workspace::{valid_target, PROJECT_BYTES};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, sync::atomic::AtomicBool};

pub mod bots;

pub type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "ERR_INVALID_REQUEST";
pub const INSPECT: &str = "harness.asset-inspector.inspect@1.0.0";
pub const SKILL: &str = "centaurus.source-summary@1.0.0";

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub name: String,
    pub text: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutcomeBinding {
    pub index: usize,
    pub artifact: String,
    pub version: i64,
    pub hash: String,
    pub decision: i64,
    pub purpose: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<i64>,
    pub id: String,
    pub space: String,
    pub session: String,
    pub revision: i64,
    pub mode: String,
    pub action: String,
    pub goal: String,
    pub sources: Vec<Source>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bindings: Vec<OutcomeBinding>,
    /// Legacy: bare current seals. With live CTSK 11 learning, a whole
    /// list may instead use current:, fixed: or optional: before each seal.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub knowledge: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executor: Option<String>,
}
// Only the trusted personal channel may hand an accepted, re-read answer to
// the local ledger. No account label, credential or executable tool payload.
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PlanCopy {
    pub origin: String,
    pub goal: String,
    pub answer: String,
}
pub struct Output {
    pub output: String,
    pub filename: String,
    pub evidence: String,
}

pub fn hex(s: &str, size: usize) -> bool {
    s.len() == size
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

// Bound by the trusted host when it opens the task ledger. No runtime
// registration, process-global callbacks or caller-supplied destinations.
pub type VerifyCases = fn(&str, &str, &str, &[Value], &AtomicBool) -> crate::Result<Value>;
#[derive(Clone, Copy)]
pub struct Executors {
    pub produce: fn(&Draft, Option<&ToolPlan>) -> Result<Output>,
    pub package: fn(&str) -> Result<&'static str>,
    pub verify_cases: VerifyCases,
}

const INPUT: &str = "ERR_INPUT_INVALID";
const PATCH: &str = "ERR_PATCH_INVALID";
const LIMIT: &str = "ERR_RESULT_LIMIT";

pub struct ToolPlan {
    pub action: String,
    pub title: String,
    pub items: Vec<String>,
}

/// Corrections bind the original text, including its line endings.
/// Do not normalize a disallowed character before hashing or presenting it.
pub fn disclosure_chars(s: &str) -> bool {
    !s.chars().any(|c| {
        (c.is_control() && !matches!(c, '\n' | '\t'))
            || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    })
}

/// The desktop measures in UTF-16 and String.trim also treats a BOM as
/// whitespace. A blank item must not invalidate an otherwise usable page.
pub fn correction_body(s: &str) -> bool {
    s.encode_utf16().count() <= 4096
        && disclosure_chars(s)
        && s.chars().any(|c| !c.is_whitespace() && c != '\u{feff}')
}

/// A local memory is limited to 512 Unicode scalar values, including spaces.
/// Preserve its exact bytes through disclosure, storage and layered retrieval.
pub fn memory_body(s: &str) -> bool {
    s.chars().count() <= 512
        && disclosure_chars(s)
        && s.chars().any(|c| !c.is_whitespace() && c != '\u{feff}')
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
    pub fn parse(plan: &PlanCopy) -> Result<Self> {
        if !hex(&plan.origin, 64) || !plain(&plan.goal, 500, true) || plan.answer.len() > 4096 {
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

pub fn checklist(goal: &str) -> Result<(Vec<&str>, usize)> {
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

pub fn criterion(d: &Draft) -> Result<String> {
    planned_criterion(d, None)
}

pub fn planned_criterion(d: &Draft, plan: Option<&ToolPlan>) -> Result<String> {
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
            (Some("poster"), "work", "checklist" | "report") => return poster_criterion(d),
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

pub const POSTER: &str = "harness.poster.compose@1.0.0";
const TITLE: &str = "ERR_POSTER_TITLE";
const SOURCES: &str = "ERR_POSTER_SOURCES";

fn unsupported(c: char) -> bool {
    c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}')
}

pub fn poster_title(d: &Draft) -> Result<&str> {
    // Both text-only goals and user-selected text snapshots are valid. The
    // package's 12-character title and 35-character subtitle are hard bounds.
    if d.executor.as_deref() != Some("poster")
        || d.mode != "work"
        || d.delivery.is_some()
        || d.action
            != if d.sources.is_empty() {
                "checklist"
            } else {
                "report"
            }
    {
        return Err(INVALID);
    }
    let goal = d.goal.trim();
    let mut text = goal;
    for command in ["制作海报", "生成海报", "排版海报", "海报"] {
        if let Some(rest) = goal.strip_prefix(command) {
            let value = rest.trim_start();
            text = value.strip_prefix([':', '：']).unwrap_or(value).trim();
            break;
        }
    }
    if !(1..=12).contains(&text.chars().count()) || text.chars().any(unsupported) {
        return Err(TITLE);
    }
    let mut length = 0;
    for source in &d.sources {
        let ext = source
            .name
            .rsplit_once('.')
            .map_or("", |(_, ext)| ext)
            .to_ascii_lowercase();
        if matches!(
            ext.as_str(),
            "png"
                | "jpg"
                | "jpeg"
                | "webp"
                | "svg"
                | "svgz"
                | "gif"
                | "tif"
                | "tiff"
                | "avif"
                | "heic"
                | "bmp"
                | "ico"
                | "pdf"
        ) || source.name.chars().any(unsupported)
        {
            return Err(SOURCES);
        }
        if length > 0 {
            length += "  ·  ".chars().count();
        }
        length += source.name.chars().count();
        if length > 35 {
            return Err(SOURCES);
        }
    }
    Ok(text)
}

fn poster_criterion(d: &Draft) -> Result<String> {
    let title = poster_title(d)?;
    let subtitle = if d.sources.is_empty() {
        "副标题为「本机排版」".to_owned()
    } else {
        format!(
            "副标题按顺序列出所选 {} 份文本快照的文件名，不使用正文或图片",
            d.sources.len()
        )
    };
    Ok(format!("在本机使用 Wasm 排版 800 × 500 海报，标题为「{title}」。{subtitle}。交付 SVG 源文本，不渲染或执行。"))
}
