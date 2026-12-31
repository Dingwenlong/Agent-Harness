use super::*;
mod subscriptions;
mod visibility;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

const MISSING: &str = "ERR_REQUIRED_CONTEXT_UNAVAILABLE";

fn enabled(db: &mut Store) -> Arc<AtomicBool> {
    let gate = Arc::new(AtomicBool::new(true));
    db.enable_learning_recall(gate.clone()).unwrap();
    gate
}
fn upgrade(db: &mut Store) {
    db.upgrade_test_v9().unwrap();
    db.upgrade_test_v10().unwrap();
    db.upgrade_test_v11().unwrap();
    enabled(db);
}
fn reopen(profile: &Profile) -> Store {
    let mut db = Store::existing(
        &profile.0.join("project-tasks/tasks.sqlite3"),
        OWNER,
        crate::local_tasks::test_executors(),
    )
    .unwrap();
    enabled(&mut db);
    db
}
fn fork(db: &mut Store, d: &Draft, i: usize) -> Draft {
    let mut next = d.clone();
    next.id = format!("{:032x}", i + 200);
    next.session = format!("{:032x}", i + 400);
    next.generation = db
        .write_session(writing(
            &next.space,
            &next.session,
            0,
            "",
            Some((&next.goal, false)),
        ))
        .unwrap()
        .as_i64();
    next
}
fn queue(db: &mut Store, d: &Draft) -> Value {
    let p = db.preview(d).unwrap();
    db.submit(d, p["digest"].as_str().unwrap()).unwrap()
}
fn resize(db: &mut Store, d: &Draft, revision: i64, bytes: i64) -> Result<Value> {
    db.context(json!({"action":"capacity","space":d.space,"revision":revision,"bytes":bytes}))
}
fn retire(studio: &mut Studio, a: &Value) {
    studio
        .library(Command::LibraryReview {
            scope: a["scope"].as_str().unwrap().to_owned(),
            ids: vec![a["id"].as_i64().unwrap()],
            decision: AtomDecision::Retire,
        })
        .unwrap();
}

#[test]
fn pinned_and_current_share_no_fallback_after_reopen() {
    let profile = Profile::new();
    let (mut db, mut studio, mut d) = profile.open();
    upgrade(&mut db);
    let first = "首版核对红色物料。";
    let src = note(&mut studio, first, None);
    let v1 = propose(&mut studio, &d.space, first, src);
    let seal = approve(&mut studio, &v1);
    d.knowledge = vec![format!("fixed:{seal}")];
    let approval = db.preview(&d).unwrap()["digest"]
        .as_str()
        .unwrap()
        .to_owned();
    let fixed = db.submit(&d, &approval).unwrap();
    let mut cur = fork(&mut db, &d, 1);
    cur.knowledge = vec![format!("current:{seal}")];
    let current = queue(&mut db, &cur);
    let mut opt = fork(&mut db, &d, 2);
    opt.knowledge = vec![format!("optional:{seal}")];
    let optional = queue(&mut db, &opt);
    let second = "改版核对蓝色物料。";
    let src2 = note(&mut studio, second, Some(src));
    let v2 = propose(&mut studio, &d.space, second, src2);
    let fresh = approve(&mut studio, &v2);
    let mut late = fork(&mut db, &d, 3);
    assert_eq!(db.preview(&late), Err(MISSING));
    late.knowledge = vec![format!("current:{fresh}")];
    let latest = queue(&mut db, &late);
    drop(db);
    let mut db = reopen(&profile);
    assert_eq!(db.control(control(&current, "advance", 1)), Err(MISSING));
    let blocked = db.detail(&cur.space, &cur.id).unwrap();
    assert_eq!(blocked["spent"], 0);
    assert_eq!(blocked["routing"]["knowledgeBlocked"], true);
    assert!(!blocked.to_string().contains(first));
    let result = db.control(control(&fixed, "advance", 2)).unwrap();
    assert_eq!(result["routing"]["knowledge"][0]["sourceVersion"], 1);
    assert!(result["output"].as_str().unwrap().contains(first));
    assert!(!result.to_string().contains(second));
    assert_eq!(db.submit(&d, &approval).unwrap()["id"], d.id);
    let newer = db.control(control(&latest, "advance", 3)).unwrap();
    assert_eq!(newer["routing"]["knowledge"][0]["sourceVersion"], 2);
    assert!(newer["output"].as_str().unwrap().contains(second));
    let absent = db.control(control(&optional, "advance", 4)).unwrap();
    assert_eq!(
        absent["routing"]["knowledgePolicy"][0]["status"],
        "unavailable"
    );
    assert_eq!(absent["routing"]["knowledge"], json!([]));
    assert!(!absent.to_string().contains(first));
    assert!(!absent.to_string().contains(second));
    retire(&mut studio, &v1);
    drop(db);
    let db = reopen(&profile);
    assert!(db.detail(&d.space, &d.id).is_err());
    assert!(outcomes::readable(&db.db, OWNER, &d.space, &d.id).is_err());
    assert!(!db.files().unwrap().to_string().contains(first));
    assert_eq!(
        db.detail(&late.space, &late.id).unwrap()["output"],
        newer["output"]
    );
    assert_eq!(
        db.detail(&opt.space, &opt.id).unwrap()["routing"],
        absent["routing"]
    );
}

