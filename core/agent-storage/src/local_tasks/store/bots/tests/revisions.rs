//! BOT-12. Two connections of the same Runtime on an isolated WAL database.
//! No subscription or notification connects the two clients.
use super::*;
use std::sync::Barrier;

fn peer(dir: &Managed, first: &Store, authority: ExecutionAuthority) -> Store {
    let mut other = Store::existing(&dir.0, OWNER, first.executors).unwrap();
    let original = first.authority.as_ref().unwrap();
    assert_eq!(original.instance_epoch(), authority.instance_epoch());
    assert_ne!(original.connection_id(), authority.connection_id());
    other.bind_authority(authority);
    other
}

fn prepare(s: &Store, request: &Value) -> Intent {
    let caller = s.bot_caller(None, true).unwrap();
    s.bot_prepare(&caller, &nonce().unwrap()[..32], request, NOW)
        .unwrap()
}

// Both callers already hold their original disclosed preconditions. Never
// refresh the loser or manufacture a new key before attempting the write.
fn race(a: &mut Store, b: &mut Store, left: Intent, right: Intent) -> [Result<Value>; 2] {
    let start = Barrier::new(2);
    let commit = |s: &mut Store, i: Intent| {
        start.wait();
        s.bot_commit(&i.caller.clone(), i, &nonce().unwrap(), NOW)
    };
    std::thread::scope(|scope| {
        let other = scope.spawn(|| commit(b, right));
        [commit(a, left), other.join().unwrap()]
    })
}

fn workspace(s: &Store, request: Value) -> Value {
    s.bot_read(&s.bot_caller(None, true).unwrap(), &request)
        .unwrap()
}

fn save(bot: &str, base: i64, instructions: &str) -> Value {
    json!({"action":"bot.revision.save","bot_id":bot,"expected":0,"base_version":base,
        "role":"整理清单","instructions":instructions,"deliverable":"清单","requirements":["不添加项目"]})
}

