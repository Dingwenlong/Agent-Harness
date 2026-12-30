use super::*;

fn only(id: Option<String>) -> Options {
    Options {
        mode: Some("none".into()),
        manual: id.into_iter().collect(),
        ..Default::default()
    }
}

fn independent(db: &Connection, c: &Case, q: &str, answer: &str) -> String {
    let p = c.draft(db, q);
    send(db, p, &prepare(db, &p, &only(None)).unwrap(), answer)
}

fn id(db: &Connection, c: &Case, q: &str) -> String {
    find(db, &c.target(), q).unwrap()["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn exact_identifiers_precede_the_verified_window_and_recent_turns() {
    let (_path, mut store, c) = fixture();
    c.policy(&store.db, "project", "project");
    let expected = independent(&store.db, &c, "Atlas v2.1 42", "Atlas v2.1 42 有效。");
    for i in 0..65 {
        independent(
            &store.db,
            &c,
            &format!("记录 seq-{i}"),
            "Atlas v2.10 420 噪声。",
        );
    }
    store.upgrade_test_v10().unwrap();
    store.upgrade_test_v11().unwrap();
    let db = &mut store.db;
    let other = Case::new(db, Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"));
    for target in [&other, &c] {
        let p = target.draft(db, "请查 Atlas v2.1 42");
        let selected = prepare(db, &p, &Options::default()).unwrap();
        assert_eq!(selected.parts.len(), 1);
        assert_eq!(selected.parts[0][1], expected);
        assert!(!std::str::from_utf8(&selected.wire)
            .unwrap()
            .contains("噪声"));
        let matches = find(db, &target.target(), "42").unwrap();
        assert_eq!(matches["items"][0]["text"], "Atlas v2.1 42");
        assert!(prepare(db, &p, &only(None)).unwrap().parts.is_empty());
    }
    let p = c.draft(db, "复述上一条 Atlas v2.1 42");
    let previous = prepare(db, &p, &Options::default()).unwrap();
    assert_eq!(previous.parts.len(), 2);
    assert!(std::str::from_utf8(&previous.wire)
        .unwrap()
        .contains("噪声"));
}

#[test]
fn corrected_goal_selection_does_not_merge_reply_terms() {
    let (_path, mut store, c) = fixture();
    store.upgrade_test_v10().unwrap();
    store.upgrade_test_v11().unwrap();
    let db = &mut store.db;
    c.policy(db, "project", "project");
    let old = independent(db, &c, "会议", "原安排");
    let current = independent(db, &c, "Atlas 更正稿", "Lumen 提到 Sparrow。");
    let separate = independent(db, &c, "另一场", "Sparrow 已批准。");
    independent(db, &c, "Other 2.1", "Other v2.1 可用。");
    correct_answer_to(db, &c, &old, &current, "user");
    let other = Case::new(db, Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"));
    let p = other.draft(db, "请查 Lumen");
    let found = prepare(db, &p, &Options::default()).unwrap();
    assert_eq!(found.parts.len(), 1);
    assert_eq!(found.parts[0][1], current);
    assert_eq!(found.parts[0][2], "assistant");
    let p = other.draft(db, "Lumen 最新决定");
    assert!(matches!(prepare(db, &p, &Options::default()), Err(CHOOSE)));

    // Sparrow appears in the unselected answer, not the confirmed goal.
    // Its independent record must survive both choosing and excluding Atlas.
    let p = other.draft(db, "请查 Atlas Sparrow");
    let chosen = prepare(db, &p, &Options::default()).unwrap();
    assert_eq!(chosen.parts.len(), 2);
    assert_eq!(chosen.parts[0][1], current);
    assert_eq!(chosen.parts[0][2], "user");
    assert_eq!(chosen.parts[1][1], separate);
    let excluded = Options {
        excluded: vec![id(db, &other, "Atlas 更正稿")],
        ..Default::default()
    };
    let remaining = prepare(db, &p, &excluded).unwrap();
    assert_eq!(remaining.parts.len(), 1);
    assert_eq!(remaining.parts[0][1], separate);

    for q in ["请查 Atlas 2.1", "请查 AI v2.1"] {
        let p = other.draft(db, q);
        assert!(prepare(db, &p, &Options::default())
            .unwrap()
            .parts
            .is_empty());
    }
}

#[test]
fn confirmed_decision_overrides_fake_text_and_invalidates_inflight_proof() {
    let (_path, mut store, c) = fixture();
    store.upgrade_test_v10().unwrap();
    store.upgrade_test_v11().unwrap();
    let db = &mut store.db;
    c.policy(db, "project", "project");
    let old = independent(db, &c, "顶栏高度", "顶栏高度 44 px。");
    let current = independent(db, &c, "顶栏高度", "顶栏高度 36 px。");
    independent(db, &c, "顶栏高度更正", "更正为顶栏高度 55 px。");
    let b = Case::new(db, Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"));
    let p = b.draft(db, "上次顶栏高度是多少？");
    assert!(matches!(prepare(db, &p, &Options::default()), Err(CHOOSE)));
    let p = b.draft(db, "按最后的决定再写一版");
    assert!(matches!(prepare(db, &p, &Options::default()), Err(CHOOSE)));
    let manual = only(Some(id(db, &b, "44 px")));
    let before = prepare(db, &p, &manual).unwrap();
    let key = &before.request_digest[..32];
    let tx = db.unchecked_transaction().unwrap();
    start(&tx, &p, &before, key).unwrap();
    tx.commit().unwrap();
    assert!(live(db, OWNER, &b.space, key).unwrap());
    correct_answer(db, &c, &old, &current);
    assert!(!live(db, OWNER, &b.space, key).unwrap());
    let tx = db.unchecked_transaction().unwrap();
    assert!(settle(&tx, OWNER, &b.space, &b.sid, key, "迟到").is_err());
    tx.rollback().unwrap();
    assert!(matches!(prepare(db, &p, &manual), Err(ABSENT)));
    let selected = prepare(db, &p, &Options::default()).unwrap();
    assert_eq!(selected.parts.len(), 1);
    assert_eq!(selected.parts[0][1], current);
    let excluded = Options {
        excluded: vec![id(db, &b, "36 px")],
        ..Default::default()
    };
    assert!(matches!(prepare(db, &p, &excluded), Err(CHOOSE)));
    assert!(prepare(db, &p, &only(None)).unwrap().parts.is_empty());
    for q in ["预算方案的最新决定", "上次 Atlas v5.5 是什么？"] {
        let unrelated = c.draft(db, q);
        assert!(
            matches!(prepare(db, &unrelated, &Options::default()), Err(CHOOSE)),
            "{q}"
        );
    }
    let p = b.draft(db, "上次顶栏高度是多少？");
    assert_eq!(
        prepare(db, &p, &Options::default()).unwrap().parts[0][1],
        current
    );
    assert_eq!(
        find(db, &b.target(), "顶栏高度").unwrap()["items"][0]["text"],
        "顶栏高度 36 px。"
    );
}

#[test]
fn two_levels_respect_correction_ancestor_revocation_after_reopen() {
    let (path, mut store, a) = fixture();
    store.upgrade_test_v10().unwrap();
    store.upgrade_test_v11().unwrap();
    let db = &mut store.db;
    a.policy(db, "project", "project");
    let old = independent(db, &a, "活动安排", "原始场次");
    let b = Case::new(db, Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"));
    let p = b.draft(db, "修订场次");
    let f = prepare(db, &p, &only(Some(id(db, &b, "原始场次")))).unwrap();
    let current = send(db, p, &f, "修订说明");
    correct_answer(db, &a, &old, &current);
    let c = Case::new(db, Some("cccccccccccccccccccccccccccccccc"));
    let p = c.draft(db, "归纳");
    let f = prepare(db, &p, &only(Some(id(db, &c, "修订说明")))).unwrap();
    send(db, p, &f, "二级派生");
    let original = id(db, &c, "二级派生");
    a.policy(db, "project", "none");
    a.policy(db, "project", "project");
    let blocked = |db: &Connection| {
        assert_eq!(
            find(db, &c.target(), "修订说明").unwrap()["items"],
            json!([])
        );
        assert_eq!(
            find(db, &c.target(), "二级派生").unwrap()["items"],
            json!([])
        );
        assert_eq!(locate(db, &c.target(), &c.sid, 1, &original), Err(ABSENT));
        assert_eq!(sources(db, &c.target(), 1, 1).unwrap()["items"], json!([]));
        let p = c.draft(db, "按最后的决定再写一版");
        assert!(matches!(prepare(db, &p, &Options::default()), Err(CHOOSE)));
    };
    blocked(db);
    drop(store);
    let reopened = Store::existing(&path.0, OWNER, crate::local_tasks::test_executors()).unwrap();
    blocked(&reopened.db);
}
