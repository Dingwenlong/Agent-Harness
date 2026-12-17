//! v2.8 offline protocol primitives. No runner, authorization or write capability.
//! Existing review snapshots continue to use crate::digest without a wire change.
use crate::{sha256, Digest, Error, Result, Revision, TaskKey};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[path = "project_evidence.rs"]
mod evidence;
pub use evidence::*;
#[path = "project_receipt.rs"]
mod receipt;
pub use receipt::*;

const MAX_SAFE: u64 = (1 << 53) - 1;

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn present(value: &str) -> bool {
    !value.trim().is_empty()
}

fn valid_task(key: &TaskKey) -> bool {
    present(&key.owner_id) && present(&key.space_id) && present(&key.task_id)
}

// The protocol only admits nonnegative safe integers. Serde's JSON string
// escaping matches this subset of JCS, but Rust's normal key order does not.
fn canonical(value: &Value, out: &mut Vec<u8>) -> Result<()> {
    match value {
        Value::Object(map) => {
            out.push(b'{');
            let mut fields: Vec<_> = map.iter().collect();
            fields.sort_unstable_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
            for (i, (name, item)) in fields.into_iter().enumerate() {
                if i != 0 {
                    out.push(b',');
                }
                serde_json::to_writer(&mut *out, name).map_err(|_| Error::Invalid)?;
                out.push(b':');
                canonical(item, out)?;
            }
            out.push(b'}');
        }
        Value::Array(items) => {
            out.push(b'[');
            for (i, item) in items.iter().enumerate() {
                if i != 0 {
                    out.push(b',');
                }
                canonical(item, out)?;
            }
            out.push(b']');
        }
        Value::Number(n) if !matches!(n.as_u64(), Some(0..=MAX_SAFE)) => {
            return Err(Error::Invalid)
        }
        _ => serde_json::to_writer(out, value).map_err(|_| Error::Invalid)?,
    }
    Ok(())
}

/// Hash only validated protocol DTOs. Decode incoming bytes directly into strict
/// types first: a generic JSON map would lose duplicate keys before this step.
/// The original request hash has no project domain prefix.
pub fn canonical_digest(body: &Value) -> Result<Digest> {
    let mut bytes = Vec::new();
    canonical(body, &mut bytes)?;
    Ok(sha256(&bytes))
}

/// Project-only digests use a distinct domain for each frozen object.
pub fn versioned_digest(tag: &str, body: &Value) -> Result<Digest> {
    if tag.is_empty() || !tag.bytes().all(|c| c.is_ascii_lowercase() || c == b'-') {
        return Err(Error::Invalid);
    }
    let mut bytes = format!("agent/project/v1/{tag}\0").into_bytes();
    canonical(body, &mut bytes)?;
    Ok(sha256(&bytes))
}

// Private typed callers contain no floats. serde_json would silently convert
// NaN and infinity to null if arbitrary Serialize implementations were allowed.
fn typed_digest(tag: &str, body: &impl Serialize) -> Result<Digest> {
    versioned_digest(
        tag,
        &serde_json::to_value(body).map_err(|_| Error::Invalid)?,
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreeEntry {
    pub path: String,
    pub kind: String,
    pub byte_length: u64,
    pub raw_sha256: Digest,
    pub executable: bool,
}

/// Input paths already passed the file broker. This checks manifest uniqueness
/// and raw-byte order, not path authorization or Windows handle safety.
pub fn tree_digest(entries: &[TreeEntry]) -> Result<Digest> {
    if entries.is_empty()
        || entries.len() > 10_000
        || entries
            .iter()
            .any(|e| !present(&e.path) || !present(&e.kind) || !valid_digest(&e.raw_sha256))
    {
        return Err(Error::Invalid);
    }
    let mut sorted: Vec<_> = entries.iter().collect();
    sorted.sort_unstable_by_key(|entry| entry.path.as_bytes());
    if sorted.windows(2).any(|pair| pair[0].path == pair[1].path) {
        return Err(Error::Invalid);
    }
    typed_digest("tree", &sorted)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Baseline,
    Candidate,
    Control,
}

/// Inputs to the action digest, before approval or resource creation.
#[derive(Serialize)]
pub struct ActionKey<'a> {
    pub task_key: &'a TaskKey,
    pub acceptance_revision: Revision,
    pub plan: &'a str,
    pub round: u32,
    pub side: Side,
    pub stage: &'a str,
    pub unit_id: &'a str,
    pub attempt_no: u32,
}

impl ActionKey<'_> {
    pub fn digest(&self) -> Result<Digest> {
        if !valid_task(self.task_key)
            || self.acceptance_revision == 0
            || self.round == 0
            || !valid_digest(self.plan)
            || !present(self.stage)
            || !present(self.unit_id)
            || self.attempt_no == 0
        {
            return Err(Error::Invalid);
        }
        typed_digest("action", self)
    }
}

/// T3 uses only established prerequisites. The nonce stays on the trusted side.
#[derive(Serialize)]
pub struct Intent<'a> {
    pub action_key: &'a str,
    pub execution_id: &'a str,
    pub request_hash: &'a str,
    pub execution_epoch: Revision,
    pub lease_generation: Revision,
    pub input_digest: &'a str,
    pub prerequisite_receipts: &'a [Digest],
    pub challenge_nonce: &'a str,
}

impl Intent<'_> {
    pub fn digest(&self) -> Result<Digest> {
        if !valid_digest(self.action_key)
            || !valid_digest(self.request_hash)
            || !valid_digest(self.input_digest)
            || self.prerequisite_receipts.iter().any(|d| !valid_digest(d))
            || self.execution_epoch == 0
            || self.lease_generation == 0
            || !present(self.execution_id)
            || !present(self.challenge_nonce)
        {
            return Err(Error::Invalid);
        }
        typed_digest("intent", self)
    }
}

/// T4 binds the observed resource. No tag, challenge or secret from the guest.
#[derive(Serialize)]
pub struct Dispatch<'a> {
    pub intent_digest: &'a str,
    pub effective_spec_digest: &'a str,
    pub resource_identity: &'a str,
}

impl Dispatch<'_> {
    pub fn digest(&self) -> Result<Digest> {
        if !valid_digest(self.intent_digest)
            || !valid_digest(self.effective_spec_digest)
            || !present(self.resource_identity)
        {
            return Err(Error::Invalid);
        }
        typed_digest("dispatch", self)
    }
}
