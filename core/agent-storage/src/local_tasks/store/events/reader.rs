use super::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Instant;

const STALE: &str = "ERR_CONSOLE_STALE";

pub(in crate::local_tasks::store) struct Lifetime(Arc<AtomicBool>);
impl Default for Lifetime {
    fn default() -> Self {
        Self(Arc::new(AtomicBool::new(true)))
    }
}
impl Lifetime {
    pub(in crate::local_tasks::store) fn flag(&self) -> Arc<AtomicBool> {
        self.0.clone()
    }
}
impl Drop for Lifetime {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
        notify();
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Head {
    pub stream: String,
    pub epoch: i64,
    pub head: i64,
    pub floor: i64,
}

impl Head {
    pub(in crate::local_tasks::store) fn read(
        db: &Connection,
        owner: &str,
        space: &str,
    ) -> Result<Option<Self>> {
        Self::watermark(db, owner, space, true)
    }

    // Studio retirements do not advance the task WAL. After the first actual
    // citation, use the same full-read fallback as a canvas projection. The
    // claim and its immutable knowledge.used event commit together. An anchor
    // issued earlier cannot survive that INSERT's auth_epoch reset, so polls
    // need not rescan the project journal.
    fn watermark(db: &Connection, owner: &str, space: &str, opening: bool) -> Result<Option<Self>> {
        transition::authorize(db, owner, space)?;
        db.query_row(
            "SELECT stream,auth_epoch,head,trimmed_through FROM console_heads h
           WHERE owner_id=?1 AND space_id=?2 AND NOT EXISTS (
           SELECT 1 FROM projection_selections WHERE owner_id=?1 AND space_id=?2)
           AND (NOT ?3 OR NOT EXISTS (
             SELECT 1 FROM feedback_events f
             WHERE f.owner_id=?1 AND f.space_id=?2 AND f.task_id IS NOT NULL
               AND f.event_type='knowledge.used' AND EXISTS (
                 SELECT 1 FROM json_each(f.payload_json,'$.policy') p
                 WHERE json_extract(p.value,'$.status')='used')))",
            params![owner, space, opening],
            |r| {
                Ok(Self {
                    stream: r.get(0)?,
                    epoch: r.get(1)?,
                    head: r.get(2)?,
                    floor: r.get(3)?,
                })
            },
        )
        .optional()
        .map_err(db_error)
    }
}

#[derive(Clone)]
pub struct Watch {
    pub mark: Head,
    pub deadline: i64,
    boundary: i64,
    pub(in crate::local_tasks::store) owner: String,
    pub(in crate::local_tasks::store) space: String,
    pub(in crate::local_tasks::store) ids: Vec<String>,
    issued: i64,
    expires: Instant,
    live: Vec<Arc<AtomicBool>>,
    center: Option<Arc<AtomicBool>>,
}

pub struct Change {
    pub seq: i64,
    pub class: String,
    pub(in crate::local_tasks::store) id: String,
}

impl Store {
    pub(in crate::local_tasks::store) fn console_lifetimes(
        &self,
        space: &str,
    ) -> Vec<Arc<AtomicBool>> {
        let mut live = self.workers.lifetimes(space);
        live.extend(self.active.as_ref().and_then(|run| run.lifetime(space)));
        live
    }
}

impl Watch {
    pub(in crate::local_tasks::store) fn new(
        store: &Store,
        space: &str,
        mark: Head,
        at: i64,
        ids: Vec<String>,
        live: Vec<Arc<AtomicBool>>,
        task: Option<&str>,
    ) -> Result<Self> {
        Self::from_snapshot(&store.db, &store.owner, space, mark, at, ids, live, task)
    }

