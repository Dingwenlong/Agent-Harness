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
    #[cfg(windows)]
    #[serde(skip)]
    _charge: Option<crate::runtime::limits::Ticket>,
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
mod events;
#[cfg(windows)]
pub(crate) mod handoff;

// Old leases retain only their original, revocable sink. Even a late error
// from a detached run cannot be addressed to a newly connected document.
#[derive(Clone)]
pub(crate) struct Output(Arc<Mutex<Option<Box<dyn Write + Send>>>>);
impl Output {
    fn new(stream: impl Write + Send + 'static) -> Self {
        Self(Arc::new(Mutex::new(Some(Box::new(stream)))))
    }
    pub(crate) fn reply(&self, lane: &str, id: &str, payload: Value) -> Result<()> {
        let raw = serde_json::to_vec(&json!({"lane":lane,"id":id,"payload":payload}))
            .map_err(|_| CLOSED)?;
        let mut channel = self.0.lock().map_err(|_| CLOSED)?;
        let out = channel.as_mut().ok_or(CLOSED)?;
        out.write_all(&raw)
            .and_then(|_| out.write_all(b"\n"))
            .and_then(|_| out.flush())
            .map_err(|_| CLOSED)
    }
    fn close(&self) {
        if let Ok(mut inner) = self.0.lock() {
            inner.take();
        }
    }
}
#[derive(Clone)]
pub(crate) struct Tasks {
    pub path: PathBuf,
    #[cfg(windows)]
    limits: crate::runtime::limits::Limits,
    inner: Arc<Mutex<local_tasks::Service>>,
    pub control: Control,
    approval: Arc<Mutex<Option<Value>>>,
}
impl Tasks {
    fn new(root: &Path) -> Self {
        let path = root.join("project-tasks/tasks.sqlite3");
        Self {
            #[cfg(windows)]
            limits: Default::default(),
            inner: Arc::new(Mutex::new(local_tasks::Service::new(path.clone()))),
            path,
            control: Control::default(),
            approval: Default::default(),
        }
    }
    #[cfg(windows)]
    pub(crate) fn authorize_background(&self, identity: Value) -> Result<()> {
        let mut active = self.approval.lock().map_err(|_| CLOSED)?;
        if active.is_some() {
            return Err(CLOSED);
        }
        *active = Some(identity);
        Ok(())
    }
    #[cfg(windows)]
    pub(crate) fn release_background(&self) {
        if let Ok(mut active) = self.approval.lock() {
            active.take();
        }
    }
    pub(crate) fn background(&self) -> Option<Value> {
        self.approval.lock().ok()?.clone()
    }
    fn rebind(&self, body: &str) -> Result<Value> {
        #[derive(Deserialize)]
        #[serde(tag = "op", deny_unknown_fields)]
        enum Open {
            #[cfg(windows)]
            #[serde(rename = "profile.prepare")]
            Prepare {},
            #[serde(rename = "task_space_v1")]
            Bind { owner: String, create: bool },
        }
        match serde_json::from_str(body).map_err(|_| CLOSED)? {
            #[cfg(windows)]
            Open::Prepare {} => self.call(json!({"op":"profile.prepare"})),
            Open::Bind {
                owner,
                create: false,
            } if self.owner()? == owner => {
                let mut hello = local_tasks::capabilities();
                hello["active"] = json!(self.background());
                Ok(hello)
            }
            _ => Err("ERR_SCOPE_INVALID"),
        }
    }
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
        if matches!(
            op.as_str(),
            "agent.hold" | "dispatch.hold" | "dispatch.release"
        ) && self
            .inner
            .lock()
            .map_err(|_| CLOSED)?
            .store()?
            .controlled_plan()
        {
            if op == "agent.hold" {
                return Err("ERR_POLICY_DENIED");
            }
            let body: Value = serde_json::from_str(body).map_err(|_| "ERR_INVALID_REQUEST")?;
            let progress = self.control.command(
                &json!({"op":"agent.progress","space":body["input"]["space_id"],
                "id":body["input"]["task_id"]})
                .to_string(),
            )?;
            if progress["stage"] == "stopping" {
                return Err("ERR_APPROVAL_STALE");
            }
        }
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

#[cfg(windows)]
fn exclusive(root: &Path) -> Result<std::fs::File> {
    crate::runtime::Root::resolve(root)?.lock()
}
#[cfg(not(windows))]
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
    #[cfg(not(windows))]
    let _writer = exclusive(root)?;
    #[cfg(windows)]
    let physical = crate::runtime::Root::resolve(root)?;
    #[cfg(windows)]
    let _writer = physical.lock()?;
    #[cfg(windows)]
    let root = physical.path.as_path();
    let tasks = Tasks::new(root);
    #[cfg(windows)]
    tasks
        .inner
        .lock()
        .map_err(|_| CLOSED)?
        .attach(crate::runtime::Ledger::open(&physical)?);
    #[cfg(windows)]
    let mut private =
        crate::personal::Leases::new(tasks.clone(), crate::personal::channel::open().ok());
    let result = connection(
        root,
        &tasks,
        io::stdin().lock(),
        Output::new(io::stdout()),
        false,
        #[cfg(windows)]
        &mut private,
    );
    tasks.control.disconnect();
    result
}

