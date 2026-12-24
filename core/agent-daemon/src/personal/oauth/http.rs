//! A closed set of requests. HTTP clients, headers and endpoints are never IPC parameters.
use super::*;
use reqwest::blocking::{Client, RequestBuilder};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use std::{collections::HashSet, fmt, io::Read};

const DISCOVERY: &str = "https://auth.openai.com/.well-known/openid-configuration";
const MODELS: &str = "https://api.openai.com/v1/models";
const SMALL: u64 = 65536;
const LARGE: u64 = 1024 * 1024;

pub(super) struct Api(Client);

impl Api {
    pub fn new() -> Result<Self> {
        let client = Client::builder()
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .referer(false)
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .user_agent(concat!("Centaurus/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| TEMP)?;
        Ok(Self(client))
    }

    pub fn discover(&self, deadline: Instant) -> Result<()> {
        let doc: Value = read(self.0.get(DISCOVERY), SMALL, deadline)?;
        validate_discovery(&doc)
    }

    pub fn keys(&self, deadline: Instant) -> Result<Value> {
        read(self.0.get(JWKS), LARGE, deadline)
    }

    pub fn exchange(
        &self,
        r: &callback::Reply,
        f: &callback::Flow,
        deadline: Instant,
    ) -> Result<Tokens> {
        let req = self.0.post(TOKEN).form(&[
            ("grant_type", "authorization_code"),
            ("client_id", r.client_id.as_str()),
            ("code", &r.code),
            ("code_verifier", &f.verifier),
            ("redirect_uri", &f.redirect),
            ("resource", RESOURCE),
        ]);
        read(req, SMALL, deadline)
    }

    pub fn refresh(&self, g: &Grant, deadline: Instant) -> Result<Tokens> {
        let req = self.0.post(TOKEN).form(&[
            ("grant_type", "refresh_token"),
            ("client_id", g.client_id.as_str()),
            ("refresh_token", g.refresh_token.as_deref().ok_or(REAUTH)?),
            ("resource", RESOURCE),
        ]);
        // Following handoff, an uncertain outcome may have consumed the rotating credential.
        let (status, body) = fetch(req, SMALL, deadline).map_err(|_| REAUTH)?;
        if status == 200 {
            return strict(&body).map_err(|_| REAUTH);
        }
        let error: Value = strict(&body).map_err(|_| REAUTH)?;
        match (status, code(&error)) {
            (
                429 | 503,
                Some(
                    "temporarily_unavailable"
                    | "rate_limit_exceeded"
                    | "subscription_sharing_usage_unavailable",
                ),
            ) => Err(TEMP),
            _ => Err(REAUTH),
        }
    }

    pub fn revoke(&self, g: &Grant, deadline: Instant) -> Result<()> {
        let req = self.0.post(REVOKE).form(&[
            ("token", g.refresh_token.as_deref().ok_or(REAUTH)?),
            ("token_type_hint", "refresh_token"),
            ("client_id", &g.client_id),
        ]);
        let (status, body) = fetch(req, SMALL, deadline)?;
        if status == 200 && body.is_empty() {
            Ok(())
        } else {
            Err(TEMP)
        }
    }

    pub fn catalog(&self, g: &Grant, deadline: Instant) -> Result<Value> {
        read(
            self.0.get(MODELS).bearer_auth(&g.access_token),
            LARGE,
            deadline,
        )
    }
}

fn validate_discovery(doc: &Value) -> Result<()> {
    if doc["issuer"] == ISSUER
        && doc["authorization_endpoint"] == AUTHORIZE
        && doc["token_endpoint"] == TOKEN
        && doc["revocation_endpoint"] == REVOKE
        && doc["jwks_uri"] == JWKS
        && doc["id_token_signing_alg_values_supported"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|a| a == "RS256"))
    {
        Ok(())
    } else {
        Err(IDENTITY)
    }
}

fn code(error: &Value) -> Option<&str> {
    error["error"]["code"]
        .as_str()
        .or_else(|| error["error"].as_str())
}

fn fetch(req: RequestBuilder, limit: u64, deadline: Instant) -> Result<(u16, Zeroizing<Vec<u8>>)> {
    let timeout = deadline
        .saturating_duration_since(Instant::now())
        .min(Duration::from_secs(15));
    if timeout.is_zero() {
        return Err(EXPIRED);
    }
    let end = Instant::now() + timeout;
    let response = req.timeout(timeout).send().map_err(|_| TEMP)?;
    if response.status().is_redirection() || response.content_length().is_some_and(|n| n > limit) {
        return Err(TEMP);
    }
    let status = response.status().as_u16();
    let mut body = Zeroizing::new(Vec::new());
    response
        .take(limit + 1)
        .read_to_end(&mut body)
        .map_err(|_| TEMP)?;
    if body.len() as u64 > limit || Instant::now() > end {
        return Err(TEMP);
    }
    Ok((status, body))
}

fn read<T: de::DeserializeOwned>(req: RequestBuilder, limit: u64, deadline: Instant) -> Result<T> {
    let (status, body) = fetch(req, limit, deadline)?;
    if status == 200 {
        return strict(&body);
    }
    let error: Value = strict(&body).map_err(|_| TEMP)?;
    Err(match (status, code(&error)) {
        (429, Some("subscription_sharing_usage_limit_exceeded")) => "ERR_PLAN_LIMIT",
        (
            403,
            Some(
                "subscription_sharing_user_not_eligible"
                | "subscription_sharing_route_not_supported",
            ),
        ) => "ERR_PLAN_UNAVAILABLE",
        (400, Some("subscription_sharing_unsupported_capability")) => "ERR_MODEL_CAPABILITY",
        (400, Some("invalid_grant")) => CALLBACK,
        (400 | 401, Some("invalid_client")) => IDENTITY,
        _ => TEMP,
    })
}

// Validate decoded keys recursively, including unknown extension fields, before
// deserializing into a provider DTO. A Value alone silently overwrites duplicates.
struct Unique;
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        d.deserialize_any(Unique)
    }
}
impl<'de> Visitor<'de> for Unique {
    type Value = Unique;
    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("strict JSON")
    }
    fn visit_unit<E>(self) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_bool<E>(self, _: bool) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_i64<E>(self, _: i64) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_u64<E>(self, _: u64) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_f64<E: de::Error>(self, n: f64) -> std::result::Result<Self, E> {
        if !n.is_finite() {
            return Err(E::custom("nonfinite number"));
        }
        Ok(self)
    }
    fn visit_str<E>(self, _: &str) -> std::result::Result<Self, E> {
        Ok(self)
    }
    fn visit_map<M: MapAccess<'de>>(self, mut m: M) -> std::result::Result<Self, M::Error> {
        let mut seen = HashSet::new();
        while let Some(k) = m.next_key::<String>()? {
            if !seen.insert(k) {
                return Err(de::Error::custom("duplicate"));
            }
            m.next_value::<Unique>()?;
        }
        Ok(self)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Self, A::Error> {
        while seq.next_element::<Unique>()?.is_some() {}
        Ok(self)
    }
}

pub(super) fn strict<T: de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice::<Unique>(bytes).map_err(|_| IDENTITY)?;
    serde_json::from_slice(bytes).map_err(|_| IDENTITY)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_duplicate_keys_or_alternate_routes() {
        assert!(strict::<Value>(br#"{"a":[{"x":1,"\u0078":false}]}"#).is_err());
        let mut doc = serde_json::json!({"issuer":ISSUER,"authorization_endpoint":AUTHORIZE,
            "token_endpoint":TOKEN,"revocation_endpoint":REVOKE,"jwks_uri":JWKS,
            "id_token_signing_alg_values_supported":["RS256"]});
        validate_discovery(&doc).unwrap();
        doc["jwks_uri"] = "https://example.invalid".into();
        assert!(validate_discovery(&doc).is_err());
    }
}
