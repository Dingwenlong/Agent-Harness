use super::super::checklist::tests::Managed;
use super::*;

mod maintenance;
mod models;
mod ordinary;
mod revisions;

const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "cccccccccccccccccccccccccccccccc";
const NOW: i64 = 1_890_000_000_000;

fn fixture() -> (Managed, Store, String) {
    let dir = Managed::new();
    let mut store = Store::open(&dir.0, OWNER, true).unwrap();
    store.upgrade_test_v9().unwrap();
    store.upgrade_test_v10().unwrap();
    bind(&mut store);
    (dir, store, project_id(OWNER))
}

fn bind(s: &mut Store) {
    if s.authority.is_none() {
        s.bind_authority(ExecutionAuthority::desktop(&digest(&"bot-fixture"), &s.owner).unwrap());
    }
}

fn call_at(s: &mut Store, space: Option<&str>, r: Value, now: i64) -> Value {
    let ctx = s.bot_caller(space.map(str::to_owned), true).unwrap();
    let key = nonce().unwrap()[..32].to_owned();
    let intent = s
        .bot_prepare(&ctx, &key, &r, now)
        .unwrap_or_else(|e| panic!("prepare {}: {e}", r["action"]));
    s.bot_commit(&ctx, intent, &nonce().unwrap(), now)
        .unwrap_or_else(|e| panic!("commit {}: {e}", r["action"]))
}

pub(in crate::local_tasks::store) fn call(s: &mut Store, space: Option<&str>, r: Value) -> Value {
    call_at(s, space, r, NOW)
}

fn create(s: &mut Store) -> String {
    call(s, None, json!({"action":"bot.create","label":"清单助理"}))["bot_id"]
        .as_str()
        .unwrap()
        .into()
}

fn draft(s: &mut Store, bot: &str, base: i64) -> String {
    call(s,None,json!({"action":"bot.revision.save","bot_id":bot,"expected":0,"base_version":base,
        "role":"整理清单","instructions":"保留顺序。","deliverable":"清单","requirements":["不添加项目"]}))
        ["target_id"].as_str().unwrap().into()
}

fn trial_request(bot: &str, draft: &str, expected: i64) -> Value {
    json!({"action":"bot.trial","bot_id":bot,"draft_id":draft,"draft_rev":1,"expected":expected,"sample":"核对库存；整理物料；核对库存"})
}

pub(in crate::local_tasks::store) fn publish(
    s: &mut Store,
    space: &str,
    bot: &str,
    head: i64,
    epoch: i64,
) -> String {
    let draft = draft(s, bot, head);
    let trial = call(s, Some(space), trial_request(bot, &draft, epoch))["target_id"]
        .as_str()
        .unwrap()
        .to_owned();
    call(
        s,
        None,
        json!({"action":"bot.revision.publish","bot_id":bot,"space":space,"trial_id":trial,"expected":head}),
    );
    trial
}

pub(in crate::local_tasks::store) fn enable(
    bot: &str,
    trial: &str,
    version: i64,
    expected: i64,
) -> Value {
    json!({"action":"bot.binding.enable","bot_id":bot,"trial_id":trial,"version":version,"expected":expected})
}

pub(in crate::local_tasks::store) fn seed(s: &mut Store, space: &str) -> String {
    bind(s);
    let bot = create(s);
    let trial = publish(s, space, &bot, 0, 0);
    let r = call(s, Some(space), enable(&bot, &trial, 1, 0));
    assert_eq!(r["binding"]["status"], "verified");
    bot
}

