//! Windows integration tests with a real locked test root, SQLite and DPAPI.
//! All grants and the refresh/revocation adapters below are synthetic.
use super::super::oauth::Model;
use super::*;
use std::{fs, path::PathBuf};

const MARKER: &str = "synthetic-grant-do-not-persist-in-plaintext";
const DIRECT: &str = "chatgpt.tokens.use.direct";
mod cutover;

#[test]
fn independent_key_slots_survive_plan_logout_and_reject_stale_changes() {
    let profile = Profile::new();
    let mut s = profile.bound();
    for provider in ["Claude", "Gemini", "DeepSeek"] {
        assert_eq!(s.api_status(provider), Ok((0, "")));
        s.set_key(provider, "model/1", 0, Some(MARKER)).unwrap();
        assert!(s.set_key(provider, "model/1", 0, None).is_err());
        assert!(s.api_key(provider, "other", 1).is_err());
    }
    assert_eq!(s.index.config, 2);
    s.disconnect(false, |_| Ok(())).unwrap();
    drop(s);
    profile.no_plaintext();
    let mut s = profile.open();
    for provider in ["Claude", "Gemini", "DeepSeek"] {
        assert_eq!(s.api_key(provider, "model/1", 1).unwrap().as_str(), MARKER);
    }
    s.set_key("Claude", "model/1", 1, None).unwrap();
    assert_eq!(s.api_status("Claude"), Ok((2, "")));
    assert!(s.api_key("Claude", "model/1", 1).is_err());
    assert_eq!(s.vault.slots().unwrap().len(), 2);
    assert!(s.api_key("Gemini", "model/1", 1).is_ok());
    assert!(s.set_key("arbitrary", "model/1", 0, Some(MARKER)).is_err());
    assert!(s
        .set_key("Gemini", "model/2", 1, Some("a bad key"))
        .is_err());
    let multi = vec!["gpt-5.4".to_string(), "gpt-5.4-mini".to_string()];
    s.set_key_models("OpenAI", &multi, 0, Some(MARKER)).unwrap();
    assert_eq!(s.api_models("OpenAI"), Ok((1, multi.clone())));
    assert_eq!(s.api_key("OpenAI", "gpt-5.4", 1).unwrap().as_str(), MARKER);
    assert_eq!(
        s.api_key("OpenAI", "gpt-5.4-mini", 1).unwrap().as_str(),
        MARKER
    );
    assert!(s.api_key("OpenAI", "other", 1).is_err());
    let extended = vec![
        "gpt-5.4".to_string(),
        "gpt-5.4-mini".to_string(),
        "o4-mini".to_string(),
    ];
    s.update_key_models("OpenAI", &extended, 1).unwrap();
    assert_eq!(s.api_models("OpenAI"), Ok((2, extended.clone())));
    drop(s);
    profile.no_plaintext();
    let s = profile.open();
    assert_eq!(s.api_models("OpenAI"), Ok((2, extended)));
    assert_eq!(s.api_key("OpenAI", "o4-mini", 2).unwrap().as_str(), MARKER);
}

struct Profile(PathBuf);

impl Profile {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("plan-test-{}", id().unwrap()));
        assert!(!root.exists());
        Self(root)
    }

    fn open(&self) -> Store {
        Store::open(Vault::open_test(&self.0).unwrap()).unwrap()
    }

    fn bound(&self) -> Store {
        let mut store = self.open();
        assert!(store.index.active.is_none());
        assert_eq!(store.index.config, 1);
        store
            .bind(grant(), None, |label, direct| {
                assert!(label.starts_with("ChatGPT ") && !label.contains(MARKER));
                assert!(direct);
                Ok(())
            })
            .unwrap();
        assert_eq!(store.index.config, 2);
        assert!(store.index.selection.is_none());
        store
    }

    fn no_plaintext(&self) {
        // Run after Store drops to include the exclusive lock and all sidecars.
        for entry in fs::read_dir(&self.0).unwrap() {
            let item = entry.unwrap();
            assert!(item.file_type().unwrap().is_file());
            let contents = fs::read(item.path()).unwrap();
            assert!(!contents
                .windows(MARKER.len())
                .any(|w| w == MARKER.as_bytes()));
        }
    }
}

