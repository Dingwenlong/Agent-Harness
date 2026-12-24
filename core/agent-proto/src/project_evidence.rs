//! G0 structural checks for the case portion of project_evidence_v1.
//! Production issuer authentication, authoritative build/diff/cleanup facts and
//! final task evaluation remain separate requirements.

use super::{
    present, receipt, valid_digest, valid_task, verify_receipt, ActionKey, CleanupState,
    CollectorProof, Receipt, ReceiptFacts, Side, MAX_SAFE,
};
use crate::{Digest, Error, Id, Result, Revision, TaskKey};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoundBinding {
    pub task_key: TaskKey,
    pub acceptance_revision: Revision,
    pub plan_digest: Digest,
    pub round: u32,
    pub patch_digest: Digest,
    pub baseline_digest: Digest,
    pub candidate_digest: Digest,
    pub profile_digest: Digest,
    pub suite_digest: Digest,
}

impl RoundBinding {
    /// First version permits just one case attempt per side and round.
    pub fn case_key(&self, side: Side, id: &str) -> Result<Digest> {
        if side == Side::Control {
            return Err(Error::Invalid);
        }
        ActionKey {
            task_key: &self.task_key,
            acceptance_revision: self.acceptance_revision,
            plan: &self.plan_digest,
            round: self.round,
            side,
            stage: "project.case",
            unit_id: id,
            attempt_no: 1,
        }
        .digest()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExitKind {
    Success,
    Failed,
    Timeout,
    OutOfMemory,
    Skipped,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceUsage {
    pub elapsed_ms: u64,
    pub cpu_ms: u64,
    pub peak_memory_bytes: u64,
    pub io_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseReceiptV1 {
    pub execution_id: Id,
    pub action_key: Digest,
    pub dispatch_digest: Digest,
    pub side: Side,
    pub case_id: Id,
    pub attempt_no: u32,
    pub build_receipt_digest: Digest,
    pub executable_digest: Digest,
    pub input_digest: Digest,
    pub comparison_revision: Revision,
    pub observed_ref: Option<Id>,
    pub observed_digest: Option<Digest>,
    pub exit_kind: ExitKind,
    pub started: bool,
    pub finished: bool,
    pub output_complete: bool,
    pub resource_usage: ResourceUsage,
    pub collector_ref: Id,
    pub receipt_digest: Digest,
}

impl CaseReceiptV1 {
    pub fn compute_digest(&self) -> Result<Digest> {
        receipt::digest_body(self)
    }
}

/// Resolved case receipts only. Lists preserve order and duplicates on the wire.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoundCasesV1 {
    pub binding: RoundBinding,
    pub baseline: Vec<CaseReceiptV1>,
    pub candidate: Vec<CaseReceiptV1>,
}

// Trusted inputs are intentionally not Deserialize. Supply these from the frozen
// suite, authenticated collector and core journal, never from the report itself.
pub struct FrozenCase {
    pub case_id: Id,
    pub required: bool,
    pub input_digest: Digest,
    pub comparison_revision: Revision,
    /// G0 exact equality of raw observation bytes. Changes to old behavior
    /// require a separately frozen expectation for each side.
    pub expected_baseline: Digest,
    pub expected_candidate: Digest,
}

pub struct RecordedCase {
    pub execution_id: Id,
    pub dispatch_digest: Digest,
    pub started: bool,
    /// Digest already authenticated on the trusted channel, absent on lost reply.
    pub authenticated_digest: Option<Digest>,
}

pub struct RecordedRun {
    pub build_execution_id: Id,
    pub build_receipt_digest: Digest,
    pub executable_digest: Digest,
    pub by_case_id: BTreeMap<Id, RecordedCase>,
}

/// Tracks one build and its own case records. The side, execution authority
/// and plan are retained until both sides have been paired.
pub struct CollectedRun {
    binding: RoundBinding,
    side: Side,
    collector_ref: Id,
    collector_generation: u64,
    execution_epoch: Revision,
    run: RecordedRun,
}

fn matches_plan(facts: &ReceiptFacts<'_>, binding: &RoundBinding) -> bool {
    facts.action.task_key == &binding.task_key
        && facts.action.acceptance_revision == binding.acceptance_revision
        && facts.action.plan == binding.plan_digest
        && facts.action.round == binding.round
}

impl CollectedRun {
    /// Seed only from a successful, cleaned-up build. Compilation coverage and
    /// the actual artifact bytes must have been checked outside the guest.
    pub fn from_build_receipt(
        binding: &RoundBinding,
        facts: &ReceiptFacts<'_>,
        proof: &CollectorProof<'_>,
        action: &Receipt,
    ) -> Result<Self> {
        verify_receipt(facts, proof, action)?;
        if action.cleanup_state != CleanupState::Complete {
            return Err(Error::NeedsReview);
        }
        if !matches_plan(facts, binding)
            || facts.action.stage != "project.build"
            || facts.action.side == Side::Control
            || action.exit_kind != ExitKind::Success
        {
            return Err(Error::Invalid);
        }
        Ok(Self {
            binding: binding.clone(),
            side: facts.action.side,
            collector_ref: action.issuer_ref.clone(),
            collector_generation: action.collector_generation,
            execution_epoch: facts.intent.execution_epoch,
            run: RecordedRun {
                build_execution_id: action.execution_id.clone(),
                build_receipt_digest: action.receipt_digest.clone(),
                executable_digest: action.artifact_digest.clone().ok_or(Error::Invalid)?,
                by_case_id: BTreeMap::new(),
            },
        })
    }

    /// The action's content-addressed observations_ref points at the immutable
    /// case receipt. This binds every observation to the authenticated payload
    /// without a digest cycle. Starts are supplied by the supervisor log.
    pub fn record_case(
        &mut self,
        facts: &ReceiptFacts<'_>,
        proof: &CollectorProof<'_>,
        action: &Receipt,
        case: &CaseReceiptV1,
        started: bool,
    ) -> Result<()> {
        verify_receipt(facts, proof, action)?;
        if action.cleanup_state != CleanupState::Complete {
            return Err(Error::NeedsReview);
        }
        if !matches_plan(facts, &self.binding)
            || action.issuer_ref != self.collector_ref
            || action.collector_generation != self.collector_generation
            || facts.intent.execution_epoch != self.execution_epoch
            || facts.action.stage != "project.case"
            || facts.action.side != self.side
            || facts.action.side != case.side
            || facts.action.unit_id != case.case_id
            || facts.action.attempt_no != 1
            || case.attempt_no != 1
            || case.started != started
            || !facts
                .intent
                .prerequisite_receipts
                .contains(&self.run.build_receipt_digest)
            || case.build_receipt_digest != self.run.build_receipt_digest
            || case.executable_digest != self.run.executable_digest
            || case.execution_id == self.run.build_execution_id
            || action.execution_id != case.execution_id
            || action.action_key != case.action_key
            || action.dispatch_digest != case.dispatch_digest
            || action.input_digest != case.input_digest
            || action.exit_kind != case.exit_kind
            || action.resource_usage != case.resource_usage
            || action.issuer_ref != case.collector_ref
            || action.observations_ref.as_ref() != Some(&case.receipt_digest)
            || case.compute_digest()? != case.receipt_digest
            || self.run.by_case_id.contains_key(&case.case_id)
        {
            return Err(Error::Invalid);
        }
        self.run.by_case_id.insert(
            case.case_id.clone(),
            RecordedCase {
                execution_id: action.execution_id.clone(),
                dispatch_digest: action.dispatch_digest.clone(),
                started,
                authenticated_digest: Some(case.receipt_digest.clone()),
            },
        );
        Ok(())
    }
}

pub struct RoundFacts {
    pub binding: RoundBinding,
    pub collector_ref: Id,
    pub cases: Vec<FrozenCase>,
    pub baseline: RecordedRun,
    pub candidate: RecordedRun,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CaseOutcome {
    Passed,
    Failed,
    Error,
    Skipped,
    Missing,
    Unknown,
}

#[derive(Default, Debug)]
pub struct Coverage {
    pub started: usize,
    pub results: BTreeMap<Id, CaseOutcome>,
}

impl Coverage {
    pub fn verified(&self) -> usize {
        self.results
            .values()
            .filter(|v| matches!(v, CaseOutcome::Passed | CaseOutcome::Failed))
            .count()
    }
}

#[derive(Default, Debug)]
pub struct RunCoverage {
    pub required: Coverage,
    pub optional: Coverage,
}

#[derive(Debug)]
pub struct RoundCoverage {
    pub baseline: RunCoverage,
    pub candidate: RunCoverage,
}

impl RoundCoverage {
    /// A necessary condition only. Never projects into a task or write grant.
    pub fn required_cases_match(&self) -> bool {
        [&self.baseline, &self.candidate].iter().all(|run| {
            !run.required.results.is_empty()
                && run
                    .required
                    .results
                    .values()
                    .all(|v| *v == CaseOutcome::Passed)
        })
    }
}

pub fn verify_round(expected: &RoundFacts, batch: &RoundCasesV1) -> Result<RoundCoverage> {
    let b = &expected.binding;
    if b != &batch.binding {
        return Err(Error::Stale);
    }
    if !valid_task(&b.task_key)
        || b.round == 0
        || !(1..=MAX_SAFE).contains(&b.acceptance_revision)
        || [
            &b.plan_digest,
            &b.patch_digest,
            &b.baseline_digest,
            &b.candidate_digest,
            &b.profile_digest,
            &b.suite_digest,
        ]
        .iter()
        .any(|d| !valid_digest(d))
        || !present(&expected.collector_ref)
        || expected.cases.len() > 16
        || !expected.cases.iter().any(|case| case.required)
    {
        return Err(Error::Invalid);
    }

    let mut ids = BTreeSet::new();
    for case in &expected.cases {
        if !present(&case.case_id)
            || !ids.insert(&case.case_id)
            || !(1..=MAX_SAFE).contains(&case.comparison_revision)
            || !valid_digest(&case.input_digest)
            || !valid_digest(&case.expected_baseline)
            || !valid_digest(&case.expected_candidate)
        {
            return Err(Error::Invalid);
        }
    }
    // Rebuilding identical source may reproduce the artifact bytes. It cannot
    // reuse a build receipt or dispatch bound to a different execution.
    if expected.baseline.build_receipt_digest == expected.candidate.build_receipt_digest {
        return Err(Error::Invalid);
    }
    let mut executions = BTreeSet::new();
    let mut dispatches = BTreeSet::new();
    for run in [&expected.baseline, &expected.candidate] {
        if !present(&run.build_execution_id)
            || !executions.insert(&run.build_execution_id)
            || !valid_digest(&run.build_receipt_digest)
            || !valid_digest(&run.executable_digest)
        {
            return Err(Error::Invalid);
        }
        for (id, entry) in &run.by_case_id {
            if !ids.contains(id)
                || !present(&entry.execution_id)
                || !executions.insert(&entry.execution_id)
                || !valid_digest(&entry.dispatch_digest)
                || !dispatches.insert(&entry.dispatch_digest)
            {
                return Err(Error::Invalid);
            }
        }
    }
    Ok(RoundCoverage {
        baseline: expected.check(Side::Baseline, &expected.baseline, &batch.baseline)?,
        candidate: expected.check(Side::Candidate, &expected.candidate, &batch.candidate)?,
    })
}

impl RoundFacts {
    /// Freeze both independently checked sides together before verify_round.
    pub fn from_collected_runs(
        cases: Vec<FrozenCase>,
        baseline: CollectedRun,
        candidate: CollectedRun,
    ) -> Result<Self> {
        if baseline.side != Side::Baseline
            || candidate.side != Side::Candidate
            || baseline.binding != candidate.binding
            || baseline.collector_ref != candidate.collector_ref
            || baseline.collector_generation != candidate.collector_generation
            || baseline.execution_epoch != candidate.execution_epoch
        {
            return Err(Error::Stale);
        }
        Ok(Self {
            binding: baseline.binding,
            collector_ref: baseline.collector_ref,
            cases,
            baseline: baseline.run,
            candidate: candidate.run,
        })
    }

    fn check(
        &self,
        side: Side,
        run: &RecordedRun,
        receipts: &[CaseReceiptV1],
    ) -> Result<RunCoverage> {
        let mut out = RunCoverage::default();
        let mut incoming = receipts.iter().peekable();
        for case in &self.cases {
            let count = if case.required {
                &mut out.required
            } else {
                &mut out.optional
            };
            let record = run.by_case_id.get(&case.case_id);
            if record.is_some_and(|r| r.started) {
                count.started += 1;
            }
            let Some(receipt) = incoming.next_if(|r| r.case_id == case.case_id) else {
                count
                    .results
                    .insert(case.case_id.clone(), CaseOutcome::Missing);
                continue;
            };
            let recorded = record.ok_or(Error::Invalid)?;
            if receipt.side != side
                || receipt.attempt_no != 1
                || receipt.collector_ref != self.collector_ref
                || receipt.action_key != self.binding.case_key(side, &case.case_id)?
                || receipt.input_digest != case.input_digest
                || receipt.comparison_revision != case.comparison_revision
                || receipt.build_receipt_digest != run.build_receipt_digest
                || receipt.executable_digest != run.executable_digest
                || receipt.execution_id != recorded.execution_id
                || receipt.dispatch_digest != recorded.dispatch_digest
                || receipt.started != recorded.started
                || recorded.authenticated_digest.as_ref() != Some(&receipt.receipt_digest)
                || receipt.compute_digest()? != receipt.receipt_digest
            {
                return Err(Error::Invalid);
            }
            let expected = if side == Side::Baseline {
                &case.expected_baseline
            } else {
                &case.expected_candidate
            };
            count
                .results
                .insert(case.case_id.clone(), receipt.compare(expected)?);
        }
        // Unknown, duplicate, and out-of-order records must not be discarded.
        if incoming.next().is_some() {
            return Err(Error::Invalid);
        }
        Ok(out)
    }
}

impl CaseReceiptV1 {
    fn compare(&self, expected: &Digest) -> Result<CaseOutcome> {
        if !self.started
            && (self.finished
                || self.output_complete
                || self.observed_ref.is_some()
                || self.observed_digest.is_some())
        {
            return Err(Error::Invalid);
        }
        match self.exit_kind {
            ExitKind::Skipped if !self.started => Ok(CaseOutcome::Skipped),
            ExitKind::Skipped => Err(Error::Invalid),
            ExitKind::Unknown => Ok(CaseOutcome::Unknown),
            _ if !self.started => Err(Error::Invalid),
            _ if !self.finished => Ok(CaseOutcome::Unknown),
            ExitKind::Failed | ExitKind::Timeout | ExitKind::OutOfMemory => Ok(CaseOutcome::Error),
            ExitKind::Success if !self.output_complete => Ok(CaseOutcome::Unknown),
            ExitKind::Success => {
                if !self.observed_ref.as_deref().is_some_and(present) {
                    return Err(Error::Invalid);
                }
                let value = self.observed_digest.as_ref().ok_or(Error::Invalid)?;
                if !valid_digest(value) {
                    return Err(Error::Invalid);
                }
                Ok(if value == expected {
                    CaseOutcome::Passed
                } else {
                    CaseOutcome::Failed
                })
            }
        }
    }
}
