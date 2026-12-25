//! Synthetic model receipts for the isolated CTSK migration rehearsal.
//! Exercise the real CTPA writer, pinned import and settlement paths. No
//! provider client, credentials, network transport or real profile is used.
use super::{id, ledger, oauth::inference::Usage, provider_wire, vault::Vault, Store};
use agent_proto::digest;
use agent_storage::local_tasks::{
    authority::ExecutionAuthority,
    store::{calls::Run, cloud, memory},
};
use serde_json::{json, Value};
use std::path::Path;

fn claim(id: &str, now_ms: i64) -> ledger::Claim<'_> {
    ledger::Claim {
        id,
        text: "计算 1 + 2",
        model: "test-model",
        account: "ChatGPT 0001",
        instructions: "plain",
        now_ms,
        decision_for: None,
        team: None,
    }
}

fn check_temp(dir: &Path) {
    let temp = std::env::temp_dir().canonicalize().unwrap();
    assert_eq!(dir.canonicalize().unwrap().parent(), Some(temp.as_path()));
    assert!(dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("r11-"));
}

pub(crate) fn seed_ctsk9(scratch: &Path, tasks_db: &Path, owner: &str) {
    check_temp(scratch);
    assert!(scratch.read_dir().unwrap().next().is_none());
    assert!(tasks_db.ends_with("project-tasks/tasks.sqlite3"));
    check_temp(tasks_db.parent().unwrap().parent().unwrap());
    let interrupted = id().unwrap();
    {
        let old = Store::open(Vault::open_test(scratch).unwrap()).unwrap();
        old.with_core(|db, scope| {
            // Equal inputs and answers intentionally have opposite reviews.
            for (at, accept) in [(1000, true), (2000, false)] {
                let turn = id()?;
                assert!(ledger::dispatch(db, scope, &claim(&turn, at), None)?.is_some());
                ledger::finish(
                    db,
                    scope,
                    &turn,
                    "completed",
                    Some("3"),
                    None,
                    Usage {
                        input: Some(6),
                        output: Some(1),
                        total: Some(7),
                    },
                    None,
                    at + 10,
                )?;
                ledger::review(db, scope, &turn, accept)?;
            }
            // Preserve the original reservation through cutover. The exclusive
            // writer settles it as interrupted, with no invented token count.
            let pending = ledger::Claim {
                account: "Claude",
                instructions: provider_wire::endpoint("Claude").unwrap(),
                ..claim(&interrupted, 3000)
            };
            assert!(ledger::dispatch(db, scope, &pending, Some(&digest(&"fixture")))?.is_some());
            Ok(())
        })
        .unwrap();
    }
    let unified = Store::unified(Vault::open_test(scratch).unwrap(), tasks_db, owner).unwrap();
    assert!(unified.unsettled().unwrap());
    unified.recover().unwrap();
    assert!(!unified.unsettled().unwrap());
    let (space, session) = unified.selected().unwrap();
    let task = id().unwrap();
    unified
        .with_core(|db, scope| {
            // api_rounds exists only in the unified store. Use an actual tool
            // approval, tool result and answer under one foreground reservation.
            let permit = cloud::permit(db, owner, space, session)?;
            cloud::grant(db, owner, space, session, &permit)?;
            let request = ledger::Claim {
                account: "DeepSeek",
                instructions: provider_wire::endpoint("DeepSeek").unwrap(),
                ..claim(&task, 4000)
            };
            let authority = ExecutionAuthority::desktop("test", owner)?;
            assert!(ledger::dispatch_checked(
                db,
                scope,
                &request,
                Some(&permit),
                Some(&permit),
                None,
                ledger::Sender::Foreground(&authority),
            )?
            .is_some());
            let run = Run {
                authority: &authority,
                owner,
                space,
                session,
                task: &task,
                permit: &permit,
                preferences: &[],
                preference_digest: &memory::remote_binding(db, owner, space, session)?,
            };
            run.claim(db, 1, &digest(&(&task, 1)), 4001)?;
            run.returned(db, 1, "tool", &json!({"input":6,"output":5,"total":11}))?;
            let call = json!({
                "name":"calculate","id":"step1","arguments":{"operation":"sum","values":[1,2]}
            });
            let challenge = run.ask(db, 1, &call, &id()?, 4002)?;
            run.decide(db, &challenge, true, 4003)?;
            run.complete(db, challenge, &json!({"value":"3"}), 4004)?;
            run.claim(db, 2, &digest(&(&task, 2)), 4005)?;
            run.returned(db, 2, "answer", &json!({"input":2,"output":3,"total":5}))?;
            assert!(ledger::finish_bound(
                db,
                scope,
                &task,
                "completed",
                Some("3"),
                None,
                Usage::default(),
                None,
                4010,
                Some(&permit),
            )?);
            Ok(())
        })
        .unwrap();
    unified.review_for(&task, true, true).unwrap();
    assert!(!unified.unsettled().unwrap());
    drop(unified);
    verify_ctsk9(scratch, tasks_db, owner);
}

