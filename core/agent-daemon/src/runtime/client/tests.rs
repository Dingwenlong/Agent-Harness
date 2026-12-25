use super::*;
use crate::runtime::tests::Temp;
use std::fs;

fn session() -> Value {
    json!({"type":"session.describe","capabilities":["checklist.local.v1"],"client_id":"a".repeat(64),"registration_id":"b".repeat(32)})
}
fn project() -> Value {
    json!({"space":"c".repeat(32),"scope_id":"d".repeat(64),"recovery_revision":"e".repeat(64),
    "sessions":[{"id":"1".repeat(32),"session_ref":"2".repeat(32)}],
    "tasks":[{"id":"3".repeat(32),"task_ref":"4".repeat(32)}]})
}
fn command(v: Value) -> Command {
    parse(&v.to_string()).unwrap()
}
fn submit() -> Command {
    command(json!({"action":"submit","text":"内部清单","session_id":"1".repeat(32)}))
}
fn recover() -> Command {
    command(json!({"action":"recover"}))
}
#[test]
fn stdin_is_strict() {
    assert!(parse(r#"{"action":"open","action":"submit","text":"test"}"#).is_err());
    for v in [
        json!({"action":"open","approved":true}),
        json!({"action":"open","space":"../home"}),
        json!({"action":"submit","text":" \t"}),
        json!({"action":"submit","text":"a","session_id":null}),
        json!({"action":"submit","text":"a","session_ref":"1".repeat(32)}),
        json!({"action":"submit","text":"a","op_key":"2".repeat(32)}),
        json!({"action":"submit","text":"a","intent_summary":{}}),
        json!({"action":"get","task_id":"F".repeat(32)}),
        json!({"action":"takeover","task_id":"a".repeat(32),"control_epoch":1}),
        json!({"action":"release","task_id":"a".repeat(32)}),
        json!({"action":"release","space":"a".repeat(32),"task_id":"b".repeat(32),"control_epoch":1}),
        json!({"action":"hold","space":"a".repeat(32),"task_id":"b".repeat(32)}),
        json!({"action":"artifact","task_id":"a".repeat(32),"version":1}),
        json!({"action":"recover","text":"new input"}),
        json!({"action":"recover","slot":"a".repeat(64)}),
        json!({"action":"resolve_unknown"}),
        json!({"action":"resolve_unknown","slot":"a".repeat(32)}),
        json!({"action":"resolve_unknown","slot":"a".repeat(64),"text":"retry"}),
        json!({"action":"previous"}),
        json!({"action":"previous","session_id":"a".repeat(32),"text":"source"}),
        json!({"action":"only_this","space":"a".repeat(32),"session_id":"b".repeat(32)}),
        json!({"action":"find","text":"a".repeat(257)}),
        json!({"action":"find","text":"not\na\nquery"}),
        json!({"action":"submit","text":"submit","source_ref":"a".repeat(64)}),
        json!({"action":"find","session_id":"a".repeat(32)}),
    ] {
        assert!(parse(&v.to_string()).is_err())
    }
}
#[test]
fn encrypted_slots_are_immutable_and_bound_to_the_config() {
    let tmp = Temp::new();
    let other = Temp::new();
    let cfg = Config::open(Some(&tmp.0)).unwrap();
    let cfg2 = Config::open(Some(&other.0)).unwrap();
    let (s, p) = (session(), project());
    let j = Journal::new(&cfg, &s, &p).unwrap();
    let key = random(16).unwrap();
    let digest = random(32).unwrap();
    let (mut orig, first) = j.save("task.submit", &key, &digest).unwrap();
    assert!(first);
    assert_eq!(
        j.save("task.submit", &key, &digest).unwrap(),
        (j.read_all().unwrap().pop().unwrap(), false)
    );
    assert!(j.save("task.takeover", &key, &digest).is_err());
    assert!(j.save("task.submit", &key, &random(32).unwrap()).is_err());
    orig.request_digest = random(32).unwrap();
    assert!(j.clear(&orig).is_err());
    let mut s2 = s.clone();
    s2["registration_id"] = json!(random(16).unwrap());
    assert!(Journal::new(&cfg, &s2, &p)
        .unwrap()
        .save("task.submit", &key, &digest)
        .is_err());
    let only_slot = |cfg: &Config| {
        let dir = cfg
            .path
            .join("pending-native-v1")
            .read_dir()
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        dir.read_dir()
            .unwrap()
            .flatten()
            .find(|e| hex(&e.file_name().to_string_lossy(), 64))
            .unwrap()
            .path()
    };
    let src = only_slot(&cfg);
    let bytes = fs::read(&src).unwrap();
    assert!(!bytes.windows(key.len()).any(|w| w == key.as_bytes()));
    assert!(!bytes.windows(digest.len()).any(|w| w == digest.as_bytes()));
    let j2 = Journal::new(&cfg2, &s, &p).unwrap();
    j2.save("task.submit", &key, &digest).unwrap();
    fs::write(only_slot(&cfg2), bytes).unwrap();
    assert!(j2.read_all().is_err());
    s2["client_id"] = json!(random(32).unwrap());
    let mut p2 = p.clone();
    p2["scope_id"] = json!(random(32).unwrap());
    for (sess, pr) in [(&s2, &p), (&s, &p2)] {
        let isolated = Journal::new(&cfg, sess, pr).unwrap();
        assert!(isolated.read_all().unwrap().is_empty());
        assert!(isolated.save("task.takeover", &key, &digest).unwrap().1);
    }
    assert_eq!(j.read_all().unwrap().len(), 1);
}
#[test]
fn same_key_only_one_first_sender() {
    let tmp = Temp::new();
    let cfg = Config::open(Some(&tmp.0)).unwrap();
    let (s, p) = (session(), project());
    let j = Journal::new(&cfg, &s, &p).unwrap();
    let key = random(16).unwrap();
    let digest = random(32).unwrap();
    let race = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let save = || {
            race.wait();
            j.save("task.submit", &key, &digest).unwrap()
        };
        let a = scope.spawn(save);
        let b = save();
        let a = a.join().unwrap();
        assert_eq!(a.0, b.0);
        assert_ne!(a.1, b.1);
    });
}
fn staged(msg: &Value) -> Result<Value> {
    match msg["op"].as_str().unwrap() {
        "project.open" => Ok(project()),
        "input.stage" => {
            assert_eq!(msg["mode"], "existing");
            assert_eq!(msg["session_ref"], "2".repeat(32));
            Ok(json!({"input_ref":"5".repeat(32)}))
        }
        "task.prepare" => Ok(
            json!({"intent_ref":"6".repeat(32),"intent_summary":{"intent_version":1},"request_digest":"7".repeat(64)}),
        ),
        _ => panic!("unexpected operation"),
    }
}
#[test]
fn failed_durable_publish_never_sends() {
    let tmp = Temp::new();
    let cfg = Config::open(Some(&tmp.0)).unwrap();
    let s = session();
    let mut prepared = false;
    let result = execute(&cfg, &s, submit(), &mut |msg| {
        if msg["op"] == "task.prepare" {
            prepared = true;
            // Block only publication, after the preflight has already succeeded.
            let guard = cfg
                .path
                .join("pending-native-v1")
                .read_dir()
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path()
                .join("centaurus.lock");
            fs::remove_file(&guard).unwrap();
            fs::create_dir(guard).unwrap();
        }
        staged(&msg)
    });
    assert!(prepared && result.is_err())
}
#[test]
fn lost_reply_recovers_by_the_original_key_only() {
    let tmp = Temp::new();
    let cfg = Config::open(Some(&tmp.0)).unwrap();
    let (s, p) = (session(), project());
    let journal = Journal::new(&cfg, &s, &p).unwrap();
    let mut key = String::new();
    let result = execute(&cfg, &s, submit(), &mut |msg| {
        if msg["op"] == "task.prepare" {
            key = msg["op_key"].as_str().unwrap().into()
        }
        if msg["op"] == "task.submit" {
            assert_eq!(journal.read_all()?.len(), 1);
            assert_eq!(msg["op_key"], key);
            assert_eq!(msg["intent_summary"]["intent_version"], 1);
            return Err(DENIED);
        }
        staged(&msg)
    });
    assert_eq!(result, Err(DENIED));
    assert_eq!(
        execute(&cfg, &s, submit(), &mut |msg| {
            assert_eq!(msg["op"], "project.open");
            Ok(p.clone())
        }),
        Err("pending_operation")
    );
    let lookup = |reply: Value| {
        execute(&cfg, &s, recover(), &mut |msg| {
            if msg["op"] == "project.open" {
                return Ok(p.clone());
            }
            assert_eq!(
                msg,
                json!({"op":"operation.get","space":p["space"],"action":"task.submit","op_key":key,"request_digest":"7".repeat(64)})
            );
            Ok(reply.clone())
        })
    };
    assert_eq!(
        lookup(json!({"status":"unknown"})).unwrap()["receipts"][0]["status"],
        "unknown"
    );
    let mut accepted = json!({"status":"accepted","request_digest":"a".repeat(64),"task_id":"3".repeat(32),"task_ref":"4".repeat(32)});
    assert!(lookup(accepted.clone()).is_err());
    assert_eq!(journal.read_all().unwrap().len(), 1);
    accepted["request_digest"] = json!("7".repeat(64));
    assert_eq!(
        lookup(accepted).unwrap()["receipts"][0]["task_id"],
        "3".repeat(32)
    );
    assert!(journal.read_all().unwrap().is_empty());
}

