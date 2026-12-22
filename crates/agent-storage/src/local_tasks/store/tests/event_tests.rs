use super::super::{
    console::all,
    events::{Head, Reader},
};
use super::*;

fn mark(db: &Connection, space: &str) -> Head {
    Head::read(db, OWNER, space).unwrap().unwrap()
}

#[test]
fn v6_upgrade_is_atomic_and_only_v8_installs_dispatch_controls() {
    let path = Temp::new();
    let mut db = Connection::open(&path.0).unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;PRAGMA recursive_triggers=ON;")
        .unwrap();
    initialize(&mut db, OWNER).unwrap();
    for ddl in [SESSIONS, LIFECYCLE, UNIFIED] {
        db.execute_batch(ddl).unwrap()
    }
    cloud::install(&db).unwrap();
    cloud::install_turns(&db).unwrap();
    let before = definition(&db).unwrap();
    let tx = db.transaction().unwrap();
    events::install(&tx).unwrap();
    assert!(!definition(&tx)
        .unwrap()
        .iter()
        .any(|(k, _)| k == "dispatch_gates" || k == "dispatch_receipts"));
    tx.rollback().unwrap();
    assert_eq!(before, definition(&db).unwrap());
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        6
    );
    drop(db);
    let upgraded = Store::open(&path.0, OWNER, false).unwrap();
    let fresh = Temp::new();
    let new = Store::open(&fresh.0, OWNER, true).unwrap();
    let schema = definition(&upgraded.db).unwrap();
    assert_eq!(schema, definition(&new.db).unwrap());
    assert!(schema
        .iter()
        .any(|(k, _)| matches!(k.as_str(), "dispatch_gates" | "dispatch_receipts")));
    assert_eq!(mark(&upgraded.db, &project_id(OWNER)).head, 0);
    upgraded
        .db
        .execute_batch("DROP TRIGGER console_task_units_UPDATE;")
        .unwrap();
    drop(upgraded);
    assert!(Store::open(&path.0, OWNER, false).is_err());
}

#[test]
fn unit_changes_cross_wal_only_on_commit_and_keyed_results_match_the_full_read() {
    let path = Temp::new();
    let mut store = Store::open(&path.0, OWNER, true).unwrap();
    let (d, _) = enqueue(&mut store, 1);
    store.create_space(OTHER, "隔离").unwrap();
    let (page, anchor) = store.console_watch(&d.space, all(), None).unwrap();
    let mut anchor = anchor.unwrap();
    let base = anchor.watch.mark.head;
    assert!(base > 0);
    let reader = Reader::open(&path.0).unwrap();
    assert_eq!(
        store.console_key_detail(&anchor, &d.id).unwrap(),
        store
            .console_detail(
                &d.space,
                all(),
                console::first(&store.console_snapshot(&d.space, all(), None).unwrap()),
                &d.id
            )
            .unwrap()
    );
    assert!(store.console_key_detail(&anchor, OTHER).is_err());
    let mut writer = Connection::open(&path.0).unwrap();
    writer
        .execute_batch(
            "PRAGMA foreign_keys=ON;PRAGMA recursive_triggers=ON;PRAGMA trusted_schema=OFF;",
        )
        .unwrap();
    dispatch::writer(&writer).unwrap();
    let other = mark(&writer, OTHER);
    let write = "UPDATE task_units SET state='running',used=max_calls WHERE ordinal=1";
    let tx = writer.transaction().unwrap();
    assert_eq!(tx.execute(write, []).unwrap(), 1);
    assert_eq!(mark(&tx, &d.space).head, base + 1);
    assert!(reader.poll(&anchor.watch, base).unwrap().is_empty());
    tx.rollback().unwrap();
    assert_eq!(mark(&writer, &d.space).head, base);
    writer.execute(write, []).unwrap();
    let changes = reader.poll(&anchor.watch, base).unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].id, d.id);
    assert_eq!(mark(&writer, OTHER), other);
    assert_eq!(
        store.console_key_detail(&anchor, &d.id),
        Err("ERR_CONSOLE_STALE")
    );
    let delta = store.console_changes(&mut anchor, base).unwrap();
    let full = store.console_watch(&d.space, all(), None).unwrap().0;
    assert_ne!(page["snapshot"], delta["snapshot"]);
    assert_eq!(delta["rows"], full["rows"]);
    assert_eq!(delta["snapshot"], full["snapshot"]);
    assert!(store.console_changes(&mut anchor, base).is_err());
    assert_eq!(
        store.console_key_detail(&anchor, &d.id).unwrap()["steps"][0]["state"],
        "running"
    );
    assert_eq!(mark(&writer, &d.space).head, base + 1);
    writer
        .execute(
            "UPDATE submission_gates SET generation=generation+1,enabled=0 WHERE space_id=?",
            [&d.space],
        )
        .unwrap();
    assert!(reader.poll(&anchor.watch, base + 1).is_err());
    assert!(store.console_key_detail(&anchor, &d.id).is_err());
}

