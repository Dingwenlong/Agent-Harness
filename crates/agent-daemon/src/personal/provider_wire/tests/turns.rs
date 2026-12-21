use super::*;

fn menu() -> Vec<Value> {
    vec![
        json!({"name":"count_items","description":"统计本次选择的项数",
        "parameters":{"type":"object","properties":{"unit":{"type":"string","enum":["行","字"]}},
        "required":["unit"],"additionalProperties":false}}),
    ]
}

fn turn<'a>(provider: &'a str, tools: &'a [Value], history: &'a [Value]) -> Turn<'a> {
    let model = if provider == "Gemini" {
        "gemini-3-test"
    } else {
        "test"
    };
    Turn {
        provider,
        model,
        text: "统计条数",
        tools,
        history,
    }
}

fn request_body(turn: Turn<'_>) -> Checked<Value> {
    let req = post(&client().unwrap(), KEY, turn)?;
    strict_json(req.body().unwrap().as_bytes().unwrap()).map_err(|_| INVALID)
}

fn parse_turn(turn: Turn<'_>, s: &str) -> Checked<Reply> {
    let mut stream = Stream::turn(turn);
    for byte in s.as_bytes().chunks(1) {
        stream.feed(byte)?;
    }
    stream.finish(KEY)
}

fn claude_tool() -> Vec<Value> {
    vec![
        json!({"type":"message_start","message":{"role":"assistant","content":[],"usage":{"input_tokens":9}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"opaque"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":"统计中"}}),
        json!({"type":"content_block_stop","index":1}),
        json!({"type":"content_block_start","index":2,"content_block":{"type":"tool_use","input":{},"id":"toolu_11","name":"count_items"}}),
        json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"un"}}),
        json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"it\":\"行\"}"}}),
        json!({"type":"content_block_stop","index":2}),
        json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":6}}),
        json!({"type":"message_stop"}),
    ]
}

fn events(frames: &[Value]) -> String {
    frames
        .iter()
        .map(|v| format!("event: {}\ndata: {v}\n\n", v["type"].as_str().unwrap()))
        .collect()
}

fn chat_tool(gemini: bool) -> Vec<Value> {
    let mut deltas = Vec::new();
    if gemini {
        deltas.push(
            json!({"role":"assistant","tool_calls":[{"type":"function","id":"function-call-11",
            "function":{"name":"count_items","arguments":"{\"unit\":\"行\"}"},
            "extra_content":{"google":{"thought_signature":"aW50ZXJuYWw="}}}]}),
        );
    } else {
        deltas.push(json!({"role":"assistant","reasoning_content":"opaque"}));
        deltas.push(json!({"reasoning_content":"-state"}));
        deltas.push(json!({"content":"统计中"}));
        deltas.push(
            json!({"tool_calls":[{"index":0,"type":"function","id":"call_11",
            "function":{"name":"count_items","arguments":"{\"unit\":"}}]}),
        );
        deltas.push(json!({"tool_calls":[{"index":0,"function":{"arguments":"\"行\"}"}}]}));
    }
    let mut frames: Vec<_> = deltas
        .into_iter()
        .map(|d| json!({"id":"response-A","choices":[{"index":0,"delta":d}]}))
        .collect();
    frames.push(
        json!({"id":"response-A","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}],
        "usage":{"prompt_tokens":9,"completion_tokens":6,"total_tokens":15}}),
    );
    frames
}

fn chunks(frames: &[Value]) -> String {
    let s: String = frames
        .iter()
        .map(|v| format!("data: {v}\r\n\r\n"))
        .collect();
    s + "data: [DONE]\r\n\r\n"
}

#[test]
fn static_schema_and_text_completion_are_compatible_for_all_provider_routes() {
    let p = agent_kernel::tool_calling::Projection::parse(&json!({
        "policy":"allow","files":[{"name":"private.txt","text":"unpublished document"}],
        "directory":["private.txt"],"knowledgeLocal":true,
        "knowledge":[{"name":"private","text":"private knowledge"}]
    }))
    .unwrap();
    let catalog = p.catalog();
    for provider in ["Claude", "Gemini", "DeepSeek"] {
        let t = turn(provider, &catalog, &[]);
        let req = request_body(t).unwrap();
        assert_eq!(req["tools"].as_array().unwrap().len(), 7);
        assert!(!req.to_string().contains("unpublished"));
        assert!(!req.to_string().contains("private"));
        let body = if provider == "Claude" {
            claude()
        } else {
            chat("正常", "回答", true)
        };
        let result = parse_turn(t, &body).unwrap();
        assert!(result.call.is_none() && !result.answer.is_empty());
    }
}

