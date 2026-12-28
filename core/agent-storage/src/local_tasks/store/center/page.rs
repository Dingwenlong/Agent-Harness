use super::*;
use std::cmp::Ordering as Cmp;

impl Request {
    pub(super) fn validate(&self) -> Result<()> {
        if self.rail
            && (!self.bots
                || self.space.is_none()
                || self.source != "all"
                || self.mode != "all"
                || self.group != "all"
                || !self.query.is_empty()
                || self.legacy_status.is_some()
                || self.cursor.is_some()
                || self.resolve.is_some())
        {
            return Err(INVALID);
        }
        if self.space.as_deref().is_some_and(|s| !valid_id(s))
            || !matches!(self.mode.as_str(), "all" | "work" | "coding")
            || !matches!(
                self.group.as_str(),
                "all" | "attention" | "acceptance" | "active" | "ended"
            )
            || !matches!(
                self.source.as_str(),
                "all" | "board" | "conversation" | "removed"
            )
            || (self.source == "board") != self.board.is_some()
            || self
                .board
                .is_some_and(|id| id < 1 || id > 9_007_199_254_740_991)
            || self.query.chars().count() > 48
            || self.query.chars().any(char::is_control)
            || self
                .cursor
                .as_ref()
                .is_some_and(|c| c.offset % PAGE != 0 || !crate::local_tasks::hex(&c.snapshot, 64))
            || self.resolve.as_ref().is_some_and(|l| {
                !valid_id(&l.space)
                    || !crate::local_tasks::hex(&l.snapshot, 64)
                    || !(matches!(l.kind.as_str(), "task" | "plan" | "job" | "mode" | "run")
                        || self.bots && l.kind == "bot_model")
                    || l.id.is_empty()
                    || l.id.len() > 256
            })
            || self.legacy_status.as_deref().is_some_and(|s| {
                !matches!(
                    s,
                    "pending"
                        | "accepted"
                        | "rejected"
                        | "revoked"
                        | "partial"
                        | "blocked"
                        | "stale"
                        | "invalidated"
                        | "processing"
                        | "closed"
                        | "run_running"
                        | "run_stopping"
                        | "run_delivered"
                        | "run_failed"
                        | "run_interrupted"
                        | "run_cancelled"
                        | "run_rejected"
                        | "withdrawn"
                        | "needs_review"
                        | "paused"
                        | "receipt"
                        | "cancelled"
                        | "queued"
                        | "running"
                        | "waiting_approval"
                        | "failed"
                        | "plan"
                )
            })
        {
            return Err(INVALID);
        }
        Ok(())
    }
    fn matches(&self, r: &Value, query: &str) -> bool {
        if self.space.as_ref().is_some_and(|s| r["space"] != *s)
            || self.mode != "all" && r["mode"] != self.mode
            || self
                .legacy_status
                .as_ref()
                .is_some_and(|s| r["legacyStatus"] != *s)
            || !query.is_empty()
                && !r["title"]
                    .as_str()
                    .is_some_and(|s| s.to_lowercase().contains(query))
        {
            return false;
        }
        let boards = r["boards"].as_array();
        match self.source.as_str() {
            "all" => true,
            "board" => boards.is_some_and(|bs| bs.iter().any(|b| b.as_i64() == self.board)),
            "conversation" => boards.is_some_and(Vec::is_empty) && r["detached"] == false,
            "removed" => r["detached"] == true,
            _ => false,
        }
    }
}

fn segment(r: &Value) -> u8 {
    match r["group"].as_str() {
        Some("active") => 1,
        Some("ended") => 2,
        _ => 0,
    }
}

fn order(a: &Value, b: &Value) -> Cmp {
    let moment = |r: &Value| r["created"].as_i64();
    segment(a)
        .cmp(&segment(b))
        .then_with(|| moment(b).cmp(&moment(a)))
        .then_with(|| {
            if moment(a).is_none() {
                return Cmp::Equal;
            }
            for k in ["space", "kind", "id"] {
                let cmp = a[k].as_str().cmp(&b[k].as_str());
                if cmp != Cmp::Equal {
                    return cmp;
                }
            }
            Cmp::Equal
        })
}

