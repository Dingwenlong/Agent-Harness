use super::*;
mod turns;

#[test]
fn only_reviewed_guidance_is_system_context_and_never_part_of_the_goal() {
    let c = client().unwrap();
    let prefs = ["偏好：先给结论".to_owned(), "技能提示：核对单位".to_owned()];
    for provider in ["Claude", "Gemini", "DeepSeek"] {
        let turn = || Turn {
            provider,
            model: "sample",
            text: "本次输入",
            tools: &[],
            history: &[],
        };
        let req = post_guided(&c, KEY, turn(), &prefs).unwrap();
        let v = strict_json(req.body().unwrap().as_bytes().unwrap()).unwrap();
        let system = if provider == "Claude" {
            &v["system"]
        } else {
            assert_eq!(v["messages"][0]["role"], "system");
            &v["messages"][0]["content"]
        };
        assert_eq!(
            system,
            &json!(super::super::providers::system_guidance(&prefs))
        );
        assert_eq!(
            v["messages"].as_array().unwrap().last().unwrap(),
            &json!({"role":"user","content":"本次输入"})
        );
        assert!(post_guided(&c, KEY, turn(), &[KEY.to_owned()]).is_err());
    }
}
const KEY: &str = "sample-test-only";

#[test]
fn requests_pin_each_url_and_auth_scheme_and_send_only_the_confirmed_message() {
    let c = client().unwrap();
    for (provider, url) in [
        ("OpenAI", "https://api.openai.com/v1/chat/completions"),
        ("Claude", "https://api.anthropic.com/v1/messages"),
        (
            "Gemini",
            "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
        ),
        ("DeepSeek", "https://api.deepseek.com/chat/completions"),
    ] {
        let req = request(&c, provider, "model-v1", KEY, "数据\n2").unwrap();
        assert_eq!(req.method(), reqwest::Method::POST);
        assert_eq!(req.url().as_str(), url);
        assert!(!format!("{req:?}").contains(KEY));
        let headers = req.headers();
        assert_eq!(headers["accept"], "text/event-stream");
        assert_eq!(headers["content-type"], "application/json");
        let mut expected = json!({"model":"model-v1","messages":[{"role":"user","content":"数据\n2"}],
            "stream":true,"max_tokens":2048});
        if provider == "Claude" {
            assert_eq!(headers["x-api-key"], KEY);
            assert!(headers["x-api-key"].is_sensitive());
            assert_eq!(headers["anthropic-version"], "2026-10-21");
            assert!(!headers.contains_key("authorization"));
        } else {
            assert_eq!(headers["authorization"], format!("Bearer {KEY}"));
            assert!(headers["authorization"].is_sensitive());
            assert!(!headers.contains_key("x-api-key"));
            assert!(!headers.contains_key("anthropic-version"));
            expected["stream_options"] = json!({"include_usage":true});
        }
        assert_eq!(
            strict_json(req.body().unwrap().as_bytes().unwrap()).unwrap(),
            expected
        );
    }
}

#[test]
fn invalid_route_or_disclosure_cannot_build_a_request() {
    let c = client().unwrap();
    for provider in ["claude", "https://example.org", "DeepSeek ", "openai"] {
        assert!(request(&c, provider, "model", KEY, "hi").is_err());
    }
    for (model, key, text) in [
        ("model", "", "hi"),
        ("model", "key-injected\r\n", "hi"),
        ("bad model", KEY, "hi"),
        ("model", KEY, " "),
        ("model", KEY, "\u{202e}hidden"),
        ("model", KEY, KEY),
        (KEY, KEY, "hi"),
        ("model", KEY, &"x".repeat(MAX_TEXT + 1)),
    ] {
        assert!(request(&c, "Claude", model, key, text).is_err());
    }
}

#[test]
fn media_must_be_utf8_sse_without_compression_or_ambiguous_headers() {
    let mut headers = header::HeaderMap::new();
    assert!(validate_headers(&headers).is_err());
    for bad in [
        "application/json",
        "text/event-stream; charset=utf-16",
        "text/event-stream,x",
    ] {
        headers.insert(header::CONTENT_TYPE, bad.parse().unwrap());
        assert!(validate_headers(&headers).is_err());
    }
    headers.insert(
        header::CONTENT_TYPE,
        "text/event-stream; charset=UTF-8".parse().unwrap(),
    );
    assert!(validate_headers(&headers).is_ok());
    headers.insert(header::CONTENT_ENCODING, "gzip".parse().unwrap());
    assert!(validate_headers(&headers).is_err());
    headers.remove(header::CONTENT_ENCODING);
    headers.append(header::CONTENT_TYPE, "text/plain".parse().unwrap());
    assert!(validate_headers(&headers).is_err());
}

fn parse(provider: &str, data: &str) -> Checked<Reply> {
    let mut stream = Stream::new(provider);
    for byte in data.as_bytes().chunks(1) {
        stream.feed(byte)?;
    }
    stream.finish(KEY)
}

fn claude() -> String {
    [
        json!({"type":"message_start","message":{"role":"assistant","content":[],"usage":{"input_tokens":7,"output_tokens":1}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking"}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hidden"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"ping"}),
        json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"好✨"}}),
        json!({"type":"content_block_stop","index":1}),
        json!({"type":"message_delta","delta":{},"usage":{"output_tokens":2}}),
        json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":4}}),
        json!({"type":"message_stop"}),
    ]
    .into_iter()
    .map(|v| format!("event: {}\r\ndata: {v}\r\n\r\n", v["type"].as_str().unwrap()))
    .collect()
}

