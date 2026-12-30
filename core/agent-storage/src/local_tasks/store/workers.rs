//! Only the owning daemon may recognize a live local dispatch. Reopening a
//! store without its worker never creates a lease or replays a debit.
use super::*;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Weak,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[derive(Default)]
pub(super) struct Pool {
    jobs: Vec<Job>,
    occupancy: Occupancy,
    pub(super) reader_state: Arc<Mutex<gateway::ReaderState>>,
    pub(super) recall: Option<Arc<AtomicBool>>,
    pub(super) directory: Option<gateway::Hooks>,
    #[cfg(test)]
    pub(super) ready: Option<std::sync::mpsc::Receiver<()>>,
    #[cfg(test)]
    pub(super) setup: Option<fn(&Connection)>,
}

// Independent WAL readers must also see the interval between reserving a
// dispatch and starting its thread. Readers never own worker join handles.
#[derive(Clone, Default)]
pub(super) struct Occupancy(Arc<Mutex<Vec<(String, Weak<AtomicBool>)>>>);
impl Occupancy {
    fn track(&self, execution: &str, flag: &Arc<AtomicBool>) -> Result<()> {
        let mut entries = self.0.lock().map_err(|_| UNAVAILABLE)?;
        entries.retain(|(_, v)| v.upgrade().is_some_and(|b| b.load(Ordering::Acquire)));
        entries.push((execution.to_owned(), Arc::downgrade(flag)));
        Ok(())
    }

    pub(super) fn observe(&self) -> Pool {
        let mut pool = Pool::default();
        pool.occupancy = self.clone();
        pool
    }
}

struct Job {
    execution: String,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Result<()>>,
    space: String,
    live: Arc<AtomicBool>,
}

impl Drop for Pool {
    fn drop(&mut self) {
        for job in &self.jobs {
            job.stop.store(true, Ordering::Release);
        }
        // The surrounding host still owns centaurus.lock. A cancelled worker
        // may have an open write transaction, so do not detach its handle.
        let _ = self.join();
    }
}

