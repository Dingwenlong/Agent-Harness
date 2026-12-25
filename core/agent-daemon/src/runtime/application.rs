//! Application-only language authority. No workspace, task or model identifier
//! is accepted by this lane. Each transport exchange proves a fresh challenge.
use super::*;
use crate::{desktop::handoff as pipe, personal::vault::secure};
use agent_proto::local_tasks::hex;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use client::pending::{Journal, PendingOperation};
use registry::{now, Grant};
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc, Mutex,
    },
    thread,
};
use zeroize::Zeroizing;
mod db;
mod endpoint;
mod service;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(in crate::runtime) use tests::multi::Peer as LocalePeer;
mod watch;

const FAILED: &str = "preferences_unavailable";
const REQUIRED: &str = "pairing_required";
const RESTORE: &str = "restore_required";
const REKEY: &str = "new_key_required";
const CONFLICT: &str = "idempotency_conflict";
const UNKNOWN: &str = "operation_unknown";
const NOT_COMMITTED: &str = "not_committed";
const DIFFERENT: &str = "other_session";
const SET: &str = "settings.locale.set";
pub(super) const ROLE: &str = "centaurus.desktop.v1";

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
enum Action {
    #[serde(rename = "settings.locale.get")]
    Get,
    // Internal signed RPC only. The desktop cannot nominate a callback.
    #[serde(rename = "settings.locale.subscribe")]
    Subscribe { suffix: String },
    #[serde(rename = "settings.locale.pair")]
    Pair,
    #[serde(rename = "settings.locale.restore")]
    Restore,
    #[serde(rename = "settings.locale.revoke")]
    Revoke,
    #[serde(rename = "settings.locale.set")]
    Set {
        #[serde(rename = "uiLocale")]
        ui_locale: String,
        expected_revision: i64,
        op_key: Option<String>,
    },
    #[serde(rename = "operation.get")]
    Lookup {
        op_ref: Option<String>,
        op_key: Option<String>,
        request_digest: Option<String>,
    },
    #[serde(rename = "settings.locale.recover")]
    Recover,
    #[serde(rename = "settings.locale.resolve_unknown")]
    ResolveUnknown { slot: String },
}

fn recovery_slot(op: &PendingOperation, current: &Value) -> String {
    agent_proto::digest(&("locale-unknown-v1", op.slot(), current))
}
fn digest(locale: &str, revision: i64, key: &str) -> Result<String> {
    if !matches!(locale, "zh-CN" | "en" | "zh-TW") || revision < 1 || !hex(key, 32) {
        return Err(INVALID);
    }
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for field in ["locale-set-v1", SET, locale] {
        hash.update((field.len() as u32).to_be_bytes());
        hash.update(field.as_bytes())
    }
    hash.update((revision as u64).to_be_bytes());
    Ok(format!("{:x}", hash.finalize()))
}

struct Scope {
    config: Config,
    config_id: String,
    user: String,
    id: String,
}
impl Scope {
    fn new(c: &Config) -> Result<Self> {
        let config = c.fork()?;
        let user = pipe::identity()?.0;
        let id = root::key(&root::directory(&config.path)?)?;
        let config_id = if config.isolated {
            agent_proto::digest(&("isolated-application-v1", id.0, id.1))
        } else {
            "personal".to_owned()
        };
        let id = agent_proto::digest(&("Application", &user, &config_id));
        Ok(Self {
            config,
            config_id,
            user,
            id,
        })
    }
    fn credentials(&self, create: bool, replace: Option<&str>) -> Result<Ed25519KeyPair> {
        let dir = self.config.path.join("clients");
        if !create && !root::exists(&dir)? {
            return Err(REQUIRED);
        }
        let _pin = root::private(&dir)?;
        let file = dir.join(format!("{ROLE}.dpapi"));
        let purpose =
            agent_proto::digest(&("application-key-v1", &self.user, &self.config_id, ROLE));
        let load = || -> Result<Ed25519KeyPair> {
            let data = Zeroizing::new(
                secure::dpapi(&root::read(&file, 16384)?, purpose.as_bytes(), false)
                    .map_err(|_| REKEY)?,
            );
            Ed25519KeyPair::from_pkcs8(&data).map_err(|_| REKEY)
        };
        if !create {
            return if root::exists(&file)? {
                load().map_err(|_| REQUIRED)
            } else {
                Err(REQUIRED)
            };
        }
        // Never rotate an established key on a read, on an ordinary save, or
        // before rechecking whether another requester already published a key.
        let namespace = Root::resolve(&dir)?;
        let end = Instant::now() + Duration::from_secs(1);
        let _guard = loop {
            match namespace.lock() {
                Err(BUSY) if Instant::now() < end => thread::sleep(transport::TICK),
                other => break other?,
            }
        };
        let existed = root::exists(&file)?;
        if existed {
            match load() {
                Ok(key) if replace != Some(B64.encode(key.public_key().as_ref()).as_str()) => {
                    return Ok(key)
                }
                Ok(_) | Err(REKEY) => {}
                Err(e) => return Err(e),
            }
        }
        let key =
            Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).map_err(|_| FAILED)?;
        let sealed = secure::dpapi(key.as_ref(), purpose.as_bytes(), true).map_err(|_| FAILED)?;
        let tmp = dir.join(random(16)?);
        root::fresh(&tmp, &sealed)?;
        if secure::publish(&tmp, &file, existed).is_err() {
            let _ = fs::remove_file(&tmp);
            if existed {
                return Err(FAILED);
            }
        }
        load()
    }
}