#[test]
fn ctsk11_legacy_trial_is_history_not_a_new_binding() {
    let (_dir, mut s, space) = fixture();
    let bot = create(&mut s);
    let old = publish(&mut s, &space, &bot, 0, 0);
    let ctx = s.bot_caller(Some(space.clone()), true).unwrap();
    let request = enable(&bot, &old, 1, 0);
    let key = nonce().unwrap()[..32].to_owned();
    let get = json!({"action":"bot.binding.get", "bot_id":bot});
    let preview = json!({"action":"bot.binding.preview","bot_id":bot,"version":1,"trial_id":old});
    assert_eq!(
        s.bot_read(&ctx, &get).unwrap()["trials"][0]["current"],
        true
    );
    assert!(s.bot_read(&ctx, &preview).is_ok());
    s.bot_prepare(&ctx, &key, &request, NOW).unwrap();

    s.upgrade_test_v11().unwrap();
    let ctx = s.bot_caller(Some(space.clone()), true).unwrap();
    let info = s.bot_read(&ctx, &get).unwrap();
    assert_eq!(info["trials"][0]["verdict"], "verified");
    assert_eq!(info["trials"][0]["current"], false);
    assert_eq!(s.bot_read(&ctx, &preview), Err(STALE));
    assert_eq!(s.bot_prepare(&ctx, &key, &request, NOW).err(), Some(STALE));

    let draft = info["trials"][0]["draft_id"].as_str().unwrap();
    let new = call(&mut s, Some(&space), trial_request(&bot, draft, 0));
    let request = enable(&bot, new["target_id"].as_str().unwrap(), 1, 0);
    s.bot_prepare(&ctx, &key, &request, NOW).unwrap();
}

#[test]
fn native_trial_and_two_fresh_reads_no_formal_effect() {
    let (_dir, mut s, space) = fixture();
    let bot = seed(&mut s, &space);
    let live = live_config(&s.db, OWNER, &space, &bot).unwrap();
    assert_eq!(live["version"], 1);
    assert_eq!(live["config"]["route"]["channel"], "local");
    assert_eq!(live["config"]["actions"], json!(["checklist"]));
    let ctx = s.bot_caller(Some(space.clone()), true).unwrap();
    let info = s
        .bot_read(&ctx, &json!({"action":"bot.binding.get","bot_id":bot}))
        .unwrap();
    assert_eq!(info["binding"]["stage"], 2);
    assert_eq!(info["trials"][0]["verdict"], "verified");
    assert_ne!(
        info["trials"][0]["positive_digest"],
        info["trials"][0]["denied_digest"]
    );
    assert!(!info.to_string().contains("核对库存"));
    let checks:bool=s.db.query_row("SELECT (SELECT count(DISTINCT read_id) FROM bot_activation)=2
      AND (SELECT count(*) FROM bot_operation)=5 AND NOT EXISTS (SELECT 1 FROM tasks)
      AND NOT EXISTS (SELECT 1 FROM personal_inference) AND NOT EXISTS (SELECT 1 FROM session_turns)
      AND NOT EXISTS (SELECT 1 FROM assignment) AND NOT EXISTS (SELECT 1 FROM pragma_foreign_key_check)",
      [],|r|r.get(0)).unwrap();
    assert!(checks);
}

