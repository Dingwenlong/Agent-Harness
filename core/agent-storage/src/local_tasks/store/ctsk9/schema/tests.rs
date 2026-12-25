use super::*;

const OWNER: &str = "55555555555555555555555555555555";

struct Fixture(std::path::PathBuf);

impl Fixture {
    fn new() -> Self {
        let mut id = [0u8; 16];
        getrandom::getrandom(&mut id).unwrap();
        Self(std::env::temp_dir().join(format!("ctsk9-schema-{}.db", sha256(&id))))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let mut name = self.0.as_os_str().to_owned();
            name.push(suffix);
            let _ = std::fs::remove_file(name);
        }
    }
}

#[test]
fn trusted_schema_stays_off_for_digest_and_utf16_boundaries() {
    let db = Connection::open_in_memory().unwrap();
    register(&db).unwrap();
    db.execute_batch(
        "CREATE VIEW safe AS SELECT ctsk8_writer() AS v8, ctsk9_writer() AS v9,
          ctsk9_sha256(ctsk9_slice('a猫🙃b',1,4)) AS digest;",
    )
    .unwrap();
    let actual: String = db
        .query_row(
            "SELECT digest FROM safe WHERE v8=1 AND v9=1 AND
         (SELECT trusted_schema FROM pragma_trusted_schema)=0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(actual, sha256("猫🙃".as_bytes()));
    for (first, last) in [
        (-1, 1),
        (2, 3),
        (3, 4),
        (1, 6),
        (2, 2),
        (4, 2),
        (1, i64::MAX),
    ] {
        let invalid: bool = db
            .query_row(
                "SELECT ctsk9_sha256(ctsk9_slice('a猫🙃b',?,?)) IS NULL",
                [first, last],
                |r| r.get(0),
            )
            .unwrap();
        assert!(invalid);
    }
    assert!(slice(&"a".repeat(4097), 0, 4097).is_none());
}

#[test]
fn transaction_owns_cutover_and_does_not_upgrade_an_existing_writer() {
    let fixture = Fixture::new();
    let mut old = Store::open(&fixture.0, OWNER, true).unwrap();
    let mut probe = old
        .db
        .prepare("DELETE FROM task_operations WHERE 0")
        .unwrap();
    assert_eq!(probe.execute([]).unwrap(), 0);
    let mut db = cloud::connection(&fixture.0, OWNER).unwrap();
    register(&db).unwrap();
    verify(&db, OWNER, 8).unwrap();
    assert!(verify(&db, &"a".repeat(32), 8).is_err());
    for phase in [
        "after_create",
        "after_copy_parent",
        "after_copy_child",
        "after_schema",
    ] {
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        let result = migrate(&tx, &mut |at| {
            if at == phase {
                Err("interrupted")
            } else {
                Ok(())
            }
        });
        assert_eq!(result, Err("interrupted"));
        tx.rollback().unwrap();
        verify(&db, OWNER, 8).unwrap();
    }
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    migrate(&tx, &mut |_| Ok(())).unwrap();
    assert_eq!(
        tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        8
    );
    tx.execute_batch("PRAGMA user_version=9").unwrap();
    verify(&tx, OWNER, 9).unwrap();
    tx.commit().unwrap();
    verify(&db, OWNER, 9).unwrap();
    assert!(cloud::connection_v8(&fixture.0, OWNER).is_err());
    drop(cloud::connection(&fixture.0, OWNER).unwrap());
    assert!(probe
        .execute([])
        .unwrap_err()
        .to_string()
        .contains("ctsk9_writer"));
    drop(probe);
    assert!(old.workers.reserve(&old.db).is_err());
    let exec = crate::local_tasks::test_executors;
    assert!(Store::existing_v8(&fixture.0, OWNER, exec()).is_err());
    let mut current = Store::existing(&fixture.0, OWNER, exec()).unwrap();
    assert_eq!(current.schema_version(), Ok(9));
    let worker = current.workers.reserve(&current.db).unwrap();
    let writers = "SELECT ctsk8_writer()=1 AND ctsk9_writer()=1";
    for db in [&current.db, &worker] {
        assert!(db.query_row(writers, [], |r| r.get::<_, bool>(0)).unwrap());
    }
    let reader = events::Reader::open(&fixture.0).unwrap().into_connection();
    assert!(reader.prepare(writers).is_err());
    assert!(reader.prepare("SELECT ctsk8_writer()").is_err());
    assert!(reader.prepare("SELECT ctsk9_writer()").is_err());
    assert_eq!(
        reader
            .query_row("SELECT ctsk9_sha256(ctsk9_slice('abc',0,1))", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
        sha256(b"a")
    );
    db.execute_batch("DROP TRIGGER writer9_api_rounds_UPDATE")
        .unwrap();
    assert!(verify(&db, OWNER, 9).is_err());
    assert!(Store::existing(&fixture.0, OWNER, exec()).is_err());
    assert!(cloud::connection(&fixture.0, OWNER).is_err());
    assert!(current.workers.reserve(&current.db).is_err());
    assert!(events::Reader::open(&fixture.0).is_err());
}

#[test]
fn migrated_trigger_uses_innocuous_digest_and_rejects_stale_policy() {
    let fixture = Fixture::new();
    let mut store = Store::open(&fixture.0, OWNER, true).unwrap();
    register(&store.db).unwrap();
    let tx = store
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    verify(&tx, OWNER, 8).unwrap();
    migrate(&tx, &mut |_| Ok(())).unwrap();
    tx.execute_batch("PRAGMA user_version=9").unwrap();
    tx.commit().unwrap();
    let space = home(&store.db, OWNER).unwrap();
    let recipient = sha256(b"synthetic");
    let result = digest(&(&recipient, "project", &space, 1));
    for key in ["first", "stale"] {
        let tx = store
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        let request = sha256(key.as_bytes());
        let op = &request[..32];
        tx.execute(
            "INSERT INTO history_operations VALUES(?,?,'fixture','policy',?,?,?,0,?)",
            params![OWNER, space, key, op, request, result],
        )
        .unwrap();
        let inserted = tx.execute(
            "INSERT INTO history_policy VALUES(?1,?2,?3,?4,'project',?2,1,1,'none','none',0,1)",
            params![OWNER, space, op, recipient],
        );
        if key == "first" {
            assert_eq!(inserted.unwrap(), 1);
            tx.commit().unwrap();
        } else {
            assert!(inserted
                .unwrap_err()
                .to_string()
                .contains("stale history policy"));
            tx.rollback().unwrap();
        }
    }
    assert!(store
        .db
        .execute("DELETE FROM history_policy", [])
        .unwrap_err()
        .to_string()
        .contains("immutable history record"));
    verify(&store.db, OWNER, 9).unwrap();
}

#[test]
fn mismatch_and_uncontrolled_temp_objects_stop_before_copy() {
    let fixture = Fixture::new();
    let mut store = Store::open(&fixture.0, OWNER, true).unwrap();
    register(&store.db).unwrap();
    for ddl in [
        "CREATE TEMP TABLE task_operations(a)",
        "CREATE VIEW unexpected AS SELECT * FROM api_rounds",
    ] {
        let tx = store
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        tx.execute_batch(ddl).unwrap();
        assert!(verify(&tx, OWNER, 8).is_err());
        assert!(migrate(&tx, &mut |_| panic!("unexpected copy")).is_err());
        tx.rollback().unwrap();
        verify(&store.db, OWNER, 8).unwrap();
    }
}
