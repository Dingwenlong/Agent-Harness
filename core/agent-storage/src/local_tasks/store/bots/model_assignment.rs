//! A model member delegates a single saved input to the ordinary personal
//! ledger. The proof is minted here, never by deserializing a task or token.
use super::*;
use crate::local_tasks::authority::RunKey;
use rusqlite::Transaction;

const ACTION: &str = "assignment.request";
pub(super) const DOMAIN: &str = "b2.assignment.model.v1";

/// Resolve the active model without accepting an assignment route or a budget
/// from the desktop. prepare and reserve re-read the entire binding.
pub fn bound_channel(
    db: &Connection,
    owner: &str,
    ctx: &Caller,
    bot: &str,
) -> Result<(String, String, bool)> {
    ctx.check(db, owner, ACTION, true)?;
    let live = live_config(db, owner, ctx.project(), bot)?;
    let c = &live["config"];
    let provider = match c["route"]["meter"].as_str() {
        Some("single") => "ChatGPT",
        Some("rounds") => c["account_label"].as_str().ok_or(DENIED)?,
        _ => return Err(DENIED),
    };
    Ok((
        provider.to_owned(),
        c["route"]["model"].as_str().ok_or(DENIED)?.to_owned(),
        !c["tools"].as_array().ok_or(DENIED)?.is_empty(),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    action: String,
    bot_id: String,
    version: i64,
    expected: i64,
    session: String,
    generation: i64,
    goal: String,
}

#[allow(clippy::too_many_arguments)]
fn stage(
    db: &Connection,
    owner: &str,
    ctx: &Caller,
    a: &ExecutionAuthority,
    request: &Value,
    route: &Value,
    label: &str,
    cap: Option<(&str, u64)>,
) -> Result<Value> {
    a.check()?;
    if ctx.workspace != a.workspace() || ctx.registration != a.registration() {
        return Err(DENIED);
    }
    ctx.check(db, owner, ACTION, true)?;
    let space = ctx.project();
    let r: Request = serde_json::from_value(request.clone()).map_err(|_| INVALID)?;
    if r.action != ACTION
        || !valid_id(&r.bot_id)
        || !valid_id(&r.session)
        || r.goal.trim().is_empty()
        || order::learn(&r.goal)
        || r.goal.contains('\0')
        || r.goal.chars().count() > 500
        || r.version < 1
        || r.expected < 1
    {
        return Err(INVALID);
    }
    let live = live_config(db, owner, space, &r.bot_id)?;
    let config = &live["config"];
    let budget = &config["budget"];
    let tools = config["tools"].as_array().ok_or(DENIED)?;
    if live["binding_rev"] != r.expected
        || live["version"] != r.version
        || config["account_label"] != label
        || config["route"] != *route
        || route["channel"] != "model"
        || config["actions"] != json!(["text"])
        || config["boundary"]["tools"] != config["tools"]
        || tools.iter().any(|v| {
            !matches!(
                v.as_str(),
                Some("calculate" | "text_stats" | "tool_search" | "group_items")
            )
        })
        || config["dependencies"] != json!([])
        || !config["instructions"].is_string()
    {
        return Err(STALE);
    }
    match (route["meter"].as_str(), cap) {
        (Some("rounds"), Some((currency, ceiling)))
            if ceiling > 0
                && budget["max_calls"] == if tools.is_empty() { 1 } else { 6 }
                && budget["currency"] == currency
                && budget["max_cost_micros"] == ceiling => {}
        (Some("single"), None)
            if tools.is_empty()
                && budget["max_calls"] == 1
                && budget["max_cost_micros"].is_null() => {}
        _ => return Err(DENIED),
    }
    let (generation, raw) = sessions::head(db, owner, space, &r.session)?;
    sessions::check_labels(db, owner, space, &r.session)?;
    let tail = sessions::latest(db, owner, space, &r.session)?;
    let draft = record::parse(&raw)?;
    if generation != r.generation
        || draft["goal"] != r.goal
        || draft["kind"] != ""
        || draft["sources"] != json!([])
        || !matches!(draft["model"].as_str(), Some("auto" | "chatgpt"))
    {
        return Err(STALE);
    }
    let permit = cloud::permit(db, owner, space, &r.session)?;
    if !cloud::allowed(db, owner, space, &r.session, &permit)? {
        return Err(DENIED);
    }
    // The same saved input cannot race a checklist assignment through a
    // different registration, credential, member or billing route.
    let intent = digest(&(
        "b2.intent.local.v1",
        &ctx.workspace,
        owner,
        space,
        &r.session,
        generation,
        tail,
        &r.goal,
    ))[..32]
        .to_owned();
    let task = digest(&("b2.root.model.v1", &intent))[..32].to_owned();
    let profile = queries::profile(db, owner, &r.bot_id)?;
    let role = queries::revision(db, owner, &r.bot_id, r.version)?;
    let project = queries::project(db, owner, space)?;
    Ok(
        json!({"action":ACTION,"space":space,"session":r.session,"generation":generation,
        "draft_model":draft["model"],"tail":tail,"intent_id":intent,"task_id":task,"project":project,
        "bot_id":r.bot_id,"label":profile["label"],"member":live,"role":role,
        "input":r.goal,"route":route,"account_label":label,"permit":permit,
        "sources":[],"tools":tools,"history":false,"preferences":false,"network":true,
        "max_attempts":budget["max_calls"],"fee":cap,"acceptance":"human"}),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn prepare(
    db: &Connection,
    owner: &str,
    ctx: &Caller,
    a: &ExecutionAuthority,
    key: &str,
    request: &Value,
    route: &Value,
    account_label: &str,
    cap: Option<(&str, u64)>,
    now: i64,
) -> Result<Intent> {
    if !valid_id(key) || now <= 0 || request.to_string().len() > 16_384 {
        return Err(INVALID);
    }
    let tx = db.unchecked_transaction().map_err(db_error)?;
    let disclosure = stage(&tx, owner, ctx, a, request, route, account_label, cap)?;
    let request_digest = order::request(&tx, owner, ctx, key, &disclosure)?.0;
    a.check()?;
    Ok(Intent {
        action: ACTION.into(),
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

/// Resolve again from the actual credential lease at dispatch. An approval
/// describes what was shown, never the current account or spending policy.
#[derive(Clone, Copy)]
pub struct CurrentRoute<'a> {
    pub route: &'a Value,
    pub label: &'a str,
    pub cap: Option<(&'a str, u64)>,
}

/// Consumes the host-side intent following the trusted confirmation.
pub struct MemberApproval {
    intent: Intent,
    decision: String,
}
impl MemberApproval {
    pub fn new(intent: Intent, decision: &str) -> Result<Self> {
        let d = &intent.disclosure;
        if intent.action != ACTION
            || !hex(decision, 64)
            || !d["task_id"].is_string()
            || !d["permit"].is_string()
            || !d["input"].is_string()
            || !d["account_label"].is_string()
            || !d["member"]["config"]["instructions"].is_string()
            || d["route"]["channel"] != "model"
        {
            return Err(DENIED);
        }
        Ok(Self {
            intent,
            decision: decision.into(),
        })
    }
    pub fn task(&self) -> &str {
        self.intent.disclosure["task_id"].as_str().unwrap()
    }
    pub fn goal(&self) -> &str {
        self.intent.disclosure["input"].as_str().unwrap()
    }
    pub fn account_label(&self) -> &str {
        self.intent.disclosure["account_label"].as_str().unwrap()
    }
    pub fn instructions(&self) -> &str {
        self.intent.disclosure["member"]["config"]["instructions"]
            .as_str()
            .unwrap()
    }
    pub fn permit(&self) -> &str {
        self.intent.disclosure["permit"].as_str().unwrap()
    }
    pub fn api(&self) -> bool {
        self.route()["meter"] == "rounds"
    }
    pub fn route(&self) -> &Value {
        &self.intent.disclosure["route"]
    }
    pub fn valid(&self) -> Result<()> {
        if Instant::now() >= self.intent.until {
            Err(STALE)
        } else {
            Ok(())
        }
    }
    /// First half of the original writer transaction, immediately before
    /// Home::insert. A duplicate returns no dispatch capability.
    pub fn reserve(
        &self,
        tx: &Transaction<'_>,
        owner: &str,
        space: &str,
        session: &str,
        a: &ExecutionAuthority,
        leased: CurrentRoute<'_>,
        now: i64,
    ) -> Result<Option<Member>> {
        let p = &self.intent;
        let ctx = &p.caller;
        let d = &p.disclosure;
        if ctx.project() != space
            || d["session"] != session
            || ctx.workspace != a.workspace()
            || ctx.registration != a.registration()
        {
            return Err(DENIED);
        }
        a.check()?;
        if !receipt(tx, owner, ctx, ACTION, &p.key, &p.request_digest)?.is_null() {
            return Ok(None);
        }
        self.valid()?;
        if p.connection != a.connection_id()
            || now < p.issued
            || now >= p.expires_ms
            || p.expires_ms != p.issued + 120_000
        {
            return Err(STALE);
        }
        let current = stage(
            tx,
            owner,
            ctx,
            a,
            &p.request,
            leased.route,
            leased.label,
            leased.cap,
        )?;
        if current != *d || order::request(tx, owner, ctx, &p.key, &current)?.0 != p.request_digest
        {
            return Err(STALE);
        }
        let bot = d["bot_id"].as_str().ok_or(DENIED)?;
        let intent = d["intent_id"].as_str().ok_or(DENIED)?;
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM assignment WHERE owner_id=?1 AND space_id=?2 AND intent_id=?3)
             OR EXISTS(SELECT 1 FROM tasks WHERE owner_id=?1 AND task_id=?4)",
            [owner,space,intent,self.task()],|r|r.get::<_,bool>(0)
        ).map_err(db_error)? {
            return Err(CONFLICT)
        }
        let rev = d["member"]["binding_rev"].as_i64().ok_or(DENIED)?;
        let op = record_operation(
            tx,
            owner,
            ctx,
            ACTION,
            &p.key,
            &p.request_digest,
            bot,
            intent,
            rev,
            &self.decision,
            now,
        )?;
        let assignment = digest(&("b2.assignment.model.v1", intent))[..32].to_owned();
        let run = digest(&(
            "b2.run.model.v1",
            owner,
            space,
            self.task(),
            &assignment,
            &op,
        ));
        tx.execute(
            "INSERT INTO assignment_origin VALUES(?,?,?,?,?)",
            [owner, space, self.task(), session, &assignment],
        )
        .map_err(db_error)?;
        Ok(Some(Member {
            owner: owner.into(),
            space: space.into(),
            session: session.into(),
            task: self.task().into(),
            run,
            assignment,
            op,
            bot: bot.into(),
            live: d["member"].clone(),
            permit: self.permit().into(),
            deadline: now.checked_add(120_000).ok_or(INVALID)?,
            authority: a.clone(),
        }))
    }
}

/// Verify the completed evidence, independent of the current pointer and
/// network grant. A charged request alone is not a successful outcome.
pub fn verify_delivery(
    db: &Transaction<'_>,
    owner: &str,
    space: &str,
    session: &str,
    task: &str,
) -> Result<()> {
    let valid:bool=db.query_row(
        "SELECT EXISTS(SELECT 1 FROM bot_model_status s
          JOIN assignment a USING(owner_id,space_id,session_id,task_id,run_id,assignment_id)
          JOIN assignment_origin z USING(owner_id,space_id,session_id,task_id,assignment_id)
          JOIN tasks t USING(owner_id,space_id,session_id,task_id)
          JOIN personal_inference i USING(owner_id,space_id,task_id)
          JOIN bot_operation o USING(owner_id,space_id,bot_id,op_ref)
          JOIN assignment_claim c USING(owner_id,space_id,assignment_id)
          JOIN assignment_attempt x USING(owner_id,space_id,assignment_id,generation)
          JOIN bot_binding_revision b USING(owner_id,space_id,bot_id,binding_rev,version)
          JOIN bot_trial p USING(owner_id,space_id,bot_id,trial_id)
          WHERE s.owner_id=?1 AND s.space_id=?2 AND s.session_id=?3 AND s.task_id=?4
            AND i.status='completed' AND i.answer IS NOT NULL AND s.state IN ('needs_review','completed')
            AND c.generation=1 AND c.gate_revision=1 AND c.decision_digest=o.decision_digest
            AND c.profile_epoch=a.profile_epoch AND c.binding_epoch=a.binding_epoch
            AND o.action='assignment.request' AND o.target_id=a.intent_id AND o.request_digest=a.request_digest
            AND a.input_digest=ctsk9_sha256(t.goal) AND a.acceptance_digest=ctsk9_sha256(t.acceptance_json)
            AND a.kind='bot_model' AND p.channel='model' AND p.config_digest=b.config_digest
            AND json_remove(a.route,'$.permit')=json_extract(p.config_json,'$.route')
            AND x.execution_key=a.task_id AND CASE json_extract(a.route,'$.meter')
              WHEN 'single' THEN x.call_kind='single' AND x.request_hash=i.request_digest
              WHEN 'rounds' THEN x.call_kind='round' AND EXISTS(
                  SELECT 1 FROM api_rounds r WHERE r.owner_id=s.owner_id AND r.space_id=s.space_id
                    AND r.task_id=s.task_id AND r.round=x.round AND r.request_hash=x.request_hash
                    AND r.state='answer')
            END)",
        [owner,space,session,task],|r|r.get(0)
    ).map_err(db_error)?;
    if !valid {
        return Err(DENIED);
    }
    Ok(())
}

/// In-memory proof for precisely one connection, assignment and lease. It
/// cannot be reconstructed from the stored assignment, resume or lookup.
pub struct Member {
    owner: String,
    space: String,
    session: String,
    task: String,
    run: String,
    assignment: String,
    op: String,
    bot: String,
    live: Value,
    permit: String,
    deadline: i64,
    authority: ExecutionAuthority,
}

impl Member {
    pub(in crate::local_tasks::store) fn matches_credential(&self, route: &Value) -> bool {
        self.live["config"]["route"] == *route
    }

    pub fn key(&self) -> RunKey {
        self.authority
            .key(&self.owner, &self.space, &self.task, &self.task, &self.run)
            .session(&self.session)
    }
    pub fn project_epoch(&self) -> Result<u64> {
        self.live["project_epoch"].as_u64().ok_or(DENIED)
    }
    pub fn permit(&self) -> &str {
        &self.permit
    }
    pub fn api(&self) -> bool {
        self.live["config"]["route"]["meter"] == "rounds"
    }
    /// Second half of the writer transaction, after the original reservation
    /// but before blocked -> running. DDL installs the attempt only on use.
    pub fn attach(&self, tx: &Transaction<'_>, approval: &MemberApproval) -> Result<()> {
        let p = &approval.intent;
        let d = &p.disclosure;
        let (request, evidence) = order::request(tx, &self.owner, &p.caller, &p.key, d)?;
        if request != p.request_digest {
            return Err(STALE);
        }
        order::insert(
            tx,
            &self.owner,
            &self.space,
            &self.task,
            &self.run,
            &self.assignment,
            d,
        )?;
        let n=tx.execute("INSERT INTO assignment(owner_id,space_id,task_id,session_id,run_id,assignment_id,kind,bot_id,
            version,binding_rev,grant_epoch,profile_epoch,binding_epoch,project_epoch,intent_id,op_ref,request_digest,
            input_digest,acceptance_digest,evidence_digest,max_attempts,route,dependencies,dependency_digest)
            SELECT r.owner_id,r.space_id,r.task_id,r.session_id,?1,?2,'bot_model',b.bot_id,v.version,b.binding_rev,b.grant_epoch,
                p.control_epoch,b.control_epoch,t.project_epoch,?3,?4,?5,ctsk9_sha256(r.goal),ctsk9_sha256(r.acceptance_json),
                ?6,?7,json_set(json_extract(t.config_json,'$.route'),'$.permit',?8),json_extract(t.config_json,'$.dependencies'),
                ctsk9_sha256(json_extract(t.config_json,'$.dependencies'))
            FROM tasks r JOIN bot_binding b USING(owner_id,space_id)
            JOIN bot_profile p USING(owner_id,bot_id)
            JOIN bot_binding_revision v USING(owner_id,space_id,bot_id,binding_rev)
            JOIN bot_trial t USING(owner_id,space_id,bot_id,trial_id)
            WHERE r.owner_id=?9 AND r.space_id=?10 AND r.task_id=?11 AND b.bot_id=?12 AND b.binding_rev=?13 AND r.goal=?14",
            params![self.run,self.assignment,d["intent_id"].as_str(),self.op,p.request_digest,evidence,
                d["max_attempts"].as_i64(),self.permit,self.owner,self.space,self.task,self.bot,
                self.live["binding_rev"].as_i64(),approval.goal()]).map_err(db_error)?;
        if n != 1 {
            return Err(STALE);
        }
        tx.execute(
            "INSERT INTO dispatch_gates VALUES(?,?,?,?,'bot_model',1,0,1)",
            [&self.owner, &self.space, &self.task, &self.run],
        )
        .map_err(db_error)?;
        if tx.execute("INSERT INTO assignment_claim SELECT owner_id,space_id,assignment_id,1,?1,?2,?3,profile_epoch,
            binding_epoch,gate_revision FROM bot_claimable WHERE owner_id=?4 AND space_id=?5 AND assignment_id=?6
            AND generation=0 AND gate_revision=1",
            params![holder(&self.authority),approval.decision,self.deadline,self.owner,self.space,self.assignment]).map_err(db_error)?!=1 {
            return Err(STALE)
        }
        Ok(())
    }

    pub fn same_root(&self, owner: &str, space: &str, session: &str, task: &str) -> bool {
        self.owner == owner && self.space == space && self.session == session && self.task == task
    }
    pub fn same_connection(&self, a: &ExecutionAuthority) -> bool {
        holder(a) == holder(&self.authority)
    }
    pub fn tools(&self) -> &Value {
        &self.live["config"]["tools"]
    }
    pub fn budget(&self) -> &Value {
        &self.live["config"]["budget"]
    }

    /// A missing, unpriced, overflowing or foreign-currency round cannot
    /// provide an allowance for another HTTP request or pure tool.
    pub fn remaining_micros(&self, db: &Connection) -> Result<u64> {
        let limit = self.budget()["max_cost_micros"].as_u64().ok_or(DENIED)?;
        let used = metered_cost(db, &self.owner, &self.space, &self.task)?.ok_or(DENIED)?;
        let unquoted: bool=db.query_row(
            "SELECT EXISTS(SELECT 1 FROM api_rounds r
             WHERE r.owner_id=?1 AND r.space_id=?2 AND r.task_id=?3 AND NOT EXISTS(
               SELECT 1 FROM audit_logs q WHERE q.owner_id=r.owner_id AND q.space_id=r.space_id
               AND q.task_id=r.task_id AND q.event_type='api.request.'||r.round
               AND json_extract(q.payload_json,'$.hash')=r.request_hash
               AND json_extract(q.payload_json,'$.currency')=json_extract(r.usage,'$.currency')
               AND json_type(q.payload_json,'$.max_cost_micros')='integer'
               AND json_extract(q.payload_json,'$.max_cost_micros') BETWEEN 1 AND ?4
               AND json_extract(r.usage,'$.cost_micros')<=json_extract(q.payload_json,'$.max_cost_micros')))",
            params![self.owner,self.space,self.task,limit], |r|r.get(0)).map_err(db_error)?;
        if unquoted {
            return Err(DENIED);
        }
        limit.checked_sub(used).ok_or(DENIED)
    }
    pub fn can_spend(&self, db: &Connection) -> Result<()> {
        let attempts:u64=db.query_row(
            "SELECT count(*) FROM assignment_attempt WHERE owner_id=? AND space_id=? AND assignment_id=?",
            [&self.owner,&self.space,&self.assignment], |r|r.get(0)).map_err(db_error)?;
        if attempts >= self.budget()["max_calls"].as_u64().ok_or(DENIED)?
            || self.remaining_micros(db)? == 0
        {
            return Err(DENIED);
        }
        Ok(())
    }

    pub fn current(&self, db: &Connection, now: i64) -> Result<()> {
        if now >= self.deadline
            || !cloud::allowed(db, &self.owner, &self.space, &self.session, &self.permit)?
            || self.live != live_config(db, &self.owner, &self.space, &self.bot)?
        {
            return Err(DENIED);
        }
        let valid: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM bot_live_claim c
            JOIN dispatch_open g USING(owner_id,space_id,task_id,run_id)
            JOIN assignment_claim h USING(owner_id,space_id,assignment_id,generation)
            WHERE c.owner_id=?1 AND c.space_id=?2 AND c.assignment_id=?3 AND c.task_id=?4
            AND c.run_id=?5 AND c.generation=1 AND c.gate_revision=1 AND h.holder=?6)",
                params![
                    self.owner,
                    self.space,
                    self.assignment,
                    self.task,
                    self.run,
                    holder(&self.authority)
                ],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        if !valid {
            return Err(DENIED);
        }
        self.authorized(|| Ok(()))
    }
    pub fn authorized(&self, commit: impl FnOnce() -> Result<()>) -> Result<()> {
        self.authority.claim_local(&self.key(), 1, 1, commit)
    }

    // A closed gate or disconnected issuer cannot veto metering. A late
    // receipt must still belong to the original immutable attempt and holder.
    pub fn settlement(&self, db: &Connection, round: Option<u32>) -> Result<()> {
        let matches:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM assignment a
            JOIN assignment_claim c USING(owner_id,space_id,assignment_id)
            JOIN personal_inference i USING(owner_id,space_id,task_id)
            WHERE a.owner_id=?1 AND a.space_id=?2 AND a.session_id=?3 AND a.task_id=?4
            AND a.run_id=?5 AND a.assignment_id=?6 AND a.op_ref=?7 AND c.holder=?8
            AND c.generation=1 AND c.gate_revision=1 AND i.status='running'
            AND CASE WHEN json_extract(a.route,'$.meter')='single' THEN ?9 IS NULL AND EXISTS(
              SELECT 1 FROM assignment_attempt x WHERE x.owner_id=a.owner_id AND x.space_id=a.space_id
              AND x.assignment_id=a.assignment_id AND x.generation=c.generation
              AND x.call_kind='single' AND x.execution_key=a.task_id AND x.request_hash=i.request_digest)
            ELSE ?9 IS NULL OR EXISTS(SELECT 1 FROM assignment_attempt x JOIN api_rounds r
              ON r.owner_id=x.owner_id AND r.space_id=x.space_id AND r.task_id=x.execution_key
              AND r.round=x.round AND r.request_hash=x.request_hash
              WHERE x.owner_id=a.owner_id AND x.space_id=a.space_id AND x.assignment_id=a.assignment_id
              AND x.generation=c.generation AND x.call_kind='round' AND x.execution_key=a.task_id
              AND x.round=?9 AND r.state='claimed') END)",
            params![self.owner,self.space,self.session,self.task,self.run,self.assignment,self.op,
                holder(&self.authority),round], |r|r.get(0)).map_err(db_error)?;
        if !matches {
            return Err(DENIED);
        }
        Ok(())
    }
    pub fn deliverable(&self, db: &Connection, now: i64) -> Result<bool> {
        self.current(db, now)?;
        if !self.api() {
            return Ok(true);
        }
        self.remaining_micros(db)?;
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM api_rounds r JOIN assignment_attempt x
            ON x.owner_id=r.owner_id AND x.space_id=r.space_id AND x.execution_key=r.task_id
              AND x.round=r.round AND x.request_hash=r.request_hash
            WHERE r.owner_id=?1 AND r.space_id=?2 AND r.task_id=?3 AND r.state='answer'
              AND x.assignment_id=?4 AND x.generation=1 AND x.call_kind='round')",
            [&self.owner, &self.space, &self.task, &self.assignment],
            |r| r.get(0),
        )
        .map_err(db_error)
    }
}

