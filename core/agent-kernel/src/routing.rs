use agent_proto::*;
use std::collections::{BTreeMap, BTreeSet};

/// Current daemon-owned authorization. It is not read from the model or task snapshot.
#[derive(Clone)]
pub struct Authority {
    pub identity: ActiveIdentity,
    pub scope: DataScope,
    pub grants: Vec<(InferenceGrant, String)>,
}

impl Authority {
    pub fn check(&self, spec: &ReviewSpec, purpose: Purpose, target: &ModelTarget) -> Result<()> {
        let r = &target.route;
        let id = &self.identity;
        let scope = &spec.scope;
        if self.scope != *scope
            || r.owner_id != spec.key.owner_id
            || id.owner_id != r.owner_id
            || id.mode != r.mode
            || id.session_epoch != r.session_epoch
            || id.config_revision != r.config_revision
            || id.session_epoch == 0
            || id.config_revision == 0
            || !r.supported_combination()
            || r.endpoint_id.trim().is_empty()
            || target.model.trim().is_empty()
            || target.limit.tokens == 0
            || (scope.privacy_mode == PrivacyMode::LocalOnly
                && r.backend != ModelBackend::LocalModel)
        {
            return Err(Error::Denied);
        }
        if !self.grants.iter().any(|(g, model)| {
            model == &target.model
                && g.purpose == purpose
                && g.owner_id == r.owner_id
                && g.source_spaces == scope.source_spaces
                && g.backend == r.backend
                && g.endpoint_id == r.endpoint_id
                && g.provider == r.provider
                && g.auth_method == r.auth_method
                && g.billing_source == r.billing_source
                && g.config_revision == r.config_revision
        }) {
            return Err(Error::Denied);
        }
        Ok(())
    }

    pub fn validate(&self, spec: &ReviewSpec) -> Result<()> {
        let scope = &spec.scope;
        let spaces = &scope.source_spaces;
        let keys = [&spec.key, &spec.root];
        let mut ids = BTreeSet::new();
        if keys.iter().any(|k| k.owner_id!=scope.owner_id || k.space_id.is_empty() || k.task_id.is_empty())
            || spec.goal.trim().is_empty() || spec.acceptance_revision==0 || spec.policy.revision==0
            || !spaces.contains(&spec.key.space_id) || !spaces.windows(2).all(|p|p[0]<p[1])
            || spaces.iter().any(|s|!scope.source_refs.iter().any(|r|r.space_id==*s))
            || scope.source_refs.iter().any(|r|!spaces.contains(&r.space_id) || r.resource_ref.is_empty() ||
                r.revision==0 || r.policy_revision==0)
            || !spec.criteria.iter().any(|c|c.required)
            || spec.criteria.iter().any(|c|c.criterion_id.trim().is_empty() || !ids.insert(&c.criterion_id)
                || matches!(&c.rule,Rule::RequiredCases{expected} if expected.is_empty() || expected.keys().any(String::is_empty))) {
            return Err(Error::Invalid);
        }
        for p in [
            Purpose::SpaceReasoning,
            Purpose::SubExecution,
            Purpose::TaskTesting,
            Purpose::TaskReview,
            Purpose::CriticalDecision,
            Purpose::TaskRepair,
        ] {
            self.check(spec, p, spec.policy.stages.get(&p).ok_or(Error::Denied)?)?;
        }
        if let Some(t) = &spec.policy.escalated_repair {
            self.check(spec, Purpose::TaskRepair, t)?;
        }
        Ok(())
    }
}

pub fn route(job: &ReviewLoop, auth: &Authority) -> Result<(Purpose, ModelTarget)> {
    let p = match job.stage {
        Stage::Planning => Purpose::SpaceReasoning,
        Stage::Executing => Purpose::SubExecution,
        Stage::Testing => Purpose::TaskTesting,
        Stage::Reviewing => Purpose::TaskReview,
        Stage::Repairing => Purpose::TaskRepair,
        Stage::Deciding => Purpose::CriticalDecision,
        Stage::WaitingHuman | Stage::Stopped => return Err(Error::Stale),
    };
    let policy = &job.spec.policy;
    let target = if job.escalated && p == Purpose::TaskRepair {
        policy.escalated_repair.as_ref()
    } else {
        policy.stages.get(&p)
    }
    .ok_or(Error::Denied)?;
    auth.check(&job.spec, p, target)?;
    Ok((p, target.clone()))
}

pub fn reserve(
    b: &mut TaskBudget,
    task: &TaskKey,
    ticket: &Ticket,
    now: Millis,
    review: &ModelTarget,
) -> Result<()> {
    if b.attempts.contains_key(&ticket.attempt_id) {
        return Err(Error::Stale);
    }
    let extra = usize::from(ticket.purpose != Purpose::TaskReview);
    if now >= b.deadline_ms || b.attempts.len() + 1 + extra > b.max_model_attempts as usize {
        return Err(Error::Budget);
    }
    let mut tokens = 0_u128;
    let mut cost = BTreeMap::<BillingSource, u128>::new();
    let mut add = |source, usage: Usage| {
        tokens += usage.tokens as u128;
        *cost.entry(source).or_default() += usage.cost_micros as u128;
    };
    for c in b.attempts.values() {
        add(c.source, c.actual.unwrap_or(c.reserved));
    }
    let source = ticket.model.route.billing_source;
    add(source, ticket.model.limit);
    if extra > 0 {
        add(review.route.billing_source, review.limit);
    }
    if tokens > b.max_total_tokens as u128
        || cost
            .iter()
            .any(|(s, n)| *n > b.cost_limits.get(s).copied().unwrap_or(0) as u128)
    {
        return Err(Error::Budget);
    }
    b.attempts.insert(
        ticket.attempt_id.clone(),
        Charge {
            task: task.clone(),
            request_id: ticket.request_id.clone(),
            purpose: ticket.purpose,
            round: ticket.round,
            model: ticket.model.model.clone(),
            source,
            reserved: ticket.model.limit,
            actual: None,
        },
    );
    Ok(())
}

/// An unknown charge retains the full reservation. Repeated receipts must match.
pub fn settle(b: &mut TaskBudget, id: &str, usage: Usage) -> Result<()> {
    let c = b.attempts.get_mut(id).ok_or(Error::Stale)?;
    if c.actual.is_some_and(|u| u != usage) {
        return Err(Error::Stale);
    }
    c.actual = Some(usage);
    if usage.tokens > c.reserved.tokens || usage.cost_micros > c.reserved.cost_micros {
        return Err(Error::Budget);
    }
    Ok(())
}
