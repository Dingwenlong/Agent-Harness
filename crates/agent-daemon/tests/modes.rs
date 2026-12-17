use agent_kernel::studio::{modes::produce_mode, produce, samples};
use agent_proto::{workspace::Command, Result};
use agent_storage::studio::Studio;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

struct TestDb(PathBuf);

impl TestDb {
    fn create() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("harness-modes-{}-{nonce}.db", std::process::id()));
        std::fs::File::create_new(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).unwrap();
    }
}

fn open() -> Studio {
    Studio::open(":memory:".as_ref(), samples()).unwrap()
}

fn send(db: &mut Studio, value: Value) -> Result<Value> {
    let command: Command = serde_json::from_value(value).unwrap();
    match command {
        Command::ModeDefault { .. }
        | Command::ModePreview { .. }
        | Command::ModeSubmit { .. }
        | Command::ModeDecide { .. } => db.apply_mode(command, produce_mode),
        _ => db.apply(command, produce),
    }
}

fn state(db: &mut Studio) -> Value {
    send(db, json!({"op":"state"})).unwrap()
}

fn draft(key: &str, action: &str, inputs: &[i64]) -> Value {
    let mode = if action == "report" { "work" } else { "coding" };
    json!({"key": key, "board":1, "revision":1, "task_mode":mode,
           "action":action, "title":"版本核对", "inputs":inputs, "atoms":[], "after":null})
}

fn preview(db: &mut Studio, d: &Value) -> Result<Value> {
    let state = send(db, json!({"op":"mode_preview","draft":d}))?;
    Ok(state["mode_preview"].clone())
}

fn submit(d: &Value, p: &Value) -> Value {
    json!({"op":"mode_submit","draft":d,"digest":p["digest"]})
}

fn create(db: &mut Studio, d: &Value) -> Value {
    let p = preview(db, d).unwrap();
    let result = send(db, submit(d, &p)).unwrap();
    let task = &result["mode_tasks"][0];
    assert!(result["result"].is_i64());
    assert_eq!(result["result"], task["id"]);
    assert_eq!(task["hash"], p["hash"]);
    assert_eq!(task["outcome"], p["outcome"]);
    assert_eq!(task["revision"], 1);
    task.clone()
}

fn decide(db: &mut Studio, id: i64, rev: u64, decision: &str) -> Result<Value> {
    send(
        db,
        json!({"op":"mode_decide","id":id,"revision":rev,"decision":decision}),
    )
}

#[test]
fn mode_default_changes_invalidate_only_unsubmitted_previews_and_survive_reopen() {
    let path = TestDb::create();
    let mut db = Studio::open(&path.0, samples()).unwrap();
    let before = state(&mut db);
    assert_eq!(before["boards"][0]["default_task_mode"], "work");
    let d = draft("report-test-01", "report", &[2]);
    let p = preview(&mut db, &d).unwrap();
    let mut next = draft("report-test-02", "report", &[3]);
    let older = preview(&mut db, &next).unwrap();
    assert_eq!(state(&mut db), before);
    let committed = send(&mut db, submit(&d, &p)).unwrap();
    assert_eq!(committed["boards"], before["boards"]);
    let op = json!({"op":"mode_default","board":1,"revision":1,"task_mode":"coding"});
    let changed = send(&mut db, op.clone()).unwrap();
    assert_eq!(changed["boards"][0]["revision"], 2);
    assert!(send(&mut db, op).is_err());
    drop(db);

    let mut db = Studio::open(&path.0, samples()).unwrap();
    assert!(send(&mut db, submit(&next, &older)).is_err());
    let replay = db
        .apply_mode(
            serde_json::from_value(submit(&d, &p)).unwrap(),
            |_, _, _| panic!("same-key replay executed a second time"),
        )
        .unwrap();
    assert_eq!(replay["result"], committed["result"]);
    assert_eq!(replay["assets"], committed["assets"]);
    assert_eq!(replay["mode_tasks"], committed["mode_tasks"]);
    assert_eq!(replay["boards"][0]["default_task_mode"], "coding");
    next["revision"] = json!(2);
    let task = create(&mut db, &next);
    assert_eq!(task["task_mode"], "work");
    assert_eq!(task["board_revision"], 2);
}

