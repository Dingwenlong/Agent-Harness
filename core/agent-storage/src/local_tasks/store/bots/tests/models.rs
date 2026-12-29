use super::*;
use model_trial::{TrialEnd, Usage};

fn usage() -> Usage {
    Usage {
        input: Some(13),
        output: Some(3),
        cost_micros: None,
    }
}

#[test]
fn bot_store_rollback_of_api_tools_requires_new_project_decisions() {
    let (_dir, mut s, project) = fixture();
    s.create_space(OTHER, "B").unwrap();
    let bot = create(&mut s);
    let route = json!({"channel":"model","meter":"rounds","auth_method":"api_key","billing":"api_project",
        "provider":"openai","account":digest(&"offline"),"model":"fixture","config_revision":1});
    let fresh = |s: &mut Store, base: i64| {
        call(s,None,json!({"action":"bot.revision.save","bot_id":bot,"expected":0,"base_version":base,
        "model":true,"tools":["calculate"],"role":"校验","instructions":"核对金额。","deliverable":"结果","requirements":["仅用给定金额"]}))
            ["target_id"].as_str().unwrap().to_owned()
    };
    let probe = |s: &mut Store, space: &str, draft: &str, epoch: i64| {
        let ctx = s.bot_caller(Some(space.into()), true).unwrap();
        let session = session(OWNER, space);
        let permit = cloud::permit(&s.db, OWNER, space, &session).unwrap();
        cloud::grant(&mut s.db, OWNER, space, &session, &permit).unwrap();
        let key = &nonce().unwrap()[..32];
        let request = json!({"action":"bot.trial","bot_id":bot,"draft_id":draft,"draft_rev":1,"expected":epoch});
        let cap = Some(("USD", 100));
        let pending = s
            .bot_model_trial_prepare(&ctx, key, &request, &session, &route, "OpenAI", cap, NOW)
            .unwrap();
        let trial = pending.disclosure["trial_id"].as_str().unwrap().to_owned();
        let ticket = s
            .bot_model_trial_claim(&ctx, pending, &nonce().unwrap(), &route, "OpenAI", cap, NOW)
            .unwrap()
            .unwrap();
        assert!(s
            .bot_model_trial_finish(
                &ticket,
                TrialEnd::Completed(ticket.sample()),
                Usage {
                    cost_micros: Some(1),
                    ..usage()
                },
                Some(&route),
                NOW
            )
            .unwrap());
        trial
    };
    let publish_api = |s: &mut Store, base: i64, trial: &str| {
        call(
            s,
            None,
            json!({"action":"bot.revision.publish","space":project,"bot_id":bot,"trial_id":trial,"expected":base}),
        );
    };
    // v1 with one tool. v2 removes all model access in both bindings.
    let first = fresh(&mut s, 0);
    let old = probe(&mut s, &project, &first, 0);
    publish_api(&mut s, 0, &old);
    call(&mut s, Some(&project), enable(&bot, &old, 1, 0));
    let local = publish(&mut s, &project, &bot, 1, 1);
    call(&mut s, Some(&project), enable(&bot, &local, 2, 1));
    let w = s.bot_caller(None, true).unwrap();
    let v2 = s
        .bot_read(
            &w,
            &json!({"action":"bot.revision.get","bot_id":bot,"version":2}),
        )
        .unwrap();
    let second = call(
        &mut s,
        Some(OTHER),
        trial_request(&bot, v2["draft_id"].as_str().unwrap(), 0),
    );
    call(
        &mut s,
        Some(OTHER),
        enable(&bot, second["target_id"].as_str().unwrap(), 2, 0),
    );
    // v3 restores the content, not the permission. A's decision cannot
    // replace B's own trial, and a successful trial alone cannot dispatch.
    let third = fresh(&mut s, 2);
    assert!(s
        .bot_prepare(
            &w,
            OTHER,
            &json!({"action":"bot.revision.publish","space":project,
        "bot_id":bot,"trial_id":old,"expected":2}),
            NOW
        )
        .is_err());
    let a = probe(&mut s, &project, &third, 2);
    publish_api(&mut s, 2, &a);
    let live = |s: &Store, space: &str| live_config(&s.db, OWNER, space, &bot).unwrap();
    assert_eq!(live(&s, &project)["version"], 2);
    call(&mut s, Some(&project), enable(&bot, &a, 3, 2));
    assert_eq!(live(&s, &project)["config"]["tools"], json!(["calculate"]));
    let b = s.bot_caller(Some(OTHER.into()), true).unwrap();
    assert!(s
        .bot_prepare(&b, OTHER, &enable(&bot, &a, 3, 1), NOW)
        .is_err());
    let own = probe(&mut s, OTHER, &third, 1);
    assert_eq!(live(&s, OTHER)["version"], 2);
    let decision = s
        .bot_prepare(&b, OTHER, &enable(&bot, &own, 3, 1), NOW)
        .unwrap();
    assert_eq!(
        decision.disclosure["boundary"]["tools"],
        json!(["calculate"])
    );
    assert_eq!(live(&s, OTHER)["config"]["route"]["channel"], "local");
    s.bot_commit(&b, decision, &nonce().unwrap(), NOW).unwrap();
    assert_eq!(live(&s, OTHER)["version"], 3);
    assert_eq!(live(&s, OTHER)["config"]["tools"], json!(["calculate"]));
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
