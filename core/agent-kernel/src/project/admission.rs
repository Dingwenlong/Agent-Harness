//! Offline verifier for a single G0 reservation. Inputs come from three
//! independent trusted sources: enrollment, OS channel, and supervisor.
//! No engine client, resource access, or ability to mint a dispatch ticket.
use super::{hash, opaque_id, valid_id, Authority, Reservation, Resource, Ticket};
use agent_proto::{project::versioned_digest, Digest, Error, Result};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::Serialize;
use serde_json::json;

pub struct Enrollment {
    pub device: String,
    pub instance: String,
    pub engine: String,
    pub epoch: u64,
    pub key_ref: String,
    pub public_key: [u8; 32],
}
/// Only the local, dedicated transport observer can supply these facts.
/// Unknown peer, remote relay, shared engine and default contexts are rejected.
#[derive(Clone)]
pub enum Peer {
    Dedicated {
        device: String,
        instance: String,
        engine: String,
        epoch: u64,
        channel_binding: Digest,
    },
    Other,
}

pub struct Challenge<'a> {
    permit: &'a Reservation<'a>,
    key: [u8; 32],
    channel: Digest,
    issued: i64,
    expires: i64,
    nonce: Digest,
    digest: Digest,
}
fn channel(auth: &Authority, peer: &Peer) -> Result<Digest> {
    let p = &auth.profile;
    match peer {
        Peer::Dedicated {
            device,
            instance,
            engine,
            epoch,
            channel_binding,
        } if device == &p.device_binding_ref
            && instance == &p.vm_instance_ref
            && engine == &p.engine_ref
            && *epoch == p.engine_epoch
            && hash(channel_binding) =>
        {
            Ok(channel_binding.clone())
        }
        _ => Err(Error::Denied),
    }
}
impl<'a> Challenge<'a> {
    /// The enrolled key must not be selected by a proof. Challenge lifetime is
    /// capped at 30s and measured on the same trusted clock as the reservation.
    pub fn begin(
        permit: &'a Reservation<'a>,
        auth: &Authority,
        pin: &Enrollment,
        peer: &Peer,
        now: i64,
    ) -> Result<Self> {
        let p = &auth.profile;
        let channel = channel(auth, peer)?;
        if auth.context()?.binding_digest != permit.authority_digest
            || pin.device != p.device_binding_ref
            || pin.instance != p.vm_instance_ref
            || pin.engine != p.engine_ref
            || pin.epoch != p.engine_epoch
            || !valid_id(&pin.key_ref)
            || now < 0
            || now > super::MAX_SAFE as i64 - 30_000
        {
            return Err(Error::Denied);
        }
        let expires = now + 30_000;
        let nonce = opaque_id()?;
        let digest = versioned_digest(
            "capability-proof",
            &json!({
                "device_binding_ref":pin.device,"vm_instance_ref":pin.instance,
                "supervisor_key_ref":pin.key_ref,"engine_ref":pin.engine,"engine_epoch":pin.epoch,
                "platform_manifest_digest":p.platform_manifest_digest,"measured_policy_digest":p.isolation_digest,
                "limits":p.limits,"nonce":nonce,"expires_at_ms":expires,
                "channel_binding":channel,"authority":permit.authority_digest,"intent":permit.intent_digest,
                "execution_id":permit.execution_id,"expected_spec":permit.expected_spec,
                "tree_digest":permit.frozen_tree
            }),
        )?;
        Ok(Self {
            permit,
            key: pin.public_key,
            channel,
            issued: now,
            expires,
            nonce,
            digest,
        })
    }
    /// Send the challenge parameters only. A real supervisor must reconstruct
    /// the measured statement itself, never sign a caller-supplied digest.
    pub fn parameters(&self) -> (&str, i64) {
        (&self.nonce, self.expires)
    }
    /// Canonical digest to compare against an independently measured statement.
    /// The synthetic signer in tests does not prove any actual VM measurement.
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// Consume on first attempt, including a failed signature.
    pub fn verify(
        self,
        auth: &Authority,
        peer: &Peer,
        now: i64,
        signature: &[u8],
    ) -> Result<Lease> {
        if !(self.issued..self.expires).contains(&now)
            || channel(auth, peer)? != self.channel
            || auth.context()?.binding_digest != self.permit.authority_digest
        {
            return Err(Error::Stale);
        }
        UnparsedPublicKey::new(&ED25519, self.key)
            .verify(self.digest.as_bytes(), signature)
            .map_err(|_| Error::Denied)?;
        Ok(Lease {
            intent: self.permit.intent_digest.to_owned(),
            spec: self.permit.expected_spec.to_owned(),
            tree: self.permit.frozen_tree.to_owned(),
            authority: self.permit.authority_digest.to_owned(),
            channel: self.channel,
            last_time: now,
            expires: self.expires,
            owned: None,
            phase: Phase::Pending,
        })
    }
}

