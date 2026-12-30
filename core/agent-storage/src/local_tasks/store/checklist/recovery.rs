//! Recovery projections and explicit foreground takeover of an existing
//! local-only checklist. A receipt never confers permission to advance.
use super::*;
use crate::local_tasks::authority::{RunKey, RELEASED};

#[cfg(test)]
mod tests;

#[derive(serde::Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Takeover {
    pub space: String,
    pub id: String,
    pub run_ref: String,
    pub expected_task_revision: i64,
    pub expected_gate_revision: i64,
    pub expected_control_epoch: u64,
    pub op_key: String,
    pub request_digest: String,
}

fn operation(a: &ExecutionAuthority, owner: &str, space: &str, op_key: &str) -> String {
    operation_key(
        a,
        owner,
        space,
        op_key,
        "task.takeover",
        "r1-takeover-key-v1",
    )
}

impl Takeover {
    fn fingerprint(&self, a: &ExecutionAuthority, owner: &str) -> Result<String> {
        if !valid_id(&self.space)
            || !valid_id(&self.id)
            || !valid_id(&self.op_key)
            || !hex(&self.run_ref, 64)
            || self.expected_gate_revision < 1
            || self.expected_task_revision < 1
        {
            return Err(INVALID);
        }
        let mut h = identity::Fields::scoped(
            "r1-takeover-v1",
            a,
            owner,
            &self.space,
            &self.op_key,
            "task.takeover",
        );
        h.text(&self.run_ref);
        h.number(self.expected_task_revision as u64);
        h.number(self.expected_gate_revision as u64);
        h.number(self.expected_control_epoch);
        Ok(h.end())
    }

    /// Verify the caller's stable request, not the current execution state.
    /// This is safe to perform before the first read-only receipt lookup.
    pub fn verify(&self, a: &ExecutionAuthority, owner: &str) -> Result<()> {
        let run = digest(&(owner, &self.space, &self.id, "local", 1i64));
        let stable = a.key(
            owner,
            &self.space,
            &self.id,
            &self.id,
            &dispatch::task_run_key(1, &run),
        );
        if self.run_ref != stable.run_ref || self.request_digest != self.fingerprint(a, owner)? {
            return Err(CONFLICT);
        }
        a.inspect(&stable)?;
        Ok(())
    }

    fn check(&self, s: &Store, db: &Connection, a: &ExecutionAuthority) -> Result<Snapshot> {
        self.verify(a, &s.owner)?;
        let snapshot = snapshot(s, db, a, &self.space, &self.id, Some(&self.op_key))?;
        let row = &snapshot.row;
        if row["recovery_state"] != "awaiting_takeover"
            || row["run_ref"] != self.run_ref
            || row["task_revision"] != self.expected_task_revision
            || row["gate_revision"] != self.expected_gate_revision
            || row["control_epoch"] != self.expected_control_epoch
            || row["request_digest"] != self.request_digest
        {
            return Err(STALE);
        }
        Ok(snapshot)
    }
}

