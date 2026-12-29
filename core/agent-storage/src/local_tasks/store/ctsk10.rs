//! The host owns the physical lock, backup and durable recovery marker.
//! No ordinary opener runs the transition or acquires rollback authority.
use super::*;
use ctsk9::schema;
use rusqlite::{functions::FunctionFlags, Transaction};
use std::sync::OnceLock;

pub type Offline<'a> = ctsk9::Migration<'a, 10>;

macro_rules! signed {
    ($file:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/v0.2.2/ctsk10/",
            $file
        ))
    };
}
const SOURCE: &str = "e13fc02ad04aea5245afd51eee28d562be66bcaaa0d2a4eac1cc6230656624c1";
const DESTINATION: &str = signed!("schema.sha256");
pub(super) const ADDED: [&str; 16] = [
    "bot_operation",
    "bot_profile",
    "bot_draft",
    "bot_trial",
    "bot_trial_call",
    "bot_trial_result",
    "bot_revision",
    "bot_binding_revision",
    "bot_binding",
    "bot_activation",
    "bot_control",
    "assignment_origin",
    "assignment",
    "assignment_dependency",
    "assignment_claim",
    "assignment_attempt",
];

// Only cache rows after matching the cross-language signature. Never cache
// whether a file was trusted: full definitions are re-read in each snapshot.
fn definition10(db: &Connection) -> Result<()> {
    static EXPECTED: OnceLock<Vec<schema::SchemaRow>> = OnceLock::new();
    signed_definition(db, &EXPECTED, DESTINATION)
}

pub(super) fn signed_definition(
    db: &Connection,
    cache: &OnceLock<Vec<schema::SchemaRow>>,
    fingerprint: &str,
) -> Result<()> {
    let rows = schema::schema_rows(db).map_err(db_error)?;
    if let Some(expected) = cache.get() {
        if &rows != expected {
            return Err(DENIED);
        }
    } else {
        if digest(&rows) != fingerprint.trim() {
            return Err(DENIED);
        }
        let _ = cache.set(rows);
    }
    Ok(())
}

/// Require one live transaction so the checked header, objects and all
/// follow-up reads or writes belong to the same snapshot.
pub(super) fn verify_schema10(db: &Connection) -> Result<()> {
    snapshot(db, 10)?;
    definition10(db)
}

pub(super) fn snapshot(db: &Connection, version: i64) -> Result<()> {
    if db.is_autocommit()
        || !db
            .query_row(
                "SELECT (SELECT application_id FROM pragma_application_id)=0x4354534b
           AND (SELECT user_version FROM pragma_user_version)=?1
           AND (SELECT journal_mode FROM pragma_journal_mode)='wal'
           AND (SELECT trusted_schema FROM pragma_trusted_schema)=0
           AND NOT EXISTS(SELECT 1 FROM temp.sqlite_schema)
           AND NOT EXISTS(SELECT 1 FROM pragma_database_list WHERE name NOT IN ('main','temp'))",
                [version],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
    {
        return Err(DENIED);
    }
    Ok(())
}

// Imported model identities have no Bot authority. All sixteen relations
// transitively identify the same home owner by operation, profile or task.
pub(super) fn check(db: &Connection, owner: &str) -> Result<()> {
    let invalid: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM bot_operation WHERE owner_id<>?1)
        OR EXISTS(SELECT 1 FROM bot_profile WHERE owner_id<>?1)
        OR EXISTS(SELECT 1 FROM assignment WHERE owner_id<>?1)
        OR EXISTS(SELECT 1 FROM dispatch_gates g WHERE g.kind='bot_model' AND NOT EXISTS(
           SELECT 1 FROM assignment a WHERE a.kind='bot_model' AND a.owner_id=g.owner_id
             AND a.space_id=g.space_id AND a.task_id=g.task_id AND a.run_id=g.run_id))",
            [owner],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if invalid {
        return Err(DENIED);
    }
    Ok(())
}

// In addition to the v8 -> v9 checks, only a parked, unconsumed approval
// behind a held root gate can survive the offline window.
pub(super) fn idle(db: &Connection, version: i64) -> Result<bool> {
    match version {
        9 => Ok(!pending_approval(db)?),
        10 => Ok(!pending_approval(db)? && inactive_bots(db)?),
        _ => Err(DENIED),
    }
}

pub(super) fn pending_approval(db: &Connection) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM approvals a WHERE a.state IN ('pending','approved') AND NOT EXISTS(
           SELECT 1 FROM tool_journal j JOIN dispatch_gates g USING(owner_id,space_id,task_id)
             WHERE j.owner_id=a.owner_id AND j.space_id=a.space_id AND j.execution_id=a.execution_id
             AND j.state='pending_approval' AND g.held=1))",[],|r|r.get(0)).map_err(db_error)
}

