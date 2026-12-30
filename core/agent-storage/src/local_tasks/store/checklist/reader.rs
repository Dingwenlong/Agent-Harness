//! Bounded, thread-owned WAL snapshots. No writer or Tasks.inner handle is
//! retained here. Only the verified writer can mint the reader factory.
use super::*;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

#[derive(Clone)]
pub struct Readers {
    version: i64,
    path: PathBuf,
    owner: String,
    instance: String,
    workspace: String,
    executors: Executors,
    occupancy: workers::Occupancy,
    bindings: gateway::ReaderBindings,
    count: Arc<AtomicUsize>,
}

impl Store {
    pub fn checklist_readers(&self) -> Result<Readers> {
        let a = self.authority.as_ref().ok_or(DENIED)?;
        a.check()?;
        Ok(Readers {
            version: self.schema_version()?,
            path: self
                .db
                .path()
                .filter(|p| !p.is_empty())
                .ok_or(DENIED)?
                .into(),
            owner: self.owner.clone(),
            instance: a.instance_epoch().into(),
            workspace: a.workspace().into(),
            executors: self.executors,
            occupancy: self.workers.occupancy(),
            bindings: self.reader_bindings(),
            count: Arc::default(),
        })
    }
}

struct Slot(Arc<AtomicUsize>);
impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}
pub struct Reader {
    version: i64,
    store: Store,
    _slot: Slot,
}

/// The continuation never crosses the wire. Only the original live connection
/// can advance this fixed projection, even if a caller mixes reader factories.
pub struct ProjectEvents {
    binding: String,
    watch: events::Watch,
}
fn binding(a: &ExecutionAuthority, owner: &str, space: &str) -> String {
    digest(&(
        "centaurus.runtime.v1/checklist.first-eight",
        owner,
        a.workspace(),
        a.instance_epoch(),
        a.registration(),
        a.authorization_epoch(),
        a.connection_id(),
        space,
    ))
}
impl Readers {
    pub fn open(&self, a: &ExecutionAuthority) -> Result<Reader> {
        if self.instance != a.instance_epoch() || self.workspace != a.workspace() {
            return Err(DENIED);
        }
        a.check()?;
        self.count
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < 4).then_some(n + 1)
            })
            .map_err(|_| "ERR_WORKERS_BUSY")?;
        let slot = Slot(self.count.clone());
        let db = events::Reader::open(&self.path)?.into_connection();
        self.bindings.bind(&db)?;
        let store = Store {
            db,
            owner: self.owner.clone(),
            authority: Some(a.clone()),
            workers: self.occupancy.observe(),
            active: None,
            loop_ref: None,
            executors: self.executors,
        };
        a.check()?;
        Ok(Reader {
            store,
            version: self.version,
            _slot: slot,
        })
    }
}

fn page(
    db: &Connection,
    sql: &str,
    owner: &str,
    space: &str,
    after: Option<&str>,
    limit: usize,
    visible: impl Fn(&str) -> Result<()>,
) -> Result<(Vec<Value>, Option<String>)> {
    let mut q = db.prepare(sql).map_err(db_error)?;
    let mut rows = q
        .query(params![owner, space, after.unwrap_or(""), limit + 1])
        .map_err(db_error)?;
    let mut values = Vec::new();
    let mut last = None;
    for _ in 0..limit {
        let Some(row) = rows.next().map_err(db_error)? else {
            return Ok((values, None));
        };
        let id: String = row.get(0).map_err(db_error)?;
        if !valid_id(&id) {
            return Err(DENIED);
        }
        match visible(&id) {
            Ok(()) => values.push(json!({"id":id})),
            Err(DENIED | REQUIRED | STALE) => {}
            Err(e) => return Err(e),
        }
        last = Some(id);
    }
    // A skipped row cannot stall a page or force a scan to fill it. The host
    // seals this private scan position separately from the visible item refs.
    Ok((
        values,
        if rows.next().map_err(db_error)?.is_some() {
            last
        } else {
            None
        },
    ))
}

