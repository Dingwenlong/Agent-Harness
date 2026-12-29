//! Only an offline command may initialize or convert a directory. No CREATE on open.
use super::*;
use rusqlite::{backup::Backup, functions::FunctionFlags};
use std::time::Duration;

const V2: &str = "2255051d01c3e9c9e6784eb667ff77d7d7eecb8a748d01f9ba738de875a2a004";
const V3: &str = include_str!("../../../../../../docs/v0.2.2/ctsk11/dir3.sha256");
const DDL: &str = include_str!("../../../../../../docs/v0.2.2/ctsk11/dir3.sql");
const DATA: [&str; 8] = [
    "directory",
    "roots",
    "versions",
    "snapshots",
    "grants",
    "decisions",
    "package_drafts",
    "board_links",
];

pub(super) fn open(path: &Path, write: bool) -> Result<Connection> {
    let db = Connection::open_with_flags(
        path,
        if write {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        } else {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        },
    )
    .map_err(db_error)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON; PRAGMA busy_timeout=1500;").map_err(db_error)?;
    if !write {
        db.execute_batch("PRAGMA query_only=ON;")
            .map_err(db_error)?;
    }
    Ok(db)
}
pub(super) fn gate(
    db: &Connection,
    live: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<()> {
    db.create_scalar_function(
        "dir3_writer",
        0,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_INNOCUOUS,
        move |_| Ok(live.load(std::sync::atomic::Ordering::Acquire)),
    )
    .map_err(db_error)
}
fn schema(db: &Connection, latest: bool) -> Result<()> {
    let app: i64 = db
        .query_row("PRAGMA application_id", [], |r| r.get(0))
        .map_err(db_error)?;
    let user: i64 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(db_error)?;
    let hash = digest(&ctsk9::schema::schema_rows(db).map_err(db_error)?);
    ensure(if latest {
        (app, user, hash.as_str()) == (0x44495233, 3, V3.trim())
    } else {
        (app, user, hash.as_str()) == (0, 0, V2)
    })
}
fn check(db: &Connection, latest: bool) -> Result<String> {
    schema(db, latest)?;
    let status: String = db
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .map_err(db_error)?;
    ensure(status == "ok")?;
    data_digest(db, None)
}
pub(super) fn data_digest(db: &Connection, scope: Option<&str>) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for table in &DATA[..if scope.is_some() { 6 } else { 8 }] {
        hash.update(table.as_bytes());
        let sql = if scope.is_some() {
            format!("SELECT * FROM {table} WHERE scope=? ORDER BY rowid")
        } else {
            format!("SELECT rowid,* FROM {table} ORDER BY rowid")
        };
        let mut stmt = db.prepare(&sql).map_err(db_error)?;
        let count = stmt.column_count();
        let mut rows = stmt
            .query(rusqlite::params_from_iter(scope))
            .map_err(db_error)?;
        while let Some(row) = rows.next().map_err(db_error)? {
            let mut data = Vec::new();
            for i in 0..count {
                use rusqlite::types::ValueRef::*;
                data.push(match row.get_ref(i).map_err(db_error)? {
                    Null => Value::Null,
                    Integer(v) => json!(v),
                    Text(t) => json!(std::str::from_utf8(t).map_err(|_| DENIED)?),
                    _ => return Err(DENIED),
                });
            }
            hash.update(digest(&data).as_bytes());
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}
pub(super) fn verify(db: &Connection, binding: &str, identity: &str) -> Result<String> {
    schema(db, true)?;
    db.query_row(
        "SELECT instance FROM dir3_instance WHERE singleton=1 AND binding=? AND identity=?",
        [binding, identity],
        |r| r.get(0),
    )
    .map_err(|_| DENIED)
}
pub(super) fn copy(from: &Connection, to: &mut Connection) -> Result<()> {
    // Fail on BUSY rather than spinning across open handles.
    let backup = Backup::new(from, to).map_err(db_error)?;
    ensure(matches!(
        backup.step(-1).map_err(db_error)?,
        rusqlite::backup::StepResult::Done
    ))
}
pub struct Offline<'a> {
    pub path: &'a Path,
    pub identity: &'a str,
    pub binding: &'a str,
    pub verify_pins: &'a dyn Fn() -> Result<()>,
}
impl Offline<'_> {
    pub fn verify(&self) -> Result<String> {
        (self.verify_pins)()?;
        let db = open(self.path, false)?;
        let instance = verify(&db, self.binding, self.identity)?;
        check(&db, true)?;
        (self.verify_pins)()?;
        Ok(instance)
    }
    /// An empty file is accepted only from the explicit create_new path.
    pub fn install(
        &self,
        instance: &str,
        backup: Option<&Path>,
        rehearse: bool,
        seal: impl FnOnce(&str) -> Result<()>,
    ) -> Result<()> {
        (self.verify_pins)()?;
        let mut db = open(self.path, true)?;
        db.busy_timeout(Duration::ZERO).map_err(db_error)?;
        db.execute_batch("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE; COMMIT;")
            .map_err(db_error)?;
        let before = if let Some(dest) = backup {
            let hash = check(&db, false)?;
            let mut saved = open(dest, true)?;
            copy(&db, &mut saved)?;
            drop(saved);
            ensure(check(&open(dest, false)?, false)? == hash)?;
            hash
        } else {
            ensure(
                !rehearse
                    && ctsk9::schema::schema_rows(&db)
                        .map_err(db_error)?
                        .is_empty(),
            )?;
            db.execute_batch(include_str!("dir2.sql"))
                .map_err(db_error)?;
            check(&db, false)?
        };
        (self.verify_pins)()?;
        seal(&before)?;
        let active = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        gate(&db, active.clone())?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Exclusive)
            .map_err(db_error)?;
        ensure(check(&tx, false)? == before)?;
        tx.execute_batch(DDL).map_err(db_error)?;
        tx.execute(
            "INSERT INTO dir3_instance VALUES(1,?,?,?)",
            [instance, self.binding, self.identity],
        )
        .map_err(db_error)?;
        ensure(
            check(&tx, true)? == before && verify(&tx, self.binding, self.identity)? == instance,
        )?;
        (self.verify_pins)()?;
        tx.commit().map_err(db_error)?;
        active.store(false, std::sync::atomic::Ordering::Release);
        ensure(check(&db, true)? == before)?;
        if rehearse {
            // Still holding the same exclusive file lock. A restart never replays this branch.
            let saved = open(backup.ok_or(DENIED)?, false)?;
            ensure(check(&saved, false)? == before)?;
            (self.verify_pins)()?;
            copy(&saved, &mut db)?;
            ensure(check(&db, false)? == before)?;
        }
        drop(db);
        let read = open(self.path, false)?;
        ensure(check(&read, !rehearse)? == before)?;
        if !rehearse {
            ensure(verify(&read, self.binding, self.identity)? == instance)?;
        }
        (self.verify_pins)()
    }
    pub fn intact_source(&self) -> Result<String> {
        (self.verify_pins)()?;
        check(&open(self.path, false)?, false)
    }
    pub fn intact_target(&self) -> Result<String> {
        (self.verify_pins)()?;
        let db = open(self.path, false)?;
        ensure(db.query_row("SELECT NOT EXISTS(SELECT 1 FROM dir3_receipt) AND NOT EXISTS(SELECT 1 FROM dir3_quarantine)",[],|r|r.get(0)).map_err(db_error)?)?;
        check(&db, true)
    }
}
