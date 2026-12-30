use super::*;

const SPACE: &str = "11111111111111111111111111111111";
const KEY: &str = "22222222222222222222222222222222";
const SESSION: &str = "33333333333333333333333333333333";
const TARGET: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const CONTENT: &str = "Summary {}\n- keep headings";

fn sample(action: &str, domain: &str) -> Value {
    let closing = matches!(action, "learning.withdraw" | "memory.revoke");
    let credit = action.starts_with("learning.");
    let propose = action == "learning.propose";
    let mut data = json!({"action":action,"space":SPACE,"domain":domain,
        "project":{"name":"Sample","space":SPACE,"gate":[true,1]},
        "kind":if credit{"attribution"}else{"memory"},"usage":"note","target":TARGET,
        "expected":1,"revision":2,"previous":(!closing).then_some("old note"),
        "content":if closing{"withdrawn"}else{CONTENT},
        "policy":1,"network":false,"fee":0,"seal":TARGET,"session_generation":null,"bot_label":null,
        "sources":i64::from(propose),"proof":{}});
    if propose {
        data["proof"] = json!({"root":KEY,"count":2,"target":TARGET,"expected":1,
            "evidence":TARGET,"group":TARGET,"title":CONTENT,"session":SESSION});
    }
    if domain == "bot" {
        data["bot_id"] = json!(KEY);
        data["bot_label"] = json!((!closing).then_some("Editor"));
        data["binding_rev"] = json!(3);
        data["version"] = json!(2);
    } else if domain == "session" {
        data["session"] = json!(SESSION);
        data["session_generation"] = json!((!closing).then_some(2));
    }
    data
}
fn intent(
    a: &ExecutionAuthority,
    d: &Value,
    action: &str,
    space: Option<&str>,
) -> Result<Disclosure> {
    freeze(a, space, action, KEY, TARGET, d, now()? as i64 + 60_000)
}
#[test]
fn separate_action_schema_and_receipt_for_all_languages() {
    let actor = ExecutionAuthority::desktop(TARGET, KEY).unwrap();
    let ui = Lite::automated().unwrap();
    for action in [
        "memory.correct",
        "memory.revoke",
        "learning.propose",
        "learning.withdraw",
    ] {
        assert!(bot::target(action).is_none());
        assert!(!bot_model::owns(action));
        for domain in ["personal", "project", "session", "bot"] {
            let project = (domain != "personal").then_some(SPACE);
            let data = sample(action, domain);
            if domain == "personal" && action.starts_with("learning.") {
                assert!(intent(&actor, &data, action, project).is_err());
                continue;
            }
            for (index, lang) in LOCALES.iter().enumerate() {
                ui.set_locale(lang);
                let frozen = intent(&actor, &data, action, project).unwrap();
                let receipt = ui
                    .request(
                        frozen,
                        Arc::new(AtomicBool::new(true)),
                        Instant::now() + Duration::from_secs(4),
                    )
                    .unwrap()
                    .recv_timeout(Duration::from_secs(4))
                    .unwrap();
                let manifest = &receipt.challenge.manifest;
                assert_eq!(manifest.effective_locale, *lang);
                assert!(!manifest.fallback);
                assert_eq!(manifest.required, FIELDS);
                let shown = receipt.intent.render(manifest).unwrap();
                assert!(shown.contains(&word(action).unwrap().0[index]));
                assert!(shown.contains(TARGET) && shown.contains("1 → 2"));
                let saving = matches!(action, "memory.correct" | "learning.propose");
                assert_eq!(shown.contains("old note"), saving);
                assert_eq!(shown.contains("Summary {}\\n- keep headings"), saving);
                assert!(receipt.valid());
                assert!(!receipt.approved());
            }
        }
    }
}

