//! API project slots use the same verified DPAPI vault as plan credentials.
//! A deleted binding retains its revision so an old confirmation cannot revive it.
use super::*;
use crate::personal::provider_wire::endpoint;
use agent_proto::digest;
use std::collections::HashSet;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    revision: u64,
    model: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    models: Vec<String>,
    pub(super) slot: Option<String>,
}

pub(in crate::personal) fn valid_model(model: &str) -> bool {
    (1..=128).contains(&model.len())
        && model.as_bytes()[0].is_ascii_alphanumeric()
        && model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
}

pub(in crate::personal) fn valid_models(models: &[String]) -> bool {
    if !(1..=32).contains(&models.len()) {
        return false;
    }
    let mut seen = HashSet::with_capacity(models.len());
    models
        .iter()
        .all(|m| valid_model(m) && seen.insert(m.as_str()))
}

fn valid_key(key: &str) -> bool {
    (8..=4096).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic())
}

impl Store {
    fn checked_binding(&self, provider: &str) -> Result<Option<&Binding>> {
        if self.sealed || endpoint(provider).is_none() {
            return Err(VAULT);
        }
        match self.index.keys.get(provider) {
            None => Ok(None),
            Some(b)
                if (1..=LIMIT).contains(&b.revision)
                    && ((b.slot.is_some()
                        && valid_model(&b.model)
                        && (b.models.is_empty()
                            || (valid_models(&b.models) && b.models[0] == b.model)))
                        || (b.slot.is_none() && b.model.is_empty() && b.models.is_empty())) =>
            {
                Ok(Some(b))
            }
            _ => Err(VAULT),
        }
    }

    #[cfg(test)]
    pub(in crate::personal) fn api_status(&self, provider: &str) -> Result<(u64, &str)> {
        match self.checked_binding(provider)? {
            None => Ok((0, "")),
            Some(b) => Ok((b.revision, &b.model)),
        }
    }

    pub(in crate::personal) fn api_models(&self, provider: &str) -> Result<(u64, Vec<String>)> {
        match self.checked_binding(provider)? {
            None => Ok((0, vec![])),
            Some(b) if b.slot.is_none() => Ok((b.revision, vec![])),
            Some(b) if !b.models.is_empty() => Ok((b.revision, b.models.clone())),
            Some(b) => Ok((b.revision, vec![b.model.clone()])),
        }
    }

    pub(in crate::personal) fn member_account(&self, provider: &str) -> Result<String> {
        let binding = self
            .checked_binding(provider)?
            .filter(|b| b.slot.is_some())
            .ok_or(UNBOUND)?;
        Ok(self.key_tag(provider, binding))
    }

    fn key_tag(&self, provider: &str, b: &Binding) -> String {
        digest(&(
            "api_project_v1",
            &self.index.owner,
            &self.index.host,
            provider,
            endpoint(provider),
            &b.model,
            b.revision,
            &b.slot,
        ))
    }

    pub(in crate::personal) fn api_key(
        &self,
        provider: &str,
        model: &str,
        revision: u64,
    ) -> Result<Zeroizing<String>> {
        let (rev, models) = self.api_models(provider)?;
        if rev != revision || !valid_model(model) || !models.iter().any(|m| m == model) {
            return Err(STALE);
        }
        let b = self.index.keys.get(provider).ok_or(UNBOUND)?;
        let raw = Zeroizing::new(self.vault.load_slot(b.slot.as_deref().ok_or(UNBOUND)?)?);
        let bytes = raw
            .strip_prefix(self.key_tag(provider, b).as_bytes())
            .ok_or(VAULT)?;
        let key = std::str::from_utf8(bytes).map_err(|_| VAULT)?;
        if !valid_key(key) {
            return Err(VAULT);
        }
        Ok(Zeroizing::new(key.to_owned()))
    }

    pub(in crate::personal) fn set_key_models(
        &mut self,
        provider: &str,
        models: &[String],
        expected: u64,
        key: Option<&str>,
    ) -> Result<()> {
        let (old, current) = self.api_models(provider)?;
        if expected != old || expected >= LIMIT || !valid_models(models) {
            return Err(STALE);
        }
        if key.is_none() && current.first().map(String::as_str) != Some(models[0].as_str()) {
            return Err(STALE);
        }
        let mut b = Binding {
            revision: old + 1,
            model: String::new(),
            models: Vec::new(),
            slot: None,
        };
        if let Some(key) = key {
            if !valid_key(key) || models.iter().any(|m| m.contains(key)) {
                return Err("ERR_CUSTOM_INPUT");
            }
            let slot = id()?;
            b.slot = Some(slot.clone());
            b.model = models[0].clone();
            if models.len() > 1 {
                b.models = models.to_vec();
            }
            let mut bytes = Zeroizing::new(Vec::with_capacity(64 + key.len()));
            bytes.extend_from_slice(self.key_tag(provider, &b).as_bytes());
            bytes.extend_from_slice(key.as_bytes());
            self.vault.save_slot(&slot, &bytes)?;
            if Zeroizing::new(self.vault.load_slot(&slot)?) != bytes {
                return Err(VAULT);
            }
        }
        let mut next = self.index.clone();
        next.keys.insert(provider.to_owned(), b);
        self.commit(next, false)?;
        self.sweep()
    }

    pub(in crate::personal) fn update_key_models(
        &mut self,
        provider: &str,
        models: &[String],
        expected: u64,
    ) -> Result<()> {
        let (old, current) = self.api_models(provider)?;
        if expected != old || current.is_empty() || !valid_models(models) {
            return Err(STALE);
        }
        let existing = self.api_key(provider, &current[0], old)?;
        self.set_key_models(provider, models, expected, Some(existing.as_str()))
    }

    #[cfg(test)]
    pub(in crate::personal) fn set_key(
        &mut self,
        provider: &str,
        model: &str,
        expected: u64,
        key: Option<&str>,
    ) -> Result<()> {
        self.set_key_models(provider, &[model.to_owned()], expected, key)
    }
}
