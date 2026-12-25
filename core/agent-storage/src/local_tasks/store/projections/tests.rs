use super::*;
use crate::studio::Studio;
use agent_proto::workspace::Product;
use std::{fs, path::PathBuf};

const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

struct Profile(PathBuf);
impl Profile {
    fn new() -> Self {
        let mut id = [0; 16];
        getrandom::getrandom(&mut id).unwrap();
        let path = std::env::temp_dir().join(format!("view-{}", sha256(&id)));
        fs::create_dir(&path).unwrap();
        fs::create_dir(path.join("project-tasks")).unwrap();
        Self(path)
    }
    fn open(&self) -> Store {
        Store::open(&self.0.join("project-tasks/tasks.sqlite3"), OWNER, true).unwrap()
    }
    fn studio(&self) -> Connection {
        let file = self.0.join("studio.sqlite3");
        let inputs = ["旧版可留空", "新版可留空", "相邻文件不属于选区"]
            .into_iter()
            .enumerate()
            .map(|(n, text)| {
                (
                    Product {
                        name: format!("source{n}.txt"),
                        bytes: text.as_bytes().to_vec(),
                        mime: "text/plain".into(),
                    },
                    40. + n as f64 * 320.,
                    20.,
                )
            })
            .collect();
        drop(Studio::open(&file, inputs).unwrap());
        Connection::open(file).unwrap()
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        for file in ["project-tasks/tasks.sqlite3", "studio.sqlite3"] {
            for extra in ["", "-wal", "-shm", "-journal"] {
                let _ = fs::remove_file(self.0.join(format!("{file}{extra}")));
            }
        }
        let _ = fs::remove_dir(self.0.join("project-tasks"));
        let _ = fs::remove_dir(&self.0);
    }
}

fn space() -> String {
    project_id(OWNER)
}
fn view(db: &mut Store, board: i64, revision: i64, mut command: Value) -> Result<Value> {
    command["space"] = json!(space());
    command["board"] = json!(board);
    command["revision"] = json!(revision);
    db.projections(command)
}
fn sync(db: &mut Store, board: i64, revision: i64) -> Value {
    view(
        db,
        board,
        revision,
        json!({"action":"sync","exists":true,"writable":true}),
    )
    .unwrap()
}
fn import(db: &mut Store, id: i64) {
    let mut input =
        json!({"action":"preview","space":space(),"kind":"asset","id":id.to_string(),"version":1});
    let preview = db.transition(input.clone()).unwrap();
    input["action"] = json!("import");
    input["receipt"] = preview["receipt"].clone();
    assert_eq!(db.transition(input).unwrap()["mapped"], true)
}
fn pick(db: &mut Store, items: Value) -> Result<Value> {
    view(
        db,
        1,
        1,
        json!({"action":"sources","layout":1,"items":items}),
    )
}
fn select(db: &mut Store, d: &Draft, items: Value, backfill: bool) -> Result<Value> {
    view(
        db,
        1,
        1,
        json!({"action":"select","layout":1,"task":d.id,"session":d.session,
        "items":items,"backfill":backfill}),
    )
}
fn input(db: &mut Store, n: usize, sources: Value, action: &str) -> Draft {
    with_sources(db, n, sources, action, 0)
}
fn with_sources(db: &mut Store, n: usize, sources: Value, action: &str, prefix: usize) -> Draft {
    let goal = match action {
        "patch" => "对比两个版本并生成差异补丁",
        "report" => "生成资料报告",
        _ => "核对数量；准备资料",
    };
    with_goal(db, n, sources, action, prefix, goal)
}
fn with_goal(
    db: &mut Store,
    n: usize,
    sources: Value,
    action: &str,
    prefix: usize,
    goal: &str,
) -> Draft {
    let local = sources.as_array().unwrap()[prefix..].to_vec();
    let id = format!("{n:032x}");
    let session = format!("{:032x}", n + 100);
    let version = db
        .write_session(
            serde_json::from_value(json!({
                "id":session,"space":space(),"generation":0,"goal":"","model":"auto",
                "kind":if local.is_empty(){""}else{action},"sources":local,
                "message":{"goal":goal,"response":"请复核","edit":false}
            }))
            .unwrap(),
        )
        .unwrap();
    serde_json::from_value(json!({
        "id":id,"space":space(),"session":session,"generation":version,"revision":1,"goal":goal,
        "action":action,"mode":if action=="patch"{"coding"}else{"work"},"sources":sources
    }))
    .unwrap()
}
fn advance(db: &mut Store, queued: &Value) -> Result<Value> {
    db.control(
        serde_json::from_value(json!({
            "space":space(),"id":queued["id"],"revision":queued["revision"],"action":"advance",
            "op_key":format!("{:032x}",queued["id"].as_str().unwrap().parse::<i64>().unwrap()+500)
        }))
        .unwrap(),
    )
}
fn run(db: &mut Store, d: &Draft) -> (String, Value) {
    let preview = db.preview(d).unwrap();
    let digest = preview["digest"].as_str().unwrap().to_owned();
    let queued = db.submit(d, &digest).unwrap();
    assert_eq!(queued["spent"], 0);
    let task = advance(db, &queued).unwrap();
    assert_eq!(task["state"], "completed");
    assert_eq!(task["spent"], 1);
    (digest, task)
}
fn review(db: &mut Store, task: &Value, accept: bool) -> Result<Value> {
    db.review(
        &space(),
        task["id"].as_str().unwrap(),
        task["revision"].as_i64().unwrap(),
        task["hash"].as_str().unwrap(),
        accept,
    )
}
fn attach(layout: i64, key: i64, reference: &Value) -> Value {
    json!({"action":"attach","layout":layout,"ref":reference,"key":format!("{key:032x}"),"x":48,"y":640})
}

