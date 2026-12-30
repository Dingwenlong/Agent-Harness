//! Local-only CTSK 11 decisions share the native FIFO with Bot operations.
//! They never share a target, field manifest or model approval.
use super::*;
use agent_proto::local_tasks::hex;
use agent_storage::local_tasks::authority::ExecutionAuthority;
mod history;
pub(super) use history::HISTORY_FIELDS;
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
        "history.correct" => ("history.correct", "HistoryCorrection", "history.replace"),
        "history.withdraw" => ("history.withdraw", "HistoryCorrection", "history.stop"),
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
    let draft = matches!(d["kind"].as_str(), Some("new_member" | "routine" | "role"));
    let method = d["kind"] == "method";
    let propose = action == "learning.propose" && !draft && !method;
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
        || d["revision"] != expected + 1
        || (domain == "personal") != space.is_none()
        || space.is_some_and(|s| s != owner_scope)
    {
        return Err(DENIED);
    }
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
    if kind == "HistoryCorrection" {
        return history::freeze(request, d, effect, expires_at);
    }
    let source = !d["source"].is_null();
    let proof = &d["proof"];
    let workflow = method && proof["workflow"] == true;
    let (caption, effect) = if draft {
        if memory
            || domain != "project"
            || d["usage"] != "note"
            || source != (!closing && d["kind"] != "role")
        {
            return Err(DENIED);
        }
        let title = match d["kind"].as_str() {
            Some("role") => "draft.role",
            Some("routine") => "draft.routine",
            _ => "draft.member",
        };
        if closing {
            ("draft.withdraw", "draft.stopped")
        } else {
            (title, "draft.saved")
        }
    } else if workflow {
        if memory
            || domain != "project"
            || source
            || proof["target"] != d["target"]
            || proof["step"] != "checklist"
            || proof["verdict"] != d["usage"]
            || !matches!(
                proof["reason"].as_str(),
                Some("order" | "coverage" | "duplicates")
            )
            || (!closing && d["content"] != proof["reason"])
            || !["task", "slug"].iter().all(|k| identifier(&proof[*k], 32))
            || !["event", "evidence", "digest", "method_id", "policy"]
                .iter()
                .all(|k| identifier(&proof[*k], 64))
            || !positive(&proof["version"])
            || !positive(&proof["seq"])
            || !proof["name"].is_string()
            || !proof["title"].is_string()
            || !["before", "after", "baseline"].iter().all(|k| {
                matches!(
                    proof[*k].as_str(),
                    Some("active" | "downranked" | "quarantined")
                )
            })
            || proof["failures"].as_u64().is_none()
            || proof["quality_revision"].as_u64().is_none()
            || !proof["changed"].is_boolean()
            || !proof["promotion"].is_null()
        {
            return Err(DENIED);
        }
        if closing {
            ("workflow.undo", "workflow.recompute")
        } else {
            ("workflow.judge", "workflow.effect")
        }
    } else if method {
        let m = &proof["method"];
        let recipient = &proof["recipient"];
        if memory
            || closing
            || expected != 0
            || domain != "project"
            || source
            || proof["target"] != d["target"]
            || proof["usage"] != d["usage"]
            || proof["title"] != d["content"]
            || !identifier(&proof["content_digest"], 64)
            || !identifier(&m["digest"], 64)
            || if m["kind"] == "skill" && d["usage"] == "shared" {
                !identifier(&proof["promotion"], 64) || proof["quality_revision"].as_u64().is_none()
            } else {
                !proof["promotion"].is_null()
            }
            || !match m["kind"].as_str() {
                Some("directory") => identifier(&m["id"], 64) && m["version"].is_string(),
                Some("skill") => identifier(&m["id"], 32) && positive(&m["version"]),
                _ => false,
            }
            || if d["usage"] == "disable" {
                !recipient.is_null()
            } else {
                !identifier(&recipient["bot_id"], 32) || !recipient["label"].is_string()
            }
        {
            return Err(DENIED);
        }
        ("method.scope", "method.effect")
    } else {
        (action, effect)
    };
    if (!method && !draft && d["kind"] != if memory { "memory" } else { "attribution" })
        || d["sources"] != i64::from(source || propose || workflow)
        || (closing
            && (expected == 0
                || d["content"] != "withdrawn"
                || d.get("session_generation") != Some(&Value::Null)
                || d.get("bot_label") != Some(&Value::Null)))
        || (closing || expected == 0) != d["previous"].is_null()
        || !d["content"].is_string()
        || (action == "memory.correct"
            && !d["content"]
                .as_str()
                .is_some_and(agent_proto::local_tasks::memory_body))
        || (source
            && ((!draft && action != "memory.correct")
                || !identifier(&d["source"], 64)
                || !positive(&d["source_rev"])
                || !identifier(&d["source_digest"], 64)))
        || (!source && (!d["source_rev"].is_null() || !d["source_digest"].is_null()))
        || (!propose && !method && proof != &json!({}))
        || (propose
            && (proof["target"] != d["target"]
                || proof["title"] != d["content"]
                || proof["expected"] != expected
                || !positive(&proof["count"])
                || !identifier(&proof["root"], 32)
                || !identifier(&proof["evidence"], 64)
                || !identifier(&proof["group"], 64)))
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
        Some("failure") if workflow => word("workflow.failure")?,
        Some("veto") if workflow => word("workflow.veto")?,
        _ if workflow => return Err(DENIED),
        Some("private") if method => word("method.private")?,
        Some("shared") if method && proof["method"]["kind"] == "skill" => word("workflow.share")?,
        Some("shared") if method => word("method.shared")?,
        Some("remove") if method => word("method.remove")?,
        Some("disable") if method => word("method.disable")?,
        _ if method => return Err(DENIED),
        Some("note") if closing => word("none")?,
        Some("note") => word("learning.note")?,
        Some("detail") if source && matches!(domain, "project" | "session") => {
            word("learning.detail")?
        }
        _ => return Err(DENIED),
    };
    let evidence = if propose || method {
        bot::original(proof)?.into()
    } else {
        bot::fields(d, &["source", "source_rev", "source_digest"])?
    };
    let values = [
        words("bot.caller", &[a.registration()])?,
        word("bot.personal")?,
        word(caption)?,
        scope,
        format!("{} · {owner_scope}", bot::original(&project["name"])?).into(),
        text(&d["target"])?,
        format!("{expected} → {}", expected + 1).into(),
        text(&d["previous"])?,
        if closing {
            word("none")?
        } else if workflow {
            word(match proof["reason"].as_str() {
                Some("duplicates") => "workflow.duplicates",
                Some("coverage") => "workflow.coverage",
                _ => "workflow.order",
            })?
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
    bot::freeze_rows(request, FIELDS, values, expires_at, "learning.value.v1")
}
