//! Controlled, local-only member lifecycle on the existing workspace authority.
//! The desktop host owns challenges and decisions. No wire value can construct an intent.
use super::*;
use crate::local_tasks::authority::{nonce, ExecutionAuthority};
use agent_proto::local_tasks::hex;
use serde::Deserialize;
use std::time::{Duration, Instant};

pub mod assignment;
mod binding;
mod identity;
pub mod learning;
pub(super) mod method_receipts;
pub(super) mod method_scope;
pub mod model_assignment;
pub mod model_trial;
mod order;
pub(super) use order::learn as is_learn_command;
mod queries;
pub(super) mod review;
mod trial;
pub(super) use assignment::holder;
pub(super) use binding::live_config;
pub(super) use trial::methods;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(super) use tests::{call, enable, publish, seed};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    pub workspace: String,
    pub registration: String,
    pub space: Option<String>,
    pub enabled: bool,
}

pub struct Intent {
    pub action: String,
    pub key: String,
    pub request_digest: String,
    pub disclosure: Value,
    pub expires_ms: i64,
    request: Value,
    caller: Caller,
    connection: String,
    until: Instant,
    issued: i64,
}

fn version(db: &Connection) -> Result<i64> {
    db.query_row(
        "SELECT user_version FROM pragma_user_version WHERE (SELECT application_id FROM pragma_application_id)=0x4354534b",
        [],
        |r| r.get(0),
    )
    .map_err(db_error)
}

pub(super) fn verify_member_schema(db: &Connection) -> Result<()> {
    match version(db)? {
        10 => ctsk10::verify_schema10(db),
        11 => ctsk11::verify_schema11(db),
        _ => Err(DENIED),
    }
}

impl Caller {
    fn project(&self) -> &str {
        self.space.as_deref().unwrap_or("")
    }
    fn check(&self, db: &Connection, owner: &str, action: &str, write: bool) -> Result<()> {
        let maintenance = matches!(
            action,
            "bot.pause" | "bot.binding.pause" | "bot.binding.revoke"
        );
        let project = match action {
            "bot.create"
            | "bot.revision.save"
            | "bot.revision.publish"
            | "bot.pause"
            | "bot.resume"
            | "bot.archive"
            | "bot.restore" => false,
            "bot.trial" | "bot.binding.enable" | "bot.binding.pause" | "bot.binding.resume"
            | "bot.binding.revoke" | "assignment.request" => true,
            _ => return Err(INVALID),
        };
        if self.space.is_some() != project || (write && !self.enabled && !maintenance) {
            return Err(DENIED);
        }
        self.scope(db, owner)?;
        if write && !maintenance && project {
            transition::enabled(db, owner, self.project())?;
        }
        Ok(())
    }

    fn scope(&self, db: &Connection, owner: &str) -> Result<()> {
        if !hex(&self.workspace, 64) || !(1..=128).contains(&self.registration.len()) {
            return Err(DENIED);
        }
        match version(db)? {
            10 => ctsk10::history_enabled(db)?,
            11 => ctsk11::history_enabled(db)?,
            _ => return Err(DENIED),
        };
        home(db, owner)?;
        if let Some(space) = &self.space {
            transition::authorize(db, owner, space)?;
        }
        Ok(())
    }
}

// Keep value types and lengths distinct. The hash covers resolved business
// facts, never a temporary connection, nonce, translated label or clock value.
fn fingerprint(
    owner: &str,
    ctx: &Caller,
    key: &str,
    action: &str,
    domain: &str,
    data: &Value,
) -> String {
    use sha2::{Digest, Sha256};
    fn text(hash: &mut Sha256, v: &str) {
        hash.update((v.len() as u32).to_be_bytes());
        hash.update(v.as_bytes());
    }
    fn field(hash: &mut Sha256, v: &Value) {
        match v {
            Value::Null => hash.update([0]),
            Value::Bool(b) => hash.update([1, *b as u8]),
            Value::Number(n) => {
                hash.update([2]);
                text(hash, &n.to_string());
            }
            Value::String(s) => {
                hash.update([3]);
                text(hash, s);
            }
            Value::Array(a) => {
                hash.update([4]);
                hash.update((a.len() as u32).to_be_bytes());
                for item in a {
                    field(hash, item);
                }
            }
            Value::Object(o) => {
                hash.update([5]);
                hash.update((o.len() as u32).to_be_bytes());
                let mut names = o.keys().collect::<Vec<_>>();
                names.sort_unstable();
                for name in names {
                    text(hash, name);
                    field(hash, &o[name]);
                }
            }
        }
    }
    let mut hash = Sha256::new();
    for s in [
        domain,
        ctx.workspace.as_str(),
        owner,
        ctx.project(),
        ctx.registration.as_str(),
        action,
        key,
    ] {
        text(&mut hash, s);
    }
    field(&mut hash, data);
    format!("{:x}", hash.finalize())
}

