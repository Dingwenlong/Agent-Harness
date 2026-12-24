//! The trusted owner executor serializes these operations with activation and
//! policy changes, inside Vault::with_core. No bridge command or sender here.
use agent_proto::digest;
#[cfg(test)]
use rusqlite::TransactionBehavior;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
#[cfg(test)]
use std::collections::HashSet;

type Result<T> = std::result::Result<T, &'static str>;
const DENIED: &str = "ERR_SCOPE_INVALID";
const CONFLICT: &str = "ERR_IDEMPOTENCY_CONFLICT";
const EXPIRED: &str = "ERR_EXPIRED";

fn storage(_: rusqlite::Error) -> &'static str {
    "ERR_STORAGE_UNAVAILABLE"
}

fn valid(id: &str) -> bool {
    (1..=96).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

// Frozen P0-A submission fixtures are never compiled into the desktop binary.
#[cfg(test)]
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Context {
    pub owner: String,
    pub init: String,
    pub instance_epoch: u64,
    pub session_epoch: u64,
    pub config_revision: u64,
    pub connection: String,
    pub window: String,
    pub document_epoch: u64,
}

/// A preview issued by the trusted front end for one new human message.
/// No caller-supplied sources, grants, credentials or model routes.
#[cfg(test)]
pub(super) struct Frozen {
    ctx: Context,
    task: String,
    intent: String,
    text: String,
    expires_ms: i64,
    deadline_ms: i64,
}

#[cfg(test)]
impl Frozen {
    pub fn new(
        ctx: Context,
        task: String,
        intent: String,
        text: String,
        expires_ms: i64,
        deadline_ms: i64,
    ) -> Result<Self> {
        if !valid(&task)
            || !valid(&intent)
            || text.trim().is_empty()
            || text.contains('\0')
            || text.len() > 64 * 1024
            || !(1..1_i64 << 53).contains(&expires_ms)
            || !(1..1_i64 << 53).contains(&deadline_ms)
        {
            return Err(DENIED);
        }
        Ok(Self {
            ctx,
            task,
            intent,
            text,
            expires_ms,
            deadline_ms,
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Receipt {
    pub projection_ref: String,
    pub projection_version: i64,
}

pub(super) struct Home<'a> {
    pub owner: &'a str,
    pub space: String,
    pub session: String,
    origin: String,
}

impl<'a> Home<'a> {
    pub(super) fn for_scope(db: &Connection, c: &'a super::ledger::Scope) -> Result<Self> {
        if let Some((space, sid)) = &c.project {
            let valid:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM session_heads h JOIN model_origin o USING(owner_id)
              WHERE h.owner_id=? AND h.space_id=? AND h.session_id=? AND o.init_id=?)",
                 params![c.owner,space,sid,c.init],|r|r.get(0)).map_err(storage)?;
            if !valid {
                return Err(DENIED);
            }
            return Ok(Self {
                owner: &c.owner,
                space: space.clone(),
                session: sid.clone(),
                origin: digest(&(&c.owner, "device")),
            });
        }
        if db
            .query_row("PRAGMA application_id", [], |r| r.get::<_, i64>(0))
            .map_err(storage)?
            == 0x4354534b
        {
            let (space,session)=db.query_row("SELECT legacy_space,legacy_session FROM model_origin WHERE profile_id=? AND init_id=? AND old_file IS NOT NULL",
              params![c.owner,c.init],|r|Ok((r.get(0)?,r.get(1)?))).map_err(storage)?;
            return Ok(Self {
                owner: &c.owner,
                space,
                session,
                origin: digest(&json!([c.init, "origin"])),
            });
        }
        Self::from_profile(db, &c.owner, &c.init)
    }
    #[cfg(test)]
    fn load(db: &Connection, c: &'a Context) -> Result<Self> {
        if ![&c.owner, &c.init, &c.connection, &c.window]
            .into_iter()
            .all(|s| valid(s))
            || [
                c.instance_epoch,
                c.session_epoch,
                c.config_revision,
                c.document_epoch,
            ]
            .iter()
            .any(|n| !(1..1_u64 << 53).contains(n))
        {
            return Err(DENIED);
        }
        Self::from_profile(db, &c.owner, &c.init)
    }

    pub(super) fn from_profile(db: &Connection, owner: &'a str, init: &str) -> Result<Self> {
        if !valid(owner) || !valid(init) {
            return Err(DENIED);
        }
        let h = Self {
            owner,
            space: digest(&json!([init, "space"])),
            session: digest(&json!([init, "session"])),
            origin: digest(&json!([init, "origin"])),
        };
        let allowed: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM personal_home h JOIN spaces w USING(owner_id,space_id)
             JOIN sessions s USING(owner_id,space_id,session_id) WHERE h.singleton=1
             AND h.owner_id=?1 AND h.init_operation_id=?2 AND w.operation_id=?2
             AND h.space_id=?3 AND h.session_id=?4 AND s.scope_json=?5
             AND w.deleted_at_ms IS NULL AND w.policy_revision=1 AND w.revision=1 AND w.profile_revision=1
             AND s.policy_revision=1 AND s.state='open' AND s.privacy_mode=w.privacy_mode
             AND w.privacy_mode='sync_to_platform')",
            params![h.owner, init, h.space, h.session, h.scope("sync_to_platform", json!([])).to_string()],
            |r|r.get(0)).map_err(storage)?;
        if !allowed {
            return Err(DENIED);
        }
        Ok(h)
    }

    pub(super) fn scope(&self, privacy: &str, refs: Value) -> Value {
        json!({"owner_id":self.owner, "source_spaces":[self.space], "source_refs":refs,
            "privacy_mode":privacy, "policy_revision":1})
    }

    pub(super) fn event(
        &self,
        db: &Connection,
        task: &str,
        kind: &str,
        payload: Value,
    ) -> Result<()> {
        let id = digest(&json!([{"owner_id":self.owner,"space_id":self.space},kind,task]));
        let scope = self.scope("local_only", json!([])).to_string();
        let body = payload.to_string();
        db.execute("INSERT INTO audit_logs(owner_id,space_id,audit_id,task_id,event_type,payload_json,privacy_mode,scope_json)
            VALUES(?1,?2,?3,?4,?5,?6,'local_only',?7)",params![self.owner,self.space,id,task,kind,body,scope]).map_err(storage)?;
        db.execute("INSERT INTO event_outbox(owner_id,space_id,event_id,event_type,payload_json,privacy_mode,scope_json,destination,audience)
            VALUES(?1,?2,?3,?4,?5,'local_only',?6,'local','personal')",params![self.owner,self.space,id,kind,body,scope]).map_err(storage)?;
        Ok(())
    }

    fn lookup(
        &self,
        db: &Connection,
        task: &str,
        expected: Option<(&str, &str, &str)>,
    ) -> Result<Receipt> {
        let (receipt, hash, operation, intent): (Receipt, String, String, String) = db.query_row(
            "SELECT p.projection_ref,p.projection_version,t.submit_hash,p.operation_key,p.intent_id
             FROM personal_text p JOIN tasks t USING(owner_id,space_id,task_id,session_id)
             JOIN messages m USING(owner_id,space_id,session_id,message_id)
             WHERE p.owner_id=?1 AND p.space_id=?2 AND p.session_id=?3 AND p.task_id=?4
             AND p.grant_revision=1 AND p.policy_revision=1 AND m.revision=1 AND m.deleted_at_ms IS NULL
             AND t.state='blocked' AND t.outcome='pending' AND t.scope_json=m.scope_json
             AND t.privacy_mode='sync_to_platform' AND m.privacy_mode=t.privacy_mode",
            params![self.owner, self.space, self.session, task],
            |r| Ok((
                Receipt { projection_ref: r.get(0)?, projection_version: r.get(1)? },
                r.get(2)?, r.get(3)?, r.get(4)?,
            )))
            .optional().map_err(storage)?.ok_or(DENIED)?;
        if expected.is_some_and(|e| e != (hash.as_str(), operation.as_str(), intent.as_str())) {
            return Err(CONFLICT);
        }
        Ok(receipt)
    }
}

/// A checked P0-A preview or an explicit P0-C one-shot authorization.
/// In both cases the caller owns the enclosing IMMEDIATE transaction.
pub(super) struct Submission<'a> {
    pub task: &'a str,
    pub operation: &'a str,
    pub intent: &'a str,
    pub text: &'a str,
    pub config: u64,
    pub expires_ms: i64,
}

impl Home<'_> {
    pub(super) fn insert(
        &self,
        tx: &Connection,
        item: Submission<'_>,
        budget: Value,
        now_ms: i64,
    ) -> Result<Receipt> {
        let h = self;
        let task = item.task;
        let operation = item.operation;
        let msg = digest(&json!([h.owner, task, "input"]));
        let source =
            json!({"space_id":h.space,"resource_ref":msg,"revision":1,"policy_revision":1});
        let mut criterion = json!({"criterion_id":"answer","kind":"human","required":true,
            "rule":{"prompt":"是否接受该任务的交付结果？"}});
        let profile = digest(
            &json!({"task_mode":"work","revision":1,"prompt_ref":"plain@1",
            "context_rule":"one-human","tool_set_ref":"empty","environment_rule":"none",
            "acceptance_template":"human@1","recall_rule":"none","layout_ref":"text@1"}),
        );
        let binding = json!({"task_mode":"work","space_revision":1,"profile_revision":1,"profile_digest":profile});
        // Only fixed ASCII object keys, strings, booleans and JS-safe integers.
        let mut request = json!({"space_id":h.space,"session_id":h.session,"task_id":task,
            "task_mode":"work","goal":item.text,"acceptance":{"criteria":[criterion]},
            "source_refs":[source],"knowledge_refs":[],"expected_space_revision":1,"expected_profile_revision":1});
        request["preview_digest"] = json!(digest(&json!([
            request,
            binding,
            "space_reasoning",
            budget,
            item.config
        ])));
        let hash = digest(&request);
        let expected = Some((hash.as_str(), operation, item.intent));
        let prior: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE owner_id=?1 AND space_id=?2 AND task_id=?3)",
            params![h.owner, h.space, task], |r| r.get(0)).map_err(storage)?;
        if prior {
            return h.lookup(tx, task, expected);
        }
        if now_ms <= 0 || now_ms >= item.expires_ms {
            return Err(EXPIRED);
        }
        let used: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM personal_text
            WHERE owner_id=?1 AND (operation_key=?2 OR intent_id=?3))",
                params![h.owner, operation, item.intent],
                |r| r.get(0),
            )
            .map_err(storage)?;
        if used {
            return Err(CONFLICT);
        }

        let scope = h.scope("sync_to_platform", json!([source]));
        let encoded = scope.to_string();
        criterion["scope"] = scope.clone();
        let acceptance = json!({"revision":1,"scope":scope,"criteria":[criterion]});
        tx.execute("INSERT INTO messages(owner_id,space_id,session_id,message_id,turn_id,ordinal,role,body_json,
            operation_id,origin_device_id,privacy_mode,scope_json)
            VALUES(?1,?2,?3,?4,?5,(SELECT coalesce(max(ordinal),0)+1 FROM messages
                WHERE owner_id=?1 AND space_id=?2 AND session_id=?3),'human',?6,?4,?7,'sync_to_platform',?8)",
            params![h.owner,h.space,h.session,msg,digest(&json!(["turn",msg])),
                json!({"text":item.text}).to_string(),h.origin,encoded]).map_err(storage)?;
        tx.execute(
            "INSERT INTO tasks(owner_id,space_id,session_id,task_id,root_space_id,root_task_id,
            submit_hash,goal,state,outcome,acceptance_json,budget_json,privacy_mode,scope_json,grant_json)
            VALUES(?1,?2,?3,?4,?2,?4,?5,?6,'blocked','pending',?7,?8,'sync_to_platform',?9,
                CASE (SELECT application_id FROM pragma_application_id) WHEN 0x4354534b THEN json_object('writer_protocol',4) ELSE '{}' END)",
            params![
                h.owner,
                h.space,
                h.session,
                task,
                hash,
                item.text,
                acceptance.to_string(),
                budget.to_string(),
                encoded
            ],
        )
        .map_err(storage)?;
        let projection = digest(&json!(["projection",{"owner_id":h.owner,"space_id":h.space,
            "session_id":h.session,"task_id":task}]));
        tx.execute("INSERT INTO personal_text(owner_id,space_id,session_id,task_id,message_id,operation_key,
            intent_id,projection_ref,projection_version,task_mode,purpose,space_revision,profile_revision,profile_digest,policy_revision)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?8,1,'work','space_reasoning',1,1,?9,1)",
            params![h.owner, h.space, h.session, task, msg, operation, item.intent, projection, profile]).map_err(storage)?;
        h.event(
            tx,
            task,
            "task.acceptance",
            json!({"projection_ref":projection,"revision":1,
            "acceptance_digest":digest(&acceptance)}),
        )?;
        h.lookup(tx, task, expected)
    }
}

