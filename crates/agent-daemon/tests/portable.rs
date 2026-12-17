use agent_kernel::studio::{produce, samples};
use agent_proto::{Error, Result};
use agent_storage::studio::Studio;
use serde_json::{json, Value};
use std::path::Path;

fn open() -> Studio {
    Studio::open(Path::new(":memory:"), samples()).unwrap()
}
fn send(db: &mut Studio, cmd: Value) -> Result<Value> {
    db.portable(serde_json::from_value(cmd).map_err(|_| Error::Invalid)?)
}
fn save(version: &str) -> Value {
    json!({"op":"portable_save","board":1,"bundle":{"origin":"codex","slug":"release-note",
        "version":version,"source_hash":"b".repeat(64),"connections":["mcp-1"],
        "files":[{"path":"skills/release/SKILL.md","body":"请核实版本","kind":"skill"},
        {"path":"skills/release/references/list.txt","kind":"document","body":"参考项"}]}})
}
fn switch(id: i64, revision: i64, enabled: bool) -> Value {
    json!({"op":"portable_switch","board":1,"id":id,"revision":revision,"enabled":enabled})
}
fn use_it(id: i64, revision: i64) -> Value {
    json!({"op":"portable_use","board":1,"id":id,"revision":revision,"item":0})
}

#[test]
fn immutable_and_hidden_until_explicit_use() {
    let mut db = open();
    let first = send(&mut db, save("1.0")).unwrap();
    assert_eq!(first[0]["enabled"], false);
    assert!(!first.to_string().contains("请核实"));
    assert_eq!(first, send(&mut db, save("1.0")).unwrap());
    assert_eq!(send(&mut db, use_it(1, 1)), Err(Error::Denied));
    let mut diff = save("1.0");
    diff["bundle"]["files"][0]["body"] = json!("different");
    assert!(send(&mut db, diff).is_err());
    send(&mut db, switch(1, 1, true)).unwrap();
    assert_eq!(send(&mut db, use_it(1, 2)).unwrap()["text"], "请核实版本");
    let mut document = use_it(1, 2);
    document["item"] = json!(1);
    assert_eq!(send(&mut db, document), Err(Error::Denied));
    send(&mut db, switch(1, 2, false)).unwrap();
    assert_eq!(send(&mut db, use_it(1, 2)), Err(Error::Stale));
}
#[test]
fn board_and_version_fences() {
    let mut db = open();
    send(&mut db, save("1")).unwrap();
    send(&mut db, switch(1, 1, true)).unwrap();
    send(&mut db, save("2")).unwrap();
    let state = send(&mut db, switch(2, 1, true)).unwrap();
    assert_eq!(state[1]["enabled"], false);
    assert_eq!(send(&mut db, use_it(1, 2)), Err(Error::Stale));
    send(&mut db, switch(1, 3, true)).unwrap();
    assert_eq!(send(&mut db, use_it(2, 2)), Err(Error::Stale));
    db.apply(
        serde_json::from_value(json!({"op":"board","name":"second"})).unwrap(),
        produce,
    )
    .unwrap();
    let mut other = use_it(1, 4);
    other["board"] = json!(2);
    assert_eq!(send(&mut db, other), Err(Error::Stale));
    let second = send(&mut db, json!({"op":"portable_list","board":2})).unwrap();
    let rows = second.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows
        .iter()
        .all(|r| r["enabled"] == false && r["revision"] == 1));
    let mut copy = save("1");
    copy["board"] = json!(2);
    assert_eq!(send(&mut db, copy.clone()).unwrap(), second);
    copy["bundle"]["files"][0]["body"] = json!("conflict");
    assert!(send(&mut db, copy).is_err());
    let mut use_second = use_it(2, 1);
    use_second["board"] = json!(2);
    assert_eq!(send(&mut db, use_second.clone()), Err(Error::Denied));
    let mut grant = switch(2, 1, true);
    grant["board"] = json!(2);
    send(&mut db, grant).unwrap();
    use_second["revision"] = json!(2);
    assert_eq!(
        send(&mut db, use_second.clone()).unwrap()["text"],
        "请核实版本"
    );
    assert_eq!(send(&mut db, use_it(1, 4)).unwrap()["text"], "请核实版本");
    assert_eq!(send(&mut db, use_it(2, 3)), Err(Error::Denied));
    send(&mut db, switch(1, 4, false)).unwrap();
    assert!(send(&mut db, use_second).is_ok());
}

#[test]
fn separate_local_profiles_have_separate_libraries() {
    let mut first = open();
    let mut other = open();
    send(&mut first, save("1")).unwrap();
    send(&mut first, switch(1, 1, true)).unwrap();
    assert_eq!(
        send(&mut other, json!({"op":"portable_list","board":1})).unwrap(),
        json!([])
    );
    assert_eq!(send(&mut other, use_it(1, 2)), Err(Error::Stale));
    assert_eq!(
        send(&mut first, json!({"op":"portable_list","board":99})),
        Err(Error::Stale)
    );
}
#[test]
fn no_executable_fields_and_no_active_mcp() {
    let mut db = open();
    for name in [
        "../SKILL.md",
        "C:/foo/SKILL.md",
        "hooks/run.js",
        "notes.md:stream",
        "/SKILL.md",
    ] {
        let mut req = save("1");
        req["bundle"]["files"][0]["path"] = json!(name);
        assert!(send(&mut db, req).is_err());
    }
    let mut req = save("1");
    req["bundle"]["command"] = json!("node");
    assert!(send(&mut db, req).is_err());
    let mut req = save("2");
    req["bundle"]["files"] = json!([]);
    send(&mut db, req).unwrap();
    assert_eq!(send(&mut db, switch(1, 1, true)), Err(Error::Denied));
}

#[test]
fn static_documents_are_not_active_methods_and_listing_only_shows_counts() {
    let mut db = open();
    let rows = send(&mut db, save("1")).unwrap();
    assert_eq!(rows[0]["skills"], 1);
    assert_eq!(rows[0]["files"], 2);
    assert_eq!(rows[0]["connections"], 1);
    assert_eq!(rows[0]["origin"], "codex");
    assert!(rows[0].get("bundle").is_none());
    let mut r = save("2");
    r["bundle"]["files"] = json!([{"path":"docs/notes.md","kind":"document","body":"method"}]);
    send(&mut db, r).unwrap();
    assert_eq!(send(&mut db, switch(2, 1, true)), Err(Error::Denied));
    let mut dupe = save("3");
    dupe["bundle"]["files"][1] = dupe["bundle"]["files"][0].clone();
    assert_eq!(send(&mut db, dupe), Err(Error::Invalid));
}
