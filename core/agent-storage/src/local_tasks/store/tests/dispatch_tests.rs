use super::*;
use dispatch::Command;
pub(super) fn seven(path: &Temp) -> Connection {
    let mut db = Connection::open(&path.0).unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;PRAGMA recursive_triggers=ON;")
        .unwrap();
    initialize(&mut db, OWNER).unwrap();
    for ddl in [SESSIONS, LIFECYCLE, UNIFIED] {
        db.execute_batch(ddl).unwrap()
    }
    cloud::install(&db).unwrap();
    cloud::install_turns(&db).unwrap();
    events::install(&db).unwrap();
    db
}

fn command(db: &Store, space: &str, id: &str, n: usize) -> Command {
    let mut c = db.dispatch_inspect(space, id).unwrap()["dispatch"].clone();
    assert!(!c.is_null(), "no eligible dispatch action");
    c.as_object_mut().unwrap().remove("action");
    c["space_id"] = json!(space);
    c["task_id"] = json!(id);
    c["operation_id"] = json!(format!("{n:032x}"));
    serde_json::from_value(c).unwrap()
}
#[test]
fn hold_is_durable_separate_from_edits_and_idempotent() {
    let path = Temp::new();
    let mut store = Store::open(&path.0, OWNER, true).unwrap();
    let (d, row) = enqueue(&mut store, 1);
    let c = command(&store, &d.space, &d.id, 1);
    assert_eq!(store.dispatch(true, c.clone(), true).unwrap(), Value::Null);
    let saved = store.dispatch(true, c.clone(), false).unwrap();
    assert_eq!(store.dispatch(true, c.clone(), false).unwrap(), saved);
    let mut wrong = c.clone();
    wrong.expected_revision += 1;
    assert_eq!(store.dispatch(true, wrong, false), Err(CONFLICT));
    assert_eq!(
        store.control(control(&row, "advance", 1)),
        Err(dispatch::HELD)
    );
    assert_eq!(store.detail(&d.space, &d.id).unwrap()["spent"], 0);
    drop(store);
    let mut store = Store::open(&path.0, OWNER, false).unwrap();
    assert_eq!(
        store.dispatch_inspect(&d.space, &d.id).unwrap()["stage"],
        "paused"
    );
    let release = command(&store, &d.space, &d.id, 2);
    assert_eq!(release.expected_revision, c.expected_revision);
    assert_eq!(release.expected_gate_revision, 2);
    store.dispatch(false, release, false).unwrap();
    let mut stale = c.clone();
    stale.operation_id = OTHER.into();
    assert_eq!(store.dispatch(true, stale, false), Err(STALE));
    assert_eq!(store.dispatch(true, c, true).unwrap()["held"], false);
    assert_eq!(store.control(control(&row, "advance", 2)), Err(STALE));
    let mut start = control(&row, "advance", 3);
    start.gate_guard = Some(command(&store, &d.space, &d.id, 3).guard);
    assert_eq!(store.control(start).unwrap()["state"], "completed");
    assert_eq!(
        store
            .db
            .query_row("SELECT count(*) FROM dispatch_receipts", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        2
    );
}

#[test]
fn held_run_rejects_edit_before_lock_or_rework_without_mutating_the_attempt() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, queued) = enqueue(&mut db, 1);
    let hold = command(&db, &d.space, &d.id, 1);
    let mut edit = control(&queued, "pause", 10);
    edit.gate_guard = Some(hold.guard.clone());
    db.dispatch(true, hold, false).unwrap();
    assert_eq!(db.control(edit), Err(dispatch::HELD));
    let original = db.detail(&d.space, &d.id).unwrap();
    assert_eq!(original["paused"], 0);
    assert_eq!(original["revision"], queued["revision"]);

    // A pre-existing edit lease is independent of the dispatch switch.
    let locked = db.control(control(&original, "pause", 11)).unwrap();
    let amend = || {
        let mut c = control(&locked, "amend", 12);
        c.hold = Some(format!("{:032x}", 11));
        c.goal = Some("修订清单；再次核对".into());
        c
    };
    assert_eq!(db.control(amend()), Err(dispatch::HELD));
    assert!(db.receipt(amend()).unwrap().is_null());
    assert_eq!(db.detail(&d.space, &d.id).unwrap(), locked);

    let mut cancel = control(&locked, "resume", 13);
    cancel.hold = Some(format!("{:032x}", 11));
    let queued = db.control(cancel).unwrap();
    assert_eq!(
        db.dispatch_inspect(&d.space, &d.id).unwrap()["stage"],
        "paused"
    );
    db.dispatch(false, command(&db, &d.space, &d.id, 2), false)
        .unwrap();
    let mut edit = control(&queued, "pause", 14);
    edit.gate_guard = Some(command(&db, &d.space, &d.id, 3).guard);
    let locked = db.control(edit).unwrap();
    let mut amend = control(&locked, "amend", 15);
    amend.hold = Some(format!("{:032x}", 14));
    amend.goal = Some("修订清单；再次核对".into());
    assert_eq!(db.control(amend).unwrap()["attempt"], 2);
}

