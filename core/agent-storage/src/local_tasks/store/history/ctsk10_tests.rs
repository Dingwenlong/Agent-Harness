//! Candidate-only checks on a fresh Managed root. Store, worker and cloud
//! openers continue to reject version 10 even in this test binary.
use super::*;
use revoke_tests::{active, rules};
use rusqlite::functions::FunctionFlags;

macro_rules! candidate {
    ($file:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/v0.2.2/ctsk10/",
            $file
        ))
    };
}
const EXPECTED: &str = candidate!("schema.sha256");

// Match the independently pinned Python manifest, including autoindexes
// and owning tables. Normalize only CRLF, just like the version 9 verifier.
fn schema_digest(db: &Connection) -> rusqlite::Result<String> {
    let mut q =
        db.prepare("SELECT type,name,tbl_name,sql FROM main.sqlite_schema ORDER BY type,name")?;
    let rows = q
        .query_map([], |r| {
            let sql: Option<String> = r.get(3)?;
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                sql.map(|s| s.replace("\r\n", "\n")),
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(digest(&rows))
}

pub(in crate::local_tasks::store::history) fn verified_fixture(db: &Connection) -> Result<bool> {
    let valid: bool = db
        .query_row(
            "SELECT (SELECT owner_id FROM personal_home)=?1
         AND (SELECT journal_mode FROM pragma_journal_mode)='wal'
         AND (SELECT trusted_schema FROM pragma_trusted_schema)=0
         AND ((SELECT query_only FROM pragma_query_only)=1 OR
             EXISTS(SELECT 1 FROM pragma_function_list WHERE name='ctsk10_writer'))",
            [OWNER],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if !valid || schema_digest(db).map_err(db_error)? != EXPECTED.trim() {
        return Err(DENIED);
    }
    Ok(true)
}

fn upgrade(store: &mut Store) {
    let tx = store
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    ctsk9::schema::verify(&tx, OWNER, 9).unwrap();
    let safe = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_INNOCUOUS;
    tx.create_scalar_function("ctsk10_writer", 0, safe, |_| Ok(1i64))
        .unwrap();
    for ddl in [
        candidate!("upgrade.sql"),
        candidate!("identity.sql"),
        candidate!("assignment.sql"),
    ] {
        tx.execute_batch(ddl).unwrap();
        assert!(!tx.is_autocommit());
    }
    let tables = tx
        .prepare(
            "SELECT name FROM pragma_table_list WHERE schema='main'
        AND type='table' AND name NOT GLOB 'sqlite_*' ORDER BY name",
        )
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    for table in tables {
        assert!(table
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_'));
        for op in ["INSERT", "UPDATE", "DELETE"] {
            tx.execute_batch(&format!(
                "CREATE TRIGGER writer10_{table}_{op} BEFORE {op} ON {table} WHEN ctsk10_writer() IS NOT 1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;"
            )).unwrap();
        }
    }
    assert_eq!(schema_digest(&tx).unwrap(), EXPECTED.trim());
    assert!(!tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
    tx.execute_batch("PRAGMA user_version=10").unwrap();
    assert_eq!(enabled(&tx), Ok(true));
    tx.commit().unwrap();
}

fn reader(dir: &Managed, version: i64) -> Connection {
    let db = Connection::open_with_flags(
        &dir.0,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .unwrap();
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; BEGIN")
        .unwrap();
    ctsk9::schema::register_read(&db).unwrap();
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        version
    );
    assert_eq!(enabled(&db), Ok(true));
    if version == 9 {
        ctsk9::schema::verify_schema9(&db).unwrap();
    }
    let valid: bool = db
        .query_row(
            "SELECT ctsk9_sha256('abc')=?1 AND ctsk9_slice('a😀b',1,3)='😀'
         AND NOT EXISTS(SELECT 1 FROM pragma_function_list
                        WHERE name IN ('ctsk8_writer','ctsk9_writer','ctsk10_writer'))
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
    if version == 10 {
        upgrade(&mut store);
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
    assert_eq!(apply(&mut store), Err(UNAVAILABLE));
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
fn incompatible_headers_and_missing_policy_never_skip_revocation() {
    let (_dir, mut store, case) = fixture();
    case.policy(&store.db, "project", "project");
    for (key, wrong, correct) in [
        ("application_id", 1, 0x4354534b),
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
fn stale_writer_and_legacy_readers_cannot_open_candidate() {
    let (dir, mut store, case) = fixture();
    let old = store.workers.reserve(&store.db).unwrap();
    for probe in PROBES {
        assert_eq!(old.prepare_cached(probe).unwrap().execute([]).unwrap(), 0);
    }
    upgrade(&mut store);
    for probe in PROBES {
        let err = old.prepare_cached(probe).unwrap().execute([]).unwrap_err();
        assert!(err.to_string().contains("ctsk10_writer"), "{err}");
    }
    assert_eq!(enabled(&old), Err(DENIED));
    assert_eq!(store.workers.reserve(&old).err(), Some(DENIED));
    assert_eq!(
        Store::existing(&dir.0, OWNER, crate::local_tasks::test_executors()).err(),
        Some("schema_incompatible")
    );
    assert!(cloud::connection(&dir.0, OWNER).is_err());
    assert!(events::Reader::open(&dir.0).is_err());
    drop(reader(&dir, 10));
    store
        .db
        .execute_batch("DROP TRIGGER writer10_tasks_DELETE")
        .unwrap();
    assert_eq!(rules(&mut store, &case.space, 1, true, ""), Err(DENIED));
}
