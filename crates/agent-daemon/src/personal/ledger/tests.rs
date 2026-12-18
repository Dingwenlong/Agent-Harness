use super::*;

const ID: &str = "00112233445566778899aabbccddeeff";
const SECOND: &str = "fe112233445566778899aabbccddeeff";

fn fixture() -> (Connection, Scope) {
    let (db, c, _) = crate::personal::tasks::tests::fixture();
    db.execute_batch("PRAGMA trusted_schema=OFF;").unwrap();
    (
        db,
        Scope {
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
