//! Access to a tool is scoped to the selected Studio board and version.
use super::produce;
use agent_local_tools::studio::plugins::{self as tools, partition, resource};
use agent_proto::{workspace::*, Error, Result};
use agent_storage::studio::Studio;
use serde_json::{json, Value};
use std::sync::OnceLock;
pub use tools::poster;

pub struct Catalog(&'static tools::Catalog);
impl std::ops::Deref for Catalog {
    type Target = tools::Catalog;
    fn deref(&self) -> &Self::Target {
        self.0
    }
}
pub fn catalog() -> Result<&'static Catalog> {
    static HOST: OnceLock<Catalog> = OnceLock::new();
    let inner = tools::catalog()?;
    Ok(HOST.get_or_init(|| Catalog(inner)))
}

impl Catalog {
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
    let layout = if let Command::PosterSelection {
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
            Some(poster::PreparedLayout::new(title)?)
        }
    } else {
        None
    };
    db.apply_registered(
        cmd,
        |kind, title, materials, citations| {
            if kind == Work::Poster {
                return layout.ok_or(Error::Stale)?.render(title, materials);
            }
            produce(kind, title, materials, citations)
        },
        packages,
    )
}

#[cfg(test)]
mod tests {
    use super::super::samples;
    use super::*;

    fn document(name: &str, text: &str) -> Product {
        Product {
            name: name.into(),
            mime: "text/markdown".into(),
            bytes: text.as_bytes().to_vec(),
        }
    }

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
                space: None,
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
