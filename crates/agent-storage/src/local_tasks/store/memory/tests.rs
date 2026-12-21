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
    review_goal(
        store,
        number,
        accept,
        &format!("机密项目 {number}；确认备货"),
    )
}
fn review_goal(store: &mut Store, number: u32, accept: bool, goal: &str) -> String {
    let (space, session) = keys();
    let id = format!("{number:032x}");
    let d: Draft =
        serde_json::from_value(json!({"id":id,"space":space,"session":session,"revision":1,
        "mode":"work","action":"checklist","goal":goal,"sources":[]}))
        .unwrap();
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

fn change(store: &mut Store, mut command: Value) -> Result<Value> {
    command["revision"] = snapshot(store)["revision"].clone();
    run(store, command)
}
#[test]
fn repeated_instructions_from_accepted_goals_stay_local_and_lose_support_with_the_source() {
    let path = Temp::new();
    let mut db = path.open();
    let (space, sid) = keys();
    let first = review_goal(&mut db, 1, true, "核对出货；以后按时区标注交付时间。");
    review_goal(&mut db, 2, false, "核对订货；以后按时区标注交付时间。");
    assert!(!snapshot(&mut db)["local"].to_string().contains("按时区"));
    review_goal(&mut db, 3, true, "核对入库；下次请按时区标注交付时间");
    let active = snapshot(&mut db);
    assert!(active["local"].to_string().contains("按时区标注交付时间"));
    assert_eq!(active["remote"], json!([]));
    assert_eq!(active["prompts"], json!({}));
    db.db
        .execute(
            "UPDATE messages SET deleted_at_ms=1 WHERE turn_id=? AND role='assistant'",
            [first],
        )
        .unwrap();
    assert!(!local(&db.db, OWNER, &space, &sid)
        .unwrap()
        .join("")
        .contains("按时区"));
    assert!(!snapshot(&mut db)["local"].to_string().contains("按时区"));
}
#[test]
fn corrections_are_root_bound_and_cannot_overwrite_a_note() {
    let path = Temp::new();
    let mut db = path.open();
    let task = review(&mut db, 1, true);
    let second = review(&mut db, 2, true);
    let rejected = review(&mut db, 3, false);
    let correction = |id: &str, text: &str| json!({"action":"correct","task":id,"text":text});
    for _ in 0..2 {
        let v = change(&mut db, correction(&task, "下次先列风险，再给时间表。")).unwrap();
        assert!(!v["local"].to_string().contains("先列风险"));
    }
    assert_eq!(
        change(&mut db, correction(&rejected, "先列风险，再给时间表")),
        Err(DENIED)
    );
    let learned = change(&mut db, correction(&second, "请先列风险，再给时间表")).unwrap();
    let note = learned["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["value"] == "instruction")
        .unwrap();
    assert_eq!(note["origin"], INFERRED);
    assert_eq!(note["count"], 2);
    assert_eq!(learned["prompts"]["preference"], Value::Null);
    let lost = change(&mut db, correction(&second, "")).unwrap();
    assert!(!lost["local"].to_string().contains("先列风险"));
    change(&mut db, correction(&second, "先列风险，再给时间表")).unwrap();
    change(&mut db, json!({"action":"undo","id":note["id"]})).unwrap();
    let muted = change(&mut db, correction(&second, "先列风险，再给时间表")).unwrap();
    assert!(!muted["local"].to_string().contains("先列风险"));
    let label = "根据客户行业补充风险提示";
    change(&mut db, json!({"action":"note","text":label})).unwrap();
    let after = change(&mut db, correction(&second, "先列风险，再给时间表")).unwrap();
    assert!(after["local"].to_string().contains(label));
    assert!(!after["local"].to_string().contains("先列风险"));
    assert!(after["remote"].as_array().unwrap().is_empty());
}

#[test]
fn prompt_requires_a_new_grant_after_edits_undo_replacement_or_reauthorization() {
    let path = Temp::new();
    let mut db = path.open();
    let (space, sid) = keys();
    let permit = cloud::permit(&db.db, OWNER, &space, &sid).unwrap();
    let local = "预先核对保密预算和业务代码";
    let state = change(&mut db, json!({"action":"note","text":local})).unwrap();
    let source = &state["prompts"]["preference"]["source"];
    let draft = |text: &str| json!({"action":"draft_prompt","text":text,"target":"preference","source":source});
    let approve = |state: &Value| json!({"action":"approve_prompt","target":"preference","draft":state["prompts"]["preference"]["id"]});
    for invalid in [
        local,
        "预先核对保密预算 和业务代码！",
        "sk-private-key",
        "查看 https://example.org",
        "隔离\n输入",
    ] {
        assert_eq!(change(&mut db, draft(invalid)), Err("ERR_PROMPT_UNSAFE"));
    }
    let text = "交付前核对货币单位";
    let pending = change(&mut db, draft(text)).unwrap();
    assert_eq!(change(&mut db, approve(&pending)), Err(DENIED));
    cloud::grant(&mut db.db, OWNER, &space, &sid, &permit).unwrap();
    assert_eq!(change(&mut db, approve(&pending)), Err(REVISION));
    let proposal = snapshot(&mut db);
    assert_eq!(proposal["remote"], json!([]));
    let approved = change(&mut db, approve(&proposal)).unwrap();
    assert_eq!(approved["remote"], json!(["偏好：交付前核对货币单位"]));
    let send = |db: &Store| remote_projection(&db.db, OWNER, &space, &sid).unwrap();
    let original = send(&db);
    assert_eq!(original.0, vec!["偏好：交付前核对货币单位"]);
    assert!(!original.0.join("").contains(local));
    let next = change(&mut db, draft("先说明计量单位，再给出金额")).unwrap();
    assert!(send(&db).0.is_empty());
    assert_eq!(change(&mut db, approve(&proposal)), Err(REVISION));
    change(&mut db, approve(&next)).unwrap();
    assert!(send(&db).0[0].contains("计量单位"));
    change(
        &mut db,
        json!({"action":"revoke_prompt","target":"preference"}),
    )
    .unwrap();
    assert!(send(&db).0.is_empty());
    let again = change(&mut db, draft(text)).unwrap();
    change(&mut db, approve(&again)).unwrap();
    assert_eq!(send(&db).0, original.0);
    assert_ne!(send(&db).1, original.1);
    drop(db);
    let mut db = path.open();
    assert_eq!(send(&db).0, original.0);
    db.write_session(
        serde_json::from_value(json!({"space":space,"id":OTHER,"generation":0,
        "goal":"另一会话","model":"auto","kind":"","sources":[]}))
        .unwrap(),
    )
    .unwrap();
    let permit2 = cloud::permit(&db.db, OWNER, &space, OTHER).unwrap();
    cloud::grant(&mut db.db, OWNER, &space, OTHER, &permit2).unwrap();
    assert!(remote(&db.db, OWNER, &space, OTHER).unwrap().is_empty());
    db.db
        .execute("DELETE FROM model_access WHERE session_id=?", [&sid])
        .unwrap();
    assert!(send(&db).0.is_empty());
    cloud::grant(&mut db.db, OWNER, &space, &sid, &permit).unwrap();
    assert!(send(&db).0.is_empty());
    let renewed = change(&mut db, draft(text)).unwrap();
    change(&mut db, approve(&renewed)).unwrap();
    change(
        &mut db,
        json!({"action":"note","text":"注明适用税率与生效范围"}),
    )
    .unwrap();
    assert!(send(&db).0.is_empty());
    assert_eq!(change(&mut db, draft(text)), Err(REVISION));
    let id = &state["items"][0]["id"];
    change(&mut db, json!({"action":"undo","id":id})).unwrap();
    change(&mut db, json!({"action":"restore","id":id})).unwrap();
    assert!(send(&db).0.is_empty());
}
