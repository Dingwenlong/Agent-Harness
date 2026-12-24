//! G0 only. Disposable offline core copies, no container runtime or Studio.
use agent_proto::{digest, project::canonical_digest, Error, TaskKey};
use agent_storage::{
    project::{Context, Ledger, Plan, Step},
    Store,
};
use rusqlite::Connection;
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Barrier,
    },
};

fn h(s: &str) -> String {
    digest(&s)
}
fn context() -> Context {
    Context {
        key: TaskKey {
            owner_id: "owner".into(),
            space_id: "space".into(),
            task_id: "task".into(),
        },
        actor_id: "actor".into(),
        session_id: "session".into(),
        task_revision: 7,
        acceptance_revision: 3,
        execution_epoch: 5,
        policy_revision: 2,
        binding_digest: h("authority"),
    }
}
fn plan() -> Plan {
    Plan {
        plan_id: "p".into(),
        operation_key: "first".into(),
        plan_digest: h("p"),
        round: 1,
        expires_at_ms: 1000,
        required_ms: 200,
        action_keys: vec![h("a"), h("b")],
    }
}
fn step(id: &str, ask: bool) -> Step {
    let mut step = Step {
        execution_id: id.into(),
        action_key: h(id),
        stage: if id == "auth" {
            "project.authorize"
        } else {
            "project.case"
        }
        .into(),
        request_hash: String::new(),
        input_digest: h(&format!("input-{id}")),
        plugin_binding_digest: h("plugin"),
        executor_version: 3,
        ask,
        reserve_ms: if id == "auth" { 0 } else { 100 },
    };
    step.request_hash = canonical_digest(&step.request("p", &plan().plan_digest)).unwrap();
    step
}
fn approved(l: &mut Ledger, c: &Context) {
    let auth = step("auth", true);
    l.submit(c, &plan(), &auth, 1).unwrap();
    l.decide(c, "auth", true, 2).unwrap();
}
fn permit(l: &mut Ledger, c: &Context) {
    approved(l, c);
    l.claim(c, "auth", &h("intent0"), 3).unwrap();
}

struct CopyDb(PathBuf);
impl CopyDb {
    fn v2() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "centaurus-ledger-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("offline.db");
        Ledger::create_v2_copy(&path, &context(), 300).unwrap();
        Self(path)
    }
    fn db(&self) -> Connection {
        Connection::open(&self.0).unwrap()
    }
    fn open(&self) -> Ledger {
        Ledger::open_copy(&self.0, &context()).unwrap()
    }
    fn upgrade(&self) -> Ledger {
        Ledger::upgrade_copy(&self.0, &context()).unwrap()
    }
    fn race<T: Send>(&self, f: impl Fn(&mut Ledger) -> T + Sync) -> [T; 2] {
        let (mut first, mut second) = (self.open(), self.open());
        let b = Barrier::new(2);
        std::thread::scope(|s| {
            let t = s.spawn(|| {
                b.wait();
                f(&mut first)
            });
            b.wait();
            [f(&mut second), t.join().unwrap()]
        })
    }
}
impl Drop for CopyDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_dir(self.0.parent().unwrap());
    }
}

