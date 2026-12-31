use super::*;
mod b3_bench;
mod model;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

fn open() -> (checklist::tests::Managed, Store) {
    let root = checklist::tests::Managed::new();
    let store = Store::open(&root.0, OWNER, true).unwrap();
    (root, store)
}
fn request(space: Option<&str>) -> Value {
    json!({"space":space,"source":"all","mode":"all","group":"all","query":""})
}
fn read(store: &Store, input: Value) -> Result<(Value, Option<events::Watch>)> {
    let reader = store.center_reader()?;
    let page = reader.page(serde_json::from_value(input).unwrap())?;
    reader.verify(store)?;
    Ok(page)
}
#[track_caller]
fn page(store: &Store, input: Value) -> Value {
    read(store, input).unwrap().0
}

#[test]
fn task_center_bot_negotiation_preserves_unassigned_roots_and_separates_snapshots() {
    let (root, mut db) = open();
    let space = project_id(OWNER);
    let mut input = request(Some(&space));
    input["bots"] = json!(true);
    assert_eq!(read(&db, input.clone()).err(), Some(DENIED));
    db.upgrade_test_v9().unwrap();
    assert_eq!(read(&db, input.clone()).err(), Some(DENIED));
    db.upgrade_test_v10().unwrap();
    db.create_space(OTHER, "Second").unwrap();
    history(&mut db, &space, 5, "未分派的任务");
    let before = db.db.total_changes();
    let plain = page(&db, request(Some(&space)));
    let (expanded, watch) = read(&db, input.clone()).unwrap();
    assert!(watch.is_some());
    assert_eq!(plain["counts"], expanded["counts"]);
    assert_eq!(plain["rows"], expanded["rows"]);
    assert_eq!(expanded["rows"].as_array().unwrap().len(), 1);
    assert!(expanded["rows"][0].get("bot").is_none());
    let mut empty_rail = input.clone();
    empty_rail["rail"] = json!(true);
    let rail = page(&db, empty_rail);
    assert_eq!(rail["counts"]["all"], 0);
    assert_eq!(rail["rows"], json!([]));
    let mut global = input.clone();
    global["space"] = Value::Null;
    assert_eq!(page(&db, global)["rows"], expanded["rows"]);
    assert_ne!(plain["snapshot"], expanded["snapshot"]);
    input["cursor"] = json!({"snapshot":plain["snapshot"],"offset":0});
    assert_eq!(read(&db, input.clone()).err(), Some("ERR_CONSOLE_STALE"));
    let mut old = request(Some(&space));
    old["resolve"] = json!({"snapshot":expanded["snapshot"],"space":space,
        "kind":"task","id":expanded["rows"][0]["id"]});
    assert_eq!(read(&db, old).err(), Some("ERR_CONSOLE_STALE"));
    assert_eq!(db.db.total_changes(), before);

    // Enabling a member changes the project watermark, but neither adds
    // a task nor assigns any old task, even with the member extension.
    let mut second = request(Some(OTHER));
    second["bots"] = json!(true);
    let unaffected = read(&db, second).unwrap().1.unwrap();
    let watch = watch.unwrap();
    let feed = events::Reader::open(&root.0).unwrap();
    assert!(feed.poll(&watch, watch.mark.head).unwrap().is_empty());
    bots::seed(&mut db, &space);
    assert!(feed.poll(&watch, watch.mark.head).is_err());
    assert!(feed
        .poll(&unaffected, unaffected.mark.head)
        .unwrap()
        .is_empty());
    input["cursor"] = Value::Null;
    let fresh = page(&db, input);
    assert_ne!(fresh["snapshot"], expanded["snapshot"]);
    assert_eq!(fresh["rows"], plain["rows"]);
}