#[test]
fn a_new_worker_requires_a_fresh_watch_even_while_the_group_stays_active() {
    let path = Temp::new();
    let mut store = Store::open(&path.0, OWNER, true).unwrap();
    let (d, queued) = enqueue(&mut store, 1);
    let (page, old) = store.console_watch(&d.space, all(), None).unwrap();
    let mut old = old.unwrap();
    let head = old.watch.mark.head;
    assert_eq!(page["rows"][0]["stage"], "queued");
    let (start, ready) = std::sync::mpsc::channel();
    store.workers.ready = Some(ready);
    store
        .control_async(control(&queued, "advance", 508))
        .unwrap();
    let reader = Reader::open(&path.0).unwrap();
    assert!(!reader.poll(&old.watch, head).unwrap().is_empty());
    assert_eq!(
        store.console_changes(&mut old, head),
        Err("ERR_CONSOLE_STALE")
    );
    assert_eq!(old.watch.mark.head, head);
    let (running, fresh) = store.console_watch(&d.space, all(), None).unwrap();
    let mut fresh = fresh.unwrap();
    let live_head = fresh.watch.mark.head;
    assert_eq!(page["counts"], running["counts"]);
    assert_eq!(running["rows"][0]["stage"], "running");
    assert_eq!(
        store.console_changes(&mut fresh, live_head).unwrap()["rows"],
        json!([])
    );
    // Abandon the worker before it can write a receipt. Only the captured
    // lifetime can invalidate this snapshot, since the WAL head won't move.
    drop(start);
    assert_eq!(store.workers.join(), Err(STALE));
    assert_eq!(mark(&store.db, &d.space), fresh.watch.mark);
    assert_eq!(
        reader.poll(&fresh.watch, live_head).err(),
        Some("ERR_CONSOLE_STALE")
    );
    assert_eq!(
        store.console_watch(&d.space, all(), None).unwrap().0["rows"][0]["stage"],
        "reconcile"
    );
}

#[test]
fn an_untracked_plan_invalidates_an_otherwise_current_page() {
    let path = Temp::new();
    let mut store = Store::open(&path.0, OWNER, true).unwrap();
    let home = project_id(OWNER);
    let saved = store.save_plan(copy(CHECKLIST)).unwrap();
    let id = saved["id"].as_str().unwrap();
    store.loop_source(&home, id).unwrap();
    store.loop_start(&home, id, vec![]).unwrap();
    // Isolate the in-memory ownership transition from the initial INSERT.
    let plan = store.active.take().unwrap();
    let mut old = store.console_watch(&home, all(), None).unwrap().1.unwrap();
    let head = old.watch.mark.head;
    store.active = Some(plan);
    assert_eq!(
        store.console_changes(&mut old, head),
        Err("ERR_CONSOLE_STALE")
    );
    let mut fresh = store.console_watch(&home, all(), None).unwrap().1.unwrap();
    assert_eq!(fresh.watch.mark.head, head);
    assert!(store.console_changes(&mut fresh, head).is_ok());
}

