//! Sign in with ChatGPT for a user-controlled, local desktop app.
//! Only the daemon handles browser material and grants. Inference is limited to a confirmed foreground text request.
mod callback;
mod http;
pub(super) mod inference;
mod oidc;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

type Result<T> = std::result::Result<T, &'static str>;

// All model streams reject duplicate JSON keys, including escaped aliases.
pub(super) fn strict_json(bytes: &[u8]) -> Result<Value> {
    http::strict(bytes)
}

const CALLBACK: &str = "ERR_PLAN_CALLBACK";
const CANCELLED: &str = "ERR_PLAN_CANCELLED";
const TEMP: &str = "ERR_PLAN_TEMPORARY";
const EXPIRED: &str = "ERR_PLAN_EXPIRED";
const IDENTITY: &str = "ERR_PLAN_IDENTITY";
const REAUTH: &str = "ERR_PLAN_REAUTH_REQUIRED";
const CONSENT: &str = "ERR_PLAN_CONSENT_REQUIRED";
const CATALOG: &str = "ERR_PLAN_CATALOG";
const ISSUER: &str = "https://auth.openai.com";
const AUTHORIZE: &str = "https://auth.openai.com/api/accounts/authorize";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const REVOKE: &str = "https://auth.openai.com/api/accounts/oauth/revoke";
const JWKS: &str = "https://auth.openai.com/.well-known/jwks.json";
const RESOURCE: &str = "https://api.openai.com/v1";
const DYNAMIC: &str = "dynamic_agent_client";
const DIRECT: &str = "chatgpt.tokens.use.direct";
const SCOPE: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

#[derive(Serialize, Deserialize, Clone, Zeroize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub sub: String,
    pub client_id: String,
    pub nonce_hash: String,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub scopes: Vec<String>,
    pub received_at_ms: i64,
    pub expires_at_ms: i64,
    pub earliest_refresh_at_ms: Option<i64>,
}

impl Grant {
    pub fn authorized(&self) -> bool {
        self.scopes.iter().any(|s| s == DIRECT)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Model {
    pub slug: String,
    pub display_name: String,
}

fn now_ms() -> Result<i64> {
    let raw = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| TEMP)?;
    i64::try_from(raw.as_millis()).map_err(|_| TEMP)
}

fn check(cancel: &AtomicBool, deadline: Instant) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCELLED)
    } else if Instant::now() >= deadline {
        Err(EXPIRED)
    } else {
        Ok(())
    }
}

fn digest(s: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(s.as_bytes()))
}

fn atom(value: &str, max: usize) -> bool {
    !value.is_empty() && value.len() <= max && value.bytes().all(|v| v.is_ascii_graphic())
}

pub struct Pending {
    listener: std::net::TcpListener,
    flow: callback::Flow,
    api: http::Api,
    deadline: Instant,
}

/// Call only after a native user gesture and channel checks. No raw URL crosses IPC.
pub fn start(
    host_id: &str,
    prior: Option<(&str, &str)>,
    consent: bool,
    cancel: &AtomicBool,
) -> Result<Pending> {
    let deadline = Instant::now() + Duration::from_secs(300);
    check(cancel, deadline)?;
    let api = http::Api::new()?;
    api.discover(deadline)?;
    check(cancel, deadline)?;
    let (listener, flow) = callback::bind(prior)?;
    let url = flow.authorize(host_id, consent)?;
    check(cancel, deadline)?;
    callback::launch(&url)?;
    Ok(Pending {
        listener,
        flow,
        api,
        deadline,
    })
}

impl Pending {
    /// Taking ownership makes exchanging the same callback twice impossible.
    pub fn wait(self, cancel: &AtomicBool) -> Result<Grant> {
        let Self {
            listener,
            flow,
            api,
            deadline,
        } = self;
        let reply = flow.receive(listener, cancel, deadline)?;
        check(cancel, deadline)?;
        let mut tokens = api.exchange(&reply, &flow, deadline)?;
        check(cancel, deadline)?;
        let nonce_hash = digest(&flow.nonce);
        let old = flow.prior.as_ref().map(|(sub, _)| sub.as_str());
        let grant = tokens.validate(&api, &reply.client_id, &nonce_hash, old, None, deadline)?;
        check(cancel, deadline)?;
        Ok(grant)
    }
}

