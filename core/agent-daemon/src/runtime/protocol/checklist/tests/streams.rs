use super::*;

fn snapshot(channel: &mut Session<'_>, space: &str) -> String {
    let page = channel
        .handle(Frame::Snapshot {
            space: space.into(),
        })
        .unwrap();
    assert_eq!(page["space"], space);
    assert_eq!(page["subscription"]["seq"], 0);
    assert!(page.get("head").is_none());
    let cursor = page["subscription"]["cursor"].as_str().unwrap();
    assert!(agent_proto::local_tasks::hex(cursor, 32));
    cursor.to_owned()
}

fn pull(channel: &mut Session<'_>, space: &str, cursor: &str) -> Value {
    channel
        .handle(Frame::Next {
            space: space.into(),
            cursor: cursor.into(),
            wait_ms: 0,
        })
        .unwrap()
}

#[test]
fn only_scoped_connections_can_subscribe_and_cursors_never_transfer() {
    let tmp = Temp::new();
    let app = Temp::new();
    let (_guard, mut grant, mut host) = fixture(&tmp, &app, lite::Lite::spawn(|_| true).unwrap());
    let mut legacy = connect(&host, &grant);
    let home = legacy.project(None, None, None).unwrap()["space"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(legacy.snapshot(home.clone()).is_err());
    let space = random(16).unwrap();
    let project = space.clone();
    host.shared
        .work
        .write(&legacy.actor, |db| db.create_space(&space, "受限项目"))
        .unwrap();
    let label = legacy.read(move |r| r.pairing_project(&project)).unwrap();
    assert_eq!(label, "受限项目");
    grant.project = Some(space.clone());
    let mut a = connect(&host, &grant);
    let mut b = connect(&host, &grant);
    assert!(a.snapshot(space.clone()).is_err());
    assert_eq!(a.project(None, None, None).unwrap()["space"], space);
    b.project(None, None, None).unwrap();
    assert!(a.project(Some(home.clone()), None, None).is_err());
    let old = snapshot(&mut a, &space);
    assert!(a.next(&home, old.clone(), 0).is_err());
    assert!(a.next(&space, old.clone(), 1001).is_err());
    let other = snapshot(&mut b, &space);
    let reset = json!({"status":"reset"});
    assert_eq!(pull(&mut b, &space, &old), reset);
    assert_eq!(pull(&mut b, &space, &other)["status"], "idle");
    // Even an accidental server-side transfer of the whole watch to a
    // different tab fails its authoritative WAL connection binding.
    b.view.stream = a.view.stream.take();
    assert_eq!(pull(&mut b, &space, &old), reset);
    let current = snapshot(&mut a, &space);
    assert_eq!(a.cancel(&space, &old).unwrap(), reset);
    assert_eq!(a.cancel(&space, &current).unwrap()["status"], "cancelled");
    assert_eq!(pull(&mut a, &space, &current), reset);
    let expired = snapshot(&mut a, &space);
    a.view.session_until = Some(Instant::now());
    assert_eq!(pull(&mut a, &space, &expired), reset);
    assert!(a.view.refs.is_empty() && a.view.stream.is_none());
    let stale = snapshot(&mut a, &space);
    a.project(None, None, None).unwrap();
    assert_eq!(pull(&mut a, &space, &stale), reset);
    let cursor = snapshot(&mut a, &space);
    host.shared.authority.revoke(&grant.id, 1).unwrap();
    assert!(a.next(&space, cursor, 0).is_err());
    a.actor.disconnect();
    b.actor.disconnect();
    legacy.actor.disconnect();
    host.stop().unwrap();
}

#[test]
fn bounded_replay_coalesces_visible_changes_and_resets_only_the_lagging_reader() {
    let tmp = Temp::new();
    let app = Temp::new();
    let (_guard, mut grant, mut host) = fixture(&tmp, &app, lite::Lite::spawn(|_| true).unwrap());
    let mut writer = connect(&host, &grant);
    let space = writer.project(None, None, None).unwrap()["space"]
        .as_str()
        .unwrap()
        .to_owned();
    grant.project = Some(space.clone());
    let mut slow = connect(&host, &grant);
    let mut fast = connect(&host, &grant);
    slow.project(None, None, None).unwrap();
    fast.project(None, None, None).unwrap();
    let before = snapshot(&mut fast, &space);
    let input = writer
        .handle(Frame::Stage {
            space: space.clone(),
            mode: "new".into(),
            text: "核对清单；整理文档".into(),
            session_ref: None,
        })
        .unwrap();
    let key = random(16).unwrap();
    let preview = writer
        .prepare(
            space.clone(),
            input["input_ref"].as_str().unwrap().into(),
            key.clone(),
        )
        .unwrap();
    let accepted = writer
        .handle(Frame::Submit {
            space: space.clone(),
            intent_ref: preview["intent_ref"].as_str().unwrap().into(),
            op_key: key,
            request_digest: preview["request_digest"].as_str().unwrap().into(),
            intent_summary: preview["intent_summary"].clone(),
        })
        .unwrap();
    assert_eq!(accepted["status"], "accepted");
    host.shared.work.drain().unwrap();
    // New sessions change visibility between snapshot and subscription.
    let reset = json!({"status":"reset"});
    assert_eq!(pull(&mut fast, &space, &before), reset);
    let db = rusqlite::Connection::open(tmp.0.join("project-tasks/tasks.sqlite3")).unwrap();
    // Match the CTSK 8 writer guard only on this disposable fixture handle.
    // Real triggers assign the watermark and enforce the normal 10k window.
    use rusqlite::functions::FunctionFlags;
    db.create_scalar_function(
        "ctsk8_writer",
        0,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_INNOCUOUS,
        |_| Ok(1i64),
    )
    .unwrap();
    let update = || {
        assert_eq!(
            db.execute("UPDATE tasks SET revision=revision", [])
                .unwrap(),
            1
        )
    };
    let slow_cursor = snapshot(&mut slow, &space);
    let mut cursor = snapshot(&mut fast, &space);
    let mut previous: Option<(String, Value)> = None;
    for seq in 1..=2 {
        // The triggers, not the client, assign 65 real contiguous positions.
        db.execute_batch("BEGIN IMMEDIATE").unwrap();
        for _ in 0..65 {
            update();
        }
        db.execute_batch("COMMIT").unwrap();
        if let Some((old, prior)) = &previous {
            // A lost reply is retried after another batch already committed.
            // Re-prove continuity, but the retry must not consume that batch.
            assert_eq!(pull(&mut fast, &space, old), *prior);
        }
        let changed = pull(&mut fast, &space, &cursor);
        assert_eq!(
            changed,
            json!({"status":"changed","seq":seq,"cursor":changed["cursor"]})
        );
        assert_eq!(pull(&mut fast, &space, &cursor), changed);
        assert_ne!(changed["cursor"], cursor);
        previous = Some((cursor, changed.clone()));
        cursor = changed["cursor"].as_str().unwrap().into();
        assert_eq!(
            pull(&mut fast, &space, &cursor),
            json!({"status":"idle","seq":seq,"cursor":cursor})
        );
    }
    assert_eq!(pull(&mut slow, &space, &slow_cursor), reset);
    assert!(slow.view.stream.is_none());
    assert_eq!(pull(&mut fast, &space, &cursor)["status"], "idle");
    // A missing log row, a changed epoch and a replaced stream each need a
    // fresh snapshot, even if the previous response had already been sent.
    update();
    db.execute(
        "DELETE FROM console_changes WHERE seq=(SELECT head FROM console_heads)",
        [],
    )
    .unwrap();
    assert_eq!(pull(&mut fast, &space, &cursor), reset);
    for sql in [
        "UPDATE console_heads SET auth_epoch=auth_epoch+1",
        "UPDATE console_heads SET stream=lower(hex(randomblob(16)))",
    ] {
        cursor = snapshot(&mut fast, &space);
        db.execute(sql, []).unwrap();
        assert_eq!(pull(&mut fast, &space, &cursor), reset);
    }
    drop(db);
    writer.actor.disconnect();
    slow.actor.disconnect();
    fast.actor.disconnect();
    host.stop().unwrap();
}
