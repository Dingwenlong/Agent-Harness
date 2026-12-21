//! One user-confirmed Work message or a separately authorized project loop.
//! No generic tools, credentials or URLs are accepted from the desktop.
mod planning;
use super::team;
use super::{
    channel, deadline, ledger, now,
    oauth::inference::{self, Usage},
    Native, Request, Result, Store, BUSY, CANCEL, CONSENT, INVALID, STALE, TIMEOUT, VAULT,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};
use std::time::{Duration, Instant};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Submit {
    id: String,
    text: String,
    expected_config_revision: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stop {
    id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    id: String,
    accept: bool,
}

fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
}
fn validate(request: &Submit, config: u64) -> Result<()> {
    if request.expected_config_revision != config {
        return Err(STALE);
    }
    if !valid_id(&request.id)||request.text.trim().is_empty()||request.text.len()>inference::MAX_INPUT
        ||request.text.chars().any(|c| (c.is_control() && !matches!(c,'\n'|'\t')) ||
            matches!(c,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')) {
        return Err(INVALID)
    }
    Ok(())
}
type Response = std::result::Result<inference::Output, inference::Failure>;
struct Active {
    id: String,
    config: u64,
    endpoint: String,
    expire: Instant,
    cancel: Arc<AtomicBool>,
    partial: Arc<Mutex<String>>,
    rx: mpsc::Receiver<Response>,
}
impl Drop for Active {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TeamRequest {
    id: String,
    expected_config_revision: u64,
    goal: team::Goal,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Next {
    id: String,
    step: usize,
}

struct Session {
    root: String,
    config: u64,
    expires: Instant,
    step: usize,
    prompt: String,
    link: Value,
}
impl Session {
    fn start(s: &mut Store, ui: &mut Native, r: TeamRequest) -> Result<Self> {
        let (account, selected) = target(s)?;
        let root = r.id;
        let prompt = r.goal.initial()?;
        if !valid_id(&root) || s.index.config != r.expected_config_revision {
            return Err(STALE);
        }
        ui.ask(
            "catalog",
            json!({"account":account,"selection":selected.slug}),
            1,
            deadline(),
        )?;
        let grant = s.ready()?;
        if !grant.authorized() || !grant.scopes.iter().any(|v| v == "resource.invoke") {
            return Err(CONSENT);
        }
        let models = super::oauth::catalog(&grant)?;
        if ![team::HIGH, team::LOW]
            .iter()
            .all(|name| models.iter().any(|m| m.slug == *name))
        {
            return Err("ERR_TEAM_MODEL");
        }
        Ok(Self {
            config: r.expected_config_revision,
            step: 1,
            prompt,
            link: team::link(&root, &[], None),
            root,
            expires: Instant::now() + Duration::from_secs(900),
        })
    }
    fn advance(&mut self, s: &Store) -> Result<bool> {
        let steps = s.with_core(|db, scope| ledger::team_log(db, scope, &self.root))?;
        if steps.len() != self.step
            || s.index.config != self.config
            || Instant::now() >= self.expires
        {
            return Err(STALE);
        }
        let check = team::gate(&steps)?;
        let Some(prompt) = team::timeline(&steps, check.as_ref())?.next else {
            return Ok(false);
        };
        self.step += 1;
        self.link = team::link(&self.root, &steps, check);
        self.prompt = prompt;
        Ok(true)
    }
    fn submit(&self) -> Result<Submit> {
        if self.step > team::MAX || Instant::now() >= self.expires {
            return Err(TIMEOUT);
        }
        Ok(Submit {
            id: team::turn_id(&self.root, self.step),
            text: self.prompt.clone(),
            expected_config_revision: self.config,
        })
    }
}
#[derive(Default)]
pub(super) struct Runtime {
    team: Option<Session>,
    team_error: Option<&'static str>,
    run: Option<Active>,
    plan: Option<planning::Session>,
}
fn target(s: &Store) -> Result<(String, super::store::Choice)> {
    channel::text_enabled()?;
    let reg = s.registration().ok_or(CONSENT)?;
    match reg.quota.as_str() {
        "limit_reached" => return Err("ERR_PLAN_LIMIT"),
        "unavailable" => return Err("ERR_PLAN_UNAVAILABLE"),
        "available" | "unknown" => {}
        _ => return Err(STALE),
    }
    Ok((reg.alias.clone(), s.text_model()?.clone()))
}
impl Runtime {
    pub fn active(&self) -> bool {
        self.run.is_some() || self.plan.is_some() || self.team.is_some()
    }
    fn view(&mut self, s: &Store) -> Result<Value> {
        let account = s.registration();
        let model = s.text_model().ok();
        let partial = if let Some(r) = &self.run {
            let draft = r.partial.lock().map_err(|_| VAULT)?;
            json!({"id":self.team.as_ref().map_or(&r.id,|t|&t.root),"partial":if r.cancel.load(Ordering::Acquire){""}else{draft.as_str()},"stopping":r.cancel.load(Ordering::Acquire)})
        } else {
            Value::Null
        };
        Ok(json!({
            "config":s.index.config,
            "account":account.map(|r|&r.alias),
            "model":model.map(|m|&m.slug),
            "quota":account.map(|r|r.quota.as_str()).unwrap_or("unknown"),
            "auth":s.index.active.as_ref().map(|a|a.state()).unwrap_or("disconnected"),
            "next":self.team.as_ref().filter(|_|self.run.is_none()).map(|t|json!({"id":t.root,"step":t.step})),
            "teamError":self.team_error.take(),
            "run":partial
        }))
    }
    fn start(&mut self, s: &mut Store, ui: &mut Native, r: &Request) -> Result<()> {
        let until = self
            .plan
            .as_ref()
            .map_or_else(deadline, |session| session.expires);
        let (p, decision_for) = match (&mut self.plan, r.method.as_str()) {
            (Some(session), "text.loop_step") => {
                (session.submit(r.params()?)?, Some(session.source.as_str()))
            }
            (None, "text.team_start" | "text.team_next") => {
                (self.team.as_ref().ok_or(STALE)?.submit()?, None)
            }
            (None, "text.send") => (r.params()?, None),
            _ => return Err(BUSY),
        };
        validate(&p, s.index.config)?;
        let (account, selected) = target(s)?;
        // The account's selected endpoint remains the configuration fence.
        // Role names are fixed in Rust and were checked against this registration.
        let slug = self.team.as_ref().map_or_else(
            || selected.slug.clone(),
            |t| team::model(t.step).to_string(),
        );
        // The challenge is generated privately. The renderer cannot alter any
        // parameter while the user is reviewing the exact disclosure.
        if decision_for.is_none() {
            ui.ask(
                "send",
                json!({"account":account,"model":slug,"text":p.text,
            "instructions":inference::INSTRUCTIONS,"seconds":inference::TIMEOUT_SECS,
            "maxBytes":inference::MAX_OUTPUT}),
                1,
                until,
            )?;
        }
        ui.peer.verify_send()?;
        let grant = s.ready()?;
        if !grant.scopes.iter().any(|v| v == "resource.invoke") {
            return Err(CONSENT);
        }
        if Instant::now() >= until
            || s.index.config != p.expected_config_revision
            || s.text_model()?.endpoint_id != selected.endpoint_id
            || self
                .team
                .as_ref()
                .is_some_and(|t| Instant::now() >= t.expires)
        {
            return Err(STALE);
        }
        let t = now()?;
        if grant.expires_at_ms <= t || t < grant.received_at_ms {
            return Err(TIMEOUT);
        }
        channel::text_enabled()?;
        let expire = Instant::now() + Duration::from_secs(inference::TIMEOUT_SECS);
        let expire = if decision_for.is_some() {
            expire.min(until)
        } else {
            expire
        };
        let claim = ledger::Claim {
            id: &p.id,
            text: &p.text,
            model: &slug,
            account: &account,
            instructions: inference::INSTRUCTIONS,
            now_ms: t,
            decision_for,
            team: self.team.as_ref().map(|t| &t.link),
        };
        if !s.with_core(|db, scope| ledger::claim(db, scope, &claim))? {
            return Err("ERR_IDEMPOTENCY_CONFLICT");
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let partial = Arc::new(Mutex::new(String::new()));
        let (tx, rx) = mpsc::sync_channel(1);
        self.run = Some(Active {
            id: p.id,
            config: s.index.config,
            endpoint: selected.endpoint_id,
            expire,
            cancel: cancel.clone(),
            partial: partial.clone(),
            rx,
        });
        // A lost reply or failed thread startup cannot grant another attempt.
        let _ = std::thread::Builder::new().spawn(move || {
            if cancel.load(Ordering::Acquire) {
                return;
            }
            if Instant::now() >= until
                || Instant::now() >= expire
                || !now().is_ok_and(|ms| (t..t + 120_000).contains(&ms))
            {
                let _ = tx.send(Err(inference::Failure {
                    code: TIMEOUT,
                    response_info: None,
                    usage: Usage::default(),
                }));
                return;
            }
            let result = inference::send(&grant, &slug, &p.text, &cancel, |piece| {
                if cancel.load(Ordering::Acquire) {
                    return false;
                }
                let Ok(mut out) = partial.lock() else {
                    return false;
                };
                if out.len() + piece.len() > inference::MAX_OUTPUT {
                    return false;
                }
                out.push_str(piece);
                true
            });
            let _ = tx.send(result);
        });
        Ok(())
    }
    pub fn settle(&mut self, s: &mut Store) -> Result<()> {
        let Some(run) = self.run.as_ref() else {
            return Ok(());
        };
        let expired = Instant::now() >= run.expire;
        let stopped = run.cancel.load(Ordering::Acquire);
        let (mut answer, mut err, usage, response_info) = match run.rx.try_recv() {
            Ok(Ok(v)) => (Some(v.text), None, v.usage, v.response_info),
            Ok(Err(e)) => (None, Some(e.code), e.usage, e.response_info),
            Err(mpsc::TryRecvError::Empty) if !expired => return Ok(()),
            Err(_) => (None, Some("ERR_STREAM_WORKER"), Usage::default(), None),
        };
        if expired {
            run.cancel.store(true, Ordering::Release)
        }
        if err == Some("ERR_PLAN_LIMIT") {
            s.restrict("limit_reached")?;
        }
        if err == Some("ERR_PLAN_UNAVAILABLE") {
            s.restrict("unavailable")?;
        }
        let t = now()?;
        if stopped {
            err = Some(CANCEL)
        } else if expired {
            err = Some(TIMEOUT)
        } else if s.index.config != run.config
            || !s.text_model().is_ok_and(|m| m.endpoint_id == run.endpoint)
            || !s.grant().is_ok_and(|g| {
                g.authorized()
                    && g.scopes.iter().any(|v| v == "resource.invoke")
                    && (g.received_at_ms..g.expires_at_ms).contains(&t)
            })
        {
            err = Some(STALE)
        }
        let decision = self.plan.as_ref().map(|session| {
            answer
                .as_deref()
                .filter(|_| err.is_none())
                .ok_or(err.unwrap_or(STALE))
                .and_then(|word| session.parse(word))
        });
        if let Some(Err(e)) = decision {
            err = Some(e);
        }
        if err.is_some() {
            answer = None
        }
        let state = if stopped {
            "stopped"
        } else if err.is_some() {
            "failed"
        } else {
            "completed"
        };
        s.with_core(|db, scope| {
            ledger::finish(
                db,
                scope,
                &run.id,
                state,
                answer.as_deref(),
                err,
                usage,
                response_info.as_deref(),
                t,
            )?;
            if let (Some(_), Some(word)) = (&self.plan, answer.as_deref()) {
                ledger::check_decision(db, scope, &run.id, word)?;
            }
            Ok(())
        })?;
        if let (Some(session), Some(decision)) = (&mut self.plan, decision) {
            session.settle(decision);
        }
        self.run.take();
        if let Some(mut session) = self.team.take() {
            if err.is_none() {
                match session.advance(s) {
                    Ok(true) => self.team = Some(session),
                    Ok(false) => {}
                    Err(e) => self.team_error = Some(e),
                }
            }
        }
        Ok(())
    }
    pub fn call(&mut self, s: &mut Store, ui: &mut Native, r: &Request) -> Result<Value> {
        if s.sealed {
            return Err(VAULT);
        }
        if self.team.is_some()
            && !matches!(
                r.method.as_str(),
                "text.status" | "text.history" | "text.stop" | "text.team_next"
            )
        {
            return Err(BUSY);
        }
        if self.plan.is_some()
            && !matches!(
                r.method.as_str(),
                "text.loop_step" | "text.loop_result" | "text.stop"
            )
        {
            return Err(BUSY);
        }
        match r.method.as_str() {
            "text.team_start" | "text.team_next" => {
                if self.run.is_some() {
                    return Err(BUSY);
                }
                if r.method == "text.team_start" {
                    self.team_error = None;
                    self.team = Some(Session::start(s, ui, r.params()?)?);
                } else {
                    let p: Next = r.params()?;
                    if !self
                        .team
                        .as_ref()
                        .is_some_and(|t| t.root == p.id && t.step == p.step)
                    {
                        return Err(STALE);
                    }
                }
                if let Err(e) = self.start(s, ui, r) {
                    self.team.take();
                    return Err(e);
                }
            }
            "text.loop_open" => {
                if self.active() {
                    return Err(BUSY);
                }
                self.plan = Some(planning::Session::open(s, ui, r.params()?)?);
                return Ok(json!({"ready":true}));
            }
            "text.loop_step" => {
                if self.run.is_some() {
                    return Err(BUSY);
                }
                if let Err(error) = self.start(s, ui, r) {
                    self.plan.take();
                    return Err(error);
                }
                return Ok(json!({"status":"running","id":self.run.as_ref().ok_or(STALE)?.id}));
            }
            "text.loop_result" => {
                r.empty()?;
                let (result, ended) = self.plan.as_mut().ok_or(INVALID)?.poll()?;
                if ended {
                    self.plan.take();
                }
                return Ok(result);
            }
            "text.status" => r.empty()?,
            "text.history" => {
                r.empty()?;
                return Ok(json!({"items":s.with_core(ledger::history)?}));
            }
            "text.project_copy" => {
                let Stop { id } = r.params()?;
                if !valid_id(&id) || self.active() {
                    return Err(INVALID);
                }
                return s.with_core(|db, scope| ledger::project_copy(db, scope, &id));
            }
            "text.stop" => {
                let Stop { id } = r.params()?;
                if !valid_id(&id) {
                    return Err(INVALID);
                }
                let team_stop = self.team.as_ref().is_some_and(|t| t.root == id);
                if team_stop && self.run.is_none() {
                    self.team.take();
                }
                if let Some(run) = self.run.as_ref().filter(|v| {
                    if self.team.is_some() {
                        team_stop
                    } else {
                        v.id == id
                    }
                }) {
                    run.cancel.store(true, Ordering::Release);
                }
                self.settle(s)?;
                if let Some(session) = &mut self.plan {
                    if self.run.is_none() {
                        session.cancel_between_steps(&id);
                    }
                    return Ok(json!({}));
                }
            }
            "text.send" => {
                if self.active() {
                    return Err(BUSY);
                }
                self.start(s, ui, r)?;
            }
            "text.review" => {
                if self.active() {
                    return Err(BUSY);
                }
                let Review { id, accept } = r.params()?;
                if !valid_id(&id) {
                    return Err(INVALID);
                }
                s.with_core(|db, scope| ledger::review(db, scope, &id, accept))?;
            }
            _ => return Err(INVALID),
        }
        self.view(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Submit {
        Submit {
            id: "a".repeat(32),
            text: "今天\n明天".to_string(),
            expected_config_revision: 3,
        }
    }
    #[test]
    fn accepts_only_explicit_single_text_and_current_revision() {
        let mut p = sample();
        assert!(validate(&p, 3).is_ok());
        assert_eq!(validate(&p, 4), Err(STALE));
        for bad in ["", "  ", "a\0b", "a\u{202e}b"] {
            p.text = bad.into();
            assert!(validate(&p, 3).is_err());
        }
        p.text = "a".repeat(inference::MAX_INPUT);
        assert!(validate(&p, 3).is_ok());
        p.text.push('a');
        assert!(validate(&p, 3).is_err());
        for key in [
            "url",
            "approved",
            "model",
            "scope",
            "source_refs",
            "files",
            "billing_source",
            "credentials",
            "history",
            "instructions",
            "tools",
            "board",
            "local_only",
            "max_output_tokens",
        ] {
            let mut v = json!({"id":sample().id,"text":"hello","expected_config_revision":3});
            v[key] = json!(true);
            assert!(serde_json::from_value::<Submit>(v).is_err())
        }
    }
}
