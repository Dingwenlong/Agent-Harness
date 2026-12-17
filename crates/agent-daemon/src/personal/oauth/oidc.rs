//! Strict OIDC ID-token verification. No ID token is used as an API credential.
use super::*;
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use subtle::ConstantTimeEq;

fn decoded(s: &str) -> Result<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(s).map_err(|_| IDENTITY)
}

fn inspect(id: &str) -> Result<String> {
    if !atom(id, 32768) {
        return Err(IDENTITY);
    }
    let mut parts = id.split('.');
    let header: Value = http::strict(&decoded(parts.next().ok_or(IDENTITY)?)?)?;
    if header["alg"] != "RS256"
        || header
            .as_object()
            .ok_or(IDENTITY)?
            .keys()
            .any(|k| !matches!(k.as_str(), "alg" | "kid" | "typ"))
    {
        return Err(IDENTITY);
    }
    let kid = header["kid"]
        .as_str()
        .filter(|v| atom(v, 256))
        .ok_or(IDENTITY)?;
    let claims = Zeroizing::new(decoded(parts.next().ok_or(IDENTITY)?)?);
    let _: Value = http::strict(&claims)?;
    if decoded(parts.next().ok_or(IDENTITY)?)?.is_empty() || parts.next().is_some() {
        return Err(IDENTITY);
    }
    Ok(kid.to_owned())
}

fn select(set: &Value, kid: &str) -> Result<Option<DecodingKey>> {
    let keys = set["keys"].as_array().ok_or(IDENTITY)?;
    let mut matched = keys.iter().filter(|k| k["kid"] == kid);
    let Some(k) = matched.next() else {
        return Ok(None);
    };
    if matched.next().is_some()
        || k["kty"] != "RSA"
        || k.get("alg").is_some_and(|v| v != "RS256")
        || k.get("use").is_some_and(|v| v != "sig")
        || k.get("key_ops").is_some_and(|ops| {
            !ops.as_array()
                .is_some_and(|a| a.iter().any(|op| op == "verify"))
        })
    {
        return Err(IDENTITY);
    }
    let n = k["n"].as_str().ok_or(IDENTITY)?;
    let e = k["e"].as_str().ok_or(IDENTITY)?;
    let modulus = decoded(n)?;
    if !(256..=1024).contains(&modulus.len())
        || modulus[0] == 0
        || (modulus.len() == 256 && modulus[0] < 128)
    {
        return Err(IDENTITY);
    }
    Ok(Some(
        DecodingKey::from_rsa_components(n, e).map_err(|_| IDENTITY)?,
    ))
}

fn authenticate(
    key: &DecodingKey,
    id: &str,
    client: &str,
    nonce_hash: &str,
    access: &str,
    refresh: bool,
) -> Result<String> {
    let mut validation = Validation::new(Algorithm::RS256);
    validation.leeway = 0;
    validation.set_audience(&[client]);
    validation.set_issuer(&[ISSUER]);
    let claims = jsonwebtoken::decode::<Value>(id, key, &validation)
        .map_err(|_| IDENTITY)?
        .claims;
    let now = now_ms()? / 1000;
    let issued = claims["iat"].as_i64().ok_or(IDENTITY)?;
    let exp = claims["exp"].as_i64().ok_or(IDENTITY)?;
    let aud = &claims["aud"];
    if claims["iss"] != ISSUER
        || !(aud == client
            || aud
                .as_array()
                .is_some_and(|a| a.len() == 1 && a[0] == client))
        || claims.get("azp").is_some_and(|v| v != client)
        || issued <= 0
        || issued > now + 60
        || issued >= exp
        || exp <= now
        || claims
            .get("nbf")
            .is_some_and(|v| v.as_i64().is_none_or(|t| t > now + 60))
    {
        return Err(IDENTITY);
    }
    if !refresh || claims.get("nonce").is_some() {
        let nonce = claims["nonce"].as_str().ok_or(IDENTITY)?;
        if !bool::from(digest(nonce).as_bytes().ct_eq(nonce_hash.as_bytes())) {
            return Err(IDENTITY);
        }
    }
    if let Some(hash) = claims.get("at_hash") {
        let expected = URL_SAFE_NO_PAD.encode(&Sha256::digest(access.as_bytes())[..16]);
        if !bool::from(
            expected
                .as_bytes()
                .ct_eq(hash.as_str().ok_or(IDENTITY)?.as_bytes()),
        ) {
            return Err(IDENTITY);
        }
    }
    Ok(claims["sub"]
        .as_str()
        .filter(|s| atom(s, 256))
        .ok_or(IDENTITY)?
        .to_owned())
}

