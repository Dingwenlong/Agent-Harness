//! Deliberate opt-in only. Never reinterpret a user database or issue a
//! downgrade migration. The existing Store still refuses schema version 3.
use super::*;
use crate::Store;
use rusqlite::OpenFlags;
use std::path::Path;

const MIGRATION: &str = include_str!("../../migrations/003-project.sql");
const COPY_ID: i64 = 0x43473031;

fn seed(mut conn: Connection, c: &Context, budget: u64) -> Result<Connection> {
    c.validate()?;
    if !(1..=MAX_MS).contains(&budget) {
        return Err(Error::Budget);
    }
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db)?;
    let k = &c.key;
    tx.execute("INSERT INTO spaces(owner_id,space_id,privacy_mode,manifest_json,policy_revision,operation_id,origin_device_id)
        VALUES(?,?,'local_only','{}',?,'project-fixture','offline')",params![k.owner_id,k.space_id,c.policy_revision]).map_err(db)?;
    tx.execute(
        "INSERT INTO sessions(owner_id,space_id,session_id,policy_revision,privacy_mode,scope_json)
        VALUES(?,?,?,?,'local_only','{}')",
        params![k.owner_id, k.space_id, c.session_id, c.policy_revision],
    )
    .map_err(db)?;
    let grant = json!({"project_actor":c.actor_id,"project_budget_ms":budget,"project_epoch":c.execution_epoch});
    let acceptance =
        json!({"revision":c.acceptance_revision,"scope":{},"criteria":["project_evidence_v1"]});
    tx.execute("INSERT INTO tasks(owner_id,space_id,task_id,root_space_id,root_task_id,session_id,goal,grant_json,
        revision,acceptance_revision,acceptance_json,privacy_mode,scope_json)
        VALUES(?1,?2,?3,?2,?3,?4,'Offline project',?5,?6,?7,?8,'local_only','{}')",
        params![k.owner_id,k.space_id,k.task_id,c.session_id,grant.to_string(),c.task_revision,c.acceptance_revision,acceptance.to_string()]).map_err(db)?;
    tx.pragma_update(None, "application_id", COPY_ID)
        .map_err(db)?;
    tx.commit().map_err(db)?;
    Ok(conn)
}

fn connect(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(db)?;
    conn.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON; PRAGMA synchronous=FULL;",
    )
    .map_err(db)?;
    Ok(conn)
}

fn schema(conn: &Connection) -> Result<String> {
    let mut statement=conn.prepare(
        "SELECT type,name,sql FROM sqlite_schema WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%' ORDER BY type,name").map_err(db)?;
    let rows = statement
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(db)?;
    Ok(digest(
        &rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db)?,
    ))
}

// Compare definitions (including trigger bodies) with the actual compiled
// migrations, not just user_version or the number of tables.
fn verify(conn: &Connection, c: &Context, version: i64, expected: &Connection) -> Result<()> {
    c.validate()?;
    let k = &c.key;
    let ok:bool=conn.query_row(
        "SELECT (SELECT application_id FROM pragma_application_id)=?1
         AND (SELECT user_version FROM pragma_user_version)=?2
         AND (SELECT foreign_keys FROM pragma_foreign_keys)=1 AND (SELECT recursive_triggers FROM pragma_recursive_triggers)=1
         AND (SELECT synchronous FROM pragma_synchronous)=2 AND (SELECT journal_mode FROM pragma_journal_mode) IN ('wal','memory')
         AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)
         AND (SELECT integrity_check FROM pragma_integrity_check LIMIT 1)='ok'",
        params![COPY_ID,version],|r|r.get(0)).map_err(db)?;
    if !ok || schema(conn)? != schema(expected)? {
        return Err(Error::Invalid);
    }
    let bound:bool=conn.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM spaces WHERE owner_id<>?1) AND EXISTS(
          SELECT 1 FROM tasks WHERE owner_id=?1 AND space_id=?2 AND task_id=?3 AND session_id=?4
          AND json_extract(grant_json,'$.project_actor')=?5 AND root_space_id=space_id AND root_task_id=task_id
          AND review_json IS NULL AND privacy_mode='local_only')",
        params![k.owner_id,k.space_id,k.task_id,c.session_id,c.actor_id],|r|r.get(0)).map_err(db)?;
    if !bound {
        return Err(Error::Denied);
    }
    Ok(())
}

fn migrate(mut conn: Connection, c: &Context) -> Result<Ledger> {
    migrate_on(&mut conn, c)?;
    Ok(Ledger { conn })
}

fn migrate_on(conn: &mut Connection, c: &Context) -> Result<()> {
    let expected = Store::memory(&c.key.owner_id)?.connection;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db)?;
    verify(&tx, c, 2, &expected)?;
    source(&tx, c, c.task_revision)?;
    tx.execute_batch(MIGRATION).map_err(db)?;
    expected.execute_batch(MIGRATION).map_err(db)?;
    verify(&tx, c, 3, &expected)?;
    tx.commit().map_err(db)
}