#[test]
fn v7_migration_rolls_back_and_fences_an_already_open_writer() {
    let path = Temp::new();
    let mut old = seven(&path);
    let before = definition(&old).unwrap();
    let tx = old.transaction().unwrap();
    dispatch::install(&tx).unwrap();
    tx.rollback().unwrap();
    assert_eq!(definition(&old).unwrap(), before);
    let draft = "UPDATE session_heads SET generation=generation+1";
    let mut prepared = old.prepare(draft).unwrap();
    assert_eq!(prepared.execute([]).unwrap(), 1);
    let db = Store::open(&path.0, OWNER, false).unwrap();
    assert!(prepared.execute([]).is_err());
    assert!(old
        .execute("UPDATE tasks SET revision=revision+1", [])
        .is_err());
    assert!(old
        .execute("UPDATE task_units SET state='running'", [])
        .is_err());
    assert_eq!(
        db.db
            .query_row("SELECT count(*) FROM dispatch_gates", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        db.db
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        8
    );
}

#[test]
fn controlled_loop_settles_original_call_once_then_finishes_reviews_and_withdraws() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let space = project_id(OWNER);
    let plan = db.save_plan(copy(CHECKLIST)).unwrap();
    let id = plan["id"].as_str().unwrap();
    db.loop_source(&space, id).unwrap();
    db.start_loop(&space, id, vec![], true).unwrap();
    for (i, action) in ["inspect", "prepare", "verify", "finish"]
        .into_iter()
        .enumerate()
    {
        let step = Some(i as i64 + 1);
        db.mark_loop(&space, id, "request", step).unwrap();
        db.mark_loop(&space, id, "sending", None).unwrap();
        let hold = command(&db, &space, id, 2 * i);
        assert_eq!(hold.expected_revision, 1);
        db.dispatch(true, hold, false).unwrap();
        assert_eq!(db.dispatch_inspect(&space, id).unwrap()["stage"], "pausing");
        assert_eq!(
            db.mark_loop(&space, id, "sending", None),
            Err(dispatch::HELD)
        );
        assert_eq!(db.mark_loop(&space, id, "resume", None), Err(DENIED));
        db.mark_loop(&space, id, "completed", step).unwrap();
        assert!(db.mark_loop(&space, id, "completed", step).is_err());
        assert_eq!(db.dispatch_inspect(&space, id).unwrap()["stage"], "paused");
        assert_eq!(db.loop_step(&space, id, action, None), Err(dispatch::HELD));
        assert_eq!(
            db.mark_loop(&space, id, "request", step),
            Err(dispatch::HELD)
        );
        let release = command(&db, &space, id, 2 * i + 1);
        db.dispatch(false, release, false).unwrap();
        db.loop_step(&space, id, action, None).unwrap();
    }
    let delivered = db.detail(&space, id).unwrap();
    assert_eq!(delivered["revision"], 1);
    db.review(&space, id, 1, delivered["hash"].as_str().unwrap(), true)
        .unwrap();
    let item = &db.outcomes(json!({"action":"list","space":space})).unwrap()["entries"][0];
    assert_eq!(
        db.outcomes(
            json!({"action":"withdraw","space":space,"artifact":item["artifact"],
     "version":item["version"],"hash":item["hash"],"decision":item["decision"]})
        )
        .unwrap()["status"],
        "withdrawn"
    );
    drop(db);
    let db = Store::open(&path.0, OWNER, false).unwrap();
    assert_eq!(db.detail(&space, id).unwrap()["revision"], 3);
    assert_eq!(
        db.db
            .query_row(
                "SELECT count(*) FROM audit_logs WHERE event_type LIKE 'dispatch.%'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        8
    );
}

#[test]
fn all_four_workers_wait_without_owning_a_transaction_and_can_stop() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let mut jobs = Vec::new();
    for i in 0..4 {
        let (d, row) = enqueue(&mut db, i);
        let (start, ready) = std::sync::mpsc::channel();
        db.workers.ready = Some(ready);
        let running = db.control_async(control(&row, "advance", 100 + i)).unwrap();
        db.dispatch(true, command(&db, &d.space, &d.id, i), false)
            .unwrap();
        start.send(()).unwrap();
        jobs.push((d, running));
    }
    let (_, queued) = enqueue(&mut db, 5);
    assert_eq!(
        db.control_async(control(&queued, "advance", 105)),
        Err("ERR_WORKERS_BUSY")
    );
    for (d, _) in &jobs {
        let view = db.dispatch_inspect(&d.space, &d.id).unwrap();
        assert_eq!(view["stage"], "paused");
        assert_eq!(
            db.detail(&d.space, &d.id).unwrap()["units"][0]["state"],
            "queued"
        );
    }
    let (last, running) = jobs.pop().unwrap();
    let release = command(&db, &last.space, &last.id, 101);
    db.control_async(control(&running, "stop", 106)).unwrap();
    assert!(db.dispatch(false, release, false).is_err());
    for (i, (d, _)) in jobs.iter().enumerate() {
        db.dispatch(false, command(&db, &d.space, &d.id, 110 + i), false)
            .unwrap();
        // Committing a delivery invalidates earlier project authorizations.
        // Observe that commit before issuing the next worker's challenge.
        for _ in 0..300 {
            if db.detail(&d.space, &d.id).unwrap()["state"] == "completed" {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10))
        }
        assert_eq!(db.detail(&d.space, &d.id).unwrap()["state"], "completed");
    }
    assert_eq!(db.workers.join(), Err(STALE));
    for (d, _) in jobs {
        assert_eq!(db.detail(&d.space, &d.id).unwrap()["state"], "completed")
    }
    assert_eq!(
        db.detail(&last.space, &last.id).unwrap()["state"],
        "cancelled"
    );
}

