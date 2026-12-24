//! Personal preview is available only in the paired local Windows package.
//! Bind the private pipes to the actual desktop image. No environment, path
//! argument or arbitrary process id can opt a developer shell into OAuth.
use super::Result;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{
        Console::{GetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
        Pipes::GetNamedPipeServerProcessId,
        Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};
const DENIED: &str = "ERR_POLICY_DENIED";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    capability: String,
    text_capability: String,
    text_files: std::collections::BTreeMap<String, String>,
    channel: String,
    desktop: String,
    daemon: String,
    main: String,
    preload: String,
    web: String,
    html: String,
}
fn digest(path: &Path) -> Result<String> {
    if fs::symlink_metadata(path)
        .map_err(|_| DENIED)?
        .file_type()
        .is_symlink()
    {
        return Err(DENIED);
    }
    let mut file = fs::File::open(path).map_err(|_| DENIED)?;
    let hash = image_digest(&mut file)?;
    Ok(hash.iter().map(|v| format!("{v:02x}")).collect())
}
pub(crate) fn image_digest(file: &mut fs::File) -> Result<[u8; 32]> {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut chunk = [0u8; 32 * 1024];
    loop {
        let n = file.read(&mut chunk).map_err(|_| DENIED)?;
        if n == 0 {
            break;
        }
        hash.update(&chunk[..n]);
    }
    hash.finish().as_ref().try_into().map_err(|_| DENIED)
}
fn peer(known: Option<u32>) -> Result<(u32, PathBuf)> {
    // The stdin thread holds a synchronous read after startup. Querying the
    // inbound pipe again can block behind that read on Windows. Bind both
    // directions once and re-check the outbound peer against that binding.
    let mut pid = known.unwrap_or(0);
    let mut other = 0;
    // libuv creates both server ends in Electron main before spawning us.
    unsafe {
        if (known.is_none()
            && GetNamedPipeServerProcessId(GetStdHandle(STD_INPUT_HANDLE), &mut pid) == 0)
            || GetNamedPipeServerProcessId(GetStdHandle(STD_OUTPUT_HANDLE), &mut other) == 0
            || pid != other
            || pid == 0
            || pid == std::process::id()
        {
            return Err(DENIED);
        }
    }
    Ok((pid, image(pid)?))
}

pub(crate) fn image(pid: u32) -> Result<PathBuf> {
    let mut data = vec![0u16; 32_768];
    let mut len = data.len() as u32;
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return Err(DENIED);
        }
        let ok = QueryFullProcessImageNameW(p, 0, data.as_mut_ptr(), &mut len);
        CloseHandle(p);
        if ok == 0 {
            return Err(DENIED);
        }
    }
    PathBuf::from(std::ffi::OsString::from_wide(&data[..len as usize]))
        .canonicalize()
        .map_err(|_| DENIED)
}
#[derive(Clone, Copy)]
pub(crate) struct Peer {
    pid: u32,
    inherited: bool,
    loop_until: Option<std::time::Instant>,
    // A replacement package cannot take over an existing desktop or grant.
    seal: [u8; 32],
}
impl Peer {
    pub(crate) fn pid(&self) -> u32 {
        self.pid
    }
    pub(crate) fn reconnect(self, pid: u32) -> Result<Self> {
        if pid == 0 || pid == std::process::id() || package(Some(image(pid)?))? != self.seal {
            return Err(DENIED);
        }
        Ok(Self {
            pid,
            inherited: false,
            ..self
        })
    }
    pub fn verify_send(&self) -> Result<()> {
        if self.loop_until.is_some() {
            return Err(DENIED);
        }
        enabled("personal-text.disabled")?;
        let desktop = if self.inherited {
            peer(Some(self.pid))?.1
        } else {
            image(self.pid)?
        };
        self.check(Some(desktop))
    }
    fn check(&self, desktop: Option<PathBuf>) -> Result<()> {
        if package(desktop)? != self.seal {
            return Err(DENIED);
        }
        Ok(())
    }
    // Only a confirmed private loop can use this check. It remains bound to
    // the original package but does not depend on Electron still being alive.
    pub(super) fn confirmed_loop(mut self) -> Result<Self> {
        self.verify_send()?;
        self.loop_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(600));
        Ok(self)
    }
    pub(super) fn verify_loop(&self) -> Result<()> {
        if !self
            .loop_until
            .is_some_and(|end| std::time::Instant::now() < end)
        {
            return Err(DENIED);
        }
        enabled("personal-text.disabled")?;
        self.check(None)
    }
}

fn enabled(name: &str) -> Result<()> {
    let bin = std::env::current_exe().map_err(|_| DENIED)?;
    match fs::symlink_metadata(bin.parent().ok_or(DENIED)?.join(name)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err("ERR_PLAN_DISABLED"),
    }
}
pub(super) fn connect_enabled() -> Result<()> {
    enabled("personal-connect.disabled")
}
pub(super) fn text_enabled() -> Result<()> {
    enabled("personal-text.disabled")
}
pub(crate) fn open() -> Result<Peer> {
    let (pid, desktop) = peer(None)?;
    Ok(Peer {
        pid,
        inherited: true,
        seal: package(Some(desktop))?,
        loop_until: None,
    })
}
fn package(desktop: Option<PathBuf>) -> Result<[u8; 32]> {
    let bin = std::env::current_exe()
        .and_then(|f| f.canonicalize())
        .map_err(|_| DENIED)?;
    package_from(bin, desktop)
}
pub(crate) fn package_from(bin: PathBuf, desktop: Option<PathBuf>) -> Result<[u8; 32]> {
    let resources = bin.parent().ok_or(DENIED)?;
    let exe = resources.parent().ok_or(DENIED)?.join("Centaurus.exe");
    if desktop.is_some_and(|image| image != exe) || bin != resources.join("agent-daemon.exe") {
        return Err(DENIED);
    }
    let bytes = fs::read(resources.join("personal-preview.json")).map_err(|_| DENIED)?;
    let manifest: Pair = serde_json::from_slice(&bytes).map_err(|_| DENIED)?;
    let app = resources.join("app/dist");
    let required = [
        "textPreload.cjs",
        "reviewPreload.cjs",
        "text.html",
        "text.js",
        "text.css",
        "review.html",
        "review.css",
    ];
    if manifest.text_capability != "personal_text_v1" || manifest.text_files.len() != required.len()
    {
        return Err(DENIED);
    }
    for name in required {
        if manifest.text_files.get(name) != Some(&digest(&app.join(name))?) {
            return Err(DENIED);
        }
    }
    if manifest.capability != "plan_connect_v1"
        || manifest.channel != "personal-local-preview"
        || manifest.daemon != digest(&bin)?
        || manifest.main != digest(&app.join("main.cjs"))?
        || manifest.preload != digest(&app.join("preload.cjs"))?
        || manifest.web != digest(&app.join("app.js"))?
        || manifest.html != digest(&app.join("index.html"))?
        || manifest.desktop != digest(&exe)?
    {
        return Err(DENIED);
    }
    Ok(Sha256::digest(bytes).into())
}
