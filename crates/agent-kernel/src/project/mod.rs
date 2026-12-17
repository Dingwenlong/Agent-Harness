//! Offline project contracts. There is intentionally no Docker, filesystem,
//! shell, network, or renderer adapter in this module.
mod plan;
mod run;
pub use plan::{preview, FrozenPlan, Preview};
pub use run::{
    Decision, Inspection, Live, Observation, ProjectPort, Reservation, Resource, Run, Ticket,
};

use agent_proto::{
    project::versioned_digest, project_plan::*, workspace::TaskMode, Digest, Error, Result, TaskKey,
};
use agent_storage::project::Context;
use serde_json::json;
use std::collections::BTreeSet;

const MAX_SAFE: u64 = (1 << 53) - 1;
fn valid_id(v: &str) -> bool {
    !v.is_empty() && v.len() <= 256 && !v.chars().any(|c| c.is_whitespace() || c.is_control())
}
fn hash(v: &str) -> bool {
    v.len() == 64
        && v.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn version(v: u64) -> bool {
    (1..=MAX_SAFE).contains(&v)
}
fn opaque_id() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| Error::Denied)?;
    Ok(agent_proto::sha256(&bytes))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caller {
    Main,
    Renderer,
    WorkTool,
    Reviewer,
    Ptc,
    ExternalAgent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocker {
    Denied,
    Version,
    Unavailable,
    Profile,
}
impl Blocker {
    pub fn code(self) -> &'static str {
        match self {
            Self::Denied => "ERR_POLICY_DENIED",
            Self::Version | Self::Profile => "ERR_PROFILE_MISMATCH",
            Self::Unavailable => "ERR_SANDBOX_UNAVAILABLE",
        }
    }
}

/// Supported versions come from the negotiation, never a renderer's claim.
#[derive(Debug, Clone)]
pub struct Versions {
    pub execution: u32,
    pub task_modes: u32,
    pub snapshot: u32,
    pub docker: u32,
    pub evidence: u32,
}

/// An immutable snapshot read by the trusted daemon. Must be resolved anew at
/// every transition. Not a wire DTO. A read grant never implies an execute grant.
#[derive(Debug, Clone)]
pub struct Authority {
    pub binding: ProjectBinding,
    pub caller: Caller,
    pub connection: String,
    pub mode: TaskMode,
    pub versions: Versions,
    pub trusted_install: bool,
    pub enabled: bool,
    pub persistent_approval: bool,
    pub recovery: bool,
    pub local_engine: bool,
    pub offline: bool,
    pub can_read: bool,
    pub can_execute: bool,
    pub profile: ExecutionProfile,
    pub policy: Policy,
}

/// Metadata only. No callback, discovery, engine client, or write capability.
pub fn negotiate(auth: &Authority, target: &TaskKey) -> std::result::Result<&'static str, Blocker> {
    let b = &auth.binding;
    let identity = &b.active_identity;
    let scope = &b.scope;
    if auth.caller != Caller::Main
        || auth.mode != TaskMode::Coding
        || !auth.can_read
        || !auth.can_execute
        || auth.policy == Policy::Deny
        || !auth.local_engine
        || !auth.offline
        || !auth.trusted_install
        || target != &b.task_key
        // The G0 copy owns a single root and cannot debit a different task.
        || &b.root_task_key != target
        || identity.owner_id != target.owner_id
        || scope.owner_id != target.owner_id
        || scope.source_spaces != [target.space_id.as_str()]
        || scope.policy_revision != b.policy_revision
        || scope.source_refs != b.source_refs
        || b.source_refs.is_empty()
        || b.knowledge_snapshot_ref
            .as_ref()
            .is_some_and(|k| !valid_id(k))
        || [
            &target.owner_id,
            &target.space_id,
            &target.task_id,
            &b.root_task_key.task_id,
            &b.session_id,
            &b.actor_id,
            &auth.connection,
        ]
        .iter()
        .any(|v| !valid_id(v))
        || [
            b.task_revision,
            b.acceptance_revision,
            b.grant_revision,
            b.policy_revision,
            b.execution_epoch,
            identity.session_epoch,
            identity.config_revision,
        ]
        .iter()
        .any(|v| !version(*v))
        || !hash(&b.mode_binding_digest)
    {
        return Err(Blocker::Denied);
    }
    let mut refs = BTreeSet::new();
    for s in &b.source_refs {
        if s.space_id != target.space_id
            || s.policy_revision != b.policy_revision
            || !version(s.revision)
            || !valid_id(&s.resource_ref)
            || !refs.insert(&s.resource_ref)
        {
            return Err(Blocker::Denied);
        }
    }
    let v = &auth.versions;
    if [v.execution, v.task_modes, v.snapshot, v.docker, v.evidence] != [1; 5] {
        return Err(Blocker::Version);
    }
    if !auth.enabled || !auth.persistent_approval || !auth.recovery {
        return Err(Blocker::Unavailable);
    }
    let p = &auth.profile;
    let install = &p.plugin_install_ref;
    if p.platform != "linux/amd64"
        || !version(p.revision)
        || !version(p.engine_epoch)
        || !version(p.collector_generation)
        || !valid_id(&p.issuer_ref)
        || !version(install.generation)
        || [
            &install.install_id,
            &p.profile_id,
            &p.engine_ref,
            &p.device_binding_ref,
            &p.vm_instance_ref,
        ]
        .iter()
        .any(|v| !valid_id(v))
        || [
            &p.platform_manifest_digest,
            &p.image_manifest_digest,
            &p.image_id,
            &p.launcher_digest,
            &p.toolchain_digest,
            &p.dependency_digest,
            &p.action_catalog_digest,
            &p.verifier_digest,
            &p.isolation_digest,
            &install.signer_digest,
            &install.package_digest,
        ]
        .iter()
        .any(|v| !hash(v))
        || !(1..=2).contains(&p.limits.vcpus)
        || !(1..=128).contains(&p.limits.pids)
        || !(1..=2 * 1024 * 1024 * 1024).contains(&p.limits.memory_bytes)
        || !(1..=1200).contains(&p.limits.root_seconds)
    {
        return Err(Blocker::Profile);
    }
    Ok(PROTOCOL)
}

impl Authority {
    fn digests(&self) -> Result<(Digest, Digest)> {
        let mut b = self.binding.clone();
        b.source_refs
            .sort_by(|a, b| a.resource_ref.cmp(&b.resource_ref));
        b.scope.source_refs.clone_from(&b.source_refs);
        Ok((
            versioned_digest("project-binding", &json!(b))?,
            versioned_digest("profile", &json!(self.profile))?,
        ))
    }

    /// The connection binds one challenge, not an entire project. Changing the
    /// installation, grant, task or identity invalidates the whole frozen plan.
    pub fn context(&self) -> Result<Context> {
        let b = &self.binding;
        negotiate(self, &b.task_key).map_err(|_| Error::Denied)?;
        let (binding, profile) = self.digests()?;
        Ok(Context {
            key: b.task_key.clone(),
            actor_id: b.actor_id.clone(),
            session_id: b.session_id.clone(),
            task_revision: b.task_revision,
            acceptance_revision: b.acceptance_revision,
            execution_epoch: b.execution_epoch,
            policy_revision: b.policy_revision,
            binding_digest: versioned_digest(
                "authority",
                &json!({"binding":binding,"profile":profile,"policy":self.policy}),
            )?,
        })
    }
}
