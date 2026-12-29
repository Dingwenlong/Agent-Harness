//! Local-only CTSK 11 decisions share the native FIFO with Bot operations.
//! They never share a target, field manifest or model approval.
use super::*;
use agent_proto::local_tasks::hex;
use agent_storage::local_tasks::authority::ExecutionAuthority;
#[cfg(test)]
mod tests;

pub(super) const FIELDS: &[(&str, &str)] = &[
    ("caller", "registration"),
    ("beneficiary", "subject"),
    ("action", "local_decision"),
    ("learning.domain", "bound_scope"),
    ("project", "scope"),
    ("learning.target", "stable_id"),
    ("learning.revisions", "expected_and_new"),
    ("learning.previous", "old_content"),
    ("learning.content", "new_content"),
    ("learning.usage", "use"),
    ("learning.sources", "count"),
    ("learning.proof", "verified_group"),
    ("learning.policy", "revision"),
    ("destination", "workspace"),
    ("outbound", "none"),
    ("billing", "none"),
    ("cost_limit", "zero"),
    ("call_limit", "zero"),
    ("consequence", "local_write"),
    ("confirmation_until", "utc_ms"),
];

pub(super) fn target(action: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match action {
        "memory.correct" => ("memory.correct", "LocalMemory", "learning.save"),
        "memory.revoke" => ("memory.revoke", "LocalMemory", "learning.stop"),
        "learning.propose" => ("learning.propose", "LearningCredit", "learning.attribute"),
        "learning.withdraw" => ("learning.withdraw", "LearningCredit", "learning.stop"),
        _ => return None,
    })
}

pub(super) fn binding(kind: &str, key: &str, data: &Value) -> String {
    agent_proto::digest(&("learning.disclosure.v1", kind, key, data))
}

fn positive(v: &Value) -> bool {
    v.as_i64().is_some_and(|n| n > 0)
}
fn identifier(v: &Value, n: usize) -> bool {
    v.as_str().is_some_and(|s| hex(s, n))
}
fn text(v: &Value) -> Result<Text> {
    if v.is_null() {
        word("none")
    } else if v.as_str().is_some_and(|s| !s.trim().is_empty()) {
        Ok(bot::original(v)?.into())
    } else {
        Err(DENIED)
    }
}

