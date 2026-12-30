//! The ordinary model ledger after the real 8 -> 9 -> 10 -> 11 cutover. No HTTP,
//! credentials, verified model trial, member assignment or activation.
use super::*;
use crate::personal::{id, provider_wire};
use agent_storage::local_tasks::store::{calls::Run, memory, Store};

fn isolated(mut exercise: impl FnMut(&mut Store, &mut Connection, &Scope, &str)) {
    profiles::each(|_, store, db, scope, _, permit| {
        exercise(store, db, &scope, &permit);
        assert!(db
            .query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM assignment)
                AND NOT EXISTS(SELECT 1 FROM bot_trial_result)",
                [],
                |r| r.get::<_, bool>(0)
            )
            .unwrap());
    });
}

fn reject_after_directory_preflight(db: &mut Connection, scope: &Scope, task: &str) {
    use rusqlite::{functions::FunctionFlags, OpenFlags};
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };

    // Only a probe before BEGIN IMMEDIATE can acquire the independent writer.
    // Preserve the production schema including the empty temp catalog.
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DIRECTONLY;
    let path = db.path().unwrap().to_owned();
    let unlocked = Arc::new(AtomicBool::new(false));
    let probe = unlocked.clone();
    db.create_scalar_function("learning_recall", 0, flags, move |_| {
        let other = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        other.busy_timeout(std::time::Duration::ZERO)?;
        other.execute_batch("BEGIN IMMEDIATE; ROLLBACK;")?;
        probe.store(true, Ordering::Release);
        Ok(false) // Unavailable recall cannot block the rejection.
    })
    .unwrap();
    review(db, scope, task, false).unwrap();
    assert!(unlocked.load(Ordering::Acquire));
    assert!(db
        .query_row(
            "SELECT outcome='rejected' FROM tasks WHERE task_id=?",
            [task],
            |r| r.get::<_, bool>(0),
        )
        .unwrap());
    db.remove_function("learning_recall", 0).unwrap();
}