    pub(in crate::local_tasks::store) fn from_snapshot(
        db: &Connection,
        owner: &str,
        space: &str,
        mark: Head,
        at: i64,
        ids: Vec<String>,
        live: Vec<Arc<AtomicBool>>,
        task: Option<&str>,
    ) -> Result<Self> {
        let boundary: i64 = db
            .query_row(
                "SELECT coalesce(min(a.expires_at_ms),9223372036854775807)
            FROM tasks t JOIN task_runs r USING(owner_id,space_id,task_id)
            JOIN approvals a USING(execution_id) WHERE t.owner_id=?1 AND t.space_id=?2
            AND t.state='queued' AND t.acceptance_revision=r.attempt AND a.expires_at_ms>?3
            AND (?4 IS NULL OR t.task_id=?4)",
                params![owner, space, at, task],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        let deadline = boundary.min(at + 120000);
        Ok(Self {
            owner: owner.to_owned(),
            space: space.into(),
            mark,
            deadline,
            boundary,
            issued: at,
            ids,
            live,
            center: None,
            expires: Instant::now() + Duration::from_secs(120),
        })
    }

    // A failed first-open also retires the original Studio absence proof.
    pub fn guard_center(&mut self, absence: Arc<AtomicBool>) {
        self.center = Some(absence);
    }

    // Exits invalidate the flags already held by this watch. A worker or
    // plan acquired since the snapshot needs a new watch, even if its row
    // stayed in the same group and the total number of owners is unchanged.
    pub(in crate::local_tasks::store) fn tracks(&self, store: &Store) -> bool {
        store
            .console_lifetimes(&self.space)
            .into_iter()
            .all(|flag| self.live.iter().any(|prior| Arc::ptr_eq(prior, &flag)))
    }

    pub(in crate::local_tasks::store) fn seal(&self, filter: &console::Filter) -> String {
        digest(&(
            &self.owner,
            &self.space,
            &self.mark.stream,
            self.mark.epoch,
            self.mark.head,
            self.boundary,
            self.live.len(),
            filter,
        ))
    }

    pub fn expired(&self) -> bool {
        Instant::now() >= self.expires
    }

    pub(in crate::local_tasks::store) fn check(&self, db: &Connection) -> Result<Head> {
        let now: i64 = db
            .query_row(
                "SELECT CAST(unixepoch('subsec')*1000 AS INTEGER)",
                [],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        if self.expired()
            || now < self.issued
            || now >= self.deadline
            || self.live.iter().any(|l| !l.load(Ordering::Acquire))
        {
            return Err(STALE);
        }
        let next = Head::watermark(db, &self.owner, &self.space, false)?.ok_or(STALE)?;
        if let Some(absence) = &self.center {
            if !absence.load(Ordering::Acquire)
                || !center::observable(db, &self.owner, &self.space)?
            {
                return Err(STALE);
            }
        }
        if self.mark.stream != next.stream
            || self.mark.epoch != next.epoch
            || self.mark.head > next.head
            || self.mark.head < next.floor
        {
            return Err(STALE);
        }
        Ok(next)
    }

    // No information about a hidden or off-page root is sent on the wire.
    pub(in crate::local_tasks::store) fn changes(
        &self,
        db: &Connection,
        after: i64,
    ) -> Result<(Head, Vec<Change>)> {
        let mark = self.check(db)?;
        if after < self.mark.head || after > mark.head || mark.head - after > 128 {
            return Err(STALE);
        }
        let mut changes = Vec::new();
        if after < mark.head {
            let mut stmt = db
                .prepare_cached(
                    "SELECT seq,class,task_id FROM console_changes
              WHERE owner_id=?1 AND space_id=?2 AND seq>?3 AND seq<=?4 ORDER BY seq",
                )
                .map_err(db_error)?;
            let mut rows = stmt
                .query(params![self.owner, self.space, after, mark.head])
                .map_err(db_error)?;
            while let Some(r) = rows.next().map_err(db_error)? {
                let seq: i64 = r.get(0).map_err(db_error)?;
                let class: String = r.get(1).map_err(db_error)?;
                let id = r
                    .get::<_, Option<String>>(2)
                    .map_err(db_error)?
                    .ok_or(STALE)?;
                if seq != after + changes.len() as i64 + 1
                    || class == "reset"
                    || !self.ids.contains(&id)
                {
                    return Err(STALE);
                }
                changes.push(Change { seq, class, id });
            }
            if after + changes.len() as i64 != mark.head {
                return Err(STALE);
            }
        }
        Ok((mark, changes))
    }
}

// This reader owns no execution capabilities, service mutex or pipe sink.
pub struct Reader(Connection, i64);
impl Reader {
    pub(in crate::local_tasks::store) fn connection(&self) -> &Connection {
        &self.0
    }

    pub(in crate::local_tasks::store) fn into_connection(self) -> Connection {
        self.0
    }

    pub fn open(path: &Path) -> Result<Self> {
        Self::open_reader(path, false)
    }

    pub(in crate::local_tasks::store) fn open_center(path: &Path) -> Result<Self> {
        Self::open_reader(path, true)
    }

    fn open_reader(path: &Path, center: bool) -> Result<Self> {
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_NOFOLLOW
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(db_error)?;
        #[cfg(test)]
        let db = crate::local_tasks::store::center::meter::reader(db);
        db.busy_timeout(Duration::from_millis(100))
            .map_err(db_error)?;
        db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")
            .map_err(db_error)?;
        if center {
            // Install the temporary sort policy before checking temp.sqlite_schema.
            // Changing it afterwards can discard the verified connection's schema
            // cache. Only clean pages are reused across snapshot retries.
            db.execute_batch("PRAGMA temp_store=MEMORY; PRAGMA main.cache_size=-16384;")
                .map_err(db_error)?;
        }
        let tx = db.unchecked_transaction().map_err(db_error)?;
        let version: i64 = tx
            .query_row(
                "SELECT user_version FROM pragma_user_version
          WHERE (SELECT application_id FROM pragma_application_id)=0x4354534b
          AND (SELECT journal_mode FROM pragma_journal_mode)='wal'",
                [],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        match version {
            8 => {}
            9 | 10 | 11 => ctsk9::schema::register_read(&tx)?,
            _ => return Err(DENIED),
        }
        Self::verify_snapshot(&tx, version)?;
        tx.commit().map_err(db_error)?;
        Ok(Self(db, version))
    }

    // Opening a WAL reader and using it are separate snapshots. Reconfirm
    // the original schema generation in the snapshot serving the caller.
    pub(in crate::local_tasks::store) fn verify_snapshot(
        db: &Connection,
        expected: i64,
    ) -> Result<()> {
        if db.is_autocommit()
            || !db
                .is_readonly(rusqlite::DatabaseName::Main)
                .map_err(db_error)?
            || !db
                .query_row(
                    "SELECT user_version=?1 AND application_id=0x4354534b AND query_only=1
             FROM pragma_user_version,pragma_application_id,pragma_query_only",
                    [expected],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(db_error)?
        {
            return Err(DENIED);
        }
        match expected {
            8 => return Ok(()),
            9 => ctsk9::schema::verify_schema9(db)?,
            10 => ctsk10::verify_schema10(db)?,
            11 => ctsk11::verify_schema11(db)?,
            _ => return Err(DENIED),
        }
        let pure = db.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM pragma_function_list WHERE name GLOB 'ctsk*_writer')
              AND ctsk9_sha256('a')=?1 AND ctsk9_slice('a',0,1)='a'",
            [sha256(b"a")], |r| r.get::<_,bool>(0),
        ).map_err(|_| DENIED)?;
        if !pure {
            return Err(DENIED);
        }
        Ok(())
    }

    pub(in crate::local_tasks::store) fn snapshot<T>(
        &self,
        read: impl FnOnce(&Connection, i64) -> Result<T>,
    ) -> Result<T> {
        let tx = self.0.unchecked_transaction().map_err(db_error)?;
        Self::verify_snapshot(&tx, self.1)?;
        read(&tx, self.1)
    }

    pub fn poll(&self, watch: &Watch, after: i64) -> Result<Vec<Change>> {
        self.snapshot(|tx, _| watch.changes(tx, after).map(|(_, changes)| changes))
    }
}
