//! Two Electron hosts drive a single authenticated test channel, never the
//! user's runtime. Only test builds can opt in to the private Win32 desktop.
use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command as Child, Stdio},
};

#[test]
#[ignore = "needs Windows, Node and Electron on an isolated test profile"]
fn isolated_desktop_learning_race() {
    runtime::root::with_directory_profile(|root, ledger, scratch| {
        let owner = ledger.owner.clone();
        let home = &agent_proto::digest(&("task_space_v1", &owner, "home"))[..32];
        let mut tasks = Tasks::new(root, ledger.authority.clone());
        tasks.inner.lock().unwrap().attach(ledger);
        let mut hello = tasks
            .call(json!({"op":"task_space_v1","create":false,"owner":owner}))
            .unwrap();
        let mut ch = Channel::new(Some(Arc::new(Lite::automated().unwrap())));
        ch.negotiate(&mut tasks, true, true, &mut hello);
        assert!(hello["learning_actions"]
            .as_array()
            .unwrap()
            .contains(&json!("learning.propose")));
        // Mirror the paired desktop's execution identity. Handshake and test
        // framing stay in this process; commands go through the real handlers.
        hello["capabilities"]
            .as_array_mut()
            .unwrap()
            .push(json!("execution_authority_v1"));
        hello["client_id"] = json!(tasks.authority.client_id());
        hello["registration_ref"] = json!(tasks.authority.registration());
        hello["pending_root"] = json!(scratch);
        let roots: Vec<Value> = (0..4)
            .map(|_| {
                let id = accepted_checklist(&tasks, home, false);
                let row = tasks
                    .call(json!({"op":"task.detail","space":home,"id":id}))
                    .unwrap();
                assert_eq!(row["outcome"], "accepted");
                assert!(row["session"].is_string() && row["artifacts"][0]["artifact"].is_string());
                json!({"id":id,"session":row["session"],"output":row["artifacts"][0]})
            })
            .collect();
        let mut child = Child::new("node")
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop"))
            .arg("test/learningRace.mjs")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let init = json!({"profile":root.file_name().unwrap().to_str(),
                "scratch":scratch.file_name().unwrap().to_str(),"space":home,"roots":roots});
            writeln!(input, "{init}").unwrap();
            let mut verified = false;
            let mut recovered = false;
            for line in output.lines() {
                let line = line.unwrap();
                assert!(line.len() < 65536 && !verified);
                if line == "verified" {
                    verified = true;
                    continue;
                }
                let cmd: Value = serde_json::from_str(&line).unwrap();
                let op = cmd["op"].as_str().unwrap();
                let result = match op {
                    "task_space_v1" => {
                        assert_eq!(
                            cmd,
                            json!({"op":"task_space_v1","owner":owner,"create":false,"bots":true,"learning":true})
                        );
                        Ok(hello.clone())
                    }
                    "profile.prepare" | "space.list" | "session.open" | "outcome.command"
                    | "session.learning" => tasks.handle(&line, true),
                    "bot.read" | "bot.prepare" | "bot.commit" | "bot.cancel" | "operation.get" => {
                        assert_eq!(cmd["space"], home);
                        if op == "bot.prepare" {
                            assert_eq!(cmd["request"]["domain"], "project");
                            assert!(matches!(
                                cmd["request"]["action"].as_str(),
                                Some("learning.propose" | "learning.withdraw")
                            ));
                        }
                        let result = rpc(&mut ch, &tasks, cmd.clone());
                        if op == "operation.get"
                            && result.as_ref().is_ok_and(|r| r["status"] == "accepted")
                        {
                            let foreign = store(&tasks, Some(home), true, |db, mut caller| {
                                caller.registration = nonce()?;
                                db.learning_receipt(
                                    &caller,
                                    cmd["action"].as_str().unwrap(),
                                    cmd["op_key"].as_str().unwrap(),
                                    cmd["request_digest"].as_str().unwrap(),
                                )
                            });
                            assert_eq!(foreign, Err("ERR_SCOPE_INVALID"));
                            recovered = true;
                        }
                        result
                    }
                    _ => panic!("Unexpected isolated desktop operation {op}"),
                };
                let response = match result {
                    Ok(row) => json!({"ok":row}),
                    Err(code) => json!({"error":code}),
                };
                writeln!(input, "{response}").unwrap();
            }
            assert!(verified && recovered);
        }));
        drop(input);
        let status = child.wait().unwrap();
        run.unwrap_or_else(|e| std::panic::resume_unwind(e));
        assert!(status.success());
    });
}
