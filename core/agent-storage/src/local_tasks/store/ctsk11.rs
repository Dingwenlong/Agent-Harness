//! Offline transition from the exact signed CTSK 10 schema. Readers check
//! the committed header and schema; only the lock holder performs cutover.
use super::*;
use ctsk9::schema;
use rusqlite::{functions::FunctionFlags, Transaction};
use std::sync::OnceLock;

#[cfg(test)]
mod tests;

pub type Offline<'a> = ctsk9::Migration<'a, 11>;

macro_rules! signed {
    ($file:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/v0.2.2/ctsk11/",
            $file
        ))
    };
}
const DESTINATION: &str = signed!("schema.sha256");

// No other new table may contain a single row in the cutover image.
pub(super) const SEALED: [&str; 6] = [
    "legacy_bot_trial",
    "legacy_bot_binding",
    "legacy_assignment",
    "history_legacy",
    "review_baseline",
    "review_legacy_root",
];
pub(super) const ADDED: [&str; 22] = [
    SEALED[0],
    SEALED[1],
    SEALED[2],
    SEALED[3],
    SEALED[4],
    SEALED[5],
    "directory_order",
    "directory_ack",
    "method_scope",
    "method_disable",
    "assignment_order",
    "assignment_method",
    "method_use",
    "history_corrections",
    "history_obligation",
    "history_proof",
    "history_proof_items",
    "review_seen",
    "review_pair",
    "learning_decision",
    "learning_credit",
    "learning_input",
];

fn definition11(db: &Connection) -> Result<()> {
    static EXPECTED: OnceLock<Vec<schema::SchemaRow>> = OnceLock::new();
    ctsk10::signed_definition(db, &EXPECTED, DESTINATION)
}

pub(super) fn verify_schema11(db: &Connection) -> Result<()> {
    ctsk10::snapshot(db, 11)?;
    definition11(db)
}

// Baselines may include old imported sessions. No new permission, decision,
// method use or source proof may be attributed to an imported identity.
pub(super) fn check(db: &Connection, owner: &str) -> Result<()> {
    for name in &ADDED[SEALED.len()..] {
        if db
            .query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM {name} WHERE owner_id<>?1)"),
                [owner],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
        {
            return Err(DENIED);
        }
    }
    Ok(())
}

pub(super) fn no_publication(db: &Connection) -> Result<bool> {
    db.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM skills WHERE state='publishing')",
        [],
        |r| r.get(0),
    )
    .map_err(db_error)
}

pub(super) fn idle(db: &Connection) -> Result<bool> {
    Ok(!ctsk10::pending_approval(db)?
        && ctsk10::inactive_bots(db)?
        && no_publication(db)?
        && db
            .query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM directory_pending)",
                [],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?)
}

// This is only for a new writer verified against 11, or the exclusive
// 10 -> 11 migration connection. A live 10 writer never gets this function.
pub(super) fn register(db: &Connection) -> Result<()> {
    ctsk10::register(db)?;
    db.create_scalar_function(
        "ctsk11_writer",
        0,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_INNOCUOUS,
        |_| Ok(1i64),
    )
    .map_err(db_error)?;
    writer(db).map(drop)
}

pub(super) fn writer(db: &Connection) -> Result<String> {
    let file = ctsk10::writer(db)?;
    db.query_row("SELECT 1 WHERE ctsk11_writer() IS 1", [], |_| Ok(file))
        .map_err(|_| DENIED)
}

pub(super) fn history_enabled(db: &Connection) -> Result<bool> {
    let read = db
        .is_autocommit()
        .then(|| db.unchecked_transaction())
        .transpose()
        .map_err(db_error)?;
    verify_schema11(db)?;
    if db
        .is_readonly(rusqlite::DatabaseName::Main)
        .map_err(db_error)?
    {
        let pure: bool = db
            .query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM pragma_function_list
                     WHERE name IN ('ctsk8_writer','ctsk9_writer','ctsk10_writer','ctsk11_writer'))
                    AND ctsk9_sha256('a')=?1 AND ctsk9_slice('a',0,1)='a'",
                [sha256(b"a")],
                |r| r.get(0),
            )
            .map_err(|_| DENIED)?;
        if !pure {
            return Err(DENIED);
        }
    } else {
        writer(db)?;
    }
    drop(read);
    Ok(true)
}

// Only within the cutover window. After normal work resumes there can be
// more trials, reviews and attempts; none may become an implicit legacy row.
pub(super) fn verify_seals(db: &Connection) -> Result<()> {
    let mismatch: bool = db
        .query_row(
            "WITH attempts AS (
                SELECT owner_id,space_id,task_id,op_ref,request_digest FROM history_attempts),
             heads AS (
                SELECT h.owner_id,h.space_id,h.session_id,h.seq,r.event_id,h.mode
                FROM review_stream_head h LEFT JOIN review_stream r USING(owner_id,space_id,session_id,seq)),
             roots AS (SELECT DISTINCT owner_id,space_id,session_id,root_id FROM review_stream)
             SELECT EXISTS(SELECT 1 FROM legacy_bot_mismatch)
                 OR EXISTS(SELECT * FROM history_legacy EXCEPT SELECT * FROM attempts)
                 OR EXISTS(SELECT * FROM attempts EXCEPT SELECT * FROM history_legacy)
                 OR EXISTS(SELECT * FROM review_baseline EXCEPT SELECT * FROM heads)
                 OR EXISTS(SELECT * FROM heads EXCEPT SELECT * FROM review_baseline)
                 OR EXISTS(SELECT * FROM review_legacy_root EXCEPT SELECT * FROM roots)
                 OR EXISTS(SELECT * FROM roots EXCEPT SELECT * FROM review_legacy_root)",
            [],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if mismatch {
        return Err(DENIED);
    }
    Ok(())
}

pub(super) fn migrate(
    tx: &Transaction<'_>,
    step: &mut dyn FnMut(&str) -> Result<()>,
) -> Result<()> {
    schema::valid_header(tx, 10)?;
    ctsk10::verify_schema10(tx)?;
    writer(tx)?;
    ctsk9::idle(tx, 10, 11)?;
    for (stage, ddl) in [
        ("after_upgrade", signed!("upgrade.sql")),
        ("after_directory", signed!("directory.sql")),
        ("after_assignment", signed!("assignment.sql")),
        ("after_history", signed!("history.sql")),
        ("after_learning", signed!("learning.sql")),
    ] {
        tx.execute_batch(ddl).map_err(db_error)?;
        step(stage)?;
    }
    ctsk10::guards(tx, 11)?;
    step("after_fences")?;
    ctsk10::snapshot(tx, 10)?;
    schema::valid_header(tx, 10)?;
    definition11(tx)?;
    verify_seals(tx)?;
    step("after_schema")
}
