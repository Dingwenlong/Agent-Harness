use super::*;
use crate::local_tasks::{PlanCopy, Source};
use std::path::PathBuf;

const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const TASK: &str = "cccccccccccccccccccccccccccccccc";

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let mut bytes = [0u8; 16];
        getrandom::getrandom(&mut bytes).unwrap();
        Self(std::env::temp_dir().join(format!("task-test-{}.sqlite3", sha256(&bytes))))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        for suffix in ["", "-shm", "-wal", "-journal"] {
            let mut p = self.0.as_os_str().to_owned();
            p.push(suffix);
            let _ = std::fs::remove_file(p);
        }
    }
}

fn draft() -> Draft {
    let space = project_id(OWNER);
    Draft {
        id: TASK.into(),
        session: session(OWNER, &space),
        space,
        revision: 1,
        mode: "work".into(),
        action: "checklist".into(),
        goal: "确认库存；准备备货；确认库存".into(),
        sources: vec![],
    }
}

#[test]
fn no_canvas_and_one_durable_decision() {
    let path = Temp::new();
    assert!(Store::open(&path.0, OWNER, false).is_err());
    assert!(!path.0.exists());
    let mut store = Store::open(&path.0, OWNER, true).unwrap();
    let d = draft();
    let initial = store.list().unwrap();
    assert_eq!(initial["home"], d.space);
    assert_eq!(initial["spaces"][0]["name"], "个人项目");
    assert_eq!(initial["tasks"], json!([]));
    let preview = store.preview(&d).unwrap();
    assert_eq!(store.list().unwrap(), initial);
    let hash = preview["digest"].as_str().unwrap();
    assert_eq!(store.submit(&d, "wrong"), Err(STALE));
    let task = store.submit(&d, hash).unwrap();
    assert_eq!(task["outcome"], "pending");
    assert_eq!(task["state"], "completed");
    assert_eq!(task["criterion"], preview["criterion"]);
    assert_eq!(task["sources"], json!([]));
    assert_eq!(store.submit(&d, hash).unwrap(), task);
    let mut changed = d.clone();
    changed.goal.push('1');
    assert_eq!(store.submit(&changed, hash), Err(CONFLICT));
    let sum = task["hash"].as_str().unwrap();
    assert_eq!(store.review(&d.space, TASK, 2, sum, true), Err(STALE));
    assert_eq!(store.review(&d.space, TASK, 1, hash, true), Err(STALE));
    let accepted = store.review(&d.space, TASK, 1, sum, true).unwrap();
    assert_eq!(accepted["outcome"], "accepted");
    assert_eq!(accepted["revision"], 2);
    drop(store);
    assert!(Store::open(&path.0, OTHER, true).is_err());
    let mut store = Store::open(&path.0, OWNER, true).unwrap();
    assert_eq!(store.detail(&d.space, TASK).unwrap(), accepted);
    assert_eq!(
        store.review(&d.space, TASK, 1, sum, true).unwrap(),
        accepted
    );
    assert_eq!(store.review(&d.space, TASK, 1, sum, false), Err(STALE));
    assert_eq!(store.submit(&d, hash).unwrap(), accepted);
    let valid:bool=store.db.query_row(
        "SELECT (SELECT count(*) FROM spaces)=1 AND (SELECT count(*) FROM personal_home)=1
           AND (SELECT count(*) FROM tasks)=1 AND (SELECT count(*) FROM deliverables)=1
           AND (SELECT count(*) FROM feedback_events)=1 AND (SELECT count(*) FROM messages)=2
           AND (SELECT count(*) FROM audit_logs)=3 AND (SELECT count(*) FROM event_outbox)=3
           AND NOT EXISTS(SELECT 1 FROM sqlite_schema WHERE name LIKE '%board%' OR name LIKE '%canvas%')
           AND (SELECT json_array_length(scope_json,'$.source_refs') FROM tasks)=1
           AND NOT EXISTS(SELECT 1 FROM audit_logs WHERE instr(payload_json,'确认库存')>0)
           AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
        [],|r|r.get(0)).unwrap();
    assert!(valid);
}

