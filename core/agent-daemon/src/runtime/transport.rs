//! A short discovery introduction is followed by a different, one-use pipe.
use super::*;
use crate::desktop::handoff as pipe;
use serde::{de::DeserializeOwned, Deserialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{Pipes::*, Threading::*},
};
pub const SHORT: Duration = Duration::from_secs(5);
pub const TICK: Duration = Duration::from_millis(10);
pub fn tag(r: &Root) -> Result<String> {
    let (sid, session) = pipe::identity()?;
    let mut h = Sha256::new();
    for bytes in [b"runtime-discovery-v1".as_slice(), sid.as_bytes()] {
        h.update((bytes.len() as u32).to_be_bytes());
        h.update(bytes)
    }
    h.update(u64::from(session).to_be_bytes());
    h.update(r.id.0.to_be_bytes());
    h.update(r.id.1);
    Ok(format!(r"\\.\pipe\centaurus-runtime-{:x}", h.finalize()))
}
fn address(s: &str) -> Result<String> {
    if !agent_proto::local_tasks::hex(s, 64) {
        return Err(DENIED);
    }
    Ok(format!(r"\\.\pipe\centaurus-runtime-data-{s}"))
}
fn image(pid: u32) -> Result<([u8; 32], File)> {
    let path = crate::personal::channel::image(pid).map_err(|_| DENIED)?;
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
        .map_err(|_| DENIED)?;
    let hash = crate::personal::channel::image_digest(&mut file).map_err(|_| DENIED)?;
    Ok((hash, file))
}
pub struct Peer {
    pid: u32,
    created: u64,
    process: OwnedHandle,
    _image: File,
    digest: [u8; 32],
}
impl Peer {
    pub fn alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }
    fn same(&self, next: &Self) -> bool {
        self.pid == next.pid && self.created == next.created && self.alive() && next.alive()
    }
}
pub struct Trust {
    hash: [u8; 32],
    _self: File,
}
impl Trust {
    pub fn new() -> Result<Self> {
        // The R1.1 release allows exactly one native image for both roles: this
        // build. A relocated identical copy qualifies. No path or env allowlist.
        let (hash, f) = image(std::process::id())?;
        Ok(Self { hash, _self: f })
    }
    pub fn verify(&self, file: &File, client: bool) -> Result<Peer> {
        let pid = pipe::process(file, client).map_err(|_| DENIED)?;
        let peer = Peer::pin(pid)?;
        if !self.same_image(&peer) || pipe::process(file, client)? != pid {
            return Err(DENIED);
        }
        Ok(peer)
    }
    pub(super) fn same_image(&self, peer: &Peer) -> bool {
        peer.digest == self.hash && peer.alive()
    }
}

