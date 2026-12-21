//! One inference reservation may contain up to six metered HTTP exchanges.
//! The transcript and protocol-private fields never enter SQLite.
use super::*;
pub(super) const DDL: &str = r#"
CREATE TABLE api_rounds(
    owner_id TEXT NOT NULL, space_id TEXT NOT NULL, task_id TEXT NOT NULL,
    round INTEGER NOT NULL CHECK(round BETWEEN 1 AND 6), request_hash TEXT NOT NULL CHECK(length(request_hash)=64),
    state TEXT NOT NULL CHECK(state IN ('claimed','tool','answer','failed','interrupted')),
    usage TEXT NOT NULL CHECK(json_valid(usage) AND json_type(usage)='object'),
    PRIMARY KEY(owner_id,space_id,task_id,round),
    UNIQUE(owner_id,task_id,request_hash),
    FOREIGN KEY(owner_id,task_id) REFERENCES personal_inference(owner_id,task_id),
    FOREIGN KEY(owner_id,space_id,task_id) REFERENCES personal_text(owner_id,space_id,task_id)
) STRICT;
CREATE TRIGGER api_round_keep BEFORE DELETE ON api_rounds
BEGIN SELECT RAISE(ABORT,'keep round receipt'); END;
CREATE TRIGGER api_round_fixed BEFORE UPDATE ON api_rounds
WHEN OLD.state<>'claimed' OR NEW.state='claimed' OR NEW.owner_id<>OLD.owner_id
 OR NEW.space_id<>OLD.space_id OR NEW.task_id<>OLD.task_id OR NEW.round<>OLD.round OR NEW.request_hash<>OLD.request_hash
BEGIN SELECT RAISE(ABORT,'closed round receipt'); END;
CREATE TRIGGER api_round_admit BEFORE INSERT ON api_rounds
WHEN NEW.state<>'claimed' OR NOT EXISTS(
 SELECT 1 FROM personal_inference i JOIN tasks t USING(owner_id,space_id,task_id)
 WHERE i.owner_id=NEW.owner_id AND i.space_id=NEW.space_id AND i.task_id=NEW.task_id
 AND i.status='running' AND t.state='running'
 AND json_extract(t.budget_json,'$.project_permit') IS NOT NULL
 AND NEW.round<=json_extract(t.budget_json,'$.max_model_attempts'))
 OR (NEW.round>1 AND NOT EXISTS(
 SELECT 1 FROM api_rounds a JOIN tool_journal j USING(owner_id,space_id,task_id)
 WHERE a.owner_id=NEW.owner_id AND a.space_id=NEW.space_id AND a.task_id=NEW.task_id AND a.round=NEW.round-1
 AND a.state='tool' AND j.step=a.round AND j.state='completed' AND j.turn_id=a.task_id))
BEGIN SELECT RAISE(ABORT,'round denied'); END;
"#;

