use super::*;
use std::path::PathBuf;

const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let mut bytes = [0; 16];
        getrandom::getrandom(&mut bytes).unwrap();
        Self(std::env::temp_dir().join(format!("memory-{}.sqlite3", sha256(&bytes))))
    }
    fn open(&self) -> Store {
        Store::open(&self.0, OWNER, true).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let mut file = self.0.as_os_str().to_owned();
            file.push(suffix);
            let _ = std::fs::remove_file(file);
        }
    }
}

fn keys() -> (String, String) {
    let space = project_id(OWNER);
    let sid = session(OWNER, &space);
    (space, sid)
}
fn run(store: &mut Store, cmd: Value) -> Result<Value> {
    let (space, sid) = keys();
    handle(&mut store.db, OWNER, &space, &sid, cmd)
}
fn snapshot(store: &mut Store) -> Value {
    run(store, json!({"action":"context"})).unwrap()
}
fn review(store: &mut Store, number: u32, accept: bool) -> String {
    let (space, session) = keys();
    let id = format!("{number:032x}");
    let d:Draft=serde_json::from_value(json!({"id":id,"space":space,"session":session,"revision":1,
        "mode":"work","action":"checklist","goal":format!("机密项目 {number}；确认备货"),"sources":[]})).unwrap();
    let preview = store.preview(&d).unwrap();
    let row = store
        .submit(&d, preview["digest"].as_str().unwrap())
        .unwrap();
    let hash = row["hash"].as_str().unwrap();
    store.review(&space, &id, 1, hash, accept).unwrap();
    store.review(&space, &id, 1, hash, accept).unwrap();
    id
}

#[test]
fn independent_roots_promote_undo_blocks_revival_after_restart() {
    let path = Temp::new();
    let mut store = path.open();
    let first = snapshot(&mut store);
    assert_eq!(first["mode"], "hybrid");
    assert_eq!(first["items"], json!([]));
    assert_eq!(
        run(
            &mut store,
            json!({"action":"context","cache":first["cache"]})
        )
        .unwrap()["delta"],
        Value::Null
    );
    review(&mut store, 1, true);
    review(&mut store, 2, false);
    let state = snapshot(&mut store);
    assert_eq!(state["items"], json!([]));
    assert!(state["summary"].as_str().unwrap().contains("通过 1 项"));
    assert!(!state.to_string().contains("机密项目"));
    review(&mut store, 3, true);
    let promoted = run(
        &mut store,
        json!({"action":"context","cache":state["cache"]}),
    )
    .unwrap();
    assert_eq!(promoted["changed"], true);
    assert_eq!(promoted["items"][0]["count"], 2);
    assert_eq!(promoted["items"][0]["origin"], INFERRED);
    assert_eq!(promoted["local"], json!([Preference::List.label()]));
    assert_eq!(promoted["remote"], json!([]));
    let id = &promoted["items"][0]["id"];
    let undo = json!({"action":"undo","id":id,"revision":promoted["revision"]});
    let blocked = run(&mut store, undo.clone()).unwrap();
    assert_eq!(run(&mut store, undo), Err(REVISION));
    assert_eq!(blocked["items"][0]["state"], "suppressed");
    assert_eq!(blocked["local"], json!([]));
    drop(store);
    let mut store = path.open();
    review(&mut store, 4, true);
    let state = snapshot(&mut store);
    assert_eq!(state["items"][0]["state"], "suppressed");
    assert_eq!(state["local"], json!([]));
    assert_eq!(
        run(&mut store, json!({"action":"search","query":"清单"})).unwrap()["items"],
        json!([])
    );
    let restored = run(
        &mut store,
        json!({"action":"restore","id":id,"revision":state["revision"]}),
    )
    .unwrap();
    assert_eq!(restored["local"], json!([Preference::List.label()]));
    assert_eq!(restored["remote"], json!([]));
}

