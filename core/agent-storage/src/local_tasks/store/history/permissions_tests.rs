use super::*;

const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

#[test]
fn candidate_window_counts_only_live_graphs_and_locates_by_identity() {
    let (_path, mut store, a) = fixture();
    let db = &mut store.db;
    a.policy(db, "none", "project");
    let prefix = "相同的原文开头".repeat(12);
    let original = format!("{prefix}顶栏高度 39 px");
    complete(db, &a, "第一份决定", &original);
    let upstream = Case::new(db, Some(OTHER));
    upstream.policy(db, "none", "project");
    complete(db, &upstream, "依据", "即将失效的依据");
    let b = Case::new(db, Some("cccccccccccccccccccccccccccccccc"));
    b.policy(db, "project", "project");
    let hit = find(db, &b.target(), "即将失效").unwrap();
    let opts = Options {
        mode: Some("none".into()),
        manual: vec![hit["items"][0]["id"].as_str().unwrap().into()],
        excluded: vec![],
    };
    for index in 0..64 {
        let p = b.draft(db, "候选");
        let frozen = prepare(db, &p, &opts).unwrap();
        send(db, p, &frozen, &format!("{prefix}顶栏高度 {index} 号"));
    }
    let target = Case::new(db, Some("dddddddddddddddddddddddddddddddd"));
    let blank = Target {
        session: "",
        ..target.target()
    };
    let full = find(db, &blank, "顶栏高度").unwrap();
    let newer = full["items"].as_array().unwrap();
    assert_eq!(newer.len(), 20);
    assert!(newer.iter().all(|v| v["session"] == b.sid));
    let selected = find(db, &blank, "39 px").unwrap();
    let id = selected["items"][0]["id"].as_str().unwrap();
    let before = db.total_changes();
    assert_eq!(locate(db, &blank, &a.sid, 1, id).unwrap(), selected);
    assert_eq!(
        locate(db, &target.target(), &a.sid, 1, id).unwrap(),
        selected
    );
    assert_eq!(locate(db, &blank, &b.sid, 1, id), Err(ABSENT));
    let other = Target {
        registration: "other",
        ..blank
    };
    assert_eq!(locate(db, &other, &a.sid, 1, id), Err(ABSENT));
    assert_eq!(before, db.total_changes());
    // All 64 newer rows have valid direct permissions, but now depend on
    // a revoked turn. Neither search nor automatic ranking may count them.
    upstream.policy(db, "none", "none");
    let recent = &newer[0];
    assert_eq!(
        locate(
            db,
            &blank,
            &b.sid,
            recent["position"].as_i64().unwrap(),
            recent["id"].as_str().unwrap()
        ),
        Err(ABSENT)
    );
    assert_eq!(find(db, &blank, "顶栏高度").unwrap(), selected);
    let p = target.draft(db, "上次顶栏高度是多少？");
    let auto = prepare(db, &p, &Options::default()).unwrap();
    assert_eq!(auto.preview["items"][0]["text"], original);
    assert_eq!(auto.preview["items"][0]["selection"], "project");
    a.policy(db, "none", "none");
    assert_eq!(locate(db, &blank, &a.sid, 1, id), Err(ABSENT));
}

fn matches_query(db: &Connection, case: &Case, query: &str) -> bool {
    !find(db, &case.target(), query).unwrap()["items"]
        .as_array()
        .unwrap()
        .is_empty()
}