#[test]
fn selection_matches_live_versions_and_cannot_be_retargeted() {
    let profile = Profile::new();
    let mut db = profile.open();
    let studio = profile.studio();
    let state = sync(&mut db, 1, 1);
    assert_eq!(state["layout"], 1);
    assert_eq!(pick(&mut db, json!([1])), Err(DENIED));
    for id in 1..=3 {
        import(&mut db, id)
    }
    assert_eq!(pick(&mut db, json!([1, 1])), Err(STALE));
    assert_eq!(pick(&mut db, json!([99])), Err(STALE));
    assert_eq!(
        view(
            &mut db,
            1,
            1,
            json!({"action":"sources","layout":1,"items":[1],"extra":"bad"})
        ),
        Err(INVALID)
    );
    let chosen = pick(&mut db, json!([2, 1])).unwrap();
    assert_eq!(chosen["sources"][0]["text"], "新版可留空");
    assert_eq!(chosen["sources"][1]["text"], "旧版可留空");
    assert!(!chosen.to_string().contains("相邻"));
    let mut sources = chosen["sources"].clone();
    sources
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"extra.txt","text":"手动追加"}));
    let mut d = with_sources(&mut db, 1, sources.clone(), "report", 2);
    assert!(db.preview(&d).is_err());
    let plain = input(&mut db, 3, sources, "report");
    let base = db.preview(&plain).unwrap();
    let mut forged = chosen["items"].clone();
    forged[0]["hash"] = json!(sha256(b"forged"));
    assert_eq!(select(&mut db, &d, forged, false), Err(STALE));
    let mut replaced = chosen["items"].clone();
    replaced[0]["identity"] = chosen["items"][1]["identity"].clone();
    assert_eq!(select(&mut db, &d, replaced, false), Err(STALE));
    let anchor = db
        .console_watch(&d.space, console::all(), None)
        .unwrap()
        .1
        .unwrap();
    let proof = select(&mut db, &d, chosen["items"].clone(), false).unwrap();
    assert!(anchor.watch.check(&db.db).is_err());
    assert!(db
        .console_watch(&d.space, console::all(), None)
        .unwrap()
        .1
        .is_none());
    assert_eq!(
        proof,
        select(&mut db, &d, chosen["items"].clone(), false).unwrap()
    );
    let from_view = db.preview(&d).unwrap();
    let mut legacy = d.clone();
    legacy.generation = None;
    assert!(db.preview(&legacy).is_err());
    assert_ne!(base["digest"], from_view["digest"]);
    assert_eq!(base["criterion"], from_view["criterion"]);
    assert_eq!(base["routing"], from_view["routing"]);
    assert_eq!(from_view["routing"]["privacy"], "local_only");
    assert_eq!(from_view["routing"]["network"], false);
    assert_eq!(from_view["routing"]["billing"], "device");
    for executor in ["inspect", "skill", "write", "chatgpt"] {
        let mut from_board = d.clone();
        let mut from_project = plain.clone();
        from_board.executor = Some(executor.into());
        from_project.executor = Some(executor.into());
        let error = if executor == "chatgpt" {
            "ERR_INPUT_INVALID"
        } else {
            "ERR_EXECUTOR_UNAVAILABLE"
        };
        assert_eq!(db.preview(&from_board), Err(error));
        assert_eq!(db.preview(&from_board), db.preview(&from_project));
    }
    assert_eq!(db.submit(&d, base["digest"].as_str().unwrap()), Err(STALE));
    d.sources.swap(0, 1);
    assert!(db.preview(&d).is_err());
    d.sources.swap(0, 1);
    let changed = pick(&mut db, json!([3])).unwrap();
    assert_eq!(
        select(&mut db, &d, changed["items"].clone(), false),
        Err(STALE)
    );
    assert_eq!(
        db.submit(&d, from_view["digest"].as_str().unwrap()),
        Err(STALE)
    );
    let next = with_sources(&mut db, 2, chosen["sources"].clone(), "report", 2);
    select(&mut db, &next, chosen["items"].clone(), true).unwrap();
    let before = db.preview(&next).unwrap();
    studio
        .execute(
            "UPDATE boards SET revision=2,scene=json_set(scene,'$.nodes',json('[]')) WHERE id=1",
            [],
        )
        .unwrap();
    assert_eq!(
        db.submit(&next, before["digest"].as_str().unwrap()),
        Err(STALE)
    );
    assert_eq!(db.list().unwrap()["tasks"], json!([]));
}

