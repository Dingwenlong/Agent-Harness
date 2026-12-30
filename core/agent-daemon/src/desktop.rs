//! One daemon per profile. Keep credentials, ordinary task messages and content
//! requests on disjoint, bounded lanes. A pending native challenge must not
//! prevent the main process from re-reading the project authorization.
use crate::{local_tasks, workspace};
use agent_storage::local_tasks::authority::ExecutionAuthority;
#[cfg(windows)]
mod bots;
#[cfg(windows)]
pub(crate) use bots::MemberFlight;
mod execution;
#[cfg(windows)]
mod plan;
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
    #[serde(skip)]
    caller: Option<ExecutionAuthority>,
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
        #[cfg(windows)]
        "locale" | "history" if f.payload.get().len() <= 4096 => 1,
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
#[cfg(windows)]
mod local_reads;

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
    pending_root: Option<PathBuf>,
    center_bots: bool,
    #[cfg(windows)]
    pub(crate) member_lite: Arc<std::sync::OnceLock<Arc<crate::runtime::Lite>>>,
    #[cfg(windows)]
    member_flight: Arc<Mutex<std::sync::Weak<MemberFlight>>>,
    #[cfg(all(windows, debug_assertions, feature = "runtime-isolation"))]
    local_loop_only: bool,
    pub path: PathBuf,
    #[cfg(windows)]
    limits: crate::runtime::limits::Limits,
    inner: Arc<Mutex<local_tasks::Service>>,
    pub control: Control,
    pub(crate) authority: ExecutionAuthority,
    challenges: Arc<Mutex<execution::Challenges>>,
}
impl Tasks {
    fn new(root: &Path, authority: ExecutionAuthority) -> Self {
        let path = root.join("project-tasks/tasks.sqlite3");
        Self {
            pending_root: None,
            center_bots: false,
            #[cfg(windows)]
            member_lite: Default::default(),
            #[cfg(windows)]
            member_flight: Default::default(),
            #[cfg(all(windows, debug_assertions, feature = "runtime-isolation"))]
            local_loop_only: false,
            #[cfg(windows)]
            limits: Default::default(),
            inner: Arc::new(Mutex::new(local_tasks::Service::new(path.clone()))),
            path,
            control: Control::default(),
            authority,
            challenges: Default::default(),
        }
    }
    #[cfg(all(windows, test))]
    pub(crate) fn release_background(&self) {
        self.authority.release_background()
    }
    pub(crate) fn background(&self) -> Option<Value> {
        self.authority.background()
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
    #[cfg(windows)]
    pub(crate) fn personal_readers(
        &self,
    ) -> Result<agent_storage::local_tasks::store::gateway::ReaderBindings> {
        self.authority.check()?;
        Ok(self
            .inner
            .lock()
            .map_err(|_| CLOSED)?
            .store()?
            .reader_bindings())
    }
    pub fn call(&self, op: Value) -> Result<Value> {
        let input = serde_json::to_vec(&op).map_err(|_| CLOSED)?;
        self.inner
            .lock()
            .map_err(|_| CLOSED)?
            .handle_as(&input, &self.authority)
    }
    fn handle(&self, body: &str, paired: bool) -> Result<Value> {
        #[derive(Deserialize)]
        struct Head {
            op: String,
        }
        let Head { op } = serde_json::from_str(body).map_err(|_| "ERR_INVALID_REQUEST")?;
        if op.starts_with("dispatch.") && op != "dispatch.inspect" {
            if op != "dispatch.receipt"
                || !serde_json::from_str::<Value>(body).is_ok_and(|v| v.get("input").is_some())
            {
                return if paired {
                    self.dispatch(body)
                } else {
                    Err("ERR_POLICY_DENIED")
                };
            }
        }
        if op == "agent.hold"
            && self
                .inner
                .lock()
                .map_err(|_| CLOSED)?
                .store()?
                .controlled_plan()
        {
            return Err("ERR_POLICY_DENIED");
        }
        if op.starts_with("agent.") {
            return self.control.command(body);
        }
        if paired && op.starts_with("loop.") {
            #[cfg(all(windows, debug_assertions, feature = "runtime-isolation"))]
            if self.local_loop_only {
                return self
                    .inner
                    .lock()
                    .map_err(|_| CLOSED)?
                    .handle_as(body.as_bytes(), &self.authority);
            }
            return Err("ERR_POLICY_DENIED");
        }
        #[cfg(windows)]
        if op == "session.learning" {
            if let Some(row) = local_tasks::detached_learning(self, body)? {
                return Ok(row);
            }
        }
        #[cfg(windows)]
        let _prepared = if matches!(
            op.as_str(),
            "task.review" | "task.mode.preview" | "task.mode.submit" | "task.control"
        ) {
            let v: Value = serde_json::from_str(body).map_err(|_| "ERR_INVALID_REQUEST")?;
            let project = match op.as_str() {
                "task.review" => v["space"].as_str(),
                "task.mode.preview" | "task.mode.submit" if !v["draft"]["generation"].is_null() => {
                    v["draft"]["space"].as_str()
                }
                "task.control"
                    if matches!(
                        v["input"]["action"].as_str(),
                        Some("advance" | "amend" | "renew" | "correct")
                    ) =>
                {
                    v["input"]["space"].as_str()
                }
                _ => None,
            };
            self.prepare_methods(project)?
        } else {
            None
        };
        #[cfg(windows)]
        let _console =
            if matches!(op.as_str(), "console.snapshot" | "console.detail") {
                let v: Value = serde_json::from_str(body).map_err(|_| "ERR_INVALID_REQUEST")?;
                Some(self.prepare_console_methods(
                    v["space"].as_str().ok_or("ERR_INVALID_REQUEST")?,
                    None,
                )?)
            } else {
                None
            };
        #[cfg(windows)]
        let _dispatch = if matches!(op.as_str(), "dispatch.inspect" | "session.execution") {
            let v: Value = serde_json::from_str(body).map_err(|_| "ERR_INVALID_REQUEST")?;
            self.prepare_dispatch_methods(
                v["space"].as_str().ok_or("ERR_INVALID_REQUEST")?,
                v["id"].as_str().ok_or("ERR_INVALID_REQUEST")?,
            )?
        } else {
            None
        };
        self.inner
            .lock()
            .map_err(|_| CLOSED)?
            .handle_as(body.as_bytes(), &self.authority)
    }
}

#[cfg(all(windows, test))]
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
    #[cfg(windows)]
    let ledger = crate::runtime::Ledger::open(&physical)?;
    #[cfg(windows)]
    let tasks = Tasks::new(root, ledger.authority.clone());
    #[cfg(not(windows))]
    let tasks = Tasks::new(root, ExecutionAuthority::desktop("desktop", "")?);
    #[cfg(windows)]
    tasks.inner.lock().map_err(|_| CLOSED)?.attach(ledger);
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
        #[cfg(windows)]
        None,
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
    #[cfg(all(debug_assertions, feature = "runtime-isolation"))]
    crate::runtime::Config::test_root(root)?;
    let _writer = match physical.lock() {
        Ok(lock) => lock,
        Err(e) if e == crate::runtime::BUSY && !first => match handoff::bootstrap(&physical, peer)?
        {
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
    let tasks = Tasks::new(root, ledger.authority.clone());
    #[cfg(all(debug_assertions, feature = "runtime-isolation"))]
    let (tasks, config) = {
        // Verified disposable package. Both model paths must be disabled.
        // Only the existing local loop lane is available to the fixture.
        let exe = std::env::current_exe().map_err(|_| CLOSED)?;
        let dir = exe.parent().ok_or(CLOSED)?;
        let config = crate::runtime::Config::open(Some(&dir.join("runtime-test-app-root")))?;
        let mut tasks = tasks;
        tasks.local_loop_only = ["personal-text.disabled", "personal-connect.disabled"]
            .iter()
            .all(|n| {
                std::fs::symlink_metadata(dir.join(n))
                    .is_ok_and(|m| m.is_file() && !m.is_symlink() && m.len() == 0)
            });
        if !tasks.local_loop_only {
            return Err(CLOSED);
        }
        (tasks, config)
    };
    #[cfg(not(all(debug_assertions, feature = "runtime-isolation")))]
    let config = crate::runtime::Config::open(None)?;
    let mut tasks = tasks;
    tasks.pending_root = Some(config.path.clone());
    // The verified private peer and its serialized background handoffs
    // share one slot. Reserve it before advertising either endpoint.
    let mut desktop_slot = tasks
        .limits
        .admit(crate::runtime::limits::SESSION, false, true)?;
    desktop_slot.authenticated();
    let mut host = crate::runtime::Host::start(
        &physical,
        &ledger,
        config,
        "desktop",
        tasks.limits.clone(),
        tasks.inner.clone(),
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
        Some(&host),
    );
    while tasks.background().is_some() {
        match handoff::accept(root, peer, || tasks.background().is_some()) {
            Ok(Some((io, client))) => {
                private.attach(client);
                let out = Output::new(io.try_clone().map_err(|_| CLOSED)?);
                result = connection(root, &tasks, io, out, true, &mut private, Some(&host));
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

// Keep the benchmark on the actual desktop framing, queues and connection
// teardown. The isolated test supplies the same ledger and pool as Runtime.
#[cfg(all(test, windows))]
pub(crate) fn benchmark_connection(
    root: &Path,
    ledger: crate::runtime::Ledger,
    host: &crate::runtime::Host,
    service: Arc<Mutex<local_tasks::Service>>,
    limits: crate::runtime::limits::Limits,
    input: io::PipeReader,
    output: io::PipeWriter,
) {
    let mut tasks = Tasks::new(root, ledger.authority.clone());
    tasks.inner = service;
    tasks.limits = limits;
    let mut slot = tasks
        .limits
        .admit(crate::runtime::limits::SESSION, false, true)
        .unwrap();
    slot.authenticated();
    tasks.inner.lock().unwrap().attach(ledger);
    let mut private = crate::personal::Leases::new(tasks.clone(), None);
    let result = connection(
        root,
        &tasks,
        input,
        Output::new(output),
        false,
        &mut private,
        Some(host),
    );
    tasks.control.disconnect();
    result.unwrap();
}

fn connection(
    root: &Path,
    tasks: &Tasks,
    input: impl Read,
    output: Output,
    mut rebind: bool,
    #[cfg(windows)] private: &mut crate::personal::Leases,
    #[cfg(windows)] host: Option<&crate::runtime::Host>,
) -> Result<()> {
    #[cfg(windows)]
    let paired = private.paired() || rebind;
    #[cfg(not(windows))]
    let paired = false;
    let content = root.join("studio.sqlite3");
    let mut tasks = tasks.clone();
    if rebind {
        tasks.authority = tasks.authority.reconnect()?;
    }
    #[cfg(windows)]
    {
        // Never inherit an opt-in or a confirmation host across a handoff.
        tasks.member_lite = Default::default();
        private.rebind_tasks(tasks.clone());
    }
    let (send, rx) = mpsc::sync_channel::<Frame>(32);
    let mut core = tasks.clone();
    let sink = output.clone();
    let bound = Arc::new(std::sync::atomic::AtomicBool::new(!rebind));
    let opened = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let hello_ok = opened.clone();
    #[cfg(windows)]
    let authorized = bound.clone();
    #[cfg(windows)]
    let auxiliary = local_reads::Lanes::start(host, output.clone(), opened.clone());
    // Do not let a Studio operation stall task reads or fill the personal lane.
    let (studio_tx, studio_rx) = mpsc::sync_channel::<Frame>(32);
    let studio_sink = output.clone();
    let ready = bound.clone();
    let catalog = tasks.clone();
    #[cfg(windows)]
    let directory = Arc::new(std::sync::OnceLock::<bots::Directory>::new());
    #[cfg(windows)]
    let gateway = directory.clone();
    #[cfg(windows)]
    let profile = root.to_owned();
    let library = thread::spawn(move || {
        let mut studio = None;
        for f in studio_rx {
            // Only our private tasks lane can issue a directory probe. Share
            // the I/O queue with Studio, never its public command parser.
            #[cfg(windows)]
            if f.lane == "tasks" {
                let result = if local_tasks::directory::is_gateway(f.payload.get()) {
                    gateway
                        .get()
                        .zip(f.caller.as_ref())
                        .filter(|_| ready.load(std::sync::atomic::Ordering::Acquire))
                        .ok_or("ERR_POLICY_DENIED")
                        .and_then(|(d, caller)| d.request(caller, f.payload.get()))
                } else {
                    local_tasks::directory::read(f.payload.get(), &profile, |space| {
                        if !ready.load(std::sync::atomic::Ordering::Acquire) {
                            return Err("ERR_SCOPE_INVALID");
                        }
                        catalog
                            .inner
                            .lock()
                            .map_err(|_| CLOSED)?
                            .store()?
                            .directory_scope(space)
                    })
                };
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
                    // The first Studio open can create the library. Serialize
                    // that transition with proof of an absent library.
                    let Ok(mut writer) = catalog.inner.lock() else {
                        break;
                    };
                    writer
                        .studio_epoch
                        .store(false, std::sync::atomic::Ordering::Release);
                    agent_storage::local_tasks::store::events::notify();
                    writer.studio_epoch = Arc::new(std::sync::atomic::AtomicBool::new(true));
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
    #[cfg(windows)]
    // Pairing and an authenticated desktop host gate the whole protocol.
    // Missing Lite only takes away writes on an otherwise eligible peer.
    let mut members = host
        .filter(|_| paired && core.pending_root.is_some())
        .map(|host| bots::Channel::new(host.desktop_lite()));
    let ordinary = thread::spawn(move || {
        let mut bridge = events::Bridge::default();
        #[derive(Deserialize)]
        struct Head<'a> {
            op: &'a str,
            view: Option<&'a str>,
        }
        for f in rx {
            if let Some(caller) = f.caller {
                core.authority = caller;
            }
            let body = f.payload.get();
            let head = serde_json::from_str::<Head>(body).ok();
            #[cfg(windows)]
            let hello = head
                .as_ref()
                .filter(|h| h.op == "task_space_v1")
                .and_then(|_| serde_json::from_str::<bots::Hello>(body).ok());
            #[cfg(windows)]
            let normalized = hello.as_ref().map(bots::Hello::base);
            #[cfg(windows)]
            let body = normalized.as_deref().unwrap_or(body);
            #[cfg(windows)]
            if !rebind
                && head
                    .as_ref()
                    .is_some_and(|h| h.op.starts_with("bot.") || h.op == "operation.get")
            {
                // A pending Win32 decision never stalls ordinary reads or the
                // control lane. Only the worker that consumed the intent replies.
                let reply = match members
                    .as_mut()
                    .ok_or("ERR_POLICY_DENIED")
                    .and_then(|channel| channel.handle(&core, body, &sink, &f.id))
                {
                    Ok(None) => continue,
                    Ok(Some(value)) => json!({"ok":value}),
                    Err(code) => json!({"error":code}),
                };
                if sink.reply(&f.lane, &f.id, reply).is_err() {
                    break;
                }
                continue;
            }
            let mut response = if rebind {
                core.rebind(body).inspect(|hello| {
                    if hello["capability"] == "task_space_v1" {
                        rebind = false;
                        bound.store(true, std::sync::atomic::Ordering::Release);
                    }
                })
            } else if head.is_some_and(|head| {
                head.op.starts_with("console.")
                    || head.op == "session.execution"
                    || (head.op == "space.page" && head.view.is_some())
            }) {
                bridge.request(&core, body, &sink)
            } else {
                core.handle(body, paired)
            };
            if let Ok(v) = &mut response {
                if v["capability"] == "task_space_v1" {
                    #[cfg(windows)]
                    if let (Some(hello), Some(members)) = (hello, members.as_mut()) {
                        members.negotiate(&mut core, hello.bots, hello.learning, v);
                        if !rebind {
                            if let Some(access) = members.directory(&core, v) {
                                let _ = directory.set(access);
                            }
                        }
                    }
                    if let Some(caps) = v["capabilities"].as_array_mut() {
                        caps.push(json!("agent_console_events_v1"));
                        caps.push(json!("task_center_read_v1"));
                        caps.push(json!("agent_dispatch_gate_v1"));
                        caps.push(json!("execution_authority_v1"));
                        if paired {
                            caps.push(json!("dispatch_challenge_v1"));
                            #[cfg(windows)]
                            if core.pending_root.is_some() {
                                caps.push(json!("conversation.find"));
                                caps.push(json!("settings.locale.v1"));
                            }
                        }
                        #[cfg(windows)]
                        caps.push(json!("extension_directory_v1"));
                        #[cfg(windows)]
                        if core.inner.lock().is_ok_and(|service| {
                            matches!(
                                service.store().and_then(|db| db.schema_version()),
                                Ok(8..=10)
                            )
                        }) {
                            caps.push(json!("directory_legacy_v1"));
                        }
                        #[cfg(windows)]
                        caps.push(json!("extension_distribution_v1"));
                    }
                    if paired {
                        v["registration_ref"] = json!(core.authority.registration());
                        v["client_id"] = json!(core.authority.client_id());
                        if let Some(path) = &core.pending_root {
                            v["pending_root"] = json!(path.to_str());
                        }
                    }
                    hello_ok.store(true, std::sync::atomic::Ordering::Release);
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
        let Ok(mut f) = parse(&raw) else {
            break Err(CLOSED);
        };
        // Release runs before the ordinary queue. Queued frames retain the
        // original, now-closed connection even when the view immediately reopens.
        if f.lane == "tasks" && execution::is_control(f.payload.get()) {
            let result = if opened.load(std::sync::atomic::Ordering::Acquire) {
                tasks.run_command(f.payload.get())
            } else {
                Err("ERR_SCOPE_INVALID")
            };
            #[cfg(windows)]
            if matches!(result, Ok(true)) {
                private.rebind_tasks(tasks.clone());
            }
            let payload = match result {
                Ok(_) => json!({"ok":true}),
                Err(e) => json!({"error":e}),
            };
            if output.reply(&f.lane, &f.id, payload).is_err() {
                break Err(CLOSED);
            }
            continue;
        }
        f.caller = Some(tasks.authority.clone());
        #[cfg(windows)]
        let f = {
            let mut charged = f;
            let reply = match charged.lane.as_str() {
                "history" => 2 * 65536,
                "locale" => 8192,
                _ => 0,
            };
            let Ok(ticket) = tasks.limits.queued(raw.len() + reply + 512) else {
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
        #[cfg(windows)]
        if f.lane == "locale" || f.lane == "history" {
            if auxiliary.queue(f, &output).is_err() {
                break Err(CLOSED);
            }
            continue;
        }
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
    auxiliary.cancel();
    tasks.disconnect();
    #[cfg(windows)]
    private.disconnect();
    drop(send);
    drop(studio_tx);
    output.close();
    #[cfg(windows)]
    auxiliary.join()?;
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
