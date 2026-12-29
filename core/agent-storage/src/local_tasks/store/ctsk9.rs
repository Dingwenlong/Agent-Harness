//! CTX-06 offline maintenance. Normal Store and model connections only
//! verify an already committed version, never migrate or restore implicitly.
use super::*;
mod backup;
pub(super) mod schema;
use backup::Manifest;
use std::time::Duration;

const CHANGED: &str = "ctsk_cutover_changed";
const BUSY: &str = "ctsk_cutover_busy";
const UNKNOWN: &str = "ctsk_cutover_unknown";

pub type Offline<'a> = Migration<'a, 9>;

/// The native host holds the root lock and pins both files. Each target
/// version has its own source, backup namespace and verification contract.
pub struct Migration<'a, const V: i64> {
    pub ledger: &'a Path,
    pub backup: &'a Path,
    pub owner: &'a str,
    pub file_id: &'a str,
    pub verify_pins: &'a dyn Fn() -> Result<()>,
}

/// Single-use tokens tied to the original lock. Neither can be reconstructed
/// from paths or a caller-supplied "no new writes" flag after a restart.
pub struct Prepared<'a, const V: i64 = 9> {
    fixture: Migration<'a, V>,
    before: Manifest,
}
pub struct Installed<'a, const V: i64 = 9> {
    source: Prepared<'a, V>,
    after: Manifest,
}

#[cfg(all(debug_assertions, feature = "ctsk9-rehearsal"))]
fn check_temp(path: &Path) -> Result<()> {
    let temp = std::env::temp_dir().canonicalize().map_err(|_| DENIED)?;
    let actual = path.canonicalize().map_err(|_| DENIED)?;
    if actual.parent() != Some(temp.as_path())
        || !actual
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("r11-"))
            .is_some_and(valid_id)
    {
        return Err(DENIED);
    }
    Ok(())
}

fn connect(path: &Path, readonly: bool, exclusive: bool) -> Result<Connection> {
    let access = if readonly {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    } else {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    };
    let db = Connection::open_with_flags(
        path,
        access | OpenFlags::SQLITE_OPEN_NOFOLLOW | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(db_error)?;
    db.busy_timeout(Duration::ZERO).map_err(db_error)?;
    db.execute_batch("PRAGMA trusted_schema=OFF;")
        .map_err(db_error)?;
    if exclusive {
        backup::exclusive(&db)?;
    }
    db.execute_batch("PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON; PRAGMA temp_store=MEMORY;")
        .map_err(db_error)?;
    if readonly {
        db.execute_batch("PRAGMA query_only=ON;")
            .map_err(db_error)?;
    }
    Ok(db)
}

pub(super) fn idle(db: &Connection, source_version: i64, target_version: i64) -> Result<()> {
    let busy: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM tasks WHERE state='running')
         OR EXISTS(SELECT 1 FROM unsettled_roots)
         OR EXISTS(SELECT 1 FROM personal_inference WHERE status='running')
         OR EXISTS(SELECT 1 FROM api_rounds WHERE state='claimed')",
            [],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if busy {
        return Err(BUSY);
    }
    let free = match (target_version, source_version) {
        (9, 8 | 9) => true,
        (10, 9 | 10) => ctsk10::idle(db, source_version)?,
        (11, 10) => ctsk10::idle(db, 10)? && ctsk11::no_publication(db)?,
        (11, 11) => ctsk11::idle(db)?,
        _ => return Err(DENIED),
    };
    free.then_some(()).ok_or(BUSY)
}

pub(super) fn verify_model_file(db: &Connection, owner: &str, file: &str) -> Result<()> {
    let wrong: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM model_origin WHERE owner_id<>?1 OR target_file<>?2)",
            params![owner, file],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if wrong || file.is_empty() {
        return Err(DENIED);
    }
    Ok(())
}

