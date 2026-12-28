//! Real Windows pipes, profile lock, task store, journal and kernel. The
//! test binary acts as the verified desktop peer and the model is offline.
use super::*;
use crate::{
    desktop::{connection, exclusive, Output, Tasks},
    personal::{vault::secure, Leases},
};
use agent_kernel::orchestration::{self, Host};
use agent_storage::local_tasks::authority::{Background, ExecutionAuthority};
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
};
const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const CLIENT: &str = "CENT_TEST_HANDOFF_CLIENT";

struct Profile(PathBuf);
impl Profile {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("项目 交接 {}", unique().unwrap()));
        // The system temp directory may grant other principals access. Use
        // the same private ACL as runtime fixtures, never weaken root checks.
        secure::create_new_private(&dir).unwrap();
        let profile = Self(dir);
        secure::create_new_private(&profile.0.join("project-tasks")).unwrap();
        profile
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Offline {
    core: Tasks,
    active: Value,
    detached: mpsc::Receiver<()>,
    started: mpsc::Sender<()>,
    round: usize,
    hold_receipt: bool,
    controlled: bool,
}

fn decision(active: &Value, mut gate: Value, hold: bool) -> Value {
    assert_eq!(gate["action"], if hold { "hold" } else { "release" });
    gate["space"] = active["space"].clone();
    gate["id"] = active["id"].clone();
    gate["op_key"] = json!(&unique().unwrap()[..32]);
    gate["op"] = json!("dispatch.prepare");
    gate["explanation_version"] = json!(1);
    gate
}
fn confirm(prepared: &Value, action: &str) -> Value {
    json!({"op":format!("dispatch.{action}"),"challenge_id":prepared["challenge_id"],
        "request_digest":prepared["request_digest"],
        "presentation_digest":crate::desktop::execution::presentation(prepared, action)})
}
impl Host for Offline {
    fn live(&self) -> bool {
        true
    }
    fn before_send(&mut self) -> Result<()> {
        if self.controlled {
            self.core.call(json!({"op":"loop.mark","space":self.active["space"],"id":self.active["id"],"stage":"sending"}))?;
        }
        Ok(())
    }
    fn local(&mut self, op: Value) -> Result<Value> {
        if op["op"] == "loop.start" {
            let grant = Background {
                session: self.active["session"].as_str().unwrap().into(),
                id: self.active["id"].as_str().unwrap().into(),
                approval: unique()?,
                remaining: 6,
                expires_at_ms: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_millis() as u64
                    + 600_000,
            };
            if self.controlled {
                return self.core.start_loop(op, grant).map(|r| r.0);
            }
            // Keep the pre-C2 in-memory pause/stop regression on the very
            // same background authority and transaction as the C2 path.
            return self
                .core
                .inner
                .lock()
                .unwrap()
                .store_mut()?
                .start_background_loop(
                    op["space"].as_str().unwrap(),
                    op["id"].as_str().unwrap(),
                    vec![],
                    false,
                    self.core.authority.clone(),
                    grant,
                )
                .map(|r| r.0);
        }
        let source = op["op"] == "loop.source";
        let settled = op["op"] == "loop.mark" && op["stage"] == "completed" && op["step"] == 1;
        let mut result = self.core.call(op)?;
        if settled {
            // In the settled case wait for the durable model receipt, not a
            // timer whose ordering changes on busy build machines.
            self.started.send(()).unwrap();
        }
        if source {
            result["session"] = self.active["session"].clone();
        }
        Ok(result)
    }
    fn rpc(&mut self, method: &str, _: Value) -> Result<Value> {
        match method {
            "text.loop_open" => Ok(json!({"ready":true})),
            "text.loop_step" => {
                self.round += 1;
                if self.round == 1 {
                    if self.controlled {
                        let view=self.core.call(json!({"op":"dispatch.inspect","space":self.active["space"],"id":self.active["id"]}))?;
                        let hold = decision(&self.active, view["dispatch"].clone(), true);
                        let prepared = self.core.dispatch(&hold.to_string())?;
                        assert_eq!(
                            self.core
                                .dispatch(&confirm(&prepared, "hold").to_string())?["decided"],
                            2
                        );
                    } else {
                        let hold = json!({"op":"agent.hold","space":self.active["space"],"id":self.active["id"],"paused":true});
                        assert_eq!(self.core.control.command(&hold.to_string())?, true);
                    }
                    // The grant has now been committed with its exact run.
                    // Close while the first reply has yet to arrive.
                    self.started.send(()).unwrap();
                    self.detached.recv_timeout(LIMIT).unwrap();
                    if self.hold_receipt {
                        self.started.send(()).unwrap();
                    }
                }
                Ok(json!({"status":"running","id":format!("{:032x}",self.round)}))
            }
            "text.loop_result" if self.hold_receipt => Ok(json!({"status":"running"})),
            "text.loop_result" => Ok(
                json!({"status":"done","action":(["inspect","prepare","verify","finish"][self.round-1])}),
            ),
            "text.stop" => Ok(Value::Null),
            _ => Err(CLOSED),
        }
    }
}
fn command(stream: &mut BufReader<File>, cmd: Value) -> Value {
    send(stream, "tasks", cmd)
}