pub(super) struct Page {
    selected: Option<String>,
    pub partial: bool,
    pub needs_lease_check: bool,
    pub boundary: i64,
    pub at: i64,
    pub projects: BTreeMap<String, String>,
    pub boards: BTreeMap<i64, (String, String)>,
    pub rows: Vec<Value>,
    pub stamps: Vec<Value>,
}
impl Page {
    pub fn in_scope(&self, space: &str) -> bool {
        self.projects.contains_key(space) && self.selected.as_deref().is_none_or(|s| s == space)
    }
    pub(super) fn start(db: &Connection, owner: &str, input: &Request, at: i64) -> Result<Self> {
        let mut stmt = db
            .prepare(
                "SELECT l.space_id,l.name,g.generation,h.stream,h.auth_epoch,h.head
            FROM local_spaces l JOIN visible_sessions s USING(owner_id,space_id,session_id)
            JOIN submission_gates g USING(owner_id,space_id)
            JOIN console_heads h USING(owner_id,space_id)
            WHERE l.owner_id=? AND s.first_session=1 ORDER BY l.space_id",
            )
            .map_err(db_error)?;
        let mut projects = BTreeMap::new();
        let mut stamps = Vec::new();
        let mut q = stmt.query([owner]).map_err(db_error)?;
        while let Some(r) = q.next().map_err(db_error)? {
            let id: String = r.get(0).map_err(db_error)?;
            if !valid_id(&id) {
                return Err(DENIED);
            }
            if input.space.as_ref().is_none_or(|s| s == &id) {
                stamps.push(json!([
                    id,
                    r.get::<_, i64>(2).map_err(db_error)?,
                    r.get::<_, String>(3).map_err(db_error)?,
                    r.get::<_, i64>(4).map_err(db_error)?,
                    r.get::<_, i64>(5).map_err(db_error)?
                ]));
            }
            projects.insert(id, r.get(1).map_err(db_error)?);
        }
        if stamps.is_empty() {
            return Err(DENIED);
        }
        Ok(Self {
            selected: input.space.clone(),
            projects,
            rows: Vec::new(),
            boards: BTreeMap::new(),
            stamps,
            at,
            partial: false,
            needs_lease_check: false,
            boundary: i64::MAX,
        })
    }

    pub(super) fn collect(
        &mut self,
        reader: &Reader,
        db: &Connection,
        input: &Request,
        legacy: Option<(&Connection, &str, studio::Snapshot)>,
    ) -> Result<()> {
        let old = if let Some((conn, library, mut snap)) = legacy {
            self.partial |= snap.partial;
            self.stamps.push(json!(library));
            snap.boards
                .retain(|_, (s, _)| self.projects.contains_key(s));
            self.boards = snap.boards;
            for mut r in snap.rows {
                let Some(space) = r["space"].as_str().filter(|s| self.in_scope(s)) else {
                    continue;
                };
                let board = r["board"].as_i64();
                let visible =
                    board.filter(|id| self.boards.get(id).is_some_and(|(s, _)| s == space));
                if board.is_some_and(|id| self.boards.contains_key(&id)) && visible.is_none() {
                    self.partial = true;
                    continue;
                }
                let title = console::short_title(r["title"].as_str().unwrap_or_default());
                r["title"] = json!(if title.is_empty() {
                    format!("Studio · {}", &digest(&(&r["kind"], &r["id"]))[..8])
                } else {
                    title
                });
                r["boards"] = json!(visible.into_iter().collect::<Vec<_>>());
                r["detached"] = json!(visible.is_none());
                self.rows.push(r);
            }
            Some((conn, library))
        } else {
            None
        };
        #[cfg(test)]
        meter::mark("studio");
        roots::collect(self, reader, db, input, old)?;
        if input.bots() {
            model::collect(self, reader, db, input.space.as_deref())?;
            members::attach(self, &reader.owner, db, input.space.as_deref())?;
        }
        #[cfg(test)]
        meter::mark("roots");
        if let Some(id) = input.board {
            if !self
                .boards
                .get(&id)
                .is_some_and(|(s, _)| input.space.as_ref().is_none_or(|p| p == s))
            {
                return Err(DENIED);
            }
        }
        Ok(())
    }

