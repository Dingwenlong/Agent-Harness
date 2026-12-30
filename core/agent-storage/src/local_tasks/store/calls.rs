//! One inference reservation may contain up to six metered HTTP exchanges.
//! The transcript and protocol-private fields never enter SQLite.
pub use super::bots::model_assignment::Member;
use super::*;
use crate::local_tasks::authority::ExecutionAuthority;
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
    pub authority: &'a ExecutionAuthority,
    pub owner: &'a str,
    pub space: &'a str,
    pub session: &'a str,
    pub task: &'a str,
    pub permit: &'a str,
    pub preferences: &'a [String],
    pub preference_digest: &'a str,
}
/// An explicit draft can name pure tools. Every use needs its own native
/// approval. There is no projected read or batch capability on this interface.
pub struct MemberRun<'a, 'b> {
    run: &'a Run<'b>,
    proof: &'a Member,
}
impl MemberRun<'_, '_> {
    pub fn check(&self, db: &Connection, now: i64) -> Result<()> {
        self.run.check_bound(db, now, Some(self.proof))
    }
    /// The host must supply a verified upper bound for this request,
    /// never the renderer's estimate or the project's remaining budget.
    pub fn claim(
        &self,
        db: &mut Connection,
        round: u32,
        hash: &str,
        current_route: &Value,
        quote: (&str, u64),
        now: i64,
    ) -> Result<()> {
        if !self.proof.matches_credential(current_route) {
            return Err(DENIED);
        }
        self.run
            .claim_bound(db, round, hash, now, Some((self.proof, quote)))
    }
    pub fn ask(
        &self,
        db: &mut Connection,
        round: u32,
        call: &Value,
        nonce: &str,
        now: i64,
    ) -> Result<Challenge> {
        self.run.authorize_bound(
            db,
            round,
            call,
            nonce,
            now,
            Approval::Ask {
                projection: &digest(&"arguments_only"),
                result: None,
            },
            Some(self.proof),
        )
    }
    pub fn decide(
        &self,
        db: &mut Connection,
        ch: &Challenge,
        accept: bool,
        now: i64,
    ) -> Result<()> {
        self.run.decide_bound(db, ch, accept, now, Some(self.proof))
    }
    pub fn complete(
        &self,
        db: &mut Connection,
        ch: Challenge,
        result: &Value,
        now: i64,
    ) -> Result<()> {
        self.run
            .complete_bound(db, ch, result, now, Some(self.proof))
    }
    pub fn returned(
        &self,
        db: &mut Connection,
        round: u32,
        state: &str,
        usage: &Value,
    ) -> Result<()> {
        // Only the provider's numeric meter enters the audit and round
        // receipt. Missing fields remain unknown, including on failure.
        let usage = json!({
            "input":usage["input"].as_u64(),"output":usage["output"].as_u64(),
            "total":usage["total"].as_u64(),"cost_micros":usage["cost_micros"].as_u64(),
            "currency":usage["currency"].as_str().filter(|s|s.len()==3&&s.bytes().all(|b|b.is_ascii_uppercase()))
        });
        self.run
            .returned_bound(db, round, state, &usage, Some(self.proof))
    }
}
/// Set by the kernel after intersecting the user's one-root selection with
/// the live grant. A batch decision cannot authorize a projected read.
pub enum Approval<'a> {
    Ask {
        projection: &'a str,
        result: Option<&'a Value>,
    },
    Batch {
        projection: &'a str,
    },
}
pub struct Challenge {
    delegation: Option<String>,
    execution: String,
    hash: String,
    proof: String,
    round: u32,
    binding: String,
    result: Option<String>,
    batch: bool,
}
fn allowed_tool(member: &Member, name: &str) -> bool {
    matches!(
        name,
        "calculate" | "text_stats" | "group_items" | "tool_search"
    ) && member
        .tools()
        .as_array()
        .is_some_and(|v| v.iter().any(|n| n == name))
}
fn one(update: rusqlite::Result<usize>) -> Result<()> {
    if update.map_err(db_error)? == 1 {
        Ok(())
    } else {
        Err(STALE)
    }
}
impl<'b> Run<'b> {
    pub fn member<'a>(&'a self, proof: &'a Member) -> MemberRun<'a, 'b> {
        MemberRun { run: self, proof }
    }
    fn matches(&self, proof: &Member) -> Result<()> {
        if !proof.same_root(self.owner, self.space, self.session, self.task)
            || !proof.same_connection(self.authority)
            || !proof.api()
            || proof.permit() != self.permit
            || !self.preferences.is_empty()
            || !self.preference_digest.is_empty()
        {
            return Err(DENIED);
        }
        Ok(())
    }
    fn commit_claim(&self, tx: rusqlite::Transaction<'_>) -> Result<()> {
        let key = self
            .authority
            .key(self.owner, self.space, self.task, self.task, self.task)
            .session(self.session);
        self.authority
            .authorize(&key, || tx.commit().map_err(db_error))
    }
    pub fn check(&self, db: &Connection, now: i64) -> Result<()> {
        self.check_bound(db, now, None)
    }
    fn check_bound(&self, db: &Connection, now: i64, proof: Option<&Member>) -> Result<()> {
        // Ordinary API calls do not carry a member claim. A live dispatch
        // gate alone cannot authorize a new round or tool on a delegated root.
        if let Some(member) = proof {
            self.matches(member)?;
            member.current(db, now)?;
        } else {
            if bots::assignment::reserved(db, self.owner, self.space, self.task)? {
                return Err(DENIED);
            }
            let (selected, binding) =
                memory::remote_projection(db, self.owner, self.space, self.session)?;
            if !cloud::allowed(db, self.owner, self.space, self.session, self.permit)?
                || selected != self.preferences
                || binding != self.preference_digest
            {
                return Err(DENIED);
            }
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
        self.claim_bound(db, round, hash, now, None)
    }
    fn claim_bound(
        &self,
        db: &mut Connection,
        round: u32,
        hash: &str,
        now: i64,
        offer: Option<(&Member, (&str, u64))>,
    ) -> Result<()> {
        let _resources = offer
            .is_none()
            .then(|| gateway::prefetch(db, self.owner, self.space))
            .transpose()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        self.check_bound(&tx, now, offer.map(|v| v.0))?;
        let mut data = json!({"round":round,"hash":hash});
        if let Some((member, (currency, max))) = offer {
            member.can_spend(&tx)?;
            if !(1..=6).contains(&round)
                || !agent_proto::local_tasks::hex(hash, 64)
                || member.budget()["currency"] != currency
                || max == 0
                || max > member.remaining_micros(&tx)?
            {
                return Err(DENIED);
            }
            if round > 1 {
                self.completed_tool(&tx, member, round - 1)?;
            }
            data["currency"] = json!(currency);
            data["max_cost_micros"] = json!(max);
        }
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
            data,
        )?;
        if let Some((member, _)) = offer {
            member.authorized(|| tx.commit().map_err(db_error))
        } else {
            self.commit_claim(tx)
        }
    }
    pub fn returned(
        &self,
        db: &mut Connection,
        round: u32,
        state: &str,
        usage: &Value,
    ) -> Result<()> {
        self.returned_bound(db, round, state, usage, None)
    }
    fn returned_bound(
        &self,
        db: &mut Connection,
        round: u32,
        state: &str,
        usage: &Value,
        proof: Option<&Member>,
    ) -> Result<()> {
        if !matches!(state, "failed" | "tool" | "answer") {
            return Err(INVALID);
        }
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        if let Some(member) = proof {
            self.matches(member)?;
            member.settlement(&tx, Some(round))?;
        } else if bots::assignment::reserved(&tx, self.owner, self.space, self.task)? {
            return Err(DENIED);
        }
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
    // Claiming a tool is useful only when another model action can consume
    // its result. Verify the preceding model reservation again on approval.
    fn tool_turn(&self, db: &Connection, member: &Member, step: u32) -> Result<()> {
        member.can_spend(db)?;
        let eligible:bool=db.query_row("SELECT EXISTS(
            SELECT 1 FROM assignment a
            JOIN api_rounds r USING(owner_id,space_id,task_id)
            JOIN assignment_attempt x USING(owner_id,space_id,assignment_id)
            WHERE a.owner_id=?1 AND a.space_id=?2 AND a.task_id=?3 AND a.session_id=?4
              AND a.kind='bot_model' AND r.round=?5 AND r.state='tool'
              AND x.generation=1 AND x.call_kind='round' AND x.round=r.round
              AND x.execution_key=r.task_id AND x.request_hash=r.request_hash
              AND a.max_attempts>1+(SELECT count(*) FROM assignment_attempt t
                  WHERE t.owner_id=a.owner_id AND t.space_id=a.space_id AND t.assignment_id=a.assignment_id))",
            params![self.owner,self.space,self.task,self.session,step],|r|r.get(0)).map_err(db_error)?;
        if !eligible {
            return Err(DENIED);
        }
        Ok(())
    }
    // Validate both reverse links. A completed journal row alone cannot
    // authorize a follow-up HTTP request on a delegated root.
    fn completed_tool(&self, db: &Connection, member: &Member, step: u32) -> Result<()> {
        let (name,receipt,hash):(String,String,String)=db.query_row(
            "SELECT j.tool_name,j.result_json,j.result_hash FROM assignment a
             JOIN api_rounds r USING(owner_id,space_id,task_id)
             JOIN tool_journal j USING(owner_id,space_id,task_id,session_id)
             JOIN assignment_attempt x USING(owner_id,space_id,assignment_id)
             JOIN assignment_attempt y USING(owner_id,space_id,assignment_id)
             JOIN approvals p ON p.owner_id=j.owner_id AND p.space_id=j.space_id
                 AND p.execution_id=j.execution_id AND p.request_hash=j.request_hash
             WHERE a.owner_id=?1 AND a.space_id=?2 AND a.session_id=?3 AND a.task_id=?4
               AND a.kind='bot_model' AND r.round=?5 AND r.state='tool'
               AND j.step=r.round AND j.turn_id=r.task_id AND j.state='completed' AND j.tool_version='1'
               AND p.actor_id=a.owner_id AND p.state='consumed'
               AND json_extract(j.request_json,'$.approval_source')='native_ask'
               AND json_extract(j.request_json,'$.projection')=?6
               AND json_extract(j.request_json,'$.binding')=?7
               AND x.call_kind='round' AND x.generation=1 AND x.round=r.round
               AND x.execution_key=r.task_id AND x.request_hash=r.request_hash
               AND y.call_kind='tool' AND y.generation=1 AND y.round=0
               AND y.execution_key=j.execution_id AND y.request_hash=j.request_hash",
            params![self.owner,self.space,self.session,self.task,step,digest(&"arguments_only"),self.binding(db,step)?],
            |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(db_error)?.ok_or(DENIED)?;
        let value: Value = serde_json::from_str(&receipt).map_err(|_| DENIED)?;
        if !allowed_tool(member, &name)
            || digest(&value) != hash
            || !value["disclosure_digest"]
                .as_str()
                .is_some_and(|v| agent_proto::local_tasks::hex(v, 64))
        {
            return Err(DENIED);
        }
        Ok(())
    }
    fn binding(&self, db: &Connection, round: u32) -> Result<String> {
        let context:(String,String,i64,String,i64)=db.query_row(
            "SELECT a.request_hash,i.model,i.config_revision,i.request_digest,json_extract(t.budget_json,'$.deadline_ms')
              FROM tasks t JOIN personal_inference i USING(owner_id,space_id,task_id)
              JOIN api_rounds a USING(owner_id,space_id,task_id)
              WHERE t.owner_id=? AND t.space_id=? AND t.session_id=? AND t.task_id=? AND a.round=? AND a.state='tool'",
              params![self.owner,self.space,self.session,self.task,round],
              |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).map_err(|_|STALE)?;
        Ok(digest(&(
            self.owner,
            self.space,
            self.session,
            self.task,
            self.permit,
            self.preference_digest,
            context,
        )))
    }
    pub fn ask(
        &self,
        db: &mut Connection,
        round: u32,
        call: &Value,
        nonce: &str,
        now: i64,
    ) -> Result<Challenge> {
        self.authorize(
            db,
            round,
            call,
            nonce,
            now,
            Approval::Ask {
                projection: &digest(&"arguments_only"),
                result: None,
            },
        )
    }
    pub fn authorize(
        &self,
        db: &mut Connection,
        round: u32,
        call: &Value,
        nonce: &str,
        now: i64,
        approval: Approval<'_>,
    ) -> Result<Challenge> {
        self.authorize_bound(db, round, call, nonce, now, approval, None)
    }
    fn authorize_bound(
        &self,
        db: &mut Connection,
        round: u32,
        call: &Value,
        nonce: &str,
        now: i64,
        approval: Approval<'_>,
        member: Option<&Member>,
    ) -> Result<Challenge> {
        let _resources = member
            .is_none()
            .then(|| gateway::prefetch(db, self.owner, self.space))
            .transpose()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        self.check_bound(&tx, now, member)?;
        let id = call["id"].as_str().ok_or(INVALID)?;
        let name = call["name"].as_str().ok_or(INVALID)?;
        let args = call["arguments"].as_object().ok_or(INVALID)?;
        let (projection, result, batch) = match approval {
            Approval::Ask { projection, result } => (projection, result.map(digest), false),
            Approval::Batch { projection } => (projection, None, true),
        };
        let projected = matches!(name, "file_excerpt" | "list_directory" | "knowledge_search");
        if let Some(m) = member {
            self.tool_turn(&tx, m, round)?;
            if batch
                || projected
                || !allowed_tool(m, name)
                || projection != digest(&"arguments_only")
            {
                return Err(DENIED);
            }
        }
        if !(1..=5).contains(&round)
            || id.is_empty()
            || id.len() > 256
            || nonce.len() != 32
            || !nonce.bytes().all(|c| c.is_ascii_hexdigit())
            || call["arguments"].to_string().len() > 5000
            || !matches!(
                name,
                "calculate" | "text_stats" | "group_items" | "tool_search"
            ) && !projected
            || projected != result.is_some()
            || projection.len() != 64
            || !projection.bytes().all(|c| c.is_ascii_hexdigit())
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
        let binding = self.binding(&tx, round)?;
        let source = if batch { "batch_allow" } else { "native_ask" };
        let hash = digest(&(
            &execution, round, name, args, &binding, source, projection, &result,
        ));
        let proof = digest(&(&execution, &hash, nonce));
        let encoded = json!({"arguments_digest":digest(args),"step":round,"approval_source":source,
            "projection":projection,"binding":binding,"result_digest":result})
        .to_string();
        if encoded.len() > 8192 {
            return Err(DENIED);
        }
        // Local-only hits and document bodies are never part of the journal.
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
            &format!("tool.{}.{round}", if batch { "allow" } else { "ask" }),
            json!({"tool":name,"hash":hash,"approval_source":source}),
        )?;
        if let Some(m) = member {
            m.authorized(|| tx.commit().map_err(db_error))?;
        } else {
            self.commit_claim(tx)?;
        }
        Ok(Challenge {
            delegation: member.map(|m| m.key().run_ref),
            execution,
            hash,
            proof,
            round,
            binding,
            result,
            batch,
        })
    }
    pub fn decide(
        &self,
        db: &mut Connection,
        ch: &Challenge,
        accept: bool,
        now: i64,
    ) -> Result<()> {
        self.decide_bound(db, ch, accept, now, None)
    }
    fn decide_bound(
        &self,
        db: &mut Connection,
        ch: &Challenge,
        accept: bool,
        now: i64,
        member: Option<&Member>,
    ) -> Result<()> {
        if member.map(|m| m.key().run_ref) != ch.delegation {
            return Err(DENIED);
        }
        if let Some(m) = member {
            self.matches(m)?;
        }
        let _resources = (accept && member.is_none())
            .then(|| gateway::prefetch(db, self.owner, self.space))
            .transpose()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        if accept {
            self.check_bound(&tx, now, member)?;
            if let Some(m) = member {
                self.tool_turn(&tx, m, ch.round)?;
            }
            if self.binding(&tx, ch.round)? != ch.binding {
                return Err(STALE);
            }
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
            json!({"request_hash":ch.hash,"approval_source":if ch.batch{"batch_allow"}else{"native_ask"}}),
        )?;
        if let (true, Some(m)) = (accept, member) {
            m.authorized(|| tx.commit().map_err(db_error))
        } else if accept {
            self.commit_claim(tx)
        } else {
            tx.commit().map_err(db_error)
        }
    }
    pub fn complete(
        &self,
        db: &mut Connection,
        ch: Challenge,
        result: &Value,
        now: i64,
    ) -> Result<()> {
        self.complete_bound(db, ch, result, now, None)
    }
    fn complete_bound(
        &self,
        db: &mut Connection,
        ch: Challenge,
        result: &Value,
        now: i64,
        member: Option<&Member>,
    ) -> Result<()> {
        if member.map(|m| m.key().run_ref) != ch.delegation {
            return Err(DENIED);
        }
        let _resources = member
            .is_none()
            .then(|| gateway::prefetch(db, self.owner, self.space))
            .transpose()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        if let Some(m) = member {
            self.matches(m)?;
            m.settlement(&tx, None)?;
        } else {
            self.check(&tx, now)?;
        }
        if self.binding(&tx, ch.round)? != ch.binding {
            return Err(STALE);
        }
        let receipt;
        let result = if member.is_some() {
            // A late completion can settle the original key after hold or
            // revocation. It cannot disclose the tool result or start a call.
            receipt = json!({"disclosure_digest":digest(result)});
            &receipt
        } else if let Some(expected) = ch.result {
            if digest(result) != expected {
                return Err(STALE);
            }
            receipt = json!({"disclosure_digest":expected});
            &receipt
        } else {
            result
        };
        one(tx.execute("UPDATE tool_journal SET state='completed',result_json=?,result_hash=? WHERE owner_id=? AND space_id=? AND task_id=?
            AND session_id=? AND execution_id=? AND request_hash=? AND state='dispatched'",
            params![result.to_string(),digest(result),self.owner,self.space,self.task,self.session,ch.execution,ch.hash]))?;
        if let Some(m) = member {
            self.completed_tool(&tx, m, ch.round)?;
        }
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
