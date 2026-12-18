//! G0 exercises the actual Studio pipe. The process gets an in-memory workspace
//! and no engine configuration or persisted identity.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn with_studio(check: impl FnOnce(&mut dyn FnMut(&str) -> Value)) {
    let mut daemon = Command::new(env!("CARGO_BIN_EXE_agent-daemon"))
        .args(["workspace", ":memory:"])
        .env_clear()
        .env(
            "SystemRoot",
            std::env::var_os("SystemRoot").unwrap_or_default(),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = daemon.stdin.take().unwrap();
    let mut output = BufReader::new(daemon.stdout.take().unwrap());
    check(&mut |line| {
        writeln!(input, "{line}").unwrap();
        let mut reply = String::new();
        output.read_line(&mut reply).unwrap();
        serde_json::from_str(&reply).unwrap()
    });
    drop(input);
    assert!(daemon.wait().unwrap().success());
}

const STATE: &str = r#"{"op":"state"}"#;
const QUERY: &str = r#"{"op":"project.capabilities"}"#;

#[test]
fn e01_unbound_studio_stays_blocked_and_legacy_previews_are_read_only() {
    use agent_kernel::studio::{modes::produce_mode, produce, samples};
    use agent_proto::workspace::Command as StudioCommand;
    use agent_storage::studio::Studio;

    // Keep the historical G0 check below the new external submission gate.
    let mut legacy = Studio::open(":memory:".as_ref(), samples()).unwrap();
    let original = legacy.apply(StudioCommand::State, produce).unwrap();
    with_studio(|send| {
        let blocked = json!({"ok":{"capabilities":[],"blocker":"ERR_SANDBOX_UNAVAILABLE"}});
        assert_eq!(send(QUERY), blocked);
        let before = send(STATE);
        assert_eq!(before["ok"]["mode_tasks"], json!([]));
        for (mode, action, outcome) in [
            ("work", "report", "pending"),
            ("coding", "patch", "pending"),
            ("coding", "verified_patch", "blocked"),
        ] {
            let request = json!({
                "op":"mode_preview",
                "draft":{"key":"legacy-preview","board":1,"revision":1,
                    "task_mode":mode,"action":action,"title":"Review",
                    "inputs":[2,3],"atoms":[],"after":null}
            });
            let denial = send(&request.to_string());
            assert!(denial["error"].as_str().unwrap().contains("新建任务"));
            assert!(denial.get("ok").is_none());
            let preview = legacy
                .apply_mode(serde_json::from_value(request).unwrap(), produce_mode)
                .unwrap();
            assert_eq!(preview["mode_preview"]["outcome"], outcome, "{preview}");
            assert_eq!(preview["mode_preview"]["tests_executed"], false);
            assert_eq!(
                legacy.apply(StudioCommand::State, produce).unwrap(),
                original
            );
            assert_eq!(send(QUERY), blocked);
        }
        assert_eq!(send(STATE), before);
    });
}

#[test]
fn e02_only_empty_capability_queries_are_admitted() {
    with_studio(|send| {
        let before = send(STATE);
        assert!(before["ok"]["boards"].is_array());
        let invalid = send(r#"{"op":"unknown"}"#);
        assert!(invalid["error"].is_string());
        assert!(invalid.get("ok").is_none());
        for field in [
            "role",
            "owner_id",
            "task_key",
            "task_mode",
            "board",
            "version",
            "project_execution_v1",
            "capabilities",
            "approved",
            "approval_id",
            "plan_ref",
            "path",
            "docker_args",
            "command",
        ] {
            for op in ["project.capabilities", "state"] {
                let request = format!(r#"{{"op":"{op}","{field}":"untrusted"}}"#);
                assert_eq!(send(&request), invalid, "{op} {field}");
            }
        }
        // Raw lines preserve duplicate keys that a JSON map would collapse.
        for request in [
            r#"["project.capabilities"]"#,
            r#"["state"]"#,
            r#"{"op":"state","op":"state"}"#,
            r#"{"op":"state","role":null,"role":null}"#,
            r#"{"op":"project.capabilities","role":null,"role":null}"#,
            r#"{"op":"project.capabilities","op":"project.capabilities"}"#,
            r#"{"op":"project.capabilities","op":"state"}"#,
            r#"{"op":"state","op":"project.capabilities"}"#,
            r#"{"role":"reviewer","op":"project.capabilities"}"#,
            r#"{"op":"project_capabilities"}"#,
            r#"{"op":"project.inspect"}"#,
            r#"{"op":"project.capture"}"#,
            r#"{"op":"project.submit"}"#,
            r#"{"op":"project.write.submit"}"#,
            r#"{"op":"project.restore.submit"}"#,
            r#"{"op":"approval.decide","approved":true}"#,
        ] {
            assert_eq!(send(request), invalid, "{request}");
        }
        assert_eq!(send(STATE), before);
    });
}
