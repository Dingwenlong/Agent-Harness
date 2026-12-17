//! v2.8 G0 / E15. Exercise the real journal and approval triggers in a private
//! SQLite fixture. No migration, RPC, engine, credential or executable tool.
//! IDs and digests stand in for frozen inputs from the trusted planner. Native
//! challenge delivery and full project scope validation are separate checks.

use agent_proto::digest;
use rusqlite::{params, Connection, OptionalExtension, Result, TransactionBehavior::Immediate};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Barrier,
    },
    time::Duration,
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "centaurus-e15-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&dir).unwrap();
        let db = Self(dir);
        let conn = db.connect();
        conn.execute_batch(include_str!("../../../docs/v2/phase-1/schema.sql"))
            .unwrap();
        conn.execute_batch(include_str!("../migrations/002-review.sql"))
            .unwrap();
        conn.execute_batch(include_str!("fixtures/project_approval.sql"))
            .unwrap();
        db
    }

    fn connect(&self) -> Connection {
        let c = Connection::open(self.0.join("fixture.db")).unwrap();
        c.busy_timeout(Duration::from_secs(5)).unwrap();
        c.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON; PRAGMA synchronous=FULL;",
        )
        .unwrap();
        c
    }

    // Separate connections, each competing for the first writer transaction.
    fn race<T: Send>(&self, op: impl Fn(&mut Connection) -> T + Sync) -> [T; 2] {
        let mut first = self.connect();
        let mut second = self.connect();
        let start = Barrier::new(2);
        std::thread::scope(|s| {
            let other = s.spawn(|| {
                start.wait();
                op(&mut first)
            });
            start.wait();
            let here = op(&mut second);
            [here, other.join().unwrap()]
        })
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0.join("fixture.db"));
        let _ = std::fs::remove_dir(&self.0);
    }
}

// Each slot is an ordinary root action. Both runtime slots represent independent
// work with already frozen input, each authorized for a single dispatch.
fn register(c: &Connection, slot: &str, execution: &str, plan: &str) {
    let tool = if slot == "authorize" {
        "project.authorize"
    } else {
        "project.case"
    };
    let hash = digest(&(plan, slot, tool));
    c.execute(
        "INSERT INTO tool_journal(execution_id,owner_id,space_id,task_id,session_id,
           turn_id,step,tool_call_id,tool_name,tool_version,request_json,request_hash,
           policy_revision,idempotency_key,privacy_mode,scope_json)
         VALUES (?1,'owner','space','task','session','turn',1,?2,?3,'1',
           json_object('slot',?2,'plan',?4),?5,1,?6,'local_only','{}')",
        params![execution, slot, tool, plan, hash, digest(&(plan, slot))],
    )
    .unwrap();
    c.execute(
        "INSERT INTO project_steps VALUES ('owner','space','plan',?1,?2)",
        params![execution, slot],
    )
    .unwrap();
    if slot != "direct" {
        assert_eq!(c.execute(
            "UPDATE tool_journal SET state='pending_approval' WHERE execution_id=?1 AND state='planned'",
            [execution],
        ).unwrap(), 1);
        c.execute(
            "INSERT INTO approvals(owner_id,space_id,approval_id,execution_id,actor_id,
               request_hash,policy_revision,challenge_hash,created_at_ms,expires_at_ms)
             VALUES ('owner','space',?1,?1,'actor',?2,1,?3,0,120000)",
            params![execution, hash, digest(&(execution, &hash, "actor"))],
        )
        .unwrap();
    }
}

// T0/T1. A retry returns the original execution. Another operation key cannot
// create a second grant against the same frozen preview.
fn submit(c: &mut Connection, key: &str, plan: &str) -> Option<String> {
    let tx = c.transaction_with_behavior(Immediate).unwrap();
    let n = tx
        .execute(
            "INSERT INTO project_plans VALUES ('owner','space','task','plan',?1,?2,1,1,180000)
         ON CONFLICT DO NOTHING",
            params![key, plan],
        )
        .unwrap();
    if n == 1 {
        register(&tx, "authorize", "permit", plan);
    }
    let original = tx.query_row(
        "SELECT execution_id FROM project_plans JOIN project_steps USING(owner_id,space_id,plan_id)
         WHERE owner_id='owner' AND operation_key=?1 AND plan_digest=?2 AND slot='authorize'",
        params![key, plan],
        |r| r.get(0),
    ).optional().unwrap();
    tx.commit().unwrap();
    original
}

