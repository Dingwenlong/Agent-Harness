use agent_daemon::{fixture, Fixture};
use agent_kernel::*;
use agent_proto::*;
use agent_storage::Store;
use std::collections::BTreeMap;

/// Exclusive scratch DB. Drop only the file this test created after closing SQLite.
struct TestDb(std::path::PathBuf);

impl TestDb {
    fn new() -> Self {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("harness-{}-{stamp}.db", std::process::id()));
        std::fs::File::create_new(&path).unwrap();
        Self(path)
    }
}
impl Drop for TestDb {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).unwrap();
    }
}

fn setup(retries: u32) -> (Store, TaskKey, Fixture) {
    let (s, b, h) = fixture(retries);
    let mut db = Store::memory("personal").unwrap();
    db.add_space("code", PrivacyMode::LocalOnly, 1).unwrap();
    let k = s.key.clone();
    start(&mut db, s, Some(b), &h.auth).unwrap();
    (db, k, h)
}

#[test]
fn r01_r02_distinct_routes_and_complete_reverification() {
    let (mut db, k, mut h) = setup(1);
    let job = run(&mut db, &k, &mut h).unwrap();
    assert_eq!(job.outcome, Outcome::Accepted);
    assert_eq!(job.history.len(), 2);
    assert_eq!(
        h.calls.iter().map(|t| t.purpose).collect::<Vec<_>>(),
        [
            Purpose::SpaceReasoning,
            Purpose::SubExecution,
            Purpose::TaskTesting,
            Purpose::TaskReview,
            Purpose::TaskRepair,
            Purpose::TaskTesting,
            Purpose::TaskReview
        ]
    );
    for t in &h.calls {
        assert_eq!(
            t.model.model,
            if matches!(t.purpose, Purpose::SpaceReasoning | Purpose::TaskReview) {
                "fixture-high"
            } else {
                "fixture-economy"
            }
        );
    }
    let first = &job.history[0];
    assert_eq!(first.submission.report.failures, 0);
    assert_eq!(first.submission.checks[1].verdict, Verdict::Fail);
    assert_eq!(first.submission.checks[3].verdict, Verdict::Fail);
    assert_eq!(first.review.disposition, Disposition::RequestChanges);
    let second = &job.history[1];
    assert_ne!(first.review.evidence_digest, second.review.evidence_digest);
    assert_eq!(second.submission.report.executed, 4);
    assert_eq!(second.submission.checks.len(), 5);
    assert!(second
        .submission
        .checks
        .iter()
        .all(|c| c.verdict == Verdict::Pass));
    assert_eq!(db.budget(&k).unwrap().attempts.len(), 7);
}

#[test]
fn r03_changed_version_skipped_case_and_new_regression() {
    let (mut db, k, mut h) = setup(1);
    let job = run(&mut db, &k, &mut h).unwrap();
    let sub = &job.history[1].submission;
    let mut report = sub.report.clone();
    report.observed.insert("new.empty".into(), "allow".into());
    report.observed.remove("legacy.valid");
    let checked = verify(&job, sub.candidate.clone(), report).unwrap();
    assert_eq!(checked.checks[0].verdict, Verdict::Fail);
    assert_eq!(checked.checks[2].verdict, Verdict::Fail);
    assert_eq!(
        verify(
            &job,
            sub.candidate.clone(),
            job.history[0].submission.report.clone()
        ),
        Err(Error::Invalid)
    );
}

#[test]
fn r04_model_approval_cannot_cancel_a_mandatory_failure() {
    let (mut db, k, mut h) = setup(1);
    h.repeat_bug = true;
    h.approve_everything = true;
    let job = run(&mut db, &k, &mut h).unwrap();
    assert_eq!(job.outcome, Outcome::Rejected);
    assert_eq!(job.history[1].submission.report.failures, 1);
}

#[test]
fn r04_subjective_check_requires_current_human_decision() {
    let (mut s, b, mut h) = fixture(1);
    s.criteria.push(Check {
        criterion_id: "user".into(),
        required: true,
        rule: Rule::Human,
    });
    let mut db = Store::memory("personal").unwrap();
    db.add_space("code", PrivacyMode::LocalOnly, 1).unwrap();
    let k = s.key.clone();
    start(&mut db, s, Some(b), &h.auth).unwrap();
    let job = run(&mut db, &k, &mut h).unwrap();
    assert_eq!(job.stage, Stage::WaitingHuman);
    assert_eq!(job.outcome, Outcome::Pending);
    assert_eq!(
        human_decision(
            &mut db,
            &k,
            job.revision,
            &job.history[0].review.report_id,
            "user",
            true
        ),
        Err(Error::Stale)
    );
    human_decision(
        &mut db,
        &k,
        job.revision,
        &job.history[1].review.report_id,
        "user",
        false,
    )
    .unwrap();
    assert_eq!(db.load(&k).unwrap().outcome, Outcome::Rejected);
}

