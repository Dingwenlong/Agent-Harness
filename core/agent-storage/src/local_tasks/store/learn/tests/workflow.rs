//! Production review, selection and approval paths, on an isolated CTSK 11.
mod drift;
mod prior;
mod recall;
use super::*;
use crate::local_tasks::authority::{nonce, ExecutionAuthority};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

fn connect(db: &mut Store) -> (bots::Caller, Arc<AtomicBool>) {
    db.bind_authority(ExecutionAuthority::desktop(&digest(&"workflow.fixture"), OWNER).unwrap());
    let live = Arc::new(AtomicBool::new(true));
    db.enable_learning_recall(live.clone()).unwrap();
    (db.bot_caller(Some(project_id(OWNER)), true).unwrap(), live)
}

fn fixture() -> (Profile, Store, bots::Caller, Value, Arc<AtomicBool>) {
    let profile = Profile::new();
    let mut db = profile.open();
    db.upgrade_test_v9().unwrap();
    db.upgrade_test_v10().unwrap();
    let original = local(&mut db, 1, true);
    let version = call(
        &mut db,
        json!({"op":"draft","task":original,"name":"核对","checks":["order"]}),
    )
    .unwrap();
    call(&mut db, cmd("approve", &version)).unwrap();
    call(&mut db, cmd("load", &version)).unwrap();
    local(&mut db, 2, false); // Old rows confer neither promotion nor a failure.
    db.upgrade_test_v11().unwrap();
    let (c, live) = connect(&mut db);
    (profile, db, c, version, live)
}
fn proposal(task: &str, kind: &str) -> Value {
    json!({"action":"learning.propose","domain":"project","kind":"workflow","expected":0,
      "task":task,"usage":kind,"content":"coverage"})
}
fn withdraw(task: &str) -> Value {
    json!({"action":"learning.withdraw","domain":"project","kind":"workflow","expected":1,"task":task})
}
fn list(db: &Store, c: &bots::Caller) -> Vec<Value> {
    db.learning_read(
        c,
        &json!({"action":"learning.list","kind":"workflow","domain":"project"}),
    )
    .unwrap()["items"]
        .as_array()
        .unwrap()
        .clone()
}
fn now(db: &Store) -> i64 {
    db.db
        .query_row(
            "SELECT CAST(unixepoch('subsec')*1000 AS INTEGER)",
            [],
            |r| r.get(0),
        )
        .unwrap()
}
fn prepare(db: &Store, c: &bots::Caller, r: &Value) -> Result<bots::Intent> {
    db.learning_prepare(c, &nonce().unwrap()[..32], r, now(db))
}
#[track_caller]
fn submit(db: &mut Store, c: &bots::Caller, r: Value) -> Value {
    let i = prepare(db, c, &r).unwrap();
    db.learning_commit(c, i, &nonce().unwrap(), now(db))
        .unwrap()
}
#[test]
fn workflow_consecutive_confirmations_only_and_restart_with_reversible_quarantine() {
    let (profile, mut db, c, skill, live) = fixture();
    assert!(list(&db, &c).is_empty());
    let a = local(&mut db, 11, false);
    let b = local(&mut db, 12, false);
    let d = local(&mut db, 13, false);
    let e = local(&mut db, 14, true);
    assert!(prepare(&db, &c, &proposal(&e, "failure")).is_err());
    assert!(prepare(&db, &c, &proposal(&a, "cancelled")).is_err());
    let receipt = submit(&mut db, &c, proposal(&a, "failure"));
    assert_eq!(receipt["revision"], 1);
    // The real success postdates all three rejections. Confirming those
    // rejections in reverse order must not create a later failure streak.
    submit(&mut db, &c, proposal(&d, "failure"));
    submit(&mut db, &c, proposal(&b, "failure"));
    let rows = list(&db, &c);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows.iter().filter(|r| r["candidate"] == true).count(), 1);
    assert_eq!(rows[0]["failures"], 0);
    assert_eq!(rows[0]["state"], "active");
    let keys = (31..34)
        .map(|i| local(&mut db, i, false))
        .collect::<Vec<_>>();
    let key = &nonce().unwrap()[..32];
    let r = proposal(&keys[0], "failure");
    let i = db.learning_prepare(&c, key, &r, now(&db)).unwrap();
    let retry = db.learning_prepare(&c, key, &r, now(&db)).unwrap();
    let conflict = db
        .learning_prepare(&c, key, &proposal(&keys[0], "veto"), now(&db))
        .unwrap();
    let pending = prepare(&db, &c, &proposal(&keys[1], "failure")).unwrap();
    let saved = db
        .learning_commit(&c, i, &nonce().unwrap(), now(&db))
        .unwrap();
    assert_eq!(
        db.learning_commit(&c, retry, &nonce().unwrap(), now(&db)),
        Ok(saved)
    );
    assert_eq!(
        db.learning_commit(&c, conflict, &nonce().unwrap(), now(&db)),
        Err(CONFLICT)
    );
    assert_eq!(
        db.learning_commit(&c, pending, &nonce().unwrap(), now(&db)),
        Err(STALE)
    );
    assert_eq!(list(&db, &c)[0]["failures"], 1);
    submit(&mut db, &c, proposal(&keys[1], "failure"));
    assert_eq!(list(&db, &c)[0]["state"], "downranked");
    assert!(selected(&db).unwrap().is_some());
    let pending = prepare(&db, &c, &proposal(&keys[2], "failure")).unwrap();
    live.store(false, Ordering::Release);
    assert!(db
        .learning_commit(&c, pending, &nonce().unwrap(), now(&db))
        .is_err());
    live.store(true, Ordering::Release);
    submit(&mut db, &c, proposal(&keys[2], "failure"));
    assert!(selected(&db).unwrap().is_none());
    assert!(call(&mut db, cmd("method", &skill)).is_err());
    drop(db);
    let mut db = Store::existing(
        &profile.0.join("project-tasks/tasks.sqlite3"),
        OWNER,
        crate::local_tasks::test_executors(),
    )
    .unwrap();
    let (c, _live) = connect(&mut db);
    let rows = list(&db, &c);
    assert_eq!(rows[0]["state"], "quarantined");
    assert_eq!(rows.iter().filter(|r| r["candidate"] == true).count(), 1);
    let mut maintenance = c.clone();
    maintenance.enabled = false;
    assert!(prepare(&db, &maintenance, &withdraw(&keys[0])).is_err());
    submit(&mut db, &c, withdraw(&keys[2]));
    assert_eq!(list(&db, &c)[0]["state"], "downranked");
    submit(&mut db, &c, withdraw(&keys[1]));
    assert_eq!(list(&db, &c)[0]["state"], "active");
    assert!(prepare(&db, &c, &proposal(&keys[1], "failure")).is_err());
}

