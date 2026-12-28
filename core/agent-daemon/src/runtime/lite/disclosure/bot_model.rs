//! One trusted model request, constructed only from a revalidated runtime
//! snapshot. No Deserialize, wire command, or renderer-formatted risk text.
//! A trial never confers permission to send a subsequent assignment.
use super::*;
use agent_proto::local_tasks::hex;
use agent_storage::local_tasks::{
    authority::ExecutionAuthority,
    store::bots::{model_trial::boundary, Intent},
};
mod management;
pub(super) use management::settings;
mod tools;
use tools::Tools;

#[cfg(test)]
mod tests;

const TRIAL: &str = "bot.model.trial";
const ASSIGN: &str = "bot.model.assignment";

pub(super) fn owns(action: &str) -> bool {
    matches!(action, TRIAL | ASSIGN)
}

pub(super) const FIELDS: &[(&str, &str)] = &[
    ("caller", "registration"),
    ("beneficiary", "subject"),
    ("action", "model_action"),
    ("bot.target", "member"),
    ("project", "scope"),
    ("bot.model.session", "session"),
    ("bot.versions", "model_revisions"),
    ("bot.model.recipient", "provider_model"),
    ("billing", "meter"),
    ("cost_limit", "budget"),
    ("bot.model.actionLimit", "shared_calls"),
    ("bot.model.wait", "timeout"),
    ("bot.model.tools", "allowlist"),
    ("bot.limits", "constraints"),
    ("bot.model.instructions", "original"),
    ("outbound", "original"),
    ("bot.model.criterion", "criterion"),
    ("destination", "workspace"),
    ("consequence", "effect"),
    ("confirmation_until", "utc_ms"),
];

pub(crate) struct BotModel<'a> {
    action: &'a str,
    key: &'a str,
    request_digest: &'a str,
    bot_id: &'a str,
    label: &'a str,
    space: &'a str,
    project_name: &'a str,
    session: &'a str,
    // Short-lived project/session grant. Never printed or added to a trial route.
    permit: &'a str,
    account_label: &'a str,
    instructions: &'a str,
    input: &'a str,
    criterion: &'a str,
    route: &'a Value,
    policy_revision: u64,
    control_epoch: u64,
    version: u64,
    max_calls: u64,
    tools: Tools<'a>,
    // Only a server-verified aggregate cap, in millionths of the indicated currency.
    max_cost: Option<(&'a str, u64)>,
    expires_ms: i64,
}

struct Routing {
    recipient: Text,
    billing: Text,
    cost: Text,
}

fn text(v: &Value) -> Result<&str> {
    v.as_str().ok_or(DENIED)
}

fn count(v: &Value) -> Result<u64> {
    v.as_u64().ok_or(DENIED)
}

type Cap<'a> = Option<(&'a str, u64)>;
fn config(cfg: &Value) -> Result<(&Value, &str, Cap<'_>, Tools<'_>)> {
    let route = &cfg["route"];
    let budget = &cfg["budget"];
    let tools = Tools::check(cfg, false)?;
    if cfg["actions"] != json!(["text"])
        || cfg["dependencies"] != json!([])
        || cfg["boundary"] != tools.boundary()
        || (!tools.0.is_empty() && route["meter"] != "rounds")
        || budget["max_calls"] != tools.limit(false)
    {
        return Err(DENIED);
    }
    let cost = match (budget.get("currency"), budget.get("max_cost_micros")) {
        (Some(Value::Null), Some(Value::Null)) => None,
        (Some(currency), Some(amount)) => Some((text(currency)?, count(amount)?)),
        _ => return Err(DENIED),
    };
    Ok((route, text(&cfg["account_label"])?, cost, tools))
}

impl<'a> BotModel<'a> {
    pub(crate) fn from_intent(p: &'a Intent) -> Result<Self> {
        Self::parse(
            &p.action,
            &p.key,
            &p.request_digest,
            &p.disclosure,
            p.expires_ms,
        )
    }