#[test]
fn claude_respects_content_boundaries_and_cumulative_usage() {
    let events = claude();
    let result = parse("Claude", &events).unwrap();
    assert_eq!(result.answer, "好✨");
    assert_eq!(result.input_tokens, Some(7));
    assert_eq!(result.output_tokens, Some(4));
    assert_eq!(result.total_tokens, Some(11));
    for bad in [
        events.replace("end_turn", "max_tokens"),
        events.replace("thinking_delta", "text_delta"),
        events.replace("event: ping", "event: error"),
        events.replace("event: content_block_stop", "event: content_block_start"),
        events.replace("\"index\":1", "\"index\":2"),
        events.replace("message_stop", "ping"),
        events.replace("text_delta", "input_json_delta"),
        events.replace("\"output_tokens\":4", "\"output_tokens\":-1"),
        events.repeat(2),
    ] {
        assert!(parse("Claude", &bad).is_err());
    }
}

fn chat(text: &str, tail: &str, separate_usage: bool) -> String {
    let chunk = |content: &str, last: bool| {
        json!({
            "choices":[{"index":0,"delta":{"role":"assistant","content":content,"reasoning_content":"hidden"},
                       "finish_reason":last.then_some("stop")}],
        })
    };
    let usage = json!({"prompt_tokens":3,"completion_tokens":2,"total_tokens":5});
    let mut end = chunk(tail, true);
    let mut frames = vec![chunk(text, false)];
    if separate_usage {
        frames.push(end);
        frames.push(json!({"choices":[],"usage":usage}));
    } else {
        end["usage"] = usage;
        frames.push(end);
    }
    let mut data = String::from("\u{feff}: keep-alive\n\n");
    for v in frames {
        data.push_str(&format!("data: {v}\n\n"));
    }
    data + "data: [DONE]\n\n"
}

#[test]
fn compatible_streams_accept_both_usage_positions_and_fragmented_utf8() {
    for (provider, separate) in [("DeepSeek", false), ("Gemini", true)] {
        let data = chat("你", "好", separate);
        let reply = parse(provider, &data).unwrap();
        assert_eq!(reply.answer, "你好");
        assert_eq!(reply.input_tokens, Some(3));
        assert_eq!(reply.output_tokens, Some(2));
        assert_eq!(reply.total_tokens, Some(5));
        assert!(parse("Claude", &data).is_err());
    }
}

#[test]
fn no_partial_result_or_provider_diagnostics_on_error_or_echo() {
    let data = chat("answer", "", false);
    for bad in [
        chat("sample-", "test-only", false),
        chat("Bearer sample-\n", "test-only", false),
        data.replace("stop", "tool_calls"),
        data.replace("stop", "length"),
        data.replace("assistant", "system"),
        data.replace("\"index\":0", "\"index\":0,\"index\":0"),
        data.replace(
            "\"content\":\"answer\"",
            "\"content\":\"answer\",\"tool_calls\":[{}]",
        ),
        data.replace("\"completion_tokens\":2", "\"completion_tokens\":\"2\""),
        data.replace("data: [DONE]\n\n", ""),
        data.replace("data: [DONE]", "data: {\"error\":{\"message\":\"secret\"}}"),
        data.clone() + "data: {}",
        data.clone() + "data: [DONE]\n\n",
        chat(&"x".repeat(MAX_ANSWER), "!", true),
    ] {
        assert_eq!(parse("DeepSeek", &bad).err(), Some(INVALID));
    }
    let mut stream = Stream::new("Gemini");
    assert!(stream.feed(&[0xff, b'\n']).is_err());
    let mut stream = Stream::new("Gemini");
    assert!(stream.feed(&vec![b' '; MAX_FRAME + 1]).is_err());
    let mut stream = Stream::new("Gemini");
    assert!(stream.feed(&vec![0; MAX_WIRE + 1]).is_err());
    let mut stream = Stream::new("Gemini");
    let frame = json!({"choices":[{"index":0,"delta":{"content":"ok"},"finish_reason":"stop"}]});
    stream
        .feed(format!("data: {frame}\n\ndata: [DONE]\n\n").as_bytes())
        .unwrap();
    let result = stream.finish(KEY).unwrap();
    assert_eq!((result.input_tokens, result.output_tokens), (None, None));
    assert_eq!(result.total_tokens, None);
}

#[test]
fn totals_preserve_reported_usage_include_claude_cache_and_reject_invalid_counts() {
    let cached = claude().replace(
        "\"input_tokens\":7",
        "\"input_tokens\":7,\"cache_creation_input_tokens\":2,\"cache_read_input_tokens\":5",
    );
    let answer = parse("Claude", &cached).unwrap();
    assert_eq!(answer.input_tokens, Some(14));
    assert_eq!(answer.total_tokens, Some(18));
    let data = chat("hi", "", true);
    let usage = data.replace("\"total_tokens\":5", "\"total_tokens\":9");
    assert_eq!(parse("Gemini", &usage).unwrap().total_tokens, Some(9));
    let malformed = data.replace("\"total_tokens\":5", "\"total_tokens\":1");
    assert!(parse("Gemini", &malformed).is_err());
    let huge = claude().replace("\"input_tokens\":7", "\"input_tokens\":9007199254740991");
    assert!(parse("Claude", &huge).is_err());
}
