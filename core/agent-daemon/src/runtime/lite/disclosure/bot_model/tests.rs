use super::*;

const SPACE: &str = "11111111111111111111111111111111";
const MEMBER: &str = "22222222222222222222222222222222";
const SESSION: &str = "33333333333333333333333333333333";
const PERMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const DIGEST: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn actor() -> ExecutionAuthority {
    ExecutionAuthority::desktop(&"c".repeat(64), &"d".repeat(32)).unwrap()
}

fn route(api: bool) -> Value {
    let mut r = json!({
        "channel":"model", "provider":"openai", "model":"test-model",
        "billing":"chatgpt_plan", "meter":"single", "auth_method":"chatgpt_oauth",
        "account":"d".repeat(64), "config_revision":3
    });
    if api {
        r["meter"] = json!("rounds");
        r["billing"] = json!("api_project");
        r["auth_method"] = json!("api_key");
    }
    r
}

fn sample(api: bool, trial: bool) -> Value {
    fixture(
        api,
        trial,
        if api {
            json!(["text_stats", "calculate"])
        } else {
            json!([])
        },
    )
}

fn fixture(api: bool, trial: bool, tools: Value) -> Value {
    let label = if api { "OpenAI" } else { "ChatGPT 0123" };
    let mut boundary = boundary();
    boundary["tools"] = tools.clone();
    let budget = if api {
        json!({"max_calls":if tools==json!([]) {1} else {6},"currency":"USD","max_cost_micros":23001})
    } else {
        json!({"max_calls":1,"currency":null,"max_cost_micros":null})
    };
    let cfg = json!({"actions":["text"],"boundary":boundary,"dependencies":[],"tools":tools,
        "policy_revision":2,"instructions":"Synthetic {}\nsecond line",
        "account_label":label,"budget":budget,"route":route(api)});
    let project = json!({"space":SPACE,"name":"Project"});
    let data = if trial {
        let marker = format!("B2-{}", &agent_proto::digest(&("probe.v1", MEMBER))[..12]);
        json!({"request":{"action":"bot.trial","expected":0,"draft_rev":3,"bot_id":MEMBER},
            "trial_id":MEMBER,"profile":{"bot_id":MEMBER,"label":"Editor"},
            "binding":{"control_epoch":0},"project":project,"session":SESSION,"permit":PERMIT,
            "config":cfg,"sample":marker,"input":format!("Return exactly {marker} as plain text. No tools."),
            "max_calls":1,"tools":[]})
    } else {
        json!({"action":"assignment.request","space":SPACE,"session":SESSION,"project":project,
            "bot_id":MEMBER,"label":"Editor","member":{"binding_epoch":7,"version":3,"config":cfg},
            "role":{"bot_id":MEMBER,"version":3,"role":{"deliverable":"One sentence","boundary":boundary}},
            "input":"Please write one sentence.","route":route(api),"account_label":label,"permit":PERMIT,
            "sources":[],"tools":tools,"history":false,"preferences":false,"network":true,
            "max_attempts":budget["max_calls"],"fee":api.then_some(("USD",23001)),"acceptance":"human"})
    };
    serde_json::from_slice(&serde_json::to_vec(&data).unwrap()).unwrap()
}

fn parse(data: &Value, trial: bool) -> Result<BotModel<'_>> {
    BotModel::parse(
        if trial {
            "bot.trial"
        } else {
            "assignment.request"
        },
        "44444444444444444444444444444444",
        DIGEST,
        data,
        now()? as i64 + 60_000,
    )
}

