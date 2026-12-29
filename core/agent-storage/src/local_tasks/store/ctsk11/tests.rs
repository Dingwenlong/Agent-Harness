use super::*;
use checklist::tests::Managed;

const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const SIGNED: &str = "2f644ea1bba5cc20721ef880cec574ea99bcbea6f2f58695c418970ef4470527";

fn source() -> (Managed, Store) {
    let dir = Managed::new();
    let mut store = Store::open(&dir.0, OWNER, true).unwrap();
    assert_eq!(store.schema_version(), Ok(8));
    store.create_space(OTHER, "other").unwrap();
    store.upgrade_test_v9().unwrap();
    store.upgrade_test_v10().unwrap();
    (dir, store)
}

#[test]
fn offline_backup_restart_and_rollback_verify_the_original_file_and_all_tables() {
    let (dir, store) = source();
    let file = ctsk10::physical(&store.db).unwrap();
    drop(store);
    let ledger = dir.0.canonicalize().unwrap();
    let folder = ledger
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("ctsk11-backups")
        .join(OTHER);
    std::fs::create_dir_all(&folder).unwrap();
    let backup = folder.join("verified-v10.sqlite3");
    std::fs::File::create_new(&backup).unwrap();
    let offline = || Offline {
        ledger: &ledger,
        backup: &backup,
        owner: OWNER,
        file_id: &file,
        verify_pins: &|| Ok(()),
    };
    let mut seal = String::new();
    let prepared = offline()
        .prepare(|id| {
            seal = id.to_owned();
            Ok(())
        })
        .unwrap();
    offline().verify_unchanged().unwrap();
    offline().verify_recovery(&seal, 10).unwrap();
    let installed = prepared.install().unwrap();
    offline().verify_cutover().unwrap();
    offline().verify_recovery(&seal, 11).unwrap();
    assert!(offline().verify_recovery(&"0".repeat(64), 11).is_err());
    assert!(offline().verify_recovery(&seal, 10).is_err());
    {
        let db = cloud::connection(&ledger, OWNER).unwrap();
        assert_eq!(writer(&db).unwrap(), file);
        assert_eq!(digest(&schema::schema_rows(&db).unwrap()), SIGNED);
        let counts = db
            .query_row(
                "SELECT (SELECT count(*) FROM sqlite_schema WHERE type='table'),
             (SELECT count(*) FROM sqlite_schema WHERE type='trigger' AND name GLOB 'writer11_*'),
             (SELECT count(*) FROM review_baseline),
             (SELECT count(*) FROM review_pair)",
                [],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(counts, (100, 264, 2, 0));
    }
    installed.rollback().unwrap();
    offline().verify_recovery(&seal, 10).unwrap();
    offline().verify_unchanged().unwrap();
    let db = cloud::connection(&ledger, OWNER).unwrap();
    assert_eq!(ctsk10::writer(&db).unwrap(), file);
    assert_eq!(writer(&db), Err(DENIED));
}

#[test]
fn interrupted_install_stays_at_ten_and_seals_are_verified_in_both_directions() {
    let (_dir, mut store) = source();
    register(&store.db).unwrap();
    for phase in [
        "after_upgrade",
        "after_directory",
        "after_assignment",
        "after_history",
        "after_learning",
        "after_fences",
        "after_schema",
    ] {
        let tx = store
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        assert_eq!(
            migrate(&tx, &mut |step| {
                if step == phase {
                    Err("interrupted")
                } else {
                    Ok(())
                }
            }),
            Err("interrupted")
        );
        tx.rollback().unwrap();
        let tx = store.db.transaction().unwrap();
        schema::verify(&tx, OWNER, 10).unwrap();
        assert!(verify_schema11(&tx).is_err());
    }
    store.upgrade_test_v11().unwrap();
    assert_eq!(verify_schema11(&store.db), Err(DENIED));
    for (trigger, mutate) in [
        ("review_baseline_delete", "DELETE FROM review_baseline"),
        ("review_baseline_update", "UPDATE review_baseline SET seq=seq+1"),
        ("review_roots_seal", "INSERT INTO review_legacy_root SELECT owner_id,space_id,session_id,'other' FROM review_baseline"),
    ] {
        let tx = store.db.transaction().unwrap();
        verify_schema11(&tx).unwrap();
        verify_seals(&tx).unwrap();
        let sql: String = tx
            .query_row("SELECT sql FROM sqlite_schema WHERE type='trigger' AND name=?1", [trigger], |r| r.get(0))
            .unwrap();
        tx.execute_batch(&format!("DROP TRIGGER {trigger};")).unwrap();
        assert!(verify_schema11(&tx).is_err());
        assert_eq!(tx.execute(mutate, []).unwrap(), 2);
        tx.execute_batch(&sql).unwrap();
        verify_schema11(&tx).unwrap();
        assert_eq!(verify_seals(&tx), Err(DENIED));
    }
}

#[test]
fn staged_approval_is_the_only_exception_and_an_open_directory_reservation_blocks() {
    use ctsk9::idle as free;
    // Isolate busy predicates. All actual migration paths verify the full
    // schema before this precondition and reject these reduced relations.
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE tasks(state);
         CREATE TABLE unsettled_roots(id);
         CREATE TABLE personal_inference(status);
         CREATE TABLE api_rounds(state);
         CREATE TABLE approvals(owner_id,space_id,execution_id,state);
         CREATE TABLE tool_journal(owner_id,space_id,task_id,execution_id,state);
         CREATE TABLE dispatch_gates(owner_id,space_id,task_id,held);
         CREATE TABLE skills(state);
         CREATE TABLE bot_trial_call(status);
         CREATE TABLE bot_binding(status);
         CREATE TABLE directory_pending(epoch);
         INSERT INTO approvals VALUES(1,2,3,'approved');",
    )
    .unwrap();
    assert!(free(&db, 10, 11).is_err());
    assert!(free(&db, 11, 11).is_err());
    db.execute_batch(
        "INSERT INTO tool_journal VALUES(1,2,4,3,'pending_approval');
         INSERT INTO dispatch_gates VALUES(1,2,4,1);",
    )
    .unwrap();
    for version in [10, 11] {
        free(&db, version, 11).unwrap();
        for sql in [
            "UPDATE dispatch_gates SET held=0",
            "UPDATE tool_journal SET state='running'",
            "INSERT INTO tasks VALUES('running')",
            "INSERT INTO unsettled_roots VALUES(1)",
            "INSERT INTO skills VALUES('publishing')",
            "INSERT INTO personal_inference VALUES('running')",
            "INSERT INTO api_rounds VALUES('claimed')",
            "INSERT INTO bot_trial_call VALUES('running')",
            "INSERT INTO bot_binding VALUES('pending')",
            "INSERT INTO bot_binding VALUES('applied_unverified')",
        ] {
            let tx = db.unchecked_transaction().unwrap();
            tx.execute_batch(sql).unwrap();
            assert_eq!(free(&tx, version, 11), Err("ctsk_cutover_busy"));
        }
    }
    assert!(free(&db, 9, 11).is_err());
    assert!(free(&db, 12, 11).is_err());
    assert!(ctsk10::idle(&db, 11).is_err());
    db.execute_batch("INSERT INTO directory_pending VALUES(3)")
        .unwrap();
    assert_eq!(free(&db, 11, 11), Err("ctsk_cutover_busy"));
    db.execute_batch("DELETE FROM directory_pending").unwrap();
    free(&db, 11, 11).unwrap();
}
