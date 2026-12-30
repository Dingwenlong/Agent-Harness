//! End-to-end correction tests through the authenticated workspace writer.

use super::*;
use crate::local_tasks::{authority::ExecutionAuthority, store::bots::Caller};
use std::sync::{atomic::AtomicBool, Arc};

const NOW: i64 = 1890000000000;
fn open() -> (Managed, Store, Case, Caller) {
    let (dir, mut s, c) = fixture();
    s.upgrade_test_v10().unwrap();
    s.upgrade_test_v11().unwrap();
    s.bind_authority(ExecutionAuthority::desktop(&digest(&"correction.fixture"), OWNER).unwrap());
    s.enable_learning_recall(Arc::new(AtomicBool::new(true)))
        .unwrap();
    let caller = s.bot_caller(Some(c.space.clone()), true).unwrap();
    (dir, s, c, caller)
}
fn items(s: &Store, caller: &Caller) -> Vec<Value> {
    s.learning_read(caller, &json!({"action":"history.list","domain":"project"}))
        .unwrap()["items"]
        .as_array()
        .unwrap()
        .clone()
}
fn request(rows: &[Value], from: &str, to: &str) -> Value {
    let find = |label: &str| rows.iter().find(|item| item["text"] == label).unwrap();
    let (old, new) = (find(from), find(to));
    json!({"action":"history.correct","domain":"project","target":old["target"],"expected":old["revision"],
        "source":new["target"],"source_rev":new["revision"]})
}
fn local(s: &mut Store, c: &Case, goal: &str) {
    let sid = "1234567890abcdef1234567890abcdef";
    let generation = super::super::sessions::head(&s.db, OWNER, &c.space, sid).map_or(0, |x| x.0);
    s.write_session(serde_json::from_value(json!({"space":c.space,"id":sid,"generation":generation,
        "goal":"","model":"auto","kind":"","sources":[],"message":{"goal":goal,"response":"本机答复","edit":false}})).unwrap()).unwrap();
}

#[test]
fn local_cas_receipt_and_maintenance_do_not_reinstate_or_learn() {
    let (_dir, mut s, c, caller) = open();
    local(&mut s, &c, "周一开会");
    local(&mut s, &c, "周二开会");
    let rows = items(&s, &caller);
    assert_eq!(rows.len(), 2);
    assert!(rows
        .iter()
        .all(|x| x["residence"] == "local" && x["role"] == "goal" && x["selectable"] == true));
    let r = request(&rows, "周一开会", "周二开会");
    let prepare = |s: &Store, key: &str| s.learning_prepare(&caller, key, &r, NOW).unwrap();
    let k = "b".repeat(32);
    let i = prepare(&s, &k);
    assert_eq!(i.disclosure["previous"], "周一开会");
    assert_eq!(i.disclosure["content"], "周二开会");
    let hash = i.request_digest.clone();
    let stale = prepare(&s, &"c".repeat(32));
    let proof = digest(&"ok");
    let receipt = s.learning_commit(&caller, i, &proof, NOW).unwrap();
    assert_eq!(receipt["revision"], 1);
    assert!(!receipt.to_string().contains("开会"));
    assert!(s.learning_commit(&caller, stale, &proof, NOW).is_err());
    assert_eq!(
        s.learning_receipt(&caller, "history.correct", &k, &hash)
            .unwrap(),
        receipt
    );
    assert!(s
        .learning_receipt(&caller, "history.correct", &k, &proof)
        .is_err());
    assert!(s
        .learning_receipt(&caller, "history.withdraw", &k, &hash)
        .is_err());
    let mut maintenance = caller.clone();
    maintenance.enabled = false;
    let rows = items(&s, &maintenance);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["replacement"], r["source"]);
    assert!(s
        .learning_prepare(&maintenance, &"d".repeat(32), &r, NOW)
        .is_err());
    let undo =
        json!({"action":"history.withdraw","target":r["target"],"domain":"project","expected":1});
    let i = s
        .learning_prepare(&maintenance, &"e".repeat(32), &undo, NOW)
        .unwrap();
    assert_eq!(
        s.learning_commit(&maintenance, i, &proof, NOW).unwrap()["revision"],
        2
    );
    assert!(items(&s, &maintenance).is_empty());
    let rows = items(&s, &caller);
    let old = rows.iter().find(|x| x["target"] == r["target"]).unwrap();
    assert_eq!(old["selectable"], false);
    assert_eq!(old["state"], "withdrawn");
    assert_eq!(old["text"], "周一开会");
    assert!(s
        .db
        .query_row(
            "SELECT (SELECT count(*) FROM history_corrections)=2 AND
        NOT EXISTS(SELECT 1 FROM learning_decision) AND NOT EXISTS(SELECT 1 FROM history_turns)
        AND NOT EXISTS(SELECT 1 FROM personal_inference)",
            [],
            |row| row.get::<_, bool>(0)
        )
        .unwrap());
}

