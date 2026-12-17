//! v2.8 G0. Only a submission reference crosses the request boundary.
//! The remaining records are projections from trusted local resolvers. They
//! deliberately do not implement Deserialize or grant a sandbox capability.
use crate::{
    project::{Side, TreeEntry},
    ActiveIdentity, DataScope, Digest, Id, Revision, TaskKey,
};
use serde::{Deserialize, Serialize};

pub const PROTOCOL: &str = "project_execution_v1";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Submit {
    pub plan_ref: Id,
    pub plan_digest: Digest,
    pub expected_task_revision: Revision,
    pub operation_key: Id,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProjectBinding {
    pub task_key: TaskKey,
    pub root_task_key: TaskKey,
    pub session_id: Id,
    pub active_identity: ActiveIdentity,
    pub actor_id: Id,
    pub task_revision: Revision,
    pub acceptance_revision: Revision,
    pub mode_binding_digest: Digest,
    pub scope: DataScope,
    pub source_refs: Vec<crate::SourceRef>,
    pub policy_revision: Revision,
    pub grant_revision: Revision,
    pub execution_epoch: Revision,
    pub knowledge_snapshot_ref: Option<Id>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Install {
    pub install_id: Id,
    pub generation: Revision,
    pub signer_digest: Digest,
    pub package_digest: Digest,
}

#[derive(Clone, Debug, Serialize)]
pub struct ExecutionProfile {
    pub profile_id: Id,
    pub revision: Revision,
    pub plugin_install_ref: Install,
    pub engine_ref: Id,
    pub engine_epoch: Revision,
    pub device_binding_ref: Id,
    pub vm_instance_ref: Id,
    pub platform_manifest_digest: Digest,
    pub platform: String,
    pub image_manifest_digest: Digest,
    pub image_id: Digest,
    pub launcher_digest: Digest,
    pub toolchain_digest: Digest,
    pub dependency_digest: Digest,
    pub action_catalog_digest: Digest,
    pub verifier_digest: Digest,
    pub issuer_ref: Id,
    pub collector_generation: Revision,
    pub isolation_digest: Digest,
    pub limits: Limits,
}

#[derive(Clone, Debug, Serialize)]
pub struct Limits {
    pub memory_bytes: u64,
    pub vcpus: u32,
    pub pids: u32,
    pub root_seconds: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileRole {
    Editable,
    ReadOnly,
    Dependency,
    BuildInput,
    ProtectedTest,
    Fixture,
}

/// File broker facts, never native paths or project bytes. Each pair has the
/// same relative path. The broker owns path/handle and patch replay checks.
#[derive(Clone, Debug)]
pub struct FilePair {
    pub role: FileRole,
    pub original: TreeEntry,
    pub candidate: TreeEntry,
}

#[derive(Clone, Debug)]
pub struct ChangeSet {
    pub root_ref: Id,
    pub capture_generation: Revision,
    pub selection_digest: Digest,
    pub inventory_digest: Digest,
    pub members_digest: Digest,
    pub exclusions: Vec<Id>,
    pub gaps: Vec<Id>,
    pub files: Vec<FilePair>,
    pub transform_version: Revision,
    pub ordered_edits: Vec<Digest>,
    pub read_set_digest: Digest,
    pub write_set_digest: Digest,
    pub patch_digest: Digest,
    pub replayed_tree_digest: Digest,
}

#[derive(Clone, Debug, Serialize)]
pub struct Case {
    pub case_id: Id,
    pub input_digest: Digest,
    pub expected_baseline: Digest,
    pub expected_candidate: Digest,
    pub comparison_revision: Revision,
    pub timeout_ms: u32,
    pub disclose_to_repair: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Suite {
    pub suite_id: Id,
    pub revision: Revision,
    pub owner_ref: Id,
    pub harness_digest: Digest,
    pub required_cases: Vec<Case>,
    pub optional_cases: Vec<Case>,
    pub baseline_policy: Id,
    pub visibility: Id,
    pub oracle_ref: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
    Deny,
    Ask,
    Allow,
}

#[derive(Clone, Debug, Serialize)]
pub struct Action {
    pub side: Side,
    pub stage: &'static str,
    pub unit_id: Id,
    pub attempt_no: u32,
    pub dependencies: Vec<usize>,
    pub policy: Policy,
    pub reserve_ms: u64,
    pub execution_limit_ms: u64,
}
