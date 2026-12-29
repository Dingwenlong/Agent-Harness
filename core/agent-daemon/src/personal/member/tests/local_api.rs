//! Explicit, test-binary-only two-request OpenAI exercise. Never invoked by
//! the daemon, Electron, the normal test suite or an isolated workspace RPC.
use super::*;
use agent_storage::local_tasks::store::calls::Run;

mod late;

const PROVIDER: &str = "OpenAI";
const MODEL: &str = "gpt-5.4-nano-2026-03-17";
const GOAL: &str = "Return exactly B2-OK as plain text. No tools.";
const INSTRUCTION: &str = "Return only the requested code.";
const MAX_PAIR_USD_MICROS: u64 = 165_120;

#[test]
#[ignore = "manual rehearsal requires a current reviewed tariff, never sends"]
fn offline() {
    exercise(false, MODEL).unwrap();
}

#[test]
#[ignore = "interactive Windows only, separate capped OpenAI key, two paid requests"]
fn capped_openai() {
    if std::env::var("CENTAURUS_B2_CAPPED_TEST").as_deref() != Ok("OpenAI-two-synthetic-requests") {
        panic!("separate capped test key and explicit opt-in required");
    }
    exercise(true, MODEL).unwrap();
}

fn exercise(interactive: bool, model: &'static str) -> Result<()> {
    let quote = provider_wire::member_quote(PROVIDER, model, now()?)?;
    if quote.0 != "USD" || !(1..=MAX_PAIR_USD_MICROS / 2).contains(&quote.1) {
        return Err(STALE);
    }
    // Collect the one-time credential before the slow schema rehearsal.
    // Only this process owns the buffer. Any failed rehearsal drops it.
    let mut early = if model == late::SOL {
        let grant = late::Batch::open(interactive, quote)?;
        if interactive {
            println!("Validating revocation on a separate offline fixture first");
            exercise(false, late::SOL)?;
            println!("Offline validation passed");
        }
        Some(grant)
    } else {
        None
    };
    let mut result = Err(INVALID);
    Tasks::with_isolated_member(interactive, |tasks, root, owner| {
        result = run(tasks, root, owner, interactive, model, quote, early.take());
    });
    result
}

// The only two possible payloads are selected by the test, never by an
// environment variable, an IPC caller, the model or the operator.
struct Probe<'a> {
    tasks: &'a Tasks,
    store: &'a Store,
    space: String,
    session: String,
    target: Target,
    quote: Quote,
    interactive: bool,
    issued: u8,
    batch: Option<late::Batch>,
}

struct Answer {
    text: Result<String>,
    usage: Value,
}