#[test]
fn original_receipt_and_stale_decision_are_distinct() {
    let (_dir, mut s, space) = fixture();
    let ctx = s.bot_caller(None, true).unwrap();
    let request = json!({"action":"bot.create","label":"重复昵称"});
    let intent = s.bot_prepare(&ctx, OTHER, &request, NOW).unwrap();
    let hash = intent.request_digest.clone();
    let twin = s.bot_prepare(&ctx, OTHER, &request, NOW).unwrap();
    let decision = nonce().unwrap();
    let first = s.bot_commit(&ctx, intent, &decision, NOW).unwrap();
    assert_eq!(s.bot_commit(&ctx, twin, &decision, NOW).unwrap(), first);
    let off = s.bot_caller(None, false).unwrap();
    assert_eq!(
        s.bot_receipt(&off, "bot.create", OTHER, &hash).unwrap(),
        first
    );
    assert_eq!(
        s.bot_receipt(&off, "bot.create", OTHER, &decision),
        Err(CONFLICT)
    );
    assert!(s.bot_prepare(&off, OTHER, &request, NOW).is_err());
    let project = s.bot_caller(Some(space), true).unwrap();
    assert!(s.bot_receipt(&project, "bot.create", OTHER, &hash).is_err());
    let key = &nonce().unwrap()[..32];
    let op = s.bot_prepare(&ctx, key, &request, NOW).unwrap();
    assert_eq!(s.bot_commit(&ctx, op, &decision, NOW), Err(CONFLICT));
    let expired = s.bot_prepare(&ctx, key, &request, NOW).unwrap();
    assert_eq!(
        s.bot_commit(&ctx, expired, &nonce().unwrap(), NOW + 120000),
        Err(STALE)
    );
    let mut forged = s.bot_prepare(&ctx, key, &request, NOW).unwrap();
    forged.disclosure["request"]["label"] = json!("其他名称");
    assert_eq!(
        s.bot_commit(&ctx, forged, &nonce().unwrap(), NOW),
        Err(STALE)
    );
    let old = s.bot_prepare(&ctx, key, &request, NOW).unwrap();
    s.bind_authority(ExecutionAuthority::desktop(&ctx.workspace, OWNER).unwrap());
    assert_eq!(s.bot_commit(&ctx, old, &nonce().unwrap(), NOW), Err(STALE));
    assert_eq!(
        s.bot_read(&ctx, &json!({"action":"bot.list"})).unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn project_scope_rehearses_own_version_and_rejects_superseded_trial() {
    let (_dir, mut s, space) = fixture();
    s.create_space(OTHER, "B").unwrap();
    let bot = create(&mut s);
    let id = draft(&mut s, &bot, 0);
    let trial = call(&mut s, Some(&space), trial_request(&bot, &id, 0))["target_id"].clone();
    let ctx = s.bot_caller(None, true).unwrap();
    let submit = json!({"action":"bot.revision.publish","space":space,"bot_id":bot,"trial_id":trial,"expected":0});
    let old = s.bot_prepare(&ctx, OTHER, &submit, NOW).unwrap();
    let next = json!({"action":"bot.revision.save","bot_id":bot,"draft_id":id,"base_version":0,
        "expected":1,"role":"清单","instructions":"一行一项","deliverable":"结果","requirements":["核对"]});
    call(&mut s, None, next.clone());
    assert_eq!(s.bot_commit(&ctx, old, &nonce().unwrap(), NOW), Err(STALE));
    let mut r = trial_request(&bot, &id, 0);
    r["draft_rev"] = json!(2);
    let tr = call(&mut s, Some(&space), r.clone())["target_id"].clone();
    let mut valid = submit;
    valid["trial_id"] = tr.clone();
    call(&mut s, None, valid);
    let mut published = next;
    published["expected"] = json!(2);
    published["base_version"] = json!(1);
    assert!(s.bot_prepare(&ctx, OTHER, &published, NOW).is_err());
    let b = s.bot_caller(Some(OTHER.into()), true).unwrap();
    assert_eq!(
        s.bot_read(&b, &json!({"action":"bot.binding.list"}))
            .unwrap()["items"],
        json!([])
    );
    assert!(s
        .bot_read(&b, &json!({"action":"bot.binding.get","bot_id":bot}))
        .is_err());
    assert!(s.bot_read(&b, &json!({"action":"bot.list"})).is_err());
    assert!(s
        .bot_prepare(&b, OTHER, &enable(&bot, tr.as_str().unwrap(), 1, 0), NOW)
        .is_err());
    r["route"] = json!({"channel":"model"});
    assert!(s.bot_prepare(&b, OTHER, &r, NOW).is_err());
    r.as_object_mut().unwrap().remove("route");
    let tr2 = call(&mut s, Some(OTHER), r)["target_id"].clone();
    call(
        &mut s,
        Some(OTHER),
        enable(&bot, tr2.as_str().unwrap(), 1, 0),
    );
    assert!(live_config(&s.db, OWNER, OTHER, &bot).is_ok());
    assert!(live_config(&s.db, OWNER, &space, &bot).is_err());
}

#[test]
fn maintenance_layers_and_resumption_never_restore_revoked_grants() {
    let (_dir, mut s, space) = fixture();
    let bot = seed(&mut s, &space);
    let off = s.bot_caller(None, false).unwrap();
    let local = s.bot_caller(Some(space.clone()), false).unwrap();
    let op = |action: &str, epoch: i64| json!({"action":action,"bot_id":bot,"expected":epoch});
    for i in [1, 3] {
        let global = s
            .bot_prepare(
                &off,
                &nonce().unwrap()[..32],
                &op("bot.pause", i),
                NOW + 5000,
            )
            .unwrap();
        s.bot_commit(&off, global, &nonce().unwrap(), NOW + 5000)
            .unwrap();
        let pause = s
            .bot_prepare(
                &local,
                &nonce().unwrap()[..32],
                &op("bot.binding.pause", i),
                NOW + 5000,
            )
            .unwrap();
        s.bot_commit(&local, pause, &nonce().unwrap(), NOW + 5000)
            .unwrap();
        assert!(s
            .bot_prepare(&off, OTHER, &op("bot.resume", i + 1), NOW)
            .is_err());
        let mut steps = [
            (None, "bot.resume"),
            (Some(space.as_str()), "bot.binding.resume"),
        ];
        if i == 3 {
            steps.reverse()
        }
        for (target, action) in steps {
            assert!(live_config(&s.db, OWNER, &space, &bot).is_err());
            call_at(&mut s, target, op(action, i + 1), NOW + 5000);
        }
        assert!(live_config(&s.db, OWNER, &space, &bot).is_ok());
    }
    let revoke = s
        .bot_prepare(&local, OTHER, &op("bot.binding.revoke", 5), NOW + 5000)
        .unwrap();
    s.bot_commit(&local, revoke, &nonce().unwrap(), NOW + 5000)
        .unwrap();
    call_at(&mut s, None, op("bot.archive", 5), NOW + 5000);
    call_at(&mut s, None, op("bot.restore", 6), NOW + 5000);
    assert!(live_config(&s.db, OWNER, &space, &bot).is_err());
    assert_eq!(
        queries::binding(&s.db, OWNER, &space, &bot).unwrap()["status"],
        "revoked"
    );
}

// Stop after the durable acceptance, optionally after read #1. This deliberately
// never calls the new-version completion path; there is no such switch in release.
fn interrupted(s: &mut Store, ctx: &Caller, r: &Value, stage_one: bool) -> i64 {
    let key = &nonce().unwrap()[..32];
    let issued = s.bot_prepare(ctx, key, r, NOW + 5000).unwrap();
    let _resources = gateway::prefetch(&s.db, OWNER, ctx.project()).unwrap();
    let tx =
        s.db.transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
    let p = identity::plan(&tx, OWNER, ctx, key, r, NOW + 5000).unwrap();
    let op = record_operation(
        &tx,
        OWNER,
        ctx,
        &issued.action,
        key,
        &issued.request_digest,
        &p.bot,
        &p.target,
        p.expected,
        &nonce().unwrap(),
        NOW + 5000,
    )
    .unwrap();
    let rev = identity::apply(&tx, OWNER, ctx, &p, NOW + 5000, &op, s.executors)
        .unwrap()
        .unwrap();
    tx.commit().unwrap();
    if stage_one {
        s.db.execute("INSERT INTO bot_activation SELECT a.owner_id,a.space_id,a.bot_id,a.change_rev,1,a.previous_rev,a.checked_ms,?,
             v.config_digest,'applied_unverified' FROM bot_activation a JOIN bot_binding_revision v
             ON a.owner_id=v.owner_id AND a.space_id=v.space_id AND a.bot_id=v.bot_id AND a.change_rev=v.binding_rev
             WHERE a.owner_id=? AND a.space_id=? AND a.bot_id=? AND a.change_rev=? AND a.stage=0",
             params![&nonce().unwrap()[..32],OWNER,ctx.project(),p.bot,rev]).unwrap();
    }
    rev
}

#[test]
fn interrupted_upgrade_rechecks_predecessor_and_cannot_undo_revocation() {
    let (_dir, mut s, space) = fixture();
    let bot = seed(&mut s, &space);
    let ctx = s.bot_caller(Some(space.clone()), true).unwrap();
    let trial = publish(&mut s, &space, &bot, 1, 1);
    let change = interrupted(&mut s, &ctx, &enable(&bot, &trial, 2, 1), true);
    let get = json!({"action":"bot.binding.get","bot_id":bot});
    let row = s.bot_read(&ctx, &get).unwrap();
    assert_eq!(row["binding"]["status"], "applied_unverified");
    assert_eq!(s.bot_read(&ctx, &get).unwrap(), row);
    assert!(live_config(&s.db, OWNER, &space, &bot).is_err());
    assert_eq!(change, 2);
    s.bind_authority(ExecutionAuthority::desktop(&ctx.workspace, OWNER).unwrap());
    s.bot_recover_bindings(true, NOW + 10000).unwrap();
    s.bot_recover_bindings(true, NOW + 11000).unwrap();
    let restored = queries::binding(&s.db, OWNER, &space, &bot).unwrap();
    assert_eq!(restored["version"], 1);
    assert_eq!(restored["stage"], 4);
    assert_eq!(restored["change_rev"], 2);
    assert_eq!(restored["grant_epoch"], 2);
    assert_eq!(
        live_config(&s.db, OWNER, &space, &bot).unwrap()["version"],
        1
    );
    let trial = publish(&mut s, &space, &bot, 2, 2);
    let change = interrupted(&mut s, &ctx, &enable(&bot, &trial, 3, 2), false);
    call_at(
        &mut s,
        Some(&space),
        json!({"action":"bot.binding.revoke","bot_id":bot,"expected":3}),
        NOW + 15000,
    );
    assert_eq!(
        s.bot_recover_binding(&ctx, &bot, change, NOW + 20000),
        Err(STALE)
    );
    assert_eq!(
        s.bot_read(&ctx, &get).unwrap()["binding"]["status"],
        "revoked"
    );
}

#[test]
fn interrupted_first_enable_and_expired_predecessor_clear_the_pointer() {
    let (_dir, mut s, space) = fixture();
    let bot = create(&mut s);
    let ctx = s.bot_caller(Some(space.clone()), true).unwrap();
    let trial = publish(&mut s, &space, &bot, 0, 0);
    let change = interrupted(&mut s, &ctx, &enable(&bot, &trial, 1, 0), false);
    let failed = s
        .bot_recover_binding(&ctx, &bot, change, NOW + 10000)
        .unwrap();
    assert_eq!(failed["status"], "failed");
    assert!(failed["binding_rev"].is_null());
    let second = seed(&mut s, &space);
    let trial = publish(&mut s, &space, &second, 1, 1);
    let change = interrupted(&mut s, &ctx, &enable(&second, &trial, 2, 1), true);
    let failed = s
        .bot_recover_binding(&ctx, &second, change, NOW + trial::TRIAL_MS)
        .unwrap();
    assert_eq!(failed["stage"], 3);
    assert_eq!(failed["status"], "failed");
    assert!(failed["binding_rev"].is_null());
}

#[test]
fn startup_isolates_a_rejected_binding_but_propagates_storage_failure() {
    let (_dir, mut s, home) = fixture();
    s.create_space(OTHER, "B").unwrap();
    let blocked = seed(&mut s, OTHER);
    let healthy = seed(&mut s, &home);
    for (space, bot) in [(OTHER, &blocked), (home.as_str(), &healthy)] {
        let ctx = s.bot_caller(Some(space.into()), true).unwrap();
        let trial = publish(&mut s, space, bot, 1, 1);
        interrupted(&mut s, &ctx, &enable(bot, &trial, 2, 1), true);
    }
    // A clock behind a persisted verification also leaves its pointer fenced.
    s.bot_recover_bindings(true, NOW - 86_400_000).unwrap();
    assert!(live_config(&s.db, OWNER, OTHER, &blocked).is_err());
    assert!(live_config(&s.db, OWNER, &home, &healthy).is_err());

    s.db.execute_batch(&format!(
        "CREATE TEMP TRIGGER refuse_one_readback BEFORE INSERT ON main.bot_activation
         WHEN NEW.space_id='{OTHER}' BEGIN SELECT RAISE(ABORT,'stale readback'); END;"
    ))
    .unwrap();
    s.bot_recover_bindings(true, NOW + 10000).unwrap();
    let state = queries::binding(&s.db, OWNER, OTHER, &blocked).unwrap();
    assert_eq!(state["status"], "applied_unverified");
    assert_eq!(state["stage"], 1);
    assert!(live_config(&s.db, OWNER, OTHER, &blocked).is_err());
    assert_eq!(
        live_config(&s.db, OWNER, &home, &healthy).unwrap()["version"],
        1
    );
    let restricted = s.bot_caller(Some(OTHER.into()), false).unwrap();
    let (key,hash):(String,String) = s.db.query_row(
        "SELECT o.op_key,o.request_digest FROM bot_operation o JOIN bot_binding_revision v
           ON v.op_ref=o.op_ref WHERE v.owner_id=? AND v.space_id=? AND v.bot_id=? AND v.binding_rev=2",
        [OWNER,OTHER,&blocked], |r|Ok((r.get(0)?,r.get(1)?))
    ).unwrap();
    assert_eq!(
        s.bot_receipt(&restricted, "bot.binding.enable", &key, &hash)
            .unwrap()["status"],
        "accepted"
    );
    let read = s
        .bot_read(&restricted, &json!({"action":"bot.binding.list"}))
        .unwrap();
    assert_eq!(read["items"][0]["available"], false);
    assert!(read.get("skills").is_none());

    s.db.execute_batch("DROP TRIGGER temp.refuse_one_readback; PRAGMA query_only=ON;")
        .unwrap();
    assert_eq!(s.bot_recover_bindings(true, NOW + 11000), Err(UNAVAILABLE));
    assert!(live_config(&s.db, OWNER, OTHER, &blocked).is_err());
    s.db.execute_batch("PRAGMA query_only=OFF").unwrap();
    s.bot_recover_bindings(true, NOW + 12000).unwrap();
    assert_eq!(
        live_config(&s.db, OWNER, OTHER, &blocked).unwrap()["version"],
        1
    );
}

#[test]
fn startup_with_switch_off_can_only_disable_and_requires_original_registration() {
    let (_dir, mut s, space) = fixture();
    let bot = seed(&mut s, &space);
    let ctx = s.bot_caller(Some(space.clone()), true).unwrap();
    let trial = publish(&mut s, &space, &bot, 1, 1);
    interrupted(&mut s, &ctx, &enable(&bot, &trial, 2, 1), false);
    s.bind_authority(ExecutionAuthority::desktop(&digest(&"different-workspace"), OWNER).unwrap());
    s.bot_recover_bindings(true, NOW + 10000).unwrap();
    assert_eq!(
        queries::binding(&s.db, OWNER, &space, &bot).unwrap()["status"],
        "pending"
    );
    s.bind_authority(ExecutionAuthority::desktop(&ctx.workspace, OWNER).unwrap());
    s.bot_recover_bindings(false, NOW + 12000).unwrap();
    s.bot_recover_bindings(true, NOW + 14000).unwrap();
    let b = queries::binding(&s.db, OWNER, &space, &bot).unwrap();
    assert_eq!(b["status"], "failed");
    assert!(b["binding_rev"].is_null());
    assert!(live_config(&s.db, OWNER, &space, &bot).is_err());
}
