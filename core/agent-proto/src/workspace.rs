//! Local desktop protocol. One database per local workspace. Asset references pin a version row.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: i64,
    pub x: f64,
    pub y: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<u32>,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub nodes: Vec<Node>,
    pub zoom: f64,
    pub x: f64,
    pub y: f64,
}
impl Default for Scene {
    fn default() -> Self {
        Self {
            nodes: vec![],
            zoom: 1.0,
            x: 0.,
            y: 0.,
        }
    }
}
pub const INSPECTOR_ID: &str = "asset-inspector";
pub const INSPECT_TOOL: &str = "harness.asset-inspector.inspect";

pub const POSTER_ID: &str = "poster";
pub const POSTER_TOOL: &str = "harness.poster.compose";

#[derive(Serialize)]
pub struct PluginPackages {
    pub inspect: String,
    pub poster: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelSource {
    Bundled,
    Installed,
    Off,
}

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PortableOrigin {
    Skill,
    Codex,
    Legacy,
    Dsh,
    Native,
}
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ResourceKind {
    Skill,
    Document,
    Image,
}
#[derive(Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct StaticResource {
    pub path: String,
    pub kind: ResourceKind,
    pub body: String,
}

/// Only reviewed static projections. No executable field, endpoint, headers or absolute paths.
#[derive(Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct PortableBundle {
    pub slug: String,
    pub version: String,
    pub origin: PortableOrigin,
    pub source_hash: String,
    pub files: Vec<StaticResource>,
    pub connections: Vec<String>,
}

/// Fixed bindings for the desktop's trusted, declarative package. No arbitrary handler names.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ToolBinding {
    pub tool: String,
    pub package: String,
    pub revision: String,
    pub scope: String,
    pub board: i64,
    pub board_revision: i64,
    pub task_mode: TaskMode,
}

// Serde's internally tagged unit visitor skips surplus fields. Keep unit
// commands wire-compatible, but accept only an object containing the tag.
fn no_arguments<'de, D: serde::Deserializer<'de>>(d: D) -> Result<(), D::Error> {
    let args = std::collections::BTreeMap::<String, serde::de::IgnoredAny>::deserialize(d)?;
    if !args.is_empty() {
        return Err(serde::de::Error::custom("unexpected workspace arguments"));
    }
    Ok(())
}

// Only a proposed action crosses back to the main process. No tool arguments,
// file access, automatic dispatch or provider selection in this protocol.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkAction {
    Dedupe,
    Measure,
    Outline,
    Preview,
    Repair,
    Save,
    Stop,
}

