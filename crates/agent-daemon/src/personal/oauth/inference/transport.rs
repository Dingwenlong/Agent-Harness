//! Closed, local-only description of the response. Never persist a HeaderMap,
//! arbitrary parameter values, cookies, authorization, request IDs or body bytes.
use super::{header, Checked, Stream, Value, LIMIT, MAX_WIRE};
use reqwest::Version;
use serde::{Deserialize, Serialize};

const MEDIA: &str = "ERR_STREAM_MEDIA";
const ENCODING: &str = "ERR_STREAM_ENCODING";
const BODY: &str = "ERR_STREAM_BODY";
const MAX_TYPES: usize = 8;
const MAX_PREFIX: usize = 4096;
const KNOWN: &[&str] = &[
    "text/event-stream",
    "text/plain",
    "application/octet-stream",
    "application/json",
    "application/problem+json",
    "application/x-ndjson",
    "application/x-event-stream",
    "application/x-sse",
    "text/html",
    "application/xhtml+xml",
    "application/xml",
    "text/xml",
    "application/grpc",
    "text/json",
    "binary/octet-stream",
];
const CHARSETS: &[&str] = &["utf-8", "utf8", "us-ascii", "other", "invalid"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Body {
    Unchecked,
    Empty,
    Sse,
    ValidatedSse,
    Json,
    Html,
    Other,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResponseInfo {
    status: u16,
    protocol: String,
    fields: u16,
    content_types: Vec<String>,
    encoding: String,
    transfer: String,
    length: Option<u64>,
    body: Body,
}

fn coding(headers: &header::HeaderMap, name: header::HeaderName) -> String {
    let mut values = headers.get_all(name).iter();
    let Some(raw) = values.next() else {
        return "absent".into();
    };
    if values.next().is_some() {
        return "multiple".into();
    }
    match raw
        .to_str()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        s @ ("gzip" | "deflate" | "br" | "zstd" | "identity" | "chunked") => s.to_owned(),
        _ => "other".to_owned(),
    }
}

fn media(raw: &str) -> String {
    let mut parts = raw.split(';');
    let name = parts.next().unwrap_or_default().trim().to_ascii_lowercase();
    if name.is_empty() {
        return "empty".into();
    }
    if !KNOWN.contains(&name.as_str()) {
        return "other".into();
    }
    let mut charset = None;
    for part in parts {
        if let Some((key, value)) = part.split_once('=') {
            if key.trim().eq_ignore_ascii_case("charset") {
                if charset.is_some() {
                    return format!("{name}; charset=invalid");
                }
                let value = value.trim().trim_matches('"').to_ascii_lowercase();
                charset = Some(if CHARSETS.contains(&value.as_str()) {
                    value
                } else {
                    "other".into()
                });
            }
        }
    }
    match charset {
        Some(cs) => format!("{name}; charset={cs}"),
        None => name,
    }
}

impl ResponseInfo {
    pub(in crate::personal) fn capture(
        status: u16,
        version: Version,
        headers: &header::HeaderMap,
    ) -> Self {
        let mut fields = 0u16;
        let mut content_types = Vec::new();
        for raw in headers.get_all(header::CONTENT_TYPE) {
            fields = fields.saturating_add(1);
            if content_types.len() > MAX_TYPES {
                continue;
            }
            let Ok(s) = raw.to_str() else {
                content_types.push("invalid".into());
                continue;
            };
            // Some intermediaries combine repeated fields. An unexpected
            // comma in a quoted parameter is ambiguous and fails closed.
            for value in s.split(',') {
                if content_types.len() >= MAX_TYPES {
                    content_types.push("overflow".into());
                    break;
                }
                content_types.push(media(value))
            }
        }
        let length = headers
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
            .filter(|n| *n <= 9_007_199_254_740_991);
        Self {
            status,
            fields,
            content_types,
            length,
            body: Body::Unchecked,
            protocol: match version {
                Version::HTTP_11 => "HTTP/1.1",
                Version::HTTP_10 => "HTTP/1.0",
                Version::HTTP_2 => "HTTP/2",
                Version::HTTP_3 => "HTTP/3",
                _ => "other",
            }
            .into(),
            encoding: coding(headers, header::CONTENT_ENCODING),
            transfer: coding(headers, header::TRANSFER_ENCODING),
        }
    }

    // Old v5 attempts lack this optional projection. Malformed diagnostic
    // data must not make a task unreadable or cross the renderer boundary.
    pub(in crate::personal) fn project(value: &Value) -> Option<Self> {
        let p: Self = serde_json::from_value(value.clone()).ok()?;
        if !(100..=599).contains(&p.status)
            || p.content_types.len() > MAX_TYPES + 1
            || (p.fields == 0) != p.content_types.is_empty()
            || p.length.is_some_and(|n| n > 9_007_199_254_740_991)
            || !matches!(
                p.protocol.as_str(),
                "HTTP/1.0" | "HTTP/1.1" | "HTTP/2" | "HTTP/3" | "other"
            )
            || ![&p.encoding, &p.transfer].iter().all(|s| {
                matches!(
                    s.as_str(),
                    "absent"
                        | "multiple"
                        | "gzip"
                        | "deflate"
                        | "br"
                        | "zstd"
                        | "identity"
                        | "chunked"
                        | "other"
                )
            })
            || !p.content_types.iter().all(|s| {
                matches!(s.as_str(), "invalid" | "empty" | "other" | "overflow") || media(s) == *s
            })
        {
            return None;
        }
        Some(p)
    }

    // Identical repeated labels are fine. A missing or generic label
    // requires SSE framing and the same complete event chain, with no live
    // preview. Never interpret the payload as HTML or a plain JSON answer.
    fn policy(&self) -> Checked<bool> {
        if !matches!(self.encoding.as_str(), "absent" | "identity") {
            return Err(ENCODING);
        }
        if self.length.is_some_and(|n| n > MAX_WIRE as u64) {
            return Err(LIMIT);
        }
        let mut declared = None;
        for label in &self.content_types {
            let (name, charset) = label.split_once("; charset=").unwrap_or((label, "utf-8"));
            if !matches!(charset, "utf-8" | "utf8")
                || !matches!(
                    name,
                    "text/event-stream"
                        | "empty"
                        | "text/plain"
                        | "application/octet-stream"
                        | "application/json"
                        | "application/x-event-stream"
                        | "application/x-sse"
                        | "binary/octet-stream"
                        | "text/json"
                )
            {
                return Err(MEDIA);
            }
            if declared.is_some_and(|old| old != name) {
                return Err(MEDIA);
            }
            declared = Some(name);
        }
        Ok(declared == Some("text/event-stream"))
    }
}

// Look only at an early, bounded prefix, even when the BOM and first SSE
// field are split across HTTP chunks. No reconnection or second decoder.
fn detect(bytes: &[u8]) -> Body {
    let bom = b"\xef\xbb\xbf";
    if bytes.len() < bom.len() && bom.starts_with(bytes) {
        return Body::Unchecked;
    }
    let bytes = bytes.strip_prefix(bom).unwrap_or(bytes).trim_ascii_start();
    if bytes.is_empty() {
        return Body::Unchecked;
    }
    if matches!(bytes[0], b'{' | b'[') {
        return Body::Json;
    }
    if bytes[0] == b'<' {
        return Body::Html;
    }
    for field in [b"data:".as_slice(), b"event:", b":", b"id:", b"retry:"] {
        if bytes.starts_with(field) {
            return Body::Sse;
        }
        if field.starts_with(bytes) {
            return Body::Unchecked;
        }
    }
    Body::Other
}

pub(super) struct Reader<'a> {
    info: &'a mut ResponseInfo,
    stream: &'a mut Stream,
    prefix: Vec<u8>,
    preview: bool,
}

