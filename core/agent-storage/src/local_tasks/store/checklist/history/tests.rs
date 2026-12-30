use super::*;
use crate::local_tasks::store::checklist::tests::{fixture, GOAL, INTENT, OP, OWNER};

fn append(
    db: &mut Store,
    space: &str,
    s: &str,
    generation: i64,
    goal: &str,
    response: &str,
    edit: bool,
) -> i64 {
    db.write_session(
        serde_json::from_value(json!({"space":space,"id":s,"generation":generation,
        "goal":"never expose draft","kind":"","sources":[],"model":"chatgpt",
        "message":{"goal":goal,"response":response,"edit":edit}}))
        .unwrap(),
    )
    .unwrap()
    .as_i64()
    .unwrap()
}
fn query(space: &str, mode: &str) -> Query {
    serde_json::from_value(json!({"project_ref":space,"mode":mode,"limit":20})).unwrap()
}
fn locate(space: &str, item: &Value) -> Query {
    Query {
        source_ref: Some(item["source_ref"].as_str().unwrap().to_owned()),
        ..query(space, "search")
    }
}

#[test]
fn member_assignments_are_not_ordinary_history() {
    let (_path, mut db, a, space) = fixture();
    db.upgrade_test_v9().unwrap();
    db.upgrade_test_v10().unwrap();
    db.upgrade_test_v11().unwrap();
    let bot = bots::seed(&mut db, &space);
    let sid = "1234567890abcdef1234567890abcdef";
    let goal = "核实库存；整理物料";
    let generation = db
        .write_session(
            serde_json::from_value(json!({
                "space":space,"id":sid,"generation":0,"goal":goal,
                "model":"auto","kind":"","sources":[],"message":null
            }))
            .unwrap(),
        )
        .unwrap();
    bots::call(
        &mut db,
        Some(&space),
        json!({
            "action":"assignment.request","session":sid,"bot_id":bot,
            "generation":generation,"version":1,"expected":1,"goal":goal
        }),
    );
    db.workers.join().unwrap();
    // Prove this completed assignment otherwise passes the frozen SQL view.
    let anchor: String = db.db.query_row(
        "SELECT h.anchor FROM history_local_anchor h JOIN assignment_origin a
         ON a.owner_id=h.owner_id AND a.space_id=h.space_id AND a.task_id=json_extract(h.anchor,'$[5]')
         WHERE h.owner_id=? AND h.space_id=? AND h.session_id=?",
        params![OWNER,space,sid], |r|r.get(0)
    ).unwrap();
    let member = digest(&("history.message.v1", OWNER, &space, "", &anchor));
    let g = sessions::head(&db.db, OWNER, &space, sid).unwrap().0;
    append(&mut db, &space, sid, g, "普通请求", "已停止生成。", false);
    db.enable_learning_recall(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
        true,
    )))
    .unwrap();
    let caller = db.bot_caller(Some(space.clone()), true).unwrap();
    let reader = db.checklist_readers().unwrap().open(&a).unwrap();
    let check = |db: &Store| {
        let list = History::default()
            .find(&reader, query(&space, "search"))
            .unwrap();
        assert_eq!(list["items"].as_array().unwrap().len(), 1);
        assert_eq!(list["items"][0]["text"], "普通请求");
        let result = db
            .learning_read(
                &caller,
                &json!({"action":"history.list","domain":"project"}),
            )
            .unwrap();
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
        let ordinary = &result["items"][0];
        assert_eq!(ordinary["text"], "普通请求");
        let target = ordinary["target"].as_str().unwrap();
        for (old, new) in [(member.as_str(), target), (target, member.as_str())] {
            let request = json!({"action":"history.correct","domain":"project","target":old,
                "expected":0,"source":new,"source_rev":0});
            assert!(db
                .learning_prepare(&caller, OP, &request, 1_890_000_000_000)
                .is_err());
        }
    };
    check(&db);
    // Learning remains on while the member is paused in maintenance mode.
    let off = db.bot_caller(Some(space.clone()), false).unwrap();
    let pause = json!({"action":"bot.binding.pause","bot_id":bot,"expected":1});
    let now = 1_890_000_005_000;
    let intent = db.bot_prepare(&off, OP, &pause, now).unwrap();
    db.bot_commit(&off, intent, &nonce().unwrap(), now).unwrap();
    check(&db);
}

