//! Independent R1 checklist. A preview lives only on the admitting connection.
//! All durable state uses the original task_space_v1 ledger and transaction.
use super::*;
use crate::local_tasks::authority::{nonce, ExecutionAuthority, Lease};
use agent_proto::local_tasks::hex;
use rusqlite::Transaction;
use std::time::{Duration, Instant};

mod dependencies;
pub mod history;
mod identity;
pub mod reader;
pub mod recovery;
#[cfg(test)]
pub(in crate::local_tasks::store) mod tests;

pub(in crate::local_tasks::store) use dependencies::{dependencies, original, revalidate};
use dependencies::{projection, Projection};
use identity::SessionBinding;
pub use identity::{operation_key, request_digest, submission_key};
const REQUIRED: &str = "required_context_unavailable";

pub struct Prepared {
    connection: String,
    instance: String,
    registration: String,
    op_key: String,
    intent: String,
    binding: SessionBinding,
    generation: i64,
    summary: Value,
    digest: String,
    draft: Draft,
    challenge: String,
    criterion: String,
    required: String,
    turn: Option<Value>,
    until: Instant,
}

impl Prepared {
    pub fn preview(&self) -> Value {
        json!({"intent_summary":self.summary,"request_digest":self.digest,"goal":self.draft.goal,
            "criterion":self.criterion,"required":self.required,"turn":self.turn})
    }
    pub fn summary(&self) -> &Value {
        &self.summary
    }
    pub fn task_id(&self) -> &str {
        &self.draft.id
    }
    pub fn session_id(&self) -> &str {
        &self.draft.session
    }
    pub fn request_digest(&self) -> &str {
        &self.digest
    }
    fn valid_for(&self, a: &ExecutionAuthority) -> bool {
        self.connection == a.connection_id()
            && self.registration == a.registration()
            && self.instance == a.instance_epoch()
            && Instant::now() < self.until
    }
}

fn receipt(space: &str, id: &str, session: &str, revision: i64, hash: &str) -> Value {
    json!({"task_id":id,"space_id":space,"session_id":session,"state":"accepted",
        "revision":revision,"request_digest":hash})
}

/// Shared by the WAL reader before admission and the IMMEDIATE transaction.
/// A ledger error is never an empty result. Only the original accepted identity
/// is returned, even if execution or the conversation has since moved on.
pub fn submission_receipt(
    db: &Connection,
    a: &ExecutionAuthority,
    owner: &str,
    space: &str,
    op_key: &str,
    request_digest: &str,
) -> Result<Value> {
    if !valid_id(owner) || !valid_id(space) || !valid_id(op_key) || !hex(request_digest, 64) {
        return Err(INVALID);
    }
    let id = submission_key(a, owner, space, op_key);
    a.inspect(&a.key(owner, space, &id, &id, ""))?;
    transition::authorize(db, owner, space)?;
    let record = db
        .query_row(
            "SELECT space_id,task_id,kind,fingerprint,revision FROM task_operations
         WHERE owner_id=? AND operation_key=?",
            [owner, &id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            },
        )
        .optional()
        .map_err(db_error)?;
    let Some((project, task, kind, saved, revision)) = record else {
        a.check()?;
        return Ok(Value::Null);
    };
    if project != space {
        return Err(DENIED);
    }
    let sid:String=db.query_row(
        "SELECT t.session_id FROM tasks t JOIN visible_sessions s USING(owner_id,space_id,session_id)
         WHERE t.owner_id=? AND t.space_id=? AND t.task_id=? AND s.archived=0",
        [owner,space,&task],|r|r.get(0)).optional().map_err(db_error)?.ok_or(DENIED)?;
    outcomes::readable(db, owner, space, &task)?;
    a.check()?;
    if id != task || kind != "r1.submit.v1" || saved != request_digest || revision != 1 {
        return Err(CONFLICT);
    }
    Ok(receipt(space, &id, &sid, revision, &saved))
}

