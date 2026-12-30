//! CTSK owns both local execution and model attempts. CTPA can be copied
//! exactly once from a pinned, read-only snapshot. Legacy IDs are never
//! rewritten: hashes, evidence and unconsumed approvals refer to those IDs.
use super::*;
const DDL: &str = include_str!("model.sql");
const TRIGGERS: &str = include_str!("model_triggers.sql");
const RULE: &str = "ERR_PROJECT_RULE";
pub(super) fn install(db: &Connection) -> Result<()> {
    db.execute_batch(DDL)
        .and_then(|_| db.execute_batch(TRIGGERS))
        .map_err(db_error)
}
pub(super) fn install_turns(db: &Connection) -> Result<()> {
    for ddl in [memory::DDL, learn::DDL, calls::DDL] {
        db.execute_batch(ddl).map_err(db_error)?;
    }
    // Keep CTSK 5 byte-for-byte recognizable. Only the new contract admits a
    // multi-request reservation, and only on a direct API route.
    let (old, _) = TRIGGERS
        .split_once("CREATE TRIGGER personal_text_fixed")
        .ok_or(DENIED)?;
    let next=old.replace("json_extract(t.budget_json,'$.max_model_attempts')=1",
        "(json_extract(t.budget_json,'$.max_model_attempts')=1 OR
         (json_extract(t.budget_json,'$.max_model_attempts')=6 AND length(json_extract(t.budget_json,'$.project_permit'))=64))");
    if old == next {
        return Err(DENIED);
    }
    db.execute_batch("DROP TRIGGER personal_text_admit;")
        .and_then(|_| db.execute_batch(&next))
        .and_then(|_| db.execute_batch("PRAGMA user_version=6;"))
        .map_err(db_error)
}
pub(super) fn check_owners(db: &Connection, owner: &str, version: i64) -> Result<()> {
    // The only exception is the *one* verified, read/settlement-only legacy
    // space. It never enters local_spaces or a new model grant.
    let sql = if version >= 5 {
        "SELECT NOT EXISTS(SELECT 1 FROM model_origin WHERE owner_id<>?1)
         AND NOT EXISTS(SELECT 1 FROM spaces s WHERE s.owner_id<>?1 AND NOT EXISTS(
           SELECT 1 FROM model_origin b WHERE b.owner_id=?1 AND s.owner_id=b.profile_id
             AND s.space_id=b.legacy_space AND s.operation_id=b.init_id))"
    } else {
        "SELECT NOT EXISTS(SELECT 1 FROM spaces WHERE owner_id<>?1)"
    };
    if db
        .query_row(sql, [owner], |r| r.get::<_, bool>(0))
        .map_err(db_error)?
    {
        Ok(())
    } else {
        Err(DENIED)
    }
}
pub fn target(
    db: &Connection,
    owner: &str,
    space: Option<&str>,
    id: Option<&str>,
) -> Result<(String, String)> {
    let (space, sid) = match (space, id) {
        (None, None) => {
            let s = home(db, owner)?;
            let id = session(owner, &s);
            (s, id)
        }
        (Some(s), Some(i)) if valid_id(s) && valid_id(i) => (s.into(), i.into()),
        _ => return Err(DENIED),
    };
    sessions::head(db, owner, &space, &sid)?;
    Ok((space, sid))
}
pub fn permit(db: &Connection, owner: &str, space: &str, id: &str) -> Result<String> {
    transition::enabled(db, owner, space)?;
    let (_, generation) = transition::gate(db, owner, space)?;
    sessions::head(db, owner, space, id)?;
    let (revision, profile) = context::profile(db, owner, space)?;
    if profile.no_model || !profile.required.is_empty() {
        return Err(RULE);
    }
    Ok(digest(&(owner, space, id, revision, generation)))
}
pub fn allowed(
    db: &Connection,
    owner: &str,
    space: &str,
    id: &str,
    expected: &str,
) -> Result<bool> {
    if permit(db, owner, space, id)? != expected {
        return Err(STALE);
    }
    db.query_row("SELECT EXISTS(SELECT 1 FROM model_access a JOIN sessions s USING(owner_id,space_id,session_id)
       JOIN spaces w USING(owner_id,space_id)
       WHERE a.owner_id=? AND a.space_id=? AND a.session_id=? AND a.permit=?
         AND w.privacy_mode='sync_to_platform' AND s.privacy_mode=w.privacy_mode
         AND json_extract(s.scope_json,'$.privacy_mode')=s.privacy_mode)",
        [owner,space,id,expected],|r|r.get(0)).map_err(db_error)
}
/// Called only after the paired native host has explicitly approved this
/// project/session. No historical source, file, message or result is updated.
pub fn grant(
    db: &mut Connection,
    owner: &str,
    space: &str,
    id: &str,
    expected: &str,
) -> Result<()> {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let history_enabled = history::enabled(&tx)?;
    if permit(&tx, owner, space, id)? != expected {
        return Err(STALE);
    }
    if allowed(&tx, owner, space, id, expected)? {
        return Ok(());
    }
    // A regrant does not inherit either direction of a history permission.
    // A first opt-in has no previous permit to revoke.
    if history_enabled && tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM model_access WHERE owner_id=? AND space_id=? AND session_id=? AND permit<>?)",
        [owner,space,id,expected],|r|r.get::<_,bool>(0)).map_err(db_error)? {
        history::revoke_session(&tx,owner,space,id)?;
    }
    // Regranting the same project does not re-authorize an old preference
    // or skill projection. The grant and the revocation are one transaction.
    memory::reset_grants(&tx, owner, space, id)?;
    tx.execute(
        "UPDATE spaces SET privacy_mode='sync_to_platform' WHERE owner_id=? AND space_id=?",
        [owner, space],
    )
    .map_err(db_error)?;
    tx.execute("UPDATE sessions SET privacy_mode='sync_to_platform', scope_json=json_set(scope_json,'$.privacy_mode','sync_to_platform') WHERE owner_id=? AND space_id=? AND session_id=?",[owner,space,id]).map_err(db_error)?;
    tx.execute("INSERT INTO model_access VALUES(?,?,?,?) ON CONFLICT(owner_id,space_id,session_id) DO UPDATE SET permit=excluded.permit WHERE permit<>excluded.permit",
        [owner,space,id,expected]).map_err(db_error)?;
    if !allowed(&tx, owner, space, id, expected)? {
        return Err(DENIED);
    }
    event(
        &tx,
        owner,
        space,
        None,
        &format!(
            "model.access.{expected}.{}",
            tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r
                .get::<_, String>(0))
                .map_err(db_error)?
        ),
        json!({"session_id":id}),
    )?;
    tx.commit().map_err(db_error)
}