#[test]
fn task_center_bot_keeps_original_versions_until_revocation() {
    let (_root, mut db) = open();
    db.upgrade_test_v9().unwrap();
    db.upgrade_test_v10().unwrap();
    let space = project_id(OWNER);
    let bot = bots::seed(&mut db, &space);
    let ctx = db.bot_caller(Some(space.clone()), true).unwrap();
    let mut input = request(Some(&space));
    input["bots"] = json!(true);
    let mut rail = input.clone();
    rail["rail"] = json!(true);
    let delegate = |db: &mut Store, version: i64| {
        let sid = format!("{version:032x}");
        let goal = format!("核对清单；准备第{version}批材料");
        let draft = serde_json::from_value(json!({"space":space,"id":sid,"generation":0,
            "goal":goal,"model":"auto","kind":"","sources":[],"message":null}))
        .unwrap();
        let generation = db.write_session(draft).unwrap();
        bots::call(
            db,
            Some(&space),
            json!({"action":"assignment.request","bot_id":bot,
            "session":sid,"generation":generation,"version":version,"expected":version,"goal":goal}),
        );
        db.workers.join().unwrap();
        let list = db
            .bot_read(&ctx, &json!({"action":"assignment.list","bot_id":bot}))
            .unwrap();
        let item = list["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["version"] == version)
            .unwrap();
        assert_eq!(item["state"], "completed");
        assert_eq!(item["binding_rev"], version);
        item.clone()
    };
    let upgrade = |db: &mut Store, version: i64, epoch: i64| {
        let trial = bots::publish(db, &space, &bot, version - 1, epoch);
        let receipt = bots::call(db, Some(&space), bots::enable(&bot, &trial, version, epoch));
        assert_eq!(receipt["binding"]["status"], "verified");
    };
    let control = |action: &str, epoch: i64| json!({"action":action,"bot_id":bot,"expected":epoch});
    let one = delegate(&mut db, 1);
    let (original, watch) = read(&db, input.clone()).unwrap();
    let label = &original["rows"][0]["bot"];
    assert_eq!(label["id"], bot);
    upgrade(&mut db, 2, 1);
    assert!(watch.unwrap().check(&db.db).is_err());
    let upgraded = page(&db, input.clone());
    assert_ne!(original["snapshot"], upgraded["snapshot"]);
    assert_eq!(&upgraded["rows"][0]["bot"], label);
    assert_eq!(page(&db, rail.clone())["rows"][0]["id"], one["task_id"]);
    assert!(!db
        .db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM bot_dispatch_eligible WHERE task_id=?)",
            [one["task_id"].as_str().unwrap()],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
    let two = delegate(&mut db, 2);
    assert_ne!(one["task_id"], two["task_id"]);
    bots::call(&mut db, Some(&space), control("bot.binding.pause", 2));
    let both = page(&db, input.clone());
    assert_eq!(both["rows"].as_array().unwrap().len(), 2);
    assert_eq!(page(&db, rail.clone())["rows"].as_array().unwrap().len(), 1);
    for item in [&one, &two] {
        let row = both["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == item["task_id"])
            .unwrap();
        assert_eq!(&row["bot"], label);
        let detail = db
            .bot_read(
                &ctx,
                &json!({"action":"assignment.get","bot_id":bot,
            "assignment_id":item["assignment_id"]}),
            )
            .unwrap();
        assert_eq!(&detail, item);
        let expanded = db
            .bot_read(
                &ctx,
                &json!({"action":"assignment.get","bot_id":bot,
            "assignment_id":item["assignment_id"],"models":true}),
            )
            .unwrap();
        assert_eq!(expanded, detail);
    }

    // Re-enabling the very same identity cannot repopulate a revoked rail.
    bots::call(&mut db, Some(&space), control("bot.binding.revoke", 3));
    upgrade(&mut db, 3, 4);
    assert_eq!(page(&db, rail.clone())["rows"], json!([]));
    let three = delegate(&mut db, 3);
    let rebound = page(&db, input.clone());
    assert_eq!(rebound["rows"].as_array().unwrap().len(), 3);
    for row in rebound["rows"].as_array().unwrap() {
        assert_eq!(row.get("bot").is_some(), row["id"] == three["task_id"]);
    }
    bots::call(&mut db, None, control("bot.archive", 1));
    bots::call(&mut db, None, control("bot.restore", 2));
    upgrade(&mut db, 4, 6);
    assert_eq!(page(&db, rail)["rows"], json!([]));
}

#[test]
fn center_authorization_snapshot_and_c1b() {
    let (root, mut db) = open();
    let d = draft();
    db.create_space(OTHER, "Second").unwrap();
    let h = db.preview(&d).unwrap();
    db.submit(&d, h["digest"].as_str().unwrap()).unwrap();
    let before = db.db.total_changes();
    let (all, watch) = read(&db, request(None)).unwrap();
    assert!(watch.is_none());
    assert_eq!(all["counts"]["all"], 1);
    assert_eq!(all["counts"]["acceptance"], 1);
    assert_eq!(all["rows"][0]["title"], d.goal);
    assert_eq!(page(&db, request(Some(OTHER)))["rows"], json!([]));
    let (single, watch) = read(&db, request(Some(&d.space))).unwrap();
    let mut watch = watch.unwrap();
    let flag = Arc::new(AtomicBool::new(true));
    watch.guard_center(flag.clone());
    let feed = events::Reader::open(&root.0).unwrap();
    assert!(feed.poll(&watch, watch.mark.head).unwrap().is_empty());
    flag.store(false, Ordering::Release);
    assert!(feed.poll(&watch, watch.mark.head).is_err());
    let mut resolve = request(Some(&d.space));
    resolve["resolve"] =
        json!({"snapshot":single["snapshot"],"space":d.space,"id":d.id,"kind":"task"});
    let (route, watch) = read(&db, resolve.clone()).unwrap();
    assert!(watch.is_none());
    assert_eq!(route["session"], d.session);
    assert_eq!(route["id"], d.id);
    resolve["query"] = json!("changed");
    assert_eq!(read(&db, resolve).err(), Some("ERR_CONSOLE_STALE"));
    assert_eq!(db.db.total_changes(), before);
}

fn history(store: &mut Store, space: &str, n: usize, title: &str) -> Value {
    let d = Draft {
        id: format!("{n:032x}"),
        space: space.into(),
        session: session(OWNER, space),
        goal: title.into(),
        ..draft()
    };
    let h = store.preview(&d).unwrap();
    store.submit(&d, h["digest"].as_str().unwrap()).unwrap()
}

#[test]
fn plan_is_one_attention_record_then_exactly_one_root() {
    let (root, mut db) = open();
    let space = project_id(OWNER);
    let input = request(Some(&space));
    let (_, watch) = read(&db, input.clone()).unwrap();
    let watch = watch.unwrap();
    let feed = events::Reader::open(&root.0).unwrap();
    let saved = db.save_plan(copy(CHECKLIST)).unwrap();
    let id = saved["id"].as_str().unwrap();
    assert!(feed.poll(&watch, watch.mark.head).is_err());
    let first = page(&db, input.clone());
    assert_eq!(first["counts"]["attention"], 1);
    assert_eq!(first["rows"][0]["kind"], "plan");
    assert!(!first.to_string().contains("answer"));
    let hash = db.preview_plan(&space, id, vec![]).unwrap();
    let result = db
        .submit_plan(&space, id, vec![], hash["digest"].as_str().unwrap())
        .unwrap();
    let second = page(&db, input.clone());
    assert_eq!(second["counts"]["all"], 1);
    assert_eq!(second["rows"][0]["id"], id);
    assert_eq!(second["rows"][0]["kind"], "task");
    assert_eq!(second["rows"][0]["group"], "acceptance");
    db.review(&space, id, 1, result["hash"].as_str().unwrap(), true)
        .unwrap();
    assert_eq!(page(&db, input.clone())["counts"]["ended"], 1);
    db.db
        .execute(
            "UPDATE messages SET plan_json=? WHERE operation_id GLOB 'plan:*'",
            [REPORT],
        )
        .unwrap();
    assert_eq!(read(&db, input).err(), Some(DENIED));
}

#[test]
fn scoped_search_group_counts_stale_pages_and_lost_rights() {
    let (_root, mut db) = open();
    let space = project_id(OWNER);
    db.create_space(OTHER, "Other").unwrap();
    for n in 1..=51 {
        history(&mut db, &space, n, "整理中文/英文清单 C:/private/file.txt");
    }
    let mut input = request(Some(&space));
    input["query"] = json!("英文");
    let first = page(&db, input.clone());
    assert_eq!(first["rows"].as_array().unwrap().len(), 50);
    assert_eq!(first["counts"]["acceptance"], 51);
    assert!(!first.to_string().contains("private"));
    history(&mut db, OTHER, 200, "同名中文/英文清单");
    input["cursor"] = first["next"].clone();
    let last = page(&db, input.clone());
    assert_eq!(last["snapshot"], first["snapshot"]);
    assert_eq!(last["rows"].as_array().unwrap().len(), 1);
    assert_eq!(last["previous"]["offset"], 0);
    let mut forged = input.clone();
    forged["space"] = json!(OTHER);
    assert_eq!(read(&db, forged).err(), Some("ERR_CONSOLE_STALE"));
    assert_eq!(page(&db, request(None))["counts"]["all"], 52);
    let (d, _) = enqueue(&mut db, 3);
    assert_eq!(read(&db, input).err(), Some("ERR_CONSOLE_STALE"));
    let mut active = request(None);
    active["group"] = json!("active");
    let a = page(&db, active.clone());
    assert_eq!(
        a["counts"],
        json!({"all":53,"active":1,"acceptance":52,"attention":0,"ended":0})
    );
    assert_eq!(a["rows"][0]["id"], d.id);
    active["legacyStatus"] = json!("pending");
    let filtered = page(&db, active);
    assert_eq!(filtered["counts"]["all"], 52);
    assert_eq!(filtered["rows"], json!([]));
    db.db
        .execute(
            "UPDATE sessions SET state='closed' WHERE owner_id=? AND space_id=? AND session_id=?",
            params![OWNER, OTHER, session(OWNER, OTHER)],
        )
        .unwrap();
    let current = page(&db, request(None));
    assert_eq!(current["counts"]["all"], 52);
    assert!(!current.to_string().contains("Other"));
    assert_eq!(read(&db, request(Some(OTHER))).err(), Some(DENIED));
}

#[test]
fn unknown_coverage_cannot_issue_counts_or_subscriptions() {
    let (root, mut db) = open();
    let space = project_id(OWNER);
    history(&mut db, &space, 100, "测试项目");
    let input = request(Some(&space));
    let reader = db.center_reader().unwrap();
    let (_, watch) = read(&db, input.clone()).unwrap();
    let watch = watch.unwrap();
    let feed = events::Reader::open(&root.0).unwrap();
    let file = root
        .0
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("studio.sqlite3-wal");
    std::fs::write(&file, b"orphan").unwrap();
    assert_eq!(reader.verify(&db), Err("ERR_CONSOLE_STALE"));
    assert!(feed.poll(&watch, watch.mark.head).is_err());
    let (p, w) = read(&db, input.clone()).unwrap();
    assert_eq!(p["rows"].as_array().unwrap().len(), 1);
    assert_eq!(p["counts"], Value::Null);
    assert_eq!(p["coverage"], "partial");
    assert!(w.is_none());
    std::fs::remove_file(file).unwrap();
    let (p, w) = read(&db, input.clone()).unwrap();
    assert_eq!(p["coverage"], "full");
    let mark = w.unwrap();
    db.db.execute("INSERT INTO projection_views(owner_id,space_id,view_id,library,revision,writable,closed)
        VALUES(?,?,1,?,1,0,1)",params![OWNER,space,sha256(b"test")]).unwrap();
    assert!(feed.poll(&mark, mark.mark.head).is_err());
    assert!(read(&db, input).unwrap().1.is_none());
}

#[test]
fn malformed_and_cross_row_requests_cannot_resolve() {
    let (_root, mut db) = open();
    let space = project_id(OWNER);
    let t = history(&mut db, &space, 1, "核对范围");
    let mut input = request(None);
    let p = page(&db, input.clone());
    for (key, value) in [
        ("source", json!("root")),
        ("group", json!("archived")),
        ("mode", json!("any")),
        ("board", json!(1)),
        ("query", json!("A".repeat(49))),
        ("legacyStatus", json!("已完成")),
    ] {
        let mut forged = input.clone();
        forged[key] = value;
        assert_eq!(read(&db, forged).err(), Some(INVALID));
    }
    input["resolve"] = json!({"snapshot":p["snapshot"],"kind":"task","space":OTHER,"id":t["id"]});
    assert_eq!(read(&db, input).err(), Some(DENIED));
}

#[test]
fn task_center_plan_artifact_is_verified_in_batch() {
    let (_root, mut store) = open();
    let space = project_id(OWNER);
    let saved = store.save_plan(copy(CHECKLIST)).unwrap();
    let id = saved["id"].as_str().unwrap();
    let hash = store.preview_plan(&space, id, vec![]).unwrap();
    let task = store
        .submit_plan(&space, id, vec![], hash["digest"].as_str().unwrap())
        .unwrap();
    store
        .review(&space, id, 1, task["hash"].as_str().unwrap(), true)
        .unwrap();
    let original = record::read(&store.db, OWNER, &space, id).unwrap();
    assert_eq!(original["artifacts"][0]["status"], "accepted");
    let key = store
        .db
        .query_row(
            "SELECT space_id,deliverable_id,version FROM deliverables WHERE task_id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    let keys = std::collections::BTreeSet::from([key]);
    let plans = plans::saved(&store.db, OWNER, None)
        .unwrap()
        .into_iter()
        .map(|s| ((s.space.clone(), s.id.clone()), s))
        .collect();
    let rows = outcomes::batch::read(&store.db, OWNER, &keys, &plans, &Default::default()).unwrap();
    let v = rows.get(keys.first().unwrap()).expect("verified artifact");
    assert_eq!(v["task"], id);
    assert_eq!(v["status"], "accepted");
    assert_eq!(v["proof"], original["artifacts"][0]["proof"]);
}

#[test]
#[ignore = "release B1 SQL evidence, creates 2,000 isolated task receipts"]
fn task_center_query_counts() {
    let (root, mut db) = open();
    db.create_space(OTHER, "Second").unwrap();
    let home = project_id(OWNER);
    let sample = |db: &Store, space: Option<&str>, n: usize, studio: bool| {
        let (p, pair, stages) = center::meter::measure(|| page(db, request(space)));
        assert_eq!(p["counts"]["all"], n);
        assert_eq!(p["rows"].as_array().unwrap().len(), n.min(50));
        assert_eq!((pair[0].begin, pair[0].commit), (1, 1));
        assert_eq!(
            (pair[1].begin, pair[1].commit),
            (studio as usize, studio as usize)
        );
        eprintln!(
            "B1 n={n} scoped={} CTSK={} Studio={} us={stages:?}",
            space.is_some(),
            pair[0].statements,
            pair[1].statements
        );
        pair
    };
    // Mix one genuine legacy job into a copy of the relevant prefix, so the
    // original reader can still prove Studio absent for its C1b comparison.
    let mixed = |store: &Store, n: usize| {
        let copy = checklist::tests::Managed::new();
        store
            .db
            .backup(rusqlite::DatabaseName::Main, &copy.0, None)
            .unwrap();
        let scoped = Store::open(&copy.0, OWNER, false).unwrap();
        let path = copy
            .0
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("studio.sqlite3");
        let sample_file = agent_proto::workspace::Product {
            name: "plan.md".into(),
            mime: "text/markdown".into(),
            bytes: b"agenda".to_vec(),
        };
        let _studio = crate::studio::Studio::open(&path, vec![(sample_file, 0., 0.)]).unwrap();
        let conn = Connection::open(&path).unwrap();
        conn.execute("INSERT INTO jobs(id,operation,fingerprint,board,board_revision,kind,title,inputs,output,state)
            VALUES(1,'inspect-1','x',1,1,'inspect','job','[1]',NULL,'pending')",[]).unwrap();
        sample(&scoped, None, n, true)
    };
    let mixed_counts = mixed(&db, 1);
    let mut baseline = None;
    for n in 1..=1000 {
        history(&mut db, &home, n, "整理清单");
        if n == 1 {
            sample(&db, None, 1, false);
        }
        if matches!(n, 50 | 500) {
            assert_eq!(mixed_counts, mixed(&db, 2 * n));
        }
        history(&mut db, OTHER, n + 1000, "盘点库存");
        if matches!(n, 1 | 50 | 100 | 500 | 1000) {
            let pair = (
                sample(&db, Some(&home), n, false),
                sample(&db, None, 2 * n, false),
            );
            assert_eq!(*baseline.get_or_insert(pair), pair);
        }
    }
    let path = root
        .0
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("studio.sqlite3");
    let _studio = crate::studio::Studio::open(&path, vec![]).unwrap();
    let one = sample(&db, Some(&home), 1000, true);
    let both = sample(&db, None, 2000, true);
    assert_eq!(one, both);
    assert_eq!(mixed_counts, both);

    let mut q = db
        .db
        .prepare(concat!(
            "EXPLAIN QUERY PLAN ",
            include_str!("../center/roots.sql")
        ))
        .unwrap();
    let plan = q
        .query_map([OWNER, &home], |r| r.get::<_, String>(3))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    let indexed = plan.iter().filter(|s| s.starts_with("SEARCH ")).count();
    let scans = plan.iter().filter(|s| s.starts_with("SCAN ")).count();
    eprintln!("B1 roots.sql indexed searches={indexed} scans={scans}");
    assert!(plan.iter().any(|s| s.starts_with("SEARCH u ")));
    let studio_plan = Connection::open(&path).unwrap();
    let mut q=studio_plan.prepare("EXPLAIN QUERY PLAN SELECT b.id,b.name,s.space_id FROM boards b LEFT JOIN board_spaces s ON s.board=b.id").unwrap();
    let plan = q
        .query_map([], |r| r.get::<_, String>(3))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    eprintln!("B1 board scope plan={plan:?}");
    assert!(plan.iter().any(|s| s.starts_with("SEARCH s ")));
}
