//! Offline paired workspace. Populate the same typed personal ledger used by
//! the model writer, with the signed CTSK 10 foreign keys and triggers on.
use super::*;
use crate::local_tasks::authority::ExecutionAuthority;

use bots::{
    model_assignment,
    model_trial::{TrialEnd, Usage},
};

const NOW: i64 = 1_890_000_000_000;
const GOAL: &str = "审阅文档\n私密附件";

fn trial(s: &mut Store, route: &Value, label: &str, cap: Option<(&str, u64)>) -> String {
    let space = project_id(OWNER);
    let sid = session(OWNER, &space);
    let ctx = s.bot_caller(Some(space.clone()), true).unwrap();
    let bot = bots::call(s, None, json!({"action":"bot.create","label":"模型助理"}))["bot_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut save = json!({"action":"bot.revision.save","bot_id":bot,"expected":0,"base_version":0,
        "model":true,"role":"审阅","instructions":"仅核对内容","deliverable":"核对表","requirements":["不修改原件"]});
    if cap.is_some() {
        save["tools"] = json!(["calculate"]);
    }
    let draft = bots::call(s, None, save);
    let request = json!({"action":"bot.trial","bot_id":bot,"draft_id":draft["target_id"],"draft_rev":1,"expected":0});
    let intent = s
        .bot_model_trial_prepare(&ctx, TASK, &request, &sid, route, label, cap, NOW - 2)
        .unwrap();
    let hash = intent.request_digest.clone();
    let reserved = s
        .bot_model_trial_claim(&ctx, intent, &digest(&"trial"), route, label, cap, NOW - 2)
        .unwrap()
        .unwrap();
    let usage = Usage {
        input: Some(5),
        output: Some(1),
        cost_micros: cap.map(|_| 1),
    };
    assert!(s
        .bot_model_trial_finish(
            &reserved,
            TrialEnd::Completed(reserved.sample()),
            usage,
            Some(route),
            NOW - 1
        )
        .unwrap());
    let trial = s.bot_receipt(&ctx, "bot.trial", TASK, &hash).unwrap()["target_id"].clone();
    bots::call(
        s,
        None,
        json!({"action":"bot.revision.publish","bot_id":bot,"space":space,"trial_id":trial,"expected":0}),
    );
    bots::call(
        s,
        Some(&space),
        bots::enable(&bot, trial.as_str().unwrap(), 1, 0),
    );
    bot
}

struct Foreground(
    std::sync::mpsc::Sender<()>,
    Option<std::thread::JoinHandle<()>>,
);

impl Drop for Foreground {
    fn drop(&mut self) {
        let _ = self.0.send(());
        if let Some(worker) = self.1.take() {
            worker.join().unwrap();
        }
    }
}

fn model_route(rounds: bool) -> Value {
    json!({"channel":"model","config_revision":1,"model":"fixture","account":digest(&"test"),
        "provider":"openai","meter":if rounds{"rounds"}else{"single"},
        "billing":if rounds{"api_project"}else{"chatgpt_plan"},"auth_method":if rounds{"api_key"}else{"chatgpt_oauth"}})
}

