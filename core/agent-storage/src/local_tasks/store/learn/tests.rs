use super::*;
use std::{fs, path::PathBuf};
mod legacy;
mod workflow;
const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

struct Profile(PathBuf);
impl Profile {
    fn new() -> Self {
        let mut bytes = [0u8; 16];
        getrandom::getrandom(&mut bytes).unwrap();
        let root =
            std::env::temp_dir().join(format!("本机 技能 {:032x}", u128::from_le_bytes(bytes)));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("project-tasks")).unwrap();
        Self(root)
    }
    fn open(&self) -> Store {
        Store::open(&self.0.join("project-tasks/tasks.sqlite3"), OWNER, true).unwrap()
    }
    fn file(&self, key: &Value, archive: bool) -> PathBuf {
        let slug = key["slug"].as_str().unwrap();
        let skills = self.0.join("skills");
        let dir = if archive {
            skills.join(slug).join("archive")
        } else {
            skills.join("drafts").join(slug)
        };
        dir.join(format!("v{}", key["version"])).join("SKILL.md")
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
        #[cfg(windows)]
        fn clear(dir: &Path) {
            for entry in fs::read_dir(dir).unwrap().flatten() {
                let file = entry.path();
                let metadata = file.symlink_metadata().unwrap();
                if metadata.is_symlink() {
                    continue;
                }
                if metadata.is_dir() {
                    clear(&file)
                } else if metadata.permissions().readonly() {
                    let mut perm = metadata.permissions();
                    perm.set_readonly(false);
                    fs::set_permissions(file, perm).unwrap();
                }
            }
        }
        #[cfg(windows)]
        clear(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn call(db: &mut Store, req: Value) -> Result<Value> {
    let space = project_id(OWNER);
    db.learning(&space, &session(OWNER, &space), "learn", req)
}
fn selected(db: &Store) -> Result<Option<Value>> {
    let space = project_id(OWNER);
    loaded(&db.db, OWNER, &space, &session(OWNER, &space))
}
fn local(db: &mut Store, n: usize, accept: bool) -> String {
    local_goal(db, n, accept, "私有材料；不可外发")
}
fn local_goal(db: &mut Store, n: usize, accept: bool, goal: &str) -> String {
    let space = project_id(OWNER);
    local_in_session(db, n, accept, goal, &session(OWNER, &space))
}
fn local_in_session(db: &mut Store, n: usize, accept: bool, goal: &str, sid: &str) -> String {
    local_with_route(db, n, accept, goal, sid, |_| {})
}

fn local_with_route(
    db: &mut Store,
    n: usize,
    accept: bool,
    goal: &str,
    sid: &str,
    route: impl FnOnce(&mut Draft),
) -> String {
    let space = project_id(OWNER);
    let id = format!("{n:032x}");
    let generation = sessions::head(&db.db, OWNER, &space, sid).unwrap().0;
    let next=db.write_session(serde_json::from_value(json!({"space":space,"id":sid,"generation":generation,
        "goal":"","model":"auto","kind":"","sources":[],"message":{"goal":goal,"response":"私有回复","edit":false}})).unwrap()).unwrap();
    let mut d: Draft = serde_json::from_value(
        json!({"id":id,"space":space,"session":sid,"generation":next,
        "revision":1,"mode":"work","action":"checklist","goal":goal,"sources":[]}),
    )
    .unwrap();
    route(&mut d);
    let preview = db.preview(&d).unwrap();
    let queued = db.submit(&d, preview["digest"].as_str().unwrap()).unwrap();
    let done = db
        .control(Control {
            space: space.clone(),
            id: id.clone(),
            revision: queued["revision"].as_i64().unwrap(),
            op_key: format!("{:032x}", n + 500),
            action: "advance".into(),
            goal: None,
            hold: None,
            gate_guard: None,
            candidate: None,
        })
        .unwrap();
    assert!(call(db, json!({"op":"draft","task":id})).is_err());
    db.review(
        &space,
        &id,
        done["revision"].as_i64().unwrap(),
        done["hash"].as_str().unwrap(),
        accept,
    )
    .unwrap();
    id
}
fn cmd(op: &str, p: &Value) -> Value {
    json!({"op":op,"slug":p["slug"],"version":p["version"],"digest":p["digest"]})
}

// Add five real roots to a populated benchmark ledger. The profile guard owns
// cleanup of the read-only published package as well as the task database.
pub(in crate::local_tasks::store) fn reviewed_benchmark(
    populate: impl FnOnce(&mut Store),
) -> (impl Drop, PathBuf, Store, [String; 2]) {
    let profile = Profile::new();
    let path = profile.0.join("project-tasks/tasks.sqlite3");
    let mut db = profile.open();
    populate(&mut db);
    db.upgrade_test_v9().unwrap();
    db.upgrade_test_v10().unwrap();
    let original = local(&mut db, 1, true);
    let skill = call(
        &mut db,
        json!({"op":"draft","task":original,"name":"核对","checks":["order"]}),
    )
    .unwrap();
    call(&mut db, cmd("approve", &skill)).unwrap();
    call(&mut db, cmd("load", &skill)).unwrap();
    local(&mut db, 2, false);
    db.upgrade_test_v11().unwrap();
    db.enable_learning_recall(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
        true,
    )))
    .unwrap();
    local(&mut db, 3, true);
    let failures = [local(&mut db, 4, false), local(&mut db, 5, false)];
    (profile, path, db, failures)
}

fn feedback(db: &mut Store, mut input: Value) -> Result<Value> {
    let space = project_id(OWNER);
    let sid = session(OWNER, &space);
    let current = db.learning(&space, &sid, "memory", json!({"action":"context"}))?;
    if input.is_null() {
        return Ok(current);
    }
    input["revision"] = current["revision"].clone();
    db.learning(&space, &sid, "memory", input)
}

