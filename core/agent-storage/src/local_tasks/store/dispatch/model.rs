//! Model delegation uses the personal ledger, not a synthetic local task run.
use super::*;

pub(in crate::local_tasks::store) const SELECT: &str = include_str!("model.sql");

pub(in crate::local_tasks::store) fn project(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let text = |k: &str| r.get::<_, String>(k);
    let running = text("status")? == "running";
    let busy = running && (text("meter")? == "single" || r.get::<_, bool>("busy")?);
    let mut row = json!({
        "kind":"bot_model", "space":text("space_id")?, "id":text("task_id")?,
        "session":text("session_id")?, "revision":r.get::<_,i64>("revision")?,
        "state":text("state")?, "outcome":text("outcome")?, "goal":text("goal")?,
        "action":"model", "mode":"work", "awaitingReceipt":busy
    });
    if running && r.get::<_, bool>("held")? {
        row["dispatchStage"] = json!(if busy { "pausing" } else { "paused" });
    } else if running && !busy && !r.get::<_, bool>("live")? {
        row["dispatchStage"] = json!("reconcile");
    }
    Ok(row)
}

pub(super) fn status(db: &Connection, owner: &str, space: &str, id: &str) -> Result<Value> {
    db.query_row(SELECT, [owner, space, id], project)
        .optional()
        .map_err(db_error)?
        .ok_or(DENIED)
}

impl Store {
    pub(super) fn model_eligible(
        &self,
        db: &Connection,
        space: &str,
        id: &str,
        row: &Value,
        gate: &Gate,
    ) -> Result<()> {
        if row["kind"] != "bot_model"
            || row["state"] != "running"
            || row["outcome"] != "pending"
            || row["dispatchStage"] == "reconcile"
            || !gate.enabled
            || (gate.held && row["awaitingReceipt"] == true)
        {
            return Err(STALE);
        }
        let a = self.authority.as_ref().ok_or(DENIED)?;
        let key = a
            .key(&self.owner, space, id, id, &gate.run)
            .session(row["session"].as_str().ok_or(DENIED)?);
        if !a.inspect(&key)?.1 {
            return Err(STALE);
        }
        // Never offer control for an already issued single request. A held
        // gate deliberately has no live claim. Release verifies the exact
        // prior holder and all current permissions but issues no new claim.
        let budget:Option<(u64,bool)>=db.query_row(
            "SELECT json_extract(tr.config_json,'$.budget.max_cost_micros'),
                    EXISTS(SELECT 1 FROM api_rounds r WHERE r.owner_id=a.owner_id
                       AND r.space_id=a.space_id AND r.task_id=a.task_id AND r.state='claimed')
            FROM bot_dispatch_eligible e
            JOIN assignment a USING(owner_id,space_id,task_id,run_id,kind)
            JOIN bot_binding_revision v USING(owner_id,space_id,bot_id,binding_rev)
            JOIN bot_trial tr USING(owner_id,space_id,bot_id,trial_id)
            JOIN bot_profile p USING(owner_id,bot_id)
            JOIN bot_binding b USING(owner_id,space_id,bot_id)
            JOIN assignment_claim c USING(owner_id,space_id,assignment_id)
            JOIN dispatch_gates g USING(owner_id,space_id,task_id,run_id,kind)
            WHERE e.owner_id=?1 AND e.space_id=?2 AND e.task_id=?3 AND e.run_id=?4
              AND e.kind='bot_model' AND json_extract(a.route,'$.meter')='rounds'
              AND c.holder=?5 AND c.profile_epoch=p.control_epoch AND c.binding_epoch=b.control_epoch
              AND c.gate_revision=g.gate_revision-g.held
              AND c.until_ms>CAST(unixepoch('subsec')*1000 AS INTEGER)
              AND c.generation=(SELECT max(k.generation) FROM assignment_claim k
                  WHERE k.owner_id=c.owner_id AND k.space_id=c.space_id AND k.assignment_id=c.assignment_id)
              AND a.max_attempts>(SELECT count(*) FROM assignment_attempt x
                  WHERE x.owner_id=a.owner_id AND x.space_id=a.space_id AND x.assignment_id=a.assignment_id)
              AND NOT EXISTS(SELECT 1 FROM api_rounds r WHERE r.owner_id=a.owner_id AND r.space_id=a.space_id
                  AND r.task_id=a.task_id AND (r.round*2+1>a.max_attempts
                    OR r.state IN ('answer','failed','interrupted')))",
            params![self.owner,space,id,gate.run,bots::holder(a)],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db_error)?;
        let (limit, in_flight) = budget.ok_or(STALE)?;
        // Hold must still work while the current round is in flight. Once
        // settled, missing prices and exhausted caps cannot offer another step.
        if !in_flight
            && !bots::model_assignment::metered_cost(db, &self.owner, space, id)?
                .is_some_and(|used| used < limit)
        {
            return Err(STALE);
        }
        Ok(())
    }
}
