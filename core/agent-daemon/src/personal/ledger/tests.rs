use super::*;

mod ctsk10;
mod member;
mod profiles;

const ID: &str = "00112233445566778899aabbccddeeff";
const SECOND: &str = "fe112233445566778899aabbccddeeff";

#[test]
fn api_project_claim_is_bound_metered_and_excluded_from_plan_reuse() {
    for vendor in ["OpenAI", "Claude", "Gemini", "DeepSeek"] {
        let (mut db, s) = fixture();
        let permit = "c".repeat(64);
        let c = Claim {
            account: vendor,
            model: "test/model",
            instructions: super::super::provider_wire::endpoint(vendor).unwrap(),
            ..ask(ID)
        };
        assert!(dispatch(&mut db, &s, &c, None).is_err());
        let ticket = dispatch(&mut db, &s, &c, Some(&permit)).unwrap().unwrap();
        assert_eq!(ticket.input(), c.text);
        assert_eq!(ticket.route().endpoint_id, vendor);
        assert_eq!(ticket.route().billing_source, BillingSource::ApiProject);
        assert!(dispatch(&mut db, &s, &c, Some(&permit)).unwrap().is_none());
        assert!(matches!(
            dispatch(&mut db, &s, &c, Some(&"e".repeat(64))),
            Err(CONFLICT)
        ));
        finish(
            &mut db,
            &s,
            ID,
            "completed",
            Some("reply"),
            None,
            Usage {
                input: Some(12),
                output: Some(7),
                total: Some(21),
            },
            None,
            1010,
        )
        .unwrap();
        let budget: String = db
            .query_row("SELECT budget_json FROM tasks WHERE task_id=?", [ID], |r| {
                r.get(0)
            })
            .unwrap();
        let b: Value = serde_json::from_str(&budget).unwrap();
        assert_eq!(b["attempts"][ID]["usage"]["total"], 21);
        assert_eq!(b["attempts"][ID]["usage_pending"], false);
        let events:i64=db.query_row("SELECT count(*) FROM audit_logs WHERE task_id=? AND event_type IN ('personal.claimed','personal.settled') AND privacy_mode='local_only' AND instr(payload_json,'private input')=0 AND instr(payload_json,'reply')=0",[ID],|r|r.get(0)).unwrap();
        assert_eq!(events, 2);
        assert!(history(&mut db, &s).unwrap().is_empty());
        review(&mut db, &s, ID, true).unwrap();
        assert_eq!(project_copy(&mut db, &s, ID), Err(DENIED));
        let c = Claim { id: SECOND, ..c };
        assert!(dispatch(&mut db, &s, &c, Some(&permit)).unwrap().is_some());
        recover(&mut db, &s).unwrap();
        assert!(dispatch(&mut db, &s, &c, Some(&permit)).unwrap().is_none());
    }
}