#[test]
fn plan_catalog_binds_every_choice_to_the_lease_and_exact_registration() {
    use super::super::{
        catalog::{status, Catalog},
        deadline, parse, INVALID, TIMEOUT,
    };
    use serde_json::json;
    use std::time::Instant;

    let p = Profile::new();
    let mut s = p.bound();
    let rows: Vec<_> = (0..256)
        .map(|i| Model {
            display_name: "Same name".into(),
            slug: format!("future:Model-{i}"),
        })
        .collect();
    let create = |s: &Store| {
        Catalog::new(
            s,
            rows.clone(),
            now().unwrap(),
            deadline(),
            s.grant().unwrap().expires_at_ms,
        )
        .unwrap()
    };
    let mut picker = Some(create(&s));
    let view = status(&s, &mut picker).unwrap();
    assert!(!view.to_string().contains(MARKER));
    assert_eq!(view["catalog"]["models"].as_array().unwrap().len(), 256);
    let request = |params| {
        parse(
            &serde_json::to_vec(&json!({
                "method":"model.select", "request_id":"r", "params":params
            }))
            .unwrap(),
        )
        .unwrap()
    };
    let choose = |v: &serde_json::Value, index: usize| {
        request(json!({
            "expected_config_revision":v["config_revision"],"ticket":v["catalog"]["models"][index]["ticket"]
        }))
    };
    let last = choose(&view, 255);
    let bad = request(
        json!({"expected_config_revision":2, "ticket":view["catalog"]["models"][0]["ticket"], "slug":"paid"}),
    );
    let c = picker.as_mut().unwrap();
    assert_eq!(c.select(&mut s, &bad), Err(INVALID));
    let malformed = request(json!({"expected_config_revision":2,"ticket":"A".repeat(32)}));
    assert_eq!(c.select(&mut s, &malformed), Err(INVALID));
    assert!(s.index.selection.is_none());
    c.select(&mut s, &last).unwrap();
    assert_eq!(s.text_model().unwrap().slug, "future:Model-255");
    assert_eq!(c.select(&mut s, &last), Err(STALE));
    assert_eq!(c.select(&mut s, &choose(&view, 0)), Err(STALE));
    let replay = request(json!({
        "expected_config_revision":s.index.config,"ticket":view["catalog"]["models"][255]["ticket"]
    }));
    assert_eq!(c.select(&mut s, &replay), Err(STALE));
    let saved = status(&s, &mut picker).unwrap();
    assert_eq!(saved["selected"]["slug"], "future:Model-255");
    assert_eq!(
        saved["catalog"]["expires_at"],
        view["catalog"]["expires_at"]
    );
    let first = choose(&saved, 0);
    assert_eq!(create(&s).select(&mut s, &first), Err(STALE));
    picker.as_mut().unwrap().select(&mut s, &first).unwrap();
    assert_eq!(s.text_model().unwrap().slug, "future:Model-0");
    let next = choose(&status(&s, &mut picker).unwrap(), 255);
    s.refresh(|_| Ok(grant())).unwrap();
    assert_eq!(s.index.config, 4);
    assert_eq!(
        picker.as_mut().unwrap().select(&mut s, &next),
        Err(STALE)
    );
    assert!(status(&s, &mut picker).unwrap().get("catalog").is_none());
    assert!(picker.is_none());
    assert_eq!(
        Catalog::new(&s, rows.clone(), now().unwrap(), Instant::now(), i64::MAX).err(),
        Some(TIMEOUT)
    );
    drop(s);
    let mut s = p.open();
    assert_eq!(s.text_model().unwrap().slug, "future:Model-0");
    picker = Some(create(&s));
    s.disconnect(false, |_| Ok(())).unwrap();
    assert_eq!(
        status(&s, &mut picker).unwrap(),
        json!({"configured":false,"config_revision":5})
    );
    assert!(picker.is_none());
}

