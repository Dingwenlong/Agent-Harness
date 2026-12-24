use crate::*;
use std::collections::BTreeMap;

/// Bind a host check to the frozen brief, all criteria and the execution turn.
/// This identity is never a human decision.
pub fn team_candidate_key(
    root: &str,
    brief: &str,
    criteria: &str,
    turn: &str,
    answer: &str,
) -> String {
    digest(&("team.candidate.v2", root, brief, criteria, turn, answer))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Usage {
    pub tokens: u64,
    /// Integer micro-units in the configured billing account's currency.
    pub cost_micros: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelTarget {
    pub model: Id,
    pub route: RouteBinding,
    /// Upper bound enforced by the adapter, never inferred from a model name.
    pub limit: Usage,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelSelectionPolicy {
    pub revision: Revision,
    pub stages: BTreeMap<Purpose, ModelTarget>,
    /// An extra, explicitly approved task_repair mapping.
    pub escalated_repair: Option<ModelTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Charge {
    pub task: TaskKey,
    pub request_id: Id,
    pub purpose: Purpose,
    pub round: u32,
    pub model: Id,
    pub source: BillingSource,
    pub reserved: Usage,
    pub actual: Option<Usage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskBudget {
    pub max_model_attempts: u32,
    pub max_total_tokens: u64,
    pub deadline_ms: Millis,
    pub cost_limits: BTreeMap<BillingSource, u64>,
    pub attempts: BTreeMap<Id, Charge>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Rule {
    RequiredCases { expected: BTreeMap<Id, String> },
    TestsPassed,
    Human,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub criterion_id: Id,
    pub required: bool,
    pub rule: Rule,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewSpec {
    pub key: TaskKey,
    pub root: TaskKey,
    pub goal: String,
    pub scope: DataScope,
    pub acceptance_revision: Revision,
    pub criteria: Vec<Check>,
    pub policy: ModelSelectionPolicy,
    pub max_rework_rounds: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestReport {
    pub candidate_digest: Digest,
    pub environment: Id,
    pub complete: bool,
    pub executed: u64,
    pub failures: u64,
    pub errors: u64,
    /// Omitted/skipped cases never count towards the frozen manifest.
    pub observed: BTreeMap<Id, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    pub artifact: String,
    pub tests: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Assessment {
    Satisfied,
    ChangesNeeded,
    Insufficient,
    HumanRequired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Blocking,
    Suggestion,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Issue {
    pub severity: Severity,
    pub location_ref: String,
    pub observed: String,
    pub expected: String,
    pub instruction: String,
    pub verification: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewItem {
    pub criterion_id: Id,
    pub assessment: Assessment,
    pub evidence_ids: Vec<Id>,
    pub reason: String,
    pub issues: Vec<Issue>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    Approve,
    RequestChanges,
    Unresolved,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Submission {
    pub round: u32,
    pub candidate: Candidate,
    pub report: TestReport,
    pub evidence_digest: Digest,
    pub checks: Vec<Verification>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewReport {
    pub report_id: Id,
    pub task_key: TaskKey,
    pub acceptance_revision: Revision,
    pub round: u32,
    pub candidate_digest: Digest,
    pub evidence_digest: Digest,
    pub policy_revision: Revision,
    pub request_id: Id,
    pub scope: DataScope,
    pub items: Vec<ReviewItem>,
    pub disposition: Disposition,
    /// Kernel-derived stable IDs for actionable differences.
    pub fixes: BTreeMap<Id, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewedRound {
    pub submission: Submission,
    pub review: ReviewReport,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Planning,
    Executing,
    Testing,
    Reviewing,
    Deciding,
    Repairing,
    WaitingHuman,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ticket {
    pub request_id: Id,
    pub attempt_id: Id,
    pub purpose: Purpose,
    pub model: ModelTarget,
    pub snapshot_digest: Digest,
    pub round: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewLoop {
    pub spec: ReviewSpec,
    pub revision: Revision,
    pub stage: Stage,
    pub state: TaskState,
    pub outcome: Outcome,
    pub round: u32,
    pub plan: String,
    pub artifact: String,
    pub current: Option<Submission>,
    pub history: Vec<ReviewedRound>,
    pub human_decisions: BTreeMap<Id, bool>,
    pub guidance: String,
    pub escalated: bool,
    pub pending: Option<Ticket>,
    pub pause: Option<String>,
}
