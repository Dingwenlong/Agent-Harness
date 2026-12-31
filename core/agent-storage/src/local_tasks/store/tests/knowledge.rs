use super::*;
mod versions;
use crate::studio::Studio;
use agent_proto::workspace::{AtomDecision, AtomKind, Command, LibraryDraft};

// The task service resolves only the active profile's adjacent Studio database.
struct Profile(PathBuf);
impl Profile {
    fn new() -> Self {
        let mut nonce = [0u8; 16];
        getrandom::getrandom(&mut nonce).unwrap();
        let path = std::env::temp_dir().join(format!("ct-citations-{}", sha256(&nonce)));
        std::fs::create_dir(&path).unwrap();
        std::fs::create_dir(path.join("project-tasks")).unwrap();
        Self(path)
    }
    fn open(&self) -> (Store, Studio, Draft) {
        let mut db = Store::open(&self.0.join("project-tasks/tasks.sqlite3"), OWNER, true).unwrap();
        let studio = Studio::open(&self.0.join("studio.sqlite3"), vec![]).unwrap();
        let mut d = draft();
        let g = sessions::head(&db.db, OWNER, &d.space, &d.session)
            .unwrap()
            .0;
        d.generation = db
            .write_session(writing(&d.space, &d.session, g, "", Some((&d.goal, false))))
            .unwrap()
            .as_i64();
        (db, studio, d)
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        drop(Temp(self.0.join("project-tasks/tasks.sqlite3")));
        drop(Temp(self.0.join("studio.sqlite3")));
        let _ = std::fs::remove_dir(self.0.join("project-tasks"));
        let _ = std::fs::remove_dir(&self.0);
    }
}

fn note(studio: &mut Studio, text: &str, previous: Option<i64>) -> i64 {
    studio
        .apply(
            Command::Note {
                name: "备货规范.md".into(),
                text: format!("# 备货规范\n{text}"),
                previous,
                space: None,
            },
            |_, _, _, _| unreachable!(),
        )
        .unwrap()["result"]
        .as_i64()
        .unwrap()
}

fn propose(studio: &mut Studio, scope: &str, text: &str, source: i64) -> Value {
    propose_named(studio, scope, text, source, "备货要求")
}
fn propose_named(studio: &mut Studio, scope: &str, text: &str, source: i64, name: &str) -> Value {
    studio
        .library(Command::LibraryPropose {
            scope: scope.into(),
            generator: "local".into(),
            edit: None,
            drafts: vec![LibraryDraft {
                name: name.into(),
                aliases: vec![],
                kind: AtomKind::Rule,
                body: text.into(),
                source,
                quote: text.into(),
            }],
        })
        .unwrap();
    studio
        .library(Command::LibraryList {
            scope: scope.into(),
        })
        .unwrap()[0]
        .clone()
}

fn approve(studio: &mut Studio, atom: &Value) -> String {
    let list = studio
        .library(Command::LibraryReview {
            scope: atom["scope"].as_str().unwrap().into(),
            ids: vec![atom["id"].as_i64().unwrap()],
            decision: AtomDecision::Approve,
        })
        .unwrap();
    assert_eq!(list[0]["state"], "active");
    list[0]["seal"].as_str().unwrap().into()
}

#[test]
fn project_and_personal_citations_survive_execution_and_acceptance() {
    let profile = Profile::new();
    let (mut db, mut studio, mut d) = profile.open();
    for (scope, body) in [
        (&d.space[..], "库存低于10件时补货。"),
        ("personal", "每次补货前核实价格。"),
    ] {
        let id = note(&mut studio, body, None);
        let atom = propose(&mut studio, scope, body, id);
        d.knowledge.push(approve(&mut studio, &atom));
    }
    let preview = db.preview(&d).unwrap();
    let refs = &preview["routing"]["knowledge"];
    assert_eq!(refs[0]["seal"], d.knowledge[0]);
    assert_eq!(refs[0]["location"], "第 2 行");
    assert_eq!(refs[1]["scope"], "personal");
    let row = db.submit(&d, preview["digest"].as_str().unwrap()).unwrap();
    assert_eq!(row["state"], "queued");
    assert_eq!(row["routing"]["knowledge"], *refs);
    drop(db);
    let mut db = Store::open(&profile.0.join("project-tasks/tasks.sqlite3"), OWNER, false).unwrap();
    let result = db.control(control(&row, "advance", 1)).unwrap();
    let output = result["output"].as_str().unwrap();
    assert!(output.contains("库存低于10件时补货。") && output.contains("每次补货前核实价格。"));
    assert!(output.contains("备货规范.md · v1"));
    assert_eq!(result["outcome"], "pending");
    let accepted = db
        .review(
            &d.space,
            &d.id,
            result["revision"].as_i64().unwrap(),
            result["hash"].as_str().unwrap(),
            true,
        )
        .unwrap();
    assert_eq!(accepted["outcome"], "accepted");
    assert_eq!(accepted["routing"]["knowledge"], *refs);
    note(
        &mut studio,
        "库存低于20件时补货。",
        refs[0]["source"].as_i64(),
    );
    let history = db.detail(&d.space, &d.id).unwrap();
    assert_eq!(history["routing"]["knowledge"], *refs);
    assert_eq!(history["output"], output);
}

