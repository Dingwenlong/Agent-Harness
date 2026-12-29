//! Offline review only. No production command or user-supplied profile.
use super::*;
use agent_storage::local_tasks::store::cloud;
use std::io::{BufRead, BufReader};

#[cfg(all(debug_assertions, feature = "runtime-isolation"))]
#[path = "ctsk9_native.rs"]
mod native;

#[cfg(all(debug_assertions, feature = "runtime-isolation"))]
#[path = "ctsk10_tests.rs"]
mod ctsk10;

#[cfg(all(debug_assertions, feature = "runtime-isolation"))]
#[path = "ctsk11_tests.rs"]
mod ctsk11;

fn samples(cli: &Caller, root: &Root) -> Value {
    let (first, second, space, queued) = cli.host(|host| {
        assert_eq!(cli.call("pair", Value::Null)["type"], "paired");
        let first = cli.check(json!({"action":"submit","text":GOAL}));
        let second = cli.check(json!({"action":"submit","text":GOAL}));
        let space = cli.check(json!({"action":"open"}))["space"].clone();
        for r in [&first, &second] {
            assert_eq!(r["status"], "accepted", "{r}");
        }
        // Deliver the operation but lose its acknowledgement. Keep the real
        // DPAPI journal to query on the same registration after rollback.
        host.shared.work.lose_reply.store(true, Ordering::Release);
        let missed = cli.check(json!({"action":"submit","text":"检查归档顺序"}));
        assert_eq!(missed["type"], "error");
        let mut other = cli.check(json!({"action":"open"}))["tasks"]
            .as_array()
            .unwrap()
            .clone();
        other.retain(|id| id != &first["task_id"] && id != &second["task_id"]);
        assert_eq!(other.len(), 1);
        (first, second, space, other.pop().unwrap())
    });
    let _lock = root.lock().unwrap();
    let mut ledger = Ledger::open(root).unwrap();
    let db = ledger.store.as_mut().unwrap();
    let space = space.as_str().unwrap();
    for (entry, accept) in [(&first, true), (&second, false)] {
        let id = entry["task_id"].as_str().unwrap();
        let row = db.detail(space, id).unwrap();
        db.review(
            space,
            id,
            row["revision"].as_i64().unwrap(),
            row["hash"].as_str().unwrap(),
            accept,
        )
        .unwrap();
    }
    let old = cloud::connection(
        &root.path.join("project-tasks/tasks.sqlite3"),
        &ledger.owner,
    )
    .unwrap();
    let sid = second["session_id"].as_str().unwrap();
    let generation = old
        .query_row(
            "SELECT generation FROM session_heads WHERE owner_id=? AND space_id=? AND session_id=?",
            [&ledger.owner, space, sid],
            |r| r.get(0),
        )
        .unwrap();
    db.archive(space, sid, generation, true).unwrap();
    let id = queued.as_str().unwrap();
    let mut c = db.dispatch_inspect(space, id).unwrap()["dispatch"].clone();
    assert_eq!(c["action"], "hold", "{c}");
    c.as_object_mut().unwrap().remove("action");
    c["space_id"] = json!(space);
    c["task_id"] = json!(id);
    c["operation_id"] = json!("32".repeat(16));
    let a = &ledger.authority;
    let offer = db
        .prepare_dispatch(
            a.workspace(),
            a.registration(),
            true,
            serde_json::from_value(c).unwrap(),
        )
        .unwrap();
    db.commit_dispatch(offer).unwrap();
    queued
}

#[test]
#[ignore = "offline CTSK 9 candidate review, requires Python and an isolated desktop"]
fn rehearsal() {
    let profile = Temp::new();
    let app = Temp::new();
    let scratch = Temp::new();
    let cli = Caller {
        profile: &profile.0,
        app: &app.0,
    };
    let root = profile.root();
    let queued = samples(&cli, &root);
    {
        let _lock = root.lock().unwrap();
        assert!(root.lock().is_err());
        let path = profile.0.join("project-tasks/tasks.sqlite3");
        let ledger = Ledger::open(&root).unwrap();
        let pins = ledger.pins.clone();
        let owner = ledger.owner.clone();
        drop(ledger);
        crate::personal::seed_ctsk9(&scratch.0, &path, &owner);
        pins.verify().unwrap();
        drop(Ledger::open(&root).unwrap());
        let driver = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/v0.2.1/ctsk9/drill.py");
        let mut proc = Command::new("python")
            .args(["-B", "-X", "utf8"])
            .arg(driver)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = proc.stdin.take().unwrap();
        writeln!(input, "{}", json!([profile.0, app.0, scratch.0])).unwrap();
        let mut old = None;
        const PROBE: &str = "DELETE FROM task_operations WHERE 0";
        let mut verified = Vec::new();
        for line in BufReader::new(proc.stdout.take().unwrap()).lines() {
            let line = line.unwrap();
            pins.verify().unwrap();
            match line.as_str() {
                "v8" => {
                    let db = Ledger::open(&root).unwrap();
                    assert_eq!(db.owner, owner);
                    let conn = cloud::connection(&path, &owner).unwrap();
                    let held: i64 = conn
                        .query_row(
                            "SELECT held FROM dispatch_gates WHERE task_id=?",
                            [queued.as_str().unwrap()],
                            |r| r.get(0),
                        )
                        .unwrap();
                    assert_eq!(held, 1);
                    let count: i64 = conn
                        .query_row(
                            "SELECT count(*) FROM task_operations WHERE task_id=?",
                            [queued.as_str().unwrap()],
                            |r| r.get(0),
                        )
                        .unwrap();
                    assert!(count > 0);
                }
                "prepare" => {
                    let db = cloud::connection(&path, &owner).unwrap();
                    assert_eq!(db.prepare_cached(PROBE).unwrap().execute([]).unwrap(), 0);
                    old = Some(db);
                }
                "v9" => {
                    #[cfg(all(debug_assertions, feature = "runtime-isolation"))]
                    native::pinned(&path, &scratch.0, &pins, &owner, |fixture| {
                        fixture.verify_cutover().unwrap();
                    });
                    assert_eq!(Ledger::open_v8(&root).err(), Some("schema_incompatible"));
                    assert!(cloud::connection_v8(&path, &owner).is_err());
                    let conn = old.take().unwrap();
                    let mut stmt = conn.prepare_cached(PROBE).unwrap();
                    let err = stmt.execute([]).unwrap_err().to_string();
                    assert!(err.contains("ctsk9_writer"), "{err}");
                }
                _ => panic!("unexpected rehearsal stage"),
            }
            verified.push(line);
            writeln!(input, "ok").unwrap();
        }
        assert!(proc.wait().unwrap().success());
        assert_eq!(verified, ["v8", "prepare", "v9", "v8"]);
        #[cfg(all(debug_assertions, feature = "runtime-isolation"))]
        native::settled_receipts(&scratch.0);
        pins.verify().unwrap();
        crate::personal::verify_ctsk9(&scratch.0, &path, &owner);
        pins.verify().unwrap();
    }
    cli.host(|_| {
        let lookup = cli.check(json!({"action":"recover"}));
        assert_eq!(lookup["receipts"][0]["status"], "accepted", "{lookup}");
        assert_eq!(lookup["receipts"][0]["task_id"], queued);
        assert_eq!(
            cli.check(json!({"action":"recover"}))["receipts"],
            json!([])
        );
    });
}
