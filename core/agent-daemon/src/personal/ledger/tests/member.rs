//! Offline transport fixtures on the production migrated schema. Exercise the
//! actual trial, activation, reservation, C2 fence and metering paths.
use super::*;
use crate::personal::{id, provider_wire, vault};
use agent_storage::local_tasks::store::{
    bots::{model_assignment, model_trial, Caller},
    calls::Run,
    cloud, Store,
};

const GOAL: &str = "Review the heading.";
fn timestamp() -> i64 {
    crate::runtime::now().unwrap()
}

fn operation(store: &mut Store, space: Option<&str>, request: Value) -> Value {
    let caller = store.bot_caller(space.map(str::to_owned), true).unwrap();
    let key = id().unwrap();
    let prepared = store
        .bot_prepare(&caller, &key, &request, timestamp())
        .unwrap_or_else(|e| panic!("{}: {e}", request["action"]));
    store
        .bot_commit(&caller, prepared, &digest(&key), timestamp())
        .unwrap()
}

struct Example {
    scope: Scope,
    authority: ExecutionAuthority,
    ctx: Caller,
    body: Value,
    route: Value,
    label: String,
    permit: String,
}

impl Example {
    fn cap(&self) -> Option<(&'static str, u64)> {
        (self.route["meter"] == "rounds").then_some(("USD", 100))
    }
    fn prepare(&self, db: &Connection, key: &str) -> Result<MemberApproval> {
        self.approved(db, key).map(|(p, _)| p)
    }

    fn approved(&self, db: &Connection, key: &str) -> Result<(MemberApproval, String)> {
        let p = model_assignment::prepare(
            db,
            &self.scope.owner,
            &self.ctx,
            &self.authority,
            key,
            &self.body,
            &self.route,
            &self.label,
            self.cap(),
            timestamp(),
        )?;
        let proof = check_presentation(&self.authority, self.ctx.space.as_deref().unwrap(), &p);
        Ok((MemberApproval::new(p, &proof)?, proof))
    }
    fn dispatch(
        &self,
        db: &mut Connection,
        p: &MemberApproval,
    ) -> Result<Option<(Dispatch, RunKey, Member)>> {
        let hash = digest(&p.instructions());
        let c = Claim {
            id: p.task(),
            text: GOAL,
            model: "offline",
            account: &self.label,
            instructions: provider_wire::endpoint(&self.label).unwrap_or(&hash),
            now_ms: timestamp(),
            team: None,
            decision_for: None,
        };
        let current = CurrentRoute {
            route: &self.route,
            label: &self.label,
            cap: self.cap(),
        };
        dispatch_member(
            db,
            &self.scope,
            &c,
            &self.permit,
            &self.authority,
            p,
            current,
        )
    }
    fn run<'a>(&'a self, id: &'a str) -> Run<'a> {
        let (space, session) = self.scope.project.as_ref().unwrap();
        Run {
            authority: &self.authority,
            owner: &self.scope.owner,
            space,
            session,
            task: id,
            permit: &self.permit,
            preferences: &[],
            preference_digest: "",
        }
    }
    fn finish(&self, db: &mut Connection, id: &str, m: &Member) -> Result<bool> {
        finish_member(
            db,
            &self.scope,
            id,
            "completed",
            Some("The heading is clear."),
            None,
            Usage {
                input: Some(5),
                output: Some(3),
                total: Some(8),
            },
            None,
            timestamp(),
            m,
        )
    }
}