#[derive(Deserialize, Serialize, Debug)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    WorkStepStart {
        key: String,
        goal: String,
        facts: Vec<String>,
        allowed: Vec<WorkAction>,
    },
    WorkStepPoll {
        key: String,
        cancel: bool,
    },
    /// Read-only extraction. Input is the exact version selected by the main
    /// process. This command cannot create, approve or replace knowledge.
    KnowledgeExtract {
        key: String,
        text: String,
    },
    KnowledgePoll {
        key: String,
        cancel: bool,
    },
    PortableList {
        board: i64,
    },
    PortableSave {
        board: i64,
        bundle: PortableBundle,
    },
    PortableRead {
        board: i64,
        id: i64,
        revision: i64,
    },
    PortableSwitch {
        board: i64,
        id: i64,
        revision: i64,
        enabled: bool,
    },
    PortableUse {
        board: i64,
        id: i64,
        revision: i64,
        item: usize,
    },
    ModeDefault {
        board: i64,
        revision: i64,
        task_mode: TaskMode,
    },
    ModePreview {
        draft: ModeDraft,
    },
    ModeSubmit {
        draft: ModeDraft,
        digest: String,
    },
    ModeDecide {
        id: i64,
        revision: i64,
        decision: ModeDecision,
    },
    #[serde(deserialize_with = "no_arguments")]
    State,
    ChiefProgress {
        key: String,
        known: Option<String>,
    },
    PluginConfigure {
        id: String,
        expected_revision: String,
        enabled: bool,
    },
    ToolSearch {
        board: i64,
        task_mode: TaskMode,
        query: String,
    },
    ToolDescribe {
        binding: ToolBinding,
    },
    WorkInspectGroups {
        binding: ToolBinding,
        inputs: Vec<i64>,
    },
    InspectSelection {
        key: String,
        binding: ToolBinding,
        title: String,
        inputs: Vec<i64>,
    },
    PosterSelection {
        key: String,
        binding: ToolBinding,
        title: String,
        inputs: Vec<i64>,
    },
    ModelSelect {
        source: ModelSource,
    },
    ChiefStart {
        task: ChiefTask,
    },
    CodeStart {
        task: ChiefTask,
    },
    /// Studio has no authoritative project binding supplied by the caller.
    #[serde(rename = "project.capabilities", deserialize_with = "no_arguments")]
    ProjectCapabilities,
    ProjectStart {
        task: ChiefTask,
        targets: Vec<EditRange>,
    },
    ChiefHold {
        key: String,
        paused: bool,
    },
    ChiefCancel {
        key: String,
    },
    Search {
        query: String,
    },
    Read {
        id: i64,
    },
    ReadOriginal {
        id: i64,
    },
    Board {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        space: Option<String>,
    },
    Save {
        board: i64,
        revision: i64,
        scene: Scene,
    },
    Rename {
        board: i64,
        name: String,
    },
    DeleteBoard {
        board: i64,
        revision: i64,
    },
    Note {
        name: String,
        text: String,
        previous: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        space: Option<String>,
    },
    Propose {
        board: i64,
        draft: AtomDraft,
    },
    LibraryList {
        scope: String,
    },
    LibraryPropose {
        scope: String,
        drafts: Vec<LibraryDraft>,
        generator: String,
        edit: Option<i64>,
    },
    LibraryReview {
        scope: String,
        ids: Vec<i64>,
        decision: AtomDecision,
    },
    ReviewAtom {
        board: i64,
        id: i64,
        decision: AtomDecision,
    },
    /// Submitted only through the trusted desktop main process after the user
    /// has selected individual project files. Paths are labels, never I/O.
    IndexImport {
        board: i64,
        revision: i64,
        files: Vec<IndexedFile>,
    },
    Import {
        name: String,
        mime: String,
        data: String,
        previous: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        space: Option<String>,
    },
    ImportDocument {
        name: String,
        mime: String,
        data: String,
        original: Option<String>,
        previous: Option<i64>,
        folder_key: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        space: Option<String>,
    },
    Favorite {
        id: i64,
        value: bool,
    },
    Run {
        key: String,
        board: i64,
        revision: i64,
        kind: Work,
        title: String,
        inputs: Vec<i64>,
        after: Option<i64>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        atoms: Vec<i64>,
    },
    Decide {
        id: i64,
        accept: bool,
    },
    App {
        enabled: bool,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct ChiefTask {
    pub key: String,
    pub board: i64,
    pub revision: i64,
    pub goal: String,
    pub required: Vec<String>,
    pub retries: u32,
    #[serde(default)]
    pub max_chars: Option<u32>,
    pub inputs: Vec<i64>,
    pub atoms: Vec<i64>,
    /// Absent on older tasks so their stored JSON and idempotency keys stay stable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cases: Vec<Probe>,
}

/// A data-only check against a selected module's named export.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Probe {
    pub file: i64,
    pub symbol: String,
    pub args: Vec<serde_json::Value>,
    pub expected: serde_json::Value,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct IndexedFile {
    pub path: String,
    pub text: String,
    pub hash: String,
}

pub struct FrozenTask {
    pub task: ChiefTask,
    pub context: String,
    /// A single, version-pinned source snapshot. Never accepted from the renderer.
    pub code: Option<Material>,
    pub project: Option<CodeProject>,
    pub sources: Vec<crate::SourceRef>,
}

impl ChiefTask {
    /// The explicit limit and a simple Chinese "不超过 N 字" constraint can only narrow each other.
    pub fn limit(&self) -> usize {
        let mut n = self.max_chars.unwrap_or(300).min(300) as usize;
        let goal = self.goal.replace(' ', "");
        for (i, _) in goal.match_indices('字') {
            let before = &goal[..i];
            let prefix = before.trim_end_matches(|c: char| c.is_ascii_digit());
            if ["不超过", "最多", "限", "至多"]
                .iter()
                .any(|s| prefix.ends_with(s))
                || goal[i..].starts_with("字以内")
            {
                if let Ok(max) = before[prefix.len()..].parse::<usize>() {
                    n = n.min(max)
                }
            }
        }
        n
    }
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct LibraryDraft {
    pub name: String,
    pub kind: AtomKind,
    pub aliases: Vec<String>,
    pub body: String,
    pub source: i64,
    pub quote: String,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct AtomDraft {
    pub name: String,
    pub kind: AtomKind,
    pub aliases: Vec<String>,
    pub body: String,
    pub source: i64,
    pub quote: String,
    pub previous: Option<i64>,
    pub requires: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum AtomKind {
    Term,
    Metric,
    Rule,
    Process,
    Faq,
    Action,
    Capability,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AtomDecision {
    Approve,
    Reject,
    Retire,
}

pub struct Citation {
    pub id: i64,
    pub name: String,
    pub version: i64,
    pub body: String,
    pub source: String,
    pub source_version: i64,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Copy, Clone)]
#[serde(rename_all = "snake_case")]
pub enum Work {
    Brief,
    Poster,
    Inspect,
    Todo,
}

#[derive(Debug)]
pub struct Material {
    pub id: i64,
    pub name: String,
    pub version: i64,
    pub mime: String,
    pub bytes: i64,
    pub hash: String,
    pub text: Option<String>,
    /// Present only on the first selected raster for a local poster.
    pub raster_base64: Option<String>,
}

pub struct Product {
    pub name: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// Working style only. Neither a workspace identity nor a model route.
#[derive(Serialize, Deserialize, Debug, PartialEq, Copy, Clone)]
#[serde(rename_all = "snake_case")]
pub enum TaskMode {
    Work,
    Coding,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Copy, Clone)]
#[serde(rename_all = "snake_case")]
pub enum ModeAction {
    Report,
    Review,
    Patch,
    VerifiedPatch,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Copy, Clone)]
#[serde(rename_all = "snake_case")]
pub enum ModeDecision {
    Accept,
    Reject,
    Revoke,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct ModeDraft {
    pub key: String,
    pub board: i64,
    pub revision: i64,
    pub task_mode: TaskMode,
    pub action: ModeAction,
    pub title: String,
    pub inputs: Vec<i64>,
    pub atoms: Vec<i64>,
    pub after: Option<i64>,
}

/// Only the trusted local transformer can return these counts and bytes.
pub struct ModeOutput {
    pub product: Product,
    pub covered: usize,
    pub total: usize,
    pub added: usize,
    pub removed: usize,
}

// Patch paths must be unambiguous single file names even when exported on
// Windows. No prefixes from the caller and no path from the candidate.
pub fn valid_target(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_lowercase();
    !name.is_empty()
        && name.len() <= 255
        && name == name.trim()
        && !name.ends_with('.')
        && !name.eq_ignore_ascii_case(".git")
        && !matches!(stem.as_str(), "con" | "nul" | "aux" | "prn")
        && !stem
            .strip_prefix("com")
            .or_else(|| stem.strip_prefix("lpt"))
            .is_some_and(|n| {
                matches!(n, "¹" | "²" | "³") || (n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
            })
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " ._()-+".contains(c))
}

pub const PROJECT_BYTES: usize = 128 * 1024;

pub fn valid_project_paths<'a>(paths: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = std::collections::HashSet::new();
    for path in paths {
        if path.chars().count() > 255
            || !path
                .split('/')
                .all(|s| !s.starts_with('.') && valid_target(s))
            || !seen.insert(path.to_lowercase())
        {
            return false;
        }
    }
    // A file in one entry must never also be a directory in another.
    seen.iter().all(|path| {
        path.match_indices('/')
            .all(|(n, _)| !seen.contains(&path[..n]))
    })
}

pub fn valid_project_text(text: &str, hash: &str) -> bool {
    text.len() <= PROJECT_BYTES
        && text.lines().count() <= 5000
        && valid_code_text(text)
        && crate::sha256(text.as_bytes()) == hash
}

/// Keep the original single-line profile small and restricted to file names.
pub fn valid_code_source(base: &Material) -> bool {
    valid_target(&base.name)
        && base.text.as_deref().is_some_and(|s| {
            s.len() <= 2048
                && s.lines().count() <= 80
                && valid_code_text(s)
                && base.bytes == s.len() as i64
                && base.hash == crate::sha256(s.as_bytes())
        })
}

pub fn valid_code_text(s: &str) -> bool {
    !s.trim().is_empty()
        && !s.contains("<|")
        && !s.chars().any(|c| {
            matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{2028}' | '\u{2029}')
                || (c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        })
        && s.lines().all(|line| {
            !line.contains('\r')
                && !["~~~", "```", "<<<<<<<", "=======", ">>>>>>>"]
                    .iter()
                    .any(|prefix| line.trim_start().starts_with(prefix))
        })
}

pub const CODE_PROFILE: &str = "local-code-line-v1";

/// Validate before returning the exact edit. Text already present in an
/// unrelated comment or a different declaration cannot fulfill a requirement.
pub fn changed_line<'a>(base: &str, candidate: &'a str) -> Option<&'a str> {
    if candidate.len() > 4096 || !valid_code_text(candidate) {
        return None;
    }
    let mut lines = candidate.split_inclusive('\n');
    let mut changed = None;
    for old in base.split_inclusive('\n') {
        let new = lines.next()?;
        if old == new {
            continue;
        }
        let indent = |line: &str| line.len() - line.trim_start_matches([' ', '\t']).len();
        let end = |line: &str| line.len() - line.trim_end_matches(['\r', '\n']).len();
        if changed.is_some()
            || old.trim() == new.trim()
            || old.trim().is_empty()
            || new.trim().is_empty()
            || old[..indent(old)] != new[..indent(new)]
            || end(old) != end(new)
        {
            return None;
        }
        changed = Some(new.trim_end_matches(['\r', '\n']));
    }
    changed.filter(|_| lines.next().is_none())
}

pub const PROJECT_PROFILE: &str = "local-code-project-v1";
pub const PROBE_PROFILE: &str = "local-quickjs-wasm-v1";

/// Inclusive, one-based line numbers in the original immutable asset.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EditRange {
    pub id: i64,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug)]
