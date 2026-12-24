//! E32 offline projection for one root and one privacy scope. Inputs come from
//! the trusted root evaluator and actual use records, never a guest or UI.
//! Persistent events, live authorization and recall are outside this reducer.
use super::{
    delivery::{DeliveryReport, DeliveryState},
    hash, valid_id, version,
};
use agent_proto::{
    project::{versioned_digest, RoundBinding},
    DataScope, Error, Id, Outcome, Result, Revision, TaskKey,
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Skill,
    Memory,
}

/// Steps and child tasks using the same version count just once per root.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Subject {
    pub kind: Kind,
    pub object_id: Id,
    pub version: Revision,
}

/// Complete root snapshot. Retractions, invalidated upstream bindings and
/// corrections are new committed revisions, not edits to earlier evidence.
pub struct Evaluation<'a> {
    pub scope: &'a DataScope,
    pub binding: &'a RoundBinding,
    pub evaluation_revision: Revision,
    pub evidence_digest: &'a str,
    pub outcome: Outcome,
    pub upstream_valid: bool,
    pub used: &'a [Subject],
}

#[derive(Default)]
pub struct Change {
    pub added: BTreeSet<Subject>,
    /// Remove the previous positive contribution. Never penalize the subject.
    pub retracted: BTreeSet<Subject>,
}

pub struct Projection {
    root: TaskKey,
    scope: DataScope,
    revision: (Revision, Revision),
    evidence: String,
    active: BTreeSet<Subject>,
}

impl Projection {
    pub fn new(root: TaskKey, scope: DataScope) -> Result<Self> {
        if root.owner_id != scope.owner_id
            || scope.source_spaces.as_slice() != std::slice::from_ref(&root.space_id)
            || !valid_id(&root.owner_id)
            || !valid_id(&root.space_id)
            || !valid_id(&root.task_id)
            || !version(scope.policy_revision)
            || scope.source_refs.is_empty()
            || scope.source_refs.iter().any(|r| {
                r.space_id != root.space_id
                    || r.policy_revision != scope.policy_revision
                    || !version(r.revision)
                    || !valid_id(&r.resource_ref)
            })
        {
            return Err(Error::Denied);
        }
        Ok(Self {
            root,
            scope,
            revision: (0, 0),
            evidence: String::new(),
            active: BTreeSet::new(),
        })
    }