    fn parse(
        action: &'a str,
        key: &'a str,
        request_digest: &'a str,
        d: &'a Value,
        expires_ms: i64,
    ) -> Result<Self> {
        let trial = action == "bot.trial";
        let cfg = if trial {
            &d["config"]
        } else {
            &d["member"]["config"]
        };
        let (route, account_label, max_cost, tools) = config(cfg)?;
        let input = text(&d["input"])?;
        let space = text(&d["project"]["space"])?;
        if (trial && d["tools"] != json!([])) || (!trial && d["tools"] != cfg["tools"]) {
            return Err(DENIED);
        }
        let (member, version, control_epoch, criterion, max_calls) = if trial {
            let q = &d["request"];
            let sample = text(&d["sample"])?;
            let id = text(&d["trial_id"])?;
            if !hex(id, 32)
                || sample != format!("B2-{}", &agent_proto::digest(&("probe.v1", id))[..12])
                || input != format!("Return exactly {sample} as plain text. No tools.")
                || q["action"] != action
                || q["bot_id"] != d["profile"]["bot_id"]
                || q["expected"] != d["binding"]["control_epoch"]
                || d["max_calls"] != 1
            {
                return Err(DENIED);
            }
            (
                &d["profile"],
                count(&q["draft_rev"])?,
                count(&q["expected"])?,
                sample,
                1,
            )
        } else {
            let role = &d["role"];
            if action != "assignment.request"
                || d["action"] != action
                || d["space"] != space
                || d["network"] != true
                || d["history"] != false
                || d["preferences"] != false
                || d["acceptance"] != "human"
                || d["sources"] != json!([])
                || d["route"] != *route
                || d["account_label"] != account_label
                || d.get("fee") != Some(&json!(max_cost))
                || d["max_attempts"] != cfg["budget"]["max_calls"]
                || role["bot_id"] != d["bot_id"]
                || role["version"] != d["member"]["version"]
                || role["role"]["boundary"] != cfg["boundary"]
            {
                return Err(DENIED);
            }
            (
                d,
                count(&role["version"])?,
                count(&d["member"]["binding_epoch"])?,
                text(&role["role"]["deliverable"])?,
                count(&d["max_attempts"])?,
            )
        };
        Ok(Self {
            action,
            key,
            request_digest,
            expires_ms,
            space,
            version,
            control_epoch,
            max_calls,
            tools,
            input,
            bot_id: text(&member["bot_id"])?,
            label: text(&member["label"])?,
            project_name: text(&d["project"]["name"])?,
            session: text(&d["session"])?,
            permit: text(&d["permit"])?,
            route,
            account_label,
            max_cost,
            criterion,
            instructions: text(&cfg["instructions"])?,
            policy_revision: count(&cfg["policy_revision"])?,
        })
    }