#[test]
fn dispatch_rejection_only_attests_the_consumed_losing_challenge() {
    let profile = Profile::new();
    let core = Tasks::new(
        &profile.0,
        ExecutionAuthority::desktop("test", OWNER).unwrap(),
    );
    let call = |op| core.call(op).unwrap();
    call(json!({"op":"task_space_v1","owner":OWNER,"create":true}));
    let space = call(json!({"op":"space.list"}))["home"].clone();
    let session = "1".repeat(32);
    let id = "2".repeat(32);
    let goal = "整理清单；核对暂停";
    let generation = call(
        json!({"op":"session.save","input":{"space":space,"id":session,
        "generation":0,"goal":"","model":"auto","kind":"","sources":[],
        "message":{"goal":goal,"response":"整理清单","edit":false}}}),
    );
    let draft = json!({"space":space,"session":session,"id":id,"revision":1,"generation":generation,
        "goal":goal,"mode":"work","action":"checklist","sources":[]});
    let preview = call(json!({"op":"task.mode.preview","draft":draft}));
    call(json!({"op":"task.mode.submit","draft":draft,"digest":preview["digest"]}));
    let view = call(json!({"op":"dispatch.inspect","space":space,"id":id}));
    let prepare = || {
        let op = decision(&draft, view["dispatch"].clone(), true);
        core.dispatch(&op.to_string()).unwrap()
    };
    let first = prepare();
    let second = prepare();
    let winner = confirm(&first, "hold").to_string();
    let loser = confirm(&second, "hold").to_string();
    assert_eq!(core.dispatch(&winner).unwrap()["decided"], 2);
    assert_eq!(
        core.dispatch(&loser).unwrap(),
        json!({"status":"rejected","challenge_id":second["challenge_id"],
            "request_digest":second["request_digest"]})
    );
    // A replay can be a lost reply. Neither used challenge proves rejection.
    assert!(core.dispatch(&winner).is_err());
    assert!(core.dispatch(&loser).is_err());
}

