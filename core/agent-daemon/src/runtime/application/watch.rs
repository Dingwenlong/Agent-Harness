//! A follower's private callback is bound to the signed subscription and
//! verified PID + creation time in both directions. Only revision hints
//! cross it. Reads and writes always go through the normal authority.
use super::*;
use transport::{identity, Peer, Trust};

fn address(suffix: &str) -> Result<String> {
    if !hex(suffix, 32) {
        return Err(DENIED);
    }
    Ok(format!(r"\\.\pipe\centaurus-locale-changed-{suffix}"))
}

pub(super) struct Sink {
    file: File,
    peer: Peer,
    grant: Grant,
}
impl Sink {
    pub fn connect(suffix: &str, caller: (u32, u64), grant: &Grant) -> Result<Self> {
        let file = transport::connect(&address(suffix)?)?;
        let peer = Trust::new()?.verify(&file, false)?;
        if identity(&peer) != caller {
            return Err(DENIED);
        }
        Ok(Self {
            file,
            peer,
            grant: grant.clone(),
        })
    }
    fn valid(&self, grant: &Grant) -> bool {
        &self.grant == grant && self.peer.alive() && !transport::disconnected(&self.file)
    }
}

#[derive(Default)]
pub(super) struct Followers(Vec<Sink>);
impl Followers {
    pub fn insert(&mut self, sink: Sink) -> Result<()> {
        self.0
            .retain(|old| identity(&old.peer) != identity(&sink.peer) && old.valid(&sink.grant));
        if self.0.len() >= 16 {
            return Err(BUSY);
        }
        self.0.push(sink);
        Ok(())
    }
    pub fn clear(&mut self) {
        self.0.clear()
    }
    pub fn emit(&mut self, grant: &Grant, revision: u64) {
        let hint = json!({"type":"settings.locale.changed","revision":revision});
        self.0.retain_mut(|sink| {
            sink.valid(grant)
                && grant.until > now().unwrap_or(i64::MAX)
                && transport::send(&mut sink.file, &hint).is_ok()
        });
    }
}

