//! G3 offline transition model. No filesystem, grant issuer or production backend.
//! A model represents one shared reservation domain across owners. Its in-memory
//! rows are NOT a durable journal or an inter-process lock. Production support
//! requires both, plus a separately certified conditional-commit primitive.
use super::{hash, opaque_id, valid_id, version, Caller, Context, Decision};
use agent_proto::{
    project::{versioned_digest, ActionKey, Intent, Side},
    project_plan::FileRole,
    Digest,
};
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq)]
pub enum Block {
    Unavailable,
    Denied,
    Stale,
    Recovery,
    Conflict,
    NeedsReview,
}

impl Block {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unavailable => "ERR_CONDITIONAL_WRITE_UNAVAILABLE",
            Self::Denied => "ERR_POLICY_DENIED",
            Self::Stale => "ERR_APPROVAL_STALE",
            Self::Recovery => "ERR_RECOVERY_UNAVAILABLE",
            Self::Conflict => "ERR_IDEMPOTENCY_CONFLICT",
            Self::NeedsReview => "ERR_NEEDS_REVIEW",
        }
    }
}

/// Canonical broker identities (no path strings). The stamp must change even
/// for an edit followed by a revert. Dependencies include directory chain,
/// membership, and all immutable reads, keyed by canonical slot/object IDs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub slot: Digest,
    pub object: Digest,
    pub stamp: Digest,
    pub content: Digest,
    pub security: Digest,
    pub tree: Digest,
    pub dependencies: BTreeMap<Digest, Digest>,
}

impl Snapshot {
    fn valid(&self) -> bool {
        [
            &self.slot,
            &self.object,
            &self.stamp,
            &self.content,
            &self.security,
            &self.tree,
        ]
        .into_iter()
        .all(|d| hash(d))
            && !self.dependencies.is_empty()
            && self.dependencies.iter().all(|(k, v)| hash(k) && hash(v))
    }

