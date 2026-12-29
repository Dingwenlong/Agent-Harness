//! Cross-language drill followed by the offline host on the restored profile.
use super::*;
use rusqlite::Connection;

#[test]
#[ignore = "offline CTSK 11 + DIR3 rehearsal on private synthetic roots"]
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
    {
        // The missing acknowledgement deliberately survived 8 -> 9.
        let _lock = root.lock().unwrap();
        let pending = Ledger::open(&root).unwrap();
        assert_eq!(root::audit_candidate(&pending, &app.0), Err(RECOVER));
    }
    assert_eq!(
        root::migrate_10_for(&root, Some(&app.0), false),
        Err(RECOVER)
    );
    cli.host(|_| {
        let recovered = cli.check(json!({"action":"recover"}));
        assert_eq!(recovered["receipts"][0]["task_id"], queued);
        assert_eq!(
            cli.check(json!({"action":"recover"}))["receipts"],
            json!([])
        );
    });
    {
        let _lock = root.lock().unwrap();
        let owner = Ledger::open(&root).unwrap().owner;
        crate::personal::exercise_history(&model.0, &path, &owner);
    }
    assert_eq!(root::migrate_10_for(&root, Some(&app.0), false), Ok(10));
    let _lock = root.lock().unwrap();
    assert!(root.lock().is_err());
    let mut ledger = Ledger::open(&root).unwrap();
    assert_eq!(ledger.store.take().unwrap().schema_version(), Ok(10));
    let audit = root::audit_candidate(&ledger, &app.0).unwrap();
    assert_eq!(root::audit_fixture(&ledger, &app.0).unwrap(), audit);
    let orphan = Temp::new();
    let w = agent_proto::digest(&("learning-workspace-v1", &ledger.workspace, &ledger.owner));
    {
        let second = Temp::new();
        let b = second.root();
        let _other = b.lock().unwrap();
        let other = root::init_checked(&b, None, |_| Ok(())).unwrap();
        let foreign =
            agent_proto::digest(&("learning-workspace-v1", &other.workspace, &other.owner));
        assert_ne!(foreign, w);
        let empty = root::audit_candidate(&ledger, &orphan.0).unwrap();
        put_slot(&orphan.0, &foreign, "4");
        assert_eq!(root::audit_candidate(&other, &orphan.0), Err(RECOVER));
        assert_eq!(root::audit_candidate(&ledger, &orphan.0).unwrap(), empty);
        let slot = put_slot(&orphan.0, &w, "5");
        assert_eq!(root::audit_candidate(&ledger, &orphan.0), Err(RECOVER));
        std::fs::rename(&slot, slot.with_file_name("malformed")).unwrap();
        assert_eq!(root::audit_candidate(&ledger, &orphan.0), Err(RECOVER));
        assert!(!orphan.0.join("runtime").exists());
    }
    let files = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/v0.2.2/ctsk11");
    let saved = scratch.0.join("verified-v10.sqlite3");
    root::fresh(&saved, &[]).unwrap();
    let pinned = root::checked(&saved).unwrap();
    let dir = root::directory(&scratch.0).unwrap();
    let marker = profile.0.join("ctsk11.pending");
    let mut seal = None;
    let mut child = Command::new("python")
        .args(["-B", "-X", "utf8"])
        .arg(files.join("rehearse.py"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(
        input,
        "{}",
        json!([profile.0, app.0, scratch.0, ledger.authority.client_id()])
    )
    .unwrap();
    let mut old = None;
    let mut stages = Vec::new();
    const PROBE: &str = "DELETE FROM task_operations WHERE 0";
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let line = line.unwrap();
        ledger.pins.verify().unwrap();
        assert_eq!(root::audit_candidate(&ledger, &app.0).unwrap(), audit);
        assert_eq!(
            root::key(&pinned),
            root::key(&root::checked(&saved).unwrap())
        );
        assert_eq!(
            root::key(&dir),
            root::key(&root::directory(&scratch.0).unwrap())
        );
        root::check_db(&scratch.0, "verified-v10.sqlite3").unwrap();
        if let Some(ref expected) = seal {
            assert_eq!(&root::read(&marker, 64).unwrap(), expected);
        }
        match line.as_str() {
            "v10" => {
                let db = cloud::connection(&path, &ledger.owner).unwrap();
                assert_eq!(
                    db.query_row(
                        "SELECT held FROM dispatch_gates WHERE task_id=?",
                        [queued.as_str().unwrap()],
                        |r| r.get::<_, i64>(0)
                    )
                    .unwrap(),
                    1
                );
                assert_eq!(schema(&db), digest(&files, "../ctsk10/schema.sha256"));
                assert_eq!(
                    Ledger::open(&root).unwrap().store.unwrap().schema_version(),
                    Ok(10)
                );
            }
            "fence" => {
                let value = agent_proto::digest(&(
                    "ctsk11-offline-v1",
                    &ledger.workspace,
                    &audit,
                    agent_proto::sha256(&std::fs::read(&saved).unwrap()),
                ));
                root::fresh(&marker, value.as_bytes()).unwrap();
                seal = Some(value.into_bytes());
                assert_eq!(Ledger::open(&root).err(), Some(RECOVER));
                assert_eq!(root::probe_before_learning(&root), Ok(10));
                // Temporary synthetic application root. A slot appearing after backup must block release.
                let late = put_slot(&app.0, &w, "6");
                assert_eq!(root::audit_candidate(&ledger, &app.0), Err(RECOVER));
                std::fs::remove_file(late).unwrap();
                assert_eq!(root::audit_candidate(&ledger, &app.0).unwrap(), audit);
                check_candidate(&path, &ledger.owner, &files);
            }
            "prepare" => {
                let db = cloud::connection_pre_learning(&path, &ledger.owner).unwrap();
                assert_eq!(db.prepare_cached(PROBE).unwrap().execute([]).unwrap(), 0);
                old = Some(db);
            }
            "v11" => {
                assert_eq!(Ledger::open(&root).err(), Some(RECOVER));
                assert_eq!(
                    root::probe_before_learning(&root),
                    Err("schema_incompatible")
                );
                assert!(cloud::connection_pre_learning(&path, &ledger.owner).is_err());
                let current = cloud::connection(&path, &ledger.owner).unwrap();
                check_writer(&current);
                drop(current);
                let db = old.take().unwrap();
                let e = db
                    .prepare_cached(PROBE)
                    .unwrap()
                    .execute([])
                    .unwrap_err()
                    .to_string();
                assert!(e.contains("ctsk11_writer"), "{e}");
                let read =
                    Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                        .unwrap();
                read.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")
                    .unwrap();
                assert_eq!(schema(&read), digest(&files, "schema.sha256"));
                assert_eq!(
                    read.query_row(
                        "SELECT count(*) FROM pragma_function_list WHERE name GLOB 'ctsk*_writer'",
                        [],
                        |r| r.get::<_, i64>(0)
                    )
                    .unwrap(),
                    0
                );
                eprintln!(
                    "CTSK 11: old openers and cached writer refused; current cloud writer verified"
                );
            }
            "restored" => {
                assert_eq!(root::read(&marker, 64).unwrap(), seal.take().unwrap());
                assert_eq!(root::probe_before_learning(&root), Ok(10));
                assert_eq!(Ledger::open(&root).err(), Some(RECOVER));
                std::fs::rename(&marker, scratch.0.join("verified")).unwrap();
            }
            _ => panic!("unexpected drill stage"),
        }
        stages.push(line);
        writeln!(input, "ok").unwrap();
    }
    assert!(child.wait().unwrap().success());
    assert_eq!(
        stages,
        ["v10", "fence", "prepare", "v11", "restored", "v10"]
    );
    ledger.pins.verify().unwrap();
    let owner = ledger.owner.clone();
    let client = ledger.authority.client_id();
    let binding = ledger.workspace.clone();
    drop((ledger, _lock));
    // Fresh Rust-only cutovers. The restored paused root, workspace and
    // native registration must survive rehearsal and independent reopen.
    for (rehearsal, version) in [(true, 10), (false, 11)] {
        assert_eq!(
            root::migrate_11_for(&root, Some(&app.0), rehearsal),
            Ok(version)
        );
        let _lock = root.lock().unwrap();
        let reopened = Ledger::open(&root).unwrap();
        assert_eq!(reopened.owner, owner);
        assert_eq!(reopened.workspace, binding);
        assert_eq!(reopened.authority.client_id(), client);
        assert_eq!(root::audit_candidate(&reopened, &app.0).unwrap(), audit);
        assert_eq!(reopened.store.unwrap().schema_version(), Ok(version));
        let db = cloud::connection(&path, &owner).unwrap();
        assert_eq!(
            db.query_row(
                "SELECT held FROM dispatch_gates WHERE task_id=?",
                [queued.as_str().unwrap()],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
        if version == 11 {
            check_writer(&db);
            assert_eq!(schema(&db), digest(&files, "schema.sha256"));
            assert_eq!(
                root::probe_before_learning(&root),
                Err("schema_incompatible")
            );
        }
    }
}

fn check_writer(db: &Connection) {
    assert!(db
        .query_row(
            "SELECT ctsk8_writer()=1 AND ctsk9_writer()=1 AND ctsk10_writer()=1
        AND ctsk11_writer()=1 AND (SELECT trusted_schema FROM pragma_trusted_schema)=0",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
    assert_eq!(
        db.execute("DELETE FROM task_operations WHERE 0", [])
            .unwrap(),
        0
    );
}

fn put_slot(app: &Path, w: &str, id: &str) -> std::path::PathBuf {
    // Use a verbatim absolute path for CreateDirectoryW beyond MAX_PATH.
    let mut path = app.canonicalize().unwrap();
    for name in ["pending-learning-v1", w, &id.repeat(64), &"3".repeat(64)] {
        path.push(name);
        root::private(&path).unwrap();
    }
    path.push("a".repeat(64));
    root::fresh(&path, b"opaque").unwrap();
    path
}

fn schema(db: &Connection) -> String {
    let mut stmt = db
        .prepare("SELECT type,name,tbl_name,sql FROM main.sqlite_schema ORDER BY type,name")
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?
                    .map(|s| s.replace("\r\n", "\n")),
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    agent_proto::digest(&rows)
}

fn digest(files: &Path, name: &str) -> String {
    std::fs::read_to_string(files.join(name))
        .unwrap()
        .trim()
        .into()
}

fn check_candidate(path: &Path, owner: &str, files: &Path) {
    use rusqlite::functions::FunctionFlags;
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_INNOCUOUS;
    let db = cloud::connection(path, owner).unwrap();
    db.create_scalar_function("ctsk11_writer", 0, flags, |_| Ok(1i64))
        .unwrap();
    db.execute_batch("PRAGMA trusted_schema=OFF; BEGIN IMMEDIATE;")
        .unwrap();
    for file in [
        "upgrade.sql",
        "directory.sql",
        "assignment.sql",
        "history.sql",
        "learning.sql",
    ] {
        db.execute_batch(&digest(files, file)).unwrap();
    }
    let tables = db
        .prepare(
            "SELECT name FROM pragma_table_list WHERE schema='main' AND type='table'
                           AND name NOT GLOB 'sqlite_*' ORDER BY name",
        )
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    for t in tables {
        assert!(t.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'));
        for op in ["INSERT", "UPDATE", "DELETE"] {
            db.execute_batch(&format!("CREATE TRIGGER writer11_{t}_{op} BEFORE {op} ON {t} WHEN ctsk11_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;")).unwrap();
        }
    }
    let task = schema(&db);
    assert_eq!(task, digest(files, "schema.sha256"));
    db.execute_batch("DELETE FROM task_operations WHERE 0; ROLLBACK;")
        .unwrap();
    assert_eq!(schema(&db), digest(files, "../ctsk10/schema.sha256"));

    let dir = Connection::open_in_memory().unwrap();
    let source = digest(
        files,
        "../../../apps/desktop/electron/extensions/directoryStore.ts",
    );
    let original = source
        .split_once("const schema=`")
        .unwrap()
        .1
        .split_once('`')
        .unwrap()
        .0;
    dir.execute_batch(original).unwrap();
    dir.create_scalar_function("dir3_writer", 0, flags, |_| Ok(1i64))
        .unwrap();
    dir.execute_batch(&digest(files, "dir3.sql")).unwrap();
    dir.execute_batch("INSERT INTO directory VALUES('scope',1)")
        .unwrap();
    let d = schema(&dir);
    assert_eq!(d, digest(files, "dir3.sha256"));
    eprintln!(
        "Rust SQLite {}, CTSK 11 {task}, DIR3 {d}",
        rusqlite::version()
    );
}
