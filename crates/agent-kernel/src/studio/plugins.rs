//! Closed, static registry for the first-party package. No runtime path resolution,
//! executable entry points, dynamic loader or registration over IPC.
mod asset_inspector;
use super::*;
use agent_proto::{digest, sha256};
use agent_storage::studio::Studio;
use asset_inspector::Metadata;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::OnceLock;

macro_rules! asset {
    ($path:literal) => {
        (
            $path,
            include_str!(concat!("plugins/asset-inspector/", $path)),
        )
    };
}

const FILES: [(&str, &str); 5] = [
    asset!("plugin.json"),
    asset!("schemas/inspect-input.json"),
    asset!("schemas/inspect-output.json"),
    asset!("skills/check-assets/SKILL.md"),
    asset!("ui/inspector.json"),
];

pub mod poster;
macro_rules! poster_file {
    ($path:literal) => {
        ($path, include_str!(concat!("plugins/poster/", $path)))
    };
}
const POSTER_FILES: [(&str, &str); 5] = [
    poster_file!("plugin.json"),
    poster_file!("schemas/layout-input.json"),
    poster_file!("schemas/layout-output.json"),
    poster_file!("skills/compose/SKILL.md"),
    poster_file!("ui/compose.json"),
];
type Files = [(&'static str, &'static str); 5];
struct Entry {
    tool: &'static str,
    files: &'static Files,
    package: String,
    card: Value,
    terms: String,
}
pub struct Catalog {
    pub package: PluginPackages,
    entries: [Entry; 2],
}

fn resource(files: &Files, index: usize) -> Result<Value> {
    serde_json::from_str(files[index].1).map_err(|_| Error::Invalid)
}

pub fn catalog() -> Result<&'static Catalog> {
    static INDEX: OnceLock<Option<Catalog>> = OnceLock::new();
    INDEX
        .get_or_init(|| Catalog::load().ok())
        .as_ref()
        .ok_or(Error::Invalid)
}

impl Entry {
    fn load(id: &'static str) -> Result<Self> {
        let (files, tool_id, local_id, handler, view_id, runtime, perms, keywords) = match id {
            INSPECTOR_ID => (
                &FILES,
                INSPECT_TOOL,
                "inspect",
                "host.asset-summary.v1",
                "selection_report",
                "declarative",
                json!(["asset.metadata.selected", "artifact.create"]),
                "重复 查重 文件",
            ),
            POSTER_ID => (
                &POSTER_FILES,
                POSTER_TOOL,
                "compose",
                "host.poster.v1",
                "poster",
                "wasm",
                json!([
                    "asset.metadata.selected",
                    "asset.raster.first_selected",
                    "artifact.create"
                ]),
                "排版 图片 封面 海报 svg",
            ),
            _ => return Err(Error::Denied),
        };
        let manifest = resource(files, 0)?;
        let view = resource(files, 4)?;
        let tool = &manifest["contributes"]["tools"][0];
        if manifest["publisher"] != "harness"
            || manifest["id"] != id
            || manifest["host_api"] != 1
            || manifest["state_schema"] != 1
            || manifest["modes"] != json!(["work"])
            || manifest["runtime"]["type"] != runtime
            || manifest["activation"]["type"] != "on_demand"
            || (id == POSTER_ID && manifest["runtime"]["module"] != "layout.wasm")
            || manifest["permissions"] != perms
            || tool["id"] != local_id
            || tool["handler"] != handler
            || tool["input"] != files[1].0
            || tool["output"] != files[2].0
            || manifest["contributes"]["skills"] != json!([files[3].0])
            || manifest["contributes"]["mini_apps"][0]["view"] != files[4].0
            || view["view"] != view_id
        {
            return Err(Error::Invalid);
        }
        let mut hashes = files
            .map(|(path, data)| (path, data.len(), sha256(data.as_bytes())))
            .to_vec();
        if id == POSTER_ID {
            hashes.push(("layout.wasm", poster::BYTES.len(), sha256(poster::BYTES)));
            hashes.sort_by_key(|entry| entry.0);
        }
        let card = json!({"id":id,"name":manifest["name"],"version":manifest["version"],
            "description":tool["description"],"modes":manifest["modes"],"view":view,"runtime":runtime});
        let terms = format!(
            "{} {} {} {}",
            tool_id, card["name"], card["description"], keywords
        )
        .to_lowercase();
        Ok(Entry {
            tool: tool_id,
            files,
            package: digest(&hashes),
            card,
            terms,
        })
    }
}
impl Catalog {
    fn load() -> Result<Self> {
        let inspect = Entry::load(INSPECTOR_ID)?;
        let poster = Entry::load(POSTER_ID)?;
        let package = PluginPackages {
            inspect: inspect.package.clone(),
            poster: poster.package.clone(),
        };
        Ok(Self {
            package,
            entries: [inspect, poster],
        })
    }
    pub fn registry(&self, db: &Studio) -> Result<Value> {
        let (inspect, poster, revision) = db.plugin_status(&self.package)?;
        let items = self
            .entries
            .iter()
            .zip([inspect, poster])
            .map(|(e, on)| json!({"card":e.card,"enabled":on}))
            .collect::<Vec<_>>();
        Ok(json!({"revision":revision,"items":items}))
    }
    pub fn search(&self, db: &Studio, board: i64, mode: TaskMode, query: &str) -> Result<Value> {
        if query.len() > 256 {
            return Err(Error::Invalid);
        }
        let mut hits = vec![];
        for e in &self.entries {
            let Some(binding) = db.resolve_tool(&self.package, e.tool, board, mode)? else {
                continue;
            };
            if query
                .to_lowercase()
                .split_whitespace()
                .all(|word| e.terms.contains(word))
            {
                hits.push(json!({"name":e.card["name"],"description":e.card["description"],"version":e.card["version"],"binding":binding}));
            }
        }
        Ok(Value::Array(hits))
    }
    /// Only opaque input IDs leave this read-only variant. The report format
    /// remains hash-ordered, while the planner keeps the first selected copy.
    pub fn inspect_groups(
        &self,
        db: &mut Studio,
        binding: &ToolBinding,
        inputs: &[i64],
    ) -> Result<Value> {
        let items = db.inspect_metadata(&self.package, binding, inputs)?;
        let (_, mut indices) = partition(&items)?;
        indices.sort_by_key(|g| g[0]);
        let groups: Vec<Vec<i64>> = indices
            .into_iter()
            .map(|g| g.into_iter().map(|i| items[i].id).collect())
            .collect();
        Ok(json!({"groups":groups}))
    }