// T2. This is the CAS after the trusted window has checked its in-memory nonce.
fn approve(c: &Connection, execution: &str, actor: &str, now: i64) -> bool {
    c.execute(
        "UPDATE approvals SET state='approved',decided_at_ms=?1
         WHERE execution_id=?2 AND actor_id=?3 AND state='pending' AND expires_at_ms>?1
           AND execution_id IN (SELECT execution_id FROM live_steps
                                WHERE execution_epoch=1 AND expires_at_ms>?1)",
        params![now, execution, actor],
    )
    .unwrap()
        == 1
}

// T3. No success token leaves this function unless the entire transaction has
// committed. The first durable intent is also the one-use reservation.
fn claim(c: &mut Connection, execution: &str, epoch: i64, now: i64) -> Result<bool> {
    let tx = c.transaction_with_behavior(Immediate)?;
    let slot: Option<String> = tx.query_row(
        "SELECT slot FROM live_steps WHERE execution_id=?1 AND execution_epoch=?2 AND expires_at_ms>?3",
        params![execution, epoch, now],
        |r| r.get(0),
    ).optional()?;
    let Some(slot) = slot else { return Ok(false) };
    let initial = if slot == "direct" {
        "planned"
    } else {
        if tx.execute(
            "UPDATE approvals SET state='consumed',consumed_at_ms=?1
             WHERE execution_id=?2 AND actor_id='actor' AND state='approved'
               AND ?1>=decided_at_ms AND ?1<expires_at_ms",
            params![now, execution],
        )? != 1
        {
            return Ok(false);
        }
        "pending_approval"
    };
    if tx.execute(
        "UPDATE tool_journal SET state='dispatched' WHERE execution_id=?1 AND state=?2",
        params![execution, initial],
    )? != 1
    {
        return Ok(false);
    }
    tx.execute(
        "INSERT INTO project_events VALUES (?1,'intent')",
        [execution],
    )?;
    if slot == "authorize" {
        // T5 for the local-only authorization. No external side effects.
        let plan: String = tx.query_row(
            "SELECT plan_digest FROM project_plans WHERE plan_id='plan'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(
            tx.execute(
                "UPDATE tool_journal SET state='completed',result_ref='grant',result_hash=?1
             WHERE execution_id=?2 AND state='dispatched'",
                params![plan, execution],
            )?,
            1
        );
        tx.execute(
            "INSERT INTO project_events VALUES (?1,'receipt')",
            [execution],
        )?;
        register(&tx, "direct", "case-a", &plan);
        register(&tx, "ask", "case-b", &plan);
    }
    tx.commit()?;
    Ok(true)
}

// Cancellation and loss of the session both fence this sole fixture task.
// Unknown effects retain their original intent and may never be redispatched.
fn fence(c: &mut Connection) {
    let tx = c.transaction_with_behavior(Immediate).unwrap();
    tx.execute_batch(
        "UPDATE approvals SET state='invalidated' WHERE state IN ('pending','approved');
         UPDATE tool_journal SET state='denied' WHERE state IN ('planned','pending_approval');
         UPDATE tool_journal SET state='needs_review' WHERE state='dispatched';
         UPDATE tasks SET state=CASE WHEN EXISTS(
            SELECT 1 FROM tool_journal WHERE state='needs_review'
         ) THEN 'needs_review' ELSE 'blocked' END, revision=revision+1;",
    )
    .unwrap();
    tx.commit().unwrap();
}

