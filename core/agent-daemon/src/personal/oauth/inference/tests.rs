use super::*;

fn grant() -> Grant {
    Grant {
        sub: "test".into(),
        client_id: "registered".into(),
        nonce_hash: String::new(),
        access_token: "offline".into(),
        refresh_token: None,
        scopes: vec!["resource.invoke".into(), super::super::DIRECT.into()],
        received_at_ms: 0,
        expires_at_ms: i64::MAX,
        earliest_refresh_at_ms: None,
    }
}

#[test]
fn fixed_responses_request_has_only_visible_fields_and_one_input() {
    let cancel = AtomicBool::new(false);
    let client = Client::builder().no_proxy().build().unwrap();
    let mut g = grant();
    let text = "  讲一个故事。\n";
    let r = request(&client, &g, "model-1", text, INSTRUCTIONS, &cancel).unwrap();
    assert_eq!(r.method(), reqwest::Method::POST);
    assert_eq!(r.url().as_str(), "https://api.openai.com/v1/responses");
    assert_eq!(r.headers()[header::ACCEPT], "text/event-stream");
    assert_eq!(r.headers()[header::ACCEPT_ENCODING], "identity");
    assert_eq!(r.headers()[header::CONTENT_TYPE], "application/json");
    assert_eq!(r.headers()[header::AUTHORIZATION], "Bearer offline");
    assert!(r.headers()[header::AUTHORIZATION].is_sensitive());
    assert_eq!(
        http::strict::<Value>(r.body().unwrap().as_bytes().unwrap()).unwrap(),
        json!({"instructions":INSTRUCTIONS,"model":"model-1","stream":true,"store":false,
        "input":[{"role":"user","content":text}]})
    );
    let reviewed = format!("{INSTRUCTIONS}\n先给结论");
    let guided = request(&client, &g, "model-1", text, &reviewed, &cancel).unwrap();
    let body = http::strict::<Value>(guided.body().unwrap().as_bytes().unwrap()).unwrap();
    assert_eq!(body["instructions"], reviewed);
    assert_eq!(body["input"], json!([{"role":"user","content":text}]));
    for bad in ["", "  ", "\0", &"中".repeat(MAX_INPUT / 3 + 1)] {
        assert_eq!(
            request(&client, &g, "ok", bad, INSTRUCTIONS, &cancel).err(),
            Some(LIMIT)
        )
    }
    assert_eq!(
        request(
            &client,
            &g,
            "https://elsewhere",
            text,
            INSTRUCTIONS,
            &cancel
        )
        .err(),
        Some(UNSUPPORTED)
    );
    g.expires_at_ms = 0;
    assert_eq!(
        request(&client, &g, "ok", text, INSTRUCTIONS, &cancel).err(),
        Some(REAUTH)
    );
    g.scopes.pop();
    assert_eq!(
        request(&client, &g, "ok", text, INSTRUCTIONS, &cancel).err(),
        Some(CONSENT)
    );
    cancel.store(true, Ordering::Release);
    assert_eq!(
        send(&grant(), "ok", text, INSTRUCTIONS, &cancel, |_| panic!())
            .err()
            .unwrap()
            .code,
        CANCELLED
    );
}