#[test]
fn claude_replays_exact_signed_blocks_and_matches_tool_result() {
    let tools = menu();
    let t = turn("Claude", &tools, &[]);
    let body = request_body(t).unwrap();
    assert_eq!(
        body["tool_choice"],
        json!({"type":"auto","disable_parallel_tool_use":true})
    );
    assert_eq!(body["tools"][0]["input_schema"], tools[0]["parameters"]);
    assert!(body["tools"][0].get("parameters").is_none());
    let frames = events(&claude_tool());
    let reply = parse_turn(t, &frames).unwrap();
    assert_eq!(reply.total_tokens, Some(15));
    assert!(reply.answer.is_empty());
    let call = reply.call.unwrap();
    assert_eq!(call["id"], "toolu_11");
    assert_eq!(call["arguments"], json!({"unit":"行"}));
    let history = [json!({"call":call,"result":{"count":5}})];
    let next = turn("Claude", &tools, &history);
    let post = request_body(next).unwrap();
    assert_eq!(
        post["messages"],
        json!([
            {"role":"user","content":"统计条数"},
            {"role":"assistant","content":[
                {"type":"thinking","thinking":"","signature":"opaque"},
                {"type":"text","text":"统计中"},
                {"type":"tool_use","id":"toolu_11","name":"count_items","input":{"unit":"行"}}]},
            {"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_11","content":"{\"count\":5}"}]}
        ])
    );
    assert!(parse_turn(next, &frames).is_err());
    assert!(parse("Claude", &frames).is_err());
}

#[test]
fn compatible_tool_roundtrips_keep_signatures_and_reasoning_private() {
    let tools = menu();
    for provider in ["Gemini", "DeepSeek"] {
        let t = turn(provider, &tools, &[]);
        let body = request_body(t).unwrap();
        assert_eq!(
            body["tools"][0],
            json!({"type":"function","function":tools[0]})
        );
        let frames = chunks(&chat_tool(provider == "Gemini"));
        let reply = parse_turn(t, &frames).unwrap();
        assert!(reply.answer.is_empty());
        assert_eq!(reply.total_tokens, Some(15));
        let call = reply.call.unwrap();
        assert_eq!(call["name"], "count_items");
        assert_eq!(call["arguments"], json!({"unit":"行"}));
        let history = [json!({"call":call,"result":{"count":5}})];
        let next = turn(provider, &tools, &history);
        let post = request_body(next).unwrap();
        let answer = &post["messages"][1];
        let sent = &answer["tool_calls"][0];
        assert_eq!(answer["role"], "assistant");
        assert_eq!(
            sent["function"],
            json!({"name":"count_items","arguments":"{\"unit\":\"行\"}"})
        );
        assert_eq!(
            post["messages"][2],
            json!({"role":"tool","tool_call_id":sent["id"],"content":"{\"count\":5}"})
        );
        assert!(!post.to_string().contains("_wire"));
        if provider == "Gemini" {
            assert_eq!(
                sent["extra_content"]["google"]["thought_signature"],
                "aW50ZXJuYWw="
            );
            assert!(answer["reasoning_content"].is_null());
        } else {
            assert_eq!(answer["reasoning_content"], "opaque-state");
            assert_eq!(answer["content"], "统计中");
            assert!(sent["extra_content"].is_null());
        }
        assert!(parse_turn(next, &frames).is_err());
        assert!(parse(provider, &frames).is_err());
        let final_reply = parse_turn(next, &chat("5", " 行", true)).unwrap();
        assert!(final_reply.call.is_none());
        assert_eq!(final_reply.answer, "5 行");
    }
}

#[test]
fn claude_rejects_missing_stops_wrong_block_types_and_parallel_proposals() {
    let tools = menu();
    let t = turn("Claude", &tools, &[]);
    let frames = claude_tool();
    let mut unsigned = frames.clone();
    unsigned.remove(3);
    assert!(parse_turn(t, &events(&unsigned)).is_err());
    for n in 0..frames.len() {
        assert!(parse_turn(t, &events(&frames[..n])).is_err());
    }
    for (idx, field, value) in [
        (3, "delta", json!({"type":"signature_delta","signature":""})),
        (
            7,
            "content_block",
            json!({"type":"server_tool_use","input":{},"id":"x","name":"count_items"}),
        ),
        (
            7,
            "content_block",
            json!({"type":"tool_use","input":{"unit":"行"},"id":"x","name":"count_items"}),
        ),
        (8, "delta", json!({"type":"text_delta","text":"ok"})),
        (9, "index", json!(1)),
        (11, "delta", json!({"stop_reason":"end_turn"})),
        (11, "delta", json!({"stop_reason":"max_tokens"})),
    ] {
        let mut bad = frames.clone();
        bad[idx][field] = value;
        assert!(parse_turn(t, &events(&bad)).is_err());
    }
    let mut parallel = frames.clone();
    let mut second = frames[7].clone();
    second["index"] = json!(3);
    second["content_block"]["id"] = json!("toolu_12");
    parallel.insert(11, second);
    assert!(parse_turn(t, &events(&parallel)).is_err());
}

