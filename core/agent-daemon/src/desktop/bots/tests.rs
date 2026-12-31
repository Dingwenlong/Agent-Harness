//! A real Store, authority, queue and receipts in a private synthetic profile.
//! The blocked display is controlled for the concurrency case. The remaining
//! actions exercise the native controls on a private, inactive Win32 desktop.
use super::*;
use std::sync::atomic::AtomicUsize;
mod ordinary;
#[cfg(all(debug_assertions, feature = "runtime-isolation"))]
mod race;

#[test]
fn member_lease_requires_opt_in_and_tracks_the_pending_digest() {
    with_member_channel(false, |t, root, owner, ch| {
        crate::personal::exercise_member(t, root, owner, |request| rpc(ch, t, request));
    });
}

#[cfg(all(debug_assertions, feature = "runtime-isolation"))]
impl Tasks {
    pub(crate) fn with_isolated_member(
        interactive: bool,
        mut exercise: impl FnMut(&Tasks, &std::path::Path, &str),
    ) {
        with_member_channel(interactive, |t, root, owner, _| exercise(t, root, owner));
    }
}

fn with_member_channel(
    interactive: bool,
    mut exercise: impl FnMut(&Tasks, &std::path::Path, &str, &mut Channel),
) {
    let mut exercised = false;
    runtime::root::with_bot_profile(|root, ledger, version| {
        if version != 10 {
            return;
        }
        assert!(!exercised, "duplicate CTSK 10 fixture");
        exercised = true;
        let mut t = Tasks::new(root, ledger.authority.clone());
        let owner = ledger.owner.clone();
        t.inner.lock().unwrap().attach(ledger);
        let hello = t
            .call(json!({"op":"task_space_v1","create":false,"owner":owner}))
            .unwrap();
        // Never fall back to a test response if the interactive host fails.
        let lite = Arc::new(if interactive {
            Lite::start().unwrap()
        } else {
            Lite::spawn(|q| {
                !q.text.trim().is_empty()
                    && !q.text.contains("fixture-secret")
                    && !q.text.contains("synthetic-key-")
            })
            .unwrap()
        });
        let mut off = Channel::new(Some(lite.clone()));
        let mut disabled = hello.clone();
        off.negotiate(&mut t, false, false, &mut disabled);
        assert!(t.member_lite.get().is_none());
        assert!(!disabled["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("bot_model_v1")));
        let mut ch = Channel::new(Some(lite));
        let mut enabled = hello;
        ch.negotiate(&mut t, true, false, &mut enabled);
        assert!(enabled["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("bot_model_v1")));
        assert!(t.member_lite.get().is_some());
        exercise(&t, root, &owner, &mut ch);
    });
    assert!(exercised, "missing CTSK 10 fixture");
}

fn rpc(ch: &mut Channel, t: &Tasks, body: Value) -> Result<Value> {
    let (mut rx, tx) = io::pipe().unwrap();
    let sink = Output::new(tx);
    let result = ch.handle(t, &body.to_string(), &sink, "test")?;
    if let Some(answer) = result {
        return Ok(answer);
    }
    drop(sink);
    let mut line = String::new();
    rx.read_to_string(&mut line).unwrap();
    let v: Value = serde_json::from_str(&line).unwrap();
    assert!(v["payload"].get("ok").is_some(), "{v}");
    Ok(v["payload"]["ok"].clone())
}

fn prepare(ch: &mut Channel, t: &Tasks, request: Value, space: Option<&str>) -> Result<Value> {
    let key = nonce().unwrap()[..32].to_owned();
    let mut input = json!({"op":"bot.prepare","op_key":key,"request":request});
    if let Some(space) = space {
        input["space"] = json!(space)
    }
    let plan = rpc(ch, t, input)?;
    let mut ticket = json!({"op":"bot.commit","action":request["action"],"op_key":key,
        "request_digest":plan["request_digest"],"intent_ref":plan["intent_ref"]});
    if let Some(space) = space {
        ticket["space"] = json!(space)
    }
    Ok(ticket)
}
fn submit(ch: &mut Channel, t: &Tasks, request: Value, space: Option<&str>) -> Value {
    let ticket = prepare(ch, t, request, space).unwrap();
    let saved = rpc(ch, t, ticket).unwrap();
    assert_eq!(saved["status"], "accepted", "{saved}");
    saved
}

fn accepted_checklist(t: &Tasks, home: &str, recalled: bool) -> String {
    let id = nonce().unwrap()[..32].to_string();
    let sid = &nonce().unwrap()[..32];
    let goal = "核实场地；准备清单";
    store(t, Some(home), true, |db, _| {
        let generation = db.write_session(serde_json::from_value(json!({
            "space":home,"id":sid,"generation":0,"goal":"","model":"auto","kind":"","sources":[],
            "message":{"goal":goal,"response":"本机清单","edit":false}
        })).unwrap())?;
        let draft =
            serde_json::from_value(json!({"space":home,"session":sid,"generation":generation,
            "id":id,"goal":goal,"revision":1,"mode":"work","action":"checklist","sources":[]}))
            .unwrap();
        let preview = db.preview(&draft)?;
        let queued = db.submit(&draft, preview["digest"].as_str().unwrap())?;
        db.control_async(
            serde_json::from_value(json!({"space":home,"id":id,"revision":queued["revision"],
            "op_key":&nonce()?[..32],"action":"advance"}))
            .unwrap(),
        )?;
        db.checklist_drain()?;
        let done = db.detail(home, &id)?;
        assert_eq!(done["state"], "completed", "{}", done["failure"]);
        assert_eq!(done["routing"]["turn"]["learning"].is_string(), recalled);
        db.review(
            home,
            &id,
            done["revision"].as_i64().unwrap(),
            done["hash"].as_str().unwrap(),
            true,
        )
    })
    .unwrap();
    id
}

#[test]
fn desktop_learning_lite_three_languages_and_maintenance_only() {
    let mut exercised = false;
    runtime::root::with_learning_profile(|root, ledger, version| {
        let mut t = Tasks::new(root, ledger.authority.clone());
        let owner = ledger.owner.clone();
        let home = &agent_proto::digest(&("task_space_v1", &owner, "home"))[..32];
        t.inner.lock().unwrap().attach(ledger);
        let base = t
            .call(json!({"op":"task_space_v1","create":false,"owner":owner}))
            .unwrap();
        let mut hello = base.clone();
        let mut ch = Channel::new(Some(Arc::new(Lite::automated_cancel().unwrap())));
        ch.negotiate(&mut t, false, true, &mut hello);
        let correct = json!({"action":"memory.correct","domain":"personal","expected":0,"content":"Keep headings"});
        let mut explain = json!({"op":"bot.read","request":{"action":"memory.explain","domain":"personal",
            "budget":{"purpose":"local_review","total":16384,"execution":2048,"output":1024,
                "layers":[1024,0,0,0],"items":[{"target":"e".repeat(64),"revision":2,"required":true}]}}});
        if version != 11 {
            assert!(hello.get("learning_actions").is_none());
            assert_eq!(prepare(&mut ch, &t, correct, None), Err(DENIED));
            assert_eq!(rpc(&mut ch, &t, explain), Err(DENIED));
            return;
        }
        exercised = true;
        assert!(!t.center_bots);
        let acl = json!({"op":"bot.read","space":home,"request":{
            "action":"learning.authorizations","domain":"project"}});
        let actions = hello["learning_actions"].as_array().unwrap();
        assert!(actions.contains(&json!("memory.explain")));
        assert!(hello["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("history_correction_v1")));
        for name in ["history.list", "history.correct", "history.withdraw"] {
            assert!(actions.contains(&json!(name)));
        }
        assert!(!actions.contains(&json!("learning.list")));
        assert!(actions.contains(&json!("learning.authorizations")));
        assert_eq!(rpc(&mut ch, &t, acl.clone()).unwrap(), json!({"items":[]}));
        let scoped = json!({"action":"memory.correct","domain":"bot","bot_id":"a".repeat(32),"expected":0,"content":"Local only"});
        assert_eq!(prepare(&mut ch, &t, scoped, Some(home)), Err(DENIED));
        for action in ["memory.revoke", "learning.withdraw"] {
            let request = json!({"action":action,"domain":"bot","bot_id":"a".repeat(32),
                "target":"b".repeat(64),"expected":1});
            assert_eq!(prepare(&mut ch, &t, request, Some(home)), Err(DENIED));
        }
        for domain in ["project", "session"] {
            let mut request = json!({"domain":domain,"task":"a".repeat(32),
                "use_id":"b".repeat(32),"action":"learning.preview"});
            if domain == "session" {
                request["session"] = json!("c".repeat(32));
            }
            let read = json!({"op":"bot.read","space":home,"request":request});
            assert_eq!(rpc(&mut ch, &t, read), Err(DENIED));
            request["action"] = json!("learning.propose");
            request["expected"] = json!(0);
            assert_eq!(prepare(&mut ch, &t, request, Some(home)), Err(DENIED));
        }
        assert_eq!(
            rpc(
                &mut ch,
                &t,
                json!({"op":"bot.read","space":home,"request":{
            "action":"memory.list","domain":"bot","bot_id":"a".repeat(32)}})
            ),
            Err(DENIED)
        );
        assert!(hello["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("memory_decision_v1")));
        assert_eq!(
            prepare(&mut ch, &t, correct.clone(), Some(home)),
            Err("ERR_SCOPE_INVALID")
        );
        let list = json!({"op":"bot.read","request":{"action":"memory.list","domain":"personal"}});
        let ticket = prepare(&mut ch, &t, correct.clone(), None).unwrap();
        let declined = rpc(&mut ch, &t, ticket.clone()).unwrap();
        assert_eq!(declined["status"], "rejected");
        assert_eq!(declined["request_digest"], ticket["request_digest"]);
        assert_eq!(rpc(&mut ch, &t, ticket), Err(STALE));
        assert_eq!(rpc(&mut ch, &t, list.clone()).unwrap()["items"], json!([]));

        // Accept on the private desktop. Exercise null caller.space and evidence
        // tied to a real accepted task via the same transport as bot decisions.
        let cancelled_recall = ch.recall.clone();
        assert!(cancelled_recall.load(Ordering::Acquire));
        drop(ch);
        assert!(!cancelled_recall.load(Ordering::Acquire));
        let ui = Arc::new(Lite::automated().unwrap());
        let mut ch = Channel::new(Some(ui.clone()));
        let mut renewed = base.clone();
        ch.negotiate(&mut t, false, true, &mut renewed);
        ui.set_locale("en");
        // Exercise the real task host, without a bot or a signed-in model.
        let sid = &nonce().unwrap()[..32];
        store(&t, Some(home), true, |db,_| {
            let mut generation=json!(0);
            for goal in ["scene-10","scene-11"] {
                generation=db.write_session(serde_json::from_value(json!({
                    "space":home,"id":sid,"generation":generation,"goal":"","model":"auto","kind":"","sources":[],
                    "message":{"goal":goal,"response":"ack","edit":false}
                })).unwrap())?;
            }
            Ok(())
        }).unwrap();
        let history = json!({"op":"bot.read","space":home,"request":{
            "action":"history.list","domain":"project","query":"scene-"}});
        let rows = rpc(&mut ch, &t, history.clone()).unwrap();
        let old = &rows["items"][1];
        assert_eq!(old["text"], "scene-10");
        let replace = json!({"action":"history.correct","domain":"project","expected":0,
            "target":old["target"],"source":rows["items"][0]["target"],"source_rev":0});
        let receipt = submit(&mut ch, &t, replace.clone(), Some(home));
        assert_eq!(receipt["target"], old["target"]);
        assert_eq!(receipt["revision"], 1);
        let mut query = prepare(&mut ch, &t, correct.clone(), None).unwrap();
        let saved = rpc(&mut ch, &t, query.clone()).unwrap();
        assert_eq!(saved["status"], "accepted", "{saved}");
        query.as_object_mut().unwrap().remove("intent_ref");
        query["op"] = json!("operation.get");
        assert_eq!(
            rpc(&mut ch, &t, list.clone()).unwrap()["items"][0]["content"],
            correct["content"]
        );
        ui.set_locale("zh-TW");
        let task = accepted_checklist(&t, home, false);
        let propose =
            json!({"action":"learning.propose","domain":"project","expected":0,"task":task});
        let credit = submit(&mut ch, &t, propose.clone(), Some(home));
        ui.set_locale("zh-CN");
        let amended = submit(
            &mut ch,
            &t,
            json!({"action":"memory.correct","domain":"personal",
            "expected":1,"target":saved["target"],"content":"保留小标题"}),
            None,
        );
        assert_eq!(amended["revision"], 2);
        explain["request"]["budget"]["items"][0]["target"] = saved["target"].clone();
        assert_eq!(
            rpc(&mut ch, &t, explain.clone()).unwrap()["frames"][0]["body"]["hint"],
            "保留小标题"
        );
        submit(
            &mut ch,
            &t,
            json!({"action":"memory.correct","domain":"project","expected":0,
            "content":"核对清单依据","source":credit["target"],"source_rev":1,"usage":"detail"}),
            Some(home),
        );
        accepted_checklist(&t, home, true);
        let recall = ch.recall.clone();
        assert!(recall.load(Ordering::Acquire));
        ui.stop_for_test();
        // No RPC or Channel::drop between host shutdown and the next task.
        assert!(!recall.load(Ordering::Acquire));
        assert!(!ui.activate_recall(&recall));
        accepted_checklist(&t, home, false);
        assert_eq!(rpc(&mut ch, &t, list.clone()), Err(DENIED));
        assert_eq!(rpc(&mut ch, &t, explain.clone()), Err(DENIED));
        let preview = json!({"op":"bot.read","space":home,"request":{
            "action":"learning.preview","domain":"project","task":task}});
        assert_eq!(rpc(&mut ch, &t, preview), Err(DENIED));
        assert_eq!(prepare(&mut ch, &t, correct.clone(), None), Err(DENIED));
        assert_eq!(rpc(&mut ch, &t, query.clone()).unwrap(), saved);
        let status = json!({"op":"bot.read","request":{"action":"learning.status"}});
        assert_eq!(rpc(&mut ch, &t, status).unwrap()["revision"], 2);
        drop(ch);
        t.disconnect();
        t.authority = t.authority.reconnect().unwrap();

        let mut readonly = Channel::new(None);
        let mut no_ui = base.clone();
        readonly.negotiate(&mut t, false, true, &mut no_ui);
        assert_eq!(rpc(&mut readonly, &t, acl.clone()), Err(DENIED));
        assert_eq!(
            no_ui["learning_actions"],
            json!(["operation.get", "learning.status"])
        );
        assert_eq!(rpc(&mut readonly, &t, query.clone()).unwrap(), saved);
        assert_eq!(rpc(&mut readonly, &t, list.clone()), Err(DENIED));
        assert_eq!(rpc(&mut readonly, &t, explain.clone()), Err(DENIED));
        assert_eq!(
            prepare(&mut readonly, &t, correct.clone(), None),
            Err(DENIED)
        );
        drop(readonly);
        let mut off = Channel::new(Some(Arc::new(Lite::automated().unwrap())));
        let mut resume = base;
        off.negotiate(&mut t, false, false, &mut resume);
        let actions = resume["learning_actions"].as_array().unwrap();
        assert!(!actions.contains(&json!("history.correct")));
        assert!(!actions.contains(&json!("memory.explain")));
        assert_eq!(rpc(&mut off, &t, explain.clone()), Err(DENIED));
        // A forbidden action is rejected even before opening a Store reader
        // or validating a malformed budget, which would return another code.
        explain["request"]["budget"] = Value::Null;
        assert_eq!(rpc(&mut off, &t, explain), Err(DENIED));
        assert_eq!(
            rpc(
                &mut off,
                &t,
                json!({"op":"bot.read","space":home,"request":{
                "action":"learning.preview","domain":"project","task":task}})
            ),
            Err(DENIED)
        );
        assert_eq!(prepare(&mut off, &t, replace, Some(home)), Err(DENIED));
        let previous = rpc(&mut off, &t, history.clone()).unwrap();
        assert_eq!(previous["items"].as_array().unwrap().len(), 1);
        assert_eq!(previous["items"][0]["state"], "replaced");
        submit(
            &mut off,
            &t,
            json!({"action":"history.withdraw","target":old["target"],
            "domain":"project","expected":1}),
            Some(home),
        );
        assert_eq!(rpc(&mut off, &t, history).unwrap()["items"], json!([]));
        assert!(!actions.contains(&json!("learning.list")));
        assert!(actions.contains(&json!("learning.authorizations")));
        assert!(actions.contains(&json!("learning.propose")));
        assert_eq!(rpc(&mut off, &t, acl).unwrap(), json!({"items":[]}));
        let caps = resume["capabilities"].as_array().unwrap();
        assert!(caps.contains(&json!("learning_maintenance_v1")));
        assert!(!caps.contains(&json!("memory_decision_v1")));
        assert_eq!(resume["learning_workspace"], hello["learning_workspace"]);
        assert_eq!(rpc(&mut off, &t, query).unwrap(), saved);
        assert_eq!(prepare(&mut off, &t, correct, None), Err(DENIED));
        assert_eq!(prepare(&mut off, &t, propose, Some(home)), Err(DENIED));
        let redacted = rpc(&mut off, &t, list.clone()).unwrap();
        assert_eq!(redacted["items"][0]["content"], "");
        submit(
            &mut off,
            &t,
            json!({"action":"memory.revoke","domain":"personal",
            "expected":2,"target":saved["target"]}),
            None,
        );
        submit(
            &mut off,
            &t,
            json!({"action":"learning.withdraw","domain":"project",
            "expected":1,"target":credit["target"]}),
            Some(home),
        );
        assert_eq!(rpc(&mut off, &t, list).unwrap()["items"], json!([]));
    });
    assert!(exercised, "missing CTSK 11 desktop fixture");
}

#[test]
fn exact_frames_and_handshake_reject_client_approval() {
    let body = json!({"op":"task_space_v1","create":false,"owner":"x","bots":true});
    let hello: Hello = serde_json::from_value(body.clone()).unwrap();
    assert!(hello.bots);
    assert_eq!(
        serde_json::from_str::<Value>(&hello.base()).unwrap(),
        json!({"op":"task_space_v1","owner":"x","create":false})
    );
    let mut claim = body;
    claim["paired"] = json!(true);
    assert!(serde_json::from_value::<Hello>(claim).is_err());
    for frame in [
        json!({"op":"bot.read","request":{"action":"bot.list"},"space":null}),
        json!({"op":"bot.prepare","request":{},"approved":true,"op_key":"x"}),
        json!({"op":"bot.commit","action":"bot.pause","op_key":"x","request_digest":"x","intent_ref":"x","decision_digest":"x"}),
        json!({"op":"bot.binding.enable","bot_id":"x"}),
    ] {
        assert!(serde_json::from_value::<Command>(frame).is_err());
    }
}

#[test]
fn missing_confirm_host_preserves_authorized_reads_and_receipts_only() {
    runtime::root::with_bot_profile(|root, ledger, version| {
        let mut t = Tasks::new(root, ledger.authority.clone());
        let owner = ledger.owner.clone();
        t.inner.lock().unwrap().attach(ledger);
        let list = json!({"op":"bot.read","request":{"action":"bot.list"}});
        let mut hello = t
            .call(json!({"op":"task_space_v1","create":false,"owner":owner}))
            .unwrap();
        let mut reader = Channel::new(None);
        reader.negotiate(&mut t, true, false, &mut hello);
        if version != 10 {
            assert!(hello.get("bot_actions").is_none());
            assert_eq!(rpc(&mut reader, &t, list), Err(DENIED));
            return;
        }
        let mut expected = local_tasks::capabilities();
        let caps = expected["capabilities"].as_array_mut().unwrap();
        caps.extend(["bot_read_v1", "assignment_read_v1", "bot_receipt_v1"].map(Value::from));
        let mut actions = READ.to_vec();
        actions.push("operation.get");
        assert_eq!(hello["capabilities"], expected["capabilities"]);
        assert_eq!(hello["bot_actions"], json!(actions));
        assert!(!t.center_bots);
        assert_eq!(
            rpc(&mut reader, &t, list.clone()).unwrap()["items"],
            json!([])
        );

        // Produce a real receipt on a different connection with a live Lite.
        let mut writer = Channel::new(Some(Arc::new(Lite::spawn(|_| true).unwrap())));
        let mut writer_hello = local_tasks::capabilities();
        writer.negotiate(&mut t, true, false, &mut writer_hello);
        assert_eq!(hello["bot_workspace"], writer_hello["bot_workspace"]);
        let create = json!({"action":"bot.create","label":"项目助理"});
        let mut ticket = prepare(&mut writer, &t, create.clone(), None).unwrap();
        let saved = rpc(&mut writer, &t, ticket.clone()).unwrap();
        assert_eq!(saved["status"], "accepted");
        drop(writer);
        t.disconnect();
        t.authority = t.authority.reconnect().unwrap();
        let mut reader = Channel::new(None);
        let mut resumed = local_tasks::capabilities();
        reader.negotiate(&mut t, false, false, &mut resumed);
        assert_eq!(resumed, hello);
        assert!(!t.center_bots);
        assert_eq!(
            rpc(&mut reader, &t, list).unwrap()["items"][0]["bot_id"],
            saved["bot_id"]
        );
        assert_eq!(prepare(&mut reader, &t, create, None), Err(DENIED));
        let pause = json!({"action":"bot.pause","bot_id":saved["bot_id"],"expected":1});
        assert_eq!(prepare(&mut reader, &t, pause, None), Err(DENIED));
        assert!(reader.waiting.is_empty());
        assert_eq!(rpc(&mut reader, &t, ticket.clone()), Err(DENIED));
        ticket["op"] = json!("bot.cancel");
        assert_eq!(rpc(&mut reader, &t, ticket.clone()), Err(DENIED));
        ticket.as_object_mut().unwrap().remove("intent_ref");
        ticket["op"] = json!("operation.get");
        assert_eq!(rpc(&mut reader, &t, ticket.clone()).unwrap(), saved);
        ticket["request_digest"] = json!(nonce().unwrap());
        // This key was committed. Its digest is checked by the durable
        // idempotency ledger, not by a live reservation on this connection.
        assert_eq!(
            rpc(&mut reader, &t, ticket),
            Err("ERR_IDEMPOTENCY_CONFLICT")
        );
    });
}

fn checklist_assignment(ch: &mut Channel, t: &Tasks, ui: &Lite, home: &str, bot: &Value) -> Value {
    ui.set_locale("en");
    let draft = submit(
        ch,
        t,
        json!({"action":"bot.revision.save","bot_id":bot,"base_version":0,"expected":0,
        "role":"清单","instructions":"保留顺序。","deliverable":"清单","requirements":["核实条目"]}),
        None,
    );
    ui.set_locale("zh-TW");
    let trial = submit(
        ch,
        t,
        json!({"action":"bot.trial","bot_id":bot,"draft_id":draft["target_id"],
        "draft_rev":1,"expected":0,"sample":"打开清单；核实条目"}),
        Some(home),
    );
    let published = submit(
        ch,
        t,
        json!({"action":"bot.revision.publish","space":home,"bot_id":bot,"trial_id":trial["target_id"],"expected":0}),
        None,
    );
    assert_eq!(published["bot_id"], *bot);
    ui.set_locale("zh-CN");
    let active = submit(
        ch,
        t,
        json!({"action":"bot.binding.enable","version":1,"bot_id":bot,"trial_id":trial["target_id"],"expected":0}),
        Some(home),
    );
    assert_eq!(active["binding"]["status"], "verified");

    let sid = &nonce().unwrap()[..32];
    let goal = "核对库存；检查送货单";
    let draft = json!({"space":home,"id":sid,"generation":0,"goal":goal,
        "model":"auto","kind":"","sources":[],"message":null});
    let generation = store(t, Some(home), true, |db, _| {
        db.write_session(serde_json::from_value(draft).unwrap())
    })
    .unwrap();
    json!({"action":"assignment.request","bot_id":bot,"version":1,"expected":1,
        "session":sid,"generation":generation,"goal":goal})
}

#[test]
fn desktop_learning_lite_member_history_stays_private_with_bots_off() {
    let mut exercised = false;
    runtime::root::with_learning_profile(|root, ledger, version| {
        if version != 11 {
            return;
        }
        let mut t = Tasks::new(root, ledger.authority.clone());
        let owner = ledger.owner.clone();
        let home = &agent_proto::digest(&("task_space_v1", &owner, "home"))[..32];
        t.inner.lock().unwrap().attach(ledger);
        let base = t
            .call(json!({"op":"task_space_v1","create":false,"owner":owner}))
            .unwrap();
        let ui = Arc::new(Lite::automated().unwrap());
        let mut ch = Channel::new(Some(ui.clone()));
        ch.negotiate(&mut t, true, false, &mut base.clone());
        assert!(t.center_bots);
        let bot = &submit(
            &mut ch,
            &t,
            json!({"action":"bot.create","label":"清单助理"}),
            None,
        )["bot_id"];
        let request = checklist_assignment(&mut ch, &t, &ui, home, bot);
        submit(&mut ch, &t, request.clone(), Some(home));
        store(&t, Some(home), true, |db, _| db.checklist_drain()).unwrap();
        let list = json!({"op":"bot.read","space":home,"request":{"action":"assignment.list","bot_id":bot}});
        assert_eq!(
            rpc(&mut ch, &t, list).unwrap()["items"][0]["state"],
            "completed"
        );
        drop(ch);

        // Same workspace, learning on but no member capability. Ordinary
        // local history must still work, ruling out an empty, disabled list.
        let mut reader = Channel::new(Some(ui));
        let mut hello = base;
        reader.negotiate(&mut t, false, true, &mut hello);
        assert!(!t.center_bots);
        assert!(hello["learning_actions"]
            .as_array()
            .unwrap()
            .contains(&json!("history.correct")));
        accepted_checklist(&t, home, false);
        let history = json!({"op":"bot.read","space":home,"request":{"action":"history.list","domain":"project"}});
        let rows = rpc(&mut reader, &t, history).unwrap();
        assert_eq!(rows["items"].as_array().unwrap().len(), 1);
        assert_eq!(rows["items"][0]["text"], "核实场地；准备清单");
        exercised = true;
    });
    assert!(exercised);
}

#[test]
fn desktop_member_approval_replay_maintenance_and_connection_fences() {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    static WAIT: AtomicBool = AtomicBool::new(false);
    static SEEN: AtomicBool = AtomicBool::new(false);
    let ui = Arc::new(
        Lite::spawn(|q| {
            COUNT.fetch_add(1, Ordering::SeqCst);
            if WAIT.load(Ordering::Acquire) {
                SEEN.store(true, Ordering::Release);
                let start = Instant::now();
                while WAIT.load(Ordering::Acquire)
                    && q.live.load(Ordering::Acquire)
                    && start.elapsed() < Duration::from_secs(6)
                {
                    thread::sleep(Duration::from_millis(5))
                }
            }
            !q.text.contains("cancel-me")
        })
        .unwrap(),
    );
    let exercise = |root: &std::path::Path, ledger: runtime::Ledger, version: i64| {
        let mut t = Tasks::new(root, ledger.authority.clone());
        let owner = ledger.owner.clone();
        let home = &agent_proto::digest(&("task_space_v1", &owner, "home"))[..32];
        t.inner.lock().unwrap().attach(ledger);
        let mut hello = t
            .call(json!({"op":"task_space_v1","create":false,"owner":owner}))
            .unwrap();
        let mut ch = Channel::new(Some(ui.clone()));
        ch.negotiate(&mut t, true, false, &mut hello);
        assert_eq!(t.center_bots, version == 10);
        let list = json!({"op":"bot.read","request":{"action":"bot.list"}});
        if version != 10 {
            assert!(hello.get("bot_actions").is_none());
            assert_eq!(rpc(&mut ch, &t, list), Err(DENIED));
            return;
        }
        assert!(hex(hello["bot_workspace"].as_str().unwrap(), 64));
        assert!(hello["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("task_center_bot_v1")));
        let create = json!({"action":"bot.create","label":"清单助理"});
        let cancelled = prepare(
            &mut ch,
            &t,
            json!({"action":"bot.create","label":"cancel-me"}),
            None,
        )
        .unwrap();
        let declined = rpc(&mut ch, &t, cancelled.clone()).unwrap();
        assert_eq!(declined["status"], "rejected");
        assert_eq!(declined["request_digest"], cancelled["request_digest"]);
        assert_eq!(rpc(&mut ch, &t, cancelled), Err(STALE));
        assert_eq!(rpc(&mut ch, &t, list.clone()).unwrap()["items"], json!([]));

        // While Lite is waiting, reads still complete and retried commits share
        // this reservation. Disconnect and revocation never reuse a click.
        let ticket = prepare(&mut ch, &t, create.clone(), None).unwrap();
        let mut query = ticket.clone();
        query.as_object_mut().unwrap().remove("intent_ref");
        query["op"] = json!("operation.get");
        assert_eq!(
            rpc(&mut ch, &t, query.clone()).unwrap()["status"],
            "pending"
        );
        let mut forged = ticket.clone();
        forged["approved"] = json!(true);
        assert_eq!(rpc(&mut ch, &t, forged), Err(INVALID));
        WAIT.store(true, Ordering::Release);
        let (rx, tx) = io::pipe().unwrap();
        let out = Output::new(tx);
        assert!(ch
            .handle(&t, &ticket.to_string(), &out, "test")
            .unwrap()
            .is_none());
        drop(out);
        let start = Instant::now();
        while !SEEN.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(5))
        }
        assert!(SEEN.load(Ordering::Acquire));
        let pending = rpc(&mut ch, &t, query.clone()).unwrap();
        assert_eq!(pending["status"], "pending");
        assert_eq!(pending["request_digest"], ticket["request_digest"]);
        query["request_digest"] = json!(nonce().unwrap());
        assert_eq!(rpc(&mut ch, &t, query), Err("ERR_BOT_CONFLICT"));
        assert_eq!(
            rpc(&mut ch, &t, ticket.clone()).unwrap()["status"],
            "pending"
        );
        assert_eq!(rpc(&mut ch, &t, list).unwrap()["items"], json!([]));
        WAIT.store(false, Ordering::Release);
        let row: Value = serde_json::from_reader(rx).unwrap();
        let initial = &row["payload"]["ok"];
        assert_eq!(initial["status"], "accepted", "{row}");
        let bot = &initial["bot_id"];
        assert_eq!(rpc(&mut ch, &t, ticket.clone()).unwrap(), *initial);
        assert_eq!(COUNT.load(Ordering::SeqCst), 2);
        let ui = Arc::new(Lite::automated().unwrap());
        ch.ui = Some(ui.clone());
        let assignment = checklist_assignment(&mut ch, &t, &ui, home, bot);
        let delegated = prepare(&mut ch, &t, assignment.clone(), Some(home)).unwrap();
        let original = rpc(&mut ch, &t, delegated.clone()).unwrap();
        assert_eq!(original["status"], "accepted", "{original}");
        assert_eq!(rpc(&mut ch, &t, delegated.clone()).unwrap(), original);
        let read = json!({"op":"bot.read","space":home,"request":{"action":"assignment.list","bot_id":bot}});
        let start = Instant::now();
        let items = loop {
            let data = rpc(&mut ch, &t, read.clone()).unwrap();
            if data["items"][0]["state"] == "completed" {
                break data;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "{data}");
            thread::sleep(Duration::from_millis(100));
        };
        assert_eq!(items["items"].as_array().unwrap().len(), 1);
        assert_eq!(items["items"][0]["outcome"], "pending");
        let stale = prepare(&mut ch, &t, create.clone(), None).unwrap();
        t.disconnect();
        t.authority = t.authority.reconnect().unwrap();
        assert_eq!(rpc(&mut ch, &t, stale), Err(STALE));
        drop(ch);
        let mut ch = Channel::new(Some(ui.clone()));
        let mut maintenance = local_tasks::capabilities();
        ch.negotiate(&mut t, false, false, &mut maintenance);
        assert!(!t.center_bots);
        assert_eq!(maintenance["bot_workspace"], hello["bot_workspace"]);
        assert!(maintenance["bot_actions"]
            .as_array()
            .unwrap()
            .contains(&json!("bot.pause")));
        assert!(!maintenance["bot_actions"]
            .as_array()
            .unwrap()
            .contains(&json!("bot.resume")));
        assert_eq!(prepare(&mut ch, &t, create, None), Err(DENIED));
        assert_eq!(prepare(&mut ch, &t, assignment, Some(home)), Err(DENIED));
        assert_eq!(rpc(&mut ch, &t, read).unwrap(), items);
        let mut recovery = delegated;
        recovery.as_object_mut().unwrap().remove("intent_ref");
        recovery["op"] = json!("operation.get");
        assert_eq!(rpc(&mut ch, &t, recovery).unwrap(), original);
        let mut receipt = ticket;
        receipt.as_object_mut().unwrap().remove("intent_ref");
        receipt["op"] = json!("operation.get");
        assert_eq!(rpc(&mut ch, &t, receipt).unwrap(), *initial);
        let info = rpc(
            &mut ch,
            &t,
            json!({"op":"bot.read","request":{"action":"bot.get","bot_id":bot}}),
        )
        .unwrap();
        submit(
            &mut ch,
            &t,
            json!({"action":"bot.pause","bot_id":bot,"expected":info["control_epoch"]}),
            None,
        );
        assert_eq!(
            prepare(
                &mut ch,
                &t,
                json!({"action":"bot.resume","bot_id":bot,"expected":1}),
                None
            ),
            Err(DENIED)
        );
    };
    runtime::root::with_bot_profile_then(exercise, |_profile| {
        // Optional offline end-to-end check. Only the Rust fixture chooses
        // the profile. Neither installed applications nor user data are used.
        #[cfg(all(debug_assertions, feature = "runtime-isolation"))]
        if let Some(packages) = std::env::var_os("CENTAURUS_B2_DESKTOP_PAIR") {
            let desktop =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop");
            let result = std::process::Command::new("node.exe")
                .current_dir(desktop)
                .arg("test/botHistory.mjs")
                .arg("--isolated")
                .arg(std::env::var_os("CENTAURUS_TEST_DAEMON").unwrap())
                .arg(_profile)
                .arg(packages)
                .status()
                .unwrap();
            assert!(result.success(), "paired history check failed");
        }
    });
}