fn frames() -> Vec<Value> {
    let part = json!({"type":"output_text","text":"你好"});
    let item =
        json!({"type":"message","role":"assistant","status":"completed","id":"m","content":[part]});
    let mut v = vec![
        json!({"type":"response.created","response":{"id":"r","status":"in_progress"}}),
        json!({"type":"response.in_progress","response":{"id":"r","status":"in_progress"}}),
        json!({"type":"response.output_item.added","output_index":0,"item":{"id":"t","type":"reasoning"}}),
        json!({"type":"response.reasoning_text.delta","output_index":0,"item_id":"t","delta":"not displayed"}),
        json!({"type":"response.output_item.done","output_index":0,"item":{"id":"t","type":"reasoning"}}),
        json!({"type":"response.output_item.added","output_index":1,"item":{"id":"m","type":"message","status":"in_progress","role":"assistant","content":[]}}),
        json!({"type":"response.content_part.added","output_index":1,"item_id":"m","content_index":0,"part":{"type":"output_text","text":""}}),
        json!({"type":"response.output_text.delta","output_index":1,"item_id":"m","content_index":0,"delta":"你"}),
        json!({"type":"response.output_text.delta","output_index":1,"item_id":"m","content_index":0,"delta":"好"}),
        json!({"type":"response.output_text.done","output_index":1,"item_id":"m","content_index":0,"text":"你好"}),
        json!({"type":"response.content_part.done","output_index":1,"item_id":"m","content_index":0,"part":part}),
        json!({"type":"response.output_item.done","output_index":1,"item":item}),
        json!({"type":"response.completed","response":{"id":"r","status":"completed","output":[{"id":"t","type":"reasoning"},item],"usage":{"input_tokens":5,"output_tokens":9,"total_tokens":14}}}),
    ];
    for (n, f) in v.iter_mut().enumerate() {
        f["sequence_number"] = json!(n)
    }
    v
}

fn wire(frames: &[Value]) -> String {
    frames
        .iter()
        .map(|f| format!("event: {}\ndata: {f}\n\n", f["type"].as_str().unwrap()))
        .collect()
}

fn parse(s: &str) -> Checked<Stream> {
    let mut p = Stream::default();
    p.feed(s.as_bytes(), &mut |_| true)?;
    p.finish()?;
    Ok(p)
}

#[test]
fn fragmented_utf8_with_optional_done_and_unknown_usage() {
    for suffix in ["", "data: [DONE]\n\n"] {
        let mut p = Stream::default();
        let mut seen = String::new();
        let s = format!(": comment\n\n{}{suffix}", wire(&frames())).replace('\n', "\r\n");
        for b in s.as_bytes().chunks(1) {
            p.feed(b, &mut |s| {
                seen.push_str(s);
                true
            })
            .unwrap()
        }
        p.finish().unwrap();
        assert_eq!(p.text, "你好");
        assert_eq!(p.text, seen);
        assert_eq!(
            p.usage,
            Usage {
                input: Some(5),
                output: Some(9),
                total: Some(14)
            }
        )
    }
    let mut v = frames();
    v[12]["response"]["usage"] = Value::Null;
    v[12]["response"]["output"] = json!([]);
    assert_eq!(parse(&wire(&v)).unwrap().usage, Usage::default());
}

#[test]
fn no_answer_after_early_eof_duplicate_completion_cancel_or_invalid_event() {
    let v = frames();
    for n in 0..v.len() {
        assert!(parse(&wire(&v[..n])).is_err())
    }
    let w = wire(&v);
    for trailing in [
        &wire(&v[12..]),
        "data: [DONE]\n\ndata: [DONE]\n\n",
        "data: {}",
        "data: {}\n\n",
    ] {
        assert!(parse(&format!("{w}{trailing}")).is_err())
    }
    assert!(parse(w.trim_end()).is_err());
    assert!(parse(&w.replacen("event: response.created", "event: error", 1)).is_err());
    assert!(parse(&w.replacen(
        "\"sequence_number\":0",
        "\"sequence_number\":0,\"sequence_number\":0",
        1
    ))
    .is_err());
    assert!(parse("data: [DONE]\n\n").is_err());
    assert_eq!(
        Stream::default().feed(w.as_bytes(), &mut |_| false),
        Err(CANCELLED)
    );
    for (index, key, bad) in [
        (8, "/sequence_number", json!(7)),
        (7, "/item_id", json!("other")),
        (8, "/content_index", json!(1)),
        (2, "/item/type", json!("function_call")),
        (9, "/text", json!("changed")),
        (11, "/item/content/0/text", json!("changed")),
        (12, "/response/output/1/type", json!("computer_call")),
        (12, "/response/status", json!("incomplete")),
        (12, "/response/id", json!("other")),
        (12, "/response/usage/total_tokens", json!(999)),
    ] {
        let mut mutated = v.clone();
        *mutated[index].pointer_mut(key).unwrap() = bad;
        assert!(parse(&wire(&mutated)).is_err(), "{index} {key}")
    }
}