#[test]
fn a_live_worker_is_observed_only_until_its_owning_lease_exits() {
    let path = Temp::new();
    let mut store = Store::open(&path.0, OWNER, true).unwrap();
    let (d, queued) = enqueue(&mut store, 1);
    let (start, ready) = std::sync::mpsc::channel();
    store.workers.ready = Some(ready);
    store
        .control_async(control(&queued, "advance", 507))
        .unwrap();
    let reader = Reader::open(&path.0).unwrap();
    let (page, a) = store.console_watch(&d.space, all(), None).unwrap();
    let anchor = a.unwrap();
    assert_eq!(page["rows"][0]["stage"], "running");
    assert!(store.console_key_detail(&anchor, &d.id).unwrap()["steps"].is_array());
    let (_, inline) = store
        .execution_read(&d.space, &d.session, &d.id, None, false, true)
        .unwrap();
    let inline = inline.unwrap();
    assert_eq!(inline.mark, anchor.watch.mark);
    assert!(reader.poll(&inline, inline.mark.head).unwrap().is_empty());
    start.send(()).unwrap();
    store.workers.join().unwrap();
    for w in [&inline, &anchor.watch] {
        assert_eq!(reader.poll(w, w.mark.head).err(), Some("ERR_CONSOLE_STALE"));
    }
    let (done, new) = store.console_watch(&d.space, all(), None).unwrap();
    assert_eq!(done["rows"][0]["stage"], "acceptance");
    assert_eq!(
        store.console_key_detail(&new.unwrap(), &d.id).unwrap(),
        store
            .console_detail(
                &d.space,
                all(),
                console::first(&store.console_snapshot(&d.space, all(), None).unwrap()),
                &d.id
            )
            .unwrap()
    );
}

#[test]
fn only_the_exact_preview_approval_pair_can_be_upgraded_in_place() {
    let path = Temp::new();
    let store = dispatch_tests::seven(&path);
    let space = project_id(OWNER);
    let head = mark(&store, &space);
    let current = definition(&store).unwrap();
    events::preview_edges(&store);
    let preview = definition(&store).unwrap();
    assert_ne!(current, preview);
    drop(store);
    assert!(Store::open(&path.0, OTHER, false).is_err());
    assert_eq!(
        definition(&Connection::open(&path.0).unwrap()).unwrap(),
        preview
    );
    let upgraded = Store::open(&path.0, OWNER, false).unwrap();
    let fresh = Temp::new();
    assert_eq!(
        definition(&upgraded.db).unwrap(),
        definition(&Store::open(&fresh.0, OWNER, true).unwrap().db).unwrap()
    );
    assert_eq!(mark(&upgraded.db, &space), head);
    assert_eq!(
        upgraded.console_watch(&space, all(), None).unwrap().0["counts"]["active"],
        0
    );
    events::preview_edges(&upgraded.db);
    upgraded
        .db
        .execute_batch("DROP TRIGGER console_approvals_INSERT")
        .unwrap();
    let malformed = definition(&upgraded.db).unwrap();
    drop(upgraded);
    assert!(Store::open(&path.0, OWNER, false).is_err());
    assert_eq!(
        definition(&Connection::open(&path.0).unwrap()).unwrap(),
        malformed
    );
}

