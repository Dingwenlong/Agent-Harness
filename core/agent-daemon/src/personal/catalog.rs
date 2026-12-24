//! Short-lived plan choices belong to one authenticated desktop lease.
//! A row ticket locates a daemon-owned model. It is never send authority.
use super::{
    channel, id, json, now, oauth, Request, Result, Store, Value, CONSENT, INVALID, STALE,
    TIMEOUT, UNBOUND,
};
use serde::Deserialize;
use std::collections::HashSet;
use std::time::{Duration, Instant};

const CATALOG_TTL_MS: i64 = 1_800_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    expected_config_revision: u64,
    ticket: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchSelection {
    expected_config_revision: u64,
    tickets: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedSlug {
    expected_config_revision: u64,
    slug: String,
}

fn valid_ticket(ticket: &str) -> bool {
    ticket.len() == 32
        && ticket
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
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
            expires_ms: grant_expiry.min(start_ms + CATALOG_TTL_MS),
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
        if !valid_ticket(&selection.ticket) {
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
        *ticket = id()?; // Rotate consumed ticket so stale clicks cannot replay.
        Ok(model.clone())
    }

    pub(super) fn select(&mut self, s: &mut Store, request: &Request) -> Result<()> {
        channel::connect_enabled()?;
        let model = self.take(s, request)?;
        let _ = s.registration().ok_or(UNBOUND)?;
        entitled(&s.grant()?)?;
        s.choose(&model)?;
        // A selection changes configuration but never extends the original lease.
        self.revision = s.index.config;
        Ok(())
    }

    pub(super) fn toggle(&mut self, s: &mut Store, request: &Request) -> Result<()> {
        channel::connect_enabled()?;
        let model = self.take(s, request)?;
        let _ = s.registration().ok_or(UNBOUND)?;
        entitled(&s.grant()?)?;
        s.toggle_model(&model)?;
        self.revision = s.index.config;
        Ok(())
    }

    pub(super) fn set_models(&mut self, s: &mut Store, request: &Request) -> Result<()> {
        channel::connect_enabled()?;
        let batch: BatchSelection = request.params()?;
        if batch.tickets.len() > 256 || batch.tickets.iter().any(|t| !valid_ticket(t)) {
            return Err(INVALID);
        }
        self.check(s)?;
        if self.revision != batch.expected_config_revision {
            return Err(STALE);
        }
        let mut seen = HashSet::with_capacity(batch.tickets.len());
        let mut indices = Vec::with_capacity(batch.tickets.len());
        for t in &batch.tickets {
            if !seen.insert(t.as_str()) {
                return Err(INVALID);
            }
            let pos = self.rows.iter().position(|r| r.0 == *t).ok_or(STALE)?;
            indices.push(pos);
        }
        let _ = s.registration().ok_or(UNBOUND)?;
        entitled(&s.grant()?)?;
        let mut models = Vec::with_capacity(indices.len());
        for pos in indices {
            self.rows[pos].0 = id()?;
            models.push(self.rows[pos].1.clone());
        }
        s.set_models(&models)?;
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

pub(super) fn activate(
    s: &mut Store,
    current: &mut Option<Catalog>,
    request: &Request,
) -> Result<()> {
    channel::connect_enabled()?;
    let target: SavedSlug = request.params()?;
    if target.expected_config_revision != s.index.config {
        return Err(STALE);
    }
    let _ = s.registration().ok_or(UNBOUND)?;
    entitled(&s.grant()?)?;
    let keep = current
        .as_ref()
        .is_some_and(|c| c.revision == s.index.config && Some(c.generation) == s.plan_generation());
    s.activate_saved(&target.slug)?;
    if keep {
        if let Some(c) = current.as_mut() {
            c.revision = s.index.config;
        }
    }
    Ok(())
}

pub(super) fn remove(
    s: &mut Store,
    current: &mut Option<Catalog>,
    request: &Request,
) -> Result<()> {
    channel::connect_enabled()?;
    let target: SavedSlug = request.params()?;
    if target.expected_config_revision != s.index.config {
        return Err(STALE);
    }
    let _ = s.registration().ok_or(UNBOUND)?;
    entitled(&s.grant()?)?;
    let keep = current
        .as_ref()
        .is_some_and(|c| c.revision == s.index.config && Some(c.generation) == s.plan_generation());
    s.remove_saved(&target.slug)?;
    if keep {
        if let Some(c) = current.as_mut() {
            c.revision = s.index.config;
        }
    }
    Ok(())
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
    let enabled = s.enabled_models();
    if !enabled.is_empty() {
        projection["models"] = json!(enabled
            .iter()
            .map(|m| json!({"display_name":m.name,"slug":m.slug}))
            .collect::<Vec<_>>());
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

pub(super) fn read(s: &mut Store) -> Result<Catalog> {
    channel::connect_enabled()?;
    let _ = s.registration().ok_or(UNBOUND)?;
    entitled(&s.grant()?)?;
    let g = s.ready()?;
    let start_ms = now()?;
    let until = Instant::now() + Duration::from_secs((CATALOG_TTL_MS / 1000) as u64);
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
