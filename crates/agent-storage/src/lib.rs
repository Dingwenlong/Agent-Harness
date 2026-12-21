//! SQLite task persistence. No model calls take place inside a transaction.
pub mod local_tasks;
pub mod project;
pub mod studio;
use agent_proto::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::{json, Value};
use std::path::Path;

const SCHEMA: &str = include_str!("../../../docs/v2/phase-1/schema.sql");
const UPGRADE: &str = include_str!("../migrations/002-review.sql");

fn db(error: impl std::fmt::Display) -> Error {
    Error::Storage(error.to_string())
}

pub struct Store {
    connection: Connection,
    owner: Id,
}

impl Store {
    pub fn memory(owner: &str) -> Result<Self> {
        Self::open(":memory:", owner)
    }

    pub fn open(path: impl AsRef<Path>, owner: &str) -> Result<Self> {
        if owner.trim().is_empty() {
            return Err(Error::Denied);
        }
        let mut connection = Connection::open(path).map_err(db)?;
        connection
            .execute_batch(
                "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON; PRAGMA synchronous=FULL;",
            )
            .map_err(db)?;
        let version: i64 = connection
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(db)?;
        match version {
            0 => {
                let count: i64 = connection
                    .query_row(
                        "SELECT count(*) FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'",
                        [],
                        |r| r.get(0),
                    )
                    .map_err(db)?;
                if count != 0 {
                    return Err(Error::Invalid);
                }
                connection.execute_batch(SCHEMA).map_err(db)?;
            }
            1 | 2 => {}
            _ => return Err(Error::Invalid),
        }
        let valid:bool=connection.query_row(
            "SELECT (SELECT count(*) FROM pragma_table_list WHERE strict=1 AND schema='main')=15
             AND (SELECT count(*) FROM pragma_table_list WHERE type='virtual' AND schema='main')=2
             AND (SELECT count(*) FROM pragma_table_info('tasks') WHERE name IN ('acceptance_revision','evaluation_json','evidence_json','root_task_id'))=4
             AND EXISTS(SELECT 1 FROM sqlite_master WHERE type='trigger' AND name='task_revision_guard')
             AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)
             AND (SELECT integrity_check FROM pragma_integrity_check LIMIT 1)='ok'
             AND (SELECT foreign_keys FROM pragma_foreign_keys)=1
             AND (SELECT recursive_triggers FROM pragma_recursive_triggers)=1
             AND (SELECT synchronous FROM pragma_synchronous)=2
             AND (SELECT journal_mode FROM pragma_journal_mode) IN ('wal','memory')",
            [],|r|r.get(0)).map_err(db)?;
        if !valid {
            return Err(Error::Invalid);
        }
        let foreign: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM spaces WHERE owner_id<>?1)",
                [owner],
                |r| r.get(0),
            )
            .map_err(db)?;
        if foreign {
            return Err(Error::Denied);
        }
        if version < 2 {
            let tx = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db)?;
            tx.execute_batch(UPGRADE).map_err(db)?;
            tx.commit().map_err(db)?;
        }
        connection
            .prepare("SELECT review_json,budget_json FROM tasks LIMIT 0")
            .map_err(db)?;
        Ok(Self {
            connection,
            owner: owner.into(),
        })
    }
}

fn label(value: Value) -> Result<String> {
    value.as_str().map(String::from).ok_or(Error::Invalid)
}

