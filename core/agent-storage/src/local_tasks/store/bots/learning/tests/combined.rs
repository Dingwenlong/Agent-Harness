//! Joint B3 scenarios on a disposable file-backed database. All operations
//! go through production storage entry points, except the explicit review
//! notification replay which uses the production transaction callback.
use super::*;

fn connected(dir: &Managed, create: bool) -> (Store, Caller) {
    let (mut db, c) = open(dir, create);
    db.enable_learning_recall(Arc::new(AtomicBool::new(true)))
        .unwrap();
    (db, c)
}
fn explain(domain: &Value, row: &Value) -> Value {
    let mut req = domain.clone();
    req["action"] = json!("memory.explain");
    req["budget"] = json!({"purpose":"local_review","layers":[1024,2048,2048,8192],
        "execution":2048,"output":1024,"total":16384,
        "items":[{"target":row["target"],"revision":row["revision"],"required":true}]});
    req
}
fn in_domain(db: &Store, c: &Caller, domain: &Value) -> Value {
    let mut req = domain.clone();
    req["action"] = json!("memory.list");
    db.learning_read(c, &req).unwrap()["items"].clone()
}
fn note(db: &mut Store, c: &Caller, domain: &Value, text: &str) -> Value {
    let mut req = domain.clone();
    req["action"] = json!("memory.correct");
    req["content"] = json!(text);
    req["expected"] = json!(0);
    save(db, c, req)
}

#[test]
fn combined_bot16_same_named_projects_member_versions_and_four_domains() {
    let dir = Managed::new();
    let (mut db, a) = connected(&dir, true);
    let other = "d".repeat(32);
    db.create_space(&other, "个人项目").unwrap();
    let b = db.bot_caller(Some(other), true).unwrap();
    let personal = db.bot_caller(None, true).unwrap();
    let bot = seed(&mut db, a.project());
    // Version 2 is published only in B. A continues to use its own binding.
    let trial = publish(&mut db, b.project(), &bot, 1, 0);
    call(&mut db, Some(b.project()), enable(&bot, &trial, 2, 0));
    let binding = |db: &Store, c: &Caller| live_config(&db.db, O, c.project(), &bot).unwrap();
    assert_eq!(binding(&db, &a)["version"], 1);
    assert_eq!(binding(&db, &b)["version"], 2);
    let member = json!({"domain":"bot","bot_id":bot});
    let project = json!({"domain":"project"});
    note(&mut db, &b, &member, "乙任务的复核要点");
    note(&mut db, &b, &member, "乙任务的交付要求");
    note(&mut db, &b, &project, "乙的项目决定");
    let b_before = (in_domain(&db, &b, &member), in_domain(&db, &b, &project));
    assert_eq!(b_before.0.as_array().unwrap().len(), 2);
    let sid = session(O, a.project());
    let mut old = None;
    for (caller, range, body) in [
        (&personal, json!({"domain":"personal"}), "本人的格式偏好"),
        (&a, project.clone(), "甲的项目决定"),
        (&a, member.clone(), "甲的成员经验"),
        (
            &a,
            json!({"domain":"session","session":sid}),
            "只在本轮核对页数",
        ),
    ] {
        let row = note(&mut db, caller, &range, body);
        let q = explain(&range, &row);
        let answer = db.learning_read(caller, &q).unwrap();
        assert_eq!(answer["frames"][3]["body"]["original"], body);
        assert_eq!(in_domain(&db, caller, &range).as_array().unwrap().len(), 1);
        assert!(db.learning_read(&b, &q).is_err());
        if range == member {
            old = Some(q)
        }
    }
    let next = "e".repeat(32);
    db.write_session(
        serde_json::from_value(json!({"space":a.space,"id":next,"generation":0,"goal":"",
        "model":"auto","kind":"","sources":[],"message":null}))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        in_domain(&db, &a, &json!({"domain":"session","session":next})),
        json!([])
    );
    let trial = publish(&mut db, a.project(), &bot, 2, 1);
    call(&mut db, Some(a.project()), enable(&bot, &trial, 3, 1));
    assert_eq!(binding(&db, &a)["version"], 3);
    assert!(db.learning_read(&a, &old.unwrap()).is_err());
    assert_eq!(in_domain(&db, &a, &member), json!([]));
    assert_eq!(
        b_before,
        (in_domain(&db, &b, &member), in_domain(&db, &b, &project))
    );
    assert_eq!(binding(&db, &b)["version"], 2);
}