pub struct CodeProject {
    pub files: Vec<Material>,
    /// Ordered subset of files (possibly all). Others are context only.
    pub targets: Vec<EditRange>,
}

impl CodeProject {
    pub fn validate(&self) -> crate::Result<()> {
        use crate::Error;
        use std::collections::HashSet;
        if !(1..=4).contains(&self.files.len())
            || self.targets.is_empty()
            || self.targets.len() > self.files.len()
        {
            return Err(Error::Invalid);
        }
        let mut ids = HashSet::new();
        if !valid_project_paths(self.files.iter().map(|f| f.name.as_str())) {
            return Err(Error::Invalid);
        }
        for file in &self.files {
            let text = file.text.as_deref().ok_or(Error::Invalid)?;
            if !valid_project_text(text, &file.hash)
                || file.bytes != text.len() as i64
                || file.id <= 0
                || !ids.insert(file.id)
            {
                return Err(Error::Invalid);
            }
        }
        // Advancing the iterator enforces both order and uniqueness.
        let mut files = self.files.iter();
        let mut total = 0;
        for t in &self.targets {
            let file = files.find(|file| file.id == t.id).ok_or(Error::Denied)?;
            let source = file.text.as_deref().ok_or(Error::Invalid)?;
            if t.start == 0 || t.start > t.end || t.end > source.lines().count() {
                return Err(Error::Invalid);
            }
            let count = t.end - t.start + 1;
            total += count;
            if total > 12
                || source
                    .lines()
                    .skip(t.start - 1)
                    .take(count)
                    .all(|s| s.trim().is_empty())
            {
                return Err(Error::Invalid);
            }
        }
        Ok(())
    }
}