/// Minimum approved isolation profile. A complete inspection must include
/// image defaults and runtime overrides. Every undeclared field is a blocker.
#[derive(Clone, Serialize)]
pub struct Isolation {
    pub uid: u32,
    pub seccomp_digest: Digest,
    pub private_namespaces: bool,
    pub read_only_root: bool,
    pub no_new_privileges: bool,
    pub independent_watchdog: bool,
    pub memory_bytes: u64,
    pub vcpus: u32,
    pub pids: u32,
    pub extra_swap_bytes: u64,
    pub scratch_bytes: u64,
    /// Effective additions, including implicit/automatic options. Never log.
    pub exceptions: Vec<Exception>,
}
#[derive(Clone, Serialize)]
pub enum Exception {
    Unknown,
    Privileged,
    Capability,
    Device,
    HostMount,
    Volume,
    Proxy,
    Network,
    Port,
    ControlSocket,
    LogDriver,
    Pull,
    HealthCheck,
    Restart,
    Command,
    Environment,
    ExternalCache,
}
impl Isolation {
    pub fn digest(&self) -> Result<Digest> {
        if self.uid == 0
            || !hash(&self.seccomp_digest)
            || !self.private_namespaces
            || !self.read_only_root
            || !self.no_new_privileges
            || !self.independent_watchdog
            || self.extra_swap_bytes != 0
            // The offline meter supports exactly one scratch profile.
            || self.scratch_bytes != 1 << 30
            || !self.exceptions.is_empty()
        {
            return Err(Error::Denied);
        }
        versioned_digest("isolation", &json!(self))
    }
}
#[derive(Clone)]
pub struct Observed {
    pub resource_id: Digest,
    pub intent_digest: Digest,
    pub image_manifest: Digest,
    pub image_id: Digest,
    pub launcher: Digest,
    pub isolation: Isolation,
    pub observation_complete: bool,
    pub input: InputState,
}
#[derive(Clone)]
pub enum InputState {
    Empty,
    SealedReadOnly(Digest),
    Other,
}

#[derive(PartialEq)]
enum Phase {
    Pending,
    Inspected,
    Ready,
    Blocked,
    Released,
}
/// In-memory fault model only. Losing the create response or failing any
/// check never permits a second attempt. The durable G0 claim remains separate.
pub struct Lease {
    intent: Digest,
    authority: Digest,
    spec: Digest,
    tree: Digest,
    channel: Digest,
    last_time: i64,
    expires: i64,
    owned: Option<Digest>,
    phase: Phase,
}

impl Lease {
    fn check(&mut self, auth: &Authority, peer: &Peer, now: i64, row: &Observed) -> Result<()> {
        let p = &auth.profile;
        if !(self.last_time..self.expires).contains(&now)
            || self.channel != channel(auth, peer)?
            || auth.context()?.binding_digest != self.authority
            || self.owned.as_ref() != Some(&row.resource_id)
            || row.intent_digest != self.intent
            || !row.observation_complete
            || row.image_manifest != p.image_manifest_digest
            || row.image_id != p.image_id
            || row.launcher != p.launcher_digest
            || row.isolation.digest()? != p.isolation_digest
            || row.isolation.memory_bytes != p.limits.memory_bytes
            || row.isolation.vcpus != p.limits.vcpus
            || row.isolation.pids != p.limits.pids
        {
            return Err(Error::Stale);
        }
        self.last_time = now;
        Ok(())
    }

    /// ID is from the authenticated creation receipt, never from inspection.
    pub fn inspect_empty(
        &mut self,
        auth: &Authority,
        peer: &Peer,
        now: i64,
        created: Option<Digest>,
        row: &Observed,
    ) -> Result<Resource> {
        if self.phase != Phase::Pending {
            return Err(Error::Denied);
        }
        self.phase = Phase::Blocked;
        self.owned = created.filter(|id| hash(id));
        self.check(auth, peer, now, row)?;
        if !matches!(row.input, InputState::Empty) {
            return Err(Error::Denied);
        }
        self.phase = Phase::Inspected;
        Ok(Resource {
            identity: row.resource_id.clone(),
            engine_ref: auth.profile.engine_ref.clone(),
            engine_epoch: auth.profile.engine_epoch,
            effective_spec_digest: self.spec.clone(),
        })
    }

    /// Separate post-load check. Never grants an execution or write capability.
    pub fn verify_seal(
        &mut self,
        ticket: &Ticket<'_>,
        auth: &Authority,
        peer: &Peer,
        now: i64,
        row: &Observed,
    ) -> Result<()> {
        if self.phase != Phase::Inspected {
            return Err(Error::Denied);
        }
        self.phase = Phase::Blocked;
        self.check(auth, peer, now, row)?;
        let expected = agent_proto::project::Dispatch {
            intent_digest: &self.intent,
            effective_spec_digest: &self.spec,
            resource_identity: &row.resource_id,
        }
        .digest()?;
        if ticket.dispatch_digest != expected
            || ticket.reservation.intent_digest != self.intent
            || ticket.reservation.expected_spec != self.spec
            || ticket.reservation.authority_digest != self.authority
            || ticket.tree_digest != self.tree
            || ticket.reservation.frozen_tree != self.tree
            || !matches!(&row.input, InputState::SealedReadOnly(d) if d==&self.tree)
        {
            return Err(Error::Stale);
        }
        self.phase = Phase::Ready;
        Ok(())
    }

    pub fn held(&self) -> bool {
        self.phase != Phase::Released
    }
    /// Accept only an independently authenticated receipt for the original
    /// creation. A lost ID remains unresolved; no cleanup by name or prefix.
    pub fn reconcile(&mut self, receipt: &Cleanup) -> Result<()> {
        if !self.held() {
            return Err(Error::Denied);
        }
        self.phase = Phase::Blocked;
        if self.owned.as_ref() != Some(&receipt.resource_id)
            || self.channel != receipt.channel
            || receipt.intent != self.intent
            || !receipt.stopped
            || !receipt.removed
        {
            return Err(Error::Stale);
        }
        self.phase = Phase::Released;
        Ok(())
    }
}
pub struct Cleanup {
    pub resource_id: Digest,
    pub intent: Digest,
    pub channel: Digest,
    pub stopped: bool,
    pub removed: bool,
}