#[test]
fn workflow_archived_review_counts_neither_failures_nor_candidates_but_preserves_a_veto() {
    let (_p, mut db, c, skill, _live) = fixture();
    let space = project_id(OWNER);
    let sid = format!("{:032x}", 201);
    db.write_session(
        serde_json::from_value(json!({"space":space,"id":sid,"generation":0,
        "goal":"","model":"auto","kind":"","sources":[],"message":null}))
        .unwrap(),
    )
    .unwrap();
    db.learning(&space, &sid, "learn", cmd("load", &skill))
        .unwrap();
    let a = local_in_session(&mut db, 11, false, "打包；发货", &sid);
    let veto = local_in_session(&mut db, 12, false, "检查；签字", &sid);
    let b = local(&mut db, 13, false);
    submit(&mut db, &c, proposal(&a, "failure"));
    let before = prepare(&db, &c, &proposal(&b, "failure")).unwrap();
    let generation = sessions::head(&db.db, OWNER, &space, &sid).unwrap().0;
    db.archive(&space, &sid, generation, true).unwrap();
    assert_eq!(
        db.learning_commit(&c, before, &nonce().unwrap(), now(&db)),
        Err(STALE)
    );
    submit(&mut db, &c, proposal(&b, "failure"));
    let visible = list(&db, &c);
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0]["task"], b);
    assert_eq!(visible[0]["failures"], 1);
    assert_eq!(visible[0]["candidate"], false);
    assert_eq!(visible[0]["state"], "active");
    db.archive(&space, &sid, generation + 1, false).unwrap();
    submit(&mut db, &c, proposal(&veto, "veto"));
    db.archive(&space, &sid, generation + 2, true).unwrap();
    let restricted = list(&db, &c);
    assert_eq!(restricted.len(), 1);
    assert_eq!(restricted[0]["state"], "quarantined");
    assert_eq!(restricted[0]["failures"], 1);
    assert_eq!(restricted[0]["candidate"], false);
    assert!(prepare(&db, &c, &withdraw(&veto)).is_err());
    submit(&mut db, &c, withdraw(&b));
    assert!(selected(&db).unwrap().is_none());
    db.archive(&space, &sid, generation + 3, false).unwrap();
    assert!(selected(&db).unwrap().is_none());
    submit(&mut db, &c, withdraw(&veto));
    assert!(selected(&db).unwrap().is_some());
}