pub(super) fn version(db: &Connection) -> Result<i64> {
    db.query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(db_error)
}

fn check(db: &Connection, owner: &str) -> Result<()> {
    match version(db)? {
        v @ (9 | 10 | 11) => return ctsk9::schema::verify(db, owner, v),
        8 => {}
        _ => return Err(DENIED),
    }
    let reference = Connection::open_in_memory().map_err(db_error)?;
    for sql in [BASE, REVIEW, LOCAL, SESSIONS, LIFECYCLE, UNIFIED] {
        reference.execute_batch(sql).map_err(db_error)?;
    }
    install(&reference)?;
    install_turns(&reference)?;
    events::install(&reference)?;
    dispatch::install(&reference)?;
    if definition(db).map_err(db_error)? != definition(&reference).map_err(db_error)?
        || !db
            .query_row(
                "SELECT (SELECT application_id FROM pragma_application_id)=0x4354534b
          AND (SELECT user_version FROM pragma_user_version)=8
          AND (SELECT journal_mode FROM pragma_journal_mode)='wal'
          AND (SELECT foreign_keys FROM pragma_foreign_keys)=1
          AND (SELECT synchronous FROM pragma_synchronous)=2
          AND (SELECT recursive_triggers FROM pragma_recursive_triggers)=1
          AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)
          AND NOT EXISTS(SELECT 1 FROM event_outbox WHERE destination<>'local')
          AND (SELECT integrity_check FROM pragma_integrity_check LIMIT 1)='ok'",
                [],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
    {
        return Err(DENIED);
    }
    check_owners(db, owner, 8)?;
    dispatch::check(db, owner)?;
    events::check(db, owner)?;
    home(db, owner)?;
    sessions::check_bindings(db, owner)
}