impl Probe<'_> {
    fn current(&self) -> Result<()> {
        self.tasks.authority.check()?;
        if self.store.selected()? != (&self.space, &self.session)
            || self.target != Target::resolve(self.store, PROVIDER, &self.target.model)?
            || self.target.quote != Some(self.quote)
        {
            return Err(STALE);
        }
        Ok(())
    }

    fn manage(&self, space: Option<&str>, request: Value) -> Result<Value> {
        let (caller, intent) = self.tasks.member_store(|db| {
            let c = db.bot_caller(space.map(str::to_owned), true)?;
            let p = db.bot_prepare(&c, &id()?, &request, now()?)?;
            Ok((c, p))
        })?;
        let wait = Duration::from_secs(120);
        let a = &self.tasks.authority;
        let proof = if let Some(batch) = &self.batch {
            batch.consume(self, &intent)?
        } else {
            self.tasks
                .member_lite
                .get()
                .ok_or(STALE)?
                .bot(
                    a,
                    space,
                    &intent,
                    Arc::new(AtomicBool::new(true)),
                    Instant::now() + wait,
                )?
                .recv_timeout(wait)
                .map_err(|_| CANCEL)?
                .consume_bot(a, space, &intent)?
        };
        self.tasks
            .member_store(|db| db.bot_commit(&caller, intent, &proof, now()?))
    }

    fn approve(
        &self,
        request: Value,
        trial: bool,
    ) -> Result<(Pending, Arc<crate::desktop::MemberFlight>, String)> {
        let mut slot = Session::default();
        let action = request["action"].clone();
        let key = id()?;
        let p = slot.prepare(
            self.tasks,
            self.store,
            Prepare {
                space: self.space.clone(),
                session: self.session.clone(),
                op_key: key.clone(),
                request,
                route: trial.then(|| Selector {
                    provider: PROVIDER.into(),
                    model: self.target.model.clone(),
                }),
            },
        )?;
        let (pending, flight) = slot.0.take().ok_or(STALE)?;
        let decision = serde_json::from_value(json!({"space":self.space, "action":action,
            "op_key":key,"request_digest":p["request_digest"],"intent_ref":p["intent_ref"]}))
        .map_err(|_| INVALID)?;
        if !pending.matches(&decision)
            || pending.target != self.target
            || pending.cap != Some(self.quote)
        {
            return Err(STALE);
        }
        self.current()?;
        let proof = if let Some(batch) = &self.batch {
            batch.consume(self, &pending.intent)?
        } else {
            pending.confirm(self.tasks, &Arc::new(AtomicBool::new(true)), &self.space)?
        };
        self.current()?;
        Ok((pending, flight, proof))
    }

    fn post(
        &mut self,
        text: &str,
        instructions: &str,
        expected: &str,
        task: Option<&str>,
    ) -> Answer {
        let mut usage = json!({});
        let text = (|| {
            self.current()?;
            let allowed = match self.issued {
                0 => {
                    expected
                        .strip_prefix("B2-")
                        .is_some_and(|v| agent_proto::local_tasks::hex(v, 12))
                        && text == format!("Return exactly {expected} as plain text. No tools.")
                }
                1 => expected == "B2-OK" && text == GOAL,
                _ => false,
            };
            let frozen = json!({"role":"Checker","instructions":INSTRUCTION,
                "deliverable":"Text","requirements":["Only the code"]})
            .to_string();
            if !allowed || instructions != frozen {
                return Err(INVALID);
            }
            let key = self
                .store
                .api_key(PROVIDER, &self.target.model, self.target.revision)?;
            self.issued += 1;
            let after_headers = || {
                if let Some(task) = task {
                    late::fence(self, task)?;
                }
                Ok(())
            };
            if let Some(batch) = &self.batch {
                batch.check(self.issued)?;
                if (self.issued == 2) != task.is_some() {
                    return Err(STALE);
                }
                if !self.interactive {
                    after_headers()?;
                }
            }
            if !self.interactive {
                if key.as_str() != "synthetic-key-only" {
                    return Err(STALE);
                }
                usage = json!({"input":3,"output":1,"total":4,"currency":"USD","cost_micros":2});
                return Ok(expected.to_owned());
            }
            if !key.starts_with("sk-") {
                return Err(INVALID);
            }
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| VAULT)?;
            println!(
                "OpenAI {} request {} reserved_usd_micros={} utc_ms={}",
                self.target.model,
                self.issued,
                self.quote.1,
                now()?
            );
            let v = if self.batch.is_some() {
                rt.block_on(provider_wire::send_sol_probe(
                    &key,
                    text,
                    instructions,
                    self.quote,
                    after_headers,
                ))?
            } else {
                rt.block_on(provider_wire::send_member(
                    PROVIDER,
                    MODEL,
                    &key,
                    text,
                    instructions,
                    &[],
                    &[],
                    self.quote,
                ))?
            };
            usage = v.usage;
            if v.rejected
                || v.reply.call.is_some()
                || v.cost_basis == "unknown"
                || usage["currency"] != "USD"
                || !usage["cost_micros"]
                    .as_u64()
                    .is_some_and(|m| (1..=self.quote.1).contains(&m))
                || v.reply.answer.trim() != expected
            {
                return Err("ERR_CUSTOM_RESULT");
            }
            self.current()?;
            Ok(v.reply.answer)
        })();
        if self.interactive {
            println!(
                "phase={} input={} output={} rate_usd_micros={} response={}",
                self.issued,
                usage["input"],
                usage["output"],
                usage["cost_micros"],
                text.as_ref().err().copied().unwrap_or("verified")
            );
        }
        Answer { text, usage }
    }

    fn trial(&mut self, bot: &Value, draft: &Value) -> Result<Value> {
        let (p, _flight, proof) = self.approve(
            json!({"action":"bot.trial","bot_id":bot,
            "draft_id":draft["target_id"],"draft_rev":1,"expected":0}),
            true,
        )?;
        let trial = p.intent.disclosure["trial_id"].clone();
        let call = self
            .tasks
            .member_store(|db| {
                db.bot_model_trial_claim(
                    &p.ctx,
                    p.intent,
                    &proof,
                    &self.target.route,
                    PROVIDER,
                    p.cap,
                    now()?,
                )
            })?
            .ok_or(STALE)?;
        let answer = self.post(call.input(), call.instructions(), call.sample(), None);
        let bill = model_trial::Usage {
            input: answer.usage["input"].as_u64(),
            output: answer.usage["output"].as_u64(),
            cost_micros: answer.usage["cost_micros"].as_u64(),
        };
        let current = self.current().is_ok();
        let end = match &answer.text {
            Ok(v) => TrialEnd::Completed(v),
            Err(_) => TrialEnd::Failed,
        };
        let verified = self.tasks.member_store(|db| {
            db.bot_model_trial_finish(
                &call,
                end,
                bill,
                current.then_some(&self.target.route),
                now()?,
            )
        })?;
        answer.text?;
        if !verified {
            return Err(STALE);
        }
        Ok(trial)
    }

    fn assign(&mut self, bot: &Value, generation: Value) -> Result<()> {
        let (p, _flight, proof) = self.approve(
            json!({"action":"assignment.request","session":self.session,
            "bot_id":bot,"generation":generation,"version":1,"expected":1,"goal":GOAL}),
            false,
        )?;
        let approval = MemberApproval::new(p.intent, &proof)?;
        let claim = ledger::Claim {
            id: approval.task(),
            text: approval.goal(),
            model: &self.target.model,
            account: PROVIDER,
            instructions: provider_wire::endpoint(PROVIDER).ok_or(INVALID)?,
            now_ms: now()?,
            team: None,
            decision_for: None,
        };
        let current = CurrentRoute {
            route: &self.target.route,
            label: PROVIDER,
            cap: p.cap,
        };
        let authority = &self.tasks.authority;
        let (dispatch, key, member) = self
            .store
            .with_core(|db, c| {
                ledger::dispatch_member(
                    db,
                    &self.target.scope(c),
                    &claim,
                    approval.permit(),
                    authority,
                    &approval,
                    current,
                )
            })?
            .ok_or(STALE)?;
        let _guard = Foreground {
            authority: authority.clone(),
            key,
        };
        if member.tools() != &json!([])
            || dispatch.model() != self.target.model
            || dispatch.input() != GOAL
        {
            return Err(STALE);
        }
        let space = self.space.clone();
        let session = self.session.clone();
        let run = Run {
            authority,
            owner: &dispatch.route().owner_id,
            space: &space,
            session: &session,
            task: approval.task(),
            permit: member.permit(),
            preferences: &[],
            preference_digest: "",
        };
        let hash = digest(&(
            dispatch.route(),
            approval.task(),
            1,
            dispatch.input(),
            approval.instructions(),
            json!([]),
            json!([]),
        ));
        self.store.with_core(|db, _| {
            run.member(&member)
                .claim(db, 1, &hash, &self.target.route, self.quote, now()?)
        })?;
        let late = self.batch.is_some();
        let answer = self.post(
            dispatch.input(),
            approval.instructions(),
            "B2-OK",
            late.then(|| approval.task()),
        );
        let (kind, state, output, error) = match &answer.text {
            Ok(v) => ("answer", "completed", Some(v.as_str()), None),
            Err(_) => ("failed", "failed", None, Some("ERR_CUSTOM_RESULT")),
        };
        let done = self.store.with_core(|db, c| {
            run.member(&member).returned(db, 1, kind, &answer.usage)?;
            ledger::finish_member(
                db,
                &self.target.scope(c),
                approval.task(),
                state,
                output,
                error,
                Usage::default(),
                None,
                now()?,
                &member,
            )
        })?;
        answer.text?;
        if done == late || self.issued != 2 || self.store.unsettled()? {
            return Err(STALE);
        }
        if late {
            return late::check_settlement(self, &approval, &member, &answer.usage);
        }
        self.store.with_core(|db, _| {
            let ok: bool = db
                .query_row(
                    "SELECT
                (SELECT count(*) FROM bot_trial_result WHERE verdict='verified')=1
                AND (SELECT count(*) FROM assignment_attempt WHERE call_kind='round')=1
                AND (SELECT count(*) FROM tasks WHERE state='needs_review' AND task_id=?1
                AND json_extract(budget_json,'$.attempts.'||task_id||'.usage.total')=?2
                AND json_extract(budget_json,'$.attempts.'||task_id||'.usage.cost_micros')=?3)=1",
                    rusqlite::params![
                        approval.task(),
                        answer.usage["total"].as_u64(),
                        answer.usage["cost_micros"].as_u64()
                    ],
                    |r| r.get(0),
                )
                .map_err(|_| VAULT)?;
            if !ok {
                return Err(STALE);
            }
            Ok(())
        })
    }
}

