//! One arbitration point per workspace. Lock order is writer -> IMMEDIATE ->
//! state. The only caller-supplied work inside state is COMMIT. No user waits,
//! connection I/O, callbacks into the service, or opening SQLite connections.
use agent_proto::{digest, local_tasks::Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

pub const RELEASED: &str = "ERR_RUN_RELEASED";
const BUSY: &str = "ERR_SERVICE_BUSY";
const TTL: u64 = 30_000;

#[cfg(test)]
mod tests;

pub fn nonce() -> Result<String> {
    let mut seed = [0u8; 32];
    getrandom::getrandom(&mut seed).map_err(|_| BUSY)?;
    Ok(agent_proto::sha256(&seed))
}
fn wall() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(u64::MAX, |v| v.as_millis() as u64)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunKey {
    pub run_ref: String,
    pub space: String,
    workspace: String,
    owner: String,
    session: Option<String>,
}
impl RunKey {
    pub fn session(mut self, session: &str) -> Self {
        self.session = Some(session.into());
        self
    }
}
#[derive(Clone, Serialize)]
pub struct Lease {
    pub run_ref: String,
    pub control_epoch: u64,
    pub renewal_proof: String,
}
#[derive(Clone)]
pub struct Background {
    pub session: String,
    pub id: String,
    pub approval: String,
    pub remaining: u32,
    pub expires_at_ms: u64,
}
struct Connection {
    id: String,
    registration: String,
    auth_epoch: u64,
    deadline: u64,
    expires: u64,
    closed: std::sync::atomic::AtomicBool,
}
#[derive(Clone)]
struct Control {
    key: RunKey,
    epoch: u64,
    issuer: Arc<Connection>,
    document: Option<Arc<AtomicBool>>,
    foreground: Option<(String, u64)>,
    background: Option<(Background, u64)>,
    policy_revision: u64,
    gate_revision: u64,
}
impl Control {
    fn active(&self) -> bool {
        self.foreground.is_some() || self.background.is_some()
    }
    fn expire(&mut self, now: u64, utc: u64) {
        let invalid = self.issuer.deadline <= now || self.issuer.expires <= utc;
        let mut changed = false;
        if invalid
            || self
                .document
                .as_ref()
                .is_some_and(|live| !live.load(Ordering::Acquire))
            || self
                .foreground
                .as_ref()
                .is_some_and(|(_, until)| *until <= now)
        {
            changed = self.foreground.take().is_some();
        }
        if invalid
            || self
                .background
                .as_ref()
                .is_some_and(|(bg, until)| *until <= now || bg.expires_at_ms <= utc)
        {
            changed |= self.background.take().is_some();
        }
        if changed {
            self.epoch += 1;
        }
    }
}
#[derive(Default)]
struct State {
    runs: HashMap<String, Control>,
    by_connection: HashMap<String, HashSet<String>>,
    revoked: HashMap<String, u64>,
}
struct Instance {
    workspace: String,
    owner: String,
    epoch: String,
    start: Instant,
    #[cfg(test)]
    offset: std::sync::atomic::AtomicU64,
    // Serial commits may share a read lease with presence(), never with
    // control changes. Nothing holding state takes the commit mutex.
    committing: Mutex<()>,
    state: RwLock<State>,
}
#[derive(Clone)]
pub struct ExecutionAuthority {
    host: Arc<Instance>,
    connection: Arc<Connection>,
    document: Option<Arc<AtomicBool>>,
}

// One read-only observation for all local roots. Never hand an authority,
// renewal proof, or mutable control to a page reader.
#[derive(PartialEq, Eq)]
pub(super) struct RunPresence {
    workspace: String,
    instance: String,
    live: HashSet<String>,
}
impl RunPresence {
    pub(super) fn owns(&self, owner: &str, space: &str, id: &str, run: &str) -> bool {
        self.live.contains(&digest(&(
            "r1-run-v1",
            &self.workspace,
            owner,
            space,
            id,
            id,
            run,
        )))
    }
}
impl ExecutionAuthority {
    pub(super) fn presence(&self) -> Result<RunPresence> {
        let state = self.checked_state()?;
        let now = self.now();
        let utc = wall();
        let mut live = HashSet::new();
        for (id, control) in state.runs.iter().filter(|(_, c)| c.active()) {
            // Apply the ordinary expiry rules to a copy only. Merely viewing
            // the center must not release, acquire or renew any lease.
            let mut current = control.clone();
            current.expire(now, utc);
            if current.active() {
                live.insert(id.clone());
            }
        }
        Ok(RunPresence {
            workspace: self.workspace().to_owned(),
            instance: self.instance_epoch().to_owned(),
            live,
        })
    }
    pub fn document(&self, live: Arc<AtomicBool>) -> Self {
        Self {
            document: Some(live),
            ..self.clone()
        }
    }
    fn issued(&self, run: &Control) -> bool {
        Arc::ptr_eq(&run.issuer, &self.connection)
            && match (&self.document, &run.document) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
    pub fn same_issuer(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.connection, &other.connection)
            && match (&self.document, &other.document) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
    // Closing a private document must fence a first dispatch even if its
    // foreground proof has not reached the main process. Other views stay live.
    pub fn close_document(&self) {
        let Some(live) = &self.document else { return };
        let Ok(mut s) = self.lock() else {
            live.store(false, Ordering::Release);
            return;
        };
        live.store(false, Ordering::Release);
        let State {
            by_connection,
            runs,
            ..
        } = &mut *s;
        if let Some(ids) = by_connection.get(&self.connection.id) {
            for id in ids {
                if let Some(r) = runs.get_mut(id) {
                    if self.issued(r) && r.foreground.take().is_some() {
                        r.epoch += 1;
                    }
                }
            }
        }
    }
    pub fn desktop(workspace: &str, owner: &str) -> Result<Self> {
        let host = Arc::new(Instance {
            workspace: workspace.into(),
            owner: owner.into(),
            epoch: nonce()?[..32].into(),
            committing: Mutex::default(),
            state: RwLock::default(),
            start: Instant::now(),
            #[cfg(test)]
            offset: Default::default(),
        });
        let registration = digest(&("r1-native-desktop", workspace, owner));
        Self::issue(host, registration, 1, u64::MAX, u64::MAX)
    }
    fn issue(
        host: Arc<Instance>,
        registration: String,
        auth_epoch: u64,
        expires: u64,
        deadline: u64,
    ) -> Result<Self> {
        let connection = Arc::new(Connection {
            id: nonce()?,
            registration,
            auth_epoch,
            expires,
            deadline,
            closed: Default::default(),
        });
        let a = Self {
            host,
            connection,
            document: None,
        };
        a.check()?;
        Ok(a)
    }
    pub fn connect(&self, registration: &str, auth_epoch: u64, expires: u64) -> Result<Self> {
        if registration.is_empty() || auth_epoch == 0 {
            return Err(RELEASED);
        }
        let deadline = self.now().saturating_add(expires.saturating_sub(wall()));
        Self::issue(
            self.host.clone(),
            registration.into(),
            auth_epoch,
            expires,
            deadline,
        )
    }
    pub fn reconnect(&self) -> Result<Self> {
        let c = &self.connection;
        Self::issue(
            self.host.clone(),
            c.registration.clone(),
            c.auth_epoch,
            c.expires,
            c.deadline,
        )
    }
    pub fn workspace(&self) -> &str {
        &self.host.workspace
    }
    pub fn expires_at(&self) -> u64 {
        self.connection.expires
    }
    pub fn instance_epoch(&self) -> &str {
        &self.host.epoch
    }
    pub fn connection_id(&self) -> &str {
        &self.connection.id
    }
    pub fn registration(&self) -> &str {
        &self.connection.registration
    }
    pub(super) fn authorization_epoch(&self) -> u64 {
        self.connection.auth_epoch
    }
    pub fn client_id(&self) -> String {
        digest(&("desktop-client-v1", self.workspace(), &self.host.owner))
    }
    pub fn key(&self, owner: &str, space: &str, root: &str, task: &str, run: &str) -> RunKey {
        RunKey {
            run_ref: digest(&("r1-run-v1", self.workspace(), owner, space, root, task, run)),
            workspace: self.workspace().into(),
            owner: owner.into(),
            space: space.into(),
            session: None,
        }
    }
    fn now(&self) -> u64 {
        let ms = self.host.start.elapsed().as_millis() as u64;
        #[cfg(test)]
        let ms = ms + self.host.offset.load(std::sync::atomic::Ordering::Relaxed);
        ms
    }
    fn lock(&self) -> Result<RwLockWriteGuard<'_, State>> {
        let guard = self.host.state.write().map_err(|_| RELEASED)?;
        if self.host.committing.is_poisoned() {
            return Err(RELEASED);
        }
        Ok(guard)
    }
    fn current(&self, s: &State) -> Result<()> {
        let c = &self.connection;
        if c.closed.load(std::sync::atomic::Ordering::Relaxed)
            || self
                .document
                .as_ref()
                .is_some_and(|live| !live.load(Ordering::Acquire))
            || s.revoked
                .get(&c.registration)
                .is_some_and(|e| *e >= c.auth_epoch)
            || self.now() >= c.deadline
            || wall() >= c.expires
        {
            return Err(RELEASED);
        }
        Ok(())
    }
    // Read-only authorization (including creation of a scoped caller) must
    // not hold the Store mutex waiting for another connection's disk flush.
    fn checked_state(&self) -> Result<RwLockReadGuard<'_, State>> {
        let state = self.host.state.read().map_err(|_| RELEASED)?;
        if self.host.committing.is_poisoned() {
            return Err(RELEASED);
        }
        self.current(&state)?;
        Ok(state)
    }
    pub fn check(&self) -> Result<()> {
        self.checked_state().map(drop)
    }
    /// Serialize the final COMMIT with connection expiry, disconnect and
    /// revocation. The caller already holds the writer transaction.
    pub fn commit_if_current(&self, commit: impl FnOnce() -> Result<()>) -> Result<()> {
        let turn = self.host.committing.lock().map_err(|_| RELEASED)?;
        let s = self.host.state.read().map_err(|_| RELEASED)?;
        // Release (and on unwind poison) the commit turn before state.
        let _turn = turn;
        self.current(&s)?;
        commit()
    }
    fn scope(&self, k: &RunKey) -> Result<()> {
        // The portable compatibility pipe opens its single owner-bound Store
        // at the first hello. On Windows the ledger owner is pinned at startup.
        let pinned = cfg!(windows) || !self.host.owner.is_empty();
        if k.workspace != self.host.workspace
            || k.owner.is_empty()
            || pinned && k.owner != self.host.owner
            || k.space.is_empty()
        {
            return Err(RELEASED);
        }
        Ok(())
    }
    pub fn inspect(&self, k: &RunKey) -> Result<(u64, bool)> {
        self.scope(k)?;
        let mut s = self.lock()?;
        self.current(&s)?;
        Ok(self.status(&mut s, k))
    }
    fn status(&self, s: &mut State, k: &RunKey) -> (u64, bool) {
        s.runs.get_mut(&k.run_ref).map_or((0, false), |r| {
            r.expire(self.now(), wall());
            (r.epoch, r.active())
        })
    }
    pub fn gate(
        &self,
        k: &RunKey,
        expected: u64,
        revision: u64,
        unowned: bool,
        commit: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        self.scope(k)?;
        let mut s = self.lock()?;
        self.current(&s)?;
        let (epoch, active) = self.status(&mut s, k);
        if epoch != expected || unowned && active {
            return Err(RELEASED);
        }
        commit()?;
        if let Some(r) = s.runs.get_mut(&k.run_ref) {
            r.gate_revision = revision;
        }
        Ok(())
    }
    pub fn acquire(
        &self,
        k: &RunKey,
        policy: u64,
        gate: u64,
        bg: Option<Background>,
        commit: impl FnOnce() -> Result<()>,
    ) -> Result<Lease> {
        self.install(k, 0, policy, gate, bg, commit)
    }
    pub fn takeover(
        &self,
        k: &RunKey,
        expected: u64,
        policy: u64,
        gate: u64,
        commit: impl FnOnce() -> Result<()>,
    ) -> Result<Lease> {
        self.install(k, expected, policy, gate, None, commit)
    }
    fn install(
        &self,
        k: &RunKey,
        expected: u64,
        policy: u64,
        gate: u64,
        bg: Option<Background>,
        commit: impl FnOnce() -> Result<()>,
    ) -> Result<Lease> {
        self.scope(k)?;
        let proof = nonce()?;
        let mut s = self.lock()?;
        self.current(&s)?;
        if self.status(&mut s, k) != (expected, false) {
            return Err(RELEASED);
        }
        let now = self.now();
        let utc = wall();
        let mut background = None;
        if let Some(b) = bg {
            if b.approval.is_empty()
                || b.id.is_empty()
                || b.session.is_empty()
                || !(1..=6).contains(&b.remaining)
                || b.expires_at_ms <= utc
                || b.expires_at_ms > utc.saturating_add(600_000)
                || k.session.as_ref().is_some_and(|s| s != &b.session)
            {
                return Err(RELEASED);
            }
            for r in s.runs.values_mut() {
                r.expire(now, utc);
                if r.background.is_some() {
                    return Err(BUSY);
                }
            }
            let end = now + (b.expires_at_ms - utc);
            background = Some((b, end));
        }
        let epoch = expected + 1;
        let run = Control {
            key: k.clone(),
            issuer: self.connection.clone(),
            document: self.document.clone(),
            epoch,
            policy_revision: policy,
            gate_revision: gate,
            foreground: Some((proof.clone(), now + TTL)),
            background,
        };
        commit()?;
        s.runs.insert(k.run_ref.clone(), run);
        s.by_connection
            .entry(self.connection.id.clone())
            .or_default()
            .insert(k.run_ref.clone());
        Ok(Lease {
            run_ref: k.run_ref.clone(),
            control_epoch: epoch,
            renewal_proof: proof,
        })
    }
    pub fn lease(&self, k: &RunKey) -> Option<Lease> {
        let mut s = self.lock().ok()?;
        self.current(&s).ok()?;
        let r = s.runs.get_mut(&k.run_ref)?;
        r.expire(self.now(), wall());
        if !self.issued(r) || r.key != *k {
            return None;
        }
        Some(Lease {
            run_ref: k.run_ref.clone(),
            control_epoch: r.epoch,
            renewal_proof: r.foreground.as_ref()?.0.clone(),
        })
    }
    pub fn renew(&self, id: &str, epoch: u64, proof: &str) -> Result<()> {
        let mut s = self.lock()?;
        self.current(&s)?;
        let r = s.runs.get_mut(id).ok_or(RELEASED)?;
        let now = self.now();
        r.expire(now, wall());
        let (secret, until) = r.foreground.as_mut().ok_or(RELEASED)?;
        if !Arc::ptr_eq(&r.issuer, &self.connection) || r.epoch != epoch || secret != proof {
            return Err(RELEASED);
        }
        *until = now + TTL;
        Ok(())
    }
    pub fn release(&self, id: &str, epoch: u64) -> Result<()> {
        let mut s = self.lock()?;
        if let Some(r) = s.runs.get_mut(id) {
            if Arc::ptr_eq(&r.issuer, &self.connection)
                && r.epoch == epoch
                && r.foreground.take().is_some()
            {
                r.epoch += 1
            }
        }
        Ok(())
    }
    pub fn release_key(&self, k: &RunKey) {
        if let Ok(mut s) = self.lock() {
            if let Some(r) = s.runs.get_mut(&k.run_ref) {
                if self.issued(r) && r.active() {
                    r.foreground = None;
                    r.background = None;
                    r.epoch += 1;
                }
            }
        }
    }
    pub fn disconnect(&self) {
        if let Ok(mut s) = self.lock() {
            self.connection
                .closed
                .store(true, std::sync::atomic::Ordering::Relaxed);
            if let Some(ids) = s.by_connection.remove(&self.connection.id) {
                for id in ids {
                    if let Some(r) = s.runs.get_mut(&id) {
                        if Arc::ptr_eq(&r.issuer, &self.connection) && r.foreground.take().is_some()
                        {
                            r.epoch += 1
                        }
                    }
                }
            }
        }
    }
    pub fn revoke(&self, registration: &str, auth_epoch: u64) -> Result<()> {
        let mut s = self.lock()?;
        let e = s.revoked.entry(registration.into()).or_default();
        *e = (*e).max(auth_epoch);
        for r in s.runs.values_mut() {
            if r.issuer.registration == registration
                && r.issuer.auth_epoch <= auth_epoch
                && r.active()
            {
                r.foreground = None;
                r.background = None;
                r.epoch += 1;
            }
        }
        Ok(())
    }
    pub fn claim_local(
        &self,
        k: &RunKey,
        epoch: u64,
        gate: u64,
        commit: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let mut s = self.lock()?;
        self.current(&s)?;
        let r = s.runs.get_mut(&k.run_ref).ok_or(RELEASED)?;
        r.expire(self.now(), wall());
        if !self.issued(r)
            || r.key != *k
            || r.foreground.is_none()
            || r.epoch != epoch
            || r.gate_revision != gate
        {
            return Err(RELEASED);
        }
        commit()
    }
    pub fn authorize(&self, k: &RunKey, commit: impl FnOnce() -> Result<()>) -> Result<()> {
        self.claim(k, None, false, commit)
    }
    pub fn charge(&self, k: &RunKey, commit: impl FnOnce() -> Result<()>) -> Result<()> {
        self.claim(k, None, true, commit)
    }
    pub fn claim(
        &self,
        k: &RunKey,
        expected: Option<(u64, u64, u64)>,
        charge: bool,
        commit: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let mut s = self.lock()?;
        let r = s.runs.get_mut(&k.run_ref).ok_or(RELEASED)?;
        r.expire(self.now(), wall());
        if !self.issued(r)
            || r.key != *k
            || !r.active()
            || expected.is_some_and(|v| v != (r.epoch, r.policy_revision, r.gate_revision))
        {
            return Err(RELEASED);
        }
        if charge
            && r.background
                .as_ref()
                .is_some_and(|(bg, _)| bg.remaining == 0)
        {
            return Err(RELEASED);
        }
        commit()?;
        if charge {
            if let Some((bg, _)) = &mut r.background {
                bg.remaining -= 1;
            }
        }
        Ok(())
    }
    pub fn background(&self) -> Option<Value> {
        let mut s = self.lock().ok()?;
        for r in s.runs.values_mut() {
            r.expire(self.now(), wall());
            if r.issuer.registration == self.connection.registration {
                if let Some((b, _)) = &r.background {
                    return Some(json!({"space":r.key.space,"session":b.session,"id":b.id}));
                }
            }
        }
        None
    }
    pub fn release_background(&self) {
        if let Ok(mut s) = self.lock() {
            for r in s.runs.values_mut() {
                if Arc::ptr_eq(&r.issuer, &self.connection) && r.background.take().is_some() {
                    r.foreground = None;
                    r.epoch += 1;
                }
            }
        }
    }
}
