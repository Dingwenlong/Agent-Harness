//! Only in the isolated test binary. Never publish the ledger or start a host
//! between acquiring the offline lock and restoring a verified backup.
use super::*;
use crate::personal::vault::secure;
use agent_storage::local_tasks::store::ctsk9::Offline as Fixture;
use rusqlite::Connection;

const COPY: &str = "verified-v8.sqlite3";

pub(super) fn pinned<T>(
    path: &Path,
    scratch: &Path,
    pins: &root::Pins,
    owner: &str,
    test: impl FnOnce(Fixture<'_>) -> T,
) -> T {
    let saved = scratch.join(COPY);
    let dir = root::directory(scratch).unwrap();
    let copy = root::checked(&saved).unwrap();
    let (ledger, file_id) = secure::project_file(path).unwrap();
    assert_ne!(root::key(&ledger).unwrap(), root::key(&copy).unwrap());
    let verify = || {
        pins.verify()?;
        root::check_db(scratch, COPY)?;
        if root::key(&copy)? != root::key(&root::checked(&saved)?)?
            || root::key(&dir)? != root::key(&root::directory(scratch)?)?
        {
            return Err("binding_mismatch");
        }
        Ok(())
    };
    test(Fixture {
        ledger: path,
        backup: &saved,
        owner,
        file_id: &file_id,
        verify_pins: &verify,
    })
}

fn offline<T>(root: &Root, scratch: &Path, test: impl FnOnce(Fixture<'_>) -> T) -> T {
    let _lock = root.lock().unwrap();
    assert!(root.lock().is_err());
    let ledger = Ledger::open(root).unwrap();
    let pins = ledger.pins.clone();
    let owner = ledger.owner.clone();
    drop(ledger);
    let _dir = root::directory(scratch).unwrap();
    root::fresh(&scratch.join(COPY), b"").unwrap();
    pinned(
        &root.path.join("project-tasks/tasks.sqlite3"),
        scratch,
        &pins,
        &owner,
        test,
    )
}

#[test]
fn legacy_and_upgrade() {
    let profile = Temp::new();
    let app = Temp::new();
    let scratch = Temp::new();
    let cli = Caller {
        profile: &profile.0,
        app: &app.0,
    };
    let root = profile.root();
    let queued = samples(&cli, &root);
    let model = Temp::new();
    offline(&root, &scratch.0, |fixture| {
        let path = fixture.ledger;
        let owner = fixture.owner;
        crate::personal::seed_ctsk9(&model.0, path, owner);
        let prepared = fixture.prepare(|_| Ok(())).unwrap();
        drop(Ledger::open(&root).unwrap());
        let old = cloud::connection(path, owner).unwrap();
        const PROBE: &str = "DELETE FROM task_operations WHERE 0";
        assert_eq!(old.prepare_cached(PROBE).unwrap().execute([]).unwrap(), 0);
        let installed = prepared
            .inject(|phase| {
                if phase == "after_version" {
                    let other = Connection::open(scratch.0.join(COPY)).unwrap();
                    other.busy_timeout(std::time::Duration::ZERO).unwrap();
                    assert_eq!(
                        other
                            .execute_batch("BEGIN IMMEDIATE")
                            .unwrap_err()
                            .sqlite_error_code(),
                        Some(rusqlite::ErrorCode::DatabaseBusy)
                    );
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(Ledger::open_v8(&root).err(), Some("schema_incompatible"));
        assert!(cloud::connection_v8(path, owner).is_err());
        let err = old
            .prepare_cached(PROBE)
            .unwrap()
            .execute([])
            .unwrap_err()
            .to_string();
        assert!(err.contains("ctsk9_writer"), "{err}");
        drop(old);
        installed.rollback().unwrap();
        crate::personal::verify_ctsk9(&model.0, path, owner);
        drop(Ledger::open(&root).unwrap());
    });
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

#[test]
fn maintenance_keeps_scoped_registration_and_unknown_slot_queryable() {
    let profile = Temp::new();
    let app = Temp::new();
    let cli = Caller {
        profile: &profile.0,
        app: &app.0,
    };
    let root = profile.root();
    let queued = samples(&cli, &root);
    assert_eq!(root::migrate_9_for(&root, Some(&app.0), false), Ok(9));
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

fn initialized(profile: &Temp) -> Root {
    let root = profile.root();
    let _lock = root.lock().unwrap();
    drop(root::init(&root, None).unwrap());
    root
}

#[test]
fn drift_blocks_both_directions() {
    let profile = Temp::new();
    let root = initialized(&profile);
    offline(&root, &Temp::new().0, |fixture| {
        let backup = fixture.backup;
        let prepared = fixture.prepare(|_| Ok(())).unwrap();
        Connection::open(backup)
            .unwrap()
            .execute_batch("CREATE TABLE drift (x)")
            .unwrap();
        assert!(prepared.inject(|_| panic!("changed backup")).is_err());
    });
    offline(&root, &Temp::new().0, |fixture| {
        let path = fixture.ledger;
        let installed = fixture
            .prepare(|_| Ok(()))
            .unwrap()
            .inject(|_| Ok(()))
            .unwrap();
        let reader = Connection::open(path).unwrap();
        reader
            .execute_batch("BEGIN; SELECT count(*) FROM tasks;")
            .unwrap();
        assert!(installed.rollback().is_err());
        assert_eq!(
            reader
                .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            9
        );
        reader.execute_batch("ROLLBACK").unwrap();
        assert_eq!(Ledger::open_v8(&root).err(), Some("schema_incompatible"));
    });
}

// The parent owns all files and pins the ledger across child death. No
// callbacks run in the crashing process after the chosen boundary.
#[test]
fn crash_boundaries() {
    const MARKER: &str = "ctsk9-cutover-child";
    const PHASES: [&str; 6] = [
        "after_create",
        "after_copy_parent",
        "after_copy_child",
        "after_schema",
        "after_version",
        "after_commit",
    ];
    if std::env::args().any(|s| s == MARKER) {
        let (profile, scratch) = test_roots();
        for path in [&profile, &scratch] {
            let id = path
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .strip_prefix("r11-")
                .unwrap();
            assert!(agent_proto::local_tasks::hex(id, 32));
            assert_eq!(
                path.canonicalize().unwrap().parent(),
                Some(std::env::temp_dir().canonicalize().unwrap().as_path())
            );
        }
        let phase = line(&mut io::stdin().lock(), 32).unwrap();
        let index = PHASES.iter().position(|s| *s == phase).unwrap();
        let root = Root::resolve(&profile).unwrap();
        offline(&root, &scratch, |fixture| {
            fixture
                .prepare(|_| Ok(()))
                .unwrap()
                .inject(|step| {
                    if step == phase {
                        std::process::exit(70 + index as i32)
                    }
                    Ok(())
                })
                .unwrap();
        });
        panic!("injection not reached");
    }
    let profile = Temp::new();
    let root = initialized(&profile);
    let path = root.path.join("project-tasks/tasks.sqlite3");
    let model = Temp::new();
    let (owner, pins) = {
        let _lock = root.lock().unwrap();
        let ledger = Ledger::open(&root).unwrap();
        let state = (ledger.owner.clone(), ledger.pins.clone());
        drop(ledger);
        crate::personal::seed_ctsk9(&model.0, &path, &state.0);
        state
    };
    for (index, phase) in PHASES.iter().enumerate() {
        let scratch = Temp::new();
        let mut proc = isolated(
            "runtime::protocol::flow_tests::ctsk9_tests::native::crash_boundaries",
            MARKER,
        );
        writeln!(
            proc.stdin.take().unwrap(),
            "{}\n{}\n{phase}",
            profile.0.display(),
            scratch.0.display()
        )
        .unwrap();
        let out = proc.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(70 + index as i32), "{phase}");
        let _lock = root.lock().unwrap();
        pins.verify().unwrap();
        pinned(&path, &scratch.0, &pins, &owner, |f| {
            if *phase == "after_commit" {
                f.verify_cutover().unwrap();
                assert_eq!(Ledger::open_v8(&root).err(), Some("schema_incompatible"));
            } else {
                f.verify_unchanged().unwrap();
                drop(Ledger::open(&root).unwrap());
            }
        });
    }
}

// Snapshot of the *separate* in-memory policy cases after settlement. Verify
// the SQLite JSON encoding against the same serde_json and permit functions
// that the ledger uses, without opening a model sender or a writable store.
pub(super) fn settled_receipts(scratch: &Path) {
    let path = scratch.join("advanced.sqlite3");
    let _pin = root::checked(&path).unwrap();
    let db = Connection::open_with_flags(
        &path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .unwrap();
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")
        .unwrap();
    let mut stmt = db
        .prepare(
            "SELECT a.owner_id,a.space_id,a.session_id,a.task_id,a.network_digest,
        a.request_digest,a.approval_digest,i.scope_json,i.answer,t.result_ref,t.evidence_json
        FROM history_attempts a JOIN personal_inference i USING(owner_id,space_id,task_id)
        JOIN tasks t USING(owner_id,space_id,task_id,session_id) WHERE i.status='completed'",
        )
        .unwrap();
    let mut rows = stmt.query([]).unwrap();
    let mut count = 0;
    while let Some(row) = rows.next().unwrap() {
        let field = |n: usize| row.get::<_, String>(n).unwrap();
        let (owner, space, sid, task) = (field(0), field(1), field(2), field(3));
        assert!(cloud::allowed(&db, &owner, &space, &sid, &field(4)).unwrap());
        let scope = json!({"owner_id":owner,"space_id":space,"session_id":sid,"task_id":task,
            "privacy_mode":"conversation_reuse_v1","request_digest":field(5),"approval_digest":field(6)});
        assert_eq!(field(7), scope.to_string());
        assert_eq!(field(9), agent_proto::digest(&(task, field(8))));
        let evidence: Value = serde_json::from_str(&field(10)).unwrap();
        assert_eq!(evidence[0]["scope"], scope);
        assert_eq!(evidence[0]["result_ref"], field(9));
        count += 1;
    }
    assert_eq!(count, 5);
}
