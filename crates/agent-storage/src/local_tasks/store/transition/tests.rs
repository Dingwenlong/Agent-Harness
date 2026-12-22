use super::*;
use std::path::PathBuf;
const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const TASK: &str = "cccccccccccccccccccccccccccccccc";

struct Profile(PathBuf);
impl Profile {
    fn new() -> Self {
        let mut nonce = [0u8; 16];
        getrandom::getrandom(&mut nonce).unwrap();
        let p = Self(std::env::temp_dir().join(format!("ct-transition-{}", sha256(&nonce))));
        std::fs::create_dir(&p.0).unwrap();
        std::fs::create_dir(p.0.join("project-tasks")).unwrap();
        p
    }
    fn core(&self) -> PathBuf {
        self.0.join("project-tasks/tasks.sqlite3")
    }
    fn original(&self) -> PathBuf {
        self.0.join("studio.sqlite3")
    }
    fn open(&self) -> Store {
        Store::open(&self.core(), OWNER, true).unwrap()
    }
    fn original_with_asset(&self) -> Connection {
        drop(crate::studio::Studio::open(&self.original(), vec![]).unwrap());
        let c = Connection::open(self.original()).unwrap();
        for (id, origin, body) in [
            (1, "import", "source"),
            (2, "output", "source"),
            (3, "output", "legacy"),
        ] {
            c.execute(
                "INSERT INTO assets(id,series,version,name,mime,hash,bytes,body,origin)
                VALUES(?1,?1,1,'same.txt','text/plain',?2,?3,?4,?5)",
                params![id, sha256(body.as_bytes()), body.as_bytes(), body, origin],
            )
            .unwrap();
        }
        c.execute_batch("INSERT INTO jobs(id,operation,fingerprint,board,board_revision,kind,title,inputs,output,state)
            VALUES(1,'old','fingerprint',1,1,'brief','same.txt','[1]',2,'pending')").unwrap();
        c
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        for path in [
            self.core(),
            self.original(),
            self.0.join("previous.sqlite3"),
            self.0.join("content/content.sqlite3"),
        ] {
            for ext in ["", "-wal", "-shm", "-journal"] {
                let mut name = path.as_os_str().to_owned();
                name.push(ext);
                let _ = std::fs::remove_file(name);
            }
        }
        let _ = std::fs::remove_dir(self.0.join("project-tasks"));
        let _ = std::fs::remove_dir(self.0.join("content"));
        let _ = std::fs::remove_dir(&self.0);
    }
}
fn draft() -> Draft {
    let space = project_id(OWNER);
    Draft {
        bindings: vec![],
        knowledge: vec![],
        delivery: None,
        executor: None,
        policy: None,
        generation: None,
        id: TASK.into(),
        session: session(OWNER, &space),
        space,
        revision: 1,
        mode: "work".into(),
        action: "checklist".into(),
        goal: "same.txt".into(),
        sources: vec![],
    }
}
fn object(space: &str, kind: &str, id: &str) -> Value {
    json!({"action":"preview","kind":kind,"id":id,"space":space,"version":1})
}
fn status(db: &mut Store) -> Value {
    db.transition(json!({"action":"status","space":project_id(OWNER)}))
        .unwrap()
}

#[test]
fn content_cutover_preserves_pinned_references_without_granting_new_ones() {
    let p = Profile::new();
    drop(p.original_with_asset());
    let mut db = p.open();
    let home = project_id(OWNER);
    let mut selected = object(&home, "asset", "1");
    let preview = db.transition(selected.clone()).unwrap();
    selected["action"] = json!("import");
    selected["receipt"] = preview["receipt"].clone();
    let imported = db.transition(selected.clone()).unwrap();
    drop(db);
    drop(crate::studio::content::open(&p.original(), vec![]).unwrap());
    let mut db = p.open();
    selected["action"] = json!("resolve");
    let resolved = db.transition(selected).unwrap();
    assert_eq!(resolved["receipt"], imported["receipt"]);
    assert_eq!(resolved["text"], "source");
    let pending = db.transition(object(&home, "asset", "2")).unwrap();
    assert_eq!(pending["mapped"], false);
    assert_eq!(pending["eligible"], false);
    assert_eq!(status(&mut db)["counts"]["imports"], 1);
}

#[test]
fn t11_explicit_import_pins_source_kind_version_and_project() {
    let p = Profile::new();
    let mut db = p.open();
    let home = project_id(OWNER);
    let mut a = object(&home, "asset", "1");
    assert!(db.transition(a.clone()).is_err());
    assert!(!p.original().exists());
    let legacy = p.original_with_asset();
    db.create_space(OTHER, "other").unwrap();
    let preview = db.transition(a.clone()).unwrap();
    assert_eq!(preview["mapped"], false);
    assert!(preview.get("text").is_none());
    a["action"] = json!("resolve");
    a["receipt"] = preview["receipt"].clone();
    assert_eq!(db.transition(a.clone()), Err(DENIED));
    a["action"] = json!("import");
    let mut bad = a.clone();
    bad["space"] = json!(OTHER);
    assert_eq!(db.transition(bad), Err(DENIED));
    for (k, v) in [
        ("kind", json!("job")),
        ("id", json!("2")),
        ("version", json!(2)),
        ("library", json!(digest(&"other"))),
        ("hash", json!(digest(&"other"))),
        ("approved", json!(true)),
        ("text", json!("untrusted")),
    ] {
        let mut altered = a.clone();
        altered[k] = v;
        assert!(db.transition(altered).is_err());
    }
    let grant = db.transition(a.clone()).unwrap();
    assert_eq!(grant["text"], "source");
    assert_eq!(grant["localOnly"], true);
    drop(db);
    let mut db = p.open();
    assert_eq!(db.transition(a.clone()).unwrap(), grant);
    let s = status(&mut db);
    assert_eq!(s["counts"]["imports"], 1);
    assert_eq!(s["counts"]["tasks"], 0);
    assert_eq!(s["counts"]["approvals"], 0);
    let audited: bool = db
        .db
        .query_row(
            "SELECT count(*)=1 AND sum(instr(payload_json,'same.txt'))=0
        FROM audit_logs WHERE event_type LIKE 'source.import.%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(audited);
    let library = grant["library"].as_str().unwrap();
    let hash = grant["hash"].as_str().unwrap();
    mapped(&db.db, &legacy, OWNER, &home, library, 1, 1, hash).unwrap();
    let mut resolve = a.clone();
    resolve["action"] = json!("resolve");
    assert_eq!(db.transition(resolve.clone()).unwrap()["text"], "source");
    assert!(mapped(&db.db, &legacy, OWNER, OTHER, library, 1, 1, hash).is_err());
    // Simulate a different series reusing the old id, version and bytes.
    // This temporary projection does not change the immutable Studio row.
    legacy
        .execute_batch(
            "CREATE TEMP TABLE assets AS SELECT * FROM main.assets;
                        UPDATE temp.assets SET series=series+10 WHERE id=1",
        )
        .unwrap();
    assert!(mapped(&db.db, &legacy, OWNER, &home, library, 1, 1, hash).is_err());
    legacy.execute_batch("DROP TABLE temp.assets").unwrap();
    let mut output = object(&home, "asset", "2");
    assert_eq!(db.transition(output.clone()).unwrap()["eligible"], false);
    legacy
        .execute_batch("UPDATE jobs SET state='accepted' WHERE id=1")
        .unwrap();
    let pick = db.transition(output.clone()).unwrap();
    assert_eq!(pick["eligible"], true);
    output["receipt"] = pick["receipt"].clone();
    output["action"] = json!("import");
    assert_eq!(db.transition(output.clone()).unwrap()["text"], "source");
    legacy
        .execute_batch("UPDATE jobs SET state='rejected' WHERE id=1")
        .unwrap();
    assert!(db.transition(output).is_err());
    assert!(asset(&legacy, 2, 1, hash).is_err());
    // A conflicting catalog receipt may not be repaired by another import.
    db.db
        .execute(
            "INSERT INTO source_imports VALUES(?1,?2,'studio',?3,'asset','3',1,?4,?5)",
            params![
                OWNER,
                home,
                library,
                digest(&"bad"),
                digest(&"wrong receipt")
            ],
        )
        .unwrap();
    assert_eq!(db.transition(object(&home, "asset", "3")), Err(CONFLICT));
    assert!(db.db.execute("DELETE FROM source_imports", []).is_err());
    drop(legacy);
    std::fs::rename(p.original(), p.0.join("previous.sqlite3")).unwrap();
    let _new = p.original_with_asset();
    assert!(db.transition(a).is_err());
    assert!(db.transition(resolve).is_err());
}

fn legacy_v3(p: &Profile) {
    let mut c = Connection::open(p.core()).unwrap();
    initialize(&mut c, OWNER).unwrap();
    c.execute_batch(SESSIONS).unwrap();
    c.execute_batch(LIFECYCLE).unwrap();
    let d = draft();
    let prompt = criterion(&d).unwrap();
    let hash = record::preview_digest(OWNER, &d, &prompt, None);
    record::prepare(&c, OWNER, &d, &prompt, &hash, None).unwrap();
    c.execute_batch("UPDATE tasks SET grant_json=json_remove(grant_json,'$.writer_protocol')")
        .unwrap();
    for (execution, state) in [("unknown", "dispatched"), ("queued", "pending_approval")] {
        c.execute(
            "INSERT INTO tool_journal(execution_id,owner_id,space_id,task_id,session_id,turn_id,
                step,tool_call_id,tool_name,tool_version,request_json,request_hash,policy_revision,
                idempotency_key,state,privacy_mode,scope_json)
            SELECT ?1,owner_id,space_id,task_id,session_id,'first',1,?1,'checklist','v3','{}',?2,1,
            ?1,?3,'local_only',scope_json FROM tasks",
            params![execution, hash, state],
        )
        .unwrap();
    }
    c.execute(
        "INSERT INTO approvals(owner_id,space_id,approval_id,execution_id,actor_id,request_hash,
              policy_revision,challenge_hash,created_at_ms,expires_at_ms)
            VALUES(?1,?2,'approval','queued',?1,?3,1,?3,1,9999999999999)",
        params![OWNER, d.space, hash],
    )
    .unwrap();
    c.execute_batch("UPDATE approvals SET state='approved',decided_at_ms=2;")
        .unwrap();
}

