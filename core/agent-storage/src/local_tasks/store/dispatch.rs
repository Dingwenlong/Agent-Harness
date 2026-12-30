//! Per-root dispatch decisions. A closed gate blocks new work, never the
//! receipt for a ticket already issued. No command writes tasks.revision.
use super::*;
use agent_proto::local_tasks::hex;
use rusqlite::functions::FunctionFlags;

mod challenge;
pub(super) mod model;
mod recovery;
pub use challenge::{project_scope, DispatchFailure, Prepared};

// A full projection revalidates every unclaimed R1 root, including those
// whose gate is already open. Scope a keyed lookup only to its own task.
pub struct ConsoleMethods {
    owner: String,
    space: String,
    access: Option<gateway::Access>,
}
impl ConsoleMethods {
    pub fn prepare(self) -> Result<gateway::Prepared> {
        match self.access {
            Some(access) => access.prepare(&self.space),
            None => gateway::Prepared::empty(self.owner, self.space),
        }
    }
}
pub struct ReleaseResources {
    _guard: gateway::Guard,
}
impl Store {
    pub(super) fn needs_recovery_methods(&self, space: &str, id: Option<&str>) -> Result<bool> {
        // Preserve an indexed equality lookup on keyed reads. Only a full
        // projection can depend on a different task's annotated stage.
        let key = if id.is_some() { "AND g.task_id=?3" } else { "" };
        let sql = format!(
            "SELECT EXISTS(SELECT 1 FROM dispatch_gates g
             JOIN tasks t USING(owner_id,space_id,task_id)
             JOIN execution_routes e ON e.execution_id=g.run_id
             WHERE g.owner_id=?1 AND g.space_id=?2 {key}
             AND g.kind='local' AND t.state IN ('running','queued') AND t.outcome='pending'
             AND (g.held=1 OR EXISTS(SELECT 1 FROM task_operations o WHERE o.owner_id=g.owner_id
                AND o.operation_key=g.task_id AND o.space_id=g.space_id AND o.kind='r1.submit.v1'))
             AND json_type(e.route,'$.turn')='object')"
        );
        let args = [self.owner.as_str(), space].into_iter().chain(id);
        self.db
            .prepare_cached(&sql)
            .map_err(db_error)?
            .query_row(rusqlite::params_from_iter(args), |r| r.get(0))
            .map_err(db_error)
    }
    pub fn console_methods(&self, space: &str, anchored: Option<&str>) -> Result<ConsoleMethods> {
        Ok(ConsoleMethods {
            owner: self.owner.clone(),
            space: space.into(),
            access: self.recovery_access(space, anchored)?,
        })
    }
    pub fn release_method_access(&self, space: &str, id: &str) -> Result<Option<gateway::Access>> {
        self.recovery_access(space, Some(id))
    }
    fn recovery_access(&self, space: &str, id: Option<&str>) -> Result<Option<gateway::Access>> {
        if self.workers.directory.is_some() && self.needs_recovery_methods(space, id)? {
            self.method_access(space)
        } else {
            Ok(None)
        }
    }

    pub fn release_resources(
        &self,
        space: &str,
        _prepared: gateway::Prepared,
    ) -> Result<ReleaseResources> {
        Ok(ReleaseResources {
            _guard: gateway::prefetch(&self.db, &self.owner, space)?,
        })
    }
}

pub fn task_run_key(attempt: i64, execution_id: &str) -> String {
    format!("{attempt}:{execution_id}")
}

pub(super) const HELD: &str = "ERR_DISPATCH_HELD";

// A pre-upgrade writer with an open WAL handle cannot rely on user_version:
// it doesn't know this connection-local function. It has no side effects.
pub(super) fn writer(db: &Connection) -> Result<()> {
    db.create_scalar_function(
        "ctsk8_writer",
        0,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_INNOCUOUS,
        |_| Ok(1i64),
    )
    .map_err(db_error)
}