#[test]
fn r05_rework_limit_is_in_addition_to_first_round() {
    for retries in [0, 2] {
        let (mut db, k, mut h) = setup(retries);
        h.repeat_bug = true;
        let job = run(&mut db, &k, &mut h).unwrap();
        assert_eq!(job.outcome, Outcome::Rejected);
        assert_eq!(job.round, retries + 1);
        assert_eq!(job.history.len(), (retries + 1) as usize);
        let before = h.calls.len();
        run(&mut db, &k, &mut h).unwrap();
        assert_eq!(h.calls.len(), before);
    }
}

#[test]
fn r06_repeat_failure_escalates_only_to_a_preapproved_mapping() {
    for authorized in [false, true] {
        let (mut s, b, mut h) = fixture(2);
        h.repeat_bug = true;
        if authorized {
            let high = s.policy.stages[&Purpose::TaskReview].clone();
            s.policy.escalated_repair = Some(high.clone());
            assert_eq!(h.auth.validate(&s), Err(Error::Denied));
            let (mut grant, _) = h
                .auth
                .grants
                .iter()
                .find(|(g, _)| g.purpose == Purpose::TaskReview)
                .unwrap()
                .clone();
            grant.purpose = Purpose::TaskRepair;
            h.auth.grants.push((grant, high.model));
        }
        let k = s.key.clone();
        let mut db = Store::memory("personal").unwrap();
        db.add_space("code", PrivacyMode::LocalOnly, 1).unwrap();
        start(&mut db, s, Some(b), &h.auth).unwrap();
        run(&mut db, &k, &mut h).unwrap();
        let reps: Vec<_> = h
            .calls
            .iter()
            .filter(|t| t.purpose == Purpose::TaskRepair)
            .collect();
        assert_eq!(reps.len(), 2);
        assert_eq!(reps[0].model.model, "fixture-economy");
        assert_eq!(
            reps[1].model.model,
            if authorized {
                "fixture-high"
            } else {
                "fixture-economy"
            }
        );
        assert_eq!(
            h.calls
                .iter()
                .filter(|t| t.purpose == Purpose::CriticalDecision)
                .count(),
            1
        );
    }
}

#[test]
fn r07_atomic_reservations_compete_across_file_connections() {
    let temp = TestDb::new();
    let path = temp.0.clone();
    let (s, mut b, h) = fixture(1);
    b.max_total_tokens = 2000;
    let mut db = Store::open(&path, "personal").unwrap();
    db.add_space("code", PrivacyMode::LocalOnly, 1).unwrap();
    start(&mut db, s.clone(), Some(b), &h.auth).unwrap();
    let mut children = vec![];
    for name in ["left", "right"] {
        let mut child = s.clone();
        child.key.task_id = name.into();
        start(&mut db, child.clone(), None, &h.auth).unwrap();
        children.push(db.load(&child.key).unwrap());
    }
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let jobs: Vec<_> = children
        .into_iter()
        .map(|child| {
            let mut db = Store::open(&path, "personal").unwrap();
            let barrier = barrier.clone();
            let auth = h.auth.clone();
            std::thread::spawn(move || {
                barrier.wait();
                begin(&mut db, &child, &auth, 1)
            })
        })
        .collect();
    let results: Vec<_> = jobs.into_iter().map(|j| j.join().unwrap()).collect();
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(
        results.iter().filter(|r| **r == Err(Error::Budget)).count(),
        1
    );
    drop(db);
    assert!(matches!(
        Store::open(&path, "another-owner"),
        Err(Error::Denied)
    ));
    let db = Store::open(&path, "personal").unwrap();
    let mut budget = db.budget(&s.key).unwrap();
    assert_eq!(budget.attempts.len(), 1);
    let (id, c) = budget.attempts.iter().next().unwrap();
    assert_eq!(c.actual, None);
    let id = id.clone();
    let usage = Usage {
        tokens: 55,
        cost_micros: 0,
    };
    settle(&mut budget, &id, usage).unwrap();
    settle(&mut budget, &id, usage).unwrap();
    assert_eq!(
        settle(
            &mut budget,
            &id,
            Usage {
                tokens: 12,
                cost_micros: 0
            }
        ),
        Err(Error::Stale)
    );
}

