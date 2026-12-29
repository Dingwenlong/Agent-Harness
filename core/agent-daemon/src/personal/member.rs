//! The only bridge from a Bot intent to the personal credential lease.
//! One pending challenge per document. No credentials or model payloads on recovery.
use super::*;
use crate::{desktop::Tasks, runtime::BotModel};
use agent_proto::digest;
use agent_storage::local_tasks::store::{
    bots::{
        model_assignment::{self, CurrentRoute, Member, MemberApproval},
        model_trial::{self, TrialEnd},
        Caller, Intent,
    },
    cloud, events,
};
use oauth::inference::{self, Usage};
use zeroize::Zeroizing;
#[cfg(test)]
mod tests;
mod transport;
#[cfg(test)]
pub(crate) use tests::exercise_member;

struct Outcome {
    result: Result<String>,
    usage: Usage,
    cost: Option<u64>,
    info: Option<Box<inference::ResponseInfo>>,
}
impl Outcome {
    fn failed(e: &'static str) -> Self {
        Self {
            result: Err(e),
            usage: Usage::default(),
            cost: None,
            info: None,
        }
    }
    fn finish(&mut self, current: bool) {
        if !current {
            self.result = Err(CANCEL)
        }
        if self
            .result
            .as_ref()
            .is_ok_and(|s| s.trim().is_empty() || s.len() > 65536 || s.contains('\0'))
        {
            self.result = Err("ERR_CUSTOM_RESULT")
        }
        if let Err(e) = self.result {
            self.result = Err(match e {
                "ERR_POLICY_DENIED" | "ERR_APPROVAL_STALE" | "ERR_PLAN_DISABLED" => STALE,
                CANCEL
                | TIMEOUT
                | REAUTH
                | CONSENT
                | STALE
                | "ERR_PLAN_LIMIT"
                | "ERR_PLAN_UNAVAILABLE"
                | "ERR_CUSTOM_HTTP"
                | "ERR_CUSTOM_RESULT"
                | "ERR_MODEL_LIMIT"
                | "ERR_PLAN_ACTION" => e,
                _ => "ERR_PLAN_TEMPORARY",
            })
        }
    }
    fn update_quota(&self, s: &mut Store, target: &Target) -> Result<()> {
        if target.quote.is_some() {
            return Ok(());
        }
        match self.result {
            Err("ERR_PLAN_LIMIT") => s.restrict("limit_reached"),
            Err("ERR_PLAN_UNAVAILABLE") => s.restrict("unavailable"),
            Ok(_) if s.registration().is_some_and(|r| r.quota == "limit_reached") => {
                s.restrict("available")
            }
            _ => Ok(()),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn trial(
    tasks: &Tasks,
    s: &mut Store,
    ui: &Native,
    ctx: &Caller,
    intent: Intent,
    proof: &str,
    target: &Target,
    cap: Option<Quote>,
    credential: Credential,
) -> Result<()> {
    let until = Instant::now() + Duration::from_secs(120);
    let Some(call) = tasks.member_store(|db| {
        db.bot_model_trial_claim(
            ctx,
            intent,
            proof,
            &target.route,
            &target.label,
            cap,
            now()?,
        )
    })?
    else {
        return Ok(());
    };
    events::notify();
    let mut out = if target.verify(s, ui).is_err() {
        Outcome::failed(STALE)
    } else {
        transport::probe(
            ui,
            target,
            credential,
            until,
            call.input(),
            call.instructions(),
        )
    };
    let current = target.verify(s, ui).is_ok();
    out.finish(current);
    let end = match &out.result {
        Ok(text) => TrialEnd::Completed(text),
        Err(CANCEL) => TrialEnd::Stopped,
        Err(_) => TrialEnd::Failed,
    };
    let usage = model_trial::Usage {
        input: out.usage.input,
        output: out.usage.output,
        cost_micros: out.cost,
    };
    tasks.member_store(|db| {
        db.bot_model_trial_finish(&call, end, usage, current.then_some(&target.route), now()?)
    })?;
    out.update_quota(s, target)
}

fn assign(
    s: &mut Store,
    ui: &mut Native,
    intent: Intent,
    proof: &str,
    target: &Target,
    cap: Option<Quote>,
    credential: Credential,
) -> Result<()> {
    let approval = MemberApproval::new(intent, proof)?;
    let hash = digest(&approval.instructions());
    let until = Instant::now() + Duration::from_secs(120);
    let claim = ledger::Claim {
        id: approval.task(),
        text: approval.goal(),
        model: &target.model,
        account: &target.label,
        instructions: provider_wire::endpoint(&target.label).unwrap_or(&hash),
        now_ms: now()?,
        team: None,
        decision_for: None,
    };
    let current = CurrentRoute {
        route: &target.route,
        label: &target.label,
        cap,
    };
    let Some((dispatch, key, member)) = s.with_core(|db, c| {
        ledger::dispatch_member(
            db,
            &target.scope(c),
            &claim,
            approval.permit(),
            &ui.authority,
            &approval,
            current,
        )
    })?
    else {
        return Ok(());
    };
    events::notify();
    let _guard = ui.foreground(key);
    let mut out = transport::execute(
        s, ui, target, credential, &approval, &member, dispatch, until,
    );
    out.finish(target.verify(s, ui).is_ok());
    let (state, answer, error) = match &out.result {
        Ok(answer) => ("completed", Some(answer.as_str()), None),
        Err(e) => (
            if *e == CANCEL { "stopped" } else { "failed" },
            None,
            Some(*e),
        ),
    };
    s.with_core(|db, c| {
        ledger::finish_member(
            db,
            &target.scope(c),
            approval.task(),
            state,
            answer,
            error,
            out.usage,
            out.info.as_deref(),
            now()?,
            &member,
        )
    })?;
    out.update_quota(s, target)
}

const UNKNOWN: &str = "ERR_BOT_UNKNOWN";
type Quote = (&'static str, u64);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selector {
    provider: String,
    model: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prepare {
    space: String,
    session: String,
    op_key: String,
    request: Value,
    route: Option<Selector>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    space: String,
    action: String,
    op_key: String,
    request_digest: String,
    intent_ref: String,
}

#[derive(PartialEq)]
struct Target {
    label: String,
    model: String,
    route: Value,
    quote: Option<Quote>,
    revision: u64,
}
enum Credential {
    Subscription(oauth::Grant),
    Api(Zeroizing<String>),
}
impl Target {
    fn resolve(s: &Store, provider: &str, model: &str) -> Result<Self> {
        let single = provider == "ChatGPT";
        let vendor = match provider {
            "ChatGPT" | "OpenAI" => "openai",
            "Gemini" => "google",
            "Claude" => "anthropic",
            "DeepSeek" => "deepseek",
            _ => return Err(INVALID),
        };
        let (account, revision, label, quote) = if single {
            if s.text_model()?.slug != model {
                return Err(STALE);
            }
            (
                s.history_identity()?.0,
                s.index.config,
                s.registration().ok_or(UNBOUND)?.alias.clone(),
                None,
            )
        } else {
            let (rev, models) = s.api_models(provider)?;
            if !models.iter().any(|v| v == model) {
                return Err(UNBOUND);
            }
            (
                s.member_account(provider)?,
                rev,
                provider.to_owned(),
                Some(provider_wire::member_quote(provider, model, now()?)?),
            )
        };
        let route = json!({"channel":"model","model":model,"config_revision":revision,"account":account,
            "auth_method":if single{"chatgpt_oauth"}else{"api_key"},"provider":vendor,
            "billing":if single{"chatgpt_plan"}else{"api_project"},"meter":if single{"single"}else{"rounds"}});
        Ok(Self {
            label,
            model: model.to_owned(),
            route,
            quote,
            revision,
        })
    }
    fn cap(&self, tools: bool) -> Result<Option<Quote>> {
        // At most three exchanges and three pure computations within six actions.
        self.quote
            .map(|(unit, n)| {
                Ok((
                    unit,
                    n.checked_mul(if tools { 3 } else { 1 }).ok_or(INVALID)?,
                ))
            })
            .transpose()
    }
    fn verify(&self, s: &Store, ui: &Native) -> Result<()> {
        check(ui)?;
        let provider = if self.quote.is_none() {
            "ChatGPT"
        } else {
            &self.label
        };
        if self != &Self::resolve(s, provider, &self.model)? {
            return Err(STALE);
        }
        Ok(())
    }
    fn lease(&self, s: &mut Store, ui: &Native, intent: &Intent) -> Result<Credential> {
        self.verify(s, ui)?;
        let credential = if self.quote.is_some() {
            let key = s.api_key(&self.label, &self.model, self.revision)?;
            if intent.disclosure.to_string().contains(key.as_str()) {
                return Err(INVALID);
            }
            Credential::Api(key)
        } else {
            Credential::Subscription(s.ready()?)
        };
        self.verify(s, ui)?;
        Ok(credential)
    }
    fn scope(&self, c: &ledger::Scope) -> ledger::Scope {
        ledger::Scope {
            owner: c.owner.clone(),
            init: c.init.clone(),
            config: self.revision,
            project: c.project.clone(),
        }
    }
}

fn check(ui: &Native) -> Result<()> {
    if !ui.live.load(Ordering::Acquire) {
        return Err(CANCEL);
    }
    ui.authority.check()?;
    ui.peer.verify_send()
}

struct Pending {
    ctx: Caller,
    session: String,
    intent: Intent,
    target: Target,
    cap: Option<Quote>,
    token: String,
    until: Instant,
}
impl Pending {
    fn matches(&self, d: &Decision) -> bool {
        self.token == d.intent_ref
            && self.intent.action == d.action
            && self.intent.key == d.op_key
            && self.intent.request_digest == d.request_digest
            && self.ctx.space.as_deref() == Some(&d.space)
    }
    fn confirm(&self, tasks: &Tasks, live: &Arc<AtomicBool>, space: &str) -> Result<String> {
        let model = BotModel::from_intent(&self.intent)?;
        let rx = tasks.member_lite.get().ok_or(STALE)?.bot_model(
            &tasks.authority,
            space,
            &model,
            live.clone(),
            self.until,
        )?;
        loop {
            if !live.load(Ordering::Acquire) || Instant::now() >= self.until {
                return Err(CANCEL);
            }
            match rx.recv_timeout(Duration::from_millis(60)) {
                Ok(receipt) => return receipt.consume_bot_model(&tasks.authority, space, &model),
                Err(mpsc::RecvTimeoutError::Timeout) => tasks.authority.check()?,
                Err(_) => return Err(CANCEL),
            }
        }
    }
}
#[derive(Default)]
pub(super) struct Session(Option<(Pending, Arc<crate::desktop::MemberFlight>)>);
impl Session {
    pub(super) fn expire(&mut self) {
        if self
            .0
            .as_ref()
            .is_some_and(|(p, _)| Instant::now() >= p.until)
        {
            self.0 = None;
        }
    }
    pub(super) fn call(
        &mut self,
        tasks: &Tasks,
        s: &mut Store,
        ui: &mut Native,
        r: &Request,
    ) -> Result<Value> {
        tasks.member_lite.get().ok_or(STALE)?;
        check(ui)?;
        match r.method.as_str() {
            "member.prepare" => self.prepare(tasks, s, r.params()?),
            "member.commit" | "member.cancel" => {
                let d: Decision = r.params()?;
                if !self.0.as_ref().is_some_and(|(p, _)| p.matches(&d)) {
                    return Err(STALE);
                }
                let (p, _flight) = self.0.take().ok_or(STALE)?;
                let lookup = || {
                    tasks.member_store(|db| {
                        db.bot_receipt(&p.ctx, &d.action, &d.op_key, &d.request_digest)
                    })
                };
                let old = lookup()?;
                if !old.is_null() {
                    return Ok(old);
                }
                let rejected = |code: &str| json!({"status":"rejected","request_digest":d.request_digest,"code":code});
                if r.method == "member.cancel" {
                    return Ok(rejected("cancelled"));
                }
                let mut authorize = || -> Result<_> {
                    if s.selected()? != (d.space.as_str(), p.session.as_str())
                        || Instant::now() >= p.until
                        || now()? >= p.intent.expires_ms
                    {
                        return Err(STALE);
                    }
                    p.target.verify(s, ui)?;
                    let proof = p.confirm(tasks, &ui.live, &d.space)?;
                    let cred = p.target.lease(s, ui, &p.intent)?;
                    Ok((proof, cred))
                };
                let (proof, cred) = match authorize() {
                    Ok(v) => v,
                    Err(CANCEL | "cancelled") => return Ok(rejected("cancelled")),
                    Err(e) => return Ok(rejected(e)),
                };
                // No retry after the first write. Even an uncertain vault close
                // is reconciled by the original operation, never another HTTP call.
                let result = if d.action == "bot.trial" {
                    trial(
                        tasks, s, ui, &p.ctx, p.intent, &proof, &p.target, p.cap, cred,
                    )
                } else {
                    assign(s, ui, p.intent, &proof, &p.target, p.cap, cred)
                };
                events::notify();
                if result.is_err() && s.unsettled().unwrap_or(true) {
                    return Err(UNKNOWN);
                }
                let row = lookup()?;
                if !row.is_null() {
                    return Ok(row);
                }
                match result {
                    Err(
                        e @ (STALE
                        | INVALID
                        | "ERR_APPROVAL_STALE"
                        | "ERR_POLICY_DENIED"
                        | "ERR_IDEMPOTENCY_CONFLICT"),
                    ) => Ok(rejected(e)),
                    _ => Err(UNKNOWN),
                }
            }
            _ => Err(INVALID),
        }
    }
    fn prepare(&mut self, tasks: &Tasks, s: &Store, p: Prepare) -> Result<Value> {
        self.expire();
        if self.0.is_some() {
            return Err(BUSY);
        }
        if s.selected()? != (&p.space, &p.session) {
            return Err(STALE);
        }
        let ctx = tasks.member_store(|db| db.bot_caller(Some(p.space.clone()), true))?;
        s.with_core(|db, c| {
            let permit = cloud::permit(db, &c.owner, &p.space, &p.session)?;
            if !cloud::allowed(db, &c.owner, &p.space, &p.session, &permit)? {
                return Err(CONSENT);
            }
            Ok(())
        })?;
        let (target, intent, cap) = match (p.request["action"].as_str(), p.route) {
            (Some("bot.trial"), Some(r)) => {
                let target = Target::resolve(s, &r.provider, &r.model)?;
                let stage = |cap| {
                    tasks.member_store(|db| {
                        db.bot_model_trial_prepare(
                            &ctx,
                            &p.op_key,
                            &p.request,
                            &p.session,
                            &target.route,
                            &target.label,
                            cap,
                            now()?,
                        )
                    })
                };
                let mut intent = stage(target.quote)?;
                let cap = target.cap(
                    !intent.disclosure["config"]["tools"]
                        .as_array()
                        .ok_or(INVALID)?
                        .is_empty(),
                )?;
                if cap != target.quote {
                    intent = stage(cap)?;
                }
                (target, intent, cap)
            }
            (Some("assignment.request"), None) if p.request["session"] == p.session => {
                let bot = p.request["bot_id"].as_str().ok_or(INVALID)?;
                let (provider, model, tools) =
                    s.with_core(|db, c| model_assignment::bound_channel(db, &c.owner, &ctx, bot))?;
                let target = Target::resolve(s, &provider, &model)?;
                let cap = target.cap(tools)?;
                let intent = s.with_core(|db, c| {
                    model_assignment::prepare(
                        db,
                        &c.owner,
                        &ctx,
                        &tasks.authority,
                        &p.op_key,
                        &p.request,
                        &target.route,
                        &target.label,
                        cap,
                        now()?,
                    )
                })?;
                (target, intent, cap)
            }
            _ => return Err(INVALID),
        };
        BotModel::from_intent(&intent)?;
        let token = id()?;
        let result = json!({"intent_ref":token,"request_digest":intent.request_digest,"expires_ms":intent.expires_ms});
        let flight = tasks.reserve_member(&ctx, &intent)?;
        self.0 = Some((
            Pending {
                ctx,
                session: p.session,
                intent,
                target,
                cap,
                token,
                until: Instant::now() + Duration::from_secs(120),
            },
            flight,
        ));
        Ok(result)
    }
}