#[test]
fn plan_multi_model_toggle_batch_activate_and_remove_persist_across_reopen() {
    use super::super::{
        catalog::{activate, remove, status, Catalog},
        deadline, parse,
    };
    use serde_json::json;

    let p = Profile::new();
    let mut s = p.bound();
    let rows: Vec<_> = (0..4)
        .map(|i| Model {
            display_name: format!("GPT Model {i}"),
            slug: format!("gpt-model-{i}"),
        })
        .collect();
    let mut picker = Some(
        Catalog::new(
            &s,
            rows.clone(),
            now().unwrap(),
            deadline(),
            s.grant().unwrap().expires_at_ms,
        )
        .unwrap(),
    );
    let req = |method: &str, params| {
        parse(
            &serde_json::to_vec(&json!({
                "method": method, "request_id": "r", "params": params
            }))
            .unwrap(),
        )
        .unwrap()
    };
    let v0 = status(&s, &mut picker).unwrap();
    // Toggle two models on
    picker
        .as_mut()
        .unwrap()
        .toggle(
            &mut s,
            &req(
                "model.toggle",
                json!({"expected_config_revision": v0["config_revision"], "ticket": v0["catalog"]["models"][0]["ticket"]}),
            ),
        )
        .unwrap();
    let v1 = status(&s, &mut picker).unwrap();
    assert_eq!(v1["selected"]["slug"], "gpt-model-0");
    assert_eq!(v1["models"].as_array().unwrap().len(), 1);
    picker
        .as_mut()
        .unwrap()
        .toggle(
            &mut s,
            &req(
                "model.toggle",
                json!({"expected_config_revision": v1["config_revision"], "ticket": v1["catalog"]["models"][2]["ticket"]}),
            ),
        )
        .unwrap();
    let v2 = status(&s, &mut picker).unwrap();
    assert_eq!(v2["selected"]["slug"], "gpt-model-0");
    assert_eq!(v2["models"].as_array().unwrap().len(), 2);
    // Activate saved model without catalog ticket
    activate(
        &mut s,
        &mut picker,
        &req(
            "model.activate",
            json!({"expected_config_revision": v2["config_revision"], "slug": "gpt-model-2"}),
        ),
    )
    .unwrap();
    assert_eq!(s.text_model().unwrap().slug, "gpt-model-2");
    // Unassociated slug is rejected
    let rev = s.index.config;
    assert_eq!(
        activate(
            &mut s,
            &mut picker,
            &req(
                "model.activate",
                json!({"expected_config_revision": rev, "slug": "gpt-model-1"}),
            ),
        ),
        Err(STALE)
    );
    // Batch associate 3 models
    let v3 = status(&s, &mut picker).unwrap();
    let tickets: Vec<_> = [1, 2, 3]
        .into_iter()
        .map(|i| v3["catalog"]["models"][i]["ticket"].clone())
        .collect();
    picker
        .as_mut()
        .unwrap()
        .set_models(
            &mut s,
            &req(
                "model.set_models",
                json!({"expected_config_revision": v3["config_revision"], "tickets": tickets}),
            ),
        )
        .unwrap();
    assert_eq!(s.enabled_models().len(), 3);
    assert_eq!(s.text_model().unwrap().slug, "gpt-model-2");
    // Remove active model promotes first remaining
    let rev = s.index.config;
    remove(
        &mut s,
        &mut picker,
        &req(
            "model.remove",
            json!({"expected_config_revision": rev, "slug": "gpt-model-2"}),
        ),
    )
    .unwrap();
    assert_eq!(s.enabled_models().len(), 2);
    assert_eq!(s.text_model().unwrap().slug, "gpt-model-1");
    // Reopen from disk preserves all enabled models
    drop(s);
    let s = p.open();
    let slugs: Vec<_> = s.enabled_models().into_iter().map(|c| c.slug.as_str()).collect();
    assert_eq!(slugs, vec!["gpt-model-1", "gpt-model-3"]);
    assert_eq!(s.text_model().unwrap().slug, "gpt-model-1");
}

