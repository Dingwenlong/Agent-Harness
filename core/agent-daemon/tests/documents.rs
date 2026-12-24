use agent_kernel::studio::{produce, samples};
use agent_proto::{sha256, Error, Result};
use agent_storage::studio::Studio;
use serde_json::{json, Value};

fn send(db: &mut Studio, value: Value) -> Result<Value> {
    db.apply(serde_json::from_value(value).unwrap(), produce)
}

#[test]
fn document_text_and_original_are_versioned_together() {
    let mut db = Studio::open(":memory:".as_ref(), samples()).unwrap();
    let mut request = json!({
        "op":"import_document", "name":"test.pdf", "mime":"text/plain",
        "original":"JVBERi0xLjc=", "data":"Zmlyc3Q=", "folder_key":"a".repeat(64)
    });
    let state = send(&mut db, request.clone()).unwrap();
    let first = &state["assets"][0];
    let id = &first["id"];
    assert_eq!(first["hash"], sha256(b"first"));
    assert_eq!(first["original_hash"], sha256(b"%PDF-1.7"));
    assert_eq!(first["folder_key"], request["folder_key"]);
    assert_eq!(first["excerpt"], "first");
    let bypass = json!({
        "op":"import","name":"copy.txt","mime":"text/plain","data":"SGk=","previous":id
    });
    assert_eq!(send(&mut db, bypass), Err(Error::Denied));
    assert_eq!(send(&mut db, request.clone()), Err(Error::Stale));
    request["previous"] = id.clone();
    request["original"] = json!("JVBERi0xLjQ=");
    request["data"] = json!("c2Vjb25k");
    request["folder_key"] = json!("b".repeat(64));
    assert_eq!(send(&mut db, request.clone()), Err(Error::Stale));
    request["folder_key"] = Value::Null;
    let updated = send(&mut db, request.clone()).unwrap();
    let next = &updated["assets"][0];
    assert_eq!(next["series"], first["series"]);
    assert_eq!(next["version"], 2);
    assert_eq!(next["folder_key"], first["folder_key"]);
    assert_eq!(next["original_hash"], sha256(b"%PDF-1.4"));
    assert_eq!(send(&mut db, request), Err(Error::Stale));
    let raw = send(&mut db, json!({"op":"read_original","id":id})).unwrap();
    assert_eq!(raw["data"], "JVBERi0xLjc=");
    let body = send(&mut db, json!({"op":"read","id":id})).unwrap();
    assert_eq!(body["data"], "Zmlyc3Q=");
}

#[test]
fn first_text_version_can_follow_a_binary_pdf_without_rewriting_it() {
    let mut db = Studio::open(":memory:".as_ref(), samples()).unwrap();
    let old = send(
        &mut db,
        json!({
            "op":"import","name":"source.pdf","mime":"application/pdf","data":"JVBERi0xLjc="
        }),
    )
    .unwrap();
    let first = &old["assets"][0];
    let new = send(
        &mut db,
        json!({
            "op":"import_document","name":"updated.pdf","mime":"text/plain",
            "original":"JVBERi0xLjQ=","data":"SGk=","previous":first["id"]
        }),
    )
    .unwrap();
    let latest = &new["assets"][0];
    assert_eq!(latest["version"], 2);
    assert_eq!(latest["series"], first["series"]);
    assert_eq!(latest["excerpt"], "Hi");
    assert_eq!(new["assets"][1], *first);
}

#[test]
fn rejects_missing_or_malformed_original_before_publishing() {
    let mut db = Studio::open(":memory:".as_ref(), samples()).unwrap();
    let state = send(&mut db, json!({"op":"state"})).unwrap();
    let mut cmd = json!({
        "op":"import_document","name":"book.xlsx","mime":"text/csv","data":"SGk="
    });
    assert_eq!(send(&mut db, cmd.clone()), Err(Error::Invalid));
    cmd["original"] = json!("SGk=");
    assert_eq!(send(&mut db, cmd.clone()), Err(Error::Invalid));
    cmd["original"] = json!("UEsDBA==");
    cmd["folder_key"] = json!("invalid");
    assert_eq!(send(&mut db, cmd), Err(Error::Invalid));
    let current = send(&mut db, json!({"op":"state"})).unwrap();
    assert_eq!(state["assets"], current["assets"]);
}
