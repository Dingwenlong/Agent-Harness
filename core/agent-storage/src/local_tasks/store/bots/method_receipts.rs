//! The original journal stores either a result reference or inline JSON.
//! Keep ordinary file hashes unchanged and bind each inline receipt to that
//! same file, the exact checked order, one call and one completed unit.
use super::*;

pub(in crate::local_tasks::store) struct Completion {
    pub reference: String,
    pub raw: String,
    count: usize,
}

impl Completion {
    pub fn hash(&self) -> String {
        sha256(self.raw.as_bytes())
    }

    pub fn settle(&self, db: &Connection, run: &str) -> Result<()> {
        let n = db
            .execute(
                "UPDATE tool_journal SET state='completed',result_json=?,result_hash=?
             WHERE execution_id=? AND state='dispatched'",
                params![self.raw, self.hash(), run],
            )
            .map_err(db_error)?;
        if n != 1 {
            return Err(STALE);
        }
        let written = db.execute(
            "INSERT INTO method_use(owner_id,space_id,use_id,task_id,run_id,assignment_id,
                    ordinal,unit_no,attempt_id,action,receipt_digest)
             SELECT h.owner_id,h.space_id,
                    substr(ctsk9_sha256(json_array('method.use.v1',h.run_id,m.ordinal)),1,32),
                    h.task_id,h.run_id,h.assignment_id,m.ordinal,u.ordinal,x.attempt_id,json_extract(r.value,'$.action'),
                    ctsk9_sha256(json_array(h.task_id,h.run_id,x.attempt_id,u.ordinal,
                       u.output_hash,u.evidence,h.method_digest,m.ordinal,r.value||''))
             FROM assignment_order h JOIN assignment_method m USING(owner_id,space_id,assignment_id)
             JOIN assignment_attempt x USING(owner_id,space_id,assignment_id)
             JOIN tool_journal j ON j.execution_id=h.run_id
             JOIN task_units u USING(execution_id)
             JOIN json_each(j.result_json,'$.methods') r ON r.key=m.ordinal-1
             WHERE h.run_id=? AND x.call_kind='tool' AND x.execution_key=h.run_id",
            [run],
        ).map_err(db_error)?;
        if written != self.count {
            return Err(DENIED);
        }
        Ok(())
    }
}

// The original native decision pins each explicit use before any work begins.
pub(super) fn selection(db: &Connection, run: &str) -> Result<Value> {
    let raw: String = db
        .query_row(
            "SELECT json_extract(e.payload_json,'$.actions') FROM assignment a
        JOIN bot_operation b USING(owner_id,space_id,bot_id,op_ref,request_digest)
        JOIN feedback_events e USING(owner_id,space_id,task_id)
        WHERE a.run_id=? AND e.event_type='method.selection' AND b.action='assignment.request'
          AND e.event_id=ctsk9_sha256(json_array('method.selection.v1',a.task_id,a.assignment_id,
             a.request_digest,b.decision_digest))",
            [run],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_error)?
        .ok_or(DENIED)?;
    record::parse(&raw)
}

// Called only for a checklist. The worker seals the result after checking
// every method, and settlement recomputes it from immutable rows.
pub(in crate::local_tasks::store) fn completion(
    db: &Connection,
    run: &str,
    hash: &str,
) -> Result<Option<Completion>> {
    if version(db)? != 11 {
        return Ok(None);
    }
    let row: Option<(String, String, String, usize, String)> = db
        .query_row(
            "SELECT h.owner_id,h.space_id,h.task_id,h.method_count,
                (SELECT json_group_array(json_object('ordinal',m.ordinal,'digest',m.digest,
                      'action',CASE m.kind WHEN 'skill' THEN 'check' ELSE 'view' END) ORDER BY m.ordinal)
                   FROM assignment_method m WHERE m.owner_id=h.owner_id AND m.space_id=h.space_id
                    AND m.assignment_id=h.assignment_id)
           FROM task_runs r JOIN assignment_order h USING(owner_id,space_id,task_id)
           WHERE r.execution_id=? AND h.run_id=r.execution_id AND h.method_count>0",
            [run],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .map_err(db_error)?;
    let Some((owner, space, task, count, methods)) = row else {
        return Ok(None);
    };
    let reference = digest(&(owner, space, task, "output", 1));
    let mut methods = record::parse(&methods)?;
    if methods.as_array().map(Vec::len) != Some(count) {
        return Err(DENIED);
    }
    if methods
        .as_array()
        .ok_or(DENIED)?
        .iter()
        .any(|m| m["action"] == "view")
    {
        let actions = selection(db, run)?;
        if actions.as_array().map(Vec::len) != Some(count) {
            return Err(DENIED);
        }
        for (idx, m) in methods.as_array_mut().ok_or(DENIED)?.iter_mut().enumerate() {
            if m["action"] == "check" && actions[idx] != "check"
                || m["action"] == "view" && !matches!(actions[idx].as_str(), Some("view" | "adopt"))
            {
                return Err(DENIED);
            }
            m["action"] = actions[idx].clone();
        }
    }
    let raw = json!({"output_ref":reference,"output_hash":hash,"methods":methods}).to_string();
    Ok(Some(Completion {
        reference,
        raw,
        count,
    }))
}

pub(in crate::local_tasks::store) fn verify(
    db: &Connection,
    run: &str,
    reference: &str,
    hash: &str,
    journal_hash: &str,
    raw: &str,
) -> Result<()> {
    let receipt = completion(db, run, hash)?.ok_or(DENIED)?;
    if receipt.raw != raw || receipt.reference != reference || receipt.hash() != journal_hash {
        return Err(DENIED);
    }
    let count: usize = db
        .query_row(
            "SELECT count(*) FROM method_use m JOIN json_each(?2,'$.methods') r ON r.key=m.ordinal-1
             WHERE run_id=?1 AND unit_no=1 AND action=json_extract(r.value,'$.action')",
            [run, raw],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if count != receipt.count {
        return Err(DENIED);
    }
    Ok(())
}
