//! SQLite-only operations. The caller pins both files, checks the compiled
//! schema and owns the offline window. Nothing here opens or replaces a file.
use super::*;
use rusqlite::{
    backup::{Backup, StepResult},
    types::ValueRef,
    DatabaseName, Transaction,
};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, time::Duration};

const ADDED: [&str; 5] = [
    "history_operations",
    "history_policy",
    "history_attempts",
    "history_turns",
    "history_sources",
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct Content {
    count: u64,
    digest: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Manifest {
    version: i64,
    schema: Content,
    tables: BTreeMap<String, Content>,
}
impl Manifest {
    pub(super) fn fingerprint(&self) -> String {
        let mut h = Sha256::new();
        h.update(b"ctsk-cutover-v1");
        h.update(self.version.to_be_bytes());
        h.update(self.schema.count.to_be_bytes());
        h.update(self.schema.digest);
        for (key, table) in &self.tables {
            h.update((key.len() as u64).to_be_bytes());
            h.update(key.as_bytes());
            h.update(table.count.to_be_bytes());
            h.update(table.digest);
        }
        format!("{:x}", h.finalize())
    }
    // The two definitions are checked separately against the corresponding
    // compiled reference. Their digests must differ across the migration.
    pub(super) fn preserves(&self, old: &Self) -> bool {
        let added: &[&str] = match (old.version, self.version) {
            (8, 9) => &ADDED,
            (9, 10) => &ctsk10::ADDED,
            (10, 11) if old.tables.len() == 78 => &ctsk11::ADDED,
            _ => return false,
        };
        self.schema != old.schema
            && self.tables.len() == old.tables.len() + added.len()
            && old
                .tables
                .iter()
                .all(|(k, v)| self.tables.get(k) == Some(v))
            && added.iter().all(|name| {
                !old.tables.contains_key(*name)
                    && self.tables.get(*name).is_some_and(|v| {
                        v.count == 0 || (self.version == 11 && ctsk11::SEALED.contains(name))
                    })
            })
    }
}

// Hash one row at a time. Preserve SQLite storage classes, NUL bytes, NULLs,
// IEEE-754 bits, field boundaries and the rowid used to break timestamp ties.
fn content(db: &Connection, sql: &str) -> rusqlite::Result<Content> {
    let mut stmt = db.prepare(sql)?;
    let columns = stmt.column_count();
    let mut rows = stmt.query([])?;
    let mut h = Sha256::new();
    h.update(b"ctsk-table-v1");
    h.update((columns as u64).to_be_bytes());
    let mut count = 0;
    while let Some(row) = rows.next()? {
        for i in 0..columns {
            match row.get_ref(i)? {
                ValueRef::Null => h.update([0]),
                ValueRef::Integer(n) => {
                    h.update([1]);
                    h.update(n.to_be_bytes());
                }
                ValueRef::Real(n) => {
                    h.update([2]);
                    h.update(n.to_bits().to_be_bytes());
                }
                ValueRef::Text(v) => bytes(&mut h, 3, v),
                ValueRef::Blob(v) => bytes(&mut h, 4, v),
            }
        }
        count += 1;
    }
    Ok(Content {
        count,
        digest: h.finalize().into(),
    })
}

fn bytes(h: &mut Sha256, kind: u8, v: &[u8]) {
    h.update([kind]);
    h.update((v.len() as u64).to_be_bytes());
    h.update(v);
}

fn identifier(s: &str) -> Result<String> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(DENIED);
    }
    Ok(format!("\"{s}\""))
}

fn table_query(db: &Connection, name: &str, without_rowid: bool) -> Result<String> {
    let table = identifier(name)?;
    if !without_rowid {
        return Ok(format!(
            "SELECT _rowid_,* FROM main.{table} ORDER BY _rowid_"
        ));
    }
    let mut stmt = db
        .prepare("SELECT name FROM pragma_table_info(?1,'main') WHERE pk>0 ORDER BY pk")
        .map_err(db_error)?;
    let mut keys = Vec::new();
    let mut columns = stmt.query([name]).map_err(db_error)?;
    while let Some(row) = columns.next().map_err(db_error)? {
        keys.push(identifier(&row.get::<_, String>(0).map_err(db_error)?)?);
    }
    if keys.is_empty() {
        return Err(DENIED);
    }
    Ok(format!(
        "SELECT * FROM main.{table} ORDER BY {}",
        keys.join(",")
    ))
}