#[test]
fn workflow_review_discloses_failure_veto_and_recovery_in_three_locales() {
    let actor = ExecutionAuthority::desktop(TARGET, KEY).unwrap();
    let ui = Lite::automated().unwrap();
    for (action, usage) in [
        ("learning.propose", "failure"),
        ("learning.propose", "veto"),
        ("learning.withdraw", "veto"),
    ] {
        let mut d = sample(action, "project");
        d["kind"] = json!("method");
        d["usage"] = json!(usage);
        d["sources"] = json!(1);
        if action == "learning.propose" {
            d["expected"] = json!(0);
            d["revision"] = json!(1);
            d["previous"] = Value::Null;
            d["content"] = json!("coverage");
        }
        d["proof"] = json!({"workflow":true,"target":TARGET,"step":"checklist","task":KEY,"slug":SESSION,
            "name":"Scoped workflow","title":"Approved scope","reason":"coverage","verdict":usage,
            "event":TARGET,"evidence":TARGET,"digest":TARGET,"method_id":TARGET,"policy":TARGET,
            "version":1,"seq":11,"before":"active","after":if usage=="veto"{"quarantined"}else{"active"},
            "baseline":"active","quality_revision":1,"failures":1,"changed":false});
        for (i, locale) in LOCALES.iter().enumerate() {
            ui.set_locale(locale);
            let request = intent(&actor, &d, action, Some(SPACE)).unwrap();
            let receipt = ui
                .request(
                    request,
                    Arc::new(AtomicBool::new(true)),
                    Instant::now() + Duration::from_secs(4),
                )
                .unwrap()
                .recv_timeout(Duration::from_secs(4))
                .unwrap();
            let m = &receipt.challenge.manifest;
            assert_eq!(m.effective_locale, *locale);
            assert!(!m.fallback);
            let shown = receipt.intent.render(m).unwrap();
            assert!(shown.contains("Scoped workflow") && shown.contains("Approved scope"));
            let effect = if action == "learning.withdraw" {
                "workflow.recompute"
            } else {
                "workflow.effect"
            };
            assert!(shown.contains(&word(effect).unwrap().0[i]));
            assert!(receipt.valid() && !receipt.approved());
        }
        for (field, v) in [
            ("event", json!("short")),
            ("reason", json!("coverage\r\n")),
            ("target", json!(KEY)),
            ("step", json!("network")),
            ("after", json!("enabled")),
        ] {
            let mut bad = d.clone();
            bad["proof"][field] = v;
            assert!(intent(&actor, &bad, action, Some(SPACE)).is_err());
        }
    }
}

#[test]
fn reject_swapped_targets_wrong_project_or_nonlocal_risk() {
    let actor = ExecutionAuthority::desktop(TARGET, KEY).unwrap();
    let action = "learning.propose";
    let data = sample(action, "session");
    for project in [None, Some(KEY)] {
        assert!(intent(&actor, &data, action, project).is_err());
    }
    for foreign in [
        "bot.trial",
        "assignment.request",
        "memory.correct",
        "learning.withdraw",
    ] {
        assert!(intent(&actor, &data, foreign, Some(SPACE)).is_err());
    }
    for (key, value) in [
        ("fee", json!(1)),
        ("network", json!(true)),
        ("route", json!({})),
        ("proof", json!({})),
        ("revision", json!(4)),
        ("sources", json!(0)),
        ("session", json!(KEY)),
        ("content", json!("wrong")),
    ] {
        let mut bad = data.clone();
        bad[key] = value;
        assert!(intent(&actor, &bad, action, Some(SPACE)).is_err(), "{key}");
    }
    let mut d = sample("memory.correct", "personal");
    assert!(intent(&actor, &d, "memory.correct", Some(SPACE)).is_err());
    for bad in [
        "fake\u{202E}label",
        "a\r\nb",
        "a\u{0085}b",
        " \u{feff}",
        &"🐱".repeat(513),
    ] {
        d["content"] = json!(bad);
        assert!(intent(&actor, &d, "memory.correct", None).is_err());
    }
    d["content"] = json!("🐱".repeat(512));
    assert!(intent(&actor, &d, "memory.correct", None).is_ok());
    for action in ["memory.revoke", "learning.withdraw"] {
        for (domain, key, value) in [
            ("bot", "bot_label", json!("stale name")),
            ("session", "session_generation", json!(3)),
        ] {
            let mut d = sample(action, domain);
            assert!(intent(&actor, &d, action, Some(SPACE)).is_ok());
            d[key] = value;
            assert!(intent(&actor, &d, action, Some(SPACE)).is_err());
            d.as_object_mut().unwrap().remove(key);
            assert!(intent(&actor, &d, action, Some(SPACE)).is_err());
        }
    }
}

