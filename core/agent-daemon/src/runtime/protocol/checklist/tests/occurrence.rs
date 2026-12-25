//! Synthetic R2-02 target adapter only. No scheduler, IPC action or durable
//! occurrence schema. Two windows of one registration compete in the real
//! checklist transaction with a native Lite receipt for each decision.
use super::*;
use std::sync::{atomic::AtomicUsize, Barrier};

#[derive(Clone, Copy)]
struct RoutineOccurrence<'a> {
    key: &'a str,
    revision: u64,
    rule: u64,
    binding: u64,
    control: u64,
}
impl RoutineOccurrence<'_> {
    fn stage(&self, tab: &Session<'_>, session: &str, operation: &str) -> Result<local::Prepared> {
        // The occurrence reserves the unique root key. The window's decision
        // key participates in the intent digest, never in root allocation.
        let target = agent_proto::digest(&(
            "Occurrence",
            self.key,
            self.revision,
            self.rule,
            self.binding,
            self.control,
            tab.grant.epoch,
            operation,
            "checklist",
        ));
        tab.state.work.write(&tab.actor, |db| {
            db.prepare_checklist(
                &tab.actor,
                &tab.view.space,
                Some(session),
                "核对设备；整理清单",
                self.key,
                &target[..32],
            )
        })
    }
}

fn confirm(
    tab: &Session<'_>,
    p: &local::Prepared,
    op_key: &str,
    until: Instant,
) -> Option<lite::Receipt> {
    let question = lite::LocalDecision {
        caller: &tab.actor,
        grant: &tab.grant,
        pid: tab.pid,
        space: &tab.view.space,
        op_key,
        digest: p.request_digest(),
        data: &p.preview(),
        action: "task.submit",
    };
    tab.state
        .lite
        .local(question, Arc::new(AtomicBool::new(true)), until)
        .unwrap()
        .recv_timeout(Duration::from_secs(4))
        .ok()
}

fn claim(
    tab: &Session<'_>,
    p: &local::Prepared,
    seal: lite::Receipt,
    consumed: &AtomicUsize,
) -> Result<Value> {
    tab.state.work.write(&tab.actor, |db| {
        db.submit_checklist(&tab.actor, p, || {
            seal.consume_task(&tab.actor, "task.submit", p.request_digest())?;
            consumed.fetch_add(1, Ordering::AcqRel);
            Ok(())
        })
        .map(|(receipt, _)| receipt)
    })
}

#[test]
fn occurrence_rejects_substitution_expiry_and_duplicate_claims_before_dispatch() {
    static APPROVE: AtomicBool = AtomicBool::new(false);
    let tmp = Temp::new();
    let app = Temp::new();
    let ui = lite::Lite::spawn(|_| APPROVE.load(Ordering::Acquire)).unwrap();
    let (_guard, grant, mut host) = fixture(&tmp, &app, ui);
    let mut a = connect(&host, &grant);
    let mut b = connect(&host, &grant);
    let page = a.project(None, None, None).unwrap();
    b.project(None, None, None).unwrap();
    let session = page["sessions"][0]["id"].as_str().unwrap();
    let key = random(16).unwrap();
    let other = random(16).unwrap();
    let x = RoutineOccurrence {
        key: &key,
        revision: 1,
        rule: 2,
        binding: 3,
        control: 4,
    };
    let first = random(16).unwrap();
    let second = random(16).unwrap();
    let p = x.stage(&a, session, &first).unwrap();
    let q = x.stage(&b, session, &second).unwrap();
    assert_eq!(p.task_id(), q.task_id());
    assert_ne!(p.request_digest(), q.request_digest());
    let db = rusqlite::Connection::open_with_flags(
        tmp.0.join("project-tasks/tasks.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let counts = || {
        db.query_row(
            "SELECT (SELECT count(*) FROM tasks), (SELECT count(*) FROM task_operations),
         (SELECT count(*) FROM approvals), (SELECT count(*) FROM task_runs),
         (SELECT coalesce(sum(json_extract(budget_json,'$.spent')),0) FROM tasks)",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            },
        )
        .unwrap()
    };
    let consumed = AtomicUsize::new(0);
    let deadline = || Instant::now() + Duration::from_secs(10);
    assert!((RoutineOccurrence { key: "", ..x })
        .stage(&a, session, &first)
        .is_err());
    assert!(confirm(&a, &p, &first, deadline()).is_none());
    APPROVE.store(true, Ordering::Release);
    for changed in [
        RoutineOccurrence { key: &other, ..x },
        RoutineOccurrence { revision: 2, ..x },
        RoutineOccurrence { rule: 3, ..x },
        RoutineOccurrence { binding: 4, ..x },
        RoutineOccurrence { control: 5, ..x },
    ] {
        let next = changed.stage(&a, session, &first).unwrap();
        assert_eq!(p.summary()["input_digest"], next.summary()["input_digest"]);
        let seal = confirm(&a, &p, &first, deadline()).unwrap();
        assert_eq!(claim(&a, &next, seal, &consumed), Err("cancelled"));
    }
    let expiry = Instant::now() + Duration::from_millis(750);
    let expired = confirm(&a, &p, &first, expiry).unwrap();
    thread::sleep(expiry.saturating_duration_since(Instant::now()));
    assert_eq!(claim(&a, &p, expired, &consumed), Err("cancelled"));
    let left = confirm(&a, &p, &first, deadline()).unwrap();
    let right = confirm(&b, &q, &second, deadline()).unwrap();
    assert_eq!(counts(), (0, 0, 0, 0, 0));
    assert_eq!(consumed.load(Ordering::Acquire), 0);
    let start = Barrier::new(2);
    let (one, two) = thread::scope(|scope| {
        let worker = scope.spawn(|| {
            start.wait();
            claim(&a, &p, left, &consumed)
        });
        start.wait();
        let result = claim(&b, &q, right, &consumed);
        (worker.join().unwrap(), result)
    });
    let (receipt, winning) = match (one, two) {
        (Ok(r), Err("ERR_IDEMPOTENCY_CONFLICT")) => (r, &p),
        (Err("ERR_IDEMPOTENCY_CONFLICT"), Ok(r)) => (r, &q),
        other => panic!("expected a single claim: {other:?}"),
    };
    assert_eq!(receipt["task_id"], p.task_id());
    let recovered = a
        .lookup(&a.view.space, "task.submit", &key, winning.request_digest())
        .unwrap();
    assert_eq!(receipt, recovered);
    assert_eq!(counts(), (1, 1, 1, 1, 0));
    assert_eq!(consumed.load(Ordering::Acquire), 1);
    drop(db);
    a.actor.disconnect();
    b.actor.disconnect();
    host.stop().unwrap();
}
