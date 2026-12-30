use super::*;

mod combined;
mod layers;

#[test]
fn learning_invalid_domain_is_rejected() {
    for request in [
        json!({"action":"learning.list","domain":"project"}),
        json!({"action":"learning.list","domain":"project","recipient":"a".repeat(32),"page":-1}),
        json!({"action":"memory.list","domain":"project","page":0}),
        json!({"action":"memory.list","domain":"session"}),
        json!({"action":"memory.list","domain":"personal","bot_id":"x"}),
        json!({"action":"learning.propose","domain":"personal","task":"a".repeat(32),"expected":0}),
    ] {
        assert!(Request::parse(&request).is_err());
    }
}

#[test]
fn reject_private_references_in_handoff_edits() {
    for s in [
        r#"{"role":"API_KEY:example"}"#,
        r#"D:\test\file"#,
        "/home/person/note",
        "密钥：示例",
        "sk-example",
        "token = example",
        "会话 /tmp/file",
        "%2Ftmp",
        "\\\\a\\b",
        "a".repeat(32).as_str(),
    ] {
        assert!(!write::safe_handoff(s), "{s}");
    }
    for s in [
        "输入/输出",
        "处理例外\n不得自动确认",
        r#"{"role":"审阅","methods":[],"format":"centaurus.role.v1"}"#,
    ] {
        assert!(write::safe_handoff(s));
    }
}

use crate::local_tasks::store::checklist::tests::Managed;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
const O: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const NOW: i64 = 1_890_000_000_000;
fn open(dir: &Managed, create: bool) -> (Store, Caller) {
    let mut db = if create {
        Store::open(&dir.0, O, true)
    } else {
        Store::existing(&dir.0, O, crate::local_tasks::test_executors())
    }
    .unwrap();
    if create {
        db.upgrade_test_v9().unwrap();
        db.upgrade_test_v10().unwrap();
        db.upgrade_test_v11().unwrap();
    }
    db.bind_authority(ExecutionAuthority::desktop(&digest(&"learning.fixture"), O).unwrap());
    let c = db.bot_caller(Some(project_id(O)), true).unwrap();
    (db, c)
}
#[track_caller]
fn prepare(db: &Store, c: &Caller, r: Value) -> Intent {
    db.learning_prepare(c, &nonce().unwrap()[..32], &r, NOW)
        .unwrap()
}
#[track_caller]
fn save(db: &mut Store, c: &Caller, r: Value) -> Value {
    let i = prepare(db, c, r);
    db.learning_commit(c, i, &nonce().unwrap(), NOW).unwrap()
}
fn list(db: &Store, c: &Caller) -> Value {
    db.learning_read(c, &json!({"action":"memory.list","domain":"project"}))
        .unwrap()["items"]
        .clone()
}

#[test]
fn memory_list_rechecks_each_dependency_after_revoke() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    db.enable_learning_recall(Arc::new(AtomicBool::new(true)))
        .unwrap();
    let row = local(&mut db, 17);
    let source = save(
        &mut db,
        &c,
        json!({"action":"learning.propose","domain":"project",
        "task":row["artifacts"][0]["task"],"expected":0}),
    );
    save(
        &mut db,
        &c,
        json!({"action":"memory.correct","domain":"project","expected":0,
        "source":source["target"],"source_rev":1,"content":"仅依赖该成果","usage":"detail"}),
    );
    let other = save(
        &mut db,
        &c,
        json!({"action":"memory.correct","domain":"project",
        "expected":0,"content":"独立的笔记"}),
    );
    assert_eq!(list(&db, &c).as_array().unwrap().len(), 3);
    save(
        &mut db,
        &c,
        json!({"action":"learning.withdraw","domain":"project",
        "expected":1,"target":source["target"]}),
    );
    let visible = list(&db, &c);
    assert_eq!(visible.as_array().unwrap().len(), 1);
    assert_eq!(visible[0]["target"], other["target"]);
}

