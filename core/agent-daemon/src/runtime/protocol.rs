#[path = "attach.rs"]
pub(crate) mod attach;
mod checklist;
#[cfg(test)]
mod flow_tests;
mod observer;
use super::{
    registry::{Grant, Registry},
    transport::*,
    *,
};
use crate::{desktop::handoff as pipe, personal::vault::secure};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use serde::Deserialize;
use std::{
    fs::File,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hello {
    #[serde(rename = "type")]
    kind: String,
    protocol: String,
    min: u32,
    max: u32,
}
fn compatible(h: &Hello) -> bool {
    h.kind == "hello" && h.protocol == "centaurus.runtime" && h.min <= 1 && h.max >= 1
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    op: String,
    project: Option<String>,
    desktop: Option<attach::Desktop>,
    public_key: Option<String>,
    signature: Option<String>,
    restore: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Welcome {
    #[serde(rename = "type")]
    kind: String,
    protocol: String,
    version: u32,
    instance_epoch: String,
    nonce: String,
    pairing: Vec<String>,
}
fn proof(
    epoch: &str,
    nonce: &str,
    op: &str,
    restore: bool,
    client: (u32, u64),
    server: (u32, u64),
    tag: &str,
    key: &str,
    project: Option<&str>,
) -> String {
    let proof = agent_proto::digest(&(
        "centaurus.runtime.v1",
        epoch,
        nonce,
        op,
        restore,
        client,
        server,
        tag,
        key,
    ));
    match project {
        None => proof,
        Some(id) => agent_proto::digest(&("runtime.project.v1", proof, id)),
    }
}
type Service = Arc<Mutex<crate::local_tasks::Service>>;
struct State {
    work: checklist::Work,
    authority: agent_storage::local_tasks::authority::ExecutionAuthority,
    pins: Arc<root::Pins>,
    epoch: String,
    tag: String,
    workspace: String,
    stop: AtomicBool,
    registry: Arc<Mutex<Registry>>,
    limits: limits::Limits,
    reads: Arc<limits::Readers>,
    lite: Arc<lite::Lite>,
    mode: &'static str,
}
impl State {
    fn open(&self) -> bool {
        !self.stop.load(Ordering::Acquire)
    }
    fn grant(&self, key: &str) -> Result<Option<Grant>> {
        self.registry.lock().map_err(|_| DENIED)?.lookup(key)
    }
    fn pairing_project(&self, project: Option<&str>) -> Result<Option<String>> {
        let Some(space) = project else {
            return Ok(None);
        };
        let pool = self.work.readers.clone();
        let owner = self.authority.clone();
        let space = space.to_owned();
        self.reads
            .read(move || pool.open(&owner)?.pairing_project(&space))
            .map(Some)
            .map_err(|_| DENIED)
    }
    fn session(&self, f: &mut File, peer: &Peer, mut ticket: limits::Ticket) -> Result<()> {
        let live = || self.open() && peer.alive();
        let hello = recv::<Hello>(f, SHORT, live);
        if !hello.as_ref().is_ok_and(compatible) {
            return send(
                f,
                &json!({"type":"error","code":"protocol_incompatible","min":1,"max":1}),
            );
        }
        let nonce = random(32)?;
        send(
            f,
            &json!({"type":"hello.ok","protocol":"centaurus.runtime","version":1,"instance_epoch":self.epoch,"nonce":nonce,"pairing":["native"]}),
        )?;
        // Sign the connection's exact capability before exposing any private scope.
        let req: Request = recv(f, SHORT, live)?;
        let project = req.project.as_deref();
        if project.is_some_and(|id| {
            !agent_proto::local_tasks::hex(id, 32) || req.desktop.is_some() || req.op == "probe"
        }) {
            return Err(INVALID);
        }
        if ticket.control() != (req.op == "client.revoke") {
            return Err(INVALID);
        }
        if let Some(desktop) = req.desktop {
            if req.op != "desktop.attach"
                || req.public_key.is_some()
                || req.signature.is_some()
                || req.restore.is_some()
            {
                return Err(INVALID);
            }
            return self.attach_desktop(f, peer, ticket, desktop, &nonce);
        }
        if req.op == "probe" {
            return Ok(());
        }
        let (Some(key), Some(sig)) = (req.public_key, req.signature) else {
            return Err("pairing_required");
        };
        let restore = req.restore.unwrap_or(false);
        let challenge = proof(
            &self.epoch,
            &nonce,
            &req.op,
            restore,
            identity(peer),
            own()?,
            &self.tag,
            &key,
            project,
        );
        let pk = B64.decode(&key).map_err(|_| DENIED)?;
        if B64.encode(&pk) != key {
            return Err(DENIED);
        }
        UnparsedPublicKey::new(&ED25519, pk)
            .verify(challenge.as_bytes(), &B64.decode(sig).map_err(|_| DENIED)?)
            .map_err(|_| DENIED)?;
        if !live() {
            return Err(DENIED);
        }
        if req.op == "ClientPairing" {
            let (old, current) = {
                let db = self.registry.lock().map_err(|_| DENIED)?;
                (db.lookup(&key)?, db.current(project)?)
            };
            if old
                .as_ref()
                .is_some_and(|g| g.project.as_deref() != project)
            {
                return Err(DENIED);
            }
            if !restore
                && old.as_ref().is_some_and(|g| {
                    g.state == "revoked" || g.until <= registry::now().unwrap_or(0)
                })
            {
                return send(
                    f,
                    &json!({"type":"error","code":"pairing_required","replace_key":true}),
                );
            }
            let until = match old.as_ref() {
                Some(g) if restore && g.state == "frozen" && g.until > registry::now()? => g.until,
                Some(g) if !restore && g.state == "active" && g.until > registry::now()? => {
                    return self.describe(f, &key, g, false)
                }
                None if !restore => registry::now()? + registry::TTL,
                _ => return Err("pairing_required"),
            };
            // Restore never relies on a signature for a generic request. Bind a
            // second proof to the exact frozen record and its original expiration.
            let pairing_proof = if let Some(g) = &old {
                let challenge = agent_proto::digest(&(
                    "restore-v1",
                    &challenge,
                    random(32)?,
                    &self.workspace,
                    &g.id,
                    g.epoch,
                    g.until,
                    lite::capabilities(g.checklist, g.history, project.is_some()),
                ));
                send(
                    f,
                    &json!({"type":"restore.challenge","challenge":challenge}),
                )?;
                let response: RestoreProof = recv(f, SHORT, live)?;
                UnparsedPublicKey::new(&ED25519, B64.decode(&key).map_err(|_| DENIED)?)
                    .verify(
                        challenge.as_bytes(),
                        &B64.decode(response.signature).map_err(|_| DENIED)?,
                    )
                    .map_err(|_| DENIED)?;
                challenge
            } else {
                challenge
            };
            let project_name = self.pairing_project(project)?;
            let active = Arc::new(AtomicBool::new(true));
            let remaining = until.saturating_sub(registry::now()?).clamp(0, 120_000);
            if remaining == 0 {
                return Err("cancelled");
            }
            let deadline = Instant::now() + Duration::from_millis(remaining as u64);
            let reply = self.lite.pairing(
                lite::Pairing {
                    project: project.zip(project_name.as_deref()),
                    instance_epoch: &self.epoch,
                    connection_id: &nonce,
                    proof: &pairing_proof,
                    workspace: &self.workspace,
                    pid: identity(peer).0,
                    public_key: &key,
                    restore: old.as_ref(),
                    current: current.as_ref(),
                    valid_until: until,
                },
                active.clone(),
                deadline,
            )?;
            let receipt = loop {
                if !live()
                    || disconnected(f)
                    || Instant::now() >= deadline
                    || registry::now().map_or(true, |now| now >= until)
                    || self.grant(&key).ok().as_ref() != Some(&old)
                {
                    break None;
                }
                match reply.recv_timeout(Duration::from_millis(80)) {
                    Ok(x) => break Some(x),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    _ => break None,
                }
            };
            if receipt.is_none() || Instant::now() >= deadline || !live() || disconnected(f) {
                active.store(false, Ordering::Release);
                return Err("cancelled");
            }
            if self.pairing_project(project)? != project_name {
                return Err("cancelled");
            }
            let mut db = self.registry.lock().map_err(|_| DENIED)?;
            self.pins.verify()?;
            if db.current(project)? != current || !live() || Instant::now() >= deadline {
                return Err("cancelled");
            }
            let g = db.commit_pair(
                &key,
                project,
                old.as_ref(),
                until,
                registry::Decision::Native {
                    authority: &self.authority,
                    previous: current.as_ref(),
                    receipt: receipt.ok_or("cancelled")?,
                    peer,
                    stopping: &self.stop,
                },
            )?;
            active.store(false, Ordering::Release);
            drop(db);
            return send(
                f,
                &json!({"type":"paired","registration_id":g.id,"auth_epoch":g.epoch}),
            );
        }
        if restore {
            return Err(INVALID);
        }
        if req.op == "client.revoke" {
            // Reserved at admission, independent of ordinary read workers.
            let mut db = self.registry.lock().map_err(|_| DENIED)?;
            let g = db.lookup(&key)?.ok_or("pairing_required")?;
            if g.project.as_deref() != project {
                return Err(DENIED);
            }
            self.authority.revoke(&g.id, g.epoch as u64)?;
            db.revoke(&key, &g)?;
            drop(db);
            return send(f, &json!({"type":"revoked"}));
        }
        let registry = self.registry.clone();
        let k = key.clone();
        let grant = self
            .reads
            .read(move || registry.lock().map_err(|_| DENIED)?.active(&k))?;
        if grant.project.as_deref() != project {
            return Err(DENIED);
        }
        ticket.authenticated();
        let observe = req.op == "client.observe.v1" && grant.project.is_some();
        if (observe || req.op == "checklist.local.v1") && grant.checklist {
            let a = self
                .authority
                .connect(&grant.id, grant.epoch as u64, grant.until as u64)?;
            self.describe(f, &key, &grant, observe)?;
            return self.checklist(f, peer, &key, grant, a, observe);
        }
        if req.op != "session.describe" {
            return Err("capability_unavailable");
        }
        self.describe(f, &key, &grant, false)
    }
    fn describe(&self, f: &mut File, key: &str, expected: &Grant, observe: bool) -> Result<()> {
        let db = self.registry.lock().map_err(|_| DENIED)?;
        self.pins.verify()?;
        let current = db.active(key)?;
        if current != *expected || !self.open() {
            return Err(DENIED);
        }
        drop(db);
        let role = if current.project.is_some() {
            "runtime.project.v1"
        } else {
            "runtime.native.v1"
        };
        let mut result = json!({"type":"session.describe","host_mode":self.mode,"session_id":random(16)?,
            "registration_id":current.id,"auth_epoch":current.epoch,"valid_until":current.until,
            "client_id":agent_proto::digest(&(role,key)),
            "capabilities":lite::capabilities(current.checklist,current.history,current.project.is_some()).split(',').collect::<Vec<_>>()});
        if let Some(space) = current.project {
            result["project"] = json!(space);
        }
        if observe {
            result["capabilities"] = json!(observer::CAPABILITIES);
            result["protocol"] = json!("centaurus.runtime");
            result["version"] = json!(1);
        }
        send(f, &result)
    }
}
pub struct Host {
    application: Result<application::Application>,
    shared: Arc<State>,
    join: Option<thread::JoinHandle<Result<()>>>,
}
impl Host {
    pub fn start(
        r: &Root,
        ledger: &Ledger,
        config: Config,
        mode: &'static str,
        limits: limits::Limits,
        service: Service,
    ) -> Result<Self> {
        // Only the isolated Rust unit-test host invoked by the desktop tests
        // can drive its own private, non-interactive Win32 desktop.
        #[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
        let ui = if mode == "desktop" && config.isolated {
            lite::Lite::automated()?
        } else {
            lite::Lite::start()?
        };
        #[cfg(not(all(test, debug_assertions, feature = "runtime-isolation")))]
        let ui = lite::Lite::start()?;
        Self::with_ui(r, ledger, config, mode, limits, ui, service)
    }
    fn with_ui(
        r: &Root,
        ledger: &Ledger,
        config: Config,
        mode: &'static str,
        limits: limits::Limits,
        lite: lite::Lite,
        service: Service,
    ) -> Result<Self> {
        let tag = tag(r)?;
        let mut listener = pipe::server(&tag).map_err(|_| BUSY)?;
        let trust = Trust::new()?;
        let epoch = ledger.authority.instance_epoch().to_owned();
        let lite = Arc::new(lite);
        let application = application::Application::start(&config, lite.clone());
        let db = Registry::start(config, &ledger.workspace, &ledger.owner, &epoch)?;
        let shared = Arc::new(State {
            work: checklist::Work::new(ledger, service)?,
            authority: ledger.authority.clone(),
            pins: ledger.pins.clone(),
            epoch,
            tag,
            workspace: ledger.workspace.clone(),
            stop: AtomicBool::new(false),
            registry: Arc::new(Mutex::new(db)),
            limits,
            reads: Arc::new(limits::Readers::new()?),
            lite,
            mode,
        });
        let s = shared.clone();
        let join = thread::Builder::new()
            .name("runtime-discovery".into())
            .spawn(move || {
                let mut workers: Vec<thread::JoinHandle<()>> = vec![];
                let result = (|| -> Result<()> {
                    while s.open() {
                        for i in (0..workers.len()).rev() {
                            if workers[i].is_finished() {
                                workers.swap_remove(i).join().map_err(|_| DENIED)?;
                            }
                        }
                        match pipe::wait(&listener, || s.open()) {
                            Ok(false) => break,
                            // A client may exit before ConnectNamedPipe observes it. Reset only
                            // this introduction. The first-instance handle must stay reserved.
                            Err(_) if s.open() => {
                                disconnect(&listener);
                                thread::sleep(TICK);
                                continue;
                            }
                            Err(_) => break,
                            Ok(true) => {}
                        }
                        s.pins.verify()?;
                        let intro = offer(&mut listener, &trust, || s.open());
                        disconnect(&listener);
                        if let Ok((mut f, peer, control)) = intro {
                            let Ok(ticket) = s.limits.admit(limits::SESSION, control, true) else {
                                let _ = send(&mut f, &json!({"type":"error","code":"busy"}));
                                continue;
                            };
                            if send(&mut f, &json!({"type":"connected"})).is_err() {
                                continue;
                            }
                            let state = s.clone();
                            workers.push(
                                thread::Builder::new()
                                    .name("runtime-connection".into())
                                    .spawn(move || {
                                        if let Err(code) = state.session(&mut f, &peer, ticket) {
                                            let _ =
                                                send(&mut f, &json!({"type":"error","code":code}));
                                        }
                                    })
                                    .map_err(|_| BUSY)?,
                            );
                        }
                    }
                    Ok(())
                })();
                s.stop.store(true, Ordering::Release);
                // A failed join must not detach the other sessions.
                workers.into_iter().fold(result, |outcome, worker| {
                    outcome.and(worker.join().map_err(|_| DENIED))
                })
            })
            .map_err(|_| BUSY)?;
        Ok(Self {
            application,
            shared,
            join: Some(join),
        })
    }
    pub(crate) fn application(&self) -> Result<application::Application> {
        self.application.clone()
    }
    pub(crate) fn desktop_lite(&self) -> Option<Arc<lite::Lite>> {
        (self.shared.mode == "desktop" && self.open()).then(|| self.shared.lite.clone())
    }
    pub(crate) fn read_pool(&self) -> Arc<limits::Readers> {
        self.shared.reads.clone()
    }
    pub(crate) fn readers(&self) -> agent_storage::local_tasks::store::checklist::reader::Readers {
        self.shared.work.readers.clone()
    }
    pub fn epoch(&self) -> &str {
        &self.shared.epoch
    }
    pub(super) fn open(&self) -> bool {
        self.shared.open()
    }
    pub fn close_admission(&self) {
        self.shared.stop.store(true, Ordering::Release);
    }
    pub fn stop(&mut self) -> Result<()> {
        self.close_admission();
        if let Some(h) = self.join.take() {
            // Both domains must attempt shutdown. An unavailable application
            // at startup owns no writer. A live one's finish must be observed.
            let settings = match &self.application {
                Ok(app) => app.stop(),
                Err(_) => Ok(()),
            };
            let joined = h.join().unwrap_or(Err(DENIED));
            joined.and(self.shared.work.drain())?;
            self.shared.registry.lock().map_err(|_| DENIED)?.finish()?;
            settings?;
        }
        Ok(())
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreProof {
    signature: String,
}
fn keypair(
    config: &mut Config,
    r: &Root,
    project: Option<&str>,
    create: bool,
    replace: Option<&[u8]>,
) -> Result<Ed25519KeyPair> {
    // Only discovery is scoped to the interactive Windows session. A later
    // logon by the same SID must still be able to prove the original key.
    let app = root::key(&root::directory(&config.path)?)?;
    let id = agent_proto::digest(&(
        "workspace-key-v1",
        pipe::identity()?.0,
        app.0,
        app.1,
        r.id.0,
        r.id.1,
    ));
    let id = match project {
        Some(p) if agent_proto::local_tasks::hex(p, 32) => {
            agent_proto::digest(&("project-key-v1", &id, p))
        }
        Some(_) => return Err(INVALID),
        None => id,
    };
    let dir = config.path.join("clients");
    let _guard = root::private(&dir)?;
    let path = dir.join(format!("{id}.dpapi"));
    if let Some(expected) = replace {
        let previous = keypair(config, r, project, false, None)?;
        if !create || previous.public_key().as_ref() != expected {
            return Err(DENIED);
        }
    }
    if create && (replace.is_some() || !root::exists(&path)?) {
        let rng = ring::rand::SystemRandom::new();
        let key = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| DENIED)?;
        let bytes = secure::dpapi(key.as_ref(), id.as_bytes(), true).map_err(|_| DENIED)?;
        let tmp = dir.join(random(16)?);
        root::fresh(&tmp, &bytes)?;
        if secure::publish(&tmp, &path, replace.is_some()).is_err() {
            std::fs::remove_file(tmp).map_err(|_| DENIED)?;
            return Err(BUSY);
        }
    }
    if !root::exists(&path)? {
        return Err("pairing_required");
    }
    let bytes = Zeroizing::new(
        secure::dpapi(&root::read(&path, 16384)?, id.as_bytes(), false).map_err(|_| DENIED)?,
    );
    Ed25519KeyPair::from_pkcs8(&bytes).map_err(|_| DENIED)
}
pub fn client(root: &Root, app: Option<&Path>, action: &str) -> Result<Value> {
    invoke(root, app, action, None, None)
}
// A non-error restore response is not authoritative until this client has
// signed the separate proof bound to the frozen registration.
fn restore_challenge(response: &Value, restore: bool) -> Result<Option<&str>> {
    match response["type"].as_str() {
        Some("restore.challenge")
            if restore && response.as_object().is_some_and(|v| v.len() == 2) =>
        {
            response["challenge"]
                .as_str()
                .filter(|s| agent_proto::local_tasks::hex(s, 64))
                .map(Some)
                .ok_or(DENIED)
        }
        Some("restore.challenge") => Err(DENIED),
        Some("error") => Ok(None),
        _ if restore => Err(DENIED),
        _ => Ok(None),
    }
}
pub(super) fn invoke(
    root: &Root,
    app: Option<&Path>,
    action: &str,
    project: Option<&str>,
    replace: Option<&[u8]>,
) -> Result<Value> {
    let cmd = if action == "checklist" {
        Some(client::parse(&line(&mut io::stdin().lock(), 4095)?)?)
    } else {
        None
    };
    let (mut f, peer) = dial(root, action == "revoke")?;
    send(
        &mut f,
        &json!({"type":"hello","protocol":"centaurus.runtime","min":1,"max":1}),
    )?;
    let hello: Welcome = recv(&mut f, SHORT, || peer.alive()).map_err(|e| {
        if e == INVALID {
            "protocol_incompatible"
        } else {
            e
        }
    })?;
    if hello.kind != "hello.ok"
        || hello.protocol != "centaurus.runtime"
        || hello.version != 1
        || hello.pairing != ["native"]
        || !agent_proto::local_tasks::hex(&hello.nonce, 64)
        || !agent_proto::local_tasks::hex(&hello.instance_epoch, 32)
    {
        return Err("protocol_incompatible");
    }
    if action == "connect" {
        send(&mut f, &json!({"op":"probe"}))?;
        return Ok(
            json!({"type":"hello.ok","protocol":hello.protocol,"version":1,"instance_epoch":hello.instance_epoch,"pairing":hello.pairing}),
        );
    }
    let op = match action {
        "pair" | "restore" => "ClientPairing",
        "status" => "session.describe",
        "checklist" => "checklist.local.v1",
        "observe" if project.is_some() => "client.observe.v1",
        "revoke" => "client.revoke",
        _ => return Err(INVALID),
    };
    let restore = action == "restore";
    let mut config = Config::open(app)?;
    let signing = keypair(&mut config, root, project, action == "pair", replace)?;
    let key = B64.encode(signing.public_key().as_ref());
    let hash = proof(
        &hello.instance_epoch,
        &hello.nonce,
        op,
        restore,
        own()?,
        identity(&peer),
        &tag(root)?,
        &key,
        project,
    );
    let signature = B64.encode(signing.sign(hash.as_bytes()).as_ref());
    let mut request = json!({"op":op,"public_key":key,"restore":restore,"signature":signature});
    if let Some(space) = project {
        request["project"] = json!(space);
    }
    send(&mut f, &request)?;
    let result: Value = recv(&mut f, Duration::from_secs(125), || peer.alive())?;
    if let Some(digest) = restore_challenge(&result, restore)? {
        send(
            &mut f,
            &json!({"signature":B64.encode(signing.sign(digest.as_bytes()).as_ref())}),
        )?;
        let reply: Value = recv(&mut f, Duration::from_secs(125), || peer.alive())?;
        return match reply["type"].as_str() {
            Some("paired" | "error") => Ok(reply),
            _ => Err(DENIED),
        };
    }
    if action == "pair"
        && replace.is_none()
        && result == json!({"type":"error","code":"pairing_required","replace_key":true})
    {
        drop(f);
        return invoke(
            root,
            app,
            action,
            project,
            Some(signing.public_key().as_ref()),
        );
    }
    if action == "observe" && result["type"] == "session.describe" {
        return observer::run(&mut f, &peer, project.ok_or(INVALID)?, result);
    }
    if let Some(command) = cmd {
        if result["type"] == "session.describe" {
            if project != result["project"].as_str() {
                return Err(DENIED);
            }
            return client::run(&mut f, &peer, &config, &result, command);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        process::{Command, Stdio},
    };
    #[test]
    fn restore_never_accepts_success_without_a_second_challenge() {
        let digest = random(32).unwrap();
        let challenge = json!({"type":"restore.challenge","challenge":digest});
        assert_eq!(
            restore_challenge(&challenge, true),
            Ok(Some(digest.as_str()))
        );
        assert_eq!(restore_challenge(&challenge, false), Err(DENIED));
        for malformed in [
            json!({"type":"paired"}),
            json!({"type":"session.describe"}),
            json!({"type":"restore.challenge","challenge":"x"}),
            json!({"type":"restore.challenge","challenge":digest,"extra":true}),
            Value::Null,
        ] {
            assert_eq!(restore_challenge(&malformed, true), Err(DENIED));
        }
        assert_eq!(
            restore_challenge(&json!({"type":"error","code":"pairing_required"}), true),
            Ok(None)
        );
        assert_eq!(
            restore_challenge(&json!({"type":"paired"}), false),
            Ok(None)
        );
    }
    #[test]
    fn negotiation() {
        let hello = |min, max| {
            serde_json::from_value::<Hello>(
                json!({"type":"hello","protocol":"centaurus.runtime","min":min,"max":max}),
            )
            .unwrap()
        };
        assert!(compatible(&hello(1, 1)));
        assert!(!compatible(&hello(2, 3)));
        assert!(!compatible(&hello(0, 0)));
        assert!(serde_json::from_str::<Hello>(
            r#"{"type":"hello","protocol":"centaurus.runtime","min":1,"min":2,"max":3}"#
        )
        .is_err());
        assert!(
            serde_json::from_str::<Request>(r#"{"op":"ClientPairing","approve":true}"#).is_err()
        );
    }
    #[test]
    fn host_stop_retires_application_even_with_a_retained_handle_and_reports_failures() {
        let tmp = super::super::tests::Temp::new();
        let app = super::super::tests::Temp::new();
        let root = tmp.root();
        let _guard = root.lock().unwrap();
        let ledger = root::init(&root, None).unwrap();
        for fail in [false, true] {
            let mut host = Host::with_ui(
                &root,
                &ledger,
                Config::open(Some(&app.0)).unwrap(),
                "standalone",
                Default::default(),
                lite::Lite::spawn(|_| false).unwrap(),
                Arc::new(Mutex::new(crate::local_tasks::Service::new(
                    tmp.0.join("project-tasks/tasks.sqlite3"),
                ))),
            )
            .unwrap();
            let retained = host.application().unwrap();
            let endpoint = app.0.join("preferences.endpoint");
            if fail {
                // Losing the signed-in writer's announcement prevents a
                // verifiable retirement and must leave the marker unclean.
                fs::remove_file(&endpoint).unwrap();
            }
            assert_eq!(host.stop().is_err(), fail);
            assert!(!endpoint.exists());
            assert!(retained
                .handle(json!({"op":"settings.locale.get"}))
                .is_err());
            assert!(!endpoint.exists());
            let reader = rusqlite::Connection::open_with_flags(
                app.0.join("preferences-v1.sqlite3"),
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .unwrap();
            let clean: bool = reader
                .query_row("SELECT clean_shutdown FROM app_writer_state", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(clean, !fail);
        }
    }
    fn unauthenticated(root: &Root, old: bool) -> Result<Value> {
        let (mut pipe, peer) = dial(root, false)?;
        let protocol = if old {
            "task_space_v1"
        } else {
            "centaurus.runtime"
        };
        send(
            &mut pipe,
            &json!({"type":"hello","protocol":protocol,"min":1,"max":1}),
        )?;
        if !old {
            // Welcome denies unknown fields, including any private metadata.
            let _: Welcome = recv(&mut pipe, SHORT, || peer.alive())?;
            send(&mut pipe, &json!({"op":"space.list"}))?;
        }
        recv(&mut pipe, SHORT, || peer.alive())
    }
    // The parent test drives only its own synthetic profile's native window.
    // The child goes through the ordinary pipe, peer and registration checks.
    #[test]
    fn native_pairing() {
        const CHILD: &str = "runtime::protocol::tests::native_pairing";
        if std::env::args().any(|s| s == "client-only-fixture") {
            let mut stdin = io::stdin().lock();
            let root = Root::resolve(Path::new(&line(&mut stdin, 32768).unwrap())).unwrap();
            let app = PathBuf::from(line(&mut stdin, 32768).unwrap());
            let action = line(&mut stdin, 32).unwrap();
            let reply = match action.as_str() {
                "old" => unauthenticated(&root, true),
                "unpaired" => unauthenticated(&root, false),
                _ => client(&root, Some(&app), &action),
            }
            .unwrap_or_else(|code| json!({"type":"error","code":code}));
            println!("NATIVE={reply}");
            return;
        }
        let tmp = super::super::tests::Temp::new();
        let app = super::super::tests::Temp::new();
        let root = tmp.root();
        let _lock = root.lock().unwrap();
        let ledger = root::init(&root, None).unwrap();
        let config = || Config::open(Some(&app.0)).unwrap();
        let service = || {
            Arc::new(Mutex::new(crate::local_tasks::Service::new(
                tmp.0.join("project-tasks/tasks.sqlite3"),
            )))
        };
        let launch = || {
            Host::with_ui(
                &root,
                &ledger,
                config(),
                "standalone",
                Default::default(),
                lite::Lite::automated().unwrap(),
                service(),
            )
            .unwrap()
        };
        let run = |action: &str| {
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    CHILD,
                    "client-only-fixture",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            writeln!(
                child.stdin.take().unwrap(),
                "{}\n{}\n{action}",
                tmp.0.display(),
                app.0.display()
            )
            .unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success());
            let body = String::from_utf8(out.stdout).unwrap();
            let result = body
                .split_once("NATIVE=")
                .unwrap()
                .1
                .lines()
                .next()
                .unwrap();
            serde_json::from_str::<Value>(result).unwrap()
        };
        let occupied = pipe::server(&tag(&root).unwrap()).unwrap();
        assert_eq!(
            Host::start(
                &root,
                &ledger,
                config(),
                "standalone",
                Default::default(),
                service()
            )
            .err(),
            Some(BUSY)
        );
        drop(occupied);
        let mut first = launch();
        assert_eq!(
            run("old"),
            json!({"type":"error","code":"protocol_incompatible","min":1,"max":1})
        );
        assert_eq!(
            run("unpaired"),
            json!({"type":"error","code":"pairing_required"})
        );
        let grant = run("pair");
        assert_eq!(grant["type"], "paired", "{grant}");
        assert_eq!(run("status")["registration_id"], grant["registration_id"]);
        first.stop().unwrap();
        drop(first);
        let mut second = launch();
        assert_eq!(run("status")["registration_id"], grant["registration_id"]);
        second.stop().unwrap();
        drop(second);
        // Simulate an unclean writer exit without issuing a clean shutdown.
        drop(
            Registry::start(
                config(),
                &ledger.workspace,
                &ledger.owner,
                &random(16).unwrap(),
            )
            .unwrap(),
        );
        let mut third = launch();
        assert_eq!(run("status")["code"], "pairing_required");
        let restored = run("restore");
        assert_eq!(restored["registration_id"], grant["registration_id"]);
        assert_eq!(restored["auth_epoch"], 3);
        let issuer = ledger
            .authority
            .connect(
                restored["registration_id"].as_str().unwrap(),
                3,
                (registry::now().unwrap() + registry::TTL) as u64,
            )
            .unwrap();
        let execution = issuer.key(&ledger.owner, "space", "root", "task", "original");
        issuer.acquire(&execution, 1, 1, None, || Ok(())).unwrap();
        let mut tickets = Vec::new();
        for _ in 0..15 {
            let mut t = third
                .shared
                .limits
                .admit(limits::SESSION, false, true)
                .unwrap();
            t.authenticated();
            tickets.push(t);
        }
        assert_eq!(run("status")["code"], "busy");
        let started = std::time::Instant::now();
        assert_eq!(run("revoke")["type"], "revoked");
        eprintln!(
            "revoke with 15 ordinary slots occupied (includes client startup): {:?}",
            started.elapsed()
        );
        assert!(issuer.check().is_err());
        assert!(issuer.authorize(&execution, || panic!()).is_err());
        assert!(issuer.reconnect().is_err());
        drop(tickets);
        third.stop().unwrap();
        drop(third);
        let mut fourth = launch();
        assert_eq!(run("status")["code"], "pairing_required");
        assert_eq!(run("restore")["code"], "pairing_required");
        let replacement = run("pair");
        assert_eq!(replacement["type"], "paired");
        assert_ne!(replacement["registration_id"], grant["registration_id"]);
        fourth.stop().unwrap();
        drop(fourth);
        assert_eq!(fs::read_dir(app.0.join("clients")).unwrap().count(), 1);
    }
}