pub(super) fn freeze(
    a: &ExecutionAuthority,
    space: Option<&str>,
    action: &str,
    key: &str,
    digest: &str,
    d: &Value,
    expires: i64,
) -> Result<Disclosure> {
    a.check()?;
    let (action, kind, effect) = target(action).ok_or(DENIED)?;
    let closing = matches!(action, "memory.revoke" | "learning.withdraw");
    let propose = action == "learning.propose";
    let memory = kind == "LocalMemory";
    let owner_scope = d["space"].as_str().ok_or(DENIED)?;
    let project = &d["project"];
    let expected = d["expected"]
        .as_i64()
        .filter(|&i| i >= 0 && i < i64::MAX)
        .ok_or(DENIED)?;
    let policy = d["policy"].as_u64().filter(|&n| n > 0).ok_or(DENIED)?;
    let expires_at = u64::try_from(expires)
        .map_err(|_| DENIED)?
        .min(a.expires_at());
    let current = now()?;
    let domain = d["domain"].as_str().ok_or(DENIED)?;
    let source = !d["source"].is_null();
    let proof = &d["proof"];
    if !hex(key, 32)
        || !hex(digest, 64)
        || !identifier(&d["target"], 64)
        || !identifier(&d["seal"], 64)
        || expires_at <= current
        || expires_at - current > MAX_AGE
        || !hex(owner_scope, 32)
        || project["space"] != owner_scope
        || !project["name"].is_string()
        || d["network"] != false
        || d["fee"] != 0
        || d["action"] != action
        || d["kind"] != if memory { "memory" } else { "attribution" }
        || d["revision"] != expected + 1
        || d["sources"] != i64::from(source || propose)
        || (closing
            && (expected == 0
                || d["content"] != "withdrawn"
                || d.get("session_generation") != Some(&Value::Null)
                || d.get("bot_label") != Some(&Value::Null)))
        || (closing || expected == 0) != d["previous"].is_null()
        || !d["content"].is_string()
        || (source
            && (action != "memory.correct"
                || !identifier(&d["source"], 64)
                || !positive(&d["source_rev"])
                || !identifier(&d["source_digest"], 64)))
        || (!source && (!d["source_rev"].is_null() || !d["source_digest"].is_null()))
        || (!propose && proof != &json!({}))
        || (propose
            && (proof["target"] != d["target"]
                || proof["title"] != d["content"]
                || proof["expected"] != expected
                || !positive(&proof["count"])
                || !identifier(&proof["root"], 32)
                || !identifier(&proof["evidence"], 64)
                || !identifier(&proof["group"], 64)))
        || (domain == "personal") != space.is_none()
        || space.is_some_and(|s| s != owner_scope)
        || (domain != "bot"
            && ["bot_id", "bot_label", "binding_rev", "version"]
                .iter()
                .any(|k| !d[*k].is_null()))
        || (domain != "session" && (!d["session"].is_null() || !d["session_generation"].is_null()))
        || d.as_object().ok_or(DENIED)?.keys().any(|k| {
            !matches!(
                k.as_str(),
                "action"
                    | "domain"
                    | "space"
                    | "project"
                    | "bot_id"
                    | "bot_label"
                    | "session"
                    | "session_generation"
                    | "binding_rev"
                    | "version"
                    | "expected"
                    | "revision"
                    | "target"
                    | "kind"
                    | "previous"
                    | "content"
                    | "usage"
                    | "sources"
                    | "proof"
                    | "policy"
                    | "source"
                    | "source_rev"
                    | "source_digest"
                    | "seal"
                    | "network"
                    | "fee"
            )
        })
    {
        return Err(DENIED);
    }
    let scope = match domain {
        "personal" if memory => word("learning.personal")?,
        "project" => word("learning.project")?,
        "session"
            if identifier(&d["session"], 32)
                && (closing || d["session_generation"].is_u64())
                && (!propose || proof["session"] == d["session"]) =>
        {
            word("learning.session")?.join(bot::fields(d, &["session", "session_generation"])?)
        }
        "bot"
            if identifier(&d["bot_id"], 32)
                && positive(&d["binding_rev"])
                && positive(&d["version"])
                && (closing || d["bot_label"].is_string()) =>
        {
            word("learning.bot")?.join(bot::fields(
                d,
                &["bot_label", "bot_id", "version", "binding_rev"],
            )?)
        }
        _ => return Err(DENIED),
    };
    let use_policy = match d["usage"].as_str() {
        Some("note") if closing => word("none")?,
        Some("note") => word("learning.note")?,
        Some("detail") if source && matches!(domain, "project" | "session") => {
            word("learning.detail")?
        }
        _ => return Err(DENIED),
    };
    let evidence = if propose {
        bot::original(proof)?.into()
    } else {
        bot::fields(d, &["source", "source_rev", "source_digest"])?
    };
    let values = [
        words("bot.caller", &[a.registration()])?,
        word("bot.personal")?,
        word(action)?,
        scope,
        format!("{} · {owner_scope}", bot::original(&project["name"])?).into(),
        text(&d["target"])?,
        format!("{expected} → {}", expected + 1).into(),
        text(&d["previous"])?,
        if closing {
            word("none")?
        } else {
            text(&d["content"])?
        },
        use_policy,
        d["sources"].to_string().into(),
        evidence,
        policy.to_string().into(),
        words("bot.destination", &[a.workspace()])?,
        word("none")?,
        word("free")?,
        "0".into(),
        word("calls")?,
        word(effect)?,
        utc(expires_at)?.into(),
    ];
    let request = Request {
        action,
        target: kind,
        project: space.map(str::to_owned),
        policy,
        control: Some(expected as u64),
        instance_epoch: a.instance_epoch().into(),
        connection_id: a.connection_id().into(),
        registration_or_application: a.registration().into(),
        subject_ref: a.client_id(),
        workspace_ref: a.workspace().into(),
        operation_digest: digest.into(),
        auth_epoch: 1,
        target_digest: binding(kind, key, d),
        input_digest: agent_proto::digest(d),
    };
    bot::freeze_rows(request, FIELDS, values, expires_at, "learning.value.v1")
}
