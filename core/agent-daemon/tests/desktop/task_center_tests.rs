//! B1 transport tests. Seed only disposable ledgers, then let the desktop
//! process own every write. No second desktop, pairing or model is involved.
use super::*;
use std::{
    sync::{Barrier, Mutex},
    time::Instant,
};

const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const STALE: &str = "ERR_CONSOLE_STALE";

fn page(space: Option<&str>) -> Value {
    json!({"op":"space.page","view":"center","input":{
        "space":space,"source":"all","board":null,"mode":"all","group":"all",
        "query":"","legacyStatus":null,"cursor":null
    }})
}

fn ok(app: &mut Desktop, request: &Value) -> Value {
    let mut reply = app.task(request.clone());
    assert!(reply.get("ok").is_some(), "{request} -> {reply}");
    reply["ok"].take()
}

fn subscribe(page: &Value) -> Value {
    let w = &page["watch"];
    assert!(w["anchor"].is_string() && w["head"].is_string(), "{page}");
    json!({"op":"console.subscribe","anchor":w["anchor"],"after":w["head"]})
}

fn open_watch(app: &mut Desktop, page: &Value) -> Value {
    let ack = ok(app, &subscribe(page));
    let w = &page["watch"];
    assert_eq!(ack["stream"], w["stream"]);
    assert_eq!(ack["epoch"], w["epoch"]);
    assert_eq!(ack["after"], w["head"]);
    assert!(ack["subscription"].is_string());
    ack["subscription"].clone()
}

fn close_watch(app: &mut Desktop, id: &Value) {
    let stop = json!({"op":"console.unsubscribe","subscription":id});
    assert_eq!(ok(app, &stop), true);
}

// The pump may publish the reset before or after the write acknowledgement.
// Check both correlated frames without assuming ordering across lanes.
fn reset_after(
    app: &mut Desktop,
    page: &Value,
    subscription: &Value,
    lane: &str,
    request: Value,
) -> Value {
    let id = app.send(lane, request);
    let mut reply = None;
    let mut reset = false;
    for _ in 0..2 {
        let frame = app.receive();
        if frame["id"] == id {
            assert_eq!(frame["lane"], lane);
            reply = Some(frame["payload"].clone());
        } else {
            assert_eq!(
                frame,
                json!({"id":subscription,"lane":"events","payload":{
                "v":1,"kind":"reset","stream":page["watch"]["stream"],
                "epoch":page["watch"]["epoch"]}})
            );
            reset = true;
        }
    }
    assert!(reset);
    reply.unwrap()
}

fn review(space: &str, (id, revision, hash): &(String, i64, String), accept: bool) -> Value {
    json!({"op":"task.review","space":space,"id":id,"revision":revision,"hash":hash,"accept":accept})
}