#[test]
fn a_claimed_last_unit_settles_once_on_hold_without_a_release() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    static BARRIER: AtomicUsize = AtomicUsize::new(0);
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, row) = enqueue(&mut db, 1);
    db.executors.produce = |draft, _| {
        assert_eq!(BARRIER.swap(1, SeqCst), 0);
        for _ in 0..500 {
            if BARRIER.load(SeqCst) == 2 {
                return produce(draft);
            }
            std::thread::sleep(std::time::Duration::from_millis(10))
        }
        Err(UNAVAILABLE)
    };
    db.control_async(control(&row, "advance", 100)).unwrap();
    for _ in 0..500 {
        if BARRIER.load(SeqCst) == 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10))
    }
    assert_eq!(BARRIER.load(SeqCst), 1);
    let hold = command(&db, &d.space, &d.id, 1);
    let running = db.detail(&d.space, &d.id).unwrap();
    let mut edit = control(&running, "pause", 90);
    edit.gate_guard = Some(hold.guard.clone());
    db.dispatch(true, hold, false).unwrap();
    assert_eq!(
        db.dispatch_inspect(&d.space, &d.id).unwrap()["stage"],
        "pausing"
    );
    assert_eq!(db.control(edit), Err(dispatch::HELD));
    let mut amend = control(&running, "amend", 91);
    amend.goal = Some("正在执行时修改清单".into());
    assert_eq!(db.control(amend), Err(dispatch::HELD));
    assert_eq!(
        db.detail(&d.space, &d.id).unwrap()["revision"],
        running["revision"]
    );
    BARRIER.store(2, SeqCst);
    db.workers.join().unwrap();
    let done = db.dispatch_inspect(&d.space, &d.id).unwrap();
    assert_eq!(done["stage"], "acceptance");
    assert!(done["dispatch"].is_null());
    let completed = db.detail(&d.space, &d.id).unwrap();
    assert_eq!(completed["spent"], 1);
    // A finished attempt can be revised. The new attempt stays closed.
    let edit = db.control(control(&completed, "pause", 101)).unwrap();
    let mut amend = control(&edit, "amend", 102);
    amend.hold = Some(format!("{:032x}", 101));
    amend.goal = Some("重新整理；补充清单".into());
    let revised = db.control(amend).unwrap();
    assert_eq!(revised["attempt"], 2);
    assert_eq!(
        db.control(control(&revised, "advance", 103)),
        Err(dispatch::HELD)
    );
}

