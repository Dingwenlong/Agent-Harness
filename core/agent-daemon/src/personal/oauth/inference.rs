//! One foreground ChatGPT plan request. No generic HTTP target, API key, history,
//! tool definitions, background work or automatic retries. The caller owns the
//! one-shot authorization and must recheck it before publishing any result.
mod events;
mod transport;
pub use transport::ResponseInfo;
#[cfg(test)]
mod tests;

use super::{http, Grant, CANCELLED, CONSENT, EXPIRED, REAUTH, TEMP};
use events::Stream;
use reqwest::{header, Client, Request};
use serde_json::{json, Value};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use zeroize::Zeroizing;

pub const INSTRUCTIONS: &str = "请直接回答本次用户输入。仅输出纯文本，不调用工具。";
pub const MAX_INPUT: usize = 16 * 1024;
pub const MAX_OUTPUT: usize = 64 * 1024;
pub const TIMEOUT_SECS: u64 = 120;
const ENDPOINT: &str = "https://api.openai.com/v1/responses";
const MAX_ERROR: usize = 64 * 1024;
const MAX_WIRE: usize = 8 * 1024 * 1024;
const INVALID: &str = "ERR_MODEL_STREAM";
const LIMIT: &str = "ERR_MODEL_LIMIT";
const UNSUPPORTED: &str = "ERR_MODEL_CAPABILITY";
const QUOTA: &str = "ERR_PLAN_LIMIT";
const INELIGIBLE: &str = "ERR_PLAN_UNAVAILABLE";

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub struct Usage {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub total: Option<u64>,
}

pub struct Output {
    pub response_info: Option<Box<ResponseInfo>>,
    pub text: String,
    pub usage: Usage,
}

#[derive(Debug)]
pub struct Failure {
    pub response_info: Option<Box<ResponseInfo>>,
    pub code: &'static str,
    pub usage: Usage,
}

type Checked<T> = Result<T, &'static str>;

/// Only exact, machine-readable quota / eligibility failures can fence an
/// account. A proxy page, provider message or bare HTTP status never suffices.
fn provider_error(status: Option<u16>, code: Option<&str>) -> &'static str {
    match (status, code) {
        (None | Some(429), Some("subscription_sharing_usage_limit_exceeded")) => QUOTA,
        (None | Some(403), Some("subscription_sharing_user_not_eligible")) => INELIGIBLE,
        (None | Some(400), Some("subscription_sharing_unsupported_capability")) => UNSUPPORTED,
        (None | Some(403), Some("subscription_sharing_route_not_supported")) => "ERR_MODEL_CONFIG",
        (
            None | Some(403),
            Some("chatpass_v2_scope_not_authorized" | "chatpass_v2_invalid_authorization_context"),
        ) => CONSENT,
        _ => TEMP,
    }
}

fn check_live(grant: &Grant, cancel: &AtomicBool) -> Checked<()> {
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED);
    }
    if !grant.authorized() || !grant.scopes.iter().any(|s| s == "resource.invoke") {
        return Err(CONSENT);
    }
    let now = super::now_ms()?;
    if now < grant.received_at_ms
        || now >= grant.expires_at_ms
        || !super::atom(&grant.access_token, 32768)
    {
        return Err(REAUTH);
    }
    Ok(())
}

fn request(
    client: &Client,
    grant: &Grant,
    model: &str,
    input: &str,
    instructions: &str,
    cancel: &AtomicBool,
) -> Checked<Request> {
    if !(1..=128).contains(&model.len())
        || !model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
    {
        return Err(UNSUPPORTED);
    }
    if input.len() + instructions.len().saturating_sub(INSTRUCTIONS.len()) > MAX_INPUT
        || input.trim().is_empty()
        || input.contains('\0')
    {
        return Err(LIMIT);
    }
    let bytes = serde_json::to_vec(&json!({
        "model": model, "instructions":instructions, "input":[{"role":"user","content":input}],
        "store":false, "stream":true
    }))
    .map_err(|_| INVALID)?;
    post(client, grant, bytes, cancel)
}
fn post(client: &Client, grant: &Grant, bytes: Vec<u8>, cancel: &AtomicBool) -> Checked<Request> {
    check_live(grant, cancel)?;
    client
        .post(ENDPOINT)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "text/event-stream")
        .header(header::ACCEPT_ENCODING, "identity")
        .bearer_auth(&grant.access_token)
        .body(bytes)
        .build()
        .map_err(|_| TEMP)
}

