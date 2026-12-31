use super::*;

#[test]
fn first_used_citation_retires_live_anchors_but_omissions_do_not() {
    let profile = Profile::new();
    let (mut db, mut studio, mut d) = profile.open();
    upgrade(&mut db);
    let body = "固定版本复核。";
    let source = note(&mut studio, body, None);
    let atom = propose(&mut studio, &d.space, body, source);
    let seal = approve(&mut studio, &atom);
    d.knowledge = vec![format!("optional:{seal}")];
    let optional = queue(&mut db, &d);
    resize(&mut db, &d, 1, 0).unwrap();
    let omitted = db.control(control(&optional, "advance", 1)).unwrap();
    assert_eq!(
        omitted["routing"]["knowledgePolicy"][0]["status"],
        "capacity"
    );
    resize(&mut db, &d, 2, 8000).unwrap();

    let mut fixed = fork(&mut db, &d, 1);
    fixed.knowledge = vec![format!("fixed:{seal}")];
    let task = queue(&mut db, &fixed);
    let mut pending = fork(&mut db, &d, 2);
    pending.knowledge.clear();
    queue(&mut db, &pending);
    let observe = |db: &Store| {
        db.execution_read(&d.space, &pending.session, &pending.id, None, false, true)
            .unwrap()
            .1
    };
    let (before, anchor) = db.console_watch(&d.space, console::all(), None).unwrap();
    assert_eq!(before["counts"]["all"], 3);
    let mut anchor = anchor.unwrap();
    let execution = observe(&db).unwrap();
    let head = anchor.watch.mark.head;
    let reader = events::Reader::open(&profile.0.join("project-tasks/tasks.sqlite3")).unwrap();
    assert!(reader.poll(&anchor.watch, head).unwrap().is_empty());
    db.console_key_detail(&anchor, &fixed.id).unwrap();

    db.control(control(&task, "advance", 2)).unwrap();
    assert!(reader.poll(&anchor.watch, head).is_err());
    assert!(reader.poll(&execution, execution.mark.head).is_err());
    assert!(db.console_key_detail(&anchor, &fixed.id).is_err());
    assert!(db.console_changes(&mut anchor, head).is_err());
    assert!(observe(&db).is_none());
    let (page, live) = db.console_watch(&d.space, console::all(), None).unwrap();
    assert!(live.is_none());
    assert_eq!(page["counts"]["all"], 3);
    db.console_detail(&d.space, console::all(), console::first(&page), &fixed.id)
        .unwrap();

    // A Studio-only retirement changes neither the task head nor the receipts.
    retire(&mut studio, &atom);
    assert!(db
        .console_detail(&d.space, console::all(), console::first(&page), &fixed.id)
        .is_err());
    let after = db.console_snapshot(&d.space, console::all(), None).unwrap();
    assert_eq!(after["counts"]["all"], 2);
    assert_ne!(after["snapshot"], page["snapshot"]);
    db.console_detail(&d.space, console::all(), console::first(&after), &d.id)
        .unwrap();
}
