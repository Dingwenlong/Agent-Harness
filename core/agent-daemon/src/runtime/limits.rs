//! Admission precedes allocation. R1.1 processes one frame per connection.
//! A fixed reservation covers the 4 KiB wire frame, decoding, UI and reply.
use super::*;
use std::sync::{
    mpsc::{self, SyncSender, TrySendError},
    Arc, Mutex,
};
const MIB: usize = 1024 * 1024;
const TOTAL: usize = 32 * MIB;
const RESERVED: usize = 4 * MIB;
pub const SESSION: usize = 256 * 1024;
// One of the sixteen slots, including its pre-authentication slot,
// remains available to the revoke-only lane at ordinary saturation.
#[derive(Default)]
struct Usage {
    transferring: bool,
    connections: usize,
    pending: usize,
    ordinary: usize,
    control: usize,
    peak: usize,
    rejected: usize,
}
#[derive(Clone, Default)]
pub struct Limits(Arc<Mutex<Usage>>);
pub struct Ticket {
    limits: Limits,
    bytes: usize,
    control: bool,
    connection: bool,
    pending: bool,
}
impl Limits {
    #[cfg(test)]
    pub(super) fn usage(&self) -> (usize, usize, usize, usize, usize) {
        let s = self.0.lock().unwrap();
        (
            s.connections,
            s.pending,
            s.ordinary + s.control,
            s.peak,
            s.rejected,
        )
    }
    // The legacy desktop accepts larger inbound frames. Its shared queues
    // charge their actual payloads to this same instance before enqueueing.
    pub fn queued(&self, bytes: usize) -> Result<Ticket> {
        self.charge(bytes, false, false)
    }
    pub fn admit(&self, bytes: usize, control: bool, connection: bool) -> Result<Ticket> {
        if bytes > 4 * MIB {
            return Err("busy");
        }
        self.charge(bytes, control, connection)
    }
    fn charge(&self, bytes: usize, control: bool, connection: bool) -> Result<Ticket> {
        let mut s = self.0.lock().map_err(|_| DENIED)?;
        let reserved = usize::from(!control);
        if connection
            && (s.transferring || s.connections >= 16 - reserved || s.pending >= 4 - reserved)
            || (!control && bytes > TOTAL - RESERVED - s.ordinary)
            || bytes > TOTAL - s.ordinary - s.control
        {
            s.rejected += 1;
            return Err("busy");
        }
        if control {
            s.control += bytes
        } else {
            s.ordinary += bytes
        }
        if connection {
            s.connections += 1;
            s.pending += 1
        }
        s.peak = s.peak.max(s.ordinary + s.control);
        Ok(Ticket {
            limits: self.clone(),
            bytes,
            control,
            connection,
            pending: connection,
        })
    }
}
pub(super) struct AdmissionPause(Arc<Mutex<Usage>>);
impl Drop for AdmissionPause {
    fn drop(&mut self) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .transferring = false;
    }
}
impl Ticket {
    pub(super) fn pause_if_alone(&self) -> Result<AdmissionPause> {
        let mut s = self.limits.0.lock().map_err(|_| DENIED)?;
        if s.transferring
            || self.pending
            || self.control
            || !self.connection
            || s.connections != 1
            || s.pending != 0
        {
            return Err(BUSY);
        }
        s.transferring = true;
        Ok(AdmissionPause(self.limits.0.clone()))
    }
    pub fn control(&self) -> bool {
        self.control
    }
    pub fn authenticated(&mut self) {
        if self.pending {
            let mut s = self.limits.0.lock().unwrap_or_else(|e| e.into_inner());
            s.pending -= 1;
            self.pending = false;
        }
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        let mut s = self.limits.0.lock().unwrap_or_else(|e| e.into_inner());
        if self.connection {
            s.connections -= 1
        }
        if self.pending {
            s.pending -= 1
        }
        if self.control {
            s.control -= self.bytes
        } else {
            s.ordinary -= self.bytes
        }
    }
}
type Read = Box<dyn FnOnce() + Send>;
pub struct Readers {
    send: Option<SyncSender<Read>>,
    threads: Vec<std::thread::JoinHandle<()>>,
}
impl Readers {
    pub fn new() -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<Read>(64);
        let queue = Arc::new(Mutex::new(rx));
        let mut threads = vec![];
        for _ in 0..4 {
            let q = queue.clone();
            threads.push(
                std::thread::Builder::new()
                    .name("runtime-status".into())
                    .spawn(move || loop {
                        let next = q.lock().unwrap_or_else(|e| e.into_inner()).recv();
                        match next {
                            Ok(job) => job(),
                            Err(_) => break,
                        }
                    })
                    .map_err(|_| "busy")?,
            );
        }
        Ok(Self {
            send: Some(tx),
            threads,
        })
    }
    pub fn read<T: Send + 'static>(
        &self,
        f: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.send
            .as_ref()
            .ok_or(DENIED)?
            .try_send(Box::new(move || {
                let _ = tx.send(f());
            }))
            .map_err(|_: TrySendError<Read>| "busy")?;
        rx.recv_timeout(std::time::Duration::from_secs(2))
            .map_err(|_| "busy")?
    }
}
impl Drop for Readers {
    fn drop(&mut self) {
        self.send.take();
        for h in self.threads.drain(..) {
            let _ = h.join();
        }
    }
}

#[test]
fn handoff_excludes_pending_authenticated_and_control_connections() {
    let limits = Limits::default();
    let mut desktop = limits.admit(SESSION, false, true).unwrap();
    assert!(matches!(desktop.pause_if_alone(), Err(BUSY)));
    desktop.authenticated();
    for control in [false, true] {
        let mut other = limits.admit(SESSION, control, true).unwrap();
        assert!(matches!(desktop.pause_if_alone(), Err(BUSY)));
        other.authenticated();
        assert!(matches!(desktop.pause_if_alone(), Err(BUSY)));
    }
    let guard = desktop.pause_if_alone().unwrap();
    for control in [false, true] {
        assert!(limits.admit(SESSION, control, true).is_err());
    }
    drop(guard);
    assert!(limits.admit(SESSION, false, true).is_ok());
}

#[test]
fn read_saturation_preserves_control_and_drains() {
    use std::{sync::Barrier, time::Duration};
    let readers = Readers::new().unwrap();
    let waiting = Arc::new(Barrier::new(5));
    let release = Arc::new(Barrier::new(5));
    let q = readers.send.as_ref().unwrap();
    for _ in 0..4 {
        let (arrived, gate) = (waiting.clone(), release.clone());
        q.try_send(Box::new(move || {
            arrived.wait();
            gate.wait();
        }))
        .unwrap();
    }
    waiting.wait();
    let (done, finished) = mpsc::channel();
    for _ in 0..64 {
        let tx = done.clone();
        q.try_send(Box::new(move || {
            tx.send(()).unwrap();
        }))
        .unwrap();
    }
    let saturated = readers.read(|| Ok(()));
    release.wait();
    assert_eq!(saturated, Err("busy"));
    for _ in 0..64 {
        finished.recv_timeout(Duration::from_secs(2)).unwrap();
    }
    assert_eq!(readers.read(|| Ok(17)), Ok(17));
}