#[test]
fn permission_is_not_a_blanket_approval() {
    let c = context();
    let mut l = Ledger::memory(&c, 300).unwrap();
    let auth = step("auth", true);
    let a = step("a", true);
    let b = step("b", false);
    approved(&mut l, &c);
    let snap = l.snapshot(&c, "auth").unwrap();
    assert_eq!(snap.state, "pending_approval");
    assert_eq!(snap.approval.as_deref(), Some("approved"));
    assert_eq!(snap.challenge_hash,Some(canonical_digest(&json!({
        "owner_id":"owner","space_id":"space","actor_id":"actor","approval_id":"auth","execution_id":"auth",
        "request_hash":auth.request_hash,"policy_revision":2,"expires_at_ms":1000
    })).unwrap()));
    assert!(l.prepare(&c, "p", &b, 3).is_err());
    let permit = l.claim(&c, "auth", &h("0"), 3).unwrap();
    assert!(l.check_dispatch(&c, &permit, 4).is_err());
    let snap = l.snapshot(&c, "auth").unwrap();
    assert_eq!(snap.slot, 0);
    assert_eq!(snap.state, "completed");
    assert_eq!(snap.receipt_digest, Some(plan().plan_digest));
    assert_eq!(snap.approval.as_deref(), Some("consumed"));
    assert!(l.prepare(&c, "p", &step("other", false), 4).is_err());
    l.prepare(&c, "p", &a, 4).unwrap();
    assert!(l.claim(&c, "a", &h("1"), 5).is_err());
    l.decide(&c, "a", true, 5).unwrap();
    let claim = l.claim(&c, "a", &h("1"), 6).unwrap();
    l.check_dispatch(&c, &claim, 7).unwrap();
    assert_eq!(l.snapshot(&c, "a").unwrap().reserved_ms, 100);
    l.prepare(&c, "p", &b, 8).unwrap();
    assert!(l.claim(&c, "b", &h("2"), 8).is_err());
    assert!(l.finish(&c, &claim, &h("unobserved"), 6, 9).is_err());
    l.observe(&c, &claim, &h("dispatch"), 9).unwrap();
    assert!(l.observe(&c, &claim, &h("dispatch-again"), 10).is_err());
    l.finish(&c, &claim, &h("receipt"), 6, 15).unwrap();
    assert!(l.claim(&c, "a", &h("1"), 16).is_err());
    let b = l.claim(&c, "b", &h("2"), 16).unwrap();
    l.observe(&c, &b, &h("dispatch-b"), 16).unwrap();
    l.finish(&c, &b, &h("receipt-b"), 8, 24).unwrap();
    let snap = l.snapshot(&c, "b").unwrap();
    assert_eq!(snap.slot, 2);
    assert_eq!(
        (
            snap.state.as_str(),
            snap.approval,
            snap.used_ms,
            snap.reserved_ms
        ),
        ("completed", None, 8, 0)
    );
}

#[test]
fn same_key_retries_and_two_window_races_have_a_single_winner() {
    let c = context();
    let db = CopyDb::v2();
    let mut l = db.upgrade();
    assert_eq!(
        db.race(|l| l.submit(&c, &plan(), &step("auth", true), 1).unwrap()),
        ["auth", "auth"]
    );
    let mut other = step("auth", true);
    other.execution_id = "retry".into();
    assert_eq!(l.submit(&c, &plan(), &other, 1).unwrap(), "auth");
    other.plugin_binding_digest = h("drift");
    assert!(l.submit(&c, &plan(), &other, 1).is_err());
    other.request_hash = canonical_digest(&other.request("p", &plan().plan_digest)).unwrap();
    assert!(l.submit(&c, &plan(), &other, 1).is_err());
    let mut alias = plan();
    alias.operation_key = "alias".into();
    assert!(l.submit(&c, &alias, &step("auth", true), 1).is_err());
    assert_eq!(
        db.race(|l| l.decide(&c, "auth", true, 2).is_ok())
            .into_iter()
            .filter(|v| *v)
            .count(),
        1
    );
    assert_eq!(
        db.race(|l| l.claim(&c, "auth", &h("0"), 3).is_ok())
            .into_iter()
            .filter(|v| *v)
            .count(),
        1
    );
    assert_eq!(l.snapshot(&c, "auth").unwrap().task_revision, 10);
}

#[test]
fn identity_drift_expiry_and_denial_fence_unused_grants() {
    let c = context();
    let mut bad = c.clone();
    bad.actor_id.clear();
    assert!(Ledger::memory(&bad, 300).is_err());
    let db = CopyDb::v2();
    let mut l = db.upgrade();
    approved(&mut l, &c);
    for mut foreign in [
        Context {
            actor_id: "stranger".into(),
            ..c.clone()
        },
        Context {
            session_id: "new".into(),
            ..c.clone()
        },
        Context {
            acceptance_revision: 4,
            ..c.clone()
        },
        Context {
            binding_digest: h("other"),
            ..c.clone()
        },
        Context {
            execution_epoch: 6,
            ..c.clone()
        },
    ] {
        assert!(l.snapshot(&foreign, "auth").is_err());
        assert!(l.claim(&foreign, "auth", &h("intent"), 3).is_err());
        foreign.key.owner_id = "unrelated".into();
        assert!(l.cancel(&foreign, "p", 3).is_err());
    }
    db.db()
        .execute_batch("UPDATE spaces SET policy_revision=3")
        .unwrap();
    assert!(l.claim(&c, "auth", &h("intent"), 3).is_err());
    let snap = l.snapshot(&c, "auth").unwrap();
    assert_eq!(
        (snap.state.as_str(), snap.approval.as_deref()),
        ("denied", Some("invalidated"))
    );
    assert!(l.projection(&c).is_err());
    let mut l = Ledger::memory(&c, 300).unwrap();
    approved(&mut l, &c);
    assert!(l.claim(&c, "auth", &h("intent"), 1000).is_err());
    assert_eq!(
        l.snapshot(&c, "auth").unwrap().approval.as_deref(),
        Some("expired")
    );
    assert!(l.claim(&c, "auth", &h("intent"), 900).is_err());
    let mut l = Ledger::memory(&c, 300).unwrap();
    l.submit(&c, &plan(), &step("auth", true), 1).unwrap();
    l.decide(&c, "auth", false, 2).unwrap();
    assert_eq!(
        l.snapshot(&c, "auth").unwrap().approval.as_deref(),
        Some("denied")
    );
    assert!(l.claim(&c, "auth", &h("intent"), 3).is_err());
}