fn model(s: &mut Store, rounds: bool) -> (String, String, calls::Member, Foreground) {
    s.upgrade_test_v9().unwrap();
    s.upgrade_test_v10().unwrap();
    let a = ExecutionAuthority::desktop(&digest(&"model-center"), OWNER).unwrap();
    s.bind_authority(a.clone());
    let space = project_id(OWNER);
    let sid = session(OWNER, &space);
    let permit = cloud::permit(&s.db, OWNER, &space, &sid).unwrap();
    cloud::grant(&mut s.db, OWNER, &space, &sid, &permit).unwrap();
    let route = model_route(rounds);

    let cap = rounds.then_some(("USD", 100u64));
    let label = if rounds { "OpenAI" } else { "ChatGPT 0001" };
    let bot = trial(s, &route, label, cap);
    let ctx = s.bot_caller(Some(space.clone()), true).unwrap();
    let current = sessions::head(&s.db, OWNER, &space, &sid).unwrap().0;
    let generation = s
        .write_session(
            serde_json::from_value(json!({"space":space,"id":sid,"generation":current,
        "goal":GOAL,"model":"auto","kind":"","sources":[],"message":null}))
            .unwrap(),
        )
        .unwrap();
    let input = json!({"action":"assignment.request","session":sid,"bot_id":bot,"generation":generation,
        "version":1,"expected":1,"goal":GOAL});
    let intent = model_assignment::prepare(
        &s.db, OWNER, &ctx, &a, OTHER, &input, &route, label, cap, NOW,
    )
    .unwrap();
    let approval = model_assignment::MemberApproval::new(intent, &digest(&"member")).unwrap();
    let task = approval.task();
    let request = digest(&(task, "request"));
    let msg = digest(&(OWNER, task, "input"));
    let local = scope(
        OWNER,
        &space,
        json!([{"resource_ref":msg,"space_id":space,"revision":1,"policy_revision":1}]),
    );
    let mut remote = local.clone();
    remote["privacy_mode"] = json!("sync_to_platform");
    let mut budget = json!({"version":"personal_text_v1","max_model_attempts":if rounds{6}else{1},
        "request_digest":request,"account_label":if rounds{"OpenAI"}else{"ChatGPT 0001"},"attempts":{},"deadline_ms":NOW+120_000});
    if rounds {
        budget["project_permit"] = json!(permit);
    }
    let tx = s.db.transaction().unwrap();
    let member = approval
        .reserve(
            &tx,
            OWNER,
            &space,
            &sid,
            &a,
            model_assignment::CurrentRoute {
                route: &route,
                label,
                cap,
            },
            NOW,
        )
        .unwrap()
        .unwrap();
    tx.execute("INSERT INTO messages(owner_id,space_id,session_id,message_id,turn_id,ordinal,role,body_json,operation_id,origin_device_id,privacy_mode,scope_json)
        VALUES(?1,?2,?3,?4,?4,1,'human',json_object('text',?6),?4,?4,'sync_to_platform',?5)",
        params![OWNER,space,sid,msg,remote.to_string(),GOAL]).unwrap();
    tx.execute("INSERT INTO tasks(owner_id,space_id,session_id,task_id,root_space_id,root_task_id,submit_hash,goal,state,
        acceptance_json,budget_json,privacy_mode,scope_json,grant_json)
        VALUES(?1,?2,?3,?4,?2,?4,?5,?9,'blocked',?6,?7,'sync_to_platform',?8,json_object('writer_protocol',4))",
        params![OWNER,space,sid,task,request,json!({"revision":1,"scope":remote,"criteria":["review"]}).to_string(),
            budget.to_string(),remote.to_string(),GOAL]).unwrap();
    tx.execute("INSERT INTO personal_text VALUES(?1,?2,?3,?4,?5,?4,?4,?6,1,'work','space_reasoning',1,1,?6,1,1)",
        params![OWNER,space,sid,task,msg,request]).unwrap();
    tx.execute("INSERT INTO personal_inference(owner_id,space_id,task_id,config_revision,request_digest,model,scope_json,created_at_ms)
        VALUES(?,?,?,1,?,'fixture',?,?)",params![OWNER,space,task,request,local.to_string(),NOW]).unwrap();
    member.attach(&tx, &approval).unwrap();
    budget["attempts"][task] = json!({"status":"running","provider":"openai","config_revision":1,
        "auth_method":route["auth_method"],"channel":route["billing"]});
    tx.execute(
        "UPDATE tasks SET state='running',revision=2,budget_json=? WHERE task_id=?",
        params![budget.to_string(), task],
    )
    .unwrap();
    let lease = a
        .acquire(
            &member.key(),
            member.project_epoch().unwrap(),
            1,
            None,
            || tx.commit().map_err(db_error),
        )
        .unwrap();
    // As in the desktop, the foreground client, never a cockpit reader,
    // keeps the lease alive during overlapping slow debug SQLite tests.
    let (stop, signal) = std::sync::mpsc::channel::<()>();
    let worker = std::thread::spawn(move || {
        while signal.recv_timeout(std::time::Duration::from_secs(5))
            == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        {
            if a.renew(&lease.run_ref, lease.control_epoch, &lease.renewal_proof)
                .is_err()
            {
                break;
            }
        }
    });
    (bot, task.to_owned(), member, Foreground(stop, Some(worker)))
}