#[test]
fn ordinary_subscription_and_four_api_ledgers_preserve_metering() {
    isolated(|store, db, scope, permit| {
        let (space, session) = scope.project.as_ref().unwrap();
        for (account, provider) in [
            ("ChatGPT 0001", "openai"),
            ("OpenAI", "openai"),
            ("Claude", "anthropic"),
            ("Gemini", "google"),
            ("DeepSeek", "deepseek"),
        ] {
            let api = account != "ChatGPT 0001";
            let task = id().unwrap();
            let request = Claim {
                account,
                instructions: if api {
                    provider_wire::endpoint(account).unwrap()
                } else {
                    "plain"
                },
                ..ask(&task)
            };
            let authority = ExecutionAuthority::desktop("test", &scope.owner).unwrap();
            let (ticket, _) = dispatch_checked(
                db,
                scope,
                &request,
                api.then_some(permit),
                Some(permit),
                None,
                Sender::Foreground(&authority),
            )
            .unwrap()
            .unwrap();
            let route = ticket.route();
            assert_eq!(json!(route.provider), provider);
            assert_eq!(
                route.auth_method,
                if api {
                    AuthMethod::ApiKey
                } else {
                    AuthMethod::ChatGptOAuth
                }
            );
            assert_eq!(
                route.billing_source,
                if api {
                    BillingSource::ApiProject
                } else {
                    BillingSource::ChatGptPlan
                }
            );
            let usage = if api {
                let run = Run {
                    authority: &authority,
                    owner: &scope.owner,
                    space,
                    session,
                    task: &task,
                    permit,
                    preferences: &[],
                    preference_digest: &memory::remote_binding(db, &scope.owner, space, session)
                        .unwrap(),
                };
                run.claim(db, 1, &digest(&(&task, 1)), 1001).unwrap();
                run.returned(db, 1, "tool", &json!({"input":6,"output":5,"total":11}))
                    .unwrap();
                let call = json!({"name":"calculate","id":"step1","arguments":{"operation":"sum","values":[1,2]}});
                let ch = run.ask(db, 1, &call, &id().unwrap(), 1002).unwrap();
                run.decide(db, &ch, true, 1003).unwrap();
                run.complete(db, ch, &json!({"value":"3"}), 1004).unwrap();
                run.claim(db, 2, &digest(&(&task, 2)), 1005).unwrap();
                run.returned(db, 2, "answer", &json!({"input":2,"output":3,"total":5}))
                    .unwrap();
                Usage::default()
            } else {
                Usage {
                    input: Some(5),
                    output: Some(2),
                    total: Some(7),
                }
            };
            assert!(finish_bound(
                db,
                scope,
                &task,
                "completed",
                Some("3"),
                None,
                usage,
                None,
                1010,
                Some(permit)
            )
            .unwrap());
            let (raw, rounds): (String, i64) = db
                .query_row(
                    "SELECT budget_json, (SELECT count(*) FROM api_rounds WHERE task_id=?1)
                 FROM tasks JOIN personal_inference USING(owner_id,space_id,task_id)
                 WHERE task_id=?1 AND state='needs_review' AND status='completed'",
                    [&task],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            let budget: Value = serde_json::from_str(&raw).unwrap();
            assert_eq!(budget["account_label"], account);
            assert_eq!(budget["max_model_attempts"], if api { 6 } else { 1 });
            assert_eq!(
                budget.get("project_permit"),
                api.then(|| json!(permit)).as_ref()
            );
            let attempt = &budget["attempts"][&task];
            assert_eq!(attempt["channel"], json!(route.billing_source));
            assert_eq!(attempt["provider"], provider);
            assert_eq!(attempt["auth_method"], json!(route.auth_method));
            assert_eq!(attempt["config_revision"], scope.config);
            assert_eq!(rounds, if api { 2 } else { 0 });
            assert_eq!(attempt.get("rounds"), api.then(|| json!(2)).as_ref());
            assert_eq!(
                attempt["usage"],
                if api {
                    json!({"input":8,"output":8,"total":16,"cost_micros":null})
                } else {
                    json!({"input":5,"output":2,"total":7,"cost_micros":null})
                }
            );
            assert!(
                dispatch_bound(db, scope, &request, api.then_some(permit), Some(permit))
                    .unwrap()
                    .is_none()
            );
            if store.schema_version() == Ok(11) {
                reject_after_directory_preflight(db, scope, &task);
            }
        }
    });
}

// Only the admission side of an interrupted model trial. This fixture never
// issues a verified result, even when the formal ledger becomes available.
fn reserve_trial(store: &mut Store, db: &mut Connection, scope: &Scope, request: &str) {
    let ctx = store.bot_caller(None, true).unwrap();
    let mut save = |body: Value| {
        let key = id().unwrap();
        let intent = store.bot_prepare(&ctx, &key, &body, 1000).unwrap();
        store.bot_commit(&ctx, intent, &digest(&key), 1000).unwrap()
    };
    let profile = save(json!({"action":"bot.create","label":"清单助理"}));
    let bot = profile["bot_id"].as_str().unwrap();
    let saved = save(
        json!({"action":"bot.revision.save","bot_id":bot,"expected":0,"base_version":0,
        "role":"整理清单","instructions":"保留顺序。","deliverable":"清单","requirements":["不添加项目"]}),
    );
    let draft = saved["target_id"].as_str().unwrap();
    let (space, _) = scope.project.as_ref().unwrap();
    let trial = id().unwrap();
    let mut config = json!({"instructions":"sample","dependencies":[],"actions":["plain"],
        "budget":{"max_calls":1},"route":{"channel":"model","meter":"single",
            "provider":"openai","auth_method":"chatgpt_oauth","billing":"chatgpt_plan",
            "account":digest(&"trial account"),"config_revision":1,"model":"fixture"}});
    if version(db).unwrap() == 11 {
        let (digest,rev):(String,i64)=db.query_row("SELECT digest,instruction_revision FROM bot_draft WHERE bot_id=? AND draft_id=? AND draft_rev=1",[bot,draft],|r| Ok((r.get(0)?,r.get(1)?))).unwrap();
        config["role_digest"] = json!(digest);
        config["instruction_revision"] = json!(rev);
        config["methods"] = json!([]);
        config["method_count"] = json!(0);
        config["method_digest"] = json!(agent_proto::sha256(b"[]"));
    }
    let config = config.to_string();
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    tx.execute("INSERT INTO bot_operation(owner_id,space_id,bot_id,registration_id,action,op_key,
        op_ref,request_digest,target_id,expected_revision,decision_digest,accepted_ms)
        VALUES(?1,?2,?3,'test','bot.trial',?4,ctsk9_sha256(?4),ctsk9_sha256(?5),?4,0,ctsk9_sha256(?3),1000)",
        params![scope.owner,space,bot,trial,config]).unwrap();
    assert_eq!(
        tx.execute(
            "INSERT INTO bot_trial
        SELECT owner_id,space_id,?3,?4,?5,1,1,0,project_epoch,policy_revision,?6,ctsk9_sha256(?6),
               ctsk9_sha256('test sample'),'model',121000,ctsk9_sha256(?4)
        FROM bot_trial_project WHERE owner_id=?1 AND space_id=?2",
            params![scope.owner, space, bot, trial, draft, config]
        )
        .unwrap(),
        1
    );
    assert_eq!(tx.execute("INSERT INTO bot_trial_call(owner_id,space_id,trial_id,request_id,
        request_digest,route_digest,reservation_ref,started_ms)
        SELECT owner_id,space_id,trial_id,?1,ctsk9_sha256(?1),ctsk9_sha256(json_extract(config_json,'$.route')),
               ?1,1001 FROM bot_trial WHERE trial_id=?2", [request,&trial]).unwrap(),1);
    tx.commit().unwrap();
}

#[test]
fn occupied_trial_and_reused_request_leave_the_formal_ledger_untouched() {
    isolated(|store, db, scope, permit| {
        reserve_trial(store, db, scope, ID);
        assert!(unsettled(db, &scope.owner).unwrap());
        let before = db.total_changes();
        for (key, expected) in [(ID, CONFLICT), (SECOND, "ERR_PLAN_BUSY")] {
            for api in [false, true] {
                let request = if api {
                    Claim {
                        account: "Claude",
                        instructions: provider_wire::endpoint("Claude").unwrap(),
                        ..ask(key)
                    }
                } else {
                    ask(key)
                };
                assert!(
                    matches!(dispatch_bound(db, scope, &request, api.then_some(permit), Some(permit)), Err(e) if e == expected)
                );
            }
        }
        assert_eq!(db.total_changes(), before);
        recover_trial(db, &scope.owner).unwrap();
        assert!(!unsettled(db, &scope.owner).unwrap());
        assert!(matches!(
            dispatch_bound(db, scope, &ask(ID), None, Some(permit)),
            Err(CONFLICT)
        ));
        assert!(db
            .query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM personal_inference)
                AND NOT EXISTS(SELECT 1 FROM personal_text)
                AND NOT EXISTS(SELECT 1 FROM api_rounds)
                AND EXISTS(SELECT 1 FROM bot_trial_call WHERE request_id=?1 AND status='interrupted'
                  AND usage_json='{}' AND length(receipt_digest)=64)",
                [ID],
                |r| r.get::<_, bool>(0)
            )
            .unwrap());
        assert!(dispatch_bound(db, scope, &ask(SECOND), None, Some(permit))
            .unwrap()
            .is_some());
        recover(db, scope).unwrap();
        assert!(!unsettled(db, &scope.owner).unwrap());
    });
}