#[test]
fn budget_precedes_consumption_and_failure_closes_downstream() {
    let c = context();
    let mut l = Ledger::memory(&c, 200).unwrap();
    permit(&mut l, &c);
    l.prepare(&c, "p", &step("a", false), 4).unwrap();
    let a = l.claim(&c, "a", &h("a"), 5).unwrap();
    l.observe(&c, &a, &h("dispatch"), 6).unwrap();
    assert!(matches!(
        l.finish(&c, &a, &h("bad"), 101, 107),
        Err(Error::Budget)
    ));
    assert_eq!(l.snapshot(&c, "a").unwrap().reserved_ms, 100);
    l.finish(&c, &a, &h("done"), 70, 108).unwrap();
    // A larger reservation cannot bypass the claim-time limit by passing T0.
    let larger = Step {
        reserve_ms: 150,
        ..step("b", true)
    };
    l.prepare(&c, "p", &larger, 109).unwrap();
    l.decide(&c, "b", true, 110).unwrap();
    assert!(matches!(l.claim(&c, "b", &h("b"), 111), Err(Error::Budget)));
    let b = l.snapshot(&c, "b").unwrap();
    assert_eq!(
        (b.approval.as_deref(), b.reserved_ms, b.intent_digest),
        (Some("approved"), 0, None)
    );
    l.cancel(&c, "p", 112).unwrap();
    assert!(l.claim(&c, "b", &h("b"), 113).is_err());
    assert_eq!(
        l.snapshot(&c, "b").unwrap().approval.as_deref(),
        Some("invalidated")
    );

    let mut l = Ledger::memory(&c, 300).unwrap();
    permit(&mut l, &c);
    l.prepare(&c, "p", &step("a", false), 4).unwrap();
    l.prepare(&c, "p", &step("b", true), 4).unwrap();
    let a = l.claim(&c, "a", &h("a"), 5).unwrap();
    l.observe(&c, &a, &h("dispatch"), 6).unwrap();
    l.fail(&c, &a, &h("failed"), 20, 26).unwrap();
    assert_eq!(l.snapshot(&c, "a").unwrap().state, "failed");
    assert_eq!(
        l.snapshot(&c, "b").unwrap().approval.as_deref(),
        Some("invalidated")
    );
    assert!(l.claim(&c, "b", &h("b"), 27).is_err());
}

#[test]
fn restart_fences_t2_and_old_connections() {
    let c = context();
    let db = CopyDb::v2();
    let mut first = db.upgrade();
    approved(&mut first, &c);
    let new = Context {
        execution_epoch: 6,
        binding_digest: h("restart"),
        ..c.clone()
    };
    assert!(Ledger::open_copy(&db.0, &new).is_err());
    let mut second = Ledger::restart_copy(&db.0, &new, 3).unwrap();
    assert!(Ledger::open_copy(&db.0, &c).is_err());
    assert!(Ledger::restart_copy(&db.0, &new, 4).is_err());
    assert!(first.claim(&c, "auth", &h("intent"), 5).is_err());
    assert!(second.claim(&new, "auth", &h("intent"), 5).is_err());
    let old = second.snapshot(&c, "auth").unwrap();
    assert_eq!(old.approval.as_deref(), Some("invalidated"));
    assert_eq!(old.state, "denied");
    assert!(old.intent_digest.is_none());
}

