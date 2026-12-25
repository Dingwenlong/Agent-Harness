use super::*;
use crate::local_tasks::{OutcomeBinding, Source};

const OWNER: &str = "cafe0000000000000000000000000000";

struct Fixture(std::path::PathBuf);
impl Fixture {
    fn new() -> Self {
        let mut bytes = [0; 16];
        getrandom::getrandom(&mut bytes).unwrap();
        Self(std::env::temp_dir().join(format!("outcome-{}.sqlite3", sha256(&bytes))))
    }
    fn open(&self) -> Store {
        Store::open(&self.0, OWNER, true).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        for suffix in ["", "-shm", "-wal"] {
            let mut path = self.0.as_os_str().to_owned();
            path.push(suffix);
            let _ = std::fs::remove_file(path);
        }
    }
}

fn patch(n: i32) -> Draft {
    let space = project_id(OWNER);
    Draft {
        id: format!("{n:032x}"),
        session: session(OWNER, &space),
        space,
        mode: "coding".into(),
        action: "patch".into(),
        revision: 1,
        goal: "比较接口两个版本，生成补丁".into(),
        generation: Some(1),
        bindings: vec![],
        knowledge: vec![],
        policy: None,
        delivery: None,
        executor: None,
        sources: vec![
            Source {
                name: "before.rs".into(),
                text: "fn old() {}\n".into(),
            },
            Source {
                name: "after.rs".into(),
                text: "fn new() {}\n".into(),
            },
        ],
    }
}

fn reuse(n: i32, original: &Value, purpose: &str) -> Draft {
    let binding = OutcomeBinding {
        index: 0,
        artifact: field(original, "artifact").unwrap().to_owned(),
        version: number(original, "version").unwrap(),
        hash: field(original, "hash").unwrap().to_owned(),
        decision: number(original, "decision").unwrap(),
        purpose: purpose.to_owned(),
    };
    let name = if original["kind"] == "message" {
        "message.md"
    } else {
        field(original, "filename").unwrap()
    };
    Draft {
        mode: "work".into(),
        action: "report".into(),
        goal: format!("生成覆盖报告 {n}"),
        bindings: vec![binding],
        sources: vec![Source {
            name: name.into(),
            text: field(original, "output").unwrap().into(),
        }],
        ..patch(n)
    }
}

