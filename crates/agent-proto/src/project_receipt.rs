//! G0 verification of a complete project action receipt. The journal supplies
//! the claim and next sequence. A trusted channel separately authenticates
//! issuer, generation, sequence and payload digest as one frame.

use super::{
    present, valid_digest, versioned_digest, ActionKey, Dispatch, ExitKind, Intent, ResourceUsage,
    MAX_SAFE,
};
use crate::{Digest, Error, Id, Result};
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanupState {
    Complete,
    Pending,
    Failed,
}

// A phase without an artifact or observation sends null explicitly. Missing
// fields must not silently become null before recomputing the authenticated hash.
fn nullable<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<String>, D::Error> {
    Option::deserialize(d)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub action_key: Digest,
    pub execution_id: Id,
    pub request_hash: Digest,
    pub intent_digest: Digest,
    pub dispatch_digest: Digest,
    pub input_digest: Digest,
    pub effective_spec_digest: Digest,
    pub actual_tree_digest: Digest,
    #[serde(deserialize_with = "nullable")]
    pub artifact_digest: Option<Digest>,
    #[serde(deserialize_with = "nullable")]
    pub observations_ref: Option<Id>,
    pub exit_kind: ExitKind,
    pub resource_usage: ResourceUsage,
    pub started_at_ms: u64,
    pub ended_at_ms: u64,
    pub cleanup_state: CleanupState,
    pub issuer_ref: Id,
    pub collector_generation: u64,
    pub sequence: u64,
    pub receipt_digest: Digest,
}

impl Receipt {
    pub fn compute_digest(&self) -> Result<Digest> {
        digest_body(self)
    }
}

pub(super) fn digest_body(receipt: &impl Serialize) -> Result<Digest> {
    let mut body = serde_json::to_value(receipt).map_err(|_| Error::Invalid)?;
    body.as_object_mut()
        .and_then(|m| m.remove("receipt_digest"))
        .ok_or(Error::Invalid)?;
    versioned_digest("receipt", &body)
}

/// Rehydrated from the original frozen request, T3/T4 records and independent
/// readback. Do not fill these from the received message. No wire deserializer.
pub struct ReceiptFacts<'a> {
    pub action: ActionKey<'a>,
    pub intent: Intent<'a>,
    pub dispatch: Dispatch<'a>,
    pub actual_tree_digest: &'a str,
    pub artifact_digest: Option<&'a str>,
    pub observations_ref: Option<&'a str>,
    pub issuer_ref: &'a str,
    pub collector_generation: u64,
    pub sequence: u64,
}

/// Supplied out of band after authenticating a collector frame. G0 uses a
/// channel double. The public digest carried inside Receipt is not a proof.
pub struct CollectorProof<'a> {
    pub issuer_ref: &'a str,
    pub collector_generation: u64,
    pub sequence: u64,
    pub receipt_digest: &'a str,
}

/// Verify the evidence, not the outcome. A well-authenticated timeout or
/// incomplete cleanup must still be recorded and handled as such. In the same
/// transaction the caller must consume the expected event ordinal exactly once.
pub fn verify_receipt(
    expected: &ReceiptFacts<'_>,
    authenticated: &CollectorProof<'_>,
    receipt: &Receipt,
) -> Result<()> {
    if !present(expected.issuer_ref)
        || !(1..=MAX_SAFE).contains(&expected.collector_generation)
        || expected.sequence > MAX_SAFE
        || !valid_digest(expected.actual_tree_digest)
        || expected.artifact_digest.is_some_and(|v| !valid_digest(v))
        || expected.observations_ref.is_some_and(|v| !present(v))
        // A test consumes a build artifact. Its only output is an observation.
        || (expected.action.stage == "project.case" && expected.artifact_digest.is_some())
        || (expected.action.stage != "project.case" && expected.observations_ref.is_some())
        || receipt.ended_at_ms < receipt.started_at_ms
    {
        return Err(Error::Invalid);
    }

    if authenticated.issuer_ref != expected.issuer_ref
        || authenticated.collector_generation != expected.collector_generation
        || authenticated.sequence != expected.sequence
        || receipt.issuer_ref != authenticated.issuer_ref
        || receipt.collector_generation != authenticated.collector_generation
        || receipt.sequence != authenticated.sequence
        || receipt.receipt_digest != authenticated.receipt_digest
        || receipt.compute_digest()? != authenticated.receipt_digest
    {
        return Err(Error::Denied);
    }

    let action_key = expected.action.digest()?;
    let intent = &expected.intent;
    let dispatch = &expected.dispatch;
    if intent.action_key != action_key
        || receipt.action_key != action_key
        || receipt.execution_id != intent.execution_id
        || receipt.request_hash != intent.request_hash
        || receipt.input_digest != intent.input_digest
        || dispatch.intent_digest != intent.digest()?
        || receipt.intent_digest != dispatch.intent_digest
        || receipt.effective_spec_digest != dispatch.effective_spec_digest
        || receipt.dispatch_digest != dispatch.digest()?
        || receipt.actual_tree_digest != expected.actual_tree_digest
        || receipt.artifact_digest.as_deref() != expected.artifact_digest
        || receipt.observations_ref.as_deref() != expected.observations_ref
    {
        return Err(Error::Stale);
    }
    Ok(())
}