#[test]
fn center_negotiation_routing_and_page_bound_resolution() {
    let profile = Profile::new();
    let (seed, home, ready) = console_load::seed(&profile, 51, None);
    drop(seed);
    let mut app = Desktop::start(&profile);
    let request = page(Some(&home));
    assert_eq!(app.task(request.clone())["error"], "ERR_SCOPE_INVALID");
    // bind checks the exact capability list and the unchanged legacy lane.
    assert_eq!(app.bind(false)["home"], home);
    let legacy = ok(&mut app, &json!({"op":"space.page"}));
    assert_eq!(legacy["tasks"].as_array().unwrap().len(), 32);
    assert!(legacy.get("rows").is_none());
    let more = ok(&mut app, &json!({"op":"space.page","after":legacy["next"]}));
    assert_eq!(more["tasks"].as_array().unwrap().len(), 21);
    for (path, value) in [
        ("after", legacy["next"].clone()),
        ("view", json!("console")),
        ("owner", json!(OWNER)),
    ] {
        let mut bad = request.clone();
        bad[path] = value;
        assert_eq!(app.task(bad)["error"], "ERR_INVALID_REQUEST");
    }
    for (key, value) in [
        ("after", Value::Null),
        ("source", json!("unknown")),
        ("authorize", json!(true)),
    ] {
        let mut bad = request.clone();
        bad["input"][key] = value;
        assert_eq!(app.task(bad)["error"], "ERR_INVALID_REQUEST");
    }
    assert_eq!(app.task(page(Some(OTHER)))["error"], "ERR_SCOPE_INVALID");
    let global = ok(&mut app, &page(None));
    assert!(global.get("watch").is_none());
    let first = ok(&mut app, &request);
    assert_eq!(first["coverage"], "full");
    assert_eq!(first["counts"]["all"], 53);
    assert_eq!(first["rows"], global["rows"]);
    assert_eq!(first["rows"].as_array().unwrap().len(), 50);
    assert!(first["previous"].is_null());
    let mut second = request.clone();
    second["input"]["cursor"] = first["next"].clone();
    let tail = ok(&mut app, &second);
    assert_eq!(tail["offset"], 50);
    assert_eq!(tail["rows"].as_array().unwrap().len(), 3);
    assert!(tail["next"].is_null());
    let mut back = request.clone();
    back["input"]["cursor"] = tail["previous"].clone();
    assert_eq!(ok(&mut app, &back)["rows"], first["rows"]);
    let row = &tail["rows"][0];
    assert_eq!(row["kind"], "task");
    for key in [
        "session", "version", "board", "hash", "output", "grant", "sources",
    ] {
        assert!(row.get(key).is_none(), "{row}");
    }
    let mut locate = second.clone();
    locate["input"]["resolve"] =
        json!({"kind":"task","space":home,"id":row["id"],"snapshot":tail["snapshot"]});
    let location = ok(&mut app, &locate);
    assert_eq!(location["id"], row["id"]);
    assert_eq!(location["space"], home);
    assert!(location["session"].is_string());
    assert_eq!(location.as_object().unwrap().len(), 5);
    let mut wrong_page = locate.clone();
    wrong_page["input"]["cursor"] = Value::Null;
    assert_eq!(app.task(wrong_page)["error"], "ERR_SCOPE_INVALID");
    let mut wrong_filter = second.clone();
    wrong_filter["input"]["group"] = json!("acceptance");
    assert_eq!(app.task(wrong_filter)["error"], STALE);
    assert!(!profile.0.join("content").exists());
    assert!(!profile.0.join("studio.sqlite3").exists());

    let sub = open_watch(&mut app, &first);
    let w = &first["watch"];
    for op in [
        json!({"op":"console.changes","anchor":w["anchor"],"after":w["head"]}),
        json!({"op":"console.detail","anchor":w["anchor"],"space":home,"id":first["rows"][0]["id"],
            "filter":{"mode":"all","group":"all","query":""},"cursor":tail["previous"]}),
    ] {
        assert_eq!(app.task(op)["error"], STALE);
    }
    let ack = reset_after(
        &mut app,
        &first,
        &sub,
        "tasks",
        review(&home, &ready[0], true),
    );
    assert_eq!(ack["ok"]["outcome"], "accepted");
    for old in [second, locate, subscribe(&first)] {
        assert_eq!(app.task(old)["error"], STALE);
    }
    let updated = ok(&mut app, &request);
    assert_eq!(updated["counts"]["ended"], 1);
    assert_ne!(updated["snapshot"], first["snapshot"]);
    for _ in 0..50 {
        let current = ok(&mut app, &request);
        let active = open_watch(&mut app, &current);
        close_watch(&mut app, &active);
        assert_eq!(app.task(subscribe(&current))["error"], STALE);
    }
    app.close();
}

#[test]
fn center_studio_first_open_invalidates_live_and_unregistered_pages_even_on_failure() {
    for fail in [false, true] {
        let profile = Profile::new();
        let (seed, home, _) = console_load::seed(&profile, 1, None);
        drop(seed);
        let mut app = Desktop::start(&profile);
        app.bind(false);
        let request = page(Some(&home));
        let watched = ok(&mut app, &request);
        let late = subscribe(&ok(&mut app, &request));
        let sub = open_watch(&mut app, &watched);
        if fail {
            // Occupy the directory name, without allowing a fallback library.
            fs::write(profile.0.join("content"), b"not a library").unwrap();
        }
        let opened = reset_after(&mut app, &watched, &sub, "studio", json!({"op":"state"}));
        assert_eq!(app.task(late)["error"], STALE);
        assert_eq!(app.task(subscribe(&watched))["error"], STALE);
        let fresh = ok(&mut app, &request);
        assert!(fresh.get("watch").is_none());
        if fail {
            assert_eq!(opened["error"], "ERR_STORAGE_UNAVAILABLE");
            assert_eq!(fresh["coverage"], "partial");
            assert_eq!(fresh.get("counts"), Some(&Value::Null));
            assert_eq!(
                fs::read(profile.0.join("content")).unwrap(),
                b"not a library"
            );
        } else {
            assert!(opened["ok"]["boards"].is_array(), "{opened}");
            assert_eq!(fresh["coverage"], "full");
            assert_eq!(fresh["counts"]["all"], 3);
        }
        app.close();
    }
}

