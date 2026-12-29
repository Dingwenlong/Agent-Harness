//! Offline schema transition. The caller holds the physical root lock,
//! controls the transaction boundary and publishes the version last.
use super::super::*;
use rusqlite::{functions::FunctionFlags, Transaction};

#[cfg(test)]
mod tests;

const CANDIDATE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/v0.2.1/ctsk9/candidate.sql"
));
const HISTORY: [&str; 5] = [
    "history_operations",
    "history_policy",
    "history_attempts",
    "history_turns",
    "history_sources",
];

fn slice(text: &str, start: i64, end: i64) -> Option<String> {
    let start = usize::try_from(start).ok()?;
    let len = usize::try_from(end).ok()?.checked_sub(start)?;
    if !(1..=4096).contains(&len) || start >= text.len() {
        return None;
    }
    // Reject both partial surrogate pairs and a truncated end offset.
    let units: Vec<_> = text.encode_utf16().skip(start).take(len).collect();
    if units.len() != len {
        return None;
    }
    String::from_utf16(&units).ok()
}

/// Only the offline migrator and explicitly enabled v9 writers use this.
/// Legacy connections must never acquire the new writer function.
pub(in crate::local_tasks::store) fn register(db: &Connection) -> Result<()> {
    db.execute_batch("PRAGMA trusted_schema=OFF;")
        .map_err(db_error)?;
    dispatch::writer(db)?;
    let safe = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_INNOCUOUS;
    db.create_scalar_function("ctsk9_writer", 0, safe, |_| Ok(1i64))
        .map_err(db_error)?;
    register_read(db)
}

pub(in crate::local_tasks::store) fn register_read(db: &Connection) -> Result<()> {
    let pure = FunctionFlags::SQLITE_UTF8
        | FunctionFlags::SQLITE_INNOCUOUS
        | FunctionFlags::SQLITE_DETERMINISTIC;
    db.create_scalar_function("ctsk9_sha256", 1, pure, |ctx| {
        Ok(ctx.get_raw(0).as_str().ok().map(|s| sha256(s.as_bytes())))
    })
    .map_err(db_error)?;
    db.create_scalar_function("ctsk9_slice", 3, pure, |ctx| {
        let (Ok(text), Ok(start), Ok(end)) = (
            ctx.get_raw(0).as_str(),
            ctx.get_raw(1).as_i64(),
            ctx.get_raw(2).as_i64(),
        ) else {
            return Ok(None);
        };
        Ok(slice(text, start, end))
    })
    .map_err(db_error)
}

// As in cloud::check, construct v8 in full *before* adding any new
// relation. dispatch::install enumerates the tables it finds.
fn reference8() -> Result<Connection> {
    let db = Connection::open_in_memory().map_err(db_error)?;
    for sql in [BASE, REVIEW, LOCAL, SESSIONS, LIFECYCLE, UNIFIED] {
        db.execute_batch(sql).map_err(db_error)?;
    }
    cloud::install(&db)?;
    cloud::install_turns(&db)?;
    events::install(&db)?;
    dispatch::install(&db)?;
    Ok(db)
}

pub(in crate::local_tasks::store) type SchemaRow = (String, String, String, Option<String>);

pub(in crate::local_tasks::store) fn schema_rows(
    db: &Connection,
) -> rusqlite::Result<Vec<SchemaRow>> {
    // Check type and owning table even for autoindexes with NULL sql.
    // As in Store::definition, only CRLF vs LF is insignificant.
    let mut stmt =
        db.prepare("SELECT type,name,tbl_name,sql FROM main.sqlite_schema ORDER BY type,name")?;
    let rows = stmt.query_map([], |r| {
        let sql: Option<String> = r.get(3)?;
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            sql.map(|s| s.replace("\r\n", "\n")),
        ))
    })?;
    rows.collect()
}

fn schema_matches(db: &Connection, reference: &Connection) -> Result<()> {
    if schema_rows(db).map_err(db_error)? != schema_rows(reference).map_err(db_error)? {
        return Err(DENIED);
    }
    Ok(())
}