    pub fn describe(&self, db: &Studio, binding: &ToolBinding) -> Result<Value> {
        db.validate_tool(&self.package, binding)?;
        let files = self
            .entries
            .iter()
            .find(|e| e.tool == binding.tool)
            .ok_or(Error::Denied)?
            .files;
        Ok(
            json!({"binding":binding,"input":resource(files,1)?,"output":resource(files,2)?,
            "permissions":resource(files,0)?["permissions"],"guide":files[3].1}),
        )
    }
}

/// Untrusted guest work is never run inside a write transaction. The commit path
/// checks scope again and uses the existing job fingerprint to resolve retries.
pub fn dispatch(db: &mut Studio, cmd: Command, catalog: Option<&Catalog>) -> Result<Value> {
    let packages = catalog.map(|c| &c.package);
    let size = if let Command::PosterSelection {
        key,
        binding,
        title,
        inputs,
    } = &cmd
    {
        if db.has_job(key)? {
            None
        } else {
            if binding.tool != POSTER_TOOL || !(1..=32).contains(&inputs.len()) {
                return Err(Error::Denied);
            }
            db.validate_tool(packages.ok_or(Error::Denied)?, binding)?;
            Some(poster::layout(title)?)
        }
    } else {
        None
    };
    db.apply_registered(
        cmd,
        |kind, title, materials, citations| {
            if kind == Work::Poster {
                return poster::render(title, materials, size.ok_or(Error::Stale)?);
            }
            produce(kind, title, materials, citations)
        },
        packages,
    )
}

// Both preview and report require a complete, disjoint partition of the
// selection. The plugin sees metadata only, never the material bodies.
fn partition(materials: &[Material]) -> Result<(i64, Vec<Vec<usize>>)> {
    if !(1..=32).contains(&materials.len()) {
        return Err(Error::Invalid);
    }
    let selection: Vec<_> = materials
        .iter()
        .map(|m| Metadata {
            name: &m.name,
            version: m.version,
            bytes: m.bytes,
            hash: &m.hash,
        })
        .collect();
    let mut total = 0i64;
    for m in &selection {
        if m.hash.len() != 64
            || !m
                .hash
                .bytes()
                .all(|x| x.is_ascii_digit() || (b'a'..=b'f').contains(&x))
            || m.version < 1
            || m.bytes < 0
            || m.name.is_empty()
            || m.name.chars().count() > 180
        {
            return Err(Error::Invalid);
        }
        total = total.checked_add(m.bytes).ok_or(Error::Invalid)?;
    }
    let groups = asset_inspector::group(&selection);
    let mut seen = HashSet::new();
    let mut hashes = HashSet::new();
    for group in &groups {
        let hash = group
            .first()
            .and_then(|&i| selection.get(i))
            .ok_or(Error::Invalid)?
            .hash;
        if !hashes.insert(hash) || !group.is_sorted() {
            return Err(Error::Invalid);
        }
        for &i in group {
            let m = selection.get(i).ok_or(Error::Invalid)?;
            if !seen.insert(i) || m.hash != hash {
                return Err(Error::Invalid);
            }
        }
    }
    if seen.len() != selection.len() {
        return Err(Error::Invalid);
    }
    Ok((total, groups))
}

