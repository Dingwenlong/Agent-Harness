//! FILE_FLAG_FIRST_PIPE_INSTANCE is scoped to a fresh random name per election.
//! Only the owner of preferences.lock can recover, publish or retire a writer.
use super::*;
use service::{Challenge, Reply, Request, RestoreProof, Writer};
use std::os::windows::fs::OpenOptionsExt;
use transport::{identity, recv, send, Peer, Trust, SHORT, TICK};
use windows_sys::Win32::{
    Foundation::ERROR_SHARING_VIOLATION, Storage::FileSystem::*,
    System::RemoteDesktop::ProcessIdToSessionId,
};

const ENDPOINT: &str = "preferences.endpoint";

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Endpoint {
    version: u8,
    writer_epoch: String,
    suffix: String,
    pid: u32,
    process_created_at: u64,
}

fn checked(file: &File) -> Result<()> {
    let stat = secure::info(file).map_err(|_| DENIED)?;
    if stat.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 || stat.nNumberOfLinks != 1 {
        return Err(DENIED);
    }
    secure::project_acl(file).map_err(|_| DENIED)
}
fn lock(scope: &Scope) -> Result<Option<File>> {
    let outcome = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(scope.config.path.join("preferences.lock"));
    match outcome {
        Ok(file) => {
            checked(&file)?;
            Ok(Some(file))
        }
        Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => Ok(None),
        Err(_) => Err(DENIED),
    }
}
fn session(pid: u32) -> Result<u32> {
    let mut value = 0;
    // SAFETY: the output buffer is valid. Never default to the console session.
    if unsafe { ProcessIdToSessionId(pid, &mut value) } == 0 {
        return Err(DIFFERENT);
    }
    Ok(value)
}
impl Endpoint {
    pub(super) fn new() -> Result<Self> {
        let (pid, process_created_at) = transport::own()?;
        Ok(Self {
            version: 1,
            writer_epoch: random(16)?,
            suffix: random(16)?,
            pid,
            process_created_at,
        })
    }
    pub(super) fn name(&self) -> String {
        format!(r"\\.\pipe\centaurus-app-{}", self.suffix)
    }
    pub(super) fn read(scope: &Scope) -> Result<Self> {
        let file = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_DELETE | FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(scope.config.path.join(ENDPOINT))
            .map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    BUSY
                } else {
                    DENIED
                }
            })?;
        checked(&file)?;
        let mut bytes = Vec::new();
        file.take(1025)
            .read_to_end(&mut bytes)
            .map_err(|_| FAILED)?;
        if bytes.len() > 1024 {
            return Err(DENIED);
        }
        let value: Self = serde_json::from_slice(&bytes).map_err(|_| DENIED)?;
        if value.version != 1
            || !hex(&value.writer_epoch, 32)
            || !hex(&value.suffix, 32)
            || value.pid == 0
            || value.process_created_at == 0
        {
            return Err(DENIED);
        }
        Ok(value)
    }
    fn publish(&self, scope: &Scope) -> Result<()> {
        let file = scope.config.path.join(ENDPOINT);
        if root::exists(&file)? {
            checked(&root::checked(&file)?)?;
        }
        let tmp = scope.config.path.join(random(16)?);
        root::fresh(&tmp, &serde_json::to_vec(self).map_err(|_| FAILED)?)?;
        if secure::publish(&tmp, &file, true).is_err() {
            let _ = fs::remove_file(tmp);
            return Err(FAILED);
        }
        if &Self::read(scope)? != self {
            return Err(FAILED);
        }
        Ok(())
    }
    fn retire(&self, scope: &Scope) -> Result<()> {
        if &Self::read(scope)? != self {
            return Err(DENIED);
        }
        fs::remove_file(scope.config.path.join(ENDPOINT)).map_err(|_| FAILED)
    }
    pub(super) fn preflight(
        &self,
        trust: &Trust,
        query: impl Fn(u32) -> Result<u32>,
    ) -> Result<Peer> {
        // Exactly two explicit OS queries precede *any* pipe open. Pin the
        // process and recheck identity to close the PID recycling race.
        let remote = query(self.pid)?;
        let local = query(std::process::id())?;
        if local != remote {
            return Err(DIFFERENT);
        }
        let peer = Peer::pin(self.pid)?;
        if identity(&peer) != (self.pid, self.process_created_at) || !trust.same_image(&peer) {
            return Err(DENIED);
        }
        Ok(peer)
    }
}

