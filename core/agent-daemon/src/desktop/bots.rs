//! B2 on the authenticated desktop peer only. Reservations belong to this
//! connection, not to the workspace service shared with checklist clients.
use super::*;
#[cfg(test)]
mod tests;
use crate::runtime::{self, Lite};
use agent_proto::local_tasks::{
    bots::{Command, Ticket},
    hex,
};
use agent_storage::local_tasks::{
    authority::nonce,
    store::{
        bots::{learning, Caller, Intent},
        events, Store,
    },
};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const INVALID: &str = "ERR_INVALID_REQUEST";
const DENIED: &str = "ERR_POLICY_DENIED";
const STALE: &str = "ERR_APPROVAL_STALE";
const BUSY: &str = "ERR_SERVICE_BUSY";
const READ: &[&str] = &[
    "bot.list",
    "bot.get",
    "bot.revision.get",
    "bot.revision.diff",
    "bot.binding.list",
    "bot.binding.get",
    "bot.binding.preview",
    "assignment.list",
    "assignment.get",
];
const MAINTENANCE: &[&str] = &["bot.pause", "bot.binding.pause", "bot.binding.revoke"];
const CREATE: &[&str] = &[
    "bot.create",
    "bot.revision.save",
    "bot.revision.publish",
    "bot.resume",
    "bot.archive",
    "bot.restore",
    "bot.trial",
    "bot.binding.enable",
    "bot.binding.resume",
    "assignment.request",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Hello {
    pub op: String,
    owner: String,
    create: bool,
    #[serde(default)]
    pub bots: bool,
    #[serde(default)]
    pub learning: bool,
}
impl Hello {
    pub fn base(&self) -> String {
        json!({"op":self.op,"owner":self.owner,"create":self.create}).to_string()
    }
}

struct Reservation {
    caller: Caller,
    connection: String,
    intent: Intent,
    until: Instant,
    _charge: runtime::limits::Ticket,
}
struct Flight {
    scope: Option<String>,
    action: String,
    op_key: String,
    hash: String,
    live: Arc<AtomicBool>,
    worker: thread::JoinHandle<()>,
}
pub(super) struct Channel {
    ui: Option<Arc<Lite>>,
    enabled: Option<bool>,
    learning: Option<bool>,
    recall: Arc<AtomicBool>,
    waiting: HashMap<String, Reservation>,
    active: Vec<Flight>,
}

fn store<T>(
    tasks: &Tasks,
    space: Option<&str>,
    enabled: bool,
    run: impl FnOnce(&mut Store, Caller) -> Result<T>,
) -> Result<T> {
    tasks.authority.check()?;
    let mut service = tasks.inner.lock().map_err(|_| CLOSED)?;
    let db = service.store_mut()?;
    db.bind_authority(tasks.authority.clone());
    let caller = db.bot_caller(space.map(str::to_owned), enabled)?;
    run(db, caller)
}

pub(crate) struct MemberFlight {
    space: Option<String>,
    action: String,
    key: String,
    digest: String,
}

impl Tasks {
    pub(crate) fn reserve_member(
        &self,
        ctx: &Caller,
        intent: &Intent,
    ) -> Result<Arc<MemberFlight>> {
        let mut slot = self.member_flight.lock().map_err(|_| CLOSED)?;
        if slot.upgrade().is_some() {
            return Err(BUSY);
        }
        let flight = Arc::new(MemberFlight {
            space: ctx.space.clone(),
            action: intent.action.clone(),
            key: intent.key.clone(),
            digest: intent.request_digest.clone(),
        });
        *slot = Arc::downgrade(&flight);
        Ok(flight)
    }
    fn member_pending(
        &self,
        space: &Option<String>,
        action: &str,
        key: &str,
    ) -> Result<Option<Arc<MemberFlight>>> {
        Ok(self
            .member_flight
            .lock()
            .map_err(|_| CLOSED)?
            .upgrade()
            .filter(|f| f.space == *space && f.action == action && f.key == key))
    }
    pub(crate) fn member_store<T>(&self, run: impl FnOnce(&mut Store) -> Result<T>) -> Result<T> {
        self.member_lite.get().ok_or(DENIED)?;
        let mut service = self.inner.lock().map_err(|_| CLOSED)?;
        let db = service.store_mut()?;
        db.bind_authority(self.authority.clone());
        // The operation checks its caller. A late charge must still settle on
        // the original row after the foreground document has disconnected.
        run(db)
    }
}

impl Channel {
    pub(super) fn new(ui: Option<Arc<Lite>>) -> Self {
        Self {
            ui,
            enabled: None,
            learning: None,
            recall: Arc::new(AtomicBool::new(false)),
            waiting: HashMap::new(),
            active: vec![],
        }
    }

    pub(super) fn negotiate(&mut self, tasks: &mut Tasks, enabled: bool, hello: &mut Value) {
        if self.enabled.is_some() {
            return;
        }
        self.ui = self.ui.take().filter(|ui| ui.bot_available());
        let Ok((workspace, recovery_failed)) = store(tasks, None, enabled, |db, caller| {
            // A read-only connection must not reconcile pending pointers.
            // A failed storage/commit check disables writes for this connection.
            let recovery_failed = self.ui.is_some()
                && runtime::now()
                    .and_then(|now| db.bot_recover_bindings(enabled, now))
                    .is_err();
            if db.bot_caller(None, enabled)? != caller {
                return Err(DENIED);
            }
            let workspace =
                agent_proto::digest(&("bot-workspace-v1", &caller.workspace, db.owner()));
            Ok((workspace, recovery_failed))
        }) else {
            return;
        };
        if recovery_failed {
            self.ui = None;
            hello["bot_recovery"] = json!("unavailable");
        }
        let enabled = enabled && self.ui.is_some();
        let Some(caps) = hello["capabilities"].as_array_mut() else {
            return;
        };
        for cap in ["bot_read_v1", "assignment_read_v1", "bot_receipt_v1"] {
            caps.push(json!(cap));
        }
        let mut actions = READ.to_vec();
        actions.push("operation.get");
        if self.ui.is_some() {
            caps.push(json!("bot_maintenance_v1"));
            actions.extend_from_slice(MAINTENANCE);
        }
        if enabled {
            actions.extend_from_slice(CREATE);
            if let Some(ui) = &self.ui {
                tasks.member_lite.get_or_init(|| ui.clone());
                caps.push(json!("bot_model_v1"));
            }
            for cap in [
                "task_center_bot_v1",
                "bot_draft_v1",
                "bot_manage_v1",
                "bot_trial_v1",
                "bot_binding_v1",
                "assignment_request_v1",
            ] {
                caps.push(json!(cap))
            }
        }
        hello["bot_workspace"] = json!(workspace);
        hello["bot_actions"] = json!(actions);
        self.enabled = Some(enabled);
        tasks.center_bots = enabled;
    }

    pub(super) fn negotiate_learning(&mut self, tasks: &Tasks, requested: bool, hello: &mut Value) {
        if self.learning.is_some() || self.enabled.is_none() {
            return;
        }
        let enabled = requested && self.ui.as_ref().is_some_and(|ui| ui.bot_available());
        let Ok(workspace) = store(tasks, None, enabled, |db, c| {
            if !db.learning_available()? {
                return Err(DENIED);
            }
            if enabled {
                db.enable_learning_recall(self.recall.clone())?;
            }
            Ok(agent_proto::digest(&(
                "learning-workspace-v1",
                &c.workspace,
                db.owner(),
            )))
        }) else {
            return;
        };
        let Some(caps) = hello["capabilities"].as_array_mut() else {
            return;
        };
        // SQL readers now have the still-closed gate. Only a live confirmer
        // can open it, and that same confirmer owns revocation on shutdown.
        let write = self.ui.as_ref().is_some_and(|ui| {
            if requested {
                enabled && ui.activate_recall(&self.recall)
            } else {
                ui.bot_available()
            }
        });
        let enabled = write && requested;
        let mut actions = vec!["operation.get", "learning.status"];
        // The authenticated ledger can still answer an original receipt
        // if the native confirmation host was unavailable at startup.
        caps.push(json!("learning_maintenance_v1"));
        if write {
            if !enabled {
                actions.push("memory.list");
            }
            actions.extend_from_slice(learning::MAINTENANCE);
        }
        if enabled {
            for cap in [
                "memory_read_v1",
                "learning_read_v1",
                "memory_decision_v1",
                "learning_decision_v1",
                "directory_gateway_v1",
            ] {
                caps.push(json!(cap));
            }
            actions.extend_from_slice(learning::READ);
            actions.extend_from_slice(learning::WRITE);
        }
        hello["learning_workspace"] = json!(workspace);
        hello["learning_actions"] = json!(actions);
        self.learning = Some(enabled);
    }

    pub(super) fn directory(&self, tasks: &Tasks, raw: &str) -> Result<Value> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            op: String,
            space: String,
            input: Value,
        }
        let req: Request = serde_json::from_str(raw).map_err(|_| DENIED)?;
        if req.op != "directory.gateway"
            || self.learning != Some(true)
            || !self.recall.load(Ordering::Acquire)
            || !self.ui.as_ref().is_some_and(|ui| ui.bot_available())
        {
            return Err(DENIED);
        }
        tasks.authority.check()?;
        let result = tasks
            .inner
            .lock()
            .map_err(|_| CLOSED)?
            .store_mut()?
            .directory_gateway(&req.space, &req.input, runtime::now()?);
        agent_storage::local_tasks::store::events::notify();
        tasks.authority.check()?;
        if !self.recall.load(Ordering::Acquire) {
            return Err(DENIED);
        }
        result
    }

    fn learning_access(&self, request: &Value) -> Result<bool> {
        let enabled = self.learning.ok_or(DENIED)?;
        // A project or session cannot stand in for a disabled member by
        // supplying a method-use reference. This also applies to withdrawals.
        if self.enabled != Some(true)
            && (request["domain"] == "bot"
                || request.get("use_id").is_some()
                || request["action"] == "learning.list"
                || request["kind"] == "method")
        {
            return Err(DENIED);
        }
        if request["action"] != "learning.status"
            && (!self.ui.as_ref().is_some_and(|ui| ui.bot_available())
                || enabled && !self.recall.load(Ordering::Acquire))
        {
            return Err(DENIED);
        }
        Ok(enabled)
    }

    fn clean(&mut self, tasks: &Tasks) {
        self.active.retain(|flight| !flight.worker.is_finished());
        self.waiting
            .retain(|_, p| p.connection == tasks.authority.connection_id());
    }

    fn flight(&self, space: Option<&str>, action: &str, key: &str) -> Option<&str> {
        self.active
            .iter()
            .find(|f| f.scope.as_deref() == space && f.action == action && f.op_key == key)
            .map(|f| f.hash.as_str())
    }

    pub(super) fn handle(
        &mut self,
        tasks: &Tasks,
        raw: &str,
        out: &Output,
        id: &str,
    ) -> Result<Option<Value>> {
        let enabled = self.enabled.ok_or(DENIED)?;
        if raw.len() > 17 * 1024 {
            return Err(INVALID);
        }
        tasks.authority.check()?;
        self.clean(tasks);
        let action = |v: &Value| v["action"].as_str().map(str::to_owned).ok_or(INVALID);
        let command = serde_json::from_str(raw).map_err(|_| INVALID)?;
        if !matches!(&command, Command::Read { .. } | Command::Receipt { .. })
            && !self.ui.as_ref().is_some_and(|ui| ui.bot_available())
        {
            return Err(DENIED);
        }
        let response = match command {
            Command::Read { space, request } => {
                let name = action(&request)?;
                if learning::READ.contains(&name.as_str()) || name == "learning.status" {
                    let allowed = self.learning_access(&request)?;
                    let row = store(tasks, space.as_deref(), allowed, |db, c| {
                        db.learning_read(&c, &request)
                    })?;
                    self.learning_access(&request)?;
                    return Ok(Some(row));
                }
                if !READ.contains(&name.as_str()) {
                    return Err(DENIED);
                }
                store(tasks, space.as_deref(), enabled, |db, c| {
                    db.bot_read(&c, &request)
                })?
            }
            Command::Receipt {
                space,
                action,
                op_key,
                request_digest,
            } => {
                // Sample before the database read. A simultaneous commit
                // can yield pending or accepted, never a dismissible gap.
                let personal = tasks.member_pending(&space, &action, &op_key)?;
                let row = lookup(
                    tasks,
                    enabled,
                    space.as_deref(),
                    &action,
                    &op_key,
                    &request_digest,
                )?;
                if row.is_null() {
                    // The journal can be persisted between prepare and commit.
                    // Never allow explicit dismissal while this operation still
                    // owns a reservation, a live window or a writer.
                    let current = personal
                        .as_ref()
                        .map(|p| p.digest.as_str())
                        .or_else(|| self.flight(space.as_deref(), &action, &op_key))
                        .or_else(|| {
                            self.waiting
                                .values()
                                .find(|p| {
                                    p.caller.space == space
                                        && p.intent.action == action
                                        && p.intent.key == op_key
                                        && p.until > Instant::now()
                                })
                                .map(|p| p.intent.request_digest.as_str())
                        });
                    if current.is_some_and(|hash| hash != request_digest) {
                        return Err("ERR_BOT_CONFLICT");
                    }
                    let status = if current.is_some() {
                        "pending"
                    } else {
                        "unknown"
                    };
                    json!({"status":status,"request_digest":request_digest})
                } else {
                    row
                }
            }
            Command::Prepare {
                space,
                op_key,
                request,
            } => {
                let action = action(&request)?;
                // A late commit for the same ticket may still receive an
                // authoritative refusal. Reclaim expired slots on new work.
                self.waiting.retain(|_, p| p.until > Instant::now());
                let is_learning = learning::action(&action);
                let enabled = if is_learning {
                    self.learning_access(&request)?
                } else {
                    enabled
                };
                if !(MAINTENANCE.contains(&action.as_str())
                    || learning::MAINTENANCE.contains(&action.as_str())
                    || enabled
                        && (CREATE.contains(&action.as_str())
                            || learning::WRITE.contains(&action.as_str())))
                {
                    return Err(DENIED);
                }
                if self.waiting.len() + self.active.len() >= 8
                    || tasks.member_pending(&space, &action, &op_key)?.is_some()
                    || self.waiting.values().any(|p| {
                        p.caller.space == space
                            && p.intent.action == action
                            && p.intent.key == op_key
                    })
                    || self
                        .active
                        .iter()
                        .any(|p| p.scope == space && p.action == action && p.op_key == op_key)
                {
                    return Err(BUSY);
                }
                let (intent, caller) = store(tasks, space.as_deref(), enabled, |db, c| {
                    if is_learning {
                        let intent = db.learning_prepare(&c, &op_key, &request, runtime::now()?)?;
                        if !db
                            .learning_receipt(&c, &action, &op_key, &intent.request_digest)?
                            .is_null()
                        {
                            return Err(STALE);
                        }
                        return Ok((intent, c));
                    }
                    let intent = db.bot_prepare(&c, &op_key, &request, runtime::now()?)?;
                    // New previews cannot replace a committed operation, even
                    // when a target is still at the expected revision.
                    if !db
                        .bot_receipt(&c, &action, &op_key, &intent.request_digest)?
                        .is_null()
                    {
                        return Err(STALE);
                    }
                    Ok((intent, c))
                })?;
                if is_learning {
                    self.learning_access(&request)?;
                }
                let token = nonce()?[..32].to_owned();
                let payload = json!({"intent_ref":token,"request_digest":intent.request_digest,"expires_ms":intent.expires_ms});
                let charge = tasks
                    .limits
                    .queued(raw.len() + intent.disclosure.to_string().len() + 1024)?;
                let until = Instant::now() + Duration::from_secs(120);
                self.waiting.insert(
                    token,
                    Reservation {
                        caller,
                        intent,
                        connection: tasks.authority.connection_id().into(),
                        until,
                        _charge: charge,
                    },
                );
                payload
            }
            Command::Cancel(t) => {
                self.take(tasks, &t)?;
                json!({"status":"cancelled","request_digest":t.request_digest})
            }
            Command::Commit(t) => {
                let row = lookup(
                    tasks,
                    enabled,
                    t.space.as_deref(),
                    &t.action,
                    &t.op_key,
                    &t.request_digest,
                )?;
                if !row.is_null() {
                    return Ok(Some(row));
                }
                if let Some(hash) = self.flight(t.space.as_deref(), &t.action, &t.op_key) {
                    if hash != t.request_digest {
                        return Err("ERR_BOT_CONFLICT");
                    }
                    return Ok(Some(json!({"status":"pending","request_digest":hash})));
                }
                let pending = self.take(tasks, &t)?;
                let live = Arc::new(AtomicBool::new(true));
                let worker = launch(
                    self.ui.clone().ok_or(DENIED)?,
                    tasks.clone(),
                    pending,
                    live.clone(),
                    out.clone(),
                    id.to_owned(),
                )?;
                self.active.push(Flight {
                    scope: t.space,
                    action: t.action,
                    op_key: t.op_key,
                    hash: t.request_digest,
                    live,
                    worker,
                });
                return Ok(None);
            }
        };
        Ok(Some(response))
    }

    fn take(&mut self, tasks: &Tasks, t: &Ticket) -> Result<Reservation> {
        let p = self.waiting.get(&t.intent_ref).ok_or(STALE)?;
        if !hex(&t.intent_ref, 32)
            || p.intent.key != t.op_key
            || p.intent.request_digest != t.request_digest
            || p.intent.action != t.action
            || p.caller.space != t.space
            || p.connection != tasks.authority.connection_id()
        {
            return Err(STALE);
        }
        self.waiting.remove(&t.intent_ref).ok_or(STALE)
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.recall.store(false, Ordering::Release);
        for f in &self.active {
            f.live.store(false, Ordering::Release)
        }
        for f in self.active.drain(..) {
            let _ = f.worker.join();
        }
    }
}