    fn overlaps(&self, other: &Self) -> bool {
        let touches = |a: &Self, b: &Self| {
            [&a.slot, &a.object]
                .into_iter()
                .any(|id| id == &b.slot || id == &b.object || b.dependencies.contains_key(id))
        };
        touches(self, other) || touches(other, self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovery {
    /// Index of the encrypted original outside the project, in the same trust domain.
    pub index: Digest,
    pub readback: Digest,
    pub security: Digest,
    pub expires_ms: u64,
    /// Includes quota, verification method and non-live recovery rehearsal.
    pub protected_and_rehearsed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    Write,
    Restore {
        original: Digest,
        verified_vault: Digest,
    },
}

/// Trusted observations refreshed at each boundary, never renderer DTOs.
/// An absent selection means denied/revoked, even with successful tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub context: Context,
    pub caller: Caller,
    pub connection: String,
    pub purpose: Purpose,
    pub selection_grant: Option<Digest>,
    pub accepted_or_ready_receipt: Digest,
    pub backend_epoch: u64,
    pub lease_generation: u64,
    pub expires_ms: u64,
    pub round: u32,
    pub target_count: usize,
    pub role: FileRole,
    /// Broker proved one existing ordinary local source, safe namespace,
    /// metadata and media, no links/alternate streams, watchers stopped.
    pub safe_source: bool,
    pub base: Snapshot,
    pub candidate: Digest,
    pub candidate_tree: Digest,
    pub staged_readback: Digest,
    pub recovery: Recovery,
}

impl Facts {
    fn validate(&self, now: u64) -> Result<(), Block> {
        let c = &self.context;
        let r = &self.recovery;
        if now >= self.expires_ms {
            return Err(Block::Stale);
        }
        if self.caller != Caller::Main
            || !valid_id(&self.connection)
            || !valid_id(&c.actor_id)
            || !valid_id(&c.session_id)
            || !hash(&c.binding_digest)
            || ![
                c.task_revision,
                c.acceptance_revision,
                c.execution_epoch,
                c.policy_revision,
                self.lease_generation,
                self.backend_epoch,
            ]
            .into_iter()
            .all(version)
            || !self.selection_grant.as_deref().is_some_and(hash)
            || !hash(&self.accepted_or_ready_receipt)
            || self.target_count != 1
            || self.role != FileRole::Editable
            || !self.safe_source
            || !self.base.valid()
            || !hash(&self.candidate)
            || !hash(&self.candidate_tree)
            || self.candidate == self.base.content
            || self.candidate_tree == self.base.tree
            || self.staged_readback != self.candidate
        {
            return Err(Block::Denied);
        }
        if now >= r.expires_ms
            || !r.protected_and_rehearsed
            || !hash(&r.index)
            || r.readback != self.base.content
            || r.security != self.base.security
        {
            return Err(Block::Recovery);
        }
        Ok(())
    }

    fn action(&self) -> Result<(Digest, Digest), Block> {
        let c = &self.context;
        let b = &self.base;
        let r = &self.recovery;
        let (stage, reverse) = match &self.purpose {
            Purpose::Write => ("project.write", None),
            Purpose::Restore {
                original,
                verified_vault,
            } => ("project.restore", Some((original, verified_vault))),
        };
        let plan = versioned_digest("conditional-write", &json!({
            "stage":stage, "reverse":reverse, "grant":self.selection_grant,
            "actor":c.actor_id, "session":c.session_id, "connection":self.connection,
            "context":c.binding_digest, "revision":c.task_revision, "policy":c.policy_revision,
            "receipt":self.accepted_or_ready_receipt, "epoch":self.backend_epoch, "expires":self.expires_ms,
            "slot":b.slot,"object":b.object,"stamp":b.stamp,"security":b.security,
            "content":b.content,"tree":b.tree,"reads":b.dependencies,
            "candidate":self.candidate, "result_tree":self.candidate_tree,
            "vault":r.index, "retention":r.expires_ms
        })).map_err(|_| Block::Denied)?;
        let action = ActionKey {
            task_key: &c.key,
            acceptance_revision: c.acceptance_revision,
            plan: &plan,
            round: self.round,
            side: Side::Control,
            stage,
            unit_id: &b.slot,
            attempt_no: 1,
        }
        .digest()
        .map_err(|_| Block::Denied)?;
        Ok((plan, action))
    }
}

type ApprovalScope = (agent_proto::TaskKey, String, Option<Digest>);

impl Facts {
    fn scope(&self) -> ApprovalScope {
        (
            self.context.key.clone(),
            self.connection.clone(),
            self.selection_grant.clone(),
        )
    }
}

struct Pending {
    nonce: Digest,
    issued_ms: u64,
    expires_ms: u64,
}

pub struct Challenge {
    nonce: Digest,
    frozen: Facts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Reserved,
    InterruptedReservation,
    NeedsReview,
    NotWritten,
    Partial,
    Applied,
}

/// Authentic backend operation log facts only. No inference from site bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    NotWritten,
    Partial,
    Committed(Snapshot),
}

struct Entry {
    frozen: Facts,
    intent: Option<Digest>,
    state: State,
    receipt: Option<Outcome>,
}

#[derive(Default)]
pub struct Model {
    // No setter, feature flag or production constructor for a qualified epoch.
    certified_epoch: Option<u64>,
    pending: BTreeMap<ApprovalScope, Pending>,
    entries: BTreeMap<Digest, Entry>,
}

impl Model {
    fn check(&self, f: &Facts, now: u64) -> Result<(), Block> {
        if self.certified_epoch != Some(f.backend_epoch) {
            return Err(Block::Unavailable);
        }
        f.validate(now)?;
        if let Purpose::Restore {
            original,
            verified_vault,
        } = &f.purpose
        {
            let prior = self.entries.get(original).ok_or(Block::Denied)?;
            let old = &prior.frozen;
            if prior.state != State::Applied
                || old.purpose != Purpose::Write
                || old.context.key != f.context.key
                || old.backend_epoch != f.backend_epoch
                || old.selection_grant == f.selection_grant
                || old.recovery.index != *verified_vault
                || old.recovery.expires_ms <= now
                || old.recovery.index == f.recovery.index
                || old.base.content != f.candidate
                || old.base.tree != f.candidate_tree
                || !matches!(&prior.receipt, Some(Outcome::Committed(after)) if after == &f.base)
            {
                return Err(Block::Denied);
            }
        }
        Ok(())
    }