/// Keep the fence for the lifetime of the owner executor. An aborted revoke
/// stays fenced until its durable retry. A reopened store rechecks each grant.
#[cfg(test)]
#[derive(Default)]
pub(super) struct Tasks {
    fenced: HashSet<(String, String)>,
}

#[cfg(test)]
impl Tasks {
    fn guard(&self, active: &Context, item: &Frozen) -> Result<()> {
        if active != &item.ctx
            || self
                .fenced
                .contains(&(active.owner.clone(), item.task.clone()))
        {
            return Err(DENIED);
        }
        Ok(())
    }

    pub fn projection(
        &self,
        db: &mut Connection,
        active: &Context,
        item: &Frozen,
    ) -> Result<Receipt> {
        self.guard(active, item)?;
        let tx = db.transaction().map_err(storage)?;
        let h = Home::load(&tx, active)?;
        let receipt = h.lookup(&tx, &item.task, None)?;
        tx.commit().map_err(storage)?;
        Ok(receipt)
    }

    pub fn submit(
        &self,
        db: &mut Connection,
        active: &Context,
        item: &Frozen,
        operation: &str,
        now_ms: i64,
    ) -> Result<Receipt> {
        self.guard(active, item)?;
        if !valid(operation) {
            return Err(DENIED);
        }
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage)?;
        let h = Home::load(&tx, active)?;
        let budget = json!({"version":"personal_text_v1","max_model_attempts":1,"attempts":{},
            "enforcement":"local_guard","max_total_tokens":2048,"deadline_ms":item.deadline_ms});
        let receipt = h.insert(
            &tx,
            Submission {
                task: &item.task,
                text: &item.text,
                intent: &item.intent,
                operation,
                config: active.config_revision,
                expires_ms: item.expires_ms.min(item.deadline_ms),
            },
            budget,
            now_ms,
        )?;
        tx.commit().map_err(storage)?;
        Ok(receipt)
    }

    pub fn revoke(&mut self, db: &mut Connection, active: &Context, item: &Frozen) -> Result<()> {
        if active != &item.ctx {
            return Err(DENIED);
        }
        // Block access even if BEGIN itself fails (locked or full database).
        let key = (active.owner.clone(), item.task.clone());
        self.fenced.insert(key.clone());
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage)?;
        let h = Home::load(&tx, active)?;
        let changed = tx
            .execute(
                "UPDATE personal_text SET grant_revision=2 WHERE owner_id=?1
            AND space_id=?2 AND session_id=?3 AND task_id=?4 AND grant_revision=1",
                params![h.owner, h.space, h.session, item.task],
            )
            .map_err(storage)?;
        if changed == 1 {
            h.event(
                &tx,
                &item.task,
                "personal.revoked",
                json!({"grant_revision":2}),
            )?;
        } else {
            let done: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM personal_text WHERE owner_id=?1
                AND space_id=?2 AND session_id=?3 AND task_id=?4 AND grant_revision=2)",
                    params![h.owner, h.space, h.session, item.task],
                    |r| r.get(0),
                )
                .map_err(storage)?;
            if !done {
                return Err(DENIED);
            }
        }
        tx.commit().map_err(storage)?;
        self.fenced.remove(&key);
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::personal) fn fixture() -> (Connection, Context, Tasks) {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!(
            "../../../agent-storage/migrations/001-base.sql"
        ))
        .unwrap();
        db.execute_batch(include_str!(
            "../../../agent-storage/migrations/002-review.sql"
        ))
        .unwrap();
        db.execute_batch(include_str!("vault/core.sql")).unwrap();
        let c = Context {
            owner: "owner".into(),
            init: "init".into(),
            connection: "pipe".into(),
            window: "main".into(),
            instance_epoch: 1,
            session_epoch: 1,
            config_revision: 1,
            document_epoch: 1,
        };
        let space = digest(&json!([c.init, "space"]));
        let session = digest(&json!([c.init, "session"]));
        let scope = json!({"owner_id":c.owner,"source_spaces":[space],"source_refs":[],
            "privacy_mode":"sync_to_platform","policy_revision":1});
        db.execute("INSERT INTO spaces(owner_id,space_id,privacy_mode,manifest_json,
            operation_id,origin_device_id,profile_revision) VALUES(?1,?2,'sync_to_platform','{}',?3,'fixture',1)",
            params![c.owner,space,c.init]).unwrap();
        db.execute(
            "INSERT INTO sessions(owner_id,space_id,session_id,privacy_mode,scope_json)
            VALUES(?1,?2,?3,'sync_to_platform',?4)",
            params![c.owner, space, session, scope.to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO personal_home(singleton,owner_id,space_id,session_id,init_operation_id)
            VALUES(1,?1,?2,?3,?4)",
            params![c.owner, space, session, c.init],
        )
        .unwrap();
        (db, c, Tasks::default())
    }

    fn preview(c: &Context, task: &str, intent: &str) -> Frozen {
        Frozen::new(
            c.clone(),
            task.into(),
            intent.into(),
            "新的私有测试任务".into(),
            1000,
            2000,
        )
        .unwrap()
    }

    fn count(db: &Connection, sql: &str) -> i64 {
        db.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn frozen_submission_is_atomic_and_replays_without_reallocating() {
        let (mut db, c, repo) = fixture();
        let item = preview(&c, "t1", "i1");
        assert_eq!(repo.submit(&mut db, &c, &item, "op", 1000), Err(EXPIRED));
        db.execute_batch(
            "CREATE TEMP TRIGGER stop_insert BEFORE INSERT ON main.event_outbox
            BEGIN SELECT RAISE(ABORT,'write fault'); END;",
        )
        .unwrap();
        assert_eq!(
            repo.submit(&mut db, &c, &item, "op", 500),
            Err("ERR_STORAGE_UNAVAILABLE")
        );
        for field in [
            "tasks",
            "messages",
            "audit_logs",
            "personal_text",
            "event_outbox",
        ] {
            assert_eq!(count(&db, &format!("SELECT count(*) FROM {field}")), 0);
        }
        db.execute_batch("DROP TRIGGER temp.stop_insert;").unwrap();
        let r = repo.submit(&mut db, &c, &item, "op", 500).unwrap();
        assert_eq!(r, repo.submit(&mut db, &c, &item, "op", 3000).unwrap());
        assert_eq!(r, repo.projection(&mut db, &c, &item).unwrap());
        assert_eq!(repo.submit(&mut db, &c, &item, "other", 500), Err(CONFLICT));
        let mut changed = preview(&c, "t1", "i1");
        changed.text.push('x');
        assert_eq!(repo.submit(&mut db, &c, &changed, "op", 500), Err(CONFLICT));
        assert_eq!(
            repo.submit(&mut db, &c, &preview(&c, "t2", "i1"), "other", 500),
            Err(CONFLICT)
        );
        assert_eq!(
            repo.submit(&mut db, &c, &preview(&c, "t2", "i2"), "op", 500),
            Err(CONFLICT)
        );
        assert_eq!(count(&db,"SELECT count(*) FROM tasks WHERE state='blocked' AND outcome='pending'
            AND grant_json='{}' AND review_json IS NULL AND json_extract(budget_json,'$.max_model_attempts')=1
            AND json_extract(budget_json,'$.attempts')='{}'"),1);
        assert_eq!(count(&db, "SELECT count(*) FROM tool_journal"), 0);
        assert_eq!(count(&db, "SELECT count(*) FROM messages"), 1);
        assert!(db.execute("UPDATE tasks SET state='running'", []).is_err());
    }

    #[test]
    fn wrong_owner_or_stale_context_denied_before_replay() {
        let (mut db, c, mut repo) = fixture();
        let item = preview(&c, "t1", "i1");
        repo.submit(&mut db, &c, &item, "op", 100).unwrap();
        let mutations: &[fn(&mut Context)] = &[
            |x| x.owner.push('x'),
            |x| x.init.push('x'),
            |x| x.session_epoch += 1,
            |x| x.instance_epoch += 1,
            |x| x.document_epoch += 1,
            |x| x.connection.push('x'),
            |x| x.window.push('x'),
            |x| x.config_revision += 1,
        ];
        for mutate in mutations {
            let mut stale = c.clone();
            mutate(&mut stale);
            assert_eq!(repo.submit(&mut db, &stale, &item, "op", 100), Err(DENIED));
            assert_eq!(repo.projection(&mut db, &stale, &item), Err(DENIED));
            assert_eq!(repo.revoke(&mut db, &stale, &item), Err(DENIED));
        }
        let mut other = c.clone();
        other.owner.push('x');
        assert_eq!(
            repo.submit(&mut db, &other, &preview(&other, "t1", "i1"), "op", 100),
            Err(DENIED)
        );
        db.execute("UPDATE sessions SET policy_revision=2", [])
            .unwrap();
        assert_eq!(repo.submit(&mut db, &c, &item, "op", 100), Err(DENIED));
    }

    #[test]
    fn failed_revoke_fences_until_durable_retry_and_never_exports_text() {
        let (mut db, c, mut repo) = fixture();
        let first = preview(&c, "t1", "i1");
        let second = preview(&c, "t2", "i2");
        repo.submit(&mut db, &c, &first, "op", 100).unwrap();
        let other = repo.submit(&mut db, &c, &second, "other", 100).unwrap();
        db.execute_batch(
            "CREATE TEMP TRIGGER stop_audit BEFORE INSERT ON main.audit_logs
            BEGIN SELECT RAISE(ABORT,'audit fault'); END;",
        )
        .unwrap();
        assert!(repo.revoke(&mut db, &c, &first).is_err());
        assert_eq!(
            count(
                &db,
                "SELECT grant_revision FROM personal_text WHERE task_id='t1'"
            ),
            1
        );
        assert_eq!(repo.projection(&mut db, &c, &first), Err(DENIED));
        db.execute_batch("DROP TRIGGER temp.stop_audit;").unwrap();
        repo.revoke(&mut db, &c, &first).unwrap();
        repo.revoke(&mut db, &c, &first).unwrap();
        let reopened = Tasks::default();
        assert_eq!(reopened.submit(&mut db, &c, &first, "op", 100), Err(DENIED));
        assert_eq!(reopened.projection(&mut db, &c, &second).unwrap(), other);
        assert!(db
            .execute("UPDATE personal_text SET grant_revision=1", [])
            .is_err());
        for table in ["audit_logs", "event_outbox"] {
            let sql=format!("SELECT count(*) FROM {table} WHERE privacy_mode='local_only' AND instr(payload_json,?1)=0");
            assert_eq!(
                db.query_row(&sql, [&first.text], |r| r.get::<_, i64>(0))
                    .unwrap(),
                3
            );
        }
        assert_eq!(
            count(
                &db,
                "SELECT count(*) FROM event_outbox WHERE destination<>'local'"
            ),
            0
        );
    }
}
