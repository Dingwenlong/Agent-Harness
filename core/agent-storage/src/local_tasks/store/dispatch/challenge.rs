//! The host consumes its single-use trusted presentation before passing Prepared back.
//! Client retries resolve by registration + stable key, never by connection or nonce.
use super::*;
use crate::local_tasks::authority::{ExecutionAuthority, RunKey};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn hash(parts: &[&str]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update((part.len() as u32).to_be_bytes());
        hash.update(part.as_bytes());
    }
    format!("{:x}", hash.finalize())
}

pub fn project_scope(workspace: &str, owner: &str, space: &str, registration: &str) -> String {
    hash(&["r1-project-scope-v1", workspace, owner, space, registration])
}

fn operation_id(a: &ExecutionAuthority, owner: &str, space: &str, hold: bool, key: &str) -> String {
    hash(&[
        "r1-dispatch-key-v1",
        a.workspace(),
        owner,
        space,
        a.registration(),
        if hold {
            "dispatch.hold"
        } else {
            "dispatch.release"
        },
        key,
    ])[..32]
        .to_owned()
}

fn now() -> Result<i64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| STALE)?
        .as_millis()
        .try_into()
        .map_err(|_| STALE)
}

/// Deliberately neither cloneable nor deserializable. No window, pipe or callback
/// ever receives a database handle or an execution lease.
pub struct Prepared {
    command: Command,
    hold: bool,
    fingerprint: String,
    title: String,
    restricted: bool,
    prior: Option<Value>,
    scope_id: String,
    control_epoch: u64,
    expires_at: i64,
    deadline: Instant,
    connection: String,
    instance: String,
}

/// Only Rejected proves that the desktop may release its pending slot.
/// A failed COMMIT and a failed lookup of an existing decision are ambiguous.
#[derive(Debug, PartialEq, Eq)]
pub enum DispatchFailure {
    Rejected(&'static str),
    Unknown(&'static str),
}

impl Prepared {
    pub fn command(&self) -> &Command {
        &self.command
    }
    pub fn hold(&self) -> bool {
        self.hold
    }
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn restricted(&self) -> bool {
        self.restricted
    }
    pub fn prior(&self) -> Option<&Value> {
        self.prior.as_ref()
    }
    pub fn scope_id(&self) -> &str {
        &self.scope_id
    }
    pub fn control_epoch(&self) -> u64 {
        self.control_epoch
    }
    pub fn expires_at(&self) -> i64 {
        self.expires_at
    }

    fn fresh(&self) -> Result<()> {
        if self.prior.is_some() || Instant::now() >= self.deadline || now()? >= self.expires_at {
            return Err(STALE);
        }
        Ok(())
    }
}

fn run_key(
    a: &ExecutionAuthority,
    owner: &str,
    c: &Command,
    row: &Value,
    gate: &Gate,
) -> Result<RunKey> {
    let run = match gate.kind {
        Kind::Local => task_run_key(row["attempt"].as_i64().ok_or(STALE)?, &gate.run),
        Kind::Loop => gate.run.clone(),
        Kind::BotModel => {
            return Ok(a
                .key(owner, &c.space_id, &c.task_id, &c.task_id, &gate.run)
                .session(row["session"].as_str().ok_or(DENIED)?))
        }
    };
    Ok(a.key(owner, &c.space_id, &c.task_id, &c.task_id, &run))
}

impl Store {
    fn dispatch_caller(&self, workspace: &str, registration: &str) -> Result<&ExecutionAuthority> {
        let a = self.authority.as_ref().ok_or(DENIED)?;
        if a.workspace() != workspace || a.registration() != registration || registration.is_empty()
        {
            return Err(DENIED);
        }
        a.check()?;
        Ok(a)
    }

    /// Historical decision and current gate are deliberately distinct. A
    /// subsequent valid local run may have replaced the original gate.run_id.
    fn prior_dispatch(
        &self,
        db: &Connection,
        space: &str,
        hold: bool,
        op: &str,
        fingerprint: &str,
        command: Option<&Command>,
    ) -> Result<Option<Value>> {
        let owner = &self.owner;
        transition::authorize(db, owner, space)?;
        let operation = if hold { "hold" } else { "release" };
        let prior = db.query_row(
            "SELECT task_id,run_id,fingerprint,task_revision,gate_revision,
              EXISTS(SELECT 1 FROM task_runs r WHERE (r.owner_id,r.space_id,r.task_id,r.execution_id)
                     =(d.owner_id,d.space_id,d.task_id,d.run_id))
              OR EXISTS(SELECT 1 FROM audit_logs l WHERE (l.owner_id,l.space_id,l.task_id)
                     =(d.owner_id,d.space_id,d.task_id) AND l.event_type='loop.started'
                     AND json_extract(l.payload_json,'$.run')=d.run_id)
              OR EXISTS(SELECT 1 FROM dispatch_gates g WHERE g.kind='bot_model'
                     AND (g.owner_id,g.space_id,g.task_id,g.run_id)=(d.owner_id,d.space_id,d.task_id,d.run_id))
             FROM dispatch_receipts d WHERE owner_id=? AND space_id=? AND operation=? AND operation_id=?",
            [owner, space, operation, op], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,
             r.get::<_,String>(2)?,r.get::<_,i64>(3)?,r.get::<_,i64>(4)?,r.get::<_,bool>(5)?))
        ).optional().map_err(db_error)?;
        let Some((id, run, saved, revision, decided, known)) = prior else {
            return Ok(None);
        };
        if !known
            || saved != fingerprint
            || command.is_some_and(|c| {
                c.task_id != id
                    || c.run_id != run
                    || c.expected_revision != revision
                    || c.expected_gate_revision != decided - 1
            })
        {
            return Err(CONFLICT);
        }
        let row = self.dispatch_row(db, space, &id)?;
        let gate = read(db, owner, space, &id)?.ok_or(DENIED)?;
        if gate.revision < decided
            || (gate.revision == decided && (gate.held != hold || gate.run != run))
        {
            return Err(CONFLICT);
        }
        Ok(Some(
            json!({"task_id":id,"decided":decided,"gate_revision":gate.revision,
            "held":gate.held,"state":row["state"]}),
        ))
    }