#[test]
fn center_orphan_sidecar_is_not_proof_of_an_absent_library() {
    let profile = Profile::new();
    let (seed, home, _) = console_load::seed(&profile, 1, None);
    drop(seed);
    let sidecar = profile.0.join("studio.sqlite3-wal");
    fs::write(&sidecar, b"orphan").unwrap();
    let mut app = Desktop::start(&profile);
    app.bind(false);
    let result = ok(&mut app, &page(Some(&home)));
    assert!(result.get("watch").is_none());
    assert_eq!(result["coverage"], "partial");
    assert_eq!(result["counts"], Value::Null);
    assert_eq!(fs::read(sidecar).unwrap(), b"orphan");
    assert!(!profile.0.join("content").exists());
    app.close();
}

fn deliver_pair(app: &mut Desktop, space: &str, id: &str) -> Value {
    let session = "1".repeat(32);
    let goal = "比较接口两个版本，生成补丁";
    let sources = json!([
        {"name":"before.rs","text":"fn old() {}\n"},
        {"name":"after.rs","text":"fn new() {}\n"}
    ]);
    let generation = ok(
        app,
        &json!({"op":"session.save","input":{
            "space":space,"id":session,"generation":0,"goal":"","model":"auto","kind":"patch",
            "sources":sources,"message":{"goal":goal,"response":"检查交付","edit":false}
        }}),
    );
    let draft = json!({"space":space,"session":session,"id":id,"revision":1,
        "generation":generation,"goal":goal,"mode":"coding","action":"patch","sources":sources});
    let preview = ok(app, &json!({"op":"task.mode.preview","draft":draft}));
    let queued = ok(
        app,
        &json!({"op":"task.mode.submit","draft":draft,"digest":preview["digest"]}),
    );
    ok(
        app,
        &json!({"op":"task.control","input":{"space":space,"id":id,
        "revision":queued["revision"],"action":"advance","op_key":"2".repeat(32)}}),
    );
    let detail = json!({"op":"task.detail","space":space,"id":id});
    let start = Instant::now();
    loop {
        let row = ok(app, &detail);
        if row["state"] == "completed" {
            assert_eq!(row["artifacts"].as_array().unwrap().len(), 2);
            return detail;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "{row}");
        thread::sleep(Duration::from_millis(5));
    }
}

// Independently reconstruct the review digest from the two original delivery
// facts before either caller decides. Do not use the stored evaluation as oracle.
fn original_digest(db: &Connection, row: &Value) -> String {
    let space = row["space"].as_str().unwrap();
    let id = row["id"].as_str().unwrap();
    let raw: String = db
        .query_row(
            "SELECT evidence_json FROM tasks WHERE owner_id=? AND space_id=? AND task_id=?",
            [OWNER, space, id],
            |r| r.get(0),
        )
        .unwrap();
    let mut proofs: Vec<Value> = serde_json::from_str(&raw).unwrap();
    proofs.retain(|p| p["kind"] == "deliverable" && p["acceptance_revision"] == row["attempt"]);
    proofs.sort_by(|a, b| a["evidence_id"].as_str().cmp(&b["evidence_id"].as_str()));
    assert_eq!(proofs.len(), 2);
    for artifact in row["artifacts"].as_array().unwrap() {
        assert!(proofs.iter().any(|p| p["content_hash"] == artifact["hash"]));
    }
    let mut bytes = vec![];
    let mut add = |s: &str| {
        bytes.extend_from_slice(&(s.len() as u32).to_be_bytes());
        bytes.extend_from_slice(s.as_bytes());
    };
    for field in [OWNER, space, id, &row["attempt"].to_string()] {
        add(field);
    }
    for p in proofs {
        add(p["evidence_id"].as_str().unwrap());
        add("review");
        add(space);
        add(p["source"]["resource_ref"].as_str().unwrap());
        add(&p["source"]["revision"].to_string());
        add(&p["source"]["policy_revision"].to_string());
        add(p["content_hash"].as_str().unwrap());
    }
    agent_proto::sha256(&bytes)
}