    pub fn preview(&mut self, f: Facts, now: u64) -> Result<Challenge, Block> {
        let scope = f.scope();
        self.pending.remove(&scope);
        self.pending.retain(|_, ticket| now < ticket.expires_ms);
        self.check(&f, now)?;
        f.action()?;
        let nonce = opaque_id().map_err(|_| Block::Denied)?;
        self.pending.insert(
            scope,
            Pending {
                nonce: nonce.clone(),
                issued_ms: now,
                expires_ms: f.expires_ms.min(now.saturating_add(120_000)),
            },
        );
        Ok(Challenge { nonce, frozen: f })
    }

    /// Single-use trusted confirmation and reservation. No authorization is
    /// derived from the upstream acceptance, export or a previous operation.
    pub fn reserve(
        &mut self,
        challenge: Challenge,
        decision: Decision,
        live: &Facts,
        now: u64,
    ) -> Result<Digest, Block> {
        // A stale reply must not consume a newer challenge for the same window.
        let pending = match self.pending.entry(challenge.frozen.scope()) {
            std::collections::btree_map::Entry::Occupied(e) if e.get().nonce == challenge.nonce => {
                e.remove()
            }
            _ => return Err(Block::Stale),
        };
        if !(pending.issued_ms..pending.expires_ms).contains(&now) || challenge.frozen != *live {
            return Err(Block::Stale);
        }
        if !matches!(decision, Decision::Approve) {
            return Err(Block::Denied);
        }
        self.check(live, now)?;
        for e in self.entries.values() {
            if matches!(
                e.state,
                State::Reserved
                    | State::InterruptedReservation
                    | State::NeedsReview
                    | State::Partial
            ) && e.frozen.base.overlaps(&live.base)
            {
                return Err(Block::Conflict);
            }
            if e.frozen.selection_grant == live.selection_grant {
                return Err(Block::Stale);
            }
        }
        let id = opaque_id().map_err(|_| Block::Denied)?;
        if self.entries.contains_key(&id) {
            return Err(Block::Conflict);
        }
        self.entries.insert(
            id.clone(),
            Entry {
                frozen: challenge.frozen,
                intent: None,
                state: State::Reserved,
                receipt: None,
            },
        );
        Ok(id)
    }

    /// Simulates the backend's *atomic* compare point. Never use this as a
    /// preflight followed by a path-based write. Uncertainty starts before
    /// returning the single-use intent digest. There is no retry transition.
    pub fn claim(&mut self, id: &str, live: &Facts, now: u64) -> Result<Digest, Block> {
        let valid = self.check(live, now);
        let e = self.entries.get_mut(id).ok_or(Block::Denied)?;
        if e.state != State::Reserved {
            return Err(Block::NeedsReview);
        }
        if e.frozen != *live || valid.is_err() {
            e.state = State::NotWritten;
            return Err(valid.err().unwrap_or(Block::Stale));
        }
        // Neither the approval nonce nor a reservation is a dispatch intent.
        // If creating the intent fails, no commit attempt may follow.
        e.state = State::NotWritten;
        let (plan, action) = live.action()?;
        let dispatch_nonce = opaque_id().map_err(|_| Block::Denied)?;
        let intent = Intent {
            action_key: &action,
            execution_id: id,
            request_hash: &plan,
            execution_epoch: live.context.execution_epoch,
            lease_generation: live.lease_generation,
            input_digest: &live.candidate,
            prerequisite_receipts: std::slice::from_ref(&live.accepted_or_ready_receipt),
            challenge_nonce: &dispatch_nonce,
        }
        .digest()
        .map_err(|_| Block::Denied)?;
        e.intent = Some(intent.clone());
        e.state = State::NeedsReview;
        Ok(intent)
    }

