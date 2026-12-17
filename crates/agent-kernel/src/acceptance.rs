use agent_proto::*;
use std::collections::{BTreeMap, BTreeSet};

/// Only the trusted test adapter can construct facts. A model provides test material, never counts.
pub fn verify(job: &ReviewLoop, candidate: Candidate, report: TestReport) -> Result<Submission> {
    if report.candidate_digest != digest(&candidate)
        || report.environment.trim().is_empty()
        || !report.complete
        || report.observed.len() as u64 > report.executed
        || report.failures > report.executed
        || report.errors > report.executed
    {
        return Err(Error::Invalid);
    }
    let evidence_digest = digest(&(
        &job.spec.key,
        job.spec.acceptance_revision,
        job.round,
        &report,
    ));
    let checks = job
        .spec
        .criteria
        .iter()
        .map(|c| {
            let (verdict, reason) = match &c.rule {
                Rule::TestsPassed
                    if report.executed > 0 && report.errors == 0 && report.failures == 0 =>
                {
                    (Verdict::Pass, "all executed tests passed".into())
                }
                Rule::TestsPassed => (
                    Verdict::Fail,
                    "run a nonempty suite with no failures or errors".into(),
                ),
                Rule::RequiredCases { expected } => {
                    let missing: Vec<_> = expected
                        .iter()
                        .filter(|(k, v)| report.observed.get(*k) != Some(*v))
                        .map(|(k, v)| format!("{k} expected {v}"))
                        .collect();
                    if missing.is_empty() {
                        (Verdict::Pass, "matched frozen cases".into())
                    } else {
                        (Verdict::Fail, missing.join(", "))
                    }
                }
                Rule::Human => (Verdict::WaitingHuman, "user decision required".into()),
            };
            Verification {
                criterion_id: c.criterion_id.clone(),
                verdict,
                reason,
                evidence_ids: vec![evidence_digest.clone()],
            }
        })
        .collect();
    Ok(Submission {
        round: job.round,
        candidate,
        report,
        evidence_digest,
        checks,
    })
}

pub fn assess(job: &ReviewLoop, ticket: &Ticket, items: Vec<ReviewItem>) -> Result<ReviewReport> {
    let sub = job.current.as_ref().ok_or(Error::Stale)?;
    if sub.round != job.round
        || sub.checks.len() != items.len()
        || items.len() != job.spec.criteria.len()
        || ticket.purpose != Purpose::TaskReview
        || ticket.round != job.round
    {
        return Err(Error::Invalid);
    }
    let mut fixes = BTreeMap::new();
    let mut unresolved = false;
    for ((item, check), rule) in items.iter().zip(&sub.checks).zip(&job.spec.criteria) {
        let human = matches!(rule.rule, Rule::Human);
        let blocking = item.issues.iter().any(|i| i.severity == Severity::Blocking);
        if item.criterion_id != rule.criterion_id
            || check.criterion_id != rule.criterion_id
            || item.reason.trim().is_empty()
            || item.evidence_ids.is_empty()
            || item.evidence_ids.iter().collect::<BTreeSet<_>>().len() != item.evidence_ids.len()
            || item
                .evidence_ids
                .iter()
                .any(|id| !check.evidence_ids.contains(id))
            || (item.assessment == Assessment::HumanRequired) != human
            || blocking != (item.assessment == Assessment::ChangesNeeded)
            || (!rule.required && blocking)
        {
            return Err(Error::Invalid);
        }
        for issue in &item.issues {
            if [
                &issue.location_ref,
                &issue.observed,
                &issue.expected,
                &issue.instruction,
                &issue.verification,
            ]
            .iter()
            .any(|v| v.trim().is_empty())
            {
                return Err(Error::Invalid);
            }
            if issue.severity == Severity::Blocking {
                let key = digest(&(&rule.criterion_id, &issue.location_ref, &issue.expected));
                fixes.insert(
                    key,
                    format!(
                        "{}: {} ({})",
                        rule.criterion_id, issue.instruction, issue.verification
                    ),
                );
            }
        }
        if !rule.required {
            continue;
        }
        unresolved |= item.assessment == Assessment::Insufficient;
        if check.verdict == Verdict::Fail {
            // A passing opinion cannot cancel an independently observed regression.
            let key = digest(&(&check.criterion_id, &check.reason));
            fixes.insert(key, format!("{}: {}", check.criterion_id, check.reason));
        }
    }
    let disposition = if unresolved {
        Disposition::Unresolved
    } else if !fixes.is_empty() {
        Disposition::RequestChanges
    } else {
        Disposition::Approve
    };
    let spec = &job.spec;
    Ok(ReviewReport {
        report_id: digest(&(&ticket.request_id, &items)),
        task_key: spec.key.clone(),
        acceptance_revision: spec.acceptance_revision,
        round: job.round,
        candidate_digest: sub.report.candidate_digest.clone(),
        evidence_digest: sub.evidence_digest.clone(),
        policy_revision: spec.policy.revision,
        request_id: ticket.request_id.clone(),
        scope: spec.scope.clone(),
        items,
        disposition,
        fixes,
    })
}

pub(crate) fn decide(job: &mut ReviewLoop, report: ReviewReport) -> Result<()> {
    let repeated = job.history.last().is_some_and(|last| {
        last.review.acceptance_revision == report.acceptance_revision
            && last.review.round + 1 == report.round
            && report
                .fixes
                .keys()
                .any(|k| last.review.fixes.contains_key(k))
    });
    let disposition = report.disposition;
    let submission = job.current.take().ok_or(Error::Stale)?;
    job.history.push(ReviewedRound {
        submission,
        review: report,
    });
    job.escalated = false;
    job.guidance.clear();
    match disposition {
        Disposition::Approve => finalize(job),
        Disposition::Unresolved => {
            job.state = TaskState::Blocked;
            job.pause = Some("insufficient_evidence".into());
            job.current = job.history.last().map(|h| h.submission.clone());
        }
        Disposition::RequestChanges if job.round > job.spec.max_rework_rounds => finalize(job),
        Disposition::RequestChanges if repeated => job.stage = Stage::Deciding,
        Disposition::RequestChanges => next_round(job)?,
    }
    Ok(())
}

pub(crate) fn next_round(job: &mut ReviewLoop) -> Result<()> {
    if job.round > job.spec.max_rework_rounds {
        return Err(Error::Budget);
    }
    job.round = job.round.checked_add(1).ok_or(Error::Budget)?;
    job.stage = Stage::Repairing;
    job.human_decisions.clear();
    Ok(())
}

pub(crate) fn finalize(job: &mut ReviewLoop) {
    let last = job.history.last().expect("verified submission");
    let mut waiting = false;
    let mut failed = false;
    for (rule, c) in job.spec.criteria.iter().zip(&last.submission.checks) {
        if !rule.required {
            continue;
        }
        failed |= c.verdict == Verdict::Fail;
        if c.verdict == Verdict::WaitingHuman {
            match job.human_decisions.get(&c.criterion_id) {
                Some(false) => failed = true,
                None => waiting = true,
                _ => {}
            }
        }
    }
    job.outcome = if failed {
        Outcome::Rejected
    } else if last.review.disposition != Disposition::Approve {
        Outcome::Inconclusive
    } else if waiting {
        Outcome::Pending
    } else {
        Outcome::Accepted
    };
    job.stage = if job.outcome == Outcome::Pending {
        Stage::WaitingHuman
    } else {
        Stage::Stopped
    };
    job.state = TaskState::Completed;
}
