use super::*;
use crate::personal::{ledger, oauth::inference::Usage};
use agent_storage::local_tasks::authority::ExecutionAuthority;
use agent_storage::local_tasks::store::{cloud, Store as TaskStore};
const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

struct ProjectDb(Profile, PathBuf);
impl ProjectDb {
    fn new() -> Self {
        let root = Profile::new();
        drop(Vault::open_test(&root.0).unwrap());
        let path = root.0.join("project-tasks/tasks.sqlite3");
        fs::create_dir(path.parent().unwrap()).unwrap();
        Self(root, path)
    }
    fn local(&self, create: bool) -> TaskStore {
        TaskStore::open_with(
            &self.1,
            OWNER,
            create,
            agent_kernel::local_tasks::executors(crate::chief::project_cases),
        )
        .unwrap()
    }
    fn bind(&self, p: &Profile) -> Result<Store> {
        Store::unified(Vault::open_test(&p.0)?, &self.1, OWNER)
    }
}
impl Drop for ProjectDb {
    fn drop(&mut self) {
        let dir = self.0 .0.join("project-tasks");
        for entry in fs::read_dir(&dir).unwrap() {
            fs::remove_file(entry.unwrap().path()).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}
fn claim(id: &str) -> ledger::Claim<'_> {
    ledger::Claim {
        id,
        text: "user input",
        account: "ChatGPT 0001",
        model: "test",
        instructions: "test",
        now_ms: 1000,
        team: None,
        decision_for: None,
    }
}
fn initialize_legacy(p: &Profile) -> String {
    let old = p.bound();
    let id = id().unwrap();
    old.with_core(|db, c| {
        assert!(ledger::dispatch(db, c, &claim(&id), None)?.is_some());
        ledger::finish(
            db,
            c,
            &id,
            "completed",
            Some("original"),
            None,
            Usage::default(),
            None,
            1010,
        )?;
        assert!(ledger::dispatch(db, c, &claim(&"e".repeat(32)), None)?.is_some());
        Ok(())
    })
    .unwrap();
    id
}

#[test]
fn old_ledger_survives_cutover_once_and_only_the_exclusive_writer_recovers() {
    let p = Profile::new();
    let accepted = initialize_legacy(&p);
    let source = p.0.join("agent_local.db");
    let bytes = fs::read(&source).unwrap();
    let project = ProjectDb::new();
    let local = project.local(true);
    let unified = project.bind(&p).unwrap();
    assert!(unified.unsettled().unwrap());
    assert!(Vault::open_test(&p.0).is_err());
    unified.recover().unwrap();
    unified.recover().unwrap();
    assert!(!unified.unsettled().unwrap());
    assert_eq!(unified.history().unwrap().len(), 2);
    unified.review_text(&accepted, true).unwrap();
    assert!(unified.review_text(&accepted, false).is_err());
    let request = id().unwrap();
    unified
        .with_core(|db, c| {
            let (space, sid) = unified.selected()?;
            let permit = cloud::permit(db, OWNER, space, sid)?;
            assert!(!cloud::allowed(db, OWNER, space, sid, &permit)?);
            assert!(ledger::dispatch(db, c, &claim(&request), None).is_err());
            cloud::grant(db, OWNER, space, sid, &permit)?;
            assert!(
                ledger::dispatch_bound(db, c, &claim(&request), None, Some(&permit))?.is_some()
            );
            assert!(
                ledger::dispatch_bound(db, c, &claim(&request), None, Some(&permit))?.is_none()
            );
            Ok(())
        })
        .unwrap();
    drop(project.local(false));
    assert!(unified.unsettled().unwrap());
    drop(unified);
    drop(local);
    let _reader = project.local(false);
    let restarted = project.bind(&p).unwrap();
    restarted.recover().unwrap();
    assert_eq!(restarted.history().unwrap().len(), 3);
    restarted.with_core(|db,c|{
        let (space,sid)=restarted.selected()?;
        let permit=cloud::permit(db,OWNER,space,sid)?;
        assert!(ledger::dispatch_bound(db,c,&claim(&request),None,Some(&permit))?.is_none());
        assert_eq!(db.query_row("SELECT (SELECT count(*) FROM personal_home),(SELECT count(*) FROM personal_inference WHERE status='interrupted'),(SELECT count(*) FROM model_origin)",[],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?))).unwrap(),(1,2,1));
        Ok(())
    }).unwrap();
    assert_eq!(bytes, fs::read(&source).unwrap());
}