pub struct Run<'a> {
    pub owner: &'a str,
    pub space: &'a str,
    pub session: &'a str,
    pub task: &'a str,
    pub permit: &'a str,
    pub preferences: &'a [String],
}
pub struct Challenge {
    execution: String,
    hash: String,
    proof: String,
}
fn one(update: rusqlite::Result<usize>) -> Result<()> {
    if update.map_err(db_error)? == 1 {
        Ok(())
    } else {
        Err(STALE)
    }
}
impl Run<'_> {
    pub fn check(&self, db: &Connection, now: i64) -> Result<()> {
        if !cloud::allowed(db, self.owner, self.space, self.session, self.permit)?
            || memory::remote(db, self.owner, self.space, self.session)? != self.preferences
        {
            return Err(DENIED);
        }
        let ok:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM tasks t
          JOIN personal_text p USING(owner_id,space_id,session_id,task_id)
          JOIN personal_inference i USING(owner_id,space_id,task_id)
          JOIN allowed_dispatches d USING(owner_id,space_id,task_id)
          WHERE t.owner_id=?1 AND t.space_id=?2 AND t.session_id=?3 AND t.task_id=?4 AND p.grant_revision=1
          AND t.privacy_mode='sync_to_platform' AND i.status='running' AND t.state='running'
          AND json_extract(t.budget_json,'$.project_permit')=?5
          AND i.created_at_ms<=?6 AND ?6<json_extract(t.budget_json,'$.deadline_ms'))",
          params![self.owner,self.space,self.session,self.task,self.permit,now],|r|r.get(0)).map_err(db_error)?;
        if ok {
            Ok(())
        } else {
            Err(DENIED)
        }
    }
    pub fn claim(&self, db: &mut Connection, round: u32, hash: &str, now: i64) -> Result<()> {
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        self.check(&tx, now)?;
        one(tx.execute(
            "INSERT INTO api_rounds VALUES(?,?,?,?,?,'claimed','{}')",
            params![self.owner, self.space, self.task, round, hash],
        ))?;
        event(
            &tx,
            self.owner,
            self.space,
            Some(self.task),
            &format!("api.request.{round}"),
            json!({"round":round,"hash":hash}),
        )?;
        tx.commit().map_err(db_error)
    }
    pub fn returned(
        &self,
        db: &mut Connection,
        round: u32,
        state: &str,
        usage: &Value,
    ) -> Result<()> {
        if !matches!(state, "failed" | "tool" | "answer") {
            return Err(INVALID);
        }
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        one(tx.execute("UPDATE api_rounds SET state=?,usage=? WHERE owner_id=? AND space_id=? AND task_id=? AND round=? AND state='claimed'",
            params![state,usage.to_string(),self.owner,self.space,self.task,round]))?;
        event(
            &tx,
            self.owner,
            self.space,
            Some(self.task),
            &format!("api.response.{round}"),
            json!({"round":round,"status":state,"usage":usage}),
        )?;
        tx.commit().map_err(db_error)
    }
    pub fn ask(
        &self,
        db: &mut Connection,
        round: u32,
        call: &Value,
        nonce: &str,
        now: i64,
    ) -> Result<Challenge> {
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        self.check(&tx, now)?;
        let id = call["id"].as_str().ok_or(INVALID)?;
        let name = call["name"].as_str().ok_or(INVALID)?;
        let args = call["arguments"].as_object().ok_or(INVALID)?;
        if !(1..=5).contains(&round)
            || id.is_empty()
            || id.len() > 256
            || nonce.len() != 32
            || !matches!(name, "calculate" | "text_stats" | "group_items")
        {
            return Err(DENIED);
        }
        let execution = digest(&(
            "tool_v1",
            self.owner,
            self.space,
            self.session,
            self.task,
            id,
        ));
        let hash = digest(&(&execution, round, name, args, self.permit));
        let proof = digest(&(&execution, &hash, nonce));
        let encoded = json!({"arguments":args,"step":round}).to_string();
        if encoded.len() > 8192 {
            return Err(DENIED);
        }
        // Only approved, pure computations over the same model's parameters.
        // Never read a local source or send a local journal document.
        one(tx.execute("INSERT INTO tool_journal(execution_id,owner_id,space_id,task_id,session_id,turn_id,step,tool_call_id,tool_name,tool_version,
                request_json,request_hash,policy_revision,idempotency_key,state,privacy_mode,scope_json)
            SELECT ?1,?2,?3,?4,?5,?4,?6,?7,?8,'1',?9,?10,1,?1,'pending_approval','sync_to_platform',t.scope_json
            FROM tasks t JOIN api_rounds a USING(owner_id,space_id,task_id)
            WHERE t.owner_id=?2 AND t.space_id=?3 AND t.task_id=?4 AND t.session_id=?5 AND a.round=?6 AND a.state='tool'
            AND NOT EXISTS(SELECT 1 FROM tool_journal WHERE owner_id=?2 AND space_id=?3 AND task_id=?4 AND step=?6)",
            params![execution,self.owner,self.space,self.task,self.session,round,id,name,encoded,hash]))?;
        one(tx.execute("INSERT INTO approvals(owner_id,space_id,approval_id,execution_id,actor_id,request_hash,policy_revision,challenge_hash,created_at_ms,expires_at_ms)
             VALUES(?1,?2,?3,?3,?1,?4,1,?5,?6,?6+120000)",params![self.owner,self.space,execution,hash,proof,now]))?;
        event(
            &tx,
            self.owner,
            self.space,
            Some(self.task),
            &format!("tool.ask.{round}"),
            json!({"tool":name,"hash":hash}),
        )?;
        tx.commit().map_err(db_error)?;
        Ok(Challenge {
            execution,
            hash,
            proof,
        })
    }
    pub fn decide(
        &self,
        db: &mut Connection,
        ch: &Challenge,
        accept: bool,
        now: i64,
    ) -> Result<()> {
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        if accept {
            self.check(&tx, now)?;
        }
        let state = if accept { "approved" } else { "denied" };
        one(tx.execute("UPDATE approvals SET state=?1,decided_at_ms=?2 WHERE owner_id=?3 AND space_id=?4 AND execution_id=?5
            AND challenge_hash=?6 AND request_hash=?7 AND state='pending' AND created_at_ms<=?2 AND expires_at_ms>?2
            AND EXISTS(SELECT 1 FROM tool_journal WHERE execution_id=?5 AND task_id=?8 AND session_id=?9 AND state='pending_approval')",
            params![state,now,self.owner,self.space,ch.execution,ch.proof,ch.hash,self.task,self.session]))?;
        if accept {
            one(tx.execute("UPDATE approvals SET state='consumed',consumed_at_ms=? WHERE execution_id=? AND state='approved'",params![now,ch.execution]))?;
        }
        one(tx.execute(
            "UPDATE tool_journal SET state=? WHERE execution_id=? AND state='pending_approval'",
            params![if accept { "dispatched" } else { "denied" }, ch.execution],
        ))?;
        event(
            &tx,
            self.owner,
            self.space,
            Some(self.task),
            &format!("tool.{state}.{}", ch.execution),
            json!({"request_hash":ch.hash}),
        )?;
        tx.commit().map_err(db_error)
    }
    pub fn complete(
        &self,
        db: &mut Connection,
        ch: Challenge,
        result: &Value,
        now: i64,
    ) -> Result<()> {
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        self.check(&tx, now)?;
        one(tx.execute("UPDATE tool_journal SET state='completed',result_json=?,result_hash=? WHERE owner_id=? AND space_id=? AND task_id=?
            AND session_id=? AND execution_id=? AND request_hash=? AND state='dispatched'",
            params![result.to_string(),digest(result),self.owner,self.space,self.task,self.session,ch.execution,ch.hash]))?;
        event(
            &tx,
            self.owner,
            self.space,
            Some(self.task),
            &format!("tool.completed.{}", ch.execution),
            json!({"result_hash":digest(result)}),
        )?;
        tx.commit().map_err(db_error)
    }
}