pub(super) fn manifest(db: &Connection) -> Result<Manifest> {
    // Use the caller's IMMEDIATE transaction during upgrade, or freeze one
    // read snapshot across schema, consistency checks and all table scans.
    let tx = db
        .is_autocommit()
        .then(|| db.unchecked_transaction())
        .transpose()
        .map_err(db_error)?;
    let valid: bool = db
        .query_row(
            "SELECT (SELECT application_id FROM pragma_application_id)=0x4354534b
           AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)
           AND (SELECT integrity_check FROM pragma_integrity_check LIMIT 1)='ok'",
            [],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    let version: i64 = db
        .query_row("PRAGMA main.user_version", [], |r| r.get(0))
        .map_err(db_error)?;
    if !valid || !matches!(version, 8 | 9 | 10 | 11) {
        return Err(DENIED);
    }
    // This manifest is used only within a fenced cutover. On a restart
    // reconstruct the six seed projections from the unchanged original rows.
    if version == 11 {
        ctsk11::verify_seals(db)?;
    }
    let schema = content(
        db,
        "SELECT type,name,tbl_name,sql FROM main.sqlite_schema ORDER BY type,name",
    )
    .map_err(db_error)?;
    let mut tables = BTreeMap::new();
    {
        // Include FTS5 virtual tables as well as their data/index shadows.
        let mut stmt = db
            .prepare(
                "SELECT m.name,p.wr FROM main.sqlite_schema m
              LEFT JOIN pragma_table_list p ON p.schema='main' AND p.name=m.name
              WHERE m.type='table' ORDER BY m.name",
            )
            .map_err(db_error)?;
        let mut rows = stmt.query([]).map_err(db_error)?;
        while let Some(row) = rows.next().map_err(db_error)? {
            let name: String = row.get(0).map_err(db_error)?;
            let sql = table_query(db, &name, row.get(1).map_err(db_error)?)?;
            tables.insert(name, content(db, &sql).map_err(db_error)?);
        }
    }
    if let Some(tx) = tx {
        tx.commit().map_err(db_error)?;
    }
    Ok(Manifest {
        version,
        schema,
        tables,
    })
}

