//! Exercise the real desktop process over pipes. No account, vault or model is used.
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OPEN: &str = "task_space_v1";

#[path = "desktop/console_load.rs"]
mod console_load;

struct Profile(PathBuf);

impl Profile {
    fn new() -> Self {
        let mut nonce = [0; 16];
        getrandom::getrandom(&mut nonce).unwrap();
        let path =
            std::env::temp_dir().join(format!("桌面 profile {:032x}", u128::from_le_bytes(nonce)));
        fs::create_dir(&path).unwrap();
        let profile = Self(path);
        fs::create_dir(profile.0.join("project-tasks")).unwrap();
        profile
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_agent-daemon"));
        command.arg("desktop").arg(&self.0).env_clear();
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command
                .creation_flags(0x08000000)
                .env("SystemRoot", std::env::var_os("SystemRoot").unwrap());
        }
        command
    }

    fn journal(&self, id: &str) -> Vec<(i64, String, String)> {
        let db = Connection::open_with_flags(
            self.0.join("project-tasks/tasks.sqlite3"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let mut query = db
            .prepare(
                "SELECT step,idempotency_key,state FROM tool_journal
             WHERE task_id=? AND tool_name='model' ORDER BY step",
            )
            .unwrap();
        query
            .query_map([id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Desktop {
    child: Child,
    frames: Receiver<String>,
    next: usize,
}

impl Desktop {
    fn start(profile: &Profile) -> Self {
        let mut child = profile
            .command()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, frames) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if tx.send(line.unwrap()).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            frames,
            next: 0,
        }
    }

    fn send(&mut self, lane: &str, payload: Value) -> String {
        self.next += 1;
        let id = format!("00000000-0000-4000-8000-{:012x}", self.next);
        let frame = json!({"lane":lane,"id":id,"payload":payload});
        writeln!(self.child.stdin.as_mut().unwrap(), "{frame}").unwrap();
        id
    }

    fn receive(&self) -> Value {
        let line = self
            .frames
            .recv_timeout(Duration::from_secs(15))
            .expect("daemon reply");
        serde_json::from_str(&line).unwrap()
    }

    fn task(&mut self, payload: Value) -> Value {
        let id = self.send("tasks", payload);
        let mut frame = self.receive();
        assert_eq!(frame["lane"], "tasks");
        assert_eq!(frame["id"], id);
        frame["payload"].take()
    }

    fn bind(&mut self, create: bool) -> Value {
        assert_eq!(
            self.task(json!({"op":OPEN,"owner":OWNER,"create":create})),
            json!({"ok":{"capability":OPEN,"capabilities":["agent_console_read_v1","conversation_read_v1"]}})
        );
        let list = self.task(json!({"op":"space.list"}));
        assert_eq!(list["ok"]["home"].as_str().unwrap().len(), 32);
        list["ok"].clone()
    }

    fn close(mut self) {
        drop(self.child.stdin.take());
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn exclusive_profile_and_owner_binding_survive_spaces_and_restart() {
    let profile = Profile::new();
    let mut first = Desktop::start(&profile);
    let initial = first.bind(true);
    for request in [
        json!({"op":"console.snapshot","space":initial["home"],"owner":OWNER,"filter":{"mode":"all","group":"all","query":""}}),
        json!({"op":"console.snapshot","space":initial["home"],"filter":{"mode":"all","group":"all","query":"","authorize":true}}),
        json!({"op":"console.snapshot","space":initial["home"],"filter":{"mode":"all","group":"hidden","query":""}}),
        json!({"op":"console.detail","space":initial["home"],"id":OWNER,"action":"advance"}),
    ] {
        assert_eq!(first.task(request), json!({"error":"ERR_INVALID_REQUEST"}));
    }
    assert!(!profile.0.join("content").exists());
    assert!(!profile.0.join("studio.sqlite3").exists());
    let second = profile.command().stdin(Stdio::null()).output().unwrap();
    assert_eq!(second.status.code(), Some(1));
    assert_eq!(
        first.task(json!({"op":OPEN,"owner":"b".repeat(32),"create":true}))["error"],
        "ERR_INVALID_REQUEST"
    );
    assert_eq!(first.task(json!({"op":"space.list"}))["ok"], initial);
    first.close();

    let mut restarted = Desktop::start(&profile);
    assert!(
        restarted.task(json!({"op":OPEN,"owner":"b".repeat(32),"create":false}))["error"]
            .is_string()
    );
    assert_eq!(
        restarted.task(json!({"op":"space.list"}))["error"],
        "ERR_SCOPE_INVALID"
    );
    assert_eq!(restarted.bind(false), initial);
    restarted.close();
}

#[test]
fn pipelined_lanes_correlate_responses_and_reject_unpaired_personal() {
    let profile = Profile::new();
    let mut app = Desktop::start(&profile);
    let initial = app.bind(true);
    let mut pending = HashMap::new();
    // Send more than a queue's worth before reading. Private replies may overtake
    // the ordinary worker, but every frame must still match its own request.
    for _ in 0..12 {
        for (lane, payload) in [
            ("studio", json!({"op":"state"})),
            ("tasks", json!({"op":"space.list"})),
            ("personal", json!({"lease":"open"})),
            ("tasks", json!({"op":"state"})),
            ("studio", json!({"op":"space.list"})),
        ] {
            pending.insert(app.send(lane, payload.clone()), (lane, payload));
        }
    }
    while !pending.is_empty() {
        let frame = app.receive();
        let (lane, request) = pending
            .remove(frame["id"].as_str().unwrap())
            .expect("unique response ID");
        assert_eq!(frame["lane"], lane);
        let reply = &frame["payload"];
        match (lane, request["op"].as_str()) {
            ("personal", _) => assert_eq!(reply, &json!({"closed":true})),
            ("studio", Some("state")) => assert!(reply["ok"]["boards"].is_array(), "{reply}"),
            ("tasks", Some("space.list")) => assert_eq!(reply["ok"], initial),
            _ => assert!(reply["error"].is_string(), "{reply}"),
        }
    }
    assert!(profile.0.join("content/content.sqlite3").is_file());
    assert!(!profile.0.join("studio.sqlite3").exists());
    assert_eq!(app.task(json!({"op":"space.list"}))["ok"], initial);
    app.close();
}

#[test]
fn crash_mid_request_never_replays_or_completes_the_unsettled_call() {
    let profile = Profile::new();
    let mut app = Desktop::start(&profile);
    let space = app.bind(true)["home"].clone();
    let plan = app.task(json!({"op":"plan.save","plan":{
        "origin":"d".repeat(64),"goal":"核对项目清单",
        "answer":r#"[["checklist","发布准备",["核对包名","核对测试记录"]]]"#
    }}));
    let id = plan["ok"]["id"].as_str().unwrap();
    // The unpaired compatibility commands simulate a model without any network I/O.
    let source = json!({"op":"loop.source","space":space,"id":id});
    let start = json!({"op":"loop.start","space":space,"id":id,"sources":[]});
    let mark = |stage: &str, step: i64| json!({"op":"loop.mark","space":space,"id":id,"stage":stage,"step":step});
    assert!(app.task(source.clone())["ok"].is_object());
    assert!(app.task(start.clone())["ok"].is_object());
    assert_eq!(app.task(mark("request", 1))["ok"], true);
    assert_eq!(app.task(mark("completed", 1))["ok"], true);
    assert!(
        app.task(json!({"op":"loop.step","space":space,"id":id,"action":"inspect"}))["ok"]
            .is_object()
    );
    assert_eq!(app.task(mark("request", 2))["ok"], true);
    let before = profile.journal(id);
    let filter = json!({"group":"all","mode":"all","query":""});
    let snapshot = json!({"op":"console.snapshot","space":space,"filter":filter});
    let page = app.task(snapshot.clone())["ok"].clone();
    assert_eq!(page["rows"][0]["stage"], "receipt", "{page}");
    assert_eq!(page["rows"][0]["done"], 1);
    assert!(page["rows"][0]["total"].is_null());
    assert_eq!(page["rows"][0]["latest"]["state"], "dispatched");
    assert_eq!(
        app.task(json!({"op":"space.list"}))["ok"]["tasks"][0]["state"],
        "running"
    );
    let read = json!({"op":"console.detail","space":space,"filter":filter,"id":id,
        "cursor":{"snapshot":page["snapshot"],"offset":0}});
    let status = app.task(read.clone());
    assert_eq!(status["ok"]["usage"]["requests"], 2, "{status}");
    assert_eq!(status["ok"]["usage"]["actions"], 1);
    assert_eq!(status["ok"]["steps"][2]["state"], "dispatched");
    assert_eq!(profile.journal(id), before);
    assert_eq!(before.len(), 2);
    assert_eq!((before[0].0, before[0].2.as_str()), (1, "completed"));
    assert_eq!((before[1].0, before[1].2.as_str()), (2, "dispatched"));
    assert_ne!(before[0].1, before[1].1);
    app.child.kill().unwrap();
    app.child.wait().unwrap();

    let mut restarted = Desktop::start(&profile);
    let list = restarted.bind(false);
    assert_eq!(
        restarted.task(snapshot)["ok"]["rows"][0]["stage"],
        "reconcile"
    );
    assert_eq!(restarted.task(read)["error"], "ERR_CONSOLE_STALE");
    assert_eq!(list["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(list["tasks"][0]["id"], id);
    assert_eq!(list["plans"][0]["blocked"], true);
    assert_eq!(list["plans"][0]["interruption"], "interrupted");
    let detail = restarted.task(json!({"op":"task.detail","id":id,"space":space}));
    assert_eq!(detail["ok"]["state"], "needs_review");
    for request in [source, mark("request", 2), mark("completed", 2)] {
        assert_eq!(restarted.task(request)["error"], "ERR_PLAN_BLOCKED");
    }
    // A new process cannot inherit the original ephemeral start grant.
    assert_eq!(restarted.task(start)["error"], "ERR_SCOPE_INVALID");
    assert_eq!(profile.journal(id), before);
    restarted.close();
}