#[test]
fn workflow_changed_policy_requires_review_before_lifting_a_veto() {
    let (_p, mut db, c, _skill, _live) = fixture();
    let a = local(&mut db, 11, false);
    submit(&mut db, &c, proposal(&a, "veto"));
    let stale = prepare(&db, &c, &withdraw(&a)).unwrap();
    let space = project_id(OWNER);
    let current = db.context(json!({"action":"get","space":space})).unwrap();
    let mut settings = current["settings"].clone();
    settings["inspector"] = json!(true);
    db.context(
        json!({"action":"set","space":space,"revision":current["revision"],"settings":settings}),
    )
    .unwrap();
    assert_eq!(
        db.learning_commit(&c, stale, &nonce().unwrap(), now(&db)),
        Err(STALE)
    );
    let rows = list(&db, &c);
    assert_eq!(rows[0]["changed"], true);
    assert_eq!(rows[0]["state"], "quarantined");
    assert_eq!(rows[0]["gate"], "blocked");
    assert_eq!(rows[0]["candidate"], false);
    assert!(selected(&db).unwrap().is_none());
}

#[test]
fn workflow_veto_survives_another_withdrawal_and_independent_quarantine() {
    let (_p, mut db, c, _, _live) = fixture();
    let a = local(&mut db, 11, false);
    let b = local(&mut db, 12, false);
    submit(&mut db, &c, proposal(&a, "failure"));
    submit(&mut db, &c, proposal(&b, "veto"));
    assert!(selected(&db).unwrap().is_none());
    submit(&mut db, &c, withdraw(&a));
    let rows = list(&db, &c);
    assert_eq!(rows[0]["verdict"], "veto");
    assert_eq!(rows[0]["failures"], 0);
    assert_eq!(rows[0]["state"], "quarantined");
    // Simulate independent governance in the same quality register.
    db.db
        .execute(
            "UPDATE skills SET quality_state='quarantined',quality_revision=quality_revision+1",
            [],
        )
        .unwrap();
    submit(&mut db, &c, withdraw(&b));
    assert!(selected(&db).unwrap().is_none());
}

#[test]
fn workflow_shared_approval_loses_exact_witness_and_candidate_regression_is_blocked() {
    let (_p, mut db, c, skill, _live) = fixture();
    let space = project_id(OWNER);
    let bot =
        bots::call(&mut db, None, json!({"action":"bot.create","label":"复验"}))["bot_id"].clone();
    let grant = |spec: &Value| {
        json!({"action":"learning.propose","domain":"project","expected":0,"kind":"method",
        "method":{"kind":"skill","id":spec["slug"],"version":spec["version"],"digest":spec["digest"]},"usage":"shared","recipient":bot})
    };
    let first = local(&mut db, 11, true);
    local(&mut db, 12, true);
    assert!(prepare(&db, &c, &grant(&skill)).is_err());
    let extra = local_goal(&mut db, 13, true, "重复；重复；另项");
    submit(&mut db, &c, grant(&skill));
    let key = bots::method_scope::Key::from_spec(&grant(&skill)["method"]).unwrap();
    let check = |db: &Store| key.check(&db.db, OWNER, &space, bot.as_str().unwrap());
    check(&db).unwrap();
    local_goal(&mut db, 14, true, "后来；后来；另项");
    check(&db).unwrap();
    let row = db.detail(&space, &extra).unwrap();
    let a = &row["artifacts"][0];
    db.outcomes(json!({"space":space,"action":"withdraw","artifact":a["artifact"],"version":a["version"],"hash":a["hash"],"decision":a["decision"]})).unwrap();
    assert!(check(&db).is_err());
    let next = call(
        &mut db,
        json!({"op":"draft","task":first,"name":"核对","checks":["coverage"]}),
    )
    .unwrap();
    assert_eq!(selected(&db).unwrap().unwrap()["version"], 1);
    call(&mut db, cmd("approve", &next)).unwrap();
    call(&mut db, cmd("load", &next)).unwrap();
    local(&mut db, 15, true);
    local_goal(&mut db, 16, true, "重复；重复；另项");
    local(&mut db, 17, false);
    let rows = list(&db, &c);
    assert_eq!(rows[0]["scenarios"], 2);
    assert_eq!(rows[0]["gate"], "regression");
    assert!(prepare(&db, &c, &grant(&next)).is_err());
}

