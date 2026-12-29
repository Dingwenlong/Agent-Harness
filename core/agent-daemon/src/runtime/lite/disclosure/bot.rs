//! Only a prepared Store intent may request a presentation. This is not a
//! command on the Lite client protocol. Changes may describe a future model
//! configuration, but cannot approve an outbound model request.
use super::*;
use agent_storage::local_tasks::{authority::ExecutionAuthority, store::bots::Intent};

pub(super) const FIELDS: &[(&str, &str)] = &[
    ("caller", "registration"),
    ("beneficiary", "subject"),
    ("action", "member_action"),
    ("bot.target", "member"),
    ("project", "scope"),
    ("bot.impact", "project_set"),
    ("bot.versions", "revision_delta"),
    ("bot.changes", "originals"),
    ("bot.rules", "dependencies"),
    ("bot.limits", "constraints"),
    ("destination", "workspace"),
    ("outbound", "route"),
    ("billing", "meter"),
    ("cost_limit", "budget"),
    ("call_limit", "calls"),
    ("consequence", "effect"),
    ("confirmation_until", "utc_ms"),
];

const ACTIONS: &[(&str, &str, &str)] = &[
    ("bot.create", "BotProfile", "bot.noGrant"),
    ("bot.revision.save", "BotRevision", "bot.noGrant"),
    ("bot.revision.publish", "BotRevision", "bot.published"),
    ("bot.pause", "BotProfile", "bot.stop"),
    ("bot.resume", "BotProfile", "bot.resumeEffect"),
    ("bot.archive", "BotProfile", "bot.stop"),
    ("bot.restore", "BotProfile", "bot.resumeEffect"),
    ("bot.trial", "BotBinding", "bot.tried"),
    ("bot.binding.enable", "BotBinding", "bot.enabled"),
    ("bot.binding.pause", "BotBinding", "bot.stop"),
    ("bot.binding.resume", "BotBinding", "bot.resumeEffect"),
    ("bot.binding.revoke", "BotBinding", "bot.stop"),
    ("assignment.request", "TaskIntent", "bot.delegated"),
];

pub(super) fn target(action: &str) -> Option<(&'static str, &'static str, &'static str)> {
    ACTIONS.iter().find(|item| item.0 == action).copied()
}

pub(super) fn original(value: &Value) -> Result<String> {
    // JSON quotes control characters; never let original text fake a heading.
    let raw = serde_json::to_string(value).map_err(|_| DENIED)?;
    if raw.chars().any(|c| matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')) {
        return Err(DENIED)
    }
    Ok(raw)
}

pub(super) fn fields(data: &Value, names: &[&str]) -> Result<Text> {
    let mut parts = vec![];
    for &key in names {
        if let Some(value) = data.get(key).filter(|v| !v.is_null()) {
            parts.push(format!("{key} = {}", original(value)?));
        }
    }
    if parts.is_empty() {
        word("none")
    } else {
        Ok(parts.join(" · ").into())
    }
}

// Missing routing evidence is not a local route. The maintenance actions can
// still tighten a binding without resolving an obsolete execution config.
fn check_route(action: &str, data: &Value) -> Result<()> {
    let assignment = action == "assignment.request";
    let config = if assignment {
        &data["member"]["config"]
    } else {
        &data["config"]
    };
    let required = assignment
        || matches!(
            action,
            "bot.trial" | "bot.revision.publish" | "bot.binding.enable" | "bot.binding.resume"
        );
    if !required && config.is_null() {
        return Ok(());
    }
    let boundary = &config["boundary"];
    if config["route"] != json!({"channel":"local","meter":"local"})
        || config["actions"] != json!(["checklist"])
        || config["budget"] != json!({"max_calls":1,"fee":0})
        || boundary["network"] != false
        || boundary["writes"] != false
        || boundary["location"] != "local"
        || boundary["action"] != "checklist"
        || boundary["calls"] != 1
        || boundary["fee"] != 0
    {
        return Err(DENIED);
    }
    Ok(())
}

