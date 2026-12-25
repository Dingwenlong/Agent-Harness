//! A verified bootstrap process introduces its *own* Electron parent, never
//! a caller-provided destination. The host authenticates the direct peer again.
//! The one-connection read grant cannot authorize CLI operations or old IPC.
use super::*;
use crate::personal::channel;
use agent_proto::local_tasks::hex;
#[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
#[path = "attach/tests.rs"]
mod tests;
use serde::Serialize;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    System::{Diagnostics::ToolHelp::*, IO::CancelSynchronousIo},
};

pub(crate) struct Probe {
    file: File,
    host: Peer,
    hello: Welcome,
}

pub(crate) fn probe(root: &Root, end: Instant) -> Result<Probe> {
    let (mut file, host) = crate::runtime::transport::dial_until(root, false, Some(end))?;
    send(
        &mut file,
        &json!({"type":"hello","protocol":"centaurus.runtime","min":1,"max":1}),
    )?;
    let hello: Welcome = recv(
        &mut file,
        SHORT.min(end.saturating_duration_since(Instant::now())),
        || host.alive(),
    )
    .map_err(|_| "protocol_incompatible")?;
    if hello.kind != "hello.ok"
        || hello.protocol != "centaurus.runtime"
        || hello.version != 1
        || hello.pairing != ["native"]
        || !hex(&hello.instance_epoch, 32)
        || !hex(&hello.nonce, 64)
    {
        return Err("protocol_incompatible");
    }
    Ok(Probe { file, host, hello })
}

