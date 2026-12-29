//! Project-scoped offline task ledger. Nothing here opens Studio or the
//! personal model vault. Credentials and filesystem paths are not task data.
use super::{criterion, digest, json, sha256, Draft, Executors, Result, Value};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use std::path::Path;

pub mod bots;
pub mod calls;
pub mod center;
pub mod checklist;
pub mod cloud;
pub mod console;
pub mod context;
pub mod conversation;
pub mod ctsk10;
pub mod ctsk11;
pub mod ctsk9;
pub mod dispatch;
pub mod events;
pub mod gateway;
pub mod history;
pub mod learn;
mod lifecycle;
pub mod memory;
mod outcomes;
mod plans;
mod projections;
mod record;
mod transition;
mod workers;
pub use lifecycle::Control;
const LIFECYCLE: &str = include_str!("store/lifecycle.sql");
const UNIFIED: &str = concat!(
    include_str!("store/context.sql"),
    "\n",
    include_str!("store/outcomes.sql"),
    "\n",
    include_str!("store/transition.sql"),
    "\n",
    include_str!("store/projections.sql"),
    "\n",
    "PRAGMA user_version=4;"
);
mod sessions;
pub use sessions::SessionWrite;
const SESSIONS: &str = include_str!("store/sessions.sql");
#[cfg(test)]
mod tests;

const BASE: &str = include_str!("../../migrations/001-base.sql");
const REVIEW: &str = include_str!("../../migrations/002-review.sql");
const LOCAL: &str = include_str!("store/tasks.sql");
const DENIED: &str = "ERR_SCOPE_INVALID";
const INVALID: &str = "ERR_INVALID_REQUEST";
const CONFLICT: &str = "ERR_IDEMPOTENCY_CONFLICT";
const STALE: &str = "ERR_APPROVAL_STALE";
const UNAVAILABLE: &str = "ERR_STORAGE_UNAVAILABLE";

fn db_error(_: rusqlite::Error) -> &'static str {
    UNAVAILABLE
}

fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn scope(owner: &str, space: &str, refs: Value) -> Value {
    json!({"owner_id":owner,"source_spaces":[space],"source_refs":refs,
        "privacy_mode":"local_only","policy_revision":1})
}

fn event(
    db: &Connection,
    owner: &str,
    space: &str,
    task: Option<&str>,
    kind: &str,
    data: Value,
) -> Result<()> {
    let id = if matches!(kind, "plan.saved" | "dispatch.hold" | "dispatch.release") {
        digest(&(owner, space, kind, &data))
    } else {
        digest(&(owner, space, task, kind))
    };
    let body = data.to_string();
    let local = scope(owner, space, json!([])).to_string();
    db.execute("INSERT INTO audit_logs(owner_id,space_id,audit_id,task_id,event_type,payload_json,privacy_mode,scope_json)
                VALUES(?1,?2,?3,?4,?5,?6,'local_only',?7)",
                params![owner,space,id,task,kind,body,local]).map_err(db_error)?;
    db.execute("INSERT INTO event_outbox(owner_id,space_id,event_id,event_type,payload_json,privacy_mode,scope_json,destination,audience)
                VALUES(?1,?2,?3,?4,?5,'local_only',?6,'local','task_center')",
                params![owner,space,id,kind,body,local]).map_err(db_error)?;
    Ok(())
}

// Independent of the visible project label and of the list ordering.
fn project_id(owner: &str) -> String {
    digest(&("task_space_v1", owner, "home"))[..32].to_owned()
}

fn session(owner: &str, space: &str) -> String {
    digest(&("task_space_v1", owner, space, "session"))[..32].to_owned()
}

fn insert_project(db: &Connection, owner: &str, id: &str, name: &str) -> Result<()> {
    db.execute(
        "INSERT INTO spaces(owner_id,space_id,privacy_mode,manifest_json,operation_id,origin_device_id,profile_revision)
         VALUES(?1,?2,'local_only',?3,?2,?4,1)",
        params![owner,id,json!({"name":name,"default_task_mode":"work"}).to_string(),digest(&(owner,"device"))],
    ).map_err(db_error)?;
    db.execute(
        "INSERT INTO sessions(owner_id,space_id,session_id,privacy_mode,scope_json)
         VALUES(?1,?2,?3,'local_only',?4)",
        params![
            owner,
            id,
            session(owner, id),
            scope(owner, id, json!([])).to_string()
        ],
    )
    .map_err(db_error)?;
    event(db, owner, id, None, "space.created", json!({"revision":1}))
}

