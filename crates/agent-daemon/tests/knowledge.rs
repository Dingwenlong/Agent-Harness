use agent_kernel::studio::{produce, samples};
use agent_proto::{Error, Result};
use agent_storage::studio::Studio;
use serde_json::{json, Value};

fn open() -> Studio {
    Studio::open(":memory:".as_ref(), samples()).unwrap()
}
fn send(db: &mut Studio, value: Value) -> Result<Value> {
    db.apply(serde_json::from_value(value).unwrap(), produce)
}
fn draft(name: &str) -> Value {
    json!({"op":"propose","board":1,"draft":{
        "source":2,"name":name,"kind":"rule","body":"保留地平线和连贯的潮汐节奏",
        "aliases":["主视觉"],"quote":"保留地平线"
    }})
}
fn review(id: i64, d: &str) -> Value {
    json!({"op":"review_atom","board":1,"id":id,"decision":d})
}
fn brief(ids: &[i64]) -> Value {
    json!({"op":"run","board":1,"revision":1,"title":"创意依据","kind":"brief","key":"test-key-001","inputs":[],"atoms":ids})
}

#[test]
fn draft_requires_exact_source_and_human_approval() {
    let mut db = open();
    let mut invalid = draft("海岸");
    invalid["draft"]["quote"] = json!("没有这一段");
    assert_eq!(send(&mut db, invalid), Err(Error::Invalid));
    send(&mut db, draft("海岸")).unwrap();
    assert_eq!(send(&mut db, brief(&[1])), Err(Error::Denied));
    send(&mut db, review(1, "reject")).unwrap();
    assert_eq!(send(&mut db, review(1, "approve")), Err(Error::Stale));
    assert_eq!(send(&mut db, brief(&[1])), Err(Error::Denied));
}

#[test]
fn revisions_do_not_rewrite_existing_tasks_or_retry_results() {
    let mut db = open();
    send(&mut db, draft("Design Rule")).unwrap();
    send(&mut db, review(1, "approve")).unwrap();
    assert_eq!(
        send(&mut db, draft(" DESIGN   rule ")),
        Err(Error::NeedsReview)
    );
    let task = send(&mut db, brief(&[1])).unwrap();
    assert_eq!(task["atoms"][0]["uses"], 1);
    assert!(task["assets"][0]["excerpt"]
        .as_str()
        .unwrap()
        .contains("Design Rule · v1"));
    let mut change = draft("Design Rule");
    change["draft"]["previous"] = json!(1);
    change["draft"]["body"] = json!("修订规则");
    send(&mut db, change).unwrap();
    let current = send(&mut db, review(2, "approve")).unwrap();
    assert_eq!(current["atoms"][1]["state"], "superseded");
    assert_eq!(current["atoms"][0]["version"], 2);
    let replay = send(&mut db, brief(&[1])).unwrap();
    assert_eq!(replay["jobs"][0]["atoms"], json!([1]));
    assert_eq!(replay["assets"], task["assets"]);
    assert_eq!(send(&mut db, brief(&[2])), Err(Error::Stale));
    let mut other = brief(&[1]);
    other["key"] = json!("new-brief");
    other["revision"] = json!(2);
    assert_eq!(send(&mut db, other), Err(Error::Denied));
}

#[test]
fn dependencies_must_be_included_and_current() {
    let mut db = open();
    send(&mut db, draft("约束")).unwrap();
    send(&mut db, review(1, "approve")).unwrap();
    let mut child = draft("设计流程");
    child["draft"]["requires"] = json!(1);
    send(&mut db, child).unwrap();
    send(&mut db, review(2, "approve")).unwrap();
    assert_eq!(send(&mut db, brief(&[2])), Err(Error::Denied));
    let out = send(&mut db, brief(&[2, 1])).unwrap();
    assert_eq!(out["jobs"][0]["atoms"], json!([2, 1]));
    let state = send(&mut db, review(1, "retire")).unwrap();
    assert_eq!(state["atoms"][0]["fresh"], 0);
    let mut other = brief(&[2, 1]);
    other["key"] = json!("second-brief");
    other["revision"] = json!(2);
    assert_eq!(send(&mut db, other), Err(Error::Denied));
}

#[test]
fn source_update_blocks_old_versions_for_new_work() {
    let mut db = open();
    send(&mut db, draft("海岸")).unwrap();
    send(&mut db, review(1, "approve")).unwrap();
    send(&mut db, draft("待确认规则")).unwrap();
    let res = send(
        &mut db,
        json!({"op":"note","name":"新文件","text":"更新后的规定","previous":2}),
    )
    .unwrap();
    assert_eq!(res["atoms"][1]["fresh"], 0);
    assert_eq!(send(&mut db, review(2, "approve")), Err(Error::Stale));
    assert_eq!(send(&mut db, brief(&[1])), Err(Error::Denied));
}

#[test]
fn retiring_a_rule_during_review_blocks_pending_replacement() {
    let mut db = open();
    send(&mut db, draft("海岸")).unwrap();
    send(&mut db, review(1, "approve")).unwrap();
    let mut change = draft("海岸");
    change["draft"]["previous"] = json!(1);
    send(&mut db, change).unwrap();
    let state = send(&mut db, review(1, "retire")).unwrap();
    assert_eq!(state["atoms"][0]["fresh"], 0);
    assert_eq!(send(&mut db, review(2, "approve")), Err(Error::Stale));
    send(&mut db, review(2, "reject")).unwrap();
}

#[test]
fn no_cross_board_recall_and_no_tool_access() {
    let mut db = open();
    send(&mut db, draft("海岸")).unwrap();
    send(&mut db, review(1, "approve")).unwrap();
    send(&mut db, json!({"op":"board","name":"另一个项目"})).unwrap();
    let mut req = brief(&[1]);
    req["board"] = json!(2);
    assert_eq!(send(&mut db, req), Err(Error::Denied));
    let mut other = draft("海岸");
    other["board"] = json!(2);
    send(&mut db, other).unwrap();
    let mut inspect = brief(&[1]);
    inspect["kind"] = json!("inspect");
    inspect["inputs"] = json!([1]);
    assert_eq!(send(&mut db, inspect), Err(Error::Invalid));
}