// An R1 label cannot be inferred from a title or a coincidental legacy key.
// Never expose a revised desktop task, other tool, attachment or archived turn.
pub(super) fn visible(
    db: &Connection,
    owner: &str,
    space: &str,
    id: &str,
) -> Result<(Draft, String, String)> {
    if !valid_id(id) {
        return Err(INVALID);
    }
    let valid:bool=db.query_row(
        "SELECT EXISTS(SELECT 1 FROM tasks t JOIN task_operations o USING(owner_id,space_id,task_id)
         JOIN visible_sessions s USING(owner_id,space_id,session_id)
         WHERE t.owner_id=? AND t.space_id=? AND t.task_id=? AND s.archived=0
          AND t.root_space_id=t.space_id AND t.root_task_id=t.task_id AND t.parent_task_id IS NULL
          AND t.acceptance_revision=1 AND o.operation_key=t.task_id AND o.kind='r1.submit.v1'
          AND o.revision=1 AND length(o.fingerprint)=64 AND o.fingerprint NOT GLOB '*[^0-9a-f]*')",
        [owner,space,id], |r|r.get(0)).map_err(db_error)?;
    if !valid {
        return Err(DENIED);
    }
    outcomes::readable(db, owner, space, id)?;
    let (d, run, prompt) = lifecycle::current(db, owner, space, id)?;
    if d.action != "checklist"
        || d.mode != "work"
        || d.executor.as_deref().unwrap_or("tool") != "tool"
        || !d.sources.is_empty()
        || !d.bindings.is_empty()
        || !d.knowledge.is_empty()
        || d.generation.is_none()
        || digest(&(owner, space, id, "local", 1i64)) != run
    {
        return Err(DENIED);
    }
    Ok((d, run, prompt))
}

impl Reader {
    pub fn pairing_project(&self, space: &str) -> Result<String> {
        self.read(space, |s, db, _| {
            db.query_row(
                "SELECT name FROM local_spaces JOIN visible_sessions USING(owner_id,space_id,session_id)
                 WHERE owner_id=? AND space_id=? AND first_session=1 AND archived=0",
                [&s.owner, space],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_error)?
            .ok_or(DENIED)
        })
    }

