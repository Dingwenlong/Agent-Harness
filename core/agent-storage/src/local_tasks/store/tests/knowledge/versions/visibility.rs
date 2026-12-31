use super::*;

pub(super) fn center_page(db: &Store, space: &str, query: &str) -> Value {
    let input = json!({"space":space,"source":"all","mode":"all","group":"all","query":query});
    let reader = db.center_reader().unwrap();
    let (page, watch) = reader.page(serde_json::from_value(input).unwrap()).unwrap();
    reader.verify(db).unwrap();
    assert!(watch.is_none());
    page
}

#[track_caller]
fn has_only(rows: &Value, path: &str, visible: &[&Draft]) {
    let rows = rows.as_array().unwrap();
    let mut actual: Vec<_> = rows
        .iter()
        .map(|r| r.pointer(path).unwrap().as_str().unwrap())
        .collect();
    let mut expected: Vec<_> = visible.iter().map(|d| d.id.as_str()).collect();
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

pub(super) fn degraded_center(profile: &Profile, db: &Store, d: &Draft, independent: &[&Draft]) {
    // The legacy reader accepts an extra index. The strict center probe
    // rejects it. A second connection would let the root and its descendants
    // escape the page's decision to withhold unverified Studio data.
    let file = Connection::open(profile.0.join("studio.sqlite3")).unwrap();
    file.execute_batch("CREATE INDEX test_extra_index ON boards(name)")
        .unwrap();
    assert!(matches!(
        crate::studio::center::probe(&profile.0),
        crate::studio::center::Probe::Unavailable
    ));
    assert!(db.detail(&d.space, &d.id).is_ok());
    let page = center_page(db, &d.space, "");
    assert_eq!(page["coverage"], "partial");
    assert!(page["counts"].is_null());
    has_only(&page["rows"], "/id", independent);
    file.execute_batch("DROP INDEX test_extra_index").unwrap();
    let restored = center_page(db, &d.space, "");
    assert_eq!(restored["coverage"], "full");
    assert!(restored["rows"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == d.id));
}

fn cards(db: &mut Store, space: &str) -> Value {
    db.projections(
        json!({"space":space,"board":1,"revision":1,"action":"sync","exists":true,"writable":true}),
    )
    .unwrap()
}

fn pin_cards(db: &mut Store, space: &str, tasks: &[&Draft]) {
    let mut page = cards(db, space);
    for (i, d) in tasks.iter().enumerate() {
        page = db
            .projections(
                json!({"space":space,"board":1,"revision":1,"action":"attach",
            "layout":page["layout"],"ref":{"kind":"task","id":d.id},
            "key":format!("{:032x}", i + 4000),"x":48,"y":640}),
            )
            .unwrap();
    }
    has_only(&page["cards"], "/ref/id", tasks);
}

fn views(db: &mut Store, space: &str, visible: &[&Draft], hidden: &[&Draft]) {
    has_only(&db.list().unwrap()["tasks"], "/id", visible);
    let paged = db.list_page(None, true).unwrap();
    assert!(paged["next"].is_null());
    has_only(&paged["tasks"], "/id", visible);
    has_only(&cards(db, space)["cards"], "/ref/id", visible);
    for query in ["", "确认库存"] {
        let filtered: Vec<_> = visible
            .iter()
            .copied()
            .filter(|d| d.goal.contains(query))
            .collect();
        let filter =
            serde_json::from_value(json!({"mode":"all","group":"all","query":query})).unwrap();
        let console = db.console_snapshot(space, filter, None).unwrap();
        let center = center_page(db, space, query);
        assert_eq!(center["coverage"], "full");
        for result in [&console, &center] {
            assert_eq!(result["counts"]["all"], filtered.len());
            has_only(&result["rows"], "/id", &filtered);
        }
    }
    for d in visible.iter().chain(hidden) {
        let allowed = visible.iter().any(|v| v.id == d.id);
        assert_eq!(db.detail(space, &d.id).is_ok(), allowed);
        assert_eq!(
            db.execution_read(space, &d.session, &d.id, None, true, true)
                .is_ok(),
            allowed
        );
    }
}

#[test]
fn superseded_and_retired_roots_disappear_from_every_projection() {
    let profile = Profile::new();
    let (mut db, mut studio, mut fixed) = profile.open();
    upgrade(&mut db);
    let first = "只向已核准的任务提供首版。";
    let source = note(&mut studio, first, None);
    let v1 = propose(&mut studio, &fixed.space, first, source);
    let seal = approve(&mut studio, &v1);
    let mut current = fork(&mut db, &fixed, 1);
    let mut optional = fork(&mut db, &fixed, 2);
    let mut plain = fixed.clone();
    plain.goal = "独立清单；核对时间".into();
    let plain = fork(&mut db, &plain, 3);
    fixed.knowledge = vec![format!("fixed:{seal}")];
    current.knowledge = vec![format!("current:{seal}")];
    optional.knowledge = vec![format!("optional:{seal}")];
    let all = [&fixed, &current, &optional, &plain];
    let mut baseline = None;
    for (i, d) in all.iter().enumerate() {
        let row = queue(&mut db, d);
        let done = db.control(control(&row, "advance", i + 10)).unwrap();
        assert_eq!(done["state"], "completed");
        assert_eq!(
            done["output"].as_str().unwrap().contains(first),
            d.id != plain.id
        );
        // From one to three actual citations, use one transaction per
        // database and the same statement count. No per-root query loop.
        let (page, counts, _) = center::meter::measure(|| center_page(&db, &fixed.space, ""));
        assert_eq!(page["counts"]["all"], i + 1);
        for c in counts {
            assert_eq!((c.begin, c.commit), (1, 1));
        }
        assert_eq!(*baseline.get_or_insert(counts), counts);
    }
    let space = &fixed.space;
    assert!(db
        .console_watch(space, console::all(), None)
        .unwrap()
        .1
        .is_none());
    pin_cards(&mut db, space, &all);
    views(&mut db, space, &all, &[]);

    let second = "新版另行审批。";
    let source = note(&mut studio, second, Some(source));
    let v2 = propose(&mut studio, space, second, source);
    approve(&mut studio, &v2);
    views(&mut db, space, &[&fixed, &plain], &[&current, &optional]);
    degraded_center(&profile, &db, &fixed, &[&plain]);
    retire(&mut studio, &v1);
    let denied = [&fixed, &current, &optional];
    views(&mut db, space, &[&plain], &denied);
    drop(db);
    views(&mut reopen(&profile), space, &[&plain], &denied);
}

#[test]
fn a_new_attempt_without_citations_must_not_disclose_an_older_attempt() {
    let profile = Profile::new();
    let (mut db, mut studio, mut d) = profile.open();
    upgrade(&mut db);
    let body = "仅旧轮次引用。";
    let src = note(&mut studio, body, None);
    let v1 = propose(&mut studio, &d.space, body, src);
    let seal = approve(&mut studio, &v1);
    let profile_change = db.context(json!({"action":"set","space":d.space,"revision":1,
        "settings":{"no_model":true,"skill":false,"inspector":false,"model":"off","required":"确认库存"}})).unwrap();
    d.policy = profile_change["revision"].as_i64();
    d.knowledge = vec![format!("optional:{seal}")];
    let failed = fork(&mut db, &d, 11);
    let cancelled = fork(&mut db, &d, 12);
    let tasks = [&d, &failed, &cancelled];
    let mut originals = vec![];
    for (i, item) in tasks.iter().enumerate() {
        let row = queue(&mut db, item);
        let done = db.control(control(&row, "advance", i + 20)).unwrap();
        assert_eq!(done["state"], "completed");
        assert!(done["output"].as_str().unwrap().contains(body));
        originals.push(done);
    }
    resize(&mut db, &d, 1, 0).unwrap();
    for (i, done) in originals.iter().enumerate() {
        let key = 100 + 3 * i;
        let held = db.control(control(done, "pause", key)).unwrap();
        let mut change = control(&held, "amend", key + 1);
        change.hold = Some(format!("{key:032x}"));
        change.goal = Some("修改目标；核对日期".into());
        let next = db.control(change).unwrap();
        assert_eq!(next["attempt"], 2);
        assert_eq!(next["routing"]["knowledge"], json!([]));
        match i {
            0 => assert_eq!(next["state"], "queued"),
            1 => {
                let failed = db.control(control(&next, "advance", key + 2)).unwrap();
                assert_eq!(failed["state"], "failed");
                assert_eq!(failed["reason"], "ERR_PROJECT_RULE");
            }
            _ => assert_eq!(
                db.control(control(&next, "stop", key + 2)).unwrap()["state"],
                "cancelled"
            ),
        }
    }
    pin_cards(&mut db, &d.space, &tasks);
    for t in tasks {
        let before = lifecycle::detail(&db.db, OWNER, &d.space, &t.id).unwrap();
        assert_eq!(before["runs"][0]["state"], "completed");
    }
    retire(&mut studio, &v1);
    for t in tasks {
        assert!(lifecycle::detail(&db.db, OWNER, &d.space, &t.id).is_err());
    }
    views(&mut db, &d.space, &[], &tasks);
}
