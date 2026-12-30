//! A native approval has no serialization or boolean approval API. The worker
//! freezes its checked request before enqueueing. Only the FIFO head may mint a
//! challenge, and the recipient must consume the original, private envelope.
use super::super::registry::{self, Grant};
use super::*;
use sha2::{Digest, Sha256};

const ACTION: &str = "ClientPairing";
const EXPLANATION: u64 = 1;
const RESOURCE: u64 = 2;
mod catalog;
use catalog::{label, word, words, Text, LOCALES};
pub(super) fn chrome(locale: &str) -> Result<[&'static str; 3]> {
    let i = catalog::language(locale)?;
    Ok([label("title", i)?, label("cancel", i)?, label("accept", i)?])
}
pub(crate) fn capabilities(checklist: bool, history: bool, scoped: bool) -> &'static str {
    if scoped && checklist && history {
        "session.describe,client.revoke,checklist.local.v1,agent_dispatch_gate_v1,conversation.find,project.snapshot,events.next,events.cancel"
    } else if checklist && history {
        "session.describe,client.revoke,checklist.local.v1,agent_dispatch_gate_v1,conversation.find"
    } else if checklist {
        "session.describe,client.revoke,checklist.local.v1,agent_dispatch_gate_v1"
    } else {
        "session.describe,client.revoke"
    }
}
mod bot;
mod bot_model;
mod learning;
pub(crate) use bot_model::BotModel;
mod task;
pub use task::LocalDecision;
const ROLE: &str = "runtime.native.v1";
const MAX_AGE: u64 = 120_000;
pub struct Pairing<'a> {
    pub project: Option<(&'a str, &'a str)>,
    pub instance_epoch: &'a str,
    pub connection_id: &'a str,
    pub proof: &'a str,
    pub workspace: &'a str,
    pub pid: u32,
    pub public_key: &'a str,
    pub restore: Option<&'a Grant>,
    pub current: Option<&'a Grant>,
    pub valid_until: i64,
}

// Match the R1 field encoding, never the order of an arbitrary JSON object.
struct Hash(Sha256);
impl Hash {
    fn new(domain: &str) -> Self {
        let mut h = Self(Sha256::new());
        h.text(domain);
        h
    }
    fn text(&mut self, s: &str) -> &mut Self {
        self.0.update((s.len() as u32).to_be_bytes());
        self.0.update(s.as_bytes());
        self
    }
    fn number(&mut self, n: u64) -> &mut Self {
        self.0.update(n.to_be_bytes());
        self
    }
    fn flag(&mut self, b: bool) -> &mut Self {
        self.0.update([u8::from(b)]);
        self
    }
    fn list(&mut self, len: usize) -> &mut Self {
        self.0.update((len as u32).to_be_bytes());
        self
    }
    fn finish(self) -> String {
        format!("{:x}", self.0.finalize())
    }
}

struct Request {
    action: &'static str,
    target: &'static str,
    project: Option<String>,
    policy: u64,
    control: Option<u64>,
    instance_epoch: String,
    connection_id: String,
    // An initial pairing has no registration or principal. Use its unique
    // application and proof references, never an empty or trusted client ID.
    registration_or_application: String,
    subject_ref: String,
    workspace_ref: String,
    operation_digest: String,
    auth_epoch: u64,
    target_digest: String,
    input_digest: String,
}
impl Request {
    fn encode(&self, h: &mut Hash) {
        h.text(&self.instance_epoch)
            .text(&self.connection_id)
            .number(1) // one intent per nonce, connection epoch starts at 1
            .text(&self.registration_or_application)
            .text(&self.subject_ref)
            .text(&self.workspace_ref)
            .flag(self.project.is_some());
        if let Some(p) = &self.project {
            h.text(p);
        }
        h.text(self.action)
            .text(&self.operation_digest)
            .number(self.auth_epoch)
            .number(self.policy)
            .flag(self.control.is_some());
        if let Some(e) = self.control {
            h.number(e);
        }
        h.text(self.target)
            .text(&self.target_digest)
            .text(&self.input_digest)
            .flag(false); // no candidate
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Risk {
    id: &'static str,
    kind: &'static str,
    value_digest: String,
}
impl Risk {
    fn encode(&self, h: &mut Hash) {
        h.text(self.id).text(self.kind).text(&self.value_digest);
    }
}

// The order and types belong to the action, independent from the wording.
const SCHEMA: &[(&str, &str)] = &[
    ("caller", "pid"),
    ("beneficiary", "role"),
    ("project", "scope"),
    ("action", "mode"),
    ("authorization_delta", "grant"),
    ("destination", "workspace"),
    ("outbound", "none"),
    ("billing", "none"),
    ("cost_limit", "zero"),
    ("call_limit", "zero"),
    ("consequence", "local_write"),
    ("background", "none"),
    ("read_scope", "scope"),
    ("capabilities", "actions"),
    ("public_key", "sha256"),
    ("valid_until", "utc_ms"),
    ("confirmation_until", "utc_ms"),
];
struct Row {
    risk: Risk,
    value: Text,
}
struct Disclosure {
    language: usize,
    request: Request,
    rows: Vec<Row>,
    expires_at: u64,
}

fn utc(ms: u64) -> Result<String> {
    let t = time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .map_err(|_| DENIED)?;
    Ok(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} UTC",
        t.year(),
        t.month() as u8,
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.millisecond()
    ))
}
fn now() -> Result<u64> {
    registry::now()?.try_into().map_err(|_| DENIED)
}