pub fn connection(path: &Path, owner: &str) -> Result<Connection> {
    connect(path, owner, &[8, 9, 10, 11])
}

pub fn connection_pre_learning(path: &Path, owner: &str) -> Result<Connection> {
    connect(path, owner, &[8, 9, 10])
}

pub fn connection_pre_bots(path: &Path, owner: &str) -> Result<Connection> {
    connect(path, owner, &[8, 9])
}

// Kept as a separate compatibility entry point for the original reader.
pub fn connection_v8(path: &Path, owner: &str) -> Result<Connection> {
    connect(path, owner, &[8])
}

fn connect(path: &Path, owner: &str, supported: &[i64]) -> Result<Connection> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(db_error)?;
    db.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;
        PRAGMA recursive_triggers=ON; PRAGMA synchronous=FULL; PRAGMA temp_store=MEMORY;",
    )
    .map_err(db_error)?;
    let tx = db.unchecked_transaction().map_err(db_error)?;
    let current = version(&tx)?;
    if !supported.contains(&current) {
        return Err(DENIED);
    }
    check(&tx, owner)?;
    match current {
        8 => dispatch::writer(&tx)?,
        9 => ctsk9::schema::register(&tx)?,
        10 => ctsk10::register(&tx)?,
        11 => ctsk11::register(&tx)?,
        _ => return Err(DENIED),
    }
    tx.commit().map_err(db_error)?;
    Ok(db)
}

