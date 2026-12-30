//! Anchors never leave the owning desktop connection. They contain only the
//! authorized page's keys, group membership and consistency constraints.
use super::*;

pub struct Anchor {
    pub watch: events::Watch,
    filter: Filter,
    offset: usize,
    groups: Vec<String>,
}

impl Anchor {
    pub fn space(&self) -> &str {
        &self.watch.space
    }

    pub fn matches(&self, space: &str, filter: &Filter, cursor: &Cursor) -> bool {
        space == self.watch.space
            && self.filter == *filter
            && self.offset == cursor.offset
            && self.watch.seal(filter) == cursor.snapshot
    }
}

// The schema forbids reparenting. Walk only this root's descendants and
// probe the recovery index for each of them, including nested callbacks.
fn scoped_status() -> String {
    let (status, _) = lifecycle::status_query();
    format!("WITH RECURSIVE family(owner_id,space_id,task_id) AS (
        SELECT ?1,?2,?3 UNION
        SELECT t.owner_id,t.space_id,t.task_id FROM family f
        JOIN tasks t INDEXED BY tasks_children ON t.owner_id=f.owner_id
            AND t.parent_space_id=f.space_id AND t.parent_task_id=f.task_id
        WHERE t.root_space_id=?2 AND t.root_task_id=?3
    ), unsettled_roots(owner_id,space_id,task_id) AS (
        SELECT ?1,?2,?3 FROM family f
        CROSS JOIN tool_journal j INDEXED BY journal_recovery USING(owner_id,space_id,task_id)
        WHERE j.state IN ('dispatched','suspended','needs_review','partial','planned','pending_approval')
          AND (j.state NOT IN ('planned','pending_approval') OR j.parent_execution_id IS NOT NULL)
        LIMIT 1
    ), project_status AS ({status} AND t.owner_id=?1 AND t.space_id=?2 AND t.task_id=?3)")
}

fn detail_sql() -> &'static str {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        format!(
            "{}
        SELECT summary,session_id,json_extract(grant_json,'$.plan_ref') AS plan_ref
        FROM project_status WHERE parent_task_id IS NULL AND root_task_id=task_id",
            scoped_status()
        )
    })
}

fn keyed_sql() -> &'static str {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        let mut sql = ROOTS.replacen(
            "WITH local_progress AS",
            &format!("{}, local_progress AS", scoped_status()),
            1,
        );
        for alias in ["r", "j", "d", "p"] {
            sql = sql.replace(
                &format!("/* key:{alias} */"),
                &format!("AND {alias}.task_id=?3"),
            );
        }
        sql
    })
}