#[test]
fn local_handoff_and_grant_require_their_own_presentation() {
    let actor = ExecutionAuthority::desktop(TARGET, KEY).unwrap();
    let action = "learning.propose";
    let mut data = sample(action, "project");
    data["proof"] = json!({});
    data["source"] = json!(TARGET);
    data["source_rev"] = json!(1);
    data["source_digest"] = json!(TARGET);
    for kind in ["new_member", "routine"] {
        data["kind"] = json!(kind);
        intent(&actor, &data, action, Some(SPACE)).unwrap();
        let mut bad = data.clone();
        bad["source"] = Value::Null;
        assert!(intent(&actor, &bad, action, Some(SPACE)).is_err());
    }
    data["kind"] = json!("method");
    data["expected"] = json!(0);
    data["revision"] = json!(1);
    for key in ["previous", "source", "source_rev", "source_digest"] {
        data[key] = Value::Null;
    }
    data["sources"] = json!(0);
    data["usage"] = json!("private");
    data["proof"] = json!({"title":CONTENT,"target":TARGET,"content_digest":TARGET,"usage":"private",
        "method":{"kind":"skill","id":SESSION,"digest":TARGET,"version":2},"recipient":{"bot_id":KEY,"label":"Bot"}});
    intent(&actor, &data, action, Some(SPACE)).unwrap();
    data["usage"] = json!("shared");
    assert!(intent(&actor, &data, action, Some(SPACE)).is_err());
    data["proof"]["usage"] = json!("shared");
    data["proof"]["recipient"] = Value::Null;
    assert!(intent(&actor, &data, action, Some(SPACE)).is_err());
}

fn correction(action: &str, local: bool) -> Value {
    let recipient = if local { "" } else { TARGET };
    let task = (!local).then_some(KEY);
    let scope = if local { "session" } else { "project" };
    let old = json!([
        SESSION,
        4,
        1,
        "goal",
        agent_proto::sha256(CONTENT.as_bytes()),
        task,
        1
    ])
    .to_string();
    let body = format!("{}\nupdated {{}}", "字".repeat(4000));
    let new = json!([
        if local { SESSION } else { KEY },
        7,
        1,
        if local { "goal" } else { "response" },
        agent_proto::sha256(body.as_bytes()),
        task,
        if local { 1 } else { 3 }
    ])
    .to_string();
    let handle =
        |raw: &str| agent_proto::digest(&("history.message.v1", KEY, SPACE, recipient, raw));
    let withdraw = action == "history.withdraw";
    let prior = if withdraw {
        Some(handle(&new))
    } else if local {
        None
    } else {
        Some(handle("older"))
    };
    let expected = i64::from(prior.is_some());
    json!({"action":action,"kind":"history","domain":"project","space":SPACE,
        "project":{"space":SPACE,"name":"Example","gate":[true,1]},
        "target":handle(&old),"source":handle(&new),"expected":expected,"revision":expected+1,
        "policy":2,"network":false,"fee":0,"sources":2,"seal":TARGET,"previous":CONTENT,"content":body,
        "proof":{"original":old,"replacement":new,"recipient":recipient,
            "residence":if local {"local_only"} else {"sync_to_platform"},
            "purpose":if local {"lookup"} else {"reference"},
            "old_scope":scope,"new_scope":scope,"source_rev":0,"prior":prior}})
}

#[test]
fn history_corrections_validate_raw_characters_even_with_matching_digests() {
    let actor = ExecutionAuthority::desktop(TARGET, KEY).unwrap();
    for action in ["history.correct", "history.withdraw"] {
        let mut data = correction(action, true);
        let mut tuple: Value =
            serde_json::from_str(data["proof"]["original"].as_str().unwrap()).unwrap();
        for separator in [
            "\n", "\t", "\r\n", "\r", "\x01", "\x0b", "\x7f", "\u{85}", "\u{9f}", "\u{061c}",
            "\u{200e}", "\u{200f}", "\u{2028}", "\u{202e}", "\u{2066}", "\u{2069}",
        ] {
            let body = format!("first{separator}second");
            tuple[4] = json!(agent_proto::sha256(body.as_bytes()));
            let raw = tuple.to_string();
            data["previous"] = json!(body);
            data["target"] = json!(agent_proto::digest(&(
                "history.message.v1",
                KEY,
                SPACE,
                "",
                &raw
            )));
            data["proof"]["original"] = json!(raw);
            assert_eq!(
                intent(&actor, &data, action, Some(SPACE)).is_ok(),
                matches!(separator, "\n" | "\t"),
                "{action} {separator:?}"
            );
        }
    }
    assert!(bot::original(&json!({"note":"a\u{0085}b"})).is_err());
}

