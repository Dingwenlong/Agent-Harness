//! Personal preview is available only in the paired local Windows package.
//! Bind the private pipes to the actual desktop image. No environment, path
//! argument or arbitrary process id can opt a developer shell into OAuth.
use super::Result;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs, io,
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
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash).map_err(|_| DENIED)?;
    Ok(format!("{:x}", hash.finalize()))
}
fn peer(known: Option<u32>) -> Result<(u32, PathBuf)> {
    // The stdin thread holds a synchronous read after startup. Querying the
    // inbound pipe again can block behind that read on Windows. Bind both
    // directions once and re-check the outbound peer against that binding.
    let mut pid = known.unwrap_or(0);
    let mut other = 0;
    let mut data = vec![0u16; 32_768];
    let mut len = data.len() as u32;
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
    Ok((
        pid,
        PathBuf::from(std::ffi::OsString::from_wide(&data[..len as usize]))
            .canonicalize()
            .map_err(|_| DENIED)?,
    ))
}
#[derive(Clone, Copy)]
pub(super) struct Peer(u32);
impl Peer {
    pub fn verify_send(&self) -> Result<()> {
        enabled("personal-text.disabled")?;
        verify(Some(self.0)).map(|_| ())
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
pub(super) fn open() -> Result<Peer> {
    verify(None)
}
fn verify(known: Option<u32>) -> Result<Peer> {
    let bin = std::env::current_exe()
        .and_then(|f| f.canonicalize())
        .map_err(|_| DENIED)?;
    let resources = bin.parent().ok_or(DENIED)?;
    let exe = resources.parent().ok_or(DENIED)?.join("Centaurus.exe");
    let (pid, image) = peer(known)?;
    if image != exe || bin != resources.join("agent-daemon.exe") {
        return Err(DENIED);
    }
    let manifest: Pair = serde_json::from_reader(
        fs::File::open(resources.join("personal-preview.json")).map_err(|_| DENIED)?,
    )
    .map_err(|_| DENIED)?;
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
    Ok(Peer(pid))
}
