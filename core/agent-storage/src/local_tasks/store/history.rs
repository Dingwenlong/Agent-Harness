//! Subscription-only context. Every decision is computed against a single
//! ledger snapshot; renderer selections are locators, never supplied text.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const MISSING: &str = "ERR_HISTORY_PREVIOUS_MISSING";
const REVISED: &str = "ERR_HISTORY_VERSION_CHANGED";
const UNVERIFIED: &str = "ERR_HISTORY_SOURCE_UNVERIFIED";
const ABSENT: &str = "ERR_HISTORY_UNAVAILABLE";
const CHOOSE: &str = "ERR_HISTORY_CHOOSE";
const LIMIT: &str = "ERR_HISTORY_LIMIT";

#[derive(Clone, Copy)]
pub struct Target<'a> {
    pub owner: &'a str,
    pub space: &'a str,
    pub session: &'a str,
    pub account_ref: &'a str,
    pub auth_epoch: i64,
    pub registration: &'a str,
}
#[derive(Clone, Copy)]
pub struct Plan<'a> {
    pub target: Target<'a>,
    pub config: u64,
    pub model: &'a str,
    pub goal: &'a str,
    pub instructions: &'a str,
    pub permit: &'a str,
    pub preference_digest: &'a str,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub mode: Option<String>,
    pub manual: Vec<String>,
    pub excluded: Vec<String>,
}

#[derive(Clone)]
pub struct Frozen {
    pub enabled: bool,
    pub request_digest: String,
    pub approval_digest: String,
    pub wire: Vec<u8>,
    pub preview: Value,
    proof: Option<proof::Proof>,
    options: Options,
    parts: Vec<Value>,
    generation: i64,
    pos: i64,
    version: i64,
    read: String,
    future: String,
}

// Only the validated 8 path may skip revocation. An unknown schema cannot
// be treated as a store without history permissions.
pub(super) fn enabled(db: &Connection) -> Result<bool> {
    let header: (i64, i64) = db
        .query_row(
            "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(db_error)?;
    match header {
        (0x4354534b, 8) => Ok(false),
        (0x4354534b, 9) => Ok(true),
        (0x4354534b, 10) => ctsk10::history_enabled(db),
        (0x4354534b, 11) => ctsk11::history_enabled(db),
        _ => Err(DENIED),
    }
}
fn hash(id: &str) -> bool {
    agent_proto::local_tasks::hex(id, 64)
}
impl Target<'_> {
    pub fn recipient(&self) -> String {
        digest(&(
            "chatgpt_plan",
            "openai.responses",
            self.account_ref,
            self.auth_epoch,
        ))
    }
    fn check(&self, db: &Connection) -> Result<()> {
        if !valid_id(self.owner)
            || !valid_id(self.space)
            || !hash(self.account_ref)
            || self.auth_epoch < 1
            || !(1..=128).contains(&self.registration.len())
            || !enabled(db)?
        {
            return Err(ABSENT);
        }
        home(db, self.owner)?;
        Ok(())
    }
}

mod policy;
pub(super) use policy::revoke_project;
pub use policy::{policy, policy_lookup, revoke_session, set_policy};
fn op_ref(owner: &str, space: &str, registration: &str, action: &str, key: &str) -> String {
    digest(&(
        "ctsk9.operation.v1",
        owner,
        space,
        registration,
        action,
        key,
    ))[..32]
        .into()
}
mod source;
pub(in crate::local_tasks::store) use source::correction_readable;
pub use source::{find, locate, sources};
mod assembly;
mod proof;
pub use assembly::prepare;
mod ledger;
pub use ledger::{claim, live, lookup, scope, settle};
#[cfg(test)]
mod tests;