fn states(c: &Connection, execution: &str, journal: &str, approval: &str) {
    let row: (String, String) = c
        .query_row(
            "SELECT j.state, coalesce(a.state,'none') FROM tool_journal j
         LEFT JOIN approvals a USING(execution_id) WHERE j.execution_id=?1",
            [execution],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(row, (journal.into(), approval.into()));
}

fn intents(c: &Connection) -> usize {
    c.query_row(
        "SELECT count(*) FROM project_events JOIN project_steps USING(execution_id)
         WHERE slot<>'authorize' AND kind='intent'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

fn authorized(db: &Fixture) -> Connection {
    let mut c = db.connect();
    assert_eq!(
        submit(&mut c, "key", &digest(&"A")).as_deref(),
        Some("permit")
    );
    assert!(approve(&c, "permit", "actor", 1));
    assert!(claim(&mut c, "permit", 1, 2).unwrap());
    c
}

#[test]
fn retries_and_competing_windows_obtain_a_single_grant() {
    let db = Fixture::new();
    let plan = digest(&"A");
    let results = db.race(|c| submit(c, "key", &plan));
    assert_eq!(results, [Some("permit".into()), Some("permit".into())]);
    let mut c = db.connect();
    assert_eq!(submit(&mut c, "key", &digest(&"B")), None);
    assert_eq!(submit(&mut c, "new-key", &plan), None);
    assert!(!approve(&c, "permit", "other", 1));
    let decisions = db.race(|c| approve(c, "permit", "actor", 2));
    assert_ne!(decisions[0], decisions[1]);
    states(&c, "permit", "pending_approval", "approved");
    assert!(!claim(&mut c, "case-a", 1, 3).unwrap());
    let grants = db.race(|c| claim(c, "permit", 1, 3).unwrap());
    assert_ne!(grants[0], grants[1]);
    states(&c, "permit", "completed", "consumed");
    assert_eq!(intents(&c), 0);
}

#[test]
fn direct_and_ask_have_distinct_single_use_slots() {
    let db = Fixture::new();
    let mut c = authorized(&db);
    assert!(!claim(&mut c, "case-a", 2, 3).unwrap());
    assert!(!claim(&mut c, "case-b", 1, 3).unwrap());
    let direct = db.race(|c| claim(c, "case-a", 1, 4).unwrap());
    assert_ne!(direct[0], direct[1]);
    assert!(approve(&c, "case-b", "actor", 5));
    let ask = db.race(|c| claim(c, "case-b", 1, 6).unwrap());
    assert_ne!(ask[0], ask[1]);
    states(&c, "case-a", "dispatched", "none");
    states(&c, "case-b", "dispatched", "consumed");
    assert_eq!(intents(&c), 2);
}

#[test]
fn failed_intent_insert_rolls_back_approval_and_dispatch() {
    let db = Fixture::new();
    let mut c = authorized(&db);
    assert!(approve(&c, "case-b", "actor", 3));
    c.execute_batch(
        "CREATE TEMP TRIGGER fail_intent BEFORE INSERT ON project_events
         BEGIN SELECT RAISE(ABORT,'simulated persistence failure'); END;",
    )
    .unwrap();
    let err = claim(&mut c, "case-b", 1, 4).unwrap_err();
    assert!(err.to_string().contains("simulated persistence failure"));
    let reader = db.connect();
    states(&reader, "case-b", "pending_approval", "approved");
    assert_eq!(intents(&reader), 0);
}

#[test]
fn approval_expiry_policy_change_and_missing_grant_block_dispatch() {
    let db = Fixture::new();
    let mut c = authorized(&db);
    assert!(approve(&c, "case-b", "actor", 3));
    assert!(!claim(&mut c, "case-b", 1, 120_000).unwrap());
    assert!(!claim(&mut c, "case-a", 1, 180_000).unwrap());
    c.execute_batch("UPDATE spaces SET policy_revision=2")
        .unwrap();
    assert!(!claim(&mut c, "case-a", 1, 4).unwrap());
    assert_eq!(intents(&c), 0);

    let other = Fixture::new();
    let mut broken = authorized(&other);
    // Simulate unavailable proof even with a present direct-allow action.
    broken
        .execute("DELETE FROM project_events WHERE kind='receipt'", [])
        .unwrap();
    assert!(!claim(&mut broken, "case-a", 1, 4).unwrap());
    assert_eq!(intents(&broken), 0);
}

#[test]
fn restart_after_decision_invalidates_unconsumed_approval() {
    let db = Fixture::new();
    {
        let mut c = db.connect();
        submit(&mut c, "key", &digest(&"A")).unwrap();
        assert!(approve(&c, "permit", "actor", 1));
    }
    let mut c = db.connect();
    fence(&mut c);
    states(&c, "permit", "denied", "invalidated");
    assert!(!claim(&mut c, "permit", 1, 2).unwrap());
    assert_eq!(intents(&c), 0);
}

#[test]
fn cancellation_before_or_after_dispatch_never_replays() {
    for committed in [false, true] {
        let db = Fixture::new();
        let mut c = authorized(&db);
        assert!(approve(&c, "case-b", "actor", 3));
        if committed {
            assert!(claim(&mut c, "case-b", 1, 4).unwrap());
        }
        fence(&mut c);
        if committed {
            states(&c, "case-b", "needs_review", "consumed");
        } else {
            states(&c, "case-b", "denied", "invalidated");
        }
        assert!(!claim(&mut c, "case-a", 1, 5).unwrap());
        assert!(!claim(&mut c, "case-b", 1, 5).unwrap());
        assert_eq!(intents(&c), usize::from(committed));
    }
}