impl Ledger {
    pub fn memory(c: &Context, budget_ms: u64) -> Result<Self> {
        let conn = seed(Store::memory(&c.key.owner_id)?.connection, c, budget_ms)?;
        migrate(conn, c)
    }

    /// Create a new, isolated v2 fixture. Existing paths are never accepted.
    pub fn create_v2_copy(path: impl AsRef<Path>, c: &Context, budget_ms: u64) -> Result<()> {
        let path = path.as_ref();
        c.validate()?;
        if !path.is_absolute() || !(1..=MAX_MS).contains(&budget_ms) {
            return Err(Error::Invalid);
        }
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(db)?;
        seed(Store::open(path, &c.key.owner_id)?.connection, c, budget_ms)?;
        Ok(())
    }

    pub fn upgrade_copy(path: impl AsRef<Path>, c: &Context) -> Result<Self> {
        migrate(connect(path.as_ref())?, c)
    }

    /// A second window in the current process. A different process epoch
    /// must enter through restart_copy to fence old authority first.
    pub fn open_copy(path: impl AsRef<Path>, c: &Context) -> Result<Self> {
        let conn = connect(path.as_ref())?;
        let expected = Store::memory(&c.key.owner_id)?.connection;
        expected.execute_batch(MIGRATION).map_err(db)?;
        verify(&conn, c, 3, &expected)?;
        if epoch(&conn, c)? != c.execution_epoch {
            return Err(Error::Stale);
        }
        Ok(Self { conn })
    }

    /// A trusted supervisor supplies the new execution epoch. No action is
    /// dispatched during the scan, even when T2 had already committed.
    pub fn restart_copy(path: impl AsRef<Path>, c: &Context, now: i64) -> Result<Self> {
        let mut conn = connect(path.as_ref())?;
        let expected = Store::memory(&c.key.owner_id)?.connection;
        expected.execute_batch(MIGRATION).map_err(db)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db)?;
        verify(&tx, c, 3, &expected)?;
        if epoch(&tx, c)? >= c.execution_epoch || now < 0 {
            return Err(Error::Stale);
        }
        let k = &c.key;
        let old: Option<(String,Context)>=tx.query_row(
            "SELECT plan_id,task_revision,acceptance_revision,policy_revision,execution_epoch,binding_digest FROM project_plans
             WHERE owner_id=? AND space_id=? AND task_id=? AND state='active'",
            params![k.owner_id,k.space_id,k.task_id],|r|Ok((r.get(0)?,Context{task_revision:r.get(1)?,acceptance_revision:r.get(2)?,
            policy_revision:r.get(3)?,execution_epoch:r.get(4)?,binding_digest:r.get(5)?,..c.clone()}))).optional().map_err(db)?;
        if let Some((id, old)) = old {
            let plan = authorized(&tx, &old, &id)?;
            fence(&tx, &plan, "invalidated", now)?;
        }
        one(tx.execute(
            "UPDATE tasks SET grant_json=json_set(grant_json,'$.project_epoch',?) WHERE owner_id=? AND space_id=? AND task_id=?",
            params![c.execution_epoch,k.owner_id,k.space_id,k.task_id]).map_err(db)?)?;
        tx.commit().map_err(db)?;
        Ok(Self { conn })
    }
}

fn epoch(conn: &Connection, c: &Context) -> Result<u64> {
    conn.query_row("SELECT json_extract(grant_json,'$.project_epoch') FROM tasks WHERE owner_id=? AND space_id=? AND task_id=?",
        params![c.key.owner_id,c.key.space_id,c.key.task_id],|r|r.get(0)).map_err(db)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_rolls_back_on_sqlite_full_and_can_resume_from_v2() {
        let c = Context {
            key: TaskKey {
                owner_id: "owner".into(),
                space_id: "space".into(),
                task_id: "task".into(),
            },
            actor_id: "actor".into(),
            session_id: "session".into(),
            task_revision: 1,
            acceptance_revision: 1,
            policy_revision: 1,
            execution_epoch: 1,
            binding_digest: digest(&"binding"),
        };
        let mut conn = seed(Store::memory("owner").unwrap().connection, &c, 300).unwrap();
        let before = schema(&conn).unwrap();
        let pages: i64 = conn
            .query_row("PRAGMA page_count", [], |r| r.get(0))
            .unwrap();
        conn.pragma_update(None, "max_page_count", pages + 1)
            .unwrap();
        assert!(
            matches!(migrate_on(&mut conn,&c),Err(Error::Storage(ref message)) if message.contains("full"))
        );
        assert!(conn.is_autocommit());
        assert_eq!(before, schema(&conn).unwrap());
        assert_eq!(
            conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            2
        );
        conn.pragma_update(None, "max_page_count", pages + 512)
            .unwrap();
        migrate_on(&mut conn, &c).unwrap();
        assert_eq!(
            conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            3
        );
    }
}
