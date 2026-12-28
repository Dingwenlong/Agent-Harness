use super::*;
use model_trial::{TrialEnd, Usage};

fn usage() -> Usage {
    Usage {
        input: Some(13),
        output: Some(3),
        cost_micros: None,
    }
}
fn setup(s: &mut Store, space: &str) -> (Caller, String, String, Value, Value) {
    let sid = session(OWNER, space);
    let permit = cloud::permit(&s.db, OWNER, space, &sid).unwrap();
    cloud::grant(&mut s.db, OWNER, space, &sid, &permit).unwrap();
    let bot = create(s);
    let d = call(
        s,
        None,
        json!({"action":"bot.revision.save","bot_id":bot,"expected":0,"base_version":0,
        "model":true,"role":"Editor","instructions":"Check spelling.","deliverable":"Text","requirements":["No tools"]}),
    );
    let r = json!({"action":"bot.trial","bot_id":bot,"draft_id":d["target_id"],"draft_rev":1,"expected":0});
    let route = json!({"channel":"model","meter":"single","auth_method":"chatgpt_oauth","provider":"openai",
       "billing":"chatgpt_plan","account":digest(&"account1"),"model":"offline","config_revision":1});
    (
        s.bot_caller(Some(space.to_string()), true).unwrap(),
        sid,
        bot,
        r,
        route,
    )
}

#[test]
fn grant_bound_metering_no_replay_and_no_local_upgrade() {
    let (_dir, mut s, space) = fixture();
    let (c, sid, bot, r, route) = setup(&mut s, &space);
    let label = "ChatGPT 1234";
    let k = &nonce().unwrap()[..32];
    let count = |s: &Store| {
        s.db.query_row(
            "SELECT (SELECT count(*) FROM tasks),(SELECT count(*) FROM session_turns),
        (SELECT count(*) FROM assignment),(SELECT count(*) FROM personal_inference)",
            [],
            |q| {
                Ok((
                    q.get::<_, i64>(0)?,
                    q.get::<_, i64>(1)?,
                    q.get::<_, i64>(2)?,
                    q.get::<_, i64>(3)?,
                ))
            },
        )
        .unwrap()
    };
    let before = count(&s);
    let prep = |s: &Store| {
        s.bot_model_trial_prepare(&c, k, &r, &sid, &route, label, None, NOW)
            .unwrap()
    };
    let mut bad = r.clone();
    bad["draft_id"] = json!(draft(&mut s, &bot, 0));
    assert!(s
        .bot_model_trial_prepare(&c, k, &bad, &sid, &route, label, None, NOW)
        .is_err());
    let mut leaked = route.clone();
    leaked["permit"] = json!(digest(&"stale"));
    assert!(s
        .bot_model_trial_prepare(&c, k, &r, &sid, &leaked, label, None, NOW)
        .is_err());
    let mut swapped = route.clone();
    swapped["account"] = json!(digest(&"account2"));
    assert!(s
        .bot_model_trial_claim(&c, prep(&s), &nonce().unwrap(), &swapped, label, None, NOW)
        .is_err());
    let intent = prep(&s);
    let original = intent.request_digest.clone();
    let again = prep(&s);
    let reserved = s
        .bot_model_trial_claim(&c, intent, &nonce().unwrap(), &route, label, None, NOW)
        .unwrap()
        .unwrap();
    assert!(s
        .bot_model_trial_claim(&c, again, &nonce().unwrap(), &route, label, None, NOW)
        .unwrap()
        .is_none());
    let id = s.bot_receipt(&c, "bot.trial", k, &original).unwrap()["target_id"].clone();
    assert!(s
        .bot_model_trial_finish(
            &reserved,
            TrialEnd::Completed(reserved.sample()),
            usage(),
            Some(&route),
            NOW + 1
        )
        .unwrap());
    assert!(!s
        .bot_model_trial_finish(
            &reserved,
            TrialEnd::Completed(reserved.sample()),
            usage(),
            Some(&route),
            NOW + 2
        )
        .unwrap());
    assert_eq!(
        s.bot_model_trial_finish(&reserved, TrialEnd::Failed, usage(), Some(&route), NOW + 3),
        Err(CONFLICT)
    );
    assert_eq!(count(&s), before);
    call_at(
        &mut s,
        None,
        json!({"action":"bot.revision.publish","bot_id":bot,"space":space,
        "trial_id":id,"expected":0}),
        NOW + 5,
    );
    call_at(
        &mut s,
        Some(&space),
        enable(&bot, id.as_str().unwrap(), 1, 0),
        NOW + 6,
    );
    let live = live_config(&s.db, OWNER, &space, &bot).unwrap();
    assert_eq!(live["config"]["route"], route);
    assert_eq!(live["config"]["actions"], json!(["text"]));
    let list = s
        .bot_read(&c, &json!({"action":"bot.binding.list"}))
        .unwrap();
    let detail = s
        .bot_read(&c, &json!({"action":"bot.binding.get","bot_id":bot}))
        .unwrap();
    for row in [&list["items"][0], &detail] {
        assert_eq!(row["available"], false);
        assert_eq!(row["model_member"], true);
        assert!(row.get("route").is_none());
    }
}