impl Pairing<'_> {
    fn freeze(self) -> Result<Disclosure> {
        self.freeze_for(false)
    }
    fn freeze_for(self, app: bool) -> Result<Disclosure> {
        let valid_until = u64::try_from(self.valid_until).map_err(|_| DENIED)?;
        let start = now()?;
        if self.pid == 0
            || self.public_key.is_empty()
            || valid_until <= start
            || !agent_proto::local_tasks::hex(self.instance_epoch, 32)
            || !agent_proto::local_tasks::hex(self.connection_id, 64)
            || !agent_proto::local_tasks::hex(self.proof, 64)
            || !agent_proto::local_tasks::hex(self.workspace, 64)
        {
            return Err(DENIED);
        }
        let expires_at = valid_until.min(start + MAX_AGE);
        let key_hash = agent_proto::sha256(self.public_key.as_bytes());
        let restore = self.restore.is_some();
        let application = random(16)?;
        let role = if app {
            "centaurus.desktop.v1"
        } else if self.project.is_some() {
            "runtime.project.v1"
        } else {
            ROLE
        };
        let checklist = !app && self.restore.is_none_or(|g| g.checklist);
        let history = checklist && self.restore.is_none_or(|g| g.history);
        let scope = if app {
            "settings.locale"
        } else if history {
            "owned.local.checklists,owned.local.history.read"
        } else if checklist {
            "owned.local.checklists"
        } else {
            "[]"
        };
        let permissions = if app {
            "settings.locale.get,settings.locale.set,settings.locale.changed,operation.get,client.revoke"
        } else {
            capabilities(checklist, history, self.project.is_some())
        };
        let project = self.project.map(|(id, _)| id);
        if self
            .current
            .is_some_and(|g| g.project.as_deref() != project)
        {
            return Err(DENIED);
        }
        let (scope_id, description) = if let Some((id, name)) = self.project {
            if app
                || !history
                || !agent_proto::local_tasks::hex(id, 32)
                || name.trim().is_empty()
                || name.chars().any(|c| {
                    c.is_control() || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                })
            {
                return Err(DENIED);
            }
            (
                agent_proto::digest(&(scope, id, name)),
                words("project.only", &[id, name])?,
            )
        } else {
            (
                scope.to_owned(),
                word(if app {
                    "app.scope"
                } else if checklist {
                    "projects"
                } else {
                    "no.projects"
                })?,
            )
        };
        let mut target = Hash::new("client-pairing-v1");
        target
            .text(&application)
            .text(self.proof)
            .text(if app { "Application" } else { "Workspace" })
            .text(self.workspace)
            .text(self.instance_epoch)
            .text(role)
            .text(self.public_key)
            .text(&scope_id)
            .text(permissions)
            .number(valid_until)
            .flag(restore)
            .flag(self.current.is_some());
        if let Some(g) = self.current {
            if g.epoch < 1
                || !agent_proto::local_tasks::hex(&g.id, 32)
                || !matches!(g.state.as_str(), "active" | "frozen")
            {
                return Err(DENIED);
            }
            target
                .text(&g.id)
                .number(g.epoch as u64)
                .text(&g.state)
                .number(g.until as u64);
        }
        let (mode, delta, id, epoch) = if let Some(g) = self.restore {
            if self.current != Some(g) || g.state != "frozen" || g.until != self.valid_until {
                return Err(DENIED);
            }
            (
                word("restore")?,
                words("restore.delta", &[&g.id, &g.epoch.to_string()])?,
                g.id.clone(),
                g.epoch as u64,
            )
        } else {
            let delta = match self.current {
                Some(g) => words("replace.delta", &[&g.id, &g.epoch.to_string()])?,
                None => word("new.delta")?,
            };
            (
                word(if app { "app.pair" } else { "pair" })?,
                delta,
                application,
                0,
            )
        };
        let target_digest = target.finish();
        let request = Request {
            action: ACTION,
            target: ACTION,
            project: project.map(str::to_owned),
            policy: 1,
            control: None,
            instance_epoch: self.instance_epoch.into(),
            connection_id: self.connection_id.into(),
            registration_or_application: id,
            subject_ref: key_hash.clone(),
            workspace_ref: self.workspace.into(),
            operation_digest: self.proof.into(),
            auth_epoch: epoch,
            target_digest: target_digest.clone(),
            input_digest: key_hash.clone(),
        };
        let values = [
            (
                self.pid.to_string(),
                words("client", &[&self.pid.to_string()])?,
            ),
            (role.into(), word("user.client")?),
            (scope_id, description),
            (if restore { "restore" } else { "pair" }.into(), mode),
            (target_digest, delta),
            (
                self.workspace.into(),
                words(
                    if app { "app.destination" } else { "instance" },
                    &[self.workspace],
                )?,
            ),
            ("none".into(), word("none")?),
            ("none".into(), word("free")?),
            ("0".into(), "0".into()),
            ("0".into(), word("calls")?),
            (
                "local_write".into(),
                word(if app { "app.effect" } else { "pair.effect" })?,
            ),
            ("none".into(), word("none")?),
            (
                scope.into(),
                word(if app {
                    "app.read"
                } else if history {
                    "scope.history"
                } else if checklist {
                    "scope.tasks"
                } else {
                    "scope.status"
                })?,
            ),
            (
                permissions.into(),
                word(if app {
                    "app.actions"
                } else if self.project.is_some() {
                    "actions.events"
                } else if history {
                    "actions.history"
                } else if checklist {
                    "actions.tasks"
                } else {
                    "actions.status"
                })?,
            ),
            (key_hash.clone(), key_hash.into()),
            (valid_until.to_string(), utc(valid_until)?.into()),
            (expires_at.to_string(), utc(expires_at)?.into()),
        ];
        if values.len() != SCHEMA.len() {
            return Err(DENIED);
        }
        let rows = values
            .into_iter()
            .zip(SCHEMA.iter().copied())
            .map(|((original, value), (id, kind))| {
                let mut h = Hash::new("value-v1");
                h.text(&original);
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
        Ok(Disclosure {
            language: 0,
            request,
            rows,
            expires_at,
        })
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Manifest {
    action: &'static str,
    explanation_version: u64,
    required: Vec<(&'static str, &'static str)>,
    parameter_schema_digest: String,
    originals_digest: String,
    requested_locale: &'static str,
    effective_locale: &'static str,
    fallback: bool,
    resource_version: u64,
    bundle_digest: String,
}
impl Manifest {
    fn encode(&self, h: &mut Hash) {
        h.text(self.action)
            .number(self.explanation_version)
            .list(self.required.len());
        for (id, _) in &self.required {
            h.text(id);
        }
        h.text(&self.parameter_schema_digest)
            .text(&self.originals_digest)
            .text(self.requested_locale)
            .text(self.effective_locale)
            .flag(self.fallback)
            .number(self.resource_version)
            .text(&self.bundle_digest);
    }
}
impl Disclosure {
    fn layout(&self) -> &'static [(&'static str, &'static str)] {
        if self.request.action == ACTION {
            SCHEMA
        } else if bot::target(self.request.action).is_some() {
            bot::FIELDS
        } else if matches!(self.request.action, "history.correct" | "history.withdraw") {
            learning::HISTORY_FIELDS
        } else if learning::target(self.request.action).is_some() {
            learning::FIELDS
        } else if bot_model::owns(self.request.action) {
            bot_model::FIELDS
        } else {
            task::layout()
        }
    }
    fn digest(&self, domain: &str) -> String {
        let mut h = Hash::new(domain);
        h.list(self.rows.len());
        for row in &self.rows {
            row.risk.encode(&mut h);
        }
        h.finish()
    }
    fn manifest(&self) -> Result<Manifest> {
        let fields = self.layout();
        if self.rows.len() != fields.len() || self.language >= LOCALES.len() {
            return Err(DENIED);
        }
        // Fallback is confined to a missing translation. Unknown keys, schema
        // failures or an incomplete baseline cannot authorize the action.
        let complete = |i: usize| -> Result<bool> {
            let mut complete = true;
            for key in ["title", "cancel", "accept"] {
                complete &= !label(key, i)?.is_empty()
            }
            for (row, &(id, kind)) in self.rows.iter().zip(fields) {
                if row.risk.id != id || row.risk.kind != kind {
                    return Err(DENIED);
                }
                complete &= !row.value.0[i].trim().is_empty() && !label(id, i)?.is_empty();
            }
            Ok(complete)
        };
        if !complete(0)? {
            return Err(DENIED);
        }
        let index = if complete(self.language)? {
            self.language
        } else {
            0
        };
        let mut schema = Hash::new("parameters-v1");
        let mut bundle = Hash::new("bundle-v1");
        schema.list(fields.len());
        bundle
            .text(self.request.action)
            .number(EXPLANATION)
            .number(RESOURCE)
            .text(LOCALES[index])
            .text(catalog::fingerprint());
        for key in chrome(LOCALES[index])? {
            bundle.text(key);
        }
        bundle.list(fields.len());
        for &(id, kind) in fields {
            schema.text(id).text(kind);
            bundle.text(id).text(label(id, index)?);
        }
        Ok(Manifest {
            action: self.request.action,
            explanation_version: EXPLANATION,
            required: fields.to_vec(),
            parameter_schema_digest: schema.finish(),
            originals_digest: self.digest("originals-v1"),
            requested_locale: LOCALES[self.language],
            effective_locale: LOCALES[index],
            fallback: index != self.language,
            resource_version: RESOURCE,
            bundle_digest: bundle.finish(),
        })
    }
    fn render(&self, manifest: &Manifest) -> Result<String> {
        if self.manifest()? != *manifest {
            return Err(DENIED);
        }
        let i = catalog::language(manifest.effective_locale)?;
        let mut lines = Vec::with_capacity(self.rows.len());
        for row in &self.rows {
            let value = &row.value.0[i];
            if value.contains(['\r', '\n', '\0']) {
                return Err(DENIED);
            }
            lines.push(format!("{}　{}", label(row.risk.id, i)?, value));
        }
        Ok(lines.join("\r\n"))
    }
    fn shown(&self, manifest: &Manifest, text: &str) -> Result<Vec<Shown>> {
        if text != self.render(manifest)? {
            return Err(DENIED);
        }
        let mut records = Vec::with_capacity(self.rows.len());
        for (row, line) in self.rows.iter().zip(text.split("\r\n")) {
            records.push(Shown {
                risk: row.risk.clone(),
                rendered_text_digest: agent_proto::sha256(line.as_bytes()),
            });
        }
        if records.len() != self.rows.len() {
            return Err(DENIED);
        }
        Ok(records)
    }
}

struct Challenge {
    challenge_id: String,
    nonce: String,
    confirmer_session: String,
    window_nonce: String,
    manifest: Manifest,
    risk_digest: String,
    issued_at: u64,
    expires_at: u64,
}
impl Challenge {
    fn issue(intent: &Disclosure, session: &str) -> Result<Self> {
        let issued_at = now()?;
        if issued_at >= intent.expires_at {
            return Err(DENIED);
        }
        Ok(Self {
            challenge_id: random(16)?,
            nonce: random(32)?,
            confirmer_session: session.into(),
            window_nonce: random(16)?,
            manifest: intent.manifest()?,
            risk_digest: intent.digest("risk-v1"),
            issued_at,
            expires_at: intent.expires_at,
        })
    }
    fn digest(&self, request: &Request) -> String {
        let mut h = Hash::new("challenge-v1");
        h.text(&self.challenge_id)
            .text(&self.nonce)
            .text(&self.confirmer_session)
            .text(&self.window_nonce);
        request.encode(&mut h);
        self.manifest.encode(&mut h);
        h.text(&self.risk_digest)
            .number(self.issued_at)
            .number(self.expires_at);
        h.finish()
    }
}
#[derive(PartialEq, Eq)]
struct Shown {
    risk: Risk,
    rendered_text_digest: String,
}
struct Presentation {
    challenge_id: String,
    confirmer_session: String,
    window_nonce: String,
    decision: bool,
    manifest: Manifest,
    shown: Vec<Shown>,
    originals_digest: String,
    layout_complete: bool,
    at_bottom: bool,
    gesture_kind: Input,
    gesture_seq: u64,
    presentation_digest: String,
}
impl Presentation {
    fn digest(&self, c: &Challenge, request: &Request) -> String {
        let mut h = Hash::new("presentation-v1");
        h.text(&c.digest(request))
            .text(if self.decision { "accept" } else { "cancel" });
        self.manifest.encode(&mut h);
        h.list(self.shown.len());
        for row in &self.shown {
            row.risk.encode(&mut h);
            h.text(&row.rendered_text_digest);
        }
        h.text(&self.originals_digest)
            .flag(self.layout_complete)
            .flag(self.at_bottom)
            .text(match self.gesture_kind {
                Input::Mouse => "mouse",
                Input::Space => "space",
            })
            .number(self.gesture_seq);
        h.finish()
    }
    fn from_window(
        intent: &Disclosure,
        c: &Challenge,
        readback: Readback,
        seq: u64,
    ) -> Result<Self> {
        let manifest = intent.manifest()?;
        let mut result = Self {
            challenge_id: c.challenge_id.clone(),
            confirmer_session: c.confirmer_session.clone(),
            window_nonce: c.window_nonce.clone(),
            decision: true,
            shown: intent.shown(&manifest, &readback.text)?,
            originals_digest: manifest.originals_digest.clone(),
            manifest,
            layout_complete: true,
            at_bottom: true,
            gesture_kind: readback.input,
            gesture_seq: seq,
            presentation_digest: String::new(),
        };
        result.presentation_digest = result.digest(c, &intent.request);
        Ok(result)
    }
}

// Not Clone or Deserialize. Only the queue head can fill this one-shot channel.
pub struct Receipt {
    intent: Disclosure,
    challenge: Challenge,
    presentation: Presentation,
    live: Arc<AtomicBool>,
    until: Instant,
    sequence: u64,
    session: String,
    invalidated: Arc<AtomicBool>,
}
impl Receipt {
    pub fn approved(self) -> bool {
        self.intent.request.action == ACTION && self.valid()
    }
    fn valid(&self) -> bool {
        self.approved_at(now().unwrap_or(u64::MAX))
            && self.live.load(Ordering::Acquire)
            && !self.invalidated.load(Ordering::Acquire)
    }
    fn approved_at(&self, now: u64) -> bool {
        let c = &self.challenge;
        let p = &self.presentation;
        let intent = &self.intent;
        if !p.decision
            || !p.at_bottom
            || !p.layout_complete
            || self.sequence == 0
            || self.sequence != p.gesture_seq
            || self.session != p.confirmer_session
            || c.confirmer_session != p.confirmer_session
            || c.challenge_id != p.challenge_id
            || c.window_nonce != p.window_nonce
            || c.manifest != p.manifest
            || c.manifest.originals_digest != p.originals_digest
            || c.risk_digest != intent.digest("risk-v1")
            || c.expires_at != intent.expires_at
            || c.issued_at > now
            || c.expires_at <= now
            || c.expires_at - c.issued_at > MAX_AGE
            || Instant::now() >= self.until
        {
            return false;
        }
        let Ok(text) = intent.render(&c.manifest) else {
            return false;
        };
        intent
            .shown(&c.manifest, &text)
            .is_ok_and(|expected| expected == p.shown)
            && p.presentation_digest == p.digest(c, &intent.request)
    }
}

pub(super) struct Pending {
    intent: Disclosure,
    live: Arc<AtomicBool>,
    until: Instant,
    reply: SyncSender<Receipt>,
}
impl Pending {
    pub(super) fn live(&self) -> bool {
        self.live.load(Ordering::Acquire) && Instant::now() < self.until
    }
    pub(super) fn pop(
        self,
        session: &str,
        seq: u64,
        display: &Display,
        invalidated: &Arc<AtomicBool>,
        language: usize,
    ) -> Result<()> {
        let Self {
            mut intent,
            live,
            until,
            reply,
        } = self;
        if !live.load(Ordering::Acquire) || Instant::now() >= until {
            return Ok(());
        }
        intent.language = language;
        let challenge = Challenge::issue(&intent, session)?;
        let q = Question {
            chrome: chrome(challenge.manifest.effective_locale)?,
            text: intent.render(&challenge.manifest)?,
            live: live.clone(),
            until,
        };
        if !valid(&q) {
            return Ok(());
        }
        let Some(readback) = display.show(&q) else {
            return Ok(());
        };
        if valid(&q) {
            let presentation = Presentation::from_window(&intent, &challenge, readback, seq)?;
            let _ = reply.try_send(Receipt {
                intent,
                challenge,
                presentation,
                live,
                until,
                sequence: seq,
                session: session.into(),
                invalidated: invalidated.clone(),
            });
        }
        Ok(())
    }
}

impl Lite {
    pub(crate) fn set_locale(&self, locale: &str) {
        if let Ok(i) = catalog::language(locale) {
            self.fifo.locale.store(i, Ordering::Release)
        }
    }
    pub(crate) fn application_pairing(
        &self,
        pair: Pairing<'_>,
        live: Arc<AtomicBool>,
        until: Instant,
    ) -> Result<Receiver<Receipt>> {
        self.request(pair.freeze_for(true)?, live, until)
    }
    pub(crate) fn desktop_pairing(
        &self,
        pair: Pairing<'_>,
        registration: &str,
        live: Arc<AtomicBool>,
        until: Instant,
    ) -> Result<Receiver<Receipt>> {
        if pair.current.is_some()
            || pair.restore.is_some()
            || !agent_proto::local_tasks::hex(registration, 32)
        {
            return Err(DENIED);
        }
        let pid = pair.pid.to_string();
        let mut item = pair.freeze()?;
        let mut target = Hash::new("desktop-pairing-v1");
        target
            .text(&item.request.target_digest)
            .text(registration)
            .text("owned.local.checklists.read")
            .text("conversation.find")
            .text("desktop.handoff");
        item.request.target_digest = target.finish();
        item.request.registration_or_application = registration.to_owned();
        for (key, value) in [
            ("caller", words("desktop.client", &[&pid])?),
            ("beneficiary", word("desktop.user")?),
            ("project", word("projects")?),
            ("action", word("desktop.action")?),
            ("authorization_delta", word("desktop.delta")?),
            ("consequence", word("desktop.effect")?),
            ("read_scope", word("desktop.read")?),
            ("capabilities", word("desktop.actions")?),
        ] {
            let row = item
                .rows
                .iter_mut()
                .find(|row| row.risk.id == key)
                .ok_or(DENIED)?;
            let mut h = Hash::new("value-v1");
            h.text(key).text(&value.0[0]);
            row.risk.value_digest = h.finish();
            row.value = value;
        }
        self.request(item, live, until)
    }

    pub fn pairing(
        &self,
        pair: Pairing<'_>,
        live: Arc<AtomicBool>,
        until: Instant,
    ) -> Result<Receiver<Receipt>> {
        self.request(pair.freeze()?, live, until)
    }
    fn request(
        &self,
        intent: Disclosure,
        live: Arc<AtomicBool>,
        until: Instant,
    ) -> Result<Receiver<Receipt>> {
        let left = intent.expires_at.checked_sub(now()?).ok_or(DENIED)?;
        let until = until.min(Instant::now() + Duration::from_millis(left));
        let (reply, rx) = mpsc::sync_channel(1);
        self.enqueue(Job::Pair(Box::new(Pending {
            intent,
            live,
            until,
            reply,
        })))?;
        Ok(rx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const EPOCH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const CONNECTION: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const PROOF: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
    const WORKSPACE: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

    fn pair() -> Pairing<'static> {
        Pairing {
            project: None,
            instance_epoch: EPOCH,
            connection_id: CONNECTION,
            proof: PROOF,
            workspace: WORKSPACE,
            pid: 17,
            public_key: "test-public-key",
            restore: None,
            current: None,
            valid_until: registry::now().unwrap() + registry::TTL,
        }
    }
    fn ask(ui: &Lite) -> Receiver<Receipt> {
        ui.pairing(
            pair(),
            Arc::new(AtomicBool::new(true)),
            Instant::now() + Duration::from_secs(15),
        )
        .unwrap()
    }
    #[test]
    fn frozen_presentation() {
        let ui = Lite::spawn(|q| {
            assert_eq!(q.text.split("\r\n").count(), SCHEMA.len());
            assert!(q.text.contains("费用上限　0") && q.text.contains("模型调用上限　0 次"));
            true
        })
        .unwrap();
        let read = || ask(&ui).recv_timeout(Duration::from_secs(5)).unwrap();
        let initial = ask(&ui);
        let r = initial.recv().unwrap();
        assert!(initial.try_recv().is_err());
        assert!(!r.approved_at(r.challenge.expires_at));
        assert!(r.approved());
        for mutate in [
            (|r: &mut Receipt| r.presentation.at_bottom = false) as fn(&mut Receipt),
            |r| r.presentation.layout_complete = false,
            |r| r.presentation.decision = false,
            |r| r.presentation.confirmer_session.clear(),
            |r| r.presentation.window_nonce.clear(),
            |r| r.presentation.challenge_id.clear(),
            |r| r.presentation.gesture_seq += 1,
            |r| r.presentation.presentation_digest.clear(),
            |r| r.presentation.shown[0].rendered_text_digest.clear(),
            |r| r.presentation.shown.swap(2, 4),
            |r| {
                r.presentation.shown.pop();
            },
            |r| r.intent.request.workspace_ref.clear(),
            |r| r.intent.request.operation_digest.clear(),
            |r| r.intent.rows[8].value = "未知".into(),
            |r| r.live.store(false, Ordering::Release),
            |r| r.until = Instant::now(),
        ] {
            let mut r = read();
            mutate(&mut r);
            assert!(!r.approved());
        }
        let mut a = read();
        a.presentation = read().presentation;
        assert!(!a.approved());
        let outstanding = read();
        drop(ui);
        assert!(!outstanding.approved());
    }
    #[test]
    fn changing_language_does_not_reissue_or_retranslate_a_live_confirmation() {
        let ui = Lite::automated().unwrap();
        for (lang, cost, button) in [
            ("en", "Cost limit　0", "Confirm"),
            ("zh-TW", "費用上限　0", "確認並繼續"),
            ("zh-CN", "费用上限　0", "确认并继续"),
        ] {
            ui.set_locale(lang);
            let receipt = ask(&ui).recv_timeout(Duration::from_secs(7)).unwrap();
            ui.set_locale(if lang == "en" { "zh-TW" } else { "en" });
            let m = &receipt.challenge.manifest;
            assert_eq!(m.effective_locale, lang);
            assert_eq!(m.requested_locale, lang);
            assert!(!m.fallback);
            assert_eq!(chrome(lang).unwrap()[2], button);
            assert!(receipt.intent.render(m).unwrap().contains(cost));
            assert!(receipt.approved());
        }
    }
    #[test]
    fn missing_translation_falls_back_as_a_group_but_unknown_risks_block() {
        let mut intent = pair().freeze_for(true).unwrap();
        intent.language = 1;
        let manifest = intent.manifest().unwrap();
        let english = intent.render(&manifest).unwrap();
        assert!(english.contains("application language"));
        assert!(!english.contains("checklist"));
        intent.rows[2].value.0[1].clear();
        assert!(intent.render(&manifest).is_err());
        let m = intent.manifest().unwrap();
        assert!(m.fallback && m.requested_locale == "en" && m.effective_locale == "zh-CN");
        let body = intent.render(&m).unwrap();
        assert!(
            body.contains("费用上限　0") && body.contains("应用语言") && !body.contains("Caller")
        );
        intent.language = 2;
        intent.rows[2].value.0[2] = "　 ".into();
        let m = intent.manifest().unwrap();
        assert!(m.fallback && m.requested_locale == "zh-TW" && m.effective_locale == "zh-CN");
        assert_eq!(intent.render(&m).unwrap(), body);
        intent.rows[2].value.0[0] = "　 ".into();
        assert!(intent.manifest().is_err());
        let mut unknown = pair().freeze().unwrap();
        unknown.rows[8].risk.id = "hidden_fee";
        assert!(unknown.manifest().is_err());
    }
    #[test]
    fn incompatible_lite_manifest_never_confirms() {
        let intent = pair().freeze().unwrap();
        for mutate in [
            (|m: &mut Manifest| m.explanation_version = 0) as fn(&mut Manifest),
            |m| m.action = "task.submit",
            |m| m.resource_version = 0,
            |m| m.bundle_digest.clear(),
            |m| m.parameter_schema_digest.clear(),
            |m| m.required[0].0 = "unknown",
            |m| m.required[8].1 = "unknown",
            |m| m.required.swap(1, 2),
            |m| m.effective_locale = "en",
            |m| m.originals_digest.clear(),
        ] {
            let mut m = intent.manifest().unwrap();
            mutate(&mut m);
            assert_eq!(intent.render(&m).unwrap_err(), DENIED);
        }
        let ui = Lite::automated().unwrap();
        let mut r = ask(&ui).recv().unwrap();
        // Even a self-consistent digest for an older bundle must fail the
        // independent rebuild against this executable's pinned resources.
        r.challenge.manifest.explanation_version = 0;
        r.presentation.manifest = r.challenge.manifest.clone();
        r.presentation.presentation_digest = r.presentation.digest(&r.challenge, &r.intent.request);
        assert!(!r.approved());
        let fresh = ask(&ui).recv().unwrap();
        assert!(matches!(fresh.presentation.gesture_kind, Input::Mouse));
        assert!(fresh.approved());
    }
    #[test]
    fn scoped_pairing_discloses_only_the_selected_project_in_each_locale() {
        let mut intent = Pairing {
            project: Some((EPOCH, "Example")),
            ..pair()
        }
        .freeze()
        .unwrap();
        for language in 0..3 {
            intent.language = language;
            let rendered = intent.render(&intent.manifest().unwrap()).unwrap();
            assert!(rendered.contains(EPOCH) && rendered.contains("Example"));
            assert!(rendered.contains(["变更提示", "change notices", "變更提示"][language]));
        }
        assert!(Pairing {
            project: Some((EPOCH, "invisible\u{202e}scope")),
            ..pair()
        }
        .freeze()
        .is_err());
    }
    #[test]
    fn restore_keeps_original_authority_and_deadline() {
        let grant = Grant {
            project: None,
            history: false,
            checklist: true,
            id: EPOCH.into(),
            epoch: 5,
            until: registry::now().unwrap() + 60_000,
            state: "frozen".into(),
        };
        let restoring = || Pairing {
            restore: Some(&grant),
            current: Some(&grant),
            valid_until: grant.until,
            ..pair()
        };
        let intent = restoring().freeze().unwrap();
        assert_eq!(intent.expires_at, grant.until as u64);
        assert_eq!(intent.request.auth_epoch, 5);
        assert_eq!(intent.request.registration_or_application, EPOCH);
        assert!(intent
            .render(&intent.manifest().unwrap())
            .unwrap()
            .contains("上次异常退出"));
        assert!(Pairing {
            valid_until: grant.until + 1,
            ..restoring()
        }
        .freeze()
        .is_err());
        assert!(Pairing {
            current: None,
            ..restoring()
        }
        .freeze()
        .is_err());
        let ui = Lite::spawn(|_| false).unwrap();
        assert!(ask(&ui).recv().is_err());
    }
}
