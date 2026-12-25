//! Manual release benchmark. All writes target a fresh disposable profile.
//! The second connection supplies concurrent reviews only, never observations.
use super::*;
use agent_storage::local_tasks::store::Store;
use std::time::Instant;

#[path = "console_seed.rs"]
mod console_seed;

pub(super) fn seed(
    profile: &Profile,
    history: usize,
    other: Option<&str>,
) -> (Store, String, Vec<(String, i64, String)>) {
    let mut db = Store::open_with(
        &profile.0.join("project-tasks/tasks.sqlite3"),
        OWNER,
        true,
        agent_kernel::local_tasks::executors(|_, _, _, _, _| Err(agent_proto::Error::Denied)),
    )
    .unwrap();
    let (space, ready) = match other {
        Some(other) => {
            db.create_space(other, "第二项目").unwrap();
            console_seed::populate_across(&mut db, history, Some(other))
        }
        None => console_seed::populate(&mut db, history),
    };
    (db, space, ready)
}

pub(super) fn sample(app: &mut Desktop, request: &Value, studio: usize) -> (u128, Value) {
    let queued: Vec<_> = (0..studio)
        .map(|_| app.send("studio", json!({"op":"state"})))
        .collect();
    let start = Instant::now();
    let id = app.send("tasks", request.clone());
    let mut replies = queued.into_iter();
    let mut sample = None;
    for _ in 0..=studio {
        let frame = app.receive();
        if frame["id"] == id {
            sample = Some((start.elapsed().as_micros(), frame["payload"]["ok"].clone()));
        } else {
            assert_eq!(frame["id"], replies.next().unwrap());
            assert!(frame["payload"]["ok"]["boards"].is_array());
        }
    }
    let (elapsed, page) = sample.unwrap();
    assert_eq!(page["rows"].as_array().unwrap().len(), 50);
    let count = |k: &str| page["counts"][k].as_u64().unwrap();
    assert_eq!(count("all"), 1002);
    assert_eq!(count("active"), 2);
    assert_eq!(count("ended") + count("acceptance"), 1000);
    (elapsed, page.clone())
}

pub(super) fn report(name: &str, mut values: Vec<u128>) -> u128 {
    println!("{name} microseconds {values:?}");
    values.sort_unstable();
    let p95 = values[(values.len() * 95).div_ceil(100) - 1];
    println!(
        "{name} p50={} us p95={} us max={} us",
        values[values.len() / 2 - 1],
        p95,
        values.last().unwrap()
    );
    p95
}

#[test]
#[ignore = "release-only 1000-task performance fixture"]
fn console_latency() {
    let profile = Profile::new();
    let (mut writer, space, tasks) = seed(&profile, 1000, None);
    let mut app = Desktop::start(&profile);
    assert_eq!(
        app.task(json!({"op":OPEN,"owner":OWNER,"create":false}))["ok"]["capability"],
        OPEN
    );
    let request = json!({"op":"console.snapshot","watch":true,"space":space,"filter":{"mode":"all","group":"all","query":""}});
    for _ in 0..5 {
        sample(&mut app, &request, 0);
    }
    let measure = |app: &mut Desktop, n| {
        (0..40)
            .map(|_| sample(app, &request, n).0)
            .collect::<Vec<_>>()
    };
    report("warm", measure(&mut app, 0));
    let old = sample(&mut app, &request, 0).1;
    let detail = json!({"op":"console.detail","space":space,"filter":request["filter"],"anchor":old["watch"]["anchor"],
        "id":old["rows"][2]["id"],"cursor":{"snapshot":old["snapshot"],"offset":0}});
    report(
        "keyed-detail",
        (0..40)
            .map(|_| {
                let start = Instant::now();
                assert!(app.task(detail.clone())["ok"]["steps"].is_array());
                start.elapsed().as_micros()
            })
            .collect(),
    );
    let cursor = json!({"snapshot":old["snapshot"],"offset":50});
    let mut next = request.clone();
    next["cursor"] = cursor;
    let page = sample(&mut app, &next, 0).1;
    assert_eq!(page["offset"], 50);
    assert_ne!(page["rows"][0]["id"], old["rows"][0]["id"]);
    report(
        "page2",
        (0..40).map(|_| sample(&mut app, &next, 0).0).collect(),
    );
    let (start, go) = mpsc::channel();
    let (done, completed) = mpsc::channel();
    let mut pending = tasks.into_iter();
    let worker = thread::spawn(move || {
        for (id, revision, hash) in pending.by_ref().take(40) {
            go.recv().unwrap();
            writer.review(&space, &id, revision, &hash, true).unwrap();
            done.send(()).unwrap();
        }
        (writer, space, pending)
    });
    let mut times = Vec::new();
    for n in 0..40 {
        start.send(()).unwrap();
        let (time, page) = sample(&mut app, &request, 0);
        let ended = page["counts"]["ended"].as_u64().unwrap();
        assert!(ended == n || ended == n + 1);
        completed.recv().unwrap();
        times.push(time);
    }
    let (mut writer, space, pending) = worker.join().unwrap();
    report("review", times);
    assert_eq!(app.task(next)["error"], "ERR_CONSOLE_STALE");
    assert_eq!(sample(&mut app, &request, 0).1["counts"]["ended"], 40);
    for n in 0..20 {
        let id = app.send(
            "studio",
            json!({"op":"note","name":format!("说明{n}.md"),"text":"A".repeat(4096)}),
        );
        let reply = app.receive();
        assert_eq!(reply["id"], id);
        assert!(reply["payload"]["ok"].is_object(), "{reply}");
    }
    report("behind-8-studio-reads", measure(&mut app, 8));
    let mut notify = vec![];
    let mut refreshed = vec![];
    for (id, revision, hash) in pending.take(20) {
        let page = sample(&mut app, &request, 0).1;
        let watch = &page["watch"];
        let ack = app
            .task(json!({"op":"console.subscribe","anchor":watch["anchor"],"after":watch["head"]}));
        let subscription = &ack["ok"]["subscription"];
        assert!(subscription.is_string());
        writer.review(&space, &id, revision, &hash, true).unwrap();
        let start = Instant::now();
        let event = app.receive();
        assert_eq!(event["id"], *subscription);
        assert_eq!(event["payload"]["kind"], "reset");
        notify.push(start.elapsed().as_micros());
        let next = sample(&mut app, &request, 0).1;
        refreshed.push(start.elapsed().as_micros());
        assert_eq!(
            next["counts"]["ended"].as_u64().unwrap(),
            40 + notify.len() as u64
        );
    }
    report("external-review-notification", notify);
    report("external-review-through-snapshot", refreshed);
    app.close();
}