#[test]
fn history_corrections_disclose_both_anchors_and_consequences_in_all_languages() {
    let actor = ExecutionAuthority::desktop(TARGET, KEY).unwrap();
    let ui = Lite::automated().unwrap();
    for (action, effect) in [
        ("history.correct", "history.replace"),
        ("history.withdraw", "history.stop"),
    ] {
        for local in [true, false] {
            let data = correction(action, local);
            for (index, lang) in LOCALES.iter().enumerate() {
                ui.set_locale(lang);
                let frozen = intent(&actor, &data, action, Some(SPACE)).unwrap();
                assert_eq!(frozen.request.target, "HistoryCorrection");
                assert_eq!(
                    frozen.request.target_digest,
                    binding("HistoryCorrection", KEY, &data)
                );
                let receipt = ui
                    .request(
                        frozen,
                        Arc::new(AtomicBool::new(true)),
                        Instant::now() + Duration::from_secs(4),
                    )
                    .unwrap()
                    .recv_timeout(Duration::from_secs(4))
                    .unwrap();
                let manifest = &receipt.challenge.manifest;
                assert_eq!(manifest.effective_locale, *lang);
                assert!(!manifest.fallback);
                assert_eq!(manifest.required, HISTORY_FIELDS);
                let shown = receipt.intent.render(manifest).unwrap();
                for key in [
                    action,
                    effect,
                    "history.user",
                    if local {
                        "history.local"
                    } else {
                        "history.assistant"
                    },
                    if local {
                        "learning.session"
                    } else {
                        "learning.project"
                    },
                ] {
                    assert!(shown.contains(&word(key).unwrap().0[index]), "{key}");
                }
                for key in ["target", "source", "previous", "content"] {
                    assert!(shown.contains(&data[key].to_string()), "{key}");
                }
                assert!(
                    shown.contains("Example") && shown.contains(SPACE) && shown.contains(SESSION)
                );
                assert!(shown.contains(&format!("{} → {}", data["expected"], data["revision"])));
                assert_eq!(
                    shown.contains(&words("history.cloud", &[TARGET]).unwrap().0[index]),
                    !local
                );
                if let Some(prior) = data["proof"]["prior"].as_str() {
                    assert!(shown.contains(prior));
                }
                assert!(receipt.valid());
                assert!(!receipt.approved());
            }
        }
    }
}

#[test]
fn history_corrections_reject_swapped_text_invalid_roles_and_scope_changes() {
    let actor = ExecutionAuthority::desktop(TARGET, KEY).unwrap();
    let action = "history.correct";
    let local = correction(action, true);
    for (field, value) in [
        ("previous", json!("edited")),
        ("content", json!("changed")),
        ("network", json!(true)),
        ("source", local["target"].clone()),
        ("sources", json!(1)),
        ("revision", json!(2)),
        ("session", json!(SESSION)),
        ("domain", json!("session")),
        ("kind", json!("memory")),
    ] {
        let mut bad = local.clone();
        bad[field] = value;
        assert!(
            intent(&actor, &bad, action, Some(SPACE)).is_err(),
            "{field}"
        );
    }
    let raw = local["proof"]["replacement"].as_str().unwrap();
    for (field, value) in [
        ("replacement", json!(raw.replace("goal", "response"))),
        ("replacement", json!(raw.replace(SESSION, KEY))),
        ("recipient", json!(TARGET)),
        ("purpose", json!("reference")),
        ("old_scope", json!("project")),
        ("prior", json!(TARGET)),
        ("source_rev", json!(1)),
        ("other", json!(null)),
    ] {
        let mut bad = local.clone();
        bad["proof"][field] = value;
        assert!(
            intent(&actor, &bad, action, Some(SPACE)).is_err(),
            "{field}"
        );
    }
    assert!(intent(&actor, &local, action, None).is_err());
    assert!(intent(&actor, &local, action, Some(KEY)).is_err());
    let mut crossed = correction(action, false);
    crossed["proof"]["new_scope"] = json!("session");
    assert!(intent(&actor, &crossed, action, Some(SPACE)).is_err());
    let mut withdraw = correction("history.withdraw", false);
    withdraw["proof"]["prior"] = json!(TARGET);
    assert!(intent(&actor, &withdraw, "history.withdraw", Some(SPACE)).is_err());
}