#[test]
fn local_correction_ranks_first_without_hiding_originals_or_breaking_paging() {
    let (_path, mut db, a, space) = fixture();
    let session = "1234567890abcdef1234567890abcdef";
    let g = append(&mut db, &space, session, 0, "核准场次", "one", false);
    let g = append(&mut db, &space, session, g, "更正场次", "two", false);
    let g = append(&mut db, &space, session, g, "原始场次", "three", false);
    db.upgrade_test_v9().unwrap();
    db.upgrade_test_v10().unwrap();
    db.upgrade_test_v11().unwrap();
    assert_eq!(db.db.execute(
        "INSERT INTO history_corrections(owner_id,space_id,residence,purpose,recipient,
            original,replacement,revision,previous,decision,registration_id,op_key,decision_digest)
         SELECT a.owner_id,a.space_id,a.residence,a.purpose,a.recipient,
            a.anchor,b.anchor,1,0,'replace','primary','fixture',
            ctsk9_sha256(json_array('ctsk11.correction',a.owner_id,a.space_id,
              a.residence,a.purpose,a.recipient,a.anchor,b.anchor,0,'replace','primary','fixture'))
         FROM history_local_anchor a JOIN history_local_anchor b
           USING(owner_id,space_id,residence,purpose,recipient,session_id)
         WHERE a.session_id=?1 AND json_extract(a.anchor,'$[1]')=3 AND json_extract(b.anchor,'$[1]')=1",
         [session]).unwrap(), 1);
    assert_eq!(
        correction_goal(&db.db, OWNER, &space, session, 3, 1)
            .unwrap()
            .as_deref(),
        Some("原始场次")
    );
    let r = db.checklist_readers().unwrap().open(&a).unwrap();
    let mut h = History::default();
    let mut cursor = None;
    for expected in ["核准场次", "原始场次", "更正场次"] {
        let result = h
            .find(
                &r,
                Query {
                    query: Some("场次".to_string()),
                    cursor,
                    limit: 1,
                    ..query(&space, "search")
                },
            )
            .unwrap();
        let item = &result["items"][0];
        assert_eq!(item["text"], expected);
        assert_eq!(h.find(&r, locate(&space, item)).unwrap()["items"][0], *item);
        cursor = result["cursor"].as_str().map(str::to_owned);
    }
    assert_eq!(cursor, None);
    // An unbound answer from the promoted goal's turn keeps its original
    // order, even across one-item pages and a cursor between roles.
    for expected in ["核准场次", "原始场次", "three", "更正场次", "two", "one"] {
        let result = h
            .find(
                &r,
                Query {
                    cursor,
                    limit: 1,
                    ..query(&space, "search")
                },
            )
            .unwrap();
        let item = &result["items"][0];
        assert_eq!(item["text"], expected);
        assert_eq!(item["provenance"], "unverified");
        cursor = result["cursor"].as_str().map(str::to_owned);
    }
    assert_eq!(cursor, None);
    // Editing an upstream original invalidates the prior correction, even
    // though the replacement's own message remains independently readable.
    append(&mut db, &space, session, g, "已修改", "edited", true);
    assert_eq!(
        correction_goal(&db.db, OWNER, &space, session, 3, 1).unwrap(),
        None
    );
    let hits = h
        .find(
            &r,
            Query {
                query: Some("场次".to_string()),
                ..query(&space, "search")
            },
        )
        .unwrap();
    assert_eq!(hits["items"][0]["text"], "更正场次");
    assert_eq!(hits["items"][1]["text"], "核准场次");
}
#[test]
fn previous_requires_explicit_session_and_never_backfills_an_older_pair() {
    let (_path, mut db, a, space) = fixture();
    let r = db.checklist_readers().unwrap().open(&a).unwrap();
    let mut history = History::default();
    assert_eq!(history.find(&r, query(&space, "previous")), Err(HIDDEN));
    let s = session(OWNER, &space);
    let previous = || Query {
        source_session_ref: Some(s.clone()),
        ..query(&space, "previous")
    };
    let missing = response(vec![], None, "previous_missing");
    assert_eq!(history.find(&r, previous()).unwrap(), missing);
    let g = append(
        &mut db,
        &space,
        &s,
        1,
        "real request",
        "unproven answer",
        false,
    );
    assert_eq!(history.find(&r, previous()).unwrap(), missing);
    append(&mut db, &space, &s, g, "current", "已停止生成。", false);
    assert_eq!(history.find(&r, previous()).unwrap(), missing);
    let list = history.find(&r, query(&space, "search")).unwrap();
    assert!(!list.to_string().contains("已停止生成"));
    assert_eq!(list["items"][0]["text"], "current");
    assert_eq!(list["items"][1]["text"], "real request");
}
#[test]
fn blank_page_select_locate_remove_only_this_and_recheck_latest() {
    let (_path, mut db, a, space) = fixture();
    let r = db.checklist_readers().unwrap().open(&a).unwrap();
    let mut h = History::default();
    let s = "1234567890abcdef1234567890abcdef";
    let g = append(&mut db, &space, s, 0, "same", "first", false);
    let g = append(&mut db, &space, s, g, "same", "untrusted second", false);
    let writes = db.db.total_changes();
    let search = || query(&space, "search");
    let list = h.find(&r, search()).unwrap();
    assert_eq!(list["items"].as_array().unwrap().len(), 4);
    assert_eq!(list["reason_code"], "source_unverified");
    let serialized = list.to_string();
    for secret in ["never expose draft", "digest", "ticket", "session_id", s] {
        assert!(!serialized.contains(secret))
    }
    let item = &list["items"][1];
    assert_eq!(item["text"], "untrusted second");
    assert_eq!(item["role"], "assistant");
    assert_eq!(item["local_only"], true);
    assert_eq!(item["provenance"], "unverified");
    assert_eq!(h.find(&r, locate(&space, item)).unwrap()["items"][0], *item);
    assert_ne!(
        list["items"][0]["source_ref"],
        list["items"][2]["source_ref"]
    );
    h.find(
        &r,
        Query {
            mode: "only_this".into(),
            ..locate(&space, item)
        },
    )
    .unwrap();
    assert_eq!(h.find(&r, locate(&space, item)), Err(HIDDEN));
    let list = h.find(&r, search()).unwrap();
    h.find(&r, query(&space, "only_this")).unwrap();
    assert_eq!(h.find(&r, locate(&space, &list["items"][0])), Err(HIDDEN));
    let list = h.find(&r, search()).unwrap();
    assert_eq!(writes, db.db.total_changes());
    append(&mut db, &space, s, g, "replacement", "edited", true);
    let stale = h.find(&r, locate(&space, &list["items"][0])).unwrap();
    assert_eq!(stale, response(vec![], None, "version_changed"));
    let list = h.find(&r, search()).unwrap();
    assert!(!list.to_string().contains("untrusted second"));
    db.db
        .execute(
            "UPDATE session_heads SET archived=1 WHERE session_id=?",
            [s],
        )
        .unwrap();
    assert_eq!(h.find(&r, locate(&space, &list["items"][0])), Err(HIDDEN));
    assert_eq!(h.find(&r, search()).unwrap()["items"], json!([]));
}
#[test]
fn scope_cursor_expiry_bounded_surrogate_safe_search_and_revocation() {
    let (_path, mut db, a, space) = fixture();
    let pool = db.checklist_readers().unwrap();
    let r = pool.open(&a).unwrap();
    let s = session(OWNER, &space);
    let long = format!("{}find 😀{}", "😀".repeat(2900), "x".repeat(3500));
    append(&mut db, &space, &s, 1, "find", &long, false);
    let search = || Query {
        limit: 1,
        query: Some("find".into()),
        ..query(&space, "search")
    };
    let mut h = History::default();
    let list = h.find(&r, search()).unwrap();
    assert_eq!(list["items"][0]["text"], "find");
    let next = || Query {
        cursor: Some(list["cursor"].as_str().unwrap().into()),
        ..search()
    };
    let page = h.find(&r, next()).unwrap();
    let item = &page["items"][0];
    let text = item["text"].as_str().unwrap();
    assert!(text.contains("find 😀") && text.encode_utf16().count() <= 4096);
    assert_eq!(
        h.find(
            &r,
            Query {
                query: Some("x".into()),
                ..next()
            }
        ),
        Err(HIDDEN)
    );
    let list = h.find(&r, search()).unwrap();
    h.handles.iter_mut().for_each(|x| x.until = Instant::now());
    assert_eq!(h.find(&r, locate(&space, &list["items"][0])), Err(HIDDEN));
    let list = h.find(&r, search()).unwrap();
    let b = a.reconnect().unwrap();
    let other = pool.open(&b).unwrap();
    assert_eq!(
        h.find(&other, locate(&space, &list["items"][0])),
        Err(HIDDEN)
    );
    assert_eq!(
        h.find(&r, query("ffffffffffffffffffffffffffffffff", "search")),
        Err(HIDDEN)
    );
    a.disconnect();
    assert_eq!(h.find(&r, search()), Err(HIDDEN));
}
#[test]
fn a_completed_local_request_is_verified_but_never_its_tool_response() {
    let (_path, mut db, a, space) = fixture();
    let p = db
        .prepare_checklist(&a, &space, None, GOAL, OP, INTENT)
        .unwrap();
    let (_, lease) = db.submit_checklist(&a, &p, || Ok(())).unwrap();
    let r = db.checklist_readers().unwrap().open(&a).unwrap();
    let mut h = History::default();
    assert_eq!(
        h.find(&r, query(&space, "search")).unwrap()["items"],
        json!([])
    );
    db.checklist_advance(&space, p.task_id(), &lease.unwrap())
        .unwrap();
    db.checklist_drain().unwrap();
    let list = h.find(&r, query(&space, "search")).unwrap();
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    let item = &list["items"][0];
    assert_eq!(item["text"], GOAL);
    assert_eq!(item["role"], "user");
    assert_eq!(item["provenance"], "verified");
    assert_eq!(item["local_only"], true);
    let task = r.task_get(&space, p.task_id(), None).unwrap();
    let accepted = db
        .review(
            &space,
            p.task_id(),
            task["task_revision"].as_i64().unwrap(),
            task["hash"].as_str().unwrap(),
            true,
        )
        .unwrap();
    let evidence = &accepted["artifacts"][0];
    assert!(h.find(&r, locate(&space, item)).is_ok());
    db.outcomes(
        json!({"action":"withdraw","space":space,"artifact":evidence["artifact"],
        "version":evidence["version"],"decision":evidence["decision"],"hash":evidence["hash"]}),
    )
    .unwrap();
    assert_eq!(h.find(&r, locate(&space, item)), Err(HIDDEN));
    assert_eq!(
        h.find(&r, query(&space, "search")).unwrap()["items"],
        json!([])
    );
}

#[test]
fn excludes_local_guidance_attached_turns_and_unprovable_quotes() {
    let (_path, mut db, a, space) = fixture();
    let r = db.checklist_readers().unwrap().open(&a).unwrap();
    let s = session(OWNER, &space);
    let g = append(
        &mut db,
        &space,
        &s,
        1,
        "visible",
        "仅使用当前项目获准的输入，执行前会展示验收条件。",
        false,
    );
    let g = append(
        &mut db,
        &space,
        &s,
        g,
        "hidden\n\n> copied",
        "secondary",
        false,
    );
    db.write_session(
        serde_json::from_value(json!({"space":space,"id":s,"generation":g,
        "goal":"","model":"auto","kind":"report","sources":[{"name":"hidden.txt","text":"private"}],
        "message":{"edit":false,"goal":"attachment","response":"excluded"}}))
        .unwrap(),
    )
    .unwrap();
    let mut h = History::default();
    let page = h.find(&r, query(&space, "search")).unwrap();
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["text"], "visible");
    let token = locate(&space, &page["items"][0]);
    a.revoke(a.registration(), a.authorization_epoch()).unwrap();
    assert_eq!(h.find(&r, token), Err(HIDDEN));
}