impl<'a, const V: i64> Migration<'a, V> {
    fn previous() -> Result<i64> {
        match V {
            9 => Ok(8),
            10 => Ok(9),
            11 => Ok(10),
            _ => Err(DENIED),
        }
    }
    fn pins(&self) -> Result<()> {
        let (base, name) = match V {
            9 => ("ctsk9-backups", "verified-v8.sqlite3"),
            10 => ("ctsk10-backups", "verified-v9.sqlite3"),
            11 => ("ctsk11-backups", "verified-v10.sqlite3"),
            _ => return Err(DENIED),
        };
        if !self.ledger.ends_with("project-tasks/tasks.sqlite3")
            || self.backup.file_name().and_then(|s| s.to_str()) != Some(name)
            || !valid_id(self.owner)
            || self.file_id.is_empty()
        {
            return Err(DENIED);
        }
        let profile = self.ledger.parent().and_then(Path::parent).ok_or(DENIED)?;
        let scratch = self.backup.parent().ok_or(DENIED)?;
        let managed = scratch.parent() == Some(profile.join(base).as_path())
            && scratch
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(valid_id);
        if !managed {
            #[cfg(all(debug_assertions, feature = "ctsk9-rehearsal"))]
            {
                check_temp(profile)?;
                check_temp(scratch)?;
            }
            #[cfg(not(all(debug_assertions, feature = "ctsk9-rehearsal")))]
            return Err(DENIED);
        }
        let root = profile.canonicalize().map_err(|_| DENIED)?;
        let dest = scratch.canonicalize().map_err(|_| DENIED)?;
        if root == dest
            || (managed && dest != scratch)
            || self.ledger.canonicalize().map_err(|_| DENIED)?
                != root.join("project-tasks").join("tasks.sqlite3")
            || self.backup.canonicalize().map_err(|_| DENIED)? != dest.join(name)
        {
            return Err(DENIED);
        }
        (self.verify_pins)()
    }

    fn state(&self, db: &Connection, version: i64) -> Result<Manifest> {
        self.pins()?;
        let read = db
            .is_autocommit()
            .then(|| db.unchecked_transaction())
            .transpose()
            .map_err(db_error)?;
        schema::verify(db, self.owner, version)?;
        verify_model_file(db, self.owner, self.file_id)?;
        idle(db, version, V)?;
        let content = backup::manifest(db)?;
        if let Some(read) = read {
            read.commit().map_err(db_error)?;
        }
        Ok(content)
    }

    fn snapshot(&self, path: &Path, version: i64) -> Result<Manifest> {
        self.pins()?;
        let mut db = connect(path, true, false)?;
        let tx = db.transaction().map_err(db_error)?;
        let state = self.state(&tx, version)?;
        tx.commit().map_err(db_error)?;
        self.pins()?;
        Ok(state)
    }

    /// Read-only recovery check. No repair or rollback authority.
    pub fn verify_cutover(&self) -> Result<()> {
        let before = self.snapshot(self.backup, Self::previous()?)?;
        if !self.snapshot(self.ledger, V)?.preserves(&before) {
            return Err(CHANGED);
        }
        Ok(())
    }

    pub fn verify_unchanged(&self) -> Result<()> {
        let source = Self::previous()?;
        if self.snapshot(self.ledger, source)? != self.snapshot(self.backup, source)? {
            return Err(CHANGED);
        }
        Ok(())
    }

    /// A restart cannot resurrect rollback authority. Verify one of the
    /// two complete, closed states and leave all other outcomes fenced.
    pub fn verify_recovery(&self, fingerprint: &str, version: i64) -> Result<()> {
        let old = self.snapshot(self.backup, Self::previous()?)?;
        if old.fingerprint() != fingerprint {
            return Err(CHANGED);
        }
        let current = self.snapshot(self.ledger, version)?;
        match version {
            prev if prev == V - 1 && current == old => Ok(()),
            new if new == V && current.preserves(&old) => Ok(()),
            _ => Err(CHANGED),
        }
    }

