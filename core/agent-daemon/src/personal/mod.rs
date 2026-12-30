//! One private, short-lived control channel per trusted desktop document.
//! The workspace FIFO has no operation that can reach this module.
mod catalog;
pub(crate) mod channel;
#[cfg(test)]
mod ctsk9;
#[cfg(test)]
pub(crate) use ctsk9::{exercise_history, seed_ctsk9, verify_ctsk9};
mod leases;
mod ledger;
mod loop_host;
mod member;
pub(crate) use leases::Leases;
#[cfg(test)]
pub(crate) use member::exercise_member;
mod oauth;
mod provider_prompt;
mod provider_wire;
mod providers;
mod store;
mod tasks;
mod team;
mod text;
pub(crate) mod vault;

use agent_storage::local_tasks::authority::{ExecutionAuthority, RunKey};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use store::Store;

type Result<T> = std::result::Result<T, &'static str>;
const VAULT: &str = "ERR_PLAN_VAULT";
const STALE: &str = "ERR_POLICY_CHANGED";
const REAUTH: &str = "ERR_PLAN_REAUTH_REQUIRED";
const CONSENT: &str = "ERR_PLAN_CONSENT_REQUIRED";
const UNBOUND: &str = "ERR_CREDENTIAL_REQUIRED";
const CANCEL: &str = "ERR_PLAN_CANCELLED";
const INVALID: &str = "ERR_INVALID_REQUEST";
const TIMEOUT: &str = "ERR_PLAN_EXPIRED";
const BUSY: &str = "ERR_PLAN_BUSY";

fn id() -> Result<String> {
    let mut b = [0; 16];
    getrandom::getrandom(&mut b).map_err(|_| VAULT)?;
    Ok(format!("{:032x}", u128::from_be_bytes(b)))
}
fn now() -> Result<i64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| TIMEOUT)?
        .as_millis()
        .try_into()
        .map_err(|_| TIMEOUT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    request_id: String,
    method: String,
    params: Box<serde_json::value::RawValue>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Expected {
    expected_config_revision: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
    flow_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    challenge: String,
    choice: usize,
}

fn valid_key(v: &str) -> bool {
    (1..=96).contains(&v.len())
        && v.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}
impl Request {
    fn params<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_str(self.params.get()).map_err(|_| INVALID)
    }
    fn empty(&self) -> Result<()> {
        self.params::<Empty>().map(|_| ())
    }
    fn expected(&self, n: u64) -> Result<()> {
        let v = self.params::<Expected>()?.expected_config_revision;
        if v == 0 || v >= 1 << 53 {
            return Err(INVALID);
        }
        if v != n {
            return Err(STALE);
        }
        Ok(())
    }
}

