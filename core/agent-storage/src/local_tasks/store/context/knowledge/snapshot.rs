//! Authorize completed knowledge runs once for a whole cockpit page.
//! The same verdict covers roots, pinned artifacts and inherited inputs.
use super::*;
use crate::studio::library::Versions;
use std::collections::{BTreeSet, HashMap};

type Key = (String, String);

#[derive(Default)]
pub(in crate::local_tasks::store) struct Visibility {
    allowed: HashMap<Key, bool>,
    missing_studio: bool,
}

impl Visibility {
    pub(in crate::local_tasks::store) fn check(&self, space: &str, task: &str) -> Result<()> {
        match self.allowed.get(&(space.to_owned(), task.to_owned())) {
            Some(true) => Ok(()),
            _ => Err(DENIED),
        }
    }

    pub(in crate::local_tasks::store) fn hidden(&self) -> impl Iterator<Item = &Key> {
        self.allowed
            .iter()
            .filter_map(|(key, ok)| (!ok).then_some(key))
    }

    pub(in crate::local_tasks::store) fn missing_studio(&self) -> bool {
        self.missing_studio
    }

    pub(in crate::local_tasks::store) fn load(
        db: &Connection,
        owner: &str,
        studio: Option<(&Connection, &str)>,
        in_scope: impl Fn(&str) -> bool,
    ) -> Result<Self> {
        let mut result = Self::default();
        if !bots::learning::installed(db)? {
            return Ok(result);
        }
        let mut q = db.prepare(COMPLETED).map_err(db_error)?;
        let mut rows = q.query([owner]).map_err(db_error)?;
        let mut runs = Vec::new();
        let mut keys = Vec::new();
        while let Some(row) = rows.next().map_err(db_error)? {
            let space: String = row.get(2).map_err(db_error)?;
            if !in_scope(&space) {
                continue;
            }
            let task: String = row.get(3).map_err(db_error)?;
            let execution: String = row.get(0).map_err(db_error)?;
            let id = digest(&("knowledge.used", &execution));
            keys.push(id.clone());
            let route = record::parse(&row.get::<_, String>(1).map_err(db_error)?)?;
            runs.push(((space, task), id, route));
        }
        if runs.is_empty() {
            return Ok(result);
        }

        let mut q = db
            .prepare(
                "SELECT space_id,task_id,event_id,payload_json FROM feedback_events
             WHERE owner_id=?1 AND event_type='knowledge.used' AND privacy_mode='local_only'
             AND event_id IN (SELECT value FROM json_each(?2))",
            )
            .map_err(db_error)?;
        let mut rows = q
            .query(params![owner, json!(keys).to_string()])
            .map_err(db_error)?;
        let mut receipts: HashMap<(Key, String), Value> = HashMap::new();
        while let Some(r) = rows.next().map_err(db_error)? {
            let text = |i| r.get::<_, String>(i).map_err(db_error);
            receipts.insert(((text(0)?, text(1)?), text(2)?), record::parse(&text(3)?)?);
        }
        let mut ids = BTreeSet::new();
        for ((space, _), _, route) in &runs {
            if !studio.is_some_and(|(_, library)| route["knowledgeLibrary"] == library) {
                continue;
            }
            for item in route["knowledge"].as_array().into_iter().flatten() {
                if let Some(id) = item["id"].as_i64() {
                    let scope = if item["scope"] == "personal" {
                        "personal"
                    } else {
                        space
                    };
                    ids.insert((scope.to_owned(), id));
                }
            }
        }
        let versions = studio
            .map(|(c, library)| {
                Versions::pinned(c, &ids)
                    .map(|v| (v, library))
                    .map_err(|_| DENIED)
            })
            .transpose()?;
        for (key, id, mut route) in runs {
            let receipt = receipts.remove(&(key.clone(), id));
            let source = Source::Snapshot(versions.as_ref().map(|(v, l)| (v, *l)));
            let valid =
                receipt.is_some_and(|used| historical(source, &key.0, &mut route, &used).is_ok());
            if !valid && studio.is_none() {
                result.missing_studio = true;
            }
            // An amendment cannot restore a root if any old attempt lost access.
            *result.allowed.entry(key).or_insert(true) &= valid;
        }
        Ok(result)
    }
}