fn details(a: &ExecutionAuthority, space: Option<&str>, p: &Intent) -> Result<Disclosure> {
    a.check()?;
    if learning::target(&p.action).is_some() {
        return learning::freeze(
            a,
            space,
            &p.action,
            &p.key,
            &p.request_digest,
            &p.disclosure,
            p.expires_ms,
        );
    }
    let (action, kind, effect) = target(&p.action).ok_or(DENIED)?;
    let data = &p.disclosure;
    let request = &data["request"];
    let assignment = action == "assignment.request";
    let settings = bot_model::settings(action, data)?;
    if settings.is_none() {
        check_route(action, data)?;
    }
    let (id, label) = if assignment {
        if data["action"] != action
            || data["max_attempts"] != 1
            || data["fee"] != 0
            || data["network"] != false
            || data["acceptance"] != "human"
            || data["space"].as_str() != space
            || !data["input"].is_string()
        {
            return Err(DENIED);
        }
        (&data["bot_id"], &data["label"])
    } else {
        let boundary = &data["boundary"];
        if request["action"] != action
            || (settings.is_none()
                && (boundary["network"] != false
                    || boundary["writes"] != false
                    || boundary["location"] != "local"
                    || boundary["action"] != "checklist"
                    || boundary["fee"] != 0
                    || boundary["calls"] != 1))
        {
            return Err(DENIED);
        }
        if action == "bot.create" {
            (&data["new_bot"], &request["label"])
        } else {
            (&data["profile"]["bot_id"], &data["profile"]["label"])
        }
    };
    let id = id.as_str().ok_or(DENIED)?;
    if !agent_proto::local_tasks::hex(id, 32) || !label.is_string() {
        return Err(DENIED);
    }
    let project = &data["project"];
    let scope = match space {
        Some(s) if project["space"] == s && project["name"].is_string() => {
            format!("{} · {s}", original(&project["name"])?).into()
        }
        None if !assignment && !action.starts_with("bot.binding.") && action != "bot.trial" => {
            words("bot.destination", &[a.workspace()])?
        }
        _ => return Err(DENIED),
    };
    let impact = if let Some(all) = data["affected"].as_array() {
        let mut projects = Vec::new();
        for row in all {
            let project = &row["project"];
            if !project["name"].is_string() || !project["space"].is_string() {
                return Err(DENIED);
            }
            projects.push(format!(
                "{} · {} · {}",
                original(&project["name"])?,
                project["space"].as_str().ok_or(DENIED)?,
                row["binding"]["control_epoch"].as_u64().ok_or(DENIED)?
            ));
        }
        if projects.is_empty() {
            word("none")?
        } else {
            Text::from(projects.join(" / "))
        }
    } else {
        if kind == "BotProfile" && action != "bot.create" {
            return Err(DENIED);
        }
        fields(data, &["project"])?
    };
    let expires_at = u64::try_from(p.expires_ms)
        .map_err(|_| DENIED)?
        .min(a.expires_at());
    let now = now()?;
    if expires_at <= now || expires_at - now > MAX_AGE {
        return Err(DENIED);
    }
    let (rules, limits, billing, cost, calls) = if let Some(s) = settings {
        (s.rules, s.limits, s.billing, s.cost, s.calls)
    } else {
        (
            fields(
                data,
                &[
                    "config", "role", "revision", "member", "methods", "sources", "route", "policy",
                ],
            )?,
            word("bot.local")?,
            word("free")?,
            "0".into(),
            word(if assignment || action == "bot.trial" {
                "bot.budget"
            } else {
                "calls"
            })?,
        )
    };
    let values = [
        words("bot.caller", &[a.registration()])?,
        word("bot.personal")?,
        word(action)?,
        format!("{} · {id} · {kind}", original(label)?).into(),
        scope,
        impact,
        fields(
            data,
            &[
                "profile",
                "expected",
                "version",
                "draft",
                "draft_id",
                "binding",
                "change_rev",
                "next_status",
                "project_revision",
                "generation",
            ],
        )?,
        fields(
            data,
            &["request", "trial_id", "session", "input", "criterion"],
        )?,
        rules,
        limits,
        words("bot.destination", &[a.workspace()])?,
        word("none")?,
        billing,
        cost,
        calls,
        word(effect)?,
        utc(expires_at)?.into(),
    ];
    // Include the origin project of the verified trial for workspace publication.
    if action == "bot.revision.publish" && !project["name"].is_string() {
        return Err(DENIED);
    }
    let request = Request {
        action,
        target: kind,
        project: space.map(str::to_owned),
        policy: data["config"]["policy_revision"]
            .as_u64()
            .or_else(|| data["project_revision"].as_u64())
            .unwrap_or(0),
        control: data["member"]["binding_epoch"].as_u64().or_else(|| {
            data["binding"]["control_epoch"]
                .as_u64()
                .or_else(|| data["profile"]["control_epoch"].as_u64())
        }),
        instance_epoch: a.instance_epoch().into(),
        connection_id: a.connection_id().into(),
        registration_or_application: a.registration().into(),
        subject_ref: a.client_id(),
        workspace_ref: a.workspace().into(),
        operation_digest: p.request_digest.clone(),
        auth_epoch: 1, // Only the fixed built-in desktop registration. Never a paired client grant.
        target_digest: agent_proto::digest(&(kind, id, &p.key, data)),
        input_digest: agent_proto::digest(data),
    };
    freeze_rows(request, FIELDS, values, expires_at, "bot.value.v1")
}