#[test]
fn competing_confirmations_commit_one_task_and_one_decision() {
    use std::sync::{Arc, Barrier};
    let path = Temp::new();
    let first = Store::open(&path.0, OWNER, true).unwrap();
    let second = Store::open(&path.0, OWNER, false).unwrap();
    let gate = Arc::new(Barrier::new(2));
    let run = |mut db: Store, accept: bool| {
        let gate = gate.clone();
        std::thread::spawn(move || {
            let d = draft();
            let preview = db.preview(&d).unwrap();
            gate.wait();
            let task = db.submit(&d, preview["digest"].as_str().unwrap()).unwrap();
            db.review(&d.space, TASK, 1, task["hash"].as_str().unwrap(), accept)
        })
    };
    let a = run(first, true);
    let b = run(second, false);
    let outcomes = [a.join().unwrap(), b.join().unwrap()];
    assert_eq!(outcomes.iter().filter(|r| r.is_ok()).count(), 1);
    assert!(outcomes.contains(&Err(STALE)));
    let db = Store::open(&path.0, OWNER, false).unwrap();
    assert_eq!(db.list().unwrap()["tasks"].as_array().unwrap().len(), 1);
    let winner = outcomes.into_iter().find_map(Result::ok).unwrap();
    assert_eq!(db.detail(&draft().space, TASK).unwrap(), winner);
}

#[test]
fn project_and_source_binding() {
    let path = Temp::new();
    let mut store = Store::open(&path.0, OWNER, true).unwrap();
    let list = store.create_space(OTHER, "仓库").unwrap();
    assert_eq!(list["spaces"].as_array().unwrap().len(), 2);
    assert_eq!(list, store.create_space(OTHER, "仓库").unwrap());
    assert_eq!(store.create_space(OTHER, "同名键"), Err(CONFLICT));
    let mut d = draft();
    d.space = OTHER.into();
    d.action = "report".into();
    d.sources.push(Source {
        name: "stock.txt".into(),
        text: "原始库存".into(),
    });
    assert_eq!(store.preview(&d), Err(DENIED));
    d.session = session(OWNER, OTHER);
    let preview = store.preview(&d).unwrap();
    let token = preview["digest"].as_str().unwrap();
    let mut altered = d.clone();
    altered.sources[0].text.push('1');
    assert_eq!(store.submit(&altered, token), Err(STALE));
    let t = store.submit(&d, token).unwrap();
    assert_eq!(t["sources"][0]["text"], "原始库存");
    assert_eq!(t["sources"][0]["hash"], sha256("原始库存".as_bytes()));
    assert_eq!(store.detail(&project_id(OWNER), TASK), Err(DENIED));
    let hash = t["hash"].as_str().unwrap();
    assert_eq!(
        store.review(OTHER, TASK, 1, hash, false).unwrap()["outcome"],
        "rejected"
    );
    store
        .db
        .execute(
            "UPDATE sessions SET state='closed' WHERE space_id=?",
            [OTHER],
        )
        .unwrap();
    assert_eq!(store.detail(OTHER, TASK), Err(DENIED));
    assert_eq!(store.list().unwrap()["tasks"], json!([]));
    assert_eq!(store.submit(&d, token), Err(DENIED));
}

#[test]
fn rollback_and_tamper_denials() {
    let path = Temp::new();
    let mut store = Store::open(&path.0, OWNER, true).unwrap();
    let d = draft();
    let preview = store.preview(&d).unwrap();
    let token = preview["digest"].as_str().unwrap();
    store
        .db
        .execute_batch(
            "CREATE TEMP TRIGGER stop_publish BEFORE INSERT ON main.event_outbox
        BEGIN SELECT RAISE(ABORT,'fault'); END;",
        )
        .unwrap();
    assert_eq!(store.submit(&d, token), Err(UNAVAILABLE));
    assert_eq!(store.list().unwrap()["tasks"], json!([]));
    store
        .db
        .execute_batch("DROP TRIGGER temp.stop_publish;")
        .unwrap();
    let t = store.submit(&d, token).unwrap();
    store
        .db
        .execute(
            "UPDATE messages SET body_json=json_set(body_json,'$.output','changed')
        WHERE role='assistant'",
            [],
        )
        .unwrap();
    assert_eq!(
        store.review(&d.space, TASK, 1, t["hash"].as_str().unwrap(), true),
        Err(DENIED)
    );
    store
        .db
        .execute("UPDATE sessions SET state='closed'", [])
        .unwrap();
    assert_eq!(store.list(), Err(DENIED));
    drop(store);
    assert!(Store::open(&path.0, OWNER, true).is_err());
}