#[cfg(windows)]
pub(crate) fn resident(entry: &Path, first: bool) -> Result<()> {
    // Query both stdio pipe peers before the first blocking read.
    let peer = crate::personal::channel::open().map_err(|_| CLOSED)?;
    let physical = crate::runtime::Root::resolve(entry)?;
    let root = physical.path.as_path();
    let _writer = match physical.lock() {
        Ok(lock) => lock,
        Err(e) if e == crate::runtime::BUSY && !first => match handoff::bootstrap(root, peer)? {
            Some(lock) => lock,
            None => return Ok(()),
        },
        Err(e) => return Err(e),
    };
    let ledger = if first {
        let proof = crate::runtime::line(&mut io::stdin().lock(), 96)?;
        crate::runtime::root::init(&physical, Some(&proof))?
    } else {
        crate::runtime::Ledger::open(&physical)?
    };
    let tasks = Tasks::new(root);
    let mut host = crate::runtime::Host::start(
        &physical,
        &ledger,
        crate::runtime::Config::open(None)?,
        "desktop",
        tasks.limits.clone(),
    )?;
    tasks.inner.lock().map_err(|_| CLOSED)?.attach(ledger);
    let mut private = crate::personal::Leases::new(tasks.clone(), Some(peer));
    writeln!(io::stdout(), "{{\"resident\":true}}").map_err(|_| CLOSED)?;
    let mut result = connection(
        root,
        &tasks,
        io::stdin().lock(),
        Output::new(io::stdout()),
        false,
        &mut private,
    );
    while tasks.background().is_some() {
        match handoff::accept(root, peer, || tasks.background().is_some()) {
            Ok(Some((io, client))) => {
                private.attach(client);
                let out = Output::new(io.try_clone().map_err(|_| CLOSED)?);
                result = connection(root, &tasks, io, out, true, &mut private);
            }
            Ok(None) => break,
            // A rejected connection must not cancel a valid run.
            Err(_) => thread::sleep(std::time::Duration::from_millis(80)),
        }
    }
    tasks.control.disconnect();
    // Drain the private workers under the root lock before marking clean.
    host.close_admission();
    drop(private);
    drop(tasks);
    host.stop()?;
    result
}

