//! Phase 1 合约签名样本。按 ports.md 归属拆分，类型不依赖具体网络或数据库实现。
//! 编译目标为 Rust 2021 library。枚举的 JSON 判别与拒绝规则由配套协议定义。
use std::{collections::BTreeMap, future::Future, pin::Pin};

pub type Id = String;
pub type Millis = i64;
pub type Digest = String;
pub type Revision = u64;
pub type Object = BTreeMap<String, Value>;
pub enum Value {
    Null,
    Boolean(bool),
    Number(f64),
    Text(String),
    Array(Vec<Value>),
    Object(Object),
}
#[derive(Debug)]
pub struct Fault {
    pub code: String,
    pub retryable: bool,
}
pub type Reply<T> = Result<T, Fault>;
pub type Op<'a, T> = Pin<Box<dyn Future<Output = Reply<T>> + Send + 'a>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivacyMode {
    SyncToPlatform,
    LocalOnly,
}
pub struct SourceRef {
    pub space_id: Id,
    pub resource_ref: String,
    pub revision: Revision,
    pub policy_revision: Revision,
}
pub struct DataScope {
    pub owner_id: Id,
    pub source_spaces: Vec<Id>,
    pub source_refs: Vec<SourceRef>,
    pub privacy_mode: PrivacyMode,
    pub policy_revision: Revision,
}
pub struct TaskKey {
    pub owner_id: Id,
    pub space_id: Id,
    pub task_id: Id,
}
pub enum Role {
    Chief,
    Space,
    SubExecutor,
}
pub struct ExecutionContext {
    pub task: TaskKey,
    pub session_id: Id,
    pub role: Role,
    pub grant_ref: Id,
    pub task_revision: Revision,
    pub scope: DataScope,
    pub deadline_ms: Millis,
}
pub enum TaskState {
    Queued,
    Running,
    WaitingApproval,
    Blocked,
    NeedsReview,
    Completed,
    Failed,
    Cancelled,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pending,
    Accepted,
    Partial,
    Rejected,
    Inconclusive,
    Cancelled,
}

pub struct Task {
    pub key: TaskKey,
    pub goal: String,
    pub revision: Revision,
    pub state: TaskState,
    pub acceptance: TaskAcceptance,
    pub evidence: Vec<ExecutionEvidence>,
    pub evaluation_revision: Revision,
    pub evaluation: Option<OutcomeEvaluation>,
    pub outcome: Outcome,
}
pub struct TaskAcceptance {
    pub revision: Revision,
    pub criteria: Vec<Criterion>,
    pub scope: DataScope,
}
pub struct Criterion {
    pub criterion_id: Id,
    pub required: bool,
    // 线协议的 kind 与 rule 对应同一枚举的标签与内容。
    pub rule: CriterionRule,
    pub scope: DataScope,
}
pub enum CriterionRule {
    Coverage {
        manifest_ref: String,
        manifest_sha256: Digest,
        expected_count: u64,
    },
    Artifact {
        deliverable_id: Id,
        media_type: String,
    },
    Check {
        check_id: Id,
        check_version: u32,
    },
    Human {
        prompt: String,
    },
}
pub enum EvidenceKind {
    Journal,
    Deliverable,
    Report,
    Child,
    Review,
}
pub struct ExecutionEvidence {
    pub evidence_id: Id,
    pub task_id: Id,
    pub acceptance_revision: Revision,
    pub criterion_id: Id,
    pub kind: EvidenceKind,
    pub source: SourceRef,
    pub content_sha256: Digest,
    pub observed_at_ms: Millis,
    pub scope: DataScope,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Partial,
    Fail,
    Unknown,
    WaitingHuman,
}
pub struct Verification {
    pub criterion_id: Id,
    pub verdict: Verdict,
    pub reason: String,
    pub evidence_ids: Vec<Id>,
}
pub struct OutcomeEvaluation {
    pub task_id: Id,
    pub acceptance_revision: Revision,
    pub evaluation_revision: Revision,
    pub evidence_digest: Digest,
    pub checks: Vec<Verification>,
    pub outcome: Outcome,
    pub scope: DataScope,
    pub evaluated_at_ms: Millis,
}
pub struct ReviewDecision {
    pub space_id: Id,
    pub task_id: Id,
    pub acceptance_revision: Revision,
    pub evidence_digest: Digest,
    pub criterion_id: Id,
    pub review_id: Id,
    pub decision: HumanDecision,
    pub challenge: String,
}
pub enum HumanDecision {
    Accept,
    Reject,
}