#[test]
fn migration_rolls_back_rows_and_triggers_then_resumes_after_sql_commit() {
    let p = Profile::new();
    initialize_legacy(&p);
    let old = p.open();
    let project = ProjectDb::new();
    let _local = project.local(true);
    let mut db = cloud::connection(&project.1, OWNER).unwrap();
    let (_pin, file) = crate::personal::vault::project_file(&project.1).unwrap();
    let b = cloud::Binding {
        owner: OWNER,
        profile: &old.index.owner,
        init: &old.index.init,
        file: &file,
        old: old.index.core.as_deref(),
    };
    db.execute_batch("CREATE TEMP TRIGGER fail_cutover BEFORE INSERT ON model_origin BEGIN SELECT RAISE(ABORT,'fault'); END;").unwrap();
    old.vault.snapshot(b.profile,b.init,b.old.unwrap(),|src|{
        assert!(b.migrate(&mut db,Some(src)).is_err());
        assert!(!b.bound(&db)?);
        assert_eq!(db.query_row("SELECT count(*) FROM personal_text",[],|r|r.get::<_,i64>(0)).unwrap(),0);
        assert_eq!(db.query_row("SELECT count(*) FROM sqlite_schema WHERE name IN ('personal_inference_admit','personal_text_admit')",[],|r|r.get::<_,i64>(0)).unwrap(),2);
        db.execute_batch("DROP TRIGGER fail_cutover;").unwrap();
        b.migrate(&mut db,Some(src))
    }).unwrap();
    drop(old);
    let recovered = project.bind(&p).unwrap();
    assert_eq!(recovered.index.authority, Some(file));
    assert_eq!(recovered.history().unwrap().len(), 2);
}

#[test]
fn fresh_profile_no_shadow_database_non_home_requests_require_session_consent() {
    let p = Profile::new();
    let project = ProjectDb::new();
    let mut local = project.local(true);
    let mut s = project.bind(&p).unwrap();
    let space = id().unwrap();
    local.create_space(&space, "Other").unwrap();
    let sid: String = cloud::connection(&project.1, OWNER)
        .unwrap()
        .query_row(
            "SELECT session_id FROM sessions WHERE space_id=?",
            [&space],
            |r| r.get(0),
        )
        .unwrap();
    let home = s.selected().unwrap();
    let default_perm = s
        .with_core(|db, _| cloud::permit(db, OWNER, home.0, home.1))
        .unwrap();
    s.select_project(Project {
        space: Some(space.clone()),
        session: Some(sid.clone()),
    })
    .unwrap();
    let request = id().unwrap();
    s.with_core(|db, c| {
        assert!(cloud::grant(db, OWNER, &space, &sid, &default_perm).is_err());
        let permit = cloud::permit(db, OWNER, &space, &sid)?;
        cloud::grant(db, OWNER, &space, &sid, &permit)?;
        let mut q = claim(&request);
        q.account = "Claude";
        q.instructions = crate::personal::provider_wire::endpoint("Claude").unwrap();
        assert!(ledger::dispatch(db, c, &q, Some(&default_perm)).is_err());
        assert!(ledger::dispatch(db, c, &q, Some(&permit))?.is_some());
        Ok(())
    })
    .unwrap();
    drop(s);
    let home = project.bind(&p).unwrap();
    home.recover().unwrap();
    assert!(!home.unsettled().unwrap());
    assert!(home.history().unwrap().is_empty());
    assert!(!p.0.join("agent_local.db").exists());
    drop(home);
    let other = ProjectDb::new();
    let _new = other.local(true);
    assert!(other.bind(&p).is_err());
}

