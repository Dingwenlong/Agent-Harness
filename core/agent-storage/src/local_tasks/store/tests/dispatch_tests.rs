use super::*;
use crate::local_tasks::authority::ExecutionAuthority;
use dispatch::{Command, DispatchFailure};

fn desktop(db: &mut Store) -> ExecutionAuthority {
    let a = ExecutionAuthority::desktop(&digest(&"c2-workspace"), OWNER).unwrap();
    db.bind_authority(a.clone());
    a
}

fn offer(db: &Store, hold: bool, c: &Command) -> dispatch::Prepared {
    let a = db.authority.as_ref().unwrap();
    db.prepare_dispatch(a.workspace(), a.registration(), hold, c.clone())
        .unwrap()
}

#[test]
fn two_prepared_decisions_commit_once_and_restart_receipt_is_registration_scoped() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, _) = enqueue(&mut db, 1);
    let a = desktop(&mut db);
    let c = command(&db, &d.space, &d.id, 31);
    assert_eq!(db.dispatch(true, c.clone(), false), Err(DENIED));
    let first = offer(&db, true, &c);
    let second = offer(&db, true, &c);
    let stale = offer(&db, true, &command(&db, &d.space, &d.id, 32));
    assert_eq!(first.command().operation_id, second.command().operation_id);
    assert_ne!(first.command().operation_id, c.operation_id);
    assert_eq!(
        first.scope_id(),
        dispatch::project_scope(a.workspace(), OWNER, &d.space, a.registration())
    );
    assert_ne!(
        first.scope_id(),
        dispatch::project_scope(a.workspace(), OWNER, &d.space, OTHER)
    );
    let fp = first.fingerprint().to_owned();
    assert!(db
        .dispatch_receipt(
            a.workspace(),
            a.registration(),
            &d.space,
            true,
            &c.operation_id,
            &fp
        )
        .unwrap()
        .is_null());
    let decision = db.commit_dispatch(first).unwrap();
    assert_eq!(decision["task_id"], d.id);
    assert_eq!(db.commit_dispatch(second).unwrap(), decision);
    assert_eq!(
        db.commit_dispatch(stale),
        Err(DispatchFailure::Rejected(STALE))
    );
    assert_eq!(offer(&db, true, &c).prior(), Some(&decision));
    assert_eq!(
        db.db
            .query_row(
                "SELECT count(*) FROM audit_logs WHERE event_type='dispatch.hold'",
                [],
                |r| r.get::<_, usize>(0)
            )
            .unwrap(),
        1
    );
    let mut changed = c.clone();
    changed.expected_revision += 1;
    assert!(matches!(
        db.prepare_dispatch(a.workspace(), a.registration(), true, changed),
        Err(CONFLICT)
    ));
    let release = offer(&db, false, &command(&db, &d.space, &d.id, 33));
    drop(db);
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    let caller = desktop(&mut db);
    assert_eq!(
        db.commit_dispatch(release),
        Err(DispatchFailure::Unknown(DENIED))
    );
    assert_eq!(
        db.dispatch_receipt(
            caller.workspace(),
            caller.registration(),
            &d.space,
            true,
            &c.operation_id,
            &fp
        )
        .unwrap(),
        decision
    );
    assert_eq!(
        db.dispatch_receipt(
            caller.workspace(),
            caller.registration(),
            &d.space,
            true,
            &c.operation_id,
            &digest(&"wrong")
        ),
        Err(CONFLICT)
    );
    assert!(db
        .dispatch_receipt(
            caller.workspace(),
            caller.registration(),
            &d.space,
            false,
            &c.operation_id,
            &fp
        )
        .unwrap()
        .is_null());
    let other = caller.connect(OTHER, 1, u64::MAX).unwrap();
    db.bind_authority(other);
    assert_eq!(
        db.dispatch_receipt(
            caller.workspace(),
            caller.registration(),
            &d.space,
            true,
            &c.operation_id,
            &fp
        ),
        Err(DENIED)
    );
    assert!(db
        .dispatch_receipt(
            caller.workspace(),
            OTHER,
            &d.space,
            true,
            &c.operation_id,
            &fp
        )
        .unwrap()
        .is_null());
}