// Kernel 内部。可信解析器核实来源，校验器只读快照，不自行打开文件或调用工具。
pub struct VerifiedFacts {
    pub task: TaskKey,
    pub task_revision: Revision,
    pub acceptance_revision: Revision,
    pub evidence_digest: Digest,
    pub by_criterion: BTreeMap<Id, CriterionFacts>,
}
pub struct CriterionFacts {
    pub evidence_ids: Vec<Id>,
    pub scope: DataScope,
    pub observation: Observation,
}
pub struct ChildFact {
    pub key: TaskKey,
    pub acceptance_revision: Revision,
    pub evaluation_revision: Revision,
    pub outcome: Outcome,
}
pub enum Observation {
    Coverage {
        manifest_sha256: Digest,
        expected: Vec<SourceRef>,
        processed: Vec<SourceRef>,
        failures: Vec<SourceRef>,
    },
    Artifact {
        deliverable_id: Id,
        version: Revision,
        media_type: String,
        expected_hash: Digest,
        actual_hash: Digest,
    },
    ConfirmedMissing,
    Tests {
        complete_report: bool,
        executed: u64,
        failures: u64,
        errors: u64,
    },
    Children {
        required: Vec<TaskKey>,
        results: Vec<ChildFact>,
    },
    Human {
        actor_id: Id,
        review_id: Id,
        evidence_digest: Digest,
        viewed: Vec<SourceRef>,
        decision: HumanDecision,
    },
    WaitingHuman,
    Unavailable,
}
pub trait Validator: Send + Sync {
    fn verify(
        &self,
        task: &Task,
        facts: &VerifiedFacts,
        now_ms: Millis,
    ) -> Reply<OutcomeEvaluation>;
}

/// 仅归并已完成证据检查的必需项。缺项、重复项和不合法来源须在调用前拒绝。
pub fn aggregate(state: &TaskState, required: &[Verdict]) -> Reply<Outcome> {
    if required.is_empty() {
        return Err(Fault {
            code: "ERR_ACCEPTANCE_INVALID".into(),
            retryable: false,
        });
    }
    Ok(match state {
        TaskState::Cancelled => Outcome::Cancelled,
        TaskState::Failed | TaskState::Completed => {
            if required.contains(&Verdict::Fail) {
                Outcome::Rejected
            } else if matches!(state, TaskState::Failed) || required.contains(&Verdict::Unknown) {
                Outcome::Inconclusive
            } else if required.contains(&Verdict::Partial) {
                Outcome::Partial
            } else if required.contains(&Verdict::WaitingHuman) {
                Outcome::Pending
            } else {
                Outcome::Accepted
            }
        }
        _ => Outcome::Pending,
    })
}

