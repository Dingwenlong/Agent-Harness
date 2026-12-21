//! Short-lived plan choices belong to one authenticated desktop lease.
//! A row ticket locates a daemon-owned model. It is never send authority.
use super::{
    channel, deadline, id, json, now, oauth, Native, Request, Result, Store, Value, CONSENT,
    INVALID, STALE, TIMEOUT, UNBOUND,
};
use serde::Deserialize;
use std::time::Instant;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    expected_config_revision: u64,
    ticket: String,
}

pub(super) struct Catalog {
    revision: u64,
    generation: (usize, u64),
    start_ms: i64,
    expires_ms: i64,
    deadline: Instant,
    rows: Vec<(String, oauth::Model)>,
}

impl Catalog {
    pub(super) fn new(
        s: &Store,
        models: Vec<oauth::Model>,
        start_ms: i64,
        until: Instant,
        grant_expiry: i64,
    ) -> Result<Self> {
        let rows = models
            .into_iter()
            .map(|m| Ok((id()?, m)))
            .collect::<Result<_>>()?;
        let catalog = Self {
            revision: s.index.config,
            generation: s.plan_generation().ok_or(CONSENT)?,
            start_ms,
            expires_ms: grant_expiry.min(start_ms + 120_000),
            deadline: until,
            rows,
        };
        catalog.check(s)?;
        Ok(catalog)
    }

    fn check(&self, s: &Store) -> Result<()> {
        if self.revision != s.index.config || Some(self.generation) != s.plan_generation() {
            return Err(STALE);
        }
        if Instant::now() >= self.deadline || !(self.start_ms..self.expires_ms).contains(&now()?) {
            return Err(TIMEOUT);
        }
        Ok(())
    }

    fn take(&mut self, s: &Store, request: &Request) -> Result<oauth::Model> {
        let selection: Selection = request.params()?;
        if selection.ticket.len() != 32
            || !selection
                .ticket
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(INVALID);
        }
        self.check(s)?;
        if self.revision != selection.expected_config_revision {
            return Err(STALE);
        }
        let (ticket, model) = self
            .rows
            .iter_mut()
            .find(|r| r.0 == selection.ticket)
            .ok_or(STALE)?;
        *ticket = id()?; // A used ticket is invalid even if the local write fails.
        Ok(model.clone())
    }

    // Selecting a listed model only updates the local preference. Sending
    // still requires its own review against the committed configuration.
    pub(super) fn select(&mut self, s: &mut Store, request: &Request) -> Result<()> {
        channel::connect_enabled()?;
        let model = self.take(s, request)?;
        entitled(&s.grant()?)?;
        self.check(s)?;
        s.choose(&model)?;
        // A selection changes configuration but never extends the original lease.
        self.revision = s.index.config;
        Ok(())
    }

    fn projection(&self) -> Value {
        let models: Vec<_> = self
            .rows
            .iter()
            .map(|(ticket, model)| {
                json!({"ticket":ticket,"display_name":model.display_name,"slug":model.slug})
            })
            .collect();
        json!({"models":models,"expires_at":self.expires_ms})
    }
}

pub(super) fn status(s: &Store, current: &mut Option<Catalog>) -> Result<Value> {
    if current
        .as_ref()
        .is_some_and(|c| c.check(s).is_err() || channel::connect_enabled().is_err())
    {
        *current = None;
    }
    let mut projection = json!({"configured":false,"config_revision":s.index.config});
    if let Some(catalog) = current {
        projection["catalog"] = catalog.projection();
    }
    if s.index.selection.is_some() {
        let m = s.text_model()?;
        let g = s.grant()?;
        projection["configured"] = json!(true);
        projection["selected"] = json!({"display_name":m.name,"slug":m.slug});
        projection["backend"] = json!("direct_api");
        projection["provider"] = json!("openai");
        projection["auth_method"] = json!("chatgpt_oauth");
        projection["billing_source"] = json!("chatgpt_plan");
        projection["endpoint_id"] = json!(m.endpoint_id);
        projection["credential_ready"] = json!(g.authorized() && g.expires_at_ms > now()?);
    }
    Ok(projection)
}

fn entitled(grant: &oauth::Grant) -> Result<()> {
    if grant.authorized() && grant.scopes.iter().any(|v| v == "resource.invoke") {
        Ok(())
    } else {
        Err(CONSENT)
    }
}

pub(super) fn read(s: &mut Store, ui: &mut Native) -> Result<Catalog> {
    channel::connect_enabled()?;
    let account = &s.registration().ok_or(UNBOUND)?.alias;
    entitled(&s.grant()?)?;
    ui.ask(
        "catalog",
        json!({"account":account,"selection":s.index.selection.as_ref().map(|m|&m.slug)}),
        1,
        deadline(),
    )?;
    channel::connect_enabled()?;
    let g = s.ready()?;
    let start_ms = now()?;
    let until = deadline();
    let models = match oauth::catalog(&g) {
        Err(e @ "ERR_PLAN_LIMIT") => {
            s.restrict("limit_reached")?;
            return Err(e);
        }
        Err(e @ "ERR_PLAN_UNAVAILABLE") => {
            s.restrict("unavailable")?;
            return Err(e);
        }
        other => other?,
    };
    Catalog::new(s, models, start_ms, until, g.expires_at_ms)
}