#[test]
fn runtime_shrink_reserves_required_first_and_cannot_expand_an_approval() {
    let profile = Profile::new();
    let (mut db, mut studio, mut d) = profile.open();
    upgrade(&mut db);
    let required = "确认必须满足的约束。";
    let extra = "额外说明不得静默加入。";
    let a = note(&mut studio, required, None);
    let b = note(&mut studio, extra, None);
    let a = propose(&mut studio, &d.space, required, a);
    let b = propose(&mut studio, "personal", extra, b);
    let one = approve(&mut studio, &a);
    let two = approve(&mut studio, &b);
    d.knowledge = vec![format!("current:{one}")];
    let exact = db.preview(&d).unwrap()["routing"]["knowledge"]
        .to_string()
        .len() as i64;
    d.knowledge.insert(0, format!("optional:{two}"));
    let p = db.preview(&d).unwrap();
    let challenge = p["digest"].as_str().unwrap();
    assert_eq!(p["routing"]["knowledgePolicy"][0]["status"], "used");
    assert_eq!(resize(&mut db, &d, 1, 8001), Err(INVALID));
    assert_eq!(resize(&mut db, &d, 1, -1), Err(INVALID));
    assert_eq!(
        resize(&mut db, &d, 1, exact).unwrap()["knowledgeCapacity"]["revision"],
        2
    );
    assert_eq!(resize(&mut db, &d, 1, 0), Err(STALE));
    assert_eq!(db.submit(&d, challenge), Err(STALE));
    let omitted = queue(&mut db, &d);
    assert_eq!(
        omitted["routing"]["knowledgePolicy"][0]["status"],
        "capacity"
    );
    resize(&mut db, &d, 2, 8000).unwrap();
    let next = fork(&mut db, &d, 5);
    let queued = queue(&mut db, &next);
    let third = fork(&mut db, &d, 6);
    let blocked = queue(&mut db, &third);
    resize(&mut db, &d, 3, exact - 1).unwrap();
    drop(db);
    let mut db = reopen(&profile);
    assert_eq!(db.control(control(&blocked, "advance", 5)), Err(MISSING));
    assert_eq!(db.detail(&third.space, &third.id).unwrap()["spent"], 0);
    resize(&mut db, &d, 4, exact).unwrap();
    let result = db.control(control(&queued, "advance", 6)).unwrap();
    assert_eq!(
        result["routing"]["knowledgePolicy"][0]["status"],
        "capacity"
    );
    assert_eq!(result["routing"]["knowledgePolicy"][1]["status"], "used");
    assert_eq!(result["routing"]["knowledge"][0]["seal"], one);
    assert!(!result.to_string().contains(extra));
    assert!(result["output"].as_str().unwrap().contains(required));
    resize(&mut db, &d, 5, 8000).unwrap();
    let first = db.control(control(&omitted, "advance", 7)).unwrap();
    assert_eq!(first["routing"]["knowledgePolicy"][0]["status"], "capacity");
    assert!(!first.to_string().contains(extra));
    drop(db);
    let db = reopen(&profile);
    assert_eq!(
        db.detail(&next.space, &next.id).unwrap()["routing"],
        result["routing"]
    );
}