#[test]
fn cancel_or_crash_after_claim_only_allows_original_reconciliation() {
    for cancel in [true, false] {
        let c = context();
        let db = CopyDb::v2();
        let mut l = db.upgrade();
        permit(&mut l, &c);
        l.prepare(&c, "p", &step("a", false), 4).unwrap();
        let a = l.claim(&c, "a", &h("1"), 5).unwrap();
        if cancel {
            l.cancel(&c, "p", 6).unwrap();
        }
        drop(l);
        let mut new = Context {
            execution_epoch: 6,
            binding_digest: h("restart"),
            ..c.clone()
        };
        let mut l = Ledger::restart_copy(&db.0, &new, 7).unwrap();
        assert!(l.check_dispatch(&c, &a, 8).is_err());
        assert!(l.observe(&c, &a, &h("dispatch"), 9).is_err());
        assert!(l.finish(&c, &a, &h("late"), 40, 50).is_err());
        let held = l.snapshot(&c, "a").unwrap();
        assert_eq!(
            (held.state.as_str(), held.reserved_ms, held.used_ms),
            ("needs_review", 100, 0)
        );
        new.task_revision = held.task_revision;
        let next = Plan {
            plan_id: "next".into(),
            operation_key: "fresh".into(),
            plan_digest: h("new-plan"),
            action_keys: vec![h("c")],
            ..plan()
        };
        let mut auth = Step {
            execution_id: "auth2".into(),
            action_key: h("2"),
            ..step("auth", true)
        };
        auth.request_hash =
            canonical_digest(&auth.request(&next.plan_id, &next.plan_digest)).unwrap();
        assert!(l.submit(&new, &next, &auth, 51).is_err());
        for evt in l.pending(&new).unwrap() {
            l.acknowledge(&new, evt.revision, 51).unwrap();
        }
        assert!(l.prepare_downgrade(&new).is_err());
        assert!(l
            .reconcile(&new, "a", &h("1"), &h("cleanup"), 40, 52)
            .is_err());
        assert!(l
            .reconcile(&c, "a", &h("other"), &h("cleanup"), 40, 52)
            .is_err());
        l.reconcile(&c, "a", &h("1"), &h("cleanup"), 40, 52)
            .unwrap();
        let done = l.snapshot(&c, "a").unwrap();
        l.reconcile(&c, "a", &h("1"), &h("cleanup"), 40, 53)
            .unwrap();
        assert_eq!(done, l.snapshot(&c, "a").unwrap());
        assert_eq!(
            (done.state.as_str(), done.reserved_ms, done.used_ms),
            ("interrupted", 0, 40)
        );
        assert!(l.claim(&c, "a", &h("again"), 54).is_err());
    }
}

