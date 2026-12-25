use super::*;
use crate::runtime::tests::Temp;

mod occurrence;
mod streams;

fn fixture(tmp: &Temp, app: &Temp, lite: lite::Lite) -> (File, Grant, Host) {
    let root = tmp.root();
    let _lock = root.lock().unwrap();
    let ledger = root::init(&root, None).unwrap();
    let until = registry::now().unwrap() + registry::TTL;
    let grant = Grant {
        project: None,
        history: false,
        id: random(16).unwrap(),
        until,
        epoch: 1,
        state: "active".into(),
        checklist: true,
    };
    let service = Arc::new(Mutex::new(crate::local_tasks::Service::new(
        root.path.join("project-tasks/tasks.sqlite3"),
    )));
    let host = Host::with_ui(
        &root,
        &ledger,
        Config::open(Some(&app.0)).unwrap(),
        "standalone",
        Default::default(),
        lite,
        service.clone(),
    )
    .unwrap();
    service.lock().unwrap().attach(ledger);
    (_lock, grant, host)
}

fn connect<'a>(host: &'a Host, grant: &Grant) -> Session<'a> {
    let actor = host
        .shared
        .authority
        .connect(&grant.id, 1, grant.until as u64)
        .unwrap();
    Session {
        state: &host.shared,
        grant: grant.clone(),
        pid: std::process::id(),
        actor,
        view: View::default(),
    }
}

