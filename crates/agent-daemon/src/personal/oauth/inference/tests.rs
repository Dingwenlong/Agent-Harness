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
    let r = request(&client, &g, "model-1", text, &cancel).unwrap();
    assert_eq!(r.method(), reqwest::Method::POST);
    assert_eq!(r.url().as_str(), "https://api.openai.com/v1/responses");
    assert_eq!(r.headers()[header::ACCEPT], "text/event-stream");
    assert_eq!(r.headers()[header::CONTENT_TYPE], "application/json");
    assert_eq!(r.headers()[header::AUTHORIZATION], "Bearer offline");
    assert!(r.headers()[header::AUTHORIZATION].is_sensitive());
    assert_eq!(
        http::strict::<Value>(r.body().unwrap().as_bytes().unwrap()).unwrap(),
        json!({"instructions":INSTRUCTIONS,"model":"model-1","stream":true,"store":false,
        "input":[{"role":"user","content":text}]})
    );
    for bad in ["", "  ", "\0", &"中".repeat(MAX_INPUT / 3 + 1)] {
        assert_eq!(request(&client, &g, "ok", bad, &cancel).err(), Some(LIMIT))
    }
    assert_eq!(
        request(&client, &g, "https://elsewhere", text, &cancel).err(),
        Some(UNSUPPORTED)
    );
    g.expires_at_ms = 0;
    assert_eq!(
        request(&client, &g, "ok", text, &cancel).err(),
        Some(REAUTH)
    );
    g.scopes.pop();
    assert_eq!(
        request(&client, &g, "ok", text, &cancel).err(),
        Some(CONSENT)
    );
    cancel.store(true, Ordering::Release);
    assert_eq!(
        send(&grant(), "ok", text, &cancel, |_| panic!())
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
        Err(INVALID)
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
    assert_eq!(parse(&wire(&v)).err(), Some(INVALID));
    v[9]["response"]["id"] = json!("r");
    v[9]["sequence_number"] = json!(11);
    assert_eq!(parse(&wire(&v)).err(), Some(INVALID));
    v[9] = json!({"type":"response.incomplete","sequence_number":9,"response":{"id":"r","status":"incomplete"}});
    assert_eq!(parse(&wire(&v)).err(), Some(INVALID));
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
        assert_eq!(p.finish(), Err(INVALID));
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
