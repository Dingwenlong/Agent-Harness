//! Only the current workspace's registration and encrypted pending-slot
//! fingerprints are retained. Never unprotect, import or restore those files.
use super::*;
use agent_proto::local_tasks::hex;
use agent_storage::local_tasks::store::dispatch::project_scope;
use rusqlite::{Connection, OpenFlags};
use std::collections::BTreeMap;

const REG: &str = "registrations-v1.sqlite3";
type Audit = BTreeMap<String, String>;

pub(super) struct Configuration {
    pub path: PathBuf,
    _held: Vec<File>,
}

// Config::open may initialize missing directories. Audit must never cause
// registration or key provisioning, even on a fresh CLI-only workspace.
pub(super) fn configuration(test: Option<&Path>) -> Result<Configuration> {
    if let Some(test) = test {
        let path = Config::test_root(test)?.path;
        return Ok(Configuration {
            _held: vec![directory(&path)?],
            path,
        });
    }
    if cfg!(any(
        test,
        all(debug_assertions, feature = "runtime-isolation")
    )) {
        return Err(DENIED);
    }
    let mut path = secure::local_data().map_err(|_| DENIED)?;
    let mut _held = vec![];
    for name in ["Centaurus", "Application", "personal"] {
        path.push(name);
        if exists(&path)? {
            _held.push(directory(&path)?);
        }
    }
    Ok(Configuration { path, _held })
}

fn reader(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(|_| RECOVER)?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")
        .map_err(|_| RECOVER)?;
    Ok(db)
}

// Hold the entire managed path before inspecting a slot. A missing folder
// means no pending requests; it must not be created as a side effect.
fn open(base: &Path, parts: &[&str]) -> Result<Option<(PathBuf, Vec<File>)>> {
    let mut held = vec![];
    let mut p = base.to_owned();
    for name in parts {
        p.push(name);
        if !exists(&p)? {
            return Ok(None);
        }
        held.push(directory(&p)?);
    }
    Ok(Some((p, held)))
}

fn slots(base: &Path, parts: &[&str], depth: usize, audit: &mut Audit) -> Result<()> {
    let Some((dir, _held)) = open(base, parts)? else {
        return Ok(());
    };
    for entry in fs::read_dir(&dir).map_err(|_| RECOVER)? {
        let name = entry
            .map_err(|_| RECOVER)?
            .file_name()
            .into_string()
            .map_err(|_| RECOVER)?;
        if depth == 0 && (name == LOCK || name.strip_suffix(".tmp").is_some_and(|s| hex(s, 32))) {
            continue;
        }
        if !hex(&name, 64) {
            return Err(RECOVER);
        }
        if depth == 0 {
            let bytes = read(&dir.join(&name), 8192)?;
            if bytes.is_empty() {
                return Err(RECOVER);
            }
            audit.insert(
                agent_proto::digest(&(parts, &name)),
                agent_proto::sha256(&bytes),
            );
        } else {
            let mut next = parts.to_vec();
            next.push(&name);
            slots(base, &next, depth - 1, audit)?;
        }
    }
    Ok(())
}

pub(super) fn for_target<const V: i64>(ledger: &Ledger, app: &Path) -> Result<String> {
    // Only the isolated test host can ever select an unpublished target.
    if !matches!(V, 9 | 10)
        && !(cfg!(all(test, debug_assertions, feature = "runtime-isolation")) && V == 11)
    {
        return Err(RECOVER);
    }
    if !exists(app)? {
        return Ok(agent_proto::digest(&(&ledger.workspace, Audit::new())));
    }
    let _app = directory(app)?;
    let mut audit = Audit::new();
    let workspace = &ledger.workspace;
    let owner = &ledger.owner;
    let client = ledger.authority.client_id();
    for kind in ["pending-v1", "pending-context-v1", "pending-bot-v1"] {
        let before = audit.len();
        slots(app, &[kind, &client], 1, &mut audit)?;
        // 8→9 keeps the original receipt recovery path. 9→10 requires a
        // fully reconciled source, even when no registry exists yet.
        if (V >= 10 || kind == "pending-bot-v1") && audit.len() != before {
            return Err(RECOVER);
        }
    }
    #[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
    if V == 11 {
        // No registration is needed to discover old or orphaned clients.
        let scope = agent_proto::digest(&("learning-workspace-v1", workspace, owner));
        slots(app, &["pending-learning-v1", &scope], 2, &mut audit)?;
        if !audit.is_empty() {
            return Err(RECOVER);
        }
    }
    let reg = open(app, &["runtime", workspace])?;
    let witnesses = open(app, &["registries"])?;
    let witness = witnesses
        .as_ref()
        .map(|(p, _)| p.join(format!("{workspace}.bound")));
    let registry_present = match &reg {
        Some((dir, _)) => exists(&dir.join(REG))?,
        None => false,
    };
    let bound = match &witness {
        Some(p) => exists(p)?,
        None => false,
    };
    if !registry_present && !bound {
        return Ok(agent_proto::digest(&(workspace, audit)));
    }
    let (dir, _held) = reg.ok_or(BIND)?;
    if read(&witness.ok_or(BIND)?, 64)? != workspace.as_bytes() {
        return Err(BIND);
    }
    check_db(&dir, REG)?;
    let path = dir.join(REG);
    let _pin = checked(&path)?;
    let db = reader(&path)?;
    let valid: bool = db
        .query_row(
            "SELECT COUNT(*)=1 FROM workspace_state WHERE workspace_id=?1 AND owner_id=?2",
            [workspace, owner],
            |r| r.get(0),
        )
        .map_err(|_| RECOVER)?;
    if !valid {
        return Err(BIND);
    }
    for suffix in ["", "-wal", "-journal"] {
        let file = dir.join(format!("{REG}{suffix}"));
        if exists(&file)? {
            use sha2::Digest;
            let mut h = sha2::Sha256::new();
            std::io::copy(&mut checked(&file)?, &mut h).map_err(|_| RECOVER)?;
            audit.insert(format!("{REG}{suffix}"), format!("{:x}", h.finalize()));
        }
    }
    let task = reader(&ledger.pins.path.join(DB))?;
    let mut q = task
        .prepare("SELECT space_id FROM spaces WHERE owner_id=?1")
        .map_err(|_| RECOVER)?;
    let projects = q
        .query_map([owner], |r| r.get::<_, String>(0))
        .map_err(|_| RECOVER)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| RECOVER)?;
    let mut q=db.prepare("SELECT registration_id,client_id,public_key FROM registrations WHERE workspace_id=?1 AND owner_id=?2").map_err(|_|RECOVER)?;
    let rows = q
        .query_map([workspace, owner], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|_| RECOVER)?;
    for row in rows {
        let (id, role, key) = row.map_err(|_| RECOVER)?;
        let (role, project) = match role.as_str() {
            "runtime.native.v1" => ("runtime.native.v1", None),
            other => (
                "runtime.project.v1",
                Some(other.strip_prefix("runtime.project.v1.").ok_or(BIND)?),
            ),
        };
        let client = agent_proto::digest(&(role, &key));
        for space in &projects {
            if project.is_some_and(|p| p != space) {
                continue;
            }
            let scope = project_scope(workspace, owner, space, &id);
            let directory = agent_proto::digest(&("r1-pending-scope-v1", &client, scope));
            let before = audit.len();
            slots(app, &["pending-native-v1", &directory], 0, &mut audit)?;
            if V >= 10 && audit.len() != before {
                return Err(RECOVER);
            }
        }
    }
    ledger.pins.verify()?;
    Ok(agent_proto::digest(&(workspace, audit)))
}