#[cfg(test)]
#[test]
fn scoped_queries_use_the_task_tree_and_journal_indexes() {
    let db = Connection::open_in_memory().unwrap();
    for ddl in [BASE, REVIEW, LOCAL, SESSIONS, LIFECYCLE, UNIFIED] {
        db.execute_batch(ddl).unwrap();
    }
    cloud::install(&db).unwrap();
    cloud::install_turns(&db).unwrap();
    events::install(&db).unwrap();
    dispatch::install(&db).unwrap();
    for query in [detail_sql(), keyed_sql()] {
        let plan = db
            .prepare(&format!("EXPLAIN QUERY PLAN {query}"))
            .unwrap()
            .query_map(["owner", "space", "task"], |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(
            plan.iter().any(|line| line.contains("tasks_children")),
            "{plan:?}"
        );
        assert!(
            plan.iter()
                .any(|line| line.contains("journal_recovery")
                    && line.contains("state=? AND task_id=?")),
            "{plan:?}"
        );
        assert!(
            !plan.iter().any(|line| line.starts_with("SCAN j")),
            "{plan:?}"
        );
    }
}

impl Store {
    pub fn console_watch(
        &self,
        space: &str,
        filter: Filter,
        cursor: Option<Cursor>,
    ) -> Result<(Value, Option<Anchor>)> {
        let mut watch = None;
        let page = self.console_read(space, filter.clone(), cursor, None, Some(&mut watch))?;
        let anchor = watch.map(|watch| Anchor {
            watch,
            filter,
            offset: page["offset"].as_u64().unwrap() as usize,
            groups: page["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["group"].as_str().unwrap().into())
                .collect(),
        });
        Ok((page, anchor))
    }

    fn keyed_root(
        &self,
        db: &Connection,
        r: &rusqlite::Row<'_>,
        watch: &events::Watch,
        id: &str,
        active: &[String],
    ) -> Result<Value> {
        let mut row = record::parse(&r.get::<_, String>(0).map_err(db_error)?)?;
        if row["id"] != id || self.owner != watch.owner || row["space"] != watch.space {
            return Err(DENIED);
        }
        self.project_root(db, &mut row, active, true)?;
        if row["planTask"] == 1
            && !plans::matches(
                db,
                &self.owner,
                &watch.space,
                &r.get::<_, String>("session_id").map_err(db_error)?,
                id,
                Some(&r.get::<_, String>("plan_ref").map_err(db_error)?),
            )?
        {
            return Err(DENIED);
        }
        Ok(row)
    }

    pub fn console_key_detail(&self, anchor: &Anchor, id: &str) -> Result<Value> {
        let w = &anchor.watch;
        if !w.ids.iter().any(|k| k == id) || self.owner != w.owner {
            return Err(DENIED);
        }
        let _resources = self
            .workers
            .directory
            .as_ref()
            .map(|_| gateway::prefetch(&self.db, &self.owner, &w.space))
            .transpose()?;
        let active = self.workers.live_keys();
        let db = self.db.unchecked_transaction().map_err(db_error)?;
        if w.check(&db)? != w.mark {
            return Err(CHANGED);
        }
        let mut stmt = db.prepare_cached(detail_sql()).map_err(db_error)?;
        let mut rows = stmt.query([&self.owner, &w.space, id]).map_err(db_error)?;
        let row = self.keyed_root(
            &db,
            rows.next().map_err(db_error)?.ok_or(DENIED)?,
            w,
            id,
            &active,
        )?;
        let result = details(self, &db, &self.owner, &w.space, id, &row)?;
        w.check(&db)?;
        Ok(result)
    }

    pub fn console_changes(&self, anchor: &mut Anchor, after: i64) -> Result<Value> {
        let w = &anchor.watch;
        if after != w.mark.head || self.owner != w.owner || !w.tracks(self) {
            return Err(CHANGED);
        }
        let _resources = self
            .workers
            .directory
            .as_ref()
            .map(|_| gateway::prefetch(&self.db, &self.owner, &w.space))
            .transpose()?;
        let active = self.workers.live_keys();
        let db = self.db.unchecked_transaction().map_err(db_error)?;
        let (next, changes) = w.changes(&db, after)?;
        let ids = changes
            .iter()
            .map(|c| &c.id)
            .collect::<std::collections::BTreeSet<_>>();
        if ids.len() > 12 {
            return Err(CHANGED);
        }
        let mut stmt = db.prepare_cached(keyed_sql()).map_err(db_error)?;
        let mut rows = vec![];
        for id in ids {
            let index = w.ids.iter().position(|k| k == id).ok_or(CHANGED)?;
            let mut cursor = stmt.query([&self.owner, &w.space, id]).map_err(db_error)?;
            let r = cursor.next().map_err(db_error)?.ok_or(CHANGED)?;
            let mut row = self.keyed_root(&db, r, w, id, &active)?;
            dispatch_phase(r, &mut row)?;
            self.annotate_recovery(&db, &mut row)?;
            if phase(&row).0 != anchor.groups[index] {
                return Err(CHANGED);
            }
            let title = label(&row, id, &self.owner, &w.space)?;
            rows.push(summary(r, &row, &title)?);
        }
        let at: i64 = db
            .query_row(
                "SELECT CAST(unixepoch('subsec')*1000 AS INTEGER)",
                [],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        w.check(&db)?;
        anchor.watch.mark = next;
        Ok(
            json!({"rows":rows,"at":at,"head":anchor.watch.mark.head.to_string(),
                  "snapshot":anchor.watch.seal(&anchor.filter)}),
        )
    }
}