#[test]
fn authoritative_precommit_rejection_allows_a_fresh_command() {
    let tmp = Temp::new();
    let cfg = Config::open(Some(&tmp.0)).unwrap();
    let (s, p) = (session(), project());
    let journal = Journal::new(&cfg, &s, &p).unwrap();
    let before_send = execute(&cfg, &s, submit(), &mut |msg| {
        if msg["op"] == "task.submit" {
            return Err(NOT_SENT);
        }
        staged(&msg)
    });
    assert_eq!(before_send, Err(DENIED));
    assert!(journal.read_all().unwrap().is_empty());
    let mut keys = vec![];
    for code in ["not_committed", "cancelled", "busy", "idempotency_conflict"] {
        let result = execute(&cfg, &s, submit(), &mut |msg| {
            if msg["op"] != "task.submit" {
                return staged(&msg);
            }
            keys.push(msg["op_key"].clone());
            let op = journal.read_all()?.pop().unwrap();
            // An in-flight first send pins the original ciphertext.
            assert!(journal.clear(&op).is_err());
            Ok(json!({"status":"rejected","code":code,"request_digest":msg["request_digest"]}))
        })
        .unwrap();
        assert_eq!(
            result,
            json!({"action":"task.submit","status":"rejected","code":code})
        );
        assert!(journal.read_all().unwrap().is_empty());
    }
    assert_ne!(keys[0], keys[1]);
    let invalid = execute(&cfg, &s, submit(), &mut |msg| {
        if msg["op"] != "task.submit" {
            return staged(&msg);
        }
        Ok(json!({"status":"rejected","code":"not_committed","request_digest":"1".repeat(64)}))
    });
    assert_eq!(invalid, Err(INVALID));
    assert_eq!(journal.read_all().unwrap().len(), 1);
}

