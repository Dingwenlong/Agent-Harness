//! Rebuild every ordered edge from its actual receipt. Archived versions
//! verify an upstream use but never qualify as an active head.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn ordinary(db: &Connection, c: Context<'_>, slug: &str, v: i64, h: &str) -> Result<()> {
    if bots::learning::installed(db)?
        && db
            .query_row(
                "SELECT
        EXISTS(SELECT 1 FROM method_scope WHERE owner_id=?1 AND space_id=?2 AND kind='skill'
           AND object_id=?3 AND method_version=?4 AND digest=?5 AND bot_id IS NOT NULL)
        OR EXISTS(SELECT 1 FROM method_disable WHERE owner_id=?1 AND space_id=?2 AND kind='skill'
           AND object_id=?3 AND method_version=?4 AND digest=?5 AND recipient='')",
                params![c.owner, c.space, slug, v, h],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
    {
        return Err(DENIED);
    }
    Ok(())
}

pub(super) fn assigned(db: &Connection, c: Context<'_>, run: &str) -> Result<Value> {
    let mut q = db
        .prepare(
            "SELECT m.spec,u.action,a.bot_id FROM assignment a
       JOIN assignment_method m USING(owner_id,space_id,assignment_id)
       JOIN method_use u USING(owner_id,space_id,assignment_id,task_id,run_id,ordinal)
       WHERE a.owner_id=? AND a.space_id=? AND a.run_id=? ORDER BY m.ordinal",
        )
        .map_err(db_error)?;
    let mut rows = q.query([c.owner, c.space, run]).map_err(db_error)?;
    let mut pins = vec![];
    while let Some(row) = rows.next().map_err(db_error)? {
        let spec = record::parse(&row.get::<_, String>(0).map_err(db_error)?)?;
        let action: String = row.get(1).map_err(db_error)?;
        let bot: String = row.get(2).map_err(db_error)?;
        let key = bots::method_scope::Key::from_spec(&spec)?;
        key.check(db, c.owner, c.space, &bot)?;
        if action == "check" && spec["kind"] == "skill" {
            let slug = spec["id"].as_str().ok_or(DENIED)?;
            let v = spec["version"].as_i64().ok_or(DENIED)?;
            let hash = spec["digest"].as_str().ok_or(DENIED)?;
            let skill = match get(db, c, slug, v, hash, "active") {
                Err(STALE) => get(db, c, slug, v, hash, "archived")?,
                x => x?,
            };
            pins.push(skill.preview(false));
        } else if action == "adopt" && spec["kind"] == "directory" {
            // A project draft may not widen a private grant or promote an
            // instruction the user merely viewed into a taught procedure.
            if !db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM method_scope WHERE owner_id=? AND space_id=?
                    AND kind='directory' AND object_id=? AND digest=? AND bot_id IS NULL)",
                    params![
                        c.owner,
                        c.space,
                        spec["ref"]["key"].as_str(),
                        spec["digest"].as_str()
                    ],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(db_error)?
            {
                return Err(DENIED);
            }
            pins.push(spec);
        } else {
            return Err(DENIED);
        }
    }
    let count:usize=db.query_row("SELECT CASE WHEN h.method_count IS NULL THEN json_array_length(a.dependencies)
            ELSE h.method_count END FROM assignment a LEFT JOIN assignment_order h USING(owner_id,space_id,assignment_id,task_id,run_id)
            WHERE a.owner_id=? AND a.space_id=? AND a.run_id=?",[c.owner,c.space,run],|r|r.get(0)).map_err(db_error)?;
    if pins.len() != count || count > 8 {
        return Err(DENIED);
    }
    Ok(if count == 0 {
        Value::Null
    } else {
        Value::Array(pins)
    })
}

#[derive(Default)]
struct Graph {
    stack: BTreeSet<String>,
    // The separate restriction-only traversal cannot issue a capability.
    negative_decision: bool,
    // Cache the height, not just membership. A diamond's longer branch
    // must also satisfy the path bound.
    checked: BTreeMap<String, (usize, Value, bool)>,
}

