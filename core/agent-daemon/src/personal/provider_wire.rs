//! API Key transport. A call is a single POST to a compiled-in service.
//! Dropping the future cancels I/O. Never retry, expose upstream errors,
//! or release provisional text before both protocol and HTTP completion.
mod member;
mod stream;
#[cfg(test)]
mod tests;
mod tools;

use super::{oauth::strict_json, store::valid_model};
#[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
pub(super) use member::send_sol_probe;
pub(super) use member::{member_quote, send_member};
use reqwest::{header, Client, Request};
use serde_json::{json, Value};
use std::time::Duration;
use stream::Stream;
use tools::Turn;

const HTTP: &str = "ERR_CUSTOM_HTTP";
const INVALID: &str = "ERR_CUSTOM_RESULT";
const MAX_TEXT: usize = 16 * 1024;
const MAX_ANSWER: usize = 64 * 1024;
// Token-sized SSE frames repeat protocol metadata on every delta.
const MAX_WIRE: usize = 4 * 1024 * 1024;
const MAX_FRAME: usize = 128 * 1024;
type Checked<T> = Result<T, &'static str>;

#[derive(Default)]
pub(super) struct Reply {
    pub(super) answer: String,
    /// In-memory only. The private _wire field is part of the next request
    /// to this provider, never a tool argument, audit record or UI result.
    pub(super) call: Option<Value>,
    pub(super) input_tokens: Option<u64>,
    pub(super) output_tokens: Option<u64>,
    pub(super) total_tokens: Option<u64>,
}

/// The receipt contains public-rate accounting, never a provider invoice.
/// Keep provenance and cache detail separate from the five-key ledger shape.
pub(super) struct MemberReply {
    pub(super) reply: Reply,
    /// The terminal receipt is valid, but no content or tool may be used.
    pub(super) rejected: bool,
    pub(super) usage: Value,
    pub(super) cost_basis: &'static str,
    pub(super) cache_read: Option<u64>,
    pub(super) cache_write: Option<u64>,
}

pub(super) fn endpoint(provider: &str) -> Option<&'static str> {
    match provider {
        "OpenAI" => Some("https://api.openai.com/v1/chat/completions"),
        "Claude" => Some("https://api.anthropic.com/v1/messages"),
        "Gemini" => {
            Some("https://generativelanguage.googleapis.com/v1beta/openai/chat/completions")
        }
        "DeepSeek" => Some("https://api.deepseek.com/chat/completions"),
        _ => None,
    }
}

fn client() -> Checked<Client> {
    Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .referer(false)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(120))
        .user_agent(concat!("Centaurus/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| HTTP)
}

#[cfg(test)]
fn request(
    client: &Client,
    provider: &str,
    model: &str,
    key: &str,
    text: &str,
) -> Checked<Request> {
    post(
        client,
        key,
        Turn {
            provider,
            model,
            text,
            tools: &[],
            history: &[],
        },
    )
}

#[cfg(test)]
fn post(client: &Client, key: &str, turn: Turn<'_>) -> Checked<Request> {
    post_guided(client, key, turn, &[])
}
fn post_guided(
    client: &Client,
    key: &str,
    turn: Turn<'_>,
    preferences: &[String],
) -> Checked<Request> {
    let guidance = super::providers::system_guidance(preferences);
    post_for(client, key, turn, &guidance, None)
}

fn post_for(
    client: &Client,
    key: &str,
    turn: Turn<'_>,
    guidance: &str,
    member: Option<member::Rate>,
) -> Checked<Request> {
    let Turn {
        provider,
        model,
        text,
        ..
    } = turn;
    let url = endpoint(provider).ok_or(INVALID)?;
    if !(8..=4096).contains(&key.len())
        || !key.bytes().all(|c| c.is_ascii_graphic())
        || !valid_model(model)
        || text.len() > MAX_TEXT
        || text.trim().is_empty()
        || text.chars().any(|c| (c.is_control() && !matches!(c, '\n' | '\t')) ||
            matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'))
        || text.contains(key)
        || model.contains(key)
    {
        return Err(INVALID);
    }
    let mut body = json!({
        "model": model, "messages":[{"role":"user","content":text}],
        "max_tokens": 2048, "stream": true
    });
    turn.configure(&mut body, key)?;
    if let Some(rate) = member {
        rate.configure(turn, guidance, &mut body)?;
    }
    if !guidance.is_empty() {
        if guidance.contains(key) || guidance.len() + text.len() > MAX_TEXT {
            return Err(INVALID);
        }
        if provider == "Claude" {
            body["system"] = json!(guidance);
        } else {
            body["messages"]
                .as_array_mut()
                .ok_or(INVALID)?
                .insert(0, json!({"role":"system","content":guidance}));
        }
    }
    let post = client
        .post(url)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "text/event-stream")
        .header(header::ACCEPT_ENCODING, "identity");
    let post = if provider == "Claude" {
        let mut value = header::HeaderValue::from_str(key).map_err(|_| INVALID)?;
        value.set_sensitive(true);
        post.header("x-api-key", value)
            .header("anthropic-version", "2026-10-21")
    } else {
        body["stream_options"] = json!({"include_usage": true});
        post.bearer_auth(key)
    };
    post.body(serde_json::to_vec(&body).map_err(|_| INVALID)?)
        .build()
        .map_err(|_| HTTP)
}

fn validate_headers(headers: &header::HeaderMap) -> Checked<()> {
    let mut types = headers.get_all(header::CONTENT_TYPE).iter();
    let media = types.next().and_then(|v| v.to_str().ok()).ok_or(INVALID)?;
    let mut parts = media.split(';').map(str::trim);
    let mut enc = headers.get_all(header::CONTENT_ENCODING).iter();
    if types.next().is_some()
        || !parts
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("text/event-stream"))
        || parts.any(|s| {
            !s.split_once('=').is_some_and(|(k, v)| {
                k.trim().eq_ignore_ascii_case("charset")
                    && v.trim().trim_matches('"').eq_ignore_ascii_case("utf-8")
            })
        })
        || enc
            .next()
            .is_some_and(|v| !v.as_bytes().eq_ignore_ascii_case(b"identity"))
        || enc.next().is_some()
    {
        return Err(INVALID);
    }
    Ok(())
}

pub(super) async fn send_turn(
    provider: &str,
    model: &str,
    key: &str,
    text: &str,
    tools: &[Value],
    history: &[Value],
    preferences: &[String],
) -> Checked<Reply> {
    let turn = Turn {
        provider,
        model,
        text,
        tools,
        history,
    };
    let client = client()?;
    let post = post_guided(&client, key, turn, preferences)?;
    receive(client, post, Stream::turn(turn)).await?.finish(key)
}

async fn receive<'a>(client: Client, post: Request, mut stream: Stream<'a>) -> Checked<Stream<'a>> {
    let mut response = client.execute(post).await.map_err(|_| HTTP)?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(HTTP);
    }
    validate_headers(response.headers())?;
    if response
        .content_length()
        .is_some_and(|n| n > MAX_WIRE as u64)
    {
        return Err(INVALID);
    }
    while let Some(bytes) = response.chunk().await.map_err(|_| HTTP)? {
        stream.feed(&bytes)?;
    }
    Ok(stream)
}
