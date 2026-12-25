//! Optional canvas projections. A Studio snapshot is consulted only for opted-in
//! views and selected asset versions. The authority for tasks remains CTSK.
use super::*;
use agent_proto::workspace::Scene;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

mod cards;
mod selection;
#[cfg(test)]
mod tests;

pub(super) use cards::Reference;
pub(super) use selection::center_claim;
pub(super) use selection::{binding, consume, enqueue, prefix, readable};

#[derive(Deserialize)]
struct Request {
    space: String,
    board: i64,
    revision: i64,
    #[serde(flatten)]
    action: Action,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Sync {
        exists: bool,
        writable: bool,
    },
    Sources {
        layout: i64,
        items: Vec<i64>,
    },
    Select {
        layout: i64,
        task: String,
        session: String,
        items: Vec<selection::Item>,
        backfill: bool,
    },
    Attach {
        layout: i64,
        key: String,
        #[serde(rename = "ref")]
        reference: cards::Reference,
        x: f64,
        y: f64,
    },
    Move {
        layout: i64,
        key: String,
        node: String,
        x: f64,
        y: f64,
    },
    Remove {
        layout: i64,
        key: String,
        node: String,
    },
    Deliver {
        layout: i64,
    },
}

// Index only the already authorized task page. A task can be launched from
// one board and manually pinned to another. Session cards do not bind every
// task in that conversation. Node multiplicity never affects task counts.
pub(super) fn list_boards(db: &Connection, owner: &str, tasks: &mut [Value]) -> Result<()> {
    use std::collections::{BTreeSet, HashMap};
    if tasks.is_empty()
        || !db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM projection_views WHERE owner_id=?)",
                [owner],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
    {
        return Ok(());
    }
    let mut pins: HashMap<(String, String), BTreeSet<i64>> = HashMap::new();
    for row in tasks.iter() {
        pins.insert(
            (
                row["space"].as_str().ok_or(DENIED)?.to_owned(),
                row["id"].as_str().ok_or(DENIED)?.to_owned(),
            ),
            BTreeSet::new(),
        );
    }
    let mut open = HashSet::new();
    let mut library = String::new();
    if let Ok((studio, key)) = transition::studio(db) {
        library = key;
        let mut q=db.prepare("SELECT space_id,view_id FROM projection_views WHERE owner_id=? AND library=? AND closed=0").map_err(db_error)?;
        let mut views = q.query(params![owner, library]).map_err(db_error)?;
        let mut exists = studio
            .prepare("SELECT EXISTS(SELECT 1 FROM boards WHERE id=?)")
            .map_err(db_error)?;
        while let Some(v) = views.next().map_err(db_error)? {
            let space: String = v.get(0).map_err(db_error)?;
            let board: i64 = v.get(1).map_err(db_error)?;
            if exists
                .query_row([board], |r| r.get::<_, bool>(0))
                .unwrap_or(false)
            {
                open.insert((space, board));
            }
        }
        let mut q=db.prepare("SELECT n.space_id,n.view_id,n.reference,coalesce(d.task_id,json_extract(n.reference,'$.id'))
            FROM projection_nodes n LEFT JOIN deliverables d ON d.owner_id=n.owner_id AND d.space_id=n.space_id
            AND json_extract(n.reference,'$.kind')='artifact' AND d.deliverable_id=json_extract(n.reference,'$.id')
            AND d.version=json_extract(n.reference,'$.version')
            WHERE n.owner_id=? AND n.removed=0 AND json_extract(n.reference,'$.kind') IN ('task','artifact')").map_err(db_error)?;
        let mut nodes = q.query([owner]).map_err(db_error)?;
        while let Some(node) = nodes.next().map_err(db_error)? {
            let space: String = node.get(0).map_err(db_error)?;
            let board: i64 = node.get(1).map_err(db_error)?;
            let task: String = node.get(3).map_err(db_error)?;
            let Some(links) = pins.get_mut(&(space.clone(), task.clone())) else {
                continue;
            };
            if !open.contains(&(space.clone(), board)) {
                continue;
            }
            let raw: String = node.get(2).map_err(db_error)?;
            let valid = match serde_json::from_str::<cards::Reference>(&raw) {
                Ok(cards::Reference::Task { id }) => id == task,
                Ok(cards::Reference::Artifact { id, version }) => {
                    outcomes::read(db, owner, &space, &id, version).is_ok_and(|a| {
                        a["task"] == task && a["status"] != "withdrawn" && a["invalidated"] != true
                    })
                }
                _ => false,
            };
            if valid {
                links.insert(board);
            }
        }
    }
    for row in tasks.iter_mut() {
        let space = row["space"].as_str().ok_or(DENIED)?.to_owned();
        let task = row["id"].as_str().ok_or(DENIED)?.to_owned();
        let mut links = pins.remove(&(space.clone(), task.clone())).ok_or(DENIED)?;
        if let Some((source, board)) = selection::origin(db, owner, &space, &task)? {
            if library == source && open.contains(&(space, board)) {
                links.insert(board);
            } else {
                row["detached"] = json!(true);
            }
        }
        if !links.is_empty() {
            row["boards"] = json!(links);
        }
    }
    Ok(())
}

