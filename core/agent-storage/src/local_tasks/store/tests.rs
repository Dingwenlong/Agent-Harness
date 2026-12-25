use super::*;
mod dispatch_tests;
mod task_center_tests;
use crate::local_tasks::{PlanCopy, Source};
use agent_local_tools::execute::produce;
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
        bindings: vec![],
        knowledge: vec![],
        delivery: None,
        policy: None,
        executor: None,
        generation: None,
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
    assert_eq!(
        store.files().unwrap(),
        json!([{"space":OTHER,"id":TASK,"sources":["stock.txt"],"filename":"report.md"}])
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
    assert_eq!(store.files().unwrap(), json!([]));
    assert_eq!(store.submit(&d, token), Err(DENIED));
}

#[test]
fn files_only_returns_ordered_names_and_task_keys() {
    let path = Temp::new();
    let mut store = Store::open(&path.0, OWNER, true).unwrap();
    let mut d = draft();
    d.action = "report".into();
    d.sources = inputs(&["私密材料一", "私密材料二"]);
    d.sources[0].name = "资料.txt".into();
    let preview = store.preview(&d).unwrap();
    assert_eq!(store.files().unwrap(), json!([]));
    store
        .submit(&d, preview["digest"].as_str().unwrap())
        .unwrap();
    assert_eq!(
        store.files().unwrap(),
        json!([{"space":d.space,"id":TASK,"sources":["资料.txt","private 1.txt"],"filename":"report.md"}])
    );
    for (role, key, original) in [
        ("human", "$.sources[0].name", "资料.txt"),
        ("assistant", "$.filename", "report.md"),
    ] {
        let update = "UPDATE messages SET body_json=json_set(body_json,?,?) WHERE role=?";
        store
            .db
            .execute(update, [key, "C:/private/secret.txt", role])
            .unwrap();
        assert_eq!(store.files(), Err(DENIED));
        store.db.execute(update, [key, original, role]).unwrap();
    }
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
    assert_eq!(store.files(), Err(DENIED));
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
    assert_eq!(db.files().unwrap(), json!([]));
    let task = db.submit_plan(&home, id, vec![], digest).unwrap();
    assert_eq!(
        db.files().unwrap(),
        json!([{"space":home,"id":id,"sources":[],"filename":"checklist.md"}])
    );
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
    assert_eq!(db.files(), Err(DENIED));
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
    assert_eq!(db.list().unwrap()["tasks"][0]["id"], id);
}

#[test]
fn plan_accepts_only_the_declared_grammar() {
    use crate::local_tasks::ToolPlan;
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

fn inputs(texts: &[&str]) -> Vec<Source> {
    texts
        .iter()
        .enumerate()
        .map(|(i, text)| Source {
            name: format!("private {i}.txt"),
            text: (*text).into(),
        })
        .collect()
}

#[test]
fn decisions_use_only_counts_and_grouped_sources_remain_reviewable() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let home = project_id(OWNER);
    let saved = db.save_plan(copy(REPORT)).unwrap();
    let id = saved["id"].as_str().unwrap();
    let files = inputs(&["秘密\n", "秘密\n", "另外一行"]);
    assert_eq!(db.loop_start(&home, id, files.clone()), Err(DENIED));
    assert_eq!(db.loop_source(OTHER, id), Err(DENIED));
    let matched = json!({"origin":copy(REPORT).origin,"hash":saved["hash"]});
    assert_eq!(db.loop_source(&home, id).unwrap(), matched);
    assert_eq!(db.loop_start(&home, id, vec![]), Err("ERR_INPUT_INVALID"));
    assert_eq!(db.loop_source(&home, id).unwrap(), matched);
    let mut peer = Store::open(&path.0, OWNER, false).unwrap();
    assert_eq!(peer.loop_source(&home, id).unwrap(), matched);
    assert_eq!(
        db.loop_start(&home, id, files.clone()).unwrap(),
        json!({"allowed":["inspect","stop"],"facts":[]})
    );
    assert_eq!(
        peer.loop_start(&home, id, files.clone()),
        Err("ERR_PLAN_BLOCKED")
    );
    assert_eq!(
        peer.loop_step(&home, id, "inspect", None),
        Err("ERR_PLAN_BLOCKED")
    );
    assert_eq!(db.preview_plan(&home, id, files), Err("ERR_PLAN_BLOCKED"));
    assert_eq!(db.loop_step(OTHER, id, "stop", None), Err(DENIED));
    let mut step = |action| db.loop_step(&home, id, action, None).unwrap();
    let first = step("inspect");
    assert_eq!(
        first,
        json!({"allowed":["measure","dedupe","prepare","stop"],
        "facts":[{"action":"inspect","count":3,"extra":1}]})
    );
    let second = step("dedupe");
    assert_eq!(second["allowed"], json!(["measure", "prepare", "stop"]));
    assert_eq!(
        second["facts"][1],
        json!({"action":"dedupe","count":2,"extra":1})
    );
    let third = step("measure");
    assert_eq!(third["allowed"], json!(["prepare", "stop"]));
    assert_eq!(
        third["facts"][2],
        json!({"action":"measure","count":3,"extra":10})
    );
    let fourth = step("prepare");
    assert_eq!(fourth["allowed"], json!(["verify", "stop"]));
    let fifth = step("verify");
    assert_eq!(
        fifth["facts"][4],
        json!({"action":"verify","count":3,"extra":3})
    );
    assert_eq!(fifth["allowed"], json!(["finish", "stop"]));
    assert!(!fifth.to_string().contains("秘密"));
    assert!(!fifth.to_string().contains("private"));
    let progress = peer.detail(&home, id).unwrap();
    assert_eq!(progress["state"], "needs_review");
    assert_eq!(progress["sources"], json!([]));
    assert_eq!(progress["output"], "");
    assert!(!progress.to_string().contains("秘密"));
    assert!(!progress.to_string().contains("private"));
    let task = step("finish")["task"].clone();
    assert_eq!(task["outcome"], "pending");
    assert_eq!(task["sources"][1]["text"], "秘密\n");
    let output = task["output"].as_str().unwrap();
    assert_eq!(output.matches("秘密").count(), 1);
    assert!(output.contains("private 1.txt · v1 → 正文 #1"));
    assert!(output.contains("private 2.txt · v1 → 正文 #2"));
    assert!(output.contains("原始输入共 3 行，10 个字符"));
    assert_eq!(
        fourth["facts"][3],
        json!({"action":"prepare","count":output.lines().count(),
        "extra":output.chars().count()})
    );
    assert!(task["evidence"]
        .as_str()
        .unwrap()
        .contains("核对结构和覆盖（3/3）"));
    assert_eq!(
        db.loop_step(&home, id, "finish", None),
        Err("ERR_PLAN_BLOCKED")
    );
    let journal:bool=db.db.query_row(
        "SELECT count(*)=6 AND max(step)=6 AND min(step)=1 AND count(DISTINCT idempotency_key)=6
            AND min(state='completed' AND privacy_mode='local_only'
              AND instr(result_json,'秘密')=0 AND instr(request_json,'private')=0)
         FROM tool_journal WHERE task_id=?", [id],|r|r.get(0)).unwrap();
    assert!(journal);
    drop(db);
    drop(peer);
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    assert_eq!(db.detail(&home, id).unwrap(), task);
    assert_eq!(
        db.review(&home, id, 1, task["hash"].as_str().unwrap(), true)
            .unwrap()["outcome"],
        "accepted"
    );
}

#[test]
fn planner_can_revise_the_candidate_after_observing_its_size() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let home = project_id(OWNER);
    let saved = db.save_plan(copy(REPORT)).unwrap();
    let id = saved["id"].as_str().unwrap();
    db.loop_source(&home, id).unwrap();
    db.loop_start(&home, id, inputs(&["same body", "same body"]))
        .unwrap();
    let mut step = |action| db.loop_step(&home, id, action, None).unwrap();
    step("inspect");
    let first = step("prepare");
    assert_eq!(
        first["allowed"],
        json!(["measure", "dedupe", "verify", "stop"])
    );
    let revised = step("dedupe");
    assert_eq!(revised["allowed"], json!(["measure", "verify", "stop"]));
    assert_eq!(revised["facts"][1], first["facts"][1]);
    assert_eq!(step("measure")["allowed"], json!(["verify", "stop"]));
    assert_eq!(step("verify")["facts"][4]["count"], 2);
    let result = step("finish");
    let text = result["task"]["output"].as_str().unwrap();
    assert_eq!(text.matches("same body").count(), 1);
    assert!(text.contains("原始资料对应表") && text.contains("输入统计"));
    assert_eq!(result["task"]["outcome"], "pending");
}

