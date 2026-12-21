//! One daemon per profile. Keep credentials, ordinary task messages and content
//! requests on disjoint, bounded lanes. A pending native challenge must not
//! prevent the main process from re-reading the project authorization.
use crate::{local_tasks, workspace};
use agent_kernel::orchestration::Control;
use serde::Deserialize;
use serde_json::{json, value::RawValue, Value};
use std::{
    io::{self, BufRead, Read, Write},
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    thread,
};

const MIB: usize = 1024 * 1024;
const CLOSED: &str = "ERR_SERVICE_CLOSED";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    lane: String,
    id: String,
    payload: Box<RawValue>,
}
fn parse(line: &[u8]) -> Result<Frame> {
    let f: Frame = serde_json::from_slice(line).map_err(|_| CLOSED)?;
    if f.id.len() != 36 || !f.id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return Err(CLOSED);
    }
    let limit = match f.lane.as_str() {
        "tasks" => 8,
        "studio" => 12,
        "personal" => 1,
        _ => return Err(CLOSED),
    };
    if f.payload.get().len() >= limit * MIB
        && !(f.lane == "personal"
            && f.payload.get().len() < 8 * MIB
            && serde_json::from_str::<Value>(f.payload.get())
                .is_ok_and(|p| p["method"] == "text.loop_run"))
    {
        return Err(CLOSED);
    }
    Ok(f)
}
pub(crate) fn reply(lane: &str, id: &str, payload: Value) -> Result<()> {
    let mut output = io::stdout().lock();
    let v = json!({"lane":lane,"id":id,"payload":payload});
    writeln!(output, "{v}")
        .and_then(|_| output.flush())
        .map_err(|_| CLOSED)
}
#[derive(Clone)]
pub(crate) struct Tasks {
    pub path: PathBuf,
    inner: Arc<Mutex<local_tasks::Service>>,
    pub control: Control,
}
impl Tasks {
    pub fn owner(&self) -> Result<String> {
        self.inner
            .lock()
            .map_err(|_| CLOSED)?
            .binding()
            .ok_or("ERR_SCOPE_INVALID")
    }
    pub fn call(&self, op: Value) -> Result<Value> {
        let input = serde_json::to_vec(&op).map_err(|_| CLOSED)?;
        self.inner.lock().map_err(|_| CLOSED)?.handle(&input)
    }
    fn handle(&self, body: &str, paired: bool) -> Result<Value> {
        #[derive(Deserialize)]
        struct Head {
            op: String,
        }
        let Head { op } = serde_json::from_str(body).map_err(|_| "ERR_INVALID_REQUEST")?;
        if op.starts_with("agent.") {
            return self.control.command(body);
        }
        if paired && op.starts_with("loop.") {
            return Err("ERR_POLICY_DENIED");
        }
        self.inner
            .lock()
            .map_err(|_| CLOSED)?
            .handle(body.as_bytes())
    }
}

fn exclusive(root: &Path) -> Result<std::fs::File> {
    if !root.is_absolute()
        || !root
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir() && !m.is_symlink())
    {
        return Err(CLOSED);
    }
    let mut options = std::fs::OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options
            .share_mode(0)
            .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("centaurus.lock"))
        .map_err(|_| CLOSED)?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err(CLOSED);
    }
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: keep the descriptor alive for the lifetime of this process.
        unsafe extern "C" {
            fn flock(fd: i32, operation: i32) -> i32;
        }
        if unsafe { flock(file.as_raw_fd(), 2 | 4) } != 0 {
            return Err(CLOSED);
        }
    }
    Ok(file)
}

pub(crate) fn serve(root: &Path) -> Result<()> {
    let _writer = exclusive(root)?;
    let path = root.join("project-tasks/tasks.sqlite3");
    let tasks = Tasks {
        inner: Arc::new(Mutex::new(local_tasks::Service::new(path.clone()))),
        path,
        control: Control::default(),
    };
    // Query stdin's pipe peer BEFORE the first blocking read on Windows.
    #[cfg(windows)]
    let mut private = crate::personal::Leases::new(tasks.clone());
    #[cfg(windows)]
    let paired = private.paired();
    #[cfg(not(windows))]
    let paired = false;
    let content = root.join("studio.sqlite3");
    let (send, rx) = mpsc::sync_channel::<Frame>(32);
    let core = tasks.clone();
    let ordinary = thread::spawn(move || {
        let mut studio = None;
        for f in rx {
            let payload = if f.lane == "tasks" {
                match core.handle(f.payload.get(), paired) {
                    Ok(v) => json!({"ok":v}),
                    Err(code) => json!({"error":code}),
                }
            } else {
                if studio.is_none() {
                    studio = workspace::Service::open(&content).ok();
                }
                match studio.as_mut() {
                    Some(db) => db.handle(f.payload.get().as_bytes()),
                    None => json!({"error":"ERR_STORAGE_UNAVAILABLE"}),
                }
            };
            if reply(&f.lane, &f.id, payload).is_err() {
                break;
            }
        }
    });
    let mut stdin = io::stdin().lock();
    let result = loop {
        let mut raw = Vec::new();
        match stdin
            .by_ref()
            .take((12 * MIB + 512) as u64)
            .read_until(b'\n', &mut raw)
        {
            Ok(0) => break Ok(()),
            Ok(_) if raw.last() == Some(&b'\n') => {}
            _ => break Err(CLOSED),
        }
        let Ok(f) = parse(&raw) else {
            break Err(CLOSED);
        };
        if f.lane == "personal" {
            #[cfg(windows)]
            if private.accept(f.id, f.payload.get()).is_err() {
                break Err(CLOSED);
            }
            #[cfg(not(windows))]
            if reply("personal", &f.id, json!({"closed":true})).is_err() {
                break Err(CLOSED);
            }
        } else if send.send(f).is_err() {
            break Err(CLOSED);
        }
    };
    tasks.control.disconnect();
    drop(send);
    #[cfg(windows)]
    drop(private);
    ordinary.join().map_err(|_| CLOSED)?;
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn envelope_does_not_confuse_public_commands_with_private_prompts() {
        let id = "a".repeat(36);
        assert!(parse(
            json!({"lane":"tasks","id":id,"payload":{"op":"space.list"}})
                .to_string()
                .as_bytes()
        )
        .is_ok());
        for lane in ["workspace", "plan", "credentials"] {
            assert!(parse(
                json!({"lane":lane,"id":id,"payload":{}})
                    .to_string()
                    .as_bytes()
            )
            .is_err());
        }
        assert!(parse(
            json!({"lane":"personal","id":id,"payload":{"text":"x".repeat(MIB)}})
                .to_string()
                .as_bytes()
        )
        .is_err());
    }
}
