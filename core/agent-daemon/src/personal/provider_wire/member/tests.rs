use super::*;

const KEY: &str = "isolated-provider-fixture";
const INPUT: &str = "Check the spelling.";
const PROMPT: &str = r#"{"role":"editor","instructions":"Return only corrections."}"#;

fn turn<'a>(rate: Rate, tools: &'a [Value], history: &'a [Value]) -> Turn<'a> {
    Turn {
        provider: rate.provider,
        model: rate.model,
        text: INPUT,
        tools,
        history,
    }
}

#[test]
fn ceiling_uses_model_limits_and_expires_before_a_full_request_can_overrun() {
    for (r, cap) in RATES.into_iter().zip([82_560, 410_240, 360_448]) {
        let q = |time| member_quote(r.provider, r.model, time);
        assert!(q(REVIEWED - 1).is_err());
        assert_eq!(q(REVIEWED), Ok(("USD", cap)));
        assert_eq!(q(EXPIRES - 120_001), Ok(("USD", cap)));
        assert!(q(EXPIRES - 120_000).is_err());
        for quote in [("USD", 0), ("EUR", cap), ("USD", cap - 1), ("USD", cap + 1)] {
            assert!(check(r.provider, r.model, quote, REVIEWED).is_err());
        }
    }
    for (p, id) in [
        ("OpenAI", "gpt-5.4-nano"),
        ("OpenAI", RATES[1].model),
        ("Claude", "claude-haiku-4-5"),
        ("DeepSeek", "deepseek-flash"),
        ("DeepSeek", "deepseek-v4-flash"),
        ("Gemini", "gemini-flash-lite-latest"),
    ] {
        assert!(member_quote(p, id, REVIEWED).is_err());
    }
}

#[test]
fn standard_tier_and_exact_disclosed_prompt_are_pinned_without_hosted_tools() {
    let http = client().unwrap();
    let schema = |name: &str| {
        json!({"name":name,"description":"Test",
        "parameters":{"type":"object","properties":{}}})
    };
    for r in RATES {
        let send = |t: Turn<'_>, prompt: &str| post_for(&http, KEY, t, prompt, Some(r));
        let t = turn(r, &[], &[]);
        assert!(send(t, "").is_err());
        assert!(send(t, KEY).is_err());
        assert!(send(
            Turn {
                text: &"x".repeat(501),
                ..t
            },
            PROMPT
        )
        .is_err());
        assert!(send(turn(r, &[schema("web_search")], &[]), PROMPT).is_err());
        let req = send(t, PROMPT).unwrap();
        assert_eq!(
            req.url().as_str(),
            super::super::endpoint(r.provider).unwrap()
        );
        let body: Value = serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert!(!body.to_string().contains(KEY));
        assert_eq!(body["model"], r.model);
        assert!(body.get("cache_control").is_none());
        assert!(body.get("tools").is_none());
        let user = json!({"role":"user","content":INPUT});
        if r.provider == "Claude" {
            assert_eq!(body["system"], PROMPT);
            assert_eq!(body["messages"], json!([user]));
            assert_eq!(body["max_tokens"], 2048);
            assert_eq!(body["service_tier"], "standard_only");
        } else {
            assert_eq!(
                body["messages"],
                json!([{"role":"system","content":PROMPT},user])
            );
            assert_eq!(body["service_tier"], "default");
            assert_eq!(body["n"], 1);
            if r.provider == "OpenAI" {
                assert_eq!(body["max_completion_tokens"], 2048);
                assert!(body.get("max_tokens").is_none());
            } else {
                assert_eq!(body["reasoning_effort"], "minimal");
                assert_eq!(body["max_tokens"], 2048);
            }
        }
        let req = send(turn(r, &[schema("calculate")], &[]), PROMPT).unwrap();
        let body: Value = serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert_eq!(body["tools"].as_array().unwrap().len(), 1);
        if r.provider == "Claude" {
            assert_eq!(body["tools"][0]["name"], "calculate");
            assert!(body["tools"][0].get("type").is_none());
        } else {
            assert_eq!(body["tools"][0]["type"], "function");
        }
    }
}

