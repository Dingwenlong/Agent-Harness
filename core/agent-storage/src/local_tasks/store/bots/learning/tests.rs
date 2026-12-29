use super::*;

#[test]
fn learning_invalid_domain_is_rejected() {
    for request in [
        json!({"action":"memory.list","domain":"session"}),
        json!({"action":"memory.list","domain":"personal","bot_id":"x"}),
        json!({"action":"learning.propose","domain":"personal","task":"a".repeat(32),"expected":0}),
    ] {
        assert!(Request::parse(&request).is_err());
    }
}

use crate::local_tasks::store::checklist::tests::Managed;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
const O: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const NOW: i64 = 1_890_000_000_000;
fn open(dir: &Managed, create: bool) -> (Store, Caller) {
    let mut db = if create {
        Store::open(&dir.0, O, true)
    } else {
        Store::existing(&dir.0, O, crate::local_tasks::test_executors())
    }
    .unwrap();
    if create {
        db.upgrade_test_v9().unwrap();
        db.upgrade_test_v10().unwrap();
        db.upgrade_test_v11().unwrap();
    }
    db.bind_authority(ExecutionAuthority::desktop(&digest(&"learning.fixture"), O).unwrap());
    let c = db.bot_caller(Some(project_id(O)), true).unwrap();
    (db, c)
}
#[track_caller]
fn prepare(db: &Store, c: &Caller, r: Value) -> Intent {
    db.learning_prepare(c, &nonce().unwrap()[..32], &r, NOW)
        .unwrap()
}
#[track_caller]
fn save(db: &mut Store, c: &Caller, r: Value) -> Value {
    let i = prepare(db, c, r);
    db.learning_commit(c, i, &nonce().unwrap(), NOW).unwrap()
}
fn list(db: &Store, c: &Caller) -> Value {
    db.learning_read(c, &json!({"action":"memory.list","domain":"project"}))
        .unwrap()["items"]
        .clone()
}
fn local(db: &mut Store, n: i64) -> Value {
    let space = project_id(O);
    let sid = session(O, &space);
    let id = format!("{n:032x}");
    let generation = sessions::head(&db.db, O, &space, &sid).unwrap().0;
    let goal = "准备独立复核清单";
    let next=db.write_session(serde_json::from_value(json!({"space":space,"id":sid,"generation":generation,
        "goal":"","model":"auto","kind":"","sources":[],"message":{"goal":goal,"response":"本机清单","edit":false}})).unwrap()).unwrap();
    let draft: Draft = serde_json::from_value(
        json!({"id":id,"space":space,"session":sid,"generation":next,
        "revision":1,"policy":context::profile(&db.db,O,&space).unwrap().0,
        "mode":"work","action":"checklist","goal":goal,"sources":[]}),
    )
    .unwrap();
    let preview = db.preview(&draft).unwrap();
    let queued = db
        .submit(&draft, preview["digest"].as_str().unwrap())
        .unwrap();
    db.control(Control {
        space: space.clone(),
        id: id.clone(),
        revision: queued["revision"].as_i64().unwrap(),
        op_key: format!("{:032x}", n + 500),
        action: "advance".into(),
        goal: None,
        hold: None,
        gate_guard: None,
        candidate: None,
    })
    .unwrap();
    db.checklist_drain().unwrap();
    let done = db.detail(&space, &id).unwrap();
    assert_eq!(
        done["state"], "completed",
        "task {n} failed: {}",
        done["error"]
    );
    db.review(
        &space,
        &id,
        done["revision"].as_i64().unwrap(),
        done["hash"].as_str().unwrap(),
        true,
    )
    .unwrap();
    db.detail(&space, &id).unwrap()
}

