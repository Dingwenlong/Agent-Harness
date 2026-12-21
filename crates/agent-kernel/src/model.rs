//! A transport can only consume a fresh, scoped dispatch. Credentials and wire
//! protocols stay with the daemon. Dispatch is deliberately not Clone or serde.
use agent_proto::{
    DataScope, Error, ModelBackend, PrivacyMode, Result, RouteBinding, WorkspaceMode,
};

pub struct Dispatch {
    route: RouteBinding,
    model: String,
    input: String,
}

pub trait ModelPort {
    type Output;
    fn send(self, request: Dispatch) -> Self::Output;
}

impl Dispatch {
    /// The caller reads this scope from the claimed task in its write
    /// transaction. Never take a privacy bit or scope from the requester.
    pub fn authorize(
        route: RouteBinding,
        scope: &DataScope,
        space: &str,
        source: &str,
        model: &str,
        input: &str,
    ) -> Result<Self> {
        if !route.supported_combination()
            || route.mode != WorkspaceMode::Personal
            || route.backend != ModelBackend::DirectApi
            || route.config_revision == 0
            || route.session_epoch == 0
            || route.endpoint_id.is_empty()
            || route.owner_id.is_empty()
            || scope.owner_id != route.owner_id
            || scope.privacy_mode != PrivacyMode::SyncToPlatform
            || scope.policy_revision == 0
            || scope.source_spaces != [space]
            || space.is_empty()
            || source.is_empty()
            || scope.source_refs.len() != 1
            || scope.source_refs[0].space_id != space
            || scope.source_refs[0].resource_ref != source
            || scope.source_refs[0].revision != 1
            || scope.source_refs[0].policy_revision != scope.policy_revision
            || input.trim().is_empty()
            || input.len() > 16384
            || model.is_empty()
        {
            return Err(Error::Denied);
        }
        Ok(Self {
            route,
            model: model.into(),
            input: input.into(),
        })
    }
    pub fn route(&self) -> &RouteBinding {
        &self.route
    }
    pub fn model(&self) -> &str {
        &self.model
    }
    pub fn input(&self) -> &str {
        &self.input
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_proto::{AuthMethod, BillingSource, Provider, SourceRef};
    #[test]
    fn a_direct_route_needs_one_matching_exportable_source() {
        let route = RouteBinding {
            mode: WorkspaceMode::Personal,
            owner_id: "a".into(),
            session_epoch: 1,
            config_revision: 1,
            backend: ModelBackend::DirectApi,
            endpoint_id: "Claude".into(),
            provider: Provider::Anthropic,
            auth_method: AuthMethod::ApiKey,
            billing_source: BillingSource::ApiProject,
        };
        let mut scope = DataScope {
            owner_id: "a".into(),
            source_spaces: vec!["s".into()],
            source_refs: vec![SourceRef {
                space_id: "s".into(),
                resource_ref: "m".into(),
                revision: 1,
                policy_revision: 1,
            }],
            privacy_mode: PrivacyMode::SyncToPlatform,
            policy_revision: 1,
        };
        let check = |scope: &DataScope| {
            Dispatch::authorize(route.clone(), scope, "s", "m", "model", "text").is_ok()
        };
        assert!(check(&scope));
        scope.privacy_mode = PrivacyMode::LocalOnly;
        assert!(!check(&scope));
        scope.privacy_mode = PrivacyMode::SyncToPlatform;
        scope.source_refs[0].policy_revision = 2;
        assert!(!check(&scope));
        scope.source_refs[0].policy_revision = 1;
        scope.source_spaces.push("other".into());
        assert!(!check(&scope));
        scope.source_spaces.pop();
        scope.owner_id = "other".into();
        assert!(!check(&scope));
    }
}
