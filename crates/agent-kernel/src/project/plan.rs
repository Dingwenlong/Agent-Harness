use super::*;
use crate::project_budget;
use agent_proto::project::{tree_digest, ActionKey, RoundBinding, Side};
use agent_storage::project::Plan;
use std::collections::BTreeMap;

/// Only identities and digests from the file broker, never an arbitrary
/// command, shell, host path or unverified patch. One preview covers one round.
pub struct Preview {
    pub task: TaskKey,
    pub round: u32,
    pub changes: ChangeSet,
    pub suite: Suite,
    pub budget_ref: String,
    pub deadline_ms: i64,
    pub expires_at_ms: i64,
}

pub struct FrozenPlan {
    pub(super) context: Context,
    pub(super) binding: RoundBinding,
    pub(super) id: String,
    pub(super) deadline: i64,
    pub(super) expires: i64,
    pub(super) profile: ExecutionProfile,
    pub(super) actions: Vec<Action>,
    pub(super) suite: Suite,
    pub(super) baseline_tree: Digest,
    pub(super) candidate_tree: Digest,
    pub(super) required_ms: u64,
}

impl FrozenPlan {
    pub(super) fn verify_changes(&self, changes: &ChangeSet) -> Result<()> {
        let trees = freeze_trees(changes)?;
        if self.binding.baseline_digest != trees.baseline
            || self.binding.candidate_digest != trees.candidate
            || self.binding.patch_digest != changes.patch_digest
        {
            return Err(Error::Stale);
        }
        Ok(())
    }

    pub fn binding(&self) -> &RoundBinding {
        &self.binding
    }
    pub fn plan_id(&self) -> &str {
        &self.id
    }
    pub fn actions(&self) -> &[Action] {
        &self.actions
    }
    pub fn required_ms(&self) -> u64 {
        self.required_ms
    }
    pub fn submit_request(&self, operation_key: String) -> Submit {
        Submit {
            plan_ref: self.id.clone(),
            plan_digest: self.binding.plan_digest.clone(),
            expected_task_revision: self.context.task_revision,
            operation_key,
        }
    }
    pub(super) fn key(&self, i: usize) -> ActionKey<'_> {
        let a = &self.actions[i];
        ActionKey {
            task_key: &self.context.key,
            acceptance_revision: self.context.acceptance_revision,
            plan: &self.binding.plan_digest,
            round: self.binding.round,
            side: a.side,
            stage: a.stage,
            unit_id: &a.unit_id,
            attempt_no: a.attempt_no,
        }
    }
    pub(super) fn record(&self, r: &Submit) -> Result<Plan> {
        if !valid_id(&r.operation_key)
            || r.plan_ref != self.id
            || r.plan_digest != self.binding.plan_digest
            || r.expected_task_revision != self.context.task_revision
        {
            return Err(Error::Stale);
        }
        Ok(Plan {
            plan_id: self.id.clone(),
            operation_key: r.operation_key.clone(),
            plan_digest: r.plan_digest.clone(),
            round: self.binding.round,
            expires_at_ms: self.expires,
            required_ms: self.required_ms,
            action_keys: (1..self.actions.len())
                .map(|i| self.key(i).digest())
                .collect::<Result<_>>()?,
        })
    }
    pub(super) fn tree(&self, i: usize) -> &str {
        match self.actions[i].side {
            Side::Baseline => &self.baseline_tree,
            Side::Candidate => &self.candidate_tree,
            Side::Control if self.actions[i].stage == "project.diff" => &self.candidate_tree,
            Side::Control => &self.baseline_tree,
        }
    }
    pub(super) fn cases(&self) -> impl Iterator<Item = &Case> {
        self.suite
            .required_cases
            .iter()
            .chain(&self.suite.optional_cases)
    }
}

