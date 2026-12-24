use super::*;
use std::fs;
use std::path::PathBuf;

pub(super) const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
pub(super) const OP: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
pub(super) const INTENT: &str = "cccccccccccccccccccccccccccccccc";
pub(super) const GOAL: &str = "核实库存\n准备物料\n安排会议\n确认清单";

pub(in crate::local_tasks::store) struct Managed(pub PathBuf, PathBuf);
impl Managed {
    pub(in crate::local_tasks::store) fn new() -> Self {
        let root = std::env::temp_dir().join(format!("checklist-{}", nonce().unwrap()));
        fs::create_dir(&root).unwrap();
        let profile = root.join("project-tasks");
        fs::create_dir(&profile).unwrap();
        Self(profile.join("tasks.sqlite3"), root)
    }
}
impl Drop for Managed {
    fn drop(&mut self) {
        // Only remove the private directory created by this fixture.
        if self.1.parent() == Some(std::env::temp_dir().as_path())
            && self
                .1
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("checklist-")
            && self.1 == self.0.parent().unwrap().parent().unwrap()
        {
            let _ = fs::remove_dir_all(&self.1);
        }
    }
}
pub(super) fn fixture() -> (Managed, Store, ExecutionAuthority, String) {
    let path = Managed::new();
    let mut db = Store::open(&path.0, OWNER, true).unwrap();
    let a = ExecutionAuthority::desktop(&digest(&"r1-workspace"), OWNER).unwrap();
    db.bind_authority(a.clone());
    (path, db, a, project_id(OWNER))
}
fn facts(db: &Store) -> (Vec<i64>, u64) {
    let mut counts: Vec<_> = [
        "sessions",
        "session_heads",
        "session_turns",
        "tasks",
        "task_runs",
        "messages",
        "approvals",
        "tool_journal",
        "task_operations",
        "task_units",
        "audit_logs",
        "console_changes",
    ]
    .iter()
    .map(|table| {
        db.db
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
    })
    .collect();
    for field in ["head", "auth_epoch"] {
        counts.push(
            db.db
                .query_row(&format!("SELECT {field} FROM console_heads"), [], |r| {
                    r.get(0)
                })
                .unwrap(),
        );
    }
    (counts, events::NOTIFICATIONS.with(|n| n.get()))
}

#[test]
fn staging_never_notifies_or_persists_on_success_error_cancel_or_unwind() {
    let (_path, mut db, a, space) = fixture();
    let before = facts(&db);
    let p = db
        .prepare_checklist(&a, &space, None, GOAL, OP, INTENT)
        .unwrap();
    assert_eq!(p.summary()["session_binding"]["mode"], "new");
    assert!(p.preview().get("task_id").is_none());
    assert_eq!(p.preview().get("turn"), Some(&Value::Null));
    assert_eq!(facts(&db), before);
    assert!(db
        .prepare_checklist(&a, &space, None, "", OP, INTENT)
        .is_err());
    assert_eq!(facts(&db), before);
    assert!(db.submit_checklist(&a, &p, || Err("cancelled")).is_err());
    assert_eq!(facts(&db), before);
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let result = catch_unwind(AssertUnwindSafe(|| {
        let _ = staged_preview(&mut db.db, |tx| {
            let _v = stage(
                db.executors,
                tx,
                OWNER,
                &p.binding,
                p.generation,
                p.task_id(),
                GOAL,
            )
            .unwrap();
            panic!("interrupt after writing the temporary turn")
        });
    }));
    assert!(result.is_err());
    assert_eq!(facts(&db), before);
    assert!(db.db.is_autocommit());
}