#[test]
fn api_history_is_reviewable_in_scope_and_revocation_discards_only_the_answer() {
    let p = Profile::new();
    let project = ProjectDb::new();
    let _local = project.local(true);
    let s = project.bind(&p).unwrap();
    let first = id().unwrap();
    let second = id().unwrap();
    s.with_core(|db, c| {
        let (space, sid) = s.selected()?;
        let permit = cloud::permit(db, OWNER, space, sid)?;
        cloud::grant(db, OWNER, space, sid, &permit)?;
        for request in [&first, &second] {
            let q = ledger::Claim {
                account: "Gemini",
                instructions: crate::personal::provider_wire::endpoint("Gemini").unwrap(),
                ..claim(request)
            };
            assert!(ledger::dispatch(db, c, &q, Some(&permit))?.is_some());
            if request == &second {
                let other = cloud::connection(&project.1, OWNER)?;
                other
                    .execute("DELETE FROM model_access WHERE session_id=?", [sid])
                    .unwrap();
            }
            assert_eq!(
                ledger::finish_bound(
                    db,
                    c,
                    request,
                    "completed",
                    Some("text"),
                    None,
                    Usage {
                        input: Some(1),
                        output: Some(2),
                        total: Some(3)
                    },
                    None,
                    1010,
                    Some(&permit)
                )?,
                request == &first
            );
        }
        Ok(())
    })
    .unwrap();
    assert!(s.history().unwrap().is_empty());
    assert!(s.review_text(&first, true).is_err());
    assert!(s.review_for(&second, true, true).is_err());
    s.review_for(&first, true, true).unwrap();
    let rows = s.history_for(true).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["error"], "ERR_POLICY_CHANGED");
    assert!(rows[0]["answer"].is_null());
    assert_eq!(rows[0]["total"], 3);
    assert_eq!(rows[1]["outcome"], "accepted");
}

