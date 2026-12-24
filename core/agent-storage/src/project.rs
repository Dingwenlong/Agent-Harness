//! Offline G0 project transactions. A Ledger can only open a deliberately
//! created test copy. No Studio data, engine I/O or IPC is reachable here.
//! The trusted kernel validates the action DAG, authenticates challenges and
//! verifies collection/cleanup proofs before passing opaque digests to storage.
mod copy;
mod recovery;
mod txn;
use super::db;
use agent_proto::{digest, project::canonical_digest, Error, Result, TaskKey};
pub use recovery::Projection;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::json;
use txn::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Context {
    pub key: TaskKey,
    pub actor_id: String,
    pub session_id: String,
    /// Revision at preview. The current revision is tracked by the plan's CAS cursor.
    pub task_revision: u64,
    pub acceptance_revision: u64,
    pub execution_epoch: u64,
    pub policy_revision: u64,
    pub binding_digest: String,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub plan_id: String,
    pub operation_key: String,
    pub plan_digest: String,
    pub round: u32,
    pub expires_at_ms: i64,
    /// Full cost of the frozen graph. Only individually claimed slots reserve time.
    pub required_ms: u64,
    /// Frozen manifest, excluding project.authorize.
    pub action_keys: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Step {
    pub execution_id: String,
    pub action_key: String,
    pub stage: String,
    pub request_hash: String,
    pub input_digest: String,
    pub plugin_binding_digest: String,
    pub executor_version: u64,
    pub ask: bool,
    pub reserve_ms: u64,
}

impl Step {
    /// The complete frozen request hash preimage, also persisted in tool_journal.
    pub fn request(&self, plan_id: &str, plan_digest: &str) -> serde_json::Value {
        json!({"tool_name":self.stage,"tool_version":"1","target_refs":[plan_id],
            "arguments":{"plan_digest":plan_digest,"action_key":self.action_key,
            "input_digest":self.input_digest,"plugin_binding":self.plugin_binding_digest,
            "executor_version":self.executor_version}})
    }

    fn validate(&self, plan_id: &str, plan_digest: &str) -> Result<()> {
        if !id(&self.execution_id)
            || !hash(&self.action_key)
            || !hash(&self.input_digest)
            || !hash(&self.plugin_binding_digest)
            || !hash(&self.request_hash)
            || self.executor_version == 0
        {
            return Err(Error::Invalid);
        }
        if canonical_digest(&self.request(plan_id, plan_digest))? != self.request_hash {
            return Err(Error::Stale);
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct Claim {
    pub execution_id: String,
    pub intent_digest: String,
    seal: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub slot: usize,
    pub state: String,
    pub approval: Option<String>,
    pub receipt_digest: Option<String>,
    pub reserved_ms: u64,
    pub used_ms: u64,
    pub challenge_hash: Option<String>,
    pub request_hash: String,
    pub action_key: String,
    pub plan_id: String,
    pub task_revision: u64,
    pub intent_digest: Option<String>,
    pub dispatch_digest: Option<String>,
}

pub struct Ledger {
    conn: Connection,
}

const MAX_MS: u64 = 1_200_000;

fn hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn id(v: &str) -> bool {
    !v.trim().is_empty() && v.len() <= 256 && !v.chars().any(char::is_control)
}

impl Context {
    fn validate(&self) -> Result<()> {
        if [
            &self.key.owner_id,
            &self.key.space_id,
            &self.key.task_id,
            &self.actor_id,
            &self.session_id,
        ]
        .iter()
        .all(|s| id(s))
            && [
                self.task_revision,
                self.acceptance_revision,
                self.execution_epoch,
                self.policy_revision,
            ]
            .iter()
            .all(|&r| (1..(1 << 53)).contains(&r))
            && hash(&self.binding_digest)
        {
            Ok(())
        } else {
            Err(Error::Denied)
        }
    }
}

impl Ledger {
    fn write(&mut self) -> Result<Transaction<'_>> {
        self.conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db)
    }

    /// T0 and T1. A repeated delivery never allocates a second authorization.
    pub fn submit(&mut self, c: &Context, p: &Plan, s: &Step, now: i64) -> Result<String> {
        c.validate()?;
        if !id(&p.plan_id)
            || !id(&p.operation_key)
            || !hash(&p.plan_digest)
            || p.round == 0
            || !(1..=MAX_MS).contains(&p.required_ms)
            || p.action_keys.is_empty()
            || p.action_keys.len() > 128
            || p.action_keys.iter().any(|a| !hash(a) || a == &s.action_key)
            || p.action_keys
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != p.action_keys.len()
            || s.stage != "project.authorize"
            || !s.ask
            || s.reserve_ms != 0
            || now < 0
        {
            return Err(Error::Invalid);
        }
        s.validate(&p.plan_id, &p.plan_digest)?;
        let tx = self.write()?;
        let k = &c.key;
        let request = digest(&(
            &p.plan_id,
            &p.plan_digest,
            p.round,
            p.expires_at_ms,
            p.required_ms,
            &p.action_keys,
            &s.action_key,
            &s.request_hash,
        ));
        let previous: Option<(String,String)>=tx.query_row(
            "SELECT p.request_digest,x.execution_id FROM project_plans p JOIN project_steps x USING(owner_id,space_id,plan_id)
             WHERE p.owner_id=? AND p.operation_key=? AND x.slot=0",
            params![k.owner_id,p.operation_key],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?;
        if let Some((old, execution)) = previous {
            if old != request {
                return Err(Error::Stale);
            }
            authorized(&tx, c, &p.plan_id)?;
            return Ok(execution);
        }
        let cap = source(&tx, c, c.task_revision)?;
        if p.expires_at_ms <= now || busy(&tx, c)? {
            return Err(Error::Stale);
        }
        if p.required_ms > available(&tx, c, cap)? || p.required_ms > (p.expires_at_ms - now) as u64
        {
            return Err(Error::Budget);
        }
        let inserted=tx.execute(
            "INSERT INTO project_plans(owner_id,space_id,task_id,session_id,actor_id,plan_id,plan_digest,
             operation_kind,operation_key,request_digest,binding_digest,task_revision,acceptance_revision,
             policy_revision,execution_epoch,round,actions_json,expires_at_ms,budget_ms,revision_cursor)
             VALUES(?,?,?,?,?,?,?,'project.submit',?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT DO NOTHING",
            params![k.owner_id,k.space_id,k.task_id,c.session_id,c.actor_id,p.plan_id,p.plan_digest,p.operation_key,
            request,c.binding_digest,c.task_revision,c.acceptance_revision,c.policy_revision,c.execution_epoch,p.round,
            json!(p.action_keys).to_string(),p.expires_at_ms,cap,c.task_revision]).map_err(db)?;
        one(inserted)?;
        let plan = authorized(&tx, c, &p.plan_id)?;
        register(&tx, &plan, s, 0, now)?;
        tx.commit().map_err(db)?;
        Ok(s.execution_id.clone())
    }

    /// Register a downstream action only once its immutable inputs exist.
    pub fn prepare(&mut self, c: &Context, plan_id: &str, s: &Step, now: i64) -> Result<String> {
        if !matches!(
            s.stage.as_str(),
            "dependency.prepare" | "project.build" | "project.case" | "project.diff"
        ) || !(1..=MAX_MS).contains(&s.reserve_ms)
        {
            return Err(Error::Invalid);
        }
        let tx = self.write()?;
        let plan = authorized(&tx, c, plan_id)?;
        s.validate(plan_id, &plan.digest)?;
        let slot = plan
            .actions
            .iter()
            .position(|a| a == &s.action_key)
            .ok_or(Error::Denied)?
            + 1;
        let old: Option<(String,bool)>=tx.query_row(
            "SELECT execution_id,tool_name=? AND request_hash=? AND ask=? AND reserve_ms=? FROM project_status
             WHERE owner_id=? AND space_id=? AND plan_id=? AND slot=?",
            params![s.stage,s.request_hash,s.ask,s.reserve_ms,c.key.owner_id,c.key.space_id,plan_id,slot], |r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?;
        if let Some((execution, same)) = old {
            return if same {
                Ok(execution)
            } else {
                Err(Error::Stale)
            };
        }
        let tx = active(tx, &plan, now)?;
        permit(&tx, &plan)?;
        register(&tx, &plan, s, slot, now)?;
        tx.commit().map_err(db)?;
        Ok(s.execution_id.clone())
    }

    /// T2. The kernel has verified the one-use native challenge. Approval
    /// alone is never evidence of dispatch.
    pub fn decide(&mut self, c: &Context, execution: &str, approve: bool, now: i64) -> Result<()> {
        let tx = self.write()?;
        let plan = by_execution(&tx, c, execution)?;
        let tx = active(tx, &plan, now)?;
        one(tx
            .execute(
                "UPDATE approvals SET state=?,decided_at_ms=? WHERE execution_id=? AND actor_id=?
             AND state='pending' AND created_at_ms<=? AND expires_at_ms>?",
                params![
                    if approve { "approved" } else { "denied" },
                    now,
                    execution,
                    c.actor_id,
                    now,
                    now
                ],
            )
            .map_err(db)?)?;
        if approve {
            publish(&tx, &plan, Some(execution), "approved", "active", now)?;
        } else {
            fence(&tx, &plan, "denied", now)?;
        }
        tx.commit().map_err(db)
    }

    /// T3. The committed claim is the only source of a dispatch handle.
    pub fn claim(&mut self, c: &Context, execution: &str, intent: &str, now: i64) -> Result<Claim> {
        if !hash(intent) {
            return Err(Error::Invalid);
        }
        let tx = self.write()?;
        let plan = by_execution(&tx, c, execution)?;
        let tx = active(tx, &plan, now)?;
        let (slot,ask,reserve):(usize,bool,u64)=tx.query_row(
            "SELECT slot,ask,reserve_ms FROM project_status WHERE execution_id=? AND state IN ('planned','pending_approval')",
            [execution],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(db)?.ok_or(Error::Stale)?;
        if slot > 0 {
            permit(&tx, &plan)?;
        }
        if busy(&tx, c)? {
            return Err(Error::NeedsReview);
        }
        if reserve > available(&tx, c, plan.cap)? || reserve > (plan.expires - now) as u64 {
            return Err(Error::Budget);
        }
        if ask {
            one(tx.execute(
                "UPDATE approvals SET state='consumed',consumed_at_ms=? WHERE execution_id=? AND state='approved'
                 AND actor_id=? AND decided_at_ms<=? AND expires_at_ms>?",
                params![now,execution,c.actor_id,now,now]).map_err(db)?)?;
        }
        one(tx.execute("UPDATE tool_journal SET state='dispatched' WHERE execution_id=? AND state=? AND created_at_ms<=?",
            params![execution,if ask {"pending_approval"} else {"planned"},now]).map_err(db)?)?;
        let claim = Claim {
            execution_id: execution.into(),
            intent_digest: intent.into(),
            seal: digest(&(execution, intent, &c.binding_digest)),
        };
        event(&tx, c, &claim, 0, "intent", intent, 0, now)?;
        if slot == 0 {
            // No external call. The permit is terminal before this transaction commits.
            settle(&tx, &plan, &claim, "completed", &plan.digest, 0, now)?;
        } else {
            publish(&tx, &plan, Some(execution), "dispatched", "active", now)?;
        }
        tx.commit().map_err(db)?;
        Ok(claim)
    }

    pub fn check_dispatch(&mut self, c: &Context, claim: &Claim, now: i64) -> Result<()> {
        let tx = self.write()?;
        let plan = claimed(&tx, c, claim, "dispatched")?;
        let tx = active(tx, &plan, now)?;
        permit(&tx, &plan)
    }

    /// T4. Record a verified observation only after committing the root intent.
    pub fn observe(&mut self, c: &Context, claim: &Claim, dispatch: &str, now: i64) -> Result<()> {
        let tx = self.write()?;
        let plan = claimed(&tx, c, claim, "dispatched")?;
        let tx = active(tx, &plan, now)?;
        permit(&tx, &plan)?;
        event(&tx, c, claim, 1, "intent", &claim.intent_digest, 0, now)?;
        event(&tx, c, claim, 1, "receipt", dispatch, 0, now)?;
        publish(
            &tx,
            &plan,
            Some(&claim.execution_id),
            "observed",
            "active",
            now,
        )?;
        tx.commit().map_err(db)
    }

    pub fn finish(
        &mut self,
        c: &Context,
        claim: &Claim,
        receipt: &str,
        used_ms: u64,
        now: i64,
    ) -> Result<()> {
        self.close(c, claim, "completed", receipt, used_ms, now)
    }
    pub fn fail(
        &mut self,
        c: &Context,
        claim: &Claim,
        receipt: &str,
        used_ms: u64,
        now: i64,
    ) -> Result<()> {
        self.close(c, claim, "failed", receipt, used_ms, now)
    }
    fn close(
        &mut self,
        c: &Context,
        claim: &Claim,
        state: &str,
        receipt: &str,
        used: u64,
        now: i64,
    ) -> Result<()> {
        let tx = self.write()?;
        let status = read(&tx, c, &claim.execution_id)?;
        if status.state == state
            && status.receipt_digest.as_deref() == Some(receipt)
            && status.used_ms == used
        {
            claimed(&tx, c, claim, state)?;
            return Ok(());
        }
        let plan = claimed(&tx, c, claim, "dispatched")?;
        let tx = active(tx, &plan, now)?;
        if status.dispatch_digest.is_none() {
            return Err(Error::NeedsReview);
        }
        settle(&tx, &plan, claim, state, receipt, used, now)?;
        tx.commit().map_err(db)
    }

    /// Pin a post-settlement view to the plan's own CAS cursor. Do not
    /// authorize an unrelated edit simply because it is the latest task row.
    pub fn completed_revision(&self, c: &Context, plan_id: &str) -> Result<u64> {
        let plan = authorized(&self.conn, c, plan_id)?;
        if plan.state != "completed" {
            return Err(Error::NeedsReview);
        }
        source(&self.conn, c, plan.cursor)?;
        Ok(plan.cursor)
    }

    pub fn snapshot(&self, c: &Context, execution: &str) -> Result<Snapshot> {
        read(&self.conn, c, execution)
    }

    pub fn cancel(&mut self, c: &Context, plan_id: &str, now: i64) -> Result<()> {
        self.stop(c, plan_id, "cancelled", now)
    }
    pub fn invalidate(&mut self, c: &Context, plan_id: &str, now: i64) -> Result<()> {
        self.stop(c, plan_id, "invalidated", now)
    }
    fn stop(&mut self, c: &Context, plan_id: &str, reason: &str, now: i64) -> Result<()> {
        let tx = self.write()?;
        let plan = authorized(&tx, c, plan_id)?;
        if plan.state == reason {
            return Ok(());
        }
        fence(&tx, &plan, reason, now)?;
        tx.commit().map_err(db)
    }
    pub fn uncertain(&mut self, c: &Context, claim: &Claim, now: i64) -> Result<()> {
        let tx = self.write()?;
        let plan = claimed(&tx, c, claim, "dispatched")?;
        fence(&tx, &plan, "invalidated", now)?;
        tx.commit().map_err(db)
    }
}
