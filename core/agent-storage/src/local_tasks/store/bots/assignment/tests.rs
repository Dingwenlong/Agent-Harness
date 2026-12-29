use super::super::{nonce, seed};
use super::*;
use crate::local_tasks::store::checklist::tests::Managed;

const NOW: i64 = 1_890_000_000_000;
const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const KEY: &str = "cccccccccccccccccccccccccccccccc";

fn draft(s: &mut Store, space: &str, session: &str, goal: &str, generation: i64) -> i64 {
    let input = serde_json::from_value(json!({"space":space,"id":session,"generation":generation,
        "goal":goal,"model":"auto","kind":"","sources":[],"message":null}))
    .unwrap();
    s.write_session(input).unwrap().as_i64().unwrap()
}

fn fixture() -> (Managed, Store, Caller, Value) {
    fixture_at(false)
}

fn fixture_at(v11: bool) -> (Managed, Store, Caller, Value) {
    let path = Managed::new();
    let mut s = Store::open(&path.0, OWNER, true).unwrap();
    s.upgrade_test_v9().unwrap();
    s.upgrade_test_v10().unwrap();
    if v11 {
        s.upgrade_test_v11().unwrap();
    }
    let space = project_id(OWNER);
    let bot = seed(&mut s, &space);
    let sid = &nonce().unwrap()[..32];
    let goal = "核实库存；整理物料";
    let generation = draft(&mut s, &space, sid, goal, 0);
    let caller = s.bot_caller(Some(space), true).unwrap();
    let request = json!({"action":ACTION,"session":sid,"bot_id":bot,"generation":generation,
        "version":1,"expected":1,"goal":goal});
    (path, s, caller, request)
}

fn counts(s: &Store) -> Vec<i64> {
    [
        "assignment_origin",
        "assignment",
        "assignment_claim",
        "tasks",
        "task_runs",
        "approvals",
        "session_turns",
        "assignment_attempt",
        "personal_inference",
    ]
    .iter()
    .map(|table| {
        s.db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    })
    .collect()
}

#[test]
fn single_root_uses_original_delivery_and_exact_receipt() {
    single_root(fixture());
}

#[test]
fn ctsk11_empty_order_uses_original_delivery_and_exact_receipt() {
    single_root(fixture_at(true));
}

#[test]
fn ctsk11_legacy_empty_binding_uses_v11_order_and_refuses_learn() {
    let (path, mut s, ctx, r) = fixture();
    s.upgrade_test_v11().unwrap();
    for input in [" /LEARN ", "/learn\nnew", "/Learn 备注"] {
        let mut q = r.clone();
        q["goal"] = json!(input);
        assert_eq!(s.bot_prepare(&ctx, KEY, &q, NOW).err(), Some(INVALID));
    }
    assert!(!order::learn("/learner"));
    single_root((path, s, ctx, r));
}

fn single_root((_path, mut s, ctx, r): (Managed, Store, Caller, Value)) {
    let p = s.bot_prepare(&ctx, KEY, &r, NOW).unwrap();
    let concurrent = s.bot_prepare(&ctx, KEY, &r, NOW).unwrap();
    let competing = s
        .bot_prepare(&ctx, &nonce().unwrap()[..32], &r, NOW)
        .unwrap();
    assert_eq!(p.request_digest, concurrent.request_digest);
    let hash = p.request_digest.clone();
    assert_eq!(counts(&s), vec![0; 9]);
    let receipt = s.bot_commit(&ctx, p, &nonce().unwrap(), NOW).unwrap();
    s.workers.join().unwrap();
    assert_eq!(
        s.bot_commit(&ctx, concurrent, &nonce().unwrap(), NOW)
            .unwrap(),
        receipt
    );
    assert_eq!(s.bot_receipt(&ctx, ACTION, KEY, &hash).unwrap(), receipt);
    assert_eq!(
        s.bot_receipt(&ctx, ACTION, KEY, &nonce().unwrap()),
        Err(CONFLICT)
    );
    assert!(s
        .bot_commit(&ctx, competing, &nonce().unwrap(), NOW)
        .is_err());
    assert_eq!(counts(&s), vec![1, 1, 1, 1, 1, 1, 1, 1, 0]);
    let rows = s
        .bot_read(
            &ctx,
            &json!({"action":"assignment.list","bot_id":r["bot_id"]}),
        )
        .unwrap();
    let item = &rows["items"][0];
    assert_eq!(item["state"], "completed");
    if s.schema_version().unwrap() == 11 {
        assert!(s
            .db
            .query_row(
                "SELECT method_count=0 AND method_digest=ctsk9_sha256('[]')
            AND NOT EXISTS(SELECT 1 FROM assignment_method) AND NOT EXISTS(SELECT 1 FROM method_use)
            FROM assignment_order",
                [],
                |r| r.get::<_, bool>(0)
            )
            .unwrap());
    }
    assert_eq!(item["outcome"], "pending");
    let task = item["task_id"].as_str().unwrap();
    center::assert_local_member(&s, ctx.project(), task, r["bot_id"].as_str().unwrap());
    let detail = lifecycle::detail(&s.db, OWNER, ctx.project(), task).unwrap();
    assert!(detail.to_string().contains("核实库存"));
    assert!(reserved(&s.db, OWNER, ctx.project(), task).unwrap());
    let authority =
        crate::local_tasks::authority::ExecutionAuthority::desktop(&ctx.workspace, OWNER).unwrap();
    let ordinary = calls::Run {
        authority: &authority,
        owner: OWNER,
        space: ctx.project(),
        session: r["session"].as_str().unwrap(),
        task,
        permit: "ordinary",
        preferences: &[],
        preference_digest: "",
    };
    assert_eq!(ordinary.claim(&mut s.db, 1, &hash, NOW), Err(DENIED));
    assert_eq!(counts(&s), vec![1, 1, 1, 1, 1, 1, 1, 1, 0]);
    let other = s.bot_caller(None, true).unwrap();
    assert!(s
        .bot_read(
            &other,
            &json!({"action":"assignment.list","bot_id":r["bot_id"]})
        )
        .is_err());
}