pub(super) fn takeover_receipt(
    db: &Connection,
    a: &ExecutionAuthority,
    owner: &str,
    space: &str,
    op_key: &str,
    request_digest: &str,
) -> Result<Value> {
    let key = operation(a, owner, space, op_key);
    let prior = db
        .query_row(
            "SELECT space_id,task_id,kind,fingerprint,revision FROM task_operations
         WHERE owner_id=? AND operation_key=?",
            [owner, &key],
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
    let Some((project, id, kind, hash, revision)) = prior else {
        return Ok(Value::Null);
    };
    if project != space {
        return Err(DENIED);
    }
    let sid:String=db.query_row(
        "SELECT t.session_id FROM tasks t JOIN visible_sessions h USING(owner_id,space_id,session_id)
         WHERE t.owner_id=? AND t.space_id=? AND t.task_id=? AND h.archived=0",
        [owner,space,&id],|r|r.get(0)).optional().map_err(db_error)?.ok_or(DENIED)?;
    outcomes::readable(db, owner, space, &id)?;
    a.check()?;
    if kind != "takeover" || hash != request_digest || revision < 1 {
        return Err(CONFLICT);
    }
    Ok(
        json!({"task_id":id,"space_id":space,"session_id":sid,"state":"taken_over",
        "revision":revision,"request_digest":hash}),
    )
}

struct Snapshot {
    row: Value,
    key: RunKey,
    policy: u64,
}

fn snapshot(
    s: &Store,
    db: &Connection,
    a: &ExecutionAuthority,
    space: &str,
    id: &str,
    op_key: Option<&str>,
) -> Result<Snapshot> {
    let owner = &s.owner;
    let (d, run, criterion) = reader::visible(db, owner, space, id)?;
    let key = lifecycle::local_key(a, owner, &d, 1, &run);
    let (epoch, active) = a.inspect(&key)?;
    let (gate, held, raw): (i64, bool, String) = db
        .query_row(
            "SELECT g.gate_revision,g.held,t.state FROM dispatch_gates g
        JOIN task_writers w USING(owner_id,space_id,task_id)
        JOIN tasks t USING(owner_id,space_id,task_id)
        WHERE g.owner_id=? AND g.space_id=? AND g.task_id=? AND g.run_id=? AND g.kind='local'
          AND w.writer='core' AND w.generation=g.writer_generation",
            [owner, space, id, &run],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(db_error)?
        .ok_or(DENIED)?;
    let mut details = lifecycle::status(db, owner, space, id)?;
    outcomes::annotate(db, owner, space, id, &mut details)?;
    let revision = details["revision"].as_i64().ok_or(DENIED)?;
    let mut q=db.prepare("SELECT ordinal,unit,state FROM task_units WHERE execution_id=? ORDER BY ordinal LIMIT 129")
        .map_err(db_error)?;
    let steps = q
        .query_map([&run], |r| {
            Ok(
                json!({"ordinal":r.get::<_,i64>(0)?,"unit":r.get::<_,String>(1)?,
        "state":r.get::<_,String>(2)?}),
            )
        })
        .map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_error)?;
    if steps.len() > 128 || steps.iter().any(|step| step["unit"] != "checklist") {
        return Err(DENIED);
    }
    let queued = raw == "queued";
    // A foreground lease can outlive a panicked worker. Only the observed
    // worker may explain an otherwise unresolved outer journal dispatch.
    let live = s.workers.occupied(&run);
    if live && raw == "running" {
        workers::Pool::project_at(db, owner, &mut details, std::slice::from_ref(&run));
    }
    let busy = live || queued && active;
    let (state, reason, actions) = if details["invalidated"] == true || details["withdrawn"] == true
    {
        ("needs_review", "evidence_unavailable", json!([]))
    } else if details["state"] == "completed" {
        if details["outcome"] == "pending" {
            ("candidate", "awaiting_review", json!(["artifact.get"]))
        } else {
            ("decided", "reviewed", json!(["artifact.get"]))
        }
    } else if details["paused"] == 1 || details["state"] == "waiting_approval" {
        ("approval_required", "approval_invalid", json!([]))
    } else if !(queued || raw == "running") || details["outcome"] != "pending" {
        ("needs_review", "check_original", json!([]))
    } else if !queued && (live || active) && (!live || details["state"] != "running") {
        ("needs_review", "unproven_dispatch", json!([]))
    } else if busy && !held {
        ("in_flight", "execution_active", json!([]))
    } else if busy {
        ("paused", "dispatch_held", json!([]))
    } else {
        match s.r1_untouched(db, space, id, &run, queued) {
            Ok(()) if held && queued => ("paused", "desktop_required", json!([])),
            Ok(()) if held => ("paused", "dispatch_held", json!(["dispatch.release"])),
            Ok(()) => (
                "awaiting_takeover",
                "foreground_released",
                json!(["task.takeover"]),
            ),
            Err(UNAVAILABLE) => return Err(UNAVAILABLE),
            Err(REQUIRED) => ("approval_required", "dependencies_changed", json!([])),
            Err(_) if queued => ("approval_required", "approval_invalid", json!([])),
            Err(_) => ("needs_review", "unproven_dispatch", json!([])),
        }
    };
    let artifact = matches!(state, "candidate" | "decided");
    let mut row = json!({"task_id":id,"session_id":d.session,"run_ref":key.run_ref,
        "policy_revision":d.policy.unwrap_or(1),
        "task_revision":revision,"gate_revision":gate,"control_epoch":epoch,
        "recovery_state":state,"reason_code":reason,"allowed_actions":actions,
        "title":sessions::brief(&d.goal,48),"goal":d.goal,"criterion":criterion,"attempt":1,
        "state":details["state"],"outcome":details["outcome"],"steps":steps,
        "version":artifact.then_some(1),"hash":artifact.then_some(&details["hash"])});
    if let Some(op) = op_key {
        if !valid_id(op) {
            return Err(INVALID);
        }
        if state == "awaiting_takeover" {
            let input = Takeover {
                space: space.into(),
                id: id.into(),
                run_ref: key.run_ref.clone(),
                expected_task_revision: revision,
                expected_gate_revision: gate,
                expected_control_epoch: epoch,
                op_key: op.into(),
                request_digest: String::new(),
            };
            row["request_digest"] = json!(input.fingerprint(a, owner)?);
        }
    }
    Ok(Snapshot {
        row,
        key,
        policy: d.policy.unwrap_or(1) as u64,
    })
}

// These extra fields stay in the host for the frozen Lite disclosure, not
// in the ordinary task.get reply or the client's receipt lookup record.
fn review_context(
    s: &Store,
    db: &Connection,
    space: &str,
    id: &str,
    mut row: Value,
) -> Result<Value> {
    let (d, run, _) = reader::visible(db, &s.owner, space, id)?;
    let route = context::pinned(s.executors, db, &s.owner, &d, &run)?;
    let hash:String=db.query_row(
        "SELECT json_extract(rules,'$.r1_context_digest') FROM execution_routes WHERE execution_id=?",
        [&run],|r|r.get(0)).map_err(db_error)?;
    row["required"] = route["required"].clone();
    row["turn"] = route["turn"].clone();
    row["context_digest"] = json!(hash);
    Ok(row)
}

fn release_result(mut row: Value, digest: &str) -> Value {
    if !row.is_null() {
        // 'decided' is the historical gate revision. 'held' and
        // 'gate_revision' may describe a later decision on the same task.
        row["decision"] = json!("release");
        row["request_digest"] = json!(digest);
    }
    row
}

impl reader::Reader {
    pub fn task_get(&self, space: &str, id: &str, takeover_op_key: Option<&str>) -> Result<Value> {
        let read = || {
            self.recovery_read(space, id, |s, db, a| {
                snapshot(s, db, a, space, id, takeover_op_key).map(|x| x.row)
            })
        };
        let row = read()?;
        // A worker can commit its receipt and exit between opening the WAL
        // snapshot and sampling occupancy. Recheck once in a fresh snapshot;
        // no dispatch or lease is ever created by either read. A genuinely
        // unresolved dispatch still requires review.
        if row["reason_code"] == "unproven_dispatch" {
            read()
        } else {
            Ok(row)
        }
    }

    pub fn takeover_preview(&self, input: &Takeover) -> Result<Value> {
        self.recovery_read(&input.space, &input.id, |s, db, a| {
            review_context(s, db, &input.space, &input.id, input.check(s, db, a)?.row)
        })
    }

    pub fn inspect_release(&self, space: &str, id: &str, op_key: &str) -> Result<Value> {
        self.recovery_read(space, id, |s, db, a| {
            let mut row = snapshot(s, db, a, space, id, None)?.row;
            let offer = s.restricted_offer(db, space, id, op_key)?;
            if row["control_epoch"] != offer.control_epoch()
                || row["recovery_state"] != "paused"
                || row["allowed_actions"] != json!(["dispatch.release"])
            {
                return Err(STALE);
            }
            row["request_digest"] = json!(offer.fingerprint());
            row["title"] = json!(offer.title());
            review_context(s, db, space, id, row)
        })
    }

    pub fn release_receipt(&self, space: &str, op_key: &str, digest: &str) -> Result<Value> {
        self.read(space, |s, db, _| {
            s.restricted_receipt(db, space, op_key, digest)
                .map(|row| release_result(row, digest))
        })
    }
}

impl Store {
    pub fn release_checklist(
        &self,
        space: &str,
        id: &str,
        op_key: &str,
        digest: &str,
        control_epoch: u64,
        consume: impl FnOnce() -> Result<()>,
    ) -> Result<Value> {
        let _resources = gateway::prefetch(&self.db, &self.owner, space)?;
        let offer = {
            let tx = self.db.unchecked_transaction().map_err(db_error)?;
            let prior = self.restricted_receipt(&tx, space, op_key, digest)?;
            if !prior.is_null() {
                if prior["task_id"] != id {
                    return Err(CONFLICT);
                }
                return Ok(release_result(prior, digest));
            }
            let offer = self.restricted_offer(&tx, space, id, op_key)?;
            if offer.fingerprint() != digest || offer.control_epoch() != control_epoch {
                return Err(STALE);
            }
            offer
        };
        // Re-enter the shared C2 writer with a fresh IMMEDIATE transaction,
        // validating unclaimed work and the exact gate again before consume.
        self.commit_restricted(offer, consume)
            .map(|row| release_result(row, digest))
    }

    /// All window and pipe work precedes this call. consume only validates
    /// and consumes a single bound in-memory presentation under the CAS.
    pub fn checklist_takeover(
        &mut self,
        input: &Takeover,
        consume: impl FnOnce() -> Result<()>,
    ) -> Result<(Value, Option<Lease>)> {
        let a = self.authority.as_ref().ok_or(DENIED)?;
        let owner = &self.owner;
        let space = &input.space;
        input.verify(a, owner)?;
        let _resources = gateway::prefetch(&self.db, owner, space)?;
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)
            .map_err(db_error)?;
        transition::authorize(&tx, owner, space)?;
        let prior = takeover_receipt(&tx, a, owner, space, &input.op_key, &input.request_digest)?;
        if !prior.is_null() {
            if prior["task_id"] != input.id {
                return Err(CONFLICT);
            }
            return Ok((prior, None));
        }
        let snap = input.check(self, &tx, a)?;
        let key = operation(a, owner, space, &input.op_key);
        lifecycle::op(
            &tx,
            owner,
            space,
            &input.id,
            &key,
            "takeover",
            &input.request_digest,
        )?;
        let receipt = takeover_receipt(&tx, a, owner, space, &input.op_key, &input.request_digest)?;
        let lease = a.takeover(
            &snap.key,
            input.expected_control_epoch,
            snap.policy,
            input.expected_gate_revision as u64,
            || {
                consume()?;
                tx.commit().map_err(db_error)
            },
        )?;
        events::notify();
        Ok((receipt, Some(lease)))
    }

    /// Called once, only for a freshly issued foreground lease. Dispatch
    /// and step claim are separate CAS boundaries. No re-debit on takeover.
    pub fn checklist_advance(&mut self, space: &str, id: &str, lease: &Lease) -> Result<()> {
        let a = self.authority.as_ref().ok_or(DENIED)?;
        let owner = &self.owner;
        let worker = self.workers.reserve(&self.db)?;
        let _resources = gateway::prefetch(&self.db, owner, space)?;
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let (d, run, _) = reader::visible(&tx, owner, space, id)?;
        let key = lifecycle::local_key(a, owner, &d, 1, &run);
        let current = a.lease(&key).ok_or(RELEASED)?;
        if current.run_ref != lease.run_ref
            || current.control_epoch != lease.control_epoch
            || current.renewal_proof != lease.renewal_proof
        {
            return Err(RELEASED);
        }
        let permit = workers::Permit::new(a.clone(), key)?;
        let queued: bool = tx
            .query_row(
                "SELECT state='queued' FROM tasks WHERE owner_id=? AND space_id=? AND task_id=?",
                [owner, space, id],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        dispatch::ready(&tx, &run)?;
        self.r1_untouched(&tx, space, id, &run, queued)?;
        let _reservation = self.workers.reserve_run(&run)?;
        if queued {
            lifecycle::begin(self.executors, &tx, owner, &d, &run, 1)?;
            let hash = digest(&("r1-first-dispatch", owner, space, id, &run));
            lifecycle::op(&tx, owner, space, id, &hash[..32], "advance", &hash)?;
        }
        permit.commit(&run, tx)?;
        let result = self.workers.launch(
            self.executors,
            worker,
            owner.clone(),
            d,
            run,
            1,
            Some(permit),
        );
        events::notify();
        result
    }

    pub fn checklist_drain(&mut self) -> Result<()> {
        self.workers.join()
    }
    pub fn checklist_transfer_ready(&self) -> Result<bool> {
        if self.active.is_some() || !self.workers.live_keys().is_empty() {
            return Ok(false);
        }
        self.db.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM tool_journal j
             WHERE j.owner_id=? AND (j.state IN ('dispatched','suspended','needs_review','partial')
               OR (j.parent_execution_id IS NOT NULL AND j.state IN ('planned','pending_approval'))))",
            [&self.owner], |r|r.get(0)).map_err(db_error)
    }
}
