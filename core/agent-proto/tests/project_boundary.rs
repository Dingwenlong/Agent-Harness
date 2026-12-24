//! G0 negative compatibility tests. An old command is never an engine grant.
use agent_proto::workspace::Command;
use serde_json::json;

#[test]
fn e02_legacy_snapshots_cannot_carry_execution_authority() {
    let old = json!({
        "op":"project_start",
        "task":{"key":"legacy","board":1,"revision":2,"goal":"review","required":[],
                "retries":0,"inputs":[1],"atoms":[]},
        "targets":[{"id":1,"start":1,"end":3}]
    });
    assert!(matches!(
        serde_json::from_value::<Command>(old.clone()),
        Ok(Command::ProjectStart { .. })
    ));
    for path in ["", "/task", "/targets/0"] {
        for field in [
            "role",
            "owner_id",
            "project_execution_v1",
            "docker_args",
            "approved",
            "writeback",
            "plan_ref",
        ] {
            let mut bad = old.clone();
            bad.pointer_mut(path).unwrap()[field] = json!(true);
            assert!(
                serde_json::from_value::<Command>(bad).is_err(),
                "{path} {field}"
            );
        }
    }
}

#[test]
fn e01_unavailable_project_commands_are_not_forwarded_to_project_start() {
    for op in [
        "project.submit",
        "project_submit",
        "project.inspect",
        "project.capture",
        "project.write.submit",
        "project.restore.submit",
        "approval.decide",
    ] {
        assert!(serde_json::from_value::<Command>(json!({"op":op})).is_err());
    }
}