#[derive(Default)]
struct Updates {
    // One desktop connection per resident daemon. Lite also runs standalone.
    sender: Option<SyncSender<u64>>,
    grant: Option<(String, i64)>,
    applied: u64,
}
impl Updates {
    fn apply(&mut self, lite: &lite::Lite, language: &str, revision: u64) {
        if revision >= self.applied {
            self.applied = revision;
            lite.set_locale(language)
        }
    }
    fn emit(&mut self, id: &str, revision: u64) {
        if !self
            .grant
            .as_ref()
            .is_some_and(|(current, until)| current == id && *until > now().unwrap_or(i64::MAX))
        {
            return;
        }
        if let Some(sender) = &self.sender {
            // A full queue is a lost notification, never a retry of the write.
            if matches!(
                sender.try_send(revision),
                Err(mpsc::TrySendError::Disconnected(_))
            ) {
                self.sender = None;
                self.grant = None;
            }
        }
    }
}

struct Inner {
    scope: Arc<Scope>,
    lite: Arc<lite::Lite>,
    updates: Arc<Mutex<Updates>>,
    writer: Mutex<Option<endpoint::Running>>,
    observer: Mutex<Option<watch::Observer>>,
    stopped: AtomicBool,
}
#[derive(Clone)]
pub(crate) struct Application(Arc<Inner>);
impl Application {
    pub(crate) fn start(config: &Config, lite: Arc<lite::Lite>) -> Result<Self> {
        let app = Self(Arc::new(Inner {
            scope: Arc::new(Scope::new(config)?),
            lite,
            updates: Default::default(),
            writer: Default::default(),
            observer: Default::default(),
            stopped: false.into(),
        }));
        if app.elect()?.is_none() {
            // A standalone follower also hosts Lite confirmations. Only
            // reuse existing approval, never pair or create a key on start.
            let _ = app.handle_live(json!({"op":"settings.locale.get"}), Arc::new(true.into()));
        }
        Ok(app)
    }
    fn elect(&self) -> Result<Option<Arc<service::Writer>>> {
        let mut state = self.0.writer.lock().map_err(|_| FAILED)?;
        if self.0.stopped.load(Ordering::Acquire) {
            return Err(FAILED);
        }
        if state.is_none() {
            *state = endpoint::Running::try_start(&self.0)?;
        }
        Ok(state.as_ref().map(|w| w.service.clone()))
    }
    pub(super) fn stop(&self) -> Result<()> {
        // A retained desktop handle must not elect another writer on shutdown.
        // Release the election mutex before joining any endpoint threads.
        self.0.stopped.store(true, Ordering::Release);
        let mut running = self.0.writer.lock().map_err(|_| FAILED)?.take();
        self.0.observer.lock().map_err(|_| FAILED)?.take();
        let stopped = running.as_mut().map_or(Ok(()), endpoint::Running::stop);
        *self.0.updates.lock().map_err(|_| FAILED)? = Updates::default();
        stopped
    }
    pub(crate) fn subscribe(&self) -> Receiver<u64> {
        let (tx, rx) = mpsc::sync_channel(8);
        // Drop the previous sender even if it never saw an event.
        // A replacement must prove its registration before receiving changes.
        let mut updates = self.0.updates.lock().unwrap_or_else(|e| e.into_inner());
        updates.sender = Some(tx);
        updates.grant = None;
        rx
    }
    #[cfg(test)]
    pub(crate) fn handle(&self, input: Value) -> Result<Value> {
        self.handle_live(input, Arc::new(AtomicBool::new(true)))
    }
    pub(crate) fn handle_live(&self, input: Value, live: Arc<AtomicBool>) -> Result<Value> {
        let fields = input.as_object().ok_or(INVALID)?;
        if fields.values().any(Value::is_null) {
            return Err(INVALID);
        }
        let size = fields.len();
        let mut action: Action = serde_json::from_value(input).map_err(|_| INVALID)?;
        match &mut action {
            Action::Set {
                ui_locale,
                expected_revision,
                op_key,
            } => {
                if op_key.is_none() {
                    *op_key = Some(random(16)?)
                }
                digest(
                    ui_locale,
                    *expected_revision,
                    op_key.as_deref().ok_or(INVALID)?,
                )?;
            }
            Action::Lookup { .. } => {}
            Action::ResolveUnknown { slot } if size == 2 && hex(slot, 64) => {}
            Action::ResolveUnknown { .. } | Action::Subscribe { .. } => return Err(INVALID),
            _ if size != 1 => return Err(INVALID),
            _ => {}
        }
        let create = matches!(action, Action::Pair);
        let scope = &self.0.scope;
        let owner = self.elect()?;
        // Preflight before opening an application pipe or starting a pairing.
        let route = match owner {
            Some(local) => endpoint::Route::Local(local),
            None => endpoint::Route::follow(scope)?,
        };
        if !live.load(Ordering::Acquire) {
            return Err(DENIED);
        }
        let mut key = scope.credentials(create, None)?;
        let run = |key: &Ed25519KeyPair,
                   command: Action,
                   grant: Option<&str>|
         -> Result<service::Reply> {
            route.exchange(scope, key, command, grant, &live)
        };
        let needs_journal = matches!(
            action,
            Action::Set { .. } | Action::Recover | Action::ResolveUnknown { .. }
        );
        let first = if needs_journal {
            Action::Get
        } else {
            action.clone()
        };
        let mut answer = match run(&key, first.clone(), None) {
            Err(REKEY) if create => {
                key = scope.credentials(true, Some(&B64.encode(key.public_key().as_ref())))?;
                run(&key, first, None)?
            }
            Err(REKEY) => return Err(REQUIRED),
            other => other?,
        };
        if matches!(action, Action::Revoke) {
            self.0.observer.lock().map_err(|_| FAILED)?.take();
        } else if answer.value["revision"].is_u64()
            && watch::attach(&self.0, &route, &key, &live, &mut answer).is_err()
        {
            // Notifications are optional, including at callback capacity.
            // Revalidate the same registration on the authenticated lane.
            // Do not replay a pairing, a restore or a locale write.
            if self.0.stopped.load(Ordering::Acquire) {
                return Err(FAILED);
            }
            answer = run(&key, Action::Get, Some(&answer.id))?;
        }
        let mut updates = self.0.updates.lock().map_err(|_| FAILED)?;
        if !live.load(Ordering::Acquire) {
            return Err(DENIED);
        }
        if matches!(action, Action::Revoke) {
            updates.grant = None;
            self.0.lite.set_locale("zh-CN");
            return Ok(answer.value);
        }
        updates.grant = Some((answer.id.clone(), answer.until));
        if let (Some(language), Some(revision)) = (
            answer.value["uiLocale"].as_str(),
            answer.value["revision"].as_u64(),
        ) {
            updates.apply(&self.0.lite, language, revision)
        }
        drop(updates);
        if !needs_journal {
            return Ok(answer.value);
        }
        let id = &answer.id;
        let namespace = agent_proto::digest(&("application-pending-v1", &scope.id, id));
        // An in-flight slot from another profile is not an unknown result.
        // Serialize the client journal lifecycle only. The RPC service, first
        // Get, pairing and workspace code never acquire this private lock.
        let dir = scope.config.path.join("locale-writes");
        let _pin = root::private(&dir)?;
        let gate = Root::resolve(&dir)?;
        let end = Instant::now() + transport::SHORT;
        let _guard = loop {
            if !live.load(Ordering::Acquire) || self.0.stopped.load(Ordering::Acquire) {
                return Err(DENIED);
            }
            match gate.lock() {
                Err(BUSY) if Instant::now() < end => thread::sleep(transport::TICK),
                other => break other?,
            }
        };
        let journal = Journal::application(&scope.config, ROLE, &namespace, id, &scope.id)?;
        let perform = |cmd| {
            let response = run(&key, cmd, Some(id))?;
            if response.id != *id {
                return Err(DENIED);
            }
            Ok(response.value)
        };
        let lookup = |record: &PendingOperation| {
            perform(Action::Lookup {
                op_ref: None,
                op_key: Some(record.op_key.clone()),
                request_digest: Some(record.request_digest.clone()),
            })
        };
        // The desktop host retained this opaque reference while displaying the
        // authoritative language and revision. This path never dispatches Set.
        if let Action::ResolveUnknown { slot } = &action {
            let op = journal
                .read_all()?
                .into_iter()
                .find(|op| recovery_slot(op, &answer.value) == *slot)
                .ok_or(CONFLICT)?;
            if !lookup(&op)?.is_null() || perform(Action::Get)? != answer.value {
                return Err(CONFLICT);
            }
            journal.clear(&op)?;
            return Ok(json!({"status":"unknown","cleared":true}));
        }
        let mut receipts = Vec::new();
        let mut pending = 0;
        let mut unknown = None;
        for p in journal.read_all()? {
            let found = lookup(&p)?;
            if found.is_null() {
                pending += 1;
                if unknown.is_none() {
                    unknown = Some(p);
                }
                continue;
            }
            journal.clear(&p)?;
            if let Action::Set {
                ui_locale,
                expected_revision,
                op_key: Some(k),
            } = &action
            {
                if *k == p.op_key {
                    return if p.request_digest == digest(ui_locale, *expected_revision, k)? {
                        Ok(found)
                    } else {
                        Err(CONFLICT)
                    };
                }
            }
            receipts.push(found);
        }
        let Action::Set {
            ui_locale,
            expected_revision,
            op_key: Some(op_key),
        } = action
        else {
            let mut result = json!({"pending":pending,"receipts":receipts});
            if let Some(op) = unknown {
                let current = perform(Action::Get)?;
                result["unknown"] = json!({"slot":recovery_slot(&op, &current),"current":current});
            }
            return Ok(result);
        };
        if pending != 0 {
            return Err(UNKNOWN);
        }
        let d = digest(&ui_locale, expected_revision, &op_key)?;
        let (record, fresh) = journal.save(SET, &op_key, &d)?;
        let result = if fresh {
            let pin = match journal.pin(&record) {
                Ok(pin) => pin,
                Err(e) => {
                    journal.clear(&record)?;
                    return Err(e);
                }
            };
            let reply = perform(Action::Set {
                ui_locale,
                expected_revision,
                op_key: Some(op_key),
            });
            drop(pin);
            match reply {
                Err(code @ (CONFLICT | NOT_COMMITTED)) => {
                    journal.clear(&record)?;
                    return Err(code);
                }
                outcome => outcome?,
            }
        } else {
            lookup(&record)?
        };
        if result.is_null() {
            return Err(UNKNOWN);
        }
        journal.clear(&record)?;
        if result["status"] == "committed" {
            // A duplicate may be older than the latest revision. Read back,
            // never promote stale receipts to the current display language.
            if let Ok(current) = perform(Action::Get) {
                if let (Some(locale), Some(revision), Ok(mut updates)) = (
                    current["uiLocale"].as_str(),
                    current["revision"].as_u64(),
                    self.0.updates.lock(),
                ) {
                    if updates.grant.as_ref().is_some_and(|(g, _)| g == id) {
                        updates.apply(&self.0.lite, locale, revision)
                    }
                }
            }
        }
        Ok(result)
    }
}