#[test]
fn reject_undeclared_tools_sources_and_inconsistent_claims() {
    let a = actor();
    for trial in [true, false] {
        let d = sample(true, trial);
        assert!(parse(&d, trial).unwrap().freeze(&a, SPACE).is_ok());
        assert!(parse(&d, !trial).is_err());
        for (path, replacement) in if trial {
            vec![
                ("/max_calls", json!(6)),
                ("/config/boundary/network", json!(false)),
                ("/config/route/permit", json!(PERMIT)),
                ("/sample", json!("replace")),
                ("/input", json!("other")),
                ("/tools", json!(["calculate"])),
            ]
        } else {
            vec![
                ("/max_attempts", json!(1)),
                ("/role/role/boundary/writes", json!(true)),
                ("/route/permit", json!(PERMIT)),
                ("/fee", Value::Null),
                ("/acceptance", json!("auto")),
                ("/history", json!(true)),
                ("/preferences", json!(true)),
                ("/sources", json!(["folder"])),
                ("/tools", json!(["calculate"])),
            ]
        } {
            let mut bad = d.clone();
            let (parent, field) = path.rsplit_once('/').unwrap();
            bad.pointer_mut(parent).unwrap()[field] = replacement;
            assert!(
                parse(&bad, trial)
                    .and_then(|p| p.freeze(&a, SPACE))
                    .is_err(),
                "{path}"
            );
        }
    }
}

#[test]
fn no_tools_means_one_request_and_never_inherits_a_previous_tool_set() {
    let a = actor();
    for trial in [true, false] {
        for api in [false, true] {
            let mut d = fixture(api, trial, json!([]));
            let p = parse(&d, trial).unwrap();
            let frozen = p.freeze(&a, SPACE).unwrap();
            let display = frozen.render(&frozen.manifest().unwrap()).unwrap();
            assert!(display.contains("工具范围　无") && display.contains("模型 1 次，工具 0 次"));
            let cfg = if trial {
                &mut d["config"]
            } else {
                &mut d["member"]["config"]
            };
            cfg["budget"]["max_calls"] = json!(6);
            assert!(parse(&d, trial).is_err());
        }
        for bad in [
            json!(["calculate", "calculate"]),
            json!(["file_excerpt"]),
            json!(["tool_search", null]),
        ] {
            assert!(parse(&fixture(true, trial, bad), trial).is_err());
        }
        assert!(parse(&fixture(false, trial, json!(["text_stats"])), trial).is_err());
        let mut d = sample(true, trial);
        let cfg = if trial {
            &mut d["config"]
        } else {
            &mut d["member"]["config"]
        };
        cfg["boundary"]["tools"] = json!(["calculate", "text_stats"]);
        assert!(parse(&d, trial).is_err());
    }
}

#[test]
fn ordered_tool_scope_is_bound_to_each_decision() {
    let a = actor();
    let ui = Lite::spawn(|_| true).unwrap();
    for trial in [true, false] {
        let data = sample(true, trial);
        let p = parse(&data, trial).unwrap();
        let changed = fixture(true, trial, json!(["calculate", "text_stats"]));
        let q = BotModel {
            expires_ms: p.expires_ms,
            ..parse(&changed, trial).unwrap()
        };
        let answer = ui
            .bot_model(
                &a,
                SPACE,
                &p,
                Arc::new(AtomicBool::new(true)),
                Instant::now() + Duration::from_secs(10),
            )
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        assert_eq!(answer.consume_bot_model(&a, SPACE, &q), Err("cancelled"));
    }
    let mut save = json!({"request":{"model":true},"boundary":boundary()});
    let implicit = settings("bot.revision.save", &save).unwrap().unwrap();
    save["request"]["tools"] = json!([]);
    let explicit = settings("bot.revision.save", &save).unwrap().unwrap();
    assert_eq!(implicit.rules.0, explicit.rules.0);
    for names in [
        Value::Null,
        json!(["file_excerpt"]),
        json!(["calculate", "calculate"]),
    ] {
        save["request"]["tools"] = names.clone();
        save["boundary"]["tools"] = names;
        assert!(settings("bot.revision.save", &save).is_err());
    }
    let names = json!(["group_items", "text_stats", "tool_search", "calculate"]);
    save["request"]["tools"] = names.clone();
    save["boundary"]["tools"] = names;
    let s = settings("bot.revision.save", &save).unwrap().unwrap();
    assert!(s
        .rules
        .0
        .iter()
        .all(|t| t.contains("group_items, text_stats, tool_search, calculate")));
}

