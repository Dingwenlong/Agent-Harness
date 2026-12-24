//! Stable operation identities: wire objects and SQLite text are never hashed as JSON.
use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub(super) struct Fields(Sha256);
impl Fields {
    pub(super) fn new(domain: &str) -> Self {
        let mut h = Self(Sha256::new());
        h.text(domain);
        h
    }
    pub(super) fn text(&mut self, value: &str) {
        self.0.update((value.len() as u32).to_be_bytes());
        self.0.update(value.as_bytes());
    }
    pub(super) fn number(&mut self, value: u64) {
        self.0.update(value.to_be_bytes());
    }
    pub(super) fn flag(&mut self, value: bool) {
        self.0.update([value as u8]);
    }
    pub(super) fn end(self) -> String {
        format!("{:x}", self.0.finalize())
    }
    pub(super) fn scoped(
        domain: &str,
        a: &ExecutionAuthority,
        owner: &str,
        space: &str,
        key: &str,
        action: &str,
    ) -> Self {
        let mut h = Self::new(domain);
        for part in [a.workspace(), owner, space, a.registration(), action, key] {
            h.text(part);
        }
        h
    }
}

pub fn operation_key(
    a: &ExecutionAuthority,
    owner: &str,
    space: &str,
    op_key: &str,
    action: &str,
    domain: &str,
) -> String {
    Fields::scoped(domain, a, owner, space, op_key, action).end()[..32].to_owned()
}

pub fn submission_key(a: &ExecutionAuthority, owner: &str, space: &str, op_key: &str) -> String {
    operation_key(a, owner, space, op_key, "task.submit", "r1-submit-v1")
}

#[derive(PartialEq, Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct SessionBinding {
    pub space_id: String,
    pub session_id: String,
    pub mode: String,
    pub source_turn_ref: Option<String>,
    pub source_turn_version: Option<u64>,
}

impl SessionBinding {
    pub fn new(space: &str, sid: &str, mode: &str, tail: (i64, i64)) -> Result<Self> {
        if (tail.0 == 0) != (tail.1 == 0) || tail.0 < 0 || tail.1 < 0 {
            return Err(DENIED);
        }
        let source_turn_ref = (tail.0 > 0).then(|| {
            let mut h = Fields::new("r1-tail-turn-v1");
            h.text(space);
            h.text(sid);
            h.number(tail.0 as u64);
            h.end()
        });
        Ok(Self {
            space_id: space.into(),
            session_id: sid.into(),
            mode: mode.into(),
            source_turn_ref,
            source_turn_version: (tail.1 > 0).then_some(tail.1 as u64),
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Summary {
    intent_id: String,
    intent_version: u64,
    session_binding: SessionBinding,
    input_digest: String,
    acceptance_digest: String,
    source_versions: Vec<Value>,
    context_digest: String,
    expected_project_revision: u64,
    expected_policy_revision: u64,
    route_digest: String,
    cost_limit: u64,
    model_limit: u64,
    background_scope: Option<String>,
    background_limit: u64,
}

pub fn request_digest(
    a: &ExecutionAuthority,
    owner: &str,
    space: &str,
    op_key: &str,
    summary: &Value,
) -> Result<String> {
    let v: Summary = serde_json::from_value(summary.clone()).map_err(|_| INVALID)?;
    let b = &v.session_binding;
    if !valid_id(owner)
        || !valid_id(space)
        || !valid_id(op_key)
        || !valid_id(&v.intent_id)
        || v.intent_version != 1
        || !valid_id(&b.session_id)
        || b.space_id != space
        || !matches!(b.mode.as_str(), "new" | "existing")
        || b.source_turn_ref.is_some() != b.source_turn_version.is_some()
        || b.mode == "new" && b.source_turn_ref.is_some()
        || b.source_turn_ref.as_ref().is_some_and(|r| !hex(r, 64))
        || b.source_turn_version == Some(0)
        || !v.source_versions.is_empty()
        || v.cost_limit != 0
        || v.model_limit != 0
        || v.background_scope.is_some()
        || v.background_limit != 0
        || v.expected_project_revision == 0
        || v.expected_policy_revision == 0
        || [
            &v.input_digest,
            &v.acceptance_digest,
            &v.context_digest,
            &v.route_digest,
        ]
        .iter()
        .any(|s| !hex(s, 64))
        || json!(&v) != *summary
    {
        return Err(INVALID);
    }
    let mut h = Fields::scoped("r1-task-request-v1", a, owner, space, op_key, "task.submit");
    h.text(&v.intent_id);
    h.number(v.intent_version);
    h.text(space);
    h.text(&b.session_id);
    h.text(&b.mode);
    h.flag(b.source_turn_ref.is_some());
    if let Some(id) = &b.source_turn_ref {
        h.text(id);
    }
    h.flag(b.source_turn_version.is_some());
    if let Some(n) = b.source_turn_version {
        h.number(n);
    }
    h.text(&v.input_digest);
    h.text(&v.acceptance_digest);
    h.number(0); // No external source versions.
    h.text(&v.context_digest);
    h.number(v.expected_project_revision);
    h.number(v.expected_policy_revision);
    h.text(&v.route_digest);
    h.number(0);
    h.number(0);
    h.flag(false);
    h.number(0);
    Ok(h.end())
}

pub(super) fn summary(
    intent_id: &str,
    binding: &SessionBinding,
    d: &Draft,
    criterion: &str,
    context: &Projection,
) -> Value {
    let mut acceptance = Fields::new("r1-checklist-acceptance-v1");
    acceptance.text(criterion);
    acceptance.text(&context.required);
    acceptance.text("human");
    let mut route = Fields::new("r1-checklist-route-v1");
    for v in [
        "work",
        "checklist",
        "auto",
        "tool",
        "off",
        "local_only",
        "device",
        "file",
    ] {
        route.text(v)
    }
    route.flag(false);
    route.number(0);
    json!(Summary {
        intent_id: intent_id.into(),
        intent_version: 1,
        session_binding: binding.clone(),
        input_digest: sha256(d.goal.as_bytes()),
        acceptance_digest: acceptance.end(),
        source_versions: vec![],
        context_digest: context.digest.clone(),
        expected_project_revision: d.revision as u64,
        expected_policy_revision: context.policy as u64,
        route_digest: route.end(),
        cost_limit: 0,
        model_limit: 0,
        background_scope: None,
        background_limit: 0,
    })
}
