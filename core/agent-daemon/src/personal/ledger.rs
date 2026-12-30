//! One consent, one human input, one root, one durable send claim.
//! Called only by the exclusive personal executor, inside Vault::with_core.
//! Network work can begin only after claim returns Ok(true) AND the vault
//! closes successfully. Neither reopening nor looking up a receipt sends.
use super::team;
use super::{
    oauth::inference::{ResponseInfo, Usage},
    tasks::{Home, Submission},
    Result,
};
use agent_kernel::model::Dispatch;
use agent_proto::digest;
use agent_proto::{
    AuthMethod, BillingSource, DataScope, ModelBackend, Provider, RouteBinding, WorkspaceMode,
};
use agent_storage::local_tasks::authority::{ExecutionAuthority, RunKey};
use agent_storage::local_tasks::store::bots::model_assignment::{
    CurrentRoute, Member, MemberApproval,
};
use agent_storage::local_tasks::store::history as context;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};

mod lane;
mod record;

pub(super) use lane::{recover_trial, unsettled};

pub(super) const V5: &str = include_str!("ledger/005.sql");
const DENIED: &str = "ERR_SCOPE_INVALID";
const CONFLICT: &str = "ERR_IDEMPOTENCY_CONFLICT";
const UNAVAILABLE: &str = "ERR_STORAGE_UNAVAILABLE";

fn storage(_: rusqlite::Error) -> &'static str {
    UNAVAILABLE
}

pub(super) struct Scope {
    pub project: Option<(String, String)>,
    pub owner: String,
    pub init: String,
    pub config: u64,
}

impl Scope {
    fn prepare_evidence(&self, db: &Connection) -> Result<Option<impl Drop>> {
        self.project
            .as_ref()
            .map(|(space, _)| {
                agent_storage::local_tasks::store::memory::prepare_evidence(db, &self.owner, space)
            })
            .transpose()
    }
}

pub(super) struct Claim<'a> {
    pub id: &'a str,
    pub text: &'a str,
    pub model: &'a str,
    pub account: &'a str,
    pub instructions: &'a str,
    pub now_ms: i64,
    // Private planning turns are metered attempts, never Work candidates.
    pub decision_for: Option<&'a str>,
    pub team: Option<&'a Value>,
}

fn valid_alias(s: &str) -> bool {
    s.strip_prefix("ChatGPT ")
        .is_some_and(|n| n.len() == 4 && n.bytes().all(|c| c.is_ascii_digit()))
}

fn request_digest(
    h: &Home<'_>,
    config: u64,
    c: &Claim<'_>,
    permit: Option<&str>,
    context: Option<&str>,
) -> String {
    let base = original_digest(h, config, c, permit);
    let base = match context {
        Some(stamp) => digest(&("context_v1", base, stamp)),
        None => base,
    };
    // Pre-cutover CTPA only had a single 64-hex session. Preserve its
    // original commitment for already approved results.
    if h.session.len() == 64 {
        base
    } else {
        digest(&("session_v1", &h.session, base))
    }
}

fn original_digest(h: &Home<'_>, config: u64, c: &Claim<'_>, permit: Option<&str>) -> String {
    if let Some(permit) = permit {
        return digest(&(
            "api_project_v1",
            h.owner,
            &h.space,
            config,
            c.id,
            c.account,
            c.model,
            c.instructions,
            permit,
            c.text,
        ));
    }
    let binding = digest(&json!([
        "personal_text_v1",
        "chatgpt_plan",
        h.owner,
        h.space,
        config,
        c.id,
        c.account,
        c.model,
        c.instructions,
        c.text
    ]));
    if let Some(link) = c.team {
        return digest(&("chatgpt_team_v1", link, binding));
    }
    match c.decision_for {
        Some(source) => digest(&("personal_decision_v1", source, binding)),
        None => binding,
    }
}

fn version(db: &Connection) -> Result<i64> {
    db.query_row("SELECT user_version FROM pragma_user_version
        WHERE (user_version IN (4,5) AND (SELECT application_id FROM pragma_application_id)=1129599041)
            OR (user_version IN (6,7,8,9,10,11) AND (SELECT application_id FROM pragma_application_id)=0x4354534b)",
        [], |r| r.get(0)).map_err(storage)
}

// The cloud opener has already verified the schema. Recheck both header
// fields on the transaction so an unknown version never skips the bot lane.
fn member_ledger(db: &Connection) -> Result<bool> {
    Ok(matches!(version(db)?, 10 | 11))
}

#[cfg(test)]
fn claim(db: &mut Connection, s: &Scope, c: &Claim<'_>) -> Result<bool> {
    Ok(dispatch(db, s, c, None)?.is_some())
}

fn vendor(account: &str, instructions: &str, permit: Option<&str>) -> Result<Provider> {
    match permit {
        None if valid_alias(account) => Ok(Provider::OpenAi),
        Some(p)
            if p.len() == 64
                && p.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                && super::provider_wire::endpoint(account) == Some(instructions) =>
        {
            match account {
                "OpenAI" => Ok(Provider::OpenAi),
                "Claude" => Ok(Provider::Anthropic),
                "Gemini" => Ok(Provider::Google),
                "DeepSeek" => Ok(Provider::DeepSeek),
                _ => Err(DENIED),
            }
        }
        _ => Err(DENIED),
    }
}

#[cfg(test)]
pub(super) fn dispatch(
    db: &mut Connection,
    s: &Scope,
    c: &Claim<'_>,
    permit: Option<&str>,
) -> Result<Option<Dispatch>> {
    dispatch_bound(db, s, c, permit, permit)
}

