//! Signed migration, native writer, event and model connections.
use super::*;
use revoke_tests::{active, rules};

fn upgrade(store: &mut Store) {
    store.upgrade_test_v10().unwrap();
}

fn reader(dir: &Managed, version: i64) -> Connection {
    let db = events::Reader::open(&dir.0).unwrap().into_connection();
    db.execute_batch("BEGIN").unwrap();
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        version
    );
    assert_eq!(enabled(&db), Ok(true));
    if version == 9 {
        ctsk9::schema::verify_schema9(&db).unwrap();
    } else {
        bots::verify_member_schema(&db).unwrap();
    }
    let valid: bool = db
        .query_row(
            "SELECT ctsk9_sha256('abc')=?1 AND ctsk9_slice('a😀b',1,3)='😀'
         AND NOT EXISTS(SELECT 1 FROM pragma_function_list
                        WHERE name IN ('ctsk8_writer','ctsk9_writer','ctsk10_writer','ctsk11_writer'))
         AND (SELECT integrity_check FROM pragma_integrity_check LIMIT 1)='ok'
         AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
            [sha256(b"abc")],
            |r| r.get(0),
        )
        .unwrap();
    assert!(valid);
    assert!(db
        .execute("DELETE FROM history_policy WHERE 0", [])
        .is_err());
    db
}

const OTHER: &str = "cccccccccccccccccccccccccccccccc";
const PROBES: [&str; 3] = [
    "DELETE FROM history_policy WHERE 0",
    "UPDATE history_policy SET owner_id=owner_id WHERE 0",
    "INSERT INTO history_policy(owner_id) SELECT owner_id FROM history_policy WHERE 0",
];

#[derive(Clone, Copy)]
enum Action {
    Regrant,
    Archive,
    Ban,
    Required,
}

