use crate::{acceptance::*, routing::*};
use agent_proto::*;
use agent_storage::Store;
use std::collections::BTreeMap;

/// Model-visible inputs. The reviewer receives no execution conversation or tools.
#[derive(Debug)]
pub enum Input {
    Plan,
    Execute {
        plan: String,
    },
    Test {
        artifact: String,
    },
    Review {
        submission: Submission,
        prior_fixes: BTreeMap<Id, String>,
    },
    Decide {
        previous: ReviewedRound,
    },
    Repair {
        plan: String,
        candidate: Candidate,
        fixes: BTreeMap<Id, String>,
        guidance: String,
    },
}

#[derive(Debug)]
pub struct Request {
    pub goal: String,
    pub criteria: Vec<Check>,
    pub input: Input,
}

pub enum Output {
    Plan(String),
    Artifact(String),
    Tests(String),
    Review(Vec<ReviewItem>),
    Guidance(String),
}

/// The adapter attaches usage and checks the terminal response, never the model.
pub struct Response {
    pub output: Output,
    pub usage: Option<Usage>,
}

/// Trusted daemon adapters. Model providers never receive the authority or the database.
pub trait Host {
    fn authority(&self) -> Authority;
    fn now_ms(&self) -> Millis;
    fn infer(&mut self, ticket: &Ticket, request: Request) -> Result<Response>;
    fn verify_tests(&mut self, candidate: &Candidate) -> Result<TestReport>;
}

pub fn start(
    store: &mut Store,
    spec: ReviewSpec,
    budget: Option<TaskBudget>,
    auth: &Authority,
) -> Result<()> {
    if spec.acceptance_revision != 1 {
        return Err(Error::Invalid);
    }
    auth.validate(&spec)?;
    store.create(
        &ReviewLoop {
            spec,
            revision: 1,
            stage: Stage::Planning,
            state: TaskState::Running,
            outcome: Outcome::Pending,
            round: 1,
            plan: String::new(),
            artifact: String::new(),
            current: None,
            history: vec![],
            human_decisions: BTreeMap::new(),
            guidance: String::new(),
            escalated: false,
            pending: None,
            pause: None,
        },
        budget,
    )
}

fn request(job: &ReviewLoop) -> Result<Request> {
    let previous = || job.history.last().ok_or(Error::Stale);
    let input = match job.stage {
        Stage::Planning => Input::Plan,
        Stage::Executing => Input::Execute {
            plan: job.plan.clone(),
        },
        Stage::Testing => Input::Test {
            artifact: job.artifact.clone(),
        },
        Stage::Reviewing => Input::Review {
            submission: job.current.clone().ok_or(Error::Stale)?,
            prior_fixes: job
                .history
                .last()
                .filter(|h| h.review.acceptance_revision == job.spec.acceptance_revision)
                .map(|h| h.review.fixes.clone())
                .unwrap_or_default(),
        },
        Stage::Deciding => Input::Decide {
            previous: previous()?.clone(),
        },
        Stage::Repairing => Input::Repair {
            plan: job.plan.clone(),
            candidate: previous()?.submission.candidate.clone(),
            fixes: previous()?.review.fixes.clone(),
            guidance: job.guidance.clone(),
        },
        _ => return Err(Error::Stale),
    };
    Ok(Request {
        goal: job.spec.goal.clone(),
        criteria: job.spec.criteria.clone(),
        input,
    })
}

fn block(job: &mut ReviewLoop, error: &Error) {
    job.state = if *error == Error::NeedsReview {
        TaskState::NeedsReview
    } else {
        TaskState::Blocked
    };
    job.pause = Some(error.to_string());
}

/// Claim and reserve before any adapter call. Interrupted claims are never automatically reissued.
pub fn begin(store: &mut Store, job: &ReviewLoop, auth: &Authority, now: Millis) -> Result<Ticket> {
    store.change(&job.spec.key, job.revision, "review.claim", |current, b| {
        if current.pending.is_some() {
            return Err(Error::NeedsReview);
        }
        if current.state != TaskState::Running || current != job {
            return Err(Error::Stale);
        }
        let attempt = (|| {
            let (purpose, model) = route(current, auth)?;
            let snapshot_digest = digest(current);
            let request_id = digest(&(&snapshot_digest, purpose, current.revision));
            let ticket = Ticket {
                attempt_id: digest(&(&request_id, 1)),
                request_id,
                purpose,
                model,
                snapshot_digest,
                round: current.round,
            };
            let reviewer = current
                .spec
                .policy
                .stages
                .get(&Purpose::TaskReview)
                .ok_or(Error::Denied)?;
            reserve(b, &current.spec.key, &ticket, now, reviewer)?;
            Ok(ticket)
        })();
        match &attempt {
            Ok(t) => current.pending = Some(t.clone()),
            Err(e) => block(current, e),
        }
        Ok(attempt)
    })?
}