#[test]
fn disabled_and_malformed_citation_policies_fail_closed() {
    let profile = Profile::new();
    let (mut db, mut studio, mut d) = profile.open();
    let text = "精确引用";
    let id = note(&mut studio, text, None);
    let a = propose(&mut studio, &d.space, text, id);
    let seal = approve(&mut studio, &a);
    d.knowledge = vec![format!("fixed:{seal}")];
    assert_eq!(db.preview(&d), Err(DENIED));
    assert_eq!(resize(&mut db, &d, 1, 1), Err(DENIED));
    upgrade(&mut db);
    let gate = enabled(&mut db);
    for dirty in [
        "fixed:bad",
        "optional:1234",
        "fake:",
        "\r\n",
        "\u{85}",
        "\u{feff}",
        "\u{202e}",
        "\u{2069}",
        "\u{7f}",
        "\0",
        " ",
    ] {
        d.knowledge = vec![format!("optional:{dirty}{seal}")];
        assert_eq!(db.preview(&d), Err(INVALID));
    }
    d.knowledge = vec![format!("current:{seal}"), format!("optional:{seal}")];
    assert_eq!(db.preview(&d), Err(INVALID));
    d.knowledge = vec![format!("fixed:{seal}")];
    let row = queue(&mut db, &d);
    gate.store(false, Ordering::Release);
    assert_eq!(db.control(control(&row, "advance", 8)), Err(DENIED));
    assert_eq!(resize(&mut db, &d, 1, 1), Err(DENIED));
    assert!(!db
        .detail(&d.space, &d.id)
        .unwrap()
        .to_string()
        .contains(text));
}