fn connection(
    root: &Path,
    tasks: &Tasks,
    input: impl Read,
    output: Output,
    mut rebind: bool,
    #[cfg(windows)] private: &mut crate::personal::Leases,
) -> Result<()> {
    #[cfg(windows)]
    let paired = private.paired() || rebind;
    #[cfg(not(windows))]
    let paired = false;
    let content = root.join("studio.sqlite3");
    let (send, rx) = mpsc::sync_channel::<Frame>(32);
    let core = tasks.clone();
    let sink = output.clone();
    let bound = Arc::new(std::sync::atomic::AtomicBool::new(!rebind));
    #[cfg(windows)]
    let authorized = bound.clone();
    // Do not let a Studio operation stall task reads or fill the personal lane.
    let (studio_tx, studio_rx) = mpsc::sync_channel::<Frame>(32);
    let studio_sink = output.clone();
    let ready = bound.clone();
    #[cfg(windows)]
    let catalog = tasks.clone();
    #[cfg(windows)]
    let profile = root.to_owned();
    let library = thread::spawn(move || {
        let mut studio = None;
        for f in studio_rx {
            // Only our private tasks lane can issue a directory probe. Share
            // the I/O queue with Studio, never its public command parser.
            #[cfg(windows)]
            if f.lane == "tasks" {
                let result = local_tasks::directory::read(f.payload.get(), &profile, |space| {
                    if !ready.load(std::sync::atomic::Ordering::Acquire) {
                        return Err("ERR_SCOPE_INVALID");
                    }
                    catalog
                        .inner
                        .lock()
                        .map_err(|_| CLOSED)?
                        .store()?
                        .directory_scope(space)
                });
                let reply = match result {
                    Ok(value) => json!({"ok":value}),
                    Err(code) => json!({"error":code}),
                };
                if studio_sink.reply(&f.lane, &f.id, reply).is_err() {
                    break;
                }
                continue;
            }
            let payload = if !ready.load(std::sync::atomic::Ordering::Acquire) {
                json!({"error":"ERR_SCOPE_INVALID"})
            } else {
                if studio.is_none() {
                    studio = workspace::Service::open(&content).ok();
                }
                match studio.as_mut() {
                    Some(db) => db.handle(f.payload.get().as_bytes()),
                    None => json!({"error":"ERR_STORAGE_UNAVAILABLE"}),
                }
            };
            if studio_sink.reply(&f.lane, &f.id, payload).is_err() {
                break;
            }
        }
    });
    let ordinary = thread::spawn(move || {
        let mut bridge = events::Bridge::default();
        #[derive(Deserialize)]
        struct Head<'a> {
            op: &'a str,
        }
        for f in rx {
            let body = f.payload.get();
            let mut response = if rebind {
                core.rebind(body).inspect(|hello| {
                    if hello["capability"] == "task_space_v1" {
                        rebind = false;
                        bound.store(true, std::sync::atomic::Ordering::Release);
                    }
                })
            } else if serde_json::from_str::<Head>(body)
                .is_ok_and(|head| head.op.starts_with("console.") || head.op == "session.execution")
            {
                bridge.request(&core, body, &sink)
            } else {
                core.handle(body, paired)
            };
            if let Ok(v) = &mut response {
                if v["capability"] == "task_space_v1" {
                    if let Some(caps) = v["capabilities"].as_array_mut() {
                        caps.push(json!("agent_console_events_v1"));
                        caps.push(json!("agent_dispatch_gate_v1"));
                        #[cfg(windows)]
                        caps.push(json!("extension_directory_v1"));
                        #[cfg(windows)]
                        caps.push(json!("extension_distribution_v1"));
                    }
                }
            }
            let payload = match response {
                Ok(v) => json!({"ok":v}),
                Err(code) => json!({"error":code}),
            };
            if sink.reply(&f.lane, &f.id, payload).is_err() || bridge.acknowledged(&sink).is_err() {
                break;
            }
        }
        // Dropping the bridge revokes all pages and joins the old WAL reader
        // before the resident loop is allowed to accept a new document.
    });
    let mut stdin = io::BufReader::new(input);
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
        #[cfg(windows)]
        let f = {
            let mut charged = f;
            let Ok(ticket) = tasks.limits.queued(raw.len() + 512) else {
                if output
                    .reply(
                        &charged.lane,
                        &charged.id,
                        json!({"error":"ERR_SERVICE_BUSY"}),
                    )
                    .is_err()
                {
                    break Err(CLOSED);
                }
                continue;
            };
            charged._charge = Some(ticket);
            charged
        };
        drop(raw);
        if f.lane == "personal" {
            #[cfg(windows)]
            if !authorized.load(std::sync::atomic::Ordering::Acquire)
                || private.accept(f.id, f.payload.get(), &output).is_err()
            {
                break Err(CLOSED);
            }
            #[cfg(not(windows))]
            if output
                .reply("personal", &f.id, json!({"closed":true}))
                .is_err()
            {
                break Err(CLOSED);
            }
        } else {
            #[cfg(windows)]
            let scan = f.lane == "tasks" && local_tasks::directory::matches(f.payload.get());
            #[cfg(not(windows))]
            let scan = false;
            let lane = if f.lane == "studio" || scan {
                &studio_tx
            } else {
                &send
            };
            match lane.try_send(f) {
                Ok(()) => (),
                Err(mpsc::TrySendError::Full(f)) => {
                    if output
                        .reply(&f.lane, &f.id, json!({"error":"ERR_SERVICE_BUSY"}))
                        .is_err()
                    {
                        break Err(CLOSED);
                    }
                }
                Err(mpsc::TrySendError::Disconnected(_)) => break Err(CLOSED),
            }
        }
    };
    #[cfg(windows)]
    private.disconnect();
    drop(send);
    drop(studio_tx);
    output.close();
    let library_result = library.join();
    let ordinary_result = ordinary.join();
    library_result.map_err(|_| CLOSED)?;
    ordinary_result.map_err(|_| CLOSED)?;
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
