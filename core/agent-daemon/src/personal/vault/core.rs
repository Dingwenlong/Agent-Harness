//! Single fresh personal core. No adoption of Studio, G0 or other existing databases.
use super::{check_id, secure, Outcome, Vault, UNBOUND};
use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::path::Path;

const INITIAL: &str = include_str!("../../../../agent-storage/migrations/001-base.sql");
const V2: &str = include_str!("../../../../agent-storage/migrations/002-review.sql");
const PERSONAL: &str = include_str!("core.sql");
const CORE: &str = "agent_local.db";
const PENDING: &str = "core-pending.db";

fn key(init: &str, kind: &str) -> String {
    let bytes = json!([init, kind]).to_string();
    format!("{:x}", Sha256::digest(bytes.as_bytes()))
}

fn connect(path: &Path, write: bool) -> rusqlite::Result<Connection> {
    // No CREATE, URI support, external statements or ATTACH. New empty files
    // are created exclusively and checked by the vault before SQLite opens them.
    let mode = if write {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags(path, mode | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;
        PRAGMA synchronous=FULL; PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;",
    )?;
    // SAFETY: the connection is exclusively owned here. The limit lasts until close.
    unsafe {
        rusqlite::ffi::sqlite3_limit(db.handle(), rusqlite::ffi::SQLITE_LIMIT_ATTACHED, 0);
    }
    Ok(db)
}

fn initialize(path: &Path, owner: &str, init: &str) -> rusqlite::Result<()> {
    let mut db = connect(path, true)?;
    db.execute_batch(INITIAL)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(V2)?;
    tx.execute_batch(PERSONAL)?;
    let space = key(init, "space");
    let session = key(init, "session");
    let scope = |privacy: &str| {
        json!({
            "owner_id":owner, "source_spaces":[space], "source_refs":[],
            "privacy_mode":privacy,"policy_revision":1
        })
        .to_string()
    };
    tx.execute(
        "INSERT INTO spaces(owner_id,space_id,privacy_mode,manifest_json,
        operation_id,origin_device_id,profile_revision)
        VALUES(?1,?2,'sync_to_platform','{}',?3,?4,1)",
        params![owner, space, init, key(init, "origin")],
    )?;
    tx.execute(
        "INSERT INTO sessions(owner_id,space_id,session_id,privacy_mode,scope_json)
        VALUES(?1,?2,?3,'sync_to_platform',?4)",
        params![owner, space, session, scope("sync_to_platform")],
    )?;
    tx.execute(
        "INSERT INTO personal_home(singleton,owner_id,space_id,session_id,init_operation_id)
        VALUES(1,?1,?2,?3,?4)",
        params![owner, space, session, init],
    )?;
    let local = scope("local_only");
    let event = key(init, "personal.initialized");
    tx.execute(r#"INSERT INTO audit_logs(owner_id,space_id,audit_id,event_type,payload_json,privacy_mode,scope_json)
        VALUES(?1,?2,?3,'personal.initialized','{"revision":1}','local_only',?4)"#,params![owner,space,event,local])?;
    tx.execute(r#"INSERT INTO event_outbox(owner_id,space_id,event_id,event_type,payload_json,privacy_mode,scope_json,destination,audience)
        VALUES(?1,?2,?3,'personal.initialized','{"revision":1}','local_only',?4,'local','personal')"#,params![owner,space,event,local])?;
    tx.commit()?;
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    db.close().map_err(|(_, err)| err)
}

type Definition = (String, String, String, Option<String>);
fn definition(db: &Connection) -> rusqlite::Result<Vec<Definition>> {
    let mut q =
        db.prepare("SELECT type,name,tbl_name,sql FROM main.sqlite_schema ORDER BY type,name")?;
    let rows = q.query_map([], |r| {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get::<_, Option<String>>(3)?
                .map(|v| v.replace("\r\n", "\n")),
        ))
    })?;
    rows.collect()
}

