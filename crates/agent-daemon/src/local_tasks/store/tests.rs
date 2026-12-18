use super::*;
use crate::local_tasks::Source;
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