#[test]
fn candidate_other_project_and_replaced_source_cannot_authorize_a_task() {
    let profile = Profile::new();
    let (mut db, mut studio, mut d) = profile.open();
    db.create_space(OTHER, "其他项目").unwrap();
    let body = "库存低于10件时补货。";
    let id = note(&mut studio, body, None);
    let other = propose(&mut studio, OTHER, body, id);
    d.knowledge = vec![approve(&mut studio, &other)];
    assert_eq!(db.preview(&d), Err(STALE));
    let atom = propose(&mut studio, &d.space, body, id);
    d.knowledge = vec![atom["seal"].as_str().unwrap().into()];
    assert_eq!(db.preview(&d), Err(STALE));
    d.knowledge = vec![approve(&mut studio, &atom)];
    let preview = db.preview(&d).unwrap();
    let token = preview["digest"].as_str().unwrap();
    let mut altered = d.clone();
    altered.knowledge.clear();
    assert_eq!(db.submit(&altered, token), Err(STALE));
    note(&mut studio, "库存低于20件时补货。", Some(id));
    assert_eq!(db.preview(&d), Err(STALE));
    assert_eq!(db.submit(&d, token), Err(STALE));
    assert_eq!(db.list().unwrap()["tasks"], json!([]));
}

#[test]
fn replacing_an_approved_rule_invalidates_the_queued_attempt() {
    let profile = Profile::new();
    let (mut db, mut studio, mut d) = profile.open();
    let body = "库存低于10件时补货。";
    let id = note(&mut studio, body, None);
    let atom = propose(&mut studio, &d.space, body, id);
    d.knowledge = vec![approve(&mut studio, &atom)];
    let preview = db.preview(&d).unwrap();
    let row = db.submit(&d, preview["digest"].as_str().unwrap()).unwrap();
    let replacement = "库存低于20件时补货。";
    let id = note(&mut studio, replacement, None);
    let v2 = propose(&mut studio, &d.space, replacement, id);
    assert_eq!(v2["version"], 2);
    approve(&mut studio, &v2);
    assert_eq!(db.control(control(&row, "advance", 1)), Err(STALE));
    assert_eq!(db.detail(&d.space, &d.id).unwrap()["spent"], 0);
    assert_eq!(db.files().unwrap(), json!([]));
}

