//! End-to-end test through the native, paired pipe caller. The only UI driver
//! runs on the test host's isolated Win32 desktop, never in the caller.
use super::*;
#[path = "ctsk9_tests.rs"]
mod ctsk9_tests;
#[path = "multiple.rs"]
mod multiple;
#[path = "p21_tests.rs"]
mod p21_tests;
use crate::runtime::tests::Temp;
use std::process::{Command, Stdio};

const TEST: &str = "runtime::protocol::flow_tests::native_checklist";
const CHILD: &str = "checklist-only-fixture";
const GOAL: &str = "检查安装包\n核对版本\n检查安装包\n准备发布清单";
const EXPECTED: &str = "# 待办清单\n\n- [ ] 检查安装包\n- [ ] 核对版本\n- [ ] 准备发布清单\n";

fn isolated(test: &str, marker: &str) -> std::process::Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, marker, "--nocapture", "--test-threads=1"])
        .env_remove("PATH")
        .env_remove("NODE_OPTIONS")
        .env_remove("ELECTRON_RUN_AS_NODE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap()
}
fn test_roots() -> (PathBuf, PathBuf) {
    assert!(std::env::var_os("PATH").is_none());
    let mut stdin = io::stdin().lock();
    let profile = PathBuf::from(line(&mut stdin, 32768).unwrap());
    let app = PathBuf::from(line(&mut stdin, 32768).unwrap());
    assert_eq!(profile.parent(), Some(std::env::temp_dir().as_path()));
    assert_eq!(app.parent(), profile.parent());
    assert_ne!(app, profile);
    (profile, app)
}

fn child() {
    let (profile, app) = test_roots();
    let action = line(&mut io::stdin().lock(), 32).unwrap();
    let root = Root::resolve(&profile).unwrap();
    let result = client(&root, Some(&app), &action)
        .unwrap_or_else(|code| json!({"type":"error","code":code}));
    println!("NATIVE_CHECKLIST={result}");
}
struct Caller<'a> {
    profile: &'a Path,
    app: &'a Path,
}
impl Caller<'_> {
    fn call(&self, action: &str, input: Value) -> Value {
        let mut proc = isolated(TEST, CHILD);
        writeln!(
            proc.stdin.take().unwrap(),
            "{}\n{}\n{action}\n{input}",
            self.profile.display(),
            self.app.display()
        )
        .unwrap();
        let out = proc.wait_with_output().unwrap();
        let body = String::from_utf8(out.stdout).unwrap();
        assert!(out.status.success(), "{body}");
        let result = body
            .split_once("NATIVE_CHECKLIST=")
            .unwrap()
            .1
            .lines()
            .next()
            .unwrap();
        serde_json::from_str(result).unwrap()
    }
    fn check(&self, cmd: Value) -> Value {
        self.call("checklist", cmd)
    }
    fn host<T>(&self, run: impl FnOnce(&Host) -> T) -> T {
        self.with_ui(lite::Lite::automated().unwrap(), run)
    }
    fn with_ui<T>(&self, ui: lite::Lite, run: impl FnOnce(&Host) -> T) -> T {
        let root = Root::resolve(self.profile).unwrap();
        let _guard = root.lock().unwrap();
        let ledger = if root.path.join("project-tasks").exists() {
            Ledger::open(&root)
        } else {
            root::init(&root, None)
        }
        .unwrap();
        let service = Arc::new(Mutex::new(crate::local_tasks::Service::new(
            root.path.join("project-tasks/tasks.sqlite3"),
        )));
        let mut host = Host::with_ui(
            &root,
            &ledger,
            Config::open(Some(self.app)).unwrap(),
            "standalone",
            Default::default(),
            ui,
            service.clone(),
        )
        .unwrap();
        service.lock().unwrap().attach(ledger);
        // Ensure admission, readers, the Win32 thread and SQLite all drain
        // before any failed assertion can unwind through the Temp fixtures.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&host)));
        let stop = host.stop();
        drop(host);
        drop(service);
        stop.unwrap();
        result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    }
}

