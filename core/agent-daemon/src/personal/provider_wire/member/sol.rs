//! Debug isolation test binary only. No model aliases, general-purpose
//! transport, user content, tools, history or production profile.
use super::{
    check, client, finish, post_for, Checked, MemberReply, Meter, Rate, Stream, Turn, GENERATE,
    INVALID, REFUSED,
};
use crate::personal::provider_wire::{validate_headers, HTTP, MAX_WIRE};
use reqwest::{header, StatusCode};
use serde_json::{json, Value};

// https://developers.openai.com/api/docs/models/gpt-6.1-sol
// The 16K input reservation is a local safety margin for the two exact
// synthetic payloads, NOT a vendor token limit or a guaranteed bill cap.
pub(super) const RATE: Rate = Rate {
    provider: "OpenAI",
    model: "gpt-6.1-sol",
    max_input: 16_384,
    max_output: GENERATE,
    input: 2000,
    read: 100,
    output: 10_000,
    writes: Some((2500, 2500)),
};
const PAIR_LIMIT: u64 = 165_120;
const GOAL: &str = "Return exactly B2-OK as plain text. No tools.";

fn frozen() -> String {
    json!({"role":"Checker","instructions":"Return only the requested code.",
        "deliverable":"Text","requirements":["Only the code"]})
    .to_string()
}

pub(super) fn configure(turn: Turn<'_>, instructions: &str, body: &mut Value) -> Checked<()> {
    let probe = turn
        .text
        .strip_prefix("Return exactly B2-")
        .and_then(|s| s.strip_suffix(" as plain text. No tools."))
        .is_some_and(|s| agent_proto::local_tasks::hex(s, 12));
    if (turn.provider, turn.model) != (RATE.provider, RATE.model)
        || !turn.tools.is_empty()
        || !turn.history.is_empty()
        || !instructions.is_ascii()
        || !turn.text.is_ascii()
        || turn.text.len().saturating_add(instructions.len()) > 256
        || instructions != frozen()
        || (!probe && turn.text != GOAL)
        || !(1..=PAIR_LIMIT / 2).contains(&RATE.ceiling())
    {
        return Err(REFUSED);
    }
    body["reasoning_effort"] = json!("low");
    Ok(())
}

// https://developers.openai.com/api/docs/guides/prompt-caching
// Only an actual sub-threshold provider count can establish that no
// write was possible when this optional counter is absent.
pub(super) fn cache_write(usage: &Value) -> Option<u64> {
    let input = usage["prompt_tokens"].as_u64()?;
    let details = &usage["prompt_tokens_details"];
    let read = details["cached_tokens"].as_u64()?;
    let write = match details.get("cache_write_tokens") {
        Some(n) => n.as_u64()?,
        None if input < 1024 => 0,
        None => return None,
    };
    if input < 1024 && (read != 0 || write != 0) {
        return None;
    }
    Some(write)
}

fn headers(
    status: StatusCode,
    headers: &header::HeaderMap,
    length: Option<u64>,
    after_headers: impl FnOnce() -> Checked<()>,
) -> Checked<()> {
    if status != StatusCode::OK {
        return Err(HTTP);
    }
    validate_headers(headers)?;
    if length.is_some_and(|n| !(1..=MAX_WIRE as u64).contains(&n)) {
        return Err(INVALID);
    }
    after_headers()
}

fn verified(stream: Stream<'_>, key: &str) -> Checked<MemberReply> {
    let result = finish(stream, key)?;
    if result.cost_basis == "unknown"
        || result.usage["currency"] != "USD"
        || !result.usage["cost_micros"]
            .as_u64()
            .is_some_and(|v| (1..=RATE.ceiling()).contains(&v))
        || result.reply.call.is_some()
    {
        return Err(INVALID);
    }
    Ok(result)
}