#[test]
fn output_and_wire_limits_stop_before_forwarding() {
    let mut v = frames();
    v[7]["delta"] = json!("中".repeat(MAX_OUTPUT / 3 + 1));
    assert_eq!(
        Stream::default().feed(wire(&v).as_bytes(), &mut |_| panic!()),
        Err(LIMIT)
    );
    assert_eq!(
        Stream::default().feed(&vec![b'x'; MAX_WIRE + 1], &mut |_| panic!()),
        Err(LIMIT)
    );
    assert_eq!(
        Stream::default().feed(&[0xff, b'\n'], &mut |_| panic!()),
        Err("ERR_STREAM_FRAME")
    );
}

#[test]
fn stop_has_priority_and_a_stalled_transport_can_be_interrupted() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let stop = AtomicBool::new(true);
    let timeout = Duration::from_secs(2);
    rt.block_on(async {
        let untouched = async { panic!("a cancelled POST must not be polled") };
        assert_eq!(
            interruptible(&stop, timeout, untouched).await,
            Err(CANCELLED)
        );
        stop.store(false, Ordering::Release);
        let stalled = async {
            stop.store(true, Ordering::Release);
            std::future::pending().await
        };
        assert_eq!(interruptible(&stop, timeout, stalled).await, Err(CANCELLED));
        stop.store(false, Ordering::Release);
        assert_eq!(
            interruptible(&stop, Duration::from_millis(1), std::future::pending()).await,
            Err(EXPIRED)
        );
    });
}

#[test]
fn wrong_id_or_sequence_never_fences_this_registration() {
    let mut v = frames();
    v.truncate(9);
    v.push(json!({"type":"response.failed","sequence_number":9,"response":{"status":"failed","id":"other","error":{"code":"subscription_sharing_usage_limit_exceeded"}}}));
    assert_eq!(parse(&wire(&v)).err(), Some("ERR_STREAM_ID"));
    v[9]["response"]["id"] = json!("r");
    v[9]["sequence_number"] = json!(11);
    assert_eq!(parse(&wire(&v)).err(), Some("ERR_STREAM_SEQUENCE"));
    v[9] = json!({"type":"response.incomplete","sequence_number":9,"response":{"id":"r","status":"incomplete"}});
    assert_eq!(parse(&wire(&v)).err(), Some("ERR_STREAM_INCOMPLETE"));
}

#[test]
fn typed_failures_never_promote_partial_text_or_echo_raw_errors() {
    for (code, status, expected) in [
        ("subscription_sharing_usage_limit_exceeded", 429, QUOTA),
        ("subscription_sharing_user_not_eligible", 403, INELIGIBLE),
        ("subscription_sharing_usage_unavailable", 503, TEMP),
        ("subscription_sharing_user_unavailable", 503, TEMP),
        (
            "subscription_sharing_unsupported_capability",
            400,
            UNSUPPORTED,
        ),
        (
            "subscription_sharing_route_not_supported",
            403,
            "ERR_MODEL_CONFIG",
        ),
        ("rate_limit_exceeded", 429, TEMP),
    ] {
        let error = json!({"code":code,"message":"untrusted"});
        assert_eq!(
            admission(status, json!({"error":error}).to_string().as_bytes()),
            expected
        );
        assert_eq!(
            admission(401, json!({"error":error}).to_string().as_bytes()),
            TEMP
        );
        let mut v = frames();
        v.truncate(9);
        v.push(json!({"type":"response.failed","sequence_number":9,"response":{"id":"r","status":"failed","error":error,"usage":{"input_tokens":2}}}));
        let mut p = Stream::default();
        assert_eq!(p.feed(wire(&v).as_bytes(), &mut |_| true), Err(expected));
        assert_eq!(p.usage.input, Some(2));
        assert!(p.finish().is_err());
    }
    for status in [401, 403, 429] {
        assert_eq!(
            admission(
                status,
                br#"{"error":{"message":"subscription_sharing_usage_limit_exceeded"}}"#
            ),
            TEMP
        );
    }
}

