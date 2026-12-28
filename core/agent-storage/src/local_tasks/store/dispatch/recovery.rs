//! R1 exception for an interrupted, *unclaimed* outer dispatch. This does not
//! change the ledger's needs_review projection, grant a lease or retry work.
use super::*;

fn untouched(db: &Connection, run: &str, route: &Value) -> Result<()> {
    if route["mode"] != "work"
        || route["executor"] != "tool"
        || route["model"] != "off"
        || route["network"] != false
        || route["privacy"] != "local_only"
        || route["billing"] != "device"
        || route["maxModelCalls"] != 0
        || !route["packageHash"].is_null()
        || !route["knowledge"].is_null()
    {
        return Err(STALE);
    }
    let units = route["units"]
        .as_array()
        .filter(|u| !u.is_empty())
        .ok_or(STALE)?;
    let mut q = db
        .prepare(
            "SELECT ordinal,mode,unit,dependency,
             (state='queued' AND used=0 AND max_calls=0 AND input_hash IS NULL
              AND output_hash IS NULL AND evidence IS NULL)
         FROM task_units WHERE execution_id=? ORDER BY ordinal",
        )
        .map_err(db_error)?;
    let mut rows = q.query([run]).map_err(db_error)?;
    for (index, unit) in units.iter().enumerate() {
        let r = rows.next().map_err(db_error)?.ok_or(STALE)?;
        if unit["mode"] != "work"
            || unit["unit"] != "checklist"
            || unit["maxCalls"] != 0
            || r.get::<_, usize>(0).map_err(db_error)? != index + 1
            || unit["mode"] != r.get::<_, String>(1).map_err(db_error)?
            || unit["unit"] != r.get::<_, String>(2).map_err(db_error)?
            || unit["dependency"] != json!(r.get::<_, Option<i64>>(3).map_err(db_error)?)
            || !r.get::<_, bool>(4).map_err(db_error)?
        {
            return Err(STALE);
        }
    }
    if rows.next().map_err(db_error)?.is_some() {
        return Err(STALE);
    }
    Ok(())
}

impl Store {
    /// Both takeover and the restricted C2 release must re-run this inside
    /// their write transaction, then atomically recheck the authority epoch.
    pub(in crate::local_tasks::store) fn r1_unclaimed(
        &self,
        db: &Connection,
        space: &str,
        id: &str,
        run: &str,
    ) -> Result<()> {
        self.r1_untouched(db, space, id, run, false)?;
        let a = self.authority.as_ref().ok_or(DENIED)?;
        let (d, _, _) = lifecycle::current(db, &self.owner, space, id)?;
        let key = lifecycle::local_key(a, &self.owner, &d, 1, run);
        if a.inspect(&key)?.1 {
            return Err(STALE);
        }
        Ok(())
    }