    pub fn desktop_projects(&self) -> Result<Value> {
        let home = project_id(&self.store.owner);
        self.read(&home,|s,db,_|{
            let mut q=db.prepare("SELECT space_id,name FROM local_spaces JOIN visible_sessions
                USING(owner_id,space_id,session_id) WHERE owner_id=?1 AND first_session=1 AND archived=0
                ORDER BY space_id=?2 DESC,name,space_id LIMIT 64").map_err(db_error)?;
            let list=q.query_map([&s.owner,&home],|r|Ok(json!({"space":r.get::<_,String>(0)?,
                "name":r.get::<_,String>(1)?}))).map_err(db_error)?
                .collect::<rusqlite::Result<Vec<_>>>().map_err(db_error)?;
            Ok(Value::Array(list))
        })
    }

    pub(super) fn recovery_read<T>(
        &self,
        space: &str,
        id: &str,
        query: impl FnOnce(&Store, &Connection, &ExecutionAuthority) -> Result<T>,
    ) -> Result<T> {
        let s = &self.store;
        let a = s.authority.as_ref().ok_or(DENIED)?;
        a.inspect(&a.key(&s.owner, space, "", "", ""))?;
        let _resources = if self.version == 11 && s.needs_recovery_methods(space, Some(id))? {
            Some(gateway::prefetch(&s.db, &s.owner, space)?)
        } else {
            None
        };
        self.read(space, query)
    }

    pub(super) fn read<T>(
        &self,
        space: &str,
        query: impl FnOnce(&Store, &Connection, &ExecutionAuthority) -> Result<T>,
    ) -> Result<T> {
        let s = &self.store;
        let a = s.authority.as_ref().ok_or(DENIED)?;
        a.inspect(&a.key(&s.owner, space, "", "", ""))?;
        let tx = s.db.unchecked_transaction().map_err(db_error)?;
        events::Reader::verify_snapshot(&tx, self.version)?;
        transition::authorize(&tx, &s.owner, space)?;
        let result = query(s, &tx, a)?;
        tx.rollback().map_err(db_error)?;
        a.check()?;
        Ok(result)
    }

    pub fn project_open(
        &self,
        space: &str,
        after_task: Option<&str>,
        after_session: Option<&str>,
        limit: usize,
    ) -> Result<Value> {
        self.project_page(space, after_task, after_session, limit, false)
            .map(|(page, _)| page)
    }

    pub fn project_snapshot(&self, space: &str) -> Result<(Value, Option<ProjectEvents>)> {
        self.project_page(space, None, None, 8, true)
    }

    fn project_page(
        &self,
        space: &str,
        after_task: Option<&str>,
        after_session: Option<&str>,
        limit: usize,
        subscribe: bool,
    ) -> Result<(Value, Option<ProjectEvents>)> {
        if !(1..=20).contains(&limit)
            || [after_task, after_session]
                .into_iter()
                .flatten()
                .any(|key| !valid_id(key))
        {
            return Err(INVALID);
        }
        self.read(space,|s,db,a|{
            let owner=&s.owner;
            // Bind manual recovery to this authorized project snapshot without
            // exposing the raw event counter or adding a second write ledger.
            let head: u64 = db.query_row(
                "SELECT head FROM console_heads WHERE owner_id=? AND space_id=?",
                [owner,space],|r|r.get(0)).map_err(db_error)?;
            let revision=digest(&("checklist-recovery-v1",a.workspace(),a.registration(),owner,space,head));
            let (tasks,after_task)=page(db,
                "SELECT t.task_id FROM tasks t JOIN task_operations o USING(owner_id,space_id,task_id)
                 JOIN visible_sessions s USING(owner_id,space_id,session_id)
                 WHERE t.owner_id=? AND t.space_id=? AND t.task_id>? AND s.archived=0
                   AND t.acceptance_revision=1 AND o.operation_key=t.task_id AND o.kind='r1.submit.v1' AND o.revision=1
                 ORDER BY t.task_id LIMIT ?",owner,space,after_task,limit,
                 |id|visible(db,owner,space,id).map(|_|()))?;
            let (sessions,after_session)=if transition::gate(db,owner,space)?.0 {
                page(db,"SELECT session_id FROM visible_sessions
                    WHERE owner_id=? AND space_id=? AND session_id>? AND archived=0 ORDER BY session_id LIMIT ?",
                    owner,space,after_session,limit,|id|bind_session(db,owner,space,id,false).map(|_|()))?
            }else{(Vec::new(),None)};
            // Read both the page and the authority watermark in this same WAL
            // transaction. A Studio projection can only provide a snapshot.
            let mut events = None;
            if subscribe {
                if let Some(mark) = events::Head::read(db, owner, space)? {
                    let ids = tasks.iter().map(|row| row["id"].as_str().map(str::to_owned).ok_or(DENIED))
                        .collect::<Result<Vec<_>>>()?;
                    let now = db.query_row("SELECT CAST(unixepoch('subsec')*1000 AS INTEGER)",
                        [], |r| r.get(0)).map_err(db_error)?;
                    // This projection contains identities only, no process-local
                    // worker state. It cannot claim a task is still running.
                    let watch = events::Watch::new(s, space, mark, now, ids, vec![], None)?;
                    watch.check(db)?;
                    events = Some(ProjectEvents { binding: binding(a, owner, space), watch });
                }
            }
            Ok((json!({"space":space,"tasks":tasks,"sessions":sessions,"after_task":after_task,"after_session":after_session,
                "recovery_revision":revision}), events))
        })
    }

    /// Validate continuity and visibility even when replaying the previous
    /// response. Never expose raw watermarks, classes or off-page identities.
    pub fn project_changes(
        &self,
        space: &str,
        events: &mut ProjectEvents,
        replay: bool,
    ) -> Result<bool> {
        self.read(space, |s, db, a| {
            if binding(a, &s.owner, space) != events.binding {
                return Err(DENIED);
            }
            let watch = &mut events.watch;
            let (mark, changes) = watch.changes(db, watch.mark.head)?;
            for id in &watch.ids {
                if changes.iter().any(|change| &change.id == id) {
                    visible(db, &s.owner, space, id)?;
                }
            }
            if !replay {
                watch.mark = mark;
            }
            Ok(!changes.is_empty())
        })
    }

    pub fn artifact_get(&self, space: &str, id: &str, version: i64, hash: &str) -> Result<Value> {
        if version != 1 || !hex(hash, 64) {
            return Err(INVALID);
        }
        self.read(space,|s,db,_|{
            visible(db,&s.owner,space,id)?;
            // detail re-hashes the exact message and verifies its evidence,
            // candidate digest and journal link within this same snapshot.
            let row=lifecycle::detail(db,&s.owner,space,id)?;
            if row["state"]!="completed" || row["attempt"]!=version || row["hash"]!=hash
               || row["withdrawn"]==true || row["invalidated"]==true {return Err(DENIED)}
            Ok(json!({"version":version,"hash":hash,"output":row["output"],"filename":row["filename"],
                "evidence":row["evidence"],"outcome":row["outcome"]}))
        })
    }

    pub fn operation_get(
        &self,
        space: &str,
        action: &str,
        op_key: &str,
        request_digest: &str,
    ) -> Result<Value> {
        if !valid_id(op_key) || !hex(request_digest, 64) {
            return Err(INVALID);
        }
        self.read(space, |s, db, a| match action {
            "task.submit" => submission_receipt(db, a, &s.owner, space, op_key, request_digest),
            "task.takeover" => {
                recovery::takeover_receipt(db, a, &s.owner, space, op_key, request_digest)
            }
            _ => Err(INVALID),
        })
    }
}
