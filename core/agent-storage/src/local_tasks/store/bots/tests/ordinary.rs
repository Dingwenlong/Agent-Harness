//! BOT-11 and BOT-13 exercise the same local submission and permission paths as
//! ordinary work, with no fixture-only writes to the member or dispatch tables.
use super::*;
use crate::studio::Studio;

fn assert_idle(s: &Store, members: i64, tasks: i64) {
    let idle: bool =
        s.db.query_row(
            "SELECT (SELECT count(*) FROM bot_profile)=?1
         AND (SELECT count(*) FROM bot_binding WHERE status='verified')=?1
         AND (SELECT count(*) FROM bot_operation)=5*?1
         AND (SELECT count(*) FROM tasks)=?2
         AND (SELECT count(*) FROM task_runs)=?2
         AND NOT EXISTS (SELECT 1 FROM assignment_origin)
         AND NOT EXISTS (SELECT 1 FROM assignment)
         AND NOT EXISTS (SELECT 1 FROM assignment_claim)
         AND NOT EXISTS (SELECT 1 FROM assignment_attempt)
         AND NOT EXISTS (SELECT 1 FROM personal_inference)",
            params![members, tasks],
            |r| r.get(0),
        )
        .unwrap();
    assert!(idle);
    assert!(s.workers.observations().is_empty());
}

#[test]
fn bot_assignment_zero_and_one_hundred_idle_members_leave_ordinary_delivery_unassigned() {
    for members in [0, 100] {
        let (path, mut s, space) = fixture();
        for _ in 0..members {
            seed(&mut s, &space);
        }
        assert_idle(&s, members, 0);
        let caller = s.authority.clone().unwrap();
        let request = s
            .prepare_checklist(
                &caller,
                &space,
                None,
                "确认库存；准备备货；确认库存",
                &nonce().unwrap()[..32],
                &nonce().unwrap()[..32],
            )
            .unwrap();
        let (receipt, lease) = s.submit_checklist(&caller, &request, || Ok(())).unwrap();
        let id = receipt["task_id"].as_str().unwrap();
        s.checklist_advance(&space, id, &lease.unwrap()).unwrap();
        s.checklist_drain().unwrap();
        let task = s.detail(&space, id).unwrap();
        assert_eq!(task["state"], "completed");
        assert_eq!(task["spent"], 1);
        let accepted = s
            .review(
                &space,
                id,
                task["revision"].as_i64().unwrap(),
                task["hash"].as_str().unwrap(),
                true,
            )
            .unwrap();
        assert_eq!(accepted["outcome"], "accepted");
        assert_idle(&s, members, 1);

        let db = path
            .0
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("studio.sqlite3");
        assert!(!db.exists());
        drop(Studio::open(&db, vec![]).unwrap());
        let mut board = |mut op: Value| {
            op["space"] = json!(space);
            op["board"] = json!(1);
            op["revision"] = json!(1);
            s.projections(op).unwrap()
        };
        let empty = board(json!({"action":"sync","exists":true,"writable":true}));
        let root = json!({"kind":"task","id":id});
        let attached = board(
            json!({"action":"attach","layout":empty["layout"],"ref":root,
            "key":&nonce().unwrap()[..32],"x":48,"y":640}),
        );
        assert_eq!(attached["cards"][0]["ref"], root);
        assert_eq!(attached["cards"][0]["revision"], accepted["revision"]);
        let removed = board(json!({"action":"remove","layout":attached["layout"],
            "node":attached["cards"][0]["node"],"key":&nonce().unwrap()[..32]}));
        assert_eq!(removed["cards"], json!([]));
        let after = s.detail(&space, id).unwrap();
        for field in ["id", "space", "revision", "hash", "outcome", "spent"] {
            assert_eq!(after[field], accepted[field]);
        }
        assert_idle(&s, members, 1);
    }
}

#[test]
fn bot_authority_project_pause_is_local_but_member_pause_covers_both_and_invalidates_intents() {
    let (_dir, mut s, space) = fixture();
    s.create_space(OTHER, "B").unwrap();
    let bot = create(&mut s);
    let draft_id = draft(&mut s, &bot, 0);
    for project in [space.as_str(), OTHER] {
        let trial = call(&mut s, Some(project), trial_request(&bot, &draft_id, 0));
        let id = trial["target_id"].as_str().unwrap();
        if project == space {
            call(
                &mut s,
                None,
                json!({"action":"bot.revision.publish","bot_id":bot,"space":space,
                "trial_id":id,"expected":0}),
            );
        }
        call(&mut s, Some(project), enable(&bot, id, 1, 0));
    }
    let ctx = s.bot_caller(Some(space.clone()), true).unwrap();
    let op = |action: &str, epoch: i64| json!({"action":action,"bot_id":bot,"expected":epoch});
    let check = |s: &Store, a: bool, b: bool| {
        assert_eq!(live_config(&s.db, OWNER, &space, &bot).is_ok(), a);
        assert_eq!(live_config(&s.db, OWNER, OTHER, &bot).is_ok(), b);
    };

    let sid = &nonce().unwrap()[..32];
    let goal = "盘点仓库；核对订单";
    let generation = s
        .write_session(
            serde_json::from_value(json!({
        "space":space,"id":sid,"generation":0,"goal":goal,"model":"auto",
        "kind":"","sources":[],"message":null}))
            .unwrap(),
        )
        .unwrap();
    let request = json!({"action":"assignment.request","bot_id":bot,"session":sid,
        "generation":generation,"version":1,"expected":1,"goal":goal});
    let old = |s: &Store| {
        s.bot_prepare(&ctx, &nonce().unwrap()[..32], &request, NOW)
            .unwrap()
    };

    for epoch in [1, 3] {
        check(&s, true, true);
        let decision = old(&s);
        call(&mut s, Some(&space), op("bot.binding.pause", epoch));
        check(&s, false, true);
        call(&mut s, None, op("bot.pause", epoch));
        check(&s, false, false);
        if epoch == 1 {
            call(&mut s, Some(&space), op("bot.binding.resume", epoch + 1));
            check(&s, false, false);
            call(&mut s, None, op("bot.resume", epoch + 1));
        } else {
            call(&mut s, None, op("bot.resume", epoch + 1));
            check(&s, false, true);
            call(&mut s, Some(&space), op("bot.binding.resume", epoch + 1));
        }
        check(&s, true, true);
        // The visible flags match again. The original control epochs do not.
        assert_eq!(
            s.bot_commit(&ctx, decision, &nonce().unwrap(), NOW),
            Err(STALE)
        );
    }
    let decision = old(&s);
    call(&mut s, Some(&space), op("bot.binding.pause", 5));
    call(&mut s, None, op("bot.pause", 5));
    call(&mut s, Some(&space), op("bot.binding.revoke", 6));
    call(&mut s, None, op("bot.resume", 6));
    check(&s, false, true);
    assert!(s
        .bot_prepare(&ctx, OTHER, &op("bot.binding.resume", 7), NOW)
        .is_err());
    assert_eq!(
        s.bot_commit(&ctx, decision, &nonce().unwrap(), NOW),
        Err(DENIED)
    );
    assert!(s
        .db
        .query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM tasks)
        AND NOT EXISTS(SELECT 1 FROM assignment)
        AND NOT EXISTS(SELECT 1 FROM bot_operation WHERE action='assignment.request')",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
}
