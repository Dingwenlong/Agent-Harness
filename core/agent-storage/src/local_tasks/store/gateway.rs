//! Sole desktop directory writer. The negative authority lives in CTSK.
//! No SQL, filesystem location of either database, or grant from a renderer.
use super::*;
use crate::local_tasks::authority::ExecutionAuthority;
use agent_proto::local_tasks::hex;
use rusqlite::{functions::FunctionFlags, Transaction};
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

mod migration;
pub use migration::Offline;
mod readers;
pub use readers::ReaderBindings;
pub(super) use readers::ReaderState;
mod ancillary;
mod ledger;
mod registry;
mod snapshot;
mod source;
pub use snapshot::Prepared;
pub(super) use snapshot::{prefetch, Guard, NO_SNAPSHOT};
#[cfg(test)]
pub(super) mod tests;

fn ensure(condition: bool) -> Result<()> {
    condition.then_some(()).ok_or(STALE)
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.is_empty() && !s.contains('\0'))
        .ok_or(INVALID)
}
fn number(v: &Value, k: &str) -> Result<i64> {
    v[k].as_i64().filter(|n| *n >= 0).ok_or(INVALID)
}
fn exact(v: &Value, fields: &[&str]) -> Result<()> {
    v.as_object()
        .filter(|m| m.len() == fields.len() && fields.iter().all(|k| m.contains_key(*k)))
        .map(|_| ())
        .ok_or(INVALID)
}
fn strings(db: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<Vec<String>> {
    let mut query = db.prepare(sql).map_err(db_error)?;
    let rows = query.query_map(args, |r| r.get(0)).map_err(db_error)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_error)
}
fn values(db: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<Vec<Value>> {
    strings(db, sql, args)?
        .iter()
        .map(|s| serde_json::from_str(s).map_err(|_| DENIED))
        .collect()
}

impl Store {
    pub fn directory_offline_ready(&self) -> Result<bool> {
        self.db
            .query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM directory_order)",
                [],
                |r| r.get(0),
            )
            .map_err(db_error)
    }
    /// Installed only on the lock owner's CTSK writer. The callback retains all
    /// physical handles, and returns a fresh proof even for a cached statement.
    pub fn attach_directory(
        &mut self,
        pin: impl Fn() -> Result<(PathBuf, String, String)> + Send + Sync + 'static,
        source: impl Fn(&Value) -> Result<Value> + Send + Sync + 'static,
    ) -> Result<()> {
        ensure(self.schema_version()? == 11)?;
        let hooks = Hooks {
            pin: Arc::new(pin),
            source: Arc::new(source),
        };
        bind(&self.db, Some(&hooks))?;
        self.workers.reader_state.lock().map_err(|_| DENIED)?.hooks = Some(hooks.clone());
        self.workers.directory = Some(hooks);
        Ok(())
    }
    // Capture only identity and callbacks under the service mutex. The I/O
    // lane opens and verifies its own non-creating connection.
    pub fn directory_access(&self) -> Result<Option<Access>> {
        ensure(self.schema_version()? == 11)?;
        if self.workers.directory.is_none() {
            return Ok(None);
        }
        self.pinned_access().map(Some)
    }
    // A CTSK 11 owner may have no DIR3. Never return the directory API
    // in that case. The single-use handle below exposes learning only.
    pub fn learning_writer(&self) -> Result<LearningWriter> {
        ensure(self.workers.recall.is_some())?;
        self.pinned_access().map(LearningWriter)
    }
    fn pinned_access(&self) -> Result<Access> {
        Ok(Access {
            path: self
                .db
                .path()
                .filter(|p| !p.is_empty())
                .ok_or(DENIED)?
                .into(),
            file: ctsk11::writer(&self.db)?,
            owner: self.owner.clone(),
            hooks: self.workers.directory.clone(),
            recall: self.workers.recall.clone(),
            executors: self.executors,
        })
    }
    pub fn method_access(&self, space: &str) -> Result<Option<Access>> {
        if self.workers.directory.is_none() || !recalling(&self.db) {
            return Ok(None);
        }
        transition::authorize(&self.db, &self.owner, space)?;
        self.directory_access()
    }
    #[cfg(test)]
    pub(super) fn directory_gateway(&self, space: &str, input: &Value, now: i64) -> Result<Value> {
        ensure(self.schema_version()? == 11 && self.db.is_autocommit())?;
        transition::authorize(&self.db, &self.owner, space)?;
        let g = Gateway::new(&self.db, &self.owner, space)?;
        let result = g.handle(input, now)?;
        g.verify()?;
        Ok(result)
    }
}