use crate::local_tasks::authority::{ExecutionAuthority, RunKey, RELEASED};
pub(super) struct Permit {
    caller: ExecutionAuthority,
    key: RunKey,
    epoch: u64,
}
impl Permit {
    pub(super) fn authority(&self) -> &ExecutionAuthority {
        &self.caller
    }
    pub(super) fn new(caller: ExecutionAuthority, key: RunKey) -> Result<Self> {
        let epoch = caller.lease(&key).ok_or(RELEASED)?.control_epoch;
        Ok(Self { caller, key, epoch })
    }
    pub(super) fn commit(&self, execution: &str, tx: rusqlite::Transaction<'_>) -> Result<()> {
        let gate: u64 = tx
            .query_row(
                "SELECT gate_revision FROM dispatch_gates WHERE run_id=? AND held=0",
                [execution],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        self.caller.claim_local(&self.key, self.epoch, gate, || {
            tx.commit().map_err(db_error)
        })
    }
    fn check(&self) -> Result<()> {
        if self
            .caller
            .lease(&self.key)
            .is_some_and(|l| l.control_epoch == self.epoch)
        {
            Ok(())
        } else {
            Err(RELEASED)
        }
    }
}

impl Pool {
    pub(super) fn occupancy(&self) -> Occupancy {
        self.occupancy.clone()
    }
    pub(super) fn reserve_run(&self, execution: &str) -> Result<Arc<AtomicBool>> {
        let reservation = Arc::new(AtomicBool::new(true));
        self.occupancy.track(execution, &reservation)?;
        Ok(reservation)
    }
    pub(super) fn occupied(&self, execution: &str) -> bool {
        self.jobs
            .iter()
            .any(|j| j.execution == execution && !j.thread.is_finished())
            || self.occupancy.0.lock().map_or(true, |entries| {
                entries.iter().any(|(key, flag)| {
                    key == execution && flag.upgrade().is_some_and(|v| v.load(Ordering::Acquire))
                })
            })
    }
    pub(super) fn reserve(&mut self, db: &Connection) -> Result<Connection> {
        self.jobs.retain(|job| !job.thread.is_finished());
        if self.jobs.len() >= 4 {
            return Err("ERR_WORKERS_BUSY");
        }
        let path = db.path().filter(|p| !p.is_empty()).ok_or(DENIED)?;
        // A stale worker cannot inherit an upgrade by reopening its filename.
        // All writer generations on the parent must agree with the new file.
        let (parent, writers):(i64,i64)=db.query_row("SELECT user_version,
            (SELECT coalesce(sum(CASE name WHEN 'ctsk8_writer' THEN 1 WHEN 'ctsk9_writer' THEN 2
                        WHEN 'ctsk10_writer' THEN 4 WHEN 'ctsk11_writer' THEN 8 ELSE 0 END),0)
             FROM pragma_function_list WHERE narg=0)
            FROM pragma_user_version WHERE (SELECT application_id FROM pragma_application_id)=0x4354534b",
            [],|r|Ok((r.get(0)?,r.get(1)?))).map_err(db_error)?;
        let source = match (parent, writers) {
            (8, 1) | (9, 3) => None,
            (10, 7) => Some(ctsk10::writer(db)?),
            (11, 15) => Some(ctsk11::writer(db)?),
            _ => return Err(DENIED),
        };
        let worker = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(db_error)?;
        worker
            .execute_batch(
                "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;
            PRAGMA synchronous=FULL; PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;",
            )
            .map_err(db_error)?;
        let read = worker.unchecked_transaction().map_err(db_error)?;
        let version: i64 = read
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(db_error)?;
        match (parent, version, writers) {
            (8, 8, 1) => dispatch::writer(&read)?,
            (9, 9, 3) => {
                ctsk9::schema::verify_schema9(&read)?;
                ctsk9::schema::register(&read)?;
            }
            (10, 10, 7) => {
                let file = source.ok_or(DENIED)?;
                if file != ctsk10::physical(&read)? {
                    return Err(DENIED);
                }
                ctsk10::verify_schema10(&read)?;
                ctsk10::register(&read)?;
                if ctsk10::writer(&read)? != file {
                    return Err(DENIED);
                }
            }
            (11, 11, 15) => {
                let file = source.ok_or(DENIED)?;
                if file != ctsk10::physical(&read)? {
                    return Err(DENIED);
                }
                ctsk11::verify_schema11(&read)?;
                ctsk11::register(&read)?;
                if ctsk11::writer(&read)? != file {
                    return Err(DENIED);
                }
                if let Some(live) = &self.recall {
                    Store::bind_recall(&read, live.clone())?;
                }
                gateway::bind(&read, self.directory.as_ref())?;
            }
            _ => return Err(DENIED),
        }
        read.commit().map_err(db_error)?;
        #[cfg(test)]
        if let Some(setup) = self.setup.take() {
            setup(&worker)
        }
        Ok(worker)
    }

    pub(super) fn launch(
        &mut self,
        executors: Executors,
        db: Connection,
        owner: String,
        d: Draft,
        execution: String,
        attempt: i64,
        permit: Option<Permit>,
    ) -> Result<()> {
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let key = execution.clone();
        #[cfg(test)]
        let ready = self.ready.take();
        let space = d.space.clone();
        let lifetime = events::Lifetime::default();
        let live = lifetime.flag();
        self.occupancy.track(&execution, &live)?;
        let thread = thread::Builder::new()
            .name("project-task".into())
            .spawn(move || {
                let _live = lifetime;
                #[cfg(test)]
                if let Some(start) = ready {
                    start
                        .recv_timeout(Duration::from_secs(8))
                        .map_err(|_| STALE)?;
                }
                let result =
                    context::execute(executors, &db, &owner, &d, &key, &cancel, permit.as_ref());
                if matches!(result, Err(RELEASED)) {
                    return Ok(());
                }
                let (tx, _resources) = wait_gate(&db, &key, &cancel, None, Some((&owner, &d)))?;
                let revision: i64 = tx
                    .query_row(
                        "SELECT revision FROM tasks WHERE owner_id=? AND space_id=? AND task_id=?",
                        [&owner, &d.space, &d.id],
                        |r| r.get(0),
                    )
                    .map_err(db_error)?;
                lifecycle::finish(executors, &tx, &owner, &d, &key, attempt, revision, result)?;
                tx.commit().map_err(db_error)?;
                if let Some(p) = permit {
                    p.caller.release(&p.key.run_ref, p.epoch)?;
                }
                Ok(())
            })
            .map_err(|_| UNAVAILABLE)?;
        self.jobs.push(Job {
            execution,
            stop,
            thread,
            space,
            live,
        });
        Ok(())
    }