#[test]
fn explicit_slot_and_cloud_consent_pin_and_revocation() {
    let path = Temp::new();
    let mut store = path.open();
    let (space, sid) = keys();
    let first = snapshot(&mut store);
    let set = json!({"action":"set","value":"report","remote":true,"revision":first["revision"]});
    assert_eq!(run(&mut store, set.clone()), Err(DENIED));
    let permit = cloud::permit(&store.db, OWNER, &space, &sid).unwrap();
    cloud::grant(&mut store.db, OWNER, &space, &sid, &permit).unwrap();
    let explicit = run(&mut store, set).unwrap();
    assert_eq!(explicit["remoteAllowed"], true);
    assert_eq!(explicit["remote"], json!([Preference::Report.label()]));
    let deep = run(
        &mut store,
        json!({"action":"mode","mode":"deep_dialectic","revision":explicit["revision"]}),
    )
    .unwrap();
    assert_eq!(deep["mode"], "deep_dialectic");
    review(&mut store, 1, true);
    review(&mut store, 2, true);
    let state = snapshot(&mut store);
    assert_eq!(state["items"].as_array().unwrap().len(), 1);
    assert!(state["summary"].as_str().unwrap().contains("2 项支持"));
    assert_eq!(state["items"][0]["origin"], EXPLICIT);
    assert_eq!(state["local"], json!([Preference::Report.label()]));
    assert_eq!(
        remote(&store.db, OWNER, &space, &sid).unwrap(),
        vec![Preference::Report.label()]
    );
    store
        .db
        .execute(
            "DELETE FROM model_access WHERE owner_id=? AND space_id=? AND session_id=?",
            [OWNER, &space, &sid],
        )
        .unwrap();
    assert!(remote(&store.db, OWNER, &space, &sid).unwrap().is_empty());
    let next = run(
        &mut store,
        json!({"action":"context","cache":state["cache"]}),
    )
    .unwrap();
    assert_eq!(next["changed"], true);
    assert_eq!(next["remote"], json!([]));
    assert_eq!(next["remoteAllowed"], false);
    assert_eq!(next["local"], state["local"]);
    assert_eq!(
        handle(
            &mut store.db,
            OTHER,
            &space,
            &sid,
            json!({"action":"context"})
        ),
        Err(DENIED)
    );
    assert_eq!(
        handle(
            &mut store.db,
            OWNER,
            &space,
            OTHER,
            json!({"action":"context"})
        ),
        Err(DENIED)
    );
    assert_eq!(
        run(
            &mut store,
            json!({"action":"set","value":"free text","remote":false,"revision":next["revision"]})
        ),
        Err(INVALID)
    );
    assert_eq!(
        run(&mut store, json!({"action":"context","sid":OTHER})),
        Err(INVALID)
    );
    assert_eq!(
        run(&mut store, json!({"action":"search","query":"","limit":51})),
        Err(INVALID)
    );
}

#[test]
fn correction_replaces_same_root_without_fabricating_acceptance() {
    let path = Temp::new();
    let mut store = path.open();
    let task = review(&mut store, 1, true);
    let first = snapshot(&mut store);
    let vote = run(
        &mut store,
        json!({"action":"feedback","task":task,"positive":true,"revision":first["revision"]}),
    )
    .unwrap();
    assert_eq!(vote["items"], json!([]));
    let duplicate = run(
        &mut store,
        json!({"action":"feedback","task":task,"positive":true,"revision":vote["revision"]}),
    )
    .unwrap();
    assert_eq!(duplicate["revision"], vote["revision"]);
    review(&mut store, 2, true);
    let rejected = review(&mut store, 3, false);
    let state = snapshot(&mut store);
    assert_eq!(
        run(
            &mut store,
            json!({"action":"feedback","task":rejected,"positive":true,"revision":state["revision"]})
        ),
        Err(DENIED)
    );
    let negative = run(
        &mut store,
        json!({"action":"feedback","task":task,"positive":false,"revision":state["revision"]}),
    )
    .unwrap();
    assert_eq!(negative["items"][0]["quality"], "quarantined");
    assert_eq!(negative["local"], json!([]));
    assert_eq!(
        run(
            &mut store,
            json!({"action":"restore","id":negative["items"][0]["id"],"revision":negative["revision"]})
        ),
        Err(DENIED)
    );
    assert_eq!(
        store
            .db
            .query_row("SELECT count(*) FROM memories_fts", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn exact_idle_thresholds() {
    for (days, expected) in [
        (89, "active"),
        (90, "downranked"),
        (179, "downranked"),
        (180, "quarantined"),
    ] {
        assert_eq!(idle_quality(days * 86_400_000, 0), expected);
    }
}

#[test]
fn local_context_rechecks_receipts_without_writing_or_crossing_sessions() {
    let path = Temp::new();
    let mut store = path.open();
    let (space, sid) = keys();
    let task = review(&mut store, 1, true);
    review(&mut store, 2, true);
    let state = snapshot(&mut store);
    let write = serde_json::from_value(json!({"space":space,"id":OTHER,"generation":0,
            "goal":"另一会话","model":"auto","kind":"","sources":[]}))
    .unwrap();
    store.write_session(write).unwrap();
    let tx = store.db.transaction().unwrap();
    let before = tx.total_changes();
    assert_eq!(
        local(&tx, OWNER, &space, &sid).unwrap(),
        vec![Preference::List.label()]
    );
    assert!(local(&tx, OWNER, &space, OTHER).unwrap().is_empty());
    assert_eq!(tx.total_changes(), before);
    tx.execute(
        "UPDATE messages SET deleted_at_ms=1 WHERE turn_id=? AND role='assistant'",
        [&task],
    )
    .unwrap();
    assert!(local(&tx, OWNER, &space, &sid).unwrap().is_empty());
    tx.commit().unwrap();
    let revised = run(
        &mut store,
        json!({"action":"context","cache":state["cache"]}),
    )
    .unwrap();
    assert_eq!(revised["changed"], true);
    assert_eq!(revised["items"][0]["quality"], "quarantined");
    let generation = sessions::head(&store.db, OWNER, &space, &sid).unwrap().0;
    store.archive(&space, &sid, generation, true).unwrap();
    assert!(local(&store.db, OWNER, &space, &sid).unwrap().is_empty());
    assert_eq!(
        run(
            &mut store,
            json!({"action":"context","cache":revised["cache"]})
        ),
        Err(DENIED)
    );
}