impl Drop for Profile {
    fn drop(&mut self) {
        assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
        if let Ok(files) = fs::read_dir(&self.0) {
            for item in files {
                fs::remove_file(item.unwrap().path()).unwrap();
            }
            fs::remove_dir(&self.0).unwrap();
        }
    }
}

fn grant() -> Grant {
    let t = now().unwrap();
    Grant {
        sub: format!("{MARKER}-subject"),
        client_id: format!("{MARKER}-registration"),
        nonce_hash: format!("{MARKER}-nonce"),
        access_token: format!("{MARKER}-access"),
        refresh_token: Some(format!("{MARKER}-renew")),
        scopes: ["openid", "resource.invoke", "offline_access", DIRECT]
            .map(str::to_owned)
            .to_vec(),
        received_at_ms: t,
        expires_at_ms: t + 3_600_000,
        earliest_refresh_at_ms: None,
    }
}
fn model() -> Model {
    Model {
        slug: "fixture-model".into(),
        display_name: "Fixture model".into(),
    }
}

#[test]
fn only_connect_persists_a_single_encrypted_grant_without_a_model() {
    let p = Profile::new();
    let s = p.bound();
    let owner = s.index.owner.clone();
    let host = s.index.host.clone();
    let alias = s.registration().unwrap().alias.clone();
    assert_eq!(s.vault.slots().unwrap().len(), 1);
    drop(s);
    p.no_plaintext();
    let reopened = p.open();
    assert_eq!(reopened.index.config, 2);
    assert_eq!(reopened.index.owner, owner);
    assert_eq!(reopened.index.host, host);
    assert_eq!(reopened.registration().unwrap().alias, alias);
    assert_eq!(reopened.registration().unwrap().quota, "unknown");
    assert!(reopened.index.selection.is_none());
    assert_eq!(
        reopened.index.active.as_ref().unwrap().state(),
        "authorized"
    );
    assert!(reopened.grant().unwrap().access_token == grant().access_token);
}

#[test]
fn wrong_reauthorization_and_cancel_keep_the_original_binding() {
    let p = Profile::new();
    let mut s = p.bound();
    let original = s.vault.slots().unwrap();
    let mut foreign = grant();
    foreign.sub.push_str("-other");
    assert_eq!(
        s.bind(foreign.clone(), Some(0), |_, _| panic!(
            "unexpected confirm"
        )),
        Err("ERR_PLAN_IDENTITY")
    );
    let mut changed = grant();
    changed.client_id.push_str("-other");
    assert_eq!(
        s.bind(changed, Some(0), |_, _| panic!("unexpected confirm")),
        Err("ERR_PLAN_IDENTITY")
    );
    assert_eq!(
        s.bind(foreign, None, |_, _| Err("ERR_PLAN_CANCELLED")),
        Err("ERR_PLAN_CANCELLED")
    );
    assert_eq!(s.vault.slots().unwrap(), original);
    drop(s);
    let s = p.open();
    assert_eq!(s.index.config, 2);
    assert_eq!(s.index.registrations.len(), 1);
    assert!(s.registration().unwrap().matches(&grant()));
}

#[test]
fn rotate_then_lose_permission_without_resetting_quota() {
    let p = Profile::new();
    let mut s = p.bound();
    s.choose(&model()).unwrap();
    s.restrict("limit_reached").unwrap();
    let config = s.index.config;
    let old = s.vault.slots().unwrap();
    assert_eq!(
        s.refresh(|_| Err("ERR_PLAN_TEMPORARY")).err(),
        Some("ERR_PLAN_TEMPORARY")
    );
    assert_eq!(s.vault.slots().unwrap(), old);
    s.refresh(|g| {
        let mut new = g.clone();
        new.access_token.push_str("-replacement");
        new.refresh_token.as_mut().unwrap().push_str("-replacement");
        Ok(new)
    })
    .unwrap();
    assert_eq!(s.index.active.as_ref().unwrap().generation, 2);
    assert_eq!(s.index.config, config);
    assert!(s.index.selection.is_some());
    assert!(s.vault.load_slot(&old[0]).is_err());
    drop(s);
    let mut s = p.open();
    assert!(s.grant().unwrap().access_token.ends_with("-replacement"));
    assert_eq!(
        s.refresh(|g| {
            let mut reduced = g.clone();
            reduced.scopes.retain(|scope| scope != DIRECT);
            reduced.refresh_token.as_mut().unwrap().push_str("-reduced");
            Ok(reduced)
        })
        .err(),
        Some(CONSENT)
    );
    assert_eq!(s.index.config, config + 1);
    assert_eq!(s.index.active.as_ref().unwrap().state(), "identity_only");
    assert_eq!(s.registration().unwrap().quota, "limit_reached");
    assert!(s.index.selection.is_none());
    assert_eq!(s.choose(&model()), Err(CONSENT));
    assert_eq!(s.vault.slots().unwrap().len(), 1);
}