#[test]
fn directory_members_share_only_explicit_read_and_adoption() {
    let dir = Managed::new();
    let (mut s, c) = open(&dir, true);
    let p = c.project();
    let r = gateway::tests::example(&mut s, p);
    let recall = Arc::new(AtomicBool::new(true));
    s.enable_learning_recall(recall.clone()).unwrap();
    let home = session(O, p);
    let project = local(&mut s, 92);
    let specific = local(&mut s, 93);
    let own = s
        .learning(
            p,
            &home,
            "learn",
            json!({"op":"draft","task":project["artifacts"][0]["task"],
        "name":"首席专属核对","checks":["coverage"]}),
        )
        .unwrap();
    let private = json!({"slug":own["slug"],"version":own["version"],"digest":own["digest"]});
    let mut approve = private.clone();
    approve["op"] = json!("approve");
    s.learning(p, &home, "learn", approve).unwrap();
    let mut preferences = vec![];
    for (source, scope) in [
        (project, json!({"domain":"project"})),
        (specific, json!({"domain":"session","session":home})),
    ] {
        let mut proposal = scope.clone();
        proposal["action"] = json!("learning.propose");
        proposal["task"] = source["artifacts"][0]["task"].clone();
        proposal["expected"] = json!(0);
        let attribution = save(&mut s, &c, proposal);
        let mut detail = scope;
        detail["action"] = json!("memory.correct");
        detail["content"] = json!("补充核对依据");
        detail["usage"] = json!("detail");
        detail["expected"] = json!(0);
        detail["source"] = attribution["target"].clone();
        detail["source_rev"] = json!(1);
        preferences.push(save(&mut s, &c, detail)["target"].clone());
    }
    let note = "仅在普通会话中列出适用范围";
    let state = s
        .learning(p, &home, "memory", json!({"action":"context"}))
        .unwrap();
    s.learning(
        p,
        &home,
        "memory",
        json!({"action":"note","text":note,"revision":state["revision"]}),
    )
    .unwrap();
    let h = digest(&r);
    let skill = json!({"slug":r["key"],"version":r["version"],"digest":h});
    let reference = json!({"kind":"directory","id":r["key"],"version":r["version"],"digest":h});
    let mut members = vec![];
    let mut original = vec![];
    let mut published = None;
    for (i, label) in ["AI Chief", "技术架构师", "未绑定成员"].iter().enumerate() {
        let bot =
            call(&mut s, None, json!({"action":"bot.create","label":label}))["bot_id"].clone();
        members.push(bot.clone());
        let draft=call(&mut s,None,json!({"action":"bot.revision.save","bot_id":bot,"expected":0,
            "base_version":0,"role":"核对范围","instructions":"整理范围和验收清单","deliverable":"交付清单",
            "requirements":["检查适用性"]}))["target_id"].clone();
        let mut request = json!({"action":"bot.trial","bot_id":bot,"draft_id":draft,"draft_rev":1,"expected":0,
            "sample":"核对目标；复核范围","skills":[skill]});
        assert!(s
            .bot_prepare(&c, &nonce().unwrap()[..32], &request, NOW)
            .is_err());
        let q = json!({"action":"learning.list","domain":"project","recipient":bot});
        let picker = s.learning_read(&c, &q).unwrap();
        let choices = picker["methods"].as_array().unwrap();
        let shared = choices.iter().find(|m| m["digest"] == h).unwrap();
        assert_eq!(shared["granted"], false, "{picker}");
        assert_eq!(shared["version"], "1.0.0");
        if i == 0 {
            save(
                &mut s,
                &c,
                json!({"action":"learning.propose","kind":"method","domain":"project",
                "method":{"kind":"skill","id":own["slug"],"version":own["version"],"digest":own["digest"]},
                "expected":0,"usage":"private","recipient":bot}),
            );
            request["skills"] = json!([skill, private]);
        } else {
            assert!(!choices.iter().any(|m| m["digest"] == own["digest"]));
            let mut foreign = request.clone();
            foreign["skills"] = json!([private]);
            assert!(s
                .bot_prepare(&c, &nonce().unwrap()[..32], &foreign, NOW)
                .is_err());
            if i == 2 {
                assert_eq!(picker["history"], json!([]));
                assert!(live_config(&s.db, O, p, bot.as_str().unwrap()).is_err());
                continue;
            }
        }
        save(
            &mut s,
            &c,
            json!({"action":"learning.propose","domain":"project","expected":0,
            "kind":"method","method":reference,"usage":"shared","recipient":bot}),
        );
        let trial = call(&mut s, Some(p), request)["target_id"].clone();
        call(
            &mut s,
            None,
            json!({"action":"bot.revision.publish","bot_id":bot,
             "space":p,"trial_id":trial,"expected":0}),
        );
        let enabled = call(
            &mut s,
            Some(p),
            enable(bot.as_str().unwrap(), trial.as_str().unwrap(), 1, 0),
        );
        assert_eq!(enabled["binding"]["phase"], "verified");
        let detail = s
            .bot_read(&c, &json!({"action":"bot.binding.get","bot_id":bot}))
            .unwrap();
        assert_eq!(detail["skills"][0]["checks"], json!([]));
        assert_eq!(
            detail["skills"].as_array().unwrap().len(),
            if i == 0 { 2 } else { 1 }
        );
        assert_eq!(detail["skills"][0]["version"], "1.0.0");
        assert!(detail["skills"][0]["body"]
            .as_str()
            .unwrap()
            .contains("范围"));
        let (sid, previous) = if i == 0 {
            (format!("{:032x}", i + 210), 0)
        } else {
            (home.clone(), sessions::head(&s.db, O, p, &home).unwrap().0)
        };
        let goal = "核实首版目标；检查交付范围；列出验收条件";
        let generation = s
            .write_session(
                serde_json::from_value(json!({"space":p,"id":sid,"generation":previous,
             "goal":goal,"model":"auto","kind":"","sources":[],"message":null}))
                .unwrap(),
            )
            .unwrap();
        let mut job = json!({"action":"assignment.request","session":sid,"bot_id":bot,
             "generation":generation,"version":1,"expected":1,"goal":goal,"adopt":[digest(&"wrong")]});
        assert!(s
            .bot_prepare(&c, &nonce().unwrap()[..32], &job, NOW)
            .is_err());
        job["adopt"] = if i == 1 { json!([h]) } else { json!([]) };
        let (labels, learning) = memory::local_turn(&s.db, O, p, &sid, true).unwrap();
        assert_eq!(learning, Some(digest(&(&preferences[i], 1))));
        assert_eq!(labels.iter().any(|s| s == note), i == 1);
        let preview = s
            .bot_prepare(&c, &nonce().unwrap()[..32], &job, NOW)
            .unwrap();
        assert!(preview.disclosure["route"].get("turn").is_none());
        assert!(!preview.disclosure.to_string().contains(note));
        call(&mut s, Some(p), job);
        s.workers.join().unwrap();
        let task: String =
            s.db.query_row(
                "SELECT task_id FROM assignment WHERE bot_id=?",
                [bot.as_str().unwrap()],
                |row| row.get(0),
            )
            .unwrap();
        let row = s.detail(p, &task).unwrap();
        assert_eq!(row["state"], "completed", "{row}");
        assert!(row["routing"].get("turn").is_none());
        s.review(
            p,
            &task,
            row["revision"].as_i64().unwrap(),
            row["hash"].as_str().unwrap(),
            true,
        )
        .unwrap();
        let history = s.learning_read(&c, &q).unwrap();
        assert_eq!(history["history"][0]["version"], "1.0.0");
        assert_eq!(history["history"][0]["digest"], h);
        if i == 0 {
            assert_eq!(history["history"][1]["action"], "check");
            assert_eq!(history["history"][1]["digest"], own["digest"]);
        }
        original.push((task.clone(), row["hash"].clone()));
        assert_eq!(
            history["history"][0]["action"],
            if i == 1 { "adopt" } else { "view" },
            "{history}"
        );
        let credit = s.learning_read(
            &c,
            &json!({"action":"learning.preview","domain":"bot","bot_id":bot,
           "task":task,"use_id":history["history"][0]["use_id"]}),
        );
        assert_eq!(credit.is_ok(), i == 1, "{credit:?}");
        if i == 1 {
            save(
                &mut s,
                &c,
                json!({"action":"memory.revoke","domain":"session","session":sid,
                    "target":preferences[i],"expected":1}),
            );
            s.learning_read(
                &c,
                &json!({"action":"learning.preview","domain":"bot","bot_id":bot,
                    "task":task,"use_id":history["history"][0]["use_id"]}),
            )
            .unwrap();
        }
        let derivative = s.learning(
            p,
            &sid,
            "learn",
            json!({"op":"draft","task":task,"name":"范围确认","checks":["coverage"]}),
        );
        assert_eq!(derivative.is_ok(), i == 1, "{derivative:?}");
        if let Ok(candidate) = derivative {
            let mut key = json!({"op":"approve","slug":candidate["slug"],"version":candidate["version"],"digest":candidate["digest"]});
            learn::tests::recover_directory_publication(&mut s, p, &sid, &candidate);
            key["op"] = json!("method");
            s.learning(p, &sid, "learn", key.clone()).unwrap();
            let mut load = key.clone();
            load["op"] = json!("load");
            s.learning(p, &sid, "learn", load).unwrap();
            // Exercise the ordinary preview, admission, advance, unit claim
            // and settlement paths using a skill derived from DIR3 evidence.
            let ordinary = local(&mut s, 94);
            assert_eq!(
                ordinary["routing"]["turn"]["skill"]["digest"],
                key["digest"]
            );
            recall.store(false, Ordering::Release);
            assert!(learn::loaded(&s.db, O, p, &sid).unwrap().is_none());
            recall.store(true, Ordering::Release);
            assert!(learn::loaded(&s.db, O, p, &sid).unwrap().is_some());
            save(
                &mut s,
                &c,
                json!({"action":"memory.revoke","domain":"project",
                    "target":preferences[0],"expected":1}),
            );
            check_directory_evidence(&mut s, p, &key, &recall);
            published = Some((sid, key));
        }
    }
    save(
        &mut s,
        &c,
        json!({"action":"learning.propose","domain":"project","expected":0,
        "kind":"method","method":reference,"usage":"remove","recipient":members[0]}),
    );
    let live = |s: &Store, i: usize| {
        let _resources = gateway::prefetch(&s.db, O, p).unwrap();
        live_config(&s.db, O, p, members[i].as_str().unwrap()).is_ok()
    };
    assert!(!live(&s, 0));
    assert!(live(&s, 1));
    assert!(!live(&s, 2));
    save(
        &mut s,
        &c,
        json!({"action":"learning.propose","domain":"project","expected":0,
        "kind":"method","method":reference,"usage":"disable"}),
    );
    assert!(!live(&s, 0) && !live(&s, 1) && !live(&s, 2));
    for (task, hash) in &original {
        let old = s.detail(p, task).unwrap();
        assert_eq!(old["hash"], *hash);
        assert_eq!(old["outcome"], "accepted");
        let actual: String =
            s.db.query_row(
                "SELECT method_version FROM assignment_method
            JOIN assignment USING(owner_id,space_id,assignment_id)
            WHERE task_id=? AND assignment_method.kind='directory' AND digest=?",
                params![task, h],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(actual, "1.0.0");
    }
    let rev = s
        .directory_gateway(p, &json!({"action":"state"}), NOW)
        .unwrap()["revision"]
        .clone();
    s.directory_gateway(p,&json!({"action":"switch","on":false,"revision":rev,"operation":nonce().unwrap()[..32].to_owned()}),NOW).unwrap();
    assert!(!live(&s, 1));
    // Neither member's completed checklist becomes an ordinary conversation
    // after its method has been revoked or the directory is offline.
    let term = "核实首版目标";
    let messages = s
        .learning_read(
            &c,
            &json!({
                "action":"history.list","domain":"project","query":term
            }),
        )
        .unwrap();
    assert_eq!(messages["items"], json!([]));
    let reader = s
        .checklist_readers()
        .unwrap()
        .open(s.authority.as_ref().unwrap())
        .unwrap();
    let query = serde_json::from_value(json!({
        "project_ref":p,"mode":"search","query":term,"limit":20
    }))
    .unwrap();
    let results = checklist::history::History::default()
        .find(&reader, query)
        .unwrap();
    assert_eq!(results["items"], json!([]));
    let (sid, key) = published.unwrap();
    assert!(s.learning(p, &sid, "learn", key).is_err());
    assert_eq!(
        s.learning_read(
            &c,
            &json!({"action":"learning.list","domain":"project","recipient":members[1]})
        )
        .unwrap(),
        json!({"methods":[],"history":[]})
    );
}

#[test]
fn handoffs_are_revisable_source_bound_and_never_dispatch() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    let task = local(&mut db, 47);
    let a = &task["artifacts"][0];
    let root = save(
        &mut db,
        &c,
        json!({"action":"learning.propose","domain":"project","task":a["task"],"expected":0}),
    );
    let counts = |db: &Store| {
        db.db.query_row("SELECT json_array((SELECT count(*) FROM tasks),
        (SELECT count(*) FROM bot_profile),(SELECT count(*) FROM bot_binding),(SELECT count(*) FROM approvals),
        (SELECT count(*) FROM assignment),(SELECT count(*) FROM tool_journal),(SELECT count(*) FROM skills))",
        [],|r|r.get::<_,String>(0)).unwrap()
    };
    let before = counts(&db);
    let mut held = None;
    for kind in ["new_member", "routine", "role"] {
        let mut req = json!({"action":"learning.propose","domain":"project","kind":kind,"content":"检查交付","expected":0});
        if kind != "role" {
            assert!(Request::parse(&req).is_err());
            req["source"] = root["target"].clone();
            req["source_rev"] = json!(1);
        }
        let first = save(&mut db, &c, req.clone());
        req["expected"] = json!(1);
        req["target"] = first["target"].clone();
        req["content"] = json!("检查交付与例外");
        let stale = prepare(&db, &c, req.clone());
        save(&mut db, &c, req.clone());
        assert_eq!(
            db.learning_commit(&c, stale, &nonce().unwrap(), NOW),
            Err(STALE)
        );
        let items = list(&db, &c);
        let item = items
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["target"] == req["target"])
            .unwrap();
        assert_eq!(item["kind"], kind);
        assert_eq!(item["source"], req["source"]);
        assert_eq!(item["source_rev"], req["source_rev"]);
        assert_eq!(item["revision"], 2);
        if kind == "role" {
            save(
                &mut db,
                &c,
                json!({"action":"learning.withdraw","domain":"project","target":req["target"],"expected":2}),
            );
        } else {
            req["expected"] = json!(2);
            held = Some(prepare(&db, &c, req));
        }
    }
    assert_eq!(counts(&db), before);
    assert_eq!(list(&db, &c).as_array().unwrap().len(), 3);
    save(
        &mut db,
        &c,
        json!({"action":"learning.withdraw","domain":"project","target":root["target"],"expected":1}),
    );
    assert!(db
        .learning_commit(&c, held.unwrap(), &nonce().unwrap(), NOW)
        .is_err());
    assert_eq!(list(&db, &c), json!([]));
    drop(db);
    let (db, c) = open(&dir, false);
    assert_eq!(list(&db, &c), json!([]));
    assert_eq!(counts(&db), before);
}
// Use a fresh session so every preference vote depends on the published
// directory-derived skill, with no learned project inputs or unrelated roots.
fn check_directory_evidence(s: &mut Store, p: &str, key: &Value, recall: &AtomicBool) {
    let sid = format!("{:032x}", 314);
    s.write_session(
        serde_json::from_value(json!({"space":p,"id":sid,
        "generation":0,"goal":"草稿","model":"auto","kind":"","sources":[],"message":null}))
        .unwrap(),
    )
    .unwrap();
    let permit = cloud::permit(&s.db, O, p, &sid).unwrap();
    cloud::grant(&mut s.db, O, p, &sid, &permit).unwrap();
    let mut load = key.clone();
    load["op"] = json!("load");
    s.learning(p, &sid, "learn", load).unwrap();
    for n in 95..97 {
        let done = local_review(s, n, &sid, true);
        assert_eq!(done["routing"]["turn"]["skill"]["digest"], key["digest"]);
        assert!(done["routing"]["turn"]["learning"].is_null());
    }
    let mem = |s: &mut Store, query| s.learning(p, &sid, "memory", query).unwrap();
    let ctx = |s: &mut Store| mem(s, json!({"action":"context"}));
    let before = ctx(s);
    assert_eq!(before["items"][0]["count"], 2);
    let active = mem(
        s,
        json!({"action":"adopt_reference","id":before["items"][0]["id"],
        "revision":before["revision"]}),
    );
    assert_eq!(active["local"].as_array().unwrap().len(), 1);
    local_review(s, 97, &sid, false);
    // Check the write made by review itself, before a context read can
    // refresh it. Skipping the write on a missing snapshot also fails here.
    let count = |db: &Connection| {
        db.query_row(
            "SELECT json_array_length(body_json,'$.refs') FROM session_summaries
         WHERE owner_id=? AND space_id=? AND session_id=? AND invalidated_at_ms IS NULL",
            [O, p, &sid],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };
    assert_eq!(count(&s.db), 3);
    let after = ctx(s);
    assert_eq!(after["local"], active["local"], "{after}");
    // Repeat on an independent personal connection, using the same accepted
    // sources and the typed subscription receipt used by the ledger.
    let path = std::path::PathBuf::from(s.db.path().unwrap());
    let hooks = s.reader_bindings();
    let mut personal = cloud::connection(&path, O).unwrap();
    let binding = cloud::Binding {
        owner: O,
        profile: &"b".repeat(32),
        init: "fixture",
        file: &ctsk11::writer(&personal).unwrap(),
        old: None,
    };
    binding.migrate(&mut personal, None).unwrap();
    hooks.bind(&personal).unwrap();
    let task = format!("{:032x}", 98);
    learn::tests::inference_in_session(&mut personal, &sid, &task, Some(json!({})), true);
    {
        let _guard = memory::prepare_evidence(&personal, O, p).unwrap();
        let tx = personal
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        memory::record_review(&tx, O, p, &sid, &task).unwrap();
        tx.commit().unwrap();
    }
    assert_eq!(count(&personal), 4);
    let after = ctx(s);
    assert_eq!(after["local"], active["local"]);
    let text = "按日期整理材料，再核对是否遗漏必填项";
    let draft = mem(
        s,
        json!({"action":"draft_prompt","target":"skill","text":text,
        "source":after["prompts"]["skill"]["source"],"revision":after["revision"]}),
    );
    mem(
        s,
        json!({"action":"approve_prompt","target":"skill","draft":draft["prompts"]["skill"]["id"],
        "revision":draft["revision"]}),
    );
    let read = |db: &Connection| memory::remote_projection(db, O, p, &sid).unwrap();
    let authorized = read(&s.db);
    assert_eq!(authorized.0, vec![format!("技能提示：{text}")]);
    let projected = || {
        binding
            .method_snapshot(&path, p, Some(&hooks), |tx| {
                assert!(tx
                    .query_row("SELECT ctsk11_writer()", [], |r| r.get::<_, i64>(0))
                    .is_err());
                Ok(read(tx))
            })
            .unwrap()
    };
    assert_eq!(read(&personal), authorized);
    assert_eq!(projected(), authorized);
    recall.store(false, Ordering::Release);
    assert!(projected().0.is_empty());
    assert!(ctx(s)["local"].as_array().unwrap().is_empty());
    assert_eq!(count(&personal), 4);
    recall.store(true, Ordering::Release);
    assert_eq!(projected(), authorized);
    assert_eq!(ctx(s)["local"], active["local"]);
}

fn local(db: &mut Store, n: i64) -> Value {
    local_review(db, n, &session(O, &project_id(O)), true)
}

fn local_review(db: &mut Store, n: i64, sid: &str, accept: bool) -> Value {
    let space = project_id(O);
    let id = format!("{n:032x}");
    let generation = sessions::head(&db.db, O, &space, sid).unwrap().0;
    let goal = "准备独立复核清单";
    let next=db.write_session(serde_json::from_value(json!({"space":space,"id":sid,"generation":generation,
        "goal":"","model":"auto","kind":"","sources":[],"message":{"goal":goal,"response":"本机清单","edit":false}})).unwrap()).unwrap();
    let draft: Draft = serde_json::from_value(
        json!({"id":id,"space":space,"session":sid,"generation":next,
        "revision":1,"policy":context::profile(&db.db,O,&space).unwrap().0,
        "mode":"work","action":"checklist","goal":goal,"sources":[]}),
    )
    .unwrap();
    let preview = db.preview(&draft).unwrap();
    let queued = db
        .submit(&draft, preview["digest"].as_str().unwrap())
        .unwrap();
    db.control(Control {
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
    db.checklist_drain().unwrap();
    let done = db.detail(&space, &id).unwrap();
    assert_eq!(
        done["state"], "completed",
        "task {n} failed: {}",
        done["error"]
    );
    db.review(
        &space,
        &id,
        done["revision"].as_i64().unwrap(),
        done["hash"].as_str().unwrap(),
        accept,
    )
    .unwrap();
    db.detail(&space, &id).unwrap()
}

#[test]
fn group_to_local_checklist_revocation_and_restart() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    let active = Arc::new(AtomicBool::new(true));
    db.enable_learning_recall(active.clone()).unwrap();
    let sid = session(O, c.project());
    let initial = memory::handle(
        &mut db.db,
        O,
        c.project(),
        &sid,
        json!({"action":"context"}),
    )
    .unwrap();
    memory::handle(
        &mut db.db,
        O,
        c.project(),
        &sid,
        json!({"action":"mode","mode":"deep_dialectic","revision":initial["revision"]}),
    )
    .unwrap();
    let row = local(&mut db, 1);
    let a = &row["artifacts"][0];
    assert_eq!(list(&db, &c), json!([]));
    let request =
        json!({"action":"learning.propose","domain":"project","task":a["task"],"expected":0});
    let first = prepare(&db, &c, request.clone());
    let key = first.key.clone();
    let hash = first.request_digest.clone();
    let stale = prepare(&db, &c, request);
    let proof = db
        .learning_commit(&c, first, &nonce().unwrap(), NOW)
        .unwrap();
    assert_eq!(
        db.learning_commit(&c, stale, &nonce().unwrap(), NOW),
        Err(STALE)
    );
    assert_eq!(
        db.learning_receipt(&c, "learning.propose", &key, &hash)
            .unwrap(),
        proof
    );
    assert_eq!(
        db.learning_receipt(&c, "learning.propose", &key, &nonce().unwrap()),
        Err(CONFLICT)
    );
    assert_eq!(
        db.db
            .query_row(
                "SELECT count(*) FROM evidence_candidates WHERE signal='learning.subject.v1'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
    let labels = |s: &Store| memory::local(&s.db, O, c.project(), &sid).unwrap();
    assert!(labels(&db).is_empty());
    let request = json!({"action":"memory.correct","domain":"project","content":"本机清单补充核对依据",
        "expected":0,"source":proof["target"],"source_rev":1,"usage":"detail"});
    save(&mut db, &c, request.clone());
    assert_eq!(list(&db, &c).as_array().unwrap().len(), 2);
    assert_eq!(labels(&db), ["详细说明步骤与依据"]);
    assert!(memory::local_turn(&db.db, O, c.project(), &sid, false)
        .unwrap()
        .0
        .is_empty());
    assert!(memory::remote(&db.db, O, c.project(), &sid)
        .unwrap()
        .is_empty());
    active.store(false, Ordering::Release);
    assert!(labels(&db).is_empty());
    active.store(true, Ordering::Release);
    let used = local(&mut db, 2);
    {
        let tx = db.db.transaction().unwrap();
        memory::record_review(
            &tx,
            O,
            c.project(),
            &sid,
            used["artifacts"][0]["task"].as_str().unwrap(),
        )
        .unwrap();
        assert_eq!(
            tx.query_row(
                "SELECT (SELECT count(*) FROM review_seen),count(*) FROM review_pair",
                [],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            )
            .unwrap(),
            (2, 1)
        );
        tx.commit().unwrap();
    }
    assert!(used["routing"]["turn"]["learning"].is_string());
    assert!(used["evidence"].as_str().unwrap().contains("SHA-256"));
    let next = json!({"action":"learning.propose","domain":"project","task":used["artifacts"][0]["task"],"expected":0});
    let mut cross = next.clone();
    cross["domain"] = json!("session");
    cross["session"] = json!(sid);
    assert!(db
        .learning_prepare(&c, &nonce().unwrap()[..32], &cross, NOW)
        .is_err());
    save(&mut db, &c, next);
    assert_eq!(list(&db, &c).as_array().unwrap().len(), 3);
    let before = prepare(&db, &c, request);
    db.outcomes(
        json!({"space":c.space,"action":"withdraw","artifact":a["artifact"],
        "version":a["version"],"hash":a["hash"],"decision":a["decision"]}),
    )
    .unwrap();
    assert_eq!(
        db.learning_commit(&c, before, &nonce().unwrap(), NOW),
        Err(STALE)
    );
    assert_eq!(list(&db, &c), json!([]));
    assert_eq!(
        db.db
            .query_row("SELECT count(*) FROM learning_current c WHERE NOT EXISTS (SELECT 1 FROM learning_blocked b WHERE b.owner_id=c.owner_id AND b.space_id=c.space_id AND b.target=c.target AND b.revision=c.revision)", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    drop(db);
    let (mut db, c2) = open(&dir, false);
    db.enable_learning_recall(active).unwrap();
    assert_eq!(list(&db, &c2), json!([]));
    assert!(detail_source(&db.db, O, c.project(), &sid)
        .unwrap()
        .is_none());
    assert_eq!(
        db.learning_receipt(&c2, "learning.propose", &key, &hash)
            .unwrap(),
        proof
    );
}

#[test]
fn saved_policy_controls_adoption_recall_and_in_flight_intents() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    db.enable_learning_recall(Arc::new(AtomicBool::new(true)))
        .unwrap();
    let sid = session(O, c.project());
    let update = |db: &mut Store, rev: i64| {
        let current = db
            .context(json!({"action":"get","space":c.project()}))
            .unwrap();
        let mut settings = current["settings"].clone();
        settings["inspector"] = json!(rev == 1);
        let saved = db
            .context(json!({"action":"set","space":c.project(),"revision":rev,"settings":settings}))
            .unwrap();
        assert_eq!(saved["revision"], rev + 1);
    };
    update(&mut db, 1);
    let row = local(&mut db, 17);
    let source = save(
        &mut db,
        &c,
        json!({"action":"learning.propose","domain":"project",
        "task":row["artifacts"][0]["task"],"expected":0}),
    );
    let request = json!({"action":"memory.correct","domain":"project","expected":0,
        "source":source["target"],"source_rev":1,"content":"说明依据","usage":"detail"});
    save(&mut db, &c, request.clone());
    let before = prepare(&db, &c, request);
    assert_eq!(before.disclosure["policy"], 2);
    assert_eq!(list(&db, &c).as_array().unwrap().len(), 2);
    assert_eq!(
        memory::local(&db.db, O, c.project(), &sid).unwrap(),
        ["详细说明步骤与依据"]
    );
    assert!(local(&mut db, 18)["routing"]["turn"]["learning"].is_string());
    update(&mut db, 2);
    assert_eq!(list(&db, &c), json!([]));
    assert!(memory::local(&db.db, O, c.project(), &sid)
        .unwrap()
        .is_empty());
    assert_eq!(
        db.learning_commit(&c, before, &nonce().unwrap(), NOW),
        Err(STALE)
    );
    assert!(local(&mut db, 19)["routing"]["turn"]["learning"].is_null());
}

#[test]
fn home_key_collision_is_private_and_paused_maintenance_can_revoke() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    let workspace = db.bot_caller(None, true).unwrap();
    let personal =
        json!({"action":"memory.correct","domain":"personal","expected":0,"content":"个人备注"});
    let project =
        json!({"action":"memory.correct","domain":"project","expected":0,"content":"项目备注"});
    let mut target = Value::Null;
    for (caller, request, peer, other) in [
        (&workspace, &personal, &c, &project),
        (&c, &project, &workspace, &personal),
    ] {
        let first = prepare(&db, caller, request.clone());
        let key = first.key.clone();
        let hash = first.request_digest.clone();
        let proof = db
            .learning_commit(caller, first, &nonce().unwrap(), NOW)
            .unwrap();
        let pending = db.learning_prepare(peer, &key, other, NOW).unwrap();
        for digest in [&hash, &pending.request_digest] {
            assert_eq!(
                db.learning_receipt(peer, "memory.correct", &key, digest),
                Err(CONFLICT)
            );
        }
        assert_eq!(
            db.learning_commit(peer, pending, &nonce().unwrap(), NOW),
            Err(CONFLICT)
        );
        assert_eq!(
            db.learning_receipt(caller, "memory.correct", &key, &hash)
                .unwrap(),
            proof
        );
        if caller.space.is_some() {
            target = proof["target"].clone()
        }
    }
    db.transition(json!({"action":"gate","space":c.project(),"generation":1,"enabled":false}))
        .unwrap();
    assert_eq!(
        db.learning_read(&c, &json!({"action":"memory.list","domain":"project"})),
        Err(DENIED)
    );
    let maintenance = db.bot_caller(c.space.clone(), false).unwrap();
    assert_eq!(
        list(&db, &maintenance),
        json!([{"target":target,"revision":1,"kind":"memory","content":"","usage":"note"}])
    );
    assert!(db
        .learning_prepare(&maintenance, &nonce().unwrap()[..32], &project, NOW)
        .is_err());
    save(
        &mut db,
        &maintenance,
        json!({"action":"memory.revoke","domain":"project","target":target,"expected":1}),
    );
    assert_eq!(list(&db, &maintenance), json!([]));
}

#[test]
fn archived_session_exposes_only_its_revocation_handle_in_maintenance() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    let sid = "e".repeat(32);
    let generation = db
        .write_session(
            serde_json::from_value(json!({"space":c.project(),"id":sid,
        "generation":0,"goal":"草稿","model":"auto","kind":"","sources":[],"message":null}))
            .unwrap(),
        )
        .unwrap();
    let item = save(
        &mut db,
        &c,
        json!({"action":"memory.correct","domain":"session",
        "session":sid,"content":"归档前的本机备注","expected":0}),
    );
    db.archive(c.project(), &sid, generation.as_i64().unwrap(), true)
        .unwrap();
    let query = json!({"action":"memory.list","domain":"session","session":sid});
    assert!(db.learning_read(&c, &query).is_err());
    let maintenance = db.bot_caller(c.space.clone(), false).unwrap();
    assert_eq!(
        db.learning_read(&maintenance, &query).unwrap()["items"],
        json!([{"target":item["target"],"revision":1,"kind":"memory","usage":"note","content":""}])
    );
    let revoke = prepare(
        &db,
        &maintenance,
        json!({"action":"memory.revoke","domain":"session",
        "session":sid,"target":item["target"],"expected":1}),
    );
    assert!(revoke.disclosure["session_generation"].is_null());
    db.learning_commit(&maintenance, revoke, &nonce().unwrap(), NOW)
        .unwrap();
    assert_eq!(
        db.learning_read(&maintenance, &query).unwrap()["items"],
        json!([])
    );
}

#[test]
fn reserved_command_is_not_a_local_turn_task_or_amendment() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    let space = c.project();
    let sid = session(O, space);
    let generation = sessions::head(&db.db, O, space, &sid).unwrap().0;
    let goal = "\u{feff}\u{85} /LeArN\u{feff} 资料";
    assert!(is_learn_command(goal));
    assert!(!is_learn_command("/learner x"));
    let write = |edit| {
        serde_json::from_value(json!({"space":space,"id":sid,"generation":generation,
        "goal":"","model":"auto","kind":"","sources":[],"message":{"goal":goal,"response":"","edit":edit}})).unwrap()
    };
    for edit in [true, false] {
        assert_eq!(db.write_session(write(edit)), Err(INVALID));
    }
    let id = format!("{:032x}", 17);
    let d: Draft = serde_json::from_value(
        json!({"id":id,"space":space,"session":sid,"generation":generation,
        "revision":1,"mode":"work","action":"checklist","goal":goal,"sources":[]}),
    )
    .unwrap();
    assert_eq!(db.preview(&d), Err(INVALID));
    assert_eq!(db.submit(&d, &nonce().unwrap()), Err(INVALID));
    assert_eq!(
        db.control_async(Control {
            space: space.into(),
            id,
            revision: 1,
            op_key: format!("{:032x}", 22),
            action: "amend".into(),
            goal: Some(goal.into()),
            hold: None,
            gate_guard: None,
            candidate: None
        }),
        Err(INVALID)
    );
    assert_eq!(
        sessions::head(&db.db, O, space, &sid).unwrap().0,
        generation
    );
    assert_eq!(
        db.db
            .query_row(
                "SELECT (SELECT count(*) FROM session_turns)+(SELECT count(*) FROM tasks)",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert_eq!(local(&mut db, 17)["state"], "completed");
}

#[test]
fn scope_and_competing_desktop_writers() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    let workspace = db.bot_caller(None, true).unwrap();
    let sid = session(O, c.project());
    let bot = seed(&mut db, c.project());
    let scopes = [
        (workspace.clone(), json!({"domain":"personal"})),
        (c.clone(), json!({"domain":"session","session":sid})),
        (c.clone(), json!({"domain":"bot","bot_id":bot})),
        (c.clone(), json!({"domain":"project"})),
    ];
    for (caller, v) in &scopes {
        let mut r = v.clone();
        r["action"] = json!("memory.correct");
        r["expected"] = json!(0);
        r["content"] = v["domain"].clone();
        save(&mut db, caller, r);
    }
    for (caller, v) in &scopes {
        let mut r = v.clone();
        r["action"] = json!("memory.list");
        let entries = db.learning_read(caller, &r).unwrap();
        assert_eq!(entries["items"].as_array().unwrap().len(), 1);
        assert_eq!(entries["items"][0]["content"], v["domain"]);
    }
    let id = list(&db, &c)[0]["target"].clone();
    let (mut peer, other) = open(&dir, false);
    let change = json!({"action":"memory.correct","target":id,"domain":"project","expected":1,"content":"修订后"});
    let remove = json!({"action":"memory.revoke","target":id,"domain":"project","expected":1});
    let x = prepare(&db, &c, change);
    let y = prepare(&peer, &other, remove);
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|s| {
        let left = s.spawn(|| {
            barrier.wait();
            db.learning_commit(&c, x, &nonce().unwrap(), NOW)
        });
        barrier.wait();
        let right = peer.learning_commit(&other, y, &nonce().unwrap(), NOW);
        assert_ne!(left.join().unwrap().is_ok(), right.is_ok());
    });
    assert_eq!(
        db.db
            .query_row(
                "SELECT count(*) FROM learning_decision WHERE revision=2",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
}