fn read(conn: &Connection, key: &TaskKey) -> Result<ReviewLoop> {
    let (data, revision): (String, u64) = conn
        .query_row(
            "SELECT review_json,revision FROM tasks WHERE owner_id=? AND space_id=? AND task_id=?",
            params![key.owner_id, key.space_id, key.task_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(db)?;
    let job: ReviewLoop = serde_json::from_str(&data).map_err(db)?;
    if &job.spec.key != key || revision != job.revision {
        return Err(Error::Stale);
    }
    Ok(job)
}

fn budget(conn: &Connection, key: &TaskKey) -> Result<TaskBudget> {
    let data: String = conn
        .query_row(
            "SELECT budget_json FROM tasks WHERE owner_id=? AND space_id=? AND task_id=?",
            params![key.owner_id, key.space_id, key.task_id],
            |r| r.get(0),
        )
        .map_err(db)?;
    serde_json::from_str(&data).map_err(db)
}

fn record(tx: &Transaction<'_>, job: &ReviewLoop, event: &str) -> Result<()> {
    let key = &job.spec.key;
    let scope = &job.spec.scope;
    let privacy = label(json!(scope.privacy_mode))?;
    let id = digest(&(key, job.revision));
    let payload = json!({"revision":job.revision,"stage":job.stage,"round":job.round,
        "task_id":key.task_id,"state":job.state,"outcome":job.outcome,
        "attempt":job.pending.as_ref().map(|t|&t.attempt_id),
        "review":job.history.last().map(|h|&h.review.report_id)});
    tx.execute("INSERT INTO audit_logs(owner_id,space_id,audit_id,task_id,event_type,payload_json,privacy_mode,scope_json)
                VALUES(?,?,?,?,?,?,?,?)",
        params![key.owner_id,key.space_id,id,key.task_id,event,payload.to_string(),privacy,json!(scope).to_string()]).map_err(db)?;
    let kind = if job.stage == Stage::Stopped {
        "task.complete"
    } else {
        "task.progress"
    };
    tx.execute("INSERT INTO event_outbox(owner_id,space_id,event_id,destination,audience,event_type,payload_json,privacy_mode,scope_json)
                VALUES(?,?,?,'local','kernel',?,?,?,?)",
        params![key.owner_id,key.space_id,id,kind,payload.to_string(),privacy,json!(scope).to_string()]).map_err(db)?;
    Ok(())
}

impl Store {
    pub fn load(&self, key: &TaskKey) -> Result<ReviewLoop> {
        if key.owner_id != self.owner {
            return Err(Error::Denied);
        }
        read(&self.connection, key)
    }

    pub fn budget(&self, root: &TaskKey) -> Result<TaskBudget> {
        if root.owner_id != self.owner {
            return Err(Error::Denied);
        }
        budget(&self.connection, root)
    }

    /// Caller supplies a trusted workspace manifest. Never widen an existing space.
    pub fn ensure_local_space(&mut self, space: &str) -> Result<()> {
        let current:Option<(String,i64)>=self.connection.query_row(
            "SELECT privacy_mode,policy_revision FROM spaces WHERE owner_id=? AND space_id=? AND deleted_at_ms IS NULL",
            params![self.owner,space],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db)?;
        match current {
            Some((p, 1)) if p == "local_only" => Ok(()),
            None => self.add_space(space, PrivacyMode::LocalOnly, 1),
            _ => Err(Error::Denied),
        }
    }

    pub fn add_space(
        &mut self,
        space: &str,
        privacy: PrivacyMode,
        revision: Revision,
    ) -> Result<()> {
        self.connection.execute(
            "INSERT INTO spaces(owner_id,space_id,privacy_mode,manifest_json,policy_revision,operation_id,origin_device_id)
             VALUES(?,?,?,'{}',?,?,'local')",
            params![self.owner,space,label(json!(privacy))?,revision,digest(&(&self.owner,space))]).map_err(db)?;
        Ok(())
    }

    pub fn create(&mut self, job: &ReviewLoop, limit: Option<TaskBudget>) -> Result<()> {
        let s = &job.spec;
        let key = &s.key;
        let root = &s.root;
        let child = key != root;
        if self.owner != key.owner_id
            || self.owner != root.owner_id
            || child == limit.is_some()
            || job.revision != 1
            || job.round != 1
            || job.stage != Stage::Planning
            || job.pending.is_some()
            || limit.as_ref().is_some_and(|b| !b.attempts.is_empty())
        {
            return Err(Error::Invalid);
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db)?;
        if child {
            let parent = read(&tx, root)?;
            if parent.spec.root != *root || parent.stage == Stage::Stopped {
                return Err(Error::Invalid);
            }
        }
        check_scope(&tx, job)?;
        let acceptance =
            json!({"revision":s.acceptance_revision,"criteria":s.criteria,"scope":s.scope});
        tx.execute("INSERT INTO tasks(owner_id,space_id,task_id,root_space_id,root_task_id,parent_space_id,parent_task_id,
                goal,state,acceptance_revision,acceptance_json,privacy_mode,scope_json,review_json,budget_json)
                VALUES(?,?,?,?,?,?,?,?,'running',?,?,?,?,?,?)",
            params![self.owner,key.space_id,key.task_id,root.space_id,root.task_id,
                child.then_some(&root.space_id),child.then_some(&root.task_id),
                s.goal,s.acceptance_revision,acceptance.to_string(),label(json!(s.scope.privacy_mode))?,
                json!(s.scope).to_string(),json!(job).to_string(),limit.map(|b|json!(b).to_string())]).map_err(db)?;
        record(&tx, job, "review.start")?;
        tx.commit().map_err(db)
    }

    /// Serialize competing children on the root balance. No I/O callbacks in the closure.
    pub fn change<T>(
        &mut self,
        key: &TaskKey,
        revision: Revision,
        event: &str,
        apply: impl FnOnce(&mut ReviewLoop, &mut TaskBudget) -> Result<T>,
    ) -> Result<T> {
        if key.owner_id != self.owner {
            return Err(Error::Denied);
        }
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db)?;
        let mut job = read(&tx, key)?;
        if revision != job.revision {
            return Err(Error::Stale);
        }
        check_scope(&tx, &job)?;
        let spec = job.spec.clone();
        let root = &spec.root;
        let mut balance = budget(&tx, root)?;
        let before = job.stage;
        let result = apply(&mut job, &mut balance)?;
        let amended = job.spec != spec;
        if amended {
            let mut expected = spec.clone();
            expected.acceptance_revision += 1;
            expected.criteria = job.spec.criteria.clone();
            if event != "review.amend" || expected != job.spec {
                return Err(Error::Stale);
            }
        }
        if job.revision != revision {
            return Err(Error::Stale);
        }
        job.revision += 1;
        let evidence = if before == Stage::Testing && job.stage == Stage::Reviewing {
            job.current.as_ref().map(|sub| {
                json!({"evidence_id":sub.evidence_digest,
                "candidate_digest":sub.report.candidate_digest,"round":sub.round,
                "acceptance_revision":spec.acceptance_revision,"report_sha256":digest(&sub.report)})
                .to_string()
            })
        } else {
            None
        };
        let evaluation = if job.stage == Stage::Stopped && job.outcome != Outcome::Cancelled {
            let last = job.history.last().ok_or(Error::Invalid)?;
            Some(json!({"task_id":key.task_id,"acceptance_revision":spec.acceptance_revision,
                "evaluation_revision":1,"checks":last.submission.checks,"human_decisions":job.human_decisions,
                "evidence_digest":last.submission.evidence_digest,"report_id":last.review.report_id,
                "scope":spec.scope,"outcome":job.outcome}).to_string())
        } else {
            None
        };
        let acceptance = amended.then(|| {
            json!({"revision":job.spec.acceptance_revision,
            "criteria":job.spec.criteria,"scope":spec.scope})
            .to_string()
        });
        let n=tx.execute("UPDATE tasks SET review_json=?1,revision=revision+1,state=?2,outcome=?3,
                acceptance_json=coalesce(?10,acceptance_json),acceptance_revision=?11,
                evidence_json=CASE WHEN ?4 IS NULL THEN evidence_json ELSE json_insert(evidence_json,'$[#]',json(?4)) END,
                evaluation_json=CASE WHEN ?5 IS NULL THEN NULL ELSE
                    json_set(?5,'$.evaluated_at_ms',CAST(unixepoch('subsec')*1000 AS INTEGER)) END,
                evaluation_revision=CASE WHEN ?5 IS NULL THEN 0 ELSE 1 END
                WHERE owner_id=?6 AND space_id=?7 AND task_id=?8 AND revision=?9",
            params![json!(job).to_string(),label(json!(job.state))?,label(json!(job.outcome))?,
                evidence,evaluation,key.owner_id,key.space_id,key.task_id,revision,acceptance,job.spec.acceptance_revision]).map_err(db)?;
        if n != 1 {
            return Err(Error::Stale);
        }
        if tx
            .execute(
                "UPDATE tasks SET budget_json=? WHERE owner_id=? AND space_id=? AND task_id=?",
                params![
                    json!(balance).to_string(),
                    root.owner_id,
                    root.space_id,
                    root.task_id
                ],
            )
            .map_err(db)?
            != 1
        {
            return Err(Error::Stale);
        }
        record(&tx, &job, event)?;
        tx.commit().map_err(db)?;
        Ok(result)
    }
}

fn check_scope(tx: &Transaction<'_>, job: &ReviewLoop) -> Result<()> {
    let scope = &job.spec.scope;
    for space in &scope.source_spaces {
        let (privacy,revision):(String,u64)=tx.query_row(
            "SELECT privacy_mode,policy_revision FROM spaces WHERE owner_id=? AND space_id=? AND deleted_at_ms IS NULL",
            params![scope.owner_id,space], |r|Ok((r.get(0)?,r.get(1)?))).map_err(|_|Error::Denied)?;
        if (privacy == "local_only" && scope.privacy_mode != PrivacyMode::LocalOnly)
            || (space == &job.spec.key.space_id && scope.policy_revision != revision)
            || scope
                .source_refs
                .iter()
                .any(|r| &r.space_id == space && r.policy_revision != revision)
        {
            return Err(Error::Denied);
        }
    }
    Ok(())
}
