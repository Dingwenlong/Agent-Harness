//! The same frozen CTSK 10 trial must obey current authorization on both
//! sides of the migration, even when the original config has no methods key.
use super::*;
use crate::local_tasks::authority::{nonce, ExecutionAuthority};
use std::sync::{atomic::AtomicBool, Arc};

const NOW: i64 = 1_890_000_000_000;

pub(super) fn delegate(s: &mut Store, space: &str, bot: &str, n: i64) -> String {
    let sid = format!("{n:032x}");
    let goal = "核实库存；整理物料";
    let generation = s
        .write_session(
            serde_json::from_value(json!({"space":space,"id":sid,"generation":0,
                "goal":goal,"model":"auto","kind":"","sources":[],"message":null}))
            .unwrap(),
        )
        .unwrap();
    bots::call(
        s,
        Some(space),
        json!({"action":"assignment.request","session":sid,
        "bot_id":bot,"generation":generation,"version":1,"expected":1,"goal":goal}),
    );
    s.workers.join().unwrap();
    let id: String =
        s.db.query_row(
            "SELECT task_id FROM assignment WHERE session_id=?",
            [sid],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(s.detail(space, &id).unwrap()["state"], "completed");
    id
}

pub(super) fn accept(s: &mut Store, space: &str, task: &str) -> Result<Value> {
    let row = s.detail(space, task)?;
    s.review(
        space,
        task,
        row["revision"].as_i64().unwrap(),
        row["hash"].as_str().unwrap(),
        true,
    )
}

#[test]
fn legacy_binding_rechecks_old_and_new_assignments_after_grant_tightening() {
    for restriction in ["disable", "remove", "private"] {
        let profile = Profile::new();
        let mut s = profile.open();
        s.upgrade_test_v9().unwrap();
        s.upgrade_test_v10().unwrap();
        let space = project_id(OWNER);
        let task = local(&mut s, 700, true);
        let skill = call(
            &mut s,
            json!({"op":"draft","task":task,"name":"库存复核","checks":["coverage"]}),
        )
        .unwrap();
        call(&mut s, cmd("approve", &skill)).unwrap();
        s.bind_authority(ExecutionAuthority::desktop(&digest(&"bot-fixture"), OWNER).unwrap());
        let bot = bots::call(
            &mut s,
            None,
            json!({"action":"bot.create","label":"清单助理"}),
        )["bot_id"]
            .as_str()
            .unwrap()
            .to_owned();
        let draft = bots::call(
            &mut s,
            None,
            json!({"action":"bot.revision.save","bot_id":bot,
            "expected":0,"base_version":0,"role":"整理清单","instructions":"保留顺序。",
            "deliverable":"清单","requirements":["不添加项目"]}),
        )["target_id"]
            .clone();
        let trial = bots::call(
            &mut s,
            Some(&space),
            json!({"action":"bot.trial","bot_id":bot,
            "draft_id":draft,"draft_rev":1,"expected":0,"sample":"核对库存；整理物料",
            "skills":[{"slug":skill["slug"],"version":1,"digest":skill["digest"]}]}),
        )["target_id"]
            .clone();
        bots::call(
            &mut s,
            None,
            json!({"action":"bot.revision.publish","bot_id":bot,
            "space":space,"trial_id":trial,"expected":0}),
        );
        bots::call(
            &mut s,
            Some(&space),
            bots::enable(&bot, trial.as_str().unwrap(), 1, 0),
        );

        let old = delegate(&mut s, &space, &bot, 710);
        let sid = accept(&mut s, &space, &old).unwrap()["session"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(
            s.learning(&space, &sid, "learn", json!({"op":"sources"}))
                .unwrap(),
            json!({"items":[]})
        );
        assert_eq!(
            s.learning(&space, &sid, "learn", json!({"op":"draft","task":old})),
            Err(DENIED)
        );
        let pending_old = delegate(&mut s, &space, &bot, 711);
        s.upgrade_test_v11().unwrap();
        s.enable_learning_recall(Arc::new(AtomicBool::new(true)))
            .unwrap();
        let ctx = s.bot_caller(Some(space.clone()), true).unwrap();
        if restriction != "private" {
            // A pre-upgrade assignment is never a promotion witness. Establish
            // the ordinary, post-upgrade evidence before attributing any
            // member output, without changing the permission being tested.
            let catalog = |s: &Store| {
                s.learning_read(
                    &ctx,
                    &json!({"action":"learning.list","domain":"project","recipient":bot}),
                )
                .unwrap()["methods"][0]
                    .clone()
            };
            assert_eq!(catalog(&s)["gate"], "examples");
            call(&mut s, cmd("load", &skill)).unwrap();
            local(&mut s, 720, true);
            assert_eq!(catalog(&s)["gate"], "examples");
            local_goal(&mut s, 721, true, "盘点；盘点；发货");
            call(&mut s, json!({"op":"unload"})).unwrap();
            let eligible = catalog(&s);
            assert_eq!(eligible["gate"], "eligible");
            assert_eq!(eligible["granted"], false);
        }
        let new = delegate(&mut s, &space, &bot, 712);
        accept(&mut s, &space, &new).unwrap();
        let pending_new = delegate(&mut s, &space, &bot, 713);
        let save = |s: &mut Store, request: Value| {
            let intent = s
                .learning_prepare(&ctx, &nonce().unwrap()[..32], &request, NOW)
                .unwrap_or_else(|code| {
                    panic!(
                        "restriction {restriction}, action {}, usage {}: {code}",
                        request["action"], request["usage"]
                    )
                });
            s.learning_commit(&ctx, intent, &nonce().unwrap(), NOW)
                .unwrap()
        };
        let preview = |s: &Store, task: &str| {
            s.learning_read(
                &ctx,
                &json!({"action":"learning.preview","domain":"project","task":task}),
            )
        };
        let items = |s: &Store| {
            s.learning_read(&ctx, &json!({"action":"memory.list","domain":"project"}))
                .unwrap()["items"]
                .clone()
        };
        for task in [&old, &new] {
            preview(&s, task).unwrap();
            save(
                &mut s,
                json!({"action":"learning.propose","domain":"project","task":task,"expected":0}),
            );
        }
        assert_eq!(items(&s).as_array().unwrap().len(), 2);
        let decide = |s: &mut Store, usage: &str, recipient: Option<&str>| {
            let mut request = json!({"action":"learning.propose","domain":"project","kind":"method",
                "method":{"kind":"skill","id":skill["slug"],"version":1,"digest":skill["digest"]},
                "usage":usage,"expected":0});
            if let Some(recipient) = recipient {
                request["recipient"] = json!(recipient);
            }
            save(s, request);
        };
        if restriction == "private" {
            let peer = bots::call(
                &mut s,
                None,
                json!({"action":"bot.create","label":"复核助理"}),
            );
            decide(&mut s, restriction, peer["bot_id"].as_str());
        } else {
            decide(&mut s, "shared", Some(&bot));
            decide(
                &mut s,
                restriction,
                (restriction == "remove").then_some(bot.as_str()),
            );
        }
        for task in [&pending_old, &pending_new] {
            assert_eq!(accept(&mut s, &space, task), Err(STALE), "{restriction}");
        }
        for task in [&old, &new] {
            assert_eq!(preview(&s, task), Err(STALE), "{restriction}");
            // No new authorization. The frozen dependency stays inspectable
            // on either side of the upgrade without consulting a live grant.
            let spec: String =
                s.db.query_row(
                    "SELECT d.spec FROM assignment_dependency d
                JOIN assignment a USING(owner_id,space_id,assignment_id)
                WHERE a.owner_id=? AND a.space_id=? AND a.task_id=? AND d.kind='skill'",
                    params![OWNER, space, task],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&spec).unwrap(),
                json!({"kind":"skill","id":skill["slug"],"version":1,"digest":skill["digest"],"required":true,"purpose":"review"})
            );
        }
        assert_eq!(items(&s), json!([]), "{restriction}");
    }
}