#[test]
fn desktop_dispatch_rejection_requires_no_prior_receipt_and_no_commit_attempt() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, _) = enqueue(&mut db, 1);
    desktop(&mut db);
    let c = command(&db, &d.space, &d.id, 1);
    let first = offer(&db, true, &c);
    let competing = rusqlite::Connection::open(&path.0).unwrap();
    db.db.execute_batch("PRAGMA busy_timeout=20").unwrap();
    competing.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(matches!(
        db.commit_dispatch(first),
        Err(DispatchFailure::Rejected(_))
    ));
    competing.execute_batch("ROLLBACK").unwrap();
    db.db
        .execute_batch(
            "CREATE TEMP TRIGGER reject_write BEFORE INSERT ON main.dispatch_receipts
         BEGIN SELECT RAISE(ABORT,'write denied'); END;",
        )
        .unwrap();
    assert_eq!(
        db.commit_dispatch(offer(&db, true, &c)),
        Err(DispatchFailure::Rejected(UNAVAILABLE))
    );
    // The same database error, this time raised by COMMIT itself.
    db.db
        .execute_batch(
            "DROP TRIGGER temp.reject_write;
         CREATE TEMP TABLE deferred_check(id INTEGER PRIMARY KEY,
           parent INTEGER REFERENCES deferred_check(id) DEFERRABLE INITIALLY DEFERRED);
         CREATE TEMP TRIGGER reject_commit AFTER INSERT ON main.dispatch_receipts
         BEGIN INSERT INTO deferred_check VALUES(1,2); END;",
        )
        .unwrap();
    assert_eq!(
        db.commit_dispatch(offer(&db, true, &c)),
        Err(DispatchFailure::Unknown(UNAVAILABLE))
    );
    db.db
        .execute_batch("DROP TRIGGER temp.reject_commit;")
        .unwrap();
    let retry = offer(&db, true, &c);
    assert!(retry.prior().is_none());
    assert_eq!(db.commit_dispatch(retry).unwrap()["decided"], 2);
}

#[test]
fn lost_connection_before_gate_commit_rolls_back_receipt_gate_audit_and_events() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, _) = enqueue(&mut db, 1);
    let a = desktop(&mut db);
    let before = events::Head::read(&db.db, OWNER, &d.space).unwrap();
    let c = command(&db, &d.space, &d.id, 1);
    let ticket = offer(&db, true, &c);
    db.db
        .create_scalar_function(
            "close_caller",
            0,
            rusqlite::functions::FunctionFlags::SQLITE_UTF8
                | rusqlite::functions::FunctionFlags::SQLITE_INNOCUOUS,
            move |_| {
                a.disconnect();
                Ok(1i64)
            },
        )
        .unwrap();
    db.db
        .execute_batch(
            "CREATE TEMP TRIGGER close_caller AFTER INSERT ON main.dispatch_receipts
        BEGIN SELECT close_caller(); END;",
        )
        .unwrap();
    assert_eq!(
        db.commit_dispatch(ticket),
        Err(DispatchFailure::Rejected(
            crate::local_tasks::authority::RELEASED
        ))
    );
    assert_eq!(events::Head::read(&db.db, OWNER, &d.space).unwrap(), before);
    assert_eq!(
        db.db
            .query_row(
                "SELECT held,gate_revision,(SELECT count(*) FROM dispatch_receipts),
         (SELECT count(*) FROM audit_logs WHERE event_type='dispatch.hold') FROM dispatch_gates",
                [],
                |r| Ok((
                    r.get::<_, bool>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?
                ))
            )
            .unwrap(),
        (false, 1, 0, 0)
    );
}