fn chat(r: Rate, id: &str, tier: &str, usage: Value) -> Checked<MemberReply> {
    let mut s = Stream::turn(turn(r, &[], &[]));
    s.meter = Some(Meter::new(r));
    for frame in [
        json!({"model":id,"service_tier":tier,"choices":[{"index":0,"delta":{"role":"assistant","content":"ok"},"finish_reason":"stop"}]}),
        json!({"model":id,"choices":[],"usage":usage}),
    ] {
        s.feed(format!("data: {frame}\n\n").as_bytes())?;
    }
    s.feed(b"data: [DONE]\n\n")?;
    finish(s, KEY)
}

#[test]
fn client_tool_proposal_keeps_the_meter_and_replays_only_bound_history() {
    let r = RATES[0];
    let tools = [json!({"name":"text_stats","description":"Count characters",
        "parameters":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}})];
    let first = turn(r, &tools, &[]);
    let mut s = Stream::turn(first);
    s.meter = Some(Meter::new(r));
    let call = json!({"index":0,"type":"function","id":"call_01","function":{
        "name":"text_stats","arguments":json!({"text":"abc"}).to_string()}});
    for frame in [
        json!({"model":r.model,"service_tier":"default","choices":[{"index":0,
            "delta":{"tool_calls":[call]},"finish_reason":"tool_calls"}]}),
        json!({"model":r.model,"choices":[],"usage":{"prompt_tokens":30,"completion_tokens":12,
            "total_tokens":42,"prompt_tokens_details":{"cached_tokens":0}}}),
    ] {
        s.feed(format!("data: {frame}\n\n").as_bytes()).unwrap();
    }
    s.feed(b"data: [DONE]\n\n").unwrap();
    let reply = finish(s, KEY).unwrap();
    assert!(!reply.rejected);
    assert_eq!(reply.usage["cost_micros"], 21);
    let mut history = [json!({"call":reply.reply.call.unwrap(),"result":{"length":3}})];
    let http = client().unwrap();
    let send = |history: &[Value]| post_for(&http, KEY, turn(r, &tools, history), PROMPT, Some(r));
    let next = send(&history).unwrap();
    let body: Value = serde_json::from_slice(next.body().unwrap().as_bytes().unwrap()).unwrap();
    assert_eq!(body["messages"][0]["content"], PROMPT);
    assert_eq!(body["messages"][3]["tool_call_id"], "call_01");
    assert!(!body.to_string().contains("_wire"));
    history[0]["call"]["arguments"]["text"] = json!("tampered");
    assert!(send(&history).is_err());
}

#[test]
fn rejected_text_or_tool_preserves_only_a_verified_terminal_meter() {
    let r = RATES[0];
    let tools = [json!({"name":"text_stats","description":"Count characters",
        "parameters":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}})];
    let t = turn(r, &tools, &[]);
    let usage = json!({"prompt_tokens":30,"completion_tokens":12,
        "total_tokens":42,"prompt_tokens_details":{"cached_tokens":0}});
    let tool = json!({"content":"untrusted","tool_calls":[{"index":0,"type":"function","id":"call_01",
        "function":{"name":"text_stats","arguments":"{}"}}]});
    for (delta, reason) in [
        (json!({"content":" \n\t"}), "stop"),
        (json!({"content":KEY}), "stop"),
        (tool, "tool_calls"),
    ] {
        let frames = |counter: &Value| {
            let mut s = Stream::turn(t);
            s.meter = Some(Meter::new(r));
            for frame in [
                json!({"model":r.model,"service_tier":"default","choices":[{"index":0,
                    "delta":delta,"finish_reason":reason}]}),
                json!({"model":r.model,"choices":[],"usage":counter}),
            ] {
                s.feed(format!("data: {frame}\n\n").as_bytes()).unwrap();
            }
            s
        };
        // Cancellation even after a usage chunk is not HTTP/SSE completion.
        assert!(finish(frames(&usage), KEY).is_err());
        let done = |counter: &Value| {
            let mut s = frames(counter);
            s.feed(b"data: [DONE]\n\n").unwrap();
            s
        };
        let mut ordinary = done(&usage);
        ordinary.meter = None;
        assert!(ordinary.finish(KEY).is_err());
        let m = finish(done(&usage), KEY).unwrap();
        assert!(m.rejected && m.reply.answer.is_empty() && m.reply.call.is_none());
        assert_eq!(
            m.usage,
            json!({"input":30,"output":12,"total":42,"cost_micros":21,"currency":"USD"})
        );
        assert_eq!(m.cost_basis, "published_usd_rate_20261229");
        assert!(finish(done(&json!({})), KEY).is_err());
        let mut inconsistent = usage.clone();
        inconsistent["total_tokens"] = json!(43);
        assert!(finish(done(&inconsistent), KEY).is_err());
    }
}

