use super::*;
use crate::local_tasks::store::console::{all, first, Cursor, Filter};

fn filter(query: &str) -> Filter {
    serde_json::from_value(json!({"mode":"all","group":"all","query":query})).unwrap()
}
fn cursor(page: &Value, offset: usize) -> Cursor {
    serde_json::from_value(json!({"snapshot":page["snapshot"],"offset":offset})).unwrap()
}

fn history(store: &mut Store, space: &str, n: usize, goal: &str) -> Value {
    let d = Draft {
        id: format!("{n:032x}"),
        space: space.into(),
        session: session(OWNER, space),
        goal: goal.into(),
        ..draft()
    };
    let hash = store.preview(&d).unwrap();
    store.submit(&d, hash["digest"].as_str().unwrap()).unwrap()
}

#[test]
fn console_authorized_titles_only_and_scoped_pagination() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let space = project_id(OWNER);
    db.create_space(OTHER, "第二个项目").unwrap();
    let unique = history(&mut db, OTHER, 109, "提交 Alpha 报表");
    for (n, (goal, word)) in [
        ("整理中文/英文术语对照表", "英文"),
        ("核对线上/线下清单", "线下"),
        ("梳理 2026/12/22 周报", "周报"),
        ("复核 <首页> 文案", "文案"),
        ("核对 {金额} 字段", "字段"),
    ]
    .into_iter()
    .enumerate()
    {
        history(&mut db, OTHER, 200 + n, goal);
        let result = db.console_snapshot(OTHER, filter(word), None).unwrap();
        assert_eq!(result["counts"]["all"], 1, "{word}");
        assert_eq!(result["rows"][0]["title"], goal);
    }
    history(&mut db, &space, 101, "提交 Alpha 报表");
    history(
        &mut db,
        &space,
        102,
        "核对报价 C:\\private folder\\报价.xlsx\n敏感文本",
    );
    history(&mut db, &space, 103, "复核资料 /home/secret/report.txt");
    history(&mut db, &space, 104, "整理日程 附件正文：隐藏附件");
    history(&mut db, &space, 105, &"清".repeat(55));
    history(&mut db, &space, 106, "\\\\server\\private\\doc");
    for n in 110..155 {
        history(&mut db, &space, n, &format!("项目清单 {n}"));
    }
    let changes = db.db.total_changes();
    let page = db.console_snapshot(&space, all(), None).unwrap();
    let tail = db
        .console_snapshot(&space, all(), Some(cursor(&page, 50)))
        .unwrap();
    assert_eq!(page["rows"].as_array().unwrap().len(), 50);
    assert_eq!(tail["rows"].as_array().unwrap().len(), 1);
    assert_eq!(
        page["counts"],
        json!({"all":51,"active":0,"attention":0,"acceptance":51,"ended":0})
    );
    assert_eq!(tail["more"], false);
    assert_eq!(page["snapshot"], tail["snapshot"]);
    let rows: Vec<_> = page["rows"]
        .as_array()
        .unwrap()
        .iter()
        .chain(tail["rows"].as_array().unwrap())
        .collect();
    assert_eq!(
        rows.iter()
            .map(|r| r["id"].as_str().unwrap())
            .collect::<std::collections::HashSet<_>>()
            .len(),
        51
    );
    assert!(rows.iter().any(|r| r["title"] == "核对报价"));
    assert!(rows.iter().any(|r| r["title"] == "复核资料"));
    assert!(rows.iter().any(|r| r["title"] == "整理日程"));
    assert!(rows.iter().any(|r| r["title"] == "清".repeat(48)));
    assert!(rows
        .iter()
        .any(|r| r["title"].as_str().unwrap().starts_with("整理清单 · ")));
    for needle in ["private", "server", "敏感文本", "secret", "隐藏附件"] {
        assert!(!format!("{page}{tail}").contains(needle));
        assert_eq!(
            db.console_snapshot(&space, filter(needle), None).unwrap()["counts"]["all"],
            0
        );
    }
    let found = db.console_snapshot(&space, filter("alpha"), None).unwrap();
    assert_eq!(found["counts"]["all"], 1);
    assert_ne!(found["rows"][0]["id"], unique["id"]);
    assert_eq!(
        db.console_snapshot(OTHER, all(), None).unwrap()["counts"]["all"],
        6
    );
    assert_eq!(
        db.console_snapshot(OTHER, all(), Some(first(&page))),
        Err("ERR_CONSOLE_STALE")
    );
    assert_eq!(
        db.console_snapshot(&space, filter("报价"), Some(cursor(&page, 50))),
        Err("ERR_CONSOLE_STALE")
    );
    assert_eq!(db.console_snapshot(TASK, all(), None), Err(DENIED));
    assert_eq!(db.db.total_changes(), changes);
    let row = &tail["rows"][0];
    let result = db.detail(&space, row["id"].as_str().unwrap()).unwrap();
    db.review(
        &space,
        row["id"].as_str().unwrap(),
        1,
        result["hash"].as_str().unwrap(),
        true,
    )
    .unwrap();
    assert_eq!(
        db.console_snapshot(&space, all(), Some(cursor(&page, 50))),
        Err("ERR_CONSOLE_STALE")
    );
}