    /// Replacements compare root revisions only. A pending or invalidated
    /// snapshot clears old credit even when the report is no longer readable.
    pub fn apply(
        &mut self,
        event: &Evaluation<'_>,
        report: Option<&DeliveryReport>,
    ) -> Result<Change> {
        if event.scope != &self.scope || event.binding.task_key != self.root {
            return Err(Error::Denied);
        }
        let revision = (event.binding.acceptance_revision, event.evaluation_revision);
        if !version(revision.0) || !version(revision.1) || !hash(event.evidence_digest) {
            return Err(Error::Invalid);
        }
        if revision < self.revision {
            return Err(Error::Stale);
        }
        let mut next = BTreeSet::new();
        if event.upstream_valid && event.outcome == Outcome::Accepted {
            let verified = report.ok_or(Error::NeedsReview)?;
            if verified.scope != *event.scope
                || verified.binding != *event.binding
                || verified.state != DeliveryState::AwaitingReview
                || !verified.coverage.required_cases_match()
            {
                return Err(Error::Stale);
            }
            for subject in event.used {
                if !valid_id(&subject.object_id) || !version(subject.version) {
                    return Err(Error::Invalid);
                }
                next.insert(subject.clone());
            }
        }
        let evidence = versioned_digest(
            "learning-projection",
            &serde_json::json!({
                "binding":event.binding, "evidence":event.evidence_digest,
                "outcome":event.outcome, "upstream_valid":event.upstream_valid,
            }),
        )?;
        if revision == self.revision {
            if evidence != self.evidence || self.active != next {
                return Err(Error::Stale);
            }
            return Ok(Change::default());
        }
        let delta = Change {
            added: next.difference(&self.active).cloned().collect(),
            retracted: self.active.difference(&next).cloned().collect(),
        };
        self.active = next;
        self.evidence = evidence;
        self.revision = revision;
        Ok(delta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_proto::{
        project::{CaseOutcome, RoundCoverage, RunCoverage},
        sha256, PrivacyMode, SourceRef,
    };

    #[test]
    fn e32_only_current_accepted_delivery_contributes_once_and_retraction_fences_replay() {
        let root = TaskKey {
            owner_id: "o".into(),
            space_id: "s".into(),
            task_id: "root".into(),
        };
        let scope = DataScope {
            owner_id: "o".into(),
            source_spaces: vec!["s".into()],
            source_refs: vec![SourceRef {
                space_id: "s".into(),
                resource_ref: "source".into(),
                revision: 1,
                policy_revision: 1,
            }],
            policy_revision: 1,
            privacy_mode: PrivacyMode::LocalOnly,
        };
        let mut projection = Projection::new(root.clone(), scope.clone()).unwrap();
        let old = RoundBinding {
            task_key: root,
            acceptance_revision: 1,
            plan_digest: sha256(b"a"),
            round: 1,
            patch_digest: sha256(b"patch-a"),
            baseline_digest: sha256(b"old"),
            candidate_digest: sha256(b"one"),
            profile_digest: sha256(b"profile"),
            suite_digest: sha256(b"suite"),
        };
        let new = RoundBinding {
            plan_digest: sha256(b"b"),
            round: 2,
            patch_digest: sha256(b"patch-b"),
            candidate_digest: sha256(b"two"),
            ..old.clone()
        };
        let side = |outcome| {
            let mut run = RunCoverage::default();
            run.required.started = 1;
            run.required.results.insert("case".into(), outcome);
            run
        };
        let report = DeliveryReport {
            authority: sha256(b"private-authority"),
            scope: scope.clone(),
            binding: new.clone(),
            state: DeliveryState::AwaitingReview,
            coverage: RoundCoverage {
                baseline: side(CaseOutcome::Passed),
                candidate: side(CaseOutcome::Passed),
            },
        };
        let skill = Subject {
            kind: Kind::Skill,
            object_id: "v".into(),
            version: 2,
        };
        let used = [
            skill.clone(),
            skill.clone(),
            Subject {
                kind: Kind::Memory,
                ..skill
            },
        ];
        let evidence = sha256(b"root evidence");
        let mut event = Evaluation {
            scope: &scope,
            binding: &old,
            evaluation_revision: 1,
            evidence_digest: &evidence,
            outcome: Outcome::Rejected,
            upstream_valid: true,
            used: &used,
        };
        for outcome in [Outcome::Rejected, Outcome::Inconclusive, Outcome::Pending] {
            if outcome == Outcome::Pending {
                event.binding = &new;
            }
            event.outcome = outcome;
            assert!(projection.apply(&event, None).unwrap().added.is_empty());
            event.evaluation_revision += 1;
        }
        event.outcome = Outcome::Accepted;
        assert!(projection
            .apply(
                &Evaluation {
                    binding: &old,
                    ..event
                },
                Some(&report)
            )
            .is_err());
        assert!(projection.apply(&event, None).is_err());
        let mut other = scope.clone();
        other.privacy_mode = PrivacyMode::SyncToPlatform;
        assert!(projection
            .apply(
                &Evaluation {
                    scope: &other,
                    ..event
                },
                Some(&report)
            )
            .is_err());
        assert_eq!(
            projection.apply(&event, Some(&report)).unwrap().added.len(),
            2
        );
        assert!(projection
            .apply(&event, Some(&report))
            .unwrap()
            .added
            .is_empty());
        let revoke = Evaluation {
            evaluation_revision: 5,
            upstream_valid: false,
            ..event
        };
        assert_eq!(projection.apply(&revoke, None).unwrap().retracted.len(), 2);
        assert!(projection.apply(&event, Some(&report)).is_err());
        assert!(projection.active.is_empty());
        let restored = Evaluation {
            evaluation_revision: 6,
            ..event
        };
        assert_eq!(
            projection
                .apply(&restored, Some(&report))
                .unwrap()
                .added
                .len(),
            2
        );
        let withdrawn = Evaluation {
            evaluation_revision: 7,
            outcome: Outcome::Pending,
            ..event
        };
        assert_eq!(
            projection.apply(&withdrawn, None).unwrap().retracted.len(),
            2
        );
        assert!(projection.active.is_empty());
    }
}