pub(super) fn checkpoint(db: &Connection) -> Result<()> {
    db.busy_timeout(Duration::ZERO).map_err(db_error)?;
    let state: (i64, i64, i64) = db
        .query_row("PRAGMA main.wal_checkpoint(TRUNCATE)", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .map_err(db_error)?;
    if state != (0, 0, 0) {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

// Invoke before the destination's first schema read. Unlike a transaction
// lock, EXCLUSIVE locking mode remains in force across sqlite3_backup_init,
// which requires an idle destination connection.
pub(super) fn exclusive(dst: &Connection) -> Result<()> {
    if !dst.is_autocommit() || dst.is_readonly(DatabaseName::Main).map_err(db_error)? {
        return Err(DENIED);
    }
    dst.busy_timeout(Duration::ZERO).map_err(db_error)?;
    let mode: String = dst
        .query_row("PRAGMA main.locking_mode=EXCLUSIVE", [], |r| r.get(0))
        .map_err(db_error)?;
    if mode != "exclusive" {
        return Err(DENIED);
    }
    let tx = Transaction::new_unchecked(dst, TransactionBehavior::Exclusive).map_err(db_error)?;
    // Retain the EXCLUSIVE connection lock without initializing the first
    // page of a newly pinned, zero-length backup target.
    tx.rollback().map_err(db_error)
}

pub(super) fn copy(src: &Connection, dst: &mut Connection) -> Result<()> {
    if !dst.is_autocommit() || dst.is_readonly(DatabaseName::Main).map_err(db_error)? {
        return Err(DENIED);
    }
    src.busy_timeout(Duration::ZERO).map_err(db_error)?;
    dst.busy_timeout(Duration::ZERO).map_err(db_error)?;
    // Keep a single source snapshot. Never wait or retry a busy/locked
    // destination, and never replace its inode by copying the main file.
    let tx = src
        .is_autocommit()
        .then(|| src.unchecked_transaction())
        .transpose()
        .map_err(db_error)?;
    {
        let backup = Backup::new(src, dst).map_err(db_error)?;
        loop {
            match backup.step(64).map_err(db_error)? {
                StepResult::Done => break,
                StepResult::More => continue,
                _ => return Err(UNAVAILABLE),
            }
        }
    }
    if let Some(tx) = tx {
        tx.commit().map_err(db_error)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    fn seed(db: &Connection) {
        db.execute_batch(
            "PRAGMA application_id=0x4354534b;
             PRAGMA user_version=8;
             CREATE TABLE entries(v,w);
             INSERT INTO entries(rowid,v,w) VALUES(7, X'6162', NULL), (12, 'a','bc');
             CREATE TABLE pair (b BLOB, a TEXT, PRIMARY KEY(a,b)) WITHOUT ROWID;
             INSERT INTO pair VALUES(X'00','z'), (X'01','a');
             CREATE VIRTUAL TABLE search USING fts5(body);
             INSERT INTO search(body) VALUES('old');",
        )
        .unwrap();
    }

    #[test]
    fn migration_compares_types_order_ids_shadows_and_empty_additions() {
        let db = Connection::open_in_memory().unwrap();
        seed(&db);
        let before = manifest(&db).unwrap();
        assert!(before.tables.contains_key("search_idx"));
        assert_eq!(before.tables["pair"].count, 2);
        for name in ADDED {
            db.execute_batch(&format!("CREATE TABLE {name}(id INTEGER);"))
                .unwrap();
        }
        db.execute_batch("PRAGMA user_version=9").unwrap();
        let after = manifest(&db).unwrap();
        assert!(after.preserves(&before));
        for change in [
            "UPDATE entries SET v='ab' WHERE rowid=7",
            "UPDATE entries SET w='' WHERE rowid=7",
            "UPDATE entries SET v='ab',w='c' WHERE rowid=12",
            "UPDATE entries SET rowid=3 WHERE rowid=7",
            "DELETE FROM pair WHERE a='a'",
            "INSERT INTO history_operations VALUES(1)",
            "CREATE TABLE unexpected(id)",
        ] {
            let tx = db.unchecked_transaction().unwrap();
            tx.execute_batch(change).unwrap();
            assert!(!manifest(&tx).unwrap().preserves(&before), "{change}");
            tx.rollback().unwrap();
        }
        db.execute_batch("CREATE INDEX drift ON entries(v)")
            .unwrap();
        assert_ne!(manifest(&db).unwrap(), after);
        db.execute_batch("PRAGMA application_id=0").unwrap();
        assert!(manifest(&db).is_err());
    }

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let mut bytes = [0; 16];
            getrandom::getrandom(&mut bytes).unwrap();
            let name = format!("ctsk9-backup-{}.sqlite3", agent_proto::sha256(&bytes));
            let path = std::env::temp_dir().join(name);
            fs::File::create_new(&path).unwrap();
            Self(path)
        }
        fn open(&self) -> Connection {
            let db = Connection::open_with_flags(
                &self.0,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                    | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )
            .unwrap();
            db.busy_timeout(Duration::ZERO).unwrap();
            db
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            for suffix in ["-shm", "-wal", "-journal", ""] {
                let mut file = self.0.as_os_str().to_owned();
                file.push(suffix);
                let _ = fs::remove_file(file);
            }
        }
    }

    #[test]
    fn busy_backup_and_wal_readers_refuse_cutover_without_partial_restore() {
        let original = Temp::new();
        let backup = Temp::new();
        let db = original.open();
        assert!(checkpoint(&db).is_err());
        db.execute_batch("PRAGMA journal_mode=WAL;").unwrap();
        seed(&db);
        let reader = original.open();
        reader
            .execute_batch("BEGIN; SELECT * FROM entries;")
            .unwrap();
        db.execute_batch("INSERT INTO entries VALUES(1,2)").unwrap();
        assert!(checkpoint(&db).is_err());
        drop(reader);
        checkpoint(&db).unwrap();
        let before = manifest(&db).unwrap();
        let mut dst = backup.open();
        dst.execute_batch("PRAGMA journal_mode=WAL;").unwrap();
        let other = backup.open();
        other.execute_batch("BEGIN IMMEDIATE;").unwrap();
        assert!(copy(&db, &mut dst).is_err());
        drop(other);
        copy(&db, &mut dst).unwrap();
        checkpoint(&dst).unwrap();
        drop(dst);
        let saved = Connection::open_with_flags(
            &backup.0,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .unwrap();
        assert!(exclusive(&saved).is_err());
        let frozen = saved.unchecked_transaction().unwrap();
        assert_eq!(manifest(&frozen).unwrap(), before);
        db.execute_batch("DELETE FROM entries").unwrap();
        drop(db);
        let mut target = original.open();
        exclusive(&target).unwrap();
        let rival = original.open();
        assert!(rival.execute_batch("BEGIN IMMEDIATE").is_err());
        copy(&frozen, &mut target).unwrap();
        checkpoint(&target).unwrap();
        assert!(rival.execute_batch("BEGIN IMMEDIATE").is_err());
        drop(target);
        assert_eq!(manifest(&rival).unwrap(), before);
        rival.execute_batch("BEGIN IMMEDIATE; ROLLBACK;").unwrap();
    }
}