struct Trees {
    baseline: Digest,
    candidate: Digest,
    before: Digest,
    after: Digest,
}
fn freeze_trees(c: &ChangeSet) -> Result<Trees> {
    if !valid_id(&c.root_ref)
        || !version(c.capture_generation)
        || !version(c.transform_version)
        || !c.gaps.is_empty()
        || !(1..=10_000).contains(&c.files.len())
        || c.ordered_edits.is_empty()
        || c.ordered_edits.iter().any(|d| !hash(d))
        || [
            &c.selection_digest,
            &c.inventory_digest,
            &c.members_digest,
            &c.read_set_digest,
            &c.write_set_digest,
            &c.patch_digest,
        ]
        .iter()
        .any(|s| !hash(s))
    {
        return Err(Error::Invalid);
    }
    let mut roles = BTreeMap::new();
    let mut originals = Vec::new();
    let mut candidates = Vec::new();
    let mut keys = BTreeSet::new();
    let (mut size0, mut size1) = (0, 0);
    for pair in &c.files {
        let (a, b) = (&pair.original, &pair.candidate);
        if a.path != b.path
            || a.executable != b.executable
            || a.kind != "file"
            || b.kind != a.kind
            || (pair.role != FileRole::Editable && a != b)
            || a.path.contains(['\\', ':'])
            || a.path.chars().any(char::is_control)
            || a.path
                .split('/')
                .any(|s| s.is_empty() || s == "." || s == "..")
            || !keys.insert(a.path.to_lowercase())
            || a.path.split('/').count() > 24
            || a.byte_length.max(b.byte_length) > 4 * 1024 * 1024
        {
            return Err(Error::Denied);
        }
        roles.insert(&a.path, pair.role);
        size0 += a.byte_length;
        size1 += b.byte_length;
        originals.push(a.clone());
        candidates.push(b.clone());
    }
    if size0.max(size1) > 128 * 1024 * 1024 {
        return Err(Error::Budget);
    }
    let before = tree_digest(&originals)?;
    let after = tree_digest(&candidates)?;
    if before == after || after != c.replayed_tree_digest {
        return Err(Error::Stale);
    }
    let exclusions: BTreeSet<_> = c.exclusions.iter().collect();
    let baseline = versioned_digest(
        "baseline",
        &json!({
            "root_ref":c.root_ref,"capture_generation":c.capture_generation,"selection_digest":c.selection_digest,
            "inventory_digest":c.inventory_digest,"members_digest":c.members_digest,"role_map":roles,
            "tree":before,"exclusions":exclusions,"gaps":c.gaps
        }),
    )?;
    let candidate = versioned_digest(
        "candidate",
        &json!({
            "baseline":baseline,"transform_version":c.transform_version,"ordered_edits":c.ordered_edits,
            "read_set_digest":c.read_set_digest,"write_set_digest":c.write_set_digest,
            "tree":after,"patch_digest":c.patch_digest
        }),
    )?;
    Ok(Trees {
        baseline,
        candidate,
        before,
        after,
    })
}

fn validate_suite(s: &Suite, target: &TaskKey) -> Result<()> {
    if s.owner_ref != target.owner_id
        || !version(s.revision)
        || !hash(&s.harness_digest)
        || !valid_id(&s.suite_id)
        || !valid_id(&s.oracle_ref)
        || !valid_id(&s.baseline_policy)
        || !valid_id(&s.visibility)
        || s.required_cases.is_empty()
        || s.required_cases.len() + s.optional_cases.len() > 16
    {
        return Err(Error::Invalid);
    }
    let mut ids = BTreeSet::new();
    for c in s.required_cases.iter().chain(&s.optional_cases) {
        if !ids.insert(&c.case_id)
            || !valid_id(&c.case_id)
            || !hash(&c.input_digest)
            || !hash(&c.expected_baseline)
            || !hash(&c.expected_candidate)
            || !version(c.comparison_revision)
            || !(1..=15_000).contains(&c.timeout_ms)
        {
            return Err(Error::Invalid);
        }
    }
    Ok(())
}