#[test]
fn interrupted_or_stopped_runs_cannot_be_replayed() {
    for reason in ["cancelled", "declined", "failed", "interrupted"] {
        let path = Temp::new();
        let mut db = Store::open(&path.0, OWNER, true).unwrap();
        let home = project_id(OWNER);
        let saved = db.save_plan(copy(CHECKLIST)).unwrap();
        let id = saved["id"].as_str().unwrap();
        let preview = db.preview_plan(&home, id, vec![]).unwrap();
        db.loop_source(&home, id).unwrap();
        db.loop_start(&home, id, vec![]).unwrap();
        let inspect = db.loop_step(&home, id, "inspect", None).unwrap();
        assert_eq!(inspect["allowed"], json!(["measure", "prepare", "stop"]));
        db.loop_step(&home, id, "prepare", None).unwrap();
        if reason != "interrupted" {
            assert_eq!(
                db.loop_step(&home, id, "stop", (reason != "cancelled").then_some(reason))
                    .unwrap(),
                json!({"stopped":true})
            );
        }
        drop(db);
        let mut db = Store::open(&path.0, OWNER, false).unwrap();
        let list = db.list().unwrap();
        assert_eq!(list["tasks"][0]["id"], id);
        assert_eq!(list["plans"][0]["blocked"], true);
        assert_eq!(list["plans"][0]["interruption"], reason);
        assert_eq!(list["plans"][0]["lastTool"], "prepare");
        assert_eq!(db.loop_source(&home, id), Err("ERR_PLAN_BLOCKED"));
        assert_eq!(
            db.loop_step(&home, id, "verify", None),
            Err("ERR_PLAN_BLOCKED")
        );
        // The single-step preview has a different criterion and grant digest.
        // It may neither resume this run nor claim another delivery.
        assert_eq!(
            db.submit_plan(&home, id, vec![], preview["digest"].as_str().unwrap()),
            Err("ERR_IDEMPOTENCY_CONFLICT")
        );
        assert_eq!(db.list().unwrap(), list);
    }
}

#[test]
fn no_early_finish_repeated_tool_or_free_form_action() {
    for action in ["inspect", "verify", "finish", "dedupe", "shell"] {
        let path = Temp::new();
        let mut db = Store::open(&path.0, OWNER, true).unwrap();
        let home = project_id(OWNER);
        let saved = db.save_plan(copy(CHECKLIST)).unwrap();
        let id = saved["id"].as_str().unwrap();
        db.loop_source(&home, id).unwrap();
        db.loop_start(&home, id, vec![]).unwrap();
        db.loop_step(&home, id, "inspect", None).unwrap();
        assert_eq!(db.loop_step(&home, id, action, None), Err(INVALID));
        assert_eq!(
            db.loop_step(&home, id, "prepare", None),
            Err("ERR_PLAN_BLOCKED")
        );
        let progress = db.detail(&home, id).unwrap();
        assert_eq!(progress["state"], "needs_review");
        assert_eq!(progress["hash"], "");
        assert_eq!(progress["steps"].as_array().unwrap().len(), 1);
    }
}

#[test]
fn optional_analysis_preserves_checklist_review_and_patch_formats() {
    for (answer, files) in [
        (CHECKLIST, vec![]),
        (
            r#"[["materials","*"],["review","检查"]]"#,
            inputs(&["// TODO", "// TODO"]),
        ),
        (
            r#"[["materials","*"],["patch","比较"]]"#,
            inputs(&["base\n", "changed\n"]),
        ),
    ] {
        let path = Temp::new();
        let mut db = Store::open(&path.0, OWNER, true).unwrap();
        let home = project_id(OWNER);
        let saved = db.save_plan(copy(answer)).unwrap();
        let id = saved["id"].as_str().unwrap();
        db.loop_source(&home, id).unwrap();
        db.loop_start(&home, id, files).unwrap();
        let mut step = |action| db.loop_step(&home, id, action, None).unwrap();
        step("inspect");
        if saved["action"] != "checklist" {
            step("measure");
        }
        if saved["action"] == "review" {
            step("dedupe");
        }
        step("prepare");
        step("verify");
        let result = step("finish");
        let task = &result["task"];
        let text = task["output"].as_str().unwrap();
        match saved["action"].as_str().unwrap() {
            "patch" => {
                assert!(text.ends_with("-base\n+changed\n"));
                assert!(!text.contains("输入统计"));
                assert!(task["evidence"]
                    .as_str()
                    .unwrap()
                    .contains("原始输入共 2 行"));
            }
            "review" => {
                assert_eq!(text.matches("L1 · 含 TODO").count(), 1);
                assert!(text.contains("原始资料对应表"));
            }
            _ => assert_eq!(text, "# 待办清单\n\n- [ ] 核对包名\n- [ ] 核对测试记录\n"),
        }
    }
}

fn writing(
    space: &str,
    id: &str,
    generation: i64,
    goal: &str,
    msg: Option<(&str, bool)>,
) -> SessionWrite {
    serde_json::from_value(json!({"space":space,"id":id,"generation":generation,"goal":goal,"model":"auto",
        "kind":"","sources":[],"message":msg.map(|(g,edit)|json!({"goal":g,"edit":edit,"response":"请补充目标"}))})).unwrap()
}