fn home(db: &Connection, owner: &str) -> Result<String> {
    let id = project_id(owner);
    db.query_row(
        "SELECT h.space_id FROM personal_home h JOIN local_spaces s USING(owner_id,space_id,session_id)
         WHERE h.singleton=1 AND h.owner_id=?1 AND h.space_id=?2 AND h.session_id=?3
           AND h.init_operation_id=?2 AND s.operation_id=h.init_operation_id",
        params![owner,id,session(owner,&id)], |r| r.get(0)
    ).optional().map_err(db_error)?.ok_or(DENIED)
}

fn definition(db: &Connection) -> rusqlite::Result<Vec<(String, Option<String>)>> {
    let mut stmt = db.prepare("SELECT name,sql FROM main.sqlite_schema ORDER BY type,name")?;
    // SQLite preserves the line endings of each migration in sqlite_schema.
    // Compare both sides with LF, without rewriting the stored DDL or changing
    // object names, NULL definitions, SQL tokens or any other whitespace.
    let rows = stmt.query_map([], |r| {
        let sql: Option<String> = r.get(1)?;
        Ok((r.get(0)?, sql.map(|s| s.replace("\r\n", "\n"))))
    })?;
    rows.collect()
}

fn initialize(db: &mut Connection, owner: &str) -> Result<()> {
    // Keep the baseline DDL and the owner binding inside a single commit.
    // Do not touch an existing, unidentified database even on a creation retry.
    let ddl = BASE
        .split_once("BEGIN IMMEDIATE;")
        .and_then(|(_, s)| s.rsplit_once("COMMIT;"))
        .map(|(body, _)| body)
        .ok_or(UNAVAILABLE)?;
    db.execute_batch("PRAGMA journal_mode=WAL;")
        .map_err(db_error)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    if tx
        .query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema)", [], |r| {
            r.get::<_, bool>(0)
        })
        .map_err(db_error)?
    {
        return Err(DENIED);
    }
    for sql in [ddl, REVIEW, LOCAL] {
        tx.execute_batch(sql).map_err(db_error)?;
    }
    let id = project_id(owner);
    insert_project(&tx, owner, &id, "个人项目")?;
    tx.execute(
        "INSERT INTO personal_home VALUES(1,?1,?2,?3,?2)",
        params![owner, id, session(owner, &id)],
    )
    .map_err(db_error)?;
    tx.commit().map_err(db_error)
}

#[derive(Clone, Copy, PartialEq)]
enum OpenMode {
    Initialize,
    Upgrade,
    ExistingV8,
    ExistingV9,
    ExistingV10,
    ExistingV11,
}

pub struct Store {
    authority: Option<super::authority::ExecutionAuthority>,
    db: Connection,
    owner: String,
    loop_ref: Option<String>,
    active: Option<plans::Run>,
    workers: workers::Pool,
    executors: Executors,
}

impl Store {
    pub fn bind_authority(&mut self, caller: super::authority::ExecutionAuthority) {
        self.authority = Some(caller);
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }
    #[cfg(test)]
    fn open(path: &Path, owner: &str, create: bool) -> Result<Self> {
        Self::open_with(path, owner, create, super::test_executors())
    }

    pub fn open_with(path: &Path, owner: &str, create: bool, executors: Executors) -> Result<Self> {
        Self::open_mode(
            path,
            owner,
            if create {
                OpenMode::Initialize
            } else {
                OpenMode::Upgrade
            },
            executors,
        )
    }

    pub fn existing_v8(path: &Path, owner: &str, executors: Executors) -> Result<Self> {
        Self::existing_version(path, owner, executors, &[8])
    }

    /// Original 8/9 maintenance cannot take ownership of a newer ledger.
    pub fn existing_pre_bots(path: &Path, owner: &str, executors: Executors) -> Result<Self> {
        Self::existing_version(path, owner, executors, &[8, 9])
    }

    pub fn existing_pre_learning(path: &Path, owner: &str, executors: Executors) -> Result<Self> {
        Self::existing_version(path, owner, executors, &[8, 9, 10])
    }

    /// No CREATE or ALTER. The runtime already holds the physical owner lock.
    pub fn existing(path: &Path, owner: &str, executors: Executors) -> Result<Self> {
        Self::existing_version(path, owner, executors, &[8, 9, 10, 11])
    }

