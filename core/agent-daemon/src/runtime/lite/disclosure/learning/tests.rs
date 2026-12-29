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
    d["content"] = json!("fake\u{202E}label");
    assert!(intent(&actor, &d, "memory.correct", None).is_err());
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