#[test]
fn mixed_line_endings_upgrade_without_rewriting_legacy_tables() {
    // Some Windows previews embedded CRLF base migrations and LF task DDL.
    // Exercise both directions independently of the checkout's autocrlf setting.
    for eol in ["\r\n", "\n"] {
        let path = Temp::new();
        let id = project_id(OWNER);
        let original = {
            let db = Connection::open(&path.0).unwrap();
            for (sql, ending) in [
                (BASE, eol),
                (REVIEW, eol),
                (LOCAL, if eol == "\n" { "\r\n" } else { "\n" }),
            ] {
                db.execute_batch(&sql.replace("\r\n", "\n").replace('\n', ending))
                    .unwrap();
            }
            insert_project(&db, OWNER, &id, "项目").unwrap();
            db.execute(
                "INSERT INTO personal_home VALUES(1,?1,?2,?3,?2)",
                params![OWNER, id, session(OWNER, &id)],
            )
            .unwrap();
            db.query_row(
                "SELECT sql FROM sqlite_schema WHERE name='spaces'",
                [],
                |r| r.get::<_, String>(0),
            )
            .unwrap()
        };
        assert!(matches!(Store::open(&path.0, OTHER, false), Err(DENIED)));
        for _ in 0..2 {
            let db = Store::open(&path.0, OWNER, false).unwrap();
            let state = db.list_page(None, true).unwrap();
            assert_eq!(state["home"], id);
            assert_eq!(state["spaces"][0]["session"], session(OWNER, &id));
            assert_eq!(state["tasks"], json!([]));
            assert_eq!(
                db.db
                    .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                    .unwrap(),
                8
            );
            let stored: String = db
                .db
                .query_row(
                    "SELECT sql FROM sqlite_schema WHERE name='spaces'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(stored, original);
        }
        // Keep the object name, change its enforcement. A permissive trigger
        // must still fail the definition check, even after a successful upgrade.
        Connection::open(&path.0).unwrap().execute_batch(
            "DROP TRIGGER personal_home_fixed;
             CREATE TRIGGER personal_home_fixed BEFORE UPDATE ON personal_home BEGIN SELECT 1; END;"
        ).unwrap();
        assert!(matches!(Store::open(&path.0, OWNER, false), Err(DENIED)));
    }
}

#[test]
fn session_upgrade_checked_copy_and_reopen() {
    let original = Temp::new();
    let copy = Temp::new();
    let d = draft();
    {
        let mut db = Connection::open(&original.0).unwrap();
        initialize(&mut db, OWNER).unwrap();
        // Build a real v1 ledger with the unchanged message, grant and digest format.
        let prompt = criterion(&d).unwrap();
        let expected = record::preview_digest(OWNER, &d, &prompt, None);
        db.execute_batch(SESSIONS).unwrap();
        let tx = db.transaction().unwrap();
        record::prepare(&tx, OWNER, &d, &prompt, &expected, None).unwrap();
        record::finish(&tx, OWNER, &d, &expected, None, produce(&d).unwrap()).unwrap();
        tx.commit().unwrap();
        db.execute_batch("DROP VIEW visible_entries; DROP VIEW visible_sessions; DROP TRIGGER session_new; DROP TABLE session_turns;
            DROP TABLE session_files; DROP TABLE session_heads;
            CREATE UNIQUE INDEX local_session ON sessions(owner_id,space_id); PRAGMA user_version=1;").unwrap();
    }
    std::fs::copy(&original.0, &copy.0).unwrap();
    let version = |p: &Temp| {
        Connection::open(&p.0)
            .unwrap()
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    assert!(Store::open(&copy.0, OTHER, false).is_err());
    assert_eq!(version(&copy), 1);
    for _ in 0..2 {
        let db = Store::open(&copy.0, OWNER, false).unwrap();
        let state = db.open_session(&d.space, &d.session, None).unwrap();
        assert_eq!(state["turns"][0]["task"], TASK);
        assert_eq!(state["turns"].as_array().unwrap().len(), 1);
        assert_eq!(db.detail(&d.space, TASK).unwrap()["goal"], d.goal);
    }
    assert_eq!(version(&original), 1);
    assert_eq!(version(&copy), 8);
    Connection::open(&original.0)
        .unwrap()
        .execute_batch("CREATE TABLE unrelated(x);")
        .unwrap();
    assert!(Store::open(&original.0, OWNER, false).is_err());
    assert_eq!(version(&original), 1);
}

#[test]
fn project_conversations_filter_before_paging_and_keep_unsent_drafts_recoverable() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let d = draft();
    let space = &d.space;
    let empty = json!({"entries":[],"before":null});
    assert_eq!(db.project_conversations(space, false, None).unwrap(), empty);
    assert_eq!(db.project_conversations(OTHER, false, None), Err(DENIED));
    db.create_space(OTHER, "其他项目").unwrap();
    db.write_session(writing(space, &d.session, 1, "", Some(("首条", false))))
        .unwrap();
    for n in 1..=20 {
        let id = format!("{n:032x}");
        db.write_session(writing(space, &id, 0, "继续草稿", Some(("已发送", false))))
            .unwrap();
    }
    // Newer empty bindings and drafts must not crowd out actual conversations.
    for n in 21..=42 {
        db.write_session(writing(space, &format!("{n:032x}"), 0, "仅草稿", None))
            .unwrap();
    }
    db.write_session(writing(space, TASK, 0, "", None)).unwrap();
    let first = db.project_conversations(space, false, None).unwrap();
    let rows = first["entries"].as_array().unwrap();
    assert_eq!(rows.len(), 20);
    assert!(rows
        .iter()
        .all(|r| r["title"] == "已发送" && r["draft"] == true));
    let last = db
        .project_conversations(space, false, first["before"].as_i64())
        .unwrap();
    assert_eq!(last["entries"].as_array().unwrap().len(), 1);
    assert_eq!(last["entries"][0]["id"], d.session);
    assert!(last["before"].is_null());
    assert_eq!(db.project_conversations(OTHER, false, None).unwrap(), empty);
    assert_eq!(
        db.sessions(None, false, None).unwrap()["entries"][0]["title"],
        "仅草稿"
    );
    db.archive(space, &d.session, 2, true).unwrap();
    let id = format!("{:032x}", 42);
    db.archive(space, &id, 1, true).unwrap();
    let archived = db.project_conversations(space, true, None).unwrap();
    assert_eq!(archived["entries"].as_array().unwrap().len(), 1);
    assert_eq!(archived["entries"][0]["id"], d.session);
    db.archive(space, &id, 2, false).unwrap();
    drop(db);
    let db = Store::open(&path.0, OWNER, false).unwrap();
    assert_eq!(
        db.open_session(space, &id, None).unwrap()["draft"]["goal"],
        "仅草稿"
    );
    assert!(db.project_conversations(space, false, None).unwrap()["before"].is_null());
}

#[test]
fn conversations_keep_full_chat_replies_without_expanding_local_notes() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let d = draft();
    let make = |model: &str, response: &str| {
        serde_json::from_value(json!({"space":d.space,"id":d.session,"generation":1,
            "goal":"","model":model,"kind":"","sources":[],
            "message":{"goal":"合成问题","edit":false,"response":response}}))
        .unwrap()
    };
    let full = "答".repeat(21845) + "!";
    assert_eq!(db.write_session(make("local", &full)), Err(INVALID));
    assert_eq!(
        db.write_session(make("chatgpt", &format!("{full}!"))),
        Err(INVALID)
    );
    db.write_session(make("chatgpt", &full)).unwrap();
    drop(db);
    let db = Store::open(&path.0, OWNER, false).unwrap();
    let read = db.open_session(&d.space, &d.session, None).unwrap();
    assert_eq!(read["turns"][0]["response"], full);
    assert_eq!(db.open_session(OTHER, &d.session, None), Err(DENIED));
}

#[test]
fn conversations_restore_independent_drafts_and_versions() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let d = draft();
    db.create_space(OTHER, "并行").unwrap();
    for n in 0..10 {
        let id = if n == 0 {
            d.session.clone()
        } else {
            format!("{n:032x}")
        };
        let make = || {
            serde_json::from_value(json!({"space":d.space,"id":id,"generation":if n==0{1}else{0},
            "goal":format!("草稿{n}"),"model":"auto","kind":"report","sources":[{"name":"same.txt","text":format!("文档{n}")}],
            "message":{"goal":format!("问题{n}"),"edit":false,"response":"待补充"}})).unwrap()
        };
        let saved = db.write_session(make()).unwrap();
        assert_eq!(db.write_session(make()).unwrap(), saved);
        assert_eq!(db.open_session(OTHER, &id, None), Err(DENIED));
    }
    let a = db.sessions(Some(&d.space), false, None).unwrap();
    assert_eq!(a["entries"].as_array().unwrap().len(), 10);
    assert_eq!(db.list().unwrap()["spaces"].as_array().unwrap().len(), 2);
    let first = &d.session;
    db.archive(&d.space, first, 2, true).unwrap();
    assert_eq!(db.open_session(&d.space, first, None), Err(DENIED));
    assert_eq!(
        db.sessions(Some(OTHER), true, None).unwrap()["entries"],
        json!([])
    );
    drop(db);
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    db.archive(&d.space, first, 3, false).unwrap();
    for n in 0..10 {
        let id = if n == 0 {
            first.clone()
        } else {
            format!("{n:032x}")
        };
        let s = db.open_session(&d.space, &id, None).unwrap();
        assert_eq!(s["draft"]["goal"], format!("草稿{n}"));
        assert_eq!(s["draft"]["sources"][0]["text"], format!("文档{n}"));
        assert_eq!(s["turns"][0]["goal"], format!("问题{n}"));
    }
    assert_eq!(db.list().unwrap()["tasks"], json!([]));
    db.write_session(writing(&d.space, first, 4, "", Some(("更正", true))))
        .unwrap();
    for i in 0..21 {
        db.write_session(writing(&d.space, first, 5 + i, "", Some(("继续", false))))
            .unwrap();
        db.write_session(writing(
            &d.space,
            &format!("{:032x}", i + 20),
            0,
            "独立草稿",
            None,
        ))
        .unwrap();
    }
    let turns = db.open_session(&d.space, first, None).unwrap();
    assert_eq!(turns["turns"].as_array().unwrap().len(), 20);
    let older = db
        .open_session(&d.space, first, turns["before"].as_i64())
        .unwrap();
    assert_eq!(older["turns"][0]["goal"], "更正");
    assert_eq!(older["turns"][0]["version"], 2);
    let front = db.sessions(Some(&d.space), false, None).unwrap();
    let rest = db
        .sessions(Some(&d.space), false, front["before"].as_i64())
        .unwrap();
    assert_eq!(rest["entries"].as_array().unwrap().len(), 11);
}

