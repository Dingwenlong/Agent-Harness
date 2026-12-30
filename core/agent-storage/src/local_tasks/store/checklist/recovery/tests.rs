use super::*;
use crate::local_tasks::store::checklist::tests::{fixture, GOAL, INTENT, OP};
const TAKE: &str = "dddddddddddddddddddddddddddddddd";

fn submit(db: &mut Store, a: &ExecutionAuthority, space: &str, op: &str) -> (Prepared, Lease) {
    let p = db
        .prepare_checklist(a, space, None, GOAL, op, INTENT)
        .unwrap();
    let (_, lease) = db.submit_checklist(a, &p, || Ok(())).unwrap();
    (p, lease.unwrap())
}
fn takeover(r: &reader::Reader, space: &str, id: &str, op: &str) -> Takeover {
    checked_takeover(r, space, id, op, &Value::Null)
}
fn checked_takeover(r: &reader::Reader, space: &str, id: &str, op: &str, turn: &Value) -> Takeover {
    let view = r.task_get(space, id, Some(op)).unwrap();
    assert_eq!(view["recovery_state"], "awaiting_takeover", "{view}");
    assert_eq!(view["allowed_actions"], json!(["task.takeover"]));
    let input = Takeover {
        space: space.into(),
        id: id.into(),
        run_ref: view["run_ref"].as_str().unwrap().into(),
        expected_task_revision: view["task_revision"].as_i64().unwrap(),
        expected_gate_revision: view["gate_revision"].as_i64().unwrap(),
        expected_control_epoch: view["control_epoch"].as_u64().unwrap(),
        op_key: op.into(),
        request_digest: view["request_digest"].as_str().unwrap().into(),
    };
    let preview = r.takeover_preview(&input).unwrap();
    assert_eq!(preview["request_digest"], view["request_digest"]);
    assert_eq!(preview["policy_revision"], view["policy_revision"]);
    assert!(preview["required"].is_string());
    assert_eq!(&preview["turn"], turn);
    assert!(hex(preview["context_digest"].as_str().unwrap(), 64));
    assert!(view.get("turn").is_none());
    assert_eq!(view["goal"], GOAL);
    assert!(view["criterion"].is_string());
    assert_eq!(view["steps"][0]["state"], "queued");
    input
}