#[test]
fn atomic_outbox_recovers_after_restart_without_reexecution() {
    let profile = Profile::new();
    let mut db = profile.open();
    let studio = profile.studio();
    sync(&mut db, 1, 1);
    for id in 1..=2 {
        import(&mut db, id)
    }
    let selected = pick(&mut db, json!([1, 2])).unwrap();
    let d = with_sources(&mut db, 1, selected["sources"].clone(), "patch", 2);
    assert_eq!(
        db.db
            .query_row("SELECT count(*) FROM session_files", [], |r| r
                .get::<_, usize>(0))
            .unwrap(),
        0
    );
    select(&mut db, &d, selected["items"].clone(), true).unwrap();
    let (digest, task) = run(&mut db, &d);
    drop(db);
    let mut db = profile.open();
    let before = sync(&mut db, 1, 1);
    assert_eq!(before["pending"].as_array().unwrap().len(), 2);
    assert_eq!(before["cards"], json!([]));
    let after = view(&mut db, 1, 1, json!({"action":"deliver","layout":1})).unwrap();
    assert_eq!(after["pending"], json!([]));
    assert_eq!(after["layout"], 2);
    assert_eq!(after["cards"].as_array().unwrap().len(), 2);
    assert_eq!(
        view(&mut db, 1, 1, json!({"action":"deliver","layout":2})).unwrap(),
        after
    );
    assert_eq!(db.submit(&d, &digest).unwrap()["spent"], 1);
    let key = format!("{:032x}", 195);
    let removed = view(
        &mut db,
        1,
        1,
        json!({"action":"remove","node":after["cards"][0]["node"],"key":key,"layout":2}),
    )
    .unwrap();
    assert_eq!(removed["cards"].as_array().unwrap().len(), 1);
    assert_eq!(removed["layout"], 3);
    assert_eq!(
        view(&mut db, 1, 1, json!({"action":"deliver","layout":3})).unwrap(),
        removed
    );
    // Replace the visible version, remove its nodes, then delete the view.
    // Neither operation removes the original assets or their permissions.
    studio
        .execute(
            "INSERT INTO assets(series,version,name,mime,hash,bytes,body,origin)
       VALUES(1,2,'source0.txt','text/plain',?,CAST('updated' AS BLOB),'updated','import')",
            [sha256(b"updated")],
        )
        .unwrap();
    studio
        .execute(
            "UPDATE boards SET revision=2,scene=json_set(scene,'$.nodes',json('[]'))",
            [],
        )
        .unwrap();
    assert_eq!(db.submit(&d, &digest).unwrap()["hash"], task["hash"]);
    studio.execute("DELETE FROM boards", []).unwrap();
    assert_eq!(
        view(
            &mut db,
            1,
            2,
            json!({"action":"sync","exists":false,"writable":false})
        )
        .unwrap()["cards"],
        json!([])
    );
    let saved = review(&mut db, &task, true).unwrap();
    assert_eq!(saved["outcome"], "accepted");
    assert_eq!(db.submit(&d, &digest).unwrap()["spent"], 1);
    assert_eq!(db.list().unwrap()["tasks"].as_array().unwrap().len(), 1);
}