#[test]
fn unsafe_history_never_displaces_a_readable_pair_or_blocks_maintenance() {
    let (_dir, mut s, c, caller) = open();
    let first = "第一行\n第二行\t核对";
    local(&mut s, &c, first);
    local(&mut s, &c, "安全替代");
    let rows = items(&s, &caller);
    let r = request(&rows, first, "安全替代");
    let i = s
        .learning_prepare(&caller, &"a".repeat(32), &r, NOW)
        .unwrap();
    s.learning_commit(&caller, i, &digest(&"confirmed"), NOW)
        .unwrap();

    // Simulate ordinary saved turns. These bytes must not be silently
    // rewritten, take a page slot or invalidate all other disclosures.
    for ch in [
        "\r\n", "\r", "\x01", "\x0b", "\x1f", "\x7f", "\u{85}", "\u{9f}", "\u{61c}", "\u{200e}",
        "\u{200f}", "\u{2028}", "\u{2029}", "\u{202e}", "\u{2066}", "\u{2069}",
    ] {
        let goal = format!("候选{ch}原文");
        local(&mut s, &c, &goal);
        assert!(s
            .learning_read(
                &caller,
                &json!({"action":"history.list","domain":"project","query":goal})
            )
            .is_err());
    }
    local(&mut s, &c, "\u{feff}");
    assert_eq!(items(&s, &caller).len(), 2);
    let forged:String=s.db.query_row("SELECT ctsk9_sha256(json_array('history.message.v1',owner_id,space_id,recipient,anchor))
        FROM history_local_anchor WHERE owner_id=? AND space_id=? AND json_extract(anchor,'$[1]')=3",
        params![OWNER,c.space],|row|row.get(0)).unwrap();
    let invalid = json!({"action":"history.correct","domain":"project","target":r["source"],
        "source":forged,"expected":0,"source_rev":0});
    assert!(s
        .learning_prepare(&caller, &"b".repeat(32), &invalid, NOW)
        .is_err());
    let maintenance = Caller {
        enabled: false,
        ..caller
    };
    let rows = items(&s, &maintenance);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["text"], first);
    let undo = json!({"action":"history.withdraw","domain":"project","target":rows[0]["target"],"expected":1});
    let i = s
        .learning_prepare(&maintenance, &"c".repeat(32), &undo, NOW)
        .unwrap();
    assert_eq!(
        s.learning_commit(&maintenance, i, &digest(&"confirmed"), NOW)
            .unwrap()["revision"],
        2
    );
    assert!(items(&s, &maintenance).is_empty());
}