    pub(super) fn cancel(&self, key: &str) {
        if let Some(job) = self.jobs.iter().find(|j| j.execution == key) {
            job.stop.store(true, Ordering::Release);
        }
    }

    // Never mask an unresolved child, a nested callback or an older attempt.
    pub(super) fn project(&self, db: &Connection, owner: &str, row: &mut Value) {
        Self::project_at(db, owner, row, &self.live_keys())
    }

    // Capture worker ownership before a read snapshot. A worker can commit
    // after SQLite pins the snapshot but before the row is decoded. In that
    // interval a fresh is_finished() would mislabel a live dispatch as unknown.
    pub(super) fn lifetimes(&self, space: &str) -> Vec<Arc<AtomicBool>> {
        self.jobs
            .iter()
            .filter(|j| j.space == space && j.live.load(Ordering::Acquire))
            .map(|j| j.live.clone())
            .collect()
    }
    pub(super) fn observations(&self) -> Vec<(String, String, Arc<AtomicBool>)> {
        self.jobs
            .iter()
            .filter(|job| job.live.load(Ordering::Acquire))
            .map(|job| (job.space.clone(), job.execution.clone(), job.live.clone()))
            .collect()
    }

    pub(super) fn live_keys(&self) -> Vec<String> {
        self.jobs
            .iter()
            .filter(|job| job.live.load(Ordering::Acquire))
            .map(|job| job.execution.clone())
            .collect()
    }
    pub(super) fn project_at(db: &Connection, owner: &str, row: &mut Value, active: &[String]) {
        if row["state"] != "needs_review" || row["managed"] != 1 || active.is_empty() {
            return;
        }
        let (Some(space), Some(id)) = (row["space"].as_str(), row["id"].as_str()) else {
            return;
        };
        let key: rusqlite::Result<String> = db.query_row(
            "SELECT r.execution_id FROM tasks t JOIN task_runs r USING(owner_id,space_id,task_id)
             JOIN tool_journal j ON j.execution_id=r.execution_id
             WHERE t.owner_id=?1 AND t.space_id=?2 AND t.task_id=?3 AND t.root_task_id=t.task_id
             AND t.state='running' AND t.acceptance_revision=r.attempt AND j.state='dispatched'
             AND NOT EXISTS (SELECT 1 FROM tasks c JOIN tool_journal x USING(owner_id,space_id,task_id)
                WHERE c.owner_id=?1 AND c.root_space_id=?2 AND c.root_task_id=?3 AND x.execution_id<>r.execution_id
                AND (x.state IN ('dispatched','suspended','needs_review','partial') OR
                    (x.parent_execution_id IS NOT NULL AND x.state IN ('planned','pending_approval'))))",
            [owner,space,id], |r| r.get(0));
        if key.is_ok_and(|key| active.contains(&key)) {
            row["state"] = json!("running");
        }
    }