fn revoke_network(s: &mut Store) {
    let space = project_id(OWNER);
    let tx = s.db.transaction().unwrap();
    history::revoke_session(&tx, OWNER, &space, &session(OWNER, &space)).unwrap();
    tx.execute("DELETE FROM model_access", []).unwrap();
    tx.commit().unwrap();
}

#[test]
fn task_center_model_single_history_and_withdrawal() {
    let (_root, mut s) = open();
    let space = project_id(OWNER);
    let (bot, id, _member, _client) = model(&mut s, false);
    let task = id.as_str();
    let plain = request(Some(&space));
    assert_eq!(page(&s, plain.clone())["counts"]["all"], 0);
    let mut input = plain.clone();
    input["bots"] = json!(true);
    let first = page(&s, input.clone());
    let row = &first["rows"][0];
    assert_eq!(first["counts"]["active"], 1);
    assert_eq!(row["kind"], "bot_model");
    assert_eq!(row["bot"]["id"], bot);
    assert!(row.get("receipt").is_none());
    assert_eq!(row["title"], "审阅文档");
    assert!(!row.to_string().contains("私密附件"));
    assert_eq!(row["stage"], "receipt");
    assert!(s.dispatch_inspect(&space, task).unwrap()["dispatch"].is_null());
    let locate = json!({"snapshot":first["snapshot"],"space":space,"id":task,"kind":"bot_model"});
    let mut old = plain;
    old["resolve"] = locate.clone();
    assert_eq!(read(&s, old).err(), Some(INVALID));
    let mut resolve = input.clone();
    resolve["resolve"] = locate;
    let target = page(&s, resolve.clone());
    assert_eq!(target["session"], session(OWNER, &space));
    assert_eq!(
        target["receipt"],
        json!({"model":"fixture","provider":"openai","billing":"chatgpt_plan",
        "version":1,"attempts":1})
    );
    let ctx = s.bot_caller(Some(space.clone()), true).unwrap();
    let maintenance = s.bot_caller(Some(space.clone()), false).unwrap();
    let mut list = json!({"action":"assignment.list","bot_id":bot});
    assert_eq!(s.bot_read(&ctx, &list).unwrap()["items"], json!([]));
    list["models"] = json!(true);
    assert_eq!(s.bot_read(&maintenance, &list), Err(DENIED));
    let item = s.bot_read(&ctx, &list).unwrap()["items"][0].clone();
    assert_eq!(item["task_id"], task);
    assert_eq!(item["kind"], "bot_model");
    assert_eq!(item.as_object().unwrap().len(), 8);
    assert!(item.get("receipt").is_none());
    let get = json!({"action":"assignment.get","bot_id":bot,"assignment_id":item["assignment_id"],"models":true});
    let mut detail = item;
    detail["receipt"] = target["receipt"].clone();
    assert_eq!(s.bot_read(&ctx, &get).unwrap(), detail);
    let tx = s.db.transaction().unwrap();
    tx.execute(
        "UPDATE personal_inference SET status='completed',answer='Done',finished_at_ms=?",
        [NOW + 2],
    )
    .unwrap();
    tx.execute(
        "UPDATE tasks SET state='needs_review',revision=3,result_ref=?1,
        budget_json=json_set(budget_json,'$.attempts.'||task_id||'.status','completed'),
        evidence_json=json_array(json_object('kind','text','result_ref',?1,
            'scope',json((SELECT scope_json FROM personal_inference)))) WHERE task_id=?2",
        params![digest(&(task, "Done")), task],
    )
    .unwrap();
    tx.commit().unwrap();
    revoke_network(&mut s);
    let done = page(&s, input.clone());
    assert_eq!(done["counts"]["acceptance"], 1);
    assert_eq!(done["rows"][0]["done"], 1);
    assert_eq!(read(&s, resolve.clone()).err(), Some("ERR_CONSOLE_STALE"));
    resolve["resolve"]["snapshot"] = done["snapshot"].clone();
    assert_eq!(page(&s, resolve.clone())["kind"], "bot_model");
    bots::call(
        &mut s,
        Some(&space),
        json!({"action":"bot.binding.revoke","bot_id":bot,"expected":1}),
    );
    let former = page(&s, input.clone());
    assert_eq!(former["counts"]["acceptance"], 1);
    assert!(former["rows"][0].get("bot").is_none());
    resolve["resolve"]["snapshot"] = former["snapshot"].clone();
    assert_eq!(page(&s, resolve.clone())["receipt"], target["receipt"]);
    assert_eq!(
        s.bot_read(&ctx, &get).unwrap()["receipt"],
        target["receipt"]
    );
    s.db.execute(
        "UPDATE personal_text SET grant_revision=2 WHERE task_id=?",
        [task],
    )
    .unwrap();
    assert_eq!(page(&s, input)["counts"]["all"], 0);
    assert_eq!(read(&s, resolve).err(), Some("ERR_CONSOLE_STALE"));
    assert_eq!(s.dispatch_inspect(&space, task), Err(DENIED));
    assert_eq!(s.bot_read(&ctx, &list).unwrap()["items"], json!([]));
    assert_eq!(s.bot_read(&ctx, &get), Err(DENIED));
}