#[test]
fn subscription_metadata_interleaved_with_numbered_output_is_not_an_item() {
    let mut v = frames();
    v.insert(
        2,
        json!({"type":"response.metadata","response_id":"r","metadata":{"note":"private"}}),
    );
    v.insert(
        10,
        json!({"type":"response.metadata","response_id":"r","metadata":{}}),
    );
    for (i, f) in v.iter_mut().enumerate() {
        f["sequence_number"] = json!(i);
    }
    let p = parse(&wire(&v)).unwrap();
    assert_eq!(p.text, "你好");
    assert_eq!(p.usage.total, Some(14));
    v[2]["response_id"] = json!("wrong");
    assert!(parse(&wire(&v)).is_err());
    v[2]["response_id"] = json!("r");
    v[2]["sequence_number"] = json!(3);
    assert!(parse(&wire(&v)).is_err());
}

#[test]
fn auxiliary_events_never_emit_text_or_change_quota() {
    let mut v = frames();
    v.insert(
        0,
        json!({"type":"codex.rate_limits","rate_limits":{"primary":{"used_percent":100}}}),
    );
    v.insert(
        1,
        json!({"type":"codex.response.metadata","metadata":{"ignored":"value"}}),
    );
    v.insert(
        4,
        json!({"type":"response.metadata","response_id":"r","metadata":{"text":"not a delta"}}),
    );
    v.insert(6, json!({"type":"keepalive"}));
    let s=format!("\u{feff}: hello\r\nevent: keepalive\r\n\r\n{}event: keepalive\ndata: {{}}\n\ndata: [DONE]\n\n",wire(&v));
    let mut p = Stream::default();
    let mut shown = String::new();
    for bytes in s.as_bytes().chunks(3) {
        p.feed(bytes, &mut |piece| {
            shown.push_str(piece);
            true
        })
        .unwrap();
    }
    p.finish().unwrap();
    assert_eq!(shown, "你好");
    assert_eq!(p.usage.total, Some(14));
    for key in [
        "item",
        "delta",
        "output",
        "tool_calls",
        "error",
        "response",
        "text",
    ] {
        let mut bad = v.clone();
        bad[4][key] = json!({"type":"function_call"});
        assert!(parse(&wire(&bad)).is_err());
    }
    let mut bad = v.clone();
    bad[1]["response_id"] = json!("wrong");
    assert!(parse(&wire(&bad)).is_err());
    assert!(parse(&wire(&v[..v.len() - 1])).is_err());
}

#[test]
fn extensions_cannot_mask_failures_or_unknown_output() {
    let mut v = frames();
    v.truncate(2);
    v.push(json!({"type":"response.metadata","sequence_number":2,"response_id":"r","metadata":{}}));
    v.push(json!({"type":"error","sequence_number":3,"code":"subscription_sharing_usage_limit_exceeded"}));
    assert_eq!(parse(&wire(&v)).err(), Some(QUOTA));
    let mut v = frames();
    v.insert(
        10,
        json!({"type":"response.new_output","item":{"type":"message"}}),
    );
    assert!(parse(&wire(&v)).is_err());
    let mut v = frames();
    v.insert(
        9,
        json!({"type":"response.metadata","metadata":{},"output_index":1}),
    );
    assert!(parse(&wire(&v)).is_err());
}

#[test]
fn only_safe_stage_codes_survive_malformed_streams() {
    let cases = [
        (
            "event: response.created\ndata: not-json-private\n\n",
            "ERR_STREAM_JSON",
        ),
        (
            "data: {\"type\":\"secret.event\",\"sequence_number\":0}\n\n",
            "ERR_STREAM_EVENT",
        ),
        (
            "data: {\"type\":\"response.metadata\",\"delta\":\"private\"}\n\n",
            "ERR_STREAM_METADATA",
        ),
        (
            "data: {\"type\":\"response.created\",\"sequence_number\":0}\n\n",
            "ERR_STREAM_START",
        ),
        (
            "data: {\"type\":\"response.created\",\"sequence_number\":5}\n\n",
            "ERR_STREAM_SEQUENCE",
        ),
        ("data: {", "ERR_STREAM_TRUNCATED"),
        (": heartbeat\n\n", "ERR_STREAM_EOF"),
    ];
    for (wire, expected) in cases {
        assert_eq!(parse(wire).err(), Some(expected));
    }
    let mut v = frames();
    v[12]["response"]["usage"]["total_tokens"] = json!(0);
    assert_eq!(parse(&wire(&v)).err(), Some("ERR_STREAM_USAGE"));
    let mut v = frames();
    v[9]["text"] = json!("different text");
    assert_eq!(parse(&wire(&v)).err(), Some("ERR_STREAM_TEXT"));
}