const CHECKLIST: &str = r#"[["checklist","发布准备",["核对包名","核对测试记录"]]]"#;
const REPORT: &str = r#"[["materials","*"],["report","进展汇总"]]"#;

fn copy(answer: &str) -> PlanCopy {
    PlanCopy {
        origin: "d".repeat(64),
        goal: "帮我拆分发布前的工作".into(),
        answer: answer.into(),
    }
}

#[test]
fn saved_answer_is_local_one_shot_and_review_is_separate() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let home = project_id(OWNER);
    let saved = db.save_plan(copy(CHECKLIST)).unwrap();
    let id = saved["id"].as_str().unwrap();
    assert_eq!(saved["hash"], sha256(CHECKLIST.as_bytes()));
    assert!(saved.get("origin").is_none());
    assert_eq!(db.save_plan(copy(CHECKLIST)).unwrap(), saved);
    assert_eq!(db.save_plan(copy(REPORT)), Err(CONFLICT));
    assert_eq!(
        db.save_plan(PlanCopy {
            goal: "其他目标".into(),
            ..copy(CHECKLIST)
        }),
        Err(CONFLICT)
    );
    let mut forged = draft();
    forged.id = id.into();
    assert_eq!(db.preview(&forged), Err(CONFLICT));
    assert_eq!(db.submit(&forged, &"0".repeat(64)), Err(CONFLICT));
    db.create_space(OTHER, "其他项目").unwrap();
    assert_eq!(db.preview_plan(OTHER, id, vec![]), Err(DENIED));
    let preview = db.preview_plan(&home, id, vec![]).unwrap();
    let digest = preview["digest"].as_str().unwrap();
    assert_eq!(db.submit_plan(&home, id, vec![], "wrong"), Err(STALE));
    drop(db);
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    let list = db.list().unwrap();
    assert_eq!(list["plans"], json!([saved]));
    assert_eq!(list["tasks"], json!([]));
    let task = db.submit_plan(&home, id, vec![], digest).unwrap();
    assert_eq!(
        task["output"],
        "# 待办清单\n\n- [ ] 核对包名\n- [ ] 核对测试记录\n"
    );
    assert_eq!(task["goal"], saved["goal"]);
    assert_eq!(task["outcome"], "pending");
    assert_eq!(task["plan"]["delivered"], true);
    assert_eq!(db.save_plan(copy(CHECKLIST)).unwrap(), task["plan"]);
    assert_eq!(db.preview_plan(&home, id, vec![]), Err(CONFLICT));
    let reviewed = db
        .review(&home, id, 1, task["hash"].as_str().unwrap(), true)
        .unwrap();
    drop(db);
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    assert_eq!(db.submit_plan(&home, id, vec![], digest).unwrap(), reviewed);
    let list = db.list().unwrap();
    assert_eq!(list["plans"][0]["delivered"], true);
    assert_eq!(list["tasks"][0]["goal"], saved["goal"]);
    assert_eq!(list["tasks"][0]["outcome"], "accepted");
    let intact: bool = db
        .db
        .query_row(
            "SELECT (SELECT count(*) FROM tasks)=1 AND (SELECT count(*) FROM messages)=3
           AND (SELECT count(*) FROM deliverables)=1 AND (SELECT count(*) FROM feedback_events)=1
           AND (SELECT json_array_length(scope_json,'$.source_refs') FROM tasks)=2
           AND NOT EXISTS(SELECT 1 FROM audit_logs WHERE instr(payload_json,'核对包名')>0)
           AND NOT EXISTS(SELECT 1 FROM event_outbox WHERE destination<>'local')
           AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(intact);
}