fn valid_hash(value: &str) -> bool {
    crate::local_tasks::hex(value, 64)
}

fn scene(studio: &Connection, board: i64, revision: i64) -> Result<Scene> {
    let body: String = studio
        .query_row(
            "SELECT scene FROM boards WHERE id=? AND revision=?",
            params![board, revision],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_error)?
        .ok_or(STALE)?;
    let value: Scene = serde_json::from_str(&body).map_err(|_| DENIED)?;
    let mut seen = HashSet::new();
    if value.nodes.len() > 250 || value.nodes.iter().any(|n| n.id <= 0 || !seen.insert(n.id)) {
        return Err(DENIED);
    }
    Ok(value)
}

// The Studio scene revision and the overlay layout are separate guards.
// Neither is allowed to revise a task, consume approvals or reset a budget.
struct View<'a> {
    db: &'a Connection,
    owner: &'a str,
    space: &'a str,
    board: i64,
    revision: i64,
    studio: &'a Connection,
    library: &'a str,
    scene: Scene,
    layout: i64,
    writable: bool,
    active: Option<&'a plans::Run>,
    workers: Option<&'a workers::Pool>,
}

impl<'a> View<'a> {
    fn open(
        db: &'a Connection,
        owner: &'a str,
        space: &'a str,
        board: i64,
        revision: i64,
        studio: &'a Connection,
        library: &'a str,
    ) -> Result<Self> {
        let (layout, writable) = db
            .query_row(
                "SELECT layout,writable FROM projection_views WHERE owner_id=? AND space_id=?
              AND view_id=? AND library=? AND revision=? AND closed=0",
                params![owner, space, board, library, revision],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_error)?
            .ok_or(STALE)?;
        Ok(Self {
            db,
            owner,
            space,
            board,
            revision,
            studio,
            library,
            scene: scene(studio, board, revision)?,
            layout,
            writable,
            active: None,
            workers: None,
        })
    }

    fn check(&self, layout: i64, write: bool) -> Result<()> {
        if write && !self.writable {
            return Err(DENIED);
        }
        if self.layout != layout {
            return Err(STALE);
        }
        Ok(())
    }