pub(in crate::personal) async fn send_sol_probe(
    key: &str,
    text: &str,
    instructions: &str,
    quote: (&str, u64),
    after_headers: impl FnOnce() -> Checked<()>,
) -> Checked<MemberReply> {
    let turn = Turn {
        provider: RATE.provider,
        model: RATE.model,
        text,
        tools: &[],
        history: &[],
    };
    let preflight = || check(turn.provider, turn.model, quote, crate::personal::now()?);
    let rate = preflight()?;
    let client = client()?;
    let post = post_for(&client, key, turn, instructions, Some(rate))?;
    let mut stream = Stream::turn(turn);
    stream.meter = Some(Meter::new(rate));
    preflight()?;
    let mut response = client.execute(post).await.map_err(|_| HTTP)?;
    headers(
        response.status(),
        response.headers(),
        response.content_length(),
        after_headers,
    )?;
    // Do not poll a body chunk until the caller's checkpoint has succeeded.
    while let Some(bytes) = response.chunk().await.map_err(|_| HTTP)? {
        stream.feed(&bytes)?;
    }
    verified(stream, key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::personal::provider_wire::member::{member_quote, EXPIRES, REVIEWED};
    const KEY: &str = "isolated-fixture-key";
    const PROBE: &str = "Return exactly B2-012345abcdef as plain text. No tools.";

    fn turn(text: &str) -> Turn<'_> {
        Turn {
            provider: RATE.provider,
            model: RATE.model,
            text,
            tools: &[],
            history: &[],
        }
    }

    #[test]
    fn isolated_sol_admits_only_two_payload_shapes_at_low_effort() {
        let quote = member_quote(RATE.provider, RATE.model, REVIEWED).unwrap();
        assert_eq!(quote, ("USD", 61_440));
        assert!(quote.1 * 2 <= PAIR_LIMIT);
        assert!(member_quote("Gemini", RATE.model, REVIEWED).is_err());
        assert!(member_quote(RATE.provider, RATE.model, EXPIRES - 120_000).is_err());
        assert!(check(RATE.provider, RATE.model, ("USD", 82_560), REVIEWED).is_err());
        let http = client().unwrap();
        let req = |t: Turn<'_>, prompt: &str| post_for(&http, KEY, t, prompt, Some(RATE));
        for text in [PROBE, GOAL] {
            let post = req(turn(text), &frozen()).unwrap();
            assert_eq!(
                post.url().as_str(),
                "https://api.openai.com/v1/chat/completions"
            );
            let b: Value =
                serde_json::from_slice(post.body().unwrap().as_bytes().unwrap()).unwrap();
            assert_eq!(
                b,
                json!({"model":RATE.model,"messages":[{"role":"system","content":frozen()},
                {"role":"user","content":text}],"max_completion_tokens":2048,"stream":true,
                "service_tier":"default","reasoning_effort":"low","n":1,
                "stream_options":{"include_usage":true}})
            );
        }
        for text in [
            "Return exactly B2-012345ABCDEf as plain text. No tools.",
            "Return exactly B2-12345678901 as plain text. No tools.",
            "B2-OK",
            "演练",
        ] {
            assert!(req(turn(text), &frozen()).is_err());
        }
        assert!(req(turn(GOAL), &(frozen() + " ")).is_err());
        let tools = [json!({"name":"calculate","description":"Test",
            "parameters":{"type":"object","properties":{}}})];
        assert!(req(
            Turn {
                tools: &tools,
                ..turn(GOAL)
            },
            &frozen()
        )
        .is_err());
        assert!(configure(
            Turn {
                history: &[json!({})],
                ..turn(PROBE)
            },
            &frozen(),
            &mut json!({})
        )
        .is_err());
    }

    #[test]
    fn only_valid_sse_headers_can_consume_the_checkpoint() {
        let mut h = header::HeaderMap::new();
        let mut calls = 0;
        let mut point = || {
            calls += 1;
            Ok(())
        };
        assert!(headers(StatusCode::OK, &h, None, &mut point).is_err());
        h.insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("text/event-stream"),
        );
        assert!(headers(StatusCode::FORBIDDEN, &h, None, &mut point).is_err());
        assert!(headers(StatusCode::OK, &h, Some(0), &mut point).is_err());
        assert!(headers(StatusCode::OK, &h, Some(MAX_WIRE as u64 + 1), &mut point).is_err());
        headers(StatusCode::OK, &h, None, &mut point).unwrap();
        assert_eq!(calls, 1);
        assert_eq!(
            headers(StatusCode::OK, &h, None, || Err(REFUSED)),
            Err(REFUSED)
        );
    }

    #[test]
    fn usage_must_reconcile_under_the_local_reservation() {
        let receipt = |input: u64, output: u64, details: Value| {
            let mut s = Stream::turn(turn(GOAL));
            s.meter = Some(Meter::new(RATE));
            for frame in [
                json!({"model":RATE.model,"service_tier":"default","choices":[{"index":0,
                    "delta":{"content":"B2-OK"},"finish_reason":"stop"}]}),
                json!({"model":RATE.model,"choices":[],"usage":{"prompt_tokens":input,
                    "completion_tokens":output,"total_tokens":input+output,
                    "prompt_tokens_details":details}}),
            ] {
                s.feed(format!("data: {frame}\n\n").as_bytes()).unwrap();
            }
            s.feed(b"data: [DONE]\n\n").unwrap();
            verified(s, KEY)
        };
        let m = receipt(80, 10, json!({"cached_tokens":0})).unwrap();
        assert_eq!(m.usage["cost_micros"], 260);
        let m = receipt(
            2100,
            10,
            json!({"cached_tokens":1024,"cache_write_tokens":1024}),
        )
        .unwrap();
        assert_eq!((m.cache_read, m.cache_write), (Some(1024), Some(1024)));
        // 52 * 2 + 1024 * .1 + 1024 * 2.5 + 10 * 10, rounded up.
        assert_eq!(m.usage["cost_micros"], 2867);
        for (input, output, details) in [
            (1024, 5, json!({"cached_tokens":0})),
            (
                1024,
                5,
                json!({"cached_tokens":1024,"cache_write_tokens":1}),
            ),
            (80, 10, json!({"cached_tokens":0,"cache_write_tokens":1})),
            (80, 10, json!({"cached_tokens":0,"cache_write_tokens":null})),
            (80, 10, json!({})),
            (80, 2049, json!({"cached_tokens":0})),
            (16385, 10, json!({"cached_tokens":0,"cache_write_tokens":0})),
        ] {
            assert!(receipt(input, output, details).is_err());
        }
    }
}