#[test]
fn independent_reader_and_publisher_preserve_original_receipt() {
    let (_path, mut store, a) = fixture();
    let db = &mut store.db;
    a.policy(db, "none", "project");
    complete(db, &a, "顶栏高度定为多少？", "顶栏高度 46 px。");
    let b = Case::new(db, Some(OTHER));
    b.policy(db, "project", "none");
    assert!(matches_query(db, &b, "46 px"));
    let plan = b.draft(db, "上次顶栏高度是多少？");
    let first = prepare(db, &plan, &Options::default()).unwrap();
    assert_eq!(first.preview["items"][0]["selection"], "project");
    send(db, plan, &first, "已确认高度。");

    // A future-only edit must not change the target or promote a private answer.
    let target_revision = || {
        db.query_row(
            "SELECT revision FROM history_current WHERE subject_kind='target' AND subject_id=?",
            [OTHER],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };
    let before = target_revision();
    b.policy(db, "project", "session");
    b.policy(db, "project", "session");
    assert_eq!(target_revision(), before);
    assert_eq!(
        sources(db, &b.target(), 1, 1).unwrap()["items"],
        first.preview["items"]
    );
    assert!(!matches_query(db, &b, "已确认高度"));
    a.policy(db, "project", "project");
    a.policy(db, "none", "project");
    assert_eq!(
        sources(db, &b.target(), 1, 1).unwrap()["items"],
        first.preview["items"]
    );
    b.policy(db, "none", "session");
    b.policy(db, "project", "session");
    assert_eq!(sources(db, &b.target(), 1, 1).unwrap(), json!({"items":[]}));
    assert!(matches_query(db, &b, "46 px"));
}

#[test]
fn expansion_keeps_old_scope_and_invalidates_preview_but_revocation_is_final() {
    let (_path, mut store, a) = fixture();
    let db = &mut store.db;
    a.policy(db, "session", "session");
    complete(db, &a, "内部问题", "仅限原会话");
    let plan = a.draft(db, "继续");
    let frozen = prepare(db, &plan, &Options::default()).unwrap();
    let b = Case::new(db, Some(OTHER));
    b.policy(db, "project", "none");
    {
        let tx = db.unchecked_transaction().unwrap();
        assert_eq!(
            start(&tx, &plan, &frozen, "cccccccccccccccccccccccccccccccc"),
            Err(STALE)
        );
    }
    assert_eq!(
        prepare(db, &plan, &Options::default()).unwrap().parts.len(),
        2
    );
    a.policy(db, "none", "session");
    a.policy(db, "session", "project");
    assert!(matches_query(db, &a, "仅限原会话"));
    assert!(!matches_query(db, &b, "仅限原会话"));
    complete(db, &a, "第二个问题", "允许项目读取");
    assert!(matches_query(db, &b, "允许项目读取"));
    a.policy(db, "session", "session");
    a.policy(db, "session", "project");
    assert!(!matches_query(db, &b, "允许项目读取"));
    assert!(!matches_query(db, &a, "允许项目读取"));
    a.policy(db, "none", "project");
    a.policy(db, "disable_project", "none");
    b.policy(db, "project", "project");
    assert_eq!(policy(db, &a.target()).unwrap()["future"], "none");
    assert!(!matches_query(db, &b, "允许项目读取"));
    complete(db, &b, "重新授权后", "新轮次");
    assert!(matches_query(db, &b, "新轮次"));
}

#[test]
fn manual_selection_replaces_cross_session_matching_only() {
    let (_path, mut store, a) = fixture();
    let db = &mut store.db;
    a.policy(db, "none", "project");
    complete(db, &a, "指定内容", "只选择这条");
    complete(db, &a, "顶栏高度", "顶栏高度 46 px。");
    let b = Case::new(db, Some(OTHER));
    b.policy(db, "project", "session");
    complete(db, &b, "项目例会", "明天上午");
    let plan = b.draft(db, "核对顶栏高度");
    let auto = prepare(db, &plan, &Options::default()).unwrap();
    assert!(auto.preview["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["selection"] == "project"));
    let selected = find(db, &b.target(), "只选择这条").unwrap();
    let mut opts = Options {
        manual: vec![selected["items"][0]["id"].as_str().unwrap().into()],
        ..Default::default()
    };
    let picked = prepare(db, &plan, &opts).unwrap();
    let items = picked.preview["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["selection"], "manual");
    assert!(items[1..].iter().all(|i| i["selection"] == "recent"));
    opts.mode = Some("none".into());
    let only = prepare(db, &plan, &opts).unwrap();
    assert_eq!(only.preview["items"], json!([items[0]]));
}