#[test]
fn ctsk_five_upgrades_once_and_revoked_memory_invalidates_a_pending_preview() {
    let path = Temp::new();
    {
        let mut db = Connection::open(&path.0).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;")
            .unwrap();
        initialize(&mut db, OWNER).unwrap();
        for ddl in [SESSIONS, LIFECYCLE, UNIFIED] {
            db.execute_batch(ddl).unwrap();
        }
        cloud::install(&db).unwrap();
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            5
        );
    }
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    let mut d = draft();
    d.session = OTHER.into();
    d.generation = Some(1);
    db.write_session(writing(&d.space, OTHER, 0, "", Some((&d.goal, false))))
        .unwrap();
    let current = db
        .learning(&d.space, OTHER, "memory", json!({"action":"context"}))
        .unwrap();
    let saved=db.learning(&d.space,OTHER,"memory",json!({"action":"set","value":"detailed","remote":false,"revision":current["revision"]})).unwrap();
    let preview = db.preview(&d).unwrap();
    assert_eq!(preview["routing"]["turn"]["preferences"], saved["local"]);
    let mut peer = Store::open(&path.0, OWNER, false).unwrap();
    peer.learning(
        &d.space,
        OTHER,
        "memory",
        json!({"action":"undo","id":saved["items"][0]["id"],"revision":saved["revision"]}),
    )
    .unwrap();
    assert_eq!(
        db.submit(&d, preview["digest"].as_str().unwrap()),
        Err(STALE)
    );
    assert!(db.preview(&d).unwrap()["routing"].get("turn").is_none());
}
#[test]
fn session_approval_bound_to_revision_and_archive_preserves_receipt() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let mut d = draft();
    d.session = OTHER.to_string();
    d.generation = Some(1);
    let send = |n| writing(&d.space, OTHER, n, "", Some((&d.goal, n > 0)));
    db.write_session(send(0)).unwrap();
    let preview = db.preview(&d).unwrap();
    let mut peer = Store::open(&path.0, OWNER, false).unwrap();
    peer.write_session(send(1)).unwrap();
    assert_eq!(
        db.submit(&d, preview["digest"].as_str().unwrap()),
        Err(STALE)
    );
    assert_eq!(db.list().unwrap()["tasks"], json!([]));
    d.generation = Some(2);
    let token = db.preview(&d).unwrap();
    let queued = db.submit(&d, token["digest"].as_str().unwrap()).unwrap();
    assert_eq!(queued["state"], "queued");
    let task = db.control(control(&queued, "advance", 1)).unwrap();
    assert_eq!(task["session"], OTHER);
    db.archive(&d.space, OTHER, 3, true).unwrap();
    assert_eq!(db.detail(&d.space, TASK).unwrap(), task);
    assert_eq!(db.files().unwrap()[0]["id"], TASK);
    assert_eq!(
        db.review(
            &d.space,
            TASK,
            task["revision"].as_i64().unwrap(),
            task["hash"].as_str().unwrap(),
            true
        )
        .unwrap()["outcome"],
        "accepted"
    );
    assert_eq!(db.preview(&d), Err(DENIED));
}

#[test]
fn project_views_stop_after_loss_of_first_session() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    db.create_space(OTHER, "隔离").unwrap();
    let mut d = draft();
    d.space = OTHER.into();
    d.session = "dddddddddddddddddddddddddddddddd".into();
    d.generation = Some(1);
    db.write_session(writing(OTHER, &d.session, 0, "", Some((&d.goal, false))))
        .unwrap();
    let token = db.preview(&d).unwrap();
    let mut changed = d.clone();
    changed.session = session(OWNER, OTHER);
    assert!(db
        .submit(&changed, token["digest"].as_str().unwrap())
        .is_err());
    assert_eq!(db.list().unwrap()["tasks"], json!([]));
    db.submit(&d, token["digest"].as_str().unwrap()).unwrap();
    db.db
        .execute(
            "UPDATE sessions SET state='closed' WHERE owner_id=? AND space_id=? AND session_id=?",
            params![OWNER, OTHER, session(OWNER, OTHER)],
        )
        .unwrap();
    assert_eq!(db.list().unwrap()["tasks"], json!([]));
    assert_eq!(db.files().unwrap(), json!([]));
    assert_eq!(
        db.sessions(None, false, None).unwrap()["entries"],
        json!([])
    );
    assert_eq!(db.open_session(OTHER, &d.session, None), Err(DENIED));
    assert_eq!(db.detail(OTHER, TASK), Err(DENIED));
    assert_eq!(
        db.write_session(writing(OTHER, OWNER, 0, "草稿", None)),
        Err(DENIED)
    );
}

