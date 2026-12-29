//! One metered, synthetic probe. Trials have no task, output file, turn or
//! preference. The host resolves the account and cost envelope, never IPC.
use super::*;

pub fn boundary() -> Value {
    json!({"level":3,"action":"text","object":"explicit_text","location":"model",
        "recipient":"requester","writes":false,"network":true,"effects":"text_only",
        "max_chars":500,"source":"manual","review":"human","tools":[]})
}

type Cap<'a> = Option<(&'a str, u64)>;

pub(super) fn with_tools(names: &[String]) -> Result<Value> {
    if names.len() > 4
        || names.iter().enumerate().any(|(i, s)| {
            !matches!(
                s.as_str(),
                "calculate" | "group_items" | "text_stats" | "tool_search"
            ) || names[..i].contains(s)
        })
    {
        return Err(DENIED);
    }
    let mut b = boundary();
    b["tools"] = json!(names);
    Ok(b)
}

fn budget(route: &Value, label: &str, cap: Cap<'_>) -> Result<Value> {
    let id = route["account"].as_str().ok_or(DENIED)?;
    let model = route["model"].as_str().ok_or(DENIED)?;
    if route.as_object().map(|v| v.len()) != Some(8)
        || route["channel"] != "model"
        || !hex(id, 64)
        || route["config_revision"].as_i64().unwrap_or(0) <= 0
        || !model
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        || model.len() > 128
        || ["..", "//", ":/"].iter().any(|bad| model.contains(bad))
        || !model
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.:/-".contains(&c))
    {
        return Err(DENIED);
    }
    let api = match label {
        "Claude" => "anthropic",
        "OpenAI" => "openai",
        "Gemini" => "google",
        "DeepSeek" => "deepseek",
        _ => "",
    };
    match (route["meter"].as_str(), cap) {
        (Some("single"), None)
            if route["billing"] == "chatgpt_plan"
                && route["provider"] == "openai"
                && route["auth_method"] == "chatgpt_oauth"
                && label
                    .strip_prefix("ChatGPT ")
                    .is_some_and(|s| s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit())) =>
        {
            Ok(json!({"max_calls":1,"max_cost_micros":null,"currency":null}))
        }
        (Some("rounds"), Some((currency, amount)))
            if route["billing"] == "api_project"
                && !api.is_empty()
                && route["provider"] == api
                && route["auth_method"] == "api_key"
                && currency.len() == 3
                && currency.bytes().all(|b| b.is_ascii_uppercase())
                && (1..1_u64 << 53).contains(&amount) =>
        {
            Ok(json!({"max_calls":6,"max_cost_micros":amount,"currency":currency}))
        }
        _ => Err(DENIED),
    }
}