#[test]
fn native_checklist() {
    if std::env::args().any(|s| s == CHILD) {
        return child();
    }
    let profile = Temp::new();
    let app = Temp::new();
    let cli = Caller {
        profile: &profile.0,
        app: &app.0,
    };
    let submit = || cli.check(json!({"action":"submit","text":GOAL}));
    let detail = |id: &Value| cli.check(json!({"action":"get","task_id":id}));
    let artifact = |row: &Value| {
        cli.check(json!({"action":"artifact","task_id":row["task_id"],
        "version":row["version"],"hash":row["hash"]}))
    };
    let open = || cli.check(json!({"action":"open"}));
    let recover = || cli.check(json!({"action":"recover"}));

    let grant = cli.host(|_| cli.call("pair", Value::Null));
    assert_eq!(grant["type"], "paired", "{grant}");
    let (cancelled, empty, pending) = cli.with_ui(lite::Lite::automated_cancel().unwrap(), |_| {
        (submit(), open(), recover())
    });
    assert_eq!(cancelled["status"], "rejected", "{cancelled}");
    assert_eq!(cancelled["code"], "cancelled");
    assert_eq!(empty["tasks"], json!([]));
    assert_eq!(pending["receipts"], json!([]));
    let (a, b, entries) = cli.host(|_| {
        let a = submit();
        let b = submit();
        (a, b, open())
    });
    for reply in [&a, &b] {
        assert_eq!(reply["status"], "accepted", "{reply}");
        assert_eq!(reply["task"]["state"], "completed", "{reply}");
        assert_eq!(reply["task"]["outcome"], "pending");
        assert_eq!(reply["task"]["goal"], GOAL);
        assert_eq!(reply["task_id"], reply["task"]["task_id"]);
        assert_eq!(reply["session_id"], reply["task"]["session_id"]);
        assert!(entries["sessions"]
            .as_array()
            .unwrap()
            .contains(&reply["session_id"]));
        assert!(entries["tasks"]
            .as_array()
            .unwrap()
            .contains(&reply["task_id"]));
        for field in [
            "intent_ref",
            "op_key",
            "task_ref",
            "renewal_proof",
            "run_ref",
        ] {
            assert!(!reply.to_string().contains(field))
        }
    }
    assert_ne!(a["session_id"], b["session_id"]);
    assert_ne!(a["task_id"], b["task_id"]);

    cli.host(|_| {
        let result = cli.check(json!({"action":"find","text":GOAL.lines().next().unwrap()}));
        assert_eq!(
            result["items"].as_array().map(Vec::len),
            Some(2),
            "{result}"
        );
        for item in result["items"].as_array().unwrap() {
            assert_eq!(item["text"], GOAL);
            assert_eq!(item["provenance"], "verified");
            assert_eq!(item["local_only"], true);
            for key in ["ticket", "source_ref", "session_id", "task_id"] {
                assert!(item.get(key).is_none())
            }
        }
        let previous = cli.check(json!({"action":"previous","session_id":a["session_id"]}));
        assert_eq!(previous["reason_code"], "previous_missing");
        let cleared = cli.check(json!({"action":"only_this"}));
        assert_eq!(cleared["items"], json!([]));
        assert_eq!(open(), entries);
        assert_eq!(recover()["receipts"], json!([]));
    });

    let (current, c, old, file, wrong, refused, pending) = cli.host(|_| {
        let current = cli.call("status", Value::Null);
        let c = cli.check(json!({"action":"submit","text":"核对版本；整理清单",
            "space":entries["space"],"session_id":a["session_id"]}));
        let old = detail(&a["task_id"]);
        let file = artifact(&old);
        let wrong = artifact(&json!({"task_id":old["task_id"],"hash":"0".repeat(64),"version":1}));
        // A completed candidate cannot use the narrow held-dispatch exception.
        let refused =
            cli.check(json!({"action":"release","space":entries["space"],"task_id":a["task_id"]}));
        (current, c, old, file, wrong, refused, recover())
    });
    assert_eq!(current["registration_id"], grant["registration_id"]);
    assert_eq!(c["status"], "accepted", "{c}");
    assert_eq!(c["session_id"], a["session_id"]);
    assert_ne!(c["task_id"], a["task_id"]);
    assert_ne!(c["task_id"], b["task_id"]);
    assert_eq!(old["recovery_state"], "candidate", "{old}");
    assert_eq!(old["outcome"], "pending");
    assert_eq!(old["version"], 1);
    assert_eq!(file["hash"], old["hash"], "{file}");
    assert_eq!(file["outcome"], "pending");
    assert_eq!(file["output"], EXPECTED);
    assert_eq!(wrong["type"], "error");
    assert!(current["capabilities"]
        .as_array()
        .unwrap()
        .contains(&json!("agent_dispatch_gate_v1")));
    assert_eq!(refused["type"], "error", "{refused}");
    assert_ne!(refused["code"], "capability_unavailable");
    assert_eq!(pending["receipts"], json!([]));

    let missed = cli.host(|host| {
        host.shared.work.lose_reply.store(true, Ordering::Release);
        submit()
    });
    assert_eq!(missed["type"], "error", "{missed}");
    let (lookup, after) = cli.host(|_| (recover(), recover()));
    assert_eq!(lookup["receipts"][0]["status"], "accepted", "{lookup}");
    assert_eq!(lookup["receipts"][0]["action"], "task.submit");
    let id = &lookup["receipts"][0]["task_id"];
    assert_eq!(after["receipts"], json!([]));
    let (queued, resumed, list, original, revocation, denied) = cli.host(|_| {
        let queued = detail(id);
        let resumed = cli.check(json!({"action":"takeover","task_id":id}));
        let list = open();
        let original = artifact(&old);
        let revoke = cli.call("revoke", Value::Null);
        (queued, resumed, list, original, revoke, detail(id))
    });
    assert_eq!(queued["state"], "queued", "{queued}");
    assert_eq!(queued["recovery_state"], "awaiting_takeover", "{queued}");
    assert_eq!(resumed["task_id"], *id, "{resumed}");
    assert_eq!(resumed["task"]["state"], "completed", "{resumed}");
    assert_eq!(resumed["task"]["outcome"], "pending");
    assert_eq!(list["tasks"].as_array().unwrap().len(), 4);
    assert_eq!(original, file);
    assert_eq!(revocation["type"], "revoked");
    assert_eq!(denied["code"], "pairing_required");
    let still_denied = cli.host(|_| recover());
    assert_eq!(still_denied["code"], "pairing_required");
}

