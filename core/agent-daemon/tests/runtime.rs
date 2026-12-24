//! Real, isolated Rust processes. No approval bridge, desktop or model.
#![cfg(all(windows, debug_assertions, feature = "runtime-isolation"))]
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Barrier},
    thread,
};

struct Fixture {
    base: PathBuf,
    root: PathBuf,
    app: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let mut id = [0; 16];
        getrandom::getrandom(&mut id).unwrap();
        let base = std::env::temp_dir().join(format!("runtime-{:x}", u128::from_le_bytes(id)));
        let root = base.join("空 目录");
        let app = base.join("config");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir(&app).unwrap();
        Self { base, root, app }
    }
    fn run(&self, cmd: &[&str]) -> Proc {
        self.launch(Path::new(env!("CARGO_BIN_EXE_agent-daemon")), cmd)
    }
    fn launch(&self, exe: &Path, cmd: &[&str]) -> Proc {
        let mut child = Command::new(exe)
            .arg("runtime")
            .args(cmd)
            .arg("--profile-stdin")
            .arg("--test-app-root")
            .arg(&self.app)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.as_mut().unwrap(), "{}", self.root.display()).unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        Proc(child, serde_json::from_str(&line).unwrap())
    }
    fn marker(&self) -> i64 {
        let mut list = fs::read_dir(self.app.join("runtime")).unwrap();
        let p = list
            .next()
            .unwrap()
            .unwrap()
            .path()
            .join("registrations-v1.sqlite3");
        assert!(list.next().is_none());
        let c = Connection::open_with_flags(p, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        c.query_row("SELECT clean_shutdown FROM workspace_state", [], |r| {
            r.get(0)
        })
        .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        assert_eq!(self.base.parent(), Some(std::env::temp_dir().as_path()));
        fs::remove_dir_all(&self.base).unwrap()
    }
}
struct Proc(Child, Value);
impl Proc {
    fn stop(&mut self) {
        self.0.stdin.take();
        assert!(self.0.wait().unwrap().success(), "{:?}", self.1)
    }
}
impl Drop for Proc {
    fn drop(&mut self) {
        self.0.stdin.take();
        let _ = self.0.wait();
    }
}
#[test]
fn launch_race() {
    let f = Fixture::new();
    assert_eq!(f.run(&["connect"]).1["code"], "not_running");
    assert!(!f.root.join("centaurus.lock").exists());
    let mut initial = f.run(&["serve", "--init"]);
    assert_eq!(initial.1["type"], "ready", "{}", initial.1);
    initial.stop();
    assert_eq!(f.marker(), 1);
    let barrier = Arc::new(Barrier::new(2));
    let (mut a, mut b) = thread::scope(|s| {
        let launch = || {
            barrier.wait();
            f.run(&["serve", "--open"])
        };
        let t = s.spawn(launch);
        let b = launch();
        (t.join().unwrap(), b)
    });
    if a.1["type"] != "ready" {
        std::mem::swap(&mut a, &mut b)
    }
    assert_eq!(a.1["type"], "ready", "{}", a.1);
    assert_eq!(b.1["type"], "already_running", "{}", b.1);
    assert_eq!(a.1["instance_epoch"], b.1["instance_epoch"]);
    assert_eq!(f.marker(), 0);
    assert_eq!(f.run(&["client", "status"]).1["code"], "pairing_required");
    let relocated = f.base.join("relocated.exe");
    fs::copy(env!("CARGO_BIN_EXE_agent-daemon"), &relocated).unwrap();
    assert_eq!(
        f.launch(&relocated, &["connect"]).1["instance_epoch"],
        a.1["instance_epoch"]
    );
    for (cmd, p) in [
        ("local-tasks", "project-tasks/tasks.sqlite3"),
        ("workspace", "studio.sqlite3"),
        ("desktop", ""),
    ] {
        let denied = Command::new(env!("CARGO_BIN_EXE_agent-daemon"))
            .arg(cmd)
            .arg(f.root.join(p))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(!denied.status.success());
    }
    assert!(!f.root.join("studio.sqlite3").exists());
    a.0.kill().unwrap();
    a.0.wait().unwrap();
    assert_eq!(f.marker(), 0);
    let mut reopened = f.run(&["serve", "--open"]);
    assert_eq!(reopened.1["type"], "ready");
    assert_ne!(reopened.1["instance_epoch"], a.1["instance_epoch"]);
    reopened.stop();
    assert_eq!(f.marker(), 1);
}
#[test]
fn init_publish_and_strict_open_v8() {
    let f = Fixture::new();
    let mut missing = Command::new(env!("CARGO_BIN_EXE_agent-daemon"))
        .args(["runtime", "serve", "--init", "--profile-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(missing.stdin.take().unwrap(), "{}", f.root.display()).unwrap();
    let result = missing.wait_with_output().unwrap();
    assert!(!result.status.success());
    assert!(fs::read_dir(&f.root).unwrap().next().is_none());
    fs::write(f.root.join("unknown"), "x").unwrap();
    assert_eq!(f.run(&["serve", "--init"]).1["code"], "recovery_required");
    fs::remove_file(f.root.join("unknown")).unwrap();
    assert!(!f.root.join("project-tasks").exists());
    let mut proc = f.run(&["serve", "--init"]);
    proc.stop();
    let dir = f.root.join("project-tasks");
    let db = Connection::open(dir.join("tasks.sqlite3")).unwrap();
    db.execute_batch("PRAGMA user_version=7").unwrap();
    drop(db);
    assert_eq!(f.run(&["serve", "--open"]).1["code"], "schema_incompatible");
    let db = Connection::open(dir.join("tasks.sqlite3")).unwrap();
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
            .unwrap(),
        7
    );
    drop(db);
    fs::remove_file(dir.join("binding")).unwrap();
    assert_eq!(f.run(&["serve", "--open"]).1["code"], "recovery_required");
    assert!(!dir.join("binding").exists());
}