#[test]
fn center_two_callers_review_one_original_bundle_through_one_writer() {
    for same in [false, true] {
        let profile = Profile::new();
        let mut app = Desktop::start(&profile);
        let space = app.bind(true)["home"].as_str().unwrap().to_owned();
        let id = "3".repeat(32);
        let detail = deliver_pair(&mut app, &space, &id);
        let views = [ok(&mut app, &detail), ok(&mut app, &detail)];
        assert_eq!(views[0]["revision"], views[1]["revision"]);
        assert_eq!(views[0]["hash"], views[1]["hash"]);
        assert_eq!(views[0]["outcome"], "pending");
        let revision = views[0]["revision"].as_i64().unwrap();
        let db = Connection::open_with_flags(
            profile.0.join("project-tasks/tasks.sqlite3"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let proof = original_digest(&db, &views[0]);
        let candidates = agent_proto::digest(&views[0]["artifacts"]);
        let commands = [0,1].map(|index| {
            let row = &views[index];
            let accept = index==0 || same;
            json!({"op":"task.review","space":space,"id":id,"revision":row["revision"],"hash":row["hash"],"accept":accept})
        });
        // Only the pipe frame itself is serialized. Neither caller waits for
        // the other's decision or gets to revise their original request.
        let barrier = Barrier::new(2);
        let transport = Mutex::new(&mut app);
        let ids = thread::scope(|scope| {
            let handles = commands.map(|command| {
                let (go, pipe) = (&barrier, &transport);
                scope.spawn(move || {
                    go.wait();
                    pipe.lock().unwrap().send("tasks", command)
                })
            });
            handles.map(|h| h.join().unwrap())
        });
        let mut replies = HashMap::new();
        for _ in 0..2 {
            let frame = app.receive();
            assert_eq!(frame["lane"], "tasks");
            replies.insert(
                frame["id"].as_str().unwrap().to_owned(),
                frame["payload"].clone(),
            );
        }
        let decided = ok(&mut app, &detail);
        assert_eq!(decided["revision"], revision + 1);
        assert_eq!(decided["hash"], views[0]["hash"]);
        let mut stale = 0;
        for (id, accept) in ids.iter().zip([true, same]) {
            let result = &replies[id];
            if result.get("error").is_some() {
                assert_eq!(result["error"], "ERR_APPROVAL_STALE");
                stale += 1;
            } else {
                assert_eq!(
                    result["ok"]["outcome"],
                    if accept { "accepted" } else { "rejected" }
                );
                assert_eq!(result["ok"]["outcome"], decided["outcome"]);
                assert_eq!(result["ok"]["revision"], revision + 1);
            }
        }
        assert_eq!(stale, if same { 0 } else { 1 });
        let (count, raw): (i64, String) = db
            .query_row(
                "SELECT COUNT(*), MIN(payload_json) FROM feedback_events
             WHERE owner_id=? AND space_id=? AND task_id=? AND event_type='task.review'",
                [OWNER, &space, &id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(count, 1);
        let receipt: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(receipt["candidate_set"], candidates);
        assert_eq!(receipt["evidence_digest"], proof);
        assert_eq!(receipt["outcome"], decided["outcome"]);
        if decided["outcome"] == "accepted" {
            let item = &decided["artifacts"][1];
            let withdraw = json!({"op":"outcome.command","input":{"action":"withdraw","space":space,
                "artifact":item["artifact"],"version":item["version"],"decision":item["decision"],"hash":item["hash"]}});
            let retracted = ok(&mut app, &withdraw);
            assert_eq!(retracted["status"], "withdrawn");
            assert_eq!(ok(&mut app, &withdraw), retracted);
            assert_eq!(
                ok(&mut app, &page(Some(&space)))["rows"][0]["withdrawn"],
                true
            );
            let (original,active):(String,i64) = db.query_row(
                "SELECT json_extract(payload_json,'$.retracts_event_id'),(SELECT count(*) FROM active_artifact_evidence)
                 FROM feedback_events WHERE owner_id=? AND space_id=? AND task_id=? AND event_type='task.review.retract'",
                [OWNER,&space,&id],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
            assert_eq!(receipt["review_id"], original);
            assert_eq!(active, 0);
        }
        drop(db);
        app.close();
    }
}

fn measure_center(
    app: &mut Desktop,
    name: &str,
    request: &Value,
    reviews: impl Iterator<Item = Value>,
    studio: usize,
) {
    let sample = |app: &mut Desktop| {
        let (time, snapshot) = console_load::sample(app, request, studio);
        assert_eq!(snapshot["coverage"], "full");
        assert_eq!(snapshot.get("watch").is_some(), name == "single");
        (time, snapshot)
    };
    for _ in 0..5 {
        sample(app);
    }
    let baseline = sample(app).1["counts"]["ended"].as_u64().unwrap();
    let warm = (0..40).map(|_| sample(app).0).collect();
    let mut times = vec![];
    for (i, write) in reviews.take(40).enumerate() {
        // Queue both requests before receiving either reply. This measures
        // same-writer contention including the review ahead of the read.
        let start = Instant::now();
        let review_id = app.send("tasks", write);
        let page_id = app.send("tasks", request.clone());
        let review = app.receive();
        let page = app.receive();
        times.push(start.elapsed().as_micros());
        assert_eq!(review["id"], review_id);
        assert_eq!(review["payload"]["ok"]["outcome"], "accepted");
        assert_eq!(page["id"], page_id);
        let result = &page["payload"]["ok"];
        assert_eq!(result["coverage"], "full", "{page}");
        assert_eq!(result["rows"].as_array().unwrap().len(), 50);
        assert_eq!(result["counts"]["all"], 1002);
        assert_eq!(result["counts"]["active"], 2);
        assert_eq!(result["counts"]["ended"], baseline + i as u64 + 1);
    }
    assert_eq!(times.len(), 40);
    let warm = console_load::report(&format!("center-{name}-warm"), warm);
    let queued = console_load::report(&format!("center-{name}-queued-review"), times);
    assert!(
        warm <= 300_000 && queued <= 300_000,
        "{name} warm={warm}µs queued={queued}µs"
    );
}

#[test]
#[ignore = "release-only B1 1000-task pipe measurements"]
fn center_latency() {
    for across in [false, true] {
        let profile = Profile::new();
        let (seed, home, ready) = console_load::seed(&profile, 1000, across.then_some(OTHER));
        drop(seed);
        let mut app = Desktop::start(&profile);
        let features = ok(&mut app, &json!({"op":OPEN,"owner":OWNER,"create":false}));
        assert!(features["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "task_center_read_v1"));
        let mut reviews = ready.iter().enumerate().map(|(n, task)| {
            let space = if across && n % 2 == 1 { OTHER } else { &home };
            review(space, task, true)
        });
        if across {
            let request = page(None);
            let both = ok(&mut app, &request);
            assert_eq!(both["scopes"].as_array().unwrap().len(), 2);
            for project in [OTHER, &home] {
                assert!(both["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r["space"] == project));
            }
            measure_center(&mut app, "cross", &request, reviews, 0);
        } else {
            let request = page(Some(&home));
            measure_center(&mut app, "single", &request, &mut reviews, 0);
            let mut through_refresh = vec![];
            for (i, write) in reviews.by_ref().take(20).enumerate() {
                let watched = ok(&mut app, &request);
                let sub = open_watch(&mut app, &watched);
                let start = Instant::now();
                let result = reset_after(&mut app, &watched, &sub, "tasks", write);
                assert_eq!(result["ok"]["outcome"], "accepted");
                let updated = ok(&mut app, &request);
                through_refresh.push(start.elapsed().as_micros());
                assert_eq!(updated["counts"]["ended"], 41 + i);
            }
            assert!(
                console_load::report("center-review-through-reread", through_refresh) <= 1_000_000
            );
            for n in 0..20 {
                let id = app.send(
                    "studio",
                    json!({"op":"note","name":format!("说明{n}.md"),"text":"A".repeat(4096)}),
                );
                let reply = app.receive();
                assert_eq!(reply["id"], id);
                assert!(reply["payload"]["ok"].is_object(), "{reply}");
            }
            measure_center(&mut app, "studio", &request, reviews, 8);
        }
        app.close();
    }
}