#[test]
fn api_requires_cap_actual_usage_and_live_route_on_settlement() {
    let (_dir, mut s, space) = fixture();
    let (c, sid, _, r, mut route) = setup(&mut s, &space);
    route["meter"] = json!("rounds");
    route["billing"] = json!("api_project");
    route["auth_method"] = json!("api_key");
    let cap = Some(("USD", 100));
    for n in 0..5 {
        let k = &nonce().unwrap()[..32];
        assert!(s
            .bot_model_trial_prepare(&c, k, &r, &sid, &route, "OpenAI", None, NOW)
            .is_err());
        let intent = s
            .bot_model_trial_prepare(&c, k, &r, &sid, &route, "OpenAI", cap, NOW)
            .unwrap();
        let reserved = s
            .bot_model_trial_claim(&c, intent, &nonce().unwrap(), &route, "OpenAI", cap, NOW)
            .unwrap()
            .unwrap();
        if n == 4 {
            s.db.execute(
                "DELETE FROM model_access WHERE owner_id=? AND space_id=? AND session_id=?",
                [OWNER, &space, &sid],
            )
            .unwrap();
        }
        let mut u = usage();
        u.cost_micros = match n {
            0 => None,
            1 => Some(101),
            _ => Some(15),
        };
        let current = if n == 2 { None } else { Some(&route) };
        assert_eq!(
            s.bot_model_trial_finish(
                &reserved,
                TrialEnd::Completed(reserved.sample()),
                u,
                current,
                NOW + 1
            )
            .unwrap(),
            n == 3
        );
    }
    let (completed, verified): (i64, i64) =
        s.db.query_row(
            "SELECT count(*),sum(r.verdict='verified') FROM bot_trial_call c
        JOIN bot_trial_result r USING(owner_id,space_id,trial_id) WHERE c.status='completed'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((completed, verified), (5, 1));
}

#[test]
fn tools_are_explicit_api_only_and_cannot_run_during_probe() {
    let (_dir, mut s, space) = fixture();
    let (c, sid, bot, mut r, mut route) = setup(&mut s, &space);
    let draft = |tools: Value| {
        json!({"action":"bot.revision.save","model":true,"tools":tools,
        "bot_id":bot,"expected":0,"base_version":0,"role":"Auditor","instructions":"Check totals.",
        "deliverable":"Text","requirements":["Use the supplied amounts only"]})
    };
    let w = s.bot_caller(None, true).unwrap();
    for bad in [
        json!(["write_source"]),
        json!(["calculate", "calculate"]),
        json!(["open_file"]),
    ] {
        assert!(s
            .bot_prepare(&w, &nonce().unwrap()[..32], &draft(bad), NOW)
            .is_err());
    }
    let names = json!(["calculate", "group_items"]);
    r["draft_id"] = call(&mut s, None, draft(names.clone()))["target_id"].clone();
    let key = &nonce().unwrap()[..32];
    assert!(s
        .bot_model_trial_prepare(&c, key, &r, &sid, &route, "ChatGPT 1234", None, NOW)
        .is_err());
    route["meter"] = json!("rounds");
    route["billing"] = json!("api_project");
    route["auth_method"] = json!("api_key");
    let cap = Some(("USD", 100));
    let intent = s
        .bot_model_trial_prepare(&c, key, &r, &sid, &route, "OpenAI", cap, NOW)
        .unwrap();
    assert_eq!(intent.disclosure["config"]["tools"], names);
    assert_eq!(intent.disclosure["config"]["budget"]["max_calls"], 6);
    assert_eq!(intent.disclosure["max_calls"], 1);
    assert_eq!(intent.disclosure["tools"], json!([]));
    let call = s
        .bot_model_trial_claim(&c, intent, &nonce().unwrap(), &route, "OpenAI", cap, NOW)
        .unwrap()
        .unwrap();
    s.authority.as_ref().unwrap().disconnect();
    let paid = Usage {
        cost_micros: Some(25),
        ..usage()
    };
    assert!(!s
        .bot_model_trial_finish(
            &call,
            TrialEnd::Completed(call.sample()),
            paid,
            Some(&route),
            NOW + 2
        )
        .unwrap());
    assert!(s
        .db
        .query_row(
            "SELECT r.verdict='failed' AND c.status='completed'
          AND json_extract(c.usage_json,'$.cost_micros')=25
          FROM bot_trial_call c JOIN bot_trial_result r USING(owner_id,space_id,trial_id)
          WHERE request_id=?",
            [call.id()],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
}