#[test]
fn two_writers_share_one_home_and_keep_their_turns() {
    let path = Temp::new();
    let db = Store::open(&path.0, OWNER, true).unwrap();
    let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
    let threads: Vec<_> = (1..=2)
        .map(|n| {
            let gate = gate.clone();
            let file = path.0.clone();
            std::thread::spawn(move || {
                let mut writer = Store::open(&file, OWNER, false).unwrap();
                let d = draft();
                let id = format!("{n:032x}");
                gate.wait();
                writer
                    .write_session(writing(&d.space, &id, 0, "", Some((&id, false))))
                    .unwrap();
                assert_eq!(
                    writer.open_session(&d.space, &id, None).unwrap()["turns"][0]["goal"],
                    id
                );
                writer.list().unwrap()["home"].clone()
            })
        })
        .collect();
    for h in threads {
        assert_eq!(h.join().unwrap(), project_id(OWNER));
    }
    assert_eq!(db.list().unwrap()["spaces"].as_array().unwrap().len(), 1);
    assert_eq!(db.list().unwrap()["tasks"], json!([]));
    assert_eq!(
        db.sessions(None, false, None).unwrap()["entries"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
fn control(row: &Value, action: &str, key: usize) -> Control {
    Control {
        space: row["space"].as_str().unwrap().into(),
        id: row["id"].as_str().unwrap().into(),
        revision: row["revision"].as_i64().unwrap(),
        action: action.into(),
        op_key: format!("{key:032x}"),
        goal: None,
        hold: None,
        gate_guard: None,
        candidate: None,
    }
}
fn enqueue(db: &mut Store, n: usize) -> (Draft, Value) {
    let mut d = draft();
    d.id = format!("{:032x}", n + 1000);
    d.goal = format!("整理第{n}组；核对");
    let g = sessions::head(&db.db, OWNER, &d.space, &d.session)
        .unwrap()
        .0;
    let saved = db
        .write_session(writing(&d.space, &d.session, g, "", Some((&d.goal, false))))
        .unwrap();
    d.generation = saved.as_i64();
    let preview = db.preview(&d).unwrap();
    let queued = db.submit(&d, preview["digest"].as_str().unwrap()).unwrap();
    assert_eq!(queued["spent"], 0);
    let replay = db.submit(&d, preview["digest"].as_str().unwrap()).unwrap();
    let mut receipt = queued.clone();
    receipt.as_object_mut().unwrap().remove("foreground");
    assert_eq!(replay, receipt);
    (d, queued)
}

#[test]
fn directory_scope_is_project_bound_and_profile_changes_leave_local_audit() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let first = home(&db.db, OWNER).unwrap();
    assert_eq!(db.directory_scope(OTHER), Err(DENIED));
    db.create_space(OTHER, "另一个项目").unwrap();
    let scope = db.directory_scope(OTHER).unwrap();
    assert_eq!(scope["revision"], 1);
    assert_eq!(scope["name"], "另一个项目");
    assert!(scope.get("tasks").is_none());
    let settings = db.context(json!({"action":"get","space":OTHER})).unwrap();
    for name in ["skill", "inspector", "poster"] {
        assert_eq!(settings["settings"][name], false);
    }
    for (revision, enabled) in [(1, true), (2, false)] {
        let update = json!({"action":"set","space":first,"revision":revision,
            "settings":{"no_model":false,"skill":enabled,"inspector":false,"poster":false,
                "model":"off","required":"private test criterion"}});
        db.context(update.clone()).unwrap();
        assert_eq!(db.context(update), Err(STALE));
        assert_eq!(
            db.directory_scope(&first).unwrap()["revision"],
            revision + 1
        );
        assert_eq!(db.directory_scope(OTHER).unwrap(), scope);
        let raw: String = db
            .db
            .query_row(
                "SELECT payload_json FROM audit_logs WHERE owner_id=? AND space_id=?
             AND event_type=? AND privacy_mode='local_only'",
                params![OWNER, first, format!("context.changed.{}", revision + 1)],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!raw.contains("private test criterion"));
        let log: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(log["grants"]["skill"], enabled);
        assert_eq!(log["previous"], revision);
    }
}

#[test]
fn planning_permit_checks_policy_and_detects_disable_then_reenable() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let space = home(&db.db, OWNER).unwrap();
    let initial = db.planning_permit().unwrap();
    assert_eq!(db.planning_permit().unwrap(), initial);
    for (revision, disabled) in [(1, true), (2, false)] {
        db.context(json!({"action":"set","space":space,"revision":revision,
            "settings":{"no_model":disabled,"skill":false,"inspector":false,
                "model":"off","required":""}}))
            .unwrap();
        if disabled {
            assert_eq!(db.planning_permit(), Err("ERR_PROJECT_RULE"));
        }
    }
    assert_ne!(db.planning_permit().unwrap(), initial);
}

#[test]
fn profile_change_fences_queued_and_unjournalled_execution() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, row) = enqueue(&mut db, 1);
    let mut legacy = draft();
    let old = db.preview(&legacy).unwrap();
    let update = json!({"action":"set","space":d.space,"revision":1,
        "settings":{"no_model":true,"skill":false,"inspector":false,"model":"off","required":"必有证据"}});
    assert_eq!(db.context(update.clone()).unwrap()["revision"], 2);
    assert_eq!(db.context(update), Err(STALE));
    assert_eq!(db.control(control(&row, "advance", 101)), Err(STALE));
    assert_eq!(db.detail(&d.space, &d.id).unwrap()["spent"], 0);
    assert_eq!(
        db.submit(&legacy, old["digest"].as_str().unwrap()),
        Err(DENIED)
    );
    legacy.policy = Some(2);
    assert_eq!(db.preview(&legacy), Err(DENIED));
    assert_eq!(
        db.db
            .query_row(
                "SELECT count(*) FROM approvals WHERE state='approved'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
    let mut requested = d;
    requested.policy = Some(2);
    requested.executor = Some("write".into());
    assert_eq!(
        context::resolve(db.executors, &db.db, OWNER, &requested),
        Err("ERR_EXECUTOR_UNAVAILABLE")
    );
    assert_eq!(
        context::check_plan(&db.db, OWNER, &requested),
        Err("ERR_PROJECT_RULE")
    );
}

#[test]
fn candidate_without_completed_units_never_becomes_a_delivery() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, _) = enqueue(&mut db, 2);
    let (_, exec, _) = lifecycle::current(&db.db, OWNER, &d.space, &d.id).unwrap();
    let tx = db.db.transaction().unwrap();
    lifecycle::begin(db.executors, &tx, OWNER, &d, &exec, 1).unwrap();
    lifecycle::finish(db.executors, &tx, OWNER, &d, &exec, 1, 2, produce(&d)).unwrap();
    tx.commit().unwrap();
    let result = db.detail(&d.space, &d.id).unwrap();
    assert_eq!(result["state"], "failed");
    assert_eq!(result["reason"], DENIED);
    assert_eq!(result["spent"], 1);
    assert_eq!(result["modelSpent"], 0);
    assert_eq!(db.files().unwrap(), json!([]));
}

#[test]
fn final_result_and_proof_must_match_finished_units() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    for i in 1..=2 {
        let (d, _) = enqueue(&mut db, i);
        let (_, exec, _) = lifecycle::current(&db.db, OWNER, &d.space, &d.id).unwrap();
        lifecycle::begin(db.executors, &db.db, OWNER, &d, &exec, 1).unwrap();
        let mut changed = context::execute(
            db.executors,
            &db.db,
            OWNER,
            &d,
            &exec,
            &Default::default(),
            None,
        )
        .unwrap();
        if i == 1 {
            changed.output.push('!')
        } else {
            changed.evidence.push('!')
        }
        let tx = db.db.transaction().unwrap();
        lifecycle::finish(db.executors, &tx, OWNER, &d, &exec, 1, 2, Ok(changed)).unwrap();
        tx.commit().unwrap();
        assert_eq!(db.detail(&d.space, &d.id).unwrap()["state"], "failed");
    }
    assert_eq!(db.files().unwrap(), json!([]));
}

#[test]
fn compatibility_requires_distinct_old_and_new_behaviors_of_one_symbol() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let mut d = draft();
    d.generation = Some(1);
    d.mode = "coding".into();
    d.action = "patch".into();
    d.executor = Some("checked_patch".into());
    d.goal = "检查并修复接口，旧版可留空，再写说明".into();
    let mut downgraded = d.clone();
    downgraded.executor = Some("tool".into());
    assert_eq!(
        context::resolve(db.executors, &db.db, OWNER, &downgraded),
        Err("ERR_VERIFICATION_REQUIRED")
    );
    for goal in [
        "旧版参数可选",
        "旧接口不传参数保持原样",
        "旧版参数非必填",
        "旧接口可留空",
    ] {
        downgraded.goal = format!("对比两个版本，{goal}");
        assert_eq!(
            context::route(downgraded.clone()).executor.as_deref(),
            Some("checked_patch")
        );
        assert_eq!(
            context::resolve(db.executors, &db.db, OWNER, &downgraded),
            Err("ERR_VERIFICATION_REQUIRED")
        );
    }
    downgraded.goal = "对比两个版本".into();
    assert_eq!(context::route(downgraded).executor.as_deref(), Some("tool"));
    d.sources = vec![
        Source {
            name: "old.ts".into(),
            text: "function f() {return 0}".into(),
        },
        Source {
            name: "next.ts".into(),
            text: "function f(n=0){return n*2}".into(),
        },
    ];
    let old = json!({"symbol":"f","args":[],"expected":0,"keep":true});
    let new = json!({"symbol":"f","args":[1],"expected":2,"keep":false});
    let mut wrong = new.clone();
    wrong["symbol"] = json!("other");
    for (i, cases) in [json!([old]), json!([old, wrong]), json!([old, new])]
        .into_iter()
        .enumerate()
    {
        let policy=db.context(json!({"action":"set","space":d.space,"revision":i+1,
            "settings":{"no_model":true,"skill":false,"inspector":false,"model":"off","required":"","cases":cases}})).unwrap();
        d.policy = policy["revision"].as_i64();
        let r = context::resolve(db.executors, &db.db, OWNER, &d);
        if i == 2 {
            let route = r.unwrap();
            assert_eq!(route["maxModelCalls"], 0);
            assert_eq!(route["units"][2]["mode"], "work");
        } else {
            assert_eq!(r, Err("ERR_VERIFICATION_REQUIRED"))
        }
    }
}

