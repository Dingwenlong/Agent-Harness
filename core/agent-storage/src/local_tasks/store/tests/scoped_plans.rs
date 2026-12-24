//! Plan identity, consent and execution must all follow the selected session.
use super::*;

const THREAD: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";

fn project(path: &Temp) -> Store {
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    db.create_space(OTHER, "并行项目").unwrap();
    db.write_session(writing(OTHER, THREAD, 0, "留在此会话的草稿", None))
        .unwrap();
    db
}

fn permit(db: &mut Store, space: &str, sid: &str) -> String {
    db.planning_permit_for(Some(space), Some(sid))
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn native_access_and_existing_local_snapshots_are_session_scoped() {
    let path = Temp::new();
    let mut db = project(&path);
    let primary = session(OWNER, OTHER);
    let home = draft();
    let a = permit(&mut db, &home.space, &home.session);
    let b = permit(&mut db, OTHER, &primary);
    let c = permit(&mut db, OTHER, THREAD);
    assert_eq!(db.planning_permit().unwrap(), a);
    assert_ne!(a, b);
    assert_ne!(b, c);
    assert!(!cloud::allowed(&db.db, OWNER, OTHER, THREAD, &c).unwrap());
    assert_eq!(
        cloud::grant(&mut db.db, OWNER, OTHER, THREAD, &b),
        Err(STALE)
    );
    assert_eq!(
        cloud::grant(&mut db.db, OWNER, &home.space, THREAD, &c),
        Err(DENIED)
    );
    let original = db
        .save_plan_for(copy(CHECKLIST), Some(OTHER), Some(THREAD))
        .unwrap();
    cloud::grant(&mut db.db, OWNER, OTHER, THREAD, &c).unwrap();
    drop(db);
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    assert!(cloud::allowed(&db.db, OWNER, OTHER, THREAD, &c).unwrap());
    assert!(!cloud::allowed(&db.db, OWNER, OTHER, &primary, &b).unwrap());
    assert!(!cloud::allowed(&db.db, OWNER, &home.space, &home.session, &a).unwrap());
    assert_eq!(cloud::allowed(&db.db, OWNER, OTHER, THREAD, &b), Err(STALE));
    let body = db.open_session(OTHER, THREAD, None).unwrap();
    assert_eq!(body["draft"]["goal"], "留在此会话的草稿");
    assert_eq!(
        db.save_plan_for(copy(CHECKLIST), Some(OTHER), Some(THREAD))
            .unwrap(),
        original
    );
    let local: bool = db
        .db
        .query_row(
            "SELECT count(*)=1 FROM messages WHERE owner_id=? AND space_id=? AND session_id=?
         AND privacy_mode='local_only' AND json_extract(scope_json,'$.privacy_mode')='local_only'",
            [OWNER, OTHER, THREAD],
            |r| r.get(0),
        )
        .unwrap();
    assert!(local);
}

#[test]
fn same_origin_plans_bind_different_spaces_and_threads_across_restart() {
    let path = Temp::new();
    let mut db = project(&path);
    let home = draft();
    let primary = session(OWNER, OTHER);
    let home_plan = db.save_plan(copy(CHECKLIST)).unwrap();
    let first = db
        .save_plan_for(copy(CHECKLIST), Some(OTHER), Some(&primary))
        .unwrap();
    let second = db
        .save_plan_for(copy(CHECKLIST), Some(OTHER), Some(THREAD))
        .unwrap();
    assert_eq!(second["session"], THREAD);
    assert_eq!(first["session"], primary);
    assert_ne!(home_plan["id"], first["id"]);
    assert_ne!(first["id"], second["id"]);
    let id = second["id"].as_str().unwrap();
    let first_id = first["id"].as_str().unwrap();
    let grant = permit(&mut db, OTHER, THREAD);
    cloud::grant(&mut db.db, OWNER, OTHER, THREAD, &grant).unwrap();
    assert_eq!(db.preview_plan(&home.space, id, vec![]), Err(DENIED));
    assert_eq!(db.loop_source(&home.space, id), Err(DENIED));
    let preview = db.preview_plan(OTHER, id, vec![]).unwrap();
    let seal = preview["digest"].as_str().unwrap();
    assert_eq!(db.submit_plan(OTHER, first_id, vec![], seal), Err(STALE));
    assert_eq!(db.list().unwrap()["tasks"], json!([]));
    drop(db);
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    assert_eq!(db.list().unwrap()["plans"].as_array().unwrap().len(), 3);
    let task = db.submit_plan(OTHER, id, vec![], seal).unwrap();
    assert_eq!(task["state"], "completed");
    assert_eq!(task["space"], OTHER);
    assert_eq!(task["session"], THREAD);
    assert_eq!(task["plan"]["session"], THREAD);
    assert_eq!(task["filename"], "checklist.md");
    assert!(task["output"].as_str().unwrap().contains("核对包名"));
    assert_eq!(
        db.open_session(OTHER, THREAD, None).unwrap()["turns"][0]["task"],
        id
    );
    assert_eq!(
        db.open_session(OTHER, &primary, None).unwrap()["turns"],
        json!([])
    );
    assert_eq!(
        db.open_session(&home.space, &home.session, None).unwrap()["turns"],
        json!([])
    );
    let accepted = db
        .review(OTHER, id, 1, task["hash"].as_str().unwrap(), true)
        .unwrap();
    assert_eq!(db.submit_plan(OTHER, id, vec![], seal).unwrap(), accepted);
    assert_eq!(db.files().unwrap()[0]["id"], id);
    // The original thread can follow its own approved multi-step path.
    db.loop_source(OTHER, first_id).unwrap();
    db.loop_start(OTHER, first_id, vec![]).unwrap();
    for step in ["inspect", "prepare", "verify"] {
        db.loop_step(OTHER, first_id, step, None).unwrap();
    }
    let result = db.loop_step(OTHER, first_id, "finish", None).unwrap();
    assert_eq!(result["task"]["session"], primary);
    assert_eq!(db.detail(OTHER, id).unwrap(), accepted);
    assert_eq!(db.list().unwrap()["tasks"].as_array().unwrap().len(), 2);
}

#[test]
fn archived_foreign_and_partial_targets_never_fall_back_to_home() {
    let path = Temp::new();
    let mut db = project(&path);
    let home = draft();
    for (space, sid) in [
        (Some(OTHER), None),
        (None, Some(THREAD)),
        (Some(OTHER), Some("bad")),
        (Some(&home.space), Some(THREAD)),
        (Some(OTHER), Some(&home.session)),
    ] {
        assert_eq!(db.planning_permit_for(space, sid), Err(DENIED));
        assert_eq!(db.save_plan_for(copy(CHECKLIST), space, sid), Err(DENIED));
    }
    let c = permit(&mut db, OTHER, THREAD);
    let plan = db
        .save_plan_for(copy(CHECKLIST), Some(OTHER), Some(THREAD))
        .unwrap();
    let id = plan["id"].as_str().unwrap();
    let preview = db.preview_plan(OTHER, id, vec![]).unwrap();
    db.loop_source(OTHER, id).unwrap();
    let mut peer = Store::open(&path.0, OWNER, false).unwrap();
    peer.archive(OTHER, THREAD, 1, true).unwrap();
    assert_eq!(
        db.planning_permit_for(Some(OTHER), Some(THREAD)),
        Err(DENIED)
    );
    assert_eq!(
        cloud::grant(&mut db.db, OWNER, OTHER, THREAD, &c),
        Err(DENIED)
    );
    assert_eq!(
        db.save_plan_for(copy(REPORT), Some(OTHER), Some(THREAD)),
        Err(DENIED)
    );
    assert_eq!(db.preview_plan(OTHER, id, vec![]), Err(DENIED));
    assert_eq!(
        db.submit_plan(OTHER, id, vec![], preview["digest"].as_str().unwrap()),
        Err(DENIED)
    );
    assert_eq!(db.loop_start(OTHER, id, vec![]), Err(DENIED));
    assert!(db.planning_permit().is_ok());
    assert_eq!(db.list().unwrap()["tasks"], json!([]));
}

#[test]
fn scoped_model_denial_fences_other_connection_and_stale_intent() {
    let path = Temp::new();
    let mut db = project(&path);
    let c = permit(&mut db, OTHER, THREAD);
    cloud::grant(&mut db.db, OWNER, OTHER, THREAD, &c).unwrap();
    let plan = db
        .save_plan_for(copy(CHECKLIST), Some(OTHER), Some(THREAD))
        .unwrap();
    let id = plan["id"].as_str().unwrap();
    let preview = db.preview_plan(OTHER, id, vec![]).unwrap();
    let mut peer = Store::open(&path.0, OWNER, false).unwrap();
    for (r, deny) in [(1, true), (2, false)] {
        peer.context(json!({"action":"set","space":OTHER,"revision":r,
            "settings":{"no_model":deny,"skill":false,"inspector":false,"model":"off","required":""}})).unwrap();
        if deny {
            assert_eq!(
                db.planning_permit_for(Some(OTHER), Some(THREAD)),
                Err("ERR_PROJECT_RULE")
            );
            assert_eq!(
                cloud::allowed(&db.db, OWNER, OTHER, THREAD, &c),
                Err("ERR_PROJECT_RULE")
            );
            assert_eq!(db.preview_plan(OTHER, id, vec![]), Err("ERR_PROJECT_RULE"));
            assert_eq!(db.loop_source(OTHER, id), Err("ERR_PROJECT_RULE"));
            assert!(db.planning_permit().is_ok());
        }
    }
    let new = permit(&mut db, OTHER, THREAD);
    assert_ne!(c, new);
    assert_eq!(cloud::allowed(&db.db, OWNER, OTHER, THREAD, &c), Err(STALE));
    assert!(!cloud::allowed(&db.db, OWNER, OTHER, THREAD, &new).unwrap());
    assert_eq!(
        db.submit_plan(OTHER, id, vec![], preview["digest"].as_str().unwrap()),
        Err(STALE)
    );
    assert_eq!(db.list().unwrap()["tasks"], json!([]));
}