impl Graph {
    fn visit(
        &mut self,
        db: &Connection,
        ctx: Context<'_>,
        key: &Value,
        depth: usize,
        member: bool,
    ) -> Result<(usize, Value, bool)> {
        // A turn pins four fields; a method preview also includes "scripts".
        // Count that diamond once, without dropping any directory grant data.
        let directory = key["kind"] == "directory";
        let id = if directory {
            digest(&("directory", key))
        } else {
            digest(&("skill", &key["slug"], &key["version"], &key["digest"]))
        };
        if depth > 16 || self.stack.contains(&id) {
            return Err(DENIED);
        }
        if let Some((height, item, active)) = self.checked.get(&id) {
            if depth + height - 1 > 16 || (!directory && key["name"] != item["name"]) {
                return Err(DENIED);
            }
            return Ok((*height, item.clone(), *active));
        }
        if self.checked.len() + self.stack.len() >= 256 {
            return Err(DENIED);
        }
        self.stack.insert(id.clone());
        let result = if directory {
            gateway::directory_method(db, ctx.owner, ctx.space, &key["ref"])?;
            (1, Value::Null, true)
        } else {
            let slug = key["slug"].as_str().ok_or(DENIED)?;
            let version = key["version"].as_i64().ok_or(DENIED)?;
            let hash = key["digest"].as_str().ok_or(DENIED)?;
            if !member {
                ordinary(db, ctx, slug, version, hash)?;
            }
            let (skill, active) = match get(db, ctx, slug, version, hash, "active") {
                Err(STALE) => (get(db, ctx, slug, version, hash, "archived")?, false),
                value => (value?, true),
            };
            if key["name"] != skill.name {
                return Err(DENIED);
            }
            let source = Context {
                sid: &skill.session,
                ..ctx
            };
            let trace = trace::one(db, source, &skill.task)?;
            let height = self.edges(db, source, &trace.pinned, depth + 1)? + 1;
            skill.verify_trace(db, source, trace)?;
            if !self.negative_decision {
                skill.package(db, true, false)?;
            }
            (height, skill.preview(false), active)
        };
        self.stack.remove(&id);
        // A member root skips ordinary(). Never let that privilege seed a
        // cache hit for an ordinary edge, even if a graph is later reused.
        if !member {
            self.checked.insert(id, result.clone());
        }
        Ok(result)
    }
    fn edges(
        &mut self,
        db: &Connection,
        ctx: Context<'_>,
        pinned: &Value,
        depth: usize,
    ) -> Result<usize> {
        if pinned.is_null() {
            return Ok(0);
        }
        let pins = pinned
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(std::slice::from_ref(pinned));
        if pins.is_empty() || pins.len() > 8 {
            return Err(DENIED);
        }
        let mut height = 0;
        for pin in pins {
            height = height.max(self.visit(db, ctx, pin, depth, false)?.0);
        }
        Ok(height)
    }
}

pub(super) fn verify(
    db: &Connection,
    ctx: Context<'_>,
    key: &Value,
    member: bool,
) -> Result<(Value, bool)> {
    let (_, item, active) = Graph::default().visit(db, ctx, key, 1, member)?;
    if item.is_null() {
        return Err(DENIED);
    }
    Ok((item, active))
}

pub(super) fn parents(db: &Connection, ctx: Context<'_>, pinned: &Value) -> Result<()> {
    Graph::default().edges(db, ctx, pinned, 2).map(|_| ())
}

pub(super) fn can_restrict(db: &Connection, ctx: Context<'_>, pin: &Value) -> Result<bool> {
    let mut graph = Graph {
        negative_decision: true,
        ..Graph::default()
    };
    let (_, item, active) = graph.visit(db, ctx, pin, 1, false)?;
    Ok(!item.is_null() && active)
}

#[cfg(test)]
pub(super) fn check_shared_node(db: &Connection, ctx: Context<'_>, turn: &Value) {
    let mut graph = Graph::default();
    graph.visit(db, ctx, turn, 1, true).unwrap();
    assert!(graph.checked.is_empty());
    let (_, mut preview, _) = graph.visit(db, ctx, turn, 2, false).unwrap();
    assert_eq!(preview["scripts"], false);
    assert!(turn.get("scripts").is_none());
    graph.visit(db, ctx, &preview, 3, false).unwrap();
    assert_eq!(graph.checked.len(), 1);
    preview["name"] = json!("冒用名称");
    assert_eq!(graph.visit(db, ctx, &preview, 3, false), Err(DENIED));
}