pub(super) fn install(db: &Connection) -> Result<()> {
    db.execute_batch(include_str!("dispatch.sql"))
        .map_err(db_error)?;
    // At this point all prior schema definitions were matched against the
    // compiled migrations. Fence even an already-prepared legacy statement,
    // including edits, reviews and non-dispatch writes in the same profile.
    let tables=db.prepare("SELECT name FROM pragma_table_list WHERE schema='main' AND type='table' AND name NOT GLOB 'sqlite_*' ORDER BY name")
        .map_err(db_error)?.query_map([],|r|r.get::<_,String>(0)).map_err(db_error)?
        .collect::<rusqlite::Result<Vec<_>>>().map_err(db_error)?;
    for table in tables {
        if !table
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            return Err(DENIED);
        }
        for op in ["INSERT", "UPDATE", "DELETE"] {
            db.execute_batch(&format!(
                "CREATE TRIGGER writer8_{table}_{op} BEFORE {op} ON {table}
                WHEN ctsk8_writer()<>1 BEGIN SELECT RAISE(ABORT,'obsolete writer'); END;"
            ))
            .map_err(db_error)?;
        }
    }
    Ok(())
}

pub(super) fn check(db: &Connection, owner: &str) -> Result<()> {
    let invalid:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM tasks t
        JOIN task_runs r USING(owner_id,space_id,task_id)
        JOIN execution_routes e USING(execution_id)
        JOIN task_writers w USING(owner_id,space_id,task_id)
        WHERE t.owner_id=?1 AND t.state='queued' AND t.outcome='pending' AND t.parent_task_id IS NULL
        AND t.acceptance_revision=r.attempt AND w.writer='core'
        AND NOT EXISTS(SELECT 1 FROM dispatch_gates g WHERE g.run_id=r.execution_id))
        OR EXISTS(SELECT 1 FROM dispatch_gates g
        JOIN tasks t USING(owner_id,space_id,task_id) WHERE g.owner_id!=?1 OR t.parent_task_id IS NOT NULL
        OR (g.kind='local' AND NOT EXISTS(SELECT 1 FROM task_runs r WHERE r.execution_id=g.run_id
          AND (r.owner_id,r.space_id,r.task_id,r.attempt)=(g.owner_id,g.space_id,g.task_id,t.acceptance_revision)))
        OR (g.kind='loop' AND NOT EXISTS(SELECT 1 FROM audit_logs a WHERE
          (a.owner_id,a.space_id,a.task_id)=(g.owner_id,g.space_id,g.task_id)
          AND a.event_type='loop.started' AND json_extract(a.payload_json,'$.run')=g.run_id)))",
        [owner],|r|r.get(0)).map_err(db_error)?;
    if invalid {
        Err(DENIED)
    } else {
        Ok(())
    }
}

pub(super) fn register(
    db: &Connection,
    owner: &str,
    d: &Draft,
    run: &str,
    kind: &str,
) -> Result<()> {
    let n=db.execute("INSERT INTO dispatch_gates
        SELECT owner_id,space_id,task_id,?4,?5,1,0,generation FROM task_writers
        WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND writer='core'
        ON CONFLICT(owner_id,space_id,task_id) DO UPDATE SET run_id=excluded.run_id,
        gate_revision=gate_revision+1 WHERE dispatch_gates.kind='local' AND excluded.kind='local'
        AND dispatch_gates.run_id<>excluded.run_id AND writer_generation=excluded.writer_generation",
        params![owner,d.space,d.id,run,kind]).map_err(db_error)?;
    if n != 1 {
        return Err(STALE);
    }
    Ok(())
}

pub(super) fn ready(db: &Connection, run: &str) -> Result<()> {
    let state = db
        .query_row(
            "SELECT held,EXISTS(SELECT 1 FROM dispatch_open WHERE run_id=?1)
        FROM dispatch_gates WHERE run_id=?1",
            [run],
            |r| Ok((r.get::<_, bool>(0)?, r.get::<_, bool>(1)?)),
        )
        .optional()
        .map_err(db_error)?;
    match state {
        Some((true, _)) => Err(HELD),
        Some((false, true)) => Ok(()),
        _ => Err(STALE),
    }
}

pub(super) fn check_start(
    db: &Connection,
    owner: &str,
    space: &str,
    id: &str,
    run: &str,
    guard: Option<&str>,
) -> Result<()> {
    let gate = read(db, owner, space, id)?.ok_or(STALE)?;
    if gate.kind == Kind::BotModel {
        return Err(DENIED);
    }
    if gate.held {
        return Err(HELD);
    }
    if gate.run != run {
        return Err(STALE);
    }
    // A legacy command is valid only before the first gate decision on
    // this attempt. Never accept a pre-hold launch after hold + release.
    if let Some(expected) = guard {
        if gate.guard != expected {
            return Err(STALE);
        }
    } else if gate.revision > 1
        && db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM dispatch_receipts
        WHERE owner_id=? AND space_id=? AND task_id=? AND run_id=?)",
                [owner, space, id, run],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
    {
        return Err(STALE);
    }
    Ok(())
}