pub(super) fn freeze_rows<const N: usize>(
    request: Request,
    fields: &'static [(&'static str, &'static str)],
    values: [Text; N],
    expires_at: u64,
    domain: &str,
) -> Result<Disclosure> {
    if fields.len() != N {
        return Err(DENIED);
    }
    let rows = fields
        .iter()
        .zip(values)
        .map(|(&(id, kind), value)| {
            let mut h = Hash::new(domain);
            h.text(id).text(&value.0[0]);
            Row {
                risk: Risk {
                    id,
                    kind,
                    value_digest: h.finish(),
                },
                value,
            }
        })
        .collect();
    let disclosure = Disclosure {
        language: 0,
        request,
        rows,
        expires_at,
    };
    // The Win32 edit control must be able to present the entire disclosure.
    if disclosure
        .render(&disclosure.manifest()?)?
        .encode_utf16()
        .count()
        > 30_000
    {
        return Err(DENIED);
    }
    Ok(disclosure)
}

impl Lite {
    pub(crate) fn bot_available(&self) -> bool {
        !self.fifo.invalidated.load(Ordering::Acquire)
    }

    pub(crate) fn bot(
        &self,
        a: &ExecutionAuthority,
        space: Option<&str>,
        p: &Intent,
        live: Arc<AtomicBool>,
        until: Instant,
    ) -> Result<Receiver<Receipt>> {
        self.request(details(a, space, p)?, live, until)
    }
}
impl Receipt {
    pub(crate) fn consume_bot(
        self,
        a: &ExecutionAuthority,
        space: Option<&str>,
        p: &Intent,
    ) -> Result<String> {
        a.check()?;
        let r = &self.intent.request;
        let kind = target(&p.action)
            .or_else(|| learning::target(&p.action))
            .ok_or("cancelled")?
            .1;
        if r.target != kind
            || (learning::target(&p.action).is_some()
                && r.target_digest != learning::binding(kind, &p.key, &p.disclosure))
            || r.action != p.action
            || r.operation_digest != p.request_digest
            || r.project.as_deref() != space
            || r.connection_id != a.connection_id()
            || r.instance_epoch != a.instance_epoch()
            || r.registration_or_application != a.registration()
            || r.workspace_ref != a.workspace()
            || r.subject_ref != a.client_id()
            || r.input_digest != agent_proto::digest(&p.disclosure)
            || !self.valid()
        {
            return Err("cancelled");
        }
        Ok(self.presentation.presentation_digest)
    }
}

#[test]
fn local_disclosure_cannot_authorize_missing_or_metered_routes() {
    let local = json!({
        "route":{"channel":"local","meter":"local"},
        "actions":["checklist"],"budget":{"max_calls":1,"fee":0},
        "boundary":{"network":false,"writes":false,"location":"local","action":"checklist","calls":1,"fee":0}
    });
    for action in [
        "bot.trial",
        "bot.revision.publish",
        "bot.binding.enable",
        "bot.binding.resume",
        "assignment.request",
    ] {
        let payload = |config: &Value| {
            if action == "assignment.request" {
                json!({"member":{"config":config},"config":local})
            } else {
                json!({"config":config,"member":{"config":local}})
            }
        };
        check_route(action, &payload(&local)).unwrap();
        assert_eq!(check_route(action, &payload(&Value::Null)), Err(DENIED));
        for (pointer, replacement) in [
            (
                "/route",
                json!({"channel":"model","meter":"single","billing":"chatgpt_plan"}),
            ),
            (
                "/route",
                json!({"channel":"model","meter":"rounds","billing":"api_project"}),
            ),
            ("/boundary/network", json!(true)),
            ("/boundary/writes", json!(true)),
            ("/boundary/fee", json!(1)),
            ("/boundary/calls", json!(6)),
            ("/budget/fee", json!(1)),
            ("/budget/max_calls", json!(6)),
        ] {
            let mut changed = local.clone();
            *changed.pointer_mut(pointer).unwrap() = replacement;
            assert_eq!(check_route(action, &payload(&changed)), Err(DENIED));
        }
    }
    for action in ["bot.pause", "bot.binding.pause", "bot.binding.revoke"] {
        check_route(action, &json!({})).unwrap();
    }
}
