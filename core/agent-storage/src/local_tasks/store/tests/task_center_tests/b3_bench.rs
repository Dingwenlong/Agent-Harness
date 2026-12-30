//! Opt-in storage benchmark. Cold = fresh Store on the same on-disk database,
//! not a flushed OS cache. All timings include SQL tracing, without SQL text.
use super::*;
use crate::local_tasks::authority::{nonce, ExecutionAuthority};
use std::{sync::Mutex, time::Instant};

const NOW: i64 = 1_890_000_000_000;
const GOAL: &str = "核实库存\n准备物料\n安排会议\n确认清单";
const N: usize = 20;

#[derive(Default)]
struct Samples {
    us: Vec<u128>,
    sql: Vec<usize>,
}
impl Samples {
    fn run<T>(&mut self, f: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let (v, counts, _) = center::meter::measure(f);
        self.us.push(start.elapsed().as_micros());
        self.sql.push(counts[0].statements + counts[1].statements);
        v
    }
    fn report(&mut self, case: &str, name: &str) {
        if self.us.is_empty() {
            return;
        }
        self.us.sort_unstable();
        self.sql.sort_unstable();
        let n = self.us.len();
        let p = |q: usize| self.us[(n * q).div_ceil(100) - 1];
        eprintln!(
            "B3 {case} {name} n={n} p50_us={} p95_us={} sql={}..{}",
            p(50),
            p(95),
            self.sql[0],
            self.sql[n - 1]
        );
    }
}

#[derive(Default)]
struct Reads {
    wait: Samples,
    center: Samples,
    query: Samples,
    console: Samples,
    memory: Samples,
    locate: Samples,
    block: Samples,
    catchup: Samples,
}

fn write(db: &mut Store, c: &bots::Caller, op: Value) -> Value {
    let i = db
        .learning_prepare(c, &nonce().unwrap()[..32], &op, NOW)
        .unwrap();
    db.learning_commit(c, i, &nonce().unwrap(), NOW).unwrap()
}

fn note(i: usize) -> Value {
    json!({"action":"memory.correct","domain":"project","expected":0,
        "content":format!("复核材料第{i}项")})
}

fn revision(db: &Store, c: &bots::Caller) -> i64 {
    db.learning_read(c, &json!({"action":"learning.status"}))
        .unwrap()["revision"]
        .as_i64()
        .unwrap()
}

impl Reads {
    fn sample(
        &mut self,
        case: &str,
        db: &Mutex<Store>,
        a: &ExecutionAuthority,
        space: &str,
        serial: usize,
        keys: &[Value],
    ) {
        let c = db
            .lock()
            .unwrap()
            .bot_caller(Some(space.into()), true)
            .unwrap();
        let before = if case == "lost" {
            revision(&db.lock().unwrap(), &c)
        } else {
            0
        };
        let mut input = request(Some(space));
        input["bots"] = json!(true);
        let revoked = matches!(case, "revoke" | "lost");
        let reject = |key: &Value| {
            json!({"action":"memory.correct","domain":"project",
            "target":key,"expected":1,"content":"已失效的编辑"})
        };
        let stale = keys.iter().map(reject).collect::<Vec<_>>();
        // Prove the very same edits are admissible before revocation.
        for op in &stale {
            db.lock()
                .unwrap()
                .learning_prepare(&c, &nonce().unwrap()[..32], op, NOW)
                .unwrap();
        }
        // Each prepare and commit takes its own lock. The synthetic proof is
        // generated without the lock, like the native confirmation in between.
        let mut actions = if revoked {
            keys.iter()
                .map(|key| {
                    json!({"action":"memory.revoke","domain":"project",
                "target":key,"expected":1})
                })
                .collect::<Vec<_>>()
        } else if case == "write" {
            vec![note(serial)]
        } else {
            vec![]
        };
        let last = actions.pop();
        let prepare = |op: &Value| {
            db.lock()
                .unwrap()
                .learning_prepare(&c, &nonce().unwrap()[..32], op, NOW)
                .unwrap()
        };
        for (index, op) in actions.iter().enumerate() {
            let intent = prepare(op);
            let proof = nonce().unwrap();
            db.lock()
                .unwrap()
                .learning_commit(&c, intent, &proof, NOW)
                .unwrap();
            assert_eq!(
                db.lock()
                    .unwrap()
                    .learning_prepare(&c, &nonce().unwrap()[..32], &stale[index], NOW)
                    .err(),
                Some(STALE)
            );
        }
        let pending = last.as_ref().map(|op| (prepare(op), nonce().unwrap()));
        // Compete only with the final committed write. Do not deliver events.
        let (tx, rx) = std::sync::mpsc::sync_channel(0);
        std::thread::scope(|s| {
            let writer = pending.map(|(intent, proof)| {
                let c = &c;
                s.spawn(move || {
                    let mut guard = db.lock().unwrap();
                    tx.send(()).unwrap();
                    guard.learning_commit(c, intent, &proof, NOW).unwrap();
                    Instant::now()
                })
            });
            if writer.is_some() {
                rx.recv().unwrap();
            }
            let start = Instant::now();
            let guard = self.wait.run(|| db.lock().unwrap());
            let waited = start.elapsed().as_micros();
            if let Some(writer) = writer {
                let committed = writer.join().unwrap();
                if revoked {
                    // First post-commit request must reject the stale revision,
                    // before a revision poll, rendering or notification delivery.
                    let result = self.block.run(|| {
                        guard.learning_prepare(
                            &c,
                            &nonce().unwrap()[..32],
                            stale.last().unwrap(),
                            NOW,
                        )
                    });
                    *self.block.us.last_mut().unwrap() = committed.elapsed().as_micros();
                    assert_eq!(result.err(), Some(STALE));
                }
            }
            if case == "lost" {
                assert_eq!(self.catchup.run(|| revision(&guard, &c)), before + 1);
            }
            // Only minting and verifying the reader hold the shared lock.
            // Report page cost separately and keep both waits in the gate.
            let mut verify_wait = 0;
            let p = self.center.run(|| {
                let reader = guard.center_reader().unwrap();
                drop(guard);
                let page = reader
                    .page(serde_json::from_value(input).unwrap())
                    .unwrap()
                    .0;
                let at = Instant::now();
                let guard = db.lock().unwrap();
                verify_wait = at.elapsed().as_micros();
                reader.verify(&guard).unwrap();
                page
            });
            self.query
                .us
                .push(*self.center.us.last().unwrap() - verify_wait);
            self.query.sql.push(*self.center.sql.last().unwrap());
            *self.wait.us.last_mut().unwrap() += verify_wait;
            *self.center.us.last_mut().unwrap() += waited;
            assert_eq!(p["counts"]["all"], 1000);
            assert_eq!(p["rows"].as_array().unwrap().len(), 50);
            let guard = db.lock().unwrap();
            let old = self
                .console
                .run(|| guard.console_snapshot(space, console::all(), None).unwrap());
            assert_eq!(old["counts"]["all"], 1000);
            let list = self.memory.run(|| {
                guard
                    .learning_read(&c, &json!({"action":"memory.list","domain":"project"}))
                    .unwrap()
            });
            let items = list["items"].as_array().unwrap();
            assert!(!items.is_empty());
            assert!(items.iter().all(|item| !keys.contains(&item["target"])));
            let r = guard.checklist_readers().unwrap().open(a).unwrap();
            drop(guard);
            let mut h = checklist::history::History::default();
            let q = |v| serde_json::from_value(v).unwrap();
            let found = h
                .find(
                    &r,
                    q(json!({"project_ref":space,"mode":"search",
                "query":"核实库存","limit":1})),
                )
                .unwrap();
            let source = &found["items"][0];
            assert_eq!(source["provenance"], "verified");
            let query = q(json!({"project_ref":space,"mode":"search",
                "source_ref":source["source_ref"],"limit":1}));
            let exact = self.locate.run(|| h.find(&r, query).unwrap());
            assert_eq!(exact["items"][0]["text"], GOAL);
        });
    }