// Run identically before the drill and after the in-place rollback. Keep a
// separate reader open: even a successful hidden re-import or re-grant would
// advance its data_version. Reopening the vault checks the original DPAPI
// profile, file identity and model_origin rather than rebuilding a test index.
pub(crate) fn verify_ctsk9(scratch: &Path, tasks_db: &Path, owner: &str) {
    check_temp(scratch);
    assert!(tasks_db.ends_with("project-tasks/tasks.sqlite3"));
    check_temp(tasks_db.parent().unwrap().parent().unwrap());
    let index = scratch.join("profiles.index");
    let saved = std::fs::read(&index).unwrap();
    let db = cloud::connection(tasks_db, owner).unwrap();
    let version = || {
        db.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    let before = version();
    let unified = Store::unified(Vault::open_test(scratch).unwrap(), tasks_db, owner).unwrap();
    assert!(!unified.unsettled().unwrap());
    let (space, session) = unified.selected().unwrap();
    let permit = cloud::permit(&db, owner, space, session).unwrap();
    assert!(cloud::allowed(&db, owner, space, session, &permit).unwrap());
    let turns = unified.history().unwrap();
    assert_eq!(turns.len(), 2);
    assert_ne!(turns[0]["id"], turns[1]["id"]);
    assert_eq!(turns[0]["text"], turns[1]["text"]);
    assert_eq!(turns[0]["outcome"], "rejected");
    assert_eq!(turns[1]["outcome"], "accepted");
    let api = unified.history_for(true).unwrap();
    assert_eq!(api.len(), 2);
    assert_eq!(api[0]["status"], "completed");
    assert_eq!(api[0]["outcome"], "accepted");
    assert_eq!(api[0]["total"], 16);
    assert_eq!(api[1]["status"], "interrupted");
    let interrupted = api[1]["id"].as_str().unwrap();
    let (_pin, source) = super::vault::project_file(&scratch.join("agent_local.db")).unwrap();
    let raw: String = db
        .query_row(
            "SELECT t.budget_json FROM tasks t JOIN model_origin m
             ON m.profile_id=t.owner_id AND m.legacy_space=t.space_id
             WHERE t.task_id=? AND m.owner_id=? AND m.old_file=?",
            [interrupted, owner, &source],
            |r| r.get(0),
        )
        .unwrap();
    let budget: Value = serde_json::from_str(&raw).unwrap();
    let attempt = &budget["attempts"][interrupted];
    assert_eq!(attempt["usage_pending"], true);
    assert_eq!(
        attempt["usage"],
        json!({"input":null,"output":null,"total":null,"cost_micros":null})
    );
    drop(unified);
    assert_eq!(version(), before);
    assert!(std::fs::read(&index).unwrap() == saved);
}

/// Real CTSK 8 import -> upgraded bindings -> model reservation -> atomic
/// round settlement. No HTTP transport or replay of user material.
pub(crate) fn exercise_history(scratch: &Path, tasks_db: &Path, owner: &str) {
    use agent_storage::local_tasks::store::history::{self, Plan, Target};
    check_temp(scratch);
    let unified = Store::unified(Vault::open_test(scratch).unwrap(), tasks_db, owner).unwrap();
    let (space, session) = unified.selected().unwrap();
    let (sp, si) = (space.to_owned(), session.to_owned());
    let (space, session) = (sp.as_str(), si.as_str());
    let authority = ExecutionAuthority::desktop("test", owner).unwrap();
    let auth = digest(&"synthetic-account");
    let target = Target {
        owner,
        space,
        session,
        account_ref: &auth,
        auth_epoch: 1,
        registration: authority.registration(),
    };
    let mut last = None;
    for (i, goal) in ["总结这次顶栏决定", "把上一条缩短", "把上一条翻成英文"]
        .iter()
        .enumerate()
    {
        let task = id().unwrap();
        unified.with_core(|db,scope|{
            let permit=cloud::permit(db,owner,space,session)?;
            assert!(cloud::allowed(db,owner,space,session,&permit)?);
            let policy=history::policy(db,&target)?;
            if i==0 {
                assert_eq!(policy["read"],"none");
                let tx=db.transaction().unwrap();
                let key=id()?;
                let v=history::set_policy(&tx,&target,&key,&policy["revision"],"project","project")?;
                assert_eq!(v["read"],"project");
                tx.commit().unwrap();
            }
            assert_eq!(db.execute("UPDATE session_heads SET draft=json_set(draft,'$.goal',?4),generation=generation+1
                    WHERE owner_id=?1 AND space_id=?2 AND session_id=?3",rusqlite::params![owner,space,session,goal]).unwrap(),1);
            let (prefs,stamp)=memory::remote_projection(db,owner,space,session)?;
            let instructions=super::oauth::inference::INSTRUCTIONS;
            let plan=Plan{target,config:scope.config,model:"test-model",goal,instructions,
                permit:&permit,preference_digest:&stamp};
            let frozen=history::prepare(db,&plan,&Default::default()).expect("preview");
            assert!(frozen.enabled);
            let request=frozen.request_digest.clone();
            let op=digest(&("ctsk9.send.v1",&task,goal,&request));
            let now=5000+1000*i as i64;
            let claim=ledger::Claim{text:goal,instructions:&digest(&instructions),..claim(&task,now)};
            let (ticket,key)=ledger::dispatch_history(db,scope,&claim,&plan,frozen,&prefs,&authority)
                .expect("reserve").expect("new reservation");
            assert!(unified.history_guard(&task,&request)?()?);
            let paused=unified.history_guard(&task,&request)?;
            let body=ticket.body().unwrap();
            let input:Value=serde_json::from_slice(&body).unwrap();
            let messages=input["input"].as_array().unwrap();
            assert_eq!(messages.len(),1+2*i.min(1));
            assert_eq!(messages.last().unwrap()["content"],*goal);
            if i>0 {assert!(String::from_utf8(body).unwrap().contains("图标"))}
            assert_eq!(history::lookup(db,&target,&task,&request)?,Some(task.clone()));
            assert!(history::lookup(db,&target,&task,&digest(&"wrong")).is_err());
            if i==2{
                let tx=db.transaction().unwrap();
                history::set_policy(&tx,&target,&id()?,&policy["revision"],"none","none")?;
                tx.commit().unwrap();
            }
            assert_eq!(paused()?,i<2);
            let published=ledger::finish_bound(db,scope,&task,"completed",Some("仅保留图标"),None,
                Usage{input:Some(12),output:Some(4),total:Some(16)},None,now+10,Some(&permit)).expect("settle");
            assert_eq!(published,i<2);
            assert!(!unified.history_guard(&task,&request)?()?);
            authority.release_key(&key);
            let rows=ledger::history(db,scope).expect("read after settlement");
            assert_eq!(rows[0]["total"],16);
            assert_eq!(rows[0]["answer"].is_null(),i==2);
            let count:i64=db.query_row("SELECT count(*) FROM history_turns",[],|r|r.get(0)).unwrap();
            assert_eq!(count,(i+1).min(2) as i64);
            if i<2{
                ledger::review(db,scope,&task,true)?;
                assert!(ledger::project_copy(db,scope,&task).is_err());
                last=Some((task.clone(),op));
            }
            if i==1 {cross_session_once(db,scope,target,&authority)?;}
            Ok(())
        }).unwrap();
    }
    drop(unified);
    let resumed = Store::unified(Vault::open_test(scratch).unwrap(), tasks_db, owner).unwrap();
    let (key, op) = last.unwrap();
    let mut tasks = agent_storage::local_tasks::store::Store::existing(
        tasks_db,
        owner,
        agent_kernel::local_tasks::executors(crate::chief::project_cases),
    )
    .unwrap();
    let revise =
        |tasks: &mut agent_storage::local_tasks::store::Store, no_model, required: &str| {
            let current = tasks
                .context(json!({"action":"get","space":space}))
                .unwrap();
            tasks
                .context(
                    json!({"action":"set","space":space,"revision":current["revision"],
            "settings":{"model":"off","skill":true,"inspector":false,
                "no_model":no_model,"required":required}}),
                )
                .unwrap();
        };
    // A lost reply is reconciled under the original operation digest, not the
    // new network permit. Exercise both sides of an explicit network regrant.
    revise(&mut tasks, false, "");
    let check_receipt = |granted: Option<bool>| {
        resumed
            .snapshot(|db, _| {
                assert!(db.is_readonly(rusqlite::DatabaseName::Main).unwrap());
                let status = super::text::read_status(db, &target)?;
                if let Some(granted) = granted {
                    assert_eq!(status["granted"], granted);
                } else {
                    assert_eq!(
                        status,
                        json!({"lookup_only":true,"registration":target.registration,
                    "recipient":target.recipient()})
                    );
                }
                let receipt = super::text::lookup(db, &target, "send", &key, &op)?;
                assert_eq!(
                    receipt,
                    json!({"status":"completed","position":2,"version":1})
                );
                assert!(super::text::lookup(db, &target, "send", &key, &digest(&"wrong")).is_err());
                for wrong in [
                    Target {
                        registration: "unrelated",
                        ..target
                    },
                    Target {
                        auth_epoch: 2,
                        ..target
                    },
                    Target {
                        session: &id()?,
                        ..target
                    },
                    Target {
                        space: &id()?,
                        ..target
                    },
                    Target {
                        owner: &id()?,
                        ..target
                    },
                ] {
                    assert_eq!(
                        super::text::lookup(db, &wrong, "send", &key, &op)?,
                        json!({"status":"unknown"})
                    );
                }
                assert_eq!(history::sources(db, &target, 2, 1)?, json!({"items":[]}));
                assert_eq!(
                    db.query_row("SELECT count(*) FROM history_attempts", [], |r| r
                        .get::<_, i64>(0))
                        .unwrap(),
                    4
                );
                Ok(())
            })
            .unwrap();
    };
    check_receipt(Some(false));
    resumed
        .with_core(|db, _| {
            let permit = cloud::permit(db, owner, space, session)?;
            let old: String = db
                .query_row(
                    "SELECT network_digest FROM history_attempts WHERE task_id=?",
                    [&key],
                    |r| r.get(0),
                )
                .unwrap();
            assert_ne!(permit, old);
            assert!(cloud::allowed(db, owner, space, session, &old).is_err());
            cloud::grant(db, owner, space, session, &permit)
        })
        .unwrap();
    check_receipt(Some(true));
    revise(&mut tasks, true, "");
    check_receipt(None);
    revise(&mut tasks, false, "必须包含");
    check_receipt(None);
    let generation: i64 = resumed
        .snapshot(|db, _| {
            Ok(db.query_row(
        "SELECT generation FROM session_heads WHERE owner_id=? AND space_id=? AND session_id=?",
        [owner,space,session],|r|r.get(0)).unwrap())
        })
        .unwrap();
    tasks.archive(space, session, generation, true).unwrap();
    resumed
        .snapshot(|db, _| {
            assert!(super::text::read_status(db, &target).is_err());
            assert!(super::text::lookup(db, &target, "send", &key, &op).is_err());
            Ok(())
        })
        .unwrap();
    tasks
        .archive(space, session, generation + 1, false)
        .unwrap();
}

fn cross_session_once(
    db: &mut rusqlite::Connection,
    scope: &ledger::Scope,
    t: agent_storage::local_tasks::store::history::Target<'_>,
    auth: &ExecutionAuthority,
) -> super::Result<()> {
    use agent_storage::local_tasks::store::history::{self, Options, Plan, Target};
    let blank = Target { session: "", ..t };
    let before = db.total_changes();
    let hits = history::find(db, &blank, "图标")?;
    assert_eq!(db.total_changes(), before);
    let choices = hits["items"].as_array().unwrap();
    assert_eq!(choices.len(), 2);
    assert_ne!(choices[0]["id"], choices[1]["id"]);
    let pick = Options {
        mode: Some("none".into()),
        manual: vec![choices[0]["id"].as_str().unwrap().into()],
        excluded: vec![],
    };
    let new = id()?;
    let dest = Target { session: &new, ..t };
    let scope = ledger::Scope {
        project: Some((t.space.into(), new.clone())),
        owner: t.owner.into(),
        config: scope.config,
        init: scope.init.clone(),
    };
    let empty = json!({"owner_id":t.owner,"source_spaces":[t.space],"source_refs":[],"privacy_mode":"local_only","policy_revision":1});
    db.execute(
        "INSERT INTO sessions(owner_id,space_id,session_id,privacy_mode,scope_json)
        VALUES(?,?,?,'local_only',?)",
        rusqlite::params![t.owner, t.space, new, empty.to_string()],
    )
    .unwrap();
    let permit = cloud::permit(db, t.owner, t.space, &new)?;
    cloud::grant(db, t.owner, t.space, &new, &permit)?;
    let tx = db.transaction().unwrap();
    let expected = history::policy(&tx, &dest)?;
    history::set_policy(&tx, &dest, &id()?, &expected["revision"], "project", "none")?;
    tx.commit().unwrap();
    let (prefs, stamp) = memory::remote_projection(db, t.owner, t.space, &new)?;
    let goal = "引用这段，不允许以后续用";
    db.execute("UPDATE session_heads SET draft=json_set(draft,'$.goal',?),generation=generation+1 WHERE session_id=?",
        [goal,&new]).unwrap();
    let instructions = super::oauth::inference::INSTRUCTIONS;
    let task = id()?;
    let claim = ledger::Claim {
        text: goal,
        instructions: &digest(&instructions),
        ..claim(&task, 6500)
    };
    let plan = Plan {
        target: dest,
        config: scope.config,
        model: claim.model,
        goal,
        instructions,
        permit: &permit,
        preference_digest: &stamp,
    };
    let stale = history::prepare(db, &plan, &pick)?;
    db.execute(
        "UPDATE session_heads SET generation=generation+1 WHERE session_id=?",
        [&new],
    )
    .unwrap();
    assert!(ledger::dispatch_history(db, &scope, &claim, &plan, stale, &prefs, auth).is_err());
    let live = history::prepare(db, &plan, &pick)?;
    let (request, key) =
        ledger::dispatch_history(db, &scope, &claim, &plan, live.clone(), &prefs, auth)?.unwrap();
    let wire: Value = serde_json::from_slice(&request.body()?).unwrap();
    assert_eq!(wire["input"].as_array().unwrap().len(), 2);
    assert!(wire["input"][0]["content"]
        .as_str()
        .unwrap()
        .contains("conversation_excerpt"));
    assert!(ledger::dispatch_history(db, &scope, &claim, &plan, live, &prefs, auth)?.is_none());
    assert!(ledger::finish_bound(
        db,
        &scope,
        &task,
        "completed",
        Some("本次答复"),
        None,
        Usage::default(),
        None,
        6501,
        Some(&permit)
    )?);
    auth.release_key(&key);
    assert_eq!(ledger::history(db, &scope)?[0]["answer"], "本次答复");
    let receipt = history::sources(db, &dest, 1, 1)?;
    assert_eq!(receipt["items"].as_array().unwrap().len(), 1);
    assert_eq!(receipt["items"][0]["id"], choices[0]["id"]);
    assert_eq!(
        history::sources(
            db,
            &Target {
                registration: "other",
                ..dest
            },
            1,
            1
        )?,
        json!({"items":[]})
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM history_turns WHERE task_id=?",
            [&task],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    Ok(())
}