fn scenario(version: i64, action: Action) {
    let (dir, mut store, first) = fixture();
    let sibling = Case::new(&mut store.db, Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"));
    let mut recipient = Case::new(&mut store.db, None);
    recipient.account = digest(&"another recipient");
    store.create_space(OTHER, "Other").unwrap();
    let sid = session(OWNER, OTHER);
    let other = Case {
        space: OTHER.into(),
        permit: cloud::permit(&store.db, OWNER, OTHER, &sid).unwrap(),
        sid,
        account: first.account.clone(),
        prefs: String::new(),
    };
    for c in [&first, &recipient, &sibling, &other] {
        c.policy(&store.db, "project", "project");
    }
    complete(&store.db, &first, "请拟通知", "明天开会。");
    let plan = first.draft(&store.db, "把上一条缩短");
    let frozen = prepare(&store.db, &plan, &Options::default()).unwrap();
    assert_eq!(frozen.parts.len(), 2);
    if matches!(version, 10 | 11) {
        upgrade(&mut store);
    }
    if version == 11 {
        store.upgrade_test_v11().unwrap();
    }
    let (space, sid) = (&first.space, &first.sid);
    let db = &mut store.db;
    // Initial opt-in and idempotent grant must not retire any existing policy.
    for c in [&other, &first] {
        let before = policy(db, &c.target()).unwrap();
        cloud::grant(db, OWNER, &c.space, &c.sid, &c.permit).unwrap();
        assert_eq!(policy(db, &c.target()).unwrap(), before);
    }
    assert_eq!(active(db, space), 8);
    assert_eq!(active(db, OTHER), 3);
    let scoped = matches!(action, Action::Regrant | Action::Archive);
    if matches!(action, Action::Regrant) {
        rules(&mut store, space, 1, false, "").unwrap();
    }
    let generation = sessions::head(&store.db, OWNER, space, sid).unwrap().0;
    let next = cloud::permit(&store.db, OWNER, space, sid).unwrap();
    let apply = |s: &mut Store| match action {
        Action::Regrant => {
            assert_ne!(next, first.permit);
            cloud::grant(&mut s.db, OWNER, space, sid, &next)
        }
        Action::Archive => s.archive(space, sid, generation, true).map(drop),
        Action::Ban => rules(s, space, 1, true, "").map(drop),
        Action::Required => rules(s, space, 1, false, "核对").map(drop),
    };
    // Fail inside revoke() after inserting its operation. No partial operation,
    // replaced model permit, session change or new policy revision may survive.
    let state = |db: &Connection| -> (i64, i64, String, i64) {
        db.query_row(
            "SELECT (SELECT count(*) FROM history_operations), (SELECT count(*) FROM task_profiles),
             (SELECT permit FROM model_access WHERE session_id=?1),
             (SELECT generation FROM session_heads WHERE session_id=?1)",
            [sid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ).unwrap()
    };
    let before = state(&store.db);
    store
        .db
        .execute_batch(
            "CREATE TEMP TRIGGER refuse_revoke BEFORE INSERT ON main.history_policy
         BEGIN SELECT RAISE(ABORT,'simulated write error'); END",
        )
        .unwrap();
    // CTSK 11 rejects temporary objects before any policy write.
    assert_eq!(
        apply(&mut store),
        Err(if version == 11 { DENIED } else { UNAVAILABLE })
    );
    store
        .db
        .execute_batch("DROP TRIGGER temp.refuse_revoke")
        .unwrap();
    assert_eq!(state(&store.db), before);
    assert_eq!(active(&store.db, space), 8);
    apply(&mut store).unwrap();
    match action {
        Action::Archive => {
            store.archive(space, sid, generation + 1, false).unwrap();
        }
        Action::Ban | Action::Required => {
            rules(&mut store, space, 2, false, "").unwrap();
        }
        Action::Regrant => assert!(cloud::allowed(&store.db, OWNER, space, sid, &next).unwrap()),
    }
    let id = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
    {
        let tx = store.db.unchecked_transaction().unwrap();
        assert!(matches!(
            claim(&tx, &plan, &frozen, id, id),
            Err(STALE | ABSENT | MISSING | UNVERIFIED)
        ));
    }
    drop(store);
    let db = reader(&dir, version);
    assert_eq!(active(&db, space), if scoped { 4 } else { 0 });
    let left = if scoped { "project" } else { "none" };
    for c in [&first, &recipient] {
        let p = policy(&db, &c.target()).unwrap();
        assert_eq!(p["read"], "none");
        assert_eq!(p["future"], "none");
        assert_eq!(p["project"], left);
        assert_eq!(p["projectFuture"], left);
    }
    for (case, expected) in [(&sibling, left), (&other, "project")] {
        let p = policy(&db, &case.target()).unwrap();
        assert_eq!(p["read"], expected);
        assert_eq!(p["future"], expected);
    }
    assert_eq!(active(&db, OTHER), 3);
}

#[test]
fn revocation_and_atomic_failure_on_v9() {
    for action in [
        Action::Regrant,
        Action::Archive,
        Action::Ban,
        Action::Required,
    ] {
        scenario(9, action);
    }
}

#[test]
fn revocation_and_atomic_failure_on_v10() {
    for action in [
        Action::Regrant,
        Action::Archive,
        Action::Ban,
        Action::Required,
    ] {
        scenario(10, action);
    }
}

#[test]
fn ctsk11_revocation_preserves_recipient_and_project_isolation() {
    for action in [
        Action::Regrant,
        Action::Archive,
        Action::Ban,
        Action::Required,
    ] {
        scenario(11, action);
    }
}

#[test]
fn incompatible_headers_and_missing_policy_never_skip_revocation() {
    let (_dir, mut store, case) = fixture();
    case.policy(&store.db, "project", "project");
    for (key, wrong, correct) in [
        ("application_id", 1, 0x4354534b),
        ("user_version", 12, 9),
        ("user_version", 11, 9),
        ("user_version", 10, 9),
    ] {
        store.db.pragma_update(None, key, wrong).unwrap();
        assert_eq!(rules(&mut store, &case.space, 1, true, ""), Err(DENIED));
        assert_eq!(
            cloud::grant(&mut store.db, OWNER, &case.space, &case.sid, &case.permit),
            Err(DENIED)
        );
        store.db.pragma_update(None, key, correct).unwrap();
        assert_eq!(active(&store.db, &case.space), 3);
    }
    // Simulate a missing write target without disabling foreign keys.
    store
        .db
        .execute_batch("ALTER TABLE history_policy RENAME TO unavailable_policy")
        .unwrap();
    assert!(rules(&mut store, &case.space, 1, true, "").is_err());
    assert_eq!(
        context::profile(&store.db, OWNER, &case.space).unwrap().0,
        1
    );
}

#[test]
fn empty_project_never_infers_a_bot_or_legacy_assignment() {
    let dir = Managed::new();
    let mut store = Store::open(&dir.0, OWNER, true).unwrap();
    let empty = |db: &Connection| {
        assert!(db.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM tasks) AND NOT EXISTS(SELECT 1 FROM dispatch_gates)
             AND NOT EXISTS(SELECT 1 FROM dispatch_receipts)",
            [],
            |r| r.get::<_, bool>(0),
        ).unwrap());
    };
    empty(&store.db);
    assert!(ctsk9::schema::verify(&store.db, OWNER, 9).is_err());
    store.upgrade_test_v9().unwrap();
    drop(reader(&dir, 9));
    upgrade(&mut store);
    drop(store);
    let reopened = reader(&dir, 10);
    empty(&reopened);
    for table in [
        "bot_profile",
        "bot_binding",
        "bot_operation",
        "assignment",
        "bot_model_status",
    ] {
        assert_eq!(
            reopened
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}

#[test]
fn every_ddl_interruption_keeps_the_previous_writer_and_permissions() {
    let (dir, store, case) = fixture();
    case.policy(&store.db, "project", "project");
    let baseline = policy(&store.db, &case.target()).unwrap();
    for phase in [
        "after_copy",
        "after_dispatch",
        "after_identity",
        "after_schema",
    ] {
        let mut db = cloud::connection(&dir.0, OWNER).unwrap();
        ctsk10::register(&db).unwrap();
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        assert_eq!(
            ctsk10::migrate(&tx, &mut |step| {
                if step == phase {
                    Err("interrupted")
                } else {
                    Ok(())
                }
            }),
            Err("interrupted")
        );
        tx.rollback().unwrap();
        drop(db);
        ctsk9::schema::verify(&store.db, OWNER, 9).unwrap();
        assert_eq!(policy(&store.db, &case.target()).unwrap(), baseline);
        for probe in PROBES {
            assert_eq!(store.db.execute(probe, []).unwrap(), 0);
        }
    }
}

#[test]
fn offline_cutover_and_in_place_recovery_preserve_the_same_file_and_history() {
    let (dir, store, case) = fixture();
    case.policy(&store.db, "project", "project");
    let baseline = policy(&store.db, &case.target()).unwrap();
    let id = ctsk10::physical(&store.db).unwrap();
    drop(store);
    let path = dir.0.canonicalize().unwrap();
    let scratch = path
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("ctsk10-backups")
        .join(OTHER);
    std::fs::create_dir_all(&scratch).unwrap();
    let backup = scratch.join("verified-v9.sqlite3");
    std::fs::File::create_new(&backup).unwrap();
    let offline = || ctsk10::Offline {
        ledger: &path,
        backup: &backup,
        owner: OWNER,
        file_id: &id,
        verify_pins: &|| Ok(()),
    };
    let mut saved = String::new();
    let prepared = offline()
        .prepare(|marker| {
            saved = marker.to_owned();
            Ok(())
        })
        .unwrap();
    assert_eq!(saved.len(), 64);
    offline().verify_recovery(&saved, 9).unwrap();
    let installed = prepared.install().unwrap();
    offline().verify_cutover().unwrap();
    offline().verify_recovery(&saved, 10).unwrap();
    assert!(offline().verify_recovery(&"0".repeat(64), 10).is_err());
    {
        let db = reader(&dir, 10);
        assert_eq!(ctsk10::physical(&db).unwrap(), id);
        assert_eq!(policy(&db, &case.target()).unwrap(), baseline);
    }
    installed.rollback().unwrap();
    offline().verify_recovery(&saved, 9).unwrap();
    let db = reader(&dir, 9);
    assert_eq!(ctsk10::physical(&db).unwrap(), id);
    assert_eq!(policy(&db, &case.target()).unwrap(), baseline);
}

#[test]
fn stale_writer_and_legacy_readers_cannot_open_candidate() {
    access(10)
}

#[test]
fn ctsk11_cache_parent_worker_reader_and_old_connections() {
    access(11)
}

#[test]
fn readonly_snapshots_pin_generation_and_require_pure_functions() {
    let (dir, mut store, _) = fixture();
    for version in [9_i64, 10, 11] {
        let pinned = events::Reader::open(&dir.0).unwrap();
        assert_eq!(pinned.snapshot(|_, v| Ok(v)), Ok(version));
        for (name, argc) in [("ctsk9_sha256", 1), ("ctsk9_slice", 3), ("ctsk8_writer", 0)] {
            let db = events::Reader::open(&dir.0).unwrap().into_connection();
            if argc == 0 {
                dispatch::writer(&db).unwrap();
            } else {
                db.remove_function(name, argc).unwrap();
            }
            let tx = db.unchecked_transaction().unwrap();
            assert_eq!(events::Reader::verify_snapshot(&tx, version), Err(DENIED));
        }
        match version {
            9 => upgrade(&mut store),
            10 => store.upgrade_test_v11().unwrap(),
            _ => break,
        }
        assert_eq!(pinned.snapshot(|_, v| Ok(v)), Err(DENIED));
    }
}

fn access(version: i64) {
    let (dir, mut store, case) = fixture();
    if version == 11 {
        upgrade(&mut store);
    }
    let old = store.workers.reserve(&store.db).unwrap();
    for probe in PROBES {
        assert_eq!(old.prepare_cached(probe).unwrap().execute([]).unwrap(), 0);
    }
    if version == 11 {
        store.upgrade_test_v11().unwrap();
        assert_eq!(
            Store::existing_pre_learning(&dir.0, OWNER, crate::local_tasks::test_executors()).err(),
            Some("schema_incompatible")
        );
        assert!(cloud::connection_pre_learning(&dir.0, OWNER).is_err());
    } else {
        upgrade(&mut store);
    }
    for probe in PROBES {
        let err = old.prepare_cached(probe).unwrap().execute([]).unwrap_err();
        assert!(
            err.to_string().contains(&format!("ctsk{version}_writer")),
            "{err}"
        );
    }
    assert_eq!(enabled(&old), Err(DENIED));
    assert_eq!(store.workers.reserve(&old).err(), Some(DENIED));
    assert_eq!(
        Store::existing_pre_bots(&dir.0, OWNER, crate::local_tasks::test_executors()).err(),
        Some("schema_incompatible")
    );
    assert!(cloud::connection_pre_bots(&dir.0, OWNER).is_err());
    let cloud = cloud::connection(&dir.0, OWNER).unwrap();
    let mut opened = Store::existing(&dir.0, OWNER, crate::local_tasks::test_executors()).unwrap();
    let worker = opened.workers.reserve(&opened.db).unwrap();
    let file = ctsk10::physical(&store.db).unwrap();
    for writer in [&store.db, &opened.db, &worker, &cloud] {
        assert_eq!(ctsk10::writer(writer).unwrap(), file);
        if version == 11 {
            assert_eq!(ctsk11::writer(writer).unwrap(), file);
        }
        for sql in PROBES {
            assert_eq!(writer.execute(sql, []).unwrap(), 0);
        }
    }
    for name in [
        "ctsk8_writer",
        "ctsk9_writer",
        "ctsk10_writer",
        "ctsk11_writer",
    ]
    .into_iter()
    .take((version - 7) as usize)
    {
        let bad = cloud::connection(&dir.0, OWNER).unwrap();
        bad.remove_function(name, 0).unwrap();
        assert_eq!(opened.workers.reserve(&bad).err(), Some(DENIED));
    }
    cloud
        .create_scalar_function(
            "ctsk10_source",
            0,
            rusqlite::functions::FunctionFlags::SQLITE_UTF8,
            |_| Ok("other".to_owned()),
        )
        .unwrap();
    assert_eq!(opened.workers.reserve(&cloud).err(), Some(DENIED));
    let independent = reader(&dir, version);
    events::Reader::verify_snapshot(&independent, version).unwrap();
    independent.execute_batch("ROLLBACK").unwrap();
    store
        .db
        .execute_batch(&format!("DROP TRIGGER writer{version}_tasks_DELETE"))
        .unwrap();
    assert_eq!(rules(&mut store, &case.space, 1, true, ""), Err(DENIED));
    let tx = independent.unchecked_transaction().unwrap();
    assert!(events::Reader::verify_snapshot(&tx, version).is_err());
    tx.rollback().unwrap();
    assert!(events::Reader::open(&dir.0).is_err());
    assert!(opened.workers.reserve(&opened.db).is_err());
    assert!(cloud::connection(&dir.0, OWNER).is_err());
    assert!(Store::existing(&dir.0, OWNER, crate::local_tasks::test_executors()).is_err());
}