    /// Fault injection on retained rows, not persistence across real restarts.
    pub fn interrupt(&mut self) {
        self.pending.clear();
        for e in self.entries.values_mut() {
            if e.state == State::Reserved {
                e.state = State::InterruptedReservation;
            }
        }
    }

    /// Only the retained pre-claim row with no intent proves non-dispatch.
    /// A missing backend receipt or unchanged target never suffices.
    pub fn reconcile_unclaimed(&mut self, id: &str) -> Result<State, Block> {
        let e = self.entries.get_mut(id).ok_or(Block::Denied)?;
        if e.state != State::InterruptedReservation || e.intent.is_some() || e.receipt.is_some() {
            return Err(Block::NeedsReview);
        }
        e.state = State::NotWritten;
        Ok(e.state)
    }

    pub fn state(&self, id: &str) -> Option<State> {
        self.entries.get(id).map(|e| e.state)
    }

    /// Missing receipt leaves the operation in NeedsReview. The first
    /// authenticated outcome cannot be replaced if independent readback fails.
    pub fn reconcile(
        &mut self,
        id: &str,
        intent: &str,
        backend_epoch: u64,
        receipt: Option<Outcome>,
        independent: Option<&Snapshot>,
        minimum_passed: bool,
    ) -> Result<State, Block> {
        let e = self.entries.get_mut(id).ok_or(Block::Denied)?;
        let f = &e.frozen;
        if e.state != State::NeedsReview
            || e.intent.as_deref() != Some(intent)
            || f.backend_epoch != backend_epoch
        {
            return Err(Block::Denied);
        }
        if let Some(fact) = receipt {
            if e.receipt.as_ref().is_some_and(|prior| prior != &fact) {
                return Err(Block::NeedsReview);
            }
            e.receipt = Some(fact);
        }
        e.state = match &e.receipt {
            Some(Outcome::NotWritten) => State::NotWritten,
            Some(Outcome::Partial) => State::Partial,
            Some(Outcome::Committed(s))
                if s.valid()
                    && s.slot == f.base.slot
                    && s.stamp != f.base.stamp
                    && s.security == f.base.security
                    && s.dependencies == f.base.dependencies
                    && s.content == f.candidate
                    && s.tree == f.candidate_tree
                    && independent == Some(s)
                    && minimum_passed =>
            {
                State::Applied
            }
            _ => State::NeedsReview,
        };
        Ok(e.state)
    }
}

/// Destination seen by the trusted native save dialog and the independent
/// file broker. This never grants access to the original project.
#[derive(Clone, PartialEq, Eq)]
pub struct PatchDestination {
    pub caller: Caller,
    pub binding: Digest,
    pub directory_chain: Digest,
    pub file_name: String,
    pub approved_patch: Digest,
    pub expires_ms: u64,
    pub outside_project_and_safe: bool,
    pub exclusive_new_regular: bool,
    pub exists: bool,
}

impl PatchDestination {
    fn check(&self, choice: Option<&Self>, now: u64) -> agent_proto::Result<()> {
        if choice != Some(self)
            || self.caller != Caller::Main
            || now >= self.expires_ms
            || !hash(&self.binding)
            || !hash(&self.directory_chain)
            || !hash(&self.approved_patch)
            || !self.outside_project_and_safe
            || !self.exclusive_new_regular
            || self.exists
            || !self.file_name.ends_with(".patch")
            || self.file_name.contains('/')
            || !super::capture::portable_path(&self.file_name)
        {
            return Err(agent_proto::Error::Denied);
        }
        Ok(())
    }