    pub(super) fn join(&mut self) -> Result<()> {
        let mut result = Ok(());
        for job in self.jobs.drain(..) {
            // A stale result or panic must not leave later workers detached.
            result = result.and(job.thread.join().unwrap_or(Err(UNAVAILABLE)));
        }
        result
    }
}

#[test]
fn shutdown_drains_all_workers_even_after_a_stale_dispatch() {
    let mut pool = Pool::default();
    let stops = [
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    ];
    let (done, replies) = std::sync::mpsc::channel();
    for (index, stop) in stops.iter().enumerate() {
        let all = stops.clone();
        let done = done.clone();
        let thread = thread::spawn(move || {
            let until = std::time::Instant::now() + Duration::from_secs(5);
            while !all.iter().all(|x| x.load(Ordering::Acquire)) {
                if std::time::Instant::now() >= until {
                    return Err(UNAVAILABLE);
                }
                thread::sleep(Duration::from_millis(1));
            }
            done.send(index).unwrap();
            Err(STALE)
        });
        pool.jobs.push(Job {
            execution: index.to_string(),
            stop: stop.clone(),
            thread,
            space: String::new(),
            live: Arc::new(AtomicBool::new(true)),
        });
    }
    drop(done);
    drop(pool);
    assert_eq!(replies.try_iter().count(), 2);
    assert!(stops.iter().all(|s| Arc::strong_count(s) == 1));
}

// Only *new* units wait on a dispatch hold. Keep the original edit/cancel
// boundary for both claims and settlement. Drop the transaction before waiting.
pub(super) fn claim<'a>(
    db: &'a Connection,
    key: &str,
    stop: &AtomicBool,
    permit: Option<&Permit>,
    owner: &str,
    d: &Draft,
) -> Result<(rusqlite::Transaction<'a>, Option<gateway::Guard>)> {
    let mut stamp = 0;
    loop {
        let (tx, resources) = wait_gate(db, key, stop, permit, Some((owner, d)))?;
        match dispatch::ready(&tx, key) {
            Ok(()) => return Ok((tx, resources)),
            Err(dispatch::HELD) => {
                drop(tx);
                drop(resources);
                while !stop.load(Ordering::Acquire)
                    && dispatch::ready(db, key) == Err(dispatch::HELD)
                {
                    if let Some(p) = permit {
                        p.check()?;
                    }
                    stamp = events::wait(stamp, Duration::from_millis(250));
                }
            }
            Err(e) => return Err(e),
        }
    }
}

// A cancelled or superseded worker cannot publish even a late model reply.
pub(super) fn gate<'a>(
    db: &'a Connection,
    key: &str,
    stop: &AtomicBool,
) -> Result<rusqlite::Transaction<'a>> {
    wait_gate(db, key, stop, None, None).map(|(tx, _)| tx)
}

// Only the immutable route or an assignment with dependencies can need
// package evidence. A false result never grants access to a directory.
fn needs_methods(db: &Connection, key: &str, owner: &str, d: &Draft) -> Result<bool> {
    if !db
        .query_row("SELECT learning_recall()", [], |r| r.get::<_, bool>(0))
        .unwrap_or(false)
    {
        return Ok(false);
    }
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM execution_routes WHERE execution_id=?1 AND json_type(route,'$.turn')='object')
            OR EXISTS(SELECT 1 FROM assignment_order WHERE owner_id=?2 AND space_id=?3
                AND task_id=?4 AND run_id=?1 AND method_count>0)",
        [key,owner,&d.space,&d.id], |r|r.get(0)).map_err(db_error)
}

fn wait_gate<'a>(
    db: &'a Connection,
    key: &str,
    stop: &AtomicBool,
    permit: Option<&Permit>,
    scope: Option<(&str, &Draft)>,
) -> Result<(rusqlite::Transaction<'a>, Option<gateway::Guard>)> {
    let scope = match scope {
        Some((owner, d)) if needs_methods(db, key, owner, d)? => Some((owner, d)),
        _ => None,
    };
    let held = |conn: &Connection| -> Result<bool> {
        conn.query_row(
            "SELECT json_extract(t.grant_json,'$.hold') IS NOT NULL FROM tasks t
             JOIN task_runs r USING(owner_id,space_id,task_id)
             JOIN tool_journal j ON j.execution_id=r.execution_id
             WHERE r.execution_id=? AND t.acceptance_revision=r.attempt AND t.state='running'
             AND t.outcome='pending' AND j.state='dispatched'",
            [key],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_error)?
        .ok_or(STALE)
    };
    loop {
        if let Some(p) = permit {
            p.check()?;
        }
        if stop.load(Ordering::Acquire) {
            return Err(STALE);
        }
        if scope.is_some() && held(db)? {
            thread::sleep(Duration::from_millis(75));
            continue;
        }
        let resources = scope
            .map(|(owner, d)| gateway::prefetch(db, owner, &d.space))
            .transpose()?;
        let tx = rusqlite::Transaction::new_unchecked(db, TransactionBehavior::Immediate)
            .map_err(db_error)?;
        if !held(&tx)? {
            return Ok((tx, resources));
        }
        drop(tx);
        drop(resources);
        thread::sleep(Duration::from_millis(75));
    }
}
