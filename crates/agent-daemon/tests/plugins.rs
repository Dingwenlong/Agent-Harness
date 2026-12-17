use agent_kernel::studio::{plugins::catalog, produce, samples};
use agent_proto::{workspace::*, Error, Result};
use agent_storage::studio::Studio;
use serde_json::{json, Value};
use std::path::Path;

fn open() -> Studio {
    Studio::open(Path::new(":memory:"), samples()).unwrap()
}
fn send(db: &mut Studio, cmd: Value) -> Result<Value> {
    db.apply_registered(
        serde_json::from_value(cmd).unwrap(),
        produce,
        Some(&catalog()?.package),
    )
}
fn toggle(db: &mut Studio, enabled: bool) -> Result<Value> {
    let rev = catalog()?.registry(db)?["revision"].clone();
    send(
        db,
        json!({"op":"plugin_configure","id":INSPECTOR_ID,"expected_revision":rev,"enabled":enabled}),
    )
}
fn select(db: &Studio) -> Value {
    catalog()
        .unwrap()
        .search(db, 1, TaskMode::Work, "查重")
        .unwrap()[0]["binding"]
        .clone()
}
fn request(reference: &Value) -> Value {
    json!({"op":"inspect_selection","key":"one-operation","binding":reference,"inputs":[1,2],"title":"核对资料"})
}

#[test]
fn discovery_is_scoped_and_descriptions_are_lazy() {
    let c = catalog().unwrap();
    let db = open();
    let binding = select(&db);
    assert_eq!(binding["tool"], INSPECT_TOOL);
    assert_eq!(c.search(&db, 1, TaskMode::Coding, "").unwrap(), json!([]));
    assert_eq!(
        c.search(&db, 1, TaskMode::Work, "video").unwrap(),
        json!([])
    );
    let hit = c.search(&db, 1, TaskMode::Work, "资料").unwrap();
    assert!(hit[0].get("input").is_none());
    let typed = serde_json::from_value(binding.clone()).unwrap();
    let desc = c.describe(&db, &typed).unwrap();
    assert_eq!(desc["input"]["items"]["additionalProperties"], false);
    assert_eq!(desc["input"]["maxItems"], 32);
    assert_eq!(desc["output"]["items"]["items"]["maximum"], 31);
    assert!(desc["guide"].as_str().unwrap().contains("不读取正文"));
    assert_eq!(c.describe(&open(), &typed), Err(Error::Stale));
    for (key, value) in [
        ("task_mode", "coding"),
        ("tool", "other"),
        ("package", "fake"),
    ] {
        let mut changed = binding.clone();
        changed[key] = json!(value);
        assert!(send(&mut open(), request(&changed)).is_err());
    }
}

