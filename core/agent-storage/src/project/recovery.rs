use super::*;

/// A minimal, local-only task card. Never used as an authorization input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Projection {
    pub key: TaskKey,
    pub acceptance_revision: u64,
    pub revision: u64,
    pub state: String,
}

impl Projection {
    /// Ignore a retry. A gap, wrong task or conflicting duplicate requires a
    /// fresh Ledger::projection instead of guessing an intermediate state.
    pub fn apply(&mut self, next: &Projection) -> Result<()> {
        if next.key != self.key || next.acceptance_revision != self.acceptance_revision {
            return Err(Error::Denied);
        }
        if next.revision < self.revision || self == next {
            return Ok(());
        }
        if self.revision.checked_add(1) != Some(next.revision) {
            return Err(Error::Stale);
        }
        self.clone_from(next);
        Ok(())
    }
}

fn current(conn: &Connection, c: &Context) -> Result<Projection> {
    c.validate()?;
    let k = &c.key;
    conn.query_row(
        "SELECT t.revision,t.state FROM tasks t JOIN sessions s USING(owner_id,space_id,session_id)
         JOIN spaces w USING(owner_id,space_id)
         WHERE t.owner_id=?1 AND t.space_id=?2 AND t.task_id=?3 AND t.session_id=?4
         AND json_extract(t.grant_json,'$.project_actor')=?5 AND t.acceptance_revision=?6
         AND json_extract(t.grant_json,'$.project_epoch')=?7 AND s.policy_revision=?8
         AND w.policy_revision=?8 AND w.deleted_at_ms IS NULL AND s.state='open'",
        params![
            k.owner_id,
            k.space_id,
            k.task_id,
            c.session_id,
            c.actor_id,
            c.acceptance_revision,
            c.execution_epoch,
            c.policy_revision
        ],
        |r| {
            Ok(Projection {
                key: k.clone(),
                acceptance_revision: c.acceptance_revision,
                revision: r.get(0)?,
                state: r.get(1)?,
            })
        },
    )
    .optional()
    .map_err(db)?
    .ok_or(Error::Denied)
}

fn pending(conn: &Connection, c: &Context) -> Result<Vec<Projection>> {
    let k = &c.key;
    let mut stmt=conn.prepare(
        "SELECT json_extract(payload_json,'$.revision'),json_extract(payload_json,'$.state')
         FROM event_outbox WHERE owner_id=? AND space_id=? AND destination='local' AND audience='project'
         AND state='pending' AND json_extract(payload_json,'$.task_id')=?
         AND json_extract(payload_json,'$.acceptance_revision')=? ORDER BY 1").map_err(db)?;
    let rows = stmt
        .query_map(
            params![k.owner_id, k.space_id, k.task_id, c.acceptance_revision],
            |r| {
                Ok(Projection {
                    key: k.clone(),
                    acceptance_revision: c.acceptance_revision,
                    revision: r.get(0)?,
                    state: r.get(1)?,
                })
            },
        )
        .map_err(db)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db)
}

impl Ledger {
    pub fn projection(&self, c: &Context) -> Result<Projection> {
        current(&self.conn, c)
    }

    pub fn pending(&mut self, c: &Context) -> Result<Vec<Projection>> {
        let tx = self.conn.transaction().map_err(db)?;
        current(&tx, c)?;
        pending(&tx, c)
    }