fn lookup(
    tasks: &Tasks,
    enabled: bool,
    space: Option<&str>,
    action: &str,
    op_key: &str,
    hash: &str,
) -> Result<Value> {
    if learning::action(action) {
        return store(tasks, space, false, |db, c| {
            db.learning_receipt(&c, action, op_key, hash)
        });
    }
    if !(MAINTENANCE.contains(&action) || CREATE.contains(&action)) {
        return Err(DENIED);
    }
    store(tasks, space, enabled, |db, c| {
        db.bot_receipt(&c, action, op_key, hash)
    })
}

fn launch(
    ui: Arc<Lite>,
    tasks: Tasks,
    pending: Reservation,
    live: Arc<AtomicBool>,
    out: Output,
    id: String,
) -> Result<thread::JoinHandle<()>> {
    thread::Builder::new()
        .name("member-confirmation".into())
        .spawn(move || {
            let result = decide(&ui, &tasks, pending, &live);
            live.store(false, Ordering::Release);
            let reply = match result {
                Ok(v) => json!({"ok":v}),
                Err(code) => json!({"error":code}),
            };
            let _ = out.reply("tasks", &id, reply);
        })
        .map_err(|_| BUSY)
}

fn decide(ui: &Lite, tasks: &Tasks, p: Reservation, live: &Arc<AtomicBool>) -> Result<Value> {
    let advance = || {
        let actor = &tasks.authority;
        if p.until <= Instant::now() || p.intent.expires_ms <= runtime::now()? {
            return Err("cancelled");
        }
        let answer = ui.bot(
            actor,
            p.caller.space.as_deref(),
            &p.intent,
            live.clone(),
            p.until,
        )?;
        loop {
            actor.check()?;
            if !live.load(Ordering::Acquire) || Instant::now() >= p.until {
                return Err("cancelled");
            }
            match answer.recv_timeout(Duration::from_millis(60)) {
                Ok(receipt) => return Ok(receipt),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err("cancelled"),
            }
        }
    };
    // The UI wait above and the pipe response in launch never hold Tasks.inner.
    let answer = advance();
    let hash = p.intent.request_digest.clone();
    let key = p.intent.key.clone();
    let action = p.intent.action.clone();
    let outcome = store(
        tasks,
        p.caller.space.as_deref(),
        p.caller.enabled,
        |db, caller| {
            if caller != p.caller {
                return Err(STALE);
            }
            let proof =
                answer?.consume_bot(&tasks.authority, caller.space.as_deref(), &p.intent)?;
            if learning::action(&p.intent.action) {
                db.learning_commit(&caller, p.intent, &proof, runtime::now()?)
            } else {
                db.bot_commit(&caller, p.intent, &proof, runtime::now()?)
            }
        },
    );
    // Only this reservation could submit this key. Unknown commit results
    // retain their journal slot unless a durable receipt proves acceptance.
    match outcome {
        Ok(row) => {
            events::notify();
            Ok(row)
        }
        Err(code) => {
            let row = lookup(
                tasks,
                p.caller.enabled,
                p.caller.space.as_deref(),
                &action,
                &key,
                &hash,
            )?;
            if !row.is_null() {
                return Ok(row);
            }
            if matches!(code, "ERR_BOT_UNKNOWN" | "ERR_LEARNING_UNKNOWN") {
                return Err(code);
            }
            Ok(json!({"status":"rejected","request_digest":hash,"code":code}))
        }
    }
}