#[test]
fn three_views_share_one_decision_and_do_not_recreate_removed_references() {
    let profile = Profile::new();
    let mut db = profile.open();
    let d = input(&mut db, 1, json!([]), "checklist");
    let (_, task) = run(&mut db, &d);
    assert!(!profile.0.join("studio.sqlite3").exists());
    let mut peer = profile.open();
    let studio = profile.studio();
    for id in 2..=3 {
        studio
            .execute(
                "INSERT INTO boards(id,name,scene) VALUES(?,?,?)",
                params![id, "同名画布", json!(Scene::default()).to_string()],
            )
            .unwrap();
    }
    let artifact = db
        .outcomes(json!({"action":"list","space":space()}))
        .unwrap()["entries"][0]
        .clone();
    let root_ref = json!({"kind":"task","id":d.id});
    let product_ref =
        json!({"kind":"artifact","id":artifact["artifact"],"version":artifact["version"]});
    let session_ref = json!({"kind":"session","id":d.session});
    let status = json!({"action":"status","space":space()});
    let before = db.transition(status.clone()).unwrap();
    for board in 1..=3 {
        let empty = sync(&mut db, board, 1);
        assert_eq!(empty["pending"], json!([]));
        let add_task = attach(1, 1, &root_ref);
        let a = view(&mut db, board, 1, add_task.clone()).unwrap();
        assert_eq!(a["cards"][0]["revision"], task["revision"]);
        assert_eq!(a["cards"][0]["state"], "pending");
        assert_eq!(a, view(&mut peer, board, 1, add_task.clone()).unwrap());
        assert_eq!(
            view(&mut peer, board, 1, attach(1, 1, &session_ref)),
            Err(CONFLICT)
        );
        assert_eq!(
            view(&mut peer, board, 1, attach(1, 2, &product_ref)),
            Err(STALE)
        );
        let b = view(&mut db, board, 1, attach(2, 2, &product_ref)).unwrap();
        assert_eq!(b["cards"][1]["ref"], product_ref);
        assert_eq!(b["cards"][1]["state"], "pending");
        let c = view(&mut db, board, 1, attach(3, 3, &session_ref)).unwrap();
        assert_eq!(c["cards"].as_array().unwrap().len(), 3);
        let moved = view(
            &mut db,
            board,
            1,
            json!({"action":"move","layout":4,"node":b["cards"][1]["node"],
            "key":format!("{:032x}",4),"x":-240,"y":-288}),
        )
        .unwrap();
        assert_eq!(moved["cards"][1]["x"], -240.0);
        assert_eq!(moved["cards"][1]["ref"], product_ref);
    }
    assert_eq!(before, db.transition(status.clone()).unwrap());
    // Both connections use one revision. Only one side can record the decision.
    let page = db.console_snapshot(&space(), console::all(), None).unwrap();
    assert_eq!(page["counts"]["all"], 1);
    assert_eq!(page["rows"][0]["id"], d.id);
    let approved = review(&mut peer, &task, true).unwrap();
    assert_eq!(
        db.console_detail(&space(), console::all(), console::first(&page), &d.id),
        Err("ERR_CONSOLE_STALE")
    );
    assert_eq!(review(&mut db, &task, false), Err(STALE));
    let accepted = db.transition(status.clone()).unwrap();
    for board in 1..=3 {
        let latest = sync(&mut db, board, 1);
        assert_eq!(latest["cards"][0]["state"], "accepted");
        assert_eq!(latest["cards"][0]["revision"], approved["revision"]);
        assert_eq!(latest["cards"][1]["state"], "accepted");
        let mut removed = latest.clone();
        for i in 0..3 {
            removed = view(
                &mut db,
                board,
                1,
                json!({"action":"remove","layout":removed["layout"],
                "key":format!("{:032x}",10+i),"node":latest["cards"][i]["node"]}),
            )
            .unwrap();
        }
        assert_eq!(removed["cards"], json!([]));
        assert_eq!(
            view(&mut peer, board, 1, attach(1, 1, &root_ref)).unwrap(),
            removed
        );
        assert_eq!(
            view(&mut peer, board, 1, attach(2, 2, &product_ref)).unwrap(),
            removed
        );
        studio
            .execute("DELETE FROM boards WHERE id=?", [board])
            .unwrap();
        view(
            &mut peer,
            board,
            1,
            json!({"action":"sync","exists":false,"writable":false}),
        )
        .unwrap();
        assert!(view(&mut peer, board, 1, attach(1, 1, &root_ref)).is_err());
    }
    drop(db);
    let mut db = profile.open();
    assert_eq!(accepted, db.transition(status).unwrap());
    assert_eq!(db.list().unwrap()["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(db.detail(&space(), &d.id).unwrap()["hash"], task["hash"]);
    assert_eq!(
        db.open_session(&space(), &d.session, None).unwrap()["turns"][0]["task"],
        d.id
    );
    let products = db
        .outcomes(json!({"action":"list","space":space()}))
        .unwrap();
    assert_eq!(products["entries"][0]["status"], "accepted");
    // Numeric id reuse after deletion must not resurrect the old namespace.
    studio
        .execute(
            "INSERT INTO boards(id,name,scene) VALUES(1,?,?)",
            params!["同名画布", json!(Scene::default()).to_string()],
        )
        .unwrap();
    assert_eq!(
        view(
            &mut db,
            1,
            1,
            json!({"action":"sync","exists":true,"writable":true})
        ),
        Err(DENIED)
    );
}

#[test]
fn layout_conflict_never_overwrites_or_resubmits() {
    let profile = Profile::new();
    let mut db = profile.open();
    let studio = profile.studio();
    let d = input(&mut db, 1, json!([]), "checklist");
    sync(&mut db, 1, 1);
    select(&mut db, &d, json!([]), true).unwrap();
    let (_, task) = run(&mut db, &d);
    // Studio changes its own scene before the projection worker runs.
    studio
        .execute("UPDATE boards SET revision=2 WHERE id=1", [])
        .unwrap();
    assert_eq!(
        view(&mut db, 1, 1, json!({"action":"deliver","layout":1})),
        Err(STALE)
    );
    let current = sync(&mut db, 1, 2);
    assert_eq!(current["pending"][0]["conflict"], true);
    let state = view(&mut db, 1, 2, json!({"action":"deliver","layout":1})).unwrap();
    assert_eq!(state, current);
    let target = &current["pending"][0]["ref"];
    let paused = view(
        &mut db,
        1,
        2,
        json!({"action":"sync","exists":true,"writable":false}),
    )
    .unwrap();
    assert_eq!(paused["layout"], 2);
    assert_eq!(view(&mut db, 1, 2, attach(2, 23, target)), Err(DENIED));
    let restored = sync(&mut db, 1, 2);
    assert_eq!(restored["pending"][0]["conflict"], true);
    // Only an explicit new placement may resolve the conflict.
    let manual = view(&mut db, 1, 2, attach(3, 24, target)).unwrap();
    assert_eq!(manual["layout"], 4);
    assert_eq!(manual["pending"], json!([]));
    assert_eq!(manual["cards"][0]["ref"], *target);
    assert_eq!(db.detail(&space(), &d.id).unwrap()["spent"], task["spent"]);
    let other = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    db.create_space(other, "同名项目").unwrap();
    assert_eq!(
        db.projections(json!({"action":"sync","space":other,"board":1,
        "revision":2,"exists":true,"writable":true})),
        Err(DENIED)
    );
    db.db
        .execute(
            "UPDATE sessions SET state='closed' WHERE session_id=?",
            [&d.session],
        )
        .unwrap();
    assert_eq!(sync(&mut db, 1, 2)["cards"], json!([]));
    assert!(view(&mut db, 1, 2, attach(4, 25, target)).is_err());
}

#[test]
fn deletion_of_a_destination_never_reopens_a_job_or_loses_a_delivery() {
    let profile = Profile::new();
    let mut db = profile.open();
    let studio = profile.studio();
    sync(&mut db, 1, 1);
    let d = input(&mut db, 1, json!([]), "checklist");
    select(&mut db, &d, json!([]), true).unwrap();
    let preview = db.preview(&d).unwrap();
    let digest = preview["digest"].as_str().unwrap();
    let queued = db.submit(&d, digest).unwrap();
    studio.execute("DELETE FROM boards", []).unwrap();
    view(
        &mut db,
        1,
        1,
        json!({"action":"sync","exists":false,"writable":false}),
    )
    .unwrap();
    let task = advance(&mut db, &queued).unwrap();
    assert_eq!(task["state"], "completed");
    assert_eq!(review(&mut db, &task, true).unwrap()["outcome"], "accepted");
    assert_eq!(db.submit(&d, digest).unwrap()["spent"], 1);
    assert!(view(&mut db, 1, 1, json!({"action":"deliver","layout":1})).is_err());
    assert_eq!(
        studio
            .query_row("SELECT count(*) FROM boards", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        studio
            .query_row("SELECT count(*) FROM jobs", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        db.db
            .query_row("SELECT count(*) FROM deliverables", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        db.db
            .query_row("SELECT count(*) FROM projection_nodes", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn poster_is_opt_in_and_uses_identical_inputs_with_or_without_a_board() {
    let profile = Profile::new();
    let mut db = profile.open();
    let goal = "海报：出发 & 返程";
    let mut plain = with_goal(&mut db, 1, json!([]), "checklist", 0, goal);
    plain.executor = Some("poster".into());
    assert_eq!(db.preview(&plain), Err("ERR_EXECUTOR_UNAVAILABLE"));
    let configure = |db: &mut Store, revision: i64, poster: bool| {
        db.context(json!({"action":"set","space":space(),"revision":revision,
        "settings":{"poster":poster,"model":"off","inspector":false,"skill":false,"required":"","no_model":true}})).unwrap()
    };
    assert_eq!(configure(&mut db, 1, true)["revision"], 2);
    plain.policy = Some(2);
    let (_, task) = run(&mut db, &plain);
    assert_eq!(task["filename"], "poster.svg");
    assert_eq!(task["routing"]["network"], false);
    assert_eq!(task["routing"]["maxModelCalls"], 0);
    assert!(task["output"].as_str().unwrap().contains("出发 &amp; 返程"));
    assert!(task["output"].as_str().unwrap().contains("本机排版"));
    assert!(!profile.0.join("studio.sqlite3").exists());
    let sources = json!([{"name":"source1.txt","text":"新版可留空"},{"name":"source0.txt","text":"旧版可留空"}]);
    let mut direct = with_goal(&mut db, 2, sources.clone(), "report", 0, goal);
    direct.executor = plain.executor.clone();
    direct.policy = plain.policy;
    let (_, reference) = run(&mut db, &direct);
    assert!(!profile.0.join("studio.sqlite3").exists());
    let studio = profile.studio();
    sync(&mut db, 1, 1);
    import(&mut db, 2);
    import(&mut db, 1);
    let selected = pick(&mut db, json!([2, 1])).unwrap();
    assert_eq!(selected["sources"], sources);
    let mut board = with_goal(&mut db, 3, sources.clone(), "report", 2, goal);
    board.executor = plain.executor.clone();
    board.policy = plain.policy;
    select(&mut db, &board, selected["items"].clone(), true).unwrap();
    let (_, projected) = run(&mut db, &board);
    assert_eq!(projected["hash"], reference["hash"]);
    assert_eq!(projected["routing"], reference["routing"]);
    assert_eq!(projected["output"], reference["output"]);
    assert_eq!(projected["sources"], reference["sources"]);
    let svg = projected["output"].as_str().unwrap();
    assert!(
        svg.contains("source1.txt  ·  source0.txt")
            && !svg.contains("可留空")
            && !svg.contains("source2")
    );
    let cards = view(&mut db, 1, 1, json!({"action":"deliver","layout":1})).unwrap();
    assert_eq!(cards["cards"].as_array().unwrap().len(), 1);
    assert_eq!(cards["cards"][0]["label"], "poster.svg");
    assert_eq!(
        studio
            .query_row("SELECT count(*) FROM jobs", [], |r| r.get::<_, usize>(0))
            .unwrap(),
        0
    );
    let mut old = with_goal(&mut db, 4, sources, "report", 0, goal);
    old.executor = plain.executor;
    old.policy = plain.policy;
    let digest = db.preview(&old).unwrap()["digest"]
        .as_str()
        .unwrap()
        .to_owned();
    configure(&mut db, 2, false);
    assert_eq!(db.submit(&old, &digest), Err(STALE));
    old.policy = Some(3);
    assert_eq!(db.preview(&old), Err("ERR_EXECUTOR_UNAVAILABLE"));
}

// Session drafts see the accepted reference at offset 0. The command must
// rebase it after the fully verified, possibly non-empty board prefix.
fn handoff(db: &mut Store, n: usize, source: &Value, canvas: &[Value]) -> Draft {
    let artifact = &source["artifacts"][0];
    let mut binding = json!({"index":0,"artifact":artifact["artifact"],"version":artifact["version"],
        "hash":artifact["hash"],"decision":artifact["decision"],"purpose":"input"});
    let local = json!({"name":source["filename"],"text":source["output"]});
    let session = format!("{:032x}", n + 100);
    let goal = "根据已验收成果生成报告";
    let version = db
        .write_session(
            serde_json::from_value(json!({"id":session,"space":space(),"generation":0,
        "goal":"","model":"auto","kind":"report","sources":[local],"bindings":[binding],
        "message":{"goal":goal,"response":"请核对","edit":false}}))
            .unwrap(),
        )
        .unwrap();
    binding["index"] = json!(canvas.len());
    let mut sources = canvas.to_vec();
    sources.push(local);
    serde_json::from_value(json!({"id":format!("{n:032x}"),"space":space(),"session":session,"generation":version,
        "revision":1,"mode":"work","goal":goal,"action":"report","sources":sources,"bindings":[binding]})).unwrap()
}

#[test]
fn accepted_handoff_in_both_directions_tracks_live_permission_of_each_version() {
    let profile = Profile::new();
    let mut db = profile.open();
    let home = input(&mut db, 1, json!([]), "checklist");
    let (_, task) = run(&mut db, &home);
    let accepted = review(&mut db, &task, true).unwrap();
    let studio = profile.studio();
    sync(&mut db, 1, 1);
    import(&mut db, 1);
    let input = pick(&mut db, json!([1])).unwrap();
    let mut canvas = handoff(&mut db, 2, &accepted, input["sources"].as_array().unwrap());
    select(&mut db, &canvas, input["items"].clone(), true).unwrap();
    canvas.bindings[0].index = 0;
    assert!(db.preview(&canvas).is_err());
    canvas.bindings[0].index = 1;
    let (_, task) = run(&mut db, &canvas);
    assert_eq!(task["sources"][1]["text"], accepted["output"]);
    let accepted_board = review(&mut db, &task, true).unwrap();
    let direct = handoff(&mut db, 3, &accepted_board, &[]);
    let (_, task) = run(&mut db, &direct);
    let final_task = review(&mut db, &task, true).unwrap();
    assert_eq!(final_task["sources"][0]["text"], accepted_board["output"]);
    assert_eq!(
        db.db
            .query_row("SELECT count(*) FROM session_files", [], |r| r
                .get::<_, usize>(0))
            .unwrap(),
        0
    );
    let new_input = handoff(&mut db, 4, &final_task, &[]);
    let preview = db.preview(&new_input).unwrap();
    let queued = db
        .submit(&new_input, preview["digest"].as_str().unwrap())
        .unwrap();
    let placements = view(&mut db, 1, 1, json!({"action":"deliver","layout":1})).unwrap();
    assert_eq!(placements["cards"].as_array().unwrap().len(), 1);
    let latest = view(
        &mut db,
        1,
        1,
        attach(2, 1, &json!({"kind":"task","id":direct.id})),
    )
    .unwrap();
    assert_eq!(latest["cards"].as_array().unwrap().len(), 2);
    assert_eq!(
        db.db
            .query_row("SELECT count(*) FROM artifact_inputs", [], |r| r
                .get::<_, usize>(0))
            .unwrap(),
        3
    );
    // Revoking the original source hides direct and indirect references. The
    // unrelated first producer remains readable. No descendant is dispatched.
    let before = db.console_snapshot(&space(), console::all(), None).unwrap();
    assert_eq!(before["counts"]["all"], 4);
    studio.execute("DELETE FROM assets WHERE id=1", []).unwrap();
    assert_eq!(
        db.console_detail(
            &space(),
            console::all(),
            console::first(&before),
            &direct.id
        ),
        Err("ERR_CONSOLE_STALE")
    );
    let after = db.console_snapshot(&space(), console::all(), None).unwrap();
    assert_eq!(after["counts"]["all"], 1);
    assert_eq!(after["rows"][0]["id"], home.id);
    drop(db);
    let mut db = profile.open();
    assert!(db.detail(&space(), &canvas.id).is_err());
    assert!(db.detail(&space(), &direct.id).is_err());
    assert_eq!(sync(&mut db, 1, 1)["cards"], json!([]));
    let tasks = db.list().unwrap();
    let visible = tasks["tasks"].as_array().unwrap();
    assert!(visible.iter().any(|row| row["id"] == home.id));
    let sessions = db.sessions(Some(&space()), false, None).unwrap();
    for d in [&canvas, &direct, &new_input] {
        assert!(!visible.iter().any(|row| row["id"] == d.id));
        let row = sessions["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == d.session)
            .unwrap();
        assert_eq!(row["title"], "受限会话");
        assert_eq!(row["summary"], "");
        let session = db.open_session(&space(), &d.session, None).unwrap();
        let turn = &session["turns"][0];
        assert_eq!(turn["refs"], json!([]));
        assert_eq!(turn["restricted"], true);
        assert!(turn["task"].is_null());
        assert_ne!(turn["goal"], d.goal);
    }
    assert!(!db.files().unwrap().to_string().contains("source0"));
    // A deleted asset id reused by a different row, even with the same
    // filename, version and bytes, cannot restore the original proof.
    let text = "旧版可留空";
    studio
        .execute(
            "INSERT INTO assets(id,series,version,name,mime,hash,bytes,body,origin,created)
        VALUES(1,1,1,'source0.txt','text/plain',?,CAST(? AS BLOB),?,'import',1)",
            params![sha256(text.as_bytes()), text, text],
        )
        .unwrap();
    assert!(db.detail(&space(), &canvas.id).is_err());
    assert!(db.detail(&space(), &direct.id).is_err());
    assert!(advance(&mut db, &queued).is_err());
    assert_eq!(
        db.db
            .query_row(
                "SELECT count(*) FROM tool_journal WHERE state='completed'",
                [],
                |r| r.get::<_, usize>(0)
            )
            .unwrap(),
        3
    );
    let entries = db
        .outcomes(json!({"action":"list","space":space()}))
        .unwrap();
    assert_eq!(entries["entries"].as_array().unwrap().len(), 1);
    assert_eq!(entries["entries"][0]["task"], home.id);
}

#[test]
fn generation_change_invalidates_a_preview_but_not_a_committed_selection() {
    let profile = Profile::new();
    let mut db = profile.open();
    let studio = profile.studio();
    sync(&mut db, 1, 1);
    import(&mut db, 1);
    let selected = pick(&mut db, json!([1])).unwrap();
    let mut d = with_sources(&mut db, 1, selected["sources"].clone(), "report", 1);
    select(&mut db, &d, selected["items"].clone(), true).unwrap();
    let preview = db.preview(&d).unwrap();
    let generation=db.write_session(serde_json::from_value(json!({"id":d.session,"space":space(),
        "generation":d.generation,"goal":"下一轮","model":"auto","kind":"","sources":[],"message":null})).unwrap()).unwrap();
    assert_ne!(generation, json!(d.generation));
    assert_eq!(
        db.submit(&d, preview["digest"].as_str().unwrap()),
        Err(STALE)
    );
    d.generation = generation.as_i64();
    assert_eq!(db.preview(&d), Err(STALE));
    assert_eq!(
        select(&mut db, &d, selected["items"].clone(), true),
        Err(STALE)
    );
    let current = with_sources(&mut db, 2, selected["sources"].clone(), "report", 1);
    select(&mut db, &current, selected["items"].clone(), true).unwrap();
    let (receipt, original) = run(&mut db, &current);
    let original_ref = json!({"kind":"task","id":current.id});
    view(&mut db, 1, 1, attach(1, 1, &original_ref)).unwrap();
    let command = |db: &mut Store, row: &Value, op: usize, action: &str| {
        db.control(serde_json::from_value(json!({
        "space":space(),"id":current.id,"revision":row["revision"],"op_key":format!("{op:032x}"),"action":action,
        "hold":(action=="amend").then(||format!("{:032x}",13)),
        "goal":(action=="amend").then_some("生成资料报告，核对版本")
    })).unwrap()).unwrap()
    };
    let held = command(&mut db, &original, 13, "pause");
    assert_eq!(sync(&mut db, 1, 1)["cards"][0]["state"], "paused");
    studio
        .execute(
            "UPDATE boards SET revision=2,scene=json_set(scene,'$.nodes',json('[]'))",
            [],
        )
        .unwrap();
    let amended = command(&mut db, &held, 14, "amend");
    let next = command(&mut db, &amended, 15, "advance");
    assert_eq!(next["attempt"], 2);
    assert_eq!(next["state"], "completed");
    assert_eq!(next["sources"], original["sources"]);
    assert_eq!(db.submit(&current, &receipt).unwrap()["spent"], 2);
    let updated = sync(&mut db, 1, 2);
    assert_eq!(updated["cards"][0]["state"], "pending");
    assert_eq!(updated["cards"][0]["revision"], next["revision"]);
    assert_eq!(updated["cards"][0]["label"], next["goal"]);
    assert_eq!(updated["pending"].as_array().unwrap().len(), 2);
    assert!(updated["pending"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p["conflict"] == true));
}

#[test]
fn parallel_opposite_decisions_have_one_effect_and_one_visible_revision() {
    let profile = Profile::new();
    let mut db = profile.open();
    let mut peer = profile.open();
    let studio = profile.studio();
    studio
        .execute(
            "INSERT INTO boards(id,name,scene) VALUES(2,'核对',?)",
            [json!(Scene::default()).to_string()],
        )
        .unwrap();
    let d = input(&mut db, 1, json!([]), "checklist");
    let (_, task) = run(&mut db, &d);
    for n in 1..=2 {
        sync(&mut db, n, 1);
        view(
            &mut db,
            n,
            1,
            attach(1, n, &json!({"kind":"task","id":d.id})),
        )
        .unwrap();
    }
    let start = std::sync::Barrier::new(2);
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| {
            start.wait();
            review(&mut db, &task, true)
        });
        let b = scope.spawn(|| {
            start.wait();
            review(&mut peer, &task, false)
        });
        (a.join().unwrap(), b.join().unwrap())
    });
    let decided = match (a, b) {
        (Ok(row), Err(STALE)) | (Err(STALE), Ok(row)) => row,
        _ => panic!("expected one committed decision and one stale revision"),
    };
    assert_eq!(
        db.db
            .query_row(
                "SELECT count(*) FROM feedback_events WHERE event_type='task.review'",
                [],
                |r| r.get::<_, usize>(0)
            )
            .unwrap(),
        1
    );
    for n in 1..=2 {
        let projected = sync(&mut db, n, 1);
        assert_eq!(projected["cards"][0]["state"], decided["outcome"]);
        assert_eq!(projected["cards"][0]["revision"], decided["revision"]);
    }
    assert_eq!(db.detail(&space(), &d.id).unwrap()["spent"], 1);
}

#[test]
fn enabled_skill_and_inspector_share_the_direct_route_and_can_skip_backfill() {
    let profile = Profile::new();
    let mut db = profile.open();
    db.context(json!({"action":"set","space":space(),"revision":1,
        "settings":{"poster":false,"model":"off","inspector":true,"skill":true,"required":"","no_model":true}})).unwrap();
    let selected = json!([{"name":"source1.txt","text":"新版可留空"},{"name":"source0.txt","text":"旧版可留空"}]);
    let executors = ["skill", "inspect"];
    let direct: Vec<_> = executors
        .iter()
        .enumerate()
        .map(|(index, executor)| {
            let mut d = input(&mut db, index + 1, selected.clone(), "report");
            d.policy = Some(2);
            d.executor = Some((*executor).into());
            run(&mut db, &d).1
        })
        .collect();
    assert!(!profile.0.join("studio.sqlite3").exists());
    let _studio = profile.studio();
    sync(&mut db, 1, 1);
    import(&mut db, 2);
    import(&mut db, 1);
    let frozen = pick(&mut db, json!([2, 1])).unwrap();
    for (index, executor) in executors.iter().enumerate() {
        let mut d = with_sources(&mut db, index + 3, frozen["sources"].clone(), "report", 2);
        d.policy = Some(2);
        d.executor = Some((*executor).into());
        select(&mut db, &d, frozen["items"].clone(), false).unwrap();
        let (_, result) = run(&mut db, &d);
        for field in [
            "routing",
            "output",
            "filename",
            "criterion",
            "evidence",
            "sources",
            "hash",
        ] {
            assert_eq!(result[field], direct[index][field])
        }
        assert_eq!(result["routing"]["network"], false);
        assert_eq!(result["routing"]["maxModelCalls"], 0);
    }
    assert_eq!(sync(&mut db, 1, 1)["pending"], json!([]));
    assert_eq!(
        db.db
            .query_row("SELECT count(*) FROM projection_deliveries", [], |r| r
                .get::<_, usize>(0))
            .unwrap(),
        0
    );
}

#[test]
fn scoped_project_boards_isolated_from_home_and_each_other() {
    use agent_proto::workspace::{Command, Node, Scene};
    let profile = Profile::new();
    let mut db = profile.open();
    let other = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    db.create_space(other, "商城").unwrap();
    let _seed = profile.studio();
    let mut studio = Studio::open(&profile.0.join("studio.sqlite3"), vec![]).unwrap();
    let created = studio
        .apply(
            Command::Board {
                name: "商城规划".into(),
                space: Some(other.into()),
            },
            |_, _, _, _| unreachable!(),
        )
        .unwrap();
    let board_id = created["result"].as_i64().unwrap();
    let note = studio
        .apply(
            Command::Note {
                name: "商城笔记.md".into(),
                text: "商城需求清单".into(),
                previous: None,
                space: Some(other.into()),
            },
            |_, _, _, _| unreachable!(),
        )
        .unwrap();
    let asset_id = note["result"].as_i64().unwrap();
    // Cross-project placement (home asset #1 onto 商城 board) must be rejected.
    assert!(studio
        .apply(
            Command::Save {
                board: board_id,
                revision: 1,
                scene: Scene {
                    nodes: vec![Node {
                        id: 1,
                        x: 0.,
                        y: 0.,
                        group: None
                    }],
                    ..Scene::default()
                },
            },
            |_, _, _, _| unreachable!(),
        )
        .is_err());
    // Same-project asset placement succeeds.
    studio
        .apply(
            Command::Save {
                board: board_id,
                revision: 1,
                scene: Scene {
                    nodes: vec![Node {
                        id: asset_id,
                        x: 0.,
                        y: 0.,
                        group: None,
                    }],
                    ..Scene::default()
                },
            },
            |_, _, _, _| unreachable!(),
        )
        .unwrap();
    // Legacy home board #1 rejects non-home project.
    assert_eq!(
        db.projections(json!({"space":other,"board":1,"revision":1,"action":"sync","exists":true,"writable":true})),
        Err(DENIED)
    );
    // Scoped board rejects home project.
    assert_eq!(
        db.projections(json!({"space":space(),"board":board_id,"revision":2,"action":"sync","exists":true,"writable":true})),
        Err(DENIED)
    );
    // Scoped board succeeds for its owning project.
    let synced = db
        .projections(json!({"space":other,"board":board_id,"revision":2,"action":"sync","exists":true,"writable":true}))
        .unwrap();
    assert_eq!(synced["space"], other);
    assert_eq!(synced["board"], board_id);
}

#[test]
fn task_center_tests_merged_boards_and_consumed_sources_revalidate() {
    let profile = Profile::new();
    let mut db = profile.open();
    let studio = profile.studio();
    sync(&mut db, 1, 1);
    import(&mut db, 1);
    let selected = pick(&mut db, json!([1])).unwrap();
    let d = with_sources(&mut db, 41, selected["sources"].clone(), "report", 1);
    select(&mut db, &d, selected["items"].clone(), false).unwrap();
    let (_, task) = run(&mut db, &d);
    let artifact = task["artifacts"][0].clone();
    studio
        .execute(
            "INSERT INTO boards(id,name,scene) VALUES(2,'Board 2',?)",
            [json!(Scene::default()).to_string()],
        )
        .unwrap();
    sync(&mut db, 2, 1);
    view(
        &mut db,
        2,
        1,
        attach(
            1,
            1,
            &json!({"kind":"artifact","id":artifact["artifact"],"version":artifact["version"]}),
        ),
    )
    .unwrap();
    let center = |source: &str, board: Option<i64>| {
        let reader = db.center_reader().unwrap();
        let (p,w)=reader.page(serde_json::from_value(json!({"space":space(),"mode":"all","source":source,"board":board,"group":"all","query":""})).unwrap()).unwrap();
        assert!(w.is_none());
        p
    };
    let first = center("all", None);
    assert_eq!(first["coverage"], "full", "{first}");
    assert_eq!(first["counts"]["all"], 1);
    assert_eq!(first["rows"][0]["boards"], json!([1, 2]));
    assert_eq!(center("board", Some(2))["counts"]["acceptance"], 1);
    assert_eq!(center("conversation", None)["counts"]["all"], 0);
    studio.execute("DELETE FROM boards WHERE id=1", []).unwrap();
    let removed = center("removed", None);
    assert_eq!(removed["rows"][0]["id"], d.id);
    assert_eq!(removed["rows"][0]["boards"], json!([2]));
    studio.execute("DELETE FROM assets WHERE id=1", []).unwrap();
    assert_eq!(center("all", None)["rows"], json!([]));
    assert_eq!(db.list().unwrap()["tasks"], json!([]));
}