#[test]
fn api_claim_rechecks_home_scope_and_fixed_destination() {
    let (mut db, s) = fixture();
    let permit = "c".repeat(64);
    let c = Claim {
        account: "Claude",
        instructions: "https://invalid.example/",
        ..ask(ID)
    };
    assert!(dispatch(&mut db, &s, &c, Some(&permit)).is_err());
    db.execute("UPDATE spaces SET privacy_mode='local_only'", [])
        .unwrap();
    let c = Claim {
        instructions: super::super::provider_wire::endpoint("Claude").unwrap(),
        ..c
    };
    assert!(dispatch(&mut db, &s, &c, Some(&permit)).is_err());
    assert_eq!(
        db.query_row("SELECT count(*) FROM tasks", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
}

fn fixture() -> (Connection, Scope) {
    let (db, c, _) = crate::personal::tasks::tests::fixture();
    db.execute_batch("PRAGMA trusted_schema=OFF;").unwrap();
    (
        db,
        Scope {
            project: None,
            owner: c.owner,
            init: c.init,
            config: 1,
        },
    )
}

fn ask(id: &str) -> Claim<'_> {
    Claim {
        id,
        text: "private input",
        model: "test-model",
        account: "ChatGPT 0001",
        instructions: "plain",
        now_ms: 1000,
        decision_for: None,
        team: None,
    }
}

#[test]
fn planning_receipts_are_bound_to_an_accepted_source_and_never_work_answers() {
    let (mut db, s) = fixture();
    let original = ask(ID);
    let plan = "accepted answer";
    let decision = Claim {
        decision_for: Some(ID),
        text: "internal decision statistics",
        ..ask(SECOND)
    };
    assert_eq!(claim(&mut db, &s, &original), Ok(true));
    finish(
        &mut db,
        &s,
        ID,
        "completed",
        Some(plan),
        None,
        Usage::default(),
        None,
        1010,
    )
    .unwrap();
    assert_eq!(claim(&mut db, &s, &decision), Err(DENIED));
    review(&mut db, &s, ID, true).unwrap();
    let copy = project_copy(&mut db, &s, ID).unwrap();
    let origin = copy["origin"].as_str().unwrap();
    let hash = agent_proto::sha256(plan.as_bytes());
    for (key, answer, account, model) in [
        ("another", &hash, original.account, original.model),
        (origin, &"0".repeat(64), original.account, original.model),
        (origin, &hash, "ChatGPT 0002", original.model),
        (origin, &hash, original.account, "other"),
    ] {
        assert_eq!(
            loop_source(&mut db, &s, key, answer, account, model),
            Err(DENIED)
        );
    }
    assert_eq!(
        loop_source(&mut db, &s, origin, &hash, original.account, original.model).unwrap()["id"],
        ID
    );
    assert_eq!(claim(&mut db, &s, &decision), Ok(true));
    let persisted: String = db
        .query_row("SELECT goal FROM tasks WHERE task_id=?1", [SECOND], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(persisted, agent_proto::sha256(decision.text.as_bytes()));
    assert_eq!(
        claim(
            &mut db,
            &s,
            &Claim {
                text: "changed statistics",
                ..decision
            }
        ),
        Err(CONFLICT)
    );
    finish(
        &mut db,
        &s,
        SECOND,
        "completed",
        Some("inspect"),
        None,
        Usage::default(),
        None,
        1010,
    )
    .unwrap();
    assert_eq!(check_decision(&mut db, &s, SECOND, "inspect"), Ok(()));
    assert_eq!(check_decision(&mut db, &s, SECOND, "finish"), Err(DENIED));
    assert_eq!(claim(&mut db, &s, &decision), Ok(false));
    assert_eq!(claim(&mut db, &s, &ask(SECOND)), Err(CONFLICT));
    let history = history(&mut db, &s).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["id"], ID);
    assert_eq!(project_copy(&mut db, &s, SECOND), Err(DENIED));
    assert_eq!(review(&mut db, &s, SECOND, true), Err(DENIED));
}

#[test]
fn upgrade_and_claim_are_one_transaction() {
    let (mut db, s) = fixture();
    recover(&mut db, &s).unwrap();
    assert!(history(&mut db, &s).unwrap().is_empty());
    assert_eq!(version(&db), Ok(4));
    db.execute_batch(
        "CREATE TEMP TRIGGER fault BEFORE INSERT ON event_outbox
        WHEN NEW.event_type='personal.claimed' BEGIN SELECT RAISE(ABORT,'fault'); END;",
    )
    .unwrap();
    assert_eq!(claim(&mut db, &s, &ask(ID)), Err(UNAVAILABLE));
    assert_eq!(version(&db), Ok(4));
    assert_eq!(
        db.query_row("SELECT count(*) FROM tasks", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    db.execute_batch("DROP TRIGGER fault;").unwrap();
    assert_eq!(claim(&mut db, &s, &ask(ID)), Ok(true));
    assert_eq!(version(&db), Ok(5));
    assert_eq!(history(&mut db, &s).unwrap()[0]["account"], "ChatGPT 0001");
    assert_eq!(
        claim(
            &mut db,
            &s,
            &Claim {
                account: "ChatGPT 0002",
                ..ask(ID)
            }
        ),
        Err(CONFLICT)
    );
    assert_eq!(claim(&mut db, &s, &ask(ID)), Ok(false));
    assert_eq!(claim(&mut db, &s, &ask(SECOND)), Err("ERR_PLAN_BUSY"));
    assert_eq!(
        claim(
            &mut db,
            &s,
            &Claim {
                text: "other",
                ..ask(ID)
            }
        ),
        Err(CONFLICT)
    );
    assert_eq!(
        claim(
            &mut db,
            &s,
            &Claim {
                instructions: "other",
                ..ask(ID)
            }
        ),
        Err(CONFLICT)
    );
    assert_eq!(history(&mut db, &s).unwrap()[0]["status"], "running");
    assert!(db
        .execute("UPDATE tasks SET state='completed'", [])
        .is_err());
    assert!(review(&mut db, &s, ID, true).is_err());
}

#[test]
fn candidate_requires_explicit_owner_review_and_cannot_be_rewritten() {
    for accept in [true, false] {
        let (mut db, mut s) = fixture();
        claim(&mut db, &s, &ask(ID)).unwrap();
        let usage = Usage {
            input: Some(23),
            output: Some(0),
            total: None,
        };
        finish(
            &mut db,
            &s,
            ID,
            "completed",
            Some("private answer"),
            None,
            usage,
            None,
            1234,
        )
        .unwrap();
        assert_eq!(claim(&mut db, &s, &ask(ID)), Ok(false));
        assert_eq!(
            finish(
                &mut db,
                &s,
                ID,
                "completed",
                Some("other"),
                None,
                usage,
                None,
                1235
            ),
            Err(CONFLICT)
        );
        let hist = history(&mut db, &s).unwrap();
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0]["outcome"], "pending");
        assert_eq!(project_copy(&mut db, &s, ID), Err(DENIED));
        assert_eq!(hist[0]["answer"], "private answer");
        assert_eq!(hist[0]["input"], 23);
        assert_eq!(hist[0]["output"], 0);
        assert!(hist[0]["total"].is_null());
        s.config += 1;
        assert_eq!(claim(&mut db, &s, &ask(ID)), Err(CONFLICT));
        review(&mut db, &s, ID, accept).unwrap();
        review(&mut db, &s, ID, accept).unwrap();
        assert_eq!(review(&mut db, &s, ID, !accept), Err(CONFLICT));
        if accept {
            let copy = project_copy(&mut db, &s, ID).unwrap();
            assert_eq!(copy["answer"], "private answer");
            assert_eq!(copy["origin"].as_str().unwrap().len(), 64);
            assert_eq!(copy.as_object().unwrap().len(), 3);
            assert_eq!(project_copy(&mut db, &s, ID).unwrap(), copy);
        } else {
            assert_eq!(project_copy(&mut db, &s, ID), Err(DENIED));
        }
        assert_eq!(
            history(&mut db, &s).unwrap()[0]["outcome"],
            if accept { "accepted" } else { "rejected" }
        );
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM event_outbox
            WHERE destination<>'local' OR payload_json LIKE '%private%'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        s.owner = "wrong".into();
        assert_eq!(project_copy(&mut db, &s, ID), Err(DENIED));
        assert_eq!(history(&mut db, &s), Err(DENIED));
        assert_eq!(review(&mut db, &s, ID, accept), Err(DENIED));
    }
}

#[test]
fn crash_does_not_resume_or_release_a_possible_send() {
    let (mut db, mut s) = fixture();
    claim(&mut db, &s, &ask(ID)).unwrap();
    db.execute_batch(
        "CREATE TEMP TRIGGER fault BEFORE INSERT ON audit_logs
        WHEN NEW.event_type='personal.settled' BEGIN SELECT RAISE(ABORT,'fault'); END;",
    )
    .unwrap();
    assert_eq!(
        finish(
            &mut db,
            &s,
            ID,
            "completed",
            Some("answer"),
            None,
            Usage::default(),
            None,
            1234
        ),
        Err(UNAVAILABLE)
    );
    assert_eq!(history(&mut db, &s).unwrap()[0]["status"], "running");
    db.execute_batch("DROP TRIGGER fault;").unwrap();
    recover(&mut db, &s).unwrap();
    recover(&mut db, &s).unwrap();
    assert_eq!(claim(&mut db, &s, &ask(ID)), Ok(false));
    assert_eq!(history(&mut db, &s).unwrap()[0]["status"], "interrupted");
    let budget: String = db
        .query_row("SELECT budget_json FROM tasks", [], |r| r.get(0))
        .unwrap();
    let budget: Value = serde_json::from_str(&budget).unwrap();
    let attempt = &budget["attempts"][ID];
    assert!(attempt["usage"]["total"].is_null());
    assert_eq!(attempt["usage_pending"], true);
    assert!(claim(&mut db, &s, &ask(SECOND)).unwrap());
    s.config += 1;
    finish(
        &mut db,
        &s,
        SECOND,
        "completed",
        Some("stale"),
        None,
        Usage {
            input: Some(1),
            ..Usage::default()
        },
        None,
        1234,
    )
    .unwrap();
    let item = &history(&mut db, &s).unwrap()[0];
    assert_eq!(item["status"], "failed");
    assert_eq!(item["input"], 1);
    assert!(item["answer"].is_null());
    db.execute("UPDATE personal_text SET grant_revision=2", [])
        .unwrap();
    assert!(history(&mut db, &s).unwrap().is_empty());
}

#[test]
fn stop_failure_deadline_and_history_size_are_bounded() {
    let (mut db, s) = fixture();
    for (id, state, error) in [
        (ID, "stopped", "ERR_PLAN_CANCELLED"),
        (SECOND, "failed", "ERR_MODEL_STREAM"),
    ] {
        assert!(claim(&mut db, &s, &ask(id)).unwrap());
        assert!(finish(
            &mut db,
            &s,
            id,
            state,
            None,
            Some("raw provider response"),
            Usage::default(),
            None,
            1234
        )
        .is_err());
        finish(
            &mut db,
            &s,
            id,
            state,
            None,
            Some(error),
            Usage::default(),
            None,
            1234,
        )
        .unwrap();
        assert_eq!(history(&mut db, &s).unwrap()[0]["status"], state);
        assert!(!claim(&mut db, &s, &ask(id)).unwrap());
    }
    let text = "\u{0001}".repeat(16384);
    let answer = "\u{0002}".repeat(65536);
    for i in 1..=3 {
        let id = format!("{i:032x}");
        let req = Claim {
            text: &text,
            ..ask(&id)
        };
        assert!(claim(&mut db, &s, &req).unwrap());
        finish(
            &mut db,
            &s,
            &id,
            "completed",
            Some(&answer),
            None,
            Usage::default(),
            None,
            if i == 1 { 121000 } else { 1001 },
        )
        .unwrap();
        if i == 1 {
            assert_eq!(
                history(&mut db, &s).unwrap()[0]["error"],
                "ERR_PLAN_EXPIRED"
            );
        }
    }
    let recent = history(&mut db, &s).unwrap();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0]["answer"], answer);
    assert!(serde_json::to_vec(&recent).unwrap().len() < 900 * 1024);
}