#[test]
fn uncertain_refresh_is_fenced_durably_without_replay() {
    let p = Profile::new();
    let mut s = p.bound();
    s.choose(&model()).unwrap();
    let config = s.index.config;
    assert_eq!(s.refresh(|_| Err(REAUTH)).err(), Some(REAUTH));
    assert_eq!(s.index.config, config + 1);
    assert!(s.vault.slots().unwrap().is_empty());
    drop(s);
    let mut s = p.open();
    assert!(s.index.selection.is_none());
    assert_eq!(s.index.active.as_ref().unwrap().state(), "reauth_required");
    assert_eq!(
        s.refresh(|_| panic!("retired token replayed")).err(),
        Some(REAUTH)
    );
}

#[test]
fn missing_slot_can_be_disconnected_without_sending_anything() {
    let p = Profile::new();
    let s = p.bound();
    let active = s.index.active.as_ref().unwrap();
    s.vault
        .remove_slot(active.slot.as_deref().unwrap())
        .unwrap();
    drop(s);
    let mut s = p.open();
    assert_eq!(s.grant().err(), Some(REAUTH));
    assert!(!s.disconnect(false, |_| panic!("missing token")).unwrap());
    assert!(s.index.active.is_none());
}

#[test]
fn restart_during_refresh_does_not_reuse_the_old_slot() {
    let p = Profile::new();
    let mut s = p.bound();
    let mut pending = s.index.clone();
    let active = pending.active.as_ref().unwrap();
    pending.refreshing = Some(Refresh {
        attempt: id().unwrap(),
        binding: active.binding.clone(),
        generation: active.generation,
        config: pending.config,
    });
    s.commit(pending, false).unwrap();
    assert!(s.grant().is_err());
    drop(s);
    let s = p.open();
    assert_eq!(s.grant().err(), Some(REAUTH));
    assert_eq!(s.index.config, 3);
    assert!(s.vault.slots().unwrap().is_empty());
}

#[test]
fn disconnect_clears_credentials_even_when_remote_revoke_is_unconfirmed() {
    for confirmed in [false, true] {
        let p = Profile::new();
        let mut s = p.bound();
        s.choose(&model()).unwrap();
        let config = s.index.config;
        let mut called = false;
        let outcome = s
            .disconnect(false, |g| {
                called = true;
                assert!(g.refresh_token.is_some());
                if confirmed {
                    Ok(())
                } else {
                    Err("ERR_PLAN_TEMPORARY")
                }
            })
            .unwrap();
        assert!(called);
        assert_eq!(outcome, confirmed);
        assert_eq!(s.index.config, config + 1);
        assert!(s.vault.slots().unwrap().is_empty());
        drop(s);
        p.no_plaintext();
        let mut reopened = p.open();
        assert!(reopened.index.active.is_none());
        assert!(reopened.index.selection.is_none());
        assert!(reopened.vault.slots().unwrap().is_empty());
        assert!(reopened.index.registrations[0].matches(&grant()));
        assert!(!reopened
            .disconnect(false, |_| panic!("duplicate revoke"))
            .unwrap());
        assert_eq!(reopened.index.config, config + 1);
    }
}