#[test]
fn t5_crash_and_disconnected_projection_do_not_resettle() {
    let c = context();
    let db = CopyDb::v2();
    let mut l = db.upgrade();
    let mut card = l.projection(&c).unwrap();
    permit(&mut l, &c);
    l.prepare(&c, "p", &step("a", false), 4).unwrap();
    let a = l.claim(&c, "a", &h("1"), 5).unwrap();
    l.observe(&c, &a, &h("dispatch"), 6).unwrap();
    let raw = db.db();
    raw.execute_batch("CREATE TRIGGER abort_outbox BEFORE INSERT ON event_outbox BEGIN SELECT RAISE(ABORT,'offline fault'); END;").unwrap();
    assert!(l.finish(&c, &a, &h("receipt"), 10, 16).is_err());
    let pending = l.snapshot(&c, "a").unwrap();
    assert_eq!(
        (
            pending.state.as_str(),
            pending.receipt_digest,
            pending.reserved_ms
        ),
        ("dispatched", None, 100)
    );
    raw.execute_batch("DROP TRIGGER abort_outbox;").unwrap();
    l.finish(&c, &a, &h("receipt"), 10, 16).unwrap();
    l.cancel(&c, "p", 17).unwrap();
    drop(l);
    let mut l = db.open();
    let terminal = l.snapshot(&c, "a").unwrap();
    l.finish(&c, &a, &h("receipt"), 10, 18).unwrap();
    assert!(l.finish(&c, &a, &h("other"), 10, 18).is_err());
    assert_eq!(terminal, l.snapshot(&c, "a").unwrap());
    let events = l.pending(&c).unwrap();
    assert_eq!(events.len(), 8);
    assert!(l.acknowledge(&c, events[1].revision, 18).is_err());
    assert!(card.apply(&events[1]).is_err());
    let mut rebuilt = l.projection(&c).unwrap();
    for evt in &events {
        card.apply(evt).unwrap();
        card.apply(evt).unwrap();
        rebuilt.apply(evt).unwrap();
        l.acknowledge(&c, evt.revision, 18).unwrap();
        l.acknowledge(&c, evt.revision, 19).unwrap();
    }
    assert_eq!(card, rebuilt);
    assert_eq!(card.revision, terminal.task_revision);
    assert_eq!(card.state, "cancelled");
    assert!(l.pending(&c).unwrap().is_empty());
    l.prepare_downgrade(&c).unwrap();
    assert!(Store::open(&db.0, &c.key.owner_id).is_err());
    let facts:(i64,i64,i64,i64,i64)=raw.query_row(
        "SELECT (SELECT count(*) FROM audit_logs),(SELECT count(*) FROM event_outbox),
         (SELECT count(*) FROM project_events WHERE execution_id='a' AND kind='receipt' AND ordinal=0),
         (SELECT sum(used_ms) FROM project_events),(SELECT count(*) FROM event_outbox WHERE destination<>'local')",
        [],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).unwrap();
    assert_eq!(facts, (8, 8, 1, 10, 0));
}

#[test]
fn migration_is_opt_in_and_existing_paths_and_tampered_sources_are_rejected() {
    let c = context();
    let db = CopyDb::v2();
    assert!(Ledger::create_v2_copy(&db.0, &c, 300).is_err());
    let raw = db.db();
    let foreign = Context {
        actor_id: "foreign".into(),
        ..c.clone()
    };
    assert!(Ledger::upgrade_copy(&db.0, &foreign).is_err());
    raw.execute_batch("PRAGMA application_id=0;").unwrap();
    assert!(Ledger::upgrade_copy(&db.0, &c).is_err());
    raw.execute_batch("PRAGMA application_id=0x43473031; PRAGMA user_version=1;")
        .unwrap();
    assert!(Ledger::upgrade_copy(&db.0, &c).is_err());
    raw.execute_batch("PRAGMA user_version=2; DROP TRIGGER journal_no_replay; CREATE TRIGGER journal_no_replay BEFORE UPDATE ON tool_journal BEGIN SELECT 1; END;").unwrap();
    assert!(Ledger::upgrade_copy(&db.0, &c).is_err());
    assert_eq!(
        raw.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name LIKE 'project_%'",
            [],
            |r| r.get::<_, usize>(0)
        )
        .unwrap(),
        0
    );
}