/// Uses the real file guard, WAL and compiled-schema verification. No user
/// profile, accounts, network, credential stores or product directories.
#[test]
fn reopen_preserves_file_binding_and_recovers_exactly_once() {
    use crate::personal::vault::Vault;
    use std::fs;
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
            if let Ok(items) = fs::read_dir(&self.0) {
                for item in items {
                    fs::remove_file(item.unwrap().path()).unwrap();
                }
                fs::remove_dir(&self.0).unwrap();
            }
        }
    }
    let root = std::env::temp_dir().join(format!("ledger-{}", crate::personal::id().unwrap()));
    assert!(!root.exists());
    let root = Scratch(root);
    let s = Scope {
        project: None,
        owner: "owner".into(),
        init: "init".into(),
        config: 2,
    };
    let key = {
        let vault = Vault::open_test(&root.0).unwrap();
        let key = vault.ensure_core("owner", "init", None).unwrap();
        vault
            .with_core("owner", "init", &key, |db| {
                assert_eq!(version(db), Ok(4));
                assert!(claim(db, &s, &ask(ID))?);
                Ok(())
            })
            .unwrap();
        key
    };
    let vault = Vault::open_test(&root.0).unwrap();
    assert_eq!(vault.ensure_core("owner", "init", Some(&key)).unwrap(), key);
    assert!(vault
        .ensure_core("someone_else", "init", Some(&key))
        .is_err());
    vault
        .with_core("owner", "init", &key, |db| {
            assert_eq!(version(db), Ok(5));
            recover(db, &s)?;
            assert!(!claim(db, &s, &ask(ID))?);
            Ok(())
        })
        .unwrap();
    vault
        .with_core("owner", "init", &key, |db| {
            recover(db, &s)?;
            assert_eq!(history(db, &s)?[0]["status"], "interrupted");
            assert!(claim(db, &s, &ask(SECOND))?);
            finish(
                db,
                &s,
                SECOND,
                "completed",
                Some("durable answer"),
                None,
                Usage::default(),
                None,
                1030,
            )
        })
        .unwrap();
    vault
        .with_core("owner", "init", &key, |db| {
            let rows = history(db, &s)?;
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0]["answer"], "durable answer");
            review(db, &s, SECOND, true)
        })
        .unwrap();
    vault.ensure_core("owner", "init", Some(&key)).unwrap();
}