#[test]
fn resolve_unknown_requires_the_same_snapshot_and_fresh_ledger_lookup() {
    let tmp = Temp::new();
    let cfg = Config::open(Some(&tmp.0)).unwrap();
    let (mut s, p) = (session(), project());
    s["capabilities"] = json!(["checklist.local.v1", "agent_dispatch_gate_v1"]);
    let journal = Journal::new(&cfg, &s, &p).unwrap();
    for action in ["task.submit", "task.takeover", "dispatch.release"] {
        let (op, _) = journal
            .save(action, &random(16).unwrap(), &random(32).unwrap())
            .unwrap();
        let call = |cmd, reply: Value, changed| {
            let mut opens = 0;
            execute(&cfg, &s, cmd, &mut |msg| {
                if msg["op"] == "project.open" {
                    opens += 1;
                    let mut current = p.clone();
                    if changed && opens > 1 {
                        current["recovery_revision"] = json!(random(32)?);
                    }
                    return Ok(current);
                }
                assert_eq!(
                    msg["op"],
                    if action == "dispatch.release" {
                        "dispatch.receipt"
                    } else {
                        "operation.get"
                    }
                );
                assert_eq!(msg["op_key"], op.op_key);
                assert_eq!(msg["request_digest"], op.request_digest);
                Ok(reply.clone())
            })
        };
        let unknown = json!({"status":"unknown","request_digest":op.request_digest});
        let review = call(recover(), unknown.clone(), false).unwrap();
        assert_eq!(review["project"], list(&p).unwrap());
        assert_eq!(review["project_revision"], p["recovery_revision"]);
        assert!(!review.to_string().contains(&op.op_key));
        assert!(!review.to_string().contains(&op.request_digest));
        let slot = id(&review["receipts"][0], "slot", 64).unwrap();
        let resolve = || command(json!({"action":"resolve_unknown","slot":slot}));
        assert_eq!(
            call(
                command(json!({"action":"resolve_unknown","slot":random(32).unwrap()})),
                unknown.clone(),
                false
            ),
            Err("pending_changed")
        );
        assert_eq!(
            call(resolve(), unknown.clone(), true),
            Err("pending_changed")
        );
        assert_eq!(
            call(resolve(), json!({"status":"unknown"}), false),
            Err("pending_changed")
        );
        assert_eq!(
            call(resolve(), json!({"status":"pending"}), false).unwrap()["status"],
            "pending"
        );
        let refused_read =
            json!({"status":"rejected","code":"busy","request_digest":op.request_digest});
        assert_eq!(call(resolve(), refused_read, false), Err(INVALID));
        assert_eq!(journal.read_all().unwrap().len(), 1);
        if action == "task.takeover" {
            // A late receipt always wins over the attempted acknowledgement.
            let confirmed = json!({"status":"accepted","task_id":"3".repeat(32),"task_ref":"4".repeat(32),"request_digest":op.request_digest});
            let result = call(resolve(), confirmed, false).unwrap();
            assert_eq!(result["status"], "accepted");
            assert!(result.get("cleared").is_none());
        } else {
            assert_eq!(
                call(resolve(), unknown.clone(), false).unwrap(),
                json!({"action":action,"status":"unknown","cleared":true})
            );
        }
        assert!(journal.read_all().unwrap().is_empty());
        assert_eq!(call(resolve(), unknown, false), Err("pending_changed"));
    }
}