// Reach dispatched via the real ledger and freeze the worker before its first claim.
fn interrupted(db: &mut Store, r1: bool) -> (Draft, String) {
    let mut d = draft();
    let g = sessions::head(&db.db, OWNER, &d.space, &d.session)
        .unwrap()
        .0;
    d.generation = db
        .write_session(writing(&d.space, &d.session, g, "", Some((&d.goal, false))))
        .unwrap()
        .as_i64();
    let prompt = criterion(&d).unwrap();
    let hash = record::preview_digest(OWNER, &d, &prompt, None);
    let a = desktop(db);
    let tx = db.db.unchecked_transaction().unwrap();
    sessions::pending(&tx, OWNER, &d).unwrap();
    record::prepare(&tx, OWNER, &d, &prompt, &hash, None).unwrap();
    outcomes::bind(&tx, OWNER, &d).unwrap();
    projections::consume(&tx, OWNER, &d).unwrap();
    if r1 {
        lifecycle::queue_r1(
            db.executors,
            &tx,
            OWNER,
            &d,
            &prompt,
            &hash,
            &digest(&"stable-request"),
        )
        .unwrap();
    } else {
        lifecycle::queue(db.executors, &tx, OWNER, &d, &prompt, &hash, 1, "").unwrap();
    }
    lifecycle::acquire_local(Some(&a), tx, OWNER, &d).unwrap();
    let row = db.detail(&d.space, &d.id).unwrap();
    let (start, ready) = std::sync::mpsc::channel();
    db.workers.ready = Some(ready);
    db.control_async(control(&row, "advance", 81)).unwrap();
    let c = command(db, &d.space, &d.id, 82);
    let hold = offer(db, true, &c);
    db.commit_dispatch(hold).unwrap();
    let healthy = offer(db, false, &command(db, &d.space, &d.id, 83));
    assert!(!healthy.restricted());
    let run = c.run_id;
    assert!(db.r1_unclaimed(&db.db, &d.space, &d.id, &run).is_err());
    drop(start);
    assert_eq!(db.workers.join(), Err(STALE));
    // Worker has gone, but the original execution lease still blocks the exception.
    assert!(db.dispatch_inspect(&d.space, &d.id).unwrap()["dispatch"].is_null());
    a.release_key(&lifecycle::local_key(&a, OWNER, &d, 1, &run));
    assert!(db.commit_dispatch(healthy).is_err());
    (d, run)
}

#[test]
fn task_center_tests_r1_release_only_changes_the_read_hint() {
    let path = checklist::tests::Managed::new();
    let mut store = Store::open(&path.0, OWNER, true).unwrap();
    let (d, run) = interrupted(&mut store, true);
    let stage = |db: &Store| {
        let current = db.center_reader().unwrap();
        let (p, w) = current
            .page(
                serde_json::from_value(json!({"space":d.space,
            "source":"all","mode":"all","group":"all","query":""}))
                .unwrap(),
            )
            .unwrap();
        current.verify(db).unwrap();
        assert!(w.is_none());
        assert_eq!(p["counts"]["attention"], 1);
        p["rows"][0]["stage"].clone()
    };
    assert_eq!(stage(&store), "paused");
    let c = command(&store, &d.space, &d.id, 84);
    let release = offer(&store, false, &c);
    store.commit_dispatch(release).unwrap();
    let before = store.db.total_changes();
    assert_eq!(stage(&store), "awaiting_takeover");
    assert_eq!(before, store.db.total_changes());
    assert!(!store.workers.occupied(&run));
    assert_eq!(store.detail(&d.space, &d.id).unwrap()["spent"], 1);
    store
        .db
        .execute(
            "UPDATE task_units SET state='running' WHERE execution_id=?",
            [run],
        )
        .unwrap();
    assert_eq!(stage(&store), "reconcile");
}