fn validate(path: &Path, owner: &str, init: &str) -> rusqlite::Result<bool> {
    let db = connect(path, false)?;
    db.execute_batch("BEGIN;")?;
    validate_snapshot(&db, owner, init)
}
fn validate_snapshot(db: &Connection, owner: &str, init: &str) -> rusqlite::Result<bool> {
    let reference = Connection::open_in_memory()?;
    for ddl in [INITIAL, V2, PERSONAL] {
        reference.execute_batch(ddl)?;
    }
    match db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? {
        4 => {}
        5 => reference.execute_batch(super::super::ledger::V5)?,
        _ => return Ok(false),
    }
    if definition(db)? != definition(&reference)? {
        return Ok(false);
    }
    let ready:bool=db.query_row("SELECT
        (SELECT application_id FROM pragma_application_id)=1129599041
        AND (SELECT user_version FROM pragma_user_version) IN (4,5)
        AND (SELECT foreign_keys FROM pragma_foreign_keys)=1
        AND (SELECT recursive_triggers FROM pragma_recursive_triggers)=1
        AND (SELECT synchronous FROM pragma_synchronous)=2
        AND (SELECT journal_mode FROM pragma_journal_mode)='wal'
        AND NOT EXISTS (SELECT 1 FROM pragma_foreign_key_check)
        AND (SELECT integrity_check FROM pragma_integrity_check LIMIT 1)='ok'
        AND NOT EXISTS(SELECT 1 FROM event_outbox WHERE destination='platform_audit')
        AND (SELECT count(*) FROM personal_home)=1
        AND EXISTS (SELECT 1 FROM personal_home h JOIN spaces w USING(owner_id,space_id)
            JOIN sessions s USING(owner_id,space_id,session_id)
            WHERE h.owner_id=?1 AND h.init_operation_id=?2 AND w.operation_id=?2
            AND h.space_id=?3 AND h.session_id=?4 AND w.deleted_at_ms IS NULL
            AND s.state='open' AND w.privacy_mode='sync_to_platform' AND s.privacy_mode=w.privacy_mode)",
        params![owner,init,key(init,"space"),key(init,"session")],|r|r.get(0))?;
    if !ready {
        return Ok(false);
    }
    // All identifiers below are from an exact match with compiled DDL.
    let mut stmt =
        db.prepare("SELECT name FROM pragma_table_list WHERE schema='main' AND strict=1")?;
    for table in stmt.query_map([], |r| r.get::<_, String>(0))? {
        let table = table?;
        let scope = match table.as_str() {
            "spaces" | "approvals" | "personal_home" | "personal_text" => "",
            _ => " OR json_extract(scope_json,'$.owner_id') IS NOT ?1",
        };
        let wrong_owner: bool = db.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE owner_id IS NOT ?1{scope})"),
            [owner],
            |r| r.get(0),
        )?;
        if wrong_owner {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(in crate::personal) fn pin(path: &Path) -> Outcome<(std::fs::File, String)> {
    let file = secure::existing(path)?.ok_or(UNBOUND)?;
    let id = secure::file_id(&file)?;
    sidecars(path, true)?;
    Ok((file, id))
}

impl Vault {
    pub fn snapshot<T>(
        &self,
        owner: &str,
        init: &str,
        expected: &str,
        op: impl FnOnce(&Connection) -> Outcome<T>,
    ) -> Outcome<T> {
        self.root_identity()?;
        let path = self.root.join(CORE);
        let (_file, id) = pin(&path)?;
        if id != expected {
            return Err(UNBOUND);
        }
        let db = connect(&path, false).map_err(|_| UNBOUND)?;
        db.execute_batch("PRAGMA query_only=ON; BEGIN; SELECT 1 FROM sqlite_schema LIMIT 1;")
            .map_err(|_| UNBOUND)?;
        if !validate_snapshot(&db, owner, init).map_err(|_| UNBOUND)? {
            return Err(UNBOUND);
        }
        op(&db)
    }
}

fn sidecars(path: &Path, allow_wal: bool) -> Outcome<()> {
    for suffix in ["-journal", "-shm", "-wal"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        if secure::existing(Path::new(&name))?.is_some() && (!allow_wal || suffix == "-journal") {
            return Err(UNBOUND);
        }
    }
    Ok(())
}

impl Vault {
    /// Caller persists the creation intent *before* passing expected=None.
    /// Once bound to a file identity, a missing file is never recreated.
    pub fn ensure_core(&self, owner: &str, init: &str, expected: Option<&str>) -> Outcome<String> {
        self.root_identity()?;
        check_id(owner)?;
        check_id(init)?;
        let path = self.root.join(CORE);
        let stage = self.root.join(PENDING);
        if secure::existing(&path)?.is_none() {
            if expected.is_some() {
                return Err(UNBOUND);
            }
            sidecars(&path, false)?;
            // Only this pre-activation, dedicated staging file may be discarded.
            // It can never hold user work or point to a live database.
            for name in [
                "core-pending.db-wal",
                "core-pending.db-shm",
                "core-pending.db-journal",
                PENDING,
            ] {
                secure::remove(&self.root.join(name))?;
            }
            let f = secure::create(&stage)?;
            let id = secure::file_id(&f)?;
            drop(f);
            initialize(&stage, owner, init).map_err(|_| UNBOUND)?;
            sidecars(&stage, true)?;
            if !validate(&stage, owner, init).map_err(|_| UNBOUND)? {
                return Err(UNBOUND);
            }
            let f = secure::existing(&stage)?.ok_or(UNBOUND)?;
            if secure::file_id(&f)? != id {
                return Err(UNBOUND);
            }
            drop(f);
            // Read-only WAL reopening may have left empty sidecars.
            for name in ["core-pending.db-wal", "core-pending.db-shm"] {
                secure::remove(&self.root.join(name))?;
            }
            secure::publish(&stage, &path, false)?;
        }
        let guard = secure::existing(&path)?.ok_or(UNBOUND)?;
        let id = secure::file_id(&guard)?;
        if expected.is_some_and(|v| v != id) {
            return Err(UNBOUND);
        }
        sidecars(&path, true)?;
        if !validate(&path, owner, init).map_err(|_| UNBOUND)? {
            return Err(UNBOUND);
        }
        Ok(id)
    }
}

impl Vault {
    /// Revalidate scope and SQLite schema on each private connection. Only
    /// trusted code in this daemon may provide the operation.
    pub fn with_core<T>(
        &self,
        owner: &str,
        init: &str,
        expected: &str,
        operation: impl FnOnce(&mut Connection) -> Outcome<T>,
    ) -> Outcome<T> {
        let path = self.root.join(CORE);
        let guard = secure::existing(&path)?.ok_or(UNBOUND)?;
        if secure::file_id(&guard)? != expected {
            return Err(UNBOUND);
        }
        self.ensure_core(owner, init, Some(expected))?;
        let mut db = connect(&path, true).map_err(|_| UNBOUND)?;
        let ready: bool = db
            .query_row(
                "SELECT (SELECT foreign_keys FROM pragma_foreign_keys)=1
            AND (SELECT recursive_triggers FROM pragma_recursive_triggers)=1
            AND (SELECT synchronous FROM pragma_synchronous)=2
            AND (SELECT journal_mode FROM pragma_journal_mode)='wal'",
                [],
                |r| r.get(0),
            )
            .map_err(|_| UNBOUND)?;
        if !ready {
            return Err(UNBOUND);
        }
        operation(&mut db)
    }
}
