//! Shared v2.3 identities, authorized routes and review contracts.
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

pub mod local_tasks;
pub mod project;
pub mod project_plan;
mod review;
pub mod workspace;
pub use review::*;

pub fn sha256(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub fn digest<T: Serialize>(value: &T) -> String {
    sha256(&serde_json::to_vec(value).expect("typed snapshot must serialize"))
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("invalid task, evidence or model output")]
    Invalid,
    #[error("authorization missing, revoked or outside scope")]
    Denied,
    #[error("task revision or snapshot changed")]
    Stale,
    #[error("budget exhausted")]
    Budget,
    #[error("external result requires reconciliation")]
    NeedsReview,
    #[error("storage: {0}")]
    Storage(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub type Id = String;
pub type Millis = i64;
pub type Digest = String;
pub type Revision = u64;

// 工作区模式、模型后端和数据驻留是独立的约束。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceMode {
    Personal,
    Enterprise,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelBackend {
    DirectApi,
    LocalModel,
    EnterpriseGateway,
}
// 同一提供方可以有多个凭据与计费组合。线协议标签见 ports.md。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    #[serde(rename = "openai")]
    OpenAi,
    Google,
    Anthropic,
    #[serde(rename = "deepseek")]
    DeepSeek,
    #[serde(rename = "openai_compatible")]
    OpenAiCompatible,
    EnterpriseManaged,
    Local,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMethod {
    ApiKey,
    #[serde(rename = "chatgpt_oauth")]
    ChatGptOAuth,
    EnterpriseSso,
    None,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillingSource {
    #[serde(rename = "chatgpt_plan")]
    ChatGptPlan,
    ApiProject,
    Enterprise,
    LocalCompute,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActiveIdentity {
    pub mode: WorkspaceMode,
    pub owner_id: Id,
    pub session_epoch: Revision,
    pub config_revision: Revision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteBinding {
    pub mode: WorkspaceMode,
    pub owner_id: Id,
    pub session_epoch: Revision,
    pub config_revision: Revision,
    pub backend: ModelBackend,
    pub endpoint_id: Id,
    pub provider: Provider,
    pub auth_method: AuthMethod,
    pub billing_source: BillingSource,
}

impl RouteBinding {
    /// 仅检查组合。仍须验证当前身份、配置、来源、实际目的地和授权。
    pub const fn supported_combination(&self) -> bool {
        use AuthMethod as A;
        use BillingSource as B;
        use ModelBackend as M;
        use Provider as P;
        use WorkspaceMode as W;
        matches!(
            (
                self.mode,
                self.backend,
                self.provider,
                self.auth_method,
                self.billing_source
            ),
            (
                W::Personal,
                M::DirectApi,
                P::OpenAi,
                A::ChatGptOAuth,
                B::ChatGptPlan
            ) | (
                W::Personal,
                M::DirectApi,
                P::OpenAi | P::Google | P::Anthropic | P::DeepSeek | P::OpenAiCompatible,
                A::ApiKey,
                B::ApiProject
            ) | (
                W::Personal | W::Enterprise,
                M::LocalModel,
                P::Local,
                A::None,
                B::LocalCompute
            ) | (
                W::Enterprise,
                M::EnterpriseGateway,
                P::EnterpriseManaged,
                A::EnterpriseSso,
                B::Enterprise
            )
        )
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InferenceGrant {
    pub owner_id: Id,
    pub source_spaces: Vec<Id>,
    pub purpose: Purpose,
    pub backend: ModelBackend,
    pub endpoint_id: Id,
    pub provider: Provider,
    pub auth_method: AuthMethod,
    pub billing_source: BillingSource,
    pub config_revision: Revision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyMode {
    SyncToPlatform,
    LocalOnly,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRef {
    pub space_id: Id,
    pub resource_ref: String,
    pub revision: Revision,
    pub policy_revision: Revision,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataScope {
    pub owner_id: Id,
    pub source_spaces: Vec<Id>,
    pub source_refs: Vec<SourceRef>,
    pub privacy_mode: PrivacyMode,
    pub policy_revision: Revision,
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskKey {
    pub owner_id: Id,
    pub space_id: Id,
    pub task_id: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Pending,
    Accepted,
    Partial,
    Rejected,
    Inconclusive,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Pass,
    Partial,
    Fail,
    Unknown,
    WaitingHuman,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Verification {
    pub criterion_id: Id,
    pub verdict: Verdict,
    pub reason: String,
    pub evidence_ids: Vec<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    ChiefPlan,
    SpaceReasoning,
    SubExecution,
    TaskTesting,
    TaskRepair,
    TaskReview,
    CriticalDecision,
    Compression,
    Summary,
    Dialectic,
    SkillDraft,
    CorrectionAnalysis,
}