#[derive(Deserialize, Zeroize, ZeroizeOnDrop)]
struct Tokens {
    token_type: String,
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    scope: Option<String>,
    expires_in: i64,
    #[zeroize(skip)]
    earliest_refresh_at: Option<Value>,
}

fn earliest(raw: Option<&Value>, now: i64) -> Option<i64> {
    // Only accept absolute instants in the possible lifetime of a new token set.
    // Unknown, relative and ambiguous formats disable refresh, never bring it forward.
    use time::{format_description::well_known::Rfc3339, OffsetDateTime};
    let raw = raw?;
    let numeric = raw.as_i64().or_else(|| raw.as_str()?.parse().ok());
    let low = now.saturating_sub(300_000);
    let high = now.saturating_add(30 * 86_400_000);
    let mut candidates = [
        numeric,
        numeric.and_then(|v| v.checked_mul(1000)),
        raw.as_str()
            .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
            .and_then(|d| i64::try_from(d.unix_timestamp_nanos().div_euclid(1_000_000)).ok()),
    ]
    .into_iter()
    .flatten()
    .filter(|v| (low..=high).contains(v));
    match (candidates.next(), candidates.next()) {
        (Some(v), None) => Some(v),
        _ => Some(i64::MAX),
    }
}

impl Tokens {
    fn validate(
        &mut self,
        api: &http::Api,
        client: &str,
        nonce_hash: &str,
        subject: Option<&str>,
        previous: Option<&Grant>,
        deadline: Instant,
    ) -> Result<Grant> {
        let now = now_ms()?;
        if !self.token_type.eq_ignore_ascii_case("Bearer")
            || !atom(&self.access_token, 32768)
            || !(1..=86_400).contains(&self.expires_in)
            || !atom(client, 256)
            || client == DYNAMIC
            || self
                .refresh_token
                .as_ref()
                .is_some_and(|value| !atom(value, 32768))
        {
            return Err(IDENTITY);
        }
        let scopes = match &self.scope {
            Some(scope) if scope.len() <= 4096 => scope
                .split(' ')
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect::<Vec<_>>(),
            None if previous.is_some() => previous.ok_or(IDENTITY)?.scopes.clone(),
            _ => return Err(IDENTITY),
        };
        if scopes.iter().any(|s| !atom(s, 256))
            || (self.refresh_token.is_none()
                && (previous.is_some() || scopes.iter().any(|s| s == "offline_access")))
            || previous.is_some_and(|g| scopes.iter().any(|s| !g.scopes.contains(s)))
        {
            return Err(IDENTITY);
        }
        let sub = match &self.id_token {
            Some(id) => oidc::verify(
                api,
                id,
                client,
                nonce_hash,
                &self.access_token,
                previous.is_some(),
                deadline,
            )?,
            None if previous.is_some() => subject.ok_or(IDENTITY)?.to_owned(),
            None => return Err(IDENTITY),
        };
        if subject.is_some_and(|expected| expected != sub) {
            return Err(IDENTITY);
        }
        Ok(Grant {
            sub,
            client_id: client.to_owned(),
            nonce_hash: nonce_hash.to_owned(),
            access_token: std::mem::take(&mut self.access_token),
            refresh_token: self.refresh_token.take(),
            scopes,
            received_at_ms: now,
            expires_at_ms: now + self.expires_in * 1000,
            earliest_refresh_at_ms: earliest(self.earliest_refresh_at.as_ref(), now),
        })
    }
}

/// The caller must persist the single-writer refresh claim before calling this.
pub fn refresh(g: &Grant) -> Result<Grant> {
    let now = now_ms()?;
    if now < g.received_at_ms || !g.authorized() || g.refresh_token.is_none() {
        return Err(REAUTH);
    }
    if now < g.expires_at_ms.saturating_sub(120_000)
        || g.earliest_refresh_at_ms.is_some_and(|t| now < t)
    {
        return Err(if now >= g.expires_at_ms { REAUTH } else { TEMP });
    }
    let api = http::Api::new()?;
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut tokens = api.refresh(g, deadline)?;
    // Any failure after a possible rotation requires reconciliation, never replay.
    tokens
        .validate(
            &api,
            &g.client_id,
            &g.nonce_hash,
            Some(&g.sub),
            Some(g),
            deadline,
        )
        .map_err(|_| REAUTH)
}

pub fn revoke(g: &Grant) -> Result<()> {
    http::Api::new()?.revoke(g, Instant::now() + Duration::from_secs(15))
}