// Count actual server-side challenge admissions, not client button clicks.
#[test]
fn repeated_submit_uses_the_durable_receipt_without_a_second_window() {
    use std::sync::atomic::AtomicUsize;
    static QUESTIONS: AtomicUsize = AtomicUsize::new(0);
    let tmp = Temp::new();
    let app = Temp::new();
    let lite = lite::Lite::spawn(|_| {
        QUESTIONS.fetch_add(1, Ordering::AcqRel);
        true
    })
    .unwrap();
    let (_guard, grant, mut host) = fixture(&tmp, &app, lite);
    let start = || connect(&host, &grant);
    let mut first = start();
    let project = first.project(None, None, None).unwrap();
    let space = project["space"].as_str().unwrap().to_owned();
    // Existing checklist registrations do not inherit the history capability.
    let query = serde_json::from_value(json!({"op":"conversation.find","query":{
        "mode":"search","project_ref":space,"limit":1
    }}))
    .unwrap();
    assert_eq!(
        first.handle(query).unwrap(),
        json!({"type":"error","code":"unavailable"})
    );
    let key = random(16).unwrap();
    let stage = first
        .handle(Frame::Stage {
            space: space.clone(),
            text: "检查设备；核对清单".into(),
            mode: "new".into(),
            session_ref: None,
        })
        .unwrap();
    let input = stage["input_ref"].as_str().unwrap();
    let expired_key = random(16).unwrap();
    let expired = first
        .prepare(space.clone(), input.into(), expired_key.clone())
        .unwrap();
    first.view.intent.as_mut().unwrap().until = Instant::now();
    let rejection = first
        .handle(Frame::Submit {
            space: space.clone(),
            intent_ref: expired["intent_ref"].as_str().unwrap().to_owned(),
            request_digest: expired["request_digest"].as_str().unwrap().to_owned(),
            intent_summary: expired["intent_summary"].clone(),
            op_key: expired_key,
        })
        .unwrap();
    assert_eq!(
        rejection,
        json!({"status":"rejected","request_digest":expired["request_digest"],"code":"not_committed"})
    );
    let busy_key = random(16).unwrap();
    let busy = first
        .prepare(space.clone(), input.into(), busy_key.clone())
        .unwrap();
    let budget = host.shared.limits.queued(28 * 1024 * 1024).unwrap();
    let refused = first
        .handle(Frame::Submit {
            space: space.clone(),
            intent_ref: busy["intent_ref"].as_str().unwrap().to_owned(),
            request_digest: busy["request_digest"].as_str().unwrap().to_owned(),
            intent_summary: busy["intent_summary"].clone(),
            op_key: busy_key,
        })
        .unwrap();
    drop(budget);
    assert_eq!(
        refused,
        json!({"status":"rejected","request_digest":busy["request_digest"],"code":"busy"})
    );
    let lookup = |action: &str, digest: &str| Frame::Operation {
        space: space.clone(),
        action: action.into(),
        op_key: key.clone(),
        request_digest: digest.into(),
    };
    for action in ["dispatch.hold", "release", "settings.locale.set"] {
        assert_eq!(
            first.handle(lookup(action, &random(32).unwrap())),
            Err(INVALID)
        );
    }
    for (action, domain) in [
        ("task.submit", "r1-submit-v1"),
        ("task.takeover", "r1-takeover-key-v1"),
        ("dispatch.release", "r1-dispatch-key-v1"),
    ] {
        let digest = random(32).unwrap();
        let work = &host.shared.work;
        let reservation =
            local::operation_key(&first.actor, &work.owner, &space, &key, action, domain);
        work.pending
            .lock()
            .unwrap()
            .insert(reservation.clone(), digest.clone());
        let check = |conn: &mut Session<'_>, expected: Value| {
            assert_eq!(conn.handle(lookup(action, &digest)).unwrap(), expected);
            if action == "dispatch.release" {
                let legacy = Frame::DispatchReceipt {
                    space: space.clone(),
                    op_key: key.clone(),
                    request_digest: digest.clone(),
                };
                assert_eq!(conn.handle(legacy).unwrap(), expected);
            }
        };
        check(&mut first, json!({"status":"pending"}));
        assert!(first.handle(lookup(action, &random(32).unwrap())).is_err());
        work.pending.lock().unwrap().remove(&reservation);
        check(
            &mut first,
            json!({"status":"unknown","request_digest":digest}),
        );
    }
    let preview = first
        .prepare(space.clone(), input.into(), key.clone())
        .unwrap();
    assert!(preview.get("turn").is_none());
    assert!(first
        .prepare(space.clone(), input.into(), random(16).unwrap())
        .is_err());
    let submit = |op_key: String| Frame::Submit {
        space: space.clone(),
        intent_ref: preview["intent_ref"].as_str().unwrap().to_owned(),
        request_digest: preview["request_digest"].as_str().unwrap().to_owned(),
        intent_summary: preview["intent_summary"].clone(),
        op_key,
    };
    let conflict = json!({"status":"rejected","code":"idempotency_conflict","request_digest":preview["request_digest"]});
    assert_eq!(first.handle(submit(random(16).unwrap())).unwrap(), conflict);
    let reservation = local::submission_key(&first.actor, &host.shared.work.owner, &space, &key);
    host.shared
        .work
        .pending
        .lock()
        .unwrap()
        .insert(reservation.clone(), random(32).unwrap());
    assert_eq!(first.handle(submit(key.clone())).unwrap(), conflict);
    host.shared
        .work
        .pending
        .lock()
        .unwrap()
        .remove(&reservation);
    assert_eq!(QUESTIONS.load(Ordering::Acquire), 0);
    let result = first.handle(submit(key.clone())).unwrap();
    assert!(result["foreground"].is_object());
    let mut second = start();
    second.project(None, None, None).unwrap();
    let replay = second.handle(submit(key.clone())).unwrap();
    assert_eq!(replay["task_id"], result["task_id"]);
    assert_ne!(replay["task_ref"], result["task_ref"]);
    assert!(replay.get("foreground").is_none());
    let mut collision = submit(key.clone());
    let other = random(32).unwrap();
    if let Frame::Submit { request_digest, .. } = &mut collision {
        *request_digest = other.clone();
    }
    assert_eq!(
        second.handle(collision).unwrap(),
        json!({"status":"rejected","code":"idempotency_conflict","request_digest":other})
    );
    let again = first.handle(submit(key)).unwrap();
    assert_eq!(again["revision"], 1);
    assert!(again.get("foreground").is_none());
    assert_eq!(QUESTIONS.load(Ordering::Acquire), 1);
    host.shared.work.drain().unwrap();
    first.actor.disconnect();
    second.actor.disconnect();
    host.stop().unwrap();
}