// No await, RPC, or user interaction is performed inside this transaction.
#[derive(serde::Deserialize, serde::Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub space_id: String,
    pub task_id: String,
    pub run_id: String,
    pub expected_revision: i64,
    pub expected_gate_revision: i64,
    pub operation_id: String,
    pub guard: String,
}

#[derive(PartialEq, Eq)]
enum Kind {
    Local,
    Loop,
    BotModel,
}

struct Gate {
    run: String,
    revision: i64,
    held: bool,
    kind: Kind,
    enabled: bool,
    guard: String,
}

impl Command {
    fn validate(&self) -> Result<()> {
        if !valid_id(&self.space_id)
            || !valid_id(&self.task_id)
            || !valid_id(&self.operation_id)
            || !hex(&self.run_id, 64)
            || !hex(&self.guard, 64)
            || self.expected_revision < 1
            || self.expected_gate_revision < 1
        {
            return Err(INVALID);
        }
        Ok(())
    }

    fn matches(&self, row: &Value, gate: &Gate, hold: bool) -> Result<()> {
        if self.run_id != gate.run
            || gate.revision != self.expected_gate_revision
            || row["revision"] != self.expected_revision
            || gate.held == hold
            || gate.guard != self.guard
        {
            return Err(STALE);
        }
        Ok(())
    }
}

fn read(db: &Connection, owner: &str, space: &str, id: &str) -> Result<Option<Gate>> {
    db.query_row(
        "SELECT g.run_id,g.gate_revision,g.held,g.kind,p.enabled,p.generation,
        w.generation,h.stream,h.auth_epoch,t.submit_hash
        FROM dispatch_gates g JOIN tasks t USING(owner_id,space_id,task_id)
        JOIN task_writers w USING(owner_id,space_id,task_id)
        JOIN submission_gates p USING(owner_id,space_id)
        JOIN console_heads h USING(owner_id,space_id)
        WHERE g.owner_id=? AND g.space_id=? AND g.task_id=? AND t.parent_task_id IS NULL
        AND w.writer='core' AND w.generation=g.writer_generation",
        [owner, space, id],
        |r| {
            let run: String = r.get(0)?;
            let revision: i64 = r.get(1)?;
            let guard = digest(&(
                owner,
                space,
                id,
                &run,
                revision,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, String>(9)?,
            ));
            Ok(Gate {
                run,
                revision,
                held: r.get(2)?,
                kind: match r.get::<_, String>(3)?.as_str() {
                    "local" => Kind::Local,
                    "loop" => Kind::Loop,
                    "bot_model" => Kind::BotModel,
                    _ => return Err(rusqlite::Error::InvalidQuery),
                },
                enabled: r.get(4)?,
                guard,
            })
        },
    )
    .optional()
    .map_err(db_error)
}

pub(super) fn annotate(
    db: &Connection,
    owner: &str,
    space: &str,
    id: &str,
    row: &mut Value,
) -> Result<()> {
    if row["kind"] == "bot_model" {
        // The model projection checks its own gate and original HTTP/tool
        // reservations, independent of task_units and local attempts.
        return Ok(());
    }
    if matches!(row["state"].as_str(), Some("running" | "queued")) {
        let state: Option<bool> = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM task_units u
           WHERE u.execution_id=g.run_id AND u.state='running')
           FROM dispatch_gates g WHERE owner_id=? AND space_id=? AND task_id=? AND held=1",
                [owner, space, id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_error)?;
        if let Some(busy) = state {
            row["dispatchStage"] = json!(if busy || row["awaitingReceipt"] == true {
                "pausing"
            } else {
                "paused"
            });
        }
    }
    Ok(())
}

