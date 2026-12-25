//! Workspace authorization only. No credentials, tasks or execution leases live here.
use super::*;
use crate::personal::vault::secure;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use std::{
    fs::File,
    sync::atomic::{AtomicBool, Ordering},
};
const SCHEMA: &str = include_str!("registrations.sql");
// Extending the application registration database never grants an existing
// observation-only key additional access. No change to the CTSK ledger.
const PROJECT_GRANT: &str = "CREATE TABLE local_grants(
 registration_id TEXT PRIMARY KEY REFERENCES registrations(registration_id),
 scope TEXT NOT NULL CHECK(scope='owned.local.checklists')
) STRICT;";
const HISTORY_GRANT: &str = "CREATE TABLE history_grants(
 registration_id TEXT PRIMARY KEY REFERENCES local_grants(registration_id),
 scope TEXT NOT NULL CHECK(scope='owned.local.history.read')
) STRICT;";
const FAILED: &str = "registry_unavailable";
const REQUIRED: &str = "pairing_required";
const ROLE: &str = "runtime.native.v1";
const PROJECT_ROLE: &str = "runtime.project.v1.";

// The single-client R1 slot and each project slot have different keys. The
// role is derived here, never supplied as a client_id by a connecting peer.
fn role(project: Option<&str>) -> Result<String> {
    match project {
        None => Ok(ROLE.into()),
        Some(id) if agent_proto::local_tasks::hex(id, 32) => Ok(format!("{PROJECT_ROLE}{id}")),
        _ => Err(DENIED),
    }
}
pub const TTL: i64 = 24 * 3600 * 1000;
pub fn now() -> Result<i64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| FAILED)?
        .as_millis() as i64)
}
pub struct Config {
    pub path: PathBuf,
    pub(super) isolated: bool,
    _held: Vec<File>,
}
impl Config {
    pub(super) fn fork(&self) -> Result<Self> {
        Ok(Self {
            path: self.path.clone(),
            isolated: self.isolated,
            _held: self
                ._held
                .iter()
                .map(File::try_clone)
                .collect::<std::io::Result<_>>()
                .map_err(|_| DENIED)?,
        })
    }
    pub fn test_root(p: &Path) -> Result<Root> {
        if !cfg!(any(
            test,
            all(debug_assertions, feature = "runtime-isolation")
        )) {
            return Err(DENIED);
        }
        let resolved = Root::resolve(p)?;
        let official = secure::local_data()
            .map_err(|_| DENIED)?
            .canonicalize()
            .map_err(|_| DENIED)?
            .join("Centaurus");
        let a = PathBuf::from(resolved.path.to_string_lossy().to_lowercase());
        let b = PathBuf::from(official.to_string_lossy().to_lowercase());
        if a.starts_with(&b) || b.starts_with(&a) {
            return Err(DENIED);
        }
        Ok(resolved)
    }
    pub fn open(test: Option<&Path>) -> Result<Self> {
        let mut held = vec![];
        let path = if let Some(p) = test {
            let resolved = Self::test_root(p)?;
            held.push(root::directory(&resolved.path)?);
            let marker = resolved.path.join(".runtime-isolated");
            let seal = agent_proto::digest(&("isolated-v1", resolved.id.0, resolved.id.1));
            if !root::exists(&marker)? {
                if resolved
                    .path
                    .read_dir()
                    .map_err(|_| DENIED)?
                    .next()
                    .is_some()
                {
                    return Err(DENIED);
                }
                root::fresh(&marker, seal.as_bytes())?;
            }
            if root::read(&marker, 64)? != seal.as_bytes() {
                return Err(DENIED);
            }
            resolved.path
        } else {
            if cfg!(all(debug_assertions, feature = "runtime-isolation")) {
                return Err(DENIED);
            }
            let mut p = secure::local_data().map_err(|_| DENIED)?;
            for name in ["Centaurus", "Application", "personal"] {
                p.push(name);
                held.push(root::private(&p)?)
            }
            p
        };
        Ok(Self {
            path,
            _held: held,
            isolated: test.is_some(),
        })
    }
    pub fn namespace(&mut self, workspace: &str) -> Result<PathBuf> {
        if !agent_proto::local_tasks::hex(workspace, 64) {
            return Err(DENIED);
        }
        let dir = self.path.join("runtime");
        self._held.push(root::private(&dir)?);
        let p = dir.join(workspace);
        self._held.push(root::private(&p)?);
        Ok(p)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grant {
    pub project: Option<String>,
    pub checklist: bool,
    pub history: bool,
    pub id: String,
    pub epoch: i64,
    pub until: i64,
    pub state: String,
}
fn get(db: &Connection, key: &str) -> rusqlite::Result<Option<Grant>> {
    let mut stmt = db.prepare_cached(
        "SELECT registration_id,auth_epoch,valid_until,state,
         EXISTS(SELECT 1 FROM local_grants g WHERE g.registration_id=r.registration_id),
         EXISTS(SELECT 1 FROM history_grants h WHERE h.registration_id=r.registration_id),client_id
         FROM registrations r WHERE public_key=? LIMIT 2",
    )?;
    let mut rows = stmt.query([key])?;
    let Some(r) = rows.next()? else {
        return Ok(None);
    };
    let client: String = r.get(6)?;
    let project = match client.as_str() {
        ROLE => None,
        value => Some(
            value
                .strip_prefix(PROJECT_ROLE)
                .filter(|s| agent_proto::local_tasks::hex(s, 32))
                .ok_or(rusqlite::Error::InvalidQuery)?
                .to_owned(),
        ),
    };
    let g = Grant {
        project,
        history: r.get(5)?,
        checklist: r.get(4)?,
        id: r.get(0)?,
        epoch: r.get(1)?,
        until: r.get(2)?,
        state: r.get(3)?,
    };
    // A key may never identify two slots, including retired registrations.
    if rows.next()?.is_some() || g.project.is_some() && !(g.checklist && g.history) {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(Some(g))
}
pub struct Registry {
    db: Connection,
    path: PathBuf,
    epoch: String,
    _config: Config,
    _pin: File,
    blocked: AtomicBool,
}
pub(super) enum Decision<'a> {
    Native {
        authority: &'a agent_storage::local_tasks::authority::ExecutionAuthority,
        previous: Option<&'a Grant>,
        receipt: lite::Receipt,
        peer: &'a transport::Peer,
        stopping: &'a AtomicBool,
    },
    #[cfg(test)]
    Fixture,
}
pub(super) fn definition(db: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    let mut q =
        db.prepare("SELECT name,sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY type,name")?;
    let rows = q.query_map([], |r| {
        Ok((r.get(0)?, r.get::<_, String>(1)?.replace("\r\n", "\n")))
    })?;
    rows.collect()
}
impl Registry {
    pub fn start(mut config: Config, workspace: &str, owner: &str, epoch: &str) -> Result<Self> {
        let sid = crate::desktop::handoff::identity()?.0;
        let base = config.namespace(workspace)?;
        let name = "registrations-v1.sqlite3";
        let path = base.join(name);
        // Keep a durable witness. A missing established registry must not be recreated.
        let witnesses = config.path.join("registries");
        config._held.push(root::private(&witnesses)?);
        let marker = witnesses.join(format!("{workspace}.bound"));
        let first = !root::exists(&marker)?;
        if first {
            for suffix in ["", "-wal", "-shm", "-journal"] {
                if root::exists(&base.join(format!("{name}{suffix}")))? {
                    return Err(FAILED);
                }
            }
            root::fresh(&marker, workspace.as_bytes())?;
            root::fresh(&path, &[])?;
        } else if root::read(&marker, 64)? != workspace.as_bytes() {
            return Err(FAILED);
        }
        root::check_db(&base, name)?;
        let pin = root::checked(&path)?;
        let mut db = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|_| FAILED)?;
        db.busy_timeout(std::time::Duration::from_secs(2))
            .map_err(|_| FAILED)?;
        db.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL;",
        )
        .map_err(|_| FAILED)?;
        if first {
            db.execute_batch("PRAGMA journal_mode=WAL;")
                .map_err(|_| FAILED)?
        }
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| FAILED)?;
        if first {
            tx.execute_batch(SCHEMA).map_err(|_| FAILED)?;
            tx.execute_batch(PROJECT_GRANT).map_err(|_| FAILED)?;
            tx.execute_batch(HISTORY_GRANT).map_err(|_| FAILED)?;
            tx.execute(
                "INSERT INTO workspace_state VALUES(?,?,?,?,0)",
                params![sid, workspace, owner, epoch],
            )
            .map_err(|_| FAILED)?;
        } else {
            let reference = Connection::open_in_memory().map_err(|_| FAILED)?;
            reference.execute_batch(SCHEMA).map_err(|_| FAILED)?;
            if definition(&reference).map_err(|_| FAILED)? == definition(&tx).map_err(|_| FAILED)? {
                tx.execute_batch(PROJECT_GRANT).map_err(|_| FAILED)?;
            }
            reference.execute_batch(PROJECT_GRANT).map_err(|_| FAILED)?;
            // A checklist-only registration must not gain access to old messages.
            if definition(&reference).map_err(|_| FAILED)? == definition(&tx).map_err(|_| FAILED)? {
                tx.execute_batch(HISTORY_GRANT).map_err(|_| FAILED)?;
            }
            reference.execute_batch(HISTORY_GRANT).map_err(|_| FAILED)?;
            if definition(&reference).map_err(|_| FAILED)? != definition(&tx).map_err(|_| FAILED)? {
                return Err(FAILED);
            }
            let clean:i64=tx.query_row("SELECT clean_shutdown FROM workspace_state WHERE user_key=? AND workspace_id=? AND owner_id=? AND (SELECT count(*) FROM workspace_state)=1 AND (SELECT user_version FROM pragma_user_version)=1 AND (SELECT journal_mode FROM pragma_journal_mode)='wal' AND (SELECT integrity_check FROM pragma_integrity_check LIMIT 1)='ok' AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",params![sid,workspace,owner],|r|r.get(0)).map_err(|_|FAILED)?;
            if clean == 0 {
                tx.execute("UPDATE registrations SET state='frozen',auth_epoch=auth_epoch+1 WHERE state='active'",[]).map_err(|_|FAILED)?;
            }
            tx.execute(
                "UPDATE workspace_state SET instance_epoch=?,clean_shutdown=0",
                [epoch],
            )
            .map_err(|_| FAILED)?;
        }
        tx.commit().map_err(|_| FAILED)?;
        let s = Self {
            db,
            path,
            epoch: epoch.into(),
            _config: config,
            _pin: pin,
            blocked: AtomicBool::new(false),
        };
        s.check(false)?;
        Ok(s)
    }
    fn reader(&self) -> Result<Connection> {
        if root::key(&root::checked(&self.path)?)? != root::key(&self._pin)? {
            return Err(FAILED);
        }
        let db = Connection::open_with_flags(
            &self.path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|_| FAILED)?;
        db.execute_batch(
            "PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; PRAGMA busy_timeout=100",
        )
        .map_err(|_| FAILED)?;
        Ok(db)
    }
    fn check(&self, clean: bool) -> Result<()> {
        self.reader()?
            .query_row(
                "SELECT 1 FROM workspace_state WHERE instance_epoch=? AND clean_shutdown=?",
                params![self.epoch, clean],
                |_| Ok(()),
            )
            .map_err(|_| FAILED)
    }
    pub fn lookup(&self, key: &str) -> Result<Option<Grant>> {
        if self.blocked.load(Ordering::Acquire) {
            return Err(FAILED);
        }
        get(&self.db, key).map_err(|_| FAILED)
    }
    pub fn active(&self, key: &str) -> Result<Grant> {
        let g = self.lookup(key)?.ok_or(REQUIRED)?;
        if g.state != "active" || g.until <= now()? {
            return Err(REQUIRED);
        }
        Ok(g)
    }
    #[cfg(test)]
    pub fn pair(&mut self, key: &str, before: Option<&Grant>, until: i64) -> Result<Grant> {
        self.commit_pair(key, None, before, until, Decision::Fixture)
    }
    pub(super) fn commit_pair(
        &mut self,
        key: &str,
        project: Option<&str>,
        before: Option<&Grant>,
        until: i64,
        decision: Decision<'_>,
    ) -> Result<Grant> {
        let client = role(project)?;
        if before.is_some_and(|g| g.project.as_deref() != project)
            || self.blocked.load(Ordering::Acquire)
            || until <= now()?
            || until > now()? + TTL
        {
            return Err(DENIED);
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| FAILED)?;
        tx.query_row(
            "SELECT 1 FROM workspace_state WHERE instance_epoch=? AND clean_shutdown=0",
            [&self.epoch],
            |_| Ok(()),
        )
        .map_err(|_| FAILED)?;
        if get(&tx, key).map_err(|_| FAILED)?.as_ref() != before {
            return Err(DENIED);
        }
        let changed = match before {
            Some(g) if g.state == "frozen" && g.until == until => tx.execute(
                "UPDATE registrations SET state='active',auth_epoch=auth_epoch+1
                 WHERE registration_id=? AND auth_epoch=? AND state='frozen'
                 AND public_key=? AND valid_until=?",
                params![g.id, g.epoch, key, until],
            ),
            Some(_) => return Err(DENIED),
            None => {
                tx.execute(
                    "UPDATE registrations SET state='revoked',auth_epoch=auth_epoch+1
                     WHERE client_id=? AND state<>'revoked'",
                    [&client],
                )
                .map_err(|_| FAILED)?;
                tx.execute(
                    "INSERT INTO registrations SELECT user_key,workspace_id,owner_id,
                     ?,?,?,'[]','session.describe,client.revoke',1,?,'active'
                     FROM workspace_state WHERE instance_epoch=? AND clean_shutdown=0",
                    params![random(16)?, client, key, until, self.epoch],
                )
            }
        }
        .map_err(|_| FAILED)?;
        if changed != 1 {
            return Err(DENIED);
        }
        if before.is_none() {
            if tx.execute("INSERT INTO local_grants SELECT registration_id,'owned.local.checklists' FROM registrations WHERE public_key=? AND client_id=? AND state='active'",params![key,client]).map_err(|_|FAILED)? != 1 {return Err(FAILED)}
            if tx.execute("INSERT INTO history_grants SELECT registration_id,'owned.local.history.read' FROM registrations WHERE public_key=? AND client_id=? AND state='active'",params![key,client]).map_err(|_|FAILED)? != 1 {return Err(FAILED)}
        }
        let grant = get(&tx, key).map_err(|_| FAILED)?.ok_or(FAILED)?;
        // BEGIN IMMEDIATE may have waited past the deadline. Consume the
        // private envelope once, without any UI or pipe I/O in this transaction.
        match decision {
            Decision::Native {
                authority,
                previous,
                receipt,
                peer,
                stopping,
            } => {
                if !receipt.approved()
                    || !peer.alive()
                    || stopping.load(Ordering::Acquire)
                    || until <= now()?
                {
                    return Err("cancelled");
                }
                // A cancelled replacement must not evict the original actor.
                // Once confirmed, fence its workers before publishing the grant.
                if let Some(g) = previous {
                    authority.revoke(&g.id, g.epoch as u64)?;
                }
            }
            #[cfg(test)]
            Decision::Fixture => {}
        }
        self.blocked.store(true, Ordering::Release);
        tx.commit().map_err(|_| FAILED)?;
        if get(&self.reader()?, key).map_err(|_| FAILED)? != Some(grant.clone()) {
            return Err(FAILED);
        }
        self.blocked.store(false, Ordering::Release);
        Ok(grant)
    }
    pub fn current(&self, project: Option<&str>) -> Result<Option<Grant>> {
        if self.blocked.load(Ordering::Acquire) {
            return Err(FAILED);
        }
        let key: Option<String> = self
            .db
            .query_row(
                "SELECT public_key FROM registrations WHERE client_id=? AND state<>'revoked'",
                [role(project)?],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| FAILED)?;
        match key {
            Some(k) => self.lookup(&k),
            None => Ok(None),
        }
    }
    pub fn revoke(&mut self, key: &str, grant: &Grant) -> Result<()> {
        // All reads, confirmations and outbound status frames pass the same fence.
        if self.lookup(key)?.as_ref() != Some(grant) || grant.state == "revoked" {
            return Err(DENIED);
        }
        self.blocked.store(true, Ordering::Release);
        if self.db.execute("UPDATE registrations SET state='revoked',auth_epoch=auth_epoch+1 WHERE registration_id=? AND auth_epoch=? AND public_key=? AND state IN ('active','frozen')",params![grant.id,grant.epoch,key]).map_err(|_|FAILED)?!=1{return Err(FAILED)}
        let g = get(&self.reader()?, key)
            .map_err(|_| FAILED)?
            .ok_or(FAILED)?;
        if g.state != "revoked" || g.epoch != grant.epoch + 1 || g.id != grant.id {
            return Err(FAILED);
        }
        self.blocked.store(false, Ordering::Release);
        Ok(())
    }
    pub fn finish(&mut self) -> Result<()> {
        if self.blocked.load(Ordering::Acquire) {
            return Err(FAILED);
        }
        self.blocked.store(true, Ordering::Release);
        if self.db.execute("UPDATE workspace_state SET clean_shutdown=1 WHERE instance_epoch=? AND clean_shutdown=0",[&self.epoch]).map_err(|_|FAILED)?!=1{return Err(FAILED)}
        self.check(true)
    }
}
