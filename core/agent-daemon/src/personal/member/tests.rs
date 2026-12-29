use super::*;
use std::path::Path;

#[cfg(all(debug_assertions, feature = "runtime-isolation"))]
mod local_api;

struct Profile(std::path::PathBuf);
impl Drop for Profile {
    fn drop(&mut self) {
        assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
        assert!(agent_proto::local_tasks::hex(
            self.0.file_name().unwrap().to_str().unwrap(),
            32
        ));
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

// Uses a disposable DPAPI profile, the actual migrated store and Lite test
// host. No transport seam, provider endpoint or executable flag is mocked.
pub(crate) fn exercise_member(
    tasks: &Tasks,
    root: &Path,
    owner: &str,
    mut rpc: impl FnMut(Value) -> Result<Value>,
) {
    let profile = Profile(std::env::temp_dir().join(id().unwrap()));
    let v = vault::Vault::open_test(&profile.0).unwrap();
    let mut s = Store::unified(v, &root.join("project-tasks/tasks.sqlite3"), owner).unwrap();
    let (space, session) = s
        .with_core(|db, c| cloud::target(db, &c.owner, None, None))
        .unwrap();
    s.select_project(store::Project {
        space: Some(space.clone()),
        session: Some(session.clone()),
    })
    .unwrap();
    let at = now().unwrap();
    let grant = oauth::Grant {
        sub: "fixture-sub".into(),
        client_id: "fixture-client".into(),
        nonce_hash: "fixture-nonce".into(),
        access_token: "fixture-secret".into(),
        refresh_token: Some("fixture-renew".into()),
        scopes: [
            "openid",
            "resource.invoke",
            "offline_access",
            "chatgpt.tokens.use.direct",
        ]
        .map(str::to_owned)
        .to_vec(),
        received_at_ms: at,
        expires_at_ms: at + 3600000,
        earliest_refresh_at_ms: None,
    };
    s.bind(grant, None, |_, _| Ok(())).unwrap();
    s.choose(&oauth::Model {
        slug: "fixture-model".into(),
        display_name: "Fixture".into(),
    })
    .unwrap();
    let op = |request: Value| {
        tasks
            .member_store(|db| {
                let ctx = db.bot_caller(None, true)?;
                let key = id()?;
                let p = db.bot_prepare(&ctx, &key, &request, now()?)?;
                db.bot_commit(&ctx, p, &digest(&key), now()?)
            })
            .unwrap()
    };
    let bot = op(json!({"action":"bot.create","label":"Reviewer"}))["bot_id"].clone();
    let draft = op(
        json!({"action":"bot.revision.save","bot_id":bot,"expected":0,"base_version":0,
        "model":true,"tools":[],"role":"Reviewer","instructions":"Check spelling.","deliverable":"Text","requirements":["Brief review"]}),
    );
    let key = id().unwrap();
    let body = json!({"space":space,"session":session,"op_key":key,"route":{"provider":"ChatGPT","model":"fixture-model"},
        "request":{"action":"bot.trial","bot_id":bot,"draft_id":draft["target_id"],"draft_rev":1,"expected":0}});
    let parse = || serde_json::from_value(body.clone()).unwrap();
    let mut slot = Session::default();
    assert_eq!(slot.prepare(tasks, &s, parse()), Err(CONSENT));
    s.with_core(|db, c| {
        let permit = cloud::permit(db, &c.owner, &space, &session)?;
        cloud::grant(db, &c.owner, &space, &session, &permit)?;
        Ok(())
    })
    .unwrap();
    let p = slot.prepare(tasks, &s, parse()).unwrap();
    assert_eq!(slot.prepare(tasks, &s, parse()), Err(BUSY));
    assert_eq!(p.as_object().unwrap().len(), 3);
    let query = json!({"op":"operation.get","action":"bot.trial","space":space,"op_key":key,"request_digest":p["request_digest"]});
    assert_eq!(rpc(query.clone()).unwrap()["status"], "pending");
    let mut altered = query.clone();
    altered["request_digest"] = json!(digest(&"wrong"));
    assert_eq!(rpc(altered), Err("ERR_BOT_CONFLICT"));
    let (pending, flight) = slot.0.take().unwrap();
    let mut ticket: Decision =
        serde_json::from_value(json!({"space":space,"action":"bot.trial","op_key":key,
        "request_digest":p["request_digest"],"intent_ref":p["intent_ref"]}))
        .unwrap();
    assert!(pending.matches(&ticket));
    ticket.space = id().unwrap();
    assert!(!pending.matches(&ticket));
    let proof = pending
        .confirm(tasks, &Arc::new(AtomicBool::new(true)), &space)
        .unwrap();
    assert!(agent_proto::local_tasks::hex(&proof, 64));
    assert_eq!(rpc(query.clone()).unwrap()["status"], "pending");
    drop(flight);
    assert_eq!(rpc(query).unwrap()["status"], "unknown");
    assert!(!s.unsettled().unwrap());
    // A lease identity changes even if the new credential uses the same model.
    let models = ["fixture-api".to_string()];
    s.set_key_models("Claude", &models, 0, Some("synthetic-key-a"))
        .unwrap();
    let tag = s.member_account("Claude").unwrap();
    s.set_key_models("Claude", &models, 1, Some("synthetic-key-b"))
        .unwrap();
    assert_ne!(tag, s.member_account("Claude").unwrap());
    assert!(s.api_key("Claude", &models[0], 1).is_err());
    assert_eq!(
        s.api_key("Claude", &models[0], 2).unwrap().as_str(),
        "synthetic-key-b"
    );
}

#[test]
fn renderer_cannot_set_the_meter_or_supply_a_proof() {
    let mut request = json!({"space":"p","session":"s","op_key":"k","request":{},"route":{"provider":"Claude","model":"x"}});
    for field in [
        "cap",
        "permit",
        "account",
        "revision",
        "endpoint",
        "max_cost_micros",
        "approved",
    ] {
        request["route"][field] = json!("extra");
        assert!(serde_json::from_value::<Prepare>(request.clone()).is_err());
        request["route"].as_object_mut().unwrap().remove(field);
    }
    let d = json!({"space":"p","op_key":"k","action":"bot.trial","request_digest":"digest","intent_ref":"ref","decision_digest":"proof"});
    assert!(serde_json::from_value::<Decision>(d).is_err());
}
#[test]
fn late_success_never_publishes_or_discards_the_charge() {
    let mut out = Outcome {
        result: Ok("answer".into()),
        usage: Usage {
            input: Some(4),
            output: Some(3),
            total: Some(7),
        },
        cost: Some(42),
        info: None,
    };
    out.finish(false);
    assert_eq!(out.result, Err(CANCEL));
    assert_eq!(out.usage.total, Some(7));
    assert_eq!(out.cost, Some(42));
    let mut failure = Outcome::failed("ERR_POLICY_DENIED");
    failure.finish(true);
    assert_eq!(failure.result, Err(STALE));
}