// A ChatGPT project fence is independent of the optional API-key provider
// credential route. Never turn a subscription into a paid API request.
#[cfg(test)]
pub(super) fn dispatch_bound(
    db: &mut Connection,
    s: &Scope,
    c: &Claim<'_>,
    permit: Option<&str>,
    expected_project: Option<&str>,
) -> Result<Option<Dispatch>> {
    let authority = ExecutionAuthority::desktop("ledger-test", &s.owner)?;
    // The legacy ledger-only fixtures construct a fresh host for each call.
    // Rebuild their prior foreground lease for an already persisted team.
    if let Some(root) = c
        .team
        .and_then(|v| v["root"].as_str())
        .filter(|r| *r != c.id)
    {
        let h = Home::for_scope(db, s)?;
        let k = authority
            .key(&s.owner, &h.space, root, root, root)
            .session(&h.session);
        authority.acquire(&k, s.config, 0, None, || Ok(()))?;
    }
    dispatch_checked(
        db,
        s,
        c,
        permit,
        expected_project,
        None,
        Sender::Foreground(&authority),
    )
    .map(|v| v.map(|(ticket, _)| ticket))
}

pub(super) enum Sender<'a> {
    Foreground(&'a ExecutionAuthority),
    Plan(&'a ExecutionAuthority, &'a str, &'a str),
}

pub(super) fn dispatch_checked(
    db: &mut Connection,
    s: &Scope,
    c: &Claim<'_>,
    permit: Option<&str>,
    expected_project: Option<&str>,
    preferences: Option<(&[String], &str)>,
    sender: Sender<'_>,
) -> Result<Option<(Dispatch, RunKey)>> {
    dispatch_inner(
        db,
        s,
        c,
        permit,
        expected_project,
        preferences,
        sender,
        None,
        None,
    )
    .map(|row| row.map(|(proof, key, _)| (proof, key)))
}

/// A host-confirmed member can reserve only the exact channel, input, model
/// and instruction set shown by Lite. The account reference itself comes
/// from the trusted vault at prepare and again inside the credential lease.
pub(super) fn dispatch_member(
    db: &mut Connection,
    s: &Scope,
    c: &Claim<'_>,
    permit: &str,
    authority: &ExecutionAuthority,
    approval: &MemberApproval,
    leased: CurrentRoute<'_>,
) -> Result<Option<(Dispatch, RunKey, Member)>> {
    if s.project.is_none()
        || c.id != approval.task()
        || c.text != approval.goal()
        || c.account != approval.account_label()
        || c.model != approval.route()["model"]
        || approval.route()["config_revision"] != s.config
        || permit != approval.permit()
        || c.team.is_some()
        || c.decision_for.is_some()
        || !approval.api() && c.instructions != digest(&approval.instructions())
    {
        return Err(DENIED);
    }
    dispatch_inner(
        db,
        s,
        c,
        approval.api().then_some(permit),
        Some(permit),
        None,
        Sender::Foreground(authority),
        None,
        Some((approval, leased)),
    )?
    .map(|(proof, key, member)| Ok((proof, key, member.ok_or(DENIED)?)))
    .transpose()
}

/// A single owned request issued only after the model reservation commits.
pub(super) struct HistoryDispatch {
    wire: Vec<u8>,
    proof: Dispatch,
}
impl HistoryDispatch {
    pub(super) fn body(self) -> Result<Vec<u8>> {
        let route = self.proof.route();
        if route.provider != Provider::OpenAi
            || route.billing_source != BillingSource::ChatGptPlan
            || route.endpoint_id != "openai.responses"
            || self.wire.len() > 16 * 1024
        {
            return Err(DENIED);
        }
        Ok(self.wire)
    }
}

pub(super) fn dispatch_history(
    db: &mut Connection,
    s: &Scope,
    c: &Claim<'_>,
    plan: &context::Plan<'_>,
    frozen: context::Frozen,
    labels: &[String],
    authority: &ExecutionAuthority,
) -> Result<Option<(HistoryDispatch, RunKey)>> {
    if !frozen.enabled
        || frozen.wire.len() > 16384
        || c.team.is_some()
        || c.decision_for.is_some()
        || plan.target.registration != authority.registration()
        || plan.target.owner != s.owner
        || !s
            .project
            .as_ref()
            .is_some_and(|(space, sid)| space == plan.target.space && sid == plan.target.session)
        || c.model != plan.model
        || c.text != plan.goal
        || c.instructions != digest(&plan.instructions)
        || plan.config != s.config
    {
        return Err(DENIED);
    }
    let Some((proof, key, _)) = dispatch_inner(
        db,
        s,
        c,
        None,
        Some(plan.permit),
        Some((labels, plan.preference_digest)),
        Sender::Foreground(authority),
        Some((plan, &frozen)),
        None,
    )?
    else {
        return Ok(None);
    };
    Ok(Some((
        HistoryDispatch {
            wire: frozen.wire,
            proof,
        },
        key,
    )))
}

#[allow(clippy::too_many_arguments)]
fn dispatch_inner(
    db: &mut Connection,
    s: &Scope,
    c: &Claim<'_>,
    permit: Option<&str>,
    expected_project: Option<&str>,
    preferences: Option<(&[String], &str)>,
    sender: Sender<'_>,
    reuse: Option<(&context::Plan<'_>, &context::Frozen)>,
    approval: Option<(&MemberApproval, CurrentRoute<'_>)>,
) -> Result<Option<(Dispatch, RunKey, Option<Member>)>> {
    if preferences.is_some()
        && (s.project.is_none() || c.team.is_some() || c.decision_for.is_some())
    {
        return Err(DENIED);
    }
    let provider = vendor(c.account, c.instructions, permit)?;
    let input = c.text;
    if c.id.len() != 32
        || !c
            .id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || (permit.is_some() && (c.team.is_some() || c.decision_for.is_some()))
        || c.text.trim().is_empty()
        || c.text.len() > 16 * 1024
        || c.text.contains('\0')
        || !(1..=128).contains(&c.model.len())
        || !c.model.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'_' | b'-' | b'.' | b':')
                || (permit.is_some() && b == b'/')
        })
        || !(1..(1_i64 << 53) - 120_000).contains(&c.now_ms)
        || !(1..1_u64 << 53).contains(&s.config)
    {
        return Err(DENIED);
    }
    // The v5 input table is sync-eligible. Bind a private decision to its
    // exact prompt by digest only; never copy counters or a goal into that table.
    let prompt_hash = c
        .decision_for
        .map(|_| agent_proto::sha256(c.text.as_bytes()));
    let c = &Claim {
        text: prompt_hash.as_deref().unwrap_or(c.text),
        ..*c
    };
    let _evidence = (preferences.is_some() || reuse.is_some())
        .then(|| s.prepare_evidence(db))
        .transpose()?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage)?;
    let h = Home::for_scope(&tx, s)?;
    let member = if let Some((approval, leased)) = approval {
        let Sender::Foreground(a) = sender else {
            return Err(DENIED);
        };
        let Some(member) =
            approval.reserve(&tx, h.owner, &h.space, &h.session, a, leased, c.now_ms)?
        else {
            return Ok(None);
        };
        Some(member)
    } else {
        None
    };
    let (authority, key, fresh) = match sender {
        Sender::Foreground(a) => {
            // A personal v4 fixture has no project task. A unified project
            // decision always needs the private loop's actual execution key.
            if c.decision_for.is_some() && s.project.is_some() {
                return Err(DENIED);
            }
            let root = c.team.and_then(|v| v["root"].as_str()).unwrap_or(c.id);
            (
                a,
                member.as_ref().map(Member::key).unwrap_or_else(|| {
                    a.key(h.owner, &h.space, root, root, root)
                        .session(&h.session)
                }),
                root == c.id,
            )
        }
        Sender::Plan(a, task, run) => {
            let source = c.decision_for.ok_or(DENIED)?;
            let index = (0..6usize)
                .find(|n| &digest(&("personal_project_turn_v1", source, n))[..32] == c.id)
                .ok_or(DENIED)?;
            // The approval source is an accepted answer, not the plan task.
            // Correlate the exact reserved decision, original session and
            // dispatch gate again in this writer transaction. A hold or
            // release between loop.mark(sending) and this point cannot send.
            let active: bool = tx
                .query_row(
                    "SELECT EXISTS(
                SELECT 1 FROM dispatch_open d JOIN tasks t USING(owner_id,space_id,task_id)
                JOIN tool_journal j USING(owner_id,space_id,task_id,session_id)
                JOIN messages m USING(owner_id,space_id,session_id)
                WHERE d.owner_id=?1 AND d.space_id=?2 AND d.task_id=?3 AND d.run_id=?4
                AND t.session_id=?5 AND t.state='running' AND j.step=?6
                AND m.operation_id='plan:'||d.task_id AND m.deleted_at_ms IS NULL
                AND json_extract(m.body_json,'$.origin')=?7
                AND j.tool_name='model' AND j.tool_version='project_loop_call_v1'
                AND j.state='dispatched' AND j.parent_execution_id IS NULL
                AND json_extract(t.budget_json,'$.attempts.'||?6)=j.execution_id)",
                    params![
                        h.owner,
                        h.space,
                        task,
                        run,
                        h.session,
                        index + 1,
                        project_origin(&h, source)
                    ],
                    |r| r.get(0),
                )
                .map_err(storage)?;
            if !active {
                let held: bool = tx
                    .query_row(
                        "SELECT EXISTS(
                    SELECT 1 FROM dispatch_gates g JOIN tasks t USING(owner_id,space_id,task_id)
                    WHERE g.owner_id=?1 AND g.space_id=?2 AND g.task_id=?3 AND g.run_id=?4
                    AND g.kind='loop' AND g.held=1 AND t.session_id=?5 AND t.state='running'
                    AND NOT EXISTS (SELECT 1 FROM personal_inference i
                        WHERE i.owner_id=?1 AND i.task_id=?6))",
                        params![h.owner, h.space, task, run, h.session, c.id],
                        |r| r.get(0),
                    )
                    .map_err(storage)?;
                if held {
                    return Err("ERR_DISPATCH_HELD");
                }
                return Err(DENIED);
            }
            (
                a,
                a.key(h.owner, &h.space, task, task, run)
                    .session(&h.session),
                false,
            )
        }
    };
    if let Some((space, sid)) = &s.project {
        use agent_storage::local_tasks::store::cloud;
        let current = cloud::permit(&tx, &s.owner, space, sid)?;
        if expected_project != Some(current.as_str())
            || permit.is_some_and(|p| p != current)
            || !cloud::allowed(&tx, &s.owner, space, sid, &current)?
        {
            return Err(DENIED);
        }
        // A preference can be revoked while the native review is open. Check
        // the exact disclosed projection under the same write lock as claim.
        if let Some((expected, stamp)) = preferences {
            let (current, binding) = agent_storage::local_tasks::store::memory::remote_projection(
                &tx, &s.owner, space, sid,
            )?;
            if current.as_slice() != expected || binding != stamp {
                return Err(super::STALE);
            }
        }
    } else if tx
        .query_row("PRAGMA application_id", [], |r| r.get::<_, i64>(0))
        .map_err(storage)?
        == 0x4354534b
    {
        return Err(DENIED);
    }
    if version(&tx)? == 4 {
        // No DDL at sign-in, startup or preview. This is part of the same
        // FULL-synchronous WAL commit as the root, reservation and receipt.
        tx.execute_batch(V5).map_err(storage)?;
    }
    let original = request_digest(&h, s.config, c, permit, preferences.map(|(_, stamp)| stamp));
    let binding = if let Some((plan, frozen)) = reuse {
        if !matches!(version(&tx)?, 9 | 10 | 11) {
            return Err(DENIED);
        }
        if context::lookup(&tx, &plan.target, c.id, &frozen.request_digest)?.is_some() {
            return Ok(None);
        }
        frozen.request_digest.clone()
    } else {
        original.clone()
    };
    let prior:Option<(String,i64)>=tx.query_row(
        "SELECT request_digest,p.grant_revision FROM personal_inference JOIN personal_text p USING(owner_id,space_id,task_id)
        WHERE owner_id=?1 AND space_id=?2 AND task_id=?3",
        params![s.owner,h.space,c.id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(storage)?;
    if let Some((hash, grant)) = prior {
        if member.is_some() || delegated(&tx, &h, c.id)? {
            return Err(CONFLICT);
        }
        return if grant != 1 {
            Err(DENIED)
        } else if hash != binding {
            Err(CONFLICT)
        } else {
            Ok(None)
        };
    }
    lane::admit(&tx, h.owner, c.id)?;
    let deadline = c.now_ms + 120_000;
    let mut budget = json!({"version":"personal_text_v1","max_model_attempts":1,"attempts":{},
        "request_digest":binding,"account_label":c.account,"instructions":c.instructions,"enforcement":"local_guard","deadline_ms":deadline,
        "max_input_bytes":16384,"max_output_bytes":65536});
    if let Some((_, stamp)) = preferences {
        budget["context_digest"] = json!(stamp);
    }
    if let Some((_, frozen)) = reuse {
        budget["history_v1"] = json!({"current":original,"approval":frozen.approval_digest,
            "wire":agent_proto::sha256(&frozen.wire)});
    }
    if let Some(p) = permit {
        budget["project_permit"] = json!(p);
        if s.project.is_some() {
            budget["max_model_attempts"] = json!(6);
        }
    }
    if let Some(link) = c.team {
        let root = link["root"].as_str().ok_or(DENIED)?;
        let steps = team_steps(&tx, &h, root)?;
        let n = steps.len() + 1;
        if c.decision_for.is_some()
            || n > team::MAX
            || team::turn_id(root, n) != c.id
            || team::model(n) != c.model
            || *link != team::link(root, &steps, Some(link["gate"].clone()))
            || steps.iter().any(|v| {
                v["status"] != "completed" || v["account"] != c.account || v["outcome"] != "pending"
            })
            || (!steps.is_empty()
                && team::timeline(&steps, Some(&link["gate"]))?.next.as_deref() != Some(c.text))
        {
            return Err(DENIED);
        }
        budget["team"] = link.clone();
    }
    if let Some(source) = c.decision_for {
        // Also re-check the original grant and evidence inside every claim.
        let original = accepted(&tx, &h, source)?;
        if original["account"] != c.account || original["model"] != c.model {
            return Err(DENIED);
        }
        budget["decision_for"] = json!(source);
    }
    h.insert(
        &tx,
        Submission {
            task: c.id,
            operation: c.id,
            intent: c.id,
            text: c.text,
            config: s.config,
            expires_ms: deadline,
        },
        budget.clone(),
        c.now_ms,
    )?;
    let scope = if let Some((plan, frozen)) = reuse {
        context::claim(&tx, plan, frozen, c.id, c.id)?
    } else {
        None
    }
    .unwrap_or_else(|| h.scope("local_only", record::source(&h, c.id)));
    tx.execute("INSERT INTO personal_inference(owner_id,space_id,task_id,config_revision,request_digest,model,scope_json,created_at_ms)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![h.owner,h.space,c.id,s.config,binding,c.model,scope.to_string(),c.now_ms]).map_err(lane::constraint)?;
    if let (Some(member), Some((approval, _))) = (&member, approval) {
        member.attach(&tx, approval)?;
    }
    let (auth_method, billing_source) = if permit.is_some() {
        (AuthMethod::ApiKey, BillingSource::ApiProject)
    } else {
        (AuthMethod::ChatGptOAuth, BillingSource::ChatGptPlan)
    };
    let route = RouteBinding {
        mode: WorkspaceMode::Personal,
        owner_id: h.owner.into(),
        session_epoch: 1,
        config_revision: s.config,
        backend: ModelBackend::DirectApi,
        endpoint_id: if permit.is_some() {
            c.account.into()
        } else {
            "openai.responses".into()
        },
        provider,
        auth_method,
        billing_source,
    };
    budget["attempts"][c.id] = json!({"status":"running","dispatch":"may_have_sent",
        "purpose":"space_reasoning","channel":billing_source,"provider":provider,"auth_method":auth_method,"config_revision":s.config,
        "usage_pending":true,"usage":{"input":null,"output":null,"total":null,"cost_micros":null}});
    if tx
        .execute(
            "UPDATE tasks SET state='running', revision=revision+1,budget_json=?4
        WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND state='blocked'",
            params![h.owner, h.space, c.id, budget.to_string()],
        )
        .map_err(storage)?
        != 1
    {
        return Err(CONFLICT);
    }
    let stored:String=tx.query_row("SELECT t.scope_json FROM tasks t JOIN personal_text p USING(owner_id,space_id,session_id,task_id)
        JOIN messages m USING(owner_id,space_id,session_id,message_id)
        WHERE t.owner_id=?1 AND t.space_id=?2 AND t.task_id=?3 AND t.state='running'
        AND t.privacy_mode='sync_to_platform' AND m.privacy_mode=t.privacy_mode AND m.scope_json=t.scope_json
        AND m.deleted_at_ms IS NULL AND m.revision=1 AND p.grant_revision=1 AND t.goal=?4
        AND json_extract(m.body_json,'$.text')=t.goal",params![h.owner,h.space,c.id,c.text],|r|r.get(0)).map_err(storage)?;
    let scope: DataScope = serde_json::from_str(&stored).map_err(|_| DENIED)?;
    let ticket = Dispatch::authorize(
        route,
        &scope,
        &h.space,
        &digest(&json!([h.owner, c.id, "input"])),
        c.model,
        input,
    )
    .map_err(|_| DENIED)?;
    h.event(&tx,c.id,"personal.claimed",json!({"attempt_id":c.id,"config_revision":s.config,"purpose":"space_reasoning","usage_pending":true,
        "provider":provider,"billing_source":billing_source}))?;
    let commit = || {
        if let Some((approval, _)) = approval {
            approval.valid()?;
        }
        tx.commit().map_err(|e| {
            if approval.is_some() {
                "ERR_BOT_UNKNOWN"
            } else if reuse.is_some() {
                "ERR_HISTORY_UNKNOWN"
            } else {
                storage(e)
            }
        })
    };
    if let Some(member) = &member {
        authority.acquire(&key, member.project_epoch()?, 1, None, commit)?;
    } else if fresh {
        authority.acquire(&key, s.config, 0, None, commit)?;
    } else {
        authority.authorize(&key, commit)?;
    }
    agent_storage::local_tasks::store::events::notify();
    Ok(Some((ticket, key, member)))
}

fn delegated(db: &Connection, h: &Home<'_>, id: &str) -> Result<bool> {
    if !member_ledger(db)? {
        return Ok(false);
    }
    db.query_row("SELECT EXISTS(SELECT 1 FROM assignment_origin WHERE owner_id=? AND space_id=? AND task_id=?)",
        [h.owner,&h.space,id],|r|r.get(0)).map_err(storage)
}

struct Settlement<'a> {
    state: &'a str,
    answer: Option<&'a str>,
    error: Option<&'a str>,
    usage: Usage,
    response_info: Option<&'a ResponseInfo>,
    now_ms: i64,
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn finish(
    db: &mut Connection,
    s: &Scope,
    id: &str,
    state: &str,
    answer: Option<&str>,
    error: Option<&str>,
    usage: Usage,
    response_info: Option<&ResponseInfo>,
    now_ms: i64,
) -> Result<()> {
    finish_bound(
        db,
        s,
        id,
        state,
        answer,
        error,
        usage,
        response_info,
        now_ms,
        None,
    )
    .map(|_| ())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn finish_bound(
    db: &mut Connection,
    s: &Scope,
    id: &str,
    state: &str,
    answer: Option<&str>,
    error: Option<&str>,
    usage: Usage,
    response_info: Option<&ResponseInfo>,
    now_ms: i64,
    expected_project: Option<&str>,
) -> Result<bool> {
    finish_guarded(
        db,
        s,
        id,
        state,
        answer,
        error,
        usage,
        response_info,
        now_ms,
        expected_project,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn finish_member(
    db: &mut Connection,
    s: &Scope,
    id: &str,
    state: &str,
    answer: Option<&str>,
    error: Option<&str>,
    usage: Usage,
    response_info: Option<&ResponseInfo>,
    now_ms: i64,
    member: &Member,
) -> Result<bool> {
    finish_guarded(
        db,
        s,
        id,
        state,
        answer,
        error,
        usage,
        response_info,
        now_ms,
        Some(member.permit()),
        Some(member),
    )
}

#[allow(clippy::too_many_arguments)]
fn finish_guarded(
    db: &mut Connection,
    s: &Scope,
    id: &str,
    state: &str,
    answer: Option<&str>,
    error: Option<&str>,
    usage: Usage,
    response_info: Option<&ResponseInfo>,
    now_ms: i64,
    expected_project: Option<&str>,
    member: Option<&Member>,
) -> Result<bool> {
    match (state, answer, error) {
        ("completed", Some(text), None)
            if !text.trim().is_empty() && text.len() <= 65536 && !text.contains('\0') => {}
        (
            "failed" | "stopped",
            None,
            Some(
                "ERR_PLAN_LIMIT"
                | "ERR_CUSTOM_HTTP"
                | "ERR_CUSTOM_RESULT"
                | "ERR_PLAN_UNAVAILABLE"
                | "ERR_PLAN_TEMPORARY"
                | "ERR_PLAN_CANCELLED"
                | "ERR_PLAN_EXPIRED"
                | "ERR_PLAN_REAUTH_REQUIRED"
                | "ERR_PLAN_CONSENT_REQUIRED"
                | "ERR_MODEL_CONFIG"
                | "ERR_MODEL_CAPABILITY"
                | "ERR_MODEL_STREAM"
                | "ERR_STREAM_MIME"
                | "ERR_STREAM_MEDIA"
                | "ERR_STREAM_ENCODING"
                | "ERR_STREAM_BODY"
                | "ERR_STREAM_READ"
                | "ERR_STREAM_FRAME"
                | "ERR_STREAM_JSON"
                | "ERR_STREAM_SEQUENCE"
                | "ERR_STREAM_ID"
                | "ERR_STREAM_METADATA"
                | "ERR_STREAM_START"
                | "ERR_STREAM_ITEM"
                | "ERR_STREAM_PART"
                | "ERR_STREAM_TEXT"
                | "ERR_STREAM_FINAL"
                | "ERR_STREAM_FAILURE"
                | "ERR_STREAM_EVENT"
                | "ERR_STREAM_INCOMPLETE"
                | "ERR_STREAM_USAGE"
                | "ERR_STREAM_TRUNCATED"
                | "ERR_STREAM_EOF"
                | "ERR_STREAM_WORKER"
                | "ERR_MODEL_LIMIT"
                | "ERR_PLAN_ACTION"
                | "ERR_POLICY_CHANGED",
            ),
        ) => {}
        _ => return Err(DENIED),
    }
    // History settlement repeats the original grant and prompt check.
    let _evidence = (member.is_none()
        && state == "completed"
        && s.project.is_some()
        && db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM tasks WHERE owner_id=? AND task_id=? AND space_id=?
            AND json_type(budget_json,'$.history_v1') IS NOT NULL)",
                params![s.owner, id, s.project.as_ref().map(|p| &p.0)],
                |r| r.get::<_, bool>(0),
            )
            .map_err(storage)?)
    .then(|| s.prepare_evidence(db))
    .transpose()?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage)?;
    let h = Home::for_scope(&tx, s)?;
    if let Some(member) = member {
        if !member.same_root(h.owner, &h.space, &h.session, id) {
            return Err(DENIED);
        }
        member.settlement(&tx, None)?;
        // Live attempts own their final receipts, even after stop. Only crash
        // recovery may mark a still-outstanding attempt as interrupted.
        if member.api()
            && tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM api_rounds
                        WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND state='claimed')
                     OR EXISTS(SELECT 1 FROM tool_journal
                        WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND state='dispatched')",
                    params![h.owner, h.space, id],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(storage)?
        {
            return Err(CONFLICT);
        }
    } else if delegated(&tx, &h, id)? {
        return Err(DENIED);
    }
    // A project may have been archived or revoked during network I/O. Keep
    // the charged attempt and usage while discarding its untrusted answer.
    let denied = state == "completed"
        && (member.is_some_and(|m| !m.deliverable(&tx, now_ms).unwrap_or(false))
            || s.project.as_ref().is_some_and(|(space, sid)| {
                !expected_project.is_some_and(|p| {
                    agent_storage::local_tasks::store::cloud::allowed(&tx, &s.owner, space, sid, p)
                        .unwrap_or(false)
                })
            }));
    // Only a claimed API round owns API usage. A failure before the first
    // round has no billable proof, even if an outer caller supplied counters.
    let usage = if member.is_some_and(Member::api) {
        Usage::default()
    } else {
        usage
    };
    if member.is_some() && state == "completed" && !denied {
        tx.execute_batch("SAVEPOINT member_answer")
            .map_err(storage)?;
    }
    let mut completed = settle(
        &tx,
        &h,
        s.config,
        id,
        Settlement {
            state: if denied { "failed" } else { state },
            answer: if denied { None } else { answer },
            error: if denied {
                Some("ERR_POLICY_CHANGED")
            } else {
                error
            },
            usage,
            response_info,
            now_ms,
        },
    )?;
    if let Some(proof) = member.filter(|_| completed) {
        // Disconnect and publication linearize under the same frontend lease.
        // On a lost lease only, roll back the tentative answer and settle
        // usage once. Never retry an uncertain COMMIT.
        let mut pending = Some(tx);
        let result = proof.authorized(|| pending.take().ok_or(DENIED)?.commit().map_err(storage));
        if let Some(original) = pending {
            original
                .execute_batch("ROLLBACK TO member_answer")
                .map_err(storage)?;
            completed = settle(
                &original,
                &h,
                s.config,
                id,
                Settlement {
                    state: "failed",
                    answer: None,
                    error: Some("ERR_POLICY_CHANGED"),
                    usage,
                    response_info,
                    now_ms,
                },
            )?;
            original.commit().map_err(storage)?;
        } else {
            result?;
        }
    } else {
        tx.commit().map_err(storage)?;
    }
    agent_storage::local_tasks::store::events::notify();
    Ok(completed)
}

pub(super) fn recover(db: &mut Connection, s: &Scope) -> Result<()> {
    if version(db)? == 4 {
        return Ok(());
    }
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage)?;
    let h = Home::for_scope(&tx, s)?;
    if let Some(id) = lane::recover(&tx, h.owner, &h.space)? {
        settle(
            &tx,
            &h,
            s.config,
            &id,
            Settlement {
                state: "interrupted",
                answer: None,
                error: Some("ERR_PLAN_INTERRUPTED"),
                usage: Usage::default(),
                response_info: None,
                now_ms: super::now()?,
            },
        )?;
    }
    tx.commit().map_err(storage)?;
    agent_storage::local_tasks::store::events::notify();
    Ok(())
}

fn settle(
    tx: &Connection,
    h: &Home<'_>,
    config: u64,
    id: &str,
    mut end: Settlement<'_>,
) -> Result<bool> {
    let (raw,scope,revision,grant,created):(String,String,u64,i64,i64)=tx.query_row(
        "SELECT t.budget_json,i.scope_json,i.config_revision,p.grant_revision,i.created_at_ms
        FROM personal_inference i JOIN personal_text p USING(owner_id,space_id,task_id)
        JOIN tasks t USING(owner_id,space_id,task_id)
        WHERE i.owner_id=?1 AND i.space_id=?2 AND i.task_id=?3 AND i.status='running' AND t.state='running'
            AND length(cast(t.budget_json as blob))<=8192 AND length(cast(i.scope_json as blob))<=8192",
        params![h.owner,h.space,id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))
        .optional().map_err(storage)?.ok_or(CONFLICT)?;
    let mut budget: Value = serde_json::from_str(&raw).map_err(|_| UNAVAILABLE)?;
    let scope: Value = serde_json::from_str(&scope).map_err(|_| UNAVAILABLE)?;
    if !(1..(1_i64 << 53) - 120_000).contains(&created)
        || budget["attempts"][id]["status"] != "running"
        || scope != record::inference_scope(tx, h, id)?
    {
        return Err(DENIED);
    }
    if grant == 1 && end.state == "completed" {
        record::read(tx, h, id)?;
    }
    if end.state != "interrupted" && (revision != config || grant != 1) {
        end.state = "failed";
        end.error = Some("ERR_POLICY_CHANGED");
        end.answer = None;
    } else if end.state == "completed" && !(created..created + 120_000).contains(&end.now_ms) {
        end.state = "failed";
        end.error = Some("ERR_PLAN_EXPIRED");
        end.answer = None;
    }
    // Commit the turn and receipt together, or discard the answer but keep metering.
    if end.state == "completed" && budget.get("history_v1").is_some() {
        tx.execute_batch("SAVEPOINT history_turn")
            .map_err(storage)?;
        let published = end.answer.is_some_and(|answer| {
            matches!(
                context::settle(tx, h.owner, &h.space, &h.session, id, answer),
                Ok(Some(_))
            )
        });
        if !published {
            tx.execute_batch("ROLLBACK TO history_turn")
                .map_err(storage)?;
            end.state = "failed";
            end.error = Some("ERR_POLICY_CHANGED");
            end.answer = None;
        }
        tx.execute_batch("RELEASE history_turn").map_err(storage)?;
    }
    let mut usage = end.usage;
    let mut cost_micros: Option<u64> = None;
    let mut member_api = false;
    if budget.get("project_permit").is_some() && matches!(version(tx)?, 6..=11) {
        member_api = delegated(tx, h, id)?;
        if let Some(total) =
            agent_storage::local_tasks::store::calls::close(tx, h.owner, &h.space, id)?
        {
            usage.input = total["input"].as_u64();
            usage.output = total["output"].as_u64();
            usage.total = total["total"].as_u64();
            budget["attempts"][id]["rounds"] = total["rounds"].clone();
            if member_api {
                // Keep the provider's actual amount even when it exceeds the
                // disclosed ceiling; a missing or mismatched denomination
                // remains unknown. The original round is the only cost source.
                cost_micros =
                    agent_storage::local_tasks::store::bots::model_assignment::metered_cost(
                        tx, h.owner, &h.space, id,
                    )?;
            }
        }
    }
    let attempt = &mut budget["attempts"][id];
    attempt["status"] = json!(end.state);
    if attempt["channel"] == "api_project" {
        attempt["usage_pending"] =
            json!(usage.total.is_none() || member_api && cost_micros.is_none());
    }
    if let Some(info) = end.response_info {
        attempt["response_info"] = json!(info);
    }
    // Null denotes an unknown dimension. Never invent zero cost or infer
    // provider charge from token counts or the local cancellation time.
    attempt["usage"] = json!({"input":usage.input,"output":usage.output,"total":usage.total,"cost_micros":cost_micros});
    let (state, outcome) = match end.state {
        "completed" => ("needs_review", "pending"),
        "stopped" => ("cancelled", "cancelled"),
        _ => ("failed", "pending"),
    };
    let result = end.answer.map(|answer| digest(&json!([id, answer])));
    let evidence = match &result {
        Some(hash) => json!([{"kind":"text","result_ref":hash,"scope":scope}]),
        None => json!([]),
    };
    if tx
        .execute(
            "UPDATE personal_inference SET status=?4,answer=?5,error_code=?6,finished_at_ms=?7
        WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND status='running'",
            params![h.owner, h.space, id, end.state, end.answer, end.error, end.now_ms],
        )
        .map_err(storage)?
        != 1
    {
        return Err(CONFLICT);
    }
    if tx.execute("UPDATE tasks SET state=?4,outcome=?5,budget_json=?6,evidence_json=?7,result_ref=?8,revision=revision+1
        WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND state='running'",
        params![h.owner,h.space,id,state,outcome,budget.to_string(),evidence.to_string(),result]).map_err(storage)?!=1{return Err(CONFLICT);}
    h.event(
        tx,
        id,
        "personal.settled",
        json!({"attempt_id":id,"status":end.state,"error":end.error,
        "usage_pending":budget["attempts"][id]["usage_pending"],"tokens_known":usage.total.is_some()}),
    )?;
    Ok(end.state == "completed")
}

fn team_steps(db: &Connection, h: &Home<'_>, root: &str) -> Result<Vec<Value>> {
    let mut q=db.prepare("SELECT task_id FROM tasks WHERE owner_id=?1 AND space_id=?2
        AND json_extract(budget_json,'$.team.root')=?3 ORDER BY json_extract(budget_json,'$.team.step') LIMIT 10").map_err(storage)?;
    let mut rows = q.query(params![h.owner, h.space, root]).map_err(storage)?;
    let mut out = vec![];
    while let Some(r) = rows.next().map_err(storage)? {
        let id: String = r.get(0).map_err(storage)?;
        out.push(record::read(db, h, &id)?.entry);
    }
    Ok(out)
}

pub(super) fn team_log(db: &mut Connection, s: &Scope, root: &str) -> Result<Vec<Value>> {
    let tx = db.transaction().map_err(storage)?;
    let h = Home::for_scope(&tx, s)?;
    team_steps(&tx, &h, root)
}

pub(super) fn history(db: &mut Connection, s: &Scope) -> Result<Vec<Value>> {
    history_for(db, s, false)
}
pub(super) fn history_for(db: &mut Connection, s: &Scope, api: bool) -> Result<Vec<Value>> {
    if version(db)? == 4 {
        return Ok(Vec::new());
    }
    let tx = db.transaction().map_err(storage)?;
    let h = Home::for_scope(&tx, s)?;
    // Local owner history remains accessible after disconnect. A revoked
    // source, conversely, is no longer readable even from its projection.
    let mut stmt=tx.prepare(
        "SELECT i.task_id FROM personal_inference i JOIN personal_text p USING(owner_id,space_id,task_id)
         JOIN tasks t USING(owner_id,space_id,task_id)
         WHERE i.owner_id=?1 AND i.space_id=?2 AND p.session_id=?3 AND p.grant_revision=1 AND json_type(t.budget_json,'$.decision_for') IS NULL
         AND (json_type(t.budget_json,'$.project_permit') IS NOT NULL)=?4
         AND (json_type(t.budget_json,'$.team') IS NULL OR json_extract(t.budget_json,'$.team.root')=i.task_id)
         ORDER BY i.created_at_ms DESC,i.rowid DESC LIMIT 8").map_err(storage)?;
    let mut rows = stmt
        .query(params![h.owner, h.space, h.session, api])
        .map_err(storage)?;
    let mut out = Vec::new();
    let mut size = 2;
    while let Some(r) = rows.next().map_err(storage)? {
        let id: String = r.get(0).map_err(storage)?;
        let mut entry = record::read(&tx, &h, &id)?.entry;
        if entry["team"].is_object() {
            entry = team::timeline(&team_steps(&tx, &h, &id)?, None)?.item;
        }
        size += entry.to_string().len() + 1;
        if size >= 900 * 1024 {
            break;
        }
        out.push(entry);
    }
    Ok(out)
}

/// For the main process only. A copy identifies its original root even after
/// reconnecting. Never release the personal owner, session or account label.
pub(super) fn project_copy(db: &mut Connection, s: &Scope, id: &str) -> Result<Value> {
    let tx = db.transaction().map_err(storage)?;
    if version(&tx)? < 5 {
        return Err(DENIED);
    }
    let h = Home::for_scope(&tx, s)?;
    let row = accepted(&tx, &h, id)?;
    let origin = project_origin(&h, id);
    Ok(json!({"origin":origin,"text":row["text"],"answer":row["answer"]}))
}

fn project_origin(h: &Home<'_>, id: &str) -> String {
    digest(&json!(["personal_project_v1", h.owner, h.space, id]))
}

fn accepted(tx: &Connection, h: &Home<'_>, id: &str) -> Result<Value> {
    let record = record::read(tx, h, id)?;
    let row = record.entry;
    if record.decision
        || record.history
        || delegated(tx, h, id)?
        || !valid_alias(row["account"].as_str().ok_or(DENIED)?)
        || row["team"].is_object()
        || row["status"] != "completed"
        || row["outcome"] != "accepted"
    {
        return Err(DENIED);
    }
    let verified: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM tasks t JOIN personal_text p
               USING(owner_id,space_id,task_id,session_id)
             WHERE t.owner_id=?1 AND t.space_id=?2 AND t.task_id=?3
               AND p.projection_version=1 AND p.session_id=?5
               AND t.acceptance_revision=1 AND t.evaluation_revision=1
               AND json_extract(t.evaluation_json,'$.task_id')=?3
               AND json_extract(t.evaluation_json,'$.outcome')='accepted'
               AND json_extract(t.evaluation_json,'$.checks[0].passed')=1
               AND json_extract(t.evaluation_json,'$.evidence_digest')=?4)",
            params![h.owner, h.space, id, digest(&record.evidence), h.session],
            |r| r.get(0),
        )
        .map_err(storage)?;
    if !verified {
        return Err(DENIED);
    }
    Ok(row)
}

/// The local project stores only an opaque commitment. Resolve the accepted
/// source here so a caller cannot inject a replacement prompt or a file body.
pub(super) fn loop_source(
    db: &mut Connection,
    s: &Scope,
    origin: &str,
    hash: &str,
    account: &str,
    model: &str,
) -> Result<Value> {
    let tx = db.transaction().map_err(storage)?;
    if version(&tx)? < 5 {
        return Err(DENIED);
    }
    let h = Home::for_scope(&tx, s)?;
    let mut stmt = tx.prepare(
        "SELECT t.task_id FROM tasks t JOIN personal_inference i USING(owner_id,space_id,task_id)
         WHERE t.owner_id=?1 AND t.space_id=?2 AND t.outcome='accepted' AND i.model=?3 AND t.session_id=?4
         ORDER BY i.created_at_ms DESC").map_err(storage)?;
    let mut rows = stmt
        .query(params![h.owner, h.space, model, h.session])
        .map_err(storage)?;
    while let Some(r) = rows.next().map_err(storage)? {
        let id: String = r.get(0).map_err(storage)?;
        if project_origin(&h, &id) == origin {
            let row = accepted(&tx, &h, &id)?;
            if row["account"] != account
                || agent_proto::sha256(row["answer"].as_str().ok_or(DENIED)?.as_bytes()) != hash
            {
                return Err(DENIED);
            }
            return Ok(row);
        }
    }
    Err(DENIED)
}

pub(super) fn check_decision(db: &mut Connection, s: &Scope, id: &str, word: &str) -> Result<()> {
    let h = Home::for_scope(db, s)?;
    let record = record::read(db, &h, id)?;
    if !record.decision || record.entry["status"] != "completed" || record.entry["answer"] != word {
        return Err(DENIED);
    }
    Ok(())
}

pub(super) fn review(db: &mut Connection, s: &Scope, id: &str, accept: bool) -> Result<()> {
    let _evidence = s.prepare_evidence(db)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage)?;
    let h = Home::for_scope(&tx, s)?;
    if version(&tx)? < 5 {
        return Err(DENIED);
    }
    let root = record::read(&tx, &h, id)?.entry;
    let target;
    let id = if root["team"].is_object() {
        if root["team"]["root"] != id {
            return Err(DENIED);
        }
        target = team::timeline(&team_steps(&tx, &h, id)?, None)?
            .approved
            .ok_or(DENIED)?;
        target.as_str()
    } else {
        id
    };
    let record::Record {
        entry,
        evidence,
        scope,
        decision,
        history,
    } = record::read(&tx, &h, id)?;
    if decision || entry["status"] != "completed" {
        return Err(DENIED);
    }
    let member = delegated(&tx, &h, id)?;
    if member {
        // Human review remains available after a model or bot change, but
        // this scope never authorizes another plan or a learning sample.
        agent_storage::local_tasks::store::bots::model_assignment::verify_delivery(
            &tx, h.owner, &h.space, &h.session, id,
        )?;
    }
    let outcome = entry["outcome"].as_str().ok_or(DENIED)?;
    let decision = if accept { "accepted" } else { "rejected" };
    if outcome == decision {
        return Ok(());
    }
    if outcome != "pending" {
        return Err(CONFLICT);
    }
    let evaluation = json!({"task_id":id,"acceptance_revision":1,"evaluation_revision":1,
        "checks":[{"criterion_id":"answer","kind":"human","passed":accept}],
        "outcome":decision,"scope":scope,"evaluated_at_ms":super::now()?,"evidence_digest":digest(&evidence)});
    if tx.execute("UPDATE tasks SET state='completed',outcome=?4,evaluation_json=?5,
        evaluation_revision=1,revision=revision+1
        WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND state='needs_review' AND outcome='pending'",
        params![h.owner,h.space,id,decision,evaluation.to_string()]).map_err(storage)?!=1{return Err(CONFLICT);}
    if s.project.is_some() && !history && !member {
        agent_storage::local_tasks::store::memory::record_review(
            &tx, h.owner, &h.space, &h.session, id,
        )?;
    }
    h.event(
        &tx,
        id,
        "personal.reviewed",
        json!({"attempt_id":id,"outcome":decision}),
    )?;
    tx.commit().map_err(storage)?;
    agent_storage::local_tasks::store::events::notify();
    Ok(())
}

#[cfg(test)]
mod tests;