    fn existing_version(
        path: &Path,
        owner: &str,
        executors: Executors,
        supported: &[i64],
    ) -> Result<Self> {
        // Reject incompatible headers on a read-only handle before an
        // immediate transaction can attempt recovery. Check again under lock.
        let reader = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(db_error)?;
        reader
            .execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")
            .map_err(db_error)?;
        let version: i64 = reader
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(db_error)?;
        if !supported.contains(&version) {
            return Err("schema_incompatible");
        }
        let mode = match version {
            8 => OpenMode::ExistingV8,
            9 => OpenMode::ExistingV9,
            10 => OpenMode::ExistingV10,
            11 => OpenMode::ExistingV11,
            _ => return Err("schema_incompatible"),
        };
        let valid:bool=reader.query_row("SELECT (SELECT application_id FROM pragma_application_id)=0x4354534b AND (SELECT journal_mode FROM pragma_journal_mode)='wal'",[],|r|r.get(0)).map_err(db_error)?;
        if !valid {
            return Err(DENIED);
        }
        drop(reader);
        Self::open_mode(path, owner, mode, executors)
    }

    pub fn verify_model_file(&self, file: &str) -> Result<()> {
        ctsk9::verify_model_file(&self.db, &self.owner, file)
    }

    pub fn schema_version(&self) -> Result<i64> {
        self.db
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(db_error)
    }

    #[cfg(test)]
    fn upgrade_test_v9(&mut self) -> Result<()> {
        ctsk9::schema::register(&self.db)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        ctsk9::schema::verify(&tx, &self.owner, 8)?;
        ctsk9::schema::migrate(&tx, &mut |_| Ok(()))?;
        tx.execute_batch("PRAGMA user_version=9")
            .map_err(db_error)?;
        ctsk9::schema::verify(&tx, &self.owner, 9)?;
        tx.commit().map_err(db_error)
    }