fn bind_session(
    db: &Connection,
    owner: &str,
    space: &str,
    sid: &str,
    new: bool,
) -> Result<(SessionBinding, i64)> {
    if !valid_id(sid) {
        return Err(INVALID);
    }
    if new {
        let occupied: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sessions WHERE owner_id=? AND session_id=?)",
                [owner, sid],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        if occupied {
            return Err(STALE);
        }
        return Ok((SessionBinding::new(space, sid, "new", (0, 0))?, 0));
    }
    let (generation, raw) = sessions::head(db, owner, space, sid)?;
    sessions::check_labels(db, owner, space, sid)?;
    let tail = sessions::latest(db, owner, space, sid)?;
    // Do not overwrite a desktop draft, selected files or an explicit model.
    if record::parse(&raw)? != json!({"goal":"","kind":"","model":"auto","sources":[]}) {
        return Err(REQUIRED);
    }
    Ok((
        SessionBinding::new(space, sid, "existing", tail)?,
        generation,
    ))
}

struct Preview {
    draft: Draft,
    prompt: String,
    context: Projection,
    binding_hash: String,
    challenge: String,
}

fn stage(
    executors: Executors,
    tx: &Transaction<'_>,
    owner: &str,
    binding: &SessionBinding,
    generation: i64,
    id: &str,
    goal: &str,
) -> Result<Preview> {
    let space = &binding.space_id;
    let sid = &binding.session_id;
    let policy = context::profile(tx, owner, space).map_err(|_| REQUIRED)?.0;
    let revision = tx
        .query_row(
            "SELECT revision FROM local_spaces WHERE owner_id=? AND space_id=?",
            [owner, space],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    let written = Store::write_session_in(
        tx,
        owner,
        SessionWrite::checklist(space, sid, generation, goal),
    )?;
    let d = Draft {
        space: space.clone(),
        id: id.into(),
        session: sid.clone(),
        generation: Some(written),
        revision,
        policy: Some(policy),
        goal: goal.into(),
        mode: "work".into(),
        action: "checklist".into(),
        sources: vec![],
        bindings: vec![],
        knowledge: vec![],
        executor: Some("tool".into()),
        delivery: None,
    };
    let prompt = criterion(&d)?;
    record::authorize(tx, owner, &d, None)?;
    sessions::pending(tx, owner, &d)?;
    outcomes::validate(tx, owner, &d)?;
    let context = projection(executors, tx, owner, &d)?;
    let binding_hash = record::preview_digest(owner, &d, &prompt, None);
    let challenge = context::challenge(
        executors,
        &d,
        projections::binding(tx, owner, &d, &binding_hash)?,
        context.turn.clone(),
    )?;
    Ok(Preview {
        draft: d,
        prompt,
        context,
        binding_hash,
        challenge,
    })
}

// The preview closure gets no commit capability. Explicit rollback checks both
// success and error paths. Transaction::drop also rolls back during unwinding.
fn staged_preview(
    db: &mut Connection,
    f: impl FnOnce(&Transaction<'_>) -> Result<Prepared>,
) -> Result<Prepared> {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let staged = f(&tx);
    tx.rollback().map_err(db_error)?;
    staged
}

impl Store {
    /// Called directly, never via Service::handle's successful-command notifier.
    pub fn prepare_checklist(
        &mut self,
        a: &ExecutionAuthority,
        space: &str,
        session: Option<&str>,
        goal: &str,
        op_key: &str,
        intent_id: &str,
    ) -> Result<Prepared> {
        if !valid_id(space)
            || !valid_id(op_key)
            || !valid_id(intent_id)
            || goal.chars().count() > 500
        {
            return Err(INVALID);
        }
        let until = Instant::now() + Duration::from_secs(120);
        let owner = &self.owner;
        let id = submission_key(a, owner, space, op_key);
        a.inspect(&a.key(owner, space, &id, &id, ""))?;
        let sid = match session {
            Some(s) => s.to_owned(),
            None => nonce()?[..32].to_owned(),
        };
        let _resources = gateway::prefetch(&self.db, owner, space)?;
        let staged = staged_preview(&mut self.db, |tx| {
            transition::enabled(tx, owner, space)?;
            let (binding, generation) = bind_session(tx, owner, space, &sid, session.is_none())?;
            let v = stage(self.executors, tx, owner, &binding, generation, &id, goal)?;
            let summary = identity::summary(intent_id, &binding, &v.draft, &v.prompt, &v.context);
            let digest = request_digest(a, owner, space, op_key, &summary)?;
            Ok(Prepared {
                connection: a.connection_id().into(),
                instance: a.instance_epoch().into(),
                registration: a.registration().into(),
                op_key: op_key.into(),
                intent: intent_id.into(),
                binding,
                generation,
                summary,
                digest,
                draft: v.draft,
                challenge: v.challenge,
                criterion: v.prompt,
                required: v.context.required,
                turn: v.context.turn,
                until,
            })
        });
        a.check()?;
        staged
    }

    /// The caller owns the single-use challenge. consume only validates and
    /// consumes its in-memory seal: it cannot wait on a window, pipe or storage.
    pub fn submit_checklist(
        &mut self,
        a: &ExecutionAuthority,
        p: &Prepared,
        consume: impl FnOnce() -> Result<()>,
    ) -> Result<(Value, Option<Lease>)> {
        let owner = &self.owner;
        let space = &p.binding.space_id;
        let id = submission_key(a, owner, space, &p.op_key);
        let digest = request_digest(a, owner, space, &p.op_key, &p.summary)?;
        if digest != p.digest || id != p.draft.id {
            return Err(CONFLICT);
        }
        let _resources = gateway::prefetch(&self.db, owner, space)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let prior = submission_receipt(&tx, a, owner, space, &p.op_key, &digest)?;
        if !prior.is_null() {
            return Ok((prior, None));
        }
        if !p.valid_for(a) {
            return Err(STALE);
        }
        transition::enabled(&tx, owner, space)?;
        let (binding, generation) =
            bind_session(&tx, owner, space, p.session_id(), p.binding.mode == "new")?;
        if binding != p.binding || generation != p.generation {
            return Err(STALE);
        }
        let v = stage(
            self.executors,
            &tx,
            owner,
            &binding,
            generation,
            &id,
            &p.draft.goal,
        )?;
        let d = &v.draft;
        let summary = identity::summary(&p.intent, &binding, d, &v.prompt, &v.context);
        if summary != p.summary
            || request_digest(a, owner, space, &p.op_key, &summary)? != digest
            || v.challenge != p.challenge
            || v.prompt != p.criterion
            || v.context.required != p.required
            || v.context.turn != p.turn
        {
            return Err(STALE);
        }
        record::prepare(&tx, owner, d, &v.prompt, &v.binding_hash, None)?;
        outcomes::bind(&tx, owner, d)?;
        projections::consume(&tx, owner, d)?;
        lifecycle::queue_r1(
            self.executors,
            &tx,
            owner,
            d,
            &v.prompt,
            &v.binding_hash,
            &digest,
        )?;
        let (run,gate):(String,u64)=tx.query_row(
            "SELECT run_id,gate_revision FROM dispatch_gates WHERE owner_id=? AND space_id=? AND task_id=?
             AND kind='local' AND held=0 AND gate_revision=1",[owner,space,&id],|r|Ok((r.get(0)?,r.get(1)?)))
            .map_err(db_error)?;
        revalidate(self.executors, &tx, owner, d, &run)?;
        let key = lifecycle::local_key(a, owner, d, 1, &run);
        let lease = a.acquire(&key, v.context.policy as u64, gate, None, || {
            if !p.valid_for(a) {
                return Err(STALE);
            }
            consume()?;
            tx.commit().map_err(db_error)
        })?;
        events::notify();
        Ok((receipt(space, &id, p.session_id(), 1, &digest), Some(lease)))
    }
}