// Drive the native caller's real DPAPI journal and the server's WAL reader,
// Lite queue and writer. Only transport is replaced, to interleave a change
// after prepare and before the first (and only) write frame.
#[test]
fn deadline_missing_context_and_changed_tail_allow_explicit_resubmission() {
    use crate::runtime::client::exercise;
    static DISPLAYED: AtomicBool = AtomicBool::new(false);
    let tmp = Temp::new();
    let app = Temp::new();
    let lite = lite::Lite::spawn(|q| {
        if q.until < Instant::now() + Duration::from_secs(3) {
            DISPLAYED.store(true, Ordering::Release);
            // Let an already displayed question expire before the reply.
            thread::sleep(q.until.saturating_duration_since(Instant::now()));
        }
        true
    })
    .unwrap();
    let (_guard, grant, mut host) = fixture(&tmp, &app, lite);
    let config = Config::open(Some(&app.0)).unwrap();
    let description = json!({"type":"session.describe","capabilities":["checklist.local.v1"],
        "client_id":random(32).unwrap(),"registration_id":grant.id});
    let orphan = tmp.0.join("content.binding");
    let run = |input: &Value, change: &str| {
        let mut channel = connect(&host, &grant);
        let mut sends = 0;
        let result = exercise(&config, &description, input.clone(), &mut |msg| {
            if msg["op"] == "task.submit" {
                sends += 1;
                let space = msg["space"].as_str().unwrap();
                match change {
                    "deadline" => {
                        channel.view.intent.as_mut().unwrap().until = Instant::now() + Duration::from_millis(750);
                    }
                    "missing_context" => {
                        std::fs::write(&orphan, []).unwrap();
                        let mut service = host.shared.work.service.lock().unwrap();
                        let db = service.checklist().unwrap();
                        assert!(matches!(db.prepare_checklist(&channel.actor, space, None, "检查材料", &random(16)?, &random(16)?),
                            Err("required_context_unavailable")));
                    }
                    "tail" => {
                        let sid = input["session_id"].as_str().unwrap();
                        let mut service = host.shared.work.service.lock().unwrap();
                        let db = service.checklist().unwrap();
                        let current = db.open_session(space, sid, None).unwrap();
                        let update = json!({"space":space,"id":sid,"generation":current["generation"],
                            "goal":"","kind":"","model":"auto","sources":[],
                            "message":{"goal":"插入下一轮","response":"已记录","edit":false}});
                        db.write_session(serde_json::from_value(update).unwrap()).unwrap();
                    }
                    "" => {}
                    _ => unreachable!(),
                }
            }
            channel.handle(serde_json::from_value(msg).unwrap())
        }).unwrap();
        channel.actor.disconnect();
        assert_eq!(sends, usize::from(input["action"] == "submit"));
        result
    };
    let mut submit = json!({"action":"submit","text":"检查设备；核对清单"});
    let recover = json!({"action":"recover"});
    for (index, change) in ["deadline", "missing_context", "tail"]
        .into_iter()
        .enumerate()
    {
        let denied = run(&submit, change);
        if change == "missing_context" {
            std::fs::remove_file(&orphan).unwrap();
        }
        assert_eq!(denied["status"], "rejected", "{change}: {denied}");
        assert_eq!(
            denied["code"],
            if change == "deadline" {
                "cancelled"
            } else {
                "not_committed"
            }
        );
        assert_eq!(host.shared.work.accepted.lock().unwrap().len(), index);
        assert_eq!(run(&recover, "")["receipts"], json!([]));
        let retry = run(&submit, "");
        assert_eq!(retry["status"], "accepted", "{change}: {retry}");
        assert_eq!(host.shared.work.accepted.lock().unwrap().len(), index + 1);
        submit["session_id"] = retry["session_id"].clone();
    }
    assert!(DISPLAYED.load(Ordering::Acquire));
    host.stop().unwrap();
}