    fn report(&mut self, case: &str, failures: &mut Vec<String>) {
        self.wait.report(case, "mutex");
        self.memory.report(case, "memory");
        self.locate.report(case, "locate");
        self.block.report(case, "block");
        self.catchup.report(case, "status");
        self.query.report(case, "center_query");
        self.center.report(case, "center");
        self.console.report(case, "console");
        for (name, samples) in [("center", &self.center), ("console", &self.console)] {
            let p95 = samples.us[(samples.us.len() * 95).div_ceil(100) - 1];
            if p95 > 300_000 {
                failures.push(format!("{case} {name} p95_us={p95}"));
            }
        }
    }
}

#[test]
#[ignore = "B3 release evidence, builds 1,000 isolated roots and reopens CTSK 11"]
fn b3_thousand_roots() {
    let (root, mut db) = open();
    let space = project_id(OWNER);
    let a = ExecutionAuthority::desktop(&digest(&"b3.benchmark"), OWNER).unwrap();
    db.bind_authority(a.clone());
    for i in 1..1000 {
        history(&mut db, &space, i, "整理清单");
    }
    let p = db
        .prepare_checklist(
            &a,
            &space,
            None,
            GOAL,
            &nonce().unwrap()[..32],
            &nonce().unwrap()[..32],
        )
        .unwrap();
    let (_, lease) = db.submit_checklist(&a, &p, || Ok(())).unwrap();
    db.checklist_advance(&space, p.task_id(), &lease.unwrap())
        .unwrap();
    db.checklist_drain().unwrap();
    db.upgrade_test_v9().unwrap();
    db.upgrade_test_v10().unwrap();
    db.upgrade_test_v11().unwrap();
    let c = db.bot_caller(Some(space.clone()), true).unwrap();
    write(&mut db, &c, note(0));
    let mut keys = (1..=6 * N)
        .map(|i| write(&mut db, &c, note(i))["target"].clone())
        .collect::<Vec<_>>();
    drop(db);
    let mut failures = vec![];
    for case in ["idle", "write", "revoke", "lost"] {
        let mut startup = Samples::default();
        let mut cold = Reads::default();
        let mut warm = Reads::default();
        for round in 0..N {
            let start = Instant::now();
            let mut db =
                Store::existing(&root.0, OWNER, crate::local_tasks::test_executors()).unwrap();
            db.bind_authority(a.clone());
            db.enable_learning_recall(Arc::new(AtomicBool::new(true)))
                .unwrap();
            startup.us.push(start.elapsed().as_micros());
            center::meter::monitor(&mut db.db);
            let db = Mutex::new(db);
            for (offset, run) in [&mut cold, &mut warm].into_iter().enumerate() {
                let count = match case {
                    "revoke" => 2,
                    "lost" => 1,
                    _ => 0,
                };
                let targets = keys.split_off(keys.len() - count);
                run.sample(case, &db, &a, &space, 1000 + round * 2 + offset, &targets);
            }
        }
        startup.us.sort_unstable();
        eprintln!(
            "B3 {case} open n={N} p50_us={} p95_us={}",
            startup.us[N / 2 - 1],
            startup.us[N * 95 / 100 - 1]
        );
        cold.report(&format!("{case}/cold"), &mut failures);
        warm.report(&format!("{case}/warm"), &mut failures);
    }
    assert!(keys.is_empty());
    assert!(failures.is_empty(), "300 ms budget exceeded: {failures:?}");
}