    #[cfg(test)]
    fn upgrade_test_v10(&mut self) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        ctsk9::schema::verify(&tx, &self.owner, 9)?;
        ctsk10::register(&tx)?;
        ctsk10::migrate(&tx, &mut |_| Ok(()))?;
        tx.execute_batch("PRAGMA user_version=10")
            .map_err(db_error)?;
        ctsk9::schema::verify(&tx, &self.owner, 10)?;
        tx.commit().map_err(db_error)
    }

    #[cfg(test)]
    fn upgrade_test_v11(&mut self) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        ctsk9::schema::verify(&tx, &self.owner, 10)?;
        ctsk11::register(&tx)?;
        ctsk11::migrate(&tx, &mut |_| Ok(()))?;
        tx.execute_batch("PRAGMA user_version=11")
            .map_err(db_error)?;
        ctsk9::schema::verify(&tx, &self.owner, 11)?;
        tx.commit().map_err(db_error)
    }

    pub fn resume_verified_desktop(&mut self) -> Result<()> {
        learn::recover(&mut self.db, &self.owner)
    }

    pub fn finish_initialization(self) -> Result<()> {
        let (busy, total, done): (i64, i64, i64) = self
            .db
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .map_err(db_error)?;
        if busy != 0 || total != done || total < 0 {
            return Err(UNAVAILABLE);
        }
        self.db.close().map_err(|_| UNAVAILABLE)
    }

    fn open_mode(path: &Path, owner: &str, mode: OpenMode, executors: Executors) -> Result<Self> {
        let create = mode == OpenMode::Initialize;
        if !valid_id(owner) {
            return Err(DENIED);
        }
        let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        if create {
            flags |= OpenFlags::SQLITE_OPEN_CREATE;
        }
        let mut db = Connection::open_with_flags(path, flags).map_err(db_error)?;
        db.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;
             PRAGMA synchronous=FULL; PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;",
        )
        .map_err(db_error)?;
        // Never upgrade a legacy writer's capabilities. Even if a
        // migration is committed while waiting for this transaction, the
        // locked check must match the independently observed header.
        if matches!(mode, OpenMode::ExistingV9 | OpenMode::ExistingV10 | OpenMode::ExistingV11) {
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db_error)?;
            if mode == OpenMode::ExistingV11 {
                ctsk9::schema::verify(&tx, owner, 11)?;
                ctsk11::register(&tx)?;
            } else if mode == OpenMode::ExistingV10 {
                ctsk9::schema::verify(&tx, owner, 10)?;
                ctsk10::register(&tx)?;
            } else {
                ctsk9::schema::verify(&tx, owner, 9)?;
                ctsk9::schema::register(&tx)?;
            }
            tx.commit().map_err(db_error)?;
            return Ok(Self::from_verified(db, owner, executors));
        }
        dispatch::writer(&db)?;
        let empty: bool = db.query_row(
            "SELECT (SELECT application_id FROM pragma_application_id)=0
             AND (SELECT user_version FROM pragma_user_version)=0 AND NOT EXISTS(SELECT 1 FROM sqlite_schema)",
            [], |r| r.get(0),
        ).map_err(db_error)?;
        if empty && create {
            initialize(&mut db, owner)?;
        }
        let reference = Connection::open_in_memory().map_err(db_error)?;
        for sql in [BASE, REVIEW, LOCAL] {
            reference.execute_batch(sql).map_err(db_error)?;
        }
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let version: i64 = tx
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(db_error)?;
        if mode == OpenMode::ExistingV8 && version != 8 {
            return Err("schema_incompatible");
        }
        if matches!(version, 2..=8) {
            reference.execute_batch(SESSIONS).map_err(db_error)?;
        } else if version != 1 {
            return Err(DENIED);
        }
        if version >= 3 {
            reference.execute_batch(LIFECYCLE).map_err(db_error)?;
        }
        if version >= 4 {
            reference.execute_batch(UNIFIED).map_err(db_error)?;
        }
        if version >= 5 {
            cloud::install(&reference)?;
        }
        if version >= 6 {
            cloud::install_turns(&reference)?;
        }
        if version >= 7 {
            events::install(&reference)?;
        }
        if version == 8 {
            dispatch::install(&reference)?;
        }
        let mut approval_patch = None;
        if definition(&tx).map_err(db_error)? != definition(&reference).map_err(db_error)? {
            if version != 7 {
                return Err(DENIED);
            }
            approval_patch = Some(events::approval_patch(&tx, &reference)?);
        }
        let valid: bool = tx
            .query_row(
                "SELECT (SELECT application_id FROM pragma_application_id)=0x4354534b
              AND (SELECT journal_mode FROM pragma_journal_mode)='wal'
              AND (SELECT foreign_keys FROM pragma_foreign_keys)=1
              AND (SELECT synchronous FROM pragma_synchronous)=2
              AND (SELECT recursive_triggers FROM pragma_recursive_triggers)=1
              AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)
              AND (SELECT integrity_check FROM pragma_integrity_check LIMIT 1)='ok'
              AND EXISTS(SELECT 1 FROM personal_home WHERE owner_id=?1)
              AND NOT EXISTS(SELECT 1 FROM event_outbox WHERE destination<>'local')",
                [owner],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        if !valid {
            return Err(DENIED);
        }
        cloud::check_owners(&tx, owner, version)?;
        home(&tx, owner)?;
        if version == 1 {
            sessions::upgrade(&tx, owner)?;
            reference.execute_batch(SESSIONS).map_err(db_error)?;
            if definition(&tx).map_err(db_error)? != definition(&reference).map_err(db_error)?
                || !tx
                    .query_row(
                        "SELECT NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)
                    AND (SELECT integrity_check FROM pragma_integrity_check LIMIT 1)='ok'",
                        [],
                        |r| r.get::<_, bool>(0),
                    )
                    .map_err(db_error)?
            {
                return Err(DENIED);
            }
        }
        sessions::check_bindings(&tx, owner)?;
        if version < 3 {
            tx.execute_batch(LIFECYCLE).map_err(db_error)?;
            reference.execute_batch(LIFECYCLE).map_err(db_error)?;
            if definition(&tx).map_err(db_error)? != definition(&reference).map_err(db_error)?
                || !tx
                    .query_row(
                        "SELECT NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
                        [],
                        |r| r.get::<_, bool>(0),
                    )
                    .map_err(db_error)?
            {
                return Err(DENIED);
            }
        }
        if version < 4 {
            tx.execute_batch(UNIFIED).map_err(db_error)?;
            reference.execute_batch(UNIFIED).map_err(db_error)?;
            if definition(&tx).map_err(db_error)? != definition(&reference).map_err(db_error)?
                || !tx
                    .query_row(
                        "SELECT NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)
                     AND (SELECT integrity_check FROM pragma_integrity_check LIMIT 1)='ok'",
                        [],
                        |r| r.get::<_, bool>(0),
                    )
                    .map_err(db_error)?
            {
                return Err(DENIED);
            }
        }
        if version < 5 {
            cloud::install(&tx)?;
            cloud::install(&reference)?;
            if definition(&tx).map_err(db_error)? != definition(&reference).map_err(db_error)? {
                return Err(DENIED);
            }
        }
        if version < 6 {
            cloud::install_turns(&tx)?;
            cloud::install_turns(&reference)?;
            if definition(&tx).map_err(db_error)? != definition(&reference).map_err(db_error)?
                || !tx
                    .query_row(
                        "SELECT NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
                        [],
                        |r| r.get::<_, bool>(0),
                    )
                    .map_err(db_error)?
            {
                return Err(DENIED);
            }
        }
        if version < 7 {
            events::install(&tx)?;
            events::install(&reference)?;
            if definition(&tx).map_err(db_error)? != definition(&reference).map_err(db_error)? {
                return Err(DENIED);
            }
        }
        events::check(&tx, owner)?;
        if let Some(sql) = approval_patch {
            tx.execute_batch(&sql).map_err(db_error)?;
            if definition(&tx).map_err(db_error)? != definition(&reference).map_err(db_error)? {
                return Err(DENIED);
            }
        }
        if version < 8 {
            dispatch::install(&tx)?;
            dispatch::install(&reference)?;
            if definition(&tx).map_err(db_error)? != definition(&reference).map_err(db_error)? {
                return Err(DENIED);
            }
        }
        dispatch::check(&tx, owner)?;
        tx.commit().map_err(db_error)?;
        if mode != OpenMode::ExistingV8 {
            learn::recover(&mut db, owner)?;
        }
        Ok(Self::from_verified(db, owner, executors))
    }

    fn from_verified(db: Connection, owner: &str, executors: Executors) -> Self {
        Self {
            db,
            authority: None,
            owner: owner.to_owned(),
            loop_ref: None,
            active: None,
            workers: workers::Pool::default(),
            executors,
        }
    }

    // A connection without the live one-shot grant can inspect a plan, never resume it.
    fn project_progress(&self, row: &mut Value, active: &[String]) {
        workers::Pool::project_at(&self.db, &self.owner, row, active);
        if row["planTask"] != 1 {
            return;
        }
        let run = self.active.as_ref().filter(|run| {
            run.owns(
                row["space"].as_str().unwrap_or(""),
                row["id"].as_str().unwrap_or(""),
            )
        });
        match row["state"].as_str() {
            Some("running") if run.is_none() => row["state"] = json!("needs_review"),
            Some("needs_review")
                if run.is_some_and(|r| r.waiting_for_receipt(&self.db, &self.owner)) =>
            {
                row["state"] = json!("running");
                row["awaitingReceipt"] = json!(true);
            }
            _ => {}
        }
    }

    // Task records and the console must apply the same inherited access and
    // in-memory execution checks before counting or issuing a cursor.
    fn project_root(
        &self,
        db: &Connection,
        row: &mut Value,
        active: &[String],
        check_sources: bool,
    ) -> Result<()> {
        // The console query proves the absence of both kinds of inherited
        // references in the same transaction. A retraction always needs a check.
        if check_sources || row["outcome"] == "inconclusive" {
            let space = row["space"].as_str().ok_or(DENIED)?.to_owned();
            let task = row["id"].as_str().ok_or(DENIED)?.to_owned();
            outcomes::annotate(db, &self.owner, &space, &task, row)?;
        }
        self.project_progress(row, active);
        Ok(())
    }

    pub fn learning(
        &mut self,
        space: &str,
        sid: &str,
        kind: &str,
        request: Value,
    ) -> Result<Value> {
        cloud::target(&self.db, &self.owner, Some(space), Some(sid))?;
        match kind {
            "memory" => memory::handle(&mut self.db, &self.owner, space, sid, request),
            "learn" if request == json!({"op":"sources"}) => {
                learn::sources(&self.db, &self.owner, space, sid)
            }
            "learn" => learn::handle(&mut self.db, &self.owner, space, sid, request),
            "turn"
                if request.is_object()
                    && request
                        .as_object()
                        .is_some_and(|o| o.keys().all(|k| k == "cache")) =>
            {
                let mut query = request;
                query["action"] = json!("context");
                let m = memory::handle(&mut self.db, &self.owner, space, sid, query)?;
                let skill = learn::loaded(&self.db, &self.owner, space, sid)?;
                Ok(json!({"memory":m,"skill":skill}))
            }
            _ => Err(INVALID),
        }
    }
    pub fn list(&self) -> Result<Value> {
        self.list_page(None, false)
    }
    pub fn list_page(&self, after: Option<(i64, String, String)>, paged: bool) -> Result<Value> {
        if after
            .as_ref()
            .is_some_and(|(time, task, space)| *time < 0 || !valid_id(task) || !valid_id(space))
        {
            return Err(INVALID);
        }
        let active = self.workers.live_keys();
        let db = self.db.unchecked_transaction().map_err(db_error)?;
        let home = home(&db, &self.owner)?;
        let rows = |sql: &str| -> Result<Vec<Value>> {
            let mut q = db.prepare(sql).map_err(db_error)?;
            let mut rows = q.query([&self.owner]).map_err(db_error)?;
            let mut entries = Vec::new();
            while let Some(row) = rows.next().map_err(db_error)? {
                entries.push(
                    serde_json::from_str::<Value>(&row.get::<_, String>(0).map_err(db_error)?)
                        .map_err(|_| DENIED)?,
                );
            }
            Ok(entries)
        };
        let spaces = rows(
            "SELECT json_object('id',space_id,'name',name,'session',session_id,'revision',revision)
            FROM local_spaces JOIN visible_sessions USING(owner_id,space_id,session_id) WHERE owner_id=?1 AND first_session=1 ORDER BY name,space_id",
        )?;
        let mut tasks = Vec::new();
        let mut next = Value::Null;
        {
            // Seek by the complete key. Only a visible row can advance the public cursor.
            let mut stmt=db.prepare("SELECT summary FROM project_status
                WHERE owner_id=?1 AND parent_task_id IS NULL AND
                (?2 IS NULL OR created_at_ms<?2 OR (created_at_ms=?2 AND (task_id,space_id)>(?3,?4)))
                ORDER BY created_at_ms DESC,task_id,space_id").map_err(db_error)?;
            let mut matches = stmt
                .query(params![
                    self.owner,
                    after.as_ref().map(|x| x.0),
                    after.as_ref().map(|x| &x.1),
                    after.as_ref().map(|x| &x.2)
                ])
                .map_err(db_error)?;
            while let Some(raw) = matches.next().map_err(db_error)? {
                let mut row: Value =
                    serde_json::from_str(&raw.get::<_, String>(0).map_err(db_error)?)
                        .map_err(|_| DENIED)?;
                // Visibility includes inherited source rights. Lost approval alone
                // leaves a legible history, but prevents acceptance and reuse.
                if self.project_root(&db, &mut row, &active, true).is_err() {
                    continue;
                }
                if paged && tasks.len() == 32 {
                    let last: &Value = tasks.last().ok_or(DENIED)?;
                    next = json!([last["created"], last["id"], last["space"]]);
                    break;
                }
                tasks.push(row)
            }
        }
        projections::list_boards(&db, &self.owner, &mut tasks)?;
        let mut plans = Vec::new();
        for space in &spaces {
            plans.extend(plans::list(
                &db,
                &self.owner,
                space["id"].as_str().ok_or(DENIED)?,
            )?);
        }
        db.commit().map_err(db_error)?;
        let mut result = json!({"home":home,"spaces":spaces,"tasks":tasks,"plans":plans});
        if paged {
            result["next"] = next;
        }
        Ok(result)
    }

    pub fn create_space(&mut self, id: &str, name: &str) -> Result<Value> {
        if !valid_id(id)
            || name.trim() != name
            || !(1..=64).contains(&name.chars().count())
            || name.chars().any(char::is_control)
        {
            return Err(INVALID);
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        if id == home(&tx, &self.owner)? {
            return Err(CONFLICT);
        }
        let prior: Option<String> = tx
            .query_row(
                "SELECT name FROM local_spaces JOIN visible_sessions USING(owner_id,space_id,session_id) WHERE owner_id=? AND space_id=? AND first_session=1",
                params![self.owner, id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_error)?;
        match prior {
            Some(label) if label != name => return Err(CONFLICT),
            Some(_) => (),
            None => insert_project(&tx, &self.owner, id, name)?,
        }
        tx.commit().map_err(db_error)?;
        self.list()
    }
}