fn operation_ref(owner: &str, ctx: &Caller, key: &str, action: &str) -> String {
    fingerprint(owner, ctx, key, action, "b2.operation.v1", &Value::Null)
}

pub(super) fn receipt(
    db: &Connection,
    owner: &str,
    ctx: &Caller,
    action: &str,
    key: &str,
    hash: &str,
) -> Result<Value> {
    ctx.check(db, owner, action, false)?;
    if !valid_id(key) || !hex(hash, 64) {
        return Err(INVALID);
    }
    let row=db.query_row("SELECT op_ref,request_digest,bot_id,target_id,expected_revision,accepted_ms
        FROM bot_operation WHERE owner_id=? AND space_id=? AND registration_id=? AND action=? AND op_key=?",
        [owner,ctx.project(),&ctx.registration,action,key],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,
            r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,i64>(4)?,r.get::<_,i64>(5)?)))
        .optional().map_err(db_error)?;
    let Some((op, saved, bot, target, expected, time)) = row else {
        return Ok(Value::Null);
    };
    if op != operation_ref(owner, ctx, key, action) {
        return Err(DENIED);
    }
    if saved != hash {
        return Err(CONFLICT);
    }
    Ok(
        json!({"status":"accepted","action":action,"op_ref":op,"request_digest":saved,"bot_id":bot,
        "target_id":target,"expected":expected,"accepted_ms":time}),
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn record_operation(
    db: &Connection,
    owner: &str,
    ctx: &Caller,
    action: &str,
    key: &str,
    request_digest: &str,
    bot: &str,
    target: &str,
    expected: i64,
    decision_digest: &str,
    now: i64,
) -> Result<String> {
    ctx.check(db, owner, action, true)?;
    if db.is_autocommit()
        || !valid_id(bot)
        || !valid_id(key)
        || !hex(request_digest, 64)
        || !hex(decision_digest, 64)
        || now <= 0
        || expected < 0
    {
        return Err(INVALID);
    }
    let op = operation_ref(owner, ctx, key, action);
    if db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM bot_operation WHERE op_ref=? OR decision_digest=?)",
            [&op, decision_digest],
            |r| r.get::<_, bool>(0),
        )
        .map_err(db_error)?
    {
        return Err(CONFLICT);
    }
    db.execute("INSERT INTO bot_operation(owner_id,space_id,registration_id,action,op_key,op_ref,request_digest,
        bot_id,target_id,expected_revision,decision_digest,accepted_ms) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
        params![owner,ctx.project(),ctx.registration,action,key,op,request_digest,bot,target,expected,decision_digest,now])
        .map_err(db_error)?;
    Ok(op)
}

impl Store {
    pub fn bot_caller(&self, space: Option<String>, enabled: bool) -> Result<Caller> {
        let a = self.authority.as_ref().ok_or(DENIED)?;
        a.check()?;
        let ctx = Caller {
            workspace: a.workspace().into(),
            registration: a.registration().into(),
            space,
            enabled,
        };
        ctx.scope(&self.db, &self.owner)?;
        Ok(ctx)
    }

    fn bot_authority(&self, ctx: &Caller) -> Result<ExecutionAuthority> {
        if self.bot_caller(ctx.space.clone(), ctx.enabled)? != *ctx {
            return Err(DENIED);
        }
        self.authority.clone().ok_or(DENIED)
    }

    pub fn bot_read(&self, ctx: &Caller, request: &Value) -> Result<Value> {
        let a = self.bot_authority(ctx)?;
        let _resources = gateway::prefetch(&self.db, &self.owner, ctx.project())?;
        let tx = self.db.unchecked_transaction().map_err(db_error)?;
        ctx.scope(&tx, &self.owner)?;
        let recall = version(&tx)? == 11 && learning::enabled(&tx)?;
        let mut row = queries::read(&tx, &self.owner, ctx, request)?;
        if recall && !learning::enabled(&tx)? {
            return Err(DENIED);
        }
        if version(&tx)? == 11 && (!ctx.enabled || !recall) {
            if let Some(obj) = row.as_object_mut() {
                obj.remove("skills");
                if let Some(items) = obj.get_mut("trials").and_then(Value::as_array_mut) {
                    for trial in items {
                        trial
                            .as_object_mut()
                            .ok_or(DENIED)?
                            .remove("method_digests");
                    }
                }
            }
        }
        a.check()?;
        Ok(row)
    }

    pub fn bot_receipt(&self, ctx: &Caller, action: &str, key: &str, hash: &str) -> Result<Value> {
        let a = self.bot_authority(ctx)?;
        let tx = self.db.unchecked_transaction().map_err(db_error)?;
        let row = receipt(&tx, &self.owner, ctx, action, key, hash)?;
        a.check()?;
        Ok(row)
    }

