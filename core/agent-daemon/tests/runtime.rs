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
        self.launch_at(exe, cmd, &self.root)
    }
    fn launch_at(&self, exe: &Path, cmd: &[&str], profile: &Path) -> Proc {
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
        writeln!(child.stdin.as_mut().unwrap(), "{}", profile.display()).unwrap();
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
fn two_initializers_publish_exactly_one_workspace() {
    let f = Fixture::new();
    let ready = Barrier::new(2);
    let open = || {
        ready.wait();
        f.run(&["serve", "--init"])
    };
    let (mut a, mut b) = thread::scope(|s| {
        let left = s.spawn(open);
        let right = open();
        (left.join().unwrap(), right)
    });
    if b.1["type"] == "ready" {
        std::mem::swap(&mut a, &mut b);
    }
    assert_eq!(a.1["type"], "ready");
    assert_eq!(
        b.1,
        serde_json::json!({"type":"error","code":"instance_busy"})
    );
    assert_eq!(
        f.run(&["connect"]).1["instance_epoch"],
        a.1["instance_epoch"]
    );
    assert_eq!(f.marker(), 0);
    assert!(!f.root.join(".init-staging").exists());
    a.stop();
    assert_eq!(f.marker(), 1);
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

fn schema(profile: &Path) -> String {
    let db = Connection::open_with_flags(
        profile.join("project-tasks/tasks.sqlite3"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .unwrap();
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF")
        .unwrap();
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        8
    );
    let mut q = db.prepare("SELECT type,name,tbl_name,sql FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%' ORDER BY type,name").unwrap();
    let rows = q
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(rows.len(), 385);
    agent_proto::sha256(&serde_json::to_vec(&rows).unwrap())
}

#[test]
fn explicit_offline_ctsk9_commands_rehearse_upgrade_and_resume() {
    let f = Fixture::new();
    let mut server = f.run(&["serve", "--init"]);
    assert_eq!(server.1["type"], "ready", "{}", server.1);
    assert_eq!(f.run(&["migrate", "--to-9"]).1["code"], "instance_busy");
    assert!(!f.root.join("ctsk9-backups").exists());
    server.stop();
    let original = schema(&f.root);
    let ledger = f.root.join("project-tasks");
    let binding = fs::read(ledger.join("binding")).unwrap();
    let mut rehearsal = f.run(&["migrate", "--rehearse-9"]);
    assert_eq!(
        rehearsal.1,
        serde_json::json!({"type":"verified","schema":8})
    );
    rehearsal.stop();
    assert_eq!(schema(&f.root), original);
    let mut upgrade = f.run(&["migrate", "--to-9"]);
    assert_eq!(upgrade.1, serde_json::json!({"type":"verified","schema":9}));
    upgrade.stop();
    assert_eq!(fs::read(ledger.join("binding")).unwrap(), binding);
    assert!(!f.root.join("ctsk9.pending").exists());
    assert_eq!(f.marker(), 1);
    assert_eq!(
        f.run(&["migrate", "--to-9"]).1["code"],
        "schema_incompatible"
    );
    assert_eq!(
        f.run(&["migrate", "--verify"]).1["code"],
        "recovery_required"
    );
    let backups = fs::read_dir(f.root.join("ctsk9-backups"))
        .unwrap()
        .collect::<std::io::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(backups.len(), 2);
    for dir in backups {
        let copy = dir.path().join("verified-v8.sqlite3");
        let db = Connection::open_with_flags(
            copy,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .unwrap();
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            8
        );
        assert!(dir.path().join("verified").is_file());
        assert_eq!(
            fs::read(dir.path().join("original-scopes.sha256"))
                .unwrap()
                .len(),
            64
        );
    }
    let mut resumed = f.run(&["serve", "--open"]);
    assert_eq!(resumed.1["type"], "ready", "{}", resumed.1);
    resumed.stop();
    assert_eq!(f.marker(), 1);
}

#[test]
fn physical_aliases_share_one_epoch_and_p21_schema() {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
    let f = Fixture::new();
    let mut server = f.run(&["serve", "--init"]);
    assert_eq!(server.1["type"], "ready");
    let reference = "46cac02b0c71d22bc9718ba4121cb64ecb6ee01d96ac3ec473234fd4b7b1ed19";
    assert_eq!(schema(&f.root), reference);
    let entry: Vec<u16> = f.root.as_os_str().encode_wide().chain([0]).collect();
    let mut short = vec![0u16; 32768];
    // SAFETY: entry is NUL-terminated and the supplied size matches the output buffer.
    let n = unsafe { GetShortPathNameW(entry.as_ptr(), short.as_mut_ptr(), short.len() as u32) }
        as usize;
    assert!(n > 0 && n < short.len());
    let alias = PathBuf::from(std::ffi::OsString::from_wide(&short[..n]));
    assert_ne!(
        alias.file_name(),
        f.root.file_name(),
        "use an NTFS test volume with short names enabled"
    );
    let exe = Path::new(env!("CARGO_BIN_EXE_agent-daemon"));
    for entry in [
        alias,
        PathBuf::from(f.root.to_string_lossy().to_uppercase()),
    ] {
        let seen = f.launch_at(exe, &["serve", "--open"], &entry);
        assert_eq!(
            seen.1,
            serde_json::json!({"type":"already_running","instance_epoch":server.1["instance_epoch"]})
        );
    }
    let other = Fixture::new();
    let mut independent = other.run(&["serve", "--init"]);
    assert_eq!(independent.1["type"], "ready");
    assert_ne!(independent.1["instance_epoch"], server.1["instance_epoch"]);
    independent.stop();
    server.stop();
    assert_eq!(schema(&f.root), reference);
}

#[test]
fn altered_schema_and_incomplete_publish_do_not_self_heal() {
    let f = Fixture::new();
    let stage = f.root.join(".init-staging");
    fs::create_dir(&stage).unwrap();
    for command in ["--init", "--open"] {
        assert_eq!(f.run(&["serve", command]).1["code"], "recovery_required");
        assert!(stage.is_dir());
        assert!(!f.root.join("project-tasks").exists());
    }
    fs::remove_dir(stage).unwrap();
    f.run(&["serve", "--init"]).stop();
    let file = f.root.join("project-tasks/tasks.sqlite3");
    // Fault injection on the isolated fixture. Never touch an installed database.
    let db = Connection::open_with_flags(&file, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    db.execute_batch("CREATE TABLE unexpected_fixture(x)")
        .unwrap();
    drop(db);
    let original = fs::read(&file).unwrap();
    let refused = f.run(&["serve", "--open"]);
    assert_eq!(refused.1["type"], "error");
    assert_eq!(fs::read(&file).unwrap(), original);
}

#[test]
#[ignore = "requires manual ClientPairing through the Windows input desktop"]
fn native_pairing_and_status_on_the_original_registration() {
    let f = Fixture::new();
    let mut first = f.run(&["serve", "--init"]);
    assert_eq!(first.1["type"], "ready");
    let grant = f.run(&["client", "pair"]).1.clone();
    assert_eq!(grant["type"], "paired", "{}", grant["code"]);
    first.stop();
    let mut second = f.run(&["serve", "--open"]);
    assert_eq!(second.1["type"], "ready");
    let status = f.run(&["client", "status"]).1.clone();
    assert_eq!(status["type"], "session.describe");
    assert_eq!(status["registration_id"], grant["registration_id"]);
    assert_eq!(status["auth_epoch"], grant["auth_epoch"]);
    assert_eq!(
        status["capabilities"],
        serde_json::json!([
            "session.describe",
            "client.revoke",
            "checklist.local.v1",
            "agent_dispatch_gate_v1",
            "conversation.find"
        ])
    );
    assert_eq!(f.run(&["client", "revoke"]).1["type"], "revoked");
    assert_eq!(f.run(&["client", "status"]).1["code"], "pairing_required");
    second.stop();
}