#[test]
fn approval_deadline_invalidates_the_page_without_a_write_or_an_event() {
    let path = Temp::new();
    let mut store = Store::open(&path.0, OWNER, true).unwrap();
    let (d, _) = enqueue(&mut store, 1);
    let mut old = store
        .console_watch(&d.space, all(), None)
        .unwrap()
        .1
        .unwrap();
    let base = old.watch.mark.clone();
    let tx = store.db.transaction().unwrap();
    tx.execute_batch("CREATE TEMP TABLE fixture AS SELECT * FROM approvals WHERE state='approved';
        DELETE FROM approvals WHERE state='approved';
        INSERT INTO approvals(owner_id,space_id,approval_id,execution_id,actor_id,request_hash,
            policy_revision,challenge_hash,created_at_ms,expires_at_ms)
          SELECT owner_id,space_id,approval_id,execution_id,actor_id,request_hash,
            policy_revision,challenge_hash,1,CAST(unixepoch('subsec')*1000 AS INTEGER)+1000 FROM fixture;
        UPDATE approvals SET state='approved', decided_at_ms=2 WHERE state='pending';
        DROP TABLE fixture;").unwrap();
    tx.commit().unwrap();
    let after = mark(&store.db, &d.space);
    assert_eq!(after.epoch, base.epoch + 2);
    let classes: String = store
        .db
        .query_row(
            "SELECT group_concat(class,',' ORDER BY seq) FROM console_changes
        WHERE owner_id=? AND space_id=? AND seq>?",
            params![OWNER, d.space, base.head],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(classes, "reset,reset,attention");
    assert_eq!(
        store.console_changes(&mut old, base.head),
        Err("ERR_CONSOLE_STALE")
    );
    let (page, a) = store.console_watch(&d.space, all(), None).unwrap();
    let anchor = a.unwrap();
    let w = &anchor.watch;
    let reader = Reader::open(&path.0).unwrap();
    assert_eq!(page["rows"][0]["stage"], "queued");
    let deadline: i64 = store
        .db
        .query_row("SELECT expires_at_ms FROM approvals", [], |r| r.get(0))
        .unwrap();
    assert_eq!(deadline, w.deadline);
    assert!(reader.poll(w, w.mark.head).unwrap().is_empty());
    std::thread::sleep(std::time::Duration::from_millis(1020));
    assert_eq!(reader.poll(w, w.mark.head).err(), Some("ERR_CONSOLE_STALE"));
    assert_eq!(
        store.console_key_detail(&anchor, &d.id),
        Err("ERR_CONSOLE_STALE")
    );
    let fresh = store.console_watch(&d.space, all(), None).unwrap();
    assert_eq!(fresh.0["rows"][0]["stage"], "approval");
    assert_eq!(fresh.1.unwrap().watch.mark, w.mark);
    assert_ne!(page["snapshot"], fresh.0["snapshot"]);
}

#[test]
fn gaps_expiry_retention_and_inconsistent_persistent_prefix_fail_closed() {
    let path = Temp::new();
    let mut store = Store::open(&path.0, OWNER, true).unwrap();
    let (d, _) = enqueue(&mut store, 1);
    let (_, a) = store.console_watch(&d.space, all(), None).unwrap();
    let mut w = a.unwrap().watch;
    let reader = Reader::open(&path.0).unwrap();
    let h = w.mark.head;
    let deadline = w.deadline;
    w.deadline = 0;
    assert!(reader.poll(&w, h).is_err());
    w.deadline = deadline;
    let tx = store.db.transaction().unwrap();
    {
        let mut update = tx.prepare("UPDATE task_units SET used=used").unwrap();
        for _ in 0..10001 {
            update.execute([]).unwrap();
        }
    }
    tx.commit().unwrap();
    let latest = mark(&store.db, &d.space);
    assert_eq!((latest.head, latest.floor), (h + 10001, h + 1));
    assert!(reader.poll(&w, h).is_err());
    assert_eq!(
        store
            .db
            .query_row("SELECT count(*) FROM console_changes", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        10000
    );
    let newer = store
        .console_watch(&d.space, all(), None)
        .unwrap()
        .1
        .unwrap();
    store.db.execute_batch("UPDATE task_units SET used=used; DELETE FROM console_changes WHERE seq=(SELECT max(seq) FROM console_changes);").unwrap();
    assert!(reader.poll(&newer.watch, latest.head).is_err());
    drop(store);
    assert!(Store::open(&path.0, OWNER, false).is_err());
}