#[test]
fn group_to_local_checklist_revocation_and_restart() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    let active = Arc::new(AtomicBool::new(true));
    db.enable_learning_recall(active.clone()).unwrap();
    let sid = session(O, c.project());
    let initial = memory::handle(
        &mut db.db,
        O,
        c.project(),
        &sid,
        json!({"action":"context"}),
    )
    .unwrap();
    memory::handle(
        &mut db.db,
        O,
        c.project(),
        &sid,
        json!({"action":"mode","mode":"deep_dialectic","revision":initial["revision"]}),
    )
    .unwrap();
    let row = local(&mut db, 1);
    let a = &row["artifacts"][0];
    assert_eq!(list(&db, &c), json!([]));
    let request =
        json!({"action":"learning.propose","domain":"project","task":a["task"],"expected":0});
    let first = prepare(&db, &c, request.clone());
    let key = first.key.clone();
    let hash = first.request_digest.clone();
    let stale = prepare(&db, &c, request);
    let proof = db
        .learning_commit(&c, first, &nonce().unwrap(), NOW)
        .unwrap();
    assert_eq!(
        db.learning_commit(&c, stale, &nonce().unwrap(), NOW),
        Err(STALE)
    );
    assert_eq!(
        db.learning_receipt(&c, "learning.propose", &key, &hash)
            .unwrap(),
        proof
    );
    assert_eq!(
        db.learning_receipt(&c, "learning.propose", &key, &nonce().unwrap()),
        Err(CONFLICT)
    );
    assert_eq!(
        db.db
            .query_row(
                "SELECT count(*) FROM evidence_candidates WHERE signal='learning.subject.v1'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
    let labels = |s: &Store| memory::local(&s.db, O, c.project(), &sid).unwrap();
    assert!(labels(&db).is_empty());
    let request = json!({"action":"memory.correct","domain":"project","content":"本机清单补充核对依据",
        "expected":0,"source":proof["target"],"source_rev":1,"usage":"detail"});
    save(&mut db, &c, request.clone());
    assert_eq!(list(&db, &c).as_array().unwrap().len(), 2);
    assert_eq!(labels(&db), ["详细说明步骤与依据"]);
    assert!(memory::local_turn(&db.db, O, c.project(), &sid, false)
        .unwrap()
        .0
        .is_empty());
    assert!(memory::remote(&db.db, O, c.project(), &sid)
        .unwrap()
        .is_empty());
    active.store(false, Ordering::Release);
    assert!(labels(&db).is_empty());
    active.store(true, Ordering::Release);
    let used = local(&mut db, 2);
    {
        let tx = db.db.transaction().unwrap();
        memory::record_review(
            &tx,
            O,
            c.project(),
            &sid,
            used["artifacts"][0]["task"].as_str().unwrap(),
        )
        .unwrap();
        assert_eq!(
            tx.query_row(
                "SELECT (SELECT count(*) FROM review_seen),count(*) FROM review_pair",
                [],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            )
            .unwrap(),
            (2, 1)
        );
        tx.commit().unwrap();
    }
    assert!(used["routing"]["turn"]["learning"].is_string());
    assert!(used["evidence"].as_str().unwrap().contains("SHA-256"));
    let next = json!({"action":"learning.propose","domain":"project","task":used["artifacts"][0]["task"],"expected":0});
    let mut cross = next.clone();
    cross["domain"] = json!("session");
    cross["session"] = json!(sid);
    assert!(db
        .learning_prepare(&c, &nonce().unwrap()[..32], &cross, NOW)
        .is_err());
    save(&mut db, &c, next);
    assert_eq!(list(&db, &c).as_array().unwrap().len(), 3);
    let before = prepare(&db, &c, request);
    db.outcomes(
        json!({"space":c.space,"action":"withdraw","artifact":a["artifact"],
        "version":a["version"],"hash":a["hash"],"decision":a["decision"]}),
    )
    .unwrap();
    assert_eq!(
        db.learning_commit(&c, before, &nonce().unwrap(), NOW),
        Err(STALE)
    );
    assert_eq!(list(&db, &c), json!([]));
    assert_eq!(
        db.db
            .query_row("SELECT count(*) FROM learning_current c WHERE NOT EXISTS (SELECT 1 FROM learning_blocked b WHERE b.owner_id=c.owner_id AND b.space_id=c.space_id AND b.target=c.target AND b.revision=c.revision)", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    drop(db);
    let (mut db, c2) = open(&dir, false);
    db.enable_learning_recall(active).unwrap();
    assert_eq!(list(&db, &c2), json!([]));
    assert!(detail_source(&db.db, O, c.project(), &sid)
        .unwrap()
        .is_none());
    assert_eq!(
        db.learning_receipt(&c2, "learning.propose", &key, &hash)
            .unwrap(),
        proof
    );
}

#[test]
fn saved_policy_controls_adoption_recall_and_in_flight_intents() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    db.enable_learning_recall(Arc::new(AtomicBool::new(true)))
        .unwrap();
    let sid = session(O, c.project());
    let update = |db: &mut Store, rev: i64| {
        let current = db
            .context(json!({"action":"get","space":c.project()}))
            .unwrap();
        let mut settings = current["settings"].clone();
        settings["inspector"] = json!(rev == 1);
        let saved = db
            .context(json!({"action":"set","space":c.project(),"revision":rev,"settings":settings}))
            .unwrap();
        assert_eq!(saved["revision"], rev + 1);
    };
    update(&mut db, 1);
    let row = local(&mut db, 17);
    let source = save(
        &mut db,
        &c,
        json!({"action":"learning.propose","domain":"project",
        "task":row["artifacts"][0]["task"],"expected":0}),
    );
    let request = json!({"action":"memory.correct","domain":"project","expected":0,
        "source":source["target"],"source_rev":1,"content":"说明依据","usage":"detail"});
    save(&mut db, &c, request.clone());
    let before = prepare(&db, &c, request);
    assert_eq!(before.disclosure["policy"], 2);
    assert_eq!(list(&db, &c).as_array().unwrap().len(), 2);
    assert_eq!(
        memory::local(&db.db, O, c.project(), &sid).unwrap(),
        ["详细说明步骤与依据"]
    );
    assert!(local(&mut db, 18)["routing"]["turn"]["learning"].is_string());
    update(&mut db, 2);
    assert_eq!(list(&db, &c), json!([]));
    assert!(memory::local(&db.db, O, c.project(), &sid)
        .unwrap()
        .is_empty());
    assert_eq!(
        db.learning_commit(&c, before, &nonce().unwrap(), NOW),
        Err(STALE)
    );
    assert!(local(&mut db, 19)["routing"]["turn"]["learning"].is_null());
}

#[test]
fn home_key_collision_is_private_and_paused_maintenance_can_revoke() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    let workspace = db.bot_caller(None, true).unwrap();
    let personal =
        json!({"action":"memory.correct","domain":"personal","expected":0,"content":"个人备注"});
    let project =
        json!({"action":"memory.correct","domain":"project","expected":0,"content":"项目备注"});
    let mut target = Value::Null;
    for (caller, request, peer, other) in [
        (&workspace, &personal, &c, &project),
        (&c, &project, &workspace, &personal),
    ] {
        let first = prepare(&db, caller, request.clone());
        let key = first.key.clone();
        let hash = first.request_digest.clone();
        let proof = db
            .learning_commit(caller, first, &nonce().unwrap(), NOW)
            .unwrap();
        let pending = db.learning_prepare(peer, &key, other, NOW).unwrap();
        for digest in [&hash, &pending.request_digest] {
            assert_eq!(
                db.learning_receipt(peer, "memory.correct", &key, digest),
                Err(CONFLICT)
            );
        }
        assert_eq!(
            db.learning_commit(peer, pending, &nonce().unwrap(), NOW),
            Err(CONFLICT)
        );
        assert_eq!(
            db.learning_receipt(caller, "memory.correct", &key, &hash)
                .unwrap(),
            proof
        );
        if caller.space.is_some() {
            target = proof["target"].clone()
        }
    }
    db.transition(json!({"action":"gate","space":c.project(),"generation":1,"enabled":false}))
        .unwrap();
    assert_eq!(
        db.learning_read(&c, &json!({"action":"memory.list","domain":"project"})),
        Err(DENIED)
    );
    let maintenance = db.bot_caller(c.space.clone(), false).unwrap();
    assert_eq!(
        list(&db, &maintenance),
        json!([{"target":target,"revision":1,"kind":"memory","content":"","usage":"note"}])
    );
    assert!(db
        .learning_prepare(&maintenance, &nonce().unwrap()[..32], &project, NOW)
        .is_err());
    save(
        &mut db,
        &maintenance,
        json!({"action":"memory.revoke","domain":"project","target":target,"expected":1}),
    );
    assert_eq!(list(&db, &maintenance), json!([]));
}

#[test]
fn archived_session_exposes_only_its_revocation_handle_in_maintenance() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    let sid = "e".repeat(32);
    let generation = db
        .write_session(
            serde_json::from_value(json!({"space":c.project(),"id":sid,
        "generation":0,"goal":"草稿","model":"auto","kind":"","sources":[],"message":null}))
            .unwrap(),
        )
        .unwrap();
    let item = save(
        &mut db,
        &c,
        json!({"action":"memory.correct","domain":"session",
        "session":sid,"content":"归档前的本机备注","expected":0}),
    );
    db.archive(c.project(), &sid, generation.as_i64().unwrap(), true)
        .unwrap();
    let query = json!({"action":"memory.list","domain":"session","session":sid});
    assert!(db.learning_read(&c, &query).is_err());
    let maintenance = db.bot_caller(c.space.clone(), false).unwrap();
    assert_eq!(
        db.learning_read(&maintenance, &query).unwrap()["items"],
        json!([{"target":item["target"],"revision":1,"kind":"memory","usage":"note","content":""}])
    );
    let revoke = prepare(
        &db,
        &maintenance,
        json!({"action":"memory.revoke","domain":"session",
        "session":sid,"target":item["target"],"expected":1}),
    );
    assert!(revoke.disclosure["session_generation"].is_null());
    db.learning_commit(&maintenance, revoke, &nonce().unwrap(), NOW)
        .unwrap();
    assert_eq!(
        db.learning_read(&maintenance, &query).unwrap()["items"],
        json!([])
    );
}