    fn routing(r: &Value, account_label: &str, max_cost: Cap<'_>) -> Result<Routing> {
        let api = r["meter"] == "rounds";
        let model = r["model"].as_str().ok_or(DENIED)?;
        let revision = r["config_revision"].as_u64().ok_or(DENIED)?;
        let account = r["account"].as_str().ok_or(DENIED)?;
        if !hex(account, 64)
            || r.as_object().ok_or(DENIED)?.len() != 8
            || r["channel"] != "model"
            || !(1..1_u64 << 53).contains(&revision)
            || !model
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            || ["..", "//", ":/"].iter().any(|bad| model.contains(bad))
            || !(1..=128).contains(&model.len())
            || !model.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || matches!(b, b'_' | b'-' | b'.' | b':')
                    || (api && b == b'/')
            })
        {
            return Err(DENIED);
        }
        let (vendor, billing, cost) = if api {
            let vendor = match (r["provider"].as_str(), account_label) {
                (Some("openai"), "OpenAI") => "OpenAI",
                (Some("anthropic"), "Claude") => "Anthropic",
                (Some("google"), "Gemini") => "Google",
                (Some("deepseek"), "DeepSeek") => "DeepSeek",
                _ => return Err(DENIED),
            };
            let (currency, amount) = max_cost.ok_or(DENIED)?;
            if r["auth_method"] != "api_key"
                || r["billing"] != "api_project"
                || currency.len() != 3
                || !currency.bytes().all(|b| b.is_ascii_uppercase())
                || !(1..=i64::MAX as u64).contains(&amount)
            {
                return Err(DENIED);
            }
            let total = format!(
                "{currency} {}.{:06}",
                amount / 1_000_000,
                amount % 1_000_000
            );
            (vendor, word("bot.model.api")?, total.into())
        } else {
            let suffix = account_label.strip_prefix("ChatGPT ").ok_or(DENIED)?;
            if r["meter"] != "single"
                || r["provider"] != "openai"
                || r["auth_method"] != "chatgpt_oauth"
                || r["billing"] != "chatgpt_plan"
                || suffix.len() != 4
                || !suffix.bytes().all(|b| b.is_ascii_digit())
                || max_cost.is_some()
            {
                return Err(DENIED);
            }
            ("OpenAI", word("bot.model.plan")?, word("bot.model.quota")?)
        };
        let recipient = words(
            "bot.model.route",
            &[
                vendor,
                model,
                account_label,
                &account[..12],
                &revision.to_string(),
            ],
        )?;
        Ok(Routing {
            recipient,
            billing,
            cost,
        })
    }

    fn freeze(&self, a: &ExecutionAuthority, space: &str) -> Result<Disclosure> {
        a.check()?;
        let (action, target, effect) = match self.action {
            "bot.trial" => (TRIAL, "BotModelTrial", "bot.model.tried"),
            "assignment.request" => (ASSIGN, "BotModelAssignment", "bot.model.delegated"),
            _ => return Err(DENIED),
        };
        let trial = action == TRIAL;
        let expires_at = u64::try_from(self.expires_ms)
            .map_err(|_| DENIED)?
            .min(a.expires_at());
        let current = now()?;
        if self.space != space
            || expires_at <= current
            || expires_at - current > MAX_AGE
            || ![self.key, self.bot_id, self.session, space]
                .iter()
                .all(|id| hex(id, 32))
            || !hex(self.request_digest, 64)
            || !hex(self.permit, 64)
            || self.max_calls != self.tools.limit(trial)
            || (!self.tools.0.is_empty() && self.route["meter"] != "rounds")
            || self.policy_revision == 0
            || self.version == 0
            || (!trial && self.control_epoch == 0)
            || self.input.len() > 16 * 1024
            || (trial && self.input.chars().count() > 500)
        {
            return Err(DENIED);
        }
        let quoted = |s: &str| -> Result<String> {
            if s.trim().is_empty() || s.contains('\0') {
                return Err(DENIED);
            }
            bot::original(&Value::String(s.to_owned()))
        };
        let route = Self::routing(self.route, self.account_label, self.max_cost)?;
        let values = [
            words("bot.caller", &[a.registration()])?,
            word("bot.personal")?,
            word(action)?,
            format!("{} · {}", quoted(self.label)?, self.bot_id).into(),
            format!("{} · {space}", quoted(self.project_name)?).into(),
            self.session.into(),
            words(
                if trial {
                    "bot.model.draft"
                } else {
                    "bot.model.revisions"
                },
                &[
                    &self.version.to_string(),
                    &self.policy_revision.to_string(),
                    &self.control_epoch.to_string(),
                ],
            )?,
            route.recipient,
            route.billing,
            route.cost,
            self.tools.calls(trial)?,
            word("bot.model.seconds")?,
            self.tools.display(trial)?,
            word("bot.model.limits")?,
            quoted(self.instructions)?.into(),
            quoted(self.input)?.into(),
            if trial {
                words("bot.model.exact", &[&quoted(self.criterion)?])?
            } else {
                quoted(self.criterion)?.into()
            },
            words("bot.destination", &[a.workspace()])?,
            word(effect)?,
            utc(expires_at)?.into(),
        ];
        let rows = FIELDS
            .iter()
            .zip(values)
            .map(|(&(id, kind), value)| {
                let mut h = Hash::new("bot.model.value.v1");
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
        let request = Request {
            action,
            target,
            project: Some(space.to_owned()),
            policy: self.policy_revision,
            control: Some(self.control_epoch),
            instance_epoch: a.instance_epoch().into(),
            connection_id: a.connection_id().into(),
            registration_or_application: a.registration().into(),
            subject_ref: a.client_id(),
            workspace_ref: a.workspace().into(),
            operation_digest: self.request_digest.to_owned(),
            auth_epoch: 1,
            target_digest: agent_proto::digest(&(
                target,
                self.key,
                self.bot_id,
                self.version,
                self.session,
                self.permit,
                self.route,
                self.expires_ms,
            )),
            input_digest: agent_proto::digest(&(
                self.instructions,
                self.input,
                self.criterion,
                self.max_calls,
                self.tools.0,
                self.max_cost,
                self.account_label,
            )),
        };
        let mut disclosure = Disclosure {
            language: 0,
            request,
            rows,
            expires_at,
        };
        // A language switch while queued must not cause a clipped preview.
        for i in 0..LOCALES.len() {
            disclosure.language = i;
            if disclosure
                .render(&disclosure.manifest()?)?
                .encode_utf16()
                .count()
                > 30_000
            {
                return Err(DENIED);
            }
        }
        disclosure.language = 0;
        Ok(disclosure)
    }
}

impl Lite {
    pub(crate) fn bot_model(
        &self,
        a: &ExecutionAuthority,
        space: &str,
        p: &BotModel<'_>,
        live: Arc<AtomicBool>,
        until: Instant,
    ) -> Result<Receiver<Receipt>> {
        self.request(p.freeze(a, space)?, live, until)
    }
}

impl Receipt {
    pub(crate) fn consume_bot_model(
        self,
        a: &ExecutionAuthority,
        space: &str,
        p: &BotModel<'_>,
    ) -> Result<String> {
        // Use the frozen window language even if a preference notification
        // arrived meanwhile. Recheck even the full hidden grant and account.
        let mut expected = p.freeze(a, space).map_err(|_| "cancelled")?;
        expected.language = self.intent.language;
        if !self.valid()
            || self.challenge.manifest != expected.manifest()?
            || self.challenge.digest(&expected.request)
                != self.challenge.digest(&self.intent.request)
        {
            return Err("cancelled");
        }
        Ok(self.presentation.presentation_digest)
    }
}
