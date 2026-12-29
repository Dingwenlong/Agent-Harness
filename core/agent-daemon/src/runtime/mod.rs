//! Local, authenticated runtime and its native command-line client.
pub(crate) mod application;
mod client;
#[cfg(test)]
mod desktop_init_tests;
pub(crate) mod limits;
mod lite;
pub(crate) use lite::BotModel;
pub(crate) use lite::Lite;
mod protocol;
mod registry;
pub(crate) mod root;
#[cfg(test)]
mod tests;
mod transport;
pub(crate) use protocol::attach;
pub use protocol::Host;
pub(crate) use registry::now;
pub use registry::Config;
pub use root::{Ledger, Root};
use serde_json::{json, Value};
use std::{
    ffi::OsString,
    fs::File,
    io::{self, BufRead, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
const INVALID: &str = "invalid_request";
const DENIED: &str = "access_denied";
const RECOVER: &str = "recovery_required";
pub const BUSY: &str = "instance_busy";
type Result<T> = std::result::Result<T, &'static str>;
fn random(len: usize) -> Result<String> {
    let mut bytes = vec![0; len];
    getrandom::getrandom(&mut bytes).map_err(|_| DENIED)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
pub fn line(input: &mut impl BufRead, max: u64) -> Result<String> {
    let mut bytes = vec![];
    input
        .take(max + 2)
        .read_until(b'\n', &mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.pop() != Some(b'\n') {
        return Err(INVALID);
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    if bytes.is_empty() || bytes.len() as u64 > max || bytes.iter().any(|b| *b < 32) {
        return Err(INVALID);
    }
    String::from_utf8(bytes).map_err(|_| INVALID)
}
pub fn managed(file: &Path, studio: bool) -> Result<(Root, File, Ledger)> {
    let suffix = if studio {
        "studio.sqlite3"
    } else {
        "project-tasks/tasks.sqlite3"
    };
    if !file.ends_with(suffix) {
        return Err(DENIED);
    }
    let dir = file.parent().ok_or(DENIED)?;
    let r = Root::resolve(if studio {
        dir
    } else {
        dir.parent().ok_or(DENIED)?
    })?;
    let lock = r.lock()?;
    let ledger = Ledger::open(&r)?;
    Ok((r, lock, ledger))
}
fn emit(v: &Value) -> Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{v}")
        .and_then(|_| out.flush())
        .map_err(|_| DENIED)
}
fn announce(v: Value) -> Result<()> {
    let error = v["type"] == "error";
    emit(&v)?;
    if error {
        std::process::exit(1)
    }
    Ok(())
}
pub fn cli(args: &[OsString]) -> Result<()> {
    let (args, test) = match args {
        [rest @ .., flag, root]
            if cfg!(all(debug_assertions, feature = "runtime-isolation"))
                && flag == "--test-app-root" =>
        {
            (rest, Some(Path::new(root)))
        }
        _ => (args, None),
    };
    let [prefix @ .., flag] = args else {
        return Err(INVALID);
    };
    if flag != "--profile-stdin" {
        return Err(INVALID);
    }
    let (prefix, project) = match prefix {
        [cmd @ .., opt, space] if opt == "--project" => {
            let id = space
                .to_str()
                .filter(|s| agent_proto::local_tasks::hex(s, 32))
                .ok_or(INVALID)?;
            (cmd, Some(id))
        }
        _ => (prefix, None),
    };
    let cmd = match prefix {
        [c] if c == "connect" && project.is_none() => "connect",
        [c] if c == "checklist" => "checklist",
        [c, mode]
            if c == "migrate"
                && project.is_none()
                && matches!(
                    mode.to_str(),
                    Some(
                        "--to-9"
                            | "--rehearse-9"
                            | "--verify"
                            | "--to-10"
                            | "--rehearse-10"
                            | "--verify-10"
                            | "--to-11"
                            | "--rehearse-11"
                            | "--verify-11"
                            | "--init-dir3"
                            | "--to-dir3"
                            | "--rehearse-dir3"
                            | "--verify-dir3"
                    )
                ) =>
        {
            mode.to_str().ok_or(INVALID)?
        }
        [c, a] if c == "client" && a == "observe" && project.is_some() => "observe",
        [c, a] if c == "serve" && project.is_none() && (a == "--open" || a == "--init") => {
            a.to_str().ok_or(INVALID)?
        }
        [c, a]
            if c == "client"
                && matches!(a.to_str(), Some("pair" | "restore" | "status" | "revoke")) =>
        {
            a.to_str().ok_or(INVALID)?
        }
        _ => return Err(INVALID),
    };
    let mut input = io::stdin().lock();
    let root = Root::resolve(Path::new(&line(&mut input, 32768)?))?;
    // Refuse a missing or overlapping test namespace before touching the ledger.
    if cfg!(all(debug_assertions, feature = "runtime-isolation")) {
        let p = test.ok_or(DENIED)?;
        let target = registry::Config::test_root(p)?;
        if target.path.starts_with(&root.path)
            || root.path.starts_with(&target.path)
            || target.id == root.id
        {
            return Err(DENIED);
        }
    }
    if let Some(version) = match cmd {
        "--init-dir3" | "--to-dir3" | "--rehearse-dir3" | "--verify-dir3" => {
            let version = root::directory_upgrade::run(&root, test, cmd)?;
            return emit(&json!({"type":"verified","directory_schema":version}));
        }
        "--verify" => Some(root::verify_9(&root, test)?),
        "--to-9" | "--rehearse-9" => Some(root::migrate_9_for(&root, test, cmd == "--rehearse-9")?),
        "--verify-10" => Some(root::verify_10(&root, test)?),
        "--to-10" | "--rehearse-10" => {
            Some(root::migrate_10_for(&root, test, cmd == "--rehearse-10")?)
        }
        "--verify-11" => Some(root::verify_11(&root, test)?),
        "--to-11" | "--rehearse-11" => {
            Some(root::migrate_11_for(&root, test, cmd == "--rehearse-11")?)
        }
        _ => None,
    } {
        drop(input);
        return emit(&json!({"type":"verified","schema":version}));
    }
    if !cmd.starts_with("--") {
        drop(input);
        return announce(protocol::invoke(&root, test, cmd, project, None)?);
    }
    let since = Instant::now();
    let mut delay = 80;
    let _lock = loop {
        match root.lock() {
            Ok(l) => break l,
            Err(BUSY) => {
                if cmd == "--init" {
                    return Err(BUSY);
                }
                match protocol::client(&root, test, "connect") {
                    Ok(v) => {
                        return emit(
                            &json!({"type":"already_running","instance_epoch":v["instance_epoch"]}),
                        )
                    }
                    Err("not_running" | BUSY) => {}
                    Err(e) => return Err(e),
                }
                if since.elapsed() >= Duration::from_secs(10) {
                    return Err(BUSY);
                }
                std::thread::sleep(Duration::from_millis(delay));
                delay = (delay * 2).min(500);
            }
            Err(e) => return Err(e),
        }
    };
    let isolated = test.map(|p| Config::open(Some(p))).transpose()?;
    let ledger = if cmd == "--init" {
        root::init(&root, None)?
    } else {
        Ledger::open(&root)?
    };
    let service = std::sync::Arc::new(std::sync::Mutex::new(crate::local_tasks::Service::new(
        root.path.join("project-tasks/tasks.sqlite3"),
    )));
    let mut host = Host::start(
        &root,
        &ledger,
        match isolated {
            Some(c) => c,
            None => Config::open(None)?,
        },
        "standalone",
        limits::Limits::default(),
        service.clone(),
    )?;
    service.lock().map_err(|_| DENIED)?.attach(ledger);
    emit(
        &json!({"type":"ready","protocol":"centaurus.runtime","version":1,"instance_epoch":host.epoch()}),
    )?;
    // The launcher owns the lifecycle pipe. EOF is an orderly shutdown.
    drop(input);
    let signal = attach::wait_launcher(&host);
    host.stop()?;
    signal
}
