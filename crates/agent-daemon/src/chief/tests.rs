use super::*;
use agent_kernel::studio::{produce, samples};
use agent_proto::workspace::{Command, Scene};

fn task() -> ChiefTask {
    ChiefTask {
        key: "demo-test".into(),
        board: 1,
        revision: 1,
        goal: "邀请语不超过 10 字".into(),
        required: vec!["潮汐".into()],
        cases: vec![],
        max_chars: Some(20),
        inputs: vec![2],
        atoms: vec![],
        retries: 1,
    }
}

fn fixture() -> Studio {
    Studio::open(Path::new(":memory:"), samples()).unwrap()
}
fn snapshot(db: &mut Studio) -> Value {
    db.apply(Command::State, produce).unwrap()
}

// A reviewer which always claims everything passed must never override a failed hard check.
struct Stub(Authority);
impl Host for Stub {
    fn authority(&self) -> Authority {
        self.0.clone()
    }
    fn now_ms(&self) -> i64 {
        now()
    }
    fn infer(&mut self, t: &Ticket, r: Request) -> Result<Response> {
        let (model, output) = match r.input {
            Input::Plan => (HIGH, Output::Plan("简短邀请".into())),
            Input::Execute { .. } => (
                LOW,
                Output::Artifact("缺少必含词并且字数也明显超过限制。".into()),
            ),
            Input::Test { .. } => (LOW, Output::Tests("全部通过".into())),
            Input::Review { submission, .. } => {
                let raw = format!("通过，符合。{}", "\n通过".repeat(r.criteria.len() - 1));
                assert!(output_items("通过，缺少项目。", &submission, &r.criteria).is_err());
                (
                    HIGH,
                    Output::Review(output_items(&raw, &submission, &r.criteria)?),
                )
            }
            Input::Repair { fixes, .. } => {
                assert!(fixes.values().any(|s| s.contains("不超过 10 字")));
                assert!(fixes.values().any(|s| s.contains("潮汐")));
                (LOW, Output::Artifact("潮汐欢迎你。".into()))
            }
            _ => panic!("unexpected stage"),
        };
        assert_eq!(t.model.model, model);
        assert_eq!(t.model.route.billing_source, BillingSource::LocalCompute);
        Ok(Response {
            output,
            usage: None,
        })
    }
    fn verify_tests(&mut self, c: &Candidate) -> Result<TestReport> {
        Ok(verify_text(c, &task().required, 10))
    }
}

fn process(f: &FrozenTask) -> ReviewLoop {
    let (s, a, b) = spec(f);
    let key = s.key.clone();
    let mut store = Store::memory("personal").unwrap();
    store.ensure_local_space(&key.space_id).unwrap();
    start(&mut store, s, Some(b), &a).unwrap();
    let job = run(&mut store, &key, &mut Stub(a)).unwrap();
    assert_eq!(
        store.budget(&key).unwrap().attempts.len(),
        if f.task.retries == 0 { 4 } else { 7 }
    );
    assert_eq!(job.history[0].submission.report.failures, 2);
    assert_eq!(
        job.history[0].review.disposition,
        Disposition::RequestChanges
    );
    job
}

#[test]
fn hard_checks_force_repair_before_exactly_once_delivery() {
    let mut db = fixture();
    let f = db.start_chief(task()).unwrap().unwrap();
    assert!(db.start_chief(task()).unwrap().is_none());
    let mut other = task();
    other.goal = "新的目标".into();
    assert!(matches!(db.start_chief(other), Err(Error::Stale)));
    let job = process(&f);
    assert_eq!(job.outcome, Outcome::Accepted);
    assert_eq!(job.history.len(), 2);
    db.chief_progress(&f.task.key, &report(&job, 7)).unwrap();
    db.deliver_chief(&f, &job).unwrap();
    assert!(db.deliver_chief(&f, &job).is_err());
    assert!(db.start_chief(task()).unwrap().is_none());
    let s = snapshot(&mut db);
    assert_eq!(s["runs"][0]["placed"], 1);
    assert_eq!(s["jobs"].as_array().unwrap().len(), 1);
    assert_eq!(s["jobs"][0]["state"], "pending");
    assert_eq!(
        s["boards"][0]["scene"]["nodes"].as_array().unwrap().len(),
        5
    );
}

#[test]
fn preserve_newer_layout_when_draft_finishes() {
    let mut db = fixture();
    let f = db.start_chief(task()).unwrap().unwrap();
    let job = process(&f);
    db.apply(
        Command::Save {
            board: 1,
            revision: 1,
            scene: Scene::default(),
        },
        produce,
    )
    .unwrap();
    db.deliver_chief(&f, &job).unwrap();
    let s = snapshot(&mut db);
    assert_eq!(s["runs"][0]["placed"], 0);
    assert_eq!(s["jobs"].as_array().unwrap().len(), 1);
    assert_eq!(s["boards"][0]["scene"]["nodes"], json!([]));
}

#[test]
fn rejection_cancellation_and_interruption_never_publish() {
    let mut db = fixture();
    let mut t = task();
    t.retries = 0;
    let f = db.start_chief(t).unwrap().unwrap();
    let job = process(&f);
    assert_ne!(job.outcome, Outcome::Accepted);
    assert!(db.deliver_chief(&f, &job).is_err());
    db.close_chief(&f.task.key, "rejected", "返工已用尽")
        .unwrap();
    assert_eq!(snapshot(&mut db)["jobs"], json!([]));
    for cancel in [true, false] {
        let mut db = fixture();
        let f = db.start_chief(task()).unwrap().unwrap();
        let job = process(&f);
        if cancel {
            db.cancel_chief(&f.task.key).unwrap();
            db.close_chief(&f.task.key, "failed", "停止").unwrap()
        } else {
            db.recover_chief().unwrap()
        }
        assert!(db.deliver_chief(&f, &job).is_err());
        assert!(db.start_chief(task()).unwrap().is_none());
        let s = snapshot(&mut db);
        assert_eq!(
            s["runs"][0]["state"],
            if cancel { "cancelled" } else { "interrupted" }
        );
        assert_eq!(s["jobs"], json!([]));
    }
}

#[test]
fn enforce_scoped_inputs_and_limits() {
    let mut db = fixture();
    for ids in [vec![1], vec![999], vec![2, 2]] {
        let mut t = task();
        t.inputs = ids;
        assert!(db.start_chief(t).is_err());
    }
    let mut t = task();
    t.atoms = vec![999];
    assert!(db.start_chief(t).is_err());
    t = task();
    t.max_chars = Some(7);
    assert_eq!(t.limit(), 7);
    t.goal = "请控制在 6 字以内".into();
    assert_eq!(t.limit(), 6);
    t.max_chars = Some(0);
    assert!(db.start_chief(t).is_err());
    assert_eq!(snapshot(&mut db)["runs"], json!([]));
}
