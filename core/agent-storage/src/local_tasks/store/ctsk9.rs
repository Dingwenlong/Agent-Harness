//! CTX-06 offline rehearsal. No protocol, CLI or regular Store open mode.
use super::*;
mod backup;
mod schema;
use backup::Manifest;
use std::time::Duration;

const CHANGED: &str = "ctsk_cutover_changed";
const BUSY: &str = "ctsk_cutover_busy";
const UNKNOWN: &str = "ctsk_cutover_unknown";

/// The isolated host holds the root lock and pins both files.
pub struct Fixture<'a> {
    pub ledger: &'a Path,
    pub backup: &'a Path,
    pub owner: &'a str,
    pub file_id: &'a str,
    pub verify_pins: &'a dyn Fn() -> Result<()>,
}

/// Single-use tokens tied to the original lock. Neither can be reconstructed
/// from paths or a caller-supplied "no new writes" flag after a restart.
pub struct Prepared<'a> {
    fixture: Fixture<'a>,
    before: Manifest,
}
pub struct Installed<'a> {
    source: Prepared<'a>,
    after: Manifest,
}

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

fn idle(db: &Connection) -> Result<()> {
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
    Ok(())
}

impl<'a> Fixture<'a> {
    fn pins(&self) -> Result<()> {
        if !self.ledger.ends_with("project-tasks/tasks.sqlite3")
            || self.backup.file_name().and_then(|s| s.to_str()) != Some("verified-v8.sqlite3")
            || !valid_id(self.owner)
            || self.file_id.is_empty()
        {
            return Err(DENIED);
        }
        let profile = self.ledger.parent().and_then(Path::parent).ok_or(DENIED)?;
        let scratch = self.backup.parent().ok_or(DENIED)?;
        check_temp(profile)?;
        check_temp(scratch)?;
        if profile.canonicalize().map_err(|_| DENIED)?
            == scratch.canonicalize().map_err(|_| DENIED)?
        {
            return Err(DENIED);
        }
        (self.verify_pins)()
    }

    fn state(&self, db: &Connection, version: i64) -> Result<Manifest> {
        self.pins()?;
        schema::verify(db, self.owner, version)?;
        let wrong: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM model_origin
            WHERE owner_id<>?1 OR target_file<>?2)",
                params![self.owner, self.file_id],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        if wrong {
            return Err(DENIED);
        }
        idle(db)?;
        backup::manifest(db)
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
        let before = self.snapshot(self.backup, 8)?;
        if !self.snapshot(self.ledger, 9)?.preserves(&before) {
            return Err(CHANGED);
        }
        Ok(())
    }

    pub fn verify_unchanged(&self) -> Result<()> {
        if self.snapshot(self.ledger, 8)? != self.snapshot(self.backup, 8)? {
            return Err(CHANGED);
        }
        Ok(())
    }

    /// Build a verified v8 replica and prove it can be restored in-place
    /// before ever enabling the migration transaction.
    pub fn prepare(self) -> Result<Prepared<'a>> {
        self.pins()?;
        if self.backup.metadata().map_err(|_| DENIED)?.len() != 0 {
            return Err(DENIED);
        }
        let before = self.snapshot(self.ledger, 8)?;
        {
            let source = connect(self.ledger, false, true)?;
            backup::checkpoint(&source)?;
            let tx = source.unchecked_transaction().map_err(db_error)?;
            if self.state(&tx, 8)? != before {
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
        if self.snapshot(self.backup, 8)? != before {
            return Err(CHANGED);
        }
        let prepared = Prepared {
            fixture: self,
            before,
        };
        prepared.restore(8, &prepared.before)?;
        Ok(prepared)
    }
}

impl<'a> Prepared<'a> {
    fn restore(&self, version: i64, expected: &Manifest) -> Result<()> {
        let f = &self.fixture;
        f.pins()?;
        let mut source = connect(f.backup, true, false)?;
        let saved = source.transaction().map_err(db_error)?;
        if f.state(&saved, 8)? != self.before {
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
            if f.state(&target, 8).map_err(|_| UNKNOWN)? != self.before {
                return Err(UNKNOWN);
            }
        }
        saved.commit().map_err(|_| UNKNOWN)?;
        if f.snapshot(f.ledger, 8).map_err(|_| UNKNOWN)? != self.before {
            return Err(UNKNOWN);
        }
        Ok(())
    }

    pub fn install(self, mut step: impl FnMut(&str) -> Result<()>) -> Result<Installed<'a>> {
        let f = &self.fixture;
        f.pins()?;
        let saved = connect(f.backup, false, true)?;
        if f.state(&saved, 8)? != self.before {
            return Err(CHANGED);
        }
        let after = {
            let mut db = connect(f.ledger, false, false)?;
            schema::register(&db)?;
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db_error)?;
            if f.state(&tx, 8)? != self.before {
                return Err(CHANGED);
            }
            schema::migrate(&tx, &mut step)?;
            tx.execute_batch("PRAGMA user_version=9;")
                .map_err(db_error)?;
            let after = f.state(&tx, 9)?;
            if !after.preserves(&self.before) {
                return Err(CHANGED);
            }
            step("after_version")?;
            f.pins()?;
            tx.commit().map_err(|_| UNKNOWN)?;
            step("after_commit").map_err(|_| UNKNOWN)?;
            after
        };
        if f.snapshot(f.ledger, 9).map_err(|_| UNKNOWN)? != after {
            return Err(UNKNOWN);
        }
        drop(saved);
        Ok(Installed {
            source: self,
            after,
        })
    }
}
impl Installed<'_> {
    pub fn rollback(self) -> Result<()> {
        self.source.restore(9, &self.after)
    }
}