    pub(super) fn finish(
        &mut self,
        reader: &Reader,
        db: &Connection,
        input: &Request,
        can_watch: bool,
    ) -> Result<(Value, Option<events::Watch>)> {
        let mut scopes = Vec::new();
        let mut by_space: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
        for (id, (space, name)) in &self.boards {
            by_space
                .entry(space)
                .or_default()
                .push(json!({"id":id,"name":name}));
        }
        for (space, name) in &self.projects {
            if input.rail && !self.in_scope(space) {
                continue;
            }
            scopes.push(json!({"space":space,"name":name,"boards":by_space.remove(space.as_str()).unwrap_or_default()}));
        }
        let query = input.query.trim().to_lowercase();
        self.rows.retain(|r| input.matches(r, &query));
        self.rows.sort_by(order);
        if input.rail {
            members::summarize(self)?;
        }
        let mut counts =
            json!({"all":self.rows.len(),"attention":0,"acceptance":0,"active":0,"ended":0});
        let mut keys = HashSet::new();
        for row in &self.rows {
            let g = row["group"].as_str().ok_or(DENIED)?;
            counts[g] = json!(counts[g].as_u64().ok_or(DENIED)? + 1);
            if !keys.insert((
                row["space"].as_str(),
                row["kind"].as_str(),
                row["id"].as_str(),
            )) {
                return Err(DENIED);
            }
        }
        let visible: Vec<_> = scopes
            .iter()
            .filter(|s| self.selected.as_ref().is_none_or(|id| s["space"] == *id))
            .collect();
        let snapshot = digest(&(
            "center-v1",
            &reader.owner,
            &reader.physical,
            input,
            self.partial,
            visible,
            &self.stamps,
            &self.rows,
        ));
        if input
            .cursor
            .as_ref()
            .is_some_and(|c| c.snapshot != snapshot)
        {
            return Err(CHANGED);
        }
        self.rows
            .retain(|r| input.group == "all" || r["group"] == input.group);
        let offset = input.cursor.as_ref().map_or(0, |c| c.offset);
        if offset > 0 && offset >= self.rows.len() {
            return Err(CHANGED);
        }
        let mut rows: Vec<_> = self.rows.iter().skip(offset).take(PAGE).cloned().collect();
        if let Some(key) = input.resolve.as_ref() {
            if key.snapshot != snapshot {
                return Err(CHANGED);
            }
            let r = rows
                .iter()
                .find(|r| r["space"] == key.space && r["id"] == key.id && r["kind"] == key.kind)
                .ok_or(DENIED)?;
            let mut target = json!({"space":key.space,"kind":key.kind,"id":key.id,
                "board":r["board"],"session":r["session"]});
            if key.kind == "bot_model" {
                target["receipt"] = model::receipt(db, &reader.owner, &key.space, &key.id)?;
            }
            return Ok((target, None));
        }
        for row in &mut rows {
            let obj = row.as_object_mut().ok_or(DENIED)?;
            for field in ["version", "session", "board"] {
                obj.remove(field);
            }
        }
        let mut watch = None;
        if let Some(space) = input.space.as_deref().filter(|_| {
            can_watch && !self.partial && !self.needs_lease_check && input.source != "board"
        }) {
            if let Some(mark) = events::Head::read(db, &reader.owner, space)? {
                if observable(db, &reader.owner, space)? {
                    let mut live: Vec<_> = reader
                        .workers
                        .iter()
                        .filter(|(s, _, _)| s == space)
                        .map(|(_, _, f)| f.clone())
                        .collect();
                    live.extend(
                        reader
                            .run
                            .as_ref()
                            .filter(|r| r.space == space)
                            .map(|r| r.flag.clone()),
                    );
                    let ids = rows
                        .iter()
                        .filter(|r| r["kind"] == "task" || r["kind"] == "bot_model")
                        .filter_map(|r| r["id"].as_str().map(str::to_owned))
                        .collect();
                    let mut w = events::Watch::from_snapshot(
                        db,
                        &reader.owner,
                        space,
                        mark,
                        self.at,
                        ids,
                        live,
                        None,
                    )?;
                    w.guard_center(Arc::new(AtomicBool::new(true)));
                    w.check(db)?;
                    watch = Some(w);
                }
            }
        }
        let cursor = |index: usize| json!({"snapshot":snapshot,"offset":index});
        Ok((
            json!({
                "snapshot":snapshot,"at":self.at,"offset":offset,"coverage":if self.partial{"partial"}else{"full"},
                "counts":if self.partial{Value::Null}else{counts},"scopes":scopes,"rows":rows,
                "previous":offset.checked_sub(PAGE).map(cursor),
                "next":(offset+PAGE<self.rows.len()).then(||cursor(offset+PAGE)),
            }),
            watch,
        ))
    }
}