    /// Acknowledges exactly the oldest unprojected task event. An old ack
    /// never settles, recharges, or authorizes a step.
    pub fn acknowledge(&mut self, c: &Context, revision: u64, now: i64) -> Result<()> {
        let tx = self.write()?;
        let latest = current(&tx, c)?;
        if now < 0 || revision > latest.revision {
            return Err(Error::Invalid);
        }
        let k = &c.key;
        let id = digest(&("project", k, c.acceptance_revision, revision));
        let state: Option<String> = tx
            .query_row(
                "SELECT state FROM event_outbox WHERE owner_id=? AND space_id=? AND event_id=?
             AND destination='local' AND audience='project'",
                params![k.owner_id, k.space_id, id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        if state.as_deref() == Some("acked") {
            return Ok(());
        }
        if pending(&tx, c)?.first().map(|p| p.revision) != Some(revision) {
            return Err(Error::Stale);
        }
        one(tx.execute(
            "UPDATE event_outbox SET state='acked',acknowledged_at_ms=? WHERE owner_id=? AND space_id=? AND event_id=?
             AND destination='local' AND audience='project' AND state='pending'",
            params![now,k.owner_id,k.space_id,id]).map_err(db)?)?;
        tx.commit().map_err(db)
    }

    /// Recovery-only. The supervisor has proven cleanup against the original
    /// intent. This may release held time but can never publish a success.
    pub fn reconcile(
        &mut self,
        original: &Context,
        execution: &str,
        intent: &str,
        receipt: &str,
        used_ms: u64,
        now: i64,
    ) -> Result<()> {
        let tx = self.write()?;
        let p = by_execution(&tx, original, execution)?;
        let snap = read(&tx, original, execution)?;
        if p.state == "active"
            || snap.intent_digest.as_deref() != Some(intent)
            || !hash(receipt)
            || now < 0
        {
            return Err(Error::Denied);
        }
        if snap.state == "interrupted"
            && snap.receipt_digest.as_deref() == Some(receipt)
            && snap.used_ms == used_ms
        {
            return Ok(());
        }
        if snap.state != "needs_review" || used_ms > snap.reserved_ms {
            return Err(Error::Stale);
        }
        let k = &original.key;
        let claim = Claim {
            execution_id: execution.into(),
            intent_digest: intent.into(),
            seal: digest(&(execution, intent, &original.binding_digest)),
        };
        event(&tx, original, &claim, 0, "receipt", receipt, used_ms, now)?;
        one(tx.execute(
            "UPDATE tool_journal SET review_json=?,result_hash=?,result_ref=?,state='interrupted'
             WHERE execution_id=? AND state='needs_review'",
            params![json!({"intent":intent,"cleanup":receipt}).to_string(),receipt,receipt,execution]).map_err(db)?)?;
        let (state, outcome) = if p.state == "cancelled" {
            ("cancelled", "cancelled")
        } else {
            ("blocked", "pending")
        };
        one(tx.execute(
            "UPDATE tasks SET revision=revision+1,state=?,outcome=? WHERE owner_id=? AND space_id=? AND task_id=?
             AND state='needs_review' AND revision=? AND acceptance_revision=? AND session_id=?",
            params![state,outcome,k.owner_id,k.space_id,k.task_id,snap.task_revision,original.acceptance_revision,original.session_id]).map_err(db)?)?;
        record(
            &tx,
            original,
            Some(execution),
            "reconciled",
            snap.task_revision + 1,
            now,
        )?;
        tx.commit().map_err(db)
    }

    /// A downgrade barrier only. Preserve every ledger row and user_version,
    /// so an older binary still refuses to run this database.
    pub fn prepare_downgrade(&mut self, c: &Context) -> Result<()> {
        let tx = self.write()?;
        current(&tx, c)?;
        let blocked:bool=tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM project_plans WHERE state='active') OR
             EXISTS(SELECT 1 FROM project_status WHERE state IN ('planned','pending_approval','dispatched','needs_review')) OR
             EXISTS(SELECT 1 FROM event_outbox WHERE destination='local' AND audience='project' AND state<>'acked')",
            [],|r|r.get(0)).map_err(db)?;
        if blocked {
            return Err(Error::NeedsReview);
        }
        one(tx
            .execute(
                "UPDATE tasks SET grant_json=json_set(grant_json,'$.project_sealed',1)
             WHERE owner_id=? AND space_id=? AND task_id=?",
                params![c.key.owner_id, c.key.space_id, c.key.task_id],
            )
            .map_err(db)?)?;
        tx.commit().map_err(db)
    }
}
