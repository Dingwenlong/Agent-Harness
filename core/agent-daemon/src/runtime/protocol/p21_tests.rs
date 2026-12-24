//! Opt-in, real Windows desktop compatibility rehearsal. No executable or
//! existing user profile is ever taken from a renderer or command-line root.
use super::*;

fn desktop(phase: &str, profile: &Temp, scratch: &Temp, targets: &Value) {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop");
    let daemon =
        std::env::var_os("R1_TEST_DAEMON").expect("set R1_TEST_DAEMON to the isolated debug build");
    let mut child = Command::new("node")
        .current_dir(base)
        .args(["test/runtimeP21.mjs", "--isolated"])
        .arg(daemon)
        .arg(phase)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        child.stdin.take().unwrap(),
        "{}",
        json!({"profile":profile.0,"scratch":scratch.0,"targets":targets})
    )
    .unwrap();
    assert!(child.wait().unwrap().success(), "{phase}");
}
#[test]
#[ignore = "requires the pinned p21 package, built desktop and runtime-isolation binary"]
fn same_root() {
    // Keep the isolated original on any failed return for forward investigation.
    let profile = std::mem::ManuallyDrop::new(Temp::new());
    let config = std::mem::ManuallyDrop::new(Temp::new());
    let scratch = std::mem::ManuallyDrop::new(Temp::new());
    desktop("baseline", &profile, &scratch, &Value::Null);
    let cli = Caller {
        profile: &profile.0,
        app: &config.0,
    };
    let (grant, targets, keys) = cli.host(|host| {
        let grant = cli.call("pair", Value::Null);
        assert_eq!(grant["type"], "paired");
        let submit = || cli.check(json!({"action":"submit","text":GOAL}));
        let a = submit();
        assert_eq!(a["task"]["recovery_state"], "candidate", "{a}");
        host.shared.work.lose_reply.store(true, Ordering::Release);
        assert_eq!(submit()["type"], "error");
        let recovered = cli.check(json!({"action":"recover"}));
        let id = &recovered["receipts"][0]["task_id"];
        assert!(id.is_string() && *id != a["task_id"]);
        let b = cli.check(json!({"action":"takeover","task_id":id}));
        assert_eq!(b["task_id"], *id, "{b}");
        assert_eq!(b["task"]["recovery_state"], "candidate", "{b}");
        let keys = host.shared.work.accepted.lock().unwrap().clone();
        assert_eq!(keys.len(), 3);
        let targets = [(a, "accept"), (b, "reject")].map(|(reply, decision)| {
            assert_eq!(reply["task"]["outcome"], "pending");
            assert_eq!(
                reply["task"]["hash"],
                agent_proto::sha256(EXPECTED.as_bytes())
            );
            json!({"id":reply["task_id"],"session":reply["session_id"],"space":keys[0].0,
                "hash":reply["task"]["hash"],"version":1,"decision":decision})
        });
        assert_ne!(targets[0]["session"], targets[1]["session"]);
        (grant, json!(targets), keys)
    });
    desktop("decide", &profile, &scratch, &targets);
    desktop("return", &profile, &scratch, &targets);
    cli.host(|host| {
        let status = cli.call("status", Value::Null);
        assert_eq!(status["registration_id"], grant["registration_id"]);
        let actor = host
            .shared
            .authority
            .connect(
                status["registration_id"].as_str().unwrap(),
                status["auth_epoch"].as_u64().unwrap(),
                status["valid_until"].as_u64().unwrap(),
            )
            .unwrap();
        let read = host.shared.work.readers.open(&actor).unwrap();
        for (index, (space, action, key, digest)) in keys.iter().enumerate() {
            let row = read.operation_get(space, action, key, digest).unwrap();
            let target = &targets[index.min(1)];
            assert_eq!(row["task_id"], target["id"]);
            assert_eq!(row["session_id"], target["session"]);
            assert_eq!(row["request_digest"], *digest);
            assert_eq!(
                row["state"],
                if index == 2 { "taken_over" } else { "accepted" }
            );
            assert!(row.get("foreground").is_none());
        }
        for (index, outcome) in ["accepted", "rejected"].into_iter().enumerate() {
            let row = cli.check(json!({"action":"get","task_id":targets[index]["id"]}));
            assert_eq!(row["outcome"], outcome, "{row}");
            assert_eq!(row["hash"], targets[index]["hash"]);
        }
        actor.disconnect();
    });
    desktop("verify", &profile, &scratch, &targets);
    drop(std::mem::ManuallyDrop::into_inner(scratch));
    drop(std::mem::ManuallyDrop::into_inner(config));
    drop(std::mem::ManuallyDrop::into_inner(profile));
}
