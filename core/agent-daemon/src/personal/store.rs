//! An encrypted, single-writer index names exactly one usable grant. A staged
//! slot is never recovered as an active binding by scanning the directory.
use super::{
    id, now, oauth::Grant, vault::Vault, Result, CONSENT, INVALID, REAUTH, STALE, UNBOUND, VAULT,
};
mod keys;
mod unified;
pub(super) use unified::Project;
#[cfg(test)]
mod tests;
pub(super) use keys::{valid_model, valid_models};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Registration {
    pub sub: String,
    pub client_id: String,
    pub alias: String,
    pub quota: String,
}
impl Registration {
    pub fn matches(&self, g: &Grant) -> bool {
        self.sub == g.sub && self.client_id == g.client_id
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Active {
    pub registration: usize,
    binding: String,
    slot: Option<String>,
    generation: u64,
    direct: bool,
}
impl Active {
    pub fn state(&self) -> &'static str {
        if self.slot.is_none() {
            "reauth_required"
        } else if self.direct {
            "authorized"
        } else {
            "identity_only"
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Choice {
    pub slug: String,
    pub name: String,
    pub endpoint_id: String,
    binding: String,
    purpose: String,
    home: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Refresh {
    attempt: String,
    binding: String,
    generation: u64,
    config: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Index {
    format: u32,
    revision: u64,
    owner: String,
    init: String,
    root: String,
    core: Option<String>,
    pub host: String,
    pub config: u64,
    pub registrations: Vec<Registration>,
    pub active: Option<Active>,
    pub selection: Option<Choice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selections: Vec<Choice>,
    refreshing: Option<Refresh>,
    clearing: bool,
    // Absent in older DPAPI indices. Keep their serialized form byte-identical
    // until the first successful key enrollment (commit compares the old bytes).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    keys: std::collections::BTreeMap<String, keys::Binding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authority: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    format: u32,
    owner: String,
    issuer: String,
    resource: String,
    route: String,
    host: String,
    binding: String,
    generation: u64,
    slot_id: String,
    grant: Grant,
}

pub(super) struct Store {
    project: Option<unified::Authority>,
    vault: Vault,
    pub index: Index,
    pub sealed: bool,
}

const LIMIT: u64 = (1 << 53) - 1;
const ISSUER: &str = "https://auth.openai.com";
const RESOURCE: &str = "https://api.openai.com/v1";
const ROUTE: &str = "personal/direct_api/openai/chatgpt_oauth/chatgpt_plan";

fn host() -> Result<String> {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).map_err(|_| VAULT)?;
    b[6] = (b[6] & 15) | 64;
    b[8] = (b[8] & 63) | 128;
    let s = format!("{:032x}", u128::from_be_bytes(b));
    Ok(format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        &s[..8],
        &s[8..12],
        &s[12..16],
        &s[16..20],
        &s[20..]
    ))
}
fn encode<T: Serialize>(v: &T) -> Result<Zeroizing<Vec<u8>>> {
    serde_json::to_vec(v).map(Zeroizing::new).map_err(|_| VAULT)
}
impl Store {
    #[cfg(test)]
    pub fn open(vault: Vault) -> Result<Self> {
        Self::open_at(vault, None)
    }
    fn open_at(vault: Vault, task: Option<(&std::path::Path, &str)>) -> Result<Self> {
        let root = vault.root_identity()?;
        let index: Index = match vault.load_index()? {
            Some(bytes) => serde_json::from_slice(&Zeroizing::new(bytes)).map_err(|_| UNBOUND)?,
            None => {
                if !vault.slots()?.is_empty() {
                    return Err(UNBOUND);
                }
                let fresh = Index {
                    format: 1,
                    revision: 1,
                    config: 1,
                    root: root.clone(),
                    owner: id()?,
                    init: id()?,
                    host: host()?,
                    core: None,
                    registrations: vec![],
                    active: None,
                    selection: None,
                    selections: vec![],
                    refreshing: None,
                    clearing: false,
                    keys: Default::default(),
                    authority: None,
                };
                vault.save_index(&encode(&fresh)?)?;
                fresh
            }
        };
        if index.root != root
            || index.format != 1
            || index.revision == 0
            || !(1..=LIMIT).contains(&index.config)
            || index.registrations.len() > 64
            || index
                .active
                .as_ref()
                .is_some_and(|a| a.registration >= index.registrations.len() || a.generation == 0)
            || index.selection.as_ref().is_some_and(|s| {
                !index
                    .active
                    .as_ref()
                    .is_some_and(|a| a.binding == s.binding && a.direct && a.slot.is_some())
                    || s.home != index.init
                    || s.purpose != "space_reasoning"
            })
            || index.selections.len() > 256
            || index.selections.iter().any(|s| {
                !index
                    .active
                    .as_ref()
                    .is_some_and(|a| a.binding == s.binding && a.direct && a.slot.is_some())
                    || s.home != index.init
                    || s.purpose != "space_reasoning"
            })
            || {
                let mut seen = std::collections::HashSet::with_capacity(index.selections.len());
                index
                    .selections
                    .iter()
                    .any(|s| !seen.insert(s.slug.as_str()))
            }
            || (!index.selections.is_empty()
                && !index
                    .selection
                    .as_ref()
                    .is_some_and(|sel| index.selections.iter().any(|c| c.slug == sel.slug)))
        {
            return Err(UNBOUND);
        }
        let mut s = Self {
            project: None,
            vault,
            index,
            sealed: false,
        };
        if let Some((path, owner)) = task {
            s.bind_authority(path, owner)?;
        } else {
            if s.index.authority.is_some() {
                return Err(UNBOUND);
            }
            let core =
                s.vault
                    .ensure_core(&s.index.owner, &s.index.init, s.index.core.as_deref())?;
            if s.index.core.is_none() {
                let mut next = s.index.clone();
                next.core = Some(core);
                s.commit(next, false)?;
            }
        }
        // A crash between handing off a rotating token and publishing its
        // replacement is indistinguishable from a completed remote rotation.
        if s.index.refreshing.is_some() {
            s.require_reauth()?;
        }
        if s.index.clearing {
            s.finish_clear()?;
        }
        s.sweep()?;
        if s.index
            .active
            .as_ref()
            .and_then(|a| a.slot.as_ref())
            .is_some()
        {
            // A valid profile can recover from loss of its credential, but
            // an invalid profile or root never reaches this point.
            let t = now()?;
            match s.grant() {
                Ok(g)
                    if g.expires_at_ms > t
                        || (g.refresh_token.is_some()
                            && g.earliest_refresh_at_ms != Some(i64::MAX)) => {}
                _ => s.require_reauth()?,
            }
        }
        Ok(s)
    }
    pub fn with_core<T>(
        &self,
        op: impl FnOnce(&mut rusqlite::Connection, &super::ledger::Scope) -> Result<T>,
    ) -> Result<T> {
        if self.sealed || self.index.clearing || self.index.refreshing.is_some() {
            return Err(VAULT);
        }
        if let Some(a) = &self.project {
            let mut db = a.open(&self.index)?;
            return op(&mut db, &a.scope(&self.index));
        }
        let scope = super::ledger::Scope {
            project: None,
            owner: self.index.owner.clone(),
            init: self.index.init.clone(),
            config: self.index.config,
        };
        self.vault.with_core(
            &scope.owner,
            &scope.init,
            self.index.core.as_deref().ok_or(UNBOUND)?,
            |db| op(db, &scope),
        )
    }

    pub(super) fn plan_generation(&self) -> Option<(usize, u64)> {
        let a = self.index.active.as_ref()?;
        (a.state() == "authorized").then_some((a.registration, a.generation))
    }

    // Token refresh preserves the binding. Reauthorizing the same account
    // issues a new random binding and never revives the old recipient.
    pub(super) fn history_identity(&self) -> Result<(String, i64)> {
        let a = self.index.active.as_ref().ok_or(CONSENT)?;
        let reg = self.registration().ok_or(CONSENT)?;
        if a.state() != "authorized"
            || reg.sub.is_empty()
            || reg.client_id.is_empty()
            || !agent_proto::local_tasks::hex(&a.binding, 32)
        {
            return Err(CONSENT);
        }
        let account =
            agent_proto::digest(&("ctsk9.account.v1", &reg.client_id, &reg.sub, &a.binding));
        let epoch = i64::from_str_radix(&a.binding[..12], 16).map_err(|_| CONSENT)? + 1;
        Ok((account, epoch))
    }

    pub fn text_model(&self) -> Result<&Choice> {
        let a = self.index.active.as_ref().ok_or(UNBOUND)?;
        if a.state() == "reauth_required" {
            return Err(REAUTH);
        }
        if !a.direct {
            return Err(CONSENT);
        }
        let m = self.index.selection.as_ref().ok_or("ERR_MODEL_CONFIG")?;
        if m.binding != a.binding || m.home != self.index.init || m.purpose != "space_reasoning" {
            return Err(STALE);
        }
        Ok(m)
    }

    pub fn enabled_models(&self) -> Vec<&Choice> {
        let Some(a) = self.index.active.as_ref() else {
            return vec![];
        };
        if a.state() != "authorized" {
            return vec![];
        }
        let valid = |m: &&Choice| {
            m.binding == a.binding && m.home == self.index.init && m.purpose == "space_reasoning"
        };
        if !self.index.selections.is_empty() {
            self.index.selections.iter().filter(valid).collect()
        } else {
            self.index.selection.iter().filter(valid).collect()
        }
    }

    pub fn registration(&self) -> Option<&Registration> {
        self.index
            .active
            .as_ref()
            .map(|a| &self.index.registrations[a.registration])
    }
    fn commit(&mut self, mut next: Index, config_change: bool) -> Result<()> {
        if self.sealed || next.revision != self.index.revision || next.config != self.index.config {
            return Err(STALE);
        }
        next.revision = next.revision.checked_add(1).ok_or(VAULT)?;
        if config_change {
            next.config = next
                .config
                .checked_add(1)
                .filter(|n| *n <= LIMIT)
                .ok_or(VAULT)?;
        }
        let raw = encode(&next)?;
        // Hold the exclusive vault lock for the process lifetime. Failed or
        // ambiguous durable writes retire this channel, never publish from RAM.
        self.sealed = true;
        if self.vault.root_identity()? != self.index.root
            || self.vault.load_index()?.map(Zeroizing::new).as_deref()
                != Some(&*encode(&self.index)?)
        {
            return Err(VAULT);
        }
        self.vault.save_index(&raw)?;
        if self.vault.load_index()?.map(Zeroizing::new).as_deref() != Some(&*raw) {
            return Err(VAULT);
        }
        self.index = next;
        self.sealed = false;
        Ok(())
    }
    fn sweep(&mut self) -> Result<()> {
        self.sealed = true;
        let live = self.index.active.as_ref().and_then(|a| a.slot.as_deref());
        for name in self.vault.slots()? {
            if Some(name.as_str()) != live
                && !self
                    .index
                    .keys
                    .values()
                    .any(|b| b.slot.as_ref() == Some(&name))
            {
                self.vault.remove_slot(&name)?;
            }
        }
        self.sealed = false;
        Ok(())
    }
    pub fn grant(&self) -> Result<Grant> {
        if self.sealed || self.index.refreshing.is_some() || self.index.clearing {
            return Err(VAULT);
        }
        let a = self.index.active.as_ref().ok_or(UNBOUND)?;
        let slot = a.slot.as_ref().ok_or(REAUTH)?;
        let raw = Zeroizing::new(self.vault.load_slot(slot)?);
        let record: Slot = serde_json::from_slice(&raw).map_err(|_| VAULT)?;
        if record.format != 1
            || record.owner != self.index.owner
            || record.issuer != ISSUER
            || record.resource != RESOURCE
            || record.route != ROUTE
            || record.host != self.index.host
            || record.binding != a.binding
            || record.generation != a.generation
            || record.slot_id != *slot
            || record.grant.authorized() != a.direct
            || !self.index.registrations[a.registration].matches(&record.grant)
        {
            return Err(VAULT);
        }
        Ok(record.grant)
    }
    fn stage(
        &self,
        next: &mut Index,
        g: Grant,
        registration: usize,
        binding: String,
        generation: u64,
    ) -> Result<()> {
        if !next.registrations[registration].matches(&g) {
            return Err("ERR_PLAN_IDENTITY");
        }
        let slot_id = id()?;
        let direct = g.authorized();
        let record = Slot {
            format: 1,
            owner: next.owner.clone(),
            issuer: ISSUER.into(),
            resource: RESOURCE.into(),
            route: ROUTE.into(),
            host: next.host.clone(),
            binding: binding.clone(),
            generation,
            slot_id: slot_id.clone(),
            grant: g,
        };
        let raw = encode(&record)?;
        self.vault.save_slot(&slot_id, &raw)?;
        if Zeroizing::new(self.vault.load_slot(&slot_id)?) != raw {
            return Err(VAULT);
        }
        next.active = Some(Active {
            registration,
            binding,
            generation,
            slot: Some(slot_id),
            direct,
        });
        Ok(())
    }
    pub fn bind(
        &mut self,
        g: Grant,
        expected: Option<usize>,
        confirm: impl FnOnce(&str, bool) -> Result<()>,
    ) -> Result<()> {
        let mut next = self.index.clone();
        let found = next.registrations.iter().position(|r| r.matches(&g));
        if expected.is_some() && expected != found {
            return Err("ERR_PLAN_IDENTITY");
        }
        let reg = if let Some(i) = found {
            i
        } else {
            if next.registrations.len() >= 64 {
                return Err("ERR_PLAN_UNAVAILABLE");
            }
            let alias = loop {
                let mut random = [0; 4];
                getrandom::getrandom(&mut random).map_err(|_| VAULT)?;
                let a = format!("ChatGPT {:04}", u32::from_be_bytes(random) % 10000);
                if !next.registrations.iter().any(|r| r.alias == a) {
                    break a;
                }
            };
            next.registrations.push(Registration {
                sub: g.sub.clone(),
                client_id: g.client_id.clone(),
                alias,
                quota: "unknown".into(),
            });
            next.registrations.len() - 1
        };
        let direct = g.authorized();
        let expiry = g.expires_at_ms;
        next.selection = None;
        next.selections.clear();
        self.stage(&mut next, g, reg, id()?, 1)?;
        if let Err(e) = confirm(&next.registrations[reg].alias, direct).and_then(|_| {
            if now()? < expiry {
                Ok(())
            } else {
                Err(REAUTH)
            }
        }) {
            self.sweep()?;
            return Err(e);
        }
        self.commit(next, true)?;
        self.sweep()
    }
    fn require_reauth(&mut self) -> Result<()> {
        let mut next = self.index.clone();
        next.refreshing = None;
        next.selection = None;
        next.selections.clear();
        next.active.as_mut().ok_or(VAULT)?.slot = None;
        self.commit(next, true)?;
        self.sweep()
    }
    pub fn refresh(&mut self, renew: impl FnOnce(&Grant) -> Result<Grant>) -> Result<Grant> {
        let old = self.grant()?;
        let mut next = self.index.clone();
        let active = next.active.clone().ok_or(UNBOUND)?;
        let attempt = id()?;
        next.refreshing = Some(Refresh {
            attempt: attempt.clone(),
            binding: active.binding.clone(),
            generation: active.generation,
            config: next.config,
        });
        self.commit(next, false)?;
        let mut next = self.index.clone();
        if next.refreshing.take().ok_or(VAULT)?.attempt != attempt {
            return Err(STALE);
        }
        let g = match renew(&old) {
            // Only returned by the adapter for a known non-rotation.
            Err("ERR_PLAN_TEMPORARY") => {
                self.commit(next, false)?;
                return Err("ERR_PLAN_TEMPORARY");
            }
            Ok(g) if next.registrations[active.registration].matches(&g) => g,
            _ => {
                self.require_reauth()?;
                return Err(REAUTH);
            }
        };
        let change = old.scopes.iter().any(|s| !g.scopes.contains(s))
            || g.scopes.iter().any(|s| !old.scopes.contains(s));
        if change {
            next.selection = None;
            next.selections.clear();
        }
        if self
            .stage(
                &mut next,
                g,
                active.registration,
                active.binding,
                active.generation.checked_add(1).ok_or(VAULT)?,
            )
            .is_err()
        {
            self.require_reauth()?;
            return Err(VAULT);
        }
        self.commit(next, change)?;
        self.sweep()?;
        let grant = self.grant()?;
        if !grant.authorized() {
            return Err(CONSENT);
        }
        if change {
            return Err(STALE);
        }
        Ok(grant)
    }
    pub fn ready(&mut self) -> Result<Grant> {
        let mut g = self.grant()?;
        if !g.authorized() {
            return Err(CONSENT);
        }
        let t = now()?;
        if t < g.received_at_ms {
            return Err(REAUTH);
        }
        if g.expires_at_ms - t <= 120_000
            && g.refresh_token.is_some()
            && g.earliest_refresh_at_ms.is_none_or(|v| v <= t)
        {
            g = self.refresh(super::oauth::refresh)?;
        }
        if g.expires_at_ms <= now()? {
            self.require_reauth()?;
            return Err(REAUTH);
        }
        Ok(g)
    }
    fn migrate_selections(next: &mut Index) {
        if next.selections.is_empty() {
            if let Some(cur) = next.selection.clone() {
                next.selections.push(cur);
            }
        }
    }
    pub fn choose(&mut self, model: &super::oauth::Model) -> Result<()> {
        let mut next = self.index.clone();
        let a = next.active.as_ref().ok_or(UNBOUND)?;
        if a.state() != "authorized" {
            return Err(CONSENT);
        }
        let binding = a.binding.clone();
        let home = next.init.clone();
        Self::migrate_selections(&mut next);
        let choice =
            if let Some(existing) = next.selections.iter_mut().find(|c| c.slug == model.slug) {
                existing.name = model.display_name.clone();
                existing.clone()
            } else {
                if next.selections.len() >= 256 {
                    return Err(INVALID);
                }
                let created = Choice {
                    slug: model.slug.clone(),
                    name: model.display_name.clone(),
                    endpoint_id: id()?,
                    binding,
                    home,
                    purpose: "space_reasoning".into(),
                };
                next.selections.push(created.clone());
                created
            };
        next.selection = Some(choice);
        self.commit(next, true)
    }
    pub fn toggle_model(&mut self, model: &super::oauth::Model) -> Result<bool> {
        let mut next = self.index.clone();
        let a = next.active.as_ref().ok_or(UNBOUND)?;
        if a.state() != "authorized" {
            return Err(CONSENT);
        }
        let binding = a.binding.clone();
        let home = next.init.clone();
        Self::migrate_selections(&mut next);
        if let Some(pos) = next.selections.iter().position(|c| c.slug == model.slug) {
            next.selections.remove(pos);
            if next
                .selection
                .as_ref()
                .is_some_and(|s| s.slug == model.slug)
            {
                next.selection = next.selections.first().cloned();
            }
            self.commit(next, true)?;
            return Ok(false);
        }
        if next.selections.len() >= 256 {
            return Err(INVALID);
        }
        let created = Choice {
            slug: model.slug.clone(),
            name: model.display_name.clone(),
            endpoint_id: id()?,
            binding,
            home,
            purpose: "space_reasoning".into(),
        };
        if next.selection.is_none() {
            next.selection = Some(created.clone());
        }
        next.selections.push(created);
        self.commit(next, true)?;
        Ok(true)
    }
    pub fn set_models(&mut self, models: &[super::oauth::Model]) -> Result<()> {
        if models.len() > 256 {
            return Err(INVALID);
        }
        let mut next = self.index.clone();
        let a = next.active.as_ref().ok_or(UNBOUND)?;
        if a.state() != "authorized" {
            return Err(CONSENT);
        }
        let binding = a.binding.clone();
        let home = next.init.clone();
        Self::migrate_selections(&mut next);
        let mut seen = std::collections::HashSet::with_capacity(models.len());
        let mut updated = Vec::with_capacity(models.len());
        for model in models {
            if !seen.insert(model.slug.as_str()) {
                return Err(INVALID);
            }
            if let Some(existing) = next.selections.iter().find(|c| c.slug == model.slug) {
                let mut kept = existing.clone();
                kept.name = model.display_name.clone();
                updated.push(kept);
            } else {
                updated.push(Choice {
                    slug: model.slug.clone(),
                    name: model.display_name.clone(),
                    endpoint_id: id()?,
                    binding: binding.clone(),
                    home: home.clone(),
                    purpose: "space_reasoning".into(),
                });
            }
        }
        next.selection = next
            .selection
            .as_ref()
            .and_then(|cur| updated.iter().find(|c| c.slug == cur.slug).cloned())
            .or_else(|| updated.first().cloned());
        next.selections = updated;
        self.commit(next, true)
    }
    pub fn activate_saved(&mut self, slug: &str) -> Result<()> {
        let mut next = self.index.clone();
        let a = next.active.as_ref().ok_or(UNBOUND)?;
        if a.state() != "authorized" {
            return Err(CONSENT);
        }
        Self::migrate_selections(&mut next);
        let target = next
            .selections
            .iter()
            .find(|c| c.slug == slug)
            .cloned()
            .ok_or(STALE)?;
        if next.selection.as_ref().is_some_and(|s| s.slug == slug) {
            return Ok(());
        }
        next.selection = Some(target);
        self.commit(next, true)
    }
    pub fn remove_saved(&mut self, slug: &str) -> Result<()> {
        let mut next = self.index.clone();
        let a = next.active.as_ref().ok_or(UNBOUND)?;
        if a.state() != "authorized" {
            return Err(CONSENT);
        }
        Self::migrate_selections(&mut next);
        let pos = next
            .selections
            .iter()
            .position(|c| c.slug == slug)
            .ok_or(STALE)?;
        next.selections.remove(pos);
        if next.selection.as_ref().is_some_and(|s| s.slug == slug) {
            next.selection = next.selections.first().cloned();
        }
        self.commit(next, true)
    }
    pub fn restrict(&mut self, reason: &str) -> Result<()> {
        let mut next = self.index.clone();
        let a = next.active.as_ref().ok_or(UNBOUND)?;
        next.registrations[a.registration].quota = reason.to_owned();
        self.commit(next, false)
    }
    pub fn disconnect(
        &mut self,
        flow: bool,
        revoke: impl FnOnce(&Grant) -> Result<()>,
    ) -> Result<bool> {
        if self.index.active.is_none() && !flow {
            return Ok(false);
        }
        let current = self.grant().ok();
        let mut next = self.index.clone();
        next.active = None;
        next.selection = None;
        next.selections.clear();
        next.refreshing = None;
        next.clearing = true;
        self.commit(next, true)?;
        let confirmed = current
            .as_ref()
            .is_some_and(|g| g.refresh_token.is_some() && revoke(g).is_ok());
        drop(current);
        self.finish_clear()?;
        Ok(confirmed)
    }
    fn finish_clear(&mut self) -> Result<()> {
        self.sweep()?;
        let mut next = self.index.clone();
        next.clearing = false;
        self.commit(next, false)
    }
}