#[test]
fn t25_v3_queued_requires_fresh_approval_and_an_actual_route() {
    let p = Profile::new();
    legacy_v3(&p);
    let d = draft();
    let old = Connection::open(p.core()).unwrap();
    sessions::completed(&old, OWNER, &d).unwrap();
    old.execute_batch("UPDATE tool_journal SET state='failed' WHERE execution_id='unknown';
      UPDATE tasks SET state='queued',grant_json=json_set(grant_json,'$.lifecycle',1),
        budget_json=json_set(budget_json,'$.spent',0,'$.limit',4);
      INSERT INTO task_runs(owner_id,space_id,task_id,session_id,position,version,attempt,execution_id,
          input_ref,request_hash,criterion,reason)
        SELECT owner_id,space_id,task_id,session_id,1,1,1,'queued',json_extract(grant_json,'$.input'),
          submit_hash,json_extract(acceptance_json,'$.criteria[0].rule.prompt'),'' FROM tasks;
      INSERT INTO task_operations SELECT owner_id,space_id,task_id,task_id,'submit',submit_hash,revision FROM tasks;").unwrap();
    let mut db = p.open();
    let first = db.detail(&d.space, &d.id).unwrap();
    assert_eq!(first["state"], "waiting_approval");
    assert_eq!(first["spent"], 0);
    assert_eq!(first["runs"][0]["approval"], "invalidated");
    assert_eq!(first["runs"][0]["state"], "cancelled");
    // A pre-upgrade connection must not be able to create a new root.
    assert!(old
        .execute(
            "INSERT INTO tasks(owner_id,space_id,task_id,session_id,root_space_id,root_task_id,
            submit_hash,goal,grant_json,state,acceptance_json,budget_json,privacy_mode,scope_json)
        SELECT owner_id,space_id,?1,session_id,root_space_id,?1,submit_hash,goal,grant_json,
            'queued',acceptance_json,budget_json,privacy_mode,scope_json FROM tasks",
            [OTHER]
        )
        .is_err());
    let ack = db
        .transition(json!({"action":"authority","space":d.space,"id":d.id}))
        .unwrap();
    assert_eq!(ack["writer"], "core");
    assert_eq!(ack["generation"], 3);
    drop(db);
    let mut db = p.open();
    assert_eq!(db.detail(&d.space, &d.id).unwrap(), first);
    let change = super::super::Control {
        space: d.space.clone(),
        id: d.id.clone(),
        revision: first["revision"].as_i64().unwrap(),
        op_key: OTHER.to_owned(),
        action: "amend".into(),
        goal: Some(d.goal.clone()),
        hold: None,
        gate_guard: None,
        candidate: None,
    };
    let revised = db.control(change).unwrap();
    assert_eq!(revised["state"], "queued");
    assert_eq!(revised["runs"][1]["approval"], "approved");
    assert_eq!(revised["spent"], 0);
    let run = || super::super::Control {
        space: d.space.clone(),
        id: d.id.clone(),
        revision: revised["revision"].as_i64().unwrap(),
        op_key: format!("{:032x}", 7),
        action: "advance".into(),
        goal: None,
        hold: None,
        gate_guard: None,
        candidate: None,
    };
    let stop = json!({"action":"gate","space":d.space,"generation":1,"enabled":false});
    db.transition(stop).unwrap();
    assert_eq!(db.control(run()), Err(STOPPED));
    db.transition(json!({"action":"gate","space":d.space,"generation":2,"enabled":true}))
        .unwrap();
    let output = db.control(run()).unwrap();
    assert_eq!(output["spent"], 1);
    assert_eq!(output["state"], "completed");
    assert_eq!(db.control(run()).unwrap(), output);
    assert_eq!(status(&mut db)["counts"]["tasks"], 1);
    assert_eq!(status(&mut db)["counts"]["versions"], 1);
}