#[test]
fn independent_chatgpt_reviews_are_local_and_undo_invalidates_an_open_disclosure() {
    use agent_storage::local_tasks::store::memory;
    let p = Profile::new();
    let project = ProjectDb::new();
    let _local = project.local(true);
    let store = project.bind(&p).unwrap();
    let (space, sid) = store.selected().unwrap();
    let permit = store
        .with_core(|db, _| {
            let permit = cloud::permit(db, OWNER, space, sid)?;
            cloud::grant(db, OWNER, space, sid, &permit)?;
            Ok(permit)
        })
        .unwrap();
    let mut other = cloud::connection(&project.1, OWNER).unwrap();
    for (index, answer) in ["第一份答复", "第二份答复"].iter().enumerate() {
        let task = id().unwrap();
        store
            .with_core(|db, c| {
                let stamp = memory::remote_binding(db, OWNER, space, sid)?;
                assert!(ledger::dispatch_checked(
                    db,
                    c,
                    &claim(&task),
                    None,
                    Some(&permit),
                    Some((&[], &stamp)),
                    ledger::Sender::Foreground(&ExecutionAuthority::desktop("test", OWNER)?)
                )?
                .is_some());
                assert!(ledger::finish_bound(
                    db,
                    c,
                    &task,
                    "completed",
                    Some(answer),
                    None,
                    Usage::default(),
                    None,
                    1010,
                    Some(&permit)
                )?);
                Ok(())
            })
            .unwrap();
        store.review_text(&task, true).unwrap();
        store.review_text(&task, true).unwrap();
        let state = memory::handle(
            &mut other,
            OWNER,
            space,
            sid,
            serde_json::json!({"action":"context"}),
        )
        .unwrap();
        assert_eq!(state["items"].as_array().unwrap().len(), index);
        if index == 1 {
            assert_eq!(state["items"][0]["origin"], "inferred_ref");
            assert_eq!(state["items"][0]["count"], 2);
        }
        assert!(memory::remote(&other, OWNER, space, sid)
            .unwrap()
            .is_empty());
    }
    let state = memory::handle(
        &mut other,
        OWNER,
        space,
        sid,
        serde_json::json!({"action":"context"}),
    )
    .unwrap();
    let set = memory::handle(
        &mut other,
        OWNER,
        space,
        sid,
        serde_json::json!({"action":"set","value":"detailed",
        "remote":true,"revision":state["revision"]}),
    )
    .unwrap();
    let (preferences, stamp) = memory::remote_projection(&other, OWNER, space, sid).unwrap();
    assert_eq!(preferences.len(), 1);
    let request = id().unwrap();
    let disclosed = format!("{}\nuser input", preferences[0]);
    let q = ledger::Claim {
        text: &disclosed,
        ..claim(&request)
    };
    memory::handle(
        &mut other,
        OWNER,
        space,
        sid,
        serde_json::json!({"action":"undo",
        "id":set["items"][0]["id"],"revision":set["revision"]}),
    )
    .unwrap();
    store
        .with_core(|db, c| {
            assert!(ledger::dispatch_checked(
                db,
                c,
                &q,
                None,
                Some(&permit),
                Some((&preferences, &stamp)),
                ledger::Sender::Foreground(&ExecutionAuthority::desktop("test", OWNER)?)
            )
            .is_err());
            assert_eq!(
                db.query_row(
                    "SELECT count(*) FROM tasks WHERE task_id=?",
                    [&request],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                0
            );
            Ok(())
        })
        .unwrap();
    assert!(!store.unsettled().unwrap());
}

#[test]
fn paid_decision_must_match_the_reserved_plan_turn_and_its_live_issuer() {
    use agent_storage::local_tasks::authority::{Background, RELEASED};
    let p = Profile::new();
    let project = ProjectDb::new();
    let mut local = project.local(true);
    let s = project.bind(&p).unwrap();
    let (space, sid) = s.selected().unwrap();
    let source = id().unwrap();
    let answer = r#"[["checklist","发布准备",["核对包名"]]]"#;
    let permit = s
        .with_core(|db, c| {
            let permit = cloud::permit(db, OWNER, space, sid)?;
            cloud::grant(db, OWNER, space, sid, &permit)?;
            assert!(ledger::dispatch_bound(db, c, &claim(&source), None, Some(&permit))?.is_some());
            assert!(ledger::finish_bound(
                db,
                c,
                &source,
                "completed",
                Some(answer),
                None,
                Usage::default(),
                None,
                1010,
                Some(&permit)
            )?);
            Ok(permit)
        })
        .unwrap();
    s.review_text(&source, true).unwrap();
    let copy = s
        .with_core(|db, c| ledger::project_copy(db, c, &source))
        .unwrap();
    let plan = local
        .save_plan_for(
            agent_proto::local_tasks::PlanCopy {
                origin: copy["origin"].as_str().unwrap().into(),
                goal: "发布准备".into(),
                answer: answer.into(),
            },
            Some(space),
            Some(sid),
        )
        .unwrap();
    let task = plan["id"].as_str().unwrap();
    let issuer = ExecutionAuthority::desktop("test", OWNER).unwrap();
    let observer = issuer.reconnect().unwrap();
    local.loop_source(space, task).unwrap();
    let (_, run) = local
        .start_background_loop(
            space,
            task,
            vec![],
            true,
            issuer.clone(),
            Background {
                id: task.into(),
                session: sid.into(),
                approval: id().unwrap(),
                remaining: 6,
                expires_at_ms: crate::personal::now().unwrap() as u64 + 600_000,
            },
        )
        .unwrap();
    let run = run.unwrap();
    let turn = agent_proto::digest(&("personal_project_turn_v1", &source, 0usize));
    let decision = ledger::Claim {
        decision_for: Some(&source),
        ..claim(&turn[..32])
    };
    let attempt = |a: &ExecutionAuthority| {
        s.with_core(|db, c| {
            ledger::dispatch_checked(
                db,
                c,
                &decision,
                None,
                Some(&permit),
                None,
                ledger::Sender::Plan(a, task, &run),
            )
            .map(|v| v.is_some())
        })
    };
    assert!(attempt(&issuer).is_err());
    local.mark_loop(space, task, "request", Some(1)).unwrap();
    local.mark_loop(space, task, "sending", None).unwrap();
    assert_eq!(attempt(&observer), Err(RELEASED));
    issuer.disconnect();
    assert_eq!(attempt(&issuer), Ok(true));
    assert_eq!(attempt(&issuer), Ok(false));
    issuer.revoke(issuer.registration(), 1).unwrap();
    s.with_core(|db, c| {
        ledger::finish_bound(
            db,
            c,
            decision.id,
            "failed",
            None,
            Some("ERR_PLAN_CANCELLED"),
            Usage::default(),
            None,
            1010,
            Some(&permit),
        )?;
        Ok(())
    })
    .unwrap();
    local.mark_loop(space, task, "failed", Some(1)).unwrap();
    assert!(local.mark_loop(space, task, "failed", Some(1)).is_err());
}

#[test]
fn multi_round_charges_one_shot_tool_grants_and_abandoned_turns_share_one_root() {
    use agent_proto::digest;
    use agent_storage::local_tasks::store::calls::Run;
    use serde_json::json;
    let p = Profile::new();
    let project = ProjectDb::new();
    let mut local = project.local(true);
    let s = project.bind(&p).unwrap();
    let (space, sid) = s.selected().unwrap();
    let task = id().unwrap();
    let abandoned = id().unwrap();
    s.with_core(|db,c|{
        let permit=cloud::permit(db,OWNER,space,sid)?;
        cloud::grant(db,OWNER,space,sid,&permit)?;
        for root in [&task,&abandoned]{
            let request=ledger::Claim{account:"DeepSeek",instructions:crate::personal::provider_wire::endpoint("DeepSeek").unwrap(),..claim(root)};
            let authority=ExecutionAuthority::desktop("test", OWNER)?;
            assert!(ledger::dispatch_checked(db,c,&request,Some(&permit),Some(&permit),None,ledger::Sender::Foreground(&authority))?.is_some());
            let run=Run{authority:&authority,owner:OWNER,space,session:sid,task:root,permit:&permit,preferences:&[],
                preference_digest:&agent_storage::local_tasks::store::memory::remote_binding(db,OWNER,space,sid)?};
            assert!(run.claim(db,2,&digest(&"out-of-order"),1001).is_err());
            for n in 1..=2{
                let hash=digest(&(root,n));
                run.claim(db,n,&hash,1001)?;
                assert!(run.claim(db,n,&hash,1001).is_err());
                run.returned(db,n,"tool",&json!({"input":6,"output":5,"total":11}))?;
                let call=json!({"name":"calculate","id":format!("step{n}"),"arguments":{"operation":"sum","values":[1,n]}});
                let ch=run.ask(db,n,&call,&id()?,1002)?;
                assert!(run.ask(db,n,&call,&id()?,1002).is_err());
                if root==&abandoned && n==2 {
                    // A different connection with the same registration cannot
                    // confirm (or renew) the original document's pending tool.
                    let observer=authority.reconnect()?;
                    authority.disconnect();
                    let other=Run{authority:&observer,..run};
                    assert_eq!(run.decide(db,&ch,true,1003),Err(agent_storage::local_tasks::authority::RELEASED));
                    assert_eq!(other.decide(db,&ch,true,1003),Err(agent_storage::local_tasks::authority::RELEASED));
                    break;
                }
                run.decide(db,&ch,true,1003)?;
                assert!(run.decide(db,&ch,true,1004).is_err());
                run.complete(db,ch,&json!({"value":(n+1).to_string()}),1005)?;
            }
            if root==&abandoned {break;}
            run.claim(db,3,&digest(&"answer"),1006)?;
            authority.disconnect();
            run.returned(db,3,"answer",&json!({"input":2,"output":3,"total":5}))?;
            assert!(run.returned(db,3,"answer",&json!({"total":999})).is_err());
            // Settlement does not install another lease on the stale host.
            let another=id()?;
            assert!(ledger::finish_bound(db,c,root,"completed",Some("3"),None,Usage::default(),None,1010,Some(&permit))?);
            assert!(matches!(ledger::dispatch_checked(db,c,&claim(&another),None,Some(&permit),None,ledger::Sender::Foreground(&authority)),Err(agent_storage::local_tasks::authority::RELEASED)));
            assert_eq!(db.query_row("SELECT count(*) FROM tasks WHERE owner_id=? AND task_id=?",[OWNER,&another],|r|r.get::<_,i64>(0)).unwrap(),0);
            assert!(run.claim(db,4,&digest(&"late"),1011).is_err());
        }
        Ok(())
    }).unwrap();
    s.review_for(&task, true, true).unwrap();
    assert_eq!(
        s.history_for(true)
            .unwrap()
            .iter()
            .find(|i| i["id"] == task)
            .unwrap()["total"],
        27
    );
    let eligible = local
        .learning(space, sid, "learn", json!({"op":"sources"}))
        .unwrap();
    assert_eq!(eligible["items"][0]["id"], task);
    drop(s);
    let resumed = project.bind(&p).unwrap();
    resumed.recover().unwrap();
    resumed.recover().unwrap();
    resumed.with_core(|db,_|{
        let states:(String,String,String)=db.query_row("SELECT i.status,j.state,a.state FROM personal_inference i JOIN tool_journal j USING(owner_id,space_id,task_id)
              JOIN approvals a USING(owner_id,space_id,execution_id) WHERE i.task_id=? AND j.step=2",[&abandoned],
              |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
        assert_eq!(states,("interrupted".into(),"cancelled".into(),"invalidated".into()));
        Ok(())
    }).unwrap();
}

#[test]
fn api_batch_receipts_do_not_authorize_data_or_replay_preference_grants() {
    use agent_proto::digest;
    use agent_storage::local_tasks::store::{
        calls::{Approval, Run},
        memory,
    };
    use serde_json::json;
    let p = Profile::new();
    let project = ProjectDb::new();
    let local = project.local(true);
    let s = project.bind(&p).unwrap();
    let (space, sid) = s.selected().unwrap();
    let task = id().unwrap();
    s.with_core(|db,c|{
        let permit=cloud::permit(db,OWNER,space,sid)?;
        cloud::grant(db,OWNER,space,sid,&permit)?;
        let request=ledger::Claim{account:"Claude",instructions:crate::personal::provider_wire::endpoint("Claude").unwrap(),..claim(&task)};
        let authority=ExecutionAuthority::desktop("test",OWNER)?;
        assert!(ledger::dispatch_checked(db,c,&request,Some(&permit),Some(&permit),None,ledger::Sender::Foreground(&authority))?.is_some());
        let binding=memory::remote_binding(db,OWNER,space,sid)?;
        let run=Run{authority:&authority,owner:OWNER,space,session:sid,task:&task,permit:&permit,
            preference_digest:&binding,preferences:&[]};
        let stale=Run{preference_digest:&"d".repeat(64),..run};
        assert!(stale.claim(db,1,&digest(&"stale"),1001).is_err());
        let proof=digest(&"projection");
        let batch=||Approval::Batch{projection:&proof};
        let get=json!({"name":"file_excerpt","id":"fragment","arguments":{"index":1,"start":0,"length":12}});
        let out=json!({"text":"do-not-store"});
        let read=||Approval::Ask{projection:&proof,result:Some(&out)};
        for n in 1..=3 {
            run.claim(db,n,&digest(&n),1001)?;
            run.returned(db,n,"tool",&json!({"total":7}))?;
            assert!(run.authorize(db,n,&get,&id()?,1002,batch()).is_err());
            if n==1 {
                let tool=json!({"name":"calculate","id":"sum","arguments":{"operation":"sum","values":[3,4]}});
                let ch=run.authorize(db,n,&tool,&id()?,1002,batch())?;
                assert!(stale.decide(db,&ch,true,1003).is_err());
                run.decide(db,&ch,true,1003)?;
                assert!(run.decide(db,&ch,true,1003).is_err());
                run.complete(db,ch,&json!({"value":"7"}),1005)?;
            } else if n==2 {
                let ch=run.authorize(db,n,&get,&id()?,1002,read())?;
                run.decide(db,&ch,true,1003)?;
                run.complete(db,ch,&out,1005)?;
            } else {
                let mut next=get.clone();
                next["id"]=json!("second-read");
                let ch=run.authorize(db,n,&next,&id()?,1002,read())?;
                run.decide(db,&ch,true,1003)?;
                assert!(run.complete(db,ch,&json!({"text":"changed"}),1005).is_err());
                assert!(run.claim(db,4,&digest(&4),1006).is_err());
            }
        }
        let requests:String=db.query_row("SELECT group_concat(request_json||COALESCE(result_json,'')) FROM tool_journal WHERE task_id=?",
            [&task],|r|r.get(0)).unwrap();
        assert!(requests.contains("native_ask")&&requests.contains("batch_allow"));
        assert!(requests.contains(&proof)&&!requests.contains("do-not-store"));
        Ok(())
    }).unwrap();
    drop(local);
}