pub(super) fn inactive_bots(db: &Connection) -> Result<bool> {
    db.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM bot_trial_call WHERE status='running')
             AND NOT EXISTS(SELECT 1 FROM bot_binding WHERE status IN ('pending','applied_unverified'))",
            [],|r|r.get(0)).map_err(db_error)
}

pub(super) fn physical(db: &Connection) -> Result<String> {
    crate::studio::content::physical(Path::new(
        db.path().filter(|s| !s.is_empty()).ok_or(DENIED)?,
    ))
    .map_err(|_| DENIED)
}

/// Only invoked by a verified writer or the exclusive migration connection.
/// The pinned identity is connection-local and not callable by a trigger.
pub(super) fn register(db: &Connection) -> Result<()> {
    let id = physical(db)?;
    schema::register(db)?;
    db.create_scalar_function(
        "ctsk10_writer",
        0,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_INNOCUOUS,
        |_| Ok(1i64),
    )
    .map_err(db_error)?;
    db.create_scalar_function(
        "ctsk10_source",
        0,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DIRECTONLY,
        move |_| Ok(id.clone()),
    )
    .map_err(db_error)?;
    writer(db).map(drop)
}

pub(super) fn writer(db: &Connection) -> Result<String> {
    let id:String=db.query_row(
        "SELECT ctsk10_source() WHERE ctsk8_writer() IS 1 AND ctsk9_writer() IS 1 AND ctsk10_writer() IS 1
             AND (SELECT query_only FROM pragma_query_only)=0",[],|r|r.get(0)).map_err(|_|DENIED)?;
    if id != physical(db)? {
        return Err(DENIED);
    }
    Ok(id)
}

pub(super) fn history_enabled(db: &Connection) -> Result<bool> {
    // This can be called outside a write transaction. A pre-cutover
    // connection reading an upgraded header is not a valid v10 writer.
    let read = db
        .is_autocommit()
        .then(|| db.unchecked_transaction())
        .transpose()
        .map_err(db_error)?;
    if !db
        .is_readonly(rusqlite::DatabaseName::Main)
        .map_err(db_error)?
    {
        writer(db)?;
    }
    definition10(db)?;
    drop(read);
    Ok(true)
}

pub(super) fn guards(tx: &Transaction<'_>, version: i64) -> Result<()> {
    let tables = tx
        .prepare(
            "SELECT name FROM pragma_table_list WHERE schema='main' AND type='table'
        AND name NOT GLOB 'sqlite_*' ORDER BY name",
        )
        .map_err(db_error)?
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_error)?;
    if !matches!((version, tables.len()), (10, 66) | (11, 88)) {
        return Err(DENIED);
    }
    let mut sql = String::new();
    for table in tables {
        if !table
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            return Err(DENIED);
        }
        for op in ["INSERT", "UPDATE", "DELETE"] {
            sql.push_str(&format!("CREATE TRIGGER writer{version}_{table}_{op} BEFORE {op} ON {table} WHEN ctsk{version}_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;\n"));
        }
    }
    tx.execute_batch(&sql).map_err(db_error)
}

pub(super) fn migrate(
    tx: &Transaction<'_>,
    step: &mut dyn FnMut(&str) -> Result<()>,
) -> Result<()> {
    schema::valid_header(tx, 9)?;
    schema::verify_schema9(tx)?;
    if tx.is_autocommit() || digest(&schema::schema_rows(tx).map_err(db_error)?) != SOURCE {
        return Err(DENIED);
    }
    writer(tx)?;
    let ddl = signed!("upgrade.sql");
    let (copy, rebuild) = ddl.split_at(ddl.find("DROP TRIGGER dispatch_child;").ok_or(DENIED)?);
    tx.execute_batch(copy).map_err(db_error)?;
    for table in ["dispatch_gates", "dispatch_receipts"] {
        let changed: bool = tx
            .query_row(
                &format!(
            "SELECT EXISTS(SELECT rowid,* FROM {table} EXCEPT SELECT rowid,* FROM next_{table})
                 OR EXISTS(SELECT rowid,* FROM next_{table} EXCEPT SELECT rowid,* FROM {table})"),
                [],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        if changed {
            return Err(DENIED);
        }
    }
    step("after_copy")?;
    tx.execute_batch(rebuild).map_err(db_error)?;
    step("after_dispatch")?;
    tx.execute_batch(signed!("identity.sql"))
        .map_err(db_error)?;
    step("after_identity")?;
    tx.execute_batch(signed!("assignment.sql"))
        .map_err(db_error)?;
    guards(tx, 10)?;
    schema::valid_header(tx, 9)?;
    definition10(tx)?;
    if tx.is_autocommit()
        || tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
                [],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
    {
        return Err(DENIED);
    }
    step("after_schema")
}