#[test]
fn r08_resume_after_review_and_never_repeat_unknown_attempt() {
    let temp = TestDb::new();
    let path = temp.0.clone();
    let (s, b, mut h) = fixture(1);
    let k = s.key.clone();
    let mut db = Store::open(&path, "personal").unwrap();
    db.add_space("code", PrivacyMode::LocalOnly, 1).unwrap();
    start(&mut db, s, Some(b), &h.auth).unwrap();
    for _ in 0..4 {
        step(&mut db, &k, &mut h).unwrap();
    }
    let job = db.load(&k).unwrap();
    assert_eq!(job.stage, Stage::Repairing);
    drop(db);
    let mut db = Store::open(&path, "personal").unwrap();
    let t = begin(&mut db, &job, &h.auth, 1).unwrap();
    assert_eq!(begin(&mut db, &job, &h.auth, 1), Err(Error::Stale));
    drop(db);
    let mut db = Store::open(&path, "personal").unwrap();
    assert_eq!(run(&mut db, &k, &mut h), Err(Error::NeedsReview));
    assert_eq!(h.calls.len(), 4);
    let response = || {
        Ok(Response {
            usage: Some(Usage {
                tokens: 22,
                cost_micros: 0,
            }),
            output: Output::Artifact("require_new_only".into()),
        })
    };
    complete(&mut db, &k, &t, &h.auth, 1, response(), None).unwrap();
    assert_eq!(
        complete(&mut db, &k, &t, &h.auth, 1, response(), None),
        Err(Error::Stale)
    );
    let done = run(&mut db, &k, &mut h).unwrap();
    assert_eq!(done.outcome, Outcome::Accepted);
    assert_eq!(done.round, 2);
    assert_eq!(db.budget(&k).unwrap().attempts.len(), 7);
}

#[test]
fn r09_review_privacy_and_return_authorization_are_independent() {
    let (mut db, k, mut h) = setup(1);
    let job = db.load(&k).unwrap();
    let mut remote = job.spec.policy.stages[&Purpose::TaskReview].clone();
    remote.route.backend = ModelBackend::DirectApi;
    remote.route.provider = Provider::OpenAi;
    remote.route.auth_method = AuthMethod::ApiKey;
    remote.route.billing_source = BillingSource::ApiProject;
    let (mut grant, model) = h
        .auth
        .grants
        .iter()
        .find(|(g, _)| g.purpose == Purpose::TaskReview)
        .unwrap()
        .clone();
    grant.backend = remote.route.backend;
    grant.provider = remote.route.provider;
    grant.auth_method = remote.route.auth_method;
    grant.billing_source = remote.route.billing_source;
    h.auth.grants.push((grant, model));
    assert_eq!(
        h.auth.check(&job.spec, Purpose::TaskReview, &remote),
        Err(Error::Denied)
    );
    for _ in 0..4 {
        step(&mut db, &k, &mut h).unwrap();
    }
    h.auth
        .grants
        .retain(|(g, _)| g.purpose != Purpose::TaskRepair);
    assert_eq!(step(&mut db, &k, &mut h), Err(Error::Denied));
    assert_eq!(h.calls.len(), 4);
    assert_eq!(db.load(&k).unwrap().state, TaskState::Blocked);
}

#[test]
fn r10_missing_items_cancellation_and_late_response() {
    let (mut db, k, mut h) = setup(1);
    h.omit_item = true;
    assert_eq!(run(&mut db, &k, &mut h), Err(Error::Invalid));
    let blocked = db.load(&k).unwrap();
    assert_eq!(blocked.round, 1);
    assert_eq!(blocked.state, TaskState::Blocked);
    assert!(blocked.current.is_some());
    cancel(&mut db, &k, blocked.revision).unwrap();
    let old = h.calls.last().unwrap();
    assert_eq!(
        complete(&mut db, &k, old, &h.auth, 2, Err(Error::Denied), None),
        Err(Error::Stale)
    );
    assert_eq!(db.load(&k).unwrap().outcome, Outcome::Cancelled);
}

#[test]
fn expired_deadline_and_fee_limits_stop_before_inference() {
    let (s, mut b, mut h) = fixture(1);
    b.deadline_ms = h.now;
    let mut db = Store::memory("personal").unwrap();
    db.add_space("code", PrivacyMode::LocalOnly, 1).unwrap();
    start(&mut db, s.clone(), Some(b.clone()), &h.auth).unwrap();
    assert_eq!(run(&mut db, &s.key, &mut h), Err(Error::Budget));
    assert!(h.calls.is_empty());
    let mut t = s.policy.stages[&Purpose::TaskReview].clone();
    t.limit.cost_micros = 50;
    b.cost_limits = BTreeMap::from([(BillingSource::LocalCompute, 49)]);
    b.deadline_ms = 90;
    let ticket = Ticket {
        request_id: "r".into(),
        attempt_id: "a".into(),
        model: t.clone(),
        purpose: Purpose::TaskReview,
        snapshot_digest: "s".into(),
        round: 1,
    };
    assert_eq!(reserve(&mut b, &s.key, &ticket, 2, &t), Err(Error::Budget));
    assert!(b.attempts.is_empty());
}