pub(super) fn verify(
    api: &http::Api,
    id: &str,
    client: &str,
    nonce_hash: &str,
    access: &str,
    refresh: bool,
    deadline: Instant,
) -> Result<String> {
    let kid = inspect(id)?;
    for _ in 0..2 {
        if let Some(key) = select(&api.keys(deadline)?, &kid)? {
            return authenticate(&key, id, client, nonce_hash, access, refresh);
        }
    }
    Err(IDENTITY)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Optional TLS compatibility check. Reads only public OIDC metadata.
    #[test]
    #[ignore = "contacts OpenAI public discovery and JWKS endpoints"]
    fn public_discovery_and_jwks() {
        let api = http::Api::new().expect("HTTPS client creation failed");
        let deadline = Instant::now() + Duration::from_secs(30);
        api.discover(deadline)
            .expect("OpenID metadata unavailable or incompatible");
        let doc = api.keys(deadline).expect("public signing keys unavailable");
        let keys = doc["keys"].as_array().expect("unexpected JWKS envelope");
        assert!(
            keys.iter()
                .filter_map(|k| k["kid"].as_str())
                .any(|kid| matches!(select(&doc, kid), Ok(Some(_)))),
            "no compatible signing key"
        );
    }

    #[test]
    fn synthetic_rsa_signature_requires_unique_key_subject_and_nonce() {
        // Public test vector. Private key discarded at generation, no service account.
        let header = "eyJraWQiOiJzeW50aGV0aWMiLCJhbGciOiJSUzI1NiJ9";
        let claims="eyJzdWIiOiJmaXh0dXJlLXVzZXIiLCJpYXQiOjE3MDAwMDAwMDAsImV4cCI6NDEwMjQ0NDgwMCwiYXVkIjoiZml4dHVyZSIsImlzcyI6Imh0dHBzOi8vYXV0aC5vcGVuYWkuY29tIiwibm9uY2UiOiJmaXh0dXJlLW5vbmNlIn0";
        let signature="UTFv0lT9hiuWGI68kLC5sOYhhXg3PVAHLiaZK3lnRLjRJVreK9Jo6uzqtOFuf1Rz182_OuCicZmVm-uwDlOo4uK7YA4IzXmBzj3a7OAMq1y9JeRTpbM__qo8z2x0BO4etZrgADP8IqyscEga2ZfydMPRXDEsB-Bs07nW7fQEF45FfSd4MbcF5tWttiX-c5N4KnxaZd3aqqXyxR344hQACnjZaAiyaPn9uVIO_wzvLF3PNxR7wtXNKu-MOLrwTyhQqR-EB8cMpv50P-nkxjIOcgyM71AM-PfsnxvR2iO8Mx3IXqZOt_hvPKVqtDnSeH6Rx1zIMDphhsqYdwjj1tBIcQ";
        let public_n="st-D3TvXJl8XKM82_WFhrQOPhc3PPEjCF6msuMbogANPXn9CELkpxtlX_cQy4FBMSnf8zTwueg0ovKZiDq1MW9-PCtrQAwBXCUjDigtKBBSVaBcRHuJUW-E4Pf4mfWyFvDruAtwEQG3k-GCUgrzSsq8g8VK3r0IhUb7MfzLUBLIGOaY4DEYBKuf7_0Giysw4t2jdY5VrX8-fCY2t0RAC7n3OCtxii3ewCy7AbqzqOAUB_LfRfTlcaJ6YN2ypbQ8OvLPFHfVAWaszLkXHZ82Zx9lAg198NSmB0hQHT1QjWLIWuUXC3cPySGgMf7ns28DH6oSloM15Ok-jSlEL0cIU9Q";
        let id = format!("{header}.{claims}.{signature}");
        let kid = inspect(&id).unwrap();
        let row = serde_json::json!({"kid":"synthetic","n":public_n,"e":"AQAB","kty":"RSA","alg":"RS256","use":"sig"});
        let key = select(&serde_json::json!({"keys":[row]}), &kid)
            .unwrap()
            .unwrap();
        let nonce = digest("fixture-nonce");
        assert_eq!(
            authenticate(&key, &id, "fixture", &nonce, "test", false),
            Ok("fixture-user".into())
        );
        assert_eq!(
            authenticate(&key, &id, "fixture", "wrong", "test", false),
            Err(IDENTITY)
        );
        assert_eq!(
            authenticate(&key, &id, "wrong", &nonce, "test", false),
            Err(IDENTITY)
        );
        let tampered = format!("{header}.{claims}.A{}", &signature[1..]);
        assert_eq!(
            authenticate(&key, &tampered, "fixture", &nonce, "test", false),
            Err(IDENTITY)
        );
        assert!(select(&serde_json::json!({"keys":[row,row]}), &kid).is_err());
    }
}