#[test]
fn manage_model_configuration_never_grants_a_send() {
    let trial = sample(true, true);
    let save = json!({"request":{"model":true},"boundary":boundary()});
    let s = settings("bot.revision.save", &save).unwrap().unwrap();
    assert_eq!(s.calls.0, word("calls").unwrap().0);
    assert_ne!(s.billing.0, word("free").unwrap().0);
    let bound = &trial["config"]["boundary"];
    let mut activate = json!({"boundary":bound, "role":{"boundary":bound},
        "revision":{"role":{"boundary":bound}}, "project":{"space":SPACE},
        "request":{"space":SPACE},"config":trial["config"],"next_status":"verified"});
    for action in [
        "bot.revision.publish",
        "bot.binding.enable",
        "bot.binding.resume",
    ] {
        let s = settings(action, &activate).unwrap().unwrap();
        for i in 0..3 {
            assert!(s.calls.0[i].contains('6'));
            assert!(s.cost.0[i].contains("USD 0.023001"));
            assert!(s.rules.0[i].contains("test-model"));
            assert!(s.limits.0[i].contains("text_stats, calculate"));
        }
    }
    for action in ["bot.trial", "assignment.request", "bot.revision.save"] {
        assert!(settings(action, &activate).is_err());
    }
    activate["config"]["budget"]["max_cost_micros"] = Value::Null;
    assert!(settings("bot.binding.enable", &activate).is_err());
    assert!(settings("bot.binding.enable", &save).unwrap().is_none());
}

#[test]
fn localized_trial_discloses_full_egress_and_never_approves_delegation() {
    // The test-only stub bypasses the window, never opens a desktop or sends.
    let ui = Lite::spawn(|_| true).unwrap();
    let a = actor();
    let data = sample(false, true);
    let p = parse(&data, true).unwrap();
    let read = || {
        let rx = ui
            .bot_model(
                &a,
                SPACE,
                &p,
                Arc::new(AtomicBool::new(true)),
                Instant::now() + Duration::from_secs(10),
            )
            .unwrap();
        rx.recv_timeout(Duration::from_secs(5)).unwrap()
    };
    for (locale, marker) in [
        ("zh-CN", "合成样本"),
        ("en", "synthetic sample"),
        ("zh-TW", "合成樣本"),
    ] {
        ui.set_locale(locale);
        let receipt = read();
        ui.set_locale("en");
        let m = &receipt.challenge.manifest;
        assert_eq!(m.action, TRIAL);
        assert!(bot::target(m.action).is_none());
        assert_eq!(m.effective_locale, locale);
        assert!(!m.fallback);
        let text = receipt.intent.render(m).unwrap();
        assert_eq!(text.lines().count(), FIELDS.len());
        for part in [
            marker,
            "OpenAI",
            "ChatGPT 0123",
            "test-model",
            "120",
            SPACE,
            SESSION,
            MEMBER,
            p.input,
            "Synthetic {}\\nsecond line",
            p.criterion,
        ] {
            assert!(text.contains(part), "{part}");
        }
        assert!(!text.contains(PERMIT));
        assert!(!text.contains(&"d".repeat(64)));
        assert!(receipt.consume_bot_model(&a, SPACE, &p).is_ok());
    }
    let assignment = route(false);
    let changed_account = {
        let mut r = p.route.clone();
        r["account"] = json!(format!("{}e", "d".repeat(63)));
        r
    };
    for changed in [
        BotModel {
            permit: DIGEST,
            ..p
        },
        BotModel {
            route: &changed_account,
            ..p
        },
        BotModel {
            route: &assignment,
            action: "assignment.request",
            control_epoch: 1,
            ..p
        },
        BotModel {
            request_digest: PERMIT,
            ..p
        },
        BotModel {
            session: SPACE,
            ..p
        },
        BotModel {
            policy_revision: 3,
            ..p
        },
        BotModel {
            control_epoch: 1,
            ..p
        },
        BotModel {
            instructions: "New role.",
            ..p
        },
        BotModel {
            input: "New goal.",
            ..p
        },
        BotModel {
            project_name: "Changed",
            ..p
        },
    ] {
        assert_eq!(
            read().consume_bot_model(&a, SPACE, &changed),
            Err("cancelled")
        );
    }
    assert!(read()
        .consume_bot_model(&a.reconnect().unwrap(), SPACE, &p)
        .is_err());
    assert!(read().consume_bot_model(&a, MEMBER, &p).is_err());
    assert!(!read().approved());
    let mut partial = read();
    partial.presentation.at_bottom = false;
    assert!(partial.consume_bot_model(&a, SPACE, &p).is_err());
}