fn counters(db: &Store) -> (i64, i64, i64, i64, i64) {
    db.db
        .query_row(
            "SELECT (SELECT count(*) FROM tasks),
        (SELECT count(*) FROM task_operations WHERE kind='takeover'),
        (SELECT count(*) FROM task_operations WHERE kind='advance'),
        (SELECT count(*) FROM approvals WHERE state='consumed'),
        (SELECT sum(json_extract(budget_json,'$.spent')) FROM tasks)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .unwrap()
}

#[test]
fn bounded_wal_pages_and_receipts_ignore_other_registrations_and_pending_writes() {
    let (_path, mut db, a, space) = fixture();
    let pool = db.checklist_readers().unwrap();
    let r = pool.open(&a).unwrap();
    let other = a.connect("observer", 1, u64::MAX).unwrap();
    let o = pool.open(&other).unwrap();
    let extras = [pool.open(&other).unwrap(), pool.open(&a).unwrap()];
    assert!(pool.clone().open(&a).is_err());
    drop(extras);
    let stranger = ExecutionAuthority::desktop(a.workspace(), db.owner()).unwrap();
    assert!(pool.open(&stranger).is_err());
    let (p, _) = submit(&mut db, &a, &space, OP);
    let (next, _) = submit(&mut db, &a, &space, TAKE);
    let tx = db
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let first = r.project_open(&space, None, None, 1).unwrap();
    let second = r
        .project_open(
            &space,
            first["after_task"].as_str(),
            first["after_session"].as_str(),
            1,
        )
        .unwrap();
    assert_ne!(first["tasks"], second["tasks"]);
    assert_eq!(first["tasks"].as_array().unwrap().len(), 1);
    assert!(second["after_task"].is_null());
    assert!(r.project_open(&space, None, None, 21).is_err());
    assert!(!first.to_string().contains("库存"));
    assert!(!second.to_string().contains("库存"));
    assert!(r.task_get(&space, next.task_id(), None).is_ok());
    let receipt = r
        .operation_get(&space, "task.submit", OP, p.request_digest())
        .unwrap();
    assert_eq!(receipt["task_id"], p.task_id());
    assert_eq!(
        r.operation_get(&space, "task.submit", OP, &digest(&"other")),
        Err(CONFLICT)
    );
    assert!(o
        .operation_get(&space, "task.submit", OP, p.request_digest())
        .unwrap()
        .is_null());
    assert!(r.task_get(TAKE, p.task_id(), None).is_err());
    r.read(&space,|_,db,_|{
        let cfg:(bool,bool,i64)=db.query_row("SELECT (SELECT query_only FROM pragma_query_only),
            (SELECT trusted_schema FROM pragma_trusted_schema),(SELECT timeout FROM pragma_busy_timeout)",[],
            |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
        assert_eq!(cfg,(true,false,100));
        assert!(db.execute_batch("DELETE FROM tasks WHERE 0").is_err());
        Ok(())
    }).unwrap();
    tx.rollback().unwrap();
    a.disconnect();
    assert!(r.project_open(&space, None, None, 1).is_err());
    assert!(o.project_open(&space, None, None, 1).is_ok());
}

#[test]
fn interrupted_queue_requires_owner_confirmation_and_only_one_takeover_wins() {
    let (_path, mut db, a, space) = fixture();
    let (p, old) = submit(&mut db, &a, &space, OP);
    let id = p.task_id();
    let b = a.reconnect().unwrap();
    let c = a.connect("second", 1, u64::MAX).unwrap();
    let pool = db.checklist_readers().unwrap();
    let r = pool.open(&b).unwrap();
    let observer = pool.open(&c).unwrap();
    let row = r.task_get(&space, id, Some(TAKE)).unwrap();
    assert_eq!(row["recovery_state"], "in_flight");
    assert!(row.get("request_digest").is_none());
    assert!(r.artifact_get(&space, id, 1, &digest(&"empty")).is_err());
    a.disconnect();
    assert!(db.checklist_advance(&space, id, &old).is_err());
    let input = takeover(&r, &space, id, TAKE);
    let competing = takeover(&observer, &space, id, TAKE);
    assert_ne!(input.request_digest, competing.request_digest);
    db.bind_authority(b.clone());
    let mut stale = input.clone();
    stale.expected_task_revision += 1;
    assert!(db.checklist_takeover(&stale, || panic!()).is_err());
    assert!(db.checklist_takeover(&input, || Err("declined")).is_err());
    assert_eq!(counters(&db), (1, 0, 0, 0, 0));
    let (saved, lease) = db.checklist_takeover(&input, || Ok(())).unwrap();
    assert_eq!(counters(&db), (1, 1, 0, 0, 0));
    db.bind_authority(c.clone());
    assert!(db.checklist_takeover(&competing, || panic!()).is_err());
    assert!(observer
        .operation_get(&space, "task.takeover", TAKE, &input.request_digest)
        .unwrap()
        .is_null());
    db.bind_authority(b.clone());
    let (again, extra) = db.checklist_takeover(&input, || panic!()).unwrap();
    assert_eq!(again, saved);
    assert!(extra.is_none());
    assert!(db.checklist_advance(&space, id, &old).is_err());
    db.checklist_advance(&space, id, &lease.unwrap()).unwrap();
    db.checklist_drain().unwrap();
    assert_eq!(counters(&db), (1, 1, 1, 1, 1));
    let row = r.task_get(&space, id, None).unwrap();
    assert_eq!(row["recovery_state"], "candidate", "{row}");
    assert_eq!(row["version"], 1);
    let hash = row["hash"].as_str().unwrap();
    assert!(row.get("output").is_none());
    assert!(r.artifact_get(&space, id, 2, hash).is_err());
    assert!(r.artifact_get(&space, id, 1, &digest(&"wrong")).is_err());
    let file = r.artifact_get(&space, id, 1, hash).unwrap();
    assert_eq!(sha256(file["output"].as_str().unwrap().as_bytes()), hash);
    assert!(file["evidence"].is_string());
    let desktop = db.detail(&space, id).unwrap();
    assert_eq!(desktop["runtimeRun"], row["run_ref"]);
    assert_eq!(desktop["session"], row["session_id"]);
    assert_eq!(desktop["revision"], row["task_revision"]);
    assert_eq!(desktop["artifacts"][0]["version"], file["version"]);
    assert_eq!(desktop["artifacts"][0]["hash"], file["hash"]);
    assert_eq!(desktop["runs"][0]["evidence"], file["evidence"]);
    assert_eq!(
        r.operation_get(&space, "task.takeover", TAKE, &input.request_digest)
            .unwrap(),
        saved
    );
    assert_eq!(
        r.operation_get(&space, "task.takeover", TAKE, &digest(&"wrong")),
        Err(CONFLICT)
    );
    let (after, extra) = db.checklist_takeover(&input, || panic!()).unwrap();
    assert_eq!(after, saved);
    assert!(extra.is_none());
    assert_eq!(counters(&db), (1, 1, 1, 1, 1));
}

fn change_gate(db: &Store, a: &ExecutionAuthority, space: &str, id: &str, hold: bool) {
    let mut input = db.dispatch_inspect(space, id).unwrap()["dispatch"].clone();
    input.as_object_mut().unwrap().remove("action");
    input["space_id"] = json!(space);
    input["task_id"] = json!(id);
    input["operation_id"] = json!(if hold { OP } else { TAKE });
    let prepared = db
        .prepare_dispatch(
            a.workspace(),
            a.registration(),
            hold,
            serde_json::from_value(input).unwrap(),
        )
        .unwrap();
    assert_eq!(prepared.restricted(), !hold);
    db.commit_dispatch(prepared).unwrap();
}

#[test]
fn ctsk11_recovery_uses_current_methods_for_console_and_paired_readers() {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    let (_path, mut db, a, space) = fixture();
    db.upgrade_test_v9().unwrap();
    db.upgrade_test_v10().unwrap();
    db.upgrade_test_v11().unwrap();
    let observer = a.reconnect().unwrap();
    // The protocol and even a reader may exist before desktop negotiation.
    let pool = db.checklist_readers().unwrap();
    let r = pool.open(&observer).unwrap();
    let foreign = Connection::open_in_memory().unwrap();
    foreign.execute_batch("PRAGMA user_version=11").unwrap();
    assert!(db.reader_bindings().bind(&foreign).is_err());
    let reference = gateway::tests::example(&mut db, &space);
    let live = Arc::new(AtomicBool::new(true));
    db.enable_learning_recall(live.clone()).unwrap();
    let (evidence, lease) = submit(&mut db, &a, &space, "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee");
    db.checklist_advance(&space, evidence.task_id(), &lease)
        .unwrap();
    db.checklist_drain().unwrap();
    let row = db.detail(&space, evidence.task_id()).unwrap();
    db.review(
        &space,
        evidence.task_id(),
        row["revision"].as_i64().unwrap(),
        row["hash"].as_str().unwrap(),
        true,
    )
    .unwrap();
    let caller = db.bot_caller(Some(space.clone()), true).unwrap();
    let mut save = |input: Value| {
        let now = 1_890_000_000_000;
        let i = db
            .learning_prepare(&caller, &nonce().unwrap()[..32], &input, now)
            .unwrap();
        db.learning_commit(&caller, i, &nonce().unwrap(), now)
            .unwrap()
    };
    let source = save(
        json!({"domain":"project","action":"learning.propose","expected":0,"task":evidence.task_id()}),
    );
    save(
        json!({"domain":"project","action":"memory.correct","expected":0,"content":"补充核对依据",
        "source":source["target"],"source_rev":1,"usage":"detail"}),
    );

    let (unheld, first_lease) = submit(&mut db, &a, &space, OP);
    let first = unheld.task_id();
    assert!(unheld.preview()["turn"]["learning"].is_string());
    assert_eq!(
        unheld.preview()["turn"]["preferences"],
        json!(["详细说明步骤与依据"])
    );
    let (go1, wait1) = std::sync::mpsc::channel();
    db.workers.ready = Some(wait1);
    db.checklist_advance(&space, first, &first_lease).unwrap();
    a.disconnect();
    go1.send(()).unwrap();
    db.checklist_drain().unwrap();

    let issuer = observer.reconnect().unwrap();
    db.bind_authority(issuer.clone());
    let (held, second_lease) = submit(&mut db, &issuer, &space, TAKE);
    let second = held.task_id();
    let (go2, wait2) = std::sync::mpsc::channel();
    db.workers.ready = Some(wait2);
    db.checklist_advance(&space, second, &second_lease).unwrap();
    change_gate(&db, &issuer, &space, second, true);
    issuer.disconnect();
    db.bind_authority(observer.clone());
    go2.send(()).unwrap();
    db.checklist_drain().unwrap();

    for id in [first, second] {
        assert!(db.release_method_access(&space, id).unwrap().is_some());
    }
    let page = {
        let _ready = db.console_methods(&space, None).unwrap().prepare().unwrap();
        db.console_snapshot(&space, console::all(), None).unwrap()
    };
    for (id, expected) in [(first, "awaiting_takeover"), (second, "paused")] {
        let row = page["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == id)
            .unwrap();
        assert_eq!(row["stage"], expected);
    }
    let (watched, anchor) = {
        let _ready = db.console_methods(&space, None).unwrap().prepare().unwrap();
        db.console_watch(&space, console::all(), None).unwrap()
    };
    assert_eq!(watched["rows"], page["rows"]);
    {
        let _ready = db.console_methods(&space, None).unwrap().prepare().unwrap();
        let row = db
            .console_detail(&space, console::all(), console::first(&page), second)
            .unwrap();
        assert_eq!(row["dispatch"]["action"], "release");
    }
    {
        let _ready = db
            .console_methods(&space, Some(second))
            .unwrap()
            .prepare()
            .unwrap();
        let row = db.console_key_detail(&anchor.unwrap(), second).unwrap();
        assert_eq!(row["dispatch"]["action"], "release");
    }
    // Real gate and independent WAL projection, with no inherited writer state.
    let takeover = checked_takeover(&r, &space, first, TAKE, &unheld.preview()["turn"]);
    assert_eq!(
        r.task_get(&space, second, None).unwrap()["recovery_state"],
        "paused"
    );
    let offer = r.inspect_release(&space, second, INTENT).unwrap();
    assert_eq!(offer["turn"], held.preview()["turn"]);
    r.recovery_read(&space, first, |s, db, _| {
        gateway::directory_method(db, &s.owner, &space, &reference)?;
        Ok(())
    })
    .unwrap();
    live.store(false, Ordering::Release);
    assert!(r.inspect_release(&space, second, INTENT).is_err());
    assert!(r.takeover_preview(&takeover).is_err());
    db.enable_learning_recall(Arc::new(AtomicBool::new(true)))
        .unwrap();
    r.takeover_preview(&takeover).unwrap();
    let (_, won) = db.checklist_takeover(&takeover, || Ok(())).unwrap();
    assert!(won.is_some());
    db.release_checklist(
        &space,
        second,
        INTENT,
        offer["request_digest"].as_str().unwrap(),
        offer["control_epoch"].as_u64().unwrap(),
        || Ok(()),
    )
    .unwrap();
}

#[test]
fn disconnected_before_first_unit_waits_for_worker_exit_and_resumes_original_dispatch_once() {
    for hold in [false, true] {
        let (_path, mut db, a, space) = fixture();
        let (p, lease) = submit(&mut db, &a, &space, OP);
        let id = p.task_id();
        let b = a.reconnect().unwrap();
        let r = db.checklist_readers().unwrap().open(&b).unwrap();
        let (go, wait) = std::sync::mpsc::channel();
        db.workers.ready = Some(wait);
        db.checklist_advance(&space, id, &lease).unwrap();
        if hold {
            change_gate(&db, &a, &space, id, true)
        }
        a.disconnect();
        db.bind_authority(b.clone());
        let view = r.task_get(&space, id, Some(TAKE)).unwrap();
        assert_eq!(view["state"], "running");
        assert_eq!(
            view["recovery_state"],
            if hold { "paused" } else { "in_flight" }
        );
        assert!(view.get("request_digest").is_none());
        assert!(view["allowed_actions"].as_array().unwrap().is_empty());
        go.send(()).unwrap();
        db.checklist_drain().unwrap();
        assert_eq!(counters(&db), (1, 0, 1, 1, 1));
        if hold {
            let paused = r.task_get(&space, id, Some(TAKE)).unwrap();
            assert_eq!(paused["recovery_state"], "paused");
            assert_eq!(paused["allowed_actions"], json!(["dispatch.release"]));
            assert!(paused.get("request_digest").is_none());
            change_gate(&db, &b, &space, id, false);
            assert_eq!(counters(&db), (1, 0, 1, 1, 1));
        }
        let input = takeover(&r, &space, id, TAKE);
        assert_eq!(input.run_ref, lease.run_ref);
        assert_eq!(input.expected_gate_revision, if hold { 3 } else { 1 });
        let (_, won) = db.checklist_takeover(&input, || Ok(())).unwrap();
        db.checklist_advance(&space, id, &won.unwrap()).unwrap();
        db.checklist_drain().unwrap();
        let view = r.task_get(&space, id, None).unwrap();
        assert_eq!(view["recovery_state"], "candidate", "{view}");
        assert_eq!(view["run_ref"], lease.run_ref);
        assert_eq!(counters(&db), (1, 1, 1, 1, 1));
    }
}

#[test]
fn ordinary_queued_hold_stays_on_desktop_even_after_issuer_loss() {
    let (_path, mut db, a, space) = fixture();
    let (p, _) = submit(&mut db, &a, &space, OP);
    let id = p.task_id();
    let b = a.reconnect().unwrap();
    let r = db.checklist_readers().unwrap().open(&b).unwrap();
    change_gate(&db, &a, &space, id, true);
    a.disconnect();
    db.bind_authority(b);
    let view = r.task_get(&space, id, Some(TAKE)).unwrap();
    assert_eq!(view["recovery_state"], "paused");
    assert!(view["allowed_actions"].as_array().unwrap().is_empty());
    assert!(r.inspect_release(&space, id, TAKE).is_err());
    assert!(db
        .release_checklist(&space, id, TAKE, &digest(&"invalid"), 0, || panic!())
        .is_err());
    assert_eq!(counters(&db), (1, 0, 0, 0, 0));
}

#[test]
fn independent_release_only_reopens_the_unclaimed_gate_and_replays_the_same_decision() {
    let (_path, mut db, a, space) = fixture();
    let (p, lease) = submit(&mut db, &a, &space, OP);
    let id = p.task_id();
    let b = a.reconnect().unwrap();
    let pool = db.checklist_readers().unwrap();
    let r = pool.open(&b).unwrap();
    assert!(r.inspect_release(&space, id, TAKE).is_err());
    let (go, wait) = std::sync::mpsc::channel();
    db.workers.ready = Some(wait);
    db.checklist_advance(&space, id, &lease).unwrap();
    change_gate(&db, &a, &space, id, true);
    assert!(r.inspect_release(&space, id, TAKE).is_err());
    a.disconnect();
    db.bind_authority(b.clone());
    assert!(r.inspect_release(&space, id, TAKE).is_err());
    go.send(()).unwrap();
    db.checklist_drain().unwrap();
    let offer = r.inspect_release(&space, id, TAKE).unwrap();
    assert_eq!(offer["task_revision"], 2);
    assert_eq!(offer["gate_revision"], 2);
    assert_eq!(offer["policy_revision"], 1);
    assert_eq!(offer["goal"], GOAL);
    assert_eq!(offer["run_ref"], lease.run_ref);
    assert_eq!(offer["allowed_actions"], json!(["dispatch.release"]));
    let hash = offer["request_digest"].as_str().unwrap();
    let epoch = offer["control_epoch"].as_u64().unwrap();
    assert!(r.release_receipt(&space, TAKE, hash).unwrap().is_null());
    assert!(db
        .release_checklist(&space, id, TAKE, hash, epoch + 1, || panic!())
        .is_err());
    assert!(db
        .release_checklist(&space, id, TAKE, &digest(&"changed"), epoch, || panic!())
        .is_err());
    assert_eq!(
        db.release_checklist(&space, id, TAKE, hash, epoch, || Err("cancelled")),
        Err("cancelled")
    );
    assert!(r.release_receipt(&space, TAKE, hash).unwrap().is_null());
    assert_eq!(r.inspect_release(&space, id, TAKE).unwrap(), offer);
    let saved = db
        .release_checklist(&space, id, TAKE, hash, epoch, || Ok(()))
        .unwrap();
    assert_eq!(saved["decided"], 3);
    assert_eq!(saved["held"], false);
    let queried = r.release_receipt(&space, TAKE, hash).unwrap();
    for receipt in [&saved, &queried] {
        assert_eq!(receipt["task_id"], id);
        assert_eq!(receipt["request_digest"], hash);
        assert_eq!(receipt["decision"], "release");
        assert!(receipt.get("foreground").is_none());
    }
    assert_eq!(queried, saved);
    assert_eq!(
        db.release_checklist(&space, id, TAKE, hash, epoch, || panic!())
            .unwrap(),
        saved
    );
    assert_eq!(
        r.release_receipt(&space, TAKE, &digest(&"changed")),
        Err(CONFLICT)
    );
    let c = b.connect("other", 1, u64::MAX).unwrap();
    assert!(pool
        .open(&c)
        .unwrap()
        .release_receipt(&space, TAKE, hash)
        .unwrap()
        .is_null());
    assert!(r.inspect_release(&space, id, INTENT).is_err());
    let next = takeover(&r, &space, id, INTENT);
    assert_eq!(next.expected_gate_revision, 3);
    assert_eq!(next.expected_task_revision, 2);
    assert_eq!(counters(&db), (1, 0, 1, 1, 1));
}

#[test]
fn orphaned_dispatch_with_unexpired_lease_is_not_live_or_recoverable() {
    let (_path, mut db, a, space) = fixture();
    let (p, lease) = submit(&mut db, &a, &space, OP);
    let id = p.task_id();
    let b = a.reconnect().unwrap();
    let r = db.checklist_readers().unwrap().open(&b).unwrap();
    let (go, wait) = std::sync::mpsc::channel();
    db.workers.ready = Some(wait);
    db.checklist_advance(&space, id, &lease).unwrap();
    let active = r.task_get(&space, id, None).unwrap();
    assert_eq!(active["state"], "running");
    assert_eq!(active["recovery_state"], "in_flight");
    drop(go);
    assert_eq!(db.checklist_drain(), Err(STALE));
    let view = r.task_get(&space, id, Some(TAKE)).unwrap();
    assert_eq!(view["state"], "needs_review");
    assert_eq!(view["recovery_state"], "needs_review");
    assert!(view.get("request_digest").is_none());
    a.disconnect();
    takeover(&r, &space, id, TAKE);
}

#[test]
fn loss_after_claim_can_settle_once_but_an_unsettled_unit_cannot_be_replayed() {
    static ISSUER: std::sync::Mutex<Option<ExecutionAuthority>> = std::sync::Mutex::new(None);
    for interrupted in [false, true] {
        let (_path, mut db, a, space) = fixture();
        let (p, lease) = submit(&mut db, &a, &space, OP);
        let id = p.task_id();
        let b = a.reconnect().unwrap();
        *ISSUER.lock().unwrap() = Some(a.clone());
        db.executors.produce = if interrupted {
            |_, _| {
                ISSUER.lock().unwrap().take().unwrap().disconnect();
                panic!("simulate worker exit after committed first claim")
            }
        } else {
            |draft, plan| {
                ISSUER.lock().unwrap().take().unwrap().disconnect();
                agent_local_tools::execute::produce_planned(draft, plan)
            }
        };
        let r = db.checklist_readers().unwrap().open(&b).unwrap();
        db.checklist_advance(&space, id, &lease).unwrap();
        assert_eq!(
            db.checklist_drain(),
            if interrupted {
                Err(UNAVAILABLE)
            } else {
                Ok(())
            }
        );
        assert!(a.check().is_err());
        assert_eq!(db.checklist_transfer_ready().unwrap(), !interrupted);
        db.bind_authority(b.clone());
        let view = r.task_get(&space, id, Some(TAKE)).unwrap();
        assert_eq!(
            view["recovery_state"],
            if interrupted {
                "needs_review"
            } else {
                "candidate"
            }
        );
        assert!(view.get("request_digest").is_none());
        assert!(db.checklist_advance(&space, id, &lease).is_err());
        assert_eq!(counters(&db), (1, 0, 1, 1, 1));
    }
}

#[test]
fn takeover_rechecks_approval_after_preview_and_does_not_consume_on_expiry() {
    let (_path, mut db, a, space) = fixture();
    let (p, _) = submit(&mut db, &a, &space, OP);
    let b = a.reconnect().unwrap();
    a.disconnect();
    db.bind_authority(b.clone());
    let r = db.checklist_readers().unwrap().open(&b).unwrap();
    let input = takeover(&r, &space, p.task_id(), TAKE);
    let tx = db.db.transaction().unwrap();
    tx.execute_batch(
        "CREATE TEMP TABLE expired AS SELECT * FROM approvals;
        DELETE FROM approvals;
        INSERT INTO approvals(owner_id,space_id,approval_id,execution_id,actor_id,request_hash,
          policy_revision,challenge_hash,created_at_ms,expires_at_ms)
        SELECT owner_id,space_id,approval_id,execution_id,actor_id,request_hash,
          policy_revision,challenge_hash,1,3 FROM expired;
        UPDATE approvals SET state='approved',decided_at_ms=2 WHERE state='pending';
        DROP TABLE expired;",
    )
    .unwrap();
    tx.commit().unwrap();
    assert!(db.checklist_takeover(&input, || panic!()).is_err());
    let view = r.task_get(&space, p.task_id(), Some(TAKE)).unwrap();
    assert_eq!(view["recovery_state"], "approval_required");
    assert!(view.get("request_digest").is_none());
    assert_eq!(counters(&db), (1, 0, 0, 0, 0));
}

#[test]
fn lost_takeover_receipt_survives_restart_but_old_grant_does_not() {
    let (path, mut db, a, space) = fixture();
    let (p, _) = submit(&mut db, &a, &space, OP);
    let b = a.reconnect().unwrap();
    a.disconnect();
    db.bind_authority(b.clone());
    let r = db.checklist_readers().unwrap().open(&b).unwrap();
    let id = p.task_id();
    let input = takeover(&r, &space, id, TAKE);
    let (saved, lease) = db.checklist_takeover(&input, || Ok(())).unwrap();
    b.disconnect();
    drop(r);
    drop(db);
    let mut db = Store::open(&path.0, super::super::tests::OWNER, false).unwrap();
    let c = ExecutionAuthority::desktop(a.workspace(), db.owner()).unwrap();
    db.bind_authority(c.clone());
    let r = db.checklist_readers().unwrap().open(&c).unwrap();
    assert_eq!(
        r.operation_get(&space, "task.takeover", TAKE, &input.request_digest)
            .unwrap(),
        saved
    );
    let (replay, none) = db.checklist_takeover(&input, || panic!()).unwrap();
    assert_eq!(replay, saved);
    assert!(none.is_none());
    assert!(db.checklist_advance(&space, id, &lease.unwrap()).is_err());
    let fresh = takeover(&r, &space, id, INTENT);
    assert_eq!(fresh.expected_control_epoch, 0);
    assert_ne!(fresh.request_digest, input.request_digest);
    let (_, won) = db.checklist_takeover(&fresh, || Ok(())).unwrap();
    db.checklist_advance(&space, id, &won.unwrap()).unwrap();
    db.checklist_drain().unwrap();
    assert_eq!(counters(&db), (1, 2, 1, 1, 1));
}
