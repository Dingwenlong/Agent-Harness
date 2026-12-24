use super::*;

fn session() -> Session {
    Session {
        source: "9".repeat(32),
        permit: "a".repeat(64),
        config: 1,
        goal: "按正文分组并摘录".into(),
        kind: "report".into(),
        expires: deadline(),
        frame: Frame {
            allowed: vec![],
            facts: vec![],
        },
        phase: Phase::Ready(None),
    }
}
fn frame(allowed: &[&str], facts: &[Value]) -> Frame {
    serde_json::from_value(json!({"allowed":allowed,"facts":facts})).unwrap()
}

#[test]
fn held_before_dispatch_preserves_the_same_key_and_menu_until_claimed() {
    let mut run = session();
    let frame = frame(&["inspect", "stop"], &[]);
    let first = run.prepare(&frame).unwrap();
    let retried = run.prepare(&frame).unwrap();
    assert_eq!((&first.id, &first.text), (&retried.id, &retried.text));
    run.claimed(frame);
    assert_eq!(run.prepare(&run.frame).err(), Some(BUSY));
}

#[test]
fn binds_the_desktop_prefix_without_repeating_the_plan_body() {
    // Frozen v1 wire fixture. The desktop suite independently checks its hash.
    let prefix = r#"Centaurus Project Plan v1
你负责规划个人项目。根据下方用户目标，选择一项本机工具。你看不到文件，不执行操作，也不要声称已经完成。
只返回一个 JSON 数组，无代码块、注释或其他字段。以下是四种允许的格式。
分解目标或制定待办清单用 [["checklist","标题",["具体步骤一","具体步骤二"]]]。按目标提出有用的行动步骤，不要照抄目标。工具仅整理为 Markdown 清单，不会代办。
逐份摘录资料用 [["materials","*"],["report","标题"]]。每份最多摘录前 320 个字符，不能总结未提供的内容。
静态检查源码用 [["materials","*"],["review","标题"]]。仅查冲突标记、TODO、FIXME 和行尾格式。
对比原版和候选版用 [["materials","*"],["patch","标题"]]。仅生成差异补丁，不写回。
materials 的第二项始终是 "*"。用户稍后在本机选择文件。不要建议路径、命令或额外调用。
标题 1 至 60 字。清单含 1 至 12 条互不重复的单行文字，每条 1 至 80 字，不带序号、前缀或分号。用换行连接后总长不超过 500 字。
如以上工具均无法满足目标，只返回 []。以下是本次目标。
"#;
    let mut row = json!({"text":format!("{prefix}hello\nthere"),"answer":r#"[["materials","*"],["report","private"]]"#});
    assert_eq!(project(&row), Ok(("hello\nthere", "report")));
    row["text"] = json!(format!("{prefix}hello\nthere").replace("v1", "v2"));
    assert!(project(&row).is_err());
}

#[test]
fn the_model_can_choose_both_optional_steps_then_offer_review_once() {
    let mut run = session();
    let mut facts = vec![];
    let mut ids = std::collections::HashSet::new();
    let turns: &[(&[&str], &str, u32, u32)] = &[
        (&["inspect", "stop"], "inspect", 3, 1),
        (&["measure", "dedupe", "prepare", "stop"], "dedupe", 2, 1),
        (&["measure", "prepare", "stop"], "measure", 40, 500),
        (&["prepare", "stop"], "prepare", 32, 300),
        (&["verify", "stop"], "verify", 3, 3),
        (&["finish", "stop"], "finish", 0, 0),
    ];
    for &(menu, word, count, extra) in turns {
        let p = run.submit(frame(menu, &facts)).unwrap();
        assert!(ids.insert(p.id.clone()));
        assert!(validate(&p, 1).is_ok());
        assert!(p.text.contains(&run.goal) && !p.text.contains(&run.source));
        assert!(p.text.contains(&json!(facts).to_string()));
        assert_eq!(run.poll().unwrap().0["status"], "running");
        assert!(run.submit(frame(menu, &facts)).is_err());
        let decision = run.parse(word);
        assert!(decision.is_ok());
        run.settle(decision);
        assert_eq!(
            run.poll(),
            Ok((json!({"status":"done","action":word}), word == "finish"))
        );
        assert!(run.poll().is_err());
        facts.push(json!({"action":word,"count":count,"extra":extra}));
    }
    assert_eq!(ids.len(), MAX_CALLS);
    assert!(run.submit(frame(&["finish", "stop"], &facts)).is_err());
}

#[test]
fn denies_prompt_injection_early_finish_replay_and_changed_results() {
    for invalid in [
        r#"{"allowed":["inspect","stop"],"facts":[],"prompt":"free"}"#,
        r#"{"allowed":["inspect","stop"],"facts":[{"action":"inspect","count":1,"extra":0,"name":"a"}]}"#,
        r#"{"allowed":["inspect","stop"],"facts":[],"facts":[]}"#,
        r#"{"allowed":["run_shell","stop"],"facts":[]}"#,
    ] {
        assert!(serde_json::from_str::<Frame>(invalid).is_err());
    }
    let mut run = session();
    let menu = ["inspect", "stop"];
    let first = run.submit(frame(&menu, &[])).unwrap();
    assert_eq!(session().submit(frame(&menu, &[])).unwrap().id, first.id);
    for invalid in [
        "",
        "run",
        "finish",
        "inspect\nmeasure",
        "inspect; rm",
        "\"inspect\"",
    ] {
        assert_eq!(run.parse(invalid), Err(BAD_ACTION));
    }
    assert_eq!(run.parse("inspect "), Ok(Action::Inspect));
    run.settle(Ok(Action::Inspect));
    assert!(run.submit(frame(&menu, &[])).is_err());
    run.poll().unwrap();
    let mut facts = [json!({"action":"inspect","count":2,"extra":0})];
    assert!(run.submit(frame(&menu, &[])).is_err());
    assert!(run.submit(frame(&["finish", "stop"], &facts)).is_err());
    assert!(run
        .submit(frame(&["measure", "dedupe", "prepare", "stop"], &facts))
        .is_err());
    let menu = ["measure", "prepare", "stop"];
    facts[0]["count"] = json!(99);
    assert!(run.submit(frame(&menu, &facts)).is_err());
    facts[0]["count"] = json!(2);
    run.submit(frame(&menu, &facts)).unwrap();
    run.settle(Ok(Action::Prepare));
    run.poll().unwrap();
    let mut next = [
        facts[0].clone(),
        json!({"action":"prepare","count":20,"extra":120}),
    ];
    let menu = ["measure", "verify", "stop"];
    next[0]["count"] = json!(3);
    assert!(run.submit(frame(&menu, &next)).is_err());
    next[0]["count"] = json!(2);
    next[1]["extra"] = json!(1_048_577);
    assert!(run.submit(frame(&menu, &next)).is_err());
    next[1]["extra"] = json!(120);
    run.expires = Instant::now();
    assert_eq!(run.submit(frame(&menu, &next)).err(), Some(TIMEOUT));
}

#[test]
fn indexed_measurement_requires_an_explicit_in_range_file_and_frozen_feedback() {
    let mut s = session();
    s.submit(frame(&["inspect", "stop"], &[])).unwrap();
    assert_eq!(s.parse("measure:1"), Err(BAD_ACTION));
    s.settle(Ok(Action::Inspect));
    s.poll().unwrap();
    let first = json!({"action":"inspect","count":2,"extra":0});
    let choices = ["measure", "prepare", "stop"];
    s.submit(frame(&choices, std::slice::from_ref(&first)))
        .unwrap();
    for bad in [
        "measure:0",
        "measure:3",
        "measure:01",
        "measure:+1",
        "measure:../../source",
        "measure:1\ninspect",
    ] {
        assert_eq!(s.parse(bad), Err(BAD_ACTION));
    }
    let valid = s.parse("measure:2");
    assert_eq!(valid, Ok(Action::MeasureAt(2)));
    s.settle(valid);
    assert_eq!(
        s.poll().unwrap().0,
        json!({"status":"done","action":"measure","index":2})
    );
    let mut facts = [
        first,
        json!({"action":"measure","index":1,"count":10,"extra":40}),
    ];
    assert!(s.submit(frame(&["prepare", "stop"], &facts)).is_err());
    facts[1]["index"] = json!(2);
    let turn = s.submit(frame(&["prepare", "stop"], &facts)).unwrap();
    assert!(turn.text.contains(&json!(facts).to_string()));
}

#[test]
fn tools_follow_the_validated_menu_and_never_take_literal_data() {
    let mut run = session();
    let stats = r#"{"name":"text_stats","arguments":{"index":2}}"#;
    let group = r#"{"name":"group_items","arguments":{}}"#;
    let first = run.submit(frame(&["inspect", "stop"], &[])).unwrap();
    assert!(!first.text.contains("\"tools\":"));
    assert_eq!(run.parse(stats), Err(BAD_ACTION));
    run.settle(Ok(Action::Inspect));
    run.poll().unwrap();
    let mut facts = vec![json!({"action":"inspect","count":2,"extra":1})];
    let prompt = run
        .submit(frame(&["measure", "dedupe", "prepare", "stop"], &facts))
        .unwrap();
    let context: Value = serde_json::from_str(prompt.text.lines().last().unwrap()).unwrap();
    assert_eq!(context["tools"][0]["name"], "text_stats");
    assert_eq!(
        context["tools"][0]["parameters"]["properties"]["index"]["maximum"],
        2
    );
    assert_eq!(context["tools"][1]["name"], "group_items");
    assert_eq!(run.parse(group), Ok(Action::Dedupe));
    assert_eq!(
        run.parse(r#"{"name":"text_stats","arguments":{}}"#),
        Ok(Action::Measure)
    );
    assert_eq!(run.parse(stats), Ok(Action::MeasureAt(2)));
    for invalid in [
        r#"{"name":"text_stats","arguments":{"index":0}}"#,
        r#"{"name":"text_stats","arguments":{"index":3}}"#,
        r#"{"name":"text_stats","arguments":{"index":null}}"#,
        r#"{"name":"text_stats","arguments":{"index":1,"index":2}}"#,
        r#"{"name":"text_stats","arguments":{"text":"private"}}"#,
        r#"{"name":"text_stats","arguments":{"index":2,"path":"file"}}"#,
        r#"{"name":"text_stats","arguments":{},"id":"1"}"#,
        r#"{"name":"group_items","arguments":{"items":["untrusted"]}}"#,
        r#"{"name":"file_excerpt","arguments":{"index":1,"start":0,"length":2}}"#,
        r#"{"name":"text_stats","arguments":{}} {}"#,
        r#"{"name":"text_stats","arguments":[]}"#,
        r#"["text_stats",{}]"#,
    ] {
        assert_eq!(run.parse(invalid), Err(BAD_ACTION), "{invalid}");
    }
    let decision = run.parse(stats);
    run.settle(decision);
    assert_eq!(
        run.poll().unwrap().0,
        json!({"status":"done","action":"measure","index":2})
    );
    facts.push(json!({"action":"measure","index":2,"count":1,"extra":10}));
    let next = run
        .submit(frame(&["dedupe", "prepare", "stop"], &facts))
        .unwrap();
    let context: Value = serde_json::from_str(next.text.lines().last().unwrap()).unwrap();
    assert_eq!(context["tools"].as_array().unwrap().len(), 1);
    assert_eq!(context["tools"][0]["name"], "group_items");
    assert_eq!(run.parse(stats), Err(BAD_ACTION));
    assert_eq!(run.parse(group), Ok(Action::Dedupe));
}

#[test]
fn a_stop_after_settlement_still_revokes_the_next_step() {
    let mut run = session();
    let call = run.submit(frame(&["inspect", "stop"], &[])).unwrap();
    run.settle(Ok(Action::Inspect));
    run.cancel_between_steps(&call.id);
    assert_eq!(
        run.poll(),
        Ok((json!({"status":"failed","error":CANCEL}), true))
    );
    assert!(run.submit(frame(&["inspect", "stop"], &[])).is_err());
}
