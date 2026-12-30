//! Each reservation is a one-way barrier. Never infer a commit from equal
//! contents, or use a newer epoch to finish an older grant.
use super::*;
use registry::Change;

#[derive(Debug, PartialEq)]
pub(super) struct Order {
    epoch: i64,
    seq: i64,
    pub operation: String,
    previous: String,
    result: String,
    hash: String,
    action: String,
}
impl Order {
    fn receipt(&self) -> Value {
        json!([
            self.seq,
            self.operation,
            self.hash,
            self.previous,
            self.result
        ])
    }
}
fn tx(db: &Connection) -> Result<Transaction<'_>> {
    Transaction::new_unchecked(db, TransactionBehavior::Immediate).map_err(db_error)
}

impl Gateway<'_> {
    pub(super) fn pending(&self) -> Result<Vec<Order>> {
        let mut stmt = self
            .tasks
            .prepare(
                "SELECT epoch,seq,operation,previous,result,request_digest,action
            FROM directory_pending WHERE owner_id=? AND space_id=? ORDER BY epoch",
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map([self.owner, self.space], |r| {
                Ok(Order {
                    epoch: r.get(0)?,
                    seq: r.get(1)?,
                    operation: r.get(2)?,
                    previous: r.get(3)?,
                    result: r.get(4)?,
                    hash: r.get(5)?,
                    action: r.get(6)?,
                })
            })
            .map_err(db_error)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_error)
    }
    pub(super) fn replay(&self, dir: &Connection, op: &str, v: &Value) -> Result<bool> {
        let saved = self
            .tasks
            .query_row(
                "SELECT CASE WHEN a.fence_epoch=o.epoch THEN a.state ELSE 'blocked' END
            FROM directory_order o LEFT JOIN directory_ack a USING(owner_id,space_id,epoch)
            WHERE o.owner_id=? AND o.space_id=? AND o.operation=?",
                [self.owner, self.space, op],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(db_error)?;
        let Some(status) = saved else {
            return Ok(false);
        };
        ensure(status == "applied" && self.pending()?.is_empty())?;
        self.observe(dir, None)?;
        let stored = dir
            .query_row(
                "SELECT digest FROM decisions WHERE scope=? AND kind='directory' AND key=?",
                [&self.scope, op],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(db_error)?;
        if stored.as_deref() != Some(&digest(v)) {
            return Err(CONFLICT);
        }
        Ok(true)
    }
    // Compare both complete sequences, not just their heads. An extra physical
    // receipt is admissible solely for this exact unsettled order.
    pub(super) fn observe(
        &self,
        dir: &Connection,
        pending: Option<&Order>,
    ) -> Result<(bool, i64, String)> {
        self.verify()?;
        ensure(migration::verify(dir, &self.binding, &self.identity)? == self.instance)?;
        let mut expected = values(
            self.tasks,
            "SELECT json_array(d.seq,d.operation,d.request_digest,d.previous,d.result)
            FROM directory_order d JOIN directory_ack a USING(owner_id,space_id,epoch)
            WHERE owner_id=? AND space_id=? AND a.state='applied' ORDER BY d.epoch",
            [self.owner, self.space],
        )?;
        let actual=values(dir,"SELECT json_array(seq,operation,request_digest,previous,result) FROM dir3_receipt WHERE scope=? ORDER BY seq",[&self.scope])?;
        let (mut seq, mut head) = self
            .tasks
            .query_row(
                "SELECT seq,result FROM directory_anchor WHERE owner_id=? AND space_id=?",
                [self.owner, self.space],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(db_error)?
            .unwrap_or_default();
        ensure(seq as usize == expected.len())?;
        let committed = actual.len() > expected.len();
        if committed {
            let p = pending.ok_or(STALE)?;
            ensure(p.action != "quarantine" && p.seq == seq + 1 && p.previous == head)?;
            expected.push(p.receipt());
            seq = p.seq;
            head = p.result.clone();
        }
        ensure(actual == expected)?;
        let result = migration::data_digest(dir, Some(&self.scope))?;
        ensure(head.is_empty() || head == result)?;
        self.verify()?;
        Ok((committed, seq, result))
    }
    pub(super) fn epoch(&self) -> Result<i64> {
        self.tasks.query_row("SELECT coalesce(max(epoch),0)+1 FROM directory_order WHERE owner_id=? AND space_id=?",
            [self.owner,self.space],|r|r.get(0)).map_err(db_error)
    }
    fn record(
        &self,
        action: &str,
        prior: Option<&str>,
        op: &str,
        reference: Option<&str>,
        seq: i64,
        previous: &str,
        result: &str,
    ) -> Result<()> {
        let cuts:String=self.tasks.query_row("SELECT json_group_array(grant_key) FROM (
            SELECT grant_key FROM directory_owned WHERE owner_id=?1 AND space_id=?2
            AND (?3 IN ('off','quarantine') OR CASE WHEN ?3='remove' THEN source=?4 ELSE grant_key=?4 OR parent=?4 END)
            ORDER BY grant_key)",params![self.owner,self.space,action,prior],|r|r.get(0)).map_err(db_error)?;
        self.tasks
            .execute(
                "INSERT INTO directory_order VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,
            ctsk9_sha256(json_array(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)))",
                params![
                    self.owner,
                    self.space,
                    self.epoch()?,
                    self.scope,
                    self.instance,
                    self.identity,
                    op,
                    seq,
                    previous,
                    result,
                    action,
                    prior,
                    cuts,
                    reference
                ],
            )
            .map_err(db_error)?;
        Ok(())
    }
    pub(super) fn reserve(&self, c: &Change) -> Result<Order> {
        let dir = self.open(false)?;
        let (_, seq, prev) = self.observe(&dir, None)?;
        // Compute the result on a private clone. No journal on the real
        // directory may precede the durable negative authority in CTSK.
        let mut clone = Connection::open_in_memory().map_err(db_error)?;
        migration::copy(&dir, &mut clone)?;
        clone
            .execute_batch("PRAGMA trusted_schema=OFF;PRAGMA recursive_triggers=ON;")
            .map_err(db_error)?;
        migration::gate(&clone, Arc::new(AtomicBool::new(true)))?;
        let preview = tx(&clone)?;
        c.write(&preview, &self.scope)?;
        let result = migration::data_digest(&preview, Some(&self.scope))?;
        preview.rollback().map_err(db_error)?;
        // No DIR transaction overlaps a CTSK write transaction.
        let lock = tx(self.tasks)?;
        transition::authorize(&lock, self.owner, self.space)?;
        ensure(self.epoch()? == c.epoch && self.pending()?.is_empty())?;
        self.record(
            &c.action,
            c.prior.as_deref(),
            &c.op,
            c.reference.as_deref(),
            seq + 1,
            &prev,
            &result,
        )?;
        self.verify()?;
        let order = self.pending()?.pop().ok_or(STALE)?;
        self.commit(lock)?;
        Ok(order)
    }
    pub(super) fn apply(&self, o: &Order, c: &Change) -> Result<()> {
        let dir = self.writer()?;
        let change = tx(&dir.db)?;
        ensure(self.pending()?.as_slice() == std::slice::from_ref(o) && o.operation == c.op)?;
        let (_, seq, prev) = self.observe(&change, None)?;
        ensure(seq + 1 == o.seq && prev == o.previous)?;
        c.write(&change, &self.scope)?;
        ensure(migration::data_digest(&change, Some(&self.scope))? == o.result)?;
        change
            .execute(
                "INSERT INTO dir3_receipt VALUES(?,?,?,?,?,?)",
                params![self.scope, o.seq, o.operation, o.hash, o.previous, o.result],
            )
            .map_err(db_error)?;
        self.verify()?;
        self.commit(change)
    }
    fn settle(&self, o: &Order, status: &str, fence: i64, seq: i64, head: &str) -> Result<()> {
        self.tasks
            .execute(
                "INSERT INTO directory_ack VALUES(?,?,?,?,?,?,?,?,?,?)",
                params![
                    self.owner,
                    self.space,
                    o.epoch,
                    o.operation,
                    o.hash,
                    o.result,
                    status,
                    fence,
                    seq,
                    head
                ],
            )
            .map_err(db_error)?;
        Ok(())
    }
    pub(super) fn finish(&self, o: &Order) -> Result<()> {
        let dir = self.open(false)?;
        let (committed, seq, head) = self.observe(&dir, Some(o))?;
        ensure(committed)?;
        if o.action == "enable" {
            let r:String=self.tasks.query_row("SELECT ref_json FROM directory_pending WHERE owner_id=? AND space_id=? AND epoch=?",
                params![self.owner,self.space,o.epoch],|r|r.get(0)).map_err(db_error)?;
            let reference: Value = serde_json::from_str(&r).map_err(|_| STALE)?;
            if self.attest(&dir, &reference).is_err() {
                // A source or project grant disappeared between commit and
                // readback. Restoring identical bytes cannot revive this ticket.
                self.quarantine(o)?;
                return Err(STALE);
            }
        }
        let lock = tx(self.tasks)?;
        ensure(self.pending()?.as_slice() == std::slice::from_ref(o))?;
        if o.action == "enable" {
            transition::enabled(&lock, self.owner, self.space)?;
            let generation = transition::gate(&lock, self.owner, self.space)?.1;
            ensure(
                lock.query_row(
                    "SELECT json_extract(ref_json,'$.generation')=? FROM directory_pending
                WHERE owner_id=? AND space_id=? AND epoch=?",
                    params![generation, self.owner, self.space, o.epoch],
                    |r| r.get(0),
                )
                .map_err(db_error)?,
            )?;
        }
        self.verify()?;
        self.settle(o, "applied", o.epoch, seq, &head)?;
        self.commit(lock)
    }
    pub(super) fn quarantine(&self, original: &Order) -> Result<()> {
        let lock = tx(self.tasks)?;
        let mut random = [0u8; 16];
        getrandom::getrandom(&mut random).map_err(|_| UNAVAILABLE)?;
        ensure(
            self.pending()?.as_slice() == std::slice::from_ref(original)
                && original.action != "quarantine",
        )?;
        self.record(
            "quarantine",
            None,
            &sha256(&random)[..32],
            None,
            original.seq,
            &original.previous,
            &original.previous,
        )?;
        self.verify()?;
        self.commit(lock)
    }
    pub(super) fn reconcile(&self, key: &str) -> Result<()> {
        let orders = self.pending()?;
        let fence = orders.last().ok_or(STALE)?;
        ensure(fence.operation == key && valid_id(key))?;
        let held = fence.action == "quarantine";
        ensure(orders.len() == 1 || held && orders.len() == 2)?;
        let prior = orders.first().filter(|p| p.action != "quarantine");
        let dir = self.open(false)?;
        let (committed, seq, head) = self.observe(&dir, prior)?;
        if committed && !held {
            if self.maintenance() && fence.action == "enable" {
                // Account for an existing DIR receipt without reopening its grant.
                self.quarantine(fence)?;
                let key = self.pending()?.pop().ok_or(STALE)?.operation;
                return self.reconcile(&key);
            }
            // Recheck the exact source; never mint a replacement reservation.
            return self.finish(prior.ok_or(STALE)?);
        }
        let lock = tx(self.tasks)?;
        ensure(self.pending()? == orders)?;
        self.verify()?;
        if let Some(p) = prior {
            self.settle(
                p,
                if committed { "applied" } else { "aborted" },
                fence.epoch,
                seq,
                &head,
            )?;
        }
        if held {
            self.settle(fence, "quarantined", fence.epoch, seq, &head)?;
        }
        self.commit(lock)
    }
}