#[test]
fn disable_rejects_unbound_and_previous_generation_even_after_reenable() {
    let mut db = open();
    let old = select(&db);
    let mut forged = old.clone();
    forged["task_mode"] = json!("coding");
    assert_eq!(send(&mut db, request(&forged)), Err(Error::Denied));
    forged = old.clone();
    forged["package"] = json!("bad");
    assert_eq!(send(&mut db, request(&forged)), Err(Error::Stale));
    toggle(&mut db, false).unwrap();
    assert!(select(&db).is_null());
    assert_eq!(
        catalog()
            .unwrap()
            .describe(&db, &serde_json::from_value(old.clone()).unwrap()),
        Err(Error::Denied)
    );
    assert_eq!(send(&mut db, request(&old)), Err(Error::Denied));
    assert_eq!(
        send(
            &mut db,
            json!({"op":"plugin_configure","id":INSPECTOR_ID,"expected_revision":old["revision"],"enabled":true})
        ),
        Err(Error::Stale)
    );
    assert_eq!(
        send(&mut db, json!({"op":"app","enabled":true})),
        Err(Error::Denied)
    );
    toggle(&mut db, true).unwrap();
    assert_eq!(send(&mut db, request(&old)), Err(Error::Stale));
    assert_eq!(
        send(
            &mut db,
            json!({"op":"run","kind":"inspect","key":"wrong-key","board":1,"revision":1,"title":"report","inputs":[1]})
        ),
        Err(Error::Denied)
    );
    assert!(send(&mut db, json!({"op":"state"})).unwrap()["jobs"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn exact_replay_returns_one_receipt_but_never_reexecutes() {
    let mut db = open();
    let binding = select(&db);
    let cmd = request(&binding);
    let st = send(&mut db, cmd.clone()).unwrap();
    assert_eq!(st["jobs"][0]["plugin"], binding);
    let mut moved = cmd.clone();
    moved["key"] = json!("second-operation");
    assert_eq!(send(&mut db, moved), Err(Error::Stale));
    toggle(&mut db, false).unwrap();
    let repeat = send(&mut db, cmd.clone()).unwrap();
    assert_eq!(st["jobs"], repeat["jobs"]);
    assert_eq!(st["assets"], repeat["assets"]);
    let mut altered = cmd;
    altered["inputs"] = json!([1]);
    assert_eq!(send(&mut db, altered), Err(Error::Stale));
}

#[test]
fn selected_duplicates_never_reveal_body_or_unselected_items() {
    let mut items = samples();
    items[0].0.bytes = b"PRIVATE_BODY".to_vec();
    items[1].0.bytes = items[0].0.bytes.clone();
    items[0].0.mime = "text/plain".into();
    items[1].0.mime = "text/plain".into();
    items[2].0.name = "NEVER_SELECTED".into();
    let mut db = Studio::open(Path::new(":memory:"), items).unwrap();
    let mut cmd = request(&select(&db));
    cmd["inputs"] = json!([1, 99]);
    assert_eq!(send(&mut db, cmd), Err(Error::Invalid));
    let req = request(&select(&db));
    let st = send(&mut db, req).unwrap();
    let report = st["assets"][0]["excerpt"].as_str().unwrap();
    assert!(report.contains("1 个重复副本") && report.contains("24 字节"));
    assert!(!report.contains("PRIVATE_BODY") && !report.contains("NEVER_SELECTED"));
}

#[test]
fn unchanged_progress_is_empty_and_unknown_cursors_resync_only_one_task() {
    let mut db = open();
    let key = "progress-01";
    db.start_chief(serde_json::from_value(json!({"key":key,"board":1,"revision":1,"goal":"draft","required":[],"retries":1,"inputs":[],"atoms":[],"max_chars":80})).unwrap()).unwrap();
    let first = db.chief_delta(key, None).unwrap();
    let known = first["revision"].as_str();
    let same = db.chief_delta(key, known).unwrap();
    assert_eq!(same["run"], Value::Null);
    assert!(same.to_string().len() < 110);
    db.chief_progress(key, &json!({"stage":"reviewing"}))
        .unwrap();
    let update = db.chief_delta(key, known).unwrap();
    assert_eq!(update["run"]["progress"]["stage"], "reviewing");
    assert_ne!(first["revision"], update["revision"]);
    assert_eq!(db.chief_delta(key, Some("missing")).unwrap(), update);
    assert!(update.get("assets").is_none());
    assert_eq!(db.chief_delta("other", None), Err(Error::Stale));
    db.recover_chief().unwrap();
    assert_eq!(
        db.chief_delta(key, known).unwrap()["run"]["state"],
        "interrupted"
    );
}

#[test]
fn absent_package_allows_history_but_no_new_executions() {
    let mut db = open();
    let first = request(&select(&db));
    let saved = send(&mut db, first.clone()).unwrap();
    let new = request(&select(&db));
    let mut next = new.clone();
    next["key"] = json!("new-operation");
    let mut offline = |v| db.apply_registered(serde_json::from_value(v).unwrap(), produce, None);
    assert_eq!(offline(next), Err(Error::Denied));
    assert_eq!(offline(first).unwrap()["jobs"], saved["jobs"]);
    assert_eq!(
        offline(json!({"op":"state"})).unwrap()["assets"],
        saved["assets"]
    );
}

#[test]
fn changing_the_board_in_a_binding_is_rejected_even_at_the_same_revision() {
    let mut db = open();
    let mut hit = select(&db);
    send(&mut db, json!({"op":"board","name":"Board 2"})).unwrap();
    hit["board"] = json!(2);
    assert_eq!(
        catalog()
            .unwrap()
            .describe(&db, &serde_json::from_value(hit).unwrap()),
        Err(Error::Stale)
    );
}

#[test]
fn poster_does_not_inherit_inspect_authority_and_replays_after_revocation() {
    use agent_kernel::studio::plugins::dispatch;
    let mut db = open();
    let registry = catalog().unwrap();
    let hits = registry.search(&db, 1, TaskMode::Work, "海报").unwrap();
    assert_eq!(hits.as_array().unwrap().len(), 1);
    let binding = &hits[0]["binding"];
    let mut cmd = json!({"op":"poster_selection","key":"poster-request","title":"海岸","inputs":[1,2],"binding":select(&db)});
    let run = |db: &mut Studio, c: Value| {
        dispatch(db, serde_json::from_value(c).unwrap(), Some(registry))
    };
    assert_eq!(run(&mut db, cmd.clone()), Err(Error::Denied));
    assert_eq!(run(&mut db, request(binding)), Err(Error::Denied));
    cmd["binding"] = binding.clone();
    let state = run(&mut db, cmd.clone()).unwrap();
    assert_eq!(state["jobs"][0]["plugin"], *binding);
    assert_eq!(state["assets"][0]["mime"], "image/svg+xml");
    let revision = registry.registry(&db).unwrap()["revision"].clone();
    send(&mut db,json!({"op":"plugin_configure","id":POSTER_ID,"enabled":false,"expected_revision":revision})).unwrap();
    assert!(!select(&db).is_null());
    assert_eq!(
        registry.search(&db, 1, TaskMode::Work, "海报").unwrap(),
        json!([])
    );
    assert_eq!(run(&mut db, cmd.clone()).unwrap()["jobs"], state["jobs"]);
    cmd["key"] = json!("second-request");
    assert_eq!(run(&mut db, cmd), Err(Error::Denied));
    assert_eq!(
        send(
            &mut db,
            json!({"op":"run","kind":"poster","title":"old","key":"raw-poster","board":1,"revision":2,"inputs":[1]})
        ),
        Err(Error::Denied)
    );
}

#[test]
fn model_changes_are_atomic_and_blocked_while_working() {
    let mut db = open();
    assert_eq!(db.model_source().unwrap(), ModelSource::Bundled);
    db.set_model_source(ModelSource::Installed).unwrap();
    let t=serde_json::from_value(json!({"key":"model-test-1","board":1,"revision":1,"goal":"draft","required":[],"retries":0,"inputs":[],"atoms":[],"max_chars":80})).unwrap();
    db.start_chief(t).unwrap();
    assert_eq!(db.set_model_source(ModelSource::Off), Err(Error::Stale));
    assert_eq!(db.model_source().unwrap(), ModelSource::Installed);
    db.recover_chief().unwrap();
    db.set_model_source(ModelSource::Off).unwrap();
    assert_eq!(db.model_source().unwrap(), ModelSource::Off);
}