fn run(
    tasks: &Tasks,
    root: &Path,
    owner: &str,
    interactive: bool,
    model: &str,
    quote: Quote,
    early: Option<(late::Batch, Zeroizing<String>)>,
) -> Result<()> {
    let dir = std::env::temp_dir().join(id()?);
    vault::secure::create_new_private(&dir)?;
    let profile = Profile(dir);
    let v = vault::Vault::open_test(&profile.0)?;
    let mut s = Store::unified(v, &root.join("project-tasks/tasks.sqlite3"), owner)?;
    let (space, session) = s.with_core(|db, c| cloud::target(db, &c.owner, None, None))?;
    s.select_project(store::Project {
        space: Some(space.clone()),
        session: Some(session.clone()),
    })?;
    let generation: i64 = s.with_core(|db, c| {
        let permit = cloud::permit(db, &c.owner, &space, &session)?;
        cloud::grant(db, &c.owner, &space, &session, &permit)?;
        db.query_row(
            "SELECT generation FROM visible_sessions WHERE session_id=?",
            [&session],
            |r| r.get(0),
        )
        .map_err(|_| VAULT)
    })?;
    let saved = tasks.member_store(|db| {
        db.write_session(
            serde_json::from_value(json!({
        "space":space,"id":session,"generation":generation,"goal":GOAL,
        "model":"auto","kind":"","sources":[],"message":null}))
            .map_err(|_| INVALID)?,
        )
    })?;
    let (batch, key) = if model == late::SOL {
        let (permit, key) = early.ok_or(STALE)?;
        (Some(permit), key)
    } else {
        (
            None,
            if interactive {
                println!("OpenAI · temporary DPAPI profile ready · awaiting Win32 key entry");
                provider_prompt::ask(
                    PROVIDER,
                    MODEL,
                    provider_wire::endpoint(PROVIDER).ok_or(INVALID)?,
                    false,
                    &Arc::new(AtomicBool::new(true)),
                )?
                .ok_or(CANCEL)?
            } else {
                Zeroizing::new("synthetic-key-only".to_owned())
            },
        )
    };
    s.set_key_models(PROVIDER, &[model.to_owned()], 0, Some(&key))?;
    drop(key);
    let mut probe = Probe {
        tasks,
        store: &s,
        space: space.clone(),
        session,
        target: Target::resolve(&s, PROVIDER, model)?,
        batch,
        quote,
        interactive,
        issued: 0,
    };
    let bot = probe.manage(None, json!({"action":"bot.create","label":"Code checker"}))?["bot_id"]
        .clone();
    let draft = probe.manage(
        None,
        json!({"action":"bot.revision.save","bot_id":bot,"expected":0,
        "base_version":0,"model":true,"tools":[],"role":"Checker","instructions":INSTRUCTION,
        "deliverable":"Text","requirements":["Only the code"]}),
    )?;
    println!("Synthetic role saved");
    let trial = probe.trial(&bot, &draft)?;
    println!("Trial verified");
    probe.manage(None,json!({"action":"bot.revision.publish","bot_id":bot,"space":space,"trial_id":trial,"expected":0}))?;
    probe.manage(Some(&space),json!({"action":"bot.binding.enable","bot_id":bot,"trial_id":trial,"version":1,"expected":0}))?;
    println!("Binding verified");
    probe.assign(&bot, json!(saved))?;
    println!("Original task and meter verified");
    Ok(())
}