#[test]
fn lifecycle_five_roots_and_independent_reference() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let home = project_id(OWNER);
    let sid = session(OWNER, &home);
    for n in 1..=2 {
        db.write_session(writing(&home, &sid, n, "", Some(("仅咨询", false))))
            .unwrap();
    }
    assert_eq!(db.list().unwrap()["tasks"], json!([]));
    let mut latest = Value::Null;
    for n in 1..=5 {
        let (d, row) = enqueue(&mut db, n);
        let t = db.control(control(&row, "advance", n)).unwrap();
        let saved = db
            .review(
                &home,
                &d.id,
                t["revision"].as_i64().unwrap(),
                t["hash"].as_str().unwrap(),
                true,
            )
            .unwrap();
        assert_eq!(saved["outcome"], "accepted");
        latest = saved;
    }
    db.write_session(writing(&home, OTHER, 0, "草稿", None))
        .unwrap();
    let mut link = control(&latest, "link", 20);
    link.goal = Some(OTHER.into());
    db.control(link).unwrap();
    let other = db.open_session(&home, OTHER, None).unwrap();
    assert_eq!(other["turns"][0]["task"], latest["id"]);
    assert_eq!(other["draft"]["goal"], "草稿");
    db.archive(&home, &sid, 13, true).unwrap();
    assert_eq!(db.list().unwrap()["tasks"].as_array().unwrap().len(), 5);
    assert_eq!(db.files().unwrap().as_array().unwrap().len(), 5);
}
#[test]
fn lifecycle_versioned_rework_budget_and_late_approval() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, first) = enqueue(&mut db, 1);
    let mut delivered = db.control(control(&first, "advance", 1)).unwrap();
    let hash = delivered["hash"].as_str().unwrap().to_string();
    for n in 2..=4 {
        let held = db.control(control(&delivered, "pause", n * 10)).unwrap();
        assert_eq!(held["paused"], 1);
        assert_eq!(db.review(&d.space, &d.id, 3, &hash, true), Err(STALE));
        let amend = || {
            let mut c = control(&held, "amend", n * 10 + 1);
            c.goal = Some(format!("修改清单第{n}版；再核对"));
            c.hold = Some(format!("{:032x}", n * 10));
            c
        };
        let next = db.control(amend()).unwrap();
        assert_eq!(db.control(amend()).unwrap(), next);
        delivered = db.control(control(&next, "advance", n * 10 + 2)).unwrap();
        assert_eq!(delivered["attempt"], n);
        assert_eq!(delivered["spent"], n);
        assert_eq!(delivered["runs"].as_array().unwrap().len(), n);
        assert_eq!(db.review(&d.space, &d.id, 3, &hash, true), Err(STALE));
    }
    assert_eq!(
        db.open_session(&d.space, &d.session, None).unwrap()["turns"][0]["version"],
        4
    );
    assert_eq!(db.list().unwrap()["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(db.files().unwrap().as_array().unwrap().len(), 1);
    let held = db.control(control(&delivered, "pause", 72)).unwrap();
    let mut attempt = control(&held, "amend", 73);
    attempt.goal = Some("禁止第五轮".into());
    attempt.hold = Some(format!("{:032x}", 72));
    assert_eq!(db.control(attempt), Err("ERR_ATTEMPT_LIMIT"));
    let mut release = control(&held, "resume", 74);
    release.hold = Some(format!("{:032x}", 72));
    let t = db.control(release).unwrap();
    let review = db
        .review(
            &d.space,
            &d.id,
            t["revision"].as_i64().unwrap(),
            t["hash"].as_str().unwrap(),
            true,
        )
        .unwrap();
    assert_eq!(review["outcome"], "accepted");
    assert_eq!(review["spent"], 4);
}
#[test]
fn guarded_worker_cannot_borrow_an_observer_or_a_new_connection() {
    use crate::local_tasks::authority::{ExecutionAuthority, RELEASED};
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let a = ExecutionAuthority::desktop("workspace", OWNER).unwrap();
    db.bind_authority(a.clone());
    let (d, queued) = enqueue(&mut db, 1);
    let (next, other) = enqueue(&mut db, 2);
    let (start, ready) = std::sync::mpsc::channel();
    db.workers.ready = Some(ready);
    assert!(queued["foreground"]["renewal_proof"].is_string());
    db.control_async(control(&queued, "advance", 601)).unwrap();
    let observer = a.reconnect().unwrap();
    a.disconnect();
    db.bind_authority(observer);
    start.send(()).unwrap();
    db.workers.join().unwrap();
    assert_eq!(
        db.control_async(control(&other, "advance", 602)),
        Err(RELEASED)
    );
    let second = db.detail(&next.space, &next.id).unwrap();
    assert_eq!(second["state"], "queued");
    assert_eq!(second["spent"], 0);
    assert!(second.get("foreground").is_none());
    let first = db.detail(&d.space, &d.id).unwrap();
    assert_eq!(first["spent"], 1);
    assert_eq!(first["state"], "needs_review");
    let charged: i64 = db
        .db
        .query_row(
            "SELECT count(*) FROM task_units WHERE state!='queued' OR used!=0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(charged, 0);
}

#[test]
fn worker_finishing_during_a_read_preserves_snapshot_ownership() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, queued) = enqueue(&mut db, 1);
    let (start, ready) = std::sync::mpsc::channel();
    db.workers.ready = Some(ready);
    db.control_async(control(&queued, "advance", 509)).unwrap();
    let keys = db.workers.live_keys();
    let tx = db.db.unchecked_transaction().unwrap();
    let mut old = lifecycle::detail(&tx, OWNER, &d.space, &d.id).unwrap();
    assert_eq!(old["state"], "needs_review");
    start.send(()).unwrap();
    db.workers.join().unwrap();
    workers::Pool::project_at(&tx, OWNER, &mut old, &keys);
    assert_eq!(old["state"], "running");
    tx.commit().unwrap();
    let row = db.detail(&d.space, &d.id).unwrap();
    assert_eq!(row["state"], "completed");
    assert_eq!(row["spent"], 1);
}