fn accept_output(
    job: &mut ReviewLoop,
    ticket: &Ticket,
    output: Output,
    tests: Option<TestReport>,
) -> Result<()> {
    match (job.stage, output) {
        (Stage::Planning, Output::Plan(p)) if !p.trim().is_empty() => {
            job.plan = p;
            job.stage = Stage::Executing;
        }
        (Stage::Executing | Stage::Repairing, Output::Artifact(a)) if !a.trim().is_empty() => {
            job.artifact = a;
            job.stage = Stage::Testing;
        }
        (Stage::Testing, Output::Tests(t)) if !t.trim().is_empty() => {
            let candidate = Candidate {
                artifact: job.artifact.clone(),
                tests: t,
            };
            job.current = Some(verify(job, candidate, tests.ok_or(Error::Invalid)?)?);
            job.stage = Stage::Reviewing;
        }
        (Stage::Reviewing, Output::Review(items)) => {
            let report = assess(job, ticket, items)?;
            decide(job, report)?;
        }
        (Stage::Deciding, Output::Guidance(g)) if !g.trim().is_empty() => {
            job.guidance = g;
            job.escalated = job.spec.policy.escalated_repair.is_some();
            next_round(job)?;
        }
        _ => return Err(Error::Invalid),
    }
    Ok(())
}

/// Consume only the current claim. On invalid output, retain the original candidate and charge.
pub fn complete(
    store: &mut Store,
    key: &TaskKey,
    ticket: &Ticket,
    auth: &Authority,
    now: Millis,
    response: Result<Response>,
    tests: Option<TestReport>,
) -> Result<()> {
    consume(store, key, ticket, auth, now, response, Ok(tests))
}

fn consume(
    store: &mut Store,
    key: &TaskKey,
    ticket: &Ticket,
    auth: &Authority,
    now: Millis,
    response: Result<Response>,
    tests: Result<Option<TestReport>>,
) -> Result<()> {
    let version = store.load(key)?.revision;
    store.change(key, version, "review.consume", |job, b| {
        if job.pending.as_ref() != Some(ticket) || job.state != TaskState::Running {
            return Err(Error::Stale);
        }
        job.pending = None;
        let applied = (|| {
            let response = response?;
            if let Some(actual) = response.usage {
                settle(b, &ticket.attempt_id, actual)?;
            }
            if now >= b.deadline_ms {
                return Err(Error::Budget);
            }
            let (purpose, model) = route(job, auth)?;
            if purpose != ticket.purpose || model != ticket.model || job.round != ticket.round {
                return Err(Error::Stale);
            }
            let mut next = job.clone();
            accept_output(&mut next, ticket, response.output, tests?)?;
            *job = next;
            Ok(())
        })();
        if let Err(ref e) = applied {
            block(job, e);
        }
        Ok(applied)
    })?
}

pub fn step(store: &mut Store, key: &TaskKey, host: &mut impl Host) -> Result<ReviewLoop> {
    let job = store.load(key)?;
    if job.pending.is_some() {
        return Err(Error::NeedsReview);
    }
    let input = request(&job)?;
    let ticket = begin(store, &job, &host.authority(), host.now_ms())?;
    let mut tests = Ok(None);
    let response = (|| {
        host.authority()
            .check(&job.spec, ticket.purpose, &ticket.model)?;
        host.infer(&ticket, input)
    })();
    if let Ok(Response {
        output: Output::Tests(t),
        ..
    }) = &response
    {
        let authorized = host
            .authority()
            .check(&job.spec, ticket.purpose, &ticket.model)
            .is_ok();
        if authorized
            && ticket.purpose == Purpose::TaskTesting
            && !t.trim().is_empty()
            && host.now_ms() < store.budget(&job.spec.root)?.deadline_ms
        {
            tests = host
                .verify_tests(&Candidate {
                    artifact: job.artifact,
                    tests: t.clone(),
                })
                .map(Some);
        }
    }
    consume(
        store,
        key,
        &ticket,
        &host.authority(),
        host.now_ms(),
        response,
        tests,
    )?;
    store.load(key)
}