pub enum Purpose {
    ChiefPlan,
    SpaceReasoning,
    SubExecution,
    Compression,
    Summary,
    Dialectic,
    SkillDraft,
    CorrectionAnalysis,
}
pub enum MessageRole {
    System,
    User,
    Assistant,
    Tool,
}
pub struct CanonicalToolCall {
    pub tool_call_id: Id,
    pub name: String,
    pub arguments_json: String,
}
pub struct ToolSpec {
    pub name: String,
    pub version: String,
    pub description: String,
    pub input_schema_json: String,
}
pub struct ModelMessage {
    pub role: MessageRole,
    pub content: String,
    pub tool_call_id: Option<Id>,
    pub tool_calls: Vec<CanonicalToolCall>,
}
pub struct ModelRequest {
    pub request_id: Id,
    pub task_id: Id,
    pub session_id: Id,
    pub turn_id: Id,
    pub step: u32,
    pub purpose: Purpose,
    pub scope: DataScope,
    pub model_alias: String,
    pub messages: Vec<ModelMessage>,
    pub tools: Vec<ToolSpec>,
    pub max_output_tokens: u32,
    pub deadline_ms: Millis,
}
pub enum FinishReason {
    Stop,
    ToolCalls,
}
pub enum ModelEvent {
    Started,
    TextDelta {
        text: String,
    },
    ToolCallDelta {
        index: u32,
        fragment: String,
    },
    ToolCallReady {
        index: u32,
        call: CanonicalToolCall,
    },
    Usage {
        input_tokens: u64,
        output_tokens: u64,
    },
    Finished {
        finish_reason: FinishReason,
    },
    Failed {
        code: String,
    },
}
pub struct ModelFrame {
    pub request_id: Id,
    pub attempt_id: Id,
    pub seq: u64,
    pub event: ModelEvent,
}
pub trait StreamReader: Send {
    fn next(&mut self) -> Op<'_, Option<ModelFrame>>;
    fn cancel(&mut self);
}
pub type ModelStream = Box<dyn StreamReader>;
pub trait ModelPort: Send + Sync {
    fn infer(&self, request: ModelRequest) -> ModelStream;
}
pub struct PlatformAuditEvent {
    pub event_id: Id,
    pub tool_category: String,
    pub decision: Decision,
    pub duration_bucket: String,
    pub error_code: Option<String>,
}