#[test]
fn live_owner_pause_resume_and_independent_dispatch() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (first, queued) = enqueue(&mut db, 1);
    let (second, other) = enqueue(&mut db, 2);
    let peer = Store::open(&path.0, OWNER, false).unwrap();
    let (start, ready) = std::sync::mpsc::channel();
    db.workers.ready = Some(ready);
    let running = db.control_async(control(&queued, "advance", 510)).unwrap();
    assert_eq!(running["state"], "running");
    assert_eq!(
        db.control_async(control(&queued, "advance", 510)).unwrap()["spent"],
        1
    );
    let rows = db.list().unwrap();
    assert!(rows["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == first.id && r["state"] == "running"));
    assert_eq!(
        peer.detail(&first.space, &first.id).unwrap()["state"],
        "needs_review"
    );
    let paused = db.control_async(control(&running, "pause", 511)).unwrap();
    assert_eq!(paused["paused"], 1);
    start.send(()).unwrap();
    db.control_async(control(&other, "advance", 512)).unwrap();
    for _ in 0..150 {
        if db.detail(&second.space, &second.id).unwrap()["state"] == "completed" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(
        db.detail(&second.space, &second.id).unwrap()["state"],
        "completed"
    );
    assert_eq!(
        db.detail(&first.space, &first.id).unwrap()["units"][0]["state"],
        "queued"
    );
    let mut resume = control(&paused, "resume", 513);
    resume.hold = Some(format!("{:032x}", 511));
    db.control_async(resume).unwrap();
    db.workers.join().unwrap();
    let done = db.detail(&first.space, &first.id).unwrap();
    assert_eq!(done["state"], "completed");
    assert_eq!(done["spent"], 1);
}

#[test]
fn superseded_worker_cannot_deliver_after_edit_or_stop() {
    for edit in [true, false] {
        let path = Temp::new();
        let mut db = Store::open(&path.0, OWNER, true).unwrap();
        let (d, queued) = enqueue(&mut db, 1);
        let (start, ready) = std::sync::mpsc::channel();
        db.workers.ready = Some(ready);
        let running = db.control_async(control(&queued, "advance", 520)).unwrap();
        let row = if edit {
            let held = db.control_async(control(&running, "pause", 521)).unwrap();
            let mut revise = control(&held, "amend", 522);
            revise.hold = Some(format!("{:032x}", 521));
            revise.goal = Some("只保留修订版；提交修订".into());
            db.control_async(revise).unwrap()
        } else {
            db.control_async(control(&running, "stop", 523)).unwrap()
        };
        start.send(()).unwrap();
        assert_eq!(db.workers.join(), Err(STALE));
        assert_eq!(db.files().unwrap(), json!([]));
        assert_eq!(
            db.detail(&d.space, &d.id).unwrap()["runs"][0]["state"],
            "cancelled"
        );
        if edit {
            let completed = db.control(control(&row, "advance", 524)).unwrap();
            assert_eq!(completed["spent"], 2);
            assert!(completed["output"]
                .as_str()
                .unwrap()
                .contains("只保留修订版"));
        } else {
            assert_eq!(row["state"], "cancelled")
        }
    }
}

#[test]
fn expired_approvals_renew_without_creating_attempts_or_turns() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, mut row) = enqueue(&mut db, 1);
    assert_eq!(db.control(control(&row, "renew", 600)), Err(STALE));
    let head = sessions::head(&db.db, OWNER, &d.space, &d.session).unwrap();
    for n in 1..=6 {
        // Issue a historical approval in the disposable fixture. Keep every
        // policy, immutable-field and state-transition trigger active.
        let tx = db.db.transaction().unwrap();
        tx.execute_batch(
            "CREATE TEMP TABLE fixture AS SELECT * FROM approvals WHERE state='approved';
            DELETE FROM approvals WHERE state='approved';
            INSERT INTO approvals(owner_id,space_id,approval_id,execution_id,actor_id,request_hash,
                policy_revision,challenge_hash,created_at_ms,expires_at_ms)
              SELECT owner_id,space_id,approval_id,execution_id,actor_id,request_hash,
                policy_revision,challenge_hash,1,3 FROM fixture;
            UPDATE approvals SET state='approved', decided_at_ms=2 WHERE state='pending';
            DROP TABLE fixture;",
        )
        .unwrap();
        tx.commit().unwrap();
        let expired = db.detail(&d.space, &d.id).unwrap();
        assert_eq!(expired["state"], "waiting_approval");
        assert_eq!(
            db.console_snapshot(&d.space, console::all(), None).unwrap()["rows"][0]["stage"],
            "approval"
        );
        row = db.control(control(&expired, "renew", 600 + n)).unwrap();
        assert_eq!(
            db.control(control(&expired, "renew", 600 + n)).unwrap(),
            row
        );
        assert_eq!(row["state"], "queued");
        assert_eq!(row["spent"], 0);
        assert_eq!(row["attempt"], 1);
        assert_eq!(row["runs"].as_array().unwrap().len(), 1);
        assert_eq!(
            sessions::head(&db.db, OWNER, &d.space, &d.session).unwrap(),
            head
        );
    }
    let expired:i64=db.db.query_row("SELECT count(*) FROM audit_logs WHERE event_type LIKE 'task.expired.%' AND json_extract(payload_json,'$.state')='expired'",[],|r|r.get(0)).unwrap();
    assert_eq!(expired, 6);
    drop(db);
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    let result = db.control(control(&row, "advance", 610)).unwrap();
    assert_eq!(result["state"], "completed");
    assert_eq!(result["attempt"], 1);
    assert_eq!(result["spent"], 1);
}

