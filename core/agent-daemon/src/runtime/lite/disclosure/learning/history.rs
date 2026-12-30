//! History corrections change a reference, never a message or its permissions.
//! Both anchors and their complete texts must survive the native disclosure.
use super::*;

pub(in crate::runtime::lite::disclosure) const HISTORY_FIELDS: &[(&str, &str)] = &[
    ("caller", "registration"),
    ("beneficiary", "subject"),
    ("action", "local_decision"),
    ("project", "scope"),
    ("history.audience", "residence_purpose_recipient"),
    ("history.original", "anchor_and_use"),
    ("history.old_text", "original_text"),
    ("history.old_id", "stable_id"),
    ("history.prior", "prior_replacement"),
    ("history.replacement", "anchor_and_use"),
    ("history.new_text", "replacement_text"),
    ("history.new_id", "stable_id"),
    ("history.source_rev", "source_revision"),
    ("learning.revisions", "expected_and_new"),
    ("learning.policy", "revision"),
    ("destination", "workspace"),
    ("outbound", "none"),
    ("billing", "none"),
    ("cost_limit", "zero"),
    ("call_limit", "zero"),
    ("consequence", "reference_only"),
    ("confirmation_until", "utc_ms"),
];

fn exact(v: &Value, keys: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k)))
}

fn message<'a>(
    raw: &'a Value,
    body: &Value,
    scope: &Value,
    local: bool,
) -> Result<(&'a str, Text, Text)> {
    // The task host resolves these CTSK 11 tuples, never the renderer.
    let (session, position, version, role, hash, task, epoch): (
        &str,
        i64,
        i64,
        &str,
        &str,
        Option<&str>,
        i64,
    ) = serde_json::from_str(raw.as_str().ok_or(DENIED)?).map_err(|_| DENIED)?;
    let original = body.as_str().ok_or(DENIED)?;
    if !hex(session, 32)
        || position < 1
        || version < 1
        || epoch < 1
        || original.trim().is_empty()
        || original.contains('\0')
        || original.encode_utf16().count() > 4096
        || agent_proto::sha256(original.as_bytes()) != hash
    {
        return Err(DENIED);
    }
    let role = match role {
        "goal" => word("history.user")?,
        "response" if !local => word("history.assistant")?,
        _ => return Err(DENIED),
    };
    let permitted = match scope.as_str() {
        Some("session") => word("learning.session")?,
        Some("project") if !local => word("learning.project")?,
        _ => return Err(DENIED),
    };
    let binding = match task {
        Some(id) if hex(id, 32) => words("history.task", &[id, &epoch.to_string()])?,
        None if local && epoch == version => word("history.unbound")?,
        _ => return Err(DENIED),
    };
    let address = words(
        "history.location",
        &[session, &position.to_string(), &version.to_string()],
    )?
    .join(role)
    .join(permitted)
    .join(binding);
    Ok((session, address, bot::original(body)?.into()))
}

pub(super) fn freeze(
    request: Request,
    d: &Value,
    effect: &str,
    expires_at: u64,
) -> Result<Disclosure> {
    let p = &d["proof"];
    let project = &d["project"];
    let prior = &p["prior"];
    let expected = request.control.ok_or(DENIED)?;
    let source_rev = p["source_rev"].as_i64().filter(|n| *n >= 0).ok_or(DENIED)?;
    let withdraw = request.action == "history.withdraw";
    if !exact(
        d,
        &[
            "action", "kind", "domain", "space", "project", "target", "source", "expected",
            "revision", "policy", "network", "fee", "sources", "seal", "previous", "content",
            "proof",
        ],
    ) || !exact(
        p,
        &[
            "original",
            "replacement",
            "recipient",
            "residence",
            "purpose",
            "old_scope",
            "new_scope",
            "source_rev",
            "prior",
        ],
    ) || !exact(project, &["space", "name", "gate"])
        || !matches!(project["gate"].as_array().map(Vec::as_slice),
            Some([enabled, generation]) if enabled.is_boolean() && positive(generation))
        || d["kind"] != "history"
        || d["domain"] != "project"
        || d["sources"] != 2
        || !identifier(&d["source"], 64)
        || d["source"] == d["target"]
        || p["original"] == p["replacement"]
        || (!prior.is_null() && (expected == 0 || !identifier(prior, 64) || prior == &d["target"]))
        || withdraw != (prior == &d["source"])
        || (!withdraw && source_rev != 0)
    {
        return Err(DENIED);
    }
    let recipient = p["recipient"].as_str().ok_or(DENIED)?;
    let (local, audience) = match (p["residence"].as_str(), p["purpose"].as_str()) {
        (Some("local_only"), Some("lookup")) if recipient.is_empty() => {
            (true, word("history.local")?)
        }
        (Some("sync_to_platform"), Some("reference")) if hex(recipient, 64) => {
            (false, words("history.cloud", &[recipient])?)
        }
        _ => return Err(DENIED),
    };
    let (old_session, old_address, original) =
        message(&p["original"], &d["previous"], &p["old_scope"], local)?;
    let (new_session, new_address, replacement) =
        message(&p["replacement"], &d["content"], &p["new_scope"], local)?;
    if old_session != new_session && (p["old_scope"] != "project" || p["new_scope"] != "project") {
        return Err(DENIED);
    }
    let previous = if prior.is_null() && expected > 0 {
        word("history.withdrawn")?
    } else {
        text(prior)?
    };
    let values = [
        words("bot.caller", &[&request.registration_or_application])?,
        word("bot.personal")?,
        word(request.action)?,
        format!(
            "{} · {}",
            bot::original(&project["name"])?,
            request.project.as_deref().ok_or(DENIED)?
        )
        .into(),
        audience,
        old_address,
        original,
        text(&d["target"])?,
        previous,
        new_address,
        replacement,
        text(&d["source"])?,
        source_rev.to_string().into(),
        format!("{expected} → {}", expected + 1).into(),
        request.policy.to_string().into(),
        words("bot.destination", &[&request.workspace_ref])?,
        word("none")?,
        word("free")?,
        "0".into(),
        word("calls")?,
        word(effect)?,
        utc(expires_at)?.into(),
    ];
    bot::freeze_rows(
        request,
        HISTORY_FIELDS,
        values,
        expires_at,
        "history.correction.value.v1",
    )
}