fn queue(db: &mut Store, mut d: Draft) -> Value {
    let generation = sessions::head(&db.db, OWNER, &d.space, &d.session)
        .unwrap()
        .0;
    let input = json!({"space":d.space,"id":d.session,"generation":generation,"goal":"","model":"auto",
        "kind":d.action,"sources":d.sources,"bindings":d.bindings,"message":{"goal":d.goal,"edit":false,"response":"检查交付"}});
    d.generation = db
        .write_session(serde_json::from_value(input).unwrap())
        .unwrap()
        .as_i64();
    let preview = db.preview(&d).unwrap();
    db.submit(&d, field(&preview, "digest").unwrap()).unwrap()
}
fn advance(db: &mut Store, row: &Value) -> Result<Value> {
    db.control(Control {
        space: field(row, "space")?.into(),
        id: field(row, "id")?.into(),
        revision: number(row, "revision")?,
        op_key: digest(row)[..32].to_owned(),
        action: "advance".into(),
        goal: None,
        hold: None,
        gate_guard: None,
        candidate: None,
    })
}
fn review(db: &mut Store, row: &Value, accept: bool) -> Result<Value> {
    db.review(
        field(row, "space")?,
        field(row, "id")?,
        number(row, "revision")?,
        field(row, "hash")?,
        accept,
    )
}
fn command(db: &mut Store, item: &Value, action: &str) -> Result<Value> {
    db.outcomes(
        json!({"action":action,"space":item["space"],"artifact":item["artifact"],
        "version":item["version"],"hash":item["hash"],"decision":item["decision"]}),
    )
}
fn list(db: &mut Store) -> Vec<Value> {
    db.outcomes(json!({"action":"list","space":project_id(OWNER)}))
        .unwrap()["entries"]
        .as_array()
        .unwrap()
        .clone()
}
fn count(db: &Store, table: &str) -> i64 {
    db.db
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn t21_bundle_version_handoff_retraction_and_restart() {
    let path = Fixture::new();
    let mut db = path.open();
    let queued = queue(&mut db, patch(1));
    let pair = advance(&mut db, &queued).unwrap();
    assert_eq!(pair["artifacts"].as_array().unwrap().len(), 2);
    assert_eq!(pair["artifacts"][0]["filename"], "changes.patch");
    assert_eq!(pair["artifacts"][1]["filename"], "changes-report.md");
    assert_eq!(pair["artifacts"][0]["run"], pair["artifacts"][1]["run"]);
    let pending = command(&mut db, &pair["artifacts"][1], "read").unwrap();
    assert_eq!(
        validate(&db.db, OWNER, &reuse(2, &pending, "input")),
        Err(DENIED)
    );
    let reviewed = review(&mut db, &pair, true).unwrap();
    assert_eq!(count(&db, "active_artifact_evidence"), 2);
    assert_eq!(command(&mut db, &pending, "read"), Err(STALE));
    let first = command(&mut db, &reviewed["artifacts"][1], "read").unwrap();
    assert!(field(&first, "output")
        .unwrap()
        .contains(field(&pair, "hash").unwrap()));
    let queue2 = queue(&mut db, reuse(2, &first, "revise"));
    let report = advance(&mut db, &queue2).unwrap();
    let reviewed2 = review(&mut db, &report, true).unwrap();
    let second = command(&mut db, &reviewed2["artifacts"][0], "read").unwrap();
    assert_eq!(second["learningEligible"], true);
    assert_eq!(count(&db, "active_artifact_evidence"), 3);
    assert_eq!(first["artifact"], second["artifact"]);
    assert_eq!(second["version"], 2);
    assert_ne!(first["run"], second["run"]);
    assert_ne!(first["hash"], second["hash"]);
    assert_eq!(command(&mut db, &first, "read").unwrap(), first);
    assert_eq!(
        validate(&db.db, OWNER, &reuse(3, &first, "revise")),
        Err(STALE)
    );
    let queue3 = queue(&mut db, reuse(3, &first, "input"));
    let queue4 = queue(&mut db, reuse(4, &second, "input"));
    assert_eq!(queue3["sources"][0]["text"], first["output"]);
    drop(db);
    let mut db = path.open();
    assert_eq!(list(&mut db).len(), 3);
    assert_eq!(count(&db, "artifact_inputs"), 3);
    assert_eq!(count(&db, "projection_deliveries"), 0);
    let withdrawn = command(&mut db, &first, "withdraw").unwrap();
    assert_eq!(withdrawn["status"], "withdrawn");
    assert_eq!(command(&mut db, &first, "withdraw").unwrap(), withdrawn);
    assert_eq!(withdrawn["output"], first["output"]);
    assert_eq!(command(&mut db, &second, "read").unwrap()["usable"], false);
    assert_eq!(count(&db, "feedback_events"), 3);
    assert_eq!(count(&db, "evidence_candidates"), 3);
    assert_eq!(count(&db, "active_artifact_evidence"), 0);
    assert_eq!(withdrawn["learningEligible"], false);
    assert_eq!(
        command(&mut db, &second, "read").unwrap()["learningEligible"],
        false
    );
    assert_eq!(advance(&mut db, &queue3), Err(DENIED));
    assert_eq!(advance(&mut db, &queue4), Err(DENIED));
    assert_eq!(review(&mut db, &pair, true), Err(STALE));
    assert_eq!(
        db.detail(field(&pair, "space").unwrap(), field(&pair, "id").unwrap())
            .unwrap()["outcome"],
        "inconclusive"
    );
    assert_eq!(
        db.db
            .query_row(
                "SELECT count(*) FROM tool_journal WHERE state='completed'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        2
    );
}

#[test]
fn t07_fileless_result_scope_integrity_and_cycles() {
    let path = Fixture::new();
    let mut db = path.open();
    let queued = queue(
        &mut db,
        Draft {
            delivery: Some("message".into()),
            ..patch(5)
        },
    );
    let task = advance(&mut db, &queued).unwrap();
    let task = review(&mut db, &task, true).unwrap();
    let msg = command(&mut db, &task["artifacts"][0], "read").unwrap();
    assert_eq!(list(&mut db).len(), 1);
    assert_eq!(msg["filename"], "");
    assert_eq!(msg["kind"], "message");
    assert_eq!(msg["output"], task["output"]);
    assert_eq!(db.files().unwrap(), json!([]));
    let mut invalid = reuse(6, &msg, "input");
    invalid.sources[0].text.push('x');
    assert_eq!(validate(&db.db, OWNER, &invalid), Err(DENIED));
    let mut invalid = reuse(6, &msg, "input");
    invalid.space = "11111111111111111111111111111111".into();
    assert_eq!(validate(&db.db, OWNER, &invalid), Err(DENIED));
    assert_eq!(
        validate(&db.db, OWNER, &reuse(5, &msg, "input")),
        Err(CONFLICT)
    );
    let next = queue(&mut db, reuse(6, &msg, "input"));
    let next = advance(&mut db, &next).unwrap();
    let next = review(&mut db, &next, true).unwrap();
    let report = command(&mut db, &next["artifacts"][0], "read").unwrap();
    assert_eq!(
        validate(&db.db, OWNER, &reuse(5, &report, "input")),
        Err(CONFLICT)
    );
    let queued = queue(&mut db, reuse(7, &msg, "input"));
    db.db
        .execute(
            "UPDATE deliverables SET state='invalidated' WHERE deliverable_id=?",
            [field(&msg, "artifact").unwrap()],
        )
        .unwrap();
    assert_eq!(command(&mut db, &msg, "read"), Err(DENIED));
    assert_eq!(command(&mut db, &report, "read"), Err(DENIED));
    assert_eq!(count(&db, "active_artifact_evidence"), 0);
    assert!(list(&mut db).is_empty());
    assert_eq!(db.files().unwrap(), json!([]));
    assert_eq!(
        db.detail(&project_id(OWNER), field(&next, "id").unwrap()),
        Err(DENIED)
    );
    assert_eq!(advance(&mut db, &queued), Err(DENIED));
}

#[test]
fn t21_withdrawal_between_delivery_and_review_prevents_new_contributions() {
    let path = Fixture::new();
    let mut db = path.open();
    let queued = queue(&mut db, patch(27));
    let task = advance(&mut db, &queued).unwrap();
    let task = review(&mut db, &task, true).unwrap();
    let report = command(&mut db, &task["artifacts"][1], "read").unwrap();
    let next = queue(&mut db, reuse(28, &report, "revise"));
    let next = advance(&mut db, &next).unwrap();
    let mut other = path.open();
    let space = project_id(OWNER);
    let page = db.console_snapshot(&space, console::all(), None).unwrap();
    let id = field(&next, "id").unwrap();
    let evidence = db
        .console_detail(
            &space,
            console::all(),
            console::first(&page),
            field(&task, "id").unwrap(),
        )
        .unwrap();
    assert_eq!(evidence["evidence"].as_array().unwrap().len(), 2);
    assert!(!evidence.to_string().contains("fn old"));
    command(&mut other, &task["artifacts"][0], "withdraw").unwrap();
    assert_eq!(
        db.console_detail(&space, console::all(), console::first(&page), id),
        Err("ERR_CONSOLE_STALE")
    );
    let current = db.console_snapshot(&space, console::all(), None).unwrap();
    let child = current["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap();
    assert_eq!(child["revision"], next["revision"]);
    assert_eq!(child["stage"], "invalidated");
    assert_eq!(review(&mut db, &next, true), Err(DENIED));
    assert_eq!(count(&db, "active_artifact_evidence"), 0);
    assert_eq!(
        command(&mut db, &next["artifacts"][0], "read").unwrap()["status"],
        "pending"
    );
    let declined = review(&mut db, &next, false).unwrap();
    assert_eq!(declined["artifacts"][0]["status"], "rejected");
    assert_eq!(count(&db, "active_artifact_evidence"), 0);
}

#[test]
fn t08_one_review_for_all_outputs_and_no_partial_commit() {
    let path = Fixture::new();
    let mut db = path.open();
    let queued = queue(&mut db, patch(8));
    let task = advance(&mut db, &queued).unwrap();
    db.db.execute_batch("CREATE TEMP TRIGGER crash BEFORE INSERT ON main.evidence_candidates BEGIN SELECT RAISE(ABORT,'crash'); END;").unwrap();
    assert_eq!(review(&mut db, &task, true), Err(UNAVAILABLE));
    assert_eq!(count(&db, "feedback_events"), 0);
    assert!(list(&mut db).iter().all(|v| v["status"] == "pending"));
    drop(db);
    let decide = |mut db: Store, accept| {
        let task = task.clone();
        std::thread::spawn(move || review(&mut db, &task, accept))
    };
    let a = decide(path.open(), true);
    let b = decide(path.open(), false);
    let results = [a.join().unwrap(), b.join().unwrap()];
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert!(results.contains(&Err(STALE)));
    let mut db = path.open();
    let winner = results.into_iter().find_map(Result::ok).unwrap();
    assert_eq!(count(&db, "feedback_events"), 1);
    assert!(list(&mut db)
        .iter()
        .all(|v| v["status"] == winner["outcome"]));
    assert_eq!(count(&db, "task_runs"), 1);
}

#[test]
fn t07_draft_pins_provenance_and_drops_only_revoked_references() {
    let path = Fixture::new();
    let mut db = path.open();
    let queued = queue(&mut db, patch(11));
    let task = advance(&mut db, &queued).unwrap();
    let task = review(&mut db, &task, true).unwrap();
    let original = command(&mut db, &task["artifacts"][1], "read").unwrap();
    let mut d = reuse(12, &original, "input");
    d.sources.push(Source {
        name: "note.md".into(),
        text: "其他资料".into(),
    });
    let generation = sessions::head(&db.db, OWNER, &d.space, &d.session)
        .unwrap()
        .0;
    let input = json!({"space":d.space,"id":d.session,"generation":generation,"goal":"保持草稿","model":"auto",
        "kind":d.action,"sources":d.sources,"bindings":d.bindings,
        "message":{"goal":d.goal,"edit":false,"response":"准备交付"}});
    d.generation = db
        .write_session(serde_json::from_value(input).unwrap())
        .unwrap()
        .as_i64();
    let challenge = db.preview(&d).unwrap();
    let mut unbound = d.clone();
    unbound.bindings.clear();
    assert_eq!(db.preview(&unbound), Err(STALE));
    assert_eq!(
        db.db
            .query_row(
                "SELECT count(*) FROM session_files WHERE hash=?",
                [field(&original, "hash").unwrap()],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    drop(db);
    let mut db = path.open();
    let draft = &db.open_session(&d.space, &d.session, None).unwrap()["draft"];
    assert_eq!(draft["bindings"], json!(d.bindings));
    assert_eq!(draft["sources"], json!(d.sources));
    command(&mut db, &original, "withdraw").unwrap();
    let draft = &db.open_session(&d.space, &d.session, None).unwrap()["draft"];
    assert_eq!(draft["sources"], json!([d.sources[1]]));
    assert_eq!(draft["goal"], "保持草稿");
    assert_eq!(draft["invalidated"], true);
    assert!(draft.get("bindings").is_none());
    assert_eq!(
        db.submit(&d, field(&challenge, "digest").unwrap()),
        Err(DENIED)
    );
    assert_eq!(count(&db, "tasks"), 1);
}

#[test]
fn t07_legacy_plan_receipt_never_mints_a_run_or_learning_signal() {
    use crate::local_tasks::{planned_criterion, PlanCopy, ToolPlan};
    let path = Fixture::new();
    let mut db = path.open();
    let space = project_id(OWNER);
    let copy = PlanCopy {
        origin: format!("{:064x}", 18),
        goal: "旧计划交付核对".into(),
        answer: r#"[["checklist","核对",["清点","查漏"]]]"#.into(),
    };
    let tool = ToolPlan::parse(&copy).unwrap();
    let id = digest(&("plan_v1", OWNER, &space, &copy.origin))[..32].to_owned();
    let reference = digest(&("plan_v1", OWNER, &space, &id, &copy, 1));
    let d = Draft {
        id: id.clone(),
        mode: "work".into(),
        action: "checklist".into(),
        goal: copy.goal.clone(),
        generation: None,
        sources: vec![],
        ..patch(18)
    };
    assert_eq!(db.save_plan(copy).unwrap()["id"], id);
    let prompt = planned_criterion(&d, Some(&tool)).unwrap();
    let binding = record::preview_digest(OWNER, &d, &prompt, Some(&reference));
    let tx = db.db.transaction().unwrap();
    record::prepare(&tx, OWNER, &d, &prompt, &binding, Some(&reference)).unwrap();
    event(
        &tx,
        OWNER,
        &space,
        Some(&id),
        "plan.authorized",
        json!({"task_id":id,"revision":1}),
    )
    .unwrap();
    record::finish(
        &tx,
        OWNER,
        &d,
        &binding,
        Some(&reference),
        (db.executors.produce)(&d, Some(&tool)).unwrap(),
    )
    .unwrap();
    tx.commit().unwrap();
    drop(db);
    let mut db = path.open();
    let task = db.submit_plan(&space, &id, vec![], &binding).unwrap();
    assert!(task["artifacts"].is_null());
    let decided = review(&mut db, &task, true).unwrap();
    assert_eq!(decided["outcome"], "accepted");
    let item = &list(&mut db)[0];
    let entry = command(&mut db, item, "read").unwrap();
    assert!(entry["run"].is_null());
    assert_eq!(entry["complete"], false);
    assert_eq!(entry["usable"], false);
    assert_eq!(entry["output"], task["output"]);
    assert!(db.preview(&reuse(31, &entry, "input")).is_err());
    assert!(command(&mut db, item, "withdraw").is_err());
    assert_eq!(count(&db, "evidence_candidates"), 0);
    assert_eq!(
        db.submit_plan(&space, &id, vec![], &binding).unwrap()["outcome"],
        "accepted"
    );
}

#[test]
fn t12_t13_only_authorized_production_runs_can_be_reused() {
    let path = Fixture::new();
    let mut db = path.open();
    let space = project_id(OWNER);
    let make = |db: &mut Store, n: i32| {
        db.save_plan(crate::local_tasks::PlanCopy {
            origin: format!("{n:064x}"),
            goal: "列出资料核对清单".into(),
            answer: r#"[["checklist","核对",["清点","查漏"]]]"#.into(),
        })
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let policy = |db: &mut Store, revision: i64, no_model: bool| {
        db.context(
            json!({"action":"set","space":space,"revision":revision,"settings":{
            "skill":false,"inspector":false,"model":"off","required":"","no_model":no_model}}),
        )
        .unwrap();
    };
    let single = make(&mut db, 1);
    let steps = make(&mut db, 2);
    let digest = field(&db.preview_plan(&space, &single, vec![]).unwrap(), "digest")
        .unwrap()
        .to_owned();
    db.loop_source(&space, &steps).unwrap();
    policy(&mut db, 1, false);
    assert_eq!(db.submit_plan(&space, &single, vec![], &digest), Err(STALE));
    assert_eq!(db.loop_start(&space, &steps, vec![]), Err(STALE));
    let digest = field(&db.preview_plan(&space, &single, vec![]).unwrap(), "digest")
        .unwrap()
        .to_owned();
    let delivered = db.submit_plan(&space, &single, vec![], &digest).unwrap();
    let decided = review(&mut db, &delivered, true).unwrap();
    let first = command(&mut db, &decided["artifacts"][0], "read").unwrap();
    assert_eq!(first["usable"], true);
    assert!(first["run"].is_string());
    let consume = queue(
        &mut db,
        Draft {
            policy: Some(2),
            ..reuse(18, &first, "input")
        },
    );
    assert_eq!(consume["sources"][0]["text"], first["output"]);
    db.loop_source(&space, &steps).unwrap();
    db.loop_start(&space, &steps, vec![]).unwrap();
    for step in ["inspect", "prepare", "verify"] {
        db.loop_step(&space, &steps, step, None).unwrap();
    }
    let delivered = db.loop_step(&space, &steps, "finish", None).unwrap()["task"].clone();
    let approved = review(&mut db, &delivered, true).unwrap();
    let other = command(&mut db, &approved["artifacts"][0], "read").unwrap();
    assert_eq!(other["usable"], true);
    assert_ne!(first["run"], other["run"]);
    let third = make(&mut db, 3);
    db.loop_source(&space, &third).unwrap();
    db.loop_start(&space, &third, vec![]).unwrap();
    policy(&mut db, 2, true);
    assert_eq!(
        db.mark_loop(&space, &third, "request", Some(1)),
        Err("ERR_PROJECT_RULE")
    );
    db.loop_step(&space, &third, "stop", None).unwrap();
    let fourth = make(&mut db, 4);
    assert_eq!(
        db.preview_plan(&space, &fourth, vec![]),
        Err("ERR_PROJECT_RULE")
    );
    assert_eq!(db.loop_source(&space, &fourth), Err("ERR_PROJECT_RULE"));
    assert_eq!(
        db.submit_plan(&space, &single, vec![], &digest).unwrap(),
        decided
    );
    assert_eq!(
        command(&mut db, &first, "withdraw").unwrap()["status"],
        "withdrawn"
    );
    drop(db);
    let mut db = path.open();
    assert_eq!(
        db.detail(&space, &single).unwrap()["outcome"],
        "inconclusive"
    );
    assert_eq!(
        db.submit_plan(&space, &single, vec![], &digest).unwrap()["outcome"],
        "inconclusive"
    );
    assert!(db
        .files()
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == single));
    assert_eq!(count(&db, "active_artifact_evidence"), 1);
    assert_eq!(count(&db, "tasks"), 4);
}

#[test]
fn t21_supplementary_evidence_must_be_valid_for_acceptance() {
    let path = Fixture::new();
    let mut db = path.open();
    let queued = queue(&mut db, patch(9));
    let task = advance(&mut db, &queued).unwrap();
    db.db
        .execute(
            "UPDATE messages SET body_json=json_set(body_json,'$.output','tampered')
        WHERE json_extract(body_json,'$.filename')='changes-report.md'",
            [],
        )
        .unwrap();
    assert_eq!(review(&mut db, &task, true), Err(DENIED));
    assert_eq!(count(&db, "feedback_events"), 0);
    assert_eq!(count(&db, "active_artifact_evidence"), 0);
}

#[test]
fn task_center_tests_inherited_proofs_follow_withdrawals_and_source_loss() {
    let dir = super::super::checklist::tests::Managed::new();
    let mut db = Store::open(&dir.0, OWNER, true).unwrap();
    let queued = queue(&mut db, patch(1));
    let pair = advance(&mut db, &queued).unwrap();
    let accepted = review(&mut db, &pair, true).unwrap();
    let first = command(&mut db, &accepted["artifacts"][1], "read").unwrap();
    let queued = queue(&mut db, reuse(2, &first, "input"));
    let report = advance(&mut db, &queued).unwrap();
    let accepted = review(&mut db, &report, true).unwrap();
    let second = command(&mut db, &accepted["artifacts"][0], "read").unwrap();
    queue(&mut db, reuse(3, &second, "input"));
    let center = |store: &Store| {
        let r = store.center_reader().unwrap();
        r.page(serde_json::from_value(json!({"space":project_id(OWNER),"source":"all","group":"all","mode":"all","query":""})).unwrap()).unwrap().0
    };
    let p = center(&db);
    assert_eq!(p["counts"]["all"], 3, "{p}");
    assert_eq!(p["counts"]["active"], 1);
    command(&mut db, &first, "withdraw").unwrap();
    let p = center(&db);
    assert_eq!(p["counts"]["ended"], 2);
    assert_eq!(p["counts"]["attention"], 1);
    assert_eq!(
        p["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["invalidated"] == true)
            .count(),
        2
    );
    assert_eq!(
        p["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["withdrawn"] == true)
            .count(),
        1
    );
    db.db
        .execute(
            "UPDATE messages SET deleted_at_ms=1 WHERE turn_id=? AND role='assistant'",
            [pair["id"].as_str().unwrap()],
        )
        .unwrap();
    let p = center(&db);
    assert_eq!(p["counts"]["all"], 1);
    assert_eq!(p["rows"][0]["id"], pair["id"]);
}