    /// Build a verified source replica and prove it can be restored in-place
    /// before ever enabling the migration transaction.
    pub fn prepare(self, record: impl FnOnce(&str) -> Result<()>) -> Result<Prepared<'a, V>> {
        self.pins()?;
        if self.backup.metadata().map_err(|_| DENIED)?.len() != 0 {
            return Err(DENIED);
        }
        let before = self.snapshot(self.ledger, V - 1)?;
        {
            let source = connect(self.ledger, false, true)?;
            backup::checkpoint(&source)?;
            let tx = source.unchecked_transaction().map_err(db_error)?;
            if self.state(&tx, V - 1)? != before {
                return Err(CHANGED);
            }
            let mut target = connect(self.backup, false, true)?;
            self.pins()?;
            if self.backup.metadata().map_err(|_| DENIED)?.len() != 0
                || target
                    .query_row("PRAGMA page_count", [], |r| r.get::<_, i64>(0))
                    .map_err(db_error)?
                    != 0
            {
                return Err(CHANGED);
            }
            target
                .execute_batch("PRAGMA journal_mode=WAL;")
                .map_err(db_error)?;
            self.pins()?;
            backup::copy(&tx, &mut target)?;
            backup::checkpoint(&target)?;
            tx.commit().map_err(db_error)?;
        }
        if self.snapshot(self.backup, V - 1)? != before {
            return Err(CHANGED);
        }
        // A durable recovery marker is required before the first in-place
        // restore. Recovery revalidates the backup digest and original pins.
        record(&before.fingerprint())?;
        let prepared = Prepared {
            fixture: self,
            before,
        };
        prepared.restore(V - 1, &prepared.before)?;
        Ok(prepared)
    }
}

impl<'a, const V: i64> Prepared<'a, V> {
    fn restore(&self, version: i64, expected: &Manifest) -> Result<()> {
        let f = &self.fixture;
        f.pins()?;
        let mut source = connect(f.backup, true, false)?;
        let saved = source.transaction().map_err(db_error)?;
        if f.state(&saved, V - 1)? != self.before {
            return Err(CHANGED);
        }
        {
            let mut target = connect(f.ledger, false, true)?;
            backup::checkpoint(&target)?;
            if &f.state(&target, version)? != expected {
                return Err(CHANGED);
            }
            f.pins()?;
            backup::copy(&saved, &mut target).map_err(|_| UNKNOWN)?;
            backup::checkpoint(&target).map_err(|_| UNKNOWN)?;
            if f.state(&target, V - 1).map_err(|_| UNKNOWN)? != self.before {
                return Err(UNKNOWN);
            }
        }
        saved.commit().map_err(|_| UNKNOWN)?;
        if f.snapshot(f.ledger, V - 1).map_err(|_| UNKNOWN)? != self.before {
            return Err(UNKNOWN);
        }
        Ok(())
    }

    pub fn install(self) -> Result<Installed<'a, V>> {
        self.install_inner(true, |_| Ok(()))
    }

    #[cfg(all(debug_assertions, feature = "ctsk9-rehearsal"))]
    pub fn inject(self, step: impl FnMut(&str) -> Result<()>) -> Result<Installed<'a, V>> {
        self.install_inner(false, step)
    }

    fn install_inner(
        self,
        exclusive: bool,
        mut step: impl FnMut(&str) -> Result<()>,
    ) -> Result<Installed<'a, V>> {
        let f = &self.fixture;
        f.pins()?;
        let saved = connect(f.backup, false, true)?;
        if f.state(&saved, V - 1)? != self.before {
            return Err(CHANGED);
        }
        let after = {
            let mut db = connect(f.ledger, false, exclusive)?;
            match V {
                9 => schema::register(&db)?,
                10 => ctsk10::register(&db)?,
                11 => ctsk11::register(&db)?,
                _ => return Err(DENIED),
            }
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db_error)?;
            if f.state(&tx, V - 1)? != self.before {
                return Err(CHANGED);
            }
            match V {
                9 => schema::migrate(&tx, &mut step)?,
                10 => ctsk10::migrate(&tx, &mut step)?,
                11 => ctsk11::migrate(&tx, &mut step)?,
                _ => return Err(DENIED),
            }
            tx.pragma_update(None, "user_version", V)
                .map_err(db_error)?;
            let after = f.state(&tx, V)?;
            if !after.preserves(&self.before) {
                return Err(CHANGED);
            }
            step("after_version")?;
            f.pins()?;
            tx.commit().map_err(|_| UNKNOWN)?;
            step("after_commit").map_err(|_| UNKNOWN)?;
            after
        };
        if f.snapshot(f.ledger, V).map_err(|_| UNKNOWN)? != after {
            return Err(UNKNOWN);
        }
        drop(saved);
        Ok(Installed {
            source: self,
            after,
        })
    }
}
impl<const V: i64> Installed<'_, V> {
    pub fn rollback(self) -> Result<()> {
        self.source.restore(V, &self.after)
    }
}