#[test]
fn wal_and_writer_share_deduplication_before_any_confirmation_or_generation_check() {
    let (path, mut db, a, space) = fixture();
    let sid = session(OWNER, &space);
    let p = db
        .prepare_checklist(&a, &space, Some(&sid), GOAL, OP, INTENT)
        .unwrap();
    let summary = p.summary().clone();
    assert_eq!(summary["session_binding"]["source_turn_ref"], Value::Null);
    assert!(!summary.to_string().contains("generation"));
    let fingerprint = request_digest(&a, OWNER, &space, OP, &summary).unwrap();
    assert_eq!(p.request_digest(), fingerprint);
    assert_ne!(
        request_digest(&a, OWNER, &space, INTENT, &summary).unwrap(),
        fingerprint
    );
    let mut extra = summary.clone();
    extra["generation"] = json!(3);
    assert_eq!(request_digest(&a, OWNER, &space, OP, &extra), Err(INVALID));
    let read = Connection::open_with_flags(&path.0, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    read.execute_batch("PRAGMA query_only=ON;").unwrap();
    let lookup =
        |a: &ExecutionAuthority, hash: &str| submission_receipt(&read, a, OWNER, &space, OP, hash);
    assert!(lookup(&a, &fingerprint).unwrap().is_null());
    let early = db
        .prepare_checklist(&a, &space, Some(&sid), "另一份目标", OP, INTENT)
        .unwrap();
    let (saved, lease) = db.submit_checklist(&a, &p, || Ok(())).unwrap();
    assert!(lease.is_some());
    assert_eq!(saved["task_id"], p.task_id());
    let after = facts(&db);
    assert_eq!(lookup(&a, &fingerprint).unwrap(), saved);
    assert_eq!(lookup(&a, &digest(&"other")), Err(CONFLICT));
    assert!(matches!(
        db.submit_checklist(&a, &early, || panic!()),
        Err(CONFLICT)
    ));
    let (prior, lease) = db.submit_checklist(&a, &p, || panic!()).unwrap();
    assert!(lease.is_none());
    assert_eq!(saved, prior);
    assert_eq!(facts(&db), after);
    let (draft, run, _) = lifecycle::current(&db.db, OWNER, &space, p.task_id()).unwrap();
    let preview = record::preview_digest(OWNER, &draft, &p.criterion, None);
    let ok:bool=db.db.query_row("SELECT t.submit_hash=?1 AND r.request_hash=?1 AND j.request_hash=?1
            AND a.request_hash=?1 AND o.fingerprint=?2 AND o.kind='r1.submit.v1' AND o.operation_key=t.task_id
            AND t.state='queued' AND j.state='pending_approval' AND a.state='approved'
            AND json_extract(t.budget_json,'$.spent')=0
            FROM tasks t JOIN task_runs r USING(owner_id,space_id,task_id)
            JOIN tool_journal j USING(execution_id) JOIN approvals a USING(execution_id)
            JOIN task_operations o ON t.owner_id=o.owner_id AND t.task_id=o.task_id",
            params![preview,fingerprint],|r|r.get(0)).unwrap();
    assert!(ok);
    assert!(a
        .lease(&lifecycle::local_key(&a, OWNER, &draft, 1, &run))
        .is_some());
    a.disconnect();
    drop(db);
    let a = ExecutionAuthority::desktop(&digest(&"r1-workspace"), OWNER).unwrap();
    let mut db = Store::open(&path.0, OWNER, false).unwrap();
    assert_eq!(lookup(&a, &fingerprint).unwrap(), saved);
    assert!(db
        .submit_checklist(&a, &p, || panic!())
        .unwrap()
        .1
        .is_none());
    assert!(a
        .lease(&lifecycle::local_key(&a, OWNER, &draft, 1, &run))
        .is_none());
    let other = a.connect(INTENT, 1, u64::MAX).unwrap();
    assert!(lookup(&other, &fingerprint).unwrap().is_null());
    a.revoke(a.registration(), 1).unwrap();
    assert!(lookup(&a, &fingerprint).is_err());
}

#[test]
fn binding_rejects_new_id_collision_existing_tail_changes_and_draft_loss() {
    let (_path, mut db, a, space) = fixture();
    let new = db
        .prepare_checklist(&a, &space, None, GOAL, OP, INTENT)
        .unwrap();
    db.write_session(SessionWrite::checklist(
        &space,
        new.session_id(),
        0,
        "another user input",
    ))
    .unwrap();
    assert!(db.submit_checklist(&a, &new, || panic!()).is_err());
    let p = db
        .prepare_checklist(&a, &space, Some(new.session_id()), GOAL, OP, INTENT)
        .unwrap();
    assert_eq!(p.summary()["session_binding"]["source_turn_version"], 1);
    let write: SessionWrite = serde_json::from_value(json!({"space":space,"id":new.session_id(),
        "generation":p.generation,"goal":"未发送草稿","kind":"","sources":[],"model":"auto",
        "message":{"goal":"edited","response":"ok","edit":true}}))
    .unwrap();
    db.write_session(write).unwrap();
    let before = facts(&db);
    assert!(db.submit_checklist(&a, &p, || panic!()).is_err());
    assert!(db
        .prepare_checklist(&a, &space, Some(new.session_id()), GOAL, OP, INTENT)
        .is_err());
    assert_eq!(facts(&db), before);
    let (_, draft) = sessions::head(&db.db, OWNER, &space, new.session_id()).unwrap();
    assert_eq!(record::parse(&draft).unwrap()["goal"], "未发送草稿");
}

#[test]
fn dependency_proof_freezes_policy_generation_and_even_orphan_studio_files() {
    let (path, mut db, a, space) = fixture();
    let p = db
        .prepare_checklist(&a, &space, None, GOAL, OP, INTENT)
        .unwrap();
    for name in [
        "content",
        "content.binding",
        "content.sqlite3",
        "content.sqlite3-journal",
        "studio.sqlite3-shm",
        "studio.sqlite3-wal",
        "studio.sqlite3",
    ] {
        let file = path.1.join(name);
        fs::write(&file, []).unwrap();
        assert!(matches!(
            db.prepare_checklist(&a, &space, None, GOAL, OP, INTENT),
            Err(REQUIRED)
        ));
        assert!(matches!(
            db.submit_checklist(&a, &p, || panic!()),
            Err(REQUIRED)
        ));
        fs::remove_file(file).unwrap();
    }
    db.db
        .execute_batch(
            "UPDATE submission_gates SET enabled=0,generation=generation+1;
        UPDATE submission_gates SET enabled=1,generation=generation+1",
        )
        .unwrap();
    assert!(matches!(
        db.submit_checklist(&a, &p, || panic!()),
        Err(STALE)
    ));
    let p = db
        .prepare_checklist(&a, &space, None, GOAL, OP, INTENT)
        .unwrap();
    db.context(
        json!({"space":space,"action":"set","revision":1,"settings":{
        "model":"off","no_model":true,"required":"库存","skill":false,"inspector":false}}),
    )
    .unwrap();
    assert!(matches!(
        db.submit_checklist(&a, &p, || panic!()),
        Err(STALE)
    ));
    let p = db
        .prepare_checklist(&a, &space, None, GOAL, OP, INTENT)
        .unwrap();
    assert_eq!(p.preview()["required"], "库存");
    db.submit_checklist(&a, &p, || Ok(())).unwrap();
    let (d, run, _) = lifecycle::current(&db.db, OWNER, &space, p.task_id()).unwrap();
    context::pinned(db.executors, &db.db, OWNER, &d, &run).unwrap();
    fs::create_dir(path.1.join("content")).unwrap();
    assert_eq!(
        context::pinned(db.executors, &db.db, OWNER, &d, &run),
        Err(REQUIRED)
    );
    fs::remove_dir(path.1.join("content")).unwrap();
    db.db
        .execute_batch(
            "UPDATE submission_gates SET enabled=0,generation=generation+1;
        UPDATE submission_gates SET enabled=1,generation=generation+1",
        )
        .unwrap();
    assert_eq!(
        context::pinned(db.executors, &db.db, OWNER, &d, &run),
        Err(REQUIRED)
    );
}

#[test]
fn binding_includes_the_selected_preference_version_and_rejects_unmet_instructions() {
    let (_path, mut db, a, space) = fixture();
    let sid = session(OWNER, &space);
    let save = |revision: i64| {
        json!({"action":"save","revision":revision,
        "verbosity":"detailed","format":"list","items":[]})
    };
    db.personal_memory(save(0)).unwrap();
    let p = db
        .prepare_checklist(&a, &space, Some(&sid), GOAL, OP, INTENT)
        .unwrap();
    assert_eq!(
        p.preview()["turn"],
        json!({"preferences":["详细说明步骤与依据","优先整理为清单"],"skill":null})
    );
    db.personal_memory(save(1)).unwrap();
    let q = db
        .prepare_checklist(&a, &space, Some(&sid), GOAL, OP, INTENT)
        .unwrap();
    assert_ne!(p.summary()["context_digest"], q.summary()["context_digest"]);
    assert!(matches!(
        db.submit_checklist(&a, &p, || panic!()),
        Err(STALE)
    ));
    let current =
        memory::handle(&mut db.db, OWNER, &space, &sid, json!({"action":"context"})).unwrap();
    memory::handle(
        &mut db.db,
        OWNER,
        &space,
        &sid,
        json!({"action":"note",
        "text":"逐页附上原始图片","revision":current["revision"]}),
    )
    .unwrap();
    let before = facts(&db);
    assert!(matches!(
        db.prepare_checklist(&a, &space, Some(&sid), GOAL, OP, INTENT),
        Err(REQUIRED)
    ));
    assert!(matches!(
        db.submit_checklist(&a, &q, || panic!()),
        Err(REQUIRED)
    ));
    assert_eq!(facts(&db), before);
}

#[test]
fn scoped_imports_and_filtered_skills_cannot_look_like_an_empty_turn() {
    let (_path, mut db, a, space) = fixture();
    let sid = session(OWNER, &space);
    let add = |db: &Store, source: &str, space: &str, salt: &str| {
        db.db
            .execute(
                "INSERT INTO source_imports VALUES(?,?,?,?,'asset','1',1,?,?)",
                params![
                    OWNER,
                    space,
                    source,
                    digest(&salt),
                    digest(&"file"),
                    digest(&("receipt", salt))
                ],
            )
            .unwrap()
    };
    add(&db, "project", &space, "1");
    insert_project(&db.db, OWNER, INTENT, "other").unwrap();
    add(&db, "studio", INTENT, "2");
    db.prepare_checklist(&a, &space, None, GOAL, OP, INTENT)
        .unwrap();
    // A corrupt selection is normally filtered by learn::loaded. Standalone
    // must distinguish corruption from the absence of a selection.
    db.db.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
    db.db
        .execute(
            "INSERT INTO learned_selection VALUES(?,?,?,'missing',1,?)",
            params![OWNER, space, sid, digest(&"missing")],
        )
        .unwrap();
    db.db.execute_batch("PRAGMA foreign_keys=ON").unwrap();
    assert!(matches!(
        db.prepare_checklist(&a, &space, Some(&sid), GOAL, OP, INTENT),
        Err(REQUIRED)
    ));
    add(&db, "studio", &space, "3");
    assert!(matches!(
        db.prepare_checklist(&a, &space, None, GOAL, OP, INTENT),
        Err(REQUIRED)
    ));
}
