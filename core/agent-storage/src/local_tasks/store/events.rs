//! Local, per-project invalidations. A wake is only a hint. The WAL is authoritative.
use super::*;
mod reader;
pub(super) use reader::Lifetime;
pub use reader::{Change, Head, Reader, Watch};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

static WAKE: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());

#[cfg(test)]
thread_local! {
    pub(super) static NOTIFICATIONS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub fn notify() {
    #[cfg(test)]
    NOTIFICATIONS.with(|n| n.set(n.get() + 1));
    let mut stamp = WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
    *stamp = stamp.wrapping_add(1);
    WAKE.1.notify_all();
}

pub fn wait(previous: u64, timeout: Duration) -> u64 {
    let stamp = WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
    *WAKE
        .1
        .wait_timeout_while(stamp, timeout, |n| *n == previous)
        .unwrap_or_else(|e| e.into_inner())
        .0
}

pub(super) fn install(db: &Connection) -> Result<()> {
    let mut ddl = include_str!("events.sql").to_owned();
    ddl.push_str(&triggers(TriggerSet::All));
    db.execute_batch(&ddl).map_err(db_error)?;
    db.execute_batch("PRAGMA user_version=7;").map_err(db_error)
}

// The original Alpha.3a preview also used schema 7. Recognize only its
// exact schema, by rebuilding both old edges on the in-memory reference.
// Never execute SQL obtained from the profile.
pub(super) fn approval_patch(db: &Connection, reference: &Connection) -> Result<String> {
    reference
        .execute_batch(&triggers(TriggerSet::PreviewEdges))
        .map_err(db_error)?;
    if definition(db).map_err(db_error)? != definition(reference).map_err(db_error)? {
        return Err(DENIED);
    }
    let sql = triggers(TriggerSet::CurrentEdges);
    reference.execute_batch(&sql).map_err(db_error)?;
    Ok(sql)
}

enum TriggerSet {
    All,
    PreviewEdges,
    CurrentEdges,
}

// The identifiers come exclusively from this fixed, versioned list. No triggers
// on either destination table: recursion is enabled on every writer.
fn triggers(set: TriggerSet) -> String {
    let mut ddl = String::new();
    for table in [
        "tasks",
        "task_runs",
        "execution_routes",
        "task_units",
        "tool_journal",
        "approvals",
        "spaces",
        "sessions",
        "session_heads",
        "session_turns",
        "messages",
        "task_links",
        "task_profiles",
        "submission_gates",
        "task_writers",
        "projection_selections",
        "projection_views",
        "artifact_inputs",
        "artifact_outputs",
        "deliverables",
        "feedback_events",
    ] {
        for op in ["INSERT", "UPDATE", "DELETE"] {
            if !matches!(set, TriggerSet::All) {
                if table != "approvals" || op == "UPDATE" {
                    continue;
                }
                ddl.push_str(&format!("DROP TRIGGER console_approvals_{op};"));
            }
            if op == "INSERT" && matches!(table, "spaces" | "submission_gates" | "task_writers") {
                continue;
            }
            if table == "spaces" && op == "DELETE" {
                continue;
            }
            let (timing, r) = if op == "DELETE" {
                ("BEFORE", "OLD")
            } else {
                ("AFTER", "NEW")
            };
            let mut scope = format!("({r}.owner_id,{r}.space_id)");
            let mut key = "NULL".to_owned();
            let mut class = "'reset'";
            let mut condition = "1".to_owned();
            let mut columns = "";
            match table {
                "tasks" => {
                    scope = format!("({r}.owner_id,{r}.root_space_id)");
                    key = format!("{r}.root_task_id");
                    condition = format!("{r}.privacy_mode='local_only'");
                    if op == "UPDATE" {
                        condition.push_str(" OR OLD.privacy_mode='local_only'");
                        class="CASE WHEN NEW.scope_json<>OLD.scope_json OR NEW.privacy_mode<>OLD.privacy_mode
                           OR NEW.session_id<>OLD.session_id OR NEW.outcome='inconclusive'
                           OR NEW.created_at_ms<>OLD.created_at_ms OR NEW.goal IS NOT OLD.goal
                           OR NEW.acceptance_revision<>OLD.acceptance_revision
                           OR json_extract(NEW.grant_json,'$.action','$.task_mode','$.plan_ref','$.policy_revision','$.space_revision')
                              IS NOT json_extract(OLD.grant_json,'$.action','$.task_mode','$.plan_ref','$.policy_revision','$.space_revision')
                           THEN 'reset'
                           WHEN NEW.outcome<>'pending' OR NEW.state='cancelled' THEN 'terminal'
                           WHEN NEW.state IN ('needs_review','blocked','failed','completed','waiting_approval') THEN 'attention'
                           ELSE 'progress' END";
                    }
                }
                "task_units" | "execution_routes" | "task_runs" | "approvals" | "tool_journal" => {
                    // Approvals are created before task_runs. They already have a journal.
                    let source = if matches!(table, "task_units" | "execution_routes") {
                        "task_runs"
                    } else {
                        "tool_journal"
                    };
                    let lookup = format!(
                        "FROM {source} j JOIN tasks t USING(owner_id,space_id,task_id)
                        WHERE j.execution_id={r}.execution_id AND t.privacy_mode='local_only'"
                    );
                    scope = format!("(SELECT t.owner_id,t.root_space_id {lookup})");
                    key = format!("(SELECT t.root_task_id {lookup})");
                    condition = format!("EXISTS(SELECT 1 {lookup})");
                    class = if table == "approvals" && op == "UPDATE" {
                        "CASE WHEN NEW.expires_at_ms<>OLD.expires_at_ms THEN 'reset' ELSE 'attention' END"
                    } else if table == "approvals" {
                        // Deleting or replacing a permit changes the earliest
                        // deadline even when no task revision changes.
                        match set {
                            TriggerSet::PreviewEdges => "'attention'",
                            _ => "'reset'",
                        }
                    } else {
                        "'progress'"
                    };
                }
                "session_heads" if op == "UPDATE" => columns = " OF archived",
                "messages" => {
                    condition = format!("{r}.privacy_mode='local_only'");
                    if op == "INSERT" {
                        // Output rows are committed with their task. A plan message
                        // can independently change which roots are readable.
                        condition.push_str(" AND NEW.operation_id GLOB 'plan:*'");
                    }
                }
                "session_turns" if op == "INSERT" => condition = "NEW.task_id IS NOT NULL".into(),
                _ => {}
            }
            ddl.push_str(&format!("
CREATE TRIGGER console_{table}_{op} {timing} {op}{columns} ON {table}
WHEN ({condition}) AND (SELECT owner_id FROM personal_home)=(SELECT owner_id FROM spaces WHERE (owner_id,space_id)={scope})
BEGIN
    UPDATE console_heads SET head=head+1, trimmed_through=max(trimmed_through,head+1-10000),
        auth_epoch=auth_epoch+({class}='reset') WHERE (owner_id,space_id)={scope};
    SELECT CASE WHEN changes()<>1 THEN RAISE(ABORT,'missing console head') END;
    INSERT INTO console_changes SELECT owner_id,space_id,head,{key},{class}
        FROM console_heads WHERE (owner_id,space_id)={scope};
    DELETE FROM console_changes WHERE (owner_id,space_id)={scope}
        AND seq<=(SELECT trimmed_through FROM console_heads WHERE (owner_id,space_id)={scope});
END;"));
        }
    }
    ddl
}

#[cfg(test)]
pub(super) fn preview_edges(db: &Connection) {
    db.execute_batch(&triggers(TriggerSet::PreviewEdges))
        .unwrap();
}

pub(super) fn check(db: &Connection, owner: &str) -> Result<()> {
    let ok:bool=db.query_row("SELECT NOT EXISTS(
        SELECT 1 FROM spaces s LEFT JOIN console_heads h USING(owner_id,space_id)
        WHERE s.owner_id=?1 AND (h.head IS NULL OR h.head-h.trimmed_through>10000
          OR h.head-h.trimmed_through<>(SELECT count(*) FROM console_changes c WHERE c.owner_id=h.owner_id
              AND c.space_id=h.space_id AND c.seq>h.trimmed_through AND c.seq<=h.head)))
        AND NOT EXISTS(SELECT 1 FROM console_heads WHERE owner_id<>?1)
        AND NOT EXISTS(SELECT 1 FROM console_changes c JOIN console_heads h USING(owner_id,space_id)
          WHERE c.seq<=h.trimmed_through OR c.seq>h.head)",[owner],|r|r.get(0)).map_err(db_error)?;
    if ok {
        Ok(())
    } else {
        Err(DENIED)
    }
}
