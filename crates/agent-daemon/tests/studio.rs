use agent_kernel::studio::{produce, samples};
use agent_proto::{
    workspace::{Citation, Material, Product, Work},
    Error, Result,
};
use agent_storage::studio::Studio;
use serde_json::{json, Value};
use std::path::Path;

fn open() -> Studio {
    Studio::open(Path::new(":memory:"), samples()).unwrap()
}

fn send(db: &mut Studio, cmd: Value) -> Result<Value> {
    db.apply(serde_json::from_value(cmd).unwrap(), produce)
}

fn run(kind: &str, key: &str) -> Value {
    json!({"op":"run","kind":kind,"title":"本地任务","key":key,"board":1,"revision":1,"inputs":[1,2]})
}

#[test]
fn versions_are_pinned_for_board_and_task() {
    let mut db = open();
    let edit = json!({"op":"note","name":"创意方向","previous":2,"text":"第二版独有内容"});
    let state = send(&mut db, edit.clone()).unwrap();
    assert_eq!(state["assets"][0]["version"], 2);
    assert_eq!(state["assets"][0]["series"], 2);
    assert_eq!(send(&mut db, edit), Err(Error::Stale));
    assert_eq!(
        send(&mut db, json!({"op":"search","query":"独有"})).unwrap()["ids"],
        json!([5])
    );
    let job = run("brief", "versioned-run");
    let mut other = job.clone();
    other["inputs"] = json!([5]);
    assert_eq!(send(&mut db, other), Err(Error::Invalid));
    let result = send(&mut db, job).unwrap();
    assert_eq!(result["jobs"][0]["inputs"], json!([1, 2]));
    assert!(result["assets"][0]["excerpt"]
        .as_str()
        .unwrap()
        .contains("海岸线"));
    assert_eq!(
        send(
            &mut db,
            json!({"op":"note","name":"替换成果","previous":6,"text":"xx"})
        ),
        Err(Error::Denied)
    );
}

#[test]
fn retries_are_idempotent_and_cannot_replace_other_work() {
    let mut db = open();
    let job = run("poster", "repeat-key");
    let first = send(&mut db, job.clone()).unwrap();
    assert_eq!(first["boards"][0]["revision"], 2);
    assert_eq!(
        first["boards"][0]["scene"]["nodes"][4]["id"],
        first["jobs"][0]["output"]
    );
    assert_eq!(send(&mut db, job).unwrap(), first);
    assert_eq!(send(&mut db, run("brief", "repeat-key")), Err(Error::Stale));
    assert_eq!(send(&mut db, run("brief", "other-key")), Err(Error::Stale));
    assert_eq!(
        send(&mut db, json!({"op":"state"})).unwrap()["jobs"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn invalid_layout_and_failed_producer_preserve_original_snapshot() {
    let mut db = open();
    let state = send(&mut db, json!({"op":"state"})).unwrap();
    let mut scene = state["boards"][0]["scene"].clone();
    scene["nodes"][1]["id"] = json!(1);
    assert_eq!(
        send(
            &mut db,
            json!({"op":"save","board":1,"revision":1,"scene":scene})
        ),
        Err(Error::Invalid)
    );
    let mut job = run("poster", "long-title");
    job["title"] = json!("1234567890123");
    assert_eq!(send(&mut db, job), Err(Error::Invalid));
    assert_eq!(send(&mut db, json!({"op":"state"})).unwrap(), state);
}

#[test]
fn todo_completion_requires_an_accepted_predecessor() {
    let mut db = open();
    let parent = run("todo", "parent-id");
    let mut child = run("todo", "dependent");
    child["after"] = json!(1);
    assert_eq!(send(&mut db, child.clone()), Err(Error::Stale));
    send(&mut db, parent).unwrap();
    send(&mut db, child).unwrap();
    let done = json!({"op":"decide","id":2,"accept":true});
    assert_eq!(send(&mut db, done.clone()), Err(Error::Stale));
    send(&mut db, json!({"op":"decide","id":1,"accept":true})).unwrap();
    let st = send(&mut db, done.clone()).unwrap();
    assert_eq!(st["jobs"][0]["state"], "accepted");
    assert_eq!(send(&mut db, done), Err(Error::Stale));
}

#[test]
fn disabled_tool_is_denied_and_enabled_tool_receives_only_selected_metadata() {
    fn inspect(kind: Work, title: &str, m: &[Material], citations: &[Citation]) -> Result<Product> {
        assert_eq!(m.iter().map(|a| a.id).collect::<Vec<_>>(), vec![1, 2]);
        assert!(m
            .iter()
            .all(|a| a.text.is_none() && a.raster_base64.is_none()));
        produce(kind, title, m, citations)
    }
    let mut db = open();
    let cmd = run("inspect", "inspect-job");
    send(&mut db, json!({"op":"app","enabled":false})).unwrap();
    assert_eq!(send(&mut db, cmd.clone()), Err(Error::Denied));
    send(&mut db, json!({"op":"app","enabled":true})).unwrap();
    let st = db
        .apply(serde_json::from_value(cmd).unwrap(), inspect)
        .unwrap();
    assert_eq!(st["assets"][0]["origin"], "output");
}

#[test]
fn untrusted_imports_and_markup_are_restricted() {
    let mut db = open();
    for mime in ["image/svg+xml", "text/html", "image/png", "application/pdf"] {
        assert_eq!(
            send(
                &mut db,
                json!({"op":"import","name":"x","mime":mime,"data":"YWJj"})
            ),
            Err(Error::Invalid)
        );
    }
    let mut job = run("poster", "escape-xml");
    job["title"] = json!("<script>&");
    let st = send(&mut db, job).unwrap();
    assert_eq!(st["assets"][0]["mime"], "image/svg+xml");
    let output = produce(
        Work::Poster,
        "<script>&",
        &[Material {
            id: 1,
            name: "<img>".into(),
            version: 1,
            mime: "text/plain".into(),
            bytes: 1,
            hash: "a".repeat(64),
            text: None,
            raster_base64: None,
        }],
        &[],
    )
    .unwrap();
    let svg = String::from_utf8(output.bytes).unwrap();
    assert!(svg.contains("&lt;script&gt;&amp;"));
    assert!(svg.contains("&lt;img&gt;"));
}