    pub fn dispatch_receipt(
        &self,
        workspace: &str,
        registration: &str,
        space: &str,
        hold: bool,
        op_key: &str,
        fingerprint: &str,
    ) -> Result<Value> {
        let a = self.dispatch_caller(workspace, registration)?;
        if !valid_id(space) || !valid_id(op_key) || !hex(fingerprint, 64) {
            return Err(INVALID);
        }
        let op = operation_id(a, &self.owner, space, hold, op_key);
        let db = self.db.unchecked_transaction().map_err(db_error)?;
        let receipt = self.prior_dispatch(&db, space, hold, &op, fingerprint, None)?;
        a.check()?;
        Ok(receipt.unwrap_or(Value::Null))
    }

    pub fn prepare_dispatch(
        &self,
        workspace: &str,
        registration: &str,
        hold: bool,
        c: Command,
    ) -> Result<Prepared> {
        c.validate()?;
        let a = self.dispatch_caller(workspace, registration)?;
        let db = self.db.unchecked_transaction().map_err(db_error)?;
        self.prepare_dispatch_in(&db, a, hold, c)
    }

    pub(in crate::local_tasks::store) fn restricted_offer(
        &self,
        db: &Connection,
        space: &str,
        id: &str,
        op_key: &str,
    ) -> Result<Prepared> {
        let a = self.authority.as_ref().ok_or(DENIED)?;
        a.check()?;
        let gate = read(db, &self.owner, space, id)?.ok_or(DENIED)?;
        let row = lifecycle::status(db, &self.owner, space, id)?;
        let c = Command {
            space_id: space.into(),
            task_id: id.into(),
            operation_id: op_key.into(),
            expected_revision: row["revision"].as_i64().ok_or(STALE)?,
            run_id: gate.run,
            expected_gate_revision: gate.revision,
            guard: gate.guard,
        };
        c.validate()?;
        let prepared = self.prepare_dispatch_in(db, a, false, c)?;
        if !prepared.restricted || prepared.prior.is_some() {
            return Err(STALE);
        }
        Ok(prepared)
    }