pub struct Access {
    executors: Executors,
    path: PathBuf,
    file: String,
    owner: String,
    hooks: Option<Hooks>,
    recall: Option<Arc<AtomicBool>>,
}

/// Pinned by the one authenticated desktop. Does not expose a database,
/// a dispatcher or any additional directory capabilities.
pub struct LearningWriter(Access);

impl LearningWriter {
    pub fn commit(
        self,
        authority: &ExecutionAuthority,
        caller: &bots::Caller,
        intent: bots::Intent,
        proof: &str,
        now: i64,
        live: impl Fn() -> bool,
    ) -> Result<Value> {
        if !bots::learning::action(&intent.action) || !live() {
            return Err(DENIED);
        }
        let mut store = self.0.method_store(authority)?;
        #[cfg(test)]
        center::meter::mark("open_writer");
        store.commit_learning_if_current(caller, intent, proof, now, || {
            live()
                && (!caller.enabled
                    || self
                        .0
                        .recall
                        .as_ref()
                        .is_some_and(|v| v.load(Ordering::Acquire)))
        })
    }
}

impl Access {
    fn open(&self) -> Result<Connection> {
        let db = Connection::open_with_flags(
            &self.path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(db_error)?;
        db.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA recursive_triggers=ON;
            PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL; PRAGMA temp_store=MEMORY;",
        )
        .map_err(db_error)?;
        let tx = db.unchecked_transaction().map_err(db_error)?;
        ensure(ctsk10::physical(&tx)? == self.file)?;
        ctsk11::verify_schema11(&tx)?;
        ctsk11::register(&tx)?;
        ensure(ctsk11::writer(&tx)? == self.file)?;
        if let Some(live) = &self.recall {
            Store::bind_recall(&tx, live.clone())?;
        }
        bind(&tx, self.hooks.as_ref())?;
        tx.rollback().map_err(db_error)?;
        Ok(db)
    }

    // Keep this store private. It is only for synchronous method checks and
    // publication, never for dispatching work on a second worker registry.
    fn method_store(&self, authority: &ExecutionAuthority) -> Result<Store> {
        authority.check()?;
        let mut store = Store::from_verified(self.open()?, &self.owner, self.executors);
        store.workers.recall = self.recall.clone();
        store.workers.directory = self.hooks.clone();
        store.bind_authority(authority.clone());
        Ok(store)
    }

    pub fn recover_bindings(
        &self,
        authority: &ExecutionAuthority,
        enabled: bool,
        now: i64,
    ) -> Result<()> {
        // Both recovery passes can need fresh DIR3 evidence. Do not run
        // either until the new desktop gate has been installed, or under
        // the shared task-service mutex.
        let mut store = self.method_store(authority)?;
        store.resume_verified_desktop()?;
        store.bot_recover_bindings(enabled, now)
    }

    pub fn enable_binding(
        &self,
        authority: &ExecutionAuthority,
        ctx: &bots::Caller,
        intent: bots::Intent,
        proof: &str,
        now: i64,
    ) -> Result<Value> {
        ensure(intent.action == "bot.binding.enable")?;
        let mut store = self.method_store(authority)?;
        ensure(&store.bot_caller(ctx.space.clone(), ctx.enabled)? == ctx)?;
        store.bot_commit(ctx, intent, proof, now)
    }

    pub fn learning(
        &self,
        authority: &ExecutionAuthority,
        space: &str,
        sid: &str,
        kind: &str,
        input: Value,
    ) -> Result<Value> {
        let mut store = self.method_store(authority)?;
        transition::authorize(&store.db, &self.owner, space)?;
        let result = store.learning(space, sid, kind, input)?;
        authority.check()?;
        Ok(result)
    }

    pub fn request(
        &self,
        authority: &ExecutionAuthority,
        live: &dyn Fn() -> bool,
        maintenance: bool,
        space: &str,
        input: &Value,
        now: i64,
    ) -> Result<Value> {
        authority.check()?;
        if !live() {
            return Err(DENIED);
        }
        let db = self.open()?;
        transition::authorize(&db, &self.owner, space)?;
        let mut g = Gateway::new(&db, &self.owner, space)?;
        g.permit = Some(Permit {
            authority,
            live,
            maintenance,
        });
        g.check()?;
        let reply = g.handle(input, now)?;
        g.verify()?;
        g.check()?;
        Ok(reply)
    }
}