#[test]
fn writer_crash() {
    const WRITER: &str = "runtime::protocol::flow_tests::writer_crash";
    const MARKER: &str = "checklist-writer-fixture";
    if std::env::args().any(|s| s == MARKER) {
        let (profile, app) = test_roots();
        let cli = Caller {
            profile: &profile,
            app: &app,
        };
        // Keep the ledger, registration DB and pipe handles open. This exits
        // without running Host::stop or any clean-shutdown destructor.
        cli.host(|host| {
            host.shared.work.lose_reply.store(true, Ordering::Release);
            let reply = cli.check(json!({"action":"submit","text":GOAL}));
            assert_eq!(reply["type"], "error");
            std::process::exit(24)
        });
        return;
    }
    let profile = Temp::new();
    let app = Temp::new();
    let cli = Caller {
        profile: &profile.0,
        app: &app.0,
    };
    let grant = cli.host(|_| cli.call("pair", Value::Null));
    assert_eq!(grant["type"], "paired");
    let mut writer = isolated(WRITER, MARKER);
    writeln!(
        writer.stdin.take().unwrap(),
        "{}\n{}",
        profile.0.display(),
        app.0.display()
    )
    .unwrap();
    let result = writer.wait_with_output().unwrap();
    assert_eq!(
        result.status.code(),
        Some(24),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    let recover = || cli.check(json!({"action":"recover"}));
    let (frozen, blocked, restored, looked_up, list) = cli.host(|_| {
        let frozen = cli.call("status", Value::Null);
        let blocked = recover();
        let restored = cli.call("restore", Value::Null);
        (
            frozen,
            blocked,
            restored,
            recover(),
            cli.check(json!({"action":"open"})),
        )
    });
    assert_eq!(frozen["code"], "pairing_required");
    assert_eq!(blocked["code"], "pairing_required");
    assert_eq!(restored["registration_id"], grant["registration_id"]);
    assert_eq!(restored["auth_epoch"], 3);
    let receipts = looked_up["receipts"].as_array().unwrap();
    assert_eq!(receipts.len(), 1);
    assert_eq!(receipts[0]["action"], "task.submit");
    assert_eq!(receipts[0]["status"], "accepted");
    let id = &receipts[0]["task_id"];
    assert_eq!(list["tasks"], json!([id]));
    let (task, empty) = cli.host(|_| (cli.check(json!({"action":"get","task_id":id})), recover()));
    assert_eq!(task["task_id"], *id);
    assert_eq!(task["state"], "queued");
    assert_eq!(task["recovery_state"], "awaiting_takeover");
    assert_eq!(
        task["steps"],
        json!([{"ordinal":1,"unit":"checklist","state":"queued"}])
    );
    // context::freeze preallocates the unit at submit. Neither recovery nor a
    // read-only connection may claim it before a new explicit takeover.
    use rusqlite::{Connection, OpenFlags};
    let db = Connection::open_with_flags(
        profile.0.join("project-tasks/tasks.sqlite3"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .unwrap();
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")
        .unwrap();
    let untouched: (i64, i64, i64, i64) = db
        .query_row(
            "SELECT count(*),sum(u.used),sum(u.state!='queued'),
                count(u.input_hash)+count(u.output_hash)+count(u.evidence)
         FROM task_runs r JOIN task_units u USING(execution_id)
         WHERE r.task_id=? AND r.attempt=1",
            [id.as_str().unwrap()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(untouched, (1, 0, 0, 0));
    assert_eq!(empty["receipts"], json!([]));
}
