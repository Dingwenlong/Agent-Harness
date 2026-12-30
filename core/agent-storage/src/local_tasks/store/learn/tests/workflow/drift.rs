//! Re-evaluate the same pinned version when review_live changes without a
//! corresponding human quality decision.
use super::*;

fn add_session(db: &mut Store, skill: &Value) -> String {
    let space = project_id(OWNER);
    let sid = format!("{:032x}", 201);
    db.write_session(
        serde_json::from_value(json!({"space":space,"id":sid,"generation":0,
        "goal":"","model":"auto","kind":"","sources":[],"message":null}))
        .unwrap(),
    )
    .unwrap();
    db.learning(&space, &sid, "learn", cmd("load", skill))
        .unwrap();
    sid
}
fn archive(db: &mut Store, sid: &str, hidden: bool) {
    let space = project_id(OWNER);
    // A normal head read deliberately rejects archived sessions.
    let generation = db
        .db
        .query_row(
            "SELECT generation FROM visible_sessions
        WHERE owner_id=? AND space_id=? AND session_id=? AND archived<>?",
            params![OWNER, space, sid, hidden],
            |r| r.get(0),
        )
        .unwrap();
    db.archive(&space, sid, generation, hidden).unwrap();
}
fn quality(db: &Store) -> (String, i64) {
    db.db
        .query_row(
            "SELECT quality_state,quality_revision FROM skills WHERE state='active'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}
fn blocked(db: &mut Store, c: &bots::Caller, skill: &Value) {
    let rows = list(db, c);
    assert_eq!(rows[0]["failures"], 3);
    assert_eq!(rows[0]["state"], "quarantined");
    assert_eq!(rows[0]["gate"], "blocked");
    assert!(selected(db).unwrap().is_none());
    assert!(call(db, cmd("method", skill)).is_err());
    assert_eq!(
        call(db, json!({"op":"search","query":""})).unwrap()["items"],
        json!([])
    );
    let bot =
        bots::call(db, None, json!({"action":"bot.create","label":"隔离验证"}))["bot_id"].clone();
    let grant = json!({"action":"learning.propose","domain":"project","expected":0,"kind":"method",
        "method":{"kind":"skill","id":skill["slug"],"version":skill["version"],"digest":skill["digest"]},"usage":"shared","recipient":bot});
    assert!(prepare(db, c, &grant).is_err());
}
fn no_bot(db: &Store) {
    assert_eq!(
        db.db
            .query_row("SELECT count(*) FROM bot_active_skill", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}
fn success_pair(db: &mut Store) {
    local(db, 3, true);
    local_goal(db, 4, true, "重复；重复；另项");
}

#[test]
fn workflow_confirmation_never_relaxes_during_archive_and_restore_tightens() {
    let (_p, mut db, c, skill, live) = fixture();
    success_pair(&mut db);
    let sid = add_session(&mut db, &skill);
    let a = local_in_session(&mut db, 11, false, "检查；签字", &sid);
    let b = local_in_session(&mut db, 12, false, "核对；送审", &sid);
    let third = local(&mut db, 13, false);
    for t in [&a, &b] {
        submit(&mut db, &c, proposal(t, "failure"));
    }
    archive(&mut db, &sid, true);
    let pending = prepare(&db, &c, &proposal(&third, "failure")).unwrap();
    assert_eq!(pending.disclosure["proof"]["after"], "downranked");
    submit(&mut db, &c, proposal(&third, "failure"));
    assert_eq!(quality(&db), ("downranked".into(), 3));
    let stale = prepare(&db, &c, &withdraw(&third)).unwrap();
    live.store(false, Ordering::Release);
    archive(&mut db, &sid, false);
    no_bot(&db);
    live.store(true, Ordering::Release);
    assert_eq!(quality(&db), ("quarantined".into(), 4));
    assert_eq!(
        db.learning_commit(&c, stale, &nonce().unwrap(), now(&db)),
        Err(STALE)
    );
    blocked(&mut db, &c, &skill);
    assert_eq!(list(&db, &c)[0]["scenarios"], 2);
    submit(&mut db, &c, withdraw(&third));
    assert_eq!(quality(&db).0, "downranked");
    submit(&mut db, &c, withdraw(&a));
    assert_eq!(quality(&db).0, "active");
}

#[test]
fn workflow_restoring_after_explicit_withdrawal_reinstates_downrank() {
    let (_p, mut db, c, skill, _live) = fixture();
    let sid = add_session(&mut db, &skill);
    let a = local_in_session(&mut db, 11, false, "检查；签字", &sid);
    let b = local_in_session(&mut db, 12, false, "核对；送审", &sid);
    let third = local(&mut db, 13, false);
    for t in [&a, &b, &third] {
        submit(&mut db, &c, proposal(t, "failure"));
    }
    archive(&mut db, &sid, true);
    submit(&mut db, &c, withdraw(&third));
    assert_eq!(quality(&db).0, "active");
    archive(&mut db, &sid, false);
    assert_eq!(quality(&db), ("downranked".into(), 5));
    assert_eq!(list(&db, &c)[0]["failures"], 2);
    assert!(selected(&db).unwrap().is_some());
    submit(&mut db, &c, withdraw(&a));
    assert_eq!(quality(&db).0, "active");
}

#[test]
fn workflow_success_retraction_or_archive_no_longer_hides_three_failures() {
    for hide in [false, true] {
        let (_p, mut db, c, skill, _live) = fixture();
        success_pair(&mut db);
        let sid = add_session(&mut db, &skill);
        let failures = (11..14)
            .map(|i| local(&mut db, i, false))
            .collect::<Vec<_>>();
        let success = local_in_session(&mut db, 14, true, "完成；检查", &sid);
        for t in &failures {
            submit(&mut db, &c, proposal(t, "failure"));
        }
        assert_eq!(quality(&db).0, "active");
        assert_eq!(list(&db, &c)[0]["gate"], "eligible");
        if hide {
            archive(&mut db, &sid, true);
        } else {
            let space = project_id(OWNER);
            let row = db.detail(&space, &success).unwrap();
            let a = &row["artifacts"][0];
            let op = json!({"space":space,"action":"withdraw","artifact":a["artifact"],"version":a["version"],"hash":a["hash"],"decision":a["decision"]});
            db.outcomes(op.clone()).unwrap();
            db.outcomes(op).unwrap();
        }
        assert_eq!(quality(&db), ("quarantined".into(), 4));
        no_bot(&db);
        if !hide {
            // Simulate a pre-fix store with three live failures but an
            // incorrectly active cache. Reads must not grant or repair it.
            db.db
                .execute(
                    "UPDATE skills SET quality_state='active',quality_revision=quality_revision+1
                WHERE state='active'",
                    [],
                )
                .unwrap();
            assert_eq!(quality(&db), ("active".into(), 5));
        }
        blocked(&mut db, &c, &skill);
        if !hide {
            assert_eq!(quality(&db), ("active".into(), 5));
            db.resume_verified_desktop().unwrap();
            db.resume_verified_desktop().unwrap();
            assert_eq!(quality(&db), ("quarantined".into(), 6));
            no_bot(&db);
        }
        if hide {
            archive(&mut db, &sid, false);
            assert_eq!(quality(&db), ("quarantined".into(), 4));
            assert_eq!(list(&db, &c)[0]["failures"], 0);
        }
        submit(&mut db, &c, withdraw(&failures[0]));
        assert_eq!(quality(&db).0, if hide { "active" } else { "downranked" });
    }
}

#[test]
fn workflow_poster_with_pinned_skill_is_not_a_checklist_witness() {
    let profile = Profile::new();
    let mut db = profile.open();
    db.upgrade_test_v9().unwrap();
    db.upgrade_test_v10().unwrap();
    db.upgrade_test_v11().unwrap();
    let (c, _live) = connect(&mut db);
    let space = project_id(OWNER);
    let sid = session(OWNER, &space);
    let current = db.context(json!({"action":"get","space":space})).unwrap();
    let mut settings = current["settings"].clone();
    settings["poster"] = json!(true);
    db.context(json!({"action":"set","space":space,"revision":1,"settings":settings}))
        .unwrap();
    let run = |db: &mut Store, n, accept, poster| {
        local_with_route(
            db,
            n,
            accept,
            if poster {
                "海报：出发 & 返程"
            } else {
                "出发；返程"
            },
            &sid,
            |d| {
                d.policy = Some(2);
                if poster {
                    d.executor = Some("poster".into());
                }
            },
        )
    };
    let source = run(&mut db, 1, true, false);
    let skill = call(
        &mut db,
        json!({"op":"draft","task":source,"name":"核对","checks":["order"]}),
    )
    .unwrap();
    call(&mut db, cmd("approve", &skill)).unwrap();
    call(&mut db, cmd("load", &skill)).unwrap();
    run(&mut db, 2, true, false);
    let a = run(&mut db, 3, false, false);
    submit(&mut db, &c, proposal(&a, "failure"));
    let poster = run(&mut db, 4, true, true);
    let route = &db.detail(&space, &poster).unwrap()["routing"];
    assert_eq!(route["turn"]["skill"]["digest"], skill["digest"]);
    assert_eq!(route["executor"], "poster");
    let rejected = run(&mut db, 5, false, true);
    assert!(prepare(&db, &c, &proposal(&rejected, "failure")).is_err());
    let rows = list(&db, &c);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["scenarios"], 1);
    assert_eq!(rows[0]["failures"], 1);
    let row = db.detail(&space, &source).unwrap();
    let x = &row["artifacts"][0];
    db.outcomes(json!({"space":space,"action":"withdraw","artifact":x["artifact"],"version":x["version"],"hash":x["hash"],"decision":x["decision"]})).unwrap();
    let changed = list(&db, &c);
    assert_eq!(changed[0]["changed"], true);
    assert_eq!(
        prepare(&db, &c, &withdraw(&a)).unwrap().disclosure["proof"]["changed"],
        true
    );
}