type Inbox = mpsc::Receiver<Vec<u8>>;
struct Foreground {
    authority: ExecutionAuthority,
    key: RunKey,
}
impl Drop for Foreground {
    fn drop(&mut self) {
        self.authority.release_key(&self.key);
    }
}
struct Native<'a> {
    authority: ExecutionAuthority,
    loop_approval: Option<String>,
    output: crate::desktop::Output,
    lease: &'a str,
    live: Arc<AtomicBool>,
    rx: &'a Inbox,
    peer: channel::Peer,
    backlog: std::collections::VecDeque<Request>,
}
impl Native<'_> {
    // The renewal capability travels only on the existing private lease,
    // after the claim has committed and every database/control guard has gone.
    fn foreground(&self, key: RunKey) -> Foreground {
        if let Some(lease) = self.authority.lease(&key) {
            let _ = self.emit(json!({"foreground":lease}));
        }
        Foreground {
            authority: self.authority.clone(),
            key,
        }
    }
    fn emit(&self, v: Value) -> Result<()> {
        if !self.live.load(Ordering::Acquire) {
            return Err(CANCEL);
        }
        self.output.reply("personal", self.lease, v)
    }
    // Only the authenticated Electron main process handles this private frame.
    // All choices including saved accounts and model rows are daemon-originated.
    fn ask(&mut self, kind: &str, details: Value, n: usize, until: Instant) -> Result<usize> {
        self.ask_for(kind, details, n, until, None)
    }
    fn ask_for(
        &mut self,
        kind: &str,
        details: Value,
        n: usize,
        until: Instant,
        flow: Option<&str>,
    ) -> Result<usize> {
        let key = id()?;
        let end = until.min(Instant::now() + Duration::from_secs(120));
        let receipt = (kind == "loop").then(|| {
            agent_proto::digest(&(
                "loop-approval-v1",
                self.authority.connection_id(),
                self.lease,
                &key,
                &details,
            ))
        });
        self.emit(json!({"challenge":key,"kind":kind,"details":details}))?;
        loop {
            let remain = end.checked_duration_since(Instant::now()).ok_or(TIMEOUT)?;
            let raw = self.rx.recv_timeout(remain).map_err(|e| match e {
                mpsc::RecvTimeoutError::Timeout => TIMEOUT,
                _ => CANCEL,
            })?;
            if let Ok(a) = serde_json::from_slice::<Answer>(&raw) {
                if !self.live.load(Ordering::Acquire) {
                    return Err(CANCEL);
                }
                if a.challenge != key {
                    continue;
                }
                if Instant::now() >= end {
                    return Err(TIMEOUT);
                }
                return if (1..=n).contains(&a.choice) {
                    self.loop_approval = receipt;
                    Ok(a.choice - 1)
                } else {
                    Err(CANCEL)
                };
            }
            // A status read may already be in flight when the browser returns.
            let req = parse(&raw)?;
            if self.backlog.len() >= 8 {
                return Err(BUSY);
            }
            let cancel = (kind == "team_send" && req.method == "text.stop")
                || kind == "save"
                    && req.method == "plan.cancel"
                    && req
                        .params::<Cancel>()
                        .is_ok_and(|p| Some(p.flow_id.as_str()) == flow);
            self.backlog.push_back(req);
            if cancel {
                return Err(CANCEL);
            }
        }
    }
}
fn parse(raw: &[u8]) -> Result<Request> {
    let r: Request = serde_json::from_slice(raw).map_err(|_| INVALID)?;
    if !valid_key(&r.request_id) {
        return Err(INVALID);
    }
    Ok(r)
}