impl Peer {
    pub(super) fn pin(pid: u32) -> Result<Self> {
        if pid == std::process::id() {
            return Err(DENIED);
        }
        let p = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            )
        };
        if p.is_null() {
            return Err(DENIED);
        }
        let process = unsafe { OwnedHandle::from_raw_handle(p) };
        if pipe::process_identity(p)? != pipe::identity()? {
            return Err(DENIED);
        }
        let created = creation(p)?;
        let (hash, img) = image(pid)?;
        let peer = Peer {
            pid,
            created,
            process,
            _image: img,
            digest: hash,
        };
        if !peer.alive() || creation(p)? != created {
            return Err(DENIED);
        }
        Ok(peer)
    }
}
fn creation(p: HANDLE) -> Result<u64> {
    unsafe {
        let mut a = std::mem::zeroed();
        let (mut b, mut c, mut d) = (a, a, a);
        if GetProcessTimes(p, &mut a, &mut b, &mut c, &mut d) == 0 {
            return Err(DENIED);
        }
        Ok((u64::from(a.dwHighDateTime) << 32) | u64::from(a.dwLowDateTime))
    }
}
pub fn own() -> Result<(u32, u64)> {
    Ok((
        std::process::id(),
        creation(unsafe { GetCurrentProcess() })?,
    ))
}
pub fn identity(p: &Peer) -> (u32, u64) {
    (p.pid, p.created)
}
pub fn send(f: &mut File, v: &impl serde::Serialize) -> Result<()> {
    send_bounded(f, v, 4096)
}
// Only after pairing, and only for a reply to a locally authorized history
// query. Requests, negotiation and all other replies keep the 4 KiB limit.
pub(super) fn history_reply(f: &mut File, v: &serde_json::Value) -> Result<()> {
    send_bounded(f, v, 65536)
}
fn send_bounded(f: &mut File, v: &impl serde::Serialize, max: usize) -> Result<()> {
    let mut buf = serde_json::to_vec(v).map_err(|_| INVALID)?;
    buf.push(b'\n');
    if buf.len() > max {
        return Err("busy");
    }
    // Handles are nonblocking. A partial write invalidates the channel.
    if f.write(&buf).map_err(|_| DENIED)? != buf.len() {
        return Err(DENIED);
    }
    Ok(())
}
pub fn recv<T: DeserializeOwned>(
    f: &mut File,
    timeout: Duration,
    alive: impl Fn() -> bool,
) -> Result<T> {
    recv_bounded(f, timeout, alive, &mut [0; 4096])
}
pub(super) fn read_history_reply(
    f: &mut File,
    timeout: Duration,
    alive: impl Fn() -> bool,
) -> Result<serde_json::Value> {
    recv_bounded(f, timeout, alive, &mut vec![0; 65536])
}
fn recv_bounded<T: DeserializeOwned>(
    f: &mut File,
    timeout: Duration,
    alive: impl Fn() -> bool,
    buf: &mut [u8],
) -> Result<T> {
    let mut n = 0;
    let begin = Instant::now();
    while begin.elapsed() < timeout && alive() {
        let avail = pipe::available(f).map_err(|_| DENIED)?;
        if avail == 0 {
            sleep(TICK);
            continue;
        }
        if avail > buf.len() - n {
            return Err(INVALID);
        }
        let k = f.read(&mut buf[n..n + avail]).map_err(|_| DENIED)?;
        if k == 0 {
            return Err(DENIED);
        }
        n += k;
        if buf[..n].contains(&b'\n') {
            if buf[n - 1] != b'\n' || buf[..n - 1].contains(&b'\n') {
                return Err(INVALID);
            }
            return serde_json::from_slice(&buf[..n]).map_err(|_| INVALID);
        }
    }
    Err(BUSY)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Intro {
    suffix: String,
    proof: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proof {
    proof: String,
    control: bool,
}
pub fn offer(f: &mut File, trust: &Trust, alive: impl Fn() -> bool) -> Result<(File, Peer, bool)> {
    let original = trust.verify(f, true)?;
    let suffix = random(32)?;
    let mut data = pipe::server(&address(&suffix)?).map_err(|_| DENIED)?;
    let token = random(32)?;
    send(f, &json!({"suffix":suffix,"proof":token}))?;
    let begin = Instant::now();
    if !pipe::wait(&data, || {
        alive() && begin.elapsed() < SHORT && original.alive()
    })? {
        return Err(BUSY);
    }
    let other = trust.verify(&data, true)?;
    if !original.same(&other) {
        return Err(DENIED);
    }
    let proof: Proof = recv(&mut data, SHORT, alive)?;
    if proof.proof != token {
        return Err(DENIED);
    }
    Ok((data, other, proof.control))
}
pub(super) fn connect(name: &str) -> Result<File> {
    let file = pipe::connect(name).map_err(|e| match e.raw_os_error() {
        Some(2) => "not_running",
        Some(231) => BUSY,
        _ => DENIED,
    })?;
    if unsafe {
        SetNamedPipeHandleState(
            file.as_raw_handle(),
            &PIPE_NOWAIT,
            std::ptr::null(),
            std::ptr::null(),
        )
    } == 0
    {
        return Err(DENIED);
    }
    Ok(file)
}
pub fn dial(r: &Root, control: bool) -> Result<(File, Peer)> {
    dial_until(r, control, None)
}
pub(super) fn dial_until(r: &Root, control: bool, until: Option<Instant>) -> Result<(File, Peer)> {
    let remaining = || {
        until.map_or(SHORT, |d| {
            SHORT.min(d.saturating_duration_since(Instant::now()))
        })
    };
    let trust = Trust::new()?;
    let mut f = connect(&tag(r)?)?;
    let original = trust.verify(&f, false)?;
    let intro: Intro = recv(&mut f, remaining(), || original.alive())?;
    let mut data = connect(&address(&intro.suffix)?)?;
    let next = trust.verify(&data, false)?;
    if !original.same(&next) || !agent_proto::local_tasks::hex(&intro.proof, 64) {
        return Err(DENIED);
    }
    send(&mut data, &json!({"proof":intro.proof,"control":control}))?;
    let result = recv::<Value>(&mut data, remaining(), || next.alive())?;
    if result == json!({"type":"error","code":"busy"}) {
        return Err("busy");
    }
    if result != json!({"type":"connected"}) {
        return Err(DENIED);
    }
    r.verify()?;
    Ok((data, next))
}
pub fn disconnected(f: &File) -> bool {
    pipe::available(f).is_err()
}
pub fn disconnect(f: &File) {
    unsafe {
        DisconnectNamedPipe(f.as_raw_handle());
    }
}