pub(super) fn report(text: &mut String, materials: &[Material]) -> Result<()> {
    let (total, groups) = partition(materials)?;
    let _ = writeln!(
        text,
        "{} 个版本 · {} 字节 · {} 个重复副本\n",
        materials.len(),
        total,
        materials.len() - groups.len()
    );
    for group in groups {
        let hash = &materials[group[0]].hash;
        let mut names = Vec::new();
        for i in group {
            let m = &materials[i];
            names.push(format!("{} v{}", m.name, m.version));
        }
        let _ = writeln!(
            text,
            "- {}  [{}] {}",
            names.join("、"),
            &hash[..12],
            if names.len() > 1 { "内容相同" } else { "" }
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inspector(db: &Studio) -> ToolBinding {
        db.resolve_tool(&catalog().unwrap().package, INSPECT_TOOL, 1, TaskMode::Work)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn groups_keep_input_order_without_a_job_or_body() {
        let mut db = Studio::open(
            ":memory:".as_ref(),
            vec![
                (document("first", "private"), 0., 0.),
                (document("second", "other"), 1., 0.),
                (document("copy", "private"), 2., 0.),
            ],
        )
        .unwrap();
        let cat = catalog().unwrap();
        let binding = inspector(&db);
        let before = dispatch(&mut db, Command::State, Some(cat)).unwrap();
        let metadata = db
            .inspect_metadata(&cat.package, &binding, &[3, 2, 1])
            .unwrap();
        assert!(metadata
            .iter()
            .all(|m| m.text.is_none() && m.raster_base64.is_none()));
        assert_eq!(
            cat.inspect_groups(&mut db, &binding, &[3, 2, 1]).unwrap(),
            json!({"groups":[[3,1],[2]]})
        );
        assert_eq!(
            cat.inspect_groups(&mut db, &binding, &[2, 3, 1]).unwrap(),
            json!({"groups":[[2],[3,1]]})
        );
        assert_eq!(
            before,
            dispatch(&mut db, Command::State, Some(cat)).unwrap()
        );
        assert!(serde_json::from_value::<Command>(json!({
            "op":"work_inspect_groups","binding":binding,"inputs":[1],"key":"forbidden"
        }))
        .is_err());
    }

    #[test]
    fn groups_reject_disabled_or_reissued_permissions_and_wrong_tools() {
        let mut db = Studio::open(":memory:".as_ref(), samples()).unwrap();
        let cat = catalog().unwrap();
        let binding = inspector(&db);
        let poster = db
            .resolve_tool(&cat.package, POSTER_TOOL, 1, TaskMode::Work)
            .unwrap()
            .unwrap();
        assert_eq!(
            cat.inspect_groups(&mut db, &poster, &[1]),
            Err(Error::Denied)
        );
        let mut forged = binding.clone();
        forged.scope.clear();
        assert_eq!(
            cat.inspect_groups(&mut db, &forged, &[1]),
            Err(Error::Stale)
        );
        for enabled in [false, true] {
            let expected_revision = db.plugin_status(&cat.package).unwrap().2;
            dispatch(
                &mut db,
                Command::PluginConfigure {
                    id: INSPECTOR_ID.into(),
                    expected_revision,
                    enabled,
                },
                Some(cat),
            )
            .unwrap();
            assert!(cat.inspect_groups(&mut db, &binding, &[1]).is_err());
        }
        let current = inspector(&db);
        assert!(cat.inspect_groups(&mut db, &current, &[1]).is_ok());
    }

    #[test]
    fn groups_require_current_board_and_distinct_original_versions() {
        let mut db = Studio::open(":memory:".as_ref(), samples()).unwrap();
        let cat = catalog().unwrap();
        let binding = inspector(&db);
        let note = dispatch(
            &mut db,
            Command::Note {
                name: "unplaced".into(),
                text: "private".into(),
                previous: None,
            },
            Some(cat),
        )
        .unwrap();
        let absent = note["result"].as_i64().unwrap();
        for ids in [vec![], vec![1, 1], vec![1, absent], (1..=9).collect()] {
            assert_eq!(
                cat.inspect_groups(&mut db, &binding, &ids),
                Err(Error::Denied)
            );
        }
        let saved = dispatch(
            &mut db,
            Command::InspectSelection {
                binding: binding.clone(),
                key: "original-inspect".into(),
                title: "inspection".into(),
                inputs: vec![1],
            },
            Some(cat),
        )
        .unwrap();
        let output = saved["jobs"][0]["output"].as_i64().unwrap();
        assert_eq!(
            cat.inspect_groups(&mut db, &binding, &[1]),
            Err(Error::Stale)
        );
        let current = inspector(&db);
        assert_eq!(
            cat.inspect_groups(&mut db, &current, &[output]),
            Err(Error::Denied)
        );
    }
}