pub fn run(store: &mut Store, key: &TaskKey, host: &mut impl Host) -> Result<ReviewLoop> {
    let mut job = store.load(key)?;
    while job.state == TaskState::Running {
        job = step(store, key, host)?;
    }
    Ok(job)
}

/// Trusted user path only. No model output has a variant that can call this operation.
pub fn human_decision(
    store: &mut Store,
    key: &TaskKey,
    revision: Revision,
    report_id: &str,
    criterion_id: &str,
    accept: bool,
) -> Result<()> {
    store.change(key, revision, "review.human", |job, _| {
        let last = job.history.last().ok_or(Error::Stale)?;
        if job.stage != Stage::WaitingHuman
            || last.review.report_id != report_id
            || !job.spec.criteria.iter().any(|c| {
                c.required && c.criterion_id == criterion_id && matches!(c.rule, Rule::Human)
            })
            || job.human_decisions.contains_key(criterion_id)
        {
            return Err(Error::Stale);
        }
        job.human_decisions.insert(criterion_id.into(), accept);
        finalize(job);
        Ok(())
    })
}

pub fn cancel(store: &mut Store, key: &TaskKey, revision: Revision) -> Result<()> {
    store.change(key, revision, "review.cancel", |job, _| {
        if job.stage == Stage::Stopped {
            return Err(Error::Stale);
        }
        if job.pending.is_some() || job.state == TaskState::NeedsReview {
            return Err(Error::NeedsReview);
        }
        job.stage = Stage::Stopped;
        job.state = TaskState::Cancelled;
        job.outcome = Outcome::Cancelled;
        Ok(())
    })
}

/// Only the trusted task owner may invoke these operations after a separate confirmation.
/// The loop cannot amend its own criteria, change its destinations or enlarge its budget.
pub fn amend(
    store: &mut Store,
    key: &TaskKey,
    revision: Revision,
    criteria: Vec<Check>,
    auth: &Authority,
) -> Result<()> {
    store.change(key, revision, "review.amend", |job, _| {
        if job.pending.is_some() || job.state == TaskState::NeedsReview {
            return Err(Error::NeedsReview);
        }
        if job.stage == Stage::Stopped || job.spec.criteria == criteria {
            return Err(Error::Stale);
        }
        job.spec.acceptance_revision += 1;
        job.spec.criteria = criteria;
        auth.validate(&job.spec)?;
        job.stage = Stage::Planning;
        job.state = TaskState::Running;
        job.current = None;
        job.plan.clear();
        job.guidance.clear();
        job.artifact.clear();
        job.human_decisions.clear();
        job.escalated = false;
        job.pause = None;
        Ok(())
    })
}

pub struct BudgetExtension {
    pub additional_attempts: u32,
    pub additional_tokens: u64,
    pub additional_micros: BTreeMap<BillingSource, u64>,
    pub deadline_ms: Millis,
}

pub fn resume(
    store: &mut Store,
    key: &TaskKey,
    revision: Revision,
    auth: &Authority,
    extension: Option<BudgetExtension>,
) -> Result<()> {
    store.change(key, revision, "review.resume", |job, b| {
        if job.pending.is_some() || job.state == TaskState::NeedsReview {
            return Err(Error::NeedsReview);
        }
        if job.state != TaskState::Blocked || job.stage == Stage::Stopped {
            return Err(Error::Stale);
        }
        auth.validate(&job.spec)?;
        if let Some(delta) = extension {
            if &job.spec.root != key || delta.deadline_ms < b.deadline_ms {
                return Err(Error::Denied);
            }
            b.max_model_attempts = b
                .max_model_attempts
                .checked_add(delta.additional_attempts)
                .ok_or(Error::Budget)?;
            b.max_total_tokens = b
                .max_total_tokens
                .checked_add(delta.additional_tokens)
                .ok_or(Error::Budget)?;
            for (source, amount) in delta.additional_micros {
                let limit = b.cost_limits.entry(source).or_default();
                *limit = limit.checked_add(amount).ok_or(Error::Budget)?;
            }
            b.deadline_ms = delta.deadline_ms;
        }
        job.pause = None;
        job.state = TaskState::Running;
        Ok(())
    })
}
