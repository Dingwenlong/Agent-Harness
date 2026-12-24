//! A profile lock remains with the original daemon. A second packaged launch
//! only introduces its verified Electron PID over a local control pipe, then
//! exits. The two live endpoints use a fresh, single-use duplex pipe. No name,
//! proof, credentials or secret are written to a file or process arguments.
#[cfg(test)]
use super::exclusive;
use super::{Result, CLOSED};
use crate::personal::channel::{image, Peer};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::null_mut,
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{LocalFree, ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, INVALID_HANDLE_VALUE},
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SDDL_REVISION_1,
        },
        GetTokenInformation, TokenSessionId, TokenUser, SECURITY_ATTRIBUTES, TOKEN_QUERY,
        TOKEN_USER,
    },
    Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
        SECURITY_SQOS_PRESENT,
    },
    System::{
        Pipes::*,
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};
const WAIT: Duration = Duration::from_millis(15);
const LIMIT: Duration = Duration::from_secs(10);
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub(crate) fn identity() -> Result<(String, u32)> {
    process_identity(unsafe { GetCurrentProcess() })
}
pub(crate) fn process_identity(handle: std::os::windows::io::RawHandle) -> Result<(String, u32)> {
    // SAFETY: all handles are scoped, the aligned token buffer outlives the
    // borrowed SID, and conversion results are LocalFree'd immediately.
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(handle, TOKEN_QUERY, &mut token) == 0 {
            return Err(CLOSED);
        }
        let token = OwnedHandle::from_raw_handle(token);
        let mut session = 0u32;
        let mut count = 0;
        let mut user = [0usize; 64];
        if GetTokenInformation(
            token.as_raw_handle(),
            TokenSessionId,
            (&mut session as *mut u32).cast(),
            4,
            &mut count,
        ) == 0
            || GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                user.as_mut_ptr().cast(),
                std::mem::size_of_val(&user) as u32,
                &mut count,
            ) == 0
        {
            return Err(CLOSED);
        }
        let sid = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let mut text = null_mut();
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return Err(CLOSED);
        }
        let mut n = 0;
        while *text.add(n) != 0 {
            n += 1;
        }
        let value = String::from_utf16(std::slice::from_raw_parts(text, n));
        LocalFree(text.cast());
        Ok((value.map_err(|_| CLOSED)?, session))
    }
}
fn unique() -> Result<String> {
    let mut nonce = [0u8; 32];
    getrandom::getrandom(&mut nonce).map_err(|_| CLOSED)?;
    Ok(agent_proto::sha256(&nonce))
}
fn broker(root: &Path) -> Result<String> {
    let path = root.canonicalize().map_err(|_| CLOSED)?;
    let exe = std::env::current_exe()
        .and_then(|p| p.canonicalize())
        .map_err(|_| CLOSED)?;
    let tag = agent_proto::digest(&(
        path.as_os_str().encode_wide().collect::<Vec<_>>(),
        exe.as_os_str().encode_wide().collect::<Vec<_>>(),
        identity()?,
    ));
    Ok(format!(r"\\.\pipe\centaurus-attach-{tag}"))
}
fn data(tag: &str) -> String {
    format!(r"\\.\pipe\centaurus-desktop-{tag}")
}
pub(crate) fn server(name: &str) -> Result<File> {
    let (sid, _) = identity()?;
    let descriptor = wide(&format!("D:P(A;;GA;;;{sid})"));
    let name = wide(name);
    // SAFETY: the descriptor is valid until CreateNamedPipeW copies it. A
    // non-inheritable, first-instance server rejects non-local pipe clients.
    unsafe {
        let mut acl = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            descriptor.as_ptr(),
            SDDL_REVISION_1,
            &mut acl,
            null_mut(),
        ) == 0
        {
            return Err(CLOSED);
        }
        let auth = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: acl,
            bInheritHandle: 0,
        };
        let h = CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            65536,
            65536,
            1000,
            &auth,
        );
        LocalFree(acl);
        if h == INVALID_HANDLE_VALUE {
            return Err(CLOSED);
        }
        Ok(File::from_raw_handle(h))
    }
}
pub(crate) fn connect(name: &str) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
        .open(name)
}
pub(crate) fn wait(file: &File, alive: impl Fn() -> bool) -> Result<bool> {
    loop {
        // SAFETY: PIPE_NOWAIT, synchronous handle. No overlapped state.
        if unsafe { ConnectNamedPipe(file.as_raw_handle(), null_mut()) } != 0 {
            return Ok(true);
        }
        match io::Error::last_os_error().raw_os_error().map(|s| s as u32) {
            Some(ERROR_PIPE_CONNECTED) => return Ok(true),
            Some(ERROR_PIPE_LISTENING) if alive() => sleep(WAIT),
            Some(ERROR_PIPE_LISTENING) => return Ok(false),
            _ => return Err(CLOSED),
        }
    }
}
pub(crate) fn process(file: &File, client: bool) -> Result<u32> {
    let (mut pid, mut session) = (0, 0);
    let h = file.as_raw_handle();
    // SAFETY: file remains open for both identity queries.
    let ok = unsafe {
        if client {
            GetNamedPipeClientProcessId(h, &mut pid) != 0
                && GetNamedPipeClientSessionId(h, &mut session) != 0
        } else {
            GetNamedPipeServerProcessId(h, &mut pid) != 0
                && GetNamedPipeServerSessionId(h, &mut session) != 0
        }
    };
    if !ok || pid == 0 || session != identity()?.1 {
        return Err(CLOSED);
    }
    Ok(pid)
}
fn check_daemon(file: &File, client: bool) -> Result<()> {
    let pid = process(file, client)?;
    if pid == std::process::id() || image(pid)? != image(std::process::id())? {
        return Err(CLOSED);
    }
    Ok(())
}
pub(crate) fn available(file: &File) -> io::Result<usize> {
    let mut n = 0;
    // SAFETY: no payload pointers are provided, only available byte count.
    if unsafe {
        PeekNamedPipe(
            file.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            &mut n,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(n as usize)
}
fn receive<const N: usize>(file: &mut File) -> Result<[u8; N]> {
    let end = Instant::now() + LIMIT;
    while available(file).map_err(|_| CLOSED)? < N {
        if Instant::now() >= end {
            return Err(CLOSED);
        }
        sleep(WAIT);
    }
    let mut bytes = [0; N];
    file.read_exact(&mut bytes).map_err(|_| CLOSED)?;
    Ok(bytes)
}

// Polling only while attached avoids holding a synchronous read across a
// concurrent tool reply. A non-reading client cannot pin the worker forever.
pub(super) struct Link(File);
impl Link {
    pub(super) fn try_clone(&self) -> io::Result<Self> {
        self.0.try_clone().map(Self)
    }
}
impl Read for Link {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let n = match available(&self.0) {
                Err(e) if e.kind() == io::ErrorKind::BrokenPipe => return Ok(0),
                other => other?.min(buf.len()),
            };
            if n > 0 || buf.is_empty() {
                return self.0.read(&mut buf[..n]);
            }
            sleep(WAIT);
        }
    }
}
impl Write for Link {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let until = Instant::now() + LIMIT;
        loop {
            match self.0.write(&buf[..buf.len().min(32768)]) {
                Ok(0) if !buf.is_empty() && Instant::now() < until => sleep(WAIT),
                other => return other,
            }
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// The helper never opens the workspace. In the race where work has already
// finished and the old daemon has gone, start normally under a new lock.
pub(super) fn bootstrap(root: &crate::runtime::Root, desktop: Peer) -> Result<Option<File>> {
    use crate::runtime::{attach, BUSY};
    let name = broker(&root.path)?;
    let end = Instant::now() + LIMIT;
    let mut previous: Option<attach::Probe> = None;
    let mut retry = 80;
    loop {
        if Instant::now() >= end {
            return Err(BUSY);
        }
        root.verify()?;
        if previous.as_ref().is_none_or(|p| !p.alive()) {
            previous = None;
            match root.lock() {
                Ok(lock) => return Ok(Some(lock)),
                Err(BUSY) => {}
                Err(e) => return Err(e),
            }
        }
        match attach::probe(root, end) {
            Ok(mut probe) => {
                if previous
                    .as_ref()
                    .is_some_and(|p| p.alive() && !probe.same(p))
                {
                    return Err(CLOSED);
                }
                match connect(&name) {
                    Ok(file) => {
                        probe.check_broker(&file)?;
                        probe.finish()?;
                        return transfer(file, desktop.pid(), io::stdout());
                    }
                    Err(e) if e.raw_os_error() == Some(2) => {
                        match probe.request(desktop.pid(), end)? {
                            Some(offer) => {
                                writeln!(io::stdout(), "{offer}").map_err(|_| CLOSED)?;
                                return Ok(None);
                            }
                            None => {}
                        }
                    }
                    Err(e) if e.raw_os_error() == Some(231) => probe.finish()?,
                    Err(_) => return Err(CLOSED),
                }
                previous = Some(probe)
            }
            Err("not_running" | BUSY | "busy") => {}
            Err(e) => return Err(e),
        }
        sleep(Duration::from_millis(retry).min(end.saturating_duration_since(Instant::now())));
        retry = (retry * 2).min(500);
    }
}
#[cfg(test)]
fn introduce(root: &Path, pid: u32, output: impl Write) -> Result<Option<File>> {
    let name = broker(root)?;
    let end = Instant::now() + LIMIT;
    let file = loop {
        if let Ok(file) = connect(&name) {
            break file;
        }
        if let Ok(lock) = exclusive(root) {
            return Ok(Some(lock));
        }
        if Instant::now() >= end {
            return Err(CLOSED);
        }
        sleep(Duration::from_millis(80));
    };
    transfer(file, pid, output)
}
fn transfer(mut file: File, pid: u32, mut output: impl Write) -> Result<Option<File>> {
    check_daemon(&file, false)?;
    file.write_all(&pid.to_le_bytes()).map_err(|_| CLOSED)?;
    let guard = receive::<128>(&mut file)?;
    if !guard.iter().all(u8::is_ascii_hexdigit) {
        return Err(CLOSED);
    }
    file.write_all(b"1").map_err(|_| CLOSED)?;
    let ticket = std::str::from_utf8(&guard).map_err(|_| CLOSED)?;
    writeln!(
        output,
        "{}",
        serde_json::json!({"connect":&ticket[..64],"proof":&ticket[64..]})
    )
    .map_err(|_| CLOSED)?;
    Ok(None)
}

pub(super) fn accept(
    root: &Path,
    pinned: Peer,
    active: impl Fn() -> bool,
) -> Result<Option<(Link, Peer)>> {
    accept_client(root, active, |pid| pinned.reconnect(pid))
}
fn accept_client<P>(
    root: &Path,
    active: impl Fn() -> bool,
    authorize: impl Fn(u32) -> Result<P>,
) -> Result<Option<(Link, P)>> {
    let mut handshake = server(&broker(root)?)?;
    if !wait(&handshake, active)? {
        return Ok(None);
    }
    check_daemon(&handshake, true)?;
    let pid = u32::from_le_bytes(receive(&mut handshake)?);
    authorize(pid)?;
    let (endpoint, proof) = (unique()?, unique()?);
    let mut io = server(&data(&endpoint))?;
    handshake
        .write_all(format!("{endpoint}{proof}").as_bytes())
        .map_err(|_| CLOSED)?;
    if receive::<1>(&mut handshake)? != *b"1" {
        return Err(CLOSED);
    }
    drop(handshake);
    let end = Instant::now() + LIMIT;
    if !wait(&io, || Instant::now() < end)? || process(&io, true)? != pid {
        return Err(CLOSED);
    }
    let desktop = authorize(pid)?;
    writeln!(io, "{}", serde_json::json!({"proof":proof})).map_err(|_| CLOSED)?;
    Ok(Some((Link(io), desktop)))
}
#[cfg(test)]
mod tests;