#[test]
fn incoming_project_link_cannot_end_at_another_sessions_private_turn() {
    let (_dir, mut s, a, caller) = open();
    let b = Case::new(&mut s.db, Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"));
    b.policy(&s.db, "none", "session");
    complete(&s.db, &b, "首次记录", "C");
    b.policy(&s.db, "none", "project");
    complete(&s.db, &b, "再次记录", "B");
    a.policy(&s.db, "none", "project");
    complete(&s.db, &a, "项目记录", "A");
    let rows = items(&s, &caller);
    let bc = request(&rows, "B", "C");
    // This direct same-session choice is legal in isolation.
    let pending = s
        .learning_prepare(&caller, &"a".repeat(32), &bc, NOW)
        .unwrap();
    assert_eq!(pending.disclosure["proof"]["new_scope"], "session");
    let ab = request(&rows, "A", "B");
    let first = s
        .learning_prepare(&caller, &"b".repeat(32), &ab, NOW)
        .unwrap();
    let proof = digest(&"confirmed");
    s.learning_commit(&caller, first, &proof, NOW).unwrap();
    assert!(s.learning_commit(&caller, pending, &proof, NOW).is_err());
    assert!(matches!(
        s.learning_prepare(&caller, &"c".repeat(32), &bc, NOW),
        Err(DENIED)
    ));
    assert_eq!(
        s.db.query_row("SELECT count(*) FROM history_corrections", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[test]
fn real_history_writer_invalidates_cloud_proof_and_rejects_scope_mixing() {
    let (_dir, mut s, c, caller) = open();
    local(&mut s, &c, "周一");
    c.policy(&s.db, "session", "session");
    complete(&s.db, &c, "请写一条通知", "会议改到周二。");
    complete(&s.db, &c, "把上一条缩短", "会议改周二。");
    let plan = c.draft(&s.db, "把上一条缩短");
    let before = prepare(&s.db, &plan, &Options::default()).unwrap();
    let rows = items(&s, &caller);
    let key = "c".repeat(32);
    for (from, to) in [("周一", "会议改周二。"), ("请写一条通知", "周一")] {
        assert!(s
            .learning_prepare(&caller, &key, &request(&rows, from, to), NOW)
            .is_err());
    }
    let r = request(&rows, "会议改到周二。", "会议改周二。");
    let i = s.learning_prepare(&caller, &key, &r, NOW).unwrap();
    s.learning_commit(&caller, i, &digest(&"confirmed"), NOW)
        .unwrap();
    let after = prepare(&s.db, &plan, &Options::default()).unwrap();
    assert_eq!(before.wire, after.wire);
    assert_ne!(before.approval_digest, after.approval_digest);
    assert_ne!(before.request_digest, after.request_digest);
    let tx = s.db.unchecked_transaction().unwrap();
    assert_eq!(
        start(&tx, &plan, &before, &before.request_digest[..32]),
        Err(STALE)
    );
}

#[test]
fn corrections_refuse_retarget_after_concurrent_change_or_source_edit() {
    let (_dir, mut s, c, caller) = open();
    for text in ["原定 8:00", "改为 9:00", "改为 9:30", "取消安排"] {
        local(&mut s, &c, text);
    }
    let key = |n: u32| format!("{n:032x}");
    let proof = digest(&"confirmed");
    let rows = items(&s, &caller);
    let prepare =
        |s: &Store, n: u32, req: &Value| s.learning_prepare(&caller, &key(n), req, NOW).unwrap();
    let first = request(&rows, "原定 8:00", "改为 9:00");
    let mut extra = first.clone();
    extra["content"] = json!("伪造替代正文");
    assert!(s.learning_prepare(&caller, &key(1), &extra, NOW).is_err());
    let i = prepare(&s, 1, &first);
    s.learning_commit(&caller, i, &proof, NOW).unwrap();
    let rows = items(&s, &caller);
    let second = request(&rows, "原定 8:00", "改为 9:30");
    let third = request(&rows, "改为 9:30", "取消安排");
    let pending = prepare(&s, 2, &third);
    let i = prepare(&s, 3, &second);
    assert_eq!(i.disclosure["proof"]["prior"], first["source"]);
    assert_eq!(
        s.learning_commit(&caller, i, &proof, NOW).unwrap()["revision"],
        2
    );
    // Both displayed messages are unchanged. The incoming link changed.
    assert_eq!(s.learning_commit(&caller, pending, &proof, NOW), Err(STALE));
    let i = prepare(&s, 4, &third);
    let sid = "1234567890abcdef1234567890abcdef";
    let generation = super::super::sessions::head(&s.db, OWNER, &c.space, sid)
        .unwrap()
        .0;
    s.write_session(serde_json::from_value(json!({"space":c.space,"id":sid,"generation":generation,
        "goal":"","model":"auto","kind":"","sources":[],"message":{"goal":"延后","response":"本机答复","edit":true}})).unwrap()).unwrap();
    assert!(s.learning_commit(&caller, i, &proof, NOW).is_err());
    assert_eq!(
        s.db.query_row("SELECT count(*) FROM history_corrections", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
}