#[test]
fn exact_version_feedback_is_reversible_and_two_link_withdrawal_blocks_reuse() {
    let profile = Profile::new();
    let mut db = profile.open();
    let space = project_id(OWNER);
    let original = local(&mut db, 1, true);
    let task = db.detail(&space, &original).unwrap();
    let artifact = &task["artifacts"][0];
    let publish = |db: &mut Store, id: &str| {
        let draft = call(db, json!({"op":"draft","task":id,"name":"多轮清单"})).unwrap();
        call(db, cmd("approve", &draft)).unwrap();
        call(db, cmd("load", &draft)).unwrap()
    };
    let v1 = publish(&mut db, &original);
    let next = local(&mut db, 2, true);
    let other = local(&mut db, 3, true);
    let rejected = local(&mut db, 4, false);
    let flag = |task: &str, v: &Value, on: bool| json!({"action":"skill_feedback","task":task,"digest":v["digest"],"flagged":on});
    assert_eq!(feedback(&mut db, flag(&rejected, &v1, true)), Err(DENIED));
    assert_eq!(feedback(&mut db, flag(&original, &v1, true)), Err(DENIED));
    feedback(&mut db, flag(&next, &v1, true)).unwrap();
    let single = feedback(&mut db, flag(&next, &v1, true)).unwrap();
    assert_eq!(single["suggestions"]["skills"], json!([]));
    let ordinary = feedback(
        &mut db,
        json!({"action":"feedback","task":other,"positive":false}),
    )
    .unwrap();
    assert_eq!(ordinary["suggestions"]["skills"], json!([]));
    feedback(&mut db, json!({"action":"withdraw_feedback","task":other})).unwrap();
    let two = feedback(&mut db, flag(&other, &v1, true)).unwrap();
    assert_eq!(
        two["suggestions"]["skills"][0]["skill"]["digest"],
        v1["digest"]
    );
    assert_eq!(
        two["suggestions"]["skills"][0]["tasks"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(selected(&db).unwrap().unwrap(), v1);
    let withdrawn = feedback(&mut db, flag(&other, &v1, false)).unwrap();
    assert_eq!(withdrawn["suggestions"]["skills"], json!([]));
    feedback(&mut db, flag(&other, &v1, true)).unwrap();
    let v2 = publish(&mut db, &next);
    let archived = feedback(&mut db, Value::Null).unwrap();
    assert_eq!(archived["suggestions"]["skills"], json!([]));
    assert_eq!(
        archived["suggestions"]["decisions"],
        two["suggestions"]["decisions"]
    );
    feedback(&mut db, flag(&other, &v1, false)).unwrap();
    let last = local(&mut db, 5, true);
    assert_eq!(feedback(&mut db, flag(&last, &v1, true)), Err(DENIED));
    let split = feedback(&mut db, flag(&last, &v2, true)).unwrap();
    assert_eq!(split["suggestions"]["skills"], json!([]));
    let v3 = publish(&mut db, &last);
    assert_eq!(selected(&db).unwrap().unwrap(), v3);
    let request = json!({"space":space,"action":"withdraw","artifact":artifact["artifact"],
        "version":artifact["version"],"hash":artifact["hash"],"decision":artifact["decision"]});
    db.outcomes(request.clone()).unwrap();
    assert!(selected(&db).unwrap().is_none());
    assert!(call(&mut db, cmd("method", &v3)).is_err());
    assert!(call(&mut db, json!({"op":"draft","task":last})).is_err());
    assert_eq!(feedback(&mut db, flag(&last, &v2, true)), Err(DENIED));
    db.outcomes(request).unwrap();
    drop(db);
    let mut db = profile.open();
    assert!(selected(&db).unwrap().is_none());
    assert!(call(&mut db, cmd("load", &v3)).is_err());
    assert_eq!(
        feedback(&mut db, Value::Null).unwrap()["suggestions"]["decisions"],
        json!([])
    );
    assert_eq!(db.detail(&space, &last).unwrap()["outcome"], "accepted");
}

#[test]
fn bot_methods_are_ordered_and_check_the_actual_result() {
    let profile = Profile::new();
    let mut db = profile.open();
    db.upgrade_test_v9().unwrap();
    db.upgrade_test_v10().unwrap();
    let space = project_id(OWNER);
    let mut specs = vec![];
    for (i, (name, check)) in [("逐项核对", "coverage"), ("顺序核对", "order")]
        .into_iter()
        .enumerate()
    {
        let task = local(&mut db, 700 + i, true);
        let draft = call(
            &mut db,
            json!({"op":"draft","task":task,"name":name,"checks":[check]}),
        )
        .unwrap();
        call(&mut db, cmd("approve", &draft)).unwrap();
        specs.push(json!({"kind":"skill","id":draft["slug"],"version":draft["version"],"digest":draft["digest"],
            "purpose":"review","required":true}));
    }
    let verified = |v: &[Value]| bots::methods(&db.db, OWNER, &space, &json!(v));
    let methods = verified(&specs).unwrap();
    specs.reverse();
    assert_ne!(digest(&methods), digest(&verified(&specs).unwrap()));
    let mut out = crate::local_tasks::Output {
        filename: "checklist.md".into(),
        output: "- [ ] 甲\n- [ ] 乙".into(),
        evidence: String::new(),
    };
    bots::assignment::verify_methods(&methods, "甲；乙", &mut out).unwrap();
    assert!(out.evidence.contains("覆盖 2/2") && out.evidence.contains("顺序一致"));
    out.output = "- [ ] 乙\n- [ ] 甲".into();
    assert!(bots::assignment::verify_methods(&methods, "甲；乙", &mut out).is_err());
    out.output = "- [ ] 甲".into();
    assert!(bots::assignment::verify_methods(&methods, "甲；乙", &mut out).is_err());
    specs[1]["digest"] = json!(digest(&"substituted"));
    assert!(verified(&specs).is_err());
}

#[test]
fn reflection_checks_are_bounded_reviewed_and_frozen_with_the_skill() {
    let profile = Profile::new();
    let mut db = profile.open();
    let id = local(&mut db, 1, true);
    let action = |checks: Value| json!({"op":"draft","task":id,"name":"复盘清单","checks":checks});
    for bad in [
        json!(["script"]),
        json!(["units", "units"]),
        json!(["order", "scope", "units", "coverage", "version"]),
    ] {
        assert!(call(&mut db, action(bad)).is_err());
    }
    let request = action(json!(["units", "coverage"]));
    let draft = call(&mut db, request.clone()).unwrap();
    assert_eq!(call(&mut db, request).unwrap(), draft);
    assert!(call(&mut db, action(json!(["scope"]))).is_err());
    assert!(draft["body"].as_str().unwrap().contains("统计口径"));
    assert!(!draft.to_string().contains("私有"));
    call(&mut db, cmd("approve", &draft)).unwrap();
    call(&mut db, cmd("load", &draft)).unwrap();
    drop(db);
    assert_eq!(
        selected(&profile.open()).unwrap().unwrap()["body"],
        draft["body"]
    );
}

#[test]
fn approved_workflow_loads_on_demand_and_new_version_never_replaces_pinned_context() {
    let profile = Profile::new();
    let mut db = profile.open();
    let id = local(&mut db, 1, true);
    let request = json!({"op":"draft","task":id,"name":"进度清单"});
    let draft = call(&mut db, request.clone()).unwrap();
    assert_eq!(draft["scripts"], false);
    assert!(draft["body"].as_str().unwrap().contains("待办"));
    assert!(!draft.to_string().contains("私有"));
    let bytes = fs::read(profile.file(&draft, false)).unwrap();
    assert_eq!(sha256(&bytes), draft["digest"]);
    assert_eq!(call(&mut db, request).unwrap(), draft);
    assert!(call(&mut db, cmd("load", &draft)).is_err());
    assert!(call(&mut db, cmd("method", &draft)).is_err());
    assert_eq!(
        call(&mut db, json!({"op":"search","query":""})).unwrap()["items"],
        json!([])
    );
    let mut forged = cmd("approve", &draft);
    forged["digest"] = json!("0".repeat(64));
    assert!(call(&mut db, forged).is_err());
    let mut peer = profile.open();
    let approved = call(&mut peer, cmd("approve", &draft)).unwrap();
    assert_eq!(approved, draft);
    assert!(call(&mut db, cmd("approve", &draft)).is_err());
    let path = profile.file(&draft, true);
    assert!(path.metadata().unwrap().permissions().readonly());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let listed = call(&mut db, json!({"op":"search","query":"度清"})).unwrap();
    assert_eq!(listed["items"][0]["slug"], draft["slug"]);
    assert!(listed["items"][0].get("body").is_none());
    let method = call(&mut db, cmd("method", &draft)).unwrap();
    let body = method["method"].as_str().unwrap();
    assert!(body.contains("交付前核对"));
    assert!(!body.contains("来源验收") && !body.contains("仅供当前项目"));
    assert_eq!(selected(&db).unwrap(), None);
    assert_eq!(call(&mut db, cmd("load", &draft)).unwrap(), draft);
    assert_eq!(selected(&peer).unwrap(), Some(draft.clone()));
    {
        let tx = peer.db.transaction().unwrap();
        let space = project_id(OWNER);
        assert_eq!(
            loaded(&tx, OWNER, &space, &session(OWNER, &space)).unwrap(),
            Some(draft.clone())
        );
        tx.commit().unwrap();
    }
    call(&mut db, json!({"op":"unload"})).unwrap();
    assert_eq!(selected(&peer).unwrap(), None);
    call(&mut db, cmd("load", &draft)).unwrap();
    let id2 = local(&mut db, 2, true);
    let used = db.detail(&project_id(OWNER), &id2).unwrap();
    assert_eq!(used["routing"]["turn"]["skill"]["digest"], draft["digest"]);
    assert!(used["routing"]["turn"]["skill"].get("body").is_none());
    let space = project_id(OWNER);
    ancestry::check_shared_node(
        &db.db,
        Context {
            owner: OWNER,
            space: &space,
            sid: &session(OWNER, &space),
        },
        &used["routing"]["turn"]["skill"],
    );
    let next = call(&mut db, json!({"op":"draft","task":id2,"name":"进度清单"})).unwrap();
    assert_eq!(next["version"], 2);
    assert_eq!(selected(&db).unwrap(), Some(draft.clone()));
    call(&mut db, cmd("approve", &next)).unwrap();
    assert_eq!(selected(&peer).unwrap(), None);
    assert!(call(&mut db, cmd("load", &draft)).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(call(&mut db, cmd("load", &next)).unwrap(), next);
    let checked: bool = db
        .db
        .query_row(
            "SELECT (SELECT count(*) FROM skill_fts)=1 AND
        (SELECT count(*) FROM tool_journal j JOIN approvals a USING(execution_id)
         WHERE j.tool_name='skill.publish' AND j.state='completed' AND a.state='consumed')=2
         AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(checked);
    drop(db);
    drop(peer);
    assert_eq!(selected(&profile.open()).unwrap(), Some(next));
}

#[test]
fn closed_permissions_stale_confirmation_and_attachments_fail_closed() {
    let profile = Profile::new();
    let mut db = profile.open();
    let rejected = local(&mut db, 1, false);
    assert_eq!(
        call(&mut db, json!({"op":"draft","task":rejected})),
        Err(DENIED)
    );
    let id = local(&mut db, 2, true);
    for request in [
        json!({"op":"draft","task":id,"name":"../outside"}),
        json!({"op":"draft","task":id,"scripts":true}),
        json!({"op":"execute","task":id}),
    ] {
        assert_eq!(call(&mut db, request), Err(INVALID));
    }
    let req = json!({"op":"draft","task":id});
    db.create_space(OTHER, "其他项目").unwrap();
    assert!(db
        .learning(OTHER, &session(OWNER, OTHER), "learn", req.clone())
        .is_err());
    let first = call(&mut db, req.clone()).unwrap();
    call(&mut db, cmd("cancel", &first)).unwrap();
    assert!(call(&mut db, cmd("approve", &first)).is_err());
    let second = call(&mut db, req.clone()).unwrap();
    assert_ne!(first["digest"], second["digest"]);
    let scripts = profile.file(&second, false).with_file_name("scripts");
    fs::create_dir(&scripts).unwrap();
    assert_eq!(call(&mut db, cmd("approve", &second)), Err(DENIED));
    assert!(!profile.file(&second, true).exists());
    call(&mut db, cmd("cancel", &second)).unwrap();
    let third = call(&mut db, req.clone()).unwrap();
    db.db
        .execute("UPDATE submission_gates SET generation=generation+1", [])
        .unwrap();
    assert_eq!(call(&mut db, cmd("approve", &third)), Err(STALE));
    call(&mut db, cmd("cancel", &third)).unwrap();
    let fourth = call(&mut db, req).unwrap();
    call(&mut db, cmd("approve", &fourth)).unwrap();
    call(&mut db, cmd("load", &fourth)).unwrap();
    assert!(db
        .learning(OTHER, &session(OWNER, OTHER), "learn", cmd("load", &fourth))
        .is_err());
    let archive = profile.file(&fourth, true);
    let alias = profile.0.join("alias");
    fs::hard_link(&archive, &alias).unwrap();
    assert_eq!(selected(&db).unwrap(), None);
    assert!(call(&mut db, cmd("load", &fourth)).is_err());
}

// Reuse the two-member integration fixture's approved directory adoption.
// Interrupt the real publication between consuming approval and installation.
pub(in crate::local_tasks::store) fn recover_directory_publication(
    store: &mut Store,
    space: &str,
    sid: &str,
    draft: &Value,
) {
    use std::sync::atomic::Ordering;
    let ctx = Context {
        owner: OWNER,
        space,
        sid,
    };
    let key = {
        let _resources = gateway::prefetch(&store.db, OWNER, space).unwrap();
        let tx = store.db.transaction().unwrap();
        let skill = get(
            &tx,
            ctx,
            draft["slug"].as_str().unwrap(),
            draft["version"].as_i64().unwrap(),
            draft["digest"].as_str().unwrap(),
            "frozen",
        )
        .unwrap();
        publish::claim(&tx, ctx, &skill).unwrap();
        tx.commit().unwrap();
        skill.operation()
    };
    let check = |s: &Store, expected: &str| {
        let actual: String =
            s.db.query_row(
                "SELECT s.state||'/'||j.state||'/'||a.state FROM skills s
             JOIN tool_journal j ON j.execution_id=s.publish_id JOIN approvals a USING(execution_id)
             WHERE s.publish_id=?",
                [&key],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(actual, expected);
    };
    const PENDING: &str = "publishing/dispatched/consumed";
    check(store, PENDING);
    let path = PathBuf::from(store.db.path().unwrap());
    std::mem::replace(&mut store.db, Connection::open_in_memory().unwrap())
        .close()
        .unwrap();
    let mut reopened = Store::existing(&path, OWNER, store.executors).unwrap();
    // Even if called early by an independent opener, absence of the gate
    // cannot prove a loss of authority or justify a terminal failure.
    reopened.resume_verified_desktop().unwrap();
    check(&reopened, PENDING);
    store.db = reopened.db;
    let recall = store.workers.recall.clone().unwrap();
    recall.store(false, Ordering::Release);
    gateway::bind(&store.db, store.workers.directory.as_ref()).unwrap();
    store.enable_learning_recall(recall.clone()).unwrap();
    let access = store.directory_access().unwrap().unwrap();
    let authority = store.authority.as_ref().unwrap();
    access
        .recover_bindings(authority, true, 1_890_000_000_000)
        .unwrap();
    check(store, PENDING);
    recall.store(true, Ordering::Release);
    access
        .recover_bindings(authority, true, 1_890_000_000_001)
        .unwrap();
    check(store, "active/completed/consumed");
    assert!(store
        .learning(space, sid, "learn", cmd("approve", draft))
        .is_err());
}

#[test]
fn consumed_approval_recovers_from_durable_intent_only() {
    let profile = Profile::new();
    let mut db = profile.open();
    let id = local(&mut db, 1, true);
    let draft = call(&mut db, json!({"op":"draft","task":id})).unwrap();
    let space = project_id(OWNER);
    let sid = session(OWNER, &space);
    let ctx = Context {
        owner: OWNER,
        space: &space,
        sid: &sid,
    };
    {
        let tx = db.db.transaction().unwrap();
        let skill = get(
            &tx,
            ctx,
            draft["slug"].as_str().unwrap(),
            1,
            draft["digest"].as_str().unwrap(),
            "frozen",
        )
        .unwrap();
        publish::claim(&tx, ctx, &skill).unwrap();
        tx.commit().unwrap();
    }
    drop(db);
    assert!(!profile.file(&draft, true).exists());
    fs::create_dir(profile.file(&draft, false).with_file_name("scripts")).unwrap();
    let mut reopened = profile.open();
    assert_eq!(call(&mut reopened, cmd("load", &draft)).unwrap(), draft);
    assert!(call(&mut reopened, cmd("approve", &draft)).is_err());
    assert!(!profile
        .file(&draft, true)
        .with_file_name("scripts")
        .exists());
    recover(&mut reopened.db, OWNER).unwrap();
    assert_eq!(selected(&reopened).unwrap(), Some(draft));
}

fn team_answer(step: Option<u64>) -> &'static str {
    match step {
        Some(3) => "1|修改|缺少依据|补充依据",
        Some(5) => "1|通过|依据完备",
        _ => "私有内容",
    }
}
// Insert the same typed receipt as the private adapter, then use the real
// reservation, approval and completion API for each of the two tool calls.
fn inference(db: &mut Connection, id: &str, plan: Option<Value>, accepted: bool) {
    let space = project_id(OWNER);
    inference_in_session(db, &session(OWNER, &space), id, plan, accepted)
}

pub(in crate::local_tasks::store) fn inference_in_session(
    db: &mut Connection,
    sid: &str,
    id: &str,
    plan: Option<Value>,
    accepted: bool,
) {
    let space = project_id(OWNER);
    let permit = cloud::permit(db, OWNER, &space, sid).unwrap();
    if !cloud::allowed(db, OWNER, &space, sid, &permit).unwrap() {
        cloud::grant(db, OWNER, &space, sid, &permit).unwrap();
    }
    let request = digest(&(OWNER, &space, id));
    let msg = digest(&(OWNER, id, "input"));
    let local = scope(
        OWNER,
        &space,
        json!([{"resource_ref":msg,"space_id":space,"revision":1,"policy_revision":1}]),
    );
    let mut remote = local.clone();
    remote["privacy_mode"] = json!("sync_to_platform");
    let acceptance = json!({"revision":1,"scope":remote,"criteria":[{"criterion_id":"answer"}]});
    let mut budget = json!({"version":"personal_text_v1","max_model_attempts":6,"project_permit":permit,
        "request_digest":request,"account_label":"Claude","attempts":{},"deadline_ms":120001});
    let goal = plan
        .as_ref()
        .and_then(|p| p.get("reflection_fixture"))
        .and_then(Value::as_str)
        .unwrap_or("私有目标")
        .to_owned();
    let api = plan.is_none();
    let mut model = "model";
    if let Some(extra) = plan {
        budget.as_object_mut().unwrap().remove("project_permit");
        budget["max_model_attempts"] = json!(1);
        budget["account_label"] = json!("ChatGPT 0001");
        model = if extra["team"]["step"].as_u64().is_some_and(|n| n % 2 == 0) {
            "gpt-6.2-sol"
        } else {
            "gpt-6.3-astra"
        };
        budget
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
    }
    db.execute("INSERT INTO messages(owner_id,space_id,session_id,message_id,turn_id,ordinal,role,body_json,operation_id,origin_device_id,privacy_mode,scope_json)
        VALUES(?1,?2,?3,?4,?4,(SELECT coalesce(max(ordinal),0)+1 FROM messages WHERE session_id=?3),'human',json_object('text',?6),?4,?4,'sync_to_platform',?5)",
        params![OWNER,space,sid,msg,remote.to_string(),goal]).unwrap();
    db.execute("INSERT INTO tasks(owner_id,space_id,session_id,task_id,root_space_id,root_task_id,submit_hash,goal,state,
        acceptance_json,budget_json,privacy_mode,scope_json,grant_json)
        VALUES(?1,?2,?3,?4,?2,?4,?5,?9,'blocked',?6,?7,'sync_to_platform',?8,json_object('writer_protocol',4))",
        params![OWNER,space,sid,id,request,acceptance.to_string(),budget.to_string(),remote.to_string(),goal]).unwrap();
    db.execute("INSERT INTO personal_text VALUES(?1,?2,?3,?4,?5,?4,?4,?6,1,'work','space_reasoning',1,1,?6,1,1)",
        params![OWNER,space,sid,id,msg,request]).unwrap();
    db.execute("INSERT INTO personal_inference(owner_id,space_id,task_id,config_revision,request_digest,model,scope_json,created_at_ms)
        VALUES(?,?,?,1,?,?,?,1)",params![OWNER,space,id,request,model,local.to_string()]).unwrap();
    budget["attempts"][id] = if api {
        json!({"status":"running","channel":"api_project","auth_method":"api_key"})
    } else {
        json!({"status":"running","channel":"chatgpt_plan","auth_method":"chatgpt_oauth"})
    };
    db.execute(
        "UPDATE tasks SET state='running',revision=2,budget_json=? WHERE task_id=?",
        params![budget.to_string(), id],
    )
    .unwrap();
    if api {
        api_rounds(db, id, &space, sid, &permit);
        budget["attempts"][id]["rounds"] = json!(3);
    }
    let answer = team_answer(budget["team"]["step"].as_u64());
    let result = digest(&(id, answer));
    let facts = json!([{"kind":"text","result_ref":result,"scope":local}]);
    budget["attempts"][id]["status"] = json!("completed");
    db.execute("UPDATE personal_inference SET status='completed',answer=?,finished_at_ms=6 WHERE task_id=?",[answer,id]).unwrap();
    db.execute("UPDATE tasks SET state='needs_review',revision=3,budget_json=?,evidence_json=?,result_ref=? WHERE task_id=?",
        params![budget.to_string(),facts.to_string(),result,id]).unwrap();
    if !accepted {
        return;
    }
    let decision = json!({"task_id":id,"acceptance_revision":1,"evaluation_revision":1,"outcome":"accepted",
        "checks":[{"criterion_id":"answer","kind":"human","passed":true}],"scope":local,"evaluated_at_ms":7,"evidence_digest":digest(&facts)});
    db.execute("UPDATE tasks SET state='completed',revision=4,outcome='accepted',evaluation_revision=1,evaluation_json=? WHERE task_id=?",
        params![decision.to_string(),id]).unwrap();
}
fn api_rounds(db: &mut Connection, id: &str, space: &str, sid: &str, permit: &str) {
    let authority =
        crate::local_tasks::authority::ExecutionAuthority::desktop("learn", OWNER).unwrap();
    let key = authority.key(OWNER, space, id, id, id).session(sid);
    authority.acquire(&key, 1, 0, None, || Ok(())).unwrap();
    let run = calls::Run {
        authority: &authority,
        owner: OWNER,
        space,
        session: sid,
        task: id,
        permit,
        preferences: &[],
        preference_digest: &memory::remote_binding(db, OWNER, space, sid).unwrap(),
    };
    for (round, name) in [(1, "text_stats"), (2, "calculate"), (3, "answer")] {
        run.claim(db, round, &digest(&round), 2).unwrap();
        let state = if round == 3 { "answer" } else { "tool" };
        run.returned(db, round, state, &json!({"input":4,"output":2,"total":6}))
            .unwrap();
        if round == 3 {
            break;
        }
        let args = if round == 1 {
            json!({"text":"私有参数"})
        } else {
            json!({"op":"add","a":2,"b":4})
        };
        let challenge = run
            .ask(
                db,
                round,
                &json!({"id":format!("call-{round}"),"name":name,"arguments":args}),
                OTHER,
                3,
            )
            .unwrap();
        run.decide(db, &challenge, true, 4).unwrap();
        run.complete(db, challenge, &json!({"result":round*3}), 5)
            .unwrap();
    }
    calls::close(db, OWNER, space, id).unwrap();
}

#[test]
fn reflection_receipts_do_not_train_preferences_or_become_skill_sources() {
    let profile = Profile::new();
    let mut db = profile.open();
    let space = project_id(OWNER);
    let sid = session(OWNER, &space);
    for n in 1..=2 {
        let id = format!("{n:032x}");
        inference(
            &mut db.db,
            &id,
            Some(json!({"reflection_fixture":"Centaurus · 复盘建议 v1\n下次请先标明时区"})),
            true,
        );
        let tx = db.db.transaction().unwrap();
        memory::record_review(&tx, OWNER, &space, &sid, &id).unwrap();
        tx.commit().unwrap();
        assert!(call(&mut db, json!({"op":"draft","task":id})).is_err());
    }
    let count: i64 = db
        .db
        .query_row(
            "SELECT count(*) FROM feedback_events WHERE event_type='memory.review'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
    assert!(memory::local(&db.db, OWNER, &space, &sid)
        .unwrap()
        .is_empty());
}

#[test]
fn api_recipe_preserves_approved_order_without_copying_private_text_or_grants() {
    let profile = Profile::new();
    let mut db = profile.open();
    let id = "0".repeat(32);
    inference(&mut db.db, &id, None, true);
    let request = json!({"op":"draft","task":id});
    let draft = call(&mut db, request.clone()).unwrap();
    let body = draft["body"].as_str().unwrap();
    assert!(body.find("统计范围").unwrap() < body.find("运算对象").unwrap());
    assert!(!body.contains("私有") && !body.contains("Claude") && !body.contains(&id));
    call(&mut db, cmd("approve", &draft)).unwrap();
    call(&mut db, cmd("load", &draft)).unwrap();
    assert_eq!(selected(&db).unwrap(), Some(draft.clone()));
    db.db
        .execute(
            "UPDATE personal_text SET grant_revision=2 WHERE task_id=?",
            [&id],
        )
        .unwrap();
    assert_eq!(selected(&db).unwrap(), None);
    assert!(call(&mut db, cmd("load", &draft)).is_err());
    assert!(call(&mut db, request).is_err());
    assert_eq!(
        call(&mut db, json!({"op":"search","query":""})).unwrap()["items"],
        json!([])
    );
}

#[test]
fn chatgpt_personal_answers_exclude_private_decisions_and_other_sessions() {
    let profile = Profile::new();
    let mut db = profile.open();
    let space = project_id(OWNER);
    let (answer, decision) = ("1".repeat(32), "2".repeat(32));
    inference(&mut db.db, &answer, Some(json!({})), true);
    inference(
        &mut db.db,
        &decision,
        Some(json!({"decision_for":answer})),
        true,
    );
    assert_eq!(
        call(&mut db, json!({"op":"draft","task":decision})),
        Err(DENIED)
    );
    db.write_session(
        serde_json::from_value(json!({"space":space,"id":OTHER,"generation":0,
        "goal":"","model":"auto","kind":"","sources":[]}))
        .unwrap(),
    )
    .unwrap();
    let req = json!({"op":"draft","task":answer});
    assert_eq!(
        db.learning(&space, OTHER, "learn", req.clone()),
        Err(DENIED)
    );
    let draft = call(&mut db, req.clone()).unwrap();
    assert!(!draft["body"].as_str().unwrap().contains("私有"));
    call(&mut db, cmd("approve", &draft)).unwrap();
    call(&mut db, cmd("load", &draft)).unwrap();
    db.db.execute("DELETE FROM model_access", []).unwrap();
    assert_eq!(selected(&db).unwrap(), None);
    assert_eq!(call(&mut db, req), Err(DENIED));
}

#[test]
fn an_accepted_planning_step_is_not_a_reviewed_team_candidate() {
    let profile = Profile::new();
    let mut db = profile.open();
    let root = "d".repeat(32);
    let space = project_id(OWNER);
    let sid = session(OWNER, &space);
    inference(
        &mut db.db,
        &root,
        Some(json!({"team":{"root":root,"step":1}})),
        true,
    );
    let tx = db.db.transaction().unwrap();
    memory::record_review(&tx, OWNER, &space, &sid, &root).unwrap();
    tx.commit().unwrap();
    assert_eq!(
        feedback(&mut db, Value::Null).unwrap()["suggestions"]["decisions"],
        json!([])
    );
    assert_eq!(
        feedback(
            &mut db,
            json!({"action":"correct","task":root,"text":"补充会议日期"})
        ),
        Err(DENIED)
    );
}

#[test]
fn team_feedback_rechecks_round_limit_candidate_and_all_grants() {
    for (repairs, late, allowed) in [(0, false, false), (2, true, false), (1, false, true)] {
        let profile = Profile::new();
        let mut db = profile.open();
        let root = "d".repeat(32);
        let space = project_id(OWNER);
        let sid = session(OWNER, &space);
        let brief = format!("规划\n{}", json!({"max_repairs":repairs,"text":"会议"}));
        let key = |n: u64| {
            if n == 1 {
                root.clone()
            } else {
                digest(&("chatgpt_team_v1", &root, n))[..32].to_owned()
            }
        };
        let mut previous = Value::Null;
        for n in 1..=5 {
            let id = key(n);
            let raw = if n == 1 {
                brief.as_str()
            } else {
                "私有目标"
            };
            let gate = (n == 3 || n == 5).then(|| {
                let turn = if late { 2 } else { n - 1 };
                let candidate = agent_proto::team_candidate_key(
                    &root,
                    &brief,
                    team_answer(Some(1)),
                    &key(turn),
                    team_answer(Some(turn)),
                );
                json!({"ok":true,"candidate":candidate})
            });
            let team = json!({"root":root,"step":n,"previous":previous,"gate":gate});
            inference(
                &mut db.db,
                &id,
                Some(json!({"team":team,"reflection_fixture":raw})),
                n == 4,
            );
            previous = json!(digest(&(&id, raw, team_answer(Some(n)), &team)));
        }
        let id = key(4);
        let tx = db.db.transaction().unwrap();
        memory::record_review(&tx, OWNER, &space, &sid, &id).unwrap();
        tx.commit().unwrap();
        let candidate = json!({"action":"correct","task":id,"text":"补充会议日期"});
        assert_eq!(feedback(&mut db, candidate.clone()).is_ok(), allowed);
        assert_eq!(
            call(&mut db, json!({"op":"draft","task":id})).is_ok(),
            allowed
        );
        db.db
            .execute(
                "UPDATE personal_text SET grant_revision=2 WHERE task_id=?",
                [key(2)],
            )
            .unwrap();
        assert_eq!(feedback(&mut db, candidate), Err(DENIED));
        assert_eq!(
            feedback(&mut db, Value::Null).unwrap()["suggestions"]["decisions"],
            json!([])
        );
    }
}

#[test]
fn team_load_needs_final_accepted_candidate_review_and_every_predecessor_grant() {
    let profile = Profile::new();
    let mut db = profile.open();
    let root = "3".repeat(32);
    let mut previous = Value::Null;
    let mut candidate = Value::Null;
    for step in 1..=5 {
        let id = if step == 1 {
            root.clone()
        } else {
            digest(&("chatgpt_team_v1", &root, step))[..32].to_owned()
        };
        let gate = (step == 3 || step == 5).then(|| json!({"ok":step==5}));
        let team = json!({"root":root,"step":step,"previous":previous,"gate":gate});
        inference(&mut db.db, &id, Some(json!({"team":team})), step == 4);
        let req = json!({"op":"draft","task":id});
        assert_eq!(call(&mut db, req.clone()), Err(DENIED));
        if step == 4 {
            candidate = req;
        }
        previous = json!(digest(&(&id, "私有目标", team_answer(Some(step)), &team)));
    }
    let draft = call(&mut db, candidate.clone()).unwrap();
    let body = draft["body"].as_str().unwrap();
    assert!(body.contains("验收条件") && body.contains("修订后") && !body.contains("私有"));
    call(&mut db, cmd("approve", &draft)).unwrap();
    call(&mut db, cmd("load", &draft)).unwrap();
    assert_eq!(selected(&db).unwrap(), Some(draft));
    db.db
        .execute(
            "UPDATE personal_text SET grant_revision=2 WHERE task_id=?",
            [root],
        )
        .unwrap();
    assert_eq!(selected(&db).unwrap(), None);
    assert_eq!(call(&mut db, candidate.clone()), Err(DENIED));

    // Local verification can pass while Astra requests a correction.
    let mut previous = Value::Null;
    let root = "4".repeat(32);
    for n in 1..=3 {
        let id = if n == 1 {
            root.clone()
        } else {
            digest(&("chatgpt_team_v1", &root, n))[..32].to_owned()
        };
        let gate = (n == 3).then(|| json!({"ok":true}));
        let team = json!({"root":root,"step":n,"previous":previous,"gate":gate});
        inference(&mut db.db, &id, Some(json!({"team":team})), n == 2);
        if n == 2 {
            candidate = json!({"op":"draft","task":id});
        }
        previous = json!(digest(&(&id, "私有目标", team_answer(Some(n)), &team)));
    }
    assert_eq!(call(&mut db, candidate), Err(DENIED));
}

#[test]
fn invalid_archive_never_overwrites_the_previous_version_or_reuses_a_consumed_grant() {
    let profile = Profile::new();
    let mut db = profile.open();
    let first = local(&mut db, 1, true);
    let old = call(&mut db, json!({"op":"draft","task":first})).unwrap();
    call(&mut db, cmd("approve", &old)).unwrap();
    call(&mut db, cmd("load", &old)).unwrap();
    let next = local(&mut db, 2, true);
    let draft = call(&mut db, json!({"op":"draft","task":next})).unwrap();
    let path = profile.file(&draft, true);
    fs::create_dir(path.parent().unwrap()).unwrap();
    fs::write(&path, "untrusted").unwrap();
    assert!(call(&mut db, cmd("approve", &draft)).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "untrusted");
    assert!(call(&mut db, cmd("approve", &draft)).is_err());
    drop(db);
    let db = profile.open();
    assert_eq!(selected(&db).unwrap(), Some(old));
    db.db
        .execute(
            "UPDATE skills SET quality_state='quarantined' WHERE state='active'",
            [],
        )
        .unwrap();
    assert_eq!(selected(&db).unwrap(), None);
}

#[test]
fn skill_prompt_is_separate_from_the_skill_and_only_valid_for_the_loaded_version() {
    let profile = Profile::new();
    let mut store = profile.open();
    let space = project_id(OWNER);
    let sid = session(OWNER, &space);
    let permit = cloud::permit(&store.db, OWNER, &space, &sid).unwrap();
    cloud::grant(&mut store.db, OWNER, &space, &sid, &permit).unwrap();
    let task = local(&mut store, 1, true);
    let draft = call(
        &mut store,
        json!({"op":"draft","task":task,"name":"内部差旅清单"}),
    )
    .unwrap();
    call(&mut store, cmd("approve", &draft)).unwrap();
    call(&mut store, cmd("load", &draft)).unwrap();
    let read = |db: &Store| memory::remote_projection(&db.db, OWNER, &space, &sid).unwrap();
    let mem = |db: &mut Store, v: Value| db.learning(&space, &sid, "memory", v);
    let save = |db: &mut Store, text: &str| {
        let ctx = mem(db, json!({"action":"context"}))?;
        mem(
            db,
            json!({"action":"draft_prompt","target":"skill","text":text,
          "source":ctx["prompts"]["skill"]["source"],"revision":ctx["revision"]}),
        )
    };
    let approve = |db: &mut Store, ctx: &Value| {
        mem(
            db,
            json!({"action":"approve_prompt","target":"skill","draft":ctx["prompts"]["skill"]["id"],
         "revision":ctx["revision"]}),
        )
    };
    assert!(read(&store).0.is_empty());
    assert_eq!(save(&mut store, "内部差旅清单"), Err("ERR_PROMPT_UNSAFE"));
    assert_eq!(
        save(&mut store, "私有材料；不可外发"),
        Err("ERR_PROMPT_UNSAFE")
    );
    let text = "按日期整理材料，再核对是否遗漏必填项";
    let saved = save(&mut store, text).unwrap();
    assert!(read(&store).0.is_empty());
    approve(&mut store, &saved).unwrap();
    let original = read(&store);
    assert_eq!(original.0, vec![format!("技能提示：{text}")]);
    assert!(!original.0[0].contains("私有"));
    let update = save(&mut store, "合并重复项并标明顺序").unwrap();
    assert!(read(&store).0.is_empty());
    approve(&mut store, &update).unwrap();
    assert!(read(&store).0[0].contains("合并重复"));
    call(&mut store, json!({"op":"unload"})).unwrap();
    call(&mut store, cmd("load", &draft)).unwrap();
    assert!(read(&store).0.is_empty());
    let pending = save(&mut store, text).unwrap();
    approve(&mut store, &pending).unwrap();
    assert_ne!(original.1, read(&store).1);
    let task = local(&mut store, 2, true);
    let next = call(
        &mut store,
        json!({"op":"draft","task":task,"name":"内部差旅清单"}),
    )
    .unwrap();
    assert!(read(&store).0.is_empty());
    assert_eq!(approve(&mut store, &pending), Err("ERR_REVISION_CONFLICT"));
    call(&mut store, cmd("approve", &next)).unwrap();
    assert!(read(&store).0.is_empty());
    call(&mut store, cmd("load", &next)).unwrap();
    assert!(read(&store).0.is_empty());
    let pending = save(&mut store, text).unwrap();
    approve(&mut store, &pending).unwrap();
    assert_eq!(read(&store).0, original.0);
    store
        .db
        .execute(
            "UPDATE skills SET quality_state='quarantined' WHERE state='active'",
            [],
        )
        .unwrap();
    assert!(read(&store).0.is_empty());
}

#[test]
fn ctsk11_method_receipts_bind_the_checked_output_and_order() {
    let profile = Profile::new();
    let mut s = profile.open();
    s.upgrade_test_v9().unwrap();
    s.upgrade_test_v10().unwrap();
    let space = project_id(OWNER);
    let mut skills = vec![];
    for (i, (name, check)) in [("逐项核对", "coverage"), ("顺序核对", "order")]
        .into_iter()
        .enumerate()
    {
        let task = local(&mut s, 700 + i, true);
        let draft = call(
            &mut s,
            json!({"op":"draft","task":task,"name":name,"checks":[check]}),
        )
        .unwrap();
        call(&mut s, cmd("approve", &draft)).unwrap();
        skills.push(
            json!({"slug":draft["slug"],"version":draft["version"],"digest":draft["digest"]}),
        );
    }
    s.upgrade_test_v11().unwrap();
    let first = local(&mut s, 720, true);
    let candidate = call(
        &mut s,
        json!({"op":"draft","task":first,"name":"逐项核对","checks":["order"]}),
    )
    .unwrap();
    assert_eq!(candidate["previous"]["digest"], skills[0]["digest"]);
    assert_eq!(candidate["previous"]["version"], 1);
    assert_ne!(candidate["previous"]["body"], candidate["body"]);
    call(&mut s, cmd("cancel", &candidate)).unwrap();
    s.bind_authority(
        crate::local_tasks::authority::ExecutionAuthority::desktop(&digest(&"bot-fixture"), OWNER)
            .unwrap(),
    );
    let bot = bots::call(
        &mut s,
        None,
        json!({"action":"bot.create","label":"清单助理"}),
    )["bot_id"]
        .clone();
    let draft = bots::call(
        &mut s,
        None,
        json!({"action":"bot.revision.save","bot_id":bot,
        "expected":0,"base_version":0,"role":"整理清单","instructions":"保留顺序。",
        "deliverable":"清单","requirements":["不添加项目"]}),
    )["target_id"]
        .clone();
    let q = json!({"action":"bot.trial","bot_id":bot,"draft_id":draft,"draft_rev":1,"expected":0,
        "sample":"核对库存；整理物料；核对库存","skills":skills});
    let ctx = s.bot_caller(Some(space.clone()), true).unwrap();
    assert_eq!(
        s.bot_prepare(&ctx, OTHER, &q, 1_890_000_000_000).err(),
        Some(DENIED)
    );
    let live = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    s.enable_learning_recall(live.clone()).unwrap();
    let other = bots::call(
        &mut s,
        None,
        json!({"action":"bot.create","label":"复核助理"}),
    )["bot_id"]
        .clone();
    let catalog = |s: &Store, who: &Value| {
        s.learning_read(
            &ctx,
            &json!({"action":"learning.list","domain":"project","recipient":who}),
        )
        .unwrap()
    };
    let plan = |s: &Store, index: usize, who: &Value, usage: &str| {
        let spec = &skills[index];
        let mut req = json!({"action":"learning.propose","domain":"project","expected":0,"kind":"method",
             "method":{"kind":"skill","id":spec["slug"],"version":spec["version"],"digest":spec["digest"]},"usage":usage});
        if !who.is_null() {
            req["recipient"] = who.clone();
        }
        let key = crate::local_tasks::authority::nonce().unwrap();
        s.learning_prepare(&ctx, &key[..32], &req, 1_890_000_000_000)
    };
    let commit = |s: &mut Store, i: bots::Intent| {
        s.learning_commit(&ctx, i, &digest(&"proof"), 1_890_000_000_001)
    };
    assert_eq!(catalog(&s, &bot)["methods"].as_array().unwrap().len(), 2);
    let tail = s
        .learning_read(
            &ctx,
            &json!({"action":"learning.list","domain":"project","recipient":bot,"page":1}),
        )
        .unwrap();
    assert_eq!(tail["methods"].as_array().unwrap().len(), 1);
    assert!(tail.get("next").is_none());
    for (i, spec) in skills.iter().enumerate() {
        assert!(plan(&s, i, &bot, "shared").is_err());
        call(&mut s, cmd("load", spec)).unwrap();
        local(&mut s, 730 + i * 3, true);
        local_goal(&mut s, 731 + i * 3, true, "改名；同一结构");
        assert!(plan(&s, i, &bot, "shared").is_err());
        local_goal(&mut s, 732 + i * 3, true, "清点；清点；送达");
        call(&mut s, json!({"op":"unload"})).unwrap();
    }
    assert!(plan(&s, 0, &bot, "shared").is_ok());
    let stale = plan(&s, 0, &other, "shared").unwrap();
    for (index, usage) in ["private", "shared"].into_iter().enumerate() {
        let intent = plan(&s, index, &bot, usage).unwrap();
        commit(&mut s, intent).unwrap();
    }
    assert!(commit(&mut s, stale).is_err());
    let picker = catalog(&s, &other);
    assert_eq!(picker["methods"].as_array().unwrap().len(), 1);
    assert_eq!(picker["methods"][0]["granted"], false);
    assert_eq!(picker["methods"][0]["scope"], "shared");
    assert!(valid_id(
        picker["methods"][0]["source_task"].as_str().unwrap()
    ));
    assert!(call(&mut s, cmd("load", &skills[0])).is_err());
    let another = plan(&s, 1, &other, "shared").unwrap();
    commit(&mut s, another).unwrap();
    assert_eq!(catalog(&s, &other)["methods"][0]["granted"], true);
    let remove = plan(&s, 1, &other, "remove").unwrap();
    commit(&mut s, remove).unwrap();
    assert!(plan(&s, 1, &other, "shared").is_err());
    assert_eq!(catalog(&s, &other)["methods"][0]["disabled"], true);
    assert!(catalog(&s, &other)["methods"][0]
        .get("source_task")
        .is_none());
    let trial = bots::call(&mut s, Some(&space), q)["target_id"].clone();
    let detail = json!({"action":"bot.binding.get","bot_id":bot});
    let row = s.bot_read(&ctx, &detail).unwrap();
    assert_eq!(
        row["trials"][0]["method_digests"],
        json!([skills[0]["digest"], skills[1]["digest"]])
    );
    live.store(false, std::sync::atomic::Ordering::Release);
    assert!(s.bot_read(&ctx, &detail).unwrap()["trials"][0]
        .get("method_digests")
        .is_none());
    live.store(true, std::sync::atomic::Ordering::Release);
    bots::call(
        &mut s,
        None,
        json!({"action":"bot.revision.publish","bot_id":bot,
        "space":space,"trial_id":trial,"expected":0}),
    );
    bots::call(
        &mut s,
        Some(&space),
        bots::enable(bot.as_str().unwrap(), trial.as_str().unwrap(), 1, 0),
    );
    let sid = "dddddddddddddddddddddddddddddddd";
    let goal = "核实库存；整理物料";
    let generation = s
        .write_session(
            serde_json::from_value(json!({"space":space,"id":sid,
        "generation":0,"goal":goal,"model":"auto","kind":"","sources":[],"message":null}))
            .unwrap(),
        )
        .unwrap();
    bots::call(
        &mut s,
        Some(&space),
        json!({"action":"assignment.request","session":sid,
        "bot_id":bot,"generation":generation,"version":1,"expected":1,"goal":goal}),
    );
    s.workers.join().unwrap();
    let task: String =
        s.db.query_row("SELECT task_id FROM assignment", [], |r| r.get(0))
            .unwrap();
    let entry = lifecycle::detail(&s.db, OWNER, &space, &task).unwrap();
    assert_eq!(entry["state"], "completed", "{entry}");
    assert_eq!(
        s.db.query_row("SELECT count(*) FROM method_use_eligible", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert!(s.files().unwrap().to_string().contains(&task));
    s.review(
        &space,
        &task,
        entry["revision"].as_i64().unwrap(),
        entry["hash"].as_str().unwrap(),
        true,
    )
    .unwrap();

    for (index, spec) in skills.iter().enumerate() {
        let use_id: String =
            s.db.query_row(
                "SELECT u.use_id FROM method_use_eligible u
           JOIN assignment_method m USING(owner_id,space_id,assignment_id,ordinal)
           WHERE u.task_id=? AND m.object_id=?",
                params![task, spec["slug"].as_str()],
                |r| r.get(0),
            )
            .unwrap();
        for mut req in [
            json!({"domain":"project"}),
            json!({"domain":"session","session":sid}),
            json!({"domain":"bot","bot_id":bot}),
        ] {
            req["action"] = json!("learning.preview");
            req["task"] = json!(task);
            req["use_id"] = json!(use_id);
            let result = s.learning_read(&ctx, &req);
            req["action"] = json!("learning.propose");
            req["expected"] = json!(0);
            let prepare = s.learning_prepare(&ctx, OTHER, &req, 1_890_000_000_000);
            if index == 0 && req["domain"] != "bot" {
                assert_eq!(result, Err(DENIED));
                assert_eq!(prepare.err(), Some(DENIED));
            } else {
                assert_eq!(result.unwrap()["kind"], "method");
                prepare.unwrap();
            }
        }
    }
    let record = catalog(&s, &bot);
    assert_eq!(record["history"].as_array().unwrap().len(), 2);
    assert_eq!(record["history"][0]["digest"], skills[0]["digest"]);
    assert_eq!(record["history"][1]["digest"], skills[1]["digest"]);
    // The private check cannot be repackaged as a public workflow.
    assert!(call(&mut s, json!({"op":"draft","task":task,"name":"禁止提升"})).is_err());
    let next = call(
        &mut s,
        json!({"op":"draft","task":first,"name":"顺序核对","checks":["coverage"]}),
    )
    .unwrap();
    assert_eq!(next["previous"]["digest"], skills[1]["digest"]);
    call(&mut s, cmd("approve", &next)).unwrap();
    let archived = catalog(&s, &bot);
    let retired = archived["methods"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["digest"] == skills[1]["digest"])
        .unwrap();
    assert_eq!(retired["retired"], true);
    assert_eq!(retired["body"], "");
    assert_eq!(s.bot_read(&ctx, &detail).unwrap()["available"], false);
    let history = s
        .learning_read(
            &ctx,
            &json!({"action":"learning.list","domain":"project","recipient":bot,"page":4}),
        )
        .unwrap();
    assert_eq!(history["methods"], json!([]));
    assert_eq!(history["history"].as_array().unwrap().len(), 2);
    assert_eq!(history["history"][1]["digest"], skills[1]["digest"]);
    assert_eq!(history["history"][1]["retired"], true);
    let disable = plan(&s, 1, &Value::Null, "disable").unwrap();
    commit(&mut s, disable).unwrap();
    assert_eq!(s.bot_read(&ctx, &detail).unwrap()["available"], false);
    assert!(catalog(&s, &bot)["history"].as_array().unwrap().is_empty());
    // Simulate loss of the inline receipt while preserving the result and
    // correct plaintext digest. This must not downgrade to an ordinary task.
    let tx = s.db.unchecked_transaction().unwrap();
    let artifact: String = tx
        .query_row(
            "SELECT deliverable_id FROM deliverables WHERE task_id=?",
            [&task],
            |r| r.get(0),
        )
        .unwrap();
    let keys = std::collections::BTreeSet::from([(space.clone(), artifact.clone(), 1)]);
    let batch = || {
        outcomes::batch::read(&tx, OWNER, &keys, &Default::default(), &Default::default()).unwrap()
    };
    assert!(outcomes::read(&tx, OWNER, &space, &artifact, 1).is_ok());
    assert_eq!(batch().len(), 1);
    // Ordinary updates cannot change a terminal journal. Restore the
    // exact trigger before testing reads so only the missing proof differs.
    let guard: String = tx
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type='trigger' AND name='journal_terminal'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    tx.execute_batch("DROP TRIGGER journal_terminal").unwrap();
    assert_eq!(
        tx.execute(
            "UPDATE tool_journal SET result_ref=json_extract(result_json,'$.output_ref'),
             result_hash=json_extract(result_json,'$.output_hash'), result_json=NULL
         WHERE task_id=? AND state='completed'",
            [&task],
        )
        .unwrap(),
        1
    );
    tx.execute_batch(&guard).unwrap();
    ctsk11::verify_schema11(&tx).unwrap();
    assert_eq!(lifecycle::detail(&tx, OWNER, &space, &task), Err(DENIED));
    assert_eq!(
        outcomes::read(&tx, OWNER, &space, &artifact, 1),
        Err(DENIED)
    );
    assert!(batch().is_empty());
    tx.rollback().unwrap();
}