/// Runs in the root settlement transaction, including recovery after process loss.
/// A missing receipt means unknown usage, never a zero charge or a retry.
pub fn close(db: &Connection, owner: &str, space: &str, task: &str) -> Result<Option<Value>> {
    let ids = [owner, space, task];
    db.execute("UPDATE api_rounds SET state='interrupted' WHERE owner_id=? AND space_id=? AND task_id=? AND state='claimed'",ids).map_err(db_error)?;
    db.execute("UPDATE approvals SET state='invalidated' WHERE state IN ('pending','approved') AND execution_id IN
        (SELECT execution_id FROM tool_journal WHERE owner_id=? AND space_id=? AND task_id=?)",ids).map_err(db_error)?;
    db.execute("UPDATE tool_journal SET state=CASE WHEN state='dispatched' THEN 'interrupted' ELSE 'cancelled' END
         WHERE owner_id=? AND space_id=? AND task_id=? AND state IN ('pending_approval','planned','dispatched')",ids).map_err(db_error)?;
    let mut stmt=db.prepare("SELECT usage FROM api_rounds WHERE owner_id=? AND space_id=? AND task_id=? ORDER BY round").map_err(db_error)?;
    let rows = stmt
        .query_map(ids, |r| r.get::<_, String>(0))
        .map_err(db_error)?;
    let mut totals = [Some(0u64); 3];
    let mut rounds = 0;
    for row in rows {
        let data: Value = serde_json::from_str(&row.map_err(db_error)?).map_err(|_| DENIED)?;
        for (k, n) in ["input", "output", "total"].into_iter().zip(&mut totals) {
            *n = n.and_then(|v| v.checked_add(data[k].as_u64()?));
        }
        rounds += 1;
    }
    Ok((rounds > 0)
        .then(|| json!({"input":totals[0],"output":totals[1],"total":totals[2],"rounds":rounds})))
}