#[test]
fn crash_after_publish_recovers_in_another_process() {
    use std::process::{Command as Process, Stdio};
    const CHILD: &str = "runtime::client::tests::crash_after_publish_recovers_in_another_process";
    const MARKER: &str = "checklist-crash-fixture";
    if std::env::args().any(|s| s == MARKER) {
        let app = PathBuf::from(line(&mut io::stdin().lock(), 32768).unwrap());
        assert_eq!(app.parent(), Some(std::env::temp_dir().as_path()));
        let cfg = Config::open(Some(&app)).unwrap();
        // Stop without destructors at the wire boundary, before a reply.
        let _ = execute(&cfg, &session(), submit(), &mut |msg| {
            if msg["op"] == "task.submit" {
                println!("ORIGINAL={}", msg["op_key"].as_str().unwrap());
                io::stdout().flush().unwrap();
                std::process::exit(23)
            }
            staged(&msg)
        });
        panic!("missing first send")
    }
    let tmp = Temp::new();
    let mut child = Process::new(std::env::current_exe().unwrap())
        .args(["--exact", CHILD, MARKER, "--nocapture", "--test-threads=1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{}", tmp.0.display()).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(23));
    let stdout = String::from_utf8(output.stdout).unwrap();
    let key = stdout
        .split_once("ORIGINAL=")
        .unwrap()
        .1
        .lines()
        .next()
        .unwrap()
        .trim();
    assert!(hex(key, 32));
    let cfg = Config::open(Some(&tmp.0)).unwrap();
    let result=execute(&cfg,&session(),recover(),&mut |msg|{
        if msg["op"]=="project.open"{return Ok(project())}
        assert_eq!(msg["op"],"operation.get");
        assert_eq!(msg["op_key"],key);
        assert_eq!(msg["request_digest"],"7".repeat(64));
        Ok(json!({"status":"accepted","task_ref":"4".repeat(32),"task_id":"3".repeat(32),"request_digest":msg["request_digest"]}))
    }).unwrap();
    assert_eq!(result["receipts"][0]["task_id"], "3".repeat(32));
    assert!(Journal::new(&cfg, &session(), &project())
        .unwrap()
        .read_all()
        .unwrap()
        .is_empty())
}