#[test]
fn patch_digest_binds_order_goal_and_action_before_commit_and_on_retry() {
    let mut db = open();
    let d = draft("ordered-patch", "patch", &[2, 3]);
    let p = preview(&mut db, &d).unwrap();
    assert_eq!(p["inputs"], json!([2, 3]));
    assert_eq!(p["outcome"], "pending");
    assert_eq!(p["digest"].as_str().unwrap().len(), 64);
    assert!(p["added"].as_u64().unwrap() > 0 && p["removed"].as_u64().unwrap() > 0);
    let mut swapped = d.clone();
    swapped["inputs"] = json!([3, 2]);
    let other = preview(&mut db, &swapped).unwrap();
    assert_ne!(p["digest"], other["digest"]);
    assert!(send(&mut db, submit(&swapped, &p)).is_err());
    let mut forged = submit(&d, &p);
    forged["draft"]["title"] = json!("冒名任务");
    assert!(send(&mut db, forged).is_err());
    let mut escalated = submit(&d, &p);
    escalated["draft"]["action"] = json!("verified_patch");
    assert!(send(&mut db, escalated).is_err());
    assert_eq!(state(&mut db)["mode_tasks"], json!([]));

    let out = send(&mut db, submit(&d, &p)).unwrap();
    assert_eq!(out["assets"][0]["mime"], "text/x-diff");
    assert_eq!(out["assets"][0]["hash"], p["hash"]);
    assert_eq!(out["mode_tasks"][0]["output"], out["assets"][0]["id"]);
    assert!(send(&mut db, submit(&swapped, &other)).is_err());
    assert_eq!(state(&mut db)["assets"], out["assets"]);
    assert_eq!(state(&mut db)["mode_tasks"], out["mode_tasks"]);
}

#[test]
fn client_cannot_request_a_shell_or_supply_its_own_outcome_or_missing_sources() {
    let mut db = open();
    let d = draft("only-read-01", "review", &[2]);
    let mut forged = json!({"op":"mode_preview","draft":d});
    forged["draft"]["action"] = json!("shell");
    assert!(serde_json::from_value::<Command>(forged).is_err());
    let p = preview(&mut db, &d).unwrap();
    let mut signed = submit(&d, &p);
    signed["draft"]["outcome"] = json!("accepted");
    assert!(serde_json::from_value::<Command>(signed).is_err());
    let mut other = d.clone();
    other["task_mode"] = json!("work");
    assert!(preview(&mut db, &other).is_err());
    assert!(preview(&mut db, &draft("repeat-input", "report", &[2, 2])).is_err());
    let note = send(
        &mut db,
        json!({"op":"note","name":"不在画布","text":"只在资料空间"}),
    )
    .unwrap();
    other = d.clone();
    other["inputs"] = json!([note["result"]]);
    assert!(preview(&mut db, &other).is_err());
    send(&mut db, json!({"op":"board","name":"第二个画布"})).unwrap();
    other = d;
    other["board"] = json!(2);
    assert!(preview(&mut db, &other).is_err());
    assert_eq!(state(&mut db)["mode_tasks"], json!([]));
}

#[test]
fn a_partial_report_or_unverified_patch_does_not_pass_on_manual_acceptance() {
    let mut db = open();
    let report = create(&mut db, &draft("report-incomplete", "report", &[1, 2]));
    assert_eq!(report["covered"], 1);
    assert_eq!(report["total"], 2);
    assert_eq!(report["outcome"], "partial");
    let patch = create(&mut db, &draft("needs-tests", "verified_patch", &[2, 3]));
    assert_eq!(patch["outcome"], "blocked");
    let before = state(&mut db);
    for t in [report, patch] {
        assert!(decide(&mut db, t["id"].as_i64().unwrap(), 1, "accept").is_err());
        let mut downstream = draft("claim-release", "report", &[3]);
        downstream["after"] = t["id"].clone();
        assert!(preview(&mut db, &downstream).is_err());
    }
    assert_eq!(state(&mut db), before);
}

#[test]
fn revoked_knowledge_cannot_be_used_to_finish_an_earlier_preview() {
    let mut db = open();
    send(
        &mut db,
        json!({"op":"propose","board":1,"draft":{
            "source":2, "name":"已授权的规则", "kind":"rule", "body":"保留海岸线",
            "aliases":[], "quote":"保留地平线"
        }}),
    )
    .unwrap();
    let mut d = draft("rule-checked", "review", &[2]);
    d["atoms"] = json!([1]);
    assert!(preview(&mut db, &d).is_err());
    send(
        &mut db,
        json!({"op":"review_atom","board":1,"id":1,"decision":"approve"}),
    )
    .unwrap();
    let p = preview(&mut db, &d).unwrap();
    send(
        &mut db,
        json!({"op":"review_atom","board":1,"id":1,"decision":"retire"}),
    )
    .unwrap();
    assert!(send(&mut db, submit(&d, &p)).is_err());
    assert!(preview(&mut db, &d).is_err());
    assert_eq!(state(&mut db)["mode_tasks"], json!([]));
}

