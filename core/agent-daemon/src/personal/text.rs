//! User-confirmed Work messages, team turns and separately authorized project loops.
//! No generic tools, credentials or URLs are accepted from the desktop.
mod context;
mod planning;
use super::team;
use super::{
    channel, deadline, ledger, now,
    oauth::inference::{self, Usage},
    Native, Request, Result, Store, BUSY, CANCEL, CONSENT, INVALID, STALE, TIMEOUT, VAULT,
};
use agent_kernel::model::ModelPort;
use agent_storage::local_tasks::store::{cloud, memory};
#[cfg(test)]
pub(super) use context::{lookup, read_status};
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
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SwitchModel {
    expected_config_revision: u64,
    slug: String,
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
    history_check: Option<Instant>,
    config: u64,
    permit: String,
    preferences: Option<(Vec<String>, String)>,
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
struct Session {
    limit: usize,
    root: String,
    config: u64,
    permit: String,
    expires: Instant,
    check_at: Instant,
    step: usize,
    prompt: String,
    link: Value,
}
impl Session {
    fn start(s: &mut Store, ui: &mut Native, mut r: TeamRequest) -> Result<Self> {
        r.goal.max_repairs.get_or_insert(2);
        let limit = r.goal.limit()?;
        let (account, selected) = target(s)?;
        let root = r.id;
        let prompt = r.goal.initial()?;
        if !valid_id(&root) || s.index.config != r.expected_config_revision {
            return Err(STALE);
        }
        let permit = current_permit(s)?;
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
            limit,
            step: 1,
            prompt,
            link: team::link(&root, &[], None),
            root,
            permit,
            check_at: Instant::now(),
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
        self.check_at = Instant::now() + Duration::from_millis(450);
        self.link = team::link(&self.root, &steps, check);
        self.prompt = prompt;
        Ok(true)
    }
    fn due(&self, now: Instant) -> bool {
        self.step > 1 && (now >= self.check_at || now >= self.expires)
    }
    fn confirmed(&mut self, action: usize, now: Instant) -> Result<bool> {
        if now >= self.expires {
            return Err(TIMEOUT);
        }
        // Native::ask returns the zero-based index of a non-cancel choice.
        match action {
            0 => Ok(true),
            1 => {
                self.check_at = now + Duration::from_secs(2);
                Ok(false)
            }
            _ => Err(CANCEL),
        }
    }
    fn submit(&self) -> Result<Submit> {
        if self.step > self.limit || Instant::now() >= self.expires {
            return Err(TIMEOUT);
        }
        Ok(Submit {
            id: team::turn_id(&self.root, self.step),
            text: self.prompt.clone(),
            expected_config_revision: self.config,
        })
    }
}
fn current_permit(s: &Store) -> Result<String> {
    s.with_core(|db, c| {
        let (space, sid) = c.project.as_ref().ok_or(STALE)?;
        cloud::permit(db, &c.owner, space, sid)
    })
}
fn preferences(s: &Store) -> Result<(Vec<String>, String)> {
    let (space, sid) = s.selected()?;
    s.with_core(|db, c| memory::remote_projection(db, &c.owner, space, sid))
}
fn ordinary_text(text: &str) -> bool {
    !text.starts_with("Centaurus Project Plan ") && !text.starts_with("Centaurus Work Plan ")
}
fn instructions_for(input: &str, prefs: &[String]) -> Result<String> {
    let guidance = super::providers::system_guidance(prefs);
    if guidance.is_empty() {
        return Ok(inference::INSTRUCTIONS.to_owned());
    }
    if input.len() + guidance.len() + 1 > inference::MAX_INPUT {
        return Err(INVALID);
    }
    Ok(format!("{}\n{}", inference::INSTRUCTIONS, guidance))
}
// Read-only disclosure for the embedded plain-text composer. Never create a
// grant here. An initial grant clears previous cloud projections, so only
// the fixed instruction can be offered before that grant.
fn delivery(s: &Store) -> Result<Value> {
    let (account, model) = target(s)?;
    let (space, sid) = s.selected()?;
    s.with_core(|db, c| {
        let _resources = memory::prepare_evidence(db, &c.owner, space)?;
        let tx = db.transaction().map_err(|_| VAULT)?;
        let permit = cloud::permit(&tx, &c.owner, space, sid)?;
        let granted = cloud::allowed(&tx, &c.owner, space, sid, &permit)?;
        let name: String = tx
            .query_row(
                "SELECT name FROM local_spaces WHERE owner_id=? AND space_id=? AND session_id=?",
                [&c.owner, space, sid],
                |row| row.get(0),
            )
            .map_err(|_| STALE)?;
        let (labels, binding) = if granted {
            memory::remote_projection(&tx, &c.owner, space, sid)?
        } else {
            Default::default()
        };
        Ok(json!({
            "name":name,"session":sid.get(..8).ok_or(STALE)?,"granted":granted,
            "permit":permit,"binding":binding,"config":s.index.config,
            "history":context::supported(&tx)?,
            "account":account,"model":model.slug,"instructions":instructions_for("", &labels)?,
            "seconds":inference::TIMEOUT_SECS,"maxBytes":inference::MAX_OUTPUT,
            "fixed":inference::INSTRUCTIONS,"team":team::disclosure()
        }))
    })
}
fn check_access(s: &Store, permit: &str) -> Result<()> {
    s.with_core(|db, c| {
        let (space, sid) = c.project.as_ref().ok_or(STALE)?;
        cloud::allowed(db, &c.owner, space, sid, permit)?
            .then_some(())
            .ok_or(STALE)
    })
}
pub(super) struct HistoryRequest {
    ticket: ledger::HistoryDispatch,
    authorized: Box<dyn FnOnce() -> bool + Send>,
}
impl HistoryRequest {
    pub(super) fn body(self) -> Result<Vec<u8>> {
        if !(self.authorized)() {
            return Err(STALE);
        }
        self.ticket.body()
    }
}
enum Outbound {
    Plain(agent_kernel::model::Dispatch),
    History(HistoryRequest),
}
#[derive(Default)]
pub(super) struct Runtime {
    preview: Option<context::Preview>,
    pub(super) plan_run: Option<(String, String)>,
    foreground: Option<super::Foreground>,
    team: Option<Session>,
    team_error: Option<&'static str>,
    run: Option<Active>,
    plan: Option<planning::Session>,
}
fn target(s: &Store) -> Result<(String, super::store::Choice)> {
    channel::text_enabled()?;
    let reg = s.registration().ok_or(CONSENT)?;
    check_quota(&reg.quota)?;
    Ok((reg.alias.clone(), s.text_model()?.clone()))
}
fn check_quota(last: &str) -> Result<()> {
    match last {
        // A previous 429 is a receipt, not a durable client-side spending cap.
        // The next user-initiated request checks the current provider allowance.
        "limit_reached" | "available" | "unknown" => Ok(()),
        "unavailable" => Err("ERR_PLAN_UNAVAILABLE"),
        _ => Err(STALE),
    }
}
impl Runtime {
    pub fn active(&self) -> bool {
        self.run.is_some() || self.plan.is_some() || self.team.is_some()
    }
    fn view(&mut self, s: &Store) -> Result<Value> {
        let account = s.registration();
        let model = s.text_model().ok();
        let partial = if let Some(r) = &self.run {
            if check_access(s, &r.permit).is_err()
                || r.preferences
                    .as_ref()
                    .is_some_and(|expected| !preferences(s).is_ok_and(|v| &v == expected))
            {
                // Never expose additional streaming text after revocation.
                r.cancel.store(true, Ordering::Release);
                return Err(STALE);
            }
            let draft = r.partial.lock().map_err(|_| VAULT)?;
            json!({"id":self.team.as_ref().map_or(&r.id,|t|&t.root),"partial":if r.cancel.load(Ordering::Acquire){""}else{draft.as_str()},"stopping":r.cancel.load(Ordering::Acquire)})
        } else {
            Value::Null
        };
        let models: Vec<_> = s
            .enabled_models()
            .into_iter()
            .map(|m| json!({"display_name":m.name,"slug":m.slug}))
            .collect();
        Ok(json!({
            "config":s.index.config,
            "account":account.map(|r|&r.alias),
            "model":model.map(|m|&m.slug),
            "model_name":model.map(|m|&m.name),
            "models":models,
            "quota":account.map(|r|r.quota.as_str()).unwrap_or("unknown"),
            "auth":s.index.active.as_ref().map(|a|a.state()).unwrap_or("disconnected"),
            "next":self.team.as_ref().filter(|_|self.run.is_none()).map(|t|json!({"id":t.root,"step":t.step})),
            "teamError":self.team_error.take(),
            "run":partial
        }))
    }
    fn start(&mut self, s: &mut Store, ui: &mut Native, r: Option<&Request>) -> Result<()> {
        self.start_bound(s, ui, r, None)
    }
    fn start_bound(
        &mut self,
        s: &mut Store,
        ui: &mut Native,
        r: Option<&Request>,
        history: Option<context::Preview>,
    ) -> Result<()> {
        let (until, permit) = if let Some(plan) = &self.plan {
            (plan.expires, plan.permit.clone())
        } else if let Some(t) = &self.team {
            (deadline().min(t.expires), t.permit.clone())
        } else {
            (deadline(), current_permit(s)?)
        };
        let (p, decision_for, frame) = match (&self.plan, r) {
            (Some(session), Some(r)) if r.method == "text.loop_step" => {
                let frame = r.params()?;
                (
                    session.prepare(&frame)?,
                    Some(session.source.as_str()),
                    Some(frame),
                )
            }
            (None, None) => (
                match &history {
                    Some(snapshot) => snapshot.submit(),
                    None => self.team.as_ref().ok_or(STALE)?.submit()?,
                },
                None,
                None,
            ),
            (None, Some(r)) if r.method == "text.send" => (r.params()?, None, None),
            _ => return Err(BUSY),
        };
        validate(&p, s.index.config)?;
        if history.is_some()
            || decision_for.is_some()
            || self.team.as_ref().is_some_and(|t| t.step > 1)
        {
            // Never re-open a revoked project grant from an idle daemon tick.
            check_access(s, &permit)?;
        } else {
            s.ensure_send(ui, Some(&permit))?;
        }
        let disclosed = if self.team.is_none() && decision_for.is_none() && ordinary_text(&p.text) {
            Some(preferences(s)?)
        } else {
            None
        };
        let instructions = instructions_for(
            &p.text,
            disclosed.as_ref().map_or(&[], |(v, _)| v.as_slice()),
        )?;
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
            let mut review = json!({"account":account,"model":slug,"text":p.text,
                "instructions":instructions,"seconds":inference::TIMEOUT_SECS,
                "maxBytes":inference::MAX_OUTPUT});
            if let Some(snapshot) = &history {
                snapshot.review(s, ui, &mut review)?;
            }
            if let Some(t) = self.team.as_mut().filter(|t| t.step > 1) {
                // Native choices: 0 cancels, 1 confirms this exact disclosure,
                // 2 defers while hidden. Deferral consumes no turn or reservation.
                let action = ui.ask(
                    "team_send",
                    json!({"id":t.root,"step":t.step,"review":review}),
                    2,
                    until,
                )?;
                if !t.confirmed(action, Instant::now())? {
                    return Ok(());
                }
            } else {
                ui.ask("send", review, 1, until)?;
            }
        }
        // Only the in-memory plan created by the native loop challenge may
        // survive desktop exit. Other dispatches always require a live peer.
        if decision_for.is_some() {
            ui.peer.verify_loop()?;
        } else {
            if !ui.live.load(Ordering::Acquire) {
                return Err(CANCEL);
            }
            ui.peer.verify_send()?;
            if !ui.live.load(Ordering::Acquire) {
                return Err(CANCEL);
            }
        }
        if let Some(expected) = &disclosed {
            if preferences(s)? != *expected {
                return Err(STALE);
            }
        }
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
        let expire = if let Some(t) = &self.team {
            expire.min(t.expires)
        } else if decision_for.is_some() {
            expire.min(until)
        } else {
            expire
        };
        let claim = ledger::Claim {
            id: &p.id,
            text: &p.text,
            model: &slug,
            account: &account,
            instructions: &agent_proto::digest(&instructions),
            now_ms: t,
            decision_for,
            team: self.team.as_ref().map(|t| &t.link),
        };
        let sender = if decision_for.is_some() {
            let (task, run) = self.plan_run.as_ref().ok_or(STALE)?;
            ledger::Sender::Plan(&ui.authority, task, run)
        } else {
            ledger::Sender::Foreground(&ui.authority)
        };
        let (request, key) = if let Some(snapshot) = history {
            snapshot.dispatch(
                s,
                ui,
                &claim,
                &instructions,
                &permit,
                disclosed.as_ref().ok_or(STALE)?,
            )?
        } else {
            s.with_core(|db, scope| {
                ledger::dispatch_checked(
                    db,
                    scope,
                    &claim,
                    None,
                    Some(&permit),
                    disclosed.as_ref().map(|(v, b)| (v.as_slice(), b.as_str())),
                    sender,
                )
            })?
            .map(|(r, k)| (Outbound::Plain(r), k))
            .ok_or("ERR_IDEMPOTENCY_CONFLICT")?
        };
        if decision_for.is_none() && self.foreground.is_none() {
            self.foreground = Some(ui.foreground(key));
        }
        if let (Some(frame), Some(session)) = (frame, self.plan.as_mut()) {
            session.claimed(frame);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let partial = Arc::new(Mutex::new(String::new()));
        let (tx, rx) = mpsc::sync_channel(1);
        self.run = Some(Active {
            id: p.id,
            history_check: matches!(&request, Outbound::History(_)).then(Instant::now),
            config: s.index.config,
            permit,
            preferences: disclosed,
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
            let result = match request {
                // History replies stay private until the settlement revalidates every source.
                Outbound::History(claim) => inference::send_history(&grant, claim, &cancel, |_| {
                    !cancel.load(Ordering::Acquire)
                }),
                Outbound::Plain(request) => super::providers::Subscription {
                    instructions: &instructions,
                    grant: &grant,
                    cancel: &cancel,
                    delta: |piece: &str| {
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
                    },
                }
                .send(request),
            };
            let _ = tx.send(result);
        });
        Ok(())
    }
    pub fn settle(&mut self, s: &mut Store) -> Result<()> {
        let Some(run) = self.run.as_mut() else {
            return Ok(());
        };
        let expired = Instant::now() >= run.expire;
        let stopped = run.cancel.load(Ordering::Acquire);
        let (mut answer, mut err, usage, response_info) = match run.rx.try_recv() {
            Ok(Ok(v)) => (Some(v.text), None, v.usage, v.response_info),
            Ok(Err(e)) => (None, Some(e.code), e.usage, e.response_info),
            Err(mpsc::TryRecvError::Empty) if !expired => {
                if !stopped && run.history_check.is_some_and(|next| Instant::now() >= next) {
                    let live = s.snapshot_for(true, |db, scope| {
                        let (space, _) = scope.project.as_ref().ok_or(STALE)?;
                        agent_storage::local_tasks::store::history::live(
                            db,
                            &scope.owner,
                            space,
                            &run.id,
                        )
                    });
                    if !matches!(live, Ok(true)) {
                        run.cancel.store(true, Ordering::Release);
                    }
                    run.history_check = Some(Instant::now() + Duration::from_secs(1));
                }
                return Ok(());
            }
            Err(_) => (None, Some("ERR_STREAM_WORKER"), Usage::default(), None),
        };
        if expired {
            run.cancel.store(true, Ordering::Release)
        }
        if err == Some("ERR_PLAN_LIMIT") {
            s.restrict("limit_reached")?;
        } else if err.is_none() && s.registration().is_some_and(|r| r.quota == "limit_reached") {
            s.restrict("available")?;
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
            || run
                .preferences
                .as_ref()
                .is_some_and(|expected| !preferences(s).is_ok_and(|v| &v == expected))
            || !s.text_model().is_ok_and(|m| m.endpoint_id == run.endpoint)
            || !s.grant().is_ok_and(|g| {
                g.authorized()
                    && g.scopes.iter().any(|v| v == "resource.invoke")
                    && (g.received_at_ms..g.expires_at_ms).contains(&t)
            })
        {
            err = Some(STALE)
        }
        let mut decision = self.plan.as_ref().map(|session| {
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
            let completed = ledger::finish_bound(
                db,
                scope,
                &run.id,
                state,
                answer.as_deref(),
                err,
                usage,
                response_info.as_deref(),
                t,
                Some(&run.permit),
            )?;
            if state == "completed" && !completed {
                err = Some(STALE);
                answer = None;
                if decision.is_some() {
                    decision = Some(Err(STALE));
                }
            } else if let (Some(_), Some(word)) = (&self.plan, answer.as_deref()) {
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
        if self.team.is_none() {
            self.foreground.take();
        }
        Ok(())
    }
    pub fn disconnect(&mut self, s: &mut Store) -> Result<()> {
        self.preview = None;
        // The lease owns per-turn confirmations. Drop the pending continuation
        // and settle any dispatched turn before this Store serves another lease.
        self.team.take();
        self.foreground.take();
        if let Some(run) = &mut self.run {
            run.cancel.store(true, Ordering::Release);
            run.expire = Instant::now();
        }
        self.settle(s)
    }
    // Only an in-memory, confirmed session can schedule a turn. A status read,
    // restored history entry or renderer-supplied step can never authorize one.
    pub fn tick(&mut self, s: &mut Store, ui: &mut Native) -> Result<()> {
        self.settle(s)?;
        if self.run.is_none() && self.team.as_ref().is_some_and(|t| t.due(Instant::now())) {
            let result = if s.sealed {
                Err(VAULT)
            } else if !ui.live.load(Ordering::Acquire) {
                Err(CANCEL)
            } else {
                self.start(s, ui, None)
            };
            if let Err(e) = result {
                self.team.take();
                self.foreground.take();
                self.team_error = Some(e);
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
                "text.status" | "text.history" | "text.stop"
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
            "text.context" => return self.context(s, ui, r),
            "text.context_send" => return self.context_send(s, ui, r),
            "text.team_start" => {
                if self.run.is_some() {
                    return Err(BUSY);
                }
                self.team_error = None;
                self.team = Some(Session::start(s, ui, r.params()?)?);
                if let Err(e) = self.start(s, ui, None) {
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
                if let Err(error) = self.start(s, ui, Some(r)) {
                    if error != "ERR_DISPATCH_HELD" {
                        self.plan.take();
                    }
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
            "text.delivery" => {
                r.empty()?;
                if self.active() {
                    return Err(BUSY);
                }
                return delivery(s);
            }
            "text.history" => {
                r.empty()?;
                return Ok(json!({"items":s.history()?}));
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
                    self.foreground.take();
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
                self.start(s, ui, Some(r))?;
            }
            "text.switch_model" => {
                if self.active() {
                    return Err(BUSY);
                }
                let SwitchModel {
                    expected_config_revision,
                    slug,
                } = r.params()?;
                if expected_config_revision != s.index.config {
                    return Err(STALE);
                }
                s.activate_saved(&slug)?;
            }
            "text.review" => {
                if self.active() {
                    return Err(BUSY);
                }
                let Review { id, accept } = r.params()?;
                if !valid_id(&id) {
                    return Err(INVALID);
                }
                s.review_text(&id, accept)?;
            }
            _ => return Err(INVALID),
        }
        self.view(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provider_limit_is_a_last_result_not_a_persistent_lock() {
        for previous in ["unknown", "available", "limit_reached"] {
            assert_eq!(check_quota(previous), Ok(()));
        }
        assert_eq!(check_quota("unavailable"), Err("ERR_PLAN_UNAVAILABLE"));
        assert_eq!(check_quota("invalid"), Err(STALE));
    }

    #[test]
    fn plain_text_preferences_are_disclosed_verbatim_and_count_toward_the_limit() {
        assert!(!ordinary_text("Centaurus Project Plan v1\n..."));
        assert!(!ordinary_text("Centaurus Work Plan v2\n..."));
        assert!(ordinary_text("普通输入"));
        assert_eq!(
            instructions_for("普通输入", &[]).unwrap(),
            inference::INSTRUCTIONS
        );
        let prefs = vec!["简洁回答，先给结论".to_string()];
        let instructions = instructions_for("普通输入", &prefs).unwrap();
        assert!(instructions.contains(&prefs[0]) && !instructions.contains("普通输入"));
        assert_eq!(
            instructions_for(&"a".repeat(inference::MAX_INPUT), &prefs),
            Err(INVALID)
        );
    }
    #[test]
    fn deferred_team_prompt_retains_turn_and_never_extends_the_deadline() {
        let now = Instant::now();
        let mut session = Session {
            limit: 7,
            root: "b".repeat(32),
            config: 7,
            permit: "c".repeat(64),
            step: 1,
            prompt: "检查边界".into(),
            link: Value::Null,
            check_at: now,
            expires: now + Duration::from_secs(60),
        };
        assert!(!session.due(now)); // first turn requires an explicit start
        session.step = 2;
        let turn = session.submit().unwrap();
        assert!(session.due(now));
        assert_eq!(session.confirmed(1, now), Ok(false));
        assert!(!session.due(now + Duration::from_secs(1)));
        assert!(session.due(now + Duration::from_secs(2)));
        let retried = session.submit().unwrap();
        assert_eq!((turn.id, turn.text), (retried.id, retried.text));
        assert_eq!(session.confirmed(2, now), Err(CANCEL));
        assert_eq!(session.confirmed(0, now + Duration::from_secs(2)), Ok(true));
        let near = now + Duration::from_secs(59);
        assert_eq!(session.confirmed(1, near), Ok(false));
        let limit = now + Duration::from_secs(60);
        assert!(session.due(limit));
        assert_eq!(session.confirmed(0, limit), Err(TIMEOUT));
        session.expires = now;
        assert!(matches!(session.submit(), Err(TIMEOUT)));
    }
    #[test]
    fn renderer_cannot_supply_a_turn_or_approval() {
        let goal = json!({"text":"任务","required":"","source":"","cases":[]});
        let request = json!({"id":"d".repeat(32),"expected_config_revision":3,"goal":goal});
        assert!(serde_json::from_value::<TeamRequest>(request.clone()).is_ok());
        for field in ["step", "confirmed", "permit", "next", "model"] {
            let mut forged = request.clone();
            forged[field] = json!(2);
            assert!(serde_json::from_value::<TeamRequest>(forged).is_err());
        }
    }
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