    /// Shared by the read projection, the takeover CAS and the first claim.
    /// C2 only sees this through r1_unclaimed (already dispatched, no owner).
    pub(in crate::local_tasks::store) fn r1_untouched(
        &self,
        db: &Connection,
        space: &str,
        id: &str,
        run: &str,
        queued: bool,
    ) -> Result<()> {
        let owner = &self.owner;
        let gate = read(db, owner, space, id)?.ok_or(STALE)?;
        if !gate.enabled
            || gate.kind != Kind::Local
            || gate.run != run
            || self.workers.occupied(run)
            || digest(&(owner, space, id, "local", 1i64)) != run
        {
            return Err(STALE);
        }
        transition::enabled(db, owner, space)?;
        let (d, execution, _) = lifecycle::current(db, owner, space, id)?;
        if execution != run
            || d.generation.is_none()
            || d.mode != "work"
            || d.action != "checklist"
            || d.executor.as_deref().unwrap_or("tool") != "tool"
            || !d.sources.is_empty()
            || !d.bindings.is_empty()
            || !d.knowledge.is_empty()
        {
            return Err(STALE);
        }
        outcomes::readable(db, owner, space, id)?;
        outcomes::validate(db, owner, &d)?;
        let route = context::pinned(self.executors, db, owner, &d, run)?;
        // The immutable r1.submit.v1 fingerprint is a business digest. The
        // preview hash remains bound independently across task/run/journal/grant.
        let proven:bool=db.query_row(
            "SELECT EXISTS(SELECT 1 FROM tasks t
              JOIN task_runs r USING(owner_id,space_id,task_id,session_id)
              JOIN visible_sessions s USING(owner_id,space_id,session_id)
              JOIN task_operations o USING(owner_id,space_id,task_id)
              JOIN execution_routes e ON e.execution_id=r.execution_id
              JOIN tool_journal j ON (j.owner_id,j.space_id,j.task_id,j.session_id,j.execution_id)
                    =(t.owner_id,t.space_id,t.task_id,t.session_id,r.execution_id)
              JOIN approvals a ON (a.owner_id,a.space_id,a.execution_id)=(t.owner_id,t.space_id,r.execution_id)
              WHERE t.owner_id=?1 AND t.space_id=?2 AND t.task_id=?3 AND r.execution_id=?4 AND s.archived=0
                AND t.root_space_id=t.space_id AND t.root_task_id=t.task_id AND t.parent_task_id IS NULL
                AND o.operation_key=t.task_id AND o.kind='r1.submit.v1' AND o.revision=1
                AND length(o.fingerprint)=64 AND o.fingerprint NOT GLOB '*[^0-9a-f]*'
                AND t.outcome='pending' AND t.acceptance_revision=1 AND r.attempt=1
                AND t.goal=?5 AND e.route=?6 AND t.submit_hash=r.request_hash
                AND r.request_hash=j.request_hash AND a.request_hash=r.request_hash
                AND a.actor_id=t.owner_id AND j.tool_version='project_local_v3' AND j.tool_name='checklist'
                AND j.idempotency_key=r.execution_id AND j.parent_execution_id IS NULL
                AND j.result_ref IS NULL AND j.result_hash IS NULL AND j.result_json IS NULL
                AND t.result_ref IS NULL AND t.evidence_json='[]'
                AND t.evaluation_revision=0 AND t.evaluation_json IS NULL
                AND json_extract(t.grant_json,'$.hold') IS NULL AND json_type(t.grant_json,'$.plan_ref') IS NULL
                AND json_extract(t.budget_json,'$.limit')>=1
                AND ((?7 AND t.state='queued' AND a.state='approved' AND a.consumed_at_ms IS NULL
                        AND a.expires_at_ms > CAST(unixepoch('subsec')*1000 AS INTEGER)
                        AND j.state='pending_approval' AND json_extract(t.budget_json,'$.spent')=0
                        AND json_extract(t.budget_json,'$.attempts')='{}')
                    OR (NOT ?7 AND t.state='running' AND a.state='consumed' AND a.consumed_at_ms IS NOT NULL
                        AND j.state='dispatched' AND json_extract(t.budget_json,'$.spent')=1
                        AND json_extract(t.budget_json,'$.attempts')=json_object('1',?4)))
                AND json_type(t.budget_json,'$.network')='false'
                AND json_extract(t.budget_json,'$.max_model_attempts')=0
                AND json_extract(t.budget_json,'$.model_spent')=0 AND json_type(t.budget_json,'$.team') IS NULL
                AND NOT EXISTS(SELECT 1 FROM tasks x WHERE x.owner_id=t.owner_id AND x.root_space_id=t.space_id
                    AND x.root_task_id=t.task_id AND x.parent_task_id IS NOT NULL)
                AND NOT EXISTS(SELECT 1 FROM tool_journal x WHERE x.owner_id=t.owner_id AND x.space_id=t.space_id
                    AND x.task_id=t.task_id AND x.execution_id<>r.execution_id)
                AND NOT EXISTS(SELECT 1 FROM personal_text x WHERE x.owner_id=t.owner_id
                    AND x.space_id=t.space_id AND x.task_id=t.task_id)
                AND NOT EXISTS(SELECT 1 FROM deliverables x WHERE x.owner_id=t.owner_id
                    AND x.space_id=t.space_id AND x.task_id=t.task_id))",
            params![owner,space,id,run,d.goal,route.to_string(),queued],|r|r.get(0)).map_err(db_error)?;
        if !proven {
            return Err(STALE);
        }
        untouched(db, run, &route)
    }

    pub(in crate::local_tasks::store) fn annotate_recovery(
        &self,
        db: &Connection,
        row: &mut Value,
    ) -> Result<()> {
        if self.authority.is_none()
            || row["state"] != "needs_review"
            || row["mode"] != "work"
            || row["action"] != "checklist"
            || row["managed"] != 1
            || row["planTask"] == 1
            || row["outcome"] != "pending"
            || row["paused"] == 1
            || row["invalidated"] == true
            || row["withdrawn"] == true
        {
            return Ok(());
        }
        let space = row["space"].as_str().ok_or(DENIED)?;
        let id = row["id"].as_str().ok_or(DENIED)?;
        if let Some(g) = read(db, &self.owner, space, id)? {
            if self.r1_unclaimed(db, space, id, &g.run).is_ok() {
                row["dispatchStage"] = json!(if g.held {
                    "paused"
                } else {
                    "awaiting_takeover"
                });
            }
        }
        Ok(())
    }
}
