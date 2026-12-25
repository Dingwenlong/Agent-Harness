//! Synthetic model receipts for the isolated CTSK migration rehearsal.
//! Exercise the real CTPA writer, pinned import and settlement paths. No
//! provider client, credentials, network transport or real profile is used.
use super::{id, ledger, oauth::inference::Usage, provider_wire, vault::Vault, Store};
use agent_proto::digest;
use agent_storage::local_tasks::{
    authority::ExecutionAuthority,
    store::{calls::Run, cloud, memory},
};
use serde_json::{json, Value};
use std::path::Path;

fn claim(id: &str, now_ms: i64) -> ledger::Claim<'_> {
    ledger::Claim {
        id,
        text: "计算 1 + 2",
        model: "test-model",
        account: "ChatGPT 0001",
        instructions: "plain",
        now_ms,
        decision_for: None,
        team: None,
    }
}

fn check_temp(dir: &Path) {
    let temp = std::env::temp_dir().canonicalize().unwrap();
    assert_eq!(dir.canonicalize().unwrap().parent(), Some(temp.as_path()));
    assert!(dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("r11-"));
}

pub(crate) fn seed_ctsk9(scratch: &Path, tasks_db: &Path, owner: &str) {
    check_temp(scratch);
    assert!(scratch.read_dir().unwrap().next().is_none());
    assert!(tasks_db.ends_with("project-tasks/tasks.sqlite3"));
    check_temp(tasks_db.parent().unwrap().parent().unwrap());
    let interrupted = id().unwrap();
    {
        let old = Store::open(Vault::open_test(scratch).unwrap()).unwrap();
        old.with_core(|db, scope| {
            // Equal inputs and answers intentionally have opposite reviews.
            for (at, accept) in [(1000, true), (2000, false)] {
                let turn = id()?;
                assert!(ledger::dispatch(db, scope, &claim(&turn, at), None)?.is_some());
                ledger::finish(
                    db,
                    scope,
                    &turn,
                    "completed",
                    Some("3"),
                    None,
                    Usage {
                        input: Some(6),
                        output: Some(1),
                        total: Some(7),
                    },
                    None,
                    at + 10,
                )?;
                ledger::review(db, scope, &turn, accept)?;
            }
            // Preserve the original reservation through cutover. The exclusive
            // writer settles it as interrupted, with no invented token count.
            let pending = ledger::Claim {
                account: "Claude",
                instructions: provider_wire::endpoint("Claude").unwrap(),
                ..claim(&interrupted, 3000)
            };
            assert!(ledger::dispatch(db, scope, &pending, Some(&digest(&"fixture")))?.is_some());
            Ok(())
        })
        .unwrap();
    }
    let unified = Store::unified(Vault::open_test(scratch).unwrap(), tasks_db, owner).unwrap();
    assert!(unified.unsettled().unwrap());
    unified.recover().unwrap();
    assert!(!unified.unsettled().unwrap());
    let (space, session) = unified.selected().unwrap();
    let task = id().unwrap();
    unified
        .with_core(|db, scope| {
            // api_rounds exists only in the unified store. Use an actual tool
            // approval, tool result and answer under one foreground reservation.
            let permit = cloud::permit(db, owner, space, session)?;
            cloud::grant(db, owner, space, session, &permit)?;
            let request = ledger::Claim {
                account: "DeepSeek",
                instructions: provider_wire::endpoint("DeepSeek").unwrap(),
                ..claim(&task, 4000)
            };
            let authority = ExecutionAuthority::desktop("test", owner)?;
            assert!(ledger::dispatch_checked(
                db,
                scope,
                &request,
                Some(&permit),
                Some(&permit),
                None,
                ledger::Sender::Foreground(&authority),
            )?
            .is_some());
            let run = Run {
                authority: &authority,
                owner,
                space,
                session,
                task: &task,
                permit: &permit,
                preferences: &[],
                preference_digest: &memory::remote_binding(db, owner, space, session)?,
            };
            run.claim(db, 1, &digest(&(&task, 1)), 4001)?;
            run.returned(db, 1, "tool", &json!({"input":6,"output":5,"total":11}))?;
            let call = json!({
                "name":"calculate","id":"step1","arguments":{"operation":"sum","values":[1,2]}
            });
            let challenge = run.ask(db, 1, &call, &id()?, 4002)?;
            run.decide(db, &challenge, true, 4003)?;
            run.complete(db, challenge, &json!({"value":"3"}), 4004)?;
            run.claim(db, 2, &digest(&(&task, 2)), 4005)?;
            run.returned(db, 2, "answer", &json!({"input":2,"output":3,"total":5}))?;
            assert!(ledger::finish_bound(
                db,
                scope,
                &task,
                "completed",
                Some("3"),
                None,
                Usage::default(),
                None,
                4010,
                Some(&permit),
            )?);
            Ok(())
        })
        .unwrap();
    unified.review_for(&task, true, true).unwrap();
    assert!(!unified.unsettled().unwrap());
    drop(unified);
    verify_ctsk9(scratch, tasks_db, owner);
}