/// The original API rounds are the sole source of actual costs. Empty means
/// no money spent yet for admission; settlement separately checks round count.
pub fn metered_cost(db: &Connection, owner: &str, space: &str, id: &str) -> Result<Option<u64>> {
    let mut stmt=db.prepare(
        "SELECT CASE WHEN json_type(r.usage,'$.cost_micros')='integer'
                 AND typeof(json_extract(r.usage,'$.cost_micros'))='integer'
                 AND json_extract(r.usage,'$.cost_micros')>=0
                 AND json_extract(r.usage,'$.currency')=json_extract(t.config_json,'$.budget.currency')
                 THEN json_extract(r.usage,'$.cost_micros') END
         FROM api_rounds r JOIN assignment a USING(owner_id,space_id,task_id)
         JOIN bot_binding_revision b USING(owner_id,space_id,bot_id,binding_rev)
         JOIN bot_trial t USING(owner_id,space_id,bot_id,trial_id)
         WHERE r.owner_id=? AND r.space_id=? AND r.task_id=?"
    ).map_err(db_error)?;
    let rows = stmt
        .query_map([owner, space, id], |r| r.get::<_, Option<u64>>(0))
        .map_err(db_error)?;
    let mut amount = Some(0u64);
    for row in rows {
        let cost = row.map_err(db_error)?;
        amount = amount.and_then(|n| n.checked_add(cost?));
    }
    Ok(amount)
}