impl<'a> Reader<'a> {
    pub fn new(info: &'a mut ResponseInfo, stream: &'a mut Stream) -> Checked<Self> {
        let preview = info.policy()?;
        Ok(Self {
            info,
            stream,
            prefix: Vec::new(),
            preview,
        })
    }
    pub fn feed(&mut self, mut bytes: &[u8], delta: &mut impl FnMut(&str) -> bool) -> Checked<()> {
        let preview = self.preview;
        let mut publish = |s: &str| !preview || delta(s);
        if self.info.body == Body::Unchecked {
            let count = bytes.len().min(MAX_PREFIX - self.prefix.len());
            self.prefix.extend_from_slice(&bytes[..count]);
            bytes = &bytes[count..];
            self.info.body = detect(&self.prefix);
            match self.info.body {
                Body::Unchecked if self.prefix.len() < MAX_PREFIX => return Ok(()),
                Body::Sse => self.stream.feed(&self.prefix, &mut publish)?,
                Body::Unchecked => {
                    self.info.body = Body::Other;
                    return Err(BODY);
                }
                _ => return Err(BODY),
            }
            self.prefix.clear();
        }
        self.stream.feed(bytes, &mut publish)
    }
    pub fn finish(self) -> Checked<()> {
        if self.info.body == Body::Unchecked {
            self.info.body = if self.prefix.is_empty() {
                Body::Empty
            } else {
                Body::Other
            };
            return Err(BODY);
        }
        self.stream.finish()?;
        self.info.body = Body::ValidatedSse;
        Ok(())
    }
}