#[test]
fn stale_input_disabled_host_and_transaction_abort_leave_no_root() {
    let (_path, mut s, ctx, r) = fixture();
    let off = s.bot_caller(ctx.space.clone(), false).unwrap();
    assert!(s.bot_prepare(&off, KEY, &r, NOW).is_err());
    let mut forged = r.clone();
    forged["run_id"] = json!(nonce().unwrap());
    assert!(s.bot_prepare(&ctx, KEY, &forged, NOW).is_err());
    let p = s.bot_prepare(&ctx, KEY, &r, NOW).unwrap();
    let hash = p.request_digest.clone();
    s.db.execute_batch(
        "CREATE TEMP TRIGGER deny_assignment BEFORE INSERT ON main.assignment_claim
        BEGIN SELECT RAISE(ABORT,'test'); END;",
    )
    .unwrap();
    assert!(s.bot_commit(&ctx, p, &nonce().unwrap(), NOW).is_err());
    s.db.execute_batch("DROP TRIGGER deny_assignment").unwrap();
    assert!(s.bot_receipt(&ctx, ACTION, KEY, &hash).unwrap().is_null());
    let p = s.bot_prepare(&ctx, KEY, &r, NOW).unwrap();
    draft(
        &mut s,
        ctx.project(),
        r["session"].as_str().unwrap(),
        "新草稿",
        r["generation"].as_i64().unwrap(),
    );
    assert_eq!(s.bot_commit(&ctx, p, &nonce().unwrap(), NOW), Err(STALE));
    assert_eq!(counts(&s), vec![0; 9]);
}

#[test]
fn pause_after_preview_blocks_original_decision() {
    let (_path, mut s, ctx, r) = fixture();
    let p = s.bot_prepare(&ctx, KEY, &r, NOW).unwrap();
    let pause=s.bot_prepare(&ctx,&nonce().unwrap()[..32],
        &json!({"action":"bot.binding.pause","bot_id":r["bot_id"],"expected":p.disclosure["member"]["binding_epoch"]}),NOW).unwrap();
    s.bot_commit(&ctx, pause, &nonce().unwrap(), NOW).unwrap();
    assert!(s.bot_commit(&ctx, p, &nonce().unwrap(), NOW).is_err());
    assert_eq!(counts(&s), vec![0; 9]);
}

#[test]
fn acceptance_requires_the_actual_step_but_not_a_new_grant() {
    let (_path, mut s, ctx, r) = fixture();
    let p = s.bot_prepare(&ctx, KEY, &r, NOW).unwrap();
    let epoch = p.disclosure["member"]["binding_epoch"].clone();
    s.bot_commit(&ctx, p, &nonce().unwrap(), NOW).unwrap();
    s.workers.join().unwrap();
    let (task, run): (String, String) =
        s.db.query_row("SELECT task_id,run_id FROM assignment", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    let space = ctx.project();
    let entry = lifecycle::detail(&s.db, OWNER, space, &task).unwrap();
    let rev = entry["revision"].as_i64().unwrap();
    let hash = entry["hash"].as_str().unwrap();
    let count = counts(&s);
    let reader = s.center_reader().unwrap();
    let page = || {
        reader
            .page(
                serde_json::from_value(json!({"source":"all","space":space,
        "mode":"all","group":"all","query":"","bots":true}))
                .unwrap(),
            )
            .unwrap()
    };
    let (before, watch) = page();
    assert_eq!(before["rows"][0]["bot"]["id"], r["bot_id"]);
    let revoke = s
        .bot_prepare(
            &ctx,
            &nonce().unwrap()[..32],
            &json!({"action":"bot.binding.revoke","bot_id":r["bot_id"],"expected":epoch}),
            NOW,
        )
        .unwrap();
    s.bot_commit(&ctx, revoke, &nonce().unwrap(), NOW).unwrap();
    assert!(watch.unwrap().check(&s.db).is_err());
    let after = page().0;
    assert_ne!(after["snapshot"], before["snapshot"]);
    assert_eq!(after["counts"], before["counts"]);
    assert!(after["rows"][0].get("bot").is_none());
    // Simulate an incomplete step receipt without disabling any guard.
    s.db.execute(
        "UPDATE task_units SET evidence=NULL WHERE execution_id=?",
        [&run],
    )
    .unwrap();
    // The original delivery remains readable, only the new decision fails.
    assert!(lifecycle::detail(&s.db, OWNER, space, &task).is_ok());
    assert_eq!(s.review(space, &task, rev, hash, true), Err(DENIED));
    assert_eq!(
        s.db.query_row("SELECT outcome FROM tasks WHERE task_id=?", [&task], |r| {
            r.get::<_, String>(0)
        })
        .unwrap(),
        "pending"
    );
    s.db.execute(
        "UPDATE task_units SET evidence=? WHERE execution_id=?",
        params![entry["evidence"].as_str(), run],
    )
    .unwrap();
    let accepted = s.review(space, &task, rev, hash, true).unwrap();
    assert_eq!(accepted["outcome"], "accepted");
    assert_eq!(s.review(space, &task, rev, hash, true).unwrap(), accepted);
    assert_eq!(counts(&s), count);
}