#[test]
fn lifecycle_racing_keys_pauses_and_unknown_results() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, queued) = enqueue(&mut db, 1);
    let mut peer = Store::open(&path.0, OWNER, false).unwrap();
    let mut swapped = d.clone();
    swapped.id = OTHER.to_owned();
    let seal = record::preview_digest(OWNER, &swapped, &criterion(&swapped).unwrap(), None);
    assert!(peer.submit(&swapped, &seal).is_err());
    let held = db.control(control(&queued, "pause", 1)).unwrap();
    assert_eq!(peer.control(control(&queued, "advance", 2)), Err(STALE));
    assert_eq!(
        db.console_snapshot(&d.space, console::all(), None).unwrap()["rows"][0]["stage"],
        "editing"
    );
    assert_eq!(peer.control(control(&queued, "stop", 1)), Err(CONFLICT));
    let (_, other) = enqueue(&mut peer, 2);
    let stopped = peer.control(control(&other, "stop", 30)).unwrap();
    assert_eq!(stopped["state"], "cancelled");
    drop(db);
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    assert_eq!(db.control(control(&queued, "pause", 1)).unwrap(), held);
    let mut resume = control(&held, "resume", 3);
    resume.hold = Some(format!("{:032x}", 1));
    let ready = db.control(resume).unwrap();
    db.workers.setup = Some(|worker| {
        worker.execute_batch("CREATE TEMP TRIGGER crash BEFORE INSERT ON main.deliverables BEGIN SELECT RAISE(ABORT,'fault'); END;").unwrap()
    });
    assert_eq!(db.control(control(&ready, "advance", 4)), Err(UNAVAILABLE));
    drop(db);
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    let unresolved = db.control(control(&ready, "advance", 4)).unwrap();
    assert_eq!(unresolved["state"], "needs_review");
    assert_eq!(unresolved["spent"], 1);
    assert_eq!(db.control(control(&unresolved, "advance", 5)), Err(STALE));
    assert_eq!(db.files().unwrap(), json!([]));
}
#[test]
fn lifecycle_nested_pending_callback_never_replays() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let (d, row) = enqueue(&mut db, 1);
    // Real journal constraints, including the parent script and distinct callback ordinals.
    db.db.execute("INSERT INTO tool_journal(execution_id,owner_id,space_id,task_id,session_id,turn_id,step,tool_call_id,
        tool_name,tool_version,request_json,request_hash,policy_revision,idempotency_key,state,privacy_mode,scope_json,
        script_ref,script_hash,vm_version,toolset_version)
        SELECT 'script',owner_id,space_id,task_id,session_id,turn_id,2,'ptc','run_code','1','{}',request_hash,1,
        'script','dispatched',privacy_mode,scope_json,'script',request_hash,'1','1' FROM tool_journal WHERE task_id=?",[&d.id]).unwrap();
    for n in 1..=2 {
        db.db.execute("INSERT INTO tool_journal(execution_id,owner_id,space_id,task_id,session_id,turn_id,step,parent_execution_id,call_ordinal,
            tool_name,tool_version,request_json,request_hash,policy_revision,idempotency_key,state,privacy_mode,scope_json,result_ref,result_hash)
            SELECT ?1,owner_id,space_id,task_id,session_id,turn_id,2,'script',?2,'host','1','{}',request_hash,1,?1,
            CASE WHEN ?2=1 THEN 'completed' ELSE 'pending_approval' END,privacy_mode,scope_json,
            CASE WHEN ?2=1 THEN 'fact' END, CASE WHEN ?2=1 THEN request_hash END FROM tool_journal WHERE execution_id='script'",
            params![format!("callback{n}"),n]).unwrap();
    }
    db.db
        .execute(
            "UPDATE tool_journal SET state='suspended' WHERE execution_id='script'",
            [],
        )
        .unwrap();
    drop(db);
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    let state = db.detail(&d.space, &d.id).unwrap();
    assert_eq!(state["state"], "needs_review");
    assert_eq!(state["steps"][2]["state"], "completed");
    assert_eq!(state["steps"][3]["state"], "pending_approval");
    assert_eq!(db.control(control(&row, "advance", 9)), Err(STALE));
    assert_eq!(db.control(control(&row, "pause", 10)), Err(STALE));
    assert_eq!(db.detail(&d.space, &d.id).unwrap(), state);
}
#[test]
fn lifecycle_model_hold_and_crash_preserve_call() {
    let path = Temp::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let home = project_id(OWNER);
    let saved = db.save_plan(copy(CHECKLIST)).unwrap();
    let id = saved["id"].as_str().unwrap();
    db.loop_source(&home, id).unwrap();
    db.loop_start(&home, id, vec![]).unwrap();
    db.mark_loop(&home, id, "request", Some(1)).unwrap();
    db.mark_loop(&home, id, "pause", None).unwrap();
    assert!(db.mark_loop(&home, id, "request", Some(1)).is_err());
    assert!(db.loop_step(&home, id, "inspect", None).is_err());
    drop(db);
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    let task = db.detail(&home, id).unwrap();
    assert_eq!(task["state"], "needs_review");
    assert_eq!(task["paused"], 1);
    assert_eq!(
        db.console_snapshot(&home, console::all(), None).unwrap()["rows"][0]["stage"],
        "reconcile"
    );
    assert_eq!(task["steps"].as_array().unwrap().len(), 1);
    assert!(db.loop_source(&home, id).is_err());
    assert!(db.mark_loop(&home, id, "completed", Some(1)).is_err());
}
#[test]
fn lifecycle_session_v2_upgrade_and_known_failure() {
    let path = Temp::new();
    {
        let mut db = Connection::open(&path.0).unwrap();
        initialize(&mut db, OWNER).unwrap();
        db.execute_batch(SESSIONS).unwrap();
    }
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    let (d, row) = enqueue(&mut db, 1);
    let (_, exec, _) = lifecycle::current(&db.db, OWNER, &d.space, &d.id).unwrap();
    let tx = db.db.transaction().unwrap();
    lifecycle::begin(db.executors, &tx, OWNER, &d, &exec, 1).unwrap();
    lifecycle::finish(
        db.executors,
        &tx,
        OWNER,
        &d,
        &exec,
        1,
        2,
        Err("ERR_RESULT_LIMIT"),
    )
    .unwrap();
    tx.commit().unwrap();
    assert_eq!(db.list().unwrap()["tasks"][0]["state"], "failed");
    assert_eq!(
        db.detail(&d.space, &d.id).unwrap()["reason"],
        "ERR_RESULT_LIMIT"
    );
    assert_eq!(db.control(control(&row, "advance", 40)), Err(STALE));
    assert_eq!(db.files().unwrap(), json!([]));
}
#[test]
fn lifecycle_related_goal_and_return_to_earlier_turn() {
    let file = Temp::new();
    let mut db = Store::open(&file.0, OWNER, true).unwrap();
    let (d, row) = enqueue(&mut db, 1);
    let first = db.control(control(&row, "advance", 1)).unwrap();
    let replacement = |separate: bool| {
        serde_json::from_value(json!({
        "space":d.space,"id":d.session,"generation":3,"goal":"","model":"auto","kind":"","sources":[],
        "message":{"goal":"独立目标","response":"准备","edit":true,"separate":separate}
    })).unwrap()
    };
    assert_eq!(db.write_session(replacement(false)), Err(STALE));
    db.write_session(replacement(true)).unwrap();
    let related = Draft {
        goal: "独立目标".into(),
        id: TASK.into(),
        generation: Some(4),
        ..d.clone()
    };
    let seal = db.preview(&related).unwrap();
    let new = db
        .submit(&related, seal["digest"].as_str().unwrap())
        .unwrap();
    assert_eq!(new["related"], d.id);
    assert_eq!(db.detail(&d.space, &d.id).unwrap(), first);
    let held = db.control(control(&first, "pause", 2)).unwrap();
    let mut amended = control(&held, "amend", 3);
    amended.hold = Some(format!("{:032x}", 2));
    amended.goal = Some("修订原任务；保留另一轮".into());
    let queued = db.control(amended).unwrap();
    let done = db.control(control(&queued, "advance", 4)).unwrap();
    assert_eq!(done["spent"], 2);
    let turns = db.open_session(&d.space, &d.session, None).unwrap();
    assert_eq!(turns["turns"][0]["task"], new["id"]);
    assert_eq!(turns["turns"][1]["task"], d.id);
    assert_eq!(db.list().unwrap()["tasks"].as_array().unwrap().len(), 2);
}

#[test]
fn lifecycle_root_budget_and_stale_edit_receipts() {
    let file = Temp::new();
    let mut db = Store::open(&file.0, OWNER, true).unwrap();
    let (d, row) = enqueue(&mut db, 1);
    db.db
        .execute(
            "UPDATE tasks SET budget_json=json_set(budget_json,'$.limit',1) WHERE task_id=?",
            [&d.id],
        )
        .unwrap();
    let first = db.control(control(&row, "advance", 1)).unwrap();
    assert_eq!(db.receipt(control(&row, "advance", 1)).unwrap(), first);
    assert_eq!(db.receipt(control(&row, "stop", 1)), Err(CONFLICT));
    let held = db.control(control(&first, "pause", 2)).unwrap();
    let mut amend = control(&held, "amend", 3);
    amend.hold = Some(format!("{:032x}", 2));
    amend.goal = Some("修订第二次".into());
    assert_eq!(db.control(amend), Err("ERR_ATTEMPT_LIMIT"));
    assert_eq!(db.detail(&d.space, &d.id).unwrap()["spent"], 1);
    drop(db);
    let mut db = Store::open(&file.0, OWNER, false).unwrap();
    let result = db.control(control(&held, "recover", 4)).unwrap();
    assert_eq!(result["paused"], 0);
    assert_eq!(result["spent"], 1);
    assert_eq!(db.control(control(&first, "stop", 5)), Err(STALE));
}

#[test]
fn lifecycle_child_rollup_without_file() {
    let file = Temp::new();
    let mut db = Store::open(&file.0, OWNER, true).unwrap();
    let (d, row) = enqueue(&mut db, 1);
    db.db.execute("INSERT INTO tasks(owner_id,space_id,task_id,session_id,root_space_id,root_task_id,
        parent_space_id,parent_task_id,goal,grant_json,state,acceptance_json,privacy_mode,scope_json)
        SELECT owner_id,space_id,?1,session_id,space_id,task_id,space_id,task_id,'核对明细',
        json_remove(grant_json,'$.lifecycle'),'completed',acceptance_json,privacy_mode,scope_json
        FROM tasks WHERE task_id=?2",params![OTHER,d.id]).unwrap();
    assert_eq!(db.list().unwrap()["tasks"].as_array().unwrap().len(), 1);
    let parent = db.detail(&d.space, &d.id).unwrap();
    assert_eq!(parent["children"][0]["id"], OTHER);
    let child = db.detail(&d.space, OTHER).unwrap();
    assert_eq!(child["root"], row["id"]);
    assert_eq!(child["state"], "completed");
    assert_eq!(child["filename"], "");
    assert_eq!(db.files().unwrap(), json!([]));
}

mod console_tests;
mod conversation_tests;
mod event_tests;
mod knowledge;
mod scoped_plans;