#[test]
fn task_center_model_rounds_gate_does_not_resume_an_old_claim() {
    let (_root, mut s) = open();
    let space = project_id(OWNER);
    let (_, id, member, _client) = model(&mut s, true);
    let task = id.as_str();
    let sid = session(OWNER, &space);
    let authority = s.authority.clone().unwrap();
    let raw = calls::Run {
        authority: &authority,
        owner: OWNER,
        space: &space,
        session: &sid,
        task,
        permit: member.permit(),
        preferences: &[],
        preference_digest: "",
    };
    let run = raw.member(&member);
    let usage = json!({"input":5,"output":1,"total":6,"currency":"USD","cost_micros":1});
    run.claim(
        &mut s.db,
        1,
        &digest(&"request 1"),
        &model_route(true),
        ("USD", 50),
        NOW + 1,
    )
    .unwrap();
    run.returned(&mut s.db, 1, "tool", &usage).unwrap();
    let call = |name: &str| json!({"id":"calc","name":name,"arguments":{"expression":"2+3"}});
    let nonce = "7".repeat(32);
    for name in [
        "text_stats",
        "file_excerpt",
        "tool_search",
        "list_directory",
        "knowledge_search",
        "group_items",
    ] {
        assert!(run.ask(&mut s.db, 1, &call(name), &nonce, NOW + 2).is_err());
    }
    let ch = run
        .ask(&mut s.db, 1, &call("calculate"), &nonce, NOW + 2)
        .unwrap();
    assert!(raw.decide(&mut s.db, &ch, false, NOW + 3).is_err());
    run.decide(&mut s.db, &ch, true, NOW + 3).unwrap();
    assert!(run.decide(&mut s.db, &ch, true, NOW + 3).is_err());
    let next = digest(&"request 2");
    assert!(run
        .claim(
            &mut s.db,
            2,
            &next,
            &model_route(true),
            ("USD", 50),
            NOW + 4
        )
        .is_err());
    let mut input = request(Some(&space));
    input["bots"] = json!(true);
    let ctx = s.bot_caller(Some(space.clone()), true).unwrap();
    let mut locate = input.clone();
    locate["resolve"] = json!({"snapshot":page(&s,input.clone())["snapshot"],"space":space,"kind":"bot_model","id":task});
    assert_eq!(
        page(&s, locate.clone())["receipt"],
        json!({"model":"fixture","provider":"openai","billing":"api_project",
        "version":1,"attempts":1})
    );
    let control = |s: &Store, hold: bool| {
        let offer = s.dispatch_inspect(&space, task).unwrap();
        let mut c = offer["dispatch"].clone();
        assert_eq!(c["action"], if hold { "hold" } else { "release" });
        c.as_object_mut().unwrap().remove("action");
        c["space_id"] = json!(space);
        c["task_id"] = json!(task);
        c["operation_id"] = json!(if hold { task } else { OTHER });
        let prepared = s
            .prepare_dispatch(
                &ctx.workspace,
                &ctx.registration,
                hold,
                serde_json::from_value(c).unwrap(),
            )
            .unwrap();
        assert!(!prepared.restricted());
        let fp = prepared.fingerprint().to_owned();
        let received = s.commit_dispatch(prepared).unwrap();
        assert_eq!(received["held"], hold);
        assert_eq!(
            s.dispatch_receipt(
                &ctx.workspace,
                &ctx.registration,
                &space,
                hold,
                if hold { task } else { OTHER },
                &fp
            )
            .unwrap(),
            received
        );
    };
    control(&s, true);
    assert_eq!(read(&s, locate).err(), Some("ERR_CONSOLE_STALE"));
    assert_eq!(page(&s, input.clone())["rows"][0]["stage"], "pausing");
    assert!(s.dispatch_inspect(&space, task).unwrap()["dispatch"].is_null());
    run.complete(&mut s.db, ch, &json!({"text":"5"}), NOW + 5)
        .unwrap();
    assert_eq!(page(&s, input.clone())["rows"][0]["stage"], "paused");
    control(&s, false);
    assert!(run
        .claim(
            &mut s.db,
            2,
            &next,
            &model_route(true),
            ("USD", 50),
            NOW + 6
        )
        .is_err());
    assert_eq!(page(&s, input.clone())["rows"][0]["stage"], "reconcile");
    assert!(s.db.query_row("SELECT NOT EXISTS(SELECT 1 FROM bot_live_claim)
       AND (SELECT count(*) FROM assignment_attempt)=2 AND (SELECT revision FROM tasks WHERE task_id=?)=2",
       [task],|r|r.get::<_,bool>(0)).unwrap());
    revoke_network(&mut s);
    assert!(s.dispatch_inspect(&space, task).unwrap()["dispatch"].is_null());
    assert_eq!(page(&s, input)["counts"]["all"], 1);
}