// CTSK forbids duplicate per-owner task IDs. Exercise the full aggregation
// key in memory without editing a schema or weakening the real constraint.
#[test]
fn task_center_tests_same_local_id_is_not_a_cross_project_identity() {
    let root = checklist::tests::Managed::new();
    let owner = "a".repeat(32);
    let other = "b".repeat(32);
    let task = "c".repeat(32);
    let mut store = Store::open(&root.0, &owner, true).unwrap();
    store.create_space(&other, "Second").unwrap();
    let reader = store.center_reader().unwrap();
    let request =
        serde_json::from_value(json!({"source":"all","mode":"all","group":"all","query":""}))
            .unwrap();
    let tx = store.db.unchecked_transaction().unwrap();
    let mut p = Page::start(&tx, &owner, &request, now(&tx).unwrap()).unwrap();
    for (space, group) in [(project_id(&owner), "attention"), (other, "ended")] {
        p.rows
            .push(json!({"kind":"task","id":task,"space":space,"group":group,"created":10}));
    }
    let (both, _) = p.finish(&reader, &tx, &request, false).unwrap();
    assert_eq!(both["counts"]["all"], 2);
    assert_eq!(both["counts"]["attention"], 1);
    assert_eq!(both["counts"]["ended"], 1);
    p.rows.push(p.rows[0].clone());
    assert_eq!(p.finish(&reader, &tx, &request, false).err(), Some(DENIED));
}

#[test]
fn task_center_tests_rail_selects_one_priority_root_per_member_before_paging() {
    let root = checklist::tests::Managed::new();
    let owner = "a".repeat(32);
    let space = project_id(&owner);
    let store = Store::open(&root.0, &owner, true).unwrap();
    let reader = store.center_reader().unwrap();
    let req: Request = serde_json::from_value(json!({
        "space":space,"source":"all","mode":"all","group":"all","query":"","rail":true,"bots":true
    }))
    .unwrap();
    let tx = store.db.unchecked_transaction().unwrap();
    let sample = |bot: usize, id: usize, group: &str| {
        json!({
            "space":space,"kind":"task","id":format!("{id:032x}"),"created":id,"group":group,
            "bot":{"space":space,"id":format!("{bot:032x}"),"label":"Assistant"}
        })
    };
    let create = || Page::start(&tx, &owner, &req, now(&tx).unwrap()).unwrap();
    let mut page = create();
    let stamps = page.stamps.clone();
    for id in 3..=PAGE + 10 {
        page.rows.push(sample(0, id, "active"));
    }
    page.rows.push(sample(0, 1, "acceptance"));
    page.rows.push(sample(1, 2, "ended"));
    let (first, _) = page.finish(&reader, &tx, &req, false).unwrap();
    assert_eq!(page.stamps, stamps);
    assert_eq!(first["coverage"], "full");
    assert_eq!(
        first["rows"],
        json!([sample(0, 1, "acceptance"), sample(1, 2, "ended")])
    );
    assert!(first["next"].is_null());
    let mut overflow = create();
    overflow.rows = (0..=PAGE).map(|id| sample(id, id, "active")).collect();
    let (partial, _) = overflow.finish(&reader, &tx, &req, false).unwrap();
    assert_eq!(partial["coverage"], "partial");
    assert!(partial["counts"].is_null());
    assert_eq!(partial["rows"], json!([]));
}