#[test]
fn prior_journal_and_unbound_tasks_survive_upgrade_and_reopen() {
    let c = context();
    let db = CopyDb::v2();
    let raw = db.db();
    raw.execute_batch("
        PRAGMA foreign_keys=ON;
        INSERT INTO tasks(owner_id,space_id,task_id,root_space_id,root_task_id,session_id,
            goal,acceptance_json,privacy_mode,scope_json)
        SELECT owner_id,space_id,'legacy',space_id,'legacy',session_id,'old task',
            json_object('revision',1,'criteria',json_array('legacy'),'scope',json('{}')),privacy_mode,scope_json FROM tasks;
        INSERT INTO tool_journal(owner_id,space_id,task_id,session_id,turn_id,step,tool_call_id,
            execution_id,tool_name,tool_version,request_json,request_hash,policy_revision,idempotency_key,
            privacy_mode,scope_json,state,result_hash,result_ref)
        VALUES('owner','space','legacy','session','turn',1,'call','legacy-execution','read','1','{}',
            hex(zeroblob(32)),2,'old-key','local_only','{}','completed',hex(zeroblob(32)),'old-result');").unwrap();
    drop(db.upgrade());
    let mut l = db.open();
    let old = Context {
        key: TaskKey {
            task_id: "legacy".into(),
            ..c.key.clone()
        },
        task_revision: 1,
        acceptance_revision: 1,
        ..c.clone()
    };
    assert!(l.submit(&old, &plan(), &step("auth", true), 1).is_err());
    assert!(l.snapshot(&old, "legacy-execution").is_err());
    assert!(Ledger::upgrade_copy(&db.0, &c).is_err());
    let values:(String,String,u64)=raw.query_row(
        "SELECT j.result_ref,j.state,t.revision FROM tool_journal j JOIN tasks t USING(owner_id,space_id,task_id)
         WHERE idempotency_key='old-key' AND j.execution_id='legacy-execution' AND t.grant_json='{}'",
        [],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
    assert_eq!(values, ("old-result".into(), "completed".into(), 1));
    assert!(raw
        .execute(
            "UPDATE tool_journal SET state='dispatched' WHERE execution_id='legacy-execution'",
            []
        )
        .is_err());
    assert!(raw
        .execute(
            "INSERT INTO tool_journal SELECT * FROM tool_journal WHERE idempotency_key='old-key'",
            []
        )
        .is_err());
}

#[test]
fn failed_intent_is_atomic_then_cancel_and_claim_serialize() {
    let c = context();
    let db = CopyDb::v2();
    let mut l = db.upgrade();
    permit(&mut l, &c);
    l.prepare(&c, "p", &step("a", true), 4).unwrap();
    l.decide(&c, "a", true, 5).unwrap();
    let approved = l.snapshot(&c, "a").unwrap();
    let raw = db.db();
    raw.execute_batch("CREATE TRIGGER fault_intent BEFORE INSERT ON project_events BEGIN SELECT RAISE(ABORT,'intent fault'); END;").unwrap();
    assert!(l.claim(&c, "a", &h("intent"), 6).is_err());
    assert_eq!(l.snapshot(&c, "a").unwrap(), approved);
    raw.execute_batch("DROP TRIGGER fault_intent;").unwrap();
    let counter = AtomicUsize::new(0);
    let result = db.race(|l| {
        if counter.fetch_add(1, Ordering::Relaxed) == 0 {
            l.cancel(&c, "p", 7).unwrap();
            None
        } else {
            l.claim(&c, "a", &h("intent"), 7).ok()
        }
    });
    let snap = l.snapshot(&c, "a").unwrap();
    if let Some(token) = result.into_iter().flatten().next() {
        assert_eq!(
            (
                snap.state.as_str(),
                snap.approval.as_deref(),
                snap.reserved_ms
            ),
            ("needs_review", Some("consumed"), 100)
        );
        assert!(l.check_dispatch(&c, &token, 8).is_err());
        // The loser cannot dispatch. Close the held intent on the original ID.
        l.reconcile(&c, "a", &h("intent"), &h("cleanup"), 0, 8)
            .unwrap();
        let final_state = l.snapshot(&c, "a").unwrap();
        assert_eq!(final_state.state, "interrupted");
        assert_eq!(final_state.reserved_ms, 0);
    } else {
        assert_eq!(
            (
                snap.state.as_str(),
                snap.approval.as_deref(),
                snap.reserved_ms
            ),
            ("cancelled", Some("invalidated"), 0)
        );
        assert!(snap.intent_digest.is_none());
    }
    assert!(l.claim(&c, "a", &h("again"), 9).is_err());
}

#[test]
fn request_preimages_round_trip_for_authorization_and_runtime() {
    let db = CopyDb::v2();
    let c = context();
    let mut l = db.upgrade();
    let mut auth = step("auth", true);
    auth.executor_version += 1;
    assert!(l.submit(&c, &plan(), &auth, 1).is_err());
    permit(&mut l, &c);
    let mut a = step("a", false);
    a.input_digest = h("changed");
    assert!(l.prepare(&c, "p", &a, 4).is_err());
    l.prepare(&c, "p", &step("a", false), 4).unwrap();
    for s in [step("auth", true), step("a", false)] {
        let (raw,targets,request_hash):(String,String,String)=db.db().query_row(
            "SELECT request_json,target_refs_json,request_hash FROM tool_journal WHERE execution_id=?",
            [&s.execution_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
        let body: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(body, s.request("p", &plan().plan_digest));
        assert_eq!(targets, body["target_refs"].to_string());
        assert_eq!(canonical_digest(&body).unwrap(), request_hash);
    }
    l.cancel(&c, "p", 5).unwrap();
}
