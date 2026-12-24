use super::*;

#[test]
fn conversation_execution_is_exact_read_only_and_distinguishes_acceptance() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, queued) = enqueue(&mut db, 1);
    let (other, _) = enqueue(&mut db, 2);
    let read =
        |db: &Store, records| db.execution(&d.space, &d.session, &d.id, Some((1, 1)), records);
    assert_eq!(
        db.execution(&d.space, &d.session, &other.id, Some((1, 1)), false),
        Err(DENIED)
    );
    assert!(db
        .execution(&d.space, &d.session, &d.id, Some((1, 2)), true)
        .is_err());
    assert!(db.execution(&d.space, OTHER, &d.id, None, true).is_err());
    let initial = read(&db, false).unwrap();
    assert_eq!(initial["stage"], "queued");
    assert_eq!(initial["attempts"], json!([]));
    let done = db.control(control(&queued, "advance", 100)).unwrap();
    let writes = db.db.total_changes();
    let view = read(&db, true).unwrap();
    assert_eq!(view["stage"], "acceptance");
    assert_eq!(view["attempts"][0]["state"], "completed");
    assert_eq!(view["attempts"][0]["result"], true);
    assert!(!view.to_string().contains(&d.goal));
    assert_eq!(read(&db, true).unwrap(), view);
    assert_eq!(db.db.total_changes(), writes);
    db.review(
        &d.space,
        &d.id,
        done["revision"].as_i64().unwrap(),
        done["hash"].as_str().unwrap(),
        true,
    )
    .unwrap();
    assert_eq!(read(&db, false).unwrap()["outcome"], "accepted");
}

#[test]
fn conversation_excerpt_requires_current_readable_utf16_range() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let space = project_id(OWNER);
    let body = "短句🙂\n短句";
    db.write_session(writing(&space, OTHER, 0, "", Some((body, false))))
        .unwrap();
    let range = |start: usize, end: usize, digest: Value| {
        serde_json::from_value(json!({
        "session":OTHER,"position":1,"version":1,"role":"user","start":start,"end":end,"digest":digest
    })).unwrap()
    };
    let ranges = [
        range(0, 2, Value::Null),
        range(5, 7, Value::Null),
        range(2, 3, Value::Null),
        range(2, 6, Value::Null),
    ];
    let view = db.excerpts(&space, OTHER, &ranges).unwrap();
    assert_eq!(view[0]["text"], "短句");
    assert_eq!(view[1]["text"], "短句");
    assert_ne!(view[0]["digest"], view[1]["digest"]);
    assert!(view[2].is_null());
    assert_eq!(view[3]["text"], "🙂\n短");
    assert_eq!(
        db.excerpts(&space, OTHER, &[range(5, 7, view[0]["digest"].clone())])
            .unwrap(),
        json!([null])
    );
    assert!(db.excerpts(TASK, OTHER, &ranges).is_err());
    db.write_session(writing(&space, OTHER, 1, "", Some((body, true))))
        .unwrap();
    assert_eq!(
        db.excerpts(&space, OTHER, &ranges).unwrap(),
        json!([null, null, null, null])
    );
    db.archive(&space, OTHER, 2, true).unwrap();
    assert!(db.excerpts(&space, OTHER, &ranges).is_err());
}