    /// Offline policy only. Requires separate action, atomic create-new and
    /// receipt at a future broker. A path existence check cannot confer it.
    pub fn verify_export(
        &self,
        native_choice: Option<&Self>,
        now: u64,
        changes: &agent_proto::project_plan::ChangeSet,
        inventory: &[super::delivery::FileBytes<'_>],
        patch: &[u8],
    ) -> agent_proto::Result<()> {
        self.check(native_choice, now)?;
        if self.approved_patch != changes.patch_digest {
            return Err(agent_proto::Error::Stale);
        }
        super::delivery::verify_patch(changes, inventory, patch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_proto::{sha256, TaskKey};

    fn d(label: &str) -> Digest {
        sha256(label.as_bytes())
    }

    fn lab() -> Model {
        Model {
            certified_epoch: Some(1),
            ..Model::default()
        }
    }

    fn fixture() -> Facts {
        let base = Snapshot {
            slot: d("slot"),
            object: d("object"),
            stamp: d("generation"),
            content: d("old"),
            security: d("acl"),
            tree: d("old tree"),
            dependencies: BTreeMap::from([
                (d("read"), d("v1")),
                (d("parent"), d("v2")),
                (d("members"), d("v3")),
            ]),
        };
        Facts {
            context: Context {
                key: TaskKey {
                    owner_id: "a".into(),
                    space_id: "s".into(),
                    task_id: "t".into(),
                },
                actor_id: "actor".into(),
                session_id: "session".into(),
                task_revision: 1,
                acceptance_revision: 2,
                execution_epoch: 3,
                policy_revision: 4,
                binding_digest: d("authority"),
            },
            caller: Caller::Main,
            connection: "main".into(),
            purpose: Purpose::Write,
            selection_grant: Some(d("write")),
            accepted_or_ready_receipt: d("ready"),
            backend_epoch: 1,
            lease_generation: 1,
            expires_ms: 100,
            round: 1,
            target_count: 1,
            role: FileRole::Editable,
            safe_source: true,
            candidate: d("new"),
            candidate_tree: d("new tree"),
            staged_readback: d("new"),
            recovery: Recovery {
                index: d("backup"),
                readback: base.content.clone(),
                security: base.security.clone(),
                expires_ms: 90,
                protected_and_rehearsed: true,
            },
            base,
        }
    }

    fn result(f: &Facts) -> Snapshot {
        Snapshot {
            stamp: d(&f.base.stamp),
            content: f.candidate.clone(),
            tree: f.candidate_tree.clone(),
            ..f.base.clone()
        }
    }

    fn approve(m: &mut Model, f: &Facts) -> Result<Digest, Block> {
        let challenge = m.preview(f.clone(), 1)?;
        m.reserve(challenge, Decision::Approve, f, 2)
    }

    fn perform(m: &mut Model, f: &Facts) -> (Digest, Digest, Snapshot) {
        let id = approve(m, f).unwrap();
        let intent = m.claim(&id, f, 3).unwrap();
        (id, intent, result(f))
    }

    #[test]
    fn e25_no_ordinary_backend_and_no_borrowed_approval() {
        let mut f = fixture();
        assert!(matches!(
            Model::default().preview(f.clone(), 1),
            Err(Block::Unavailable)
        ));
        let mut m = lab();
        assert!(matches!(m.preview(f.clone(), 100), Err(Block::Stale)));
        f.selection_grant = None;
        assert!(matches!(m.preview(f, 1), Err(Block::Denied)));
    }

    #[test]
    fn e25_patch_requires_distinct_native_choice_and_exclusive_safe_target() {
        let target = PatchDestination {
            caller: Caller::Main,
            binding: d("export"),
            directory_chain: d("dir"),
            file_name: "review.patch".into(),
            approved_patch: d("bytes"),
            expires_ms: 10,
            outside_project_and_safe: true,
            exclusive_new_regular: true,
            exists: false,
        };
        assert!(target.check(Some(&target), 1).is_ok());
        assert!(target.check(None, 1).is_err());
        assert!(target.check(Some(&target), 10).is_err());
        let mut stale = target.clone();
        stale.directory_chain = d("substituted");
        assert!(stale.check(Some(&target), 1).is_err());
        for name in [
            "NUL.patch",
            "a:stream.patch",
            "a/b.patch",
            "a.patch.exe",
            "../a.patch",
        ] {
            let bad = PatchDestination {
                file_name: name.into(),
                ..target.clone()
            };
            assert!(bad.check(Some(&bad), 1).is_err());
        }
        for bad in [
            PatchDestination {
                exists: true,
                ..target.clone()
            },
            PatchDestination {
                exclusive_new_regular: false,
                ..target.clone()
            },
            PatchDestination {
                outside_project_and_safe: false,
                ..target.clone()
            },
            PatchDestination {
                caller: Caller::Renderer,
                ..target.clone()
            },
        ] {
            assert!(bad.check(Some(&bad), 1).is_err());
        }
    }

    #[test]
    fn e25_only_latest_approval_survives_and_rejection_cannot_revive_it() {
        let mut m = lab();
        let f = fixture();
        let first = m.preview(f.clone(), 1).unwrap();
        let next = m.preview(f.clone(), 2).unwrap();
        assert_eq!(m.reserve(next, Decision::Reject, &f, 3), Err(Block::Denied));
        assert_eq!(
            m.reserve(first, Decision::Approve, &f, 4),
            Err(Block::Stale)
        );

        let old = m.preview(f.clone(), 5).unwrap();
        let current = m.preview(f.clone(), 6).unwrap();
        assert_eq!(m.reserve(old, Decision::Approve, &f, 7), Err(Block::Stale));
        let mut separate = f.clone();
        separate.connection = "another-window".into();
        let _other = m.preview(separate, 7).unwrap();
        assert!(m.reserve(current, Decision::Approve, &f, 8).is_ok());
    }

    #[test]
    fn e25_approval_window_includes_issue_but_excludes_expiry() {
        for (now, expiry, valid) in [
            (9, 200_000, false),
            (10, 200_000, true),
            (120_009, 200_000, true),
            (120_010, 200_000, false),
            (120_011, 200_000, false),
            (40, 40, false),
        ] {
            let mut m = lab();
            let mut f = fixture();
            f.expires_ms = expiry;
            f.recovery.expires_ms = 200_000;
            let prompt = m.preview(f.clone(), 10).unwrap();
            assert_eq!(m.reserve(prompt, Decision::Approve, &f, now).is_ok(), valid);
        }
    }

    #[test]
    fn e26_preapproval_and_atomic_compare_reject_drift_even_with_same_bytes() {
        let f = fixture();
        let changes: [fn(&mut Facts); 6] = [
            |x| x.base.object = d("replacement"),
            |x| x.base.stamp = d("changed back"),
            |x| x.base.security = d("new acl"),
            |x| {
                x.base.dependencies.insert(d("read"), d("changed"));
            },
            |x| {
                x.base.dependencies.insert(d("members"), d("changed"));
            },
            |x| {
                x.base.dependencies.insert(d("parent"), d("changed"));
            },
        ];
        for change in changes {
            let mut m = lab();
            let mut drift = f.clone();
            change(&mut drift);
            let prompt = m.preview(f.clone(), 1).unwrap();
            assert_eq!(
                m.reserve(prompt, Decision::Approve, &drift, 2),
                Err(Block::Stale)
            );
            let id = approve(&mut m, &f).unwrap();
            assert!(m.claim(&id, &drift, 3).is_err());
            assert_eq!(m.state(&id), Some(State::NotWritten));
            assert!(m.claim(&id, &f, 4).is_err());
            assert_eq!(approve(&mut m, &f), Err(Block::Stale));
        }
    }

    #[test]
    fn e27_aliases_and_read_write_intersections_survive_interruption() {
        let f = fixture();
        let mut m = lab();
        let id = approve(&mut m, &f).unwrap();
        assert_eq!(m.reconcile_unclaimed(&id), Err(Block::NeedsReview));
        m.interrupt();
        assert_eq!(m.state(&id), Some(State::InterruptedReservation));
        assert!(m.claim(&id, &f, 3).is_err());
        let mut other = f.clone();
        other.context.key.owner_id = "b".into();
        other.selection_grant = Some(d("other"));
        other.base.slot = d("alias");
        assert_eq!(approve(&mut m, &other), Err(Block::Conflict));
        other.base.object = d("read");
        assert_eq!(approve(&mut m, &other), Err(Block::Conflict));
        other.base.object = d("distinct");
        other.base.dependencies.insert(f.base.slot.clone(), d("v"));
        assert_eq!(approve(&mut m, &other), Err(Block::Conflict));
        other.base.dependencies.remove(&f.base.slot);
        other.target_count = 2;
        assert_eq!(approve(&mut m, &other), Err(Block::Denied));
        other.target_count = 1;
        assert!(approve(&mut m, &other).is_ok());
        assert_eq!(m.reconcile_unclaimed(&id), Ok(State::NotWritten));
        assert!(m.reconcile_unclaimed(&id).is_err());
        assert_eq!(approve(&mut m, &f), Err(Block::Stale));
        let mut fresh = f.clone();
        fresh.selection_grant = Some(d("fresh"));
        assert!(approve(&mut m, &fresh).is_ok());
    }

    #[test]
    fn e28_invalid_recovery_or_candidate_never_arms() {
        let changes: [fn(&mut Facts); 6] = [
            |x| x.recovery.protected_and_rehearsed = false,
            |x| x.recovery.readback = d("wrong"),
            |x| x.recovery.security = d("wrong acl"),
            |x| x.staged_readback.clear(),
            |x| x.safe_source = false,
            |x| x.role = FileRole::BuildInput,
        ];
        for change in changes {
            let mut f = fixture();
            change(&mut f);
            assert!(matches!(
                approve(&mut lab(), &f),
                Err(Block::Denied | Block::Recovery)
            ));
        }
    }

    #[test]
    fn e29_unclear_commit_never_repeats_and_requires_independent_verification() {
        let f = fixture();
        let mut m = lab();
        let (id, intent, after) = perform(&mut m, &f);
        m.interrupt();
        assert_eq!(m.reconcile_unclaimed(&id), Err(Block::NeedsReview));
        assert_eq!(m.state(&id), Some(State::NeedsReview));
        assert_eq!(m.claim(&id, &f, 4), Err(Block::NeedsReview));
        for site in [&f.base, &after] {
            assert_eq!(
                m.reconcile(&id, &intent, 1, None, Some(site), true),
                Ok(State::NeedsReview)
            );
        }
        assert!(m
            .reconcile(&id, "wrong", 1, Some(Outcome::NotWritten), None, false)
            .is_err());
        assert!(m
            .reconcile(&id, &intent, 2, Some(Outcome::NotWritten), None, false)
            .is_err());
        let proof = Some(Outcome::Committed(after.clone()));
        assert_eq!(
            m.reconcile(&id, &intent, 1, proof, None, false),
            Ok(State::NeedsReview)
        );
        m.interrupt();
        assert_eq!(
            m.reconcile(&id, &intent, 1, Some(Outcome::NotWritten), None, false),
            Err(Block::NeedsReview)
        );
        let mut edited = after.clone();
        edited.stamp = d("external");
        assert_eq!(
            m.reconcile(&id, &intent, 1, None, Some(&edited), true),
            Ok(State::NeedsReview)
        );
        assert_eq!(
            m.reconcile(&id, &intent, 1, None, Some(&after), false),
            Ok(State::NeedsReview)
        );
        assert_eq!(
            m.reconcile(&id, &intent, 1, None, Some(&after), true),
            Ok(State::Applied)
        );
        m.interrupt();
        assert_eq!(m.state(&id), Some(State::Applied));
        assert!(m.claim(&id, &f, 5).is_err());
    }

    #[test]
    fn e29_only_proven_no_effect_releases_unresolved_conflicts() {
        for (receipt, status) in [
            (Outcome::NotWritten, State::NotWritten),
            (Outcome::Partial, State::Partial),
        ] {
            let mut m = lab();
            let mut f = fixture();
            let (id, intent, _) = perform(&mut m, &f);
            m.interrupt();
            assert_eq!(
                m.reconcile(&id, &intent, 1, Some(receipt), None, false),
                Ok(status)
            );
            assert!(m.claim(&id, &f, 4).is_err());
            f.selection_grant = Some(d("fresh"));
            assert_eq!(approve(&mut m, &f).is_ok(), status == State::NotWritten);
        }
    }

    #[test]
    fn e30_reverse_requires_fresh_approval_same_version_and_live_vault() {
        let mut m = lab();
        let f = fixture();
        let (id, intent, after) = perform(&mut m, &f);
        let mut reverse = Facts {
            purpose: Purpose::Restore {
                original: id.clone(),
                verified_vault: f.recovery.index.clone(),
            },
            base: after.clone(),
            candidate: f.base.content.clone(),
            staged_readback: f.base.content.clone(),
            candidate_tree: f.base.tree.clone(),
            recovery: Recovery {
                index: d("new backup"),
                readback: after.content.clone(),
                expires_ms: 120,
                ..f.recovery.clone()
            },
            ..f.clone()
        };
        assert_eq!(
            m.reconcile(
                &id,
                &intent,
                1,
                Some(Outcome::Committed(after.clone())),
                Some(&after),
                true
            ),
            Ok(State::Applied)
        );
        assert_eq!(approve(&mut m, &reverse), Err(Block::Denied));
        reverse.selection_grant = Some(d("restore"));
        let mut edited = reverse.clone();
        edited.base.stamp = d("external edit");
        assert_eq!(approve(&mut m, &edited), Err(Block::Denied));
        assert!(m.preview(reverse.clone(), 90).is_err());
        let prompt = m.preview(reverse.clone(), 1).unwrap();
        assert_eq!(
            m.reserve(prompt, Decision::Reject, &reverse, 2),
            Err(Block::Denied)
        );
        let (rid, ri, restored) = perform(&mut m, &reverse);
        assert_ne!(id, rid);
        assert_ne!(intent, ri);
        m.interrupt();
        assert_eq!(m.claim(&rid, &reverse, 4), Err(Block::NeedsReview));
        assert_eq!(
            m.reconcile(
                &rid,
                &ri,
                1,
                Some(Outcome::Committed(restored.clone())),
                Some(&restored),
                true
            ),
            Ok(State::Applied)
        );
        assert_eq!(restored.content, f.base.content);
    }

    #[test]
    fn e31_revocation_and_restart_invalidate_authority_not_history() {
        let mut m = lab();
        let f = fixture();
        let prompt = m.preview(f.clone(), 1).unwrap();
        m.interrupt();
        assert_eq!(
            m.reserve(prompt, Decision::Approve, &f, 2),
            Err(Block::Stale)
        );
        let changes: [fn(&mut Facts); 6] = [
            |x| x.selection_grant = None,
            |x| x.context.policy_revision += 1,
            |x| x.context.execution_epoch += 1,
            |x| x.connection = "other".into(),
            |x| x.caller = Caller::Ptc,
            |x| x.lease_generation += 1,
        ];
        for change in changes {
            let mut m = lab();
            let id = approve(&mut m, &f).unwrap();
            let mut live = f.clone();
            change(&mut live);
            assert!(m.claim(&id, &live, 3).is_err());
            m.interrupt();
            assert_eq!(m.state(&id), Some(State::NotWritten));
            assert!(m.claim(&id, &f, 4).is_err());
        }
    }
}