#[test]
fn console_four_roots_pending_failure_unknown_and_accepted_are_read_only() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let space = project_id(OWNER);
    let (d, queued) = enqueue(&mut db, 1);
    let done = db.control(control(&queued, "advance", 100)).unwrap();
    db.review(
        &space,
        &d.id,
        done["revision"].as_i64().unwrap(),
        done["hash"].as_str().unwrap(),
        true,
    )
    .unwrap();
    let (d, queued) = enqueue(&mut db, 2);
    db.control(control(&queued, "advance", 101)).unwrap();
    for n in [3, 4] {
        let (draft, _) = enqueue(&mut db, n);
        let (_, exec, _) = lifecycle::current(&db.db, OWNER, &space, &draft.id).unwrap();
        let tx = db.db.transaction().unwrap();
        lifecycle::begin(db.executors, &tx, OWNER, &draft, &exec, 1).unwrap();
        if n == 3 {
            lifecycle::finish(
                db.executors,
                &tx,
                OWNER,
                &draft,
                &exec,
                1,
                2,
                Err("ERR_CASE_FAILED"),
            )
            .unwrap()
        }
        tx.commit().unwrap();
    }
    db.save_plan(copy(CHECKLIST)).unwrap();
    let read = |db: &Store| {
        let changes = db.db.total_changes();
        let page = db.console_snapshot(&space, all(), None).unwrap();
        assert_eq!(
            page["counts"],
            json!({"all":4,"active":0,"attention":2,"acceptance":1,"ended":1})
        );
        for stage in ["ended", "acceptance", "failed", "reconcile"] {
            assert_eq!(
                page["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|r| r["stage"] == stage)
                    .count(),
                1
            )
        }
        let local = page["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == d.id)
            .unwrap();
        assert_eq!(local["done"], 1);
        assert_eq!(local["total"], 1);
        let detail = db
            .console_detail(&space, all(), first(&page), &d.id)
            .unwrap();
        assert_eq!(detail["steps"][0]["state"], "completed");
        assert_eq!(detail["usage"]["attempts"], 1);
        assert_eq!(detail["evidence"].as_array().unwrap().len(), 1);
        for key in [
            "goal",
            "sources",
            "output",
            "criterion",
            "request_json",
            "token",
            "cost",
            "balance",
        ] {
            assert!(detail.get(key).is_none())
        }
        assert_eq!(db.db.total_changes(), changes);
        (page["snapshot"].clone(), detail)
    };
    let before = read(&db);
    drop(db);
    let db = Store::open(&path.0, OWNER, false).unwrap();
    assert_eq!(read(&db), before);
}