struct Permit<'a> {
    authority: &'a ExecutionAuthority,
    live: &'a dyn Fn() -> bool,
    maintenance: bool,
}
#[derive(Clone)]
pub(super) struct Hooks {
    pin: Arc<dyn Fn() -> Result<(PathBuf, String, String)> + Send + Sync>,
    source: Arc<dyn Fn(&Value) -> Result<Value> + Send + Sync>,
}
pub(super) fn bind(db: &Connection, hooks: Option<&Hooks>) -> Result<()> {
    let Some(Hooks { pin, source }) = hooks.cloned() else {
        return Ok(());
    };
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DIRECTONLY;
    db.create_scalar_function("directory_pin", 0, flags, move |_| {
        Ok(pin().ok().map(|p| json!(p).to_string()))
    })
    .map_err(db_error)?;
    db.create_scalar_function("directory_source", 1, flags, move |ctx| {
        let raw = ctx.get::<String>(0)?;
        Ok(serde_json::from_str(&raw)
            .ok()
            .and_then(|q| source(&q).ok())
            .map(|v| v.to_string()))
    })
    .map_err(db_error)
}
struct Writer {
    db: Connection,
    live: Arc<AtomicBool>,
}
impl Drop for Writer {
    fn drop(&mut self) {
        self.live.store(false, Ordering::Release);
    }
}
struct Gateway<'a> {
    cache_sources: bool,
    scans: std::cell::RefCell<std::collections::HashMap<String, Option<Value>>>,
    permit: Option<Permit<'a>>,
    tasks: &'a Connection,
    owner: &'a str,
    space: &'a str,
    path: PathBuf,
    binding: String,
    identity: String,
    scope: String,
    instance: String,
}
fn pin(tasks: &Connection) -> Result<(PathBuf, String, String)> {
    let raw: String = tasks
        .query_row("SELECT directory_pin()", [], |r| r.get(0))
        .map_err(|_| DENIED)?;
    serde_json::from_str(&raw).map_err(|_| DENIED)
}
impl<'a> Gateway<'a> {
    fn new(tasks: &'a Connection, owner: &'a str, space: &'a str) -> Result<Self> {
        let (path, binding, identity) = pin(tasks)?;
        let scope = digest(&(&binding, space));
        let db = migration::open(&path, false)?;
        let instance = migration::verify(&db, &binding, &identity)?;
        let g = Self {
            cache_sources: false,
            scans: Default::default(),
            permit: None,
            tasks,
            owner,
            space,
            path,
            binding,
            identity,
            scope,
            instance,
        };
        g.verify()?;
        let mismatch:bool=tasks.query_row("SELECT EXISTS(SELECT 1 FROM directory_order
          WHERE epoch=1 AND (instance<>?1 OR identity<>?2 OR (owner_id=?3 AND space_id=?4 AND scope<>?5)))",
          params![g.instance,g.identity,owner,space,g.scope],|r|r.get(0)).map_err(db_error)?;
        ensure(!mismatch)?;
        Ok(g)
    }
    fn verify(&self) -> Result<()> {
        let (path, binding, identity) = pin(self.tasks)?;
        ensure(self.path == path && self.binding == binding && self.identity == identity)
    }
    fn maintenance(&self) -> bool {
        self.permit.as_ref().is_some_and(|p| p.maintenance)
    }
    fn check(&self) -> Result<()> {
        let p = self.permit.as_ref().ok_or(DENIED)?;
        p.authority.check()?;
        if !(p.live)() || (!p.maintenance && !recalling(self.tasks)) {
            return Err(DENIED);
        }
        Ok(())
    }
    fn commit(&self, tx: Transaction<'_>) -> Result<()> {
        #[cfg(test)]
        if self.permit.is_none() {
            return tx.commit().map_err(db_error);
        }
        self.check()?;
        let p = self.permit.as_ref().ok_or(DENIED)?;
        p.authority.commit_if_current(|| {
            if !(p.live)() || (!p.maintenance && !recalling(self.tasks)) {
                return Err(DENIED);
            }
            tx.commit().map_err(db_error)
        })
    }
    fn open(&self, write: bool) -> Result<Connection> {
        self.verify()?;
        let db = migration::open(&self.path, write)?;
        ensure(migration::verify(&db, &self.binding, &self.identity)? == self.instance)?;
        self.verify()?;
        Ok(db)
    }
    fn writer(&self) -> Result<Writer> {
        let db = self.open(true)?;
        let live = Arc::new(AtomicBool::new(true));
        migration::gate(&db, live.clone())?;
        Ok(Writer { db, live })
    }
    fn handle(&self, v: &Value, now: i64) -> Result<Value> {
        let action = field(v, "action")?;
        if self.maintenance()
            && !matches!(
                action,
                "state"
                    | "audit"
                    | "reconcile"
                    | "disable"
                    | "remove"
                    | "board.begin"
                    | "board.finish"
            )
            && !(action == "switch" && v["on"] == false)
        {
            return Err(DENIED);
        }
        let read = self.open(false)?;
        let state = registry::state(&read, &self.scope)?;
        let pending = self.pending()?;
        if action == "state" {
            exact(v, &["action"])?;
            let mut out = state;
            if let Some(p) = pending.last() {
                out["pending"] = json!(p.operation);
            } else {
                self.observe(&read, None)?;
            }
            return Ok(out);
        }
        if action == "reconcile" {
            exact(v, &["action", "operation"])?;
            let op = field(v, "operation")?;
            drop(read);
            self.reconcile(op)?;
            return Ok(json!({"ok":true}));
        }
        let revision = number(v, "revision")?;
        let write = matches!(
            action,
            "inspect" | "bind" | "remove" | "switch" | "disable" | "enable"
        );
        if write {
            let op = field(v, "operation")?;
            ensure(valid_id(op))?;
            if self.replay(&read, op, v)? {
                return if action == "inspect" {
                    self.inspection(&read, v)
                } else {
                    Ok(json!({"ok":true}))
                };
            }
        }
        if !pending.is_empty() {
            if matches!(action, "disable" | "remove" | "switch") && v["on"] != true {
                self.quarantine(&pending[0])?;
            }
            return Err(STALE);
        }
        self.observe(&read, None)?;
        ensure(state["revision"] == revision)?;
        if action == "audit" {
            exact(v, &["action", "revision"])?;
            return Ok(
                json!({"revision":revision,"grants":registry::grants(&read,&self.scope)?,
                "conflicts":[],"log":[],"drafts":[]}),
            );
        }
        if action == "snapshot" {
            exact(v, &["action", "revision", "key", "digest"])?;
            let key = field(v, "key")?;
            let (r, body) = self.snapshot(&read, key)?;
            ensure(r["digest"] == v["digest"])?;
            return Ok(json!({"body":body}));
        }
        if !write {
            return self.ancillary(&read, v);
        }
        if matches!(action, "bind" | "enable") || v["on"] == true {
            transition::enabled(self.tasks, self.owner, self.space)?;
        }
        let plan = self.prepare(&read, v, &state, now)?;
        drop(read);
        if let Some(change) = plan {
            let order = self.reserve(&change)?;
            self.apply(&order, &change)?;
            self.finish(&order)?;
            // A signed suspend order covers one provider and all its children.
            // Close independent lost roots under separate linked keys before
            // publishing the projection. Each pass must reduce the live set.
            if action == "inspect" && change.tightens() {
                let mut remaining = registry::count(&self.open(false)?, &self.scope)?;
                loop {
                    let dir = self.open(false)?;
                    let next = registry::state(&dir, &self.scope)?;
                    let mut scan = v.clone();
                    scan["revision"] = next["revision"].clone();
                    scan["operation"] =
                        json!(&digest(&("inspect.more", &change.op, &scan["revision"]))[..32]);
                    let Some(part) = self.prepare(&dir, &scan, &next, now)? else {
                        break;
                    };
                    ensure(remaining > 0 && part.tightens())?;
                    remaining -= 1;
                    drop(dir);
                    let order = self.reserve(&part)?;
                    self.apply(&order, &part)?;
                    self.finish(&order)?;
                }
            }
        }
        let db = self.open(false)?;
        self.observe(&db, None)?;
        if action == "inspect" {
            self.inspection(&db, v)
        } else {
            Ok(json!({"ok":true}))
        }
    }
}

pub(super) fn directory_method(
    db: &Connection,
    owner: &str,
    space: &str,
    reference: &Value,
) -> Result<(String, String)> {
    snapshot::checked(db, owner, space, reference)
}

fn recalling(db: &Connection) -> bool {
    db.query_row("SELECT learning_recall()", [], |r| r.get(0))
        .unwrap_or(false)
}