#[test]
fn inconsistent_local_records_fail_closed_before_display_or_review() {
    let (mut db, s) = fixture();
    claim(&mut db, &s, &ask(ID)).unwrap();
    finish(
        &mut db,
        &s,
        ID,
        "completed",
        Some("candidate"),
        None,
        Usage::default(),
        None,
        1100,
    )
    .unwrap();
    // Simulate a corrupt disk image in this disposable in-memory fixture.
    // Even if DDL guards are unavailable, the owner and evidence are re-read.
    db.execute_batch(
        "DROP TRIGGER personal_inference_finish;
        UPDATE personal_inference SET answer='unverified';",
    )
    .unwrap();
    assert_eq!(history(&mut db, &s), Err(DENIED));
    assert_eq!(review(&mut db, &s, ID, true), Err(DENIED));
    db.execute_batch(
        "UPDATE personal_inference SET answer='candidate';
        DROP TRIGGER personal_message_fixed;
        UPDATE messages SET body_json=json_object('text','different');",
    )
    .unwrap();
    assert_eq!(history(&mut db, &s), Err(DENIED));
    assert_eq!(review(&mut db, &s, ID, true), Err(DENIED));
}

#[test]
fn stream_failures_store_only_approved_codes_and_never_become_candidates() {
    let (mut db, s) = fixture();
    assert!(claim(&mut db, &s, &ask(ID)).unwrap());
    for value in [
        "ERR_STREAM_UNKNOWN_EXTRA",
        "ERR_STREAM_JSON\nextra",
        "private response",
    ] {
        assert!(finish(
            &mut db,
            &s,
            ID,
            "failed",
            None,
            Some(value),
            Usage::default(),
            None,
            1010
        )
        .is_err());
    }
    finish(
        &mut db,
        &s,
        ID,
        "failed",
        None,
        Some("ERR_STREAM_EOF"),
        Usage::default(),
        None,
        1020,
    )
    .unwrap();
    let item = &history(&mut db, &s).unwrap()[0];
    assert_eq!(item["error"], "ERR_STREAM_EOF");
    assert!(item["answer"].is_null() && item["total"].is_null());
    assert!(review(&mut db, &s, ID, true).is_err());
    assert!(!claim(&mut db, &s, &ask(ID)).unwrap());
}