fn replay(db: &mut Store, c: &Caller, task: &str) {
    let tx = db.db.transaction().unwrap();
    memory::record_review(&tx, O, c.project(), &session(O, c.project()), task).unwrap();
    tx.commit().unwrap();
}
fn clock(db: &Store) -> (i64, i64, i64) {
    db.db
        .query_row(
            "SELECT (SELECT count(*) FROM review_seen),(SELECT count(*) FROM review_pair),
        (SELECT count(*) FROM feedback_events WHERE event_type='memory.mode')",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
}

#[test]
fn combined_bot18_mode_switch_and_replayed_roots_48_to_50() {
    let dir = Managed::new();
    let (mut db, c) = connected(&dir, true);
    let sid = session(O, c.project());
    let context = |db: &mut Store, r| db.learning(c.project(), &sid, "memory", r).unwrap();
    let base = context(&mut db, json!({"action":"context"}));
    assert_eq!(base["mode"], "hybrid");
    context(
        &mut db,
        json!({"action":"set","value":"report","remote":false,"revision":base["revision"]}),
    );
    for n in 1..=50 {
        let row = local(&mut db, n);
        if n < 48 {
            continue;
        }
        let task = row["artifacts"][0]["task"].as_str().unwrap();
        // Hybrid roots contribute evidence, but never seed a deep pair.
        // Only 49 and 50 arrive after the actual mode change.
        let pairs = (n - 48) / 2;
        let mode_changes = if n == 48 { 0 } else { 1 };
        assert_eq!(clock(&db), (n, pairs, mode_changes));
        let mut current = context(&mut db, json!({"action":"context"}));
        if n == 48 {
            for _ in 0..2 {
                current = context(
                    &mut db,
                    json!({"action":"mode","mode":"deep_dialectic","revision":current["revision"]}),
                );
                assert_eq!(current["mode"], "deep_dialectic");
                assert_eq!(clock(&db), (48, 0, 1));
            }
        }
        assert_eq!(current["items"].as_array().unwrap().len(), 1);
        assert_eq!(current["items"][0]["origin"], "explicit_default");
        let summary = current["summary"].as_str().unwrap();
        assert!(summary.contains(&format!("{n} 项支持")), "{summary}");
        assert!(summary.contains("最近 8 项任务"));
        let cached = current["cache"].clone();
        replay(&mut db, &c, task);
        replay(&mut db, &c, task);
        assert_eq!(clock(&db), (n, pairs, 1));
        let same = context(&mut db, json!({"action":"context","cache":cached}));
        assert_eq!(same["changed"], false);
        assert!(same["delta"].is_null());
        let full = context(&mut db, json!({"action":"context"}));
        assert_eq!(full["changed"], true);
        assert_eq!(full["delta"]["replace"], current["local"]);
    }
    let other = "d".repeat(32);
    db.create_space(&other, "项目乙").unwrap();
    let cache = context(&mut db, json!({"action":"context"}))["cache"].clone();
    let different = db
        .learning(
            &other,
            &session(O, &other),
            "memory",
            json!({"action":"context","cache":cache}),
        )
        .unwrap();
    assert_eq!(different["changed"], true);
    assert_eq!(different["delta"]["replace"], json!([]));
    assert_ne!(different["cache"], cache);
}

fn withdraw(db: &mut Store, artifact: &Value) {
    db.outcomes(
        json!({"action":"withdraw","space":artifact["space"],"artifact":artifact["artifact"],
        "version":artifact["version"],"hash":artifact["hash"],"decision":artifact["decision"]}),
    )
    .unwrap();
}
fn attribute(task: &Value) -> Value {
    json!({"action":"learning.propose","domain":"project","task":task,"expected":0})
}

#[test]
fn combined_bot19_peer_retraction_and_reordered_notifications_after_restart() {
    let dir = Managed::new();
    let (mut db, c) = connected(&dir, true);
    let old = local(&mut db, 61);
    let original = &old["artifacts"][0];
    let source = save(&mut db, &c, attribute(&original["task"]));
    let proposal = json!({"action":"memory.correct","domain":"project","expected":0,"usage":"detail",
        "source":source["target"],"source_rev":1,"content":"复核旧任务"});
    let dependent = save(&mut db, &c, proposal.clone());
    let lookup = explain(&json!({"domain":"project"}), &dependent);
    let (mut peer, b) = connected(&dir, false);
    let approval = prepare(&peer, &b, proposal);
    peer.learning_read(&b, &lookup).unwrap();
    withdraw(&mut db, original);
    assert!(peer.learning_read(&b, &lookup).is_err());
    assert!(peer
        .learning_commit(&b, approval, &nonce().unwrap(), NOW)
        .is_err());
    let fresh = local(&mut db, 62);
    let replacement = &fresh["artifacts"][0];
    let next = save(&mut db, &c, attribute(&replacement["task"]));
    assert_ne!(next["target"], source["target"]);
    drop(peer);
    drop(db);
    let (mut db, c) = connected(&dir, false);
    for item in [replacement, original, replacement, original] {
        replay(&mut db, &c, item["task"].as_str().unwrap());
        let items = list(&db, &c);
        assert_eq!(items.as_array().unwrap().len(), 1);
        assert_eq!(items[0]["target"], next["target"]);
        assert!(db.learning_read(&c, &lookup).is_err());
    }
    assert_eq!(
        db.detail(c.project(), replacement["task"].as_str().unwrap())
            .unwrap()["outcome"],
        "accepted"
    );
    assert!(
        memory::local(&db.db, O, c.project(), &session(O, c.project()))
            .unwrap()
            .is_empty()
    );
}

fn control(row: &Value, action: &str) -> Control {
    Control {
        space: row["space"].as_str().unwrap().into(),
        id: row["id"].as_str().unwrap().into(),
        revision: row["revision"].as_i64().unwrap(),
        action: action.into(),
        op_key: nonce().unwrap()[..32].to_owned(),
        hold: None,
        goal: None,
        gate_guard: None,
        candidate: None,
    }
}
fn bundle(db: &mut Store, c: &Caller, index: i64) -> Value {
    let space = c.project();
    let sid = session(O, space);
    let id = format!("{index:032x}");
    let goal = "A-17 比较接口两个版本，生成补丁";
    let sources = json!([{"name":"before.rs","text":"fn old() {}\n"},{"name":"after.rs","text":"fn new() {}\n"}]);
    let old = sessions::head(&db.db, O, space, &sid).unwrap().0;
    let generation = db
        .write_session(
            serde_json::from_value(json!({"space":space,"id":sid,"generation":old,
        "goal":"","model":"auto","kind":"patch","sources":sources,
        "message":{"goal":goal,"edit":false,"response":"检查两件交付"}}))
            .unwrap(),
        )
        .unwrap();
    let draft:Draft=serde_json::from_value(json!({"id":id,"space":space,"session":sid,"generation":generation,
        "revision":1,"policy":context::profile(&db.db,O,space).unwrap().0,"mode":"coding","action":"patch",
        "goal":goal,"sources":sources})).unwrap();
    let preview = db.preview(&draft).unwrap();
    let queued = db
        .submit(&draft, preview["digest"].as_str().unwrap())
        .unwrap();
    db.control(control(&queued, "advance")).unwrap();
    db.workers.join().unwrap();
    let done = db.detail(space, &id).unwrap();
    assert_eq!(done["artifacts"].as_array().unwrap().len(), 2);
    done
}
fn review(db: &mut Store, row: &Value, accept: bool) -> Value {
    db.review(
        row["space"].as_str().unwrap(),
        row["id"].as_str().unwrap(),
        row["revision"].as_i64().unwrap(),
        row["hash"].as_str().unwrap(),
        accept,
    )
    .unwrap()
}
fn counts(db: &Store) -> (i64, i64, i64) {
    db.db
        .query_row(
            "SELECT (SELECT count(*) FROM learning_current),
        (SELECT count(*) FROM learning_credit),
        (SELECT count(*) FROM evidence_candidates WHERE signal='learning.subject.v1')",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
}

#[test]
fn combined_work06_rework_group_replay_and_withdrawal() {
    let dir = Managed::new();
    let (mut db, c) = connected(&dir, true);
    let first = bundle(&mut db, &c, 171);
    let task = &first["id"];
    let sid = session(O, c.project());
    let feedback = |db: &mut Store, key: &Value| {
        let m = db
            .learning(c.project(), &sid, "memory", json!({"action":"context"}))
            .unwrap();
        db.learning(
            c.project(),
            &sid,
            "memory",
            json!({"action":"feedback","task":key,"positive":true,
            "revision":m["revision"]}),
        )
    };
    assert!(feedback(&mut db, task).is_err());
    assert!(db
        .learning_prepare(&c, &nonce().unwrap()[..32], &attribute(task), NOW)
        .is_err());
    let bot = seed(&mut db, c.project());
    let trial = publish(&mut db, c.project(), &bot, 1, 1);
    assert!(feedback(&mut db, &json!(trial)).is_err());
    assert!(db
        .learning_prepare(&c, &nonce().unwrap()[..32], &attribute(&json!(trial)), NOW)
        .is_err());
    assert_eq!(counts(&db), (0, 0, 0));

    let pause = control(&first, "pause");
    let hold = pause.op_key.clone();
    let paused = db.control(pause).unwrap();
    let mut amend = control(&paused, "amend");
    amend.goal = Some("A-17 重新比较两个版本并核对补丁".into());
    amend.hold = Some(hold);
    let queued = db.control(amend).unwrap();
    db.control(control(&queued, "advance")).unwrap();
    db.workers.join().unwrap();
    let second = db.detail(c.project(), task.as_str().unwrap()).unwrap();
    assert_eq!(second["attempt"], 2);
    let accepted = review(&mut db, &second, true);
    assert_eq!(review(&mut db, &second, true)["outcome"], "accepted");
    replay(&mut db, &c, task.as_str().unwrap());
    assert_eq!(counts(&db), (0, 0, 0));
    let proposal = attribute(task);
    let stale = prepare(&db, &c, proposal.clone());
    let result = save(&mut db, &c, proposal);
    assert!(db
        .learning_commit(&c, stale, &nonce().unwrap(), NOW)
        .is_err());
    assert_eq!(counts(&db), (1, 1, 1));
    let lookup = explain(&json!({"domain":"project"}), &result);
    let receipt = db.learning_read(&c, &lookup).unwrap();
    assert_eq!(receipt["frames"][3]["body"]["count"], 2);
    assert_eq!(receipt["frames"][3]["body"]["acceptance"], 2);
    // Revise the attribution independently of the accepted deliverables.
    let second_grant = save(
        &mut db,
        &c,
        json!({"action":"learning.propose","domain":"project","task":task,"expected":1}),
    );
    assert_eq!(counts(&db), (1, 2, 1));
    assert!(db.learning_read(&c, &lookup).is_err());
    save(
        &mut db,
        &c,
        json!({"action":"learning.withdraw","domain":"project","target":second_grant["target"],"expected":2}),
    );
    assert_eq!(counts(&db), (0, 2, 1));
    assert_eq!(
        db.detail(c.project(), task.as_str().unwrap()).unwrap()["outcome"],
        "accepted"
    );
    withdraw(&mut db, &accepted["artifacts"][1]);
    assert_eq!(counts(&db), (0, 2, 1));
}

fn handoff_footprint(db: &Store) -> String {
    db.db
        .query_row(
            "SELECT json_array((SELECT count(*) FROM tasks),(SELECT count(*) FROM bot_profile),
         (SELECT count(*) FROM bot_binding),(SELECT count(*) FROM approvals),
         (SELECT count(*) FROM assignment),(SELECT count(*) FROM tool_journal),
         (SELECT count(*) FROM method_scope),(SELECT count(*) FROM skills))",
            [],
            |r| r.get::<_, String>(0),
        )
        .unwrap()
}

#[test]
fn combined_bot23_portable_role_is_a_new_unprivileged_project_draft() {
    let dir = Managed::new();
    let (mut db, a) = connected(&dir, true);
    let other = "b".repeat(32);
    db.create_space(&other, "接收项目").unwrap();
    let b = db.bot_caller(Some(other), true).unwrap();
    let template = json!({"format":"centaurus.role.v1","role":"review","inputs":"list",
        "deliverable":"report","limits":"local","methods":[],"tools":["Visible","Denied"]});
    let request = json!({"action":"learning.propose","domain":"project","expected":0,
        "kind":"role","content":template.to_string()});
    let original = save(&mut db, &a, request.clone());
    let source = list(&db, &a);
    let before = handoff_footprint(&db);
    drop(prepare(&db, &b, request.clone()));
    assert_eq!(list(&db, &b), json!([]));
    let mut forged = request.clone();
    forged["target"] = original["target"].clone();
    forged["expected"] = json!(1);
    assert!(db
        .learning_prepare(&b, &nonce().unwrap()[..32], &forged, NOW)
        .is_err());
    let copy = save(&mut db, &b, request);
    assert_ne!(original["target"], copy["target"]);
    assert_eq!(copy["revision"], 1);
    let target = list(&db, &b);
    assert_eq!(target.as_array().unwrap().len(), 1);
    assert_eq!(target[0]["kind"], "role");
    assert_eq!(target[0]["content"], template.to_string());
    assert!(!target
        .to_string()
        .contains(original["target"].as_str().unwrap()));
    assert_eq!(source, list(&db, &a));
    assert_eq!(before, handoff_footprint(&db));
}

#[test]
fn combined_bot20_two_deliverables_handoff_and_revoke_during_review() {
    let dir = Managed::new();
    let (mut db, c) = connected(&dir, true);
    let p = c.project();
    let sid = session(O, p);
    let skill = |db: &mut Store, q| db.learning(p, &sid, "learn", q);
    let pending = bundle(&mut db, &c, 172);
    // The Bot can only apply explicitly selected, deterministic checks.
    let draft =
        |v: &Value| json!({"op":"draft","task":v["id"],"name":"交付核对","checks":["coverage"]});
    let preview =
        |v: &Value| json!({"action":"learning.preview","domain":"project","task":v["id"]});
    let read = |db: &mut Store, a: &Value| {
        db.outcomes(json!({"action":"read","space":p,"artifact":a["artifact"],
        "version":a["version"],"hash":a["hash"],"decision":a["decision"]}))
    };
    // Reading just one component, or rejecting the group, cannot authorize learning.
    read(&mut db, &pending["artifacts"][0]).unwrap();
    assert!(db.learning_read(&c, &preview(&pending)).is_err());
    assert!(skill(&mut db, draft(&pending)).is_err());
    let rejected = review(&mut db, &pending, false);
    assert!(db.learning_read(&c, &preview(&rejected)).is_err());
    assert!(skill(&mut db, draft(&rejected)).is_err());

    let pending = bundle(&mut db, &c, 173);
    let accepted = review(&mut db, &pending, true);
    for artifact in accepted["artifacts"].as_array().unwrap() {
        assert!(read(&mut db, artifact).unwrap()["output"].is_string());
    }
    assert!(read(&mut db, &pending["artifacts"][1]).is_err());
    assert_eq!(
        db.learning_read(&c, &preview(&accepted)).unwrap()["count"],
        2
    );
    let source = save(&mut db, &c, attribute(&accepted["id"]));
    let saved = skill(&mut db, draft(&accepted)).unwrap();
    let mut key = json!({"op":"approve","slug":saved["slug"],"version":saved["version"],"digest":saved["digest"]});
    skill(&mut db, key.clone()).unwrap();
    key["op"] = json!("method");
    skill(&mut db, key.clone()).unwrap();

    let bot = seed(&mut db, p);
    let reference = json!({"kind":"skill","id":saved["slug"],"version":saved["version"],"digest":saved["digest"]});
    save(
        &mut db,
        &c,
        json!({"action":"learning.propose","domain":"project","expected":0,"kind":"method",
        "method":reference,"usage":"private","recipient":bot}),
    );
    let revision = call(
        &mut db,
        None,
        json!({"action":"bot.revision.save","bot_id":bot,"expected":0,"base_version":1,
        "role":"清单助理","instructions":"按序复核","deliverable":"核对清单","requirements":["核实依据"]}),
    );
    let trial = call(
        &mut db,
        Some(p),
        json!({"action":"bot.trial","bot_id":bot,"draft_id":revision["target_id"],
        "draft_rev":1,"expected":1,"sample":"核对目标；复核范围",
        "skills":[{"slug":saved["slug"],"version":saved["version"],"digest":saved["digest"]}]}),
    );
    call(
        &mut db,
        None,
        json!({"action":"bot.revision.publish","space":p,"bot_id":bot,
        "trial_id":trial["target_id"],"expected":1}),
    );
    assert_eq!(live_config(&db.db, O, p, &bot).unwrap()["version"], 1);
    let activated = call(
        &mut db,
        Some(p),
        enable(&bot, trial["target_id"].as_str().unwrap(), 2, 1),
    );
    assert_eq!(activated["binding"]["status"], "verified");
    assert_eq!(activated["binding"]["phase"], "verified");
    let card = db
        .bot_read(&c, &json!({"action":"bot.binding.get","bot_id":bot}))
        .unwrap();
    assert_eq!(card["skills"][0]["digest"], saved["digest"]);
    assert_eq!(card["skills"][0]["checks"], json!(["coverage"]));

    let footprint = handoff_footprint;
    let before = footprint(&db);
    let mut held = vec![];
    for kind in ["new_member", "routine"] {
        let req = json!({"action":"learning.propose","domain":"project","expected":0,"kind":kind,
            "content":"核实交付条件","source":source["target"],"source_rev":1});
        held.push(prepare(&db, &c, req.clone()));
        save(&mut db, &c, req);
    }
    assert_eq!(before, footprint(&db));
    assert_eq!(list(&db, &c).as_array().unwrap().len(), 3);
    withdraw(&mut db, &accepted["artifacts"][0]);
    for pending in held {
        assert!(db
            .learning_commit(&c, pending, &nonce().unwrap(), NOW)
            .is_err());
    }
    assert_eq!(before, footprint(&db));
    assert_eq!(list(&db, &c), json!([]));
    assert!(db.learning_read(&c, &preview(&accepted)).is_err());
    assert!(skill(&mut db, key).is_err());
    assert!(live_config(&db.db, O, p, &bot).is_err());
    assert_eq!(counts(&db), (0, 1, 1));
}