#[test]
fn work_coding_work_revocation_invalidates_the_entire_chain_and_old_commands() {
    let mut db = open();
    let a = create(&mut db, &draft("rule-report", "report", &[2]));
    let a_id = a["id"].as_i64().unwrap();
    let mut b = draft("review-rule", "review", &[3]);
    b["after"] = a["id"].clone();
    assert!(preview(&mut db, &b).is_err());
    decide(&mut db, a_id, 1, "accept").unwrap();
    assert!(decide(&mut db, a_id, 1, "revoke").is_err());

    let pb = preview(&mut db, &b).unwrap();
    assert_eq!(pb["inputs"], json!([3, a["output"]]));
    let second = create(&mut db, &b);
    assert_eq!(second["inputs"], pb["inputs"]);
    let b_id = second["id"].as_i64().unwrap();
    decide(&mut db, b_id, 1, "accept").unwrap();
    let mut c = draft("release-note", "report", &[2]);
    c["after"] = second["id"].clone();
    let third = create(&mut db, &c);
    let c_id = third["id"].as_i64().unwrap();
    assert_eq!(third["inputs"], json!([2, second["output"]]));
    let mut delayed = c.clone();
    delayed["key"] = json!("delayed-note");
    let late = preview(&mut db, &delayed).unwrap();
    let revoked = decide(&mut db, a_id, 2, "revoke").unwrap();
    let tasks = &revoked["mode_tasks"];
    assert_eq!(tasks[0]["outcome"], "stale");
    assert_eq!(tasks[1]["outcome"], "stale");
    assert_eq!(tasks[2]["outcome"], "revoked");
    assert!(decide(&mut db, c_id, 1, "accept").is_err());
    assert!(decide(&mut db, b_id, 1, "accept").is_err());
    assert!(send(&mut db, submit(&delayed, &late)).is_err());
    assert!(preview(&mut db, &c).is_err());
    let retry = db
        .apply_mode(
            serde_json::from_value(submit(&b, &pb)).unwrap(),
            |_, _, _| panic!("a stale dependency was re-executed"),
        )
        .unwrap();
    assert_eq!(retry["mode_tasks"], *tasks);
    assert_eq!(retry["assets"], revoked["assets"]);
}

#[test]
fn explicit_outputs_are_not_an_escape_hatch_for_after_permissions() {
    let mut db = open();
    let a = create(&mut db, &draft("only-origin", "report", &[2]));
    let id = a["id"].as_i64().unwrap();
    decide(&mut db, id, 1, "accept").unwrap();
    let mut scene = state(&mut db)["boards"][0]["scene"].clone();
    scene["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":a["output"],"x":1100.0,"y":10.0}));
    send(
        &mut db,
        json!({"op":"save","board":1,"revision":1,"scene":scene}),
    )
    .unwrap();
    let mut d = draft("bypass-parent", "review", &[a["output"].as_i64().unwrap()]);
    d["revision"] = json!(2);
    assert!(preview(&mut db, &d).is_err());

    send(&mut db, json!({"op":"board","name":"另一个项目"})).unwrap();
    let mut cross = draft("cross-project", "review", &[]);
    cross["after"] = json!(id);
    cross["revision"] = json!(2);
    assert!(preview(&mut db, &cross).is_ok());
    cross["board"] = json!(2);
    cross["revision"] = json!(1);
    assert!(preview(&mut db, &cross).is_err());
}

#[test]
fn rejected_tasks_cannot_be_reaccepted_by_switching_to_a_new_revision() {
    let mut db = open();
    let d = draft("rejected-01", "review", &[2]);
    let a = create(&mut db, &d);
    let id = a["id"].as_i64().unwrap();
    let end = decide(&mut db, id, 1, "reject").unwrap();
    assert_eq!(end["mode_tasks"][0]["outcome"], "rejected");
    assert!(decide(&mut db, id, 2, "accept").is_err());
    let mut b = draft("cannot-follow", "report", &[2]);
    b["after"] = json!(id);
    assert!(preview(&mut db, &b).is_err());
    assert_eq!(state(&mut db)["mode_tasks"], end["mode_tasks"]);
}