#[test]
fn workflow_legacy_shared_method_keeps_card_and_only_allows_tightening() {
    let (_p, mut db, c, skill, _live) = fixture();
    let space = project_id(OWNER);
    local(&mut db, 820, true);
    local_goal(&mut db, 821, true, "核实；核实；整理");
    let create = |db: &mut Store, label: &str| {
        bots::call(db, None, json!({"action":"bot.create","label":label}))["bot_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let current = create(&mut db, "本次核准");
    let old = create(&mut db, "存量共享");
    let method = json!({"kind":"skill","id":skill["slug"],"version":1,"digest":skill["digest"]});
    let grant = |bot: &str, usage: &str| {
        json!({"action":"learning.propose","domain":"project","expected":0,"kind":"method",
            "method":method,"usage":usage,"recipient":bot})
    };
    submit(&mut db, &c, grant(&current, "shared"));
    let key = bots::method_scope::Key::from_spec(&method).unwrap();
    // Recreate the old shape under the original constraints. The second
    // recipient has a grant, but no promotion evidence of their own.
    let target = digest(&("method.decision.v1", OWNER, &space, &key, &old, "shared"));
    let inserted = db.db.execute(
        "INSERT INTO learning_decision(owner_id,space_id,domain,registration,op_key,action,kind,
         target,revision,expected,request_digest,decision_digest,result_digest,accepted_ms,draft_json,policy_revision)
         SELECT owner_id,space_id,domain,registration,?1,action,kind,?2,revision,expected,
         request_digest,decision_digest,ctsk9_sha256(json_array(domain,kind,?2,revision,action,
            request_digest,decision_digest,json_remove(draft_json,'$.restrictions') || '')),
         accepted_ms,json_remove(draft_json,'$.restrictions'),policy_revision
         FROM learning_decision WHERE kind='method' AND action='learning.propose'",
        rusqlite::params![&nonce().unwrap()[..32], target],
    ).unwrap();
    assert_eq!(inserted, 1);
    let card = |db: &Store, bot: &str| {
        db.learning_read(
            &c,
            &json!({"action":"learning.list","domain":"project","recipient":bot}),
        )
        .unwrap()["methods"][0]
            .clone()
    };
    let row = card(&db, &old);
    assert_eq!(row["gate"], "eligible");
    assert_eq!(row["granted"], true);
    assert_eq!(row["retired"], true);
    assert_eq!(row["body"], "");
    assert_eq!(row["checks"], json!([]));
    assert!(row.get("promotion").is_none() && row.get("source_task").is_none());
    assert_eq!(key.check(&db.db, OWNER, &space, &old), Err(DENIED));
    assert!(prepare(&db, &c, &grant(&old, "shared")).is_err());
    submit(&mut db, &c, grant(&old, "remove"));
    assert_eq!(card(&db, &old)["disabled"], true);
    key.check(&db.db, OWNER, &space, &current).unwrap();
    assert_ne!(card(&db, &current)["retired"], true);
}

#[test]
fn workflow_promotion_retraction_blocks_member_review_and_derived_memory() {
    let (_p, mut db, c, skill, _live) = fixture();
    let space = project_id(OWNER);
    local(&mut db, 810, true);
    let witness = local_goal(&mut db, 811, true, "复核；复核；交付");
    let bot = bots::call(
        &mut db,
        None,
        json!({"action":"bot.create","label":"清单助理"}),
    )["bot_id"]
        .as_str()
        .unwrap()
        .to_owned();
    submit(
        &mut db,
        &c,
        json!({"action":"learning.propose","domain":"project","expected":0,
        "kind":"method","method":{"kind":"skill","id":skill["slug"],"version":1,"digest":skill["digest"]},
        "usage":"shared","recipient":bot}),
    );
    // The later root would qualify for a new proposal, never the old grant.
    local_goal(&mut db, 812, true, "验收；验收；交付");
    let draft = bots::call(
        &mut db,
        None,
        json!({"action":"bot.revision.save","bot_id":bot,
        "expected":0,"base_version":0,"role":"整理清单","instructions":"保留顺序。",
        "deliverable":"清单","requirements":["不添加项目"]}),
    )["target_id"]
        .clone();
    let trial = bots::call(
        &mut db,
        Some(&space),
        json!({"action":"bot.trial","bot_id":bot,
        "draft_id":draft,"draft_rev":1,"expected":0,"sample":"核对库存；整理物料",
        "skills":[{"slug":skill["slug"],"version":1,"digest":skill["digest"]}]}),
    )["target_id"]
        .clone();
    bots::call(
        &mut db,
        None,
        json!({"action":"bot.revision.publish","bot_id":bot,
        "space":space,"trial_id":trial,"expected":0}),
    );
    bots::call(
        &mut db,
        Some(&space),
        bots::enable(&bot, trial.as_str().unwrap(), 1, 0),
    );
    let task = legacy::delegate(&mut db, &space, &bot, 813);
    let pending = legacy::delegate(&mut db, &space, &bot, 814);
    legacy::accept(&mut db, &space, &task).unwrap();
    let preview = json!({"action":"learning.preview","domain":"project","task":task});
    db.learning_read(&c, &preview).unwrap();
    let source = submit(
        &mut db,
        &c,
        json!({"action":"learning.propose","domain":"project",
        "task":task,"expected":0}),
    );
    submit(
        &mut db,
        &c,
        json!({"action":"memory.correct","domain":"project","expected":0,
        "source":source["target"],"source_rev":1,"content":"检查交付项","usage":"detail"}),
    );
    let items = |db: &Store| {
        db.learning_read(&c, &json!({"action":"memory.list","domain":"project"}))
            .unwrap()["items"]
            .clone()
    };
    assert_eq!(items(&db).as_array().unwrap().len(), 2);
    let catalog = |db: &Store, page: i64| {
        db.learning_read(
            &c,
            &json!({"action":"learning.list","domain":"project","recipient":bot,"page":page}),
        )
        .unwrap()
    };
    let before = catalog(&db, 0);
    assert!(before["history"]
        .as_array()
        .unwrap()
        .iter()
        .any(|h| h["task"] == task));
    let row = db.detail(&space, &witness).unwrap();
    let a = &row["artifacts"][0];
    db.outcomes(
        json!({"space":space,"action":"withdraw","artifact":a["artifact"],
        "version":a["version"],"hash":a["hash"],"decision":a["decision"]}),
    )
    .unwrap();
    let after = catalog(&db, 0);
    let card = &after["methods"][0];
    assert_eq!(card["gate"], "eligible");
    assert_eq!(card["retired"], true);
    assert_eq!(card["body"], "");
    assert_eq!(card["checks"], json!([]));
    assert!(card.get("promotion").is_none() && card.get("source_task").is_none());
    let mut expected = before["history"].clone();
    for row in expected.as_array_mut().unwrap() {
        row["retired"] = json!(true);
    }
    assert_eq!(after["history"], expected);
    assert_eq!(catalog(&db, 1)["history"], expected);
    assert!(legacy::accept(&mut db, &space, &pending).is_err());
    assert!(db.learning_read(&c, &preview).is_err());
    assert_eq!(items(&db), json!([]));
    assert_eq!(db.detail(&space, &task).unwrap()["outcome"], "accepted");
}
