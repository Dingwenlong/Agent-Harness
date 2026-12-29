//! Sole desktop directory writer. The negative authority lives in CTSK.
//! No SQL, filesystem location of either database, or grant from a renderer.
use super::*;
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
mod ancillary;
mod ledger;
mod registry;
mod source;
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
        self.workers.directory = Some(hooks);
        Ok(())
    }
    pub fn directory_gateway(&self, space: &str, input: &Value, now: i64) -> Result<Value> {
        ensure(self.schema_version()? == 11 && self.db.is_autocommit())?;
        transition::authorize(&self.db, &self.owner, space)?;
        let g = Gateway::new(&self.db, &self.owner, space)?;
        let result = g.handle(input, now)?;
        g.verify()?;
        Ok(result)
    }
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
    let g = Gateway::new(db, owner, space)?;
    let key = field(reference, "key")?;
    let read = g.open(false)?;
    ensure(g.pending()?.is_empty())?;
    g.observe(&read, None)?;
    let ok:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM directory_eligible WHERE owner_id=? AND space_id=? AND grant_key=? AND ref_json=?)",
        params![owner,space,key,reference.to_string()],|r|r.get(0)).map_err(db_error)?;
    ensure(ok)?;
    let (actual, body) = g.snapshot(&read, key)?;
    ensure(&actual == reference)?;
    g.verify()?;
    Ok((source::title(&body), body))
}