fn admission(status: u16, body: &[u8]) -> &'static str {
    let Ok(error) = http::strict::<Value>(body) else {
        return TEMP;
    };
    provider_error(Some(status), error["error"]["code"].as_str())
}

enum Payload<'a> {
    Plain(&'a str, &'a str, &'a str),
    History(super::super::text::HistoryRequest),
}
async fn exchange(
    grant: &Grant,
    payload: Payload<'_>,
    cancel: &AtomicBool,
    stream: &mut Stream,
    report: &mut Option<Box<ResponseInfo>>,
    mut delta: impl FnMut(&str) -> bool,
) -> Checked<()> {
    let client = Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .referer(false)
        .connect_timeout(Duration::from_secs(10))
        .user_agent(concat!("Centaurus/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| TEMP)?;
    let req = match payload {
        Payload::Plain(model, input, instructions) => {
            request(&client, grant, model, input, instructions, cancel)?
        }
        Payload::History(claim) => post(&client, grant, claim.body()?, cancel)?,
    };
    check_live(grant, cancel)?;
    let mut res = client.execute(req).await.map_err(|_| TEMP)?;
    let status = res.status().as_u16();
    let info = report.insert(Box::new(ResponseInfo::capture(
        status,
        res.version(),
        res.headers(),
    )));
    if status != 200 {
        if !(400..600).contains(&status) {
            return Err(TEMP);
        }
        let mut body = Zeroizing::new(Vec::new());
        while let Some(bytes) = res.chunk().await.map_err(|_| TEMP)? {
            if bytes.len() > MAX_ERROR - body.len() {
                return Err(TEMP);
            }
            body.extend_from_slice(&bytes)
        }
        return Err(admission(status, &body));
    }
    let mut reader = transport::Reader::new(info, stream)?;
    while let Some(bytes) = res.chunk().await.map_err(|_| "ERR_STREAM_READ")? {
        if cancel.load(Ordering::Acquire) {
            return Err(CANCELLED);
        }
        reader.feed(&bytes, &mut |s| !cancel.load(Ordering::Acquire) && delta(s))?;
    }
    reader.finish()
}

/// Dropping the losing future aborts network I/O, including a response whose
/// next byte never arrives. An already cancelled attempt must not poll the POST.
async fn interruptible(
    cancel: &AtomicBool,
    timeout: Duration,
    work: impl std::future::Future<Output = Checked<()>>,
) -> Checked<()> {
    let cancelled = async {
        while !cancel.load(Ordering::Acquire) {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    };
    tokio::select! {
        biased;
        _ = cancelled => Err(CANCELLED),
        _ = tokio::time::sleep(timeout) => Err(EXPIRED),
        result = work => result,
    }
}

/// The caller runs this on its per-attempt worker.
pub fn send(
    grant: &Grant,
    model: &str,
    input: &str,
    instructions: &str,
    cancel: &AtomicBool,
    delta: impl FnMut(&str) -> bool,
) -> Result<Output, Failure> {
    execute(
        grant,
        Payload::Plain(model, input, instructions),
        cancel,
        delta,
    )
}
pub(in crate::personal) fn send_history(
    grant: &Grant,
    claim: super::super::text::HistoryRequest,
    cancel: &AtomicBool,
    delta: impl FnMut(&str) -> bool,
) -> Result<Output, Failure> {
    execute(grant, Payload::History(claim), cancel, delta)
}
fn execute(
    grant: &Grant,
    payload: Payload<'_>,
    cancel: &AtomicBool,
    delta: impl FnMut(&str) -> bool,
) -> Result<Output, Failure> {
    let mut state = Stream::default();
    let mut response_info = None;
    let run = || -> Checked<()> {
        check_live(grant, cancel)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| TEMP)?;
        let result = runtime.block_on(interruptible(
            cancel,
            Duration::from_secs(TIMEOUT_SECS),
            exchange(
                grant,
                payload,
                cancel,
                &mut state,
                &mut response_info,
                delta,
            ),
        ));
        // Don't wait indefinitely for the OS resolver on runtime teardown.
        runtime.shutdown_timeout(Duration::from_millis(100));
        result?;
        if cancel.load(Ordering::Acquire) {
            return Err(CANCELLED);
        }
        Ok(())
    };
    match run() {
        Ok(()) => Ok(Output {
            response_info,
            text: state.text,
            usage: state.usage,
        }),
        Err(code) => Err(Failure {
            response_info,
            code,
            usage: state.usage,
        }),
    }
}