#[test]
fn pagination_and_exact_artifact_version() {
    let tmp = Temp::new();
    let cfg = Config::open(Some(&tmp.0)).unwrap();
    let pages = |msg: &Value| -> Result<Value> {
        assert_eq!(msg["op"], "project.open");
        let mut page = project();
        page["after_task"] = if msg["after_task"].is_null() {
            json!("f".repeat(32))
        } else if msg["after_task"] == "f".repeat(32) {
            json!("d".repeat(32))
        } else {
            assert_eq!(msg["after_task"], "d".repeat(32));
            page["tasks"] = json!([{"id":"6".repeat(32),"task_ref":"8".repeat(32)}]);
            Value::Null
        };
        Ok(page)
    };
    let list = execute(
        &cfg,
        &session(),
        command(json!({"action":"open","page":3})),
        &mut |msg| pages(&msg),
    )
    .unwrap();
    assert_eq!(
        list,
        json!({"space":"c".repeat(32),"sessions":[],"tasks":["6".repeat(32)],"more_tasks":false,"more_sessions":false})
    );
    for version in [1, 2] {
        let cmd = command(
            json!({"action":"artifact","task_id":"6".repeat(32),"version":1,"hash":"a".repeat(64)}),
        );
        let result = execute(&cfg, &session(), cmd, &mut |msg| {
            if msg["op"] == "project.open" {
                return pages(&msg);
            }
            assert_eq!(msg["task_ref"], "8".repeat(32));
            assert_eq!(msg["version"], 1);
            Ok(json!({"output":"本机清单","version":version,"hash":"a".repeat(64)}))
        });
        assert_eq!(result.is_ok(), version == 1)
    }
}
#[test]
fn cancelled_submit_and_takeover_never_expose_renewal_proof() {
    let tmp = Temp::new();
    let cfg = Config::open(Some(&tmp.0)).unwrap();
    let (s, p) = (session(), project());
    let journal = Journal::new(&cfg, &s, &p).unwrap();
    let cancel=execute(&cfg,&s,submit(),&mut |msg|{
        if msg["op"]=="task.submit"{return Ok(json!({"status":"rejected","request_digest":msg["request_digest"],"code":"cancelled"}))}
        staged(&msg)
    }).unwrap();
    assert_eq!(cancel["status"], "rejected");
    assert!(journal.read_all().unwrap().is_empty());
    let task = "3".repeat(32);
    let mut calls = vec![];
    let mut key = String::new();
    let proof = random(32).unwrap();
    let out=execute(&cfg,&s,command(json!({"action":"takeover","task_id":task})),&mut |msg|{
        let op=msg["op"].as_str().unwrap();
        calls.push(op.to_string());
        match op{
            "project.open"=>Ok(p.clone()),
            "task.get" if msg["takeover_op_key"].is_string()=>{
                key=msg["takeover_op_key"].as_str().unwrap().into();
                Ok(json!({"task_id":task,"task_revision":3,"gate_revision":1,"control_epoch":2,"run_ref":"8".repeat(64),"request_digest":"9".repeat(64)}))
            }
            "task.takeover"=>{
                let op=journal.read_all()?.pop().unwrap();
                assert_eq!(op.action,"task.takeover");
                assert_eq!(op.op_key,key);
                assert_eq!(msg["expected_control_epoch"],2);
                assert_eq!(msg["expected_task_revision"],3);
                assert_eq!(msg["expected_gate_revision"],1);
                Ok(json!({"status":"accepted","task_id":task,"task_ref":"4".repeat(32),"request_digest":op.request_digest,"foreground":{"run_ref":"8".repeat(64),"control_epoch":3,"renewal_proof":proof}}))
            }
            "task.get" if calls.len()==4=>Ok(json!({"task_id":task,"state":"needs_review","recovery_state":"in_flight"})),
            "task.get"=>Ok(json!({"task_id":task,"state":"completed","version":1,"hash":"a".repeat(64)})),
            "run.release"=>{assert_eq!(msg,json!({"op":"run.release","run_ref":"8".repeat(64),"control_epoch":3}));Ok(json!({"status":"ok"}))},
            _=>panic!("unexpected operation"),
        }
    }).unwrap();
    assert_eq!(
        calls,
        [
            "project.open",
            "task.get",
            "task.takeover",
            "task.get",
            "task.get",
            "run.release"
        ]
    );
    assert_eq!(out["task"]["state"], "completed");
    assert!(!out.to_string().contains(&proof));
    assert!(journal.read_all().unwrap().is_empty());
}