pub(in crate::local_tasks::store) fn valid_header(db: &Connection, version: i64) -> Result<()> {
    let valid: bool = db
        .query_row(
            "SELECT (SELECT application_id FROM pragma_application_id)=0x4354534b
         AND (SELECT user_version FROM pragma_user_version)=?1
         AND (SELECT journal_mode FROM pragma_journal_mode)='wal'
         AND (SELECT foreign_keys FROM pragma_foreign_keys)=1
         AND (SELECT recursive_triggers FROM pragma_recursive_triggers)=1
         AND (SELECT synchronous FROM pragma_synchronous)=2
         AND (SELECT trusted_schema FROM pragma_trusted_schema)=0
         AND NOT EXISTS(SELECT 1 FROM temp.sqlite_schema)
         AND NOT EXISTS(SELECT 1 FROM pragma_database_list WHERE name NOT IN ('main','temp'))",
            [version],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if !valid {
        return Err(DENIED);
    }
    Ok(())
}

pub(in crate::local_tasks::store) fn verify(
    db: &Connection,
    owner: &str,
    version: i64,
) -> Result<()> {
    if !valid_id(owner) || !matches!(version, 8 | 9 | 10 | 11) {
        return Err(DENIED);
    }
    valid_header(db, version)?;
    match version {
        8 => schema_matches(db, &reference8()?)?,
        9 => verify_schema9(db)?,
        10 => ctsk10::verify_schema10(db)?,
        11 => ctsk11::verify_schema11(db)?,
        _ => return Err(DENIED),
    }
    let ok: bool = db
        .query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)
            AND (SELECT integrity_check FROM pragma_integrity_check LIMIT 1)='ok'
            AND NOT EXISTS(SELECT 1 FROM event_outbox WHERE destination<>'local')",
            [],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if !ok {
        return Err(DENIED);
    }
    cloud::check_owners(db, owner, version)?;
    home(db, owner)?;
    sessions::check_bindings(db, owner)?;
    dispatch::check(db, owner)?;
    events::check(db, owner)?;
    if matches!(version, 9 | 10 | 11) {
        // The imported CTPA owner is read-only and can never hold new rights.
        let foreign: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM history_operations WHERE owner_id<>?1)",
                [owner],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        if foreign {
            return Err(DENIED);
        }
    }
    if matches!(version, 10 | 11) {
        ctsk10::check(db, owner)?;
    }
    if version == 11 {
        ctsk11::check(db, owner)?;
    }
    Ok(())
}

/// Cache only definitions generated by our own migrations. Every opened
/// database must independently match the entire reference in its snapshot.
pub(in crate::local_tasks::store) fn verify_schema9(db: &Connection) -> Result<()> {
    static EXPECTED: std::sync::OnceLock<Vec<SchemaRow>> = std::sync::OnceLock::new();
    if EXPECTED.get().is_none() {
        let reference = reference8()?;
        let plan = Plan::from_reference(&reference)?;
        plan.apply(&reference, &mut |_| Ok(()))?;
        let _ = EXPECTED.set(schema_rows(&reference).map_err(db_error)?);
    }
    if &schema_rows(db).map_err(db_error)? != EXPECTED.get().ok_or(DENIED)? {
        return Err(DENIED);
    }
    Ok(())
}

struct Plan {
    parent: String,
    child: String,
    dependents: Vec<String>,
    guards: String,
}

impl Plan {
    // All executable SQL and interpolated object names come exclusively from
    // the freshly built reference connection, never the profile under review.
    fn from_reference(reference: &Connection) -> Result<Self> {
        let table = |name: &str| -> Result<String> {
            reference
                .query_row(
                    "SELECT sql FROM sqlite_schema WHERE type='table' AND name=?",
                    [name],
                    |r| r.get(0),
                )
                .map_err(db_error)
        };
        let parent = table("personal_inference")?;
        let child = table("api_rounds")?;
        const OLD: &str = "json_extract(scope_json,'$.privacy_mode') IS 'local_only'";
        const NEW: &str = "coalesce(json_extract(scope_json,'$.privacy_mode') IN ('local_only','conversation_reuse_v1'),0)";
        if parent.matches(OLD).count() != 1
            || !parent.starts_with("CREATE TABLE personal_inference ")
            || !child.starts_with("CREATE TABLE api_rounds(")
            || child.matches("REFERENCES personal_inference(").count() != 1
        {
            return Err(DENIED);
        }
        let parent = parent.replace(OLD, NEW).replacen(
            "CREATE TABLE personal_inference ",
            "CREATE TABLE next_inference ",
            1,
        );
        let child = child
            .replacen("CREATE TABLE api_rounds(", "CREATE TABLE next_rounds(", 1)
            .replace(
                "REFERENCES personal_inference(",
                "REFERENCES next_inference(",
            );
        let mut stmt = reference
            .prepare(
                "SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL AND
             (name='personal_text_transition' OR
             (type IN ('index','trigger') AND tbl_name IN ('personal_inference','api_rounds')))
             ORDER BY rowid",
            )
            .map_err(db_error)?;
        let dependents = stmt
            .query_map([], |row| row.get(0))
            .map_err(db_error)?
            .collect::<rusqlite::Result<Vec<String>>>()
            .map_err(db_error)?;
        let mut tables = reference
            .prepare(
                "SELECT name FROM pragma_table_list WHERE schema='main' AND type='table'
             AND name NOT GLOB 'sqlite_*' ORDER BY name",
            )
            .map_err(db_error)?;
        let mut guards = String::new();
        for table in tables
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(db_error)?
        {
            add_guards(&mut guards, &table.map_err(db_error)?, false)?;
        }
        for name in HISTORY {
            add_guards(&mut guards, name, true)?;
        }
        Ok(Self {
            parent,
            child,
            dependents,
            guards,
        })
    }