pub(super) struct Observer {
    endpoint: endpoint::Endpoint,
    id: String,
    active: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Drop for Observer {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

// The callback is a nonblocking byte pipe. A burst can contain several
// frames or a trailing fragment. Bound the partial frame and coalesce hints.
fn receive(file: &mut File, tail: &mut Vec<u8>) -> Result<u64> {
    let available = pipe::available(file).map_err(|_| DENIED)?.min(4096);
    if available == 0 {
        return Ok(0);
    }
    let mut buf = [0u8; 4096];
    file.read_exact(&mut buf[..available]).map_err(|_| DENIED)?;
    let mut latest = 0;
    for byte in &buf[..available] {
        if *byte == b'\n' {
            let hint: Value = serde_json::from_slice(tail).map_err(|_| DENIED)?;
            let rev = hint["revision"].as_u64().ok_or(DENIED)?;
            if hint != json!({"type":"settings.locale.changed","revision":rev}) {
                return Err(DENIED);
            }
            latest = latest.max(rev);
            tail.clear();
        } else if tail.len() < 128 {
            tail.push(*byte);
        } else {
            return Err(DENIED);
        }
    }
    Ok(latest)
}

pub(super) fn attach(
    inner: &Inner,
    route: &endpoint::Route,
    key: &Ed25519KeyPair,
    live: &AtomicBool,
    answer: &mut service::Reply,
) -> Result<()> {
    let mut observer = inner.observer.lock().map_err(|_| FAILED)?;
    if inner.stopped.load(Ordering::Acquire) {
        return Err(FAILED);
    }
    let endpoint::Route::Remote(endpoint, trust, host) = route else {
        observer.take();
        return Ok(());
    };
    if observer.as_ref().is_some_and(|o| {
        o.endpoint == *endpoint
            && o.id == answer.id
            && o.worker.as_ref().is_some_and(|w| !w.is_finished())
    }) {
        return Ok(());
    }
    // Publish cancellation before dialing; stop/revoke must not wait for
    // the issuing pipe, even when another client is in a pairing window.
    let active = Arc::new(AtomicBool::new(true));
    *observer = Some(Observer {
        endpoint: endpoint.clone(),
        id: answer.id.clone(),
        active: active.clone(),
        worker: None,
    });
    drop(observer);
    let suffix = random(16)?;
    let mut file = pipe::server(&address(&suffix)?).map_err(|_| FAILED)?;
    let fresh = route.exchange(
        &inner.scope,
        key,
        Action::Subscribe { suffix },
        Some(&answer.id),
        &active,
    )?;
    let until = Instant::now() + transport::SHORT;
    if fresh.id != answer.id
        || fresh.until != answer.until
        || !pipe::wait(&file, || {
            active.load(Ordering::Acquire)
                && live.load(Ordering::Acquire)
                && host.alive()
                && Instant::now() < until
        })?
    {
        return Err(DENIED);
    }
    let peer = trust.verify(&file, true)?;
    if identity(&peer) != identity(host) || endpoint::Endpoint::read(&inner.scope)? != *endpoint {
        return Err(DENIED);
    }
    let mut latest = fresh.value["revision"].as_u64().ok_or(FAILED)?;
    *answer = fresh;
    let id = answer.id.clone();
    let expires = answer.until;
    let updates = inner.updates.clone();
    let lite = inner.lite.clone();
    let scope = inner.scope.clone();
    let route = endpoint::Route::Remote(endpoint.clone(), Trust::new()?, peer);
    let mut observer = inner.observer.lock().map_err(|_| FAILED)?;
    let registration = observer
        .as_mut()
        .filter(|o| Arc::ptr_eq(&o.active, &active))
        .ok_or(DENIED)?;
    if !live.load(Ordering::Acquire) || inner.stopped.load(Ordering::Acquire) {
        return Err(DENIED);
    }
    let mut guard = updates.lock().map_err(|_| FAILED)?;
    let sink = updates.clone();
    let worker = thread::Builder::new()
        .name("locale-revisions".into())
        .spawn(move || {
            let mut tail = Vec::new();
            while active.load(Ordering::Acquire)
                && matches!(&route, endpoint::Route::Remote(_, _, writer) if writer.alive())
                && now().is_ok_and(|n| n < expires)
            {
                let Ok(rev) = receive(&mut file, &mut tail) else {
                    break;
                };
                if rev > latest {
                    // No desktop is required for Lite. Fetch the current
                    // value on the authenticated lane, never from the hint.
                    // A coalesced burst needs only one Get, no periodic RPC.
                    let Ok(key) = scope.credentials(false, None) else {
                        break;
                    };
                    let Ok(snapshot) =
                        route.exchange(&scope, &key, Action::Get, Some(&id), &active)
                    else {
                        break;
                    };
                    let (Some(language), Some(current_rev)) = (
                        snapshot.value["uiLocale"].as_str(),
                        snapshot.value["revision"].as_u64(),
                    ) else {
                        break;
                    };
                    if snapshot.id != id || snapshot.until != expires || current_rev < rev {
                        break;
                    }
                    latest = current_rev;
                    let Ok(mut current) = sink.lock() else { break };
                    if !active.load(Ordering::Acquire) || now().unwrap_or(i64::MAX) >= expires {
                        break;
                    }
                    current.apply(&lite, language, latest);
                    current.emit(&id, latest);
                }
                // Only peek the local pipe. No periodic RPC, SQLite or disk reads.
                thread::park_timeout(Duration::from_millis(200));
            }
            if let Ok(mut current) = sink.lock() {
                if active.load(Ordering::Acquire) {
                    current.grant = None;
                    lite.set_locale("zh-CN");
                }
            }
        })
        .map_err(|_| BUSY)?;
    guard.grant = Some((answer.id.clone(), expires));
    registration.worker = Some(worker);
    Ok(())
}