#[test]
fn t24_writer_transfer_fences_both_connections_and_preserves_unsettled_calls() {
    let p = Profile::new();
    legacy_v3(&p);
    let home = project_id(OWNER);
    let mut db = p.open();
    let other = p.open();
    let _old = p.original_with_asset();
    let current = json!({"action":"authority","space":home,"id":TASK});
    assert_eq!(db.transition(current.clone()).unwrap()["writer"], "legacy");
    let before = status(&mut db);
    assert_eq!(before["counts"]["pending"], 1);
    let freeze = json!({"action":"freeze","space":home,"id":TASK,"generation":1});
    let frozen = db.transition(freeze.clone()).unwrap();
    assert_eq!(frozen["writer"], "frozen");
    assert_eq!(frozen["pending"], true);
    assert_eq!(
        other
            .db
            .query_row("SELECT state FROM approvals", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "invalidated"
    );
    let available = || {
        other
            .db
            .query_row("SELECT count(*) FROM allowed_dispatches", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
    };
    assert_eq!(available(), 0);
    drop(db);
    let mut db = p.open();
    assert_eq!(db.transition(current.clone()).unwrap(), frozen);
    assert_eq!(db.transition(freeze).unwrap(), frozen);
    let promote = json!({"action":"handoff","space":home,"id":TASK,"generation":2,"receipt":frozen["receipt"]});
    assert_eq!(db.transition(promote.clone()), Err(STALE));
    assert_eq!(status(&mut db)["counts"]["pending"], 1);
    // The old owner settles its actual operation. No secondary execution.
    other
        .db
        .execute_batch(
            "UPDATE tool_journal SET state='failed' WHERE execution_id='unknown';
                              UPDATE tasks SET state='failed',revision=revision+1;",
        )
        .unwrap();
    let mut invalid = promote.clone();
    invalid["receipt"] = json!(digest(&"foreign"));
    assert_eq!(db.transition(invalid), Err(STALE));
    let done = db.transition(promote.clone()).unwrap();
    assert_eq!(available(), 1);
    assert_eq!(done["writer"], "core");
    assert_eq!(done["generation"], 3);
    assert_eq!(done["pending"], false);
    drop(db);
    let mut db = p.open();
    assert_eq!(db.transition(promote).unwrap(), done);
    assert_eq!(db.transition(current).unwrap(), done);
    assert_eq!(status(&mut db)["counts"]["executions"], 2);
    let mut receipts = std::collections::HashSet::new();
    for (source, kind) in [
        ("studio", "job"),
        ("studio", "asset"),
        ("studio", "mode"),
        ("studio", "board"),
        ("studio", "run"),
        ("project", "task"),
        ("project", "plan"),
        ("project", "message"),
        ("project", "delivery"),
        ("project", "execution"),
    ] {
        let list = db
            .transition(json!({"action":"catalog","space":home,"source":source,"kind":kind}))
            .unwrap();
        for row in list["entries"].as_array().unwrap() {
            assert!(receipts.insert(row["receipt"].to_string()));
            assert!(row.get("text").is_none());
        }
    }
    assert!(receipts.len() >= 9);
}

#[test]
fn t25_gate_is_durable_and_lost_receipts_still_resolve() {
    let p = Profile::new();
    let mut db = p.open();
    let d = draft();
    let original = db.preview(&d).unwrap();
    let hash = original["digest"].as_str().unwrap();
    let output = db.submit(&d, hash).unwrap();
    let before = status(&mut db);
    assert_eq!(before["enabled"], true);
    let stop = json!({"action":"gate","space":d.space,"generation":1,"enabled":false});
    let paused = db.transition(stop.clone()).unwrap();
    assert_eq!(paused["generation"], 2);
    assert_eq!(paused["digest"], before["digest"]);
    drop(db);
    let mut db = p.open();
    assert_eq!(db.transition(stop.clone()).unwrap(), paused);
    assert_eq!(db.submit(&d, hash).unwrap(), output);
    assert_eq!(enabled(&db.db, OWNER, &d.space), Err(STOPPED));
    let mut other = d.clone();
    other.id = OTHER.to_owned();
    let second = record::preview_digest(OWNER, &other, &criterion(&other).unwrap(), None);
    assert!(db.submit(&other, &second).is_err());
    assert_eq!(db.detail(&d.space, TASK).unwrap()["hash"], output["hash"]);
    assert_eq!(status(&mut db), paused);
    let accepted = db
        .review(&d.space, TASK, 1, output["hash"].as_str().unwrap(), true)
        .unwrap();
    assert_eq!(accepted["outcome"], "accepted");
    assert_eq!(status(&mut db)["counts"]["tasks"], 1);
    assert!(!p.original().exists());
    let start = json!({"action":"gate","space":d.space,"generation":2,"enabled":true});
    assert_eq!(db.transition(start).unwrap()["generation"], 3);
    assert_eq!(db.transition(stop), Err(STALE));
}