impl Store {
    fn dispatch_row(&self, db: &Connection, space: &str, id: &str) -> Result<Value> {
        transition::authorize(db, &self.owner, space)?;
        if let Some(g) = read(db, &self.owner, space, id)?.filter(|g| g.kind == Kind::BotModel) {
            let mut row = model::status(db, &self.owner, space, id)?;
            let session = row["session"].as_str().ok_or(DENIED)?;
            if row["state"] == "running"
                && !self.authority.as_ref().is_some_and(|a| {
                    let key = a.key(&self.owner, space, id, id, &g.run).session(session);
                    a.inspect(&key).is_ok_and(|(_, owned)| owned)
                })
            {
                row["dispatchStage"] = json!("reconcile");
            }
            return Ok(row);
        }
        let mut row = lifecycle::status(db, &self.owner, space, id)?;
        if row["root"] != id || !row["parent"].is_null() {
            return Err(DENIED);
        }
        self.project_root(db, &mut row, &self.workers.live_keys(), true)?;
        if row["invalidated"] == true || row["withdrawn"] == true {
            return Err(DENIED);
        }
        if row["planTask"] == 1 {
            let (sid, reference): (String, String) = db
                .query_row(
                    "SELECT session_id,json_extract(grant_json,'$.plan_ref') FROM tasks
                WHERE owner_id=? AND space_id=? AND task_id=?",
                    [&self.owner, space, id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(db_error)?;
            if !plans::matches(db, &self.owner, space, &sid, id, Some(&reference))? {
                return Err(DENIED);
            }
        } else {
            lifecycle::current(db, &self.owner, space, id)?;
        }
        Ok(row)
    }

    fn eligible(
        &self,
        db: &Connection,
        space: &str,
        id: &str,
        row: &Value,
        gate: &Gate,
    ) -> Result<()> {
        let owner = &self.owner;
        if gate.kind == Kind::BotModel {
            return self.model_eligible(db, space, id, row, gate);
        }
        if row["outcome"] != "pending"
            || row["invalidated"] == true
            || row["withdrawn"] == true
            || row["paused"] == 1
            || row["kind"] == "bot_model"
            || (gate.kind == Kind::Loop) != (row["planTask"] == 1)
        {
            return Err(STALE);
        }
        if gate.held && !gate.enabled {
            return Err(STALE);
        }
        if row["state"] == "needs_review" && gate.held && gate.kind == Kind::Local {
            return self.r1_unclaimed(db, space, id, &gate.run);
        }
        if !matches!(row["state"].as_str(), Some("queued" | "running")) {
            return Err(STALE);
        }
        if gate.kind == Kind::Loop {
            let run = self
                .active
                .as_ref()
                .filter(|r| r.owns(space, id))
                .ok_or(STALE)?;
            run.dispatch_check(db, owner, &gate.run, gate.held)?;
        } else {
            let (draft, execution, _) = lifecycle::current(db, owner, space, id)?;
            if execution != gate.run
                || row["state"] == "running" && !self.workers.live_keys().contains(&execution)
            {
                return Err(STALE);
            }
            if gate.held {
                context::pinned(self.executors, db, owner, &draft, &execution)?;
                outcomes::validate(db, owner, &draft)?;
                let allowed:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM tasks t
                  JOIN task_runs r USING(owner_id,space_id,task_id)
                  JOIN approvals a USING(execution_id) JOIN tool_journal j USING(execution_id)
                  WHERE r.execution_id=?1 AND t.acceptance_revision=r.attempt
                  AND ((t.state='queued' AND j.state='pending_approval' AND a.state='approved'
                    AND a.expires_at_ms>CAST(unixepoch('subsec')*1000 AS INTEGER)
                    AND json_extract(t.budget_json,'$.spent')<json_extract(t.budget_json,'$.limit'))
                    OR (t.state='running' AND a.state='consumed' AND j.state='dispatched'))
                  AND NOT EXISTS(SELECT 1 FROM task_units u WHERE u.execution_id=r.execution_id AND u.state='queued'
                   AND u.max_calls>0 AND u.max_calls+json_extract(t.budget_json,'$.model_spent')>json_extract(t.budget_json,'$.max_model_attempts')))",
                  [&execution],|r|r.get(0)).map_err(db_error)?;
                if !allowed {
                    return Err(STALE);
                }
            }
        }
        Ok(())
    }

    pub(super) fn dispatch_view(
        &self,
        db: &Connection,
        space: &str,
        id: &str,
        row: &Value,
    ) -> Result<Value> {
        if !matches!(
            row["state"].as_str(),
            Some("queued" | "running" | "needs_review")
        ) {
            return Ok(Value::Null);
        }
        let Some(gate) = read(db, &self.owner, space, id)? else {
            return Ok(Value::Null);
        };
        if self.eligible(db, space, id, row, &gate).is_err() {
            return Ok(Value::Null);
        }
        Ok(
            json!({"run_id":gate.run,"expected_revision":row["revision"],"expected_gate_revision":gate.revision,
            "guard":gate.guard,"action":if gate.held{"release"}else{"hold"}}),
        )
    }