    fn run(&mut self, request: Request, fingerprint: &str) -> Result<Value> {
        use Action::*;
        match request.action {
            Sync { .. } => (),
            Sources { layout, items } => {
                self.check(layout, false)?;
                let (items, sources) = self.read_items(&items)?;
                return Ok(json!({"items":items,"sources":sources}));
            }
            Select {
                layout,
                task,
                session,
                items,
                backfill,
            } => {
                self.check(layout, backfill)?;
                return self.select(&task, &session, items, backfill);
            }
            Attach {
                layout,
                key,
                reference,
                x,
                y,
            } => {
                if !self.replayed(&key, fingerprint)? {
                    self.check(layout, true)?;
                    self.attach(&key, fingerprint, &reference, x, y)?;
                }
            }
            Move {
                layout,
                key,
                node,
                x,
                y,
            } => {
                if !self.replayed(&key, fingerprint)? {
                    self.check(layout, true)?;
                    self.edit(&key, fingerprint, &node, Some((x, y)))?;
                }
            }
            Remove { layout, key, node } => {
                if !self.replayed(&key, fingerprint)? {
                    self.check(layout, true)?;
                    self.edit(&key, fingerprint, &node, None)?;
                }
            }
            Deliver { layout } => {
                self.check(layout, true)?;
                self.deliver()?;
            }
        }
        self.snapshot()
    }
}

impl Store {
    pub fn projections(&mut self, input: Value) -> Result<Value> {
        let fingerprint = digest(&input);
        let request: Request = serde_json::from_value(input).map_err(|_| INVALID)?;
        let owner = &self.owner;
        let space = request.space.clone();
        let (board, revision) = (request.board, request.revision);
        if !valid_id(&space) || board <= 0 || revision <= 0 {
            return Err(INVALID);
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        // Authorize against the board's explicit project binding when present;
        // legacy Studio boards without a space binding belong exclusively to home.
        let exists_space: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM visible_sessions WHERE owner_id=? AND space_id=? AND first_session=1)",
                [owner, &space],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        if !exists_space {
            return Err(DENIED);
        }
        let (connection, library) = transition::studio(&tx)?;
        let studio = connection.unchecked_transaction().map_err(db_error)?;
        let board_owner: Option<String> = studio
            .query_row(
                "SELECT space_id FROM board_spaces WHERE board=?",
                [board],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None);
        let expected_space = match board_owner {
            Some(s) => s,
            None => home(&tx, owner)?,
        };
        if space != expected_space {
            return Err(DENIED);
        }
        if let Action::Sync { exists, writable } = &request.action {
            let current: Option<i64> = studio
                .query_row("SELECT revision FROM boards WHERE id=?", [board], |r| {
                    r.get(0)
                })
                .optional()
                .map_err(db_error)?;
            if current.is_none() {
                if !*exists && *writable {
                    return Err(STALE);
                }
                // Mark a missing board terminal on trusted lookup, even if
                // the UI is still displaying an earlier Studio snapshot.
                tx.execute(
                    "UPDATE projection_views SET closed=1,writable=0
                    WHERE owner_id=? AND space_id=? AND view_id=? AND library=?",
                    params![owner, space, board, library],
                )
                .map_err(db_error)?;
                tx.commit().map_err(db_error)?;
                if *exists {
                    return Err(STALE);
                }
                return Ok(json!({"space":space,"board":board,"revision":revision,
                    "layout":0,"cards":[],"pending":[]}));
            }
            if !*exists || current != Some(revision) {
                return Err(STALE);
            }
            if tx.execute(
                "INSERT INTO projection_views(owner_id,space_id,view_id,library,revision,writable)
                 VALUES(?,?,?,?,?,?)
                 ON CONFLICT(owner_id,space_id,view_id) DO UPDATE SET
                 layout=layout+(writable<>excluded.writable), revision=excluded.revision,writable=excluded.writable
                 WHERE library=excluded.library AND revision<=excluded.revision AND closed=0",
                params![owner,space,board,library,revision,writable]
            ).map_err(db_error)?!=1 {return Err(DENIED)}
        }
        let mut view = View::open(&tx, owner, &space, board, revision, &studio, &library)?;
        view.active = self.active.as_ref();
        view.workers = Some(&self.workers);
        let is_select = matches!(&request.action, Action::Select { .. });
        let result = view.run(request, &fingerprint);
        // A changed selection must invalidate the old preview even though the
        // caller receives a stale error. Roll back every other failed mutation.
        if result.is_ok() || (result == Err(STALE) && is_select) {
            tx.commit().map_err(db_error)?;
        }
        result
    }
}