#[test]
fn local_receipt_keeps_only_checked_response_info_without_changing_schema() {
    let (mut db, s) = fixture();
    claim(&mut db, &s, &ask(ID)).unwrap();
    assert!(history(&mut db, &s).unwrap()[0]["response_info"].is_null());
    let mut h = reqwest::header::HeaderMap::new();
    h.insert(
        reqwest::header::CONTENT_TYPE,
        "application/json".parse().unwrap(),
    );
    h.insert(reqwest::header::SET_COOKIE, "secret".parse().unwrap());
    let info = ResponseInfo::capture(200, reqwest::Version::HTTP_2, &h);
    finish(
        &mut db,
        &s,
        ID,
        "failed",
        None,
        Some("ERR_STREAM_BODY"),
        Usage::default(),
        Some(&info),
        1020,
    )
    .unwrap();
    let row = history(&mut db, &s).unwrap().remove(0);
    assert_eq!(row["response_info"], json!(info));
    assert!(!row.to_string().contains("secret"));
    assert_eq!(version(&db), Ok(5));
    assert_eq!(claim(&mut db, &s, &ask(ID)), Ok(false));
}

fn collaborate(goal: team::Goal, answers: &[&str]) -> (Connection, Scope, Value) {
    let (mut db, s) = fixture();
    let mut steps = vec![];
    for (i, answer) in answers.iter().enumerate() {
        let n = i + 1;
        let gate = if i == 0 {
            None
        } else {
            team::gate(&steps).unwrap()
        };
        let prompt = if i == 0 {
            goal.initial().unwrap()
        } else {
            team::timeline(&steps, gate.as_ref()).unwrap().next.unwrap()
        };
        if n == 4 {
            assert!(prompt.contains("feedback"));
            assert!(prompt.contains(answers[1]));
        }
        let id = team::turn_id(ID, n);
        let link = team::link(ID, &steps, gate);
        let req = Claim {
            id: &id,
            model: team::model(n),
            team: Some(&link),
            text: &prompt,
            now_ms: 1000 + n as i64 * 100,
            ..ask(&id)
        };
        assert_eq!(claim(&mut db, &s, &req), Ok(true));
        assert_eq!(claim(&mut db, &s, &req), Ok(false));
        assert_eq!(history(&mut db, &s).unwrap()[0]["status"], "running");
        finish(
            &mut db,
            &s,
            &id,
            "completed",
            Some(answer),
            None,
            Usage::default(),
            None,
            req.now_ms + 10,
        )
        .unwrap();
        steps = team_log(&mut db, &s, ID).unwrap();
        assert_eq!(steps.len(), n);
        if i > 0 {
            assert_eq!(review(&mut db, &s, &id, true), Err(DENIED));
        }
    }
    let log = history(&mut db, &s).unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0]["id"], ID);
    assert_eq!(
        log[0]["team"]["steps"].as_array().unwrap().len(),
        answers.len()
    );
    (db, s, log[0].clone())
}
fn notice() -> team::Goal {
    team::Goal {
        max_repairs: None,
        text: "写明天九点开会的通知".into(),
        required: "开会".into(),
        source: String::new(),
        cases: vec![],
    }
}