#[test]
fn cached_tokens_are_not_charged_twice_and_cost_is_never_an_invoice() {
    for (r, cost) in [(RATES[0], 7), (RATES[2], 8)] {
        let usage = json!({"prompt_tokens":100,"completion_tokens":2,"total_tokens":102,
            "prompt_tokens_details":{"cached_tokens":90},"completion_tokens_details":{"reasoning_tokens":1}});
        let m = chat(r, r.model, "default", usage.clone()).unwrap();
        // OpenAI: 10*.20 + 90*.02 + 2*1.25 = 6.30. Gemini: 2.50 + 2.25 + 3 = 7.75.
        assert_eq!(
            m.usage,
            json!({"input":100,"output":2,"total":102,
            "currency":"USD","cost_micros":cost})
        );
        assert_eq!(m.cost_basis, "published_usd_rate_20261229");
        assert!(!m.rejected);
        assert_eq!(m.reply.answer, "ok");
        assert_eq!((m.cache_read, m.cache_write), (Some(90), None));
        assert!(chat(r, "changed-model", "default", usage.clone()).is_err());
        let changed = chat(r, r.model, "priority", usage.clone()).unwrap();
        assert!(changed.usage["cost_micros"].is_null());
        assert_eq!(changed.cost_basis, "unknown");
        for (name, value) in [
            ("total_tokens", json!(103)),
            ("total_tokens", Value::Null),
            ("prompt_tokens_details", json!({"cached_tokens":101})),
            ("prompt_tokens_details", json!({})),
            ("completion_tokens_details", json!({"audio_tokens":2})),
            ("server_tool_use", json!({"web_search_requests":1})),
            ("cost_micros", json!(1)),
        ] {
            let mut malformed = usage.clone();
            malformed[name] = value;
            let m = chat(r, r.model, "default", malformed).unwrap();
            assert!(m.usage["cost_micros"].is_null());
        }
    }
}

#[test]
fn claude_cache_ttls_are_reconciled_against_the_last_cumulative_usage() {
    let r = RATES[1];
    let run = |detail: Value, output: u64| {
        let mut s = Stream::turn(turn(r, &[], &[]));
        s.meter = Some(Meter::new(r));
        for frame in [
            json!({"type":"message_start","message":{"model":r.model,"role":"assistant","content":[],
                "usage":{"service_tier":"standard","input_tokens":4,"cache_read_input_tokens":5,
                "cache_creation_input_tokens":3,"cache_creation":detail,"output_tokens":1}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":"ok"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":output}}),
            json!({"type":"message_stop"}),
        ] {
            s.feed(
                format!(
                    "event: {}\ndata: {frame}\n\n",
                    frame["type"].as_str().unwrap()
                )
                .as_bytes(),
            )
            .unwrap();
        }
        finish(s, KEY).unwrap()
    };
    let detail = json!({"ephemeral_5m_input_tokens":2,"ephemeral_1h_input_tokens":1});
    let m = run(detail.clone(), 2);
    assert_eq!(
        m.usage,
        json!({"input":12,"output":2,"total":14,"currency":"USD","cost_micros":19})
    );
    assert_eq!((m.cache_read, m.cache_write), (Some(5), Some(3)));
    assert!(run(Value::Null, 2).usage["cost_micros"].is_null());
    assert!(run(detail, 2049).usage["cost_micros"].is_null());
    assert!(run(
        json!({"ephemeral_5m_input_tokens":1,"ephemeral_1h_input_tokens":1}),
        2
    )
    .usage["cost_micros"]
        .is_null());
}