// Run identically before the drill and after the in-place rollback. Keep a
// separate reader open: even a successful hidden re-import or re-grant would
// advance its data_version. Reopening the vault checks the original DPAPI
// profile, file identity and model_origin rather than rebuilding a test index.
pub(crate) fn verify_ctsk9(scratch: &Path, tasks_db: &Path, owner: &str) {
    check_temp(scratch);
    assert!(tasks_db.ends_with("project-tasks/tasks.sqlite3"));
    check_temp(tasks_db.parent().unwrap().parent().unwrap());
    let index = scratch.join("profiles.index");
    let saved = std::fs::read(&index).unwrap();
    let db = cloud::connection(tasks_db, owner).unwrap();
    let version = || {
        db.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    let before = version();
    let unified = Store::unified(Vault::open_test(scratch).unwrap(), tasks_db, owner).unwrap();
    assert!(!unified.unsettled().unwrap());
    let (space, session) = unified.selected().unwrap();
    let permit = cloud::permit(&db, owner, space, session).unwrap();
    assert!(cloud::allowed(&db, owner, space, session, &permit).unwrap());
    let turns = unified.history().unwrap();
    assert_eq!(turns.len(), 2);
    assert_ne!(turns[0]["id"], turns[1]["id"]);
    assert_eq!(turns[0]["text"], turns[1]["text"]);
    assert_eq!(turns[0]["outcome"], "rejected");
    assert_eq!(turns[1]["outcome"], "accepted");
    let api = unified.history_for(true).unwrap();
    assert_eq!(api.len(), 2);
    assert_eq!(api[0]["status"], "completed");
    assert_eq!(api[0]["outcome"], "accepted");
    assert_eq!(api[0]["total"], 16);
    assert_eq!(api[1]["status"], "interrupted");
    let interrupted = api[1]["id"].as_str().unwrap();
    let (_pin, source) = super::vault::project_file(&scratch.join("agent_local.db")).unwrap();
    let raw: String = db
        .query_row(
            "SELECT t.budget_json FROM tasks t JOIN model_origin m
             ON m.profile_id=t.owner_id AND m.legacy_space=t.space_id
             WHERE t.task_id=? AND m.owner_id=? AND m.old_file=?",
            [interrupted, owner, &source],
            |r| r.get(0),
        )
        .unwrap();
    let budget: Value = serde_json::from_str(&raw).unwrap();
    let attempt = &budget["attempts"][interrupted];
    assert_eq!(attempt["usage_pending"], true);
    assert_eq!(
        attempt["usage"],
        json!({"input":null,"output":null,"total":null,"cost_micros":null})
    );
    drop(unified);
    assert_eq!(version(), before);
    assert!(std::fs::read(&index).unwrap() == saved);
}