struct Flow {
    key: String,
    expected: Option<usize>,
    config: u64,
    cancel: Arc<AtomicBool>,
    response: mpsc::Receiver<Result<oauth::Grant>>,
    deadline: Instant,
    started: i64,
}
impl Drop for Flow {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(120)
}
fn begin(s: &Store, ui: &mut Native, reauth: bool) -> Result<Flow> {
    channel::connect_enabled()?;
    let known = &s.index.registrations;
    let prior = if reauth {
        Some(s.index.active.as_ref().ok_or(UNBOUND)?.registration)
    } else if known.is_empty() {
        None
    } else {
        let labels: Vec<_> = known.iter().map(|r| &r.alias).collect();
        let v = ui.ask(
            "accounts",
            json!({"accounts":labels}),
            known.len() + 1,
            deadline(),
        )?;
        if v == known.len() {
            None
        } else {
            Some(v)
        }
    };
    let consent = reauth
        && s.index
            .active
            .as_ref()
            .is_some_and(|a| a.state() == "identity_only");
    let prior_account = prior.map(|i| known[i].clone());
    ui.ask(
        "connect",
        json!({"account":prior_account.as_ref().map(|r|&r.alias),"consent":consent}),
        1,
        deadline(),
    )?;
    channel::connect_enabled()?;
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    let host = s.index.host.clone();
    let (tx, response) = mpsc::sync_channel(1);
    let flow = Flow {
        key: id()?,
        expected: prior,
        config: s.index.config,
        cancel,
        response,
        started: now()?,
        deadline: Instant::now() + Duration::from_secs(300),
    };
    thread::spawn(move || {
        let prior = prior_account
            .as_ref()
            .map(|r| (r.sub.as_str(), r.client_id.as_str()));
        let r = oauth::start(&host, prior, consent, &stop).and_then(|p| p.wait(&stop));
        let _ = tx.send(r);
    });
    Ok(flow)
}
fn settle(s: &mut Store, flow: &mut Option<Flow>, ui: &mut Native) -> Result<()> {
    let Some(f) = flow.as_ref() else {
        return Ok(());
    };
    let result = if f.config != s.index.config || Instant::now() >= f.deadline || now()? < f.started
    {
        Err(TIMEOUT)
    } else {
        match f.response.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            Err(_) => Err(CANCEL),
        }
    };
    let f = flow.take().ok_or(STALE)?;
    let grant = result?;
    let replacing = s.index.active.is_some();
    s.bind(grant, f.expected, |label, direct| {
        ui.ask_for(
            "save",
            json!({"account":label,"direct":direct,"replacing":replacing}),
            1,
            f.deadline,
            Some(&f.key),
        )?;
        if Instant::now() >= f.deadline || now()? < f.started {
            return Err(TIMEOUT);
        }
        Ok(())
    })
}
fn handle(
    s: &mut Store,
    f: &mut Option<Flow>,
    catalog: &mut Option<catalog::Catalog>,
    ui: &mut Native,
    r: &Request,
) -> Result<Value> {
    if s.sealed {
        return Err(VAULT);
    }
    match r.method.as_str() {
        "credential.prompt" | "provider.list" | "provider.models" | "provider.send"
        | "provider.history" | "provider.review" => {
            if f.is_some() {
                return Err(BUSY);
            }
            providers::handle(s, ui, r)
        }
        "plan.status" => {
            r.empty()?;
            let mut status = json!({"auth_state":"disconnected","quota_state":"unknown","config_revision":s.index.config});
            if f.is_some() {
                status["auth_state"] = json!("authorizing")
            } else if let Some(a) = &s.index.active {
                let reg = s.registration().ok_or(UNBOUND)?;
                status["auth_state"] = json!(a.state());
                status["account_label"] = json!(reg.alias);
                status["quota_state"] = json!(reg.quota);
            }
            Ok(status)
        }
        "model.status" => {
            r.empty()?;
            catalog::status(s, catalog)
        }
        "plan.connect" | "plan.reauthorize" => {
            r.expected(s.index.config)?;
            if f.is_some() {
                return Err(BUSY);
            }
            *catalog = None;
            let flow = begin(s, ui, r.method == "plan.reauthorize")?;
            let reply = json!({"flow_id":flow.key,"auth_state":"authorizing","expires_at_ms":flow.started+300_000});
            *f = Some(flow);
            Ok(reply)
        }
        "plan.cancel" => {
            let Cancel { flow_id } = r.params()?;
            if !valid_key(&flow_id) {
                return Err(INVALID);
            }
            if f.as_ref().is_some_and(|p| p.key == flow_id) {
                f.take();
            }
            Ok(json!({}))
        }
        "plan.disconnect" => {
            r.expected(s.index.config)?;
            ui.ask(
                "disconnect",
                json!({"account":s.registration().map(|r|&r.alias)}),
                1,
                deadline(),
            )?;
            // Disconnecting a model account does not revoke the client's
            // registration. Drop its original plan grant before the network
            // revocation, including when the desktop disappears mid-request.
            ui.authority.release_background();
            *catalog = None;
            let confirmed = s.disconnect(f.take().is_some(), oauth::revoke)?;
            Ok(
                json!({"config_revision":s.index.config,"local_disconnected":true,"remote_revocation_confirmed":confirmed}),
            )
        }
        "model.configure" => {
            r.expected(s.index.config)?;
            if f.is_some() {
                return Err(BUSY);
            }
            *catalog = None;
            *catalog = Some(catalog::read(s)?);
            catalog::status(s, catalog)
        }
        "model.select" => {
            if f.is_some() {
                return Err(BUSY);
            }
            catalog.as_mut().ok_or(STALE)?.select(s, r)?;
            catalog::status(s, catalog)
        }
        "model.toggle" => {
            if f.is_some() {
                return Err(BUSY);
            }
            catalog.as_mut().ok_or(STALE)?.toggle(s, r)?;
            catalog::status(s, catalog)
        }
        "model.set_models" => {
            if f.is_some() {
                return Err(BUSY);
            }
            catalog.as_mut().ok_or(STALE)?.set_models(s, r)?;
            catalog::status(s, catalog)
        }
        "model.activate" => {
            if f.is_some() {
                return Err(BUSY);
            }
            catalog::activate(s, catalog, r)?;
            catalog::status(s, catalog)
        }
        "model.remove" => {
            if f.is_some() {
                return Err(BUSY);
            }
            catalog::remove(s, catalog, r)?;
            catalog::status(s, catalog)
        }
        _ => Err(INVALID),
    }
}
fn serve(
    peer: channel::Peer,
    output: crate::desktop::Output,
    lease: &str,
    live: Arc<AtomicBool>,
    rx: Inbox,
    tasks: &crate::desktop::Tasks,
    store: &mut Option<Store>,
) -> Result<()> {
    let mut ui = Native {
        authority: tasks.authority.clone(),
        loop_approval: None,
        output,
        peer,
        lease,
        live,
        rx: &rx,
        backlog: Default::default(),
    };
    ui.emit(json!({"capability":"plan_connect_v1","text":"personal_text_v1","catalog":"plan_catalog_v1"}))?;
    let mut opened = false;
    let mut flow = None;
    let mut catalog = None;
    let mut work = text::Runtime::default();
    let mut members = member::Session::default();
    loop {
        members.expire();
        let request = if let Some(req) = ui.backlog.pop_front() {
            req
        } else {
            match rx.recv_timeout(Duration::from_millis(120)) {
                Ok(line) => {
                    if serde_json::from_slice::<Answer>(&line).is_ok() {
                        continue;
                    }
                    parse(&line)?
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Some(s) = store.as_mut() {
                        work.tick(s, &mut ui)?;
                        if let Err(e) = settle(s, &mut flow, &mut ui) {
                            ui.emit(json!({"notice":e}))?
                        }
                    }
                    continue;
                }
                Err(_) => {
                    if let Some(s) = store.as_mut() {
                        work.disconnect(s)?;
                    }
                    return Ok(());
                }
            }
        };
        // A closed document may have had requests buffered in the channel.
        // None of those requests inherits the already-running loop's grant.
        if !ui.live.load(Ordering::Acquire) {
            if let Some(s) = store.as_mut() {
                work.disconnect(s)?;
            }
            return Ok(());
        }
        let result = if request.method == "profile.personal.open" {
            (|| {
                if opened {
                    return Err(STALE);
                }
                let p: store::Project = request.params()?;
                let owner = tasks.owner()?;
                let methods = tasks.personal_readers()?;
                if store.is_none() {
                    let mut new = Store::unified(vault::Vault::open()?, &tasks.path, &owner)?;
                    new.bind_methods(methods.clone())?;
                    new.recover()?;
                    *store = Some(new);
                }
                let s = store.as_mut().ok_or(VAULT)?;
                s.bind_methods(methods)?;
                s.select_project(p)?;
                opened = true;
                Ok(json!({}))
            })()
        } else if !opened {
            Err("ERR_AUTH_REQUIRED")
        } else if let Some(s) = store.as_mut() {
            if !matches!(request.method.as_str(), "plan.disconnect" | "plan.cancel") {
                if let Err(e) = settle(s, &mut flow, &mut ui) {
                    ui.emit(json!({"notice":e}))?;
                }
            }
            if request.method != "text.stop" {
                work.settle(s)?;
            }
            if request.method.starts_with("text.") {
                if flow.is_some() {
                    Err(BUSY)
                } else if request.method == "text.loop_run" {
                    loop_host::run(tasks, s, &mut ui, &mut work, &request)
                } else if request.method.starts_with("text.loop_") {
                    Err(INVALID)
                } else {
                    work.call(s, &mut ui, &request)
                }
            } else if work.active()
                && !matches!(request.method.as_str(), "plan.status" | "model.status")
            {
                Err(BUSY)
            } else if request.method.starts_with("member.") {
                if flow.is_some() {
                    Err(BUSY)
                } else {
                    let result = members.call(tasks, s, &mut ui, &request);
                    if matches!(result, Err("ERR_BOT_UNKNOWN")) {
                        return Err(VAULT);
                    }
                    result
                }
            } else {
                handle(s, &mut flow, &mut catalog, &mut ui, &request)
            }
        } else {
            Err("ERR_AUTH_REQUIRED")
        };
        let reply = match result {
            Ok(v) => json!({"request_id":request.request_id,"result":v}),
            Err(e) => json!({"request_id":request.request_id,"error":{"code":e,"retryable":false}}),
        };
        ui.emit(reply)?;
    }
}