#[test]
fn bot_store_first_create_conflict_and_same_name_replacement() {
    let (dir, mut a, space) = fixture();
    let mut b = peer(&dir, &a, a.authority.as_ref().unwrap().reconnect().unwrap());
    let caller = a.bot_caller(None, true).unwrap();
    let start = |s: &Store, label: &str| {
        s.bot_prepare(
            &caller,
            OTHER,
            &json!({"action":"bot.create","label":label}),
            NOW,
        )
        .unwrap()
    };
    let left = start(&a, "清单助理");
    let right = start(&b, "复核助理");
    let id = left.disclosure["new_bot"].as_str().unwrap().to_owned();
    assert_eq!(right.disclosure["new_bot"], id);
    let result = race(&mut a, &mut b, left, right);
    assert_eq!(result.iter().filter(|r| **r == Err(CONFLICT)).count(), 1);
    let winner = result.into_iter().find_map(Result::ok).unwrap();
    assert_eq!(winner["bot_id"], id);
    assert_eq!(
        workspace(&b, json!({"action":"bot.list"}))["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let profile = |s: &Store| workspace(s, json!({"action":"bot.get","bot_id":id}));
    let original = profile(&a);
    let old_request = save(&id, 0, "原草案");
    let pending = prepare(&b, &old_request);
    call(
        &mut a,
        None,
        json!({"action":"bot.archive","bot_id":id,"expected":1}),
    );
    let replacement = call(
        &mut a,
        None,
        json!({"action":"bot.create","label":original["label"]}),
    )["bot_id"]
        .clone();
    assert_ne!(replacement, id);
    assert_eq!(
        b.bot_commit(&caller, pending, &nonce().unwrap(), NOW),
        Err(STALE)
    );
    assert_eq!(profile(&b)["status"], "archived");
    assert_eq!(
        workspace(&b, json!({"action":"bot.get","bot_id":replacement}))["drafts"],
        json!([])
    );
    // A title is not a stable identity. Nor may unarchiving revive an
    // old preview even when the visible name and version are unchanged.
    assert!(b
        .bot_prepare(
            &caller,
            OTHER,
            &save(original["label"].as_str().unwrap(), 0, "误投"),
            NOW
        )
        .is_err());
    call(
        &mut a,
        None,
        json!({"action":"bot.restore","bot_id":id,"expected":2}),
    );
    let pending = prepare(&b, &old_request);
    for (op, epoch) in [("bot.archive", 3), ("bot.restore", 4)] {
        call(
            &mut a,
            None,
            json!({"action":op,"bot_id":id,"expected":epoch}),
        );
    }
    assert_eq!(
        b.bot_commit(&caller, pending, &nonce().unwrap(), NOW),
        Err(STALE)
    );
    assert_eq!(profile(&a)["drafts"], json!([]));
    // Same display name, different identities and projects. Publishing
    // and changing one cannot replace or disable the other's pinned role.
    a.create_space(OTHER, "B").unwrap();
    for (project, bot) in [(&*space, &*id), (OTHER, replacement.as_str().unwrap())] {
        let t = publish(&mut a, project, bot, 0, 0);
        call(&mut a, Some(project), enable(bot, &t, 1, 0));
    }
    call(
        &mut a,
        None,
        json!({"action":"bot.pause","bot_id":id,"expected":5}),
    );
    assert!(live_config(&b.db, OWNER, &space, &id).is_err());
    let other = b.bot_caller(Some(OTHER.into()), true).unwrap();
    let list = b
        .bot_read(&other, &json!({"action":"bot.binding.list"}))
        .unwrap();
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["bot_id"], replacement);
    assert_eq!(list["items"][0]["available"], true);
}

#[test]
fn bot_store_aliases_share_one_draft_revision_despite_lost_notifications() {
    let (dir, mut a, space) = fixture();
    let id = seed(&mut a, &space);
    let mut b = peer(
        &dir,
        &a,
        a.authority
            .as_ref()
            .unwrap()
            .connect("client-b", 1, u64::MAX)
            .unwrap(),
    );
    let project = b.bot_caller(Some(space.clone()), true).unwrap();
    let row = b
        .bot_read(&project, &json!({"action":"bot.binding.list"}))
        .unwrap();
    let alias = row["items"][0]["bot_id"].as_str().unwrap();
    assert_eq!(
        workspace(&a, json!({"action":"bot.list"}))["items"][0]["bot_id"],
        alias
    );
    let target = draft(&mut a, &id, 1);
    let edit = |bot: &str, rev: i64, text: &str| {
        let mut req = save(bot, 1, text);
        req["draft_id"] = json!(target);
        req["expected"] = json!(rev);
        req
    };
    let pending = prepare(&b, &edit(alias, 1, "更早的意图"));
    // Return to the same text at revision 7. Its digest alone is not CAS.
    for n in 1..=6 {
        call(
            &mut a,
            None,
            edit(
                &id,
                n,
                if n % 2 == 0 {
                    "保留顺序。"
                } else {
                    "核对顺序。"
                },
            ),
        );
    }
    let ctx = b.bot_caller(None, true).unwrap();
    assert_eq!(
        b.bot_commit(&ctx, pending, &nonce().unwrap(), NOW),
        Err(STALE)
    );
    let read = |s: &Store, bot: &str| {
        workspace(s, json!({"action":"bot.get","bot_id":bot}))["drafts"][0].clone()
    };
    let before = read(&a, &id);
    assert_eq!(before["draft_rev"], 7);
    assert_eq!(read(&b, alias), before);
    let left = prepare(&a, &edit(&id, 7, "一项一行。"));
    let right = prepare(&b, &edit(alias, 7, "一项一段。"));
    let replies = race(&mut a, &mut b, left, right);
    assert_eq!(replies.iter().filter(|r| r.is_ok()).count(), 1);
    assert!(replies.contains(&Err(STALE)));
    let after = read(&b, alias);
    assert_eq!(after["draft_rev"], 8);
    assert_eq!(after["draft_id"], target);
    assert_eq!(read(&a, &id), after);
    assert_eq!(
        after["role"]["instructions"],
        if replies[0].is_ok() {
            "一项一行。"
        } else {
            "一项一段。"
        }
    );
    assert_eq!(after.as_object().unwrap().len(), 5);
}

#[test]
fn bot_store_two_v7_previews_publish_once_and_restore_as_new_version() {
    let (dir, mut a, space) = fixture();
    let id = create(&mut a);
    for base in 0..7 {
        let t = publish(&mut a, &space, &id, base, 0);
        if base == 6 {
            call(&mut a, Some(&space), enable(&id, &t, 7, 0));
        }
    }
    let mut b = peer(
        &dir,
        &a,
        a.authority
            .as_ref()
            .unwrap()
            .connect("client-b", 1, u64::MAX)
            .unwrap(),
    );
    let rev = |s: &Store, v: i64| {
        workspace(
            s,
            json!({"action":"bot.revision.get","bot_id":id,"version":v}),
        )
    };
    let original = rev(&a, 7);
    assert_eq!(rev(&b, 7), original);
    let candidate = |s: &mut Store, text: &str| {
        let draft = call(s, None, save(&id, 7, text))["target_id"].clone();
        let trial = call(
            s,
            Some(&space),
            trial_request(&id, draft.as_str().unwrap(), 1),
        )["target_id"]
            .clone();
        let req = json!({"action":"bot.revision.publish","space":space,"bot_id":id,"trial_id":trial,"expected":7});
        (prepare(s, &req), draft, trial)
    };
    let (left, d1, t1) = candidate(&mut a, "核对名称。");
    let (right, d2, t2) = candidate(&mut b, "核对数量。");
    let receipts =
        [&left, &right].map(|i| (i.caller.clone(), i.key.clone(), i.request_digest.clone()));
    let replies = race(&mut a, &mut b, left, right);
    let first = replies[0].is_ok();
    assert_eq!(replies.iter().filter(|r| r.is_ok()).count(), 1);
    assert!(replies.contains(&Err(STALE)));
    let (accepted, trial, kept, loser, idx) = if first {
        (d1, t1, d2, &b, 1)
    } else {
        (d2, t2, d1, &a, 0)
    };
    let (ctx, key, hash) = &receipts[idx];
    assert_eq!(
        loser
            .bot_receipt(ctx, "bot.revision.publish", key, hash)
            .unwrap(),
        Value::Null
    );
    let detail = workspace(loser, json!({"action":"bot.get","bot_id":id}));
    assert_eq!(detail["head_version"], 8);
    assert_eq!(detail["drafts"][0]["draft_id"], kept);
    assert_eq!(
        detail["drafts"][0]["role"]["instructions"],
        if first {
            "核对数量。"
        } else {
            "核对名称。"
        }
    );
    let diff = workspace(
        loser,
        json!({"action":"bot.revision.diff","bot_id":id,"base_version":7,"version":8}),
    );
    assert_eq!(diff["before"], original);
    assert_eq!(diff["after"]["draft_id"], accepted);
    // Changing the stale draft's declared base must not turn it into a v9
    // candidate. The original remains readable for an explicit fresh draft.
    let mut rebase = save(&id, 8, "未经核对的重试");
    rebase["expected"] = json!(1);
    rebase["draft_id"] = kept;
    assert_eq!(loser.bot_prepare(ctx, key, &rebase, NOW).err(), Some(STALE));
    assert_eq!(
        live_config(&a.db, OWNER, &space, &id).unwrap()["version"],
        7
    );
    call(
        &mut a,
        Some(&space),
        enable(&id, trial.as_str().unwrap(), 8, 1),
    );
    let project = a.bot_caller(Some(space.clone()), true).unwrap();
    let t = call(
        &mut a,
        Some(&space),
        trial_request(&id, original["draft_id"].as_str().unwrap(), 2),
    );
    let trial = t["target_id"].as_str().unwrap();
    let downgrade = enable(&id, trial, 7, 2);
    assert_eq!(
        a.bot_prepare(&project, OTHER, &downgrade, NOW).err(),
        Some(STALE)
    );
    assert_eq!(
        a.bot_read(
            &project,
            &json!({"action":"bot.binding.preview","bot_id":id,"version":7,"trial_id":trial})
        ),
        Err(STALE)
    );
    let rolled_back = publish(&mut a, &space, &id, 8, 2);
    let restored = rev(&a, 9);
    assert_eq!(restored["role"], original["role"]);
    assert_ne!(restored["draft_id"], original["draft_id"]);
    assert_eq!(
        live_config(&a.db, OWNER, &space, &id).unwrap()["version"],
        8
    );
    let result = call(&mut a, Some(&space), enable(&id, &rolled_back, 9, 2));
    assert_eq!(result["binding"]["version"], 9);
    assert_eq!(result["binding"]["grant_epoch"], 3);
}
