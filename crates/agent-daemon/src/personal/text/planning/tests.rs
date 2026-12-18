use super::*;

fn session() -> Session {
    Session {
        source: "9".repeat(32),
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
fn binds_the_desktop_prefix_without_repeating_the_plan_body() {
    let src = include_str!("../../../../../../apps/desktop/projectPlan.ts");
    let prefix = src
        .split_once("const prefix=[")
        .unwrap()
        .1
        .split_once("].join")
        .unwrap()
        .0
        .trim()
        .lines()
        .map(|line| {
            let s = line.trim();
            &s[1..s.len() - 2]
        })
        .collect::<Vec<_>>()
        .join("\n");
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