    pub fn bot_prepare(
        &self,
        ctx: &Caller,
        key: &str,
        request: &Value,
        now: i64,
    ) -> Result<Intent> {
        if !valid_id(key) || now <= 0 || request.to_string().len() > 16384 {
            return Err(INVALID);
        }
        let a = self.bot_authority(ctx)?;
        let action = request["action"].as_str().ok_or(INVALID)?;
        if action == "assignment.request" {
            return self.assignment_prepare(ctx, key, request, now);
        }
        // Publication is a workspace operation whose trial belongs to an
        // explicitly selected project. Check that project before discovery.
        let project = if action == "bot.revision.publish" {
            let space = request["space"]
                .as_str()
                .filter(|v| valid_id(v))
                .ok_or(INVALID)?;
            transition::authorize(&self.db, &self.owner, space)?;
            space
        } else {
            ctx.project()
        };
        let _resources = (!matches!(
            action,
            "bot.pause" | "bot.binding.pause" | "bot.binding.revoke"
        ))
        .then(|| gateway::prefetch(&self.db, &self.owner, project))
        .transpose()?;
        let tx = self.db.unchecked_transaction().map_err(db_error)?;
        ctx.check(&tx, &self.owner, action, true)?;
        let plan = identity::plan(&tx, &self.owner, ctx, key, request, now)?;
        let request_digest = fingerprint(
            &self.owner,
            ctx,
            key,
            action,
            "b2.intent.v1",
            &plan.disclosure,
        );
        let expires_ms = now.checked_add(120_000).ok_or(INVALID)?.min(plan.deadline);
        if expires_ms <= now {
            return Err(STALE);
        }
        a.check()?;
        Ok(Intent {
            action: action.into(),
            key: key.into(),
            request_digest,
            disclosure: plan.disclosure,
            expires_ms,
            request: request.clone(),
            caller: ctx.clone(),
            connection: a.connection_id().into(),
            until: Instant::now() + Duration::from_secs(120),
            issued: now,
        })
    }

    /// Only the trusted Runtime supplies the digest of its consumed presentation.
    /// Recovery reads bot_receipt first, without needing a live preview or click.
    pub fn bot_commit(
        &mut self,
        ctx: &Caller,
        intent: Intent,
        decision_digest: &str,
        now: i64,
    ) -> Result<Value> {
        if intent.action == "assignment.request" {
            return self.assignment_commit(ctx, intent, decision_digest, now);
        }
        let a = self.bot_authority(ctx)?;
        let owner = &self.owner;
        let resources = ctx
            .space
            .as_deref()
            .or_else(|| intent.disclosure["project"]["space"].as_str())
            .filter(|_| learning::uses_methods(&intent.disclosure["config"]))
            .map(|space| gateway::prefetch(&self.db, owner, space))
            .transpose()?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let saved = receipt(
            &tx,
            owner,
            ctx,
            &intent.action,
            &intent.key,
            &intent.request_digest,
        )?;
        if !saved.is_null() {
            a.check()?;
            return Ok(saved);
        }
        ctx.check(&tx, owner, &intent.action, true)?;
        if intent.caller != *ctx
            || intent.connection != a.connection_id()
            || intent.request["action"] != intent.action
            || now < intent.issued
            || now >= intent.expires_ms
            || Instant::now() >= intent.until
        {
            return Err(STALE);
        }
        let plan = identity::plan(&tx, owner, ctx, &intent.key, &intent.request, now)?;
        if plan.disclosure != intent.disclosure
            || fingerprint(
                owner,
                ctx,
                &intent.key,
                &intent.action,
                "b2.intent.v1",
                &plan.disclosure,
            ) != intent.request_digest
        {
            return Err(STALE);
        }
        let op = record_operation(
            &tx,
            owner,
            ctx,
            &intent.action,
            &intent.key,
            &intent.request_digest,
            &plan.bot,
            &plan.target,
            plan.expected,
            decision_digest,
            now,
        )?;
        let enable = identity::apply(&tx, owner, ctx, &plan, now, &op, self.executors)?;
        let mut result = receipt(
            &tx,
            owner,
            ctx,
            &intent.action,
            &intent.key,
            &intent.request_digest,
        )?;
        a.commit_if_current(|| {
            learning::require_methods(&tx, &intent.disclosure["config"])?;
            tx.commit().map_err(|_| "ERR_BOT_UNKNOWN")
        })?;
        drop(resources);
        if let Some(change) = enable {
            result["binding"] = self
                .finish_binding(ctx, &plan.bot, change, now)
                .map_err(|_| "ERR_BOT_UNKNOWN")?;
        }
        Ok(result)
    }
}