#[test]
fn reserved_command_is_not_a_local_turn_task_or_amendment() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    let space = c.project();
    let sid = session(O, space);
    let generation = sessions::head(&db.db, O, space, &sid).unwrap().0;
    let goal = "\u{feff}\u{85} /LeArN\u{feff} 资料";
    assert!(is_learn_command(goal));
    assert!(!is_learn_command("/learner x"));
    let write = |edit| {
        serde_json::from_value(json!({"space":space,"id":sid,"generation":generation,
        "goal":"","model":"auto","kind":"","sources":[],"message":{"goal":goal,"response":"","edit":edit}})).unwrap()
    };
    for edit in [true, false] {
        assert_eq!(db.write_session(write(edit)), Err(INVALID));
    }
    let id = format!("{:032x}", 17);
    let d: Draft = serde_json::from_value(
        json!({"id":id,"space":space,"session":sid,"generation":generation,
        "revision":1,"mode":"work","action":"checklist","goal":goal,"sources":[]}),
    )
    .unwrap();
    assert_eq!(db.preview(&d), Err(INVALID));
    assert_eq!(db.submit(&d, &nonce().unwrap()), Err(INVALID));
    assert_eq!(
        db.control_async(Control {
            space: space.into(),
            id,
            revision: 1,
            op_key: format!("{:032x}", 22),
            action: "amend".into(),
            goal: Some(goal.into()),
            hold: None,
            gate_guard: None,
            candidate: None
        }),
        Err(INVALID)
    );
    assert_eq!(
        sessions::head(&db.db, O, space, &sid).unwrap().0,
        generation
    );
    assert_eq!(
        db.db
            .query_row(
                "SELECT (SELECT count(*) FROM session_turns)+(SELECT count(*) FROM tasks)",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert_eq!(local(&mut db, 17)["state"], "completed");
}

#[test]
fn scope_and_competing_desktop_writers() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    let workspace = db.bot_caller(None, true).unwrap();
    let sid = session(O, c.project());
    let bot = seed(&mut db, c.project());
    let scopes = [
        (workspace.clone(), json!({"domain":"personal"})),
        (c.clone(), json!({"domain":"session","session":sid})),
        (c.clone(), json!({"domain":"bot","bot_id":bot})),
        (c.clone(), json!({"domain":"project"})),
    ];
    for (caller, v) in &scopes {
        let mut r = v.clone();
        r["action"] = json!("memory.correct");
        r["expected"] = json!(0);
        r["content"] = v["domain"].clone();
        save(&mut db, caller, r);
    }
    for (caller, v) in &scopes {
        let mut r = v.clone();
        r["action"] = json!("memory.list");
        let entries = db.learning_read(caller, &r).unwrap();
        assert_eq!(entries["items"].as_array().unwrap().len(), 1);
        assert_eq!(entries["items"][0]["content"], v["domain"]);
    }
    let id = list(&db, &c)[0]["target"].clone();
    let (mut peer, other) = open(&dir, false);
    let change = json!({"action":"memory.correct","target":id,"domain":"project","expected":1,"content":"修订后"});
    let remove = json!({"action":"memory.revoke","target":id,"domain":"project","expected":1});
    let x = prepare(&db, &c, change);
    let y = prepare(&peer, &other, remove);
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|s| {
        let left = s.spawn(|| {
            barrier.wait();
            db.learning_commit(&c, x, &nonce().unwrap(), NOW)
        });
        barrier.wait();
        let right = peer.learning_commit(&other, y, &nonce().unwrap(), NOW);
        assert_ne!(left.join().unwrap().is_ok(), right.is_ok());
    });
    assert_eq!(
        db.db
            .query_row(
                "SELECT count(*) FROM learning_decision WHERE revision=2",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
}