// Kernel creates the only allowed graph. Index 0 is the local authorize
// action, not one of the execution slots that its own receipt grants.
fn graph(s: &Suite, policy: Policy) -> Vec<Action> {
    let action = |side, stage, id: &str, dependencies, reserve_ms, execution_limit_ms| Action {
        side,
        stage,
        unit_id: id.to_owned(),
        attempt_no: 1,
        dependencies,
        policy,
        reserve_ms,
        execution_limit_ms,
    };
    let mut actions = vec![
        Action {
            policy: Policy::Ask,
            ..action(Side::Control, "project.authorize", "round", vec![], 0, 0)
        },
        action(
            Side::Control,
            "dependency.prepare",
            "packages",
            vec![0],
            150_000,
            120_000,
        ),
    ];
    for side in [Side::Baseline, Side::Candidate] {
        let build = actions.len();
        actions.push(action(
            side,
            "project.build",
            "build",
            vec![1],
            210_000,
            180_000,
        ));
        for case in s.required_cases.iter().chain(&s.optional_cases) {
            actions.push(action(
                side,
                "project.case",
                &case.case_id,
                vec![1, build],
                45_000,
                u64::from(case.timeout_ms),
            ));
        }
    }
    // Trusted local diff has no guest. Explicitly reserve a bounded local
    // slice in addition to the contract's engine + cleanup lower bound.
    actions.push(action(
        Side::Control,
        "project.diff",
        "patch",
        (1..actions.len()).collect(),
        1_000,
        1_000,
    ));
    actions
}

pub fn preview(auth: &Authority, p: Preview, now: i64) -> Result<FrozenPlan> {
    let protocol = negotiate(auth, &p.task).map_err(|_| Error::Denied)?;
    let context = auth.context()?;
    if !(1..=3).contains(&p.round)
        || now < 0
        || now >= p.expires_at_ms
        || p.expires_at_ms > p.deadline_ms
        || !version(p.deadline_ms as u64)
        || !valid_id(&p.budget_ref)
        || p.deadline_ms - now > i64::from(auth.profile.limits.root_seconds) * 1000
    {
        return Err(Error::Invalid);
    }
    if !auth.binding.source_refs.iter().any(|source| {
        source.resource_ref == p.changes.root_ref && source.revision == p.changes.capture_generation
    }) {
        return Err(Error::Denied);
    }
    validate_suite(&p.suite, &p.task)?;
    let estimate = project_budget::preview(
        p.suite.required_cases.len() as u32,
        p.suite.optional_cases.len() as u32,
        0,
        ((p.deadline_ms - now) / 1000) as u32,
    )
    .map_err(|_| Error::Budget)?;
    let actions = graph(&p.suite, auth.policy);
    let required_ms = actions.iter().map(|a| a.reserve_ms).sum::<u64>();
    if required_ms > (p.expires_at_ms - now) as u64
        || required_ms != u64::from(estimate.total_seconds) * 1000 + 1000
    {
        return Err(Error::Budget);
    }
    let trees = freeze_trees(&p.changes)?;
    let id = opaque_id()?;
    let (project_binding_digest, profile_digest) = auth.digests()?;
    let suite_digest = versioned_digest("suite", &json!(p.suite))?;
    let plan_digest = versioned_digest(
        "plan",
        &json!({
            "plan_id":id,"protocol":protocol,"round":p.round,
            "project_binding_digest":project_binding_digest,"candidate":trees.candidate,
            "profile_digest":profile_digest,"suite_digest":suite_digest,"allowed_actions":&actions[1..],
            "effect_set":["isolated_compute","read_snapshot"],"max_rounds":1,"budget_ref":p.budget_ref,
            "deadlines":{"root_ms":p.deadline_ms},"expires_at_ms":p.expires_at_ms
        }),
    )?;
    let binding = RoundBinding {
        task_key: p.task,
        acceptance_revision: context.acceptance_revision,
        plan_digest,
        round: p.round,
        patch_digest: p.changes.patch_digest,
        baseline_digest: trees.baseline,
        candidate_digest: trees.candidate,
        profile_digest,
        suite_digest,
    };
    Ok(FrozenPlan {
        context,
        binding,
        id,
        deadline: p.deadline_ms,
        expires: p.expires_at_ms,
        profile: auth.profile.clone(),
        actions,
        suite: p.suite,
        baseline_tree: trees.before,
        candidate_tree: trees.after,
        required_ms,
    })
}