#[test]
fn chatgpt_team_one_history_item_unmodified_criteria_and_user_acceptance() {
    let (mut db, s, item) = collaborate(
        team::Goal {
            max_repairs: Some(2),
            ..notice()
        },
        &[
            "会议日期\n会议时间",
            "明天开会",
            "1|通过|日期明确\n2|修改|缺时间|补上九点",
            "明天九点开会",
            "1|通过|日期明确\n2|通过|时间明确",
        ],
    );
    assert_eq!(item["status"], "completed");
    assert_eq!(item["answer"], "明天九点开会");
    assert_eq!(item["outcome"], "pending");
    assert_eq!(item["team"]["steps"][2]["checks"][1]["fix"], "补上九点");
    assert_eq!(item["team"]["limit"], 7);
    let trace = &item["team"]["steps"];
    assert_eq!(trace[1]["candidate"], trace[2]["candidate"]);
    assert_eq!(trace[3]["candidate"], trace[4]["candidate"]);
    assert_ne!(trace[1]["candidate"], trace[3]["candidate"]);
    let steps = team_log(&mut db, &s, ID).unwrap();
    let old_gate = &steps[2]["team"]["gate"];
    assert!(team::timeline(&steps[..4], Some(old_gate)).is_err());
    assert!(team::timeline(&steps[..4], Some(&json!({"ok":true}))).is_err());
    assert!(!steps[4]["text"].as_str().unwrap().contains("缺时间"));
    assert!(steps[3]["text"].as_str().unwrap().contains("补上九点"));
    for (v, m) in steps.iter().zip([
        "gpt-6.3-astra",
        "gpt-6.2-sol",
        "gpt-6.3-astra",
        "gpt-6.2-sol",
        "gpt-6.3-astra",
    ]) {
        assert_eq!(v["model"], m)
    }
    assert!(team::timeline(&steps, None).unwrap().next.is_none());
    review(&mut db, &s, ID, true).unwrap();
    assert_eq!(history(&mut db, &s).unwrap()[0]["outcome"], "accepted");
    assert_eq!(review(&mut db, &s, ID, false), Err(CONFLICT));
    assert_eq!(
        project_copy(&mut db, &s, &team::turn_id(ID, 4)),
        Err(DENIED)
    );
    let mut forged = steps;
    forged[2]["answer"] = json!("1|通过|日期明确\n2|通过|时间明确");
    assert!(team::timeline(&forged, None).is_err());
}