#[test]
fn explicit_knowledge_seals_survive_restart_without_substitution_or_truncation() {
    // No event consumer. A new revision is usable only after explicit selection.
    let profile = Profile::new();
    let (mut db, mut studio, mut d) = profile.open();
    db.upgrade_test_v9().unwrap();
    db.upgrade_test_v10().unwrap();
    db.upgrade_test_v11().unwrap();
    let first = "库存低于10件时补货。";
    let id = note(&mut studio, first, None);
    let atom = propose(&mut studio, &d.space, first, id);
    d.knowledge = vec![approve(&mut studio, &atom)];
    let submit = |db: &mut Store, d: &Draft| {
        let p = db.preview(d).unwrap();
        db.submit(d, p["digest"].as_str().unwrap()).unwrap()
    };
    let v1 = submit(&mut db, &d);
    let second = "库存低于20件时补货。";
    let id = note(&mut studio, second, None);
    let atom = propose(&mut studio, &d.space, second, id);
    let mut next = d.clone();
    // A newer candidate is visible but unapproved. Neither selecting it
    // explicitly nor mixing it into a still-valid v1 route is authorized.
    next.knowledge = vec![atom["seal"].as_str().unwrap().to_owned()];
    assert_eq!(
        context::base_route(db.executors, &db.db, OWNER, &next),
        Err(STALE)
    );
    next.knowledge.extend(d.knowledge.iter().cloned());
    assert_eq!(
        context::base_route(db.executors, &db.db, OWNER, &next),
        Err(STALE)
    );
    assert_eq!(
        context::base_route(db.executors, &db.db, OWNER, &d).unwrap()["knowledge"][0]["seal"],
        d.knowledge[0]
    );
    next.knowledge = vec![approve(&mut studio, &atom)];
    assert_ne!(next.knowledge, d.knowledge);
    assert_eq!(db.control(control(&v1, "advance", 101)), Err(STALE));
    next.id = format!("{:032x}", 201);
    next.session = OTHER.into();
    next.generation = db
        .write_session(writing(
            &next.space,
            &next.session,
            0,
            "",
            Some((&next.goal, false)),
        ))
        .unwrap()
        .as_i64();
    let v2 = submit(&mut db, &next);
    drop(db);
    let reopen = || {
        Store::existing(
            &profile.0.join("project-tasks/tasks.sqlite3"),
            OWNER,
            crate::local_tasks::test_executors(),
        )
        .unwrap()
    };
    let mut db = reopen();
    for (row, version, seal) in [(&v1, 1, &d.knowledge[0]), (&v2, 2, &next.knowledge[0])] {
        let detail = db.detail(&d.space, row["id"].as_str().unwrap()).unwrap();
        assert_eq!(detail["routing"]["knowledge"][0]["version"], version);
        assert_eq!(detail["routing"]["knowledge"][0]["seal"], seal.as_str());
    }
    assert_eq!(db.control(control(&v1, "advance", 102)), Err(STALE));
    let out = db.control(control(&v2, "advance", 103)).unwrap();
    assert!(out["output"].as_str().unwrap().contains(second));
    assert!(!out["output"].as_str().unwrap().contains(first));
    // Exercise the actual Studio cap with six independent, current seals.
    for i in 1..=5 {
        let text = format!("核对第{i}项记录。");
        let id = note(&mut studio, &text, None);
        let atom = propose_named(&mut studio, &d.space, &text, id, &format!("核对规范{i}"));
        next.knowledge.push(approve(&mut studio, &atom));
        let route = context::base_route(db.executors, &db.db, OWNER, &next);
        if i < 5 {
            assert_eq!(route.unwrap()["knowledge"].as_array().unwrap().len(), i + 1);
        } else {
            assert_eq!(route, Err(STALE));
        }
    }
    next.knowledge.truncate(1);
    next.executor = Some("skill".into());
    next.action = "report".into();
    for (r, on) in [(1, true), (2, false)] {
        db.context(json!({"action":"set","space":next.space,"revision":r,
            "settings":{"model":"off","no_model":false,"skill":on,"inspector":false,"required":""}})).unwrap();
        next.policy = Some(r + 1);
        if on {
            assert_eq!(
                context::base_route(db.executors, &db.db, OWNER, &next).unwrap()["knowledge"][0]
                    ["version"],
                2
            );
        }
    }
    drop(db);
    let db = reopen();
    assert_eq!(
        context::base_route(db.executors, &db.db, OWNER, &next),
        Err("ERR_EXECUTOR_UNAVAILABLE")
    );
    // Even an available route loses access to the explicitly retired rule.
    // A completed receipt does not become a fresh citation permit.
    let mut available = next.clone();
    available.executor = None;
    available.action = "checklist".into();
    assert_eq!(
        context::base_route(db.executors, &db.db, OWNER, &available).unwrap()["knowledge"][0]
            ["version"],
        2
    );
    studio
        .library(Command::LibraryReview {
            scope: d.space.clone(),
            ids: vec![atom["id"].as_i64().unwrap()],
            decision: AtomDecision::Retire,
        })
        .unwrap();
    assert_eq!(
        context::base_route(db.executors, &db.db, OWNER, &available),
        Err(STALE)
    );
    assert_eq!(db.detail(&d.space, &d.id).unwrap()["spent"], 0);
    assert_eq!(
        db.detail(&d.space, &next.id).unwrap()["output"],
        out["output"]
    );
}
