//! Independent Python interoperability drill. The Rust fixture owns all roots,
//! the lock and the original file.
use super::*;
use rusqlite::Connection;

#[test]
#[ignore = "offline CTSK 10 candidate; private synthetic roots and Python only"]
fn rehearsal() {
    let profile = Temp::new();
    let app = Temp::new();
    let model = Temp::new();
    let scratch = Temp::new();
    let cli = Caller {
        profile: &profile.0,
        app: &app.0,
    };
    let root = profile.root();
    let queued = samples(&cli, &root);
    let path = profile.0.join("project-tasks/tasks.sqlite3");
    {
        let _lock = root.lock().unwrap();
        let owner = Ledger::open_v8(&root).unwrap().owner;
        crate::personal::seed_ctsk9(&model.0, &path, &owner);
    }
    assert_eq!(root::migrate_9_for(&root, Some(&app.0), false), Ok(9));
    // 8→9 preserves the original recovery route. Do not start 9→10 until
    // the known lost reply is reconciled under its original registration.
    assert_eq!(
        root::migrate_10_for(&root, Some(&app.0), false),
        Err(RECOVER)
    );
    assert!(!profile.0.join("ctsk10-backups").exists());
    cli.host(|_| {
        let lookup = cli.check(json!({"action":"recover"}));
        assert_eq!(lookup["receipts"][0]["task_id"], queued);
        assert_eq!(
            cli.check(json!({"action":"recover"}))["receipts"],
            json!([])
        );
    });
    let _lock = root.lock().unwrap();
    assert!(root.lock().is_err());
    let mut ledger = Ledger::open(&root).unwrap();
    let pins = ledger.pins.clone();
    let owner = ledger.owner.clone();
    assert_eq!(ledger.store.as_ref().unwrap().schema_version(), Ok(9));
    drop(ledger.store.take());
    crate::personal::exercise_history(&model.0, &path, &owner);
    let client = ledger.authority.client_id();
    let audit = root::audit_fixture(&ledger, &app.0).unwrap();
    // The same check must work before a registry has ever been created.
    for invalid in [false, true] {
        let tmp = Temp::new();
        let mut dir = tmp.0.clone();
        for name in ["pending-bot-v1", &client, &"1".repeat(64)] {
            dir.push(name);
            root::private(&dir).unwrap();
        }
        let name = if invalid {
            "bad".into()
        } else {
            "2".repeat(64)
        };
        root::fresh(&dir.join(name), b"unresolved").unwrap();
        assert!(root::audit_fixture(&ledger, &tmp.0).is_err());
    }
    let saved = scratch.0.join("verified-v9.sqlite3");
    root::fresh(&saved, &[]).unwrap();
    let copy = root::checked(&saved).unwrap();
    let dir = root::directory(&scratch.0).unwrap();
    let marker = profile.0.join("ctsk10.pending");
    let mut seal = None;
    let driver = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/v0.2.2/ctsk10/drill.py");
    let mut proc = Command::new("python")
        .args(["-B", "-X", "utf8"])
        .arg(driver)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = proc.stdin.take().unwrap();
    writeln!(input, "{}", json!([profile.0, app.0, scratch.0, client])).unwrap();
    let mut old: Option<Connection> = None;
    let mut verified = Vec::new();
    const PROBE: &str = "DELETE FROM task_operations WHERE 0";
    for line in BufReader::new(proc.stdout.take().unwrap()).lines() {
        let line = line.unwrap();
        pins.verify().unwrap();
        assert_eq!(root::audit_fixture(&ledger, &app.0).unwrap(), audit);
        assert_eq!(root::key(&copy), root::key(&root::checked(&saved).unwrap()));
        assert_eq!(
            root::key(&dir),
            root::key(&root::directory(&scratch.0).unwrap())
        );
        root::check_db(&scratch.0, "verified-v9.sqlite3").unwrap();
        if let Some(ref expected) = seal {
            assert_eq!(&root::read(&marker, 64).unwrap(), expected);
            assert_eq!(Ledger::open(&root).err(), Some(RECOVER));
        }
        match line.as_str() {
            "fence" => {
                let digest = agent_proto::digest(&(
                    "ctsk10-offline-v1",
                    &ledger.workspace,
                    &audit,
                    agent_proto::sha256(&std::fs::read(&saved).unwrap()),
                ));
                root::fresh(&marker, digest.as_bytes()).unwrap();
                seal = Some(digest.into_bytes());
                assert_eq!(Ledger::open(&root).err(), Some(RECOVER));
                assert_eq!(Ledger::open_v8(&root).err(), Some(RECOVER));
            }
            "restored" => {
                assert_eq!(root::probe_fixture(&root), Ok(9));
                assert_eq!(root::read(&marker, 64).unwrap(), seal.take().unwrap());
                std::fs::rename(&marker, scratch.0.join("verified")).unwrap();
            }
            "v9" => {
                let ledger = Ledger::open(&root).unwrap();
                assert_eq!(ledger.owner, owner);
                assert_eq!(ledger.store.as_ref().unwrap().schema_version(), Ok(9));
                let db = cloud::connection(&path, &owner).unwrap();
                let held: i64 = db
                    .query_row(
                        "SELECT held FROM dispatch_gates WHERE task_id=?",
                        [queued.as_str().unwrap()],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(held, 1);
            }
            "prepare" => {
                let db = cloud::connection_pre_bots(&path, &owner).unwrap();
                assert_eq!(db.prepare_cached(PROBE).unwrap().execute([]).unwrap(), 0);
                old = Some(db);
            }
            "v10" => {
                assert_eq!(root::probe_fixture(&root), Err("schema_incompatible"));
                assert!(cloud::connection_pre_bots(&path, &owner).is_err());
                drop(cloud::connection(&path, &owner).unwrap());
                let db = old.take().unwrap();
                let err = db
                    .prepare_cached(PROBE)
                    .unwrap()
                    .execute([])
                    .unwrap_err()
                    .to_string();
                assert!(err.contains("ctsk10_writer"), "{err}");
            }
            _ => panic!("unexpected drill stage"),
        }
        verified.push(line);
        writeln!(input, "ok").unwrap();
    }
    assert!(proc.wait().unwrap().success());
    assert_eq!(
        verified,
        ["v9", "fence", "prepare", "v10", "restored", "v9"]
    );
    pins.verify().unwrap();
    drop((ledger, pins, _lock));

    // Exercise both paths of the actual offline host on the restored fixture.
    // No Python process or synthetic connection participates in cutover.
    for (rehearsal, version) in [(true, 9), (false, 10)] {
        assert_eq!(
            root::migrate_10_for(&root, Some(&app.0), rehearsal),
            Ok(version)
        );
        let _lock = root.lock().unwrap();
        let reopened = Ledger::open(&root).unwrap();
        assert_eq!(reopened.owner, owner);
        assert_eq!(reopened.authority.client_id(), client);
        assert_eq!(
            reopened.store.as_ref().unwrap().schema_version(),
            Ok(version)
        );
        assert_eq!(root::audit_fixture(&reopened, &app.0).unwrap(), audit);
        let db = cloud::connection(&path, &owner).unwrap();
        let held: i64 = db
            .query_row(
                "SELECT held FROM dispatch_gates WHERE task_id=?",
                [queued.as_str().unwrap()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(held, 1);
    }
}
