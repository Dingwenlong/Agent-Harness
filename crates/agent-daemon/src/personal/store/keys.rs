//! API project slots use the same verified DPAPI vault as plan credentials.
//! A deleted binding retains its revision so an old confirmation cannot revive it.
use super::*;
use crate::personal::provider_wire::endpoint;
use agent_proto::digest;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    revision: u64,
    model: String,
    pub(super) slot: Option<String>,
}

pub(in crate::personal) fn valid_model(model: &str) -> bool {
    (1..=128).contains(&model.len())
        && model.as_bytes()[0].is_ascii_alphanumeric()
        && model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
}

fn valid_key(key: &str) -> bool {
    (8..=4096).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic())
}

impl Store {
    pub(in crate::personal) fn api_status(&self, provider: &str) -> Result<(u64, &str)> {
        if self.sealed || endpoint(provider).is_none() {
            return Err(VAULT);
        }
        match self.index.keys.get(provider) {
            None => Ok((0, "")),
            Some(b)
                if (1..=LIMIT).contains(&b.revision)
                    && ((b.slot.is_some() && valid_model(&b.model))
                        || (b.slot.is_none() && b.model.is_empty())) =>
            {
                Ok((b.revision, &b.model))
            }
            _ => Err(VAULT),
        }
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
        if self.api_status(provider)? != (revision, model) || !valid_model(model) {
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

    pub(in crate::personal) fn set_key(
        &mut self,
        provider: &str,
        model: &str,
        expected: u64,
        key: Option<&str>,
    ) -> Result<()> {
        let (old, current) = self.api_status(provider)?;
        if expected != old
            || expected >= LIMIT
            || !valid_model(model)
            || (key.is_none() && current != model)
        {
            return Err(STALE);
        }
        let mut b = Binding {
            revision: old + 1,
            model: String::new(),
            slot: None,
        };
        if let Some(key) = key {
            if !valid_key(key) || model.contains(key) {
                return Err("ERR_CUSTOM_INPUT");
            }
            let slot = id()?;
            b.slot = Some(slot.clone());
            b.model = model.into();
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
}