#[test]
fn only_complete_provider_pairs_and_verified_api_budgets_are_disclosed() {
    let a = actor();
    for trial in [true, false] {
        for (provider, account_label) in [
            ("openai", "OpenAI"),
            ("anthropic", "Claude"),
            ("google", "Gemini"),
            ("deepseek", "DeepSeek"),
        ] {
            let mut r = route(true);
            let data = sample(true, trial);
            r["provider"] = json!(provider);
            let p = BotModel {
                account_label,
                route: &r,
                ..parse(&data, trial).unwrap()
            };
            let mut d = p.freeze(&a, SPACE).unwrap();
            for i in 0..3 {
                d.language = i;
                let m = d.manifest().unwrap();
                assert_eq!(m.action, if trial { TRIAL } else { ASSIGN });
                let text = d.render(&m).unwrap();
                assert!(text.contains("USD 0.023001") && text.contains(account_label));
                assert!(text.contains(
                    &word(if trial {
                        "bot.model.one"
                    } else {
                        "bot.model.shared"
                    })
                    .unwrap()
                    .0[i]
                ));
                assert!(text.contains("text_stats, calculate"));
                assert!(text.contains(
                    &words(
                        if trial {
                            "bot.model.plannedTools"
                        } else {
                            "bot.model.perUse"
                        },
                        &["text_stats, calculate"]
                    )
                    .unwrap()
                    .0[i]
                ));
            }
            d.rows[0].value.0[2].clear();
            assert!(d.manifest().unwrap().fallback);
            d.rows[0].value.0[0].clear();
            assert!(d.manifest().is_err());
            for changed in [
                BotModel {
                    max_cost: None,
                    ..p
                },
                BotModel {
                    max_cost: Some(("USD", 0)),
                    ..p
                },
                BotModel {
                    max_cost: Some(("usd", 1)),
                    ..p
                },
                BotModel {
                    max_calls: if trial { 6 } else { 1 },
                    ..p
                },
                BotModel {
                    account_label: "ChatGPT 0123",
                    ..p
                },
            ] {
                assert!(changed.freeze(&a, SPACE).is_err());
            }
        }
    }
}

#[test]
fn reject_local_ambiguous_or_overlong_model_presentations() {
    let a = actor();
    let data = sample(false, true);
    let p = parse(&data, true).unwrap();
    for (key, value) in [
        ("permit", Value::Null),
        ("permit", json!(PERMIT)),
        ("extra", json!(1)),
        ("account", json!("ChatGPT 0123")),
        ("channel", json!("local")),
        ("meter", json!("rounds")),
        ("model", json!("model/tool")),
        ("billing", json!("api_project")),
        ("auth_method", json!("api_key")),
        ("provider", json!("google")),
        ("config_revision", json!(0)),
    ] {
        let mut bad = p.route.clone();
        bad[key] = value;
        assert!(
            BotModel { route: &bad, ..p }.freeze(&a, SPACE).is_err(),
            "{key}"
        );
    }
    for changed in [
        BotModel {
            action: "bot.revision.publish",
            ..p
        },
        BotModel {
            account_label: "ChatGPT 123",
            ..p
        },
        BotModel {
            label: "\u{202e}fake",
            ..p
        },
        BotModel {
            input: &"a".repeat(501),
            ..p
        },
        BotModel {
            instructions: &"a".repeat(30_000),
            ..p
        },
        BotModel { criterion: "", ..p },
        BotModel { permit: "", ..p },
        BotModel {
            max_cost: Some(("USD", 5)),
            ..p
        },
        BotModel { expires_ms: 1, ..p },
    ] {
        assert!(changed.freeze(&a, SPACE).is_err());
    }
    let f = sample(false, false);
    let q = parse(&f, false).unwrap();
    assert!(q.freeze(&a, SPACE).is_ok());
    assert!(BotModel { space: MEMBER, ..q }.freeze(&a, SPACE).is_err());
}