#[test]
fn r10_amend_rejects_inflight_and_invalidates_previous_evidence() {
    let (mut db, k, mut h) = setup(2);
    for _ in 0..4 {
        step(&mut db, &k, &mut h).unwrap();
    }
    let before = db.load(&k).unwrap();
    let mut criteria = before.spec.criteria.clone();
    criteria.push(Check {
        criterion_id: "new-human".into(),
        rule: Rule::Human,
        required: true,
    });
    amend(&mut db, &k, before.revision, criteria, &h.auth).unwrap();
    let after = db.load(&k).unwrap();
    assert_eq!(after.spec.acceptance_revision, 2);
    assert_eq!(after.round, before.round);
    assert_eq!(after.stage, Stage::Planning);
    assert_eq!(db.budget(&k).unwrap().attempts.len(), 4);
    let old = h.calls.last().unwrap();
    assert_eq!(
        complete(&mut db, &k, old, &h.auth, 2, Err(Error::Denied), None),
        Err(Error::Stale)
    );
    begin(&mut db, &after, &h.auth, 2).unwrap();
    assert_eq!(
        amend(&mut db, &k, after.revision + 1, vec![], &h.auth),
        Err(Error::NeedsReview)
    );
}

#[test]
fn explicit_extension_keeps_charged_attempts_and_resumes_at_the_same_stage() {
    let (s, mut b, mut h) = fixture(1);
    b.max_model_attempts = 4;
    let k = s.key.clone();
    let mut db = Store::memory("personal").unwrap();
    db.add_space("code", PrivacyMode::LocalOnly, 1).unwrap();
    start(&mut db, s, Some(b), &h.auth).unwrap();
    assert_eq!(run(&mut db, &k, &mut h), Err(Error::Budget));
    let job = db.load(&k).unwrap();
    assert_eq!(job.stage, Stage::Repairing);
    assert_eq!(job.round, 2);
    resume(
        &mut db,
        &k,
        job.revision,
        &h.auth,
        Some(BudgetExtension {
            additional_attempts: 3,
            additional_tokens: 0,
            additional_micros: BTreeMap::new(),
            deadline_ms: 60000,
        }),
    )
    .unwrap();
    assert_eq!(run(&mut db, &k, &mut h).unwrap().outcome, Outcome::Accepted);
    assert_eq!(db.budget(&k).unwrap().attempts.len(), 7);
}

#[test]
fn invalid_evidence_or_stale_route_cannot_satisfy_a_required_check() {
    let (mut db, k, mut h) = setup(1);
    for _ in 0..3 {
        step(&mut db, &k, &mut h).unwrap();
    }
    let before = db.load(&k).unwrap();
    let ticket = begin(&mut db, &before, &h.auth, h.now).unwrap();
    let submission = before.current.clone().unwrap();
    let response = h
        .infer(
            &ticket,
            Request {
                goal: before.spec.goal.clone(),
                criteria: before.spec.criteria.clone(),
                input: Input::Review {
                    submission,
                    prior_fixes: BTreeMap::new(),
                },
            },
        )
        .unwrap();
    let Output::Review(mut items) = response.output else {
        panic!("expected review")
    };
    items[0].evidence_ids = vec!["another-round".into()];
    assert_eq!(assess(&before, &ticket, items.clone()), Err(Error::Invalid));
    h.auth.identity.config_revision += 1;
    let reply = Response {
        output: Output::Review(items),
        usage: response.usage,
    };
    assert_eq!(
        complete(&mut db, &k, &ticket, &h.auth, h.now, Ok(reply), None),
        Err(Error::Denied)
    );
    let after = db.load(&k).unwrap();
    assert_eq!(after.state, TaskState::Blocked);
    assert!(after.history.is_empty());
    assert_eq!(
        db.budget(&k).unwrap().attempts[&ticket.attempt_id].actual,
        response.usage
    );
}

#[test]
fn unknown_side_effect_blocks_auto_resume_and_replanning() {
    let (mut db, k, h) = setup(1);
    let job = db.load(&k).unwrap();
    let ticket = begin(&mut db, &job, &h.auth, h.now).unwrap();
    assert_eq!(
        complete(
            &mut db,
            &k,
            &ticket,
            &h.auth,
            h.now,
            Err(Error::NeedsReview),
            None
        ),
        Err(Error::NeedsReview)
    );
    let after = db.load(&k).unwrap();
    assert_eq!(after.state, TaskState::NeedsReview);
    assert_eq!(
        resume(&mut db, &k, after.revision, &h.auth, None),
        Err(Error::NeedsReview)
    );
    assert_eq!(
        amend(&mut db, &k, after.revision, vec![], &h.auth),
        Err(Error::NeedsReview)
    );
    assert_eq!(cancel(&mut db, &k, after.revision), Err(Error::NeedsReview));
}