#[test]
fn plan_inputs_change_before_confirmation_only() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let home = project_id(OWNER);
    let saved = db.save_plan(copy(REPORT)).unwrap();
    let id = saved["id"].as_str().unwrap();
    let file = |text: &str| {
        vec![Source {
            name: "stock.txt".into(),
            text: text.into(),
        }]
    };
    let first = db.preview_plan(&home, id, file("库存一")).unwrap();
    let second = db.preview_plan(&home, id, file("库存二")).unwrap();
    let d1 = first["digest"].as_str().unwrap();
    let d2 = second["digest"].as_str().unwrap();
    assert_ne!(d1, d2);
    assert_eq!(db.submit_plan(&home, id, file("库存二"), d1), Err(STALE));
    let task = db.submit_plan(&home, id, file("库存二"), d2).unwrap();
    let output = task["output"].as_str().unwrap();
    assert!(output.contains("进展汇总") && output.contains("库存二") && !output.contains("库存一"));
    assert_eq!(db.submit_plan(&home, id, file("库存一"), d2), Err(CONFLICT));
    assert_eq!(db.submit_plan(&home, id, file("库存一"), d1), Err(CONFLICT));
    assert_eq!(db.submit_plan(&home, id, file("库存二"), d2).unwrap(), task);
    db.db
        .execute(
            "UPDATE messages SET plan_json=? WHERE operation_id GLOB 'plan:*'",
            [CHECKLIST],
        )
        .unwrap();
    assert_eq!(db.detail(&home, id), Err(DENIED));
    assert_eq!(
        db.review(&home, id, 1, task["hash"].as_str().unwrap(), true),
        Err(DENIED)
    );
    assert_eq!(db.save_plan(copy(REPORT)), Err(DENIED));
}

#[test]
fn failed_publish_keeps_consumed_plan_across_restart() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let home = project_id(OWNER);
    let saved = db.save_plan(copy(CHECKLIST)).unwrap();
    let id = saved["id"].as_str().unwrap();
    let preview = db.preview_plan(&home, id, vec![]).unwrap();
    let digest = preview["digest"].as_str().unwrap();
    db.db
        .execute_batch(
            "CREATE TEMP TRIGGER fail_delivery BEFORE INSERT ON main.deliverables
        BEGIN SELECT RAISE(ABORT,'fault'); END;",
        )
        .unwrap();
    assert_eq!(db.submit_plan(&home, id, vec![], digest), Err(UNAVAILABLE));
    drop(db);
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    let plan = db.save_plan(copy(CHECKLIST)).unwrap();
    assert_eq!(plan["blocked"], true);
    assert_eq!(plan["delivered"], false);
    assert_eq!(db.preview_plan(&home, id, vec![]), Err("ERR_PLAN_BLOCKED"));
    assert_eq!(
        db.submit_plan(&home, id, vec![], digest),
        Err("ERR_PLAN_BLOCKED")
    );
    assert!(db.list().unwrap()["tasks"].as_array().unwrap().is_empty());
}

#[test]
fn plan_accepts_only_the_declared_grammar() {
    use crate::local_tasks::execute::ToolPlan;
    for answer in [
        "[]",
        "true",
        r#"[["execute","run"]]"#,
        r#"[["materials","/"],["review","标题"]]"#,
        r#"[["materials","*"],["report","标题"],["review","标题"]]"#,
        r#"[["materials","*"],["delete","标题"]]"#,
        r#"[["checklist","短标题",["重复","重复"]]]"#,
        r#"[["checklist","短标题",["第一；第二"]]]"#,
        r#"[["checklist","短标题",["abc\n123"]]]"#,
        r#"[["checklist","短标题",["abc\u202e123"]]]"#,
        r#"[["checklist","短标题",[]]]"#,
        r#"[["checklist","带空格 ",["待办"]]]"#,
    ] {
        assert!(ToolPlan::parse(&copy(answer)).is_err());
    }
    for action in ["review", "patch", "report"] {
        let answer = json!([["materials", "*"], [action, "标题"]]).to_string();
        assert_eq!(ToolPlan::parse(&copy(&answer)).unwrap().action, action);
    }
    let too_long = json!([["checklist", "清单", vec!["x".repeat(81)]]]).to_string();
    assert!(ToolPlan::parse(&copy(&too_long)).is_err());
}