#[test]
fn r1_interrupted_release_does_not_resume_or_spend_and_uses_original_receipt() {
    let path = checklist::tests::Managed::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, run) = interrupted(&mut db, true);
    drop(db);
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    let a = desktop(&mut db);
    db.r1_unclaimed(&db.db, &d.space, &d.id, &run).unwrap();
    let v = db.dispatch_inspect(&d.space, &d.id).unwrap();
    assert_eq!(v["stage"], "paused");
    assert_eq!(v["dispatch"]["action"], "release");
    assert_eq!(
        db.console_snapshot(&d.space, console::all(), None).unwrap()["rows"][0]["stage"],
        "paused"
    );
    assert_eq!(
        db.execution_read(&d.space, &d.session, &d.id, None, false, false)
            .unwrap()
            .0["dispatch"],
        v["dispatch"]
    );
    let c = command(&db, &d.space, &d.id, 84);
    let t = offer(&db, false, &c);
    assert!(t.restricted());
    let saved = db.commit_dispatch(t).unwrap();
    assert_eq!(saved["held"], false);
    assert_eq!(saved["gate_revision"], 3);
    assert_eq!(offer(&db, false, &c).prior(), Some(&saved));
    let v = db.dispatch_inspect(&d.space, &d.id).unwrap();
    assert_eq!(v["stage"], "awaiting_takeover");
    assert_eq!(
        db.console_snapshot(&d.space, console::all(), None).unwrap()["rows"][0]["stage"],
        "awaiting_takeover"
    );
    assert_eq!(
        db.execution_read(&d.space, &d.session, &d.id, None, false, false)
            .unwrap()
            .0["stage"],
        "awaiting_takeover"
    );
    assert!(v["dispatch"].is_null());
    let row = db.detail(&d.space, &d.id).unwrap();
    assert_eq!(row["state"], "needs_review");
    assert_eq!(row["revision"], c.expected_revision);
    assert_eq!(row["spent"], 1);
    assert_eq!(row["units"][0]["state"], "queued");
    assert_eq!(row["runs"][0]["approval"], "consumed");
    assert_eq!(row["runs"][0]["state"], "dispatched");
    assert!(!db.workers.occupied(&run));
    assert!(
        !a.inspect(&lifecycle::local_key(&a, OWNER, &d, 1, &run))
            .unwrap()
            .1
    );
}

#[test]
fn r1_release_rechecks_units_and_control_epoch_and_never_accepts_p21_or_edit_holds() {
    for r1 in [false, true] {
        let path = checklist::tests::Managed::new();
        let mut db = Store::open(&path.0, OWNER, true).unwrap();
        let (d, run) = interrupted(&mut db, r1);
        if r1 {
            let c = command(&db, &d.space, &d.id, 85);
            let ticket = offer(&db, false, &c);
            let a = db.authority.as_ref().unwrap();
            let key = lifecycle::local_key(a, OWNER, &d, 1, &run);
            a.takeover(&key, ticket.control_epoch(), 1, 2, || Ok(()))
                .unwrap();
            a.release_key(&key);
            assert!(db.commit_dispatch(ticket).is_err());
            let ticket = offer(&db, false, &c);
            db.db
                .execute_batch("UPDATE tasks SET grant_json=json_set(grant_json,'$.hold','edit')")
                .unwrap();
            assert!(db.dispatch_inspect(&d.space, &d.id).unwrap()["dispatch"].is_null());
            db.db
                .execute_batch(
                    "UPDATE tasks SET grant_json=json_remove(grant_json,'$.hold');
                  UPDATE task_units SET input_hash=printf('%064d',0)",
                )
                .unwrap();
            assert!(db.commit_dispatch(ticket).is_err());
        }
        let v = db.dispatch_inspect(&d.space, &d.id).unwrap();
        assert!(v["dispatch"].is_null());
        assert_eq!(v["stage"], "reconcile");
        assert!(db
            .db
            .query_row("SELECT held FROM dispatch_gates", [], |r| r
                .get::<_, bool>(0))
            .unwrap());
    }
}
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