#[test]
fn auxiliary_frames_do_not_weaken_the_completion_boundary() {
    let s = wire(&frames());
    let meta = "data: {\"type\":\"response.metadata\",\"response_id\":\"r\",\"metadata\":{}}\n\n";
    let with_metadata = format!("{s}{meta}");
    assert_eq!(parse(&with_metadata).unwrap().text, "你好");
    assert!(parse(&format!("{with_metadata}{s}")).is_err());
    assert!(parse(&format!("{s}data: [DONE]\n\n{meta}")).is_err());
    assert!(parse(&format!(
        "{s}data: {{\"type\":\"response.metadata\",\"response_id\":\"other\"}}\n\n"
    ))
    .is_err());
    let mut v = frames();
    v.insert(8, json!({"type":"keepalive"}));
    v[9]["sequence_number"] = json!(9);
    assert_eq!(parse(&wire(&v)).err(), Some("ERR_STREAM_SEQUENCE"));
    let mut v = frames();
    v.insert(
        3,
        json!({"type":"response.metadata","response_id":"r","metadata":{}}),
    );
    v[6]["item"]["type"] = json!("function_call");
    assert_eq!(parse(&wire(&v)).err(), Some(UNSUPPORTED));
}

fn report(types: &[&str]) -> ResponseInfo {
    let mut h = header::HeaderMap::new();
    for t in types {
        h.append(header::CONTENT_TYPE, t.parse().unwrap());
    }
    ResponseInfo::capture(200, reqwest::Version::HTTP_2, &h)
}

fn read_wire(info: &mut ResponseInfo, data: &[u8], shown: &mut String) -> Checked<Stream> {
    let mut stream = Stream::default();
    let mut reader = transport::Reader::new(info, &mut stream)?;
    for chunk in data.chunks(1) {
        reader.feed(chunk, &mut |s| {
            shown.push_str(s);
            true
        })?;
    }
    reader.finish()?;
    Ok(stream)
}

#[test]
fn repeated_sse_and_generic_media_require_validated_frames() {
    let data = format!("\u{feff}: comment\n\n{}", wire(&frames()));
    for (types, preview) in [
        (vec!["text/event-stream"], true),
        (
            vec!["Text/Event-Stream; charset=\"UTF-8\"", "text/event-stream"],
            true,
        ),
        (
            vec!["text/event-stream, text/event-stream;charset=utf8"],
            true,
        ),
        (vec![], false),
        (vec![""], false),
        (vec!["text/plain; charset=UTF-8"], false),
        (vec!["application/json"], false),
        (vec!["application/octet-stream"], false),
    ] {
        let mut info = report(&types);
        let mut shown = String::new();
        let stream = read_wire(&mut info, data.as_bytes(), &mut shown).unwrap();
        assert_eq!(stream.text, "你好");
        assert_eq!(stream.usage.total, Some(14));
        assert_eq!(shown, if preview { "你好" } else { "" });
        assert_eq!(json!(info)["fields"], types.len());
        assert_eq!(json!(info)["body"], "validated_sse");
    }
}