#[test]
fn retired_fixed_reference_blocks_two_hops_and_never_crosses_projects() {
    let profile = Profile::new();
    let (mut db, mut studio, mut d) = profile.open();
    upgrade(&mut db);
    db.create_space(OTHER, "另一项目").unwrap();
    let body = "同名项目材料，撤回后不得再用。";
    let src = note(&mut studio, body, None);
    let foreign = propose(&mut studio, OTHER, body, src);
    let seal = approve(&mut studio, &foreign);
    d.knowledge = vec![format!("fixed:{seal}")];
    assert_eq!(db.preview(&d), Err(MISSING));
    d.knowledge = vec![format!("optional:{seal}")];
    let denied = db.preview(&d).unwrap();
    assert!(!denied.to_string().contains(body));
    assert_eq!(
        denied["routing"]["knowledgePolicy"][0]["status"],
        "unavailable"
    );
    let a = propose(&mut studio, &d.space, body, src);
    let local = approve(&mut studio, &a);
    d.knowledge = vec![format!("fixed:{local}")];
    let mut row = queue(&mut db, &d);
    let mut ids = vec![d.id.clone()];
    for n in 0..2 {
        let out = db.control(control(&row, "advance", 10 + n)).unwrap();
        let reviewed = db
            .review(
                &d.space,
                out["id"].as_str().unwrap(),
                out["revision"].as_i64().unwrap(),
                out["hash"].as_str().unwrap(),
                true,
            )
            .unwrap();
        let item = &reviewed["artifacts"][0];
        let original = db
            .outcomes(
                json!({"action":"read","space":item["space"],"artifact":item["artifact"],
             "version":item["version"],"hash":item["hash"],"decision":item["decision"]}),
            )
            .unwrap();
        let mut next = d.clone();
        next.id = format!("{:032x}", 600 + n);
        next.session = format!("{:032x}", 700 + n);
        next.knowledge.clear();
        next.action = "report".into();
        next.goal = format!("汇总验收结果 {n}");
        let filename = if original["kind"] == "message" {
            "message.md"
        } else {
            original["filename"].as_str().unwrap()
        };
        next.sources = vec![crate::local_tasks::Source {
            name: filename.into(),
            text: original["output"].as_str().unwrap().into(),
        }];
        next.bindings = vec![crate::local_tasks::OutcomeBinding {
            index: 0,
            artifact: original["artifact"].as_str().unwrap().into(),
            version: original["version"].as_i64().unwrap(),
            hash: original["hash"].as_str().unwrap().into(),
            decision: original["decision"].as_i64().unwrap(),
            purpose: "input".into(),
        }];
        let input = json!({"space":next.space,"id":next.session,"generation":0,"goal":"","model":"auto",
            "kind":next.action,"sources":next.sources,"bindings":next.bindings,"message":{"goal":next.goal,"edit":false,"response":"核对交付"}});
        next.generation = db
            .write_session(serde_json::from_value(input).unwrap())
            .unwrap()
            .as_i64();
        row = queue(&mut db, &next);
        ids.push(next.id);
    }
    for id in &ids {
        assert!(db.detail(&d.space, id).is_ok());
    }
    visibility::degraded_center(&profile, &db, &d, &[]);
    retire(&mut studio, &a);
    drop(db);
    let mut db = reopen(&profile);
    for id in &ids {
        assert!(db.detail(&d.space, id).is_err());
        assert!(outcomes::readable(&db.db, OWNER, &d.space, id).is_err());
    }
    let revoked = visibility::center_page(&db, &d.space, "");
    assert_eq!(revoked["coverage"], "full");
    assert_eq!(revoked["counts"]["all"], 0);
    assert_eq!(revoked["rows"], json!([]));
    assert!(db.control(control(&row, "advance", 20)).is_err());
    assert!(!db.files().unwrap().to_string().contains(body));
}
#[test]
fn amended_task_never_adds_a_previously_skipped_optional_reference() {
    let profile = Profile::new();
    let (mut db, mut studio, mut d) = profile.open();
    upgrade(&mut db);
    let text = "不允许在修改时静默加入。";
    let id = note(&mut studio, text, None);
    let a = propose(&mut studio, &d.space, text, id);
    let seal = approve(&mut studio, &a);
    d.knowledge = vec![format!("optional:{seal}")];
    resize(&mut db, &d, 1, 0).unwrap();
    let row = queue(&mut db, &d);
    assert_eq!(row["routing"]["knowledgePolicy"][0]["status"], "capacity");
    resize(&mut db, &d, 2, 8000).unwrap();
    let held = db.control(control(&row, "pause", 120)).unwrap();
    let mut c = control(&held, "amend", 121);
    c.goal = Some("修改清单；再核对".into());
    c.hold = Some(format!("{:032x}", 120));
    let updated = db.control(c).unwrap();
    assert_eq!(
        updated["routing"]["knowledgePolicy"][0]["status"],
        "capacity"
    );
    let out = db.control(control(&updated, "advance", 122)).unwrap();
    assert_eq!(out["routing"]["knowledge"], json!([]));
    assert!(!out.to_string().contains(text));
}
#[test]
fn amendment_reports_capacity_when_a_live_optional_citation_no_longer_fits() {
    let profile = Profile::new();
    let (mut db, mut studio, mut d) = profile.open();
    upgrade(&mut db);
    let text = "首轮确实使用的可选依据。";
    let source = note(&mut studio, text, None);
    let v1 = propose(&mut studio, &d.space, text, source);
    let seal = approve(&mut studio, &v1);
    d.knowledge = vec![format!("optional:{seal}")];
    let row = queue(&mut db, &d);
    let first = db.control(control(&row, "advance", 141)).unwrap();
    assert!(first["output"].as_str().unwrap().contains(text));
    let held = db.control(control(&first, "pause", 142)).unwrap();
    resize(&mut db, &d, 1, 0).unwrap();
    let mut change = control(&held, "amend", 143);
    change.goal = Some("更新清单；确认日期".into());
    change.hold = Some(format!("{:032x}", 142));
    let queued = db.control(change).unwrap();
    assert_eq!(queued["attempt"], 2);
    assert_eq!(
        queued["routing"]["knowledgePolicy"][0]["status"],
        "capacity"
    );
    resize(&mut db, &d, 2, 8000).unwrap();
    let second = db.control(control(&queued, "advance", 144)).unwrap();
    assert_eq!(second["state"], "completed");
    assert_eq!(second["routing"]["knowledge"], json!([]));
    assert_eq!(
        second["routing"]["knowledgePolicy"][0]["status"],
        "capacity"
    );
    assert!(!second["output"].as_str().unwrap().contains(text));
    assert!(second["evidence"]
        .as_str()
        .unwrap()
        .contains("因容量不足已略过"));
}

#[test]
fn capacity_gate_loss_before_commit_rolls_back() {
    let profile = Profile::new();
    let (mut db, _, d) = profile.open();
    upgrade(&mut db);
    let gate = enabled(&mut db);
    let deactivate = gate.clone();
    db.db
        .create_scalar_function(
            "close_test_gate",
            0,
            rusqlite::functions::FunctionFlags::SQLITE_UTF8
                | rusqlite::functions::FunctionFlags::SQLITE_INNOCUOUS,
            move |_| {
                deactivate.store(false, Ordering::Release);
                Ok(0i64)
            },
        )
        .unwrap();
    db.db
        .execute_batch(
            "CREATE TEMP TRIGGER lose_gate AFTER INSERT ON feedback_events
         WHEN NEW.event_type='knowledge.capacity' BEGIN SELECT close_test_gate(); END",
        )
        .unwrap();
    assert_eq!(resize(&mut db, &d, 1, 0), Err(DENIED));
    assert!(!gate.load(Ordering::Acquire));
    gate.store(true, Ordering::Release);
    let v = db.context(json!({"action":"get","space":d.space})).unwrap();
    assert_eq!(v["knowledgeCapacity"], json!({"revision":1,"bytes":8000}));
}