// Migrate an empty synthetic profile once per test process. Each case gets
// a separate private file and independent owner-bound personal origin.
fn pristine() -> &'static (String, Vec<u8>) {
    static IMAGE: std::sync::OnceLock<(String, Vec<u8>)> = std::sync::OnceLock::new();
    IMAGE.get_or_init(|| {
        let mut clean = None;
        crate::runtime::root::with_bot_profile(|root, ledger, version| {
            if version == 10 {
                let path = root.join("project-tasks/tasks.sqlite3");
                let owner = ledger.owner.clone();
                drop(ledger);
                let db = cloud::connection(&path, &owner).unwrap();
                let checkpoint: i64 = db
                    .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))
                    .unwrap();
                assert_eq!(checkpoint, 0);
                drop(db);
                clean = Some((owner, std::fs::read(path).unwrap()));
            }
        });
        clean.unwrap()
    })
}
struct FileRoot(std::path::PathBuf);
impl Drop for FileRoot {
    fn drop(&mut self) {
        assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}
fn fixture(api: bool, test: impl FnOnce(&mut Store, &mut Connection, &mut Example)) {
    fixture_with(api, &[], test)
}
fn fixture_with(
    api: bool,
    tools: &[&str],
    test: impl FnOnce(&mut Store, &mut Connection, &mut Example),
) {
    let (owner, empty) = pristine();
    let dir = std::env::temp_dir().join(format!("member-{}", id().unwrap()));
    vault::secure::create_new_private(&dir).unwrap();
    let root = FileRoot(dir);
    let path = root.0.join("tasks.sqlite3");
    std::fs::write(&path, empty).unwrap();
    let (_pin, file) = vault::project_file(&path).unwrap();
    let executors = agent_kernel::local_tasks::executors(crate::chief::project_cases);
    let store = &mut Store::existing(&path, owner, executors).unwrap();
    let mut db = cloud::connection(&path, owner).unwrap();
    let init = id().unwrap();
    cloud::Binding {
        owner,
        profile: &id().unwrap(),
        init: &init,
        file: &file,
        old: None,
    }
    .migrate(&mut db, None)
    .unwrap();
    let authority = ExecutionAuthority::desktop(&digest(&"isolated"), owner).unwrap();
    store.bind_authority(authority.clone());
    let (space, sid) = cloud::target(&db, owner, None, None).unwrap();
    let permit = cloud::permit(&db, owner, &space, &sid).unwrap();
    cloud::grant(&mut db, owner, &space, &sid, &permit).unwrap();
    let generation: i64 = db
        .query_row(
            "SELECT generation FROM visible_sessions WHERE session_id=?",
            [&sid],
            |r| r.get(0),
        )
        .unwrap();
    let saved = store
        .write_session(
            serde_json::from_value(
                json!({"space":space,"id":sid,"generation":generation,"goal":GOAL,
            "model":"auto","kind":"","sources":[],"message":null}),
            )
            .unwrap(),
        )
        .unwrap();
    let bot =
        operation(store, None, json!({"action":"bot.create","label":"Editor"}))["bot_id"].clone();
    let draft = operation(
        store,
        None,
        json!({"action":"bot.revision.save","bot_id":bot,"expected":0,
            "base_version":0,"model":true,"tools":tools,"role":"Editor","instructions":"Check spelling.",
            "deliverable":"Text","requirements":["Brief review"]}),
    );
    let label = if api { "Claude" } else { "ChatGPT 1234" };
    let route = json!({"channel":"model","model":"offline","config_revision":3,"account":digest(&label),
            "auth_method":if api{"api_key"}else{"chatgpt_oauth"},"provider":if api{"anthropic"}else{"openai"},
            "billing":if api{"api_project"}else{"chatgpt_plan"},"meter":if api{"rounds"}else{"single"}});
    let ctx = store.bot_caller(Some(space.clone()), true).unwrap();
    let cap = api.then_some(("USD", 100));
    let key = id().unwrap();
    let probe = json!({"action":"bot.trial","bot_id":bot,"draft_id":draft["target_id"],"draft_rev":1,"expected":0});
    let intent = store
        .bot_model_trial_prepare(&ctx, &key, &probe, &sid, &route, label, cap, timestamp())
        .unwrap();
    let trial_id = intent.disclosure["trial_id"].clone();
    let proof = check_presentation(&authority, &space, &intent);
    let call = store
        .bot_model_trial_claim(&ctx, intent, &proof, &route, label, cap, timestamp())
        .unwrap()
        .unwrap();
    check_consumed(&db, "bot.trial", &key, &proof);
    assert!(store
        .bot_model_trial_finish(
            &call,
            model_trial::TrialEnd::Completed(call.sample()),
            model_trial::Usage {
                input: Some(8),
                output: Some(2),
                cost_micros: api.then_some(1)
            },
            Some(&route),
            timestamp()
        )
        .unwrap());
    operation(
        store,
        None,
        json!({"action":"bot.revision.publish","bot_id":bot,"space":space,"trial_id":trial_id,"expected":0}),
    );
    operation(
        store,
        Some(&space),
        json!({"action":"bot.binding.enable","bot_id":bot,"trial_id":trial_id,"version":1,"expected":0}),
    );
    let body = json!({"action":"assignment.request","session":sid,"bot_id":bot,"generation":saved,
            "version":1,"expected":1,"goal":GOAL});
    let scope = Scope {
        project: Some((space, sid)),
        owner: owner.clone(),
        init,
        config: 3,
    };
    test(
        store,
        &mut db,
        &mut Example {
            scope,
            authority,
            ctx,
            body,
            route,
            label: label.into(),
            permit,
        },
    );
    assert!(db
        .query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
}

// The internal Lite test responder approves the exact intent handed to the
// production writer. Only the provider answer and metering are synthetic.
fn check_presentation(
    actor: &ExecutionAuthority,
    space: &str,
    intent: &agent_storage::local_tasks::store::bots::Intent,
) -> String {
    use crate::runtime::{BotModel, Lite};
    use std::{
        sync::{atomic::AtomicBool, Arc},
        time::{Duration, Instant},
    };

    let ui = Lite::spawn(|q| {
        let trial = q.text.contains("Return exactly B2-");
        let api = q.text.contains("Claude");
        assert!(q.text.contains("Check spelling.") && q.text.contains("offline"));
        assert!(q.text.contains("Editor") && !q.text.contains("permit"));
        assert!(trial ^ q.text.contains(GOAL));
        assert!(api ^ q.text.contains("ChatGPT 1234"));
        assert_eq!(q.text.contains("USD 0.000100"), api);
        let tools = !q.text.contains("工具范围　无");
        if tools {
            assert!(api && q.text.contains("另行确认"));
            assert!(q.text.contains(if trial {
                "试跑不调用工具"
            } else {
                "仅限纯计算工具"
            }));
        }
        assert!(q.text.contains(if !trial && tools {
            "本次调用上限　模型与工具合计最多 6 次"
        } else {
            "本次调用上限　模型 1 次，工具 0 次"
        }));
        true
    })
    .unwrap();
    let preview = BotModel::from_intent(intent).unwrap();
    let receipt = ui
        .bot_model(
            actor,
            space,
            &preview,
            Arc::new(AtomicBool::new(true)),
            Instant::now() + Duration::from_secs(15),
        )
        .unwrap()
        .recv_timeout(Duration::from_secs(10))
        .unwrap();
    let proof = receipt.consume_bot_model(actor, space, &preview).unwrap();
    assert!(agent_proto::local_tasks::hex(&proof, 64));
    proof
}

fn check_consumed(db: &Connection, action: &str, key: &str, proof: &str) {
    let recorded: String = db
        .query_row(
            "SELECT decision_digest FROM bot_operation WHERE action=? AND op_key=?",
            [action, key],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(recorded, proof);
}

fn count(db: &Connection, what: &str) -> i64 {
    db.query_row(&format!("SELECT count(*) FROM {what}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn single_claim_and_receipt_are_atomic_and_cannot_be_replayed() {
    fixture(false, |_, db, e| {
        let (p, proof) = e.approved(db, ID).unwrap();
        let competing = e.prepare(db, SECOND).unwrap();
        let account = e.route["account"].take();
        e.route["account"] = json!(digest(&"other"));
        assert!(e.prepare(db, ID).is_err());
        assert!(e.dispatch(db, &p).is_err());
        assert_eq!(count(db, "assignment_origin"), 0);
        e.route["account"] = account;
        db.execute_batch(
            "CREATE TEMP TRIGGER reject_after_reserve BEFORE INSERT ON assignment_attempt
            BEGIN SELECT RAISE(ABORT,'offline fault');END;",
        )
        .unwrap();
        assert!(e.dispatch(db, &p).is_err());
        for table in [
            "assignment",
            "assignment_origin",
            "assignment_claim",
            "dispatch_gates",
            "personal_inference",
            "tasks",
            "bot_operation WHERE action='assignment.request'",
        ] {
            assert_eq!(count(db, table), 0, "{table}");
        }
        db.execute_batch("DROP TRIGGER reject_after_reserve")
            .unwrap();
        let (ticket, key, m) = e.dispatch(db, &p).unwrap().unwrap();
        check_consumed(db, "assignment.request", ID, &proof);
        assert_eq!(ticket.route().billing_source, BillingSource::ChatGptPlan);
        assert_eq!(count(db, "assignment_attempt WHERE call_kind='single'"), 1);
        assert!(e.dispatch(db, &p).unwrap().is_none());
        assert!(e.dispatch(db, &competing).is_err());
        assert!(finish_bound(
            db,
            &e.scope,
            p.task(),
            "completed",
            Some("wrong"),
            None,
            Usage::default(),
            None,
            timestamp(),
            Some(&e.permit)
        )
        .is_err());
        assert!(e.finish(db, p.task(), &m).unwrap());
        e.authority.release_key(&key);
        assert!(e.finish(db, p.task(), &m).is_err());
        assert_eq!(
            count(db, "tasks WHERE state='needs_review' AND outcome='pending'"),
            1
        );
        assert_eq!(
            count(db, "bot_operation WHERE action='assignment.request'"),
            1
        );
        db.execute("DELETE FROM model_access WHERE permit=?", [&e.permit])
            .unwrap();
        review(db, &e.scope, p.task(), true).unwrap();
        assert_eq!(
            count(db, "tasks WHERE state='completed' AND outcome='accepted'"),
            1
        );
        assert!(accepted(db, &Home::for_scope(db, &e.scope).unwrap(), p.task()).is_err());
    })
}

#[test]
fn api_round_is_held_by_this_connection_and_cannot_dispatch_tools() {
    fixture(true, |_, db, e| {
        let (p, proof) = e.approved(db, ID).unwrap();
        let (ticket, key, m) = e.dispatch(db, &p).unwrap().unwrap();
        check_consumed(db, "assignment.request", ID, &proof);
        assert_eq!(ticket.route().billing_source, BillingSource::ApiProject);
        assert_eq!(count(db, "assignment_attempt"), 0);
        let run = e.run(p.task());
        let foreign = ExecutionAuthority::desktop(e.authority.workspace(), &e.scope.owner).unwrap();
        let other = Run {
            authority: &foreign,
            ..e.run(p.task())
        };
        let hash = digest(&"wire");
        let mut rotated = e.route.clone();
        rotated["account"] = json!(digest(&"other"));
        assert!(run
            .member(&m)
            .claim(db, 1, &hash, &rotated, ("USD", 8), timestamp())
            .is_err());
        assert_eq!(count(db, "assignment_attempt"), 0);
        assert!(other
            .member(&m)
            .claim(db, 1, &hash, &e.route, ("USD", 8), timestamp())
            .is_err());
        assert!(run.claim(db, 1, &hash, timestamp()).is_err());
        assert!(run
            .member(&m)
            .claim(db, 1, &hash, &e.route, ("EUR", 8), timestamp())
            .is_err());
        assert!(run
            .member(&m)
            .claim(db, 1, &hash, &e.route, ("USD", 101), timestamp())
            .is_err());
        run.member(&m)
            .claim(db, 1, &hash, &e.route, ("USD", 8), timestamp())
            .unwrap();
        assert!(run.returned(db, 1, "answer", &json!({})).is_err());
        let usage = json!({"input":3,"output":1,"total":4,"currency":"USD","cost_micros":8});
        run.member(&m).returned(db, 1, "answer", &usage).unwrap();
        assert!(run.member(&m).returned(db, 1, "answer", &usage).is_err());
        assert!(run
            .member(&m)
            .claim(db, 2, &digest(&"again"), &e.route, ("USD", 5), timestamp())
            .is_err());
        assert!(run
            .ask(
                db,
                1,
                &json!({"id":"t1","name":"calculate","arguments":{}}),
                ID,
                timestamp()
            )
            .is_err());
        assert_eq!(count(db, "assignment_attempt WHERE call_kind='round'"), 1);
        assert!(e.finish(db, p.task(), &m).unwrap());
        e.authority.release_key(&key);
        assert_eq!(count(db,"tasks WHERE state='needs_review' AND json_extract(budget_json,'$.attempts.'||task_id||'.usage.total')=4
            AND json_extract(budget_json,'$.attempts.'||task_id||'.usage.cost_micros')=8"),1);
        review(db, &e.scope, p.task(), false).unwrap();
        assert_eq!(count(db, "tasks WHERE outcome='rejected'"), 1);
    })
}

#[test]
fn reported_cost_above_approved_cap_is_retained_without_publishing() {
    fixture(true, |_, db, e| {
        let p = e.prepare(db, ID).unwrap();
        let (_, key, m) = e.dispatch(db, &p).unwrap().unwrap();
        let run = e.run(p.task());
        run.member(&m)
            .claim(
                db,
                1,
                &digest(&"attempt"),
                &e.route,
                ("USD", 100),
                timestamp(),
            )
            .unwrap();
        run.member(&m)
            .returned(
                db,
                1,
                "answer",
                &json!({"input":3,"output":1,"total":4,"currency":"USD","cost_micros":101}),
            )
            .unwrap();
        assert!(!e.finish(db, p.task(), &m).unwrap());
        e.authority.release_key(&key);
        assert_eq!(count(db,"tasks WHERE state='failed' AND json_extract(budget_json,'$.attempts.'||task_id||'.usage.cost_micros')=101"),1);
        assert_eq!(count(db, "personal_inference WHERE answer IS NOT NULL"), 0);
    })
}

#[test]
fn hold_then_release_does_not_renew_original_api_lease() {
    fixture_with(true, &["calculate"], |_, db, e| {
        let p = e.prepare(db, ID).unwrap();
        let (_, key, m) = e.dispatch(db, &p).unwrap().unwrap();
        // Desk C2 also updates the authority. Exercise the independent
        // persistent fence by changing only the two durable gate revisions.
        db.execute_batch(
            "UPDATE dispatch_gates SET held=1,gate_revision=2;
                          UPDATE dispatch_gates SET held=0,gate_revision=3;",
        )
        .unwrap();
        assert!(e
            .run(p.task())
            .member(&m)
            .claim(db, 1, &digest(&"stale"), &e.route, ("USD", 5), timestamp())
            .is_err());
        assert_eq!(count(db, "assignment_attempt"), 0);
        assert!(!e.finish(db, p.task(), &m).unwrap());
        e.authority.release_key(&key);
        assert_eq!(count(db,"tasks WHERE state='failed' AND json_extract(budget_json,'$.attempts.'||task_id||'.usage.total') IS NULL"),1);
    })
}

#[test]
fn two_paid_rounds_and_one_approved_pure_tool_share_one_root_and_cap() {
    fixture_with(true, &["calculate"], |_, db, e| {
        let p = e.prepare(db, ID).unwrap();
        let (_, key, m) = e.dispatch(db, &p).unwrap().unwrap();
        let raw = e.run(p.task());
        let run = raw.member(&m);
        assert_eq!(m.remaining_micros(db), Ok(100));
        run.claim(db, 1, &digest(&"first"), &e.route, ("USD", 20), timestamp())
            .unwrap();
        assert!(m.can_spend(db).is_err());
        run.returned(
            db,
            1,
            "tool",
            &json!({"input":6,"output":5,"total":11,"currency":"USD","cost_micros":20}),
        )
        .unwrap();
        assert_eq!(m.remaining_micros(db), Ok(80));
        let mut call = json!({"name":"text_stats","id":"step1","arguments":{"operation":"sum","values":[1,2]}});
        assert!(run.ask(db, 1, &call, &id().unwrap(), timestamp()).is_err());
        call["name"] = json!("calculate");
        let challenge = run.ask(db, 1, &call, &id().unwrap(), timestamp()).unwrap();
        run.decide(db, &challenge, true, timestamp()).unwrap();
        run.complete(db, challenge, &json!({"value":"3"}), timestamp())
            .unwrap();
        assert!(run
            .claim(
                db,
                2,
                &digest(&"second"),
                &e.route,
                ("USD", 81),
                timestamp()
            )
            .is_err());
        run.claim(
            db,
            2,
            &digest(&"second"),
            &e.route,
            ("USD", 80),
            timestamp(),
        )
        .unwrap();
        run.returned(
            db,
            2,
            "answer",
            &json!({"input":2,"output":3,"total":5,"currency":"USD","cost_micros":80}),
        )
        .unwrap();
        assert_eq!(m.remaining_micros(db), Ok(0));
        assert!(m.can_spend(db).is_err());
        assert_eq!(count(db, "assignment_attempt WHERE call_kind='round'"), 2);
        assert_eq!(count(db, "assignment_attempt WHERE call_kind='tool'"), 1);
        assert!(e.finish(db, p.task(), &m).unwrap());
        e.authority.release_key(&key);
        assert_eq!(count(db,"tasks WHERE state='needs_review' AND json_extract(budget_json,'$.attempts.'||task_id||'.usage.total')=16
            AND json_extract(budget_json,'$.attempts.'||task_id||'.usage.cost_micros')=100"),1);
        review(db, &e.scope, p.task(), true).unwrap();
    })
}

#[test]
fn api_late_receipt_survives_revocation_but_cannot_publish_or_renew() {
    fixture(true, |_, db, e| {
        let p = e.prepare(db, ID).unwrap();
        let (_, _, m) = e.dispatch(db, &p).unwrap().unwrap();
        let run = e.run(p.task());
        run.member(&m)
            .claim(
                db,
                1,
                &digest(&"attempt"),
                &e.route,
                ("USD", 5),
                timestamp(),
            )
            .unwrap();
        db.execute("DELETE FROM model_access WHERE permit=?", [&e.permit])
            .unwrap();
        e.authority.disconnect();
        assert!(run.member(&m).check(db, timestamp()).is_err());
        run.member(&m)
            .returned(
                db,
                1,
                "answer",
                &json!({"input":4,"output":1,"total":5,"currency":"USD","cost_micros":2}),
            )
            .unwrap();
        assert!(!e.finish(db, p.task(), &m).unwrap());
        assert!(e.finish(db, p.task(), &m).is_err());
        assert_eq!(count(db,"personal_inference WHERE status='failed' AND answer IS NULL AND error_code='ERR_POLICY_CHANGED'"),1);
        assert_eq!(
            count(
                db,
                "tasks WHERE json_extract(budget_json,'$.attempts.'||task_id||'.usage.total')=5"
            ),
            1
        );
    })
}

fn stop(db: &mut Connection, e: &Example, task: &str, m: &Member) -> Result<bool> {
    finish_member(
        db,
        &e.scope,
        task,
        "stopped",
        None,
        Some("ERR_PLAN_CANCELLED"),
        Usage::default(),
        None,
        timestamp(),
        m,
    )
}

#[test]
fn api_stop_waits_for_the_claimed_round_and_keeps_its_charge() {
    fixture(true, |_, db, e| {
        let p = e.prepare(db, ID).unwrap();
        let (_, key, m) = e.dispatch(db, &p).unwrap().unwrap();
        let raw = e.run(p.task());
        let run = raw.member(&m);
        let hash = digest(&"in flight");
        run.claim(db, 1, &hash, &e.route, ("USD", 8), timestamp())
            .unwrap();
        assert_eq!(stop(db, e, p.task(), &m), Err(CONFLICT));
        assert_eq!(count(db, "api_rounds WHERE state='claimed'"), 1);
        assert_eq!(count(db, "personal_inference WHERE status='running'"), 1);
        run.returned(
            db,
            1,
            "answer",
            &json!({"input":3,"output":1,"total":4,"currency":"USD","cost_micros":7}),
        )
        .unwrap();
        assert!(!stop(db, e, p.task(), &m).unwrap());
        e.authority.release_key(&key);
        assert_eq!(
            count(
                db,
                "personal_inference WHERE status='stopped' AND answer IS NULL"
            ),
            1
        );
        assert_eq!(
            count(
                db,
                "tasks WHERE state='cancelled'
            AND json_extract(budget_json,'$.attempts.'||task_id||'.usage.total')=4
            AND json_extract(budget_json,'$.attempts.'||task_id||'.usage.cost_micros')=7
            AND json_extract(budget_json,'$.attempts.'||task_id||'.usage_pending')=0"
            ),
            1
        );
    })
}

#[test]
fn api_stop_waits_for_dispatched_tool_settlement() {
    fixture_with(true, &["calculate"], |_, db, e| {
        let p = e.prepare(db, ID).unwrap();
        let (_, key, m) = e.dispatch(db, &p).unwrap().unwrap();
        let raw = e.run(p.task());
        let run = raw.member(&m);
        let hash = digest(&"tool request");
        run.claim(db, 1, &hash, &e.route, ("USD", 8), timestamp())
            .unwrap();
        run.returned(
            db,
            1,
            "tool",
            &json!({"input":3,"output":1,"total":4,"currency":"USD","cost_micros":7}),
        )
        .unwrap();
        let call =
            json!({"name":"calculate","id":"step1","arguments":{"operation":"sum","values":[1,2]}});
        let challenge = run.ask(db, 1, &call, &id().unwrap(), timestamp()).unwrap();
        run.decide(db, &challenge, true, timestamp()).unwrap();
        assert_eq!(stop(db, e, p.task(), &m), Err(CONFLICT));
        assert_eq!(count(db, "tool_journal WHERE state='dispatched'"), 1);
        run.complete(db, challenge, &json!({"value":"3"}), timestamp())
            .unwrap();
        assert!(!stop(db, e, p.task(), &m).unwrap());
        e.authority.release_key(&key);
        assert_eq!(count(db, "tool_journal WHERE state='completed'"), 1);
        assert_eq!(
            count(
                db,
                "tasks WHERE state='cancelled'
            AND json_extract(budget_json,'$.attempts.'||task_id||'.usage.cost_micros')=7"
            ),
            1
        );
    })
}
