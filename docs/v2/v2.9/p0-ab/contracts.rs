//! P0-A/B contract only. No system browser, connector, socket or inference method.
//! Secret-bearing objects never implement a wire trait. Tests use opaque fixture IDs.
use std::future::Future;
use std::pin::Pin;

pub type Id = String;
pub type Revision = u64;
pub type Millis = i64;
pub type Op<'a, T> = Pin<Box<dyn Future<Output = Result<T, Fault>> + Send + 'a>>;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Fault {
    Denied,
    Stale,
    Unbound,
    Busy,
    Expired,
    Callback,
    Identity,
    NeedsConsent,
    NeedsReauth,
    Unavailable,
    Temporary,
    InvalidCatalog,
    Vault,
    Cancelled,
    Storage,
    Limit,
}

/// Outcomes for the *existing* refresh receipt. A valid rotation uses rotate().
/// A timeout after handoff is never treated as NotSent.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum RefreshFailure {
    NotSent,
    Indeterminate,
    Terminal,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum RevocationResult {
    Confirmed,
    Unconfirmed,
}
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Auth {
    Disconnected,
    Authorizing,
    IdentityOnly,
    Authorized,
    ReauthRequired,
}
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Quota {
    Unknown,
    Available,
    LimitReached,
    Unavailable,
}
pub struct PlanStatus {
    pub auth_state: Auth,
    pub quota_state: Quota,
    pub config_revision: Revision,
    pub account_label: Option<String>,
}
pub struct PendingAuthorization {
    pub flow_id: Id,
    pub auth_state: Auth,
    pub expires_at_ms: Millis,
}
pub struct DisconnectReceipt {
    pub config_revision: Revision,
    pub local_disconnected: bool,
    pub remote_revocation_confirmed: bool,
}
pub enum Route {
    Local {
        endpoint_id: Id,
        credential_ready: bool,
    },
    ChatGptPlan {
        endpoint_id: Id,
        credential_ready: bool,
    },
}
pub struct ModelStatus {
    pub config_revision: Revision,
    pub route: Option<Route>,
}

/// Constructed from the authenticated channel and protected profile. Never JSON.
#[derive(Clone, PartialEq, Eq)]
pub struct Context {
    pub owner_id: Id,
    pub instance_epoch: Revision,
    pub session_epoch: Revision,
    pub connection: Id,
    pub window: Id,
    pub document_epoch: Revision,
    pub policy_revision: Revision,
    pub config_revision: Revision,
}
/// Only these eight operations have wire projections. Open returns an empty ack
/// and retires the old channel. Status calls never make a provider request.
pub trait PersonalControl: Send + Sync {
    type Bootstrap;
    fn personal_open(&self, channel: Self::Bootstrap) -> Op<'_, ()>;
    fn status(&self, ctx: &Context) -> Result<PlanStatus, Fault>;
    fn connect(&self, ctx: Context, expected: Revision) -> Op<'_, PendingAuthorization>;
    fn reauthorize(&self, ctx: Context, expected: Revision) -> Op<'_, PendingAuthorization>;
    fn cancel(&self, ctx: Context, flow_id: Id) -> Op<'_, ()>;
    fn disconnect(&self, ctx: Context, expected: Revision) -> Op<'_, DisconnectReceipt>;
    fn model_status(&self, ctx: &Context) -> Result<ModelStatus, Fault>;
    fn configure(&self, ctx: Context, expected: Revision) -> Op<'_, ModelStatus>;
}

/// Adapter-private associated types keep browser material and raw grants outside
/// public DTOs. Neither caller-supplied URLs nor a generic HTTP method exist.
pub trait ChatGptAuthorization: Send + Sync {
    type Registration;
    type BoundListener;
    type ValidatedCallback;
    type VerifiedGrant;
    type RefreshLease;
    type CatalogLease;
    type RevocationLease;
    fn listen(&self, current: Option<Self::Registration>) -> Op<'_, Self::BoundListener>;
    fn browse(&self, flow: Self::BoundListener) -> Op<'_, Self::ValidatedCallback>;
    fn exchange(&self, response: Self::ValidatedCallback) -> Op<'_, Self::VerifiedGrant>;
    fn refresh(&self, grant: Self::RefreshLease) -> Op<'_, Self::VerifiedGrant>;
    fn revoke(&self, grant: Self::RevocationLease) -> Op<'_, ()>;
    fn catalog(&self, grant: Self::CatalogLease) -> Op<'_, Vec<VisibleModel>>;
}
pub struct VisibleModel {
    pub slug: String,
    pub display_name: String,
}

/// The trusted implementation consumes a one-use confirmation, never a bool
/// from IPC. The protected index owns durable revisions and compare-and-swap.
pub trait PersonalIndex<A: ChatGptAuthorization>: Send + Sync {
    type OpenIntent;
    type VerifiedRoot;
    type Fence;
    type Stage;
    type Readback;
    type Confirmation;
    type RefreshReceipt;
    type Selection;
    type DisableReceipt;
    fn create_intent(&self, operation_id: Id) -> Op<'_, Self::OpenIntent>;
    fn verify_root(&self, intent: Self::OpenIntent) -> Op<'_, Self::VerifiedRoot>;
    fn activate(&self, root: Self::VerifiedRoot) -> Op<'_, ()>;
    fn stage(&self, fence: Self::Fence, grant: A::VerifiedGrant) -> Op<'_, Self::Stage>;
    fn verify_slot(&self, stage: Self::Stage) -> Op<'_, Self::Readback>;
    fn bind(&self, checked: Self::Readback, decision: Self::Confirmation) -> Op<'_, Revision>;
    fn claim_refresh(&self, fence: Self::Fence) -> Op<'_, (A::RefreshLease, Self::RefreshReceipt)>;
    fn rotate(&self, checked: Self::Readback, expected: Self::RefreshReceipt) -> Op<'_, ()>;
    fn finish_refresh_failure(
        &self,
        expected: Self::RefreshReceipt,
        reason: RefreshFailure,
    ) -> Op<'_, Revision>;
    fn claim_catalog(&self, fence: Self::Fence) -> Op<'_, A::CatalogLease>;
    fn select(&self, choice: Self::Selection, decision: Self::Confirmation) -> Op<'_, Revision>;
    fn disable(
        &self,
        fence: Self::Fence,
        decision: Self::Confirmation,
    ) -> Op<'_, (Self::DisableReceipt, Option<A::RevocationLease>)>;
    fn finish_disable(
        &self,
        expected: Self::DisableReceipt,
        result: RevocationResult,
    ) -> Op<'_, DisconnectReceipt>;
    fn recover(&self) -> Op<'_, ()>;
}

#[cfg(test)]
#[path = "transitions.rs"]
mod transitions;