#[test]
fn task_center_model_six_action_budget_reserves_a_model_reply() {
    let (_root, mut s) = open();
    let space = project_id(OWNER);
    let sid = session(OWNER, &space);
    let (_, task, member, _client) = model(&mut s, true);
    let authority = s.authority.clone().unwrap();
    let raw = calls::Run {
        authority: &authority,
        owner: OWNER,
        space: &space,
        session: &sid,
        task: &task,
        permit: member.permit(),
        preferences: &[],
        preference_digest: "",
    };
    let run = raw.member(&member);
    let usage =
        json!({"input":2,"output":1,"total":3,"currency":"USD","cost_micros":10,"private":"omit"});
    for step in 1..=3 {
        let request = digest(&step);
        let now = NOW + i64::from(step) * 4;
        assert!(run
            .claim(
                &mut s.db,
                step,
                &request,
                &model_route(true),
                ("EUR", 10),
                now
            )
            .is_err());
        if step > 1 {
            assert!(run
                .claim(
                    &mut s.db,
                    step,
                    &request,
                    &model_route(true),
                    ("USD", 100),
                    now
                )
                .is_err());
        }
        run.claim(
            &mut s.db,
            step,
            &request,
            &model_route(true),
            ("USD", 10),
            now,
        )
        .unwrap();
        run.returned(&mut s.db, step, "tool", &usage).unwrap();
        let call = json!({"id":format!("tool-{step}"),"name":"calculate","arguments":{"expression":"2+3"}});
        let pending = run.ask(&mut s.db, step, &call, &request[..32], now + 1);
        if step == 3 {
            assert!(
                pending.is_err(),
                "a third tool would leave no room for an answer"
            );
            break;
        }
        let ch = pending.unwrap();
        run.decide(&mut s.db, &ch, true, now + 2).unwrap();
        run.complete(&mut s.db, ch, &json!({"text":"5"}), now + 3)
            .unwrap();
    }
    assert_eq!(member.remaining_micros(&s.db), Ok(70));
    assert!(run
        .claim(
            &mut s.db,
            4,
            &digest(&4),
            &model_route(true),
            ("USD", 10),
            NOW + 16
        )
        .is_err());
    assert!(s.dispatch_inspect(&space, &task).unwrap()["dispatch"].is_null());
    assert!(s
        .db
        .query_row(
            "SELECT (SELECT count(*) FROM api_rounds WHERE json_type(usage,'$.private') IS NULL)=3
       AND (SELECT count(*) FROM tool_journal)=2
       AND (SELECT count(*) FROM tool_journal WHERE state='completed')=2
       AND (SELECT count(*) FROM assignment_attempt)=5",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
}