pub struct Binding<'a> {
    pub owner: &'a str,
    pub profile: &'a str,
    pub init: &'a str,
    pub file: &'a str,
    pub old: Option<&'a str>,
}
impl Binding<'_> {
    /// Hold the exact model binding and all source reads in one read-only WAL
    /// snapshot. The reader registers no writer functions.
    pub fn snapshot<R>(
        &self,
        path: &Path,
        read: impl FnOnce(&Connection) -> Result<R>,
    ) -> Result<R> {
        events::Reader::open(path)?.snapshot(|tx, pinned| {
            check_owners(tx, self.owner, pinned)?;
            if !self.bound(tx)? {
                return Err(DENIED);
            }
            read(tx)
        })
    }
    /// Authorization and discovery are deliberately separate. Recheck the
    /// binding in the final WAL view before comparing any approved prompts.
    pub fn method_snapshot<R>(
        &self,
        path: &Path,
        space: &str,
        hooks: Option<&gateway::ReaderBindings>,
        read: impl FnOnce(&Connection) -> Result<R>,
    ) -> Result<R> {
        let Some(hooks) = hooks else {
            return self.snapshot(path, read);
        };
        let reader = events::Reader::open(path)?;
        let verify = |tx: &Connection, pinned| {
            check_owners(tx, self.owner, pinned)?;
            if !self.bound(tx)? {
                return Err(DENIED);
            }
            Ok(())
        };
        reader.snapshot(verify)?;
        hooks.bind(reader.connection())?;
        let _resources = memory::prepare_evidence(reader.connection(), self.owner, space)?;
        reader.snapshot(|tx, pinned| {
            verify(tx, pinned)?;
            read(tx)
        })
    }
    pub fn bound(&self, db: &Connection) -> Result<bool> {
        let existing:Option<bool>=db.query_row("SELECT owner_id=? AND profile_id=? AND init_id=? AND target_file=? AND old_file IS ? FROM model_origin WHERE singleton=1",
            params![self.owner,self.profile,self.init,self.file,self.old],|r|r.get(0)).optional().map_err(db_error)?;
        match existing {
            Some(false) => Err(DENIED),
            other => Ok(other.is_some()),
        }
    }
    /// Caller holds the DPAPI vault writer lock and pins both physical files.
    /// No writable ATTACH, no two-database commit and no clearing the source.
    pub fn migrate(&self, dst: &mut Connection, legacy: Option<&Connection>) -> Result<()> {
        let tx = dst
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        check(&tx, self.owner)?;
        if self.bound(&tx)? {
            return Ok(());
        }
        if legacy.is_some() != self.old.is_some()
            || !valid_id(self.owner)
            || !valid_id(self.profile)
            || self.file.is_empty()
            || self.init.is_empty()
        {
            return Err(DENIED);
        }
        let mut legacy_space = None;
        let mut legacy_session = None;
        if let Some(src) = legacy {
            if self.owner == self.profile
                || src.is_autocommit()
                || !src
                    .is_readonly(rusqlite::DatabaseName::Main)
                    .map_err(db_error)?
            {
                return Err(DENIED);
            }
            let (space,sid,version):(String,String,i64)=src.query_row("SELECT space_id,session_id,
                (SELECT user_version FROM pragma_user_version) FROM personal_home WHERE singleton=1 AND owner_id=? AND init_operation_id=?
                AND (SELECT application_id FROM pragma_application_id)=1129599041
                AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)
                AND (SELECT count(*) FROM spaces)=1 AND (SELECT count(*) FROM sessions)=1",
                [self.profile,self.init],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(db_error)?;
            if !matches!(version, 4 | 5) {
                return Err(DENIED);
            }
            // Historical roots may be terminal or revoked. Only suspend the
            // new-root admission triggers for the duration of this transaction.
            // check() above verified every definition against the compiled
            // schema. Preserve the exact SQL; trigger DDL rolls back with rows.
            let mut restore = Vec::new();
            for name in [
                "personal_text_admit",
                "personal_inference_admit",
                "gate_new_task",
                "gate_new_step",
            ] {
                restore.push(
                    tx.query_row(
                        "SELECT sql FROM sqlite_schema WHERE type='trigger' AND name=?",
                        [name],
                        |r| r.get::<_, String>(0),
                    )
                    .map_err(db_error)?,
                );
                tx.execute_batch(&format!("DROP TRIGGER {name};"))
                    .map_err(db_error)?;
            }
            tx.execute_batch("PRAGMA defer_foreign_keys=ON;")
                .map_err(db_error)?;
            for table in [
                "spaces",
                "sessions",
                "messages",
                "tasks",
                "personal_text",
                "personal_inference",
                "tool_journal",
                "approvals",
                "deliverables",
                "audit_logs",
                "event_outbox",
                "context_compactions",
                "feedback_events",
                "evidence_candidates",
                "memories",
                "session_summaries",
                "skills",
            ] {
                if table == "personal_inference" && version == 4 {
                    continue;
                }
                copy(src, &tx, table)?;
            }
            for sql in restore {
                tx.execute_batch(&sql).map_err(db_error)?;
            }
            tx.execute(
                "UPDATE submission_gates SET enabled=0 WHERE owner_id=? AND space_id=?",
                [self.profile, &space],
            )
            .map_err(db_error)?;
            legacy_space = Some(space);
            legacy_session = Some(sid);
        }
        tx.execute(
            "INSERT INTO model_origin VALUES(1,?,?,?,?,?,?,?)",
            params![
                self.owner,
                self.profile,
                self.init,
                self.old,
                self.file,
                legacy_space,
                legacy_session
            ],
        )
        .map_err(db_error)?;
        check(&tx, self.owner)?;
        if !self.bound(&tx)? {
            return Err(DENIED);
        }
        tx.commit().map_err(db_error)
    }
}

fn copy(src: &Connection, dst: &Connection, table: &str) -> Result<()> {
    let mut select = src
        .prepare(&format!("SELECT * FROM {table}"))
        .map_err(db_error)?;
    let n = select.column_count();
    let args = vec!["?"; n].join(",");
    let mut write = dst
        .prepare(&format!("INSERT INTO {table} VALUES({args})"))
        .map_err(db_error)?;
    let mut rows = select.query([]).map_err(db_error)?;
    while let Some(row) = rows.next().map_err(db_error)? {
        let values = (0..n)
            .map(|i| row.get::<_, rusqlite::types::Value>(i))
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_error)?;
        if write
            .execute(rusqlite::params_from_iter(values))
            .map_err(db_error)?
            != 1
        {
            return Err(DENIED);
        }
    }
    Ok(())
}