pub fn catalog(g: &Grant) -> Result<Vec<Model>> {
    if !g.authorized() || !g.scopes.iter().any(|s| s == "resource.invoke") {
        return Err(CONSENT);
    }
    let now = now_ms()?;
    if now < g.received_at_ms || now >= g.expires_at_ms {
        return Err(REAUTH);
    }
    let doc = http::Api::new()?.catalog(g, Instant::now() + Duration::from_secs(15))?;
    visible(&doc)
}

fn visible(doc: &Value) -> Result<Vec<Model>> {
    let rows = doc["models"].as_array().ok_or(CATALOG)?;
    if !(1..=256).contains(&rows.len()) {
        return Err(CATALOG);
    }
    let mut out: Vec<Model> = Vec::new();
    for row in rows {
        if !row.is_object() {
            return Err(CATALOG);
        }
        if row["visibility"] != "list" {
            continue;
        }
        let slug = row["slug"].as_str().ok_or(CATALOG)?;
        let name = row["display_name"].as_str().ok_or(CATALOG)?;
        if !(1..=128).contains(&slug.len()) || !slug.bytes().all(|c|c.is_ascii_alphanumeric()||b"._:-".contains(&c))
            || out.iter().any(|m|m.slug==slug) || name.trim().is_empty() || name.len()>256
            || name.chars().any(|c|c.is_control() || matches!(c,'\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')) {
            return Err(CATALOG)
        }
        out.push(Model {
            slug: slug.to_owned(),
            display_name: name.to_owned(),
        });
    }
    if out.is_empty() {
        return Err(CATALOG);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scope_loss_and_no_silent_expansion() {
        let now = now_ms().unwrap();
        let g = Grant {
            sub: "fixture".into(),
            client_id: "issued".into(),
            nonce_hash: digest("nonce"),
            access_token: "synthetic".into(),
            refresh_token: Some("old".into()),
            scopes: SCOPE.split(' ').map(String::from).collect(),
            received_at_ms: now,
            expires_at_ms: now + 3_600_000,
            earliest_refresh_at_ms: None,
        };
        assert_eq!(refresh(&g).err(), Some(TEMP)); // too early, no request
        let api = http::Api::new().unwrap();
        let validate = |scopes: &str| {
            let mut tokens: Tokens = serde_json::from_value(json!({
                "token_type":"Bearer","access_token":"new-access","refresh_token":"new-refresh",
                "expires_in":3600,"scope":scopes
            }))
            .unwrap();
            tokens.validate(
                &api,
                &g.client_id,
                &g.nonce_hash,
                Some(&g.sub),
                Some(&g),
                Instant::now() + Duration::from_secs(1),
            )
        };
        assert_eq!(validate("openid unrequested").err(), Some(IDENTITY));
        let limited = validate("openid profile").unwrap();
        assert!(!limited.authorized());
        assert_eq!(catalog(&limited).err(), Some(CONSENT));
        assert_eq!(
            validate(SCOPE).unwrap().refresh_token.as_deref(),
            Some("new-refresh")
        );
    }

    #[test]
    fn refresh_hints_reject_relative_and_unbounded_formats() {
        let now = 1_700_000_000_000;
        assert_eq!(earliest(None, now), None);
        assert_eq!(earliest(Some(&json!(1_700_000_001)), now), Some(now + 1000));
        assert_eq!(
            earliest(Some(&json!("2023-11-14T22:13:21Z")), now),
            Some(now + 1000)
        );
        assert_eq!(earliest(Some(&json!(60)), now), Some(i64::MAX));
    }

    #[test]
    fn visible_catalog_preserves_order_without_trusting_display_names() {
        let first = json!({"slug":"a","visibility":"list","display_name":"Model"});
        let next = json!({"slug":"b","visibility":"list","display_name":"Model"});
        let rows = visible(&json!({"models":[first,{"visibility":"hidden"},next]})).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.slug.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert_eq!(
            visible(&json!({"models":[first,first]})).err(),
            Some(CATALOG)
        );
        assert_eq!(
            visible(&json!({"models":[{"slug":"a","visibility":"list","display_name":"\\n\n"}]}))
                .err(),
            Some(CATALOG)
        );
    }

    #[test]
    fn cancelled_before_discovery() {
        assert_eq!(
            start("urn:uuid:fixture", None, false, &AtomicBool::new(true)).err(),
            Some(CANCELLED)
        );
    }
}