    pub fn dispatch_inspect(&self, space: &str, id: &str) -> Result<Value> {
        let tx = self.db.unchecked_transaction().map_err(db_error)?;
        let mut row = self.dispatch_row(&tx, space, id)?;
        annotate(&tx, &self.owner, space, id, &mut row)?;
        self.annotate_recovery(&tx, &mut row)?;
        let action = self.dispatch_view(&tx, space, id, &row)?;
        Ok(
            json!({"stage":console::phase(&row).1,"dispatch":action,"controlled":read(&tx,&self.owner,space,id)?.is_some(),
        "title":console::label(&row,id,&self.owner,space)?}),
        )
    }

    pub fn dispatch(&self, hold: bool, c: Command, lookup: bool) -> Result<Value> {
        let owner = &self.owner;
        let (space, id) = (&c.space_id, &c.task_id);
        c.validate()?;
        if !lookup && self.authority.is_some() {
            return Err(DENIED);
        }
        let operation = if hold { "hold" } else { "release" };
        let fingerprint = digest(&(operation, &c));
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            if lookup {
                TransactionBehavior::Deferred
            } else {
                TransactionBehavior::Immediate
            },
        )
        .map_err(db_error)?;
        let row = self.dispatch_row(&tx, space, id)?;
        let gate = read(&tx, owner, space, id)?.ok_or(DENIED)?;
        if !lookup && gate.kind == Kind::BotModel {
            return Err(DENIED);
        }
        let prior = tx
            .query_row(
                "SELECT fingerprint,gate_revision FROM dispatch_receipts
            WHERE owner_id=? AND operation=? AND operation_id=?",
                [owner, operation, &c.operation_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()
            .map_err(db_error)?;
        if let Some((saved, revision)) = prior {
            if saved != fingerprint {
                return Err(CONFLICT);
            }
            return Ok(
                json!({"decided":revision,"held":gate.held,"gate_revision":gate.revision,"state":row["state"]}),
            );
        }
        if lookup {
            return Ok(Value::Null);
        }
        c.matches(&row, &gate, hold)?;
        if row["state"] == "needs_review" {
            return Err(STALE);
        }
        self.eligible(&tx, space, id, &row, &gate)?;
        let next = self.write_decision(&tx, hold, &c, &fingerprint, false)?;
        tx.commit().map_err(db_error)?;
        events::notify();
        Ok(json!({"decided":next,"held":hold,"gate_revision":next,"state":row["state"]}))
    }

    fn write_decision(
        &self,
        tx: &Connection,
        hold: bool,
        c: &Command,
        fingerprint: &str,
        restricted: bool,
    ) -> Result<i64> {
        let owner = &self.owner;
        let (space, id) = (&c.space_id, &c.task_id);
        let operation = if hold { "hold" } else { "release" };
        let next = c.expected_gate_revision.checked_add(1).ok_or(STALE)?;
        let changed=tx.execute("UPDATE dispatch_gates SET held=?4,gate_revision=gate_revision+1
            WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND held<>?4 AND run_id=?5 AND gate_revision=?6
            AND EXISTS(SELECT 1 FROM tasks t WHERE t.owner_id=?1 AND t.space_id=?2 AND t.task_id=?3 AND t.revision=?7)",
            params![owner,space,id,hold,c.run_id,c.expected_gate_revision,c.expected_revision]).map_err(db_error)?;
        if changed != 1 {
            return Err(STALE);
        }
        tx.execute(
            "INSERT INTO dispatch_receipts VALUES(?,?,?,?,?,?,?,?,?)",
            params![
                owner,
                space,
                id,
                operation,
                c.operation_id,
                fingerprint,
                c.run_id,
                c.expected_revision,
                next
            ],
        )
        .map_err(db_error)?;
        let mut audit = json!({"task_id":id,"operation_id":c.operation_id,"run_id":c.run_id,"revision":c.expected_revision,"gate_revision":next});
        if restricted {
            audit["restricted"] = json!(true);
        }
        event(
            tx,
            owner,
            space,
            Some(id),
            if hold {
                "dispatch.hold"
            } else {
                "dispatch.release"
            },
            audit,
        )?;
        Ok(next)
    }
}