fn parent(child: u32) -> Result<u32> {
    // Both inherited libuv endpoints must also refer to the process that
    // created the native helper. The caller pins both PIDs across this query.
    unsafe {
        let raw = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if raw == INVALID_HANDLE_VALUE {
            return Err(DENIED);
        }
        let _snapshot = OwnedHandle::from_raw_handle(raw);
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = Process32FirstW(raw, &mut e);
        while found != 0 {
            if e.th32ProcessID == child {
                return Ok(e.th32ParentProcessID);
            }
            found = Process32NextW(raw, &mut e);
        }
        Err(DENIED)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Desktop {
    pid: u32,
    created: String,
    key: String,
    signature: String,
}
impl Desktop {
    fn proof(&self, epoch: &str, nonce: &str, helper: (u32, u64), server: (u32, u64)) -> String {
        agent_proto::digest(&(
            "desktop-attachment-v1",
            epoch,
            nonce,
            helper,
            server,
            self.pid,
            &self.created,
            &self.key,
        ))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Offer {
    runtime_attached: bool,
    connect: String,
    proof: String,
    instance_epoch: String,
    pid: u32,
    created: String,
}

impl Probe {
    pub(crate) fn alive(&self) -> bool {
        self.host.alive()
    }
    pub(crate) fn same(&self, old: &Self) -> bool {
        identity(&self.host) == identity(&old.host)
            && self.hello.instance_epoch == old.hello.instance_epoch
    }
    pub(crate) fn check_broker(&self, f: &File) -> Result<()> {
        if pipe::process(f, false)? != identity(&self.host).0 || !self.host.alive() {
            return Err(DENIED);
        }
        Ok(())
    }
    pub(crate) fn finish(&mut self) -> Result<()> {
        send(&mut self.file, &json!({"op":"probe"}))
    }
    pub(crate) fn request(&mut self, pid: u32, end: Instant) -> Result<Option<Value>> {
        if parent(std::process::id())? != pid {
            return Err(DENIED);
        }
        let desktop = Peer::pin(pid)?;
        let rng = ring::rand::SystemRandom::new();
        let pk = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| DENIED)?;
        let key = Ed25519KeyPair::from_pkcs8(pk.as_ref()).map_err(|_| DENIED)?;
        let mut req = Desktop {
            pid,
            created: identity(&desktop).1.to_string(),
            key: B64.encode(key.public_key().as_ref()),
            signature: String::new(),
        };
        let proof = req.proof(
            &self.hello.instance_epoch,
            &self.hello.nonce,
            own()?,
            identity(&self.host),
        );
        req.signature = B64.encode(key.sign(proof.as_bytes()).as_ref());
        send(
            &mut self.file,
            &json!({"op":"desktop.attach","desktop":req}),
        )?;
        let raw: Value = recv(
            &mut self.file,
            end.saturating_duration_since(Instant::now()),
            || self.host.alive() && desktop.alive(),
        )?;
        if raw == json!({"type":"error","code":BUSY}) {
            return Ok(None);
        }
        let offer: Offer = serde_json::from_value(raw).map_err(|_| DENIED)?;
        if !offer.runtime_attached
            || !hex(&offer.connect, 64)
            || !hex(&offer.proof, 64)
            || offer.instance_epoch != self.hello.instance_epoch
            || offer.pid != identity(&self.host).0
            || offer.created != identity(&self.host).1.to_string()
            || !self.host.alive()
            || !desktop.alive()
        {
            return Err(DENIED);
        }
        Ok(Some(json!(offer)))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Accept {
    op: String,
    instance_epoch: String,
}

struct Life(Arc<AtomicBool>);
impl Drop for Life {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release)
    }
}
impl State {
    pub(super) fn attach_desktop(
        &self,
        helper_pipe: &mut File,
        helper: &Peer,
        mut ticket: limits::Ticket,
        application: Desktop,
        nonce: &str,
    ) -> Result<()> {
        // A desktop host only accepts the same-package private broker after
        // the old foreground connection has drained.
        if self.mode != "standalone" {
            return Err(BUSY);
        }
        let (pid, created) = own()?;
        let origin = identity(helper);
        let proof = application.proof(&self.epoch, nonce, origin, (pid, created));
        let pk = B64.decode(&application.key).map_err(|_| DENIED)?;
        UnparsedPublicKey::new(&ED25519, pk)
            .verify(
                proof.as_bytes(),
                &B64.decode(&application.signature).map_err(|_| DENIED)?,
            )
            .map_err(|_| DENIED)?;
        let peer = Peer::pin(application.pid)?;
        if identity(&peer).1.to_string() != application.created
            || identity(&peer).1 > origin.1
            || parent(origin.0)? != application.pid
            || !helper.alive()
        {
            return Err(DENIED);
        }
        let image = channel::image(origin.0)?;
        let desktop = channel::image(application.pid)?;
        // Only the identical, authenticated helper image may name this package.
        let seal = channel::package_from(image.clone(), Some(desktop.clone()))?;
        if !helper.alive() || !peer.alive() || !self.open() {
            return Err(DENIED);
        }
        let offer = Offer {
            runtime_attached: true,
            connect: random(32)?,
            proof: random(32)?,
            instance_epoch: self.epoch.clone(),
            pid,
            created: created.to_string(),
        };
        let mut direct = pipe::server(&format!(
            r"\\.\pipe\centaurus-runtime-desktop-{}",
            offer.connect
        ))?;
        send(helper_pipe, &offer)?;
        let limit = Instant::now() + SHORT;
        if !pipe::wait(&direct, || {
            self.open() && peer.alive() && Instant::now() < limit
        })? || pipe::process(&direct, true)? != application.pid
            || !peer.alive()
        {
            return Err(DENIED);
        }
        send(
            &mut direct,
            &json!({"type":"desktop.verified","proof":offer.proof,"instance_epoch":self.epoch,
            "pid":pid,"created":offer.created}),
        )?;
        let ack: Accept = recv(&mut direct, SHORT, || self.open() && peer.alive())?;
        if ack.op != "desktop.pair"
            || ack.instance_epoch != self.epoch
            || !self.open()
            || !peer.alive()
        {
            return Err(DENIED);
        }
        let live = || self.open() && peer.alive() && !disconnected(&direct);
        self.pins.verify()?;
        let until = registry::now()? + 30 * 60 * 1000;
        let registration = random(16)?;
        let waiting = Life(Arc::new(AtomicBool::new(true)));
        let deadline = Instant::now() + Duration::from_secs(120);
        let approval = self.lite.desktop_pairing(
            lite::Pairing {
                project: None,
                instance_epoch: &self.epoch,
                connection_id: nonce,
                proof: &proof,
                workspace: &self.workspace,
                pid: application.pid,
                public_key: &application.key,
                restore: None,
                current: None,
                valid_until: until,
            },
            &registration,
            waiting.0.clone(),
            deadline,
        )?;
        let receipt = loop {
            if !live() || Instant::now() >= deadline {
                return Err("cancelled");
            }
            match approval.recv_timeout(Duration::from_millis(40)) {
                Ok(r) => break r,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => {
                    send(&mut direct, &json!({"type":"error","code":"cancelled"}))?;
                    return Ok(());
                }
            }
        };
        self.pins.verify()?;
        if channel::package_from(image, Some(desktop))? != seal || !live() || !receipt.approved() {
            return Err("cancelled");
        }
        drop(waiting);
        ticket.authenticated();
        let actor = self.authority.connect(&registration, 1, until as u64)?;
        let result =
            self.desktop_session(&mut direct, &peer, &actor, &ticket, &registration, until);
        actor.disconnect();
        result
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
enum Frame {
    #[serde(rename = "conversation.find")]
    Find { query: history::Query },
    #[serde(rename = "project.open")]
    Project {
        space: Option<String>,
        after_task: Option<String>,
        after_session: Option<String>,
    },
    #[serde(rename = "task.get")]
    Task { space: String, task_ref: String },
    #[serde(rename = "artifact.get")]
    Artifact {
        space: String,
        task_ref: String,
        version: i64,
        hash: String,
    },
    #[serde(rename = "desktop.handoff")]
    Handoff {},
}
#[derive(Default)]
struct View {
    history: history::History,
    space: String,
    positions: std::collections::HashMap<String, (&'static str, String)>,
    until: Option<Instant>,
}
impl View {
    fn get(&self, space: &str, kind: &str, key: &str) -> Result<String> {
        if self.space != space || !self.until.is_some_and(|t| Instant::now() < t) {
            return Err(DENIED);
        }
        self.positions
            .get(key)
            .filter(|(k, _)| *k == kind)
            .map(|v| v.1.clone())
            .ok_or(DENIED)
    }
    fn put(&mut self, kind: &'static str, id: &str) -> Result<String> {
        let token = random(16)?;
        self.positions.insert(token.clone(), (kind, id.into()));
        Ok(token)
    }
}
use agent_storage::local_tasks::{
    authority::ExecutionAuthority,
    store::{checklist::history, dispatch},
};
impl State {
    fn desktop_read(
        &self,
        actor: &ExecutionAuthority,
        registration: &str,
        frame: Frame,
        view: &mut View,
    ) -> Result<Value> {
        let pool = self.work.readers.clone();
        let a = actor.clone();
        match frame {
            Frame::Find { mut query } => {
                let mut history = std::mem::take(&mut view.history);
                if view.space != query.project_ref || view.space.is_empty() {
                    return Err(DENIED);
                }
                if let Some(key) = &query.source_session_ref {
                    query.source_session_ref =
                        Some(view.get(&query.project_ref, "session_ref", key)?)
                }
                let (page, history) = self.reads.read(move || {
                    let page = history.find(&pool.open(&a)?, query)?;
                    Ok((page, history))
                })?;
                view.history = history;
                Ok(page)
            }
            Frame::Project {
                space,
                after_task,
                after_session,
            } => {
                let owner = &self.work.owner;
                let space = space.unwrap_or_else(|| {
                    agent_proto::digest(&("task_space_v1", owner, "home"))[..32].to_owned()
                });
                let t = after_task
                    .map(|i| view.get(&space, "after_task", &i))
                    .transpose()?;
                let s = after_session
                    .map(|i| view.get(&space, "after_session", &i))
                    .transpose()?;
                let id = space.clone();
                let mut page = self.reads.read(move || {
                    let r = pool.open(&a)?;
                    let mut p = r.project_open(&id, t.as_deref(), s.as_deref(), 8)?;
                    p["projects"] = r.desktop_projects()?;
                    Ok(p)
                })?;
                let mut next = View {
                    space: space.clone(),
                    until: Some(Instant::now() + Duration::from_secs(120)),
                    ..View::default()
                };
                for (field, kind, cursor) in [
                    ("tasks", "task_ref", "after_task"),
                    ("sessions", "session_ref", "after_session"),
                ] {
                    for item in page[field].as_array_mut().ok_or(DENIED)? {
                        let key = next.put(kind, item["id"].as_str().ok_or(DENIED)?)?;
                        item[kind] = json!(key)
                    }
                    if let Some(id) = page[cursor].as_str() {
                        page[cursor] = json!(next.put(cursor, id)?)
                    }
                }
                page["scope_id"] = json!(dispatch::project_scope(
                    actor.workspace(),
                    owner,
                    &space,
                    registration
                ));
                *view = next;
                Ok(page)
            }
            Frame::Task { space, task_ref } => {
                let id = view.get(&space, "task_ref", &task_ref)?;
                self.reads.read(move || {
                    let mut row = pool.open(&a)?.task_get(&space, &id, None)?;
                    row["allowed_actions"]
                        .as_array_mut()
                        .ok_or(DENIED)?
                        .retain(|x| x == "artifact.get");
                    Ok(row)
                })
            }
            Frame::Artifact {
                space,
                task_ref,
                version,
                hash,
            } => {
                let id = view.get(&space, "task_ref", &task_ref)?;
                self.reads
                    .read(move || pool.open(&a)?.artifact_get(&space, &id, version, &hash))
            }
            Frame::Handoff {} => Err(INVALID),
        }
    }
    fn desktop_session(
        &self,
        f: &mut File,
        peer: &Peer,
        actor: &ExecutionAuthority,
        ticket: &limits::Ticket,
        registration: &str,
        until: i64,
    ) -> Result<()> {
        send(
            f,
            &json!({"type":"session.describe","host_mode":"standalone","instance_epoch":self.epoch,
            "registration_id":registration,"valid_until":until,
            "capabilities":["project.open","task.get","artifact.get","conversation.find","desktop.handoff"]}),
        )?;
        let mut view = View::default();
        loop {
            let frame: Frame = recv(f, Duration::from_secs(300), || {
                self.open() && actor.check().is_ok() && peer.alive()
            })?;
            self.pins.verify()?;
            actor.check()?;
            if matches!(frame, Frame::Handoff {}) {
                let Ok(_guard) = ticket.pause_if_alone() else {
                    send(f, &json!({"type":"error","code":BUSY}))?;
                    continue;
                };
                if self.work.transfer_ready().is_err() || self.authority.background().is_some() {
                    send(f, &json!({"type":"error","code":BUSY}))?;
                    continue;
                }
                self.pins.verify()?;
                actor.check()?;
                if !self.open() || !peer.alive() || disconnected(f) {
                    return Err(DENIED);
                }
                self.stop.store(true, Ordering::Release);
                return send(f, &json!({"type":"handoff.ready"}));
            }
            let history = matches!(frame, Frame::Find { .. });
            let _bytes = if history {
                Some(self.limits.queued(65536 * 2)?)
            } else {
                None
            };
            let reply = self
                .desktop_read(actor, registration, frame, &mut view)
                .unwrap_or_else(
                    |_| json!({"type":"error","code":if history{"unavailable"}else{DENIED}}),
                );
            self.pins.verify()?;
            actor.check()?;
            if !self.open() || !peer.alive() {
                return Err(DENIED);
            }
            let mut bytes = serde_json::to_vec(&reply).map_err(|_| INVALID)?;
            bytes.push(b'\n');
            if bytes.len() > 65536 || f.write(&bytes).map_err(|_| DENIED)? != bytes.len() {
                return Err(DENIED);
            }
        }
    }
}

// The independent launcher's pipe may remain open after an authenticated
// handoff. Cancel only this process's blocked stdin reader and join it before
// draining the host. A normal EOF or shutdown command still works unchanged.
pub(crate) fn wait_launcher(host: &Host) -> Result<()> {
    let reader = thread::Builder::new()
        .name("runtime-launcher".into())
        .spawn(|| {
            let mut line = vec![];
            let count = io::stdin()
                .lock()
                .take(16)
                .read_until(b'\n', &mut line)
                .map_err(|_| DENIED)?;
            if count != 0 && line != b"shutdown\n" && line != b"shutdown\r\n" {
                return Err(INVALID);
            }
            Ok(())
        })
        .map_err(|_| BUSY)?;
    let mut cancelled = false;
    while !reader.is_finished() {
        if !host.open() {
            cancelled = true;
            unsafe {
                CancelSynchronousIo(reader.as_raw_handle());
            }
        }
        thread::sleep(TICK)
    }
    let result = reader.join().map_err(|_| DENIED)?;
    if cancelled {
        Ok(())
    } else {
        result
    }
}