    pub(in crate::local_tasks::store) fn restricted_receipt(
        &self,
        db: &Connection,
        space: &str,
        op_key: &str,
        fingerprint: &str,
    ) -> Result<Value> {
        let a = self.authority.as_ref().ok_or(DENIED)?;
        a.check()?;
        if !valid_id(space) || !valid_id(op_key) || !hex(fingerprint, 64) {
            return Err(INVALID);
        }
        let op = operation_id(a, &self.owner, space, false, op_key);
        let Some(receipt) = self.prior_dispatch(db, space, false, &op, fingerprint, None)? else {
            return Ok(Value::Null);
        };
        // A general C2 release, even on the same task, cannot stand in for
        // the specific unclaimed R1 exception authorized via this registration.
        let id = receipt["task_id"].as_str().ok_or(DENIED)?;
        let proven:bool=db.query_row(
            "SELECT EXISTS(SELECT 1 FROM dispatch_receipts d JOIN audit_logs l USING(owner_id,space_id,task_id)
                JOIN task_operations o USING(owner_id,space_id,task_id)
                JOIN tasks t USING(owner_id,space_id,task_id)
                JOIN visible_sessions s ON (s.owner_id,s.space_id,s.session_id)=(t.owner_id,t.space_id,t.session_id)
                WHERE d.owner_id=? AND d.space_id=? AND d.task_id=? AND d.operation_id=? AND d.operation='release'
                AND o.kind='r1.submit.v1' AND o.operation_key=t.task_id AND o.revision=1 AND s.archived=0
                AND l.event_type='dispatch.release' AND json_type(l.payload_json,'$.restricted')='true'
                AND json_extract(l.payload_json,'$.operation_id')=d.operation_id
                AND json_extract(l.payload_json,'$.run_id')=d.run_id
                AND json_extract(l.payload_json,'$.gate_revision')=d.gate_revision)",
            [&self.owner,space,id,&op],|r|r.get(0)).map_err(db_error)?;
        if !proven {
            return Err(DENIED);
        }
        a.check()?;
        Ok(receipt)
    }

    fn prepare_dispatch_in(
        &self,
        db: &Connection,
        a: &ExecutionAuthority,
        hold: bool,
        mut c: Command,
    ) -> Result<Prepared> {
        let workspace = a.workspace();
        let owner = &self.owner;
        let (space, id) = (&c.space_id, &c.task_id);
        c.operation_id = operation_id(a, owner, space, hold, &c.operation_id);
        let fingerprint = digest(&(if hold { "hold" } else { "release" }, &c));
        let prior =
            self.prior_dispatch(db, space, hold, &c.operation_id, &fingerprint, Some(&c))?;
        let scope_id = project_scope(workspace, owner, space, a.registration());
        let latest = Instant::now() + Duration::from_secs(120);
        let mut expires_at = now()?
            .saturating_add(120_000)
            .min(i64::try_from(a.expires_at()).unwrap_or(i64::MAX));
        let mut control_epoch = 0;
        let mut restricted = false;
        let mut title = String::new();
        if prior.is_none() {
            let row = self.dispatch_row(db, space, id)?;
            let gate = read(db, owner, space, id)?.ok_or(DENIED)?;
            c.matches(&row, &gate, hold)?;
            self.eligible(db, space, id, &row, &gate)?;
            restricted = row["state"] == "needs_review";
            if row["state"] == "queued" && gate.kind == Kind::Local {
                let approval: i64 = db
                    .query_row(
                        "SELECT expires_at_ms FROM approvals
                    WHERE execution_id=? AND actor_id=? AND state='approved'",
                        [&gate.run, owner],
                        |r| r.get(0),
                    )
                    .map_err(db_error)?;
                expires_at = expires_at.min(approval);
            }
            title = console::label(&row, id, owner, space)?;
            let (epoch, owned) = a.inspect(&run_key(a, owner, &c, &row, &gate)?)?;
            if restricted && owned {
                return Err(STALE);
            }
            control_epoch = epoch;
        }
        let left = expires_at.saturating_sub(now()?);
        if left <= 0 {
            return Err(STALE);
        }
        Ok(Prepared {
            command: c,
            hold,
            fingerprint,
            title,
            restricted,
            prior,
            scope_id,
            control_epoch,
            expires_at,
            deadline: latest.min(Instant::now() + Duration::from_millis(left as u64)),
            connection: a.connection_id().to_owned(),
            instance: a.instance_epoch().to_owned(),
        })
    }

    pub fn commit_dispatch(
        &self,
        prepared: Prepared,
    ) -> std::result::Result<Value, DispatchFailure> {
        let mut can_reject = false;
        self.commit_dispatch_in(prepared, &mut can_reject, || Ok(()))
            .map_err(|code| {
                if can_reject && self.db.is_autocommit() {
                    DispatchFailure::Rejected(code)
                } else {
                    DispatchFailure::Unknown(code)
                }
            })
    }

    pub(in crate::local_tasks::store) fn commit_restricted(
        &self,
        prepared: Prepared,
        consume: impl FnOnce() -> Result<()>,
    ) -> Result<Value> {
        if !prepared.restricted || prepared.hold {
            return Err(DENIED);
        }
        self.commit_dispatch_in(prepared, &mut false, consume)
    }

    fn commit_dispatch_in(
        &self,
        prepared: Prepared,
        can_reject: &mut bool,
        consume: impl FnOnce() -> Result<()>,
    ) -> Result<Value> {
        let a = self.authority.as_ref().ok_or(DENIED)?;
        if prepared.instance != a.instance_epoch() || prepared.connection != a.connection_id() {
            return Err(DENIED);
        }
        a.check()?;
        let c = &prepared.command;
        let hold = prepared.hold;
        let (owner, space, id) = (&self.owner, &c.space_id, &c.task_id);
        // A verified first attempt blocked at BEGIN cannot have committed.
        *can_reject = prepared.prior().is_none();
        let tx = rusqlite::Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)
            .map_err(db_error)?;
        *can_reject = false;
        if let Some(receipt) = self.prior_dispatch(
            &tx,
            space,
            hold,
            &c.operation_id,
            &prepared.fingerprint,
            Some(c),
        )? {
            a.check()?;
            return Ok(receipt);
        }
        // This writer now owns the transaction and has ruled out a prior receipt.
        *can_reject = true;
        prepared.fresh()?;
        let row = self.dispatch_row(&tx, space, id)?;
        let gate = read(&tx, owner, space, id)?.ok_or(DENIED)?;
        c.matches(&row, &gate, hold)?;
        if prepared.restricted != (row["state"] == "needs_review")
            || prepared.title != console::label(&row, id, owner, space)?
        {
            return Err(STALE);
        }
        self.eligible(&tx, space, id, &row, &gate)?;
        let key = run_key(a, owner, c, &row, &gate)?;
        let next = self.write_decision(&tx, hold, c, &prepared.fingerprint, prepared.restricted)?;
        // A worker reservation also needs the write transaction. The pool
        // lock is released before entering this last, bounded control section.
        a.gate(
            &key,
            prepared.control_epoch,
            next as u64,
            prepared.restricted,
            || {
                prepared.fresh()?;
                consume()?;
                *can_reject = false;
                tx.commit().map_err(db_error)
            },
        )?;
        events::notify();
        Ok(
            json!({"task_id":id,"decided":next,"held":hold,"gate_revision":next,"state":row["state"]}),
        )
    }
}