pub enum QualityState {
    Active,
    Downranked,
    Quarantined,
}
pub enum SignalKind {
    VerifiedUse,
    AttributedFailure,
    Correction,
    Retract,
}
pub enum Cause {
    None,
    Workflow,
    Preference,
    Input,
    Environment,
    Policy,
    UserChange,
    Model,
    Unknown,
}
pub enum SubjectKind {
    Skill,
    Memory,
}
pub struct Subject {
    pub space_id: Id,
    pub kind: SubjectKind,
    pub object_id: Id,
    pub version: Revision,
    pub step_id: Option<Id>,
}
pub struct LearningSignal {
    pub event_id: Id,
    pub task: TaskKey,
    pub root: TaskKey,
    pub evaluation_revision: Revision,
    pub subject: Subject,
    pub signal: SignalKind,
    pub cause: Cause,
    pub evidence_ids: Vec<Id>,
    pub occurred_at_ms: Millis,
    pub scope: DataScope,
    pub retracts_event_id: Option<Id>,
}
pub struct MemorySlice {
    pub profile_revision: Revision,
    pub context_hash: Digest,
    pub entries: Vec<SourceRef>,
    pub scope: DataScope,
}
pub struct Feedback {
    pub event_id: Id,
    pub target: SourceRef,
    pub action: FeedbackAction,
    pub scope: DataScope,
}
pub enum FeedbackAction {
    Adopt,
    Like,
    Dislike,
}
pub enum MemoryInput {
    Feedback(Feedback),
    Signal(LearningSignal),
    SessionClosed(SourceRef),
}
pub enum MemoryCommand {
    SetExplicit {
        slot: Id,
        value: Value,
        confirmation_ref: Id,
    },
    Revoke {
        item: SourceRef,
        confirmation_ref: Id,
    },
    Rollback {
        target_profile_revision: Revision,
        confirmation_ref: Id,
    },
    Restrict {
        item: SourceRef,
        confirmation_ref: Id,
    },
    ApplyInferred {
        candidate_ref: Id,
        evidence_ids: Vec<Id>,
        source_revision: Revision,
    },
    History {
        slot: Id,
    },
}
pub trait MemoryPort: Send + Sync {
    fn record_event(&self, ctx: ExecutionContext, event: MemoryInput) -> Op<'_, ()>;
    fn build_turn_context(&self, ctx: ExecutionContext) -> Op<'_, MemorySlice>;
    fn search_memory(
        &self,
        ctx: ExecutionContext,
        query: String,
        limit: u32,
    ) -> Op<'_, MemorySlice>;
    fn manage(
        &self,
        ctx: ExecutionContext,
        expected_profile_revision: Revision,
        command: MemoryCommand,
    ) -> Op<'_, MemorySlice>;
}
pub struct ContextPlan {
    pub messages: Vec<ModelMessage>,
    pub scope: DataScope,
    pub context_hash: Digest,
    pub token_count: u32,
}
pub trait ContextEngine: Send + Sync {
    fn assemble(
        &self,
        ctx: ExecutionContext,
        memory: MemorySlice,
        budget: u32,
    ) -> Op<'_, ContextPlan>;
}
pub enum Decision {
    Allow,
    Ask,
    Deny,
}
pub struct PolicyInput {
    pub context: ExecutionContext,
    pub action: String,
    pub target: String,
    pub request_hash: Digest,
    pub resources: Vec<SourceRef>,
    pub canonical_args: Object,
}
pub struct PolicyDecision {
    pub decision: Decision,
    pub reason: String,
    pub policy_revision: Revision,
    pub scope: DataScope,
}
pub trait PolicyGuard: Send + Sync {
    fn decide(&self, request: &PolicyInput) -> PolicyDecision;
}
pub enum CallKey {
    Root {
        turn_id: Id,
        step: u32,
        tool_call_id: Id,
    },
    Callback {
        parent_execution_id: Id,
        call_ordinal: u32,
    },
}
pub struct ToolRequest {
    pub key: CallKey,
    pub context: ExecutionContext,
    pub tool_name: String,
    pub tool_version: String,
    pub arguments: Object,
    pub request_hash: Digest,
}
pub enum JournalState {
    Planned,
    PendingApproval,
    Dispatched,
    Suspended,
    Completed,
    Partial,
    Denied,
    Expired,
    Interrupted,
    NeedsReview,
    Failed,
    Cancelled,
}
pub struct ToolResult {
    pub execution_id: Id,
    pub status: JournalState,
    pub result: Option<Value>,
    pub result_ref: Option<String>,
    pub error_code: Option<String>,
}
pub trait ToolEngine: Send + Sync {
    fn search(&self, ctx: ExecutionContext, query: String, limit: u32) -> Op<'_, Vec<ToolSpec>>;
    fn execute(&self, request: ToolRequest) -> Op<'_, ToolResult>;
    fn resume(
        &self,
        ctx: ExecutionContext,
        execution_id: Id,
        approval_id: Id,
    ) -> Op<'_, ToolResult>;
}
pub struct RunCodeArgs {
    pub source: String,
    pub input: Object,
}
pub struct HostCallRequest {
    pub tool_name: String,
    pub tool_version: String,
    pub arguments: Object,
}
// 每次实例独占带有受限上下文的桥。脚本无法设置父执行 ID、授权或回调序号。
pub trait HostCall: Send {
    fn call(&mut self, request: HostCallRequest) -> Op<'_, ToolResult>;
}
pub enum FileAction {
    Stat,
    List,
    Read,
    Search,
    CommitDeliverable,
}
pub struct FileOp {
    pub context: ExecutionContext,
    pub execution_id: Id,
    pub action: FileAction,
    pub target: SourceRef,
    pub request_hash: Digest,
    pub authorization_ref: Id,
    pub byte_limit: u64,
    pub parameters: Object,
}
pub trait SandboxPort: Send + Sync {
    fn perform(&self, operation: FileOp) -> Op<'_, ToolResult>;
}
pub struct EventEnvelope {
    pub protocol_version: u32,
    pub event_id: Id,
    pub trace_id: Id,
    pub task_id: Id,
    pub sender: Id,
    pub recipient: Id,
    pub task_revision: Revision,
    pub scope: DataScope,
    pub kind: String,
    pub payload: Object,
}
pub struct Cursor {
    pub instance_epoch: Id,
    pub stream_id: Id,
    pub seq: u64,
}
pub trait Transport: Send + Sync {
    fn wake(&self, owner_id: Id, space_id: Id, event_id: Id, audience: Id) -> Op<'_, ()>;
}
pub trait SkillProvider: Send + Sync {
    fn lookup(&self, ctx: ExecutionContext, query: String, limit: u32) -> Op<'_, Vec<SourceRef>>;
    fn propose(&self, ctx: ExecutionContext, draft: SourceRef) -> Op<'_, SourceRef>;
    fn publish(&self, ctx: ExecutionContext, publish_id: Id, approval_id: Id) -> Op<'_, SourceRef>;
}