#[test]
fn chatgpt_team_freezes_shared_limit_and_never_counts_the_initial_attempt_as_repair() {
    for n in 0..=2 {
        let goal = team::Goal {
            max_repairs: Some(n),
            ..notice()
        };
        let mut answers = vec!["会议日期"];
        for _ in 0..=n {
            // The reviewer's claim cannot override the missing required phrase.
            answers.extend(["明天", "1|通过|日期明确"]);
        }
        let (mut db, s, item) = collaborate(goal, &answers);
        assert_eq!(item["team"]["limit"], answers.len());
        assert_eq!(item["error"], "ERR_REVIEW_EXHAUSTED");
        assert_eq!(item["team"]["steps"][2]["passed"], false);
        assert_eq!(review(&mut db, &s, ID, true), Err(DENIED));
        let steps = team_log(&mut db, &s, ID).unwrap();
        assert!(team::timeline(&steps, None).unwrap().next.is_none());
        assert!(team::timeline(&steps, None).unwrap().approved.is_none());
        assert!(item["total"].is_null());
    }
    let mut goal = notice();
    assert!(!goal.initial().unwrap().contains("max_repairs"));
    goal.max_repairs = Some(3);
    assert!(goal.initial().is_err());
}

#[test]
fn chatgpt_team_never_adopts_partial_or_rejected_output() {
    for answers in [
        vec!["日期\n时间", "开会", "1|通过|明确日期"],
        vec!["时间", "开会", "1|修改|无时间"],
        vec!["时间", "开会", "PASS"],
        vec!["时间", "开会", "1|通过|有时间\n1|通过|有时间"],
        vec!["重复\n重复"],
    ] {
        let (mut db, s, item) = collaborate(notice(), &answers);
        assert_eq!(item["error"], "ERR_REVIEW_INVALID");
        assert_eq!(review(&mut db, &s, ID, true), Err(DENIED));
    }
    let (mut db, s, item) = collaborate(
        notice(),
        &[
            "会议日期",
            "明天",
            "1|通过|日期明确",
            "明天",
            "1|通过|日期明确",
            "明天",
            "1|通过|日期明确",
            "明天",
            "1|通过|日期明确",
        ],
    );
    assert_eq!(item["error"], "ERR_REVIEW_EXHAUSTED");
    assert!(item["answer"].is_null());
    assert_eq!(review(&mut db, &s, ID, true), Err(DENIED));
    assert!(team::timeline(&team_log(&mut db, &s, ID).unwrap(), None)
        .unwrap()
        .next
        .is_none());
}

#[test]
fn chatgpt_team_interruption_does_not_create_a_dispatch_or_a_deliverable() {
    let (mut db, s, item) = collaborate(notice(), &["会议时间", "明天开会"]);
    assert_eq!(item["status"], "interrupted");
    assert!(item["answer"].is_null());
    assert_eq!(review(&mut db, &s, ID, true), Err(DENIED));
    recover(&mut db, &s).unwrap();
    assert_eq!(history(&mut db, &s).unwrap(), vec![item]);
    assert_eq!(team_log(&mut db, &s, ID).unwrap().len(), 2);
}

#[test]
#[ignore = "requires built desktop verifier and Electron"]
fn chatgpt_team_real_quickjs_rejects_required_parameter_and_rechecks_default() {
    let goal = team::Goal {
        max_repairs: Some(2),
        text: "价格翻倍，允许省略参数".into(),
        required: String::new(),
        source: "export function price(x?: number) { return x ?? 0 }".into(),
        cases: vec![
            json!({"symbol":"price","args":[],"expected":0,"keep":true}),
            json!({"symbol":"price","args":[3],"expected":6,"keep":false}),
        ],
    };
    let fixed = "export function price(x: number = 0) { return x * 2 }";
    let (_,_,item)=collaborate(goal,&["省略参数返回零\n输入三返回六",
        "export function price(x: number) { return x * 2 }",
        "1|修改|参数必填，省略时结果为NaN|将参数改为x: number = 0\n2|通过|price(3)返回6，符合预期",
        fixed,"1|通过|默认参数为零\n2|通过|三乘二等于六"]);
    assert_eq!(item["team"]["steps"][2]["verification"]["ok"], false);
    assert_eq!(item["team"]["steps"][4]["verification"]["ok"], true);
    assert_eq!(item["answer"], fixed);
}