#[test]
fn no_delivery_for_non_stream_or_incomplete_generic_payload() {
    for (data, body) in [
        ("", "empty"),
        ("  <html>", "html"),
        (r#"{"status":"completed"}"#, "json"),
        ("ok", "other"),
        (&" ".repeat(4096), "other"),
    ] {
        let mut info = report(&["application/json"]);
        assert_eq!(
            read_wire(&mut info, data.as_bytes(), &mut String::new()).err(),
            Some("ERR_STREAM_BODY")
        );
        assert_eq!(json!(info)["body"], body);
    }
    let mut bad = frames();
    bad[12]["sequence_number"] = json!(8);
    let mut tool = frames();
    tool[5]["item"]["type"] = json!("function_call");
    for data in [
        wire(&frames()[..12]),
        wire(&bad),
        wire(&tool),
        format!("{}{}", wire(&frames()), wire(&frames())),
    ] {
        let mut shown = String::new();
        let mut info = report(&[]);
        assert!(read_wire(&mut info, data.as_bytes(), &mut shown).is_err());
        assert_eq!(json!(info)["body"], "sse");
        assert!(shown.is_empty());
    }
}

#[test]
fn ambiguous_media_compression_and_oversize_rejected_before_preview() {
    for types in [
        vec!["text/html"],
        vec!["text/event-stream", "text/plain"],
        vec!["text/event-stream; charset=utf-16"],
        vec!["text/event-stream"; 9],
    ] {
        let mut info = report(&types);
        assert_eq!(
            read_wire(&mut info, b"data:", &mut String::new()).err(),
            Some("ERR_STREAM_MEDIA")
        );
    }
    for (name, value, code) in [
        (header::CONTENT_ENCODING, "gzip", "ERR_STREAM_ENCODING"),
        (header::CONTENT_LENGTH, "8388609", LIMIT),
    ] {
        let mut h = header::HeaderMap::new();
        h.insert(name, value.parse().unwrap());
        let mut info = ResponseInfo::capture(200, reqwest::Version::HTTP_11, &h);
        assert_eq!(
            read_wire(&mut info, b"data:", &mut String::new()).err(),
            Some(code)
        );
    }
}

#[test]
fn diagnostics_are_closed_on_capture_and_history_projection() {
    let mut h = header::HeaderMap::new();
    h.insert(header::SET_COOKIE, "secret".parse().unwrap());
    h.insert(header::AUTHORIZATION, "secret".parse().unwrap());
    h.insert(
        header::CONTENT_TYPE,
        "text/plain; boundary=secret; charset=secret"
            .parse()
            .unwrap(),
    );
    h.append(header::CONTENT_TYPE, "application/secret".parse().unwrap());
    h.insert(header::CONTENT_ENCODING, "secret".parse().unwrap());
    let value = json!(ResponseInfo::capture(400, reqwest::Version::HTTP_11, &h));
    assert!(!value.to_string().contains("secret"));
    assert_eq!(
        value["content_types"],
        json!(["text/plain; charset=other", "other"])
    );
    assert!(ResponseInfo::project(&value).is_some());
    for (k, v) in [
        ("encoding", json!("secret")),
        ("content_types", json!(["text/plain; secret"])),
        ("protocol", json!("secret")),
        ("cookie", json!("secret")),
    ] {
        let mut bad = value.clone();
        bad[k] = v;
        assert!(ResponseInfo::project(&bad).is_none());
    }
}

/// reqwest has already removed the HTTP/1.1 chunk framing when the SSE
/// reader sees the bytes. Chunked transfer by itself never proves SSE.
#[test]
fn chunked_http11_without_content_type_validates_before_publishing() {
    let mut headers = header::HeaderMap::new();
    headers.insert(header::TRANSFER_ENCODING, "chunked".parse().unwrap());
    let capture = || ResponseInfo::capture(200, reqwest::Version::HTTP_11, &headers);
    let mut info = capture();
    let mut shown = String::new();
    let stream = read_wire(&mut info, wire(&frames()).as_bytes(), &mut shown).unwrap();
    assert_eq!(stream.text, "你好");
    assert!(shown.is_empty());
    assert_eq!(
        json!(info),
        json!({"status":200,"protocol":"HTTP/1.1","fields":0,
        "content_types":[],"encoding":"absent","transfer":"chunked","length":null,
        "body":"validated_sse"})
    );
    let mut invalid = capture();
    assert_eq!(
        read_wire(&mut invalid, b"{}", &mut shown).err(),
        Some("ERR_STREAM_BODY")
    );
    assert!(shown.is_empty());
}