    fn apply(&self, db: &Connection, step: &mut dyn FnMut(&str) -> Result<()>) -> Result<()> {
        db.execute_batch(&self.parent).map_err(db_error)?;
        db.execute_batch(&self.child).map_err(db_error)?;
        step("after_create")?;
        for (source, dest, phase) in [
            ("personal_inference", "next_inference", "after_copy_parent"),
            ("api_rounds", "next_rounds", "after_copy_child"),
        ] {
            // Both tables have only stored columns. Preserve hidden rowid for
            // same-millisecond ordering and compare both directions before drop.
            let columns = if source == "personal_inference" {
                "owner_id,space_id,task_id,config_revision,request_digest,model,scope_json,created_at_ms,status,finished_at_ms,answer,error_code"
            } else {
                "owner_id,space_id,task_id,round,request_hash,state,usage"
            };
            db.execute_batch(&format!(
                "INSERT INTO {dest}(rowid,{columns}) SELECT rowid,* FROM {source}"
            ))
            .map_err(db_error)?;
            let diff: bool = db
                .query_row(
                    &format!(
                "SELECT EXISTS(SELECT rowid,* FROM {source} EXCEPT SELECT rowid,* FROM {dest})
                     OR EXISTS(SELECT rowid,* FROM {dest} EXCEPT SELECT rowid,* FROM {source})"
            ),
                    [],
                    |r| r.get(0),
                )
                .map_err(db_error)?;
            if diff {
                return Err(DENIED);
            }
            step(phase)?;
        }
        db.execute_batch(
            "DROP TRIGGER personal_text_transition;
             DROP TABLE api_rounds;
             DROP TABLE personal_inference;
             ALTER TABLE next_inference RENAME TO personal_inference;
             ALTER TABLE next_rounds RENAME TO api_rounds;",
        )
        .map_err(db_error)?;
        for ddl in &self.dependents {
            db.execute_batch(ddl).map_err(db_error)?;
        }
        db.execute_batch(CANDIDATE).map_err(db_error)?;
        db.execute_batch(&self.guards).map_err(db_error)?;
        if db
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
}

// Whitespace matches the isolated reference in docs/v0.2.1/ctsk9/candidate.py.
fn add_guards(sql: &mut String, table: &str, history: bool) -> Result<()> {
    if !table
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(DENIED);
    }
    for op in ["INSERT", "UPDATE", "DELETE"] {
        sql.push_str(&format!(
            "CREATE TRIGGER writer9_{table}_{op} BEFORE {op} ON {table}
                WHEN ctsk9_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;\n"
        ));
    }
    if history {
        for op in ["UPDATE", "DELETE"] {
            sql.push_str(&format!(
                "CREATE TRIGGER locked_{table}_{op} BEFORE {op} ON {table}
                    BEGIN SELECT RAISE(ABORT,'immutable history record'); END;\n"
            ));
        }
    }
    Ok(())
}

pub(in crate::local_tasks::store) fn migrate(
    tx: &Transaction<'_>,
    step: &mut dyn FnMut(&str) -> Result<()>,
) -> Result<()> {
    valid_header(tx, 8)?;
    if tx.is_autocommit()
        || !tx
            .query_row(
                "SELECT ctsk8_writer() IS 1 AND ctsk9_writer() IS 1",
                [],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
    {
        return Err(DENIED);
    }
    let reference = reference8()?;
    schema_matches(tx, &reference)?;
    let plan = Plan::from_reference(&reference)?;
    plan.apply(tx, step)?;
    plan.apply(&reference, &mut |_| Ok(()))?;
    schema_matches(tx, &reference)
}