#[test]
fn concurrent_receipt_and_rollback_are_atomic_across_writers() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, _) = enqueue(&mut db, 1);
    let peer = Store::open(&path.0, OWNER, false).unwrap();
    let c = command(&db, &d.space, &d.id, 10);
    let head = events::Head::read(&db.db, OWNER, &d.space).unwrap();
    db.db
        .execute_batch(
            "CREATE TEMP TRIGGER fault BEFORE INSERT ON main.dispatch_receipts
        BEGIN SELECT RAISE(ABORT,'fault'); END;",
        )
        .unwrap();
    assert_eq!(db.dispatch(true, c.clone(), false), Err(UNAVAILABLE));
    assert_eq!(events::Head::read(&db.db, OWNER, &d.space).unwrap(), head);
    assert!(peer.dispatch(true, c.clone(), true).unwrap().is_null());
    db.db.execute_batch("DROP TRIGGER temp.fault;").unwrap();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let run = |db: Store| {
        let b = barrier.clone();
        let key = c.clone();
        std::thread::spawn(move || {
            b.wait();
            db.dispatch(true, key, false).unwrap()
        })
    };
    let a = run(db);
    let b = run(peer);
    assert_eq!(a.join().unwrap(), b.join().unwrap());
    let db = Store::open(&path.0, OWNER, false).unwrap();
    assert_eq!(
        events::Head::read(&db.db, OWNER, &d.space)
            .unwrap()
            .unwrap()
            .head,
        head.unwrap().head + 1
    );
    assert_eq!(
        db.db
            .query_row(
                "SELECT count(*) FROM audit_logs WHERE event_type='dispatch.hold'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
    let stale = command(&db, &d.space, &d.id, 11);
    db.db
        .execute_batch("UPDATE submission_gates SET enabled=0,generation=generation+1;")
        .unwrap();
    assert!(db.dispatch(false, stale.clone(), false).is_err());
    db.db
        .execute_batch("UPDATE submission_gates SET enabled=1,generation=generation+1;")
        .unwrap();
    assert!(db.dispatch(false, stale, false).is_err());
    assert_eq!(
        db.dispatch_inspect(&d.space, &d.id).unwrap()["stage"],
        "paused"
    );
}

#[test]
fn editing_expiry_and_renewal_do_not_release_dispatch() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, queued) = enqueue(&mut db, 1);
    let hold = command(&db, &d.space, &d.id, 1);
    db.dispatch(true, hold.clone(), false).unwrap();
    let stale = command(&db, &d.space, &d.id, 2);
    let editing = db.control(control(&queued, "pause", 100)).unwrap();
    assert!(db.dispatch(false, stale.clone(), false).is_err());
    let mut resume = control(&editing, "resume", 101);
    resume.hold = Some(format!("{:032x}", 100));
    db.control(resume).unwrap();
    assert_eq!(
        db.dispatch_inspect(&d.space, &d.id).unwrap()["stage"],
        "paused"
    );
    assert_eq!(db.dispatch(false, stale, false), Err(STALE));
    let release = command(&db, &d.space, &d.id, 3);
    let tx = db.db.transaction().unwrap();
    tx.execute_batch(
        "CREATE TEMP TABLE expired AS SELECT * FROM approvals;
        DELETE FROM approvals;
        INSERT INTO approvals(owner_id,space_id,approval_id,execution_id,actor_id,request_hash,
          policy_revision,challenge_hash,created_at_ms,expires_at_ms)
        SELECT owner_id,space_id,approval_id,execution_id,actor_id,request_hash,
          policy_revision,challenge_hash,1,3 FROM expired;
        UPDATE approvals SET state='approved',decided_at_ms=2 WHERE state='pending';
        DROP TABLE expired;",
    )
    .unwrap();
    tx.commit().unwrap();
    assert!(db.dispatch(false, release, false).is_err());
    let expired = db.detail(&d.space, &d.id).unwrap();
    assert_eq!(expired["state"], "waiting_approval");
    let renewed = db.control(control(&expired, "renew", 102)).unwrap();
    assert_eq!(
        db.control(control(&renewed, "advance", 103)),
        Err(dispatch::HELD)
    );
    assert_eq!(
        db.dispatch_inspect(&d.space, &d.id).unwrap()["stage"],
        "paused"
    );
    // Revocation takes precedence over returning even a previously valid receipt.
    db.db
        .execute(
            "UPDATE messages SET deleted_at_ms=1 WHERE turn_id=? AND role='human'",
            [&d.id],
        )
        .unwrap();
    assert!(db.dispatch(true, hold, true).is_err());
}