pub(super) struct Running {
    pub service: Arc<Writer>,
    endpoint: Endpoint,
    listener: Option<thread::JoinHandle<()>>,
    // Last to drop, after all DB, thread and endpoint handles.
    _lock: File,
}
impl Running {
    pub fn try_start(inner: &Inner) -> Result<Option<Self>> {
        let Some(lock) = lock(&inner.scope)? else {
            return Ok(None);
        };
        let e = Endpoint::new()?;
        let mut listener = pipe::server(&e.name()).map_err(|_| FAILED)?;
        let trust = Trust::new()?;
        let service = Arc::new(Writer::start(inner, &e.writer_epoch)?);
        let writer = service.clone();
        if let Err(err) = e.publish(&inner.scope) {
            let _ = service.db.lock().map_err(|_| FAILED)?.finish();
            return Err(err);
        }
        let result = thread::Builder::new()
            .name("application-writer".into())
            .spawn(move || {
                while writer.open() {
                    match pipe::wait(&listener, || writer.open()) {
                        Ok(false) => break,
                        Ok(true) => {
                            let _ = serve(&writer, &mut listener, &trust);
                        }
                        Err(_) => thread::sleep(TICK),
                    }
                    transport::disconnect(&listener);
                }
            });
        let Ok(join) = result else {
            e.retire(&inner.scope)?;
            service.db.lock().map_err(|_| FAILED)?.finish()?;
            return Err(FAILED);
        };
        Ok(Some(Self {
            service,
            endpoint: e,
            listener: Some(join),
            _lock: lock,
        }))
    }
    pub fn stop(&mut self) -> Result<()> {
        self.service.stop.store(true, Ordering::Release);
        if let Some(listener) = self.listener.take() {
            listener.join().map_err(|_| FAILED)?;
            self.endpoint.retire(&self.service.scope)?;
            self.service.db.lock().map_err(|_| FAILED)?.finish()?;
        }
        Ok(())
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn serve(writer: &Writer, pipe: &mut File, trust: &Trust) -> Result<()> {
    let peer = trust.verify(pipe, true)?;
    let challenge = Challenge::new(&writer.epoch)?;
    send(pipe, &challenge)?;
    let request: Request = recv(pipe, SHORT, || writer.open() && peer.alive())?;
    let digest = request.write_digest();
    // The pipe watcher owns no DB handles. A disconnected client invalidates
    // both an open window and an approval waiting to enter BEGIN IMMEDIATE.
    let live = AtomicBool::new(writer.open() && peer.alive() && !transport::disconnected(pipe));
    let monitor = pipe.try_clone().map_err(|_| FAILED)?;
    let answer = thread::scope(|scope| {
        let task = thread::Builder::new()
            .name("application-operation".into())
            .spawn_scoped(scope, || {
                writer.handle(challenge, request, identity(&peer), &live, |challenge| {
                    send(
                        pipe,
                        &json!({"type":"restore.challenge","challenge":challenge}),
                    )?;
                    recv(pipe, SHORT, || {
                        writer.open() && peer.alive() && live.load(Ordering::Acquire)
                    })
                })
            })
            .map_err(|_| BUSY)?;
        while !task.is_finished() {
            if !writer.open() || !peer.alive() || transport::disconnected(&monitor) {
                live.store(false, Ordering::Release);
                break;
            }
            thread::sleep(TICK);
        }
        task.join().map_err(|_| FAILED)?
    });
    if !writer.open() || !peer.alive() {
        return Err(DENIED);
    }
    match answer {
        Ok(v) => send(pipe, &json!({"ok":v}))?,
        Err(e @ (NOT_COMMITTED | CONFLICT)) => send(
            pipe,
            &json!({"error":e,"request_digest":digest.ok_or(FAILED)?}),
        )?,
        Err(e) => send(pipe, &json!({"error":e}))?,
    }
    // DisconnectNamedPipe discards unread buffers; wait for a bounded ACK.
    let _: Value = recv(pipe, SHORT, || writer.open() && peer.alive())?;
    Ok(())
}

fn reply(response: Value, digest: Option<&str>, missing_proof: bool) -> Result<Reply> {
    if let Some(code) = response["error"].as_str() {
        let bound =
            || digest.is_some() && response == json!({"error":code,"request_digest":digest});
        return Err(match code {
            REQUIRED => REQUIRED,
            RESTORE => RESTORE,
            REKEY => REKEY,
            NOT_COMMITTED if bound() => NOT_COMMITTED,
            CONFLICT if bound() => CONFLICT,
            BUSY => BUSY,
            "cancelled" => "cancelled",
            _ => FAILED,
        });
    }
    if missing_proof || response.as_object().is_none_or(|r| r.len() != 1) {
        return Err(DENIED);
    }
    serde_json::from_value(response["ok"].clone()).map_err(|_| FAILED)
}

pub(super) enum Route {
    Local(Arc<Writer>),
    Remote(Endpoint, Trust, Peer),
}
impl Route {
    pub fn follow(scope: &Scope) -> Result<Self> {
        let trust = Trust::new()?;
        let until = Instant::now() + Duration::from_secs(1);
        let endpoint = loop {
            match Endpoint::read(scope) {
                Err(BUSY) if Instant::now() < until => thread::sleep(TICK),
                r => break r?,
            }
        };
        let host = endpoint.preflight(&trust, session)?;
        Ok(Self::Remote(endpoint, trust, host))
    }
    pub fn exchange(
        &self,
        scope: &Scope,
        key: &Ed25519KeyPair,
        action: Action,
        registration: Option<&str>,
        live: &AtomicBool,
    ) -> Result<Reply> {
        // A second connection can fail during preflight after publication of
        // a local slot. From the first attempted send onward, only the writer
        // can attest that the operation did not commit.
        let mut unsent = matches!(action, Action::Set { .. });
        let result = self.exchange_inner(scope, key, action, registration, live, &mut unsent);
        result.map_err(|e| if unsent { NOT_COMMITTED } else { e })
    }
    fn exchange_inner(
        &self,
        scope: &Scope,
        key: &Ed25519KeyPair,
        action: Action,
        registration: Option<&str>,
        live: &AtomicBool,
        unsent: &mut bool,
    ) -> Result<Reply> {
        let active = || live.load(Ordering::Acquire);
        if !active() {
            return Err(DENIED);
        }
        match self {
            Self::Local(writer) => {
                let challenge = Challenge::new(&writer.epoch)?;
                let caller = transport::own()?;
                let request = challenge.sign(scope, key, action, registration, caller)?;
                *unsent = false;
                writer.handle(challenge, request, caller, live, |challenge| {
                    RestoreProof::sign(challenge, key)
                })
            }
            Self::Remote(endpoint, trust, host) => {
                if !host.alive() || &Endpoint::read(scope)? != endpoint {
                    return Err(FAILED);
                }
                let pinned = endpoint.preflight(trust, session)?;
                let until = Instant::now() + SHORT;
                let mut pipe = loop {
                    match transport::connect(&endpoint.name()) {
                        Err(BUSY)
                            if Instant::now() < until
                                && active()
                                && host.alive()
                                && &Endpoint::read(scope)? == endpoint =>
                        {
                            thread::sleep(TICK)
                        }
                        other => break other?,
                    }
                };
                let reported = trust.verify(&pipe, false)?;
                let alive = || active() && host.alive() && reported.alive() && pinned.alive();
                if identity(&reported) != identity(host) || !alive() {
                    return Err(DENIED);
                }
                let challenge: Challenge = recv(&mut pipe, SHORT, alive)?;
                if challenge.epoch != endpoint.writer_epoch
                    || !hex(&challenge.nonce, 64)
                    || &Endpoint::read(scope)? != endpoint
                    || !alive()
                {
                    return Err(DENIED);
                }
                let restore = matches!(action, Action::Restore);
                let proof = challenge.sign(scope, key, action, registration, identity(host))?;
                *unsent = false;
                send(&mut pipe, &proof)?;
                let mut response: Value = recv(&mut pipe, Duration::from_secs(125), alive)?;
                let challenged = response["type"] == "restore.challenge";
                if challenged {
                    if !restore
                        || response.as_object().is_none_or(|r| r.len() != 2)
                        || &Endpoint::read(scope)? != endpoint
                        || !alive()
                    {
                        return Err(DENIED);
                    }
                    let digest = response["challenge"].as_str().ok_or(DENIED)?;
                    send(&mut pipe, &RestoreProof::sign(digest, key)?)?;
                    response = recv(&mut pipe, Duration::from_secs(125), alive)?;
                }
                send(&mut pipe, &json!({"ack":true}))?;
                if &Endpoint::read(scope)? != endpoint || !alive() {
                    return Err(FAILED);
                }
                reply(
                    response,
                    proof.write_digest().as_deref(),
                    restore && !challenged,
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_missing_restore_challenge_and_unbound_write_refusals() {
        let ok = json!({"ok":{"id":"id","until":1,"value":{}}});
        assert_eq!(reply(ok, None, true).err(), Some(DENIED));
        for code in [NOT_COMMITTED, CONFLICT] {
            let response = json!({"error":code,"request_digest":"expected"});
            assert_eq!(
                reply(response.clone(), Some("expected"), false).err(),
                Some(code)
            );
            assert_eq!(
                reply(response.clone(), Some("other"), false).err(),
                Some(FAILED)
            );
            assert_eq!(reply(response, None, false).err(), Some(FAILED));
            assert_eq!(
                reply(json!({"error":code}), Some("expected"), false).err(),
                Some(FAILED)
            );
        }
    }
}