#[test]
fn restricted_release_and_recovery_never_acquire_a_lease() {
    let tmp = Temp::new();
    let cfg = Config::open(Some(&tmp.0)).unwrap();
    let (mut s, p) = (session(), project());
    let task = "3".repeat(32);
    let cmd = || command(json!({"action":"release","space":p["space"],"task_id":task}));
    assert_eq!(
        execute(&cfg, &s, cmd(), &mut |_| panic!("unnegotiated gate")),
        Err("capability_unavailable")
    );
    s["capabilities"] = json!(["checklist.local.v1", "agent_dispatch_gate_v1"]);
    let journal = Journal::new(&cfg, &s, &p).unwrap();
    let digest = random(32).unwrap();
    let success = json!({"status":"accepted","task_id":task,"request_digest":digest,"task_ref":"d".repeat(32),"gate_revision":2,"held":false});
    for lose_reply in [true, false] {
        let mut key = String::new();
        let response = execute(
            &cfg,
            &s,
            cmd(),
            &mut |msg| match msg["op"].as_str().unwrap() {
                "project.open" => Ok(p.clone()),
                "dispatch.inspect" => {
                    key = msg["op_key"].as_str().unwrap().to_string();
                    assert_eq!(msg["task_ref"], "4".repeat(32));
                    Ok(json!({"task_id":task,"request_digest":digest,"control_epoch":3}))
                }
                "dispatch.release" => {
                    let pending = journal.read_all()?.pop().unwrap();
                    assert_eq!(pending.action, "dispatch.release");
                    assert_eq!(pending.op_key, key);
                    assert_eq!(
                        msg,
                        json!({"op":"dispatch.release","op_key":key,
                        "task_ref":"4".repeat(32),"space":p["space"],"control_epoch":3,"request_digest":digest})
                    );
                    if lose_reply {
                        Err(DENIED)
                    } else {
                        Ok(success.clone())
                    }
                }
                _ => panic!("release attempted another action"),
            },
        );
        if lose_reply {
            assert_eq!(response, Err(DENIED));
            assert_eq!(
                execute(&cfg, &session(), recover(), &mut |msg| {
                    assert_eq!(msg["op"], "project.open");
                    Ok(p.clone())
                }),
                Err("capability_unavailable")
            );
            let recovered=execute(&cfg,&s,recover(),&mut |msg|{
                if msg["op"]=="project.open"{return Ok(p.clone())}
                assert_eq!(msg,json!({"op":"dispatch.receipt","space":p["space"],"op_key":key,"request_digest":digest}));
                Ok(success.clone())
            }).unwrap();
            assert_eq!(recovered["receipts"][0]["task_id"], task)
        } else {
            assert_eq!(response.unwrap()["task_id"], task)
        }
        assert!(journal.read_all().unwrap().is_empty())
    }
}