#[test]
fn argument_shape_duplicates_unknown_names_and_echo_are_not_calls() {
    let tools = menu();
    let t = turn("Gemini", &tools, &[]);
    let frames = chat_tool(true);
    let mut oversized = " ".repeat(MAX_TEXT);
    oversized.push_str("{\"unit\":\"行\"}");
    for data in [
        r#"{"unit":"行","unit":"字"}"#,
        r#"{"unit":"行","x":1}"#,
        r#"{"unit":"sample-test-only"}"#,
        r#"{"unit":"行""#,
        r#"{"unit":"行"}{}"#,
        "null",
        "{}",
        "[]",
        "",
        &oversized,
    ] {
        let mut bad = frames.clone();
        bad[0]["choices"][0]["delta"]["tool_calls"][0]["function"]["arguments"] = json!(data);
        assert!(parse_turn(t, &chunks(&bad)).is_err());
    }
    for (key, value) in [
        ("id", json!("a b")),
        ("index", json!(1)),
        ("extra_content", Value::Null),
        ("type", json!("tool")),
        ("extra_content", json!({"google":{"thought_signature":KEY}})),
    ] {
        let mut bad = frames.clone();
        bad[0]["choices"][0]["delta"]["tool_calls"][0][key] = value;
        assert!(parse_turn(t, &chunks(&bad)).is_err());
    }
    let mut unknown = frames.clone();
    unknown[0]["choices"][0]["delta"]["tool_calls"][0]["function"]["name"] = json!("unknown");
    assert!(parse_turn(t, &chunks(&unknown)).is_err());
}

#[test]
fn fragmented_calls_must_have_a_single_identity_and_termination() {
    let tools = menu();
    let t = turn("DeepSeek", &tools, &[]);
    let frames = chat_tool(false);
    for n in 0..frames.len() {
        assert!(parse_turn(t, &chunks(&frames[..n])).is_err());
    }
    let data = chunks(&frames);
    for bad in [
        data.replace("data: [DONE]\r\n\r\n", ""),
        data.replace(
            "\"finish_reason\":\"tool_calls\"",
            "\"finish_reason\":\"stop\"",
        ),
        data.replace(
            "\"finish_reason\":\"tool_calls\"",
            "\"finish_reason\":\"length\"",
        ),
        data.replace("opaque", KEY),
        data.replacen("response-A", "other", 1),
    ] {
        assert!(parse_turn(t, &bad).is_err());
    }
    for (key, value) in [
        ("id", json!("call_12")),
        ("index", json!(1)),
        ("type", json!("function")),
        (
            "function",
            json!({"name":"count_items","arguments":"\"行\"}"}),
        ),
    ] {
        let mut bad = frames.clone();
        bad[4]["choices"][0]["delta"]["tool_calls"][0][key] = value;
        assert!(parse_turn(t, &chunks(&bad)).is_err());
    }
    let mut parallel = frames;
    let list = &mut parallel[3]["choices"][0]["delta"]["tool_calls"];
    *list = json!([list[0], list[0]]);
    assert!(parse_turn(t, &chunks(&parallel)).is_err());
}

#[test]
fn history_is_bound_to_the_same_provider_model_input_and_prior_results() {
    let tools = menu();
    let mut history = vec![];
    for idx in 0..5 {
        let t = turn("DeepSeek", &tools, &history);
        let post = request_body(t).unwrap();
        assert_eq!(post["messages"].as_array().unwrap().len(), idx * 2 + 1);
        let data = chunks(&chat_tool(false)).replace("call_11", &format!("call_{idx}"));
        let call = parse_turn(t, &data).unwrap().call.unwrap();
        history.push(json!({"call":call,"result":{"count":idx}}));
    }
    let last = turn("DeepSeek", &[], &history);
    let body = request_body(last).unwrap();
    assert_eq!(body["tool_choice"], "none");
    assert_eq!(body["messages"].as_array().unwrap().len(), 11);
    assert!(parse_turn(last, &chunks(&chat_tool(false))).is_err());
    assert!(parse_turn(
        turn("DeepSeek", &tools, &history),
        &chunks(&chat_tool(false))
    )
    .is_err());
    assert_eq!(
        parse_turn(last, &chat("最后", "答案", true))
            .unwrap()
            .answer,
        "最后答案"
    );
    for invalid in [
        Turn {
            provider: "Gemini",
            ..last
        },
        Turn {
            model: "other",
            ..last
        },
        Turn {
            text: "other",
            ..last
        },
    ] {
        assert!(request_body(invalid).is_err());
    }
    let mut bad = history.clone();
    bad[0]["result"]["count"] = json!(10);
    assert!(request_body(turn("DeepSeek", &[], &bad)).is_err());
    bad = history.clone();
    bad[4]["call"]["arguments"]["unit"] = json!("字");
    assert!(request_body(turn("DeepSeek", &[], &bad)).is_err());
    bad = history.clone();
    bad[4]["result"] = json!({"data":KEY});
    assert!(request_body(turn("DeepSeek", &[], &bad)).is_err());
    history.push(json!({}));
    assert!(request_body(turn("DeepSeek", &[], &history)).is_err());
    assert!(request_body(turn("DeepSeek", &[tools[0].clone(), tools[0].clone()], &[])).is_err());
}