#[test]
fn revoked_plan_keeps_one_reserved_receipt_without_reviving_execution_or_cancelling() {
    use agent_storage::local_tasks::authority::RELEASED;
    let profile = Profile::new();
    let core = Tasks::new(
        &profile.0,
        ExecutionAuthority::desktop("test", OWNER).unwrap(),
    );
    core.call(json!({"op":"task_space_v1","owner":OWNER,"create":true}))
        .unwrap();
    let plan = core
        .call(json!({"op":"plan.save","plan":{"origin":"d".repeat(64),
        "goal":"核对清单","answer":r#"[["checklist","发布准备",["核对包名"]]]"#}}))
        .unwrap();
    let (space, id) = (&plan["space"], &plan["id"]);
    let start = json!({"op":"loop.start","space":space,"id":id,"sources":[]});
    let source = json!({"op":"loop.source","space":space,"id":id});
    let grant = Background {
        id: id.as_str().unwrap().into(),
        session: plan["session"].as_str().unwrap().into(),
        approval: unique().unwrap(),
        remaining: 6,
        expires_at_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64
            + 600_000,
    };
    let mut invalid = grant.clone();
    invalid.session = "b".repeat(32);
    core.call(source.clone()).unwrap();
    assert!(core.start_loop(start.clone(), invalid).is_err());
    assert!(core.background().is_none());
    core.call(source).unwrap();
    core.start_loop(start, grant).unwrap();
    let mark = |stage: &str| json!({"op":"loop.mark","space":space,"id":id,"stage":stage,"step":1});
    core.call(mark("request")).unwrap();
    let mut observer = core.clone();
    observer.authority = core.authority.reconnect().unwrap();
    assert_eq!(observer.call(mark("sending")), Err(RELEASED));
    core.authority.disconnect();
    assert!(core.call(mark("sending")).is_ok());
    core.authority
        .revoke(core.authority.registration(), 1)
        .unwrap();
    assert!(core.background().is_none());
    assert_eq!(core.call(mark("sending")), Err(RELEASED));
    core.call(mark("completed")).unwrap();
    assert!(core.call(mark("completed")).is_err());
    let stop = json!({"op":"loop.step","space":space,"id":id,"action":"stop"});
    assert_eq!(core.call(stop), Err(RELEASED));
    let db = rusqlite::Connection::open_with_flags(
        &core.path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let state: (String, i64) = db
        .query_row(
            "SELECT t.state,count(*) FROM tasks t
        JOIN tool_journal j USING(owner_id,space_id,task_id)
        WHERE t.task_id=? AND j.state='completed'",
            [id.as_str().unwrap()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(state, ("running".into(), 1));
}
fn send(stream: &mut BufReader<File>, lane: &str, cmd: Value) -> Value {
    let request = "00000000-0000-4000-8000-".to_owned() + &unique().unwrap()[..12];
    let frame = json!({"lane":lane,"id":request,"payload":cmd});
    writeln!(stream.get_mut(), "{frame}").unwrap();
    let mut line = String::new();
    stream.read_line(&mut line).unwrap();
    let frame: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(frame["id"], request);
    frame["payload"].clone()
}
fn controller(root: &Path, mode: &str) {
    let stop = !matches!(mode, "resume" | "dispatch");
    let mut hello = Vec::new();
    assert!(introduce(root, std::process::id(), &mut hello)
        .unwrap()
        .is_none());
    let ticket: Value = serde_json::from_slice(&hello).unwrap();
    let path = data(ticket["connect"].as_str().unwrap());
    let mut stream = BufReader::new(connect(&path).unwrap());
    let mut proof = String::new();
    stream.read_line(&mut proof).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&proof).unwrap()["proof"],
        ticket["proof"]
    );
    assert!(connect(&path).is_err());
    assert_eq!(
        send(&mut stream, "studio", json!({"op":"state"}))["error"],
        "ERR_SCOPE_INVALID"
    );
    assert!(!root.join("content").exists());
    assert!(command(&mut stream, json!({"op":"space.list"}))["error"].is_string());
    assert!(command(
        &mut stream,
        json!({"op":"task_space_v1","create":false,"owner":"0".repeat(32)})
    )["error"]
        .is_string());
    assert!(command(
        &mut stream,
        json!({"op":"task_space_v1","create":true,"owner":OWNER})
    )["error"]
        .is_string());
    let bound = command(
        &mut stream,
        json!({"op":"task_space_v1","create":false,"owner":OWNER}),
    );
    let active = &bound["ok"]["active"];
    let (space, id) = (&active["space"], &active["id"]);
    assert!(space.is_string() && id.is_string());
    assert!(bound["ok"]["capabilities"]
        .as_array()
        .unwrap()
        .contains(&json!("agent_console_events_v1")));
    let filter = json!({"group":"all","mode":"all","query":""});
    let snapshot = command(
        &mut stream,
        json!({"op":"console.snapshot","watch":true,"space":space,"filter":filter}),
    );
    let w = &snapshot["ok"]["watch"];
    let subscribed = command(
        &mut stream,
        json!({"op":"console.subscribe","anchor":w["anchor"],"after":w["head"]}),
    );
    assert!(subscribed["ok"]["subscription"].is_string(), "{subscribed}");
    let inspect = command(
        &mut stream,
        json!({"op":"console.detail","anchor":w["anchor"],"space":space,"id":id,
        "filter":filter,"cursor":{"snapshot":snapshot["ok"]["snapshot"],"offset":0}}),
    );
    assert!(inspect["ok"]["steps"].is_array(), "{inspect}");
    assert_eq!(
        command(
            &mut stream,
            json!({"op":"console.unsubscribe","subscription":subscribed["ok"]["subscription"]})
        )["ok"],
        true
    );
    let progress = json!({"op":"agent.progress","space":space,"id":id});
    if mode.starts_with("dispatch") {
        assert!(bound["ok"]["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("agent_dispatch_gate_v1")));
        let stage = if stop { "pausing" } else { "paused" };
        assert_eq!(snapshot["ok"]["rows"][0]["stage"], stage);
        assert_eq!(inspect["ok"]["dispatch"]["action"], "release");
        assert_eq!(
            command(
                &mut stream,
                json!({"op":"agent.hold","space":space,"id":id,"paused":false})
            )["error"],
            "ERR_POLICY_DENIED"
        );
    } else {
        assert_eq!(
            command(&mut stream, progress.clone())["ok"]["stage"],
            "paused"
        );
    }
    assert!(command(
        &mut stream,
        json!({"op":"loop.start","space":space,"id":id,"sources":[]})
    )["error"]
        .is_string());
    assert_eq!(
        command(
            &mut stream,
            json!({"op":"agent.stop","space":space,"id":"f".repeat(32)})
        )["ok"],
        false
    );
    if mode == "dispatch" {
        let release = decision(active, inspect["ok"]["dispatch"].clone(), false);
        let prepared = command(&mut stream, release.clone());
        let answer = confirm(&prepared["ok"], "release");
        assert_eq!(command(&mut stream, answer.clone())["ok"]["decided"], 3);
        assert!(command(&mut stream, answer)["error"].is_string());
        let receipt = json!({"op":"dispatch.receipt","action":"release","space":space,
            "op_key":release["op_key"],"request_digest":prepared["ok"]["request_digest"]});
        assert_eq!(command(&mut stream, receipt)["ok"]["decided"], 3);
    } else {
        let action = if stop {
            json!({"op":"agent.stop","space":space,"id":id})
        } else {
            json!({"op":"agent.hold","space":space,"id":id,"paused":false})
        };
        assert_eq!(command(&mut stream, action.clone())["ok"], true);
        assert_eq!(command(&mut stream, action)["ok"], false);
    }
    let until = Instant::now() + LIMIT;
    while !command(&mut stream, progress.clone())["ok"].is_null() {
        assert!(Instant::now() < until);
        sleep(WAIT);
    }
    let task = command(
        &mut stream,
        json!({"op":"task.detail","space":space,"id":id}),
    );
    let task = &task["ok"];
    if stop {
        // The task must retain its unsettled evidence for reconciliation.
        // The plan's receipt records the user's cancellation separately.
        assert_eq!(
            task["state"],
            if mode.ends_with("pending") {
                "needs_review"
            } else {
                "cancelled"
            }
        );
        let state = command(&mut stream, json!({"op":"space.list"}));
        let plan = &state["ok"]["plans"][0];
        assert_eq!(plan["id"], *id);
        assert_eq!(plan["blocked"], true);
        assert_eq!(plan["interruption"], "cancelled");
        assert_eq!(plan["delivered"], false);
    } else {
        assert_eq!(task["outcome"], "pending");
        let review = json!({"op":"task.review","space":space,"id":id,"revision":task["revision"],"hash":task["hash"],"accept":true});
        assert_eq!(command(&mut stream, review)["ok"]["outcome"], "accepted");
    }
}

#[test]
fn authorized_loop_survives_eof_and_reattaches_without_replaying() {
    if let Some(root) = std::env::var_os(CLIENT) {
        let root = Path::new(&root);
        assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
        assert!(root
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("项目 交接 "));
        controller(root, &std::env::var("CENT_TEST_STOP").unwrap());
        return;
    }
    for mode in [
        "resume",
        "pending",
        "settled",
        "dispatch",
        "dispatch-pending",
    ] {
        let stop = !matches!(mode, "resume" | "dispatch");
        let profile = Profile::new();
        let root = &profile.0;
        let _lock = exclusive(root).unwrap();
        let core = Tasks::new(root, ExecutionAuthority::desktop("test", OWNER).unwrap());
        core.call(json!({"op":"task_space_v1","owner":OWNER,"create":true}))
            .unwrap();
        let plan = core
            .call(
                json!({"op":"plan.save","plan":{"origin":"d".repeat(64),"goal":"核对清单",
            "answer":r#"[["checklist","发布准备",["核对包名","核对测试记录"]]]"#}}),
            )
            .unwrap();
        let active = json!({"space":plan["space"],"session":plan["session"],"id":plan["id"]});
        let request = json!({"space":plan["space"],"session":plan["session"],"id":plan["id"],"hash":plan["hash"],"sources":[]});
        let (started, ready) = mpsc::channel();
        let (release, detached) = mpsc::channel();
        let mut offline = Offline {
            core: core.clone(),
            active,
            started,
            detached,
            round: 0,
            hold_receipt: mode.ends_with("pending"),
            controlled: mode.starts_with("dispatch"),
        };
        let worker = thread::spawn(move || {
            let control = offline.core.control.clone();
            let result = orchestration::run(&mut offline, &control, request);
            offline.core.release_background();
            (result, offline.round)
        });
        ready.recv_timeout(LIMIT).unwrap();
        assert!(core.background().is_some());
        let mut leases = Leases::new(core.clone(), None);
        let old = Output::new(io::sink());
        connection(
            root,
            &core,
            io::empty(),
            old.clone(),
            false,
            &mut leases,
            None,
        )
        .unwrap();
        assert!(core.authority.check().is_err());
        assert!(core.background().is_some());
        assert!(old.reply("personal", "old", Value::Null).is_err());
        assert!(exclusive(root).is_err());
        release.send(()).unwrap();
        ready.recv_timeout(LIMIT).unwrap();
        let mut launch = Command::new(std::env::current_exe().unwrap());
        launch.args(["--exact","desktop::handoff::tests::authorized_loop_survives_eof_and_reattaches_without_replaying","--nocapture"])
            .creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::null()).env(CLIENT,root);
        launch.env("CENT_TEST_STOP", mode);
        let mut client = launch.spawn().unwrap();
        let until = Instant::now() + LIMIT;
        let (link, ()) = accept_client(
            root,
            || Instant::now() < until,
            |pid| {
                if pid == client.id() {
                    Ok(())
                } else {
                    Err(CLOSED)
                }
            },
        )
        .unwrap()
        .unwrap();
        let output = Output::new(link.try_clone().unwrap());
        connection(root, &core, link, output, true, &mut leases, None).unwrap();
        assert!(client.wait().unwrap().success());
        let (answer, rounds) = worker.join().unwrap();
        assert_eq!(answer.unwrap().is_null(), stop);
        assert_eq!(rounds, if stop { 1 } else { 4 });
        assert!(core.background().is_none());
        assert!(connect(&broker(root).unwrap()).is_err());
    }
}

#[test]
fn local_pipe_is_first_instance_and_rejects_an_unverified_peer() {
    let name = data(&unique().unwrap());
    let file = server(&name).unwrap();
    assert!(server(&name).is_err());
    let _client = connect(&name).unwrap();
    assert!(wait(&file, || true).unwrap());
    assert!(check_daemon(&file, true).is_err());
    let inactive = server(&data(&unique().unwrap())).unwrap();
    assert!(!wait(&inactive, || false).unwrap());
}