// A local draft cannot be upgraded by selecting a model at trial time.
pub(super) fn resolve(
    db: &Connection,
    owner: &str,
    space: &str,
    bot: &str,
    draft: &str,
    rev: i64,
    frozen: &Value,
) -> Result<Value> {
    let route = &frozen["route"];
    let label = frozen["account_label"].as_str().ok_or(DENIED)?;
    let cap = frozen["budget"]["currency"]
        .as_str()
        .zip(frozen["budget"]["max_cost_micros"].as_u64());
    let mut limit = budget(route, label, cap)?;
    let (raw, seal): (String, String) = db
        .query_row(
            "SELECT role_json,digest FROM bot_draft WHERE owner_id=?1 AND bot_id=?2 AND draft_id=?3
        AND draft_rev=?4 AND instruction_revision=1 AND draft_rev=(SELECT max(draft_rev)
          FROM bot_draft WHERE owner_id=?1 AND bot_id=?2 AND draft_id=?3)",
            params![owner, bot, draft, rev],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db_error)?
        .ok_or(STALE)?;
    let role: Value = serde_json::from_str(&raw).map_err(|_| DENIED)?;
    let tools: Vec<String> =
        serde_json::from_value(role["boundary"]["tools"].clone()).map_err(|_| DENIED)?;
    let scope = with_tools(&tools)?;
    if tools.is_empty() {
        limit["max_calls"] = json!(1)
    } else if route["meter"] != "rounds" {
        return Err(DENIED);
    }
    if role["boundary"] != scope || digest(&(1, &raw)) != seal {
        return Err(DENIED);
    }
    transition::enabled(db, owner, space)?;
    let project = transition::gate(db, owner, space)?.1;
    let (policy, settings) = context::profile(db, owner, space)?;
    if settings.no_model || !settings.required.is_empty() {
        return Err(DENIED);
    }
    let instructions = json!({"role":role["role"],"instructions":role["instructions"],
        "deliverable":role["deliverable"],"requirements":role["requirements"]})
    .to_string();
    order::configure(
        db,
        json!({"instructions":instructions,"role_digest":seal,"instruction_revision":1,
        "route":route,"account_label":label,"actions":["text"],"dependencies":[],
        "method_evidence":digest(&json!([])),"budget":limit,"boundary":scope,"tools":tools,
        "project_epoch":project,"policy_revision":policy,"policy_digest":digest(&settings)}),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Probe {
    action: String,
    bot_id: String,
    draft_id: String,
    draft_rev: i64,
    expected: i64,
}

#[allow(clippy::too_many_arguments)]
fn preview(
    db: &Connection,
    owner: &str,
    ctx: &Caller,
    key: &str,
    request: &Value,
    session: &str,
    route: &Value,
    label: &str,
    cap: Cap<'_>,
) -> Result<Value> {
    let q: Probe = serde_json::from_value(request.clone()).map_err(|_| INVALID)?;
    let space = ctx.project();
    if !valid_id(key)
        || !valid_id(session)
        || !valid_id(&q.bot_id)
        || !valid_id(&q.draft_id)
        || q.action != "bot.trial"
        || q.draft_rev < 1
        || q.expected < 0
    {
        return Err(INVALID);
    }
    ctx.check(db, owner, &q.action, true)?;
    let permit = cloud::permit(db, owner, space, session)?;
    if !cloud::allowed(db, owner, space, session, &permit)? {
        return Err(DENIED);
    }
    let profile = queries::profile(db, owner, &q.bot_id)?;
    let binding = queries::binding(db, owner, space, &q.bot_id)?;
    if profile["status"] != "active" || binding["control_epoch"] != q.expected {
        return Err(STALE);
    }
    let config = resolve(
        db,
        owner,
        space,
        &q.bot_id,
        &q.draft_id,
        q.draft_rev,
        &json!({"route":route,"account_label":label,"budget":budget(route,label,cap)?}),
    )?;
    let trial = operation_ref(owner, ctx, key, &q.action)[..32].to_owned();
    authorize_probe(&config, "text")?;
    let sample = format!("B2-{}", &digest(&("probe.v1", &trial))[..12]);
    let input = format!("Return exactly {sample} as plain text. No tools.");
    Ok(
        json!({"request":request,"trial_id":trial,"profile":profile,"binding":binding,
              "project":queries::project(db,owner,space)?,"session":session,"permit":permit,
              "config":config,"sample":sample,"input":input,"max_calls":1,"tools":[]}),
    )
}

/// Not serializable. The still-current client may issue this once. An existing
/// operation returns no call even if the response was lost before delivery.
pub struct TrialCall {
    connection: String,
    owner: String,
    space: String,
    op: String,
    id: String,
    digest: String,
    request: Value,
    caller: Caller,
    key: String,
    evidence: Value,
    started: i64,
}
impl TrialCall {
    pub fn sample(&self) -> &str {
        self.evidence["sample"].as_str().unwrap()
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn input(&self) -> &str {
        self.evidence["input"].as_str().unwrap()
    }
    pub fn instructions(&self) -> &str {
        self.evidence["config"]["instructions"].as_str().unwrap()
    }
}

pub enum TrialEnd<'a> {
    Completed(&'a str),
    Failed,
    Stopped,
    Interrupted,
}
pub struct Usage {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cost_micros: Option<u64>,
}

impl Store {
    #[allow(clippy::too_many_arguments)]
    pub fn bot_model_trial_prepare(
        &self,
        ctx: &Caller,
        key: &str,
        request: &Value,
        session: &str,
        route: &Value,
        label: &str,
        cap: Cap<'_>,
        now: i64,
    ) -> Result<Intent> {
        if now <= 0 {
            return Err(INVALID);
        }
        let a = self.bot_authority(ctx)?;
        let tx = self.db.unchecked_transaction().map_err(db_error)?;
        let disclosure = preview(
            &tx,
            &self.owner,
            ctx,
            key,
            request,
            session,
            route,
            label,
            cap,
        )?;
        let request_digest = fingerprint(
            &self.owner,
            ctx,
            key,
            "bot.trial",
            "b2.model_trial.v1",
            &disclosure,
        );
        a.check()?;
        Ok(Intent {
            action: "bot.trial".into(),
            key: key.into(),
            request_digest,
            disclosure,
            expires_ms: now.checked_add(120_000).ok_or(INVALID)?,
            request: request.clone(),
            caller: ctx.clone(),
            connection: a.connection_id().into(),
            until: Instant::now() + Duration::from_secs(120),
            issued: now,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn bot_model_trial_claim(
        &mut self,
        ctx: &Caller,
        intent: Intent,
        decision: &str,
        route: &Value,
        label: &str,
        cap: Cap<'_>,
        now: i64,
    ) -> Result<Option<TrialCall>> {
        let a = self.bot_authority(ctx)?;
        let owner = &self.owner;
        let space = ctx.project();
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        if !receipt(
            &tx,
            owner,
            ctx,
            "bot.trial",
            &intent.key,
            &intent.request_digest,
        )?
        .is_null()
        {
            a.check()?;
            return Ok(None);
        }
        if intent.action != "bot.trial"
            || intent.caller != *ctx
            || intent.connection != a.connection_id()
            || now < intent.issued
            || now >= intent.expires_ms
            || Instant::now() >= intent.until
        {
            return Err(STALE);
        }
        let evidence = preview(
            &tx,
            owner,
            ctx,
            &intent.key,
            &intent.request,
            intent.disclosure["session"].as_str().ok_or(INVALID)?,
            route,
            label,
            cap,
        )?;
        if evidence != intent.disclosure
            || fingerprint(
                owner,
                ctx,
                &intent.key,
                "bot.trial",
                "b2.model_trial.v1",
                &evidence,
            ) != intent.request_digest
        {
            return Err(STALE);
        }
        let q: Probe = serde_json::from_value(intent.request.clone()).map_err(|_| INVALID)?;
        let trial = evidence["trial_id"].as_str().ok_or(INVALID)?;
        let op = record_operation(
            &tx,
            owner,
            ctx,
            "bot.trial",
            &intent.key,
            &intent.request_digest,
            &q.bot_id,
            trial,
            q.expected,
            decision,
            now,
        )?;
        let config = &evidence["config"];
        let expires = now.checked_add(trial::TRIAL_MS).ok_or(INVALID)?;
        tx.execute(
            "INSERT INTO bot_trial VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,'model',?,?)",
            params![
                owner,
                space,
                q.bot_id,
                trial,
                q.draft_id,
                q.draft_rev,
                evidence["profile"]["control_epoch"].as_i64(),
                q.expected,
                config["project_epoch"].as_i64(),
                config["policy_revision"].as_i64(),
                config.to_string(),
                digest(config),
                digest(&("b2.trial.sample.v1", owner, space, &evidence["input"])),
                expires,
                op
            ],
        )
        .map_err(db_error)?;
        let id = digest(&("b2.trial.request.v1", &op))[..32].to_owned();
        tx.execute(
            "INSERT INTO bot_trial_call(owner_id,space_id,trial_id,request_id,request_digest,
            route_digest,reservation_ref,started_ms) VALUES(?,?,?,?,?,?,?,?)",
            params![
                owner,
                space,
                trial,
                id,
                intent.request_digest,
                digest(route),
                op,
                now
            ],
        )
        .map_err(|e| match &e {
            rusqlite::Error::SqliteFailure(_, Some(msg)) if msg == "bot_owner_busy" => {
                "ERR_PLAN_BUSY"
            }
            rusqlite::Error::SqliteFailure(_, Some(msg)) if msg == "bot_request_conflict" => {
                CONFLICT
            }
            _ => db_error(e),
        })?;
        a.commit_if_current(|| tx.commit().map_err(|_| "ERR_BOT_UNKNOWN"))?;
        Ok(Some(TrialCall {
            connection: intent.connection,
            owner: owner.clone(),
            space: space.into(),
            op,
            id,
            digest: intent.request_digest,
            request: intent.request,
            caller: ctx.clone(),
            key: intent.key,
            evidence,
            started: now,
        }))
    }

    /// Settle the original reservation even after authority loss. Only a still
    /// live grant and exact reply may create usable evidence. No answer text
    /// or session permit is copied into the trial tables.
    pub fn bot_model_trial_finish(
        &mut self,
        call: &TrialCall,
        end: TrialEnd<'_>,
        usage: Usage,
        current_route: Option<&Value>,
        now: i64,
    ) -> Result<bool> {
        if call.owner != self.owner || now < call.started {
            return Err(DENIED);
        }
        let authority = self.bot_authority(&call.caller).ok();
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let e = &call.evidence;
        let config = &e["config"];
        let route = &config["route"];
        let cap = config["budget"]["currency"]
            .as_str()
            .zip(config["budget"]["max_cost_micros"].as_u64());
        let bill = json!({"input":usage.input,"output":usage.output,"cost_micros":usage.cost_micros,
            "currency":config["budget"]["currency"]});
        let (status, answer) = match end {
            TrialEnd::Completed(s) => ("completed", Some(s)),
            TrialEnd::Failed => ("failed", None),
            TrialEnd::Stopped => ("stopped", None),
            TrialEnd::Interrupted => ("interrupted", None),
        };
        let seal = digest(&(
            "b2.trial.end.v1",
            &call.op,
            &call.digest,
            status,
            answer,
            &bill,
        ));
        let trial = e["trial_id"].as_str().ok_or(DENIED)?;
        let bound = params![
            self.owner,
            call.space,
            trial,
            call.id,
            call.digest,
            call.op,
            digest(route),
            call.started
        ];
        let prior: Option<(String, Option<String>)> = tx
            .query_row(
                "SELECT status,receipt_digest FROM bot_trial_call
            WHERE owner_id=? AND space_id=? AND trial_id=? AND request_id=? AND request_digest=?
            AND reservation_ref=? AND route_digest=? AND started_ms=?",
                bound,
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_error)?;
        match prior {
            Some((s, None)) if s == "running" => {}
            Some((_, Some(saved))) if saved == seal => return Ok(false),
            _ => return Err(CONFLICT),
        }
        let fresh = authority
            .as_ref()
            .is_some_and(|a| a.check().is_ok() && a.connection_id() == call.connection)
            && current_route == Some(route)
            && now - call.started <= 120_000
            && preview(
                &tx,
                &self.owner,
                &call.caller,
                &call.key,
                &call.request,
                e["session"].as_str().ok_or(DENIED)?,
                route,
                config["account_label"].as_str().ok_or(DENIED)?,
                cap,
            )
            .is_ok_and(|v| v == *e);
        let metered = usage
            .input
            .zip(usage.output)
            .and_then(|(i, o)| i.checked_add(o))
            .is_some_and(|n| n > 0)
            && match cap {
                None => usage.cost_micros.is_none(),
                Some((_, max)) => usage.cost_micros.is_some_and(|v| v <= max),
            };
        let negative = authorize_probe(config, "write_source") == Err(DENIED);
        let pass =
            fresh && metered && negative && answer.is_some_and(|s| s.trim() == call.sample());
        let gaps = if !fresh {
            "stale"
        } else if !metered {
            "unverified_usage"
        } else {
            "probe_failed"
        };
        if tx.execute("UPDATE bot_trial_call SET status=?,receipt_digest=?,finished_ms=?,usage_json=?
            WHERE owner_id=? AND space_id=? AND request_id=? AND reservation_ref=? AND status='running'",
            params![status,seal,now,bill.to_string(),self.owner,call.space,call.id,call.op]).map_err(db_error)?!=1 {
            return Err(CONFLICT)
        }
        // Do not discard a known cost when a disconnect wins the last
        // race. A failed COMMIT consumes the transaction and is never retried.
        let record = |tx: rusqlite::Transaction<'_>, verified: bool, gap: &str| -> Result<bool> {
            tx.execute(
                "INSERT INTO bot_trial_result VALUES(?,?,?,?,?,?,?,?,?)",
                params![
                    self.owner,
                    call.space,
                    trial,
                    digest(config),
                    seal,
                    digest(&("b2.trial.negative.v1", &call.op, "write_source", negative)),
                    if verified { "verified" } else { "failed" },
                    now,
                    if verified {
                        "[]".into()
                    } else {
                        json!([gap]).to_string()
                    }
                ],
            )
            .map_err(db_error)?;
            tx.commit().map_err(|_| "ERR_BOT_UNKNOWN")?;
            Ok(verified)
        };
        if !pass {
            return record(tx, false, gaps);
        }
        let mut pending = Some(tx);
        let committed = authority
            .ok_or(DENIED)?
            .commit_if_current(|| record(pending.take().ok_or(DENIED)?, true, "").map(|_| ()));
        match pending {
            Some(tx) => record(tx, false, "stale"),
            None => committed.map(|_| true),
        }
    }
}

fn authorize_probe(config: &Value, action: &str) -> Result<()> {
    let tools: Vec<String> = serde_json::from_value(config["tools"].clone()).map_err(|_| DENIED)?;
    if config["actions"] != json!(["text"])
        || config["boundary"] != with_tools(&tools)?
        || action != "text"
    {
        return Err(DENIED);
    }
    Ok(())
}
