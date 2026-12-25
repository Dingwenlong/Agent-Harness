//! CTSK is the only writer for new tasks. References to Studio are re-resolved
//! from the adjacent, read-only library. They never carry execution rights.
use super::*;
use crate::local_tasks::{hex, Source};
use serde::Deserialize;
mod catalog;
pub(super) use catalog::receipt_key;
mod library;
pub(super) use library::center_assets;
pub(super) use library::{asset, studio};
#[cfg(test)]
mod tests;

const STOPPED: &str = "ERR_SUBMISSIONS_DISABLED";

pub(super) fn authorize(db: &Connection, owner: &str, space: &str) -> Result<()> {
    if !valid_id(space) || !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM visible_sessions WHERE owner_id=? AND space_id=? AND first_session=1)",
        [owner,space], |r| r.get::<_,bool>(0),
    ).map_err(db_error)? {
        return Err(DENIED);
    }
    Ok(())
}

pub(super) fn gate(db: &Connection, owner: &str, space: &str) -> Result<(bool, i64)> {
    db.query_row(
        "SELECT enabled,generation FROM submission_gates WHERE owner_id=? AND space_id=?",
        [owner, space],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(db_error)?
    .ok_or(DENIED)
}

pub(super) fn enabled(db: &Connection, owner: &str, space: &str) -> Result<()> {
    authorize(db, owner, space)?;
    if !gate(db, owner, space)?.0 {
        return Err(STOPPED);
    }
    Ok(())
}

pub(super) fn mapped(
    db: &Connection,
    studio: &Connection,
    owner: &str,
    space: &str,
    library: &str,
    id: i64,
    version: i64,
    hash: &str,
) -> Result<String> {
    authorize(db, owner, space)?;
    let grant = db
        .query_row(
            "SELECT receipt FROM source_imports WHERE owner_id=? AND space_id=? AND source='studio'
         AND library=? AND kind='asset' AND object_id=? AND version=? AND hash=?",
            params![owner, space, library, id.to_string(), version, hash],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db_error)?
        .ok_or(DENIED)?;
    if grant
        != catalog::receipt(
            studio,
            owner,
            space,
            "studio",
            library,
            "asset",
            &id.to_string(),
            version,
            hash,
        )?
    {
        return Err(DENIED);
    }
    Ok(grant)
}

// A reconciliation fingerprint binds the actual rows, not just their totals.
// Rows are streamed in stable order, never sent to the renderer or to audit.
fn status(db: &Connection, owner: &str, space: &str) -> Result<Value> {
    use sha2::{Digest, Sha256};
    let (on, generation) = gate(db, owner, space)?;
    let mut counts = json!({});
    let mut hash = Sha256::new();
    for (field,select) in [
        ("tasks","SELECT json_array(task_id,root_task_id,revision,state,outcome,submit_hash,acceptance_revision,goal,evidence_json) FROM tasks WHERE owner_id=?1 AND space_id=?2 ORDER BY task_id"),
        ("budgets","SELECT json_array(task_id,budget_json) FROM tasks WHERE owner_id=?1 AND space_id=?2 AND budget_json IS NOT NULL ORDER BY task_id"),
        ("versions","SELECT json_array(deliverable_id,version,task_id,sha256,state) FROM deliverables WHERE owner_id=?1 AND space_id=?2 ORDER BY deliverable_id,version"),
        ("messages","SELECT json_array(message_id,revision,body_json,plan_json,deleted_at_ms) FROM messages WHERE owner_id=?1 AND space_id=?2 ORDER BY message_id"),
        ("approvals","SELECT json_array(approval_id,execution_id,state,request_hash) FROM approvals WHERE owner_id=?1 AND space_id=?2 ORDER BY approval_id"),
        ("executions","SELECT json_array(execution_id,task_id,state,request_hash,result_hash) FROM tool_journal WHERE owner_id=?1 AND space_id=?2 ORDER BY execution_id"),
        ("pending","SELECT task_id FROM unsettled_roots WHERE owner_id=?1 AND space_id=?2 ORDER BY task_id"),
    ] {
        let mut q=db.prepare(select).map_err(db_error)?;
        let mut rows=q.query([owner,space]).map_err(db_error)?;
        hash.update(field.as_bytes());
        let mut n=0;
        while let Some(row)=rows.next().map_err(db_error)? {
            let entry:String=row.get(0).map_err(db_error)?;
            hash.update((entry.len() as u64).to_be_bytes());
            hash.update(entry.as_bytes());
            n+=1;
        }
        counts[field]=json!(n);
    }
    counts["imports"] = json!(db
        .query_row(
            "SELECT count(*) FROM source_imports WHERE owner_id=? AND space_id=?",
            [owner, space],
            |r| r.get::<_, i64>(0)
        )
        .map_err(db_error)?);
    let fingerprint = format!("{:x}", hash.finalize());
    Ok(
        json!({"space":space,"enabled":on,"generation":generation,"counts":counts,"digest":fingerprint}),
    )
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Control {
    Status {},
    Gate {
        enabled: bool,
        generation: i64,
    },
    Authority {
        id: String,
    },
    Freeze {
        id: String,
        generation: i64,
    },
    Handoff {
        id: String,
        generation: i64,
        receipt: String,
    },
}

fn authority(db: &Connection, owner: &str, space: &str, id: &str) -> Result<Value> {
    if !valid_id(id) {
        return Err(INVALID);
    }
    db.query_row(
        "SELECT json_object('id',task_id,'writer',writer,'generation',generation,'receipt',receipt,
            'pending',json(CASE WHEN EXISTS(SELECT 1 FROM unsettled_roots
                WHERE owner_id=?1 AND space_id=?2 AND task_id=?3) THEN 'true' ELSE 'false' END))
         FROM task_writers JOIN project_status USING(owner_id,space_id,task_id)
         WHERE owner_id=?1 AND space_id=?2 AND task_id=?3",
        [owner, space, id],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .map_err(db_error)?
    .ok_or(DENIED)
    .and_then(|v| record::parse(&v))
}

fn transfer(
    db: &Connection,
    owner: &str,
    space: &str,
    id: &str,
    generation: i64,
    previous: Option<&str>,
) -> Result<Value> {
    let row = authority(db, owner, space, id)?;
    let (from, to) = if previous.is_some() {
        ("frozen", "core")
    } else {
        ("legacy", "frozen")
    };
    let receipt = digest(&(
        "task-writer-v1",
        owner,
        space,
        id,
        generation,
        from,
        to,
        previous,
    ));
    if !(1..=2).contains(&generation) {
        return Err(STALE);
    }
    if row["generation"] == generation + 1 && row["writer"] == to && row["receipt"] == receipt {
        return Ok(row);
    }
    if row["writer"] != from || row["generation"] != generation {
        return Err(STALE);
    }
    if let Some(barrier) = previous {
        if row["receipt"] != barrier || row["pending"] != false {
            return Err(STALE);
        }
        // Old credits are not restored and approvals are never re-issued on
        // a transfer. Any still-running project loop retains the old writer.
        let running:bool=db.query_row(
            "SELECT EXISTS(SELECT 1 FROM tasks WHERE owner_id=? AND root_space_id=? AND root_task_id=? AND state='running')",
            [owner,space,id],|r|r.get(0)).map_err(db_error)?;
        if running {
            return Err(STALE);
        }
    } else {
        // Fence all descendants in the same write transaction. Already
        // dispatched effects stay pending for their original callbacks.
        db.execute(
            "UPDATE approvals SET state='invalidated' WHERE owner_id=?1 AND space_id=?2 AND state IN ('pending','approved')
             AND execution_id IN(SELECT j.execution_id FROM tool_journal j JOIN tasks t USING(owner_id,space_id,task_id)
               WHERE t.owner_id=?1 AND t.root_space_id=?2 AND t.root_task_id=?3)",
            [owner,space,id]).map_err(db_error)?;
        db.execute(
            "UPDATE tool_journal SET state='cancelled' WHERE owner_id=?1 AND space_id=?2 AND state IN ('planned','pending_approval')
             AND parent_execution_id IS NULL AND task_id IN(SELECT task_id FROM tasks WHERE owner_id=?1 AND root_space_id=?2 AND root_task_id=?3)",
            [owner,space,id]).map_err(db_error)?;
        db.execute(
            "UPDATE tasks SET state='blocked',revision=revision+1,grant_json=json_set(grant_json,'$.reason','切换后需重新确认')
             WHERE owner_id=? AND root_space_id=? AND root_task_id=? AND state IN ('queued','waiting_approval')",
            [owner,space,id]).map_err(db_error)?;
    }
    if db.execute("UPDATE task_writers SET writer=?1,generation=generation+1,receipt=?2 WHERE owner_id=?3 AND space_id=?4 AND task_id=?5 AND writer=?6 AND generation=?7",
        params![to,receipt,owner,space,id,from,generation]).map_err(db_error)?!=1 {return Err(STALE);}
    event(
        db,
        owner,
        space,
        Some(id),
        &format!("task.writer.{to}"),
        json!({"generation":generation+1,"receipt":receipt}),
    )?;
    authority(db, owner, space, id)
}

impl Store {
    pub fn transition(&mut self, mut input: Value) -> Result<Value> {
        let owner = &self.owner;
        let obj = input.as_object_mut().ok_or(INVALID)?;
        let space = obj.remove("space").ok_or(INVALID)?;
        let space = space.as_str().ok_or(INVALID)?;
        let action = input["action"].as_str().ok_or(INVALID)?;
        let writes = matches!(action, "gate" | "import" | "freeze" | "handoff");
        let tx = self
            .db
            .transaction_with_behavior(if writes {
                TransactionBehavior::Immediate
            } else {
                TransactionBehavior::Deferred
            })
            .map_err(db_error)?;
        authorize(&tx, owner, space)?;
        let answer = if matches!(action, "catalog" | "preview" | "import" | "resolve") {
            catalog::command(&tx, owner, space, input)?
        } else {
            match serde_json::from_value::<Control>(input).map_err(|_| INVALID)? {
                Control::Status {} => status(&tx, owner, space)?,
                Control::Gate {
                    enabled: on,
                    generation,
                } => {
                    let (current, rev) = gate(&tx, owner, space)?;
                    if rev == generation && current != on {
                        if tx.execute("UPDATE submission_gates SET enabled=?,generation=generation+1 WHERE owner_id=? AND space_id=? AND generation=?",
                            params![on,owner,space,rev]).map_err(db_error)?!=1 {return Err(STALE);}
                        event(
                            &tx,
                            owner,
                            space,
                            None,
                            &format!("submission.gate.{}", rev + 1),
                            json!({"enabled":on,"generation":rev+1}),
                        )?;
                    } else if current != on
                        || generation < 1
                        || (rev != generation && generation != rev - 1)
                    {
                        return Err(STALE);
                    }
                    status(&tx, owner, space)?
                }
                Control::Authority { id } => authority(&tx, owner, space, &id)?,
                Control::Freeze { id, generation } => {
                    transfer(&tx, owner, space, &id, generation, None)?
                }
                Control::Handoff {
                    id,
                    generation,
                    receipt,
                } => transfer(&tx, owner, space, &id, generation, Some(&receipt))?,
            }
        };
        tx.commit().map_err(db_error)?;
        Ok(answer)
    }
}
