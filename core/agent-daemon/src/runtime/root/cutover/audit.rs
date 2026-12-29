//! Only the current workspace's registration and encrypted pending-slot
//! fingerprints are retained. Never unprotect, import or restore those files.
use super::*;
use agent_proto::local_tasks::hex;
use agent_storage::local_tasks::store::dispatch::project_scope;
use rusqlite::{Connection, OpenFlags};
use std::collections::BTreeMap;

const REG: &str = "registrations-v1.sqlite3";
type Audit = BTreeMap<String, String>;

// CTSK never opens or upgrades DIR here. Keep its data files pinned against
// writes and deletion until the workspace fence is released. An interrupted
// 10→11 operation must find the identical set, physical IDs and bytes.
pub(super) struct Catalogue {
    files: Vec<(PathBuf, File)>,
    pub(super) digest: String,
}

impl Catalogue {
    pub(super) fn hold(root: &Root) -> Result<Self> {
        let dir = root.path.join(LEDGER);
        let mut files = Vec::new();
        let mut witness = Vec::new();
        for suffix in ["", "-wal", "-journal", "-shm"] {
            let path = dir.join(format!("extension-directory.sqlite3{suffix}"));
            if !exists(&path)? {
                continue;
            }
            if files.is_empty() && !suffix.is_empty() {
                return Err(RECOVER);
            }
            let pin = checked(&path)?;
            let mut file = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&path)
                .map_err(|_| RECOVER)?;
            let id = key(&file)?;
            if id.0 != root.id.0 || key(&pin)? != id {
                return Err(BIND);
            }
            use sha2::Digest;
            let mut hash = sha2::Sha256::new();
            std::io::copy(&mut file, &mut hash).map_err(|_| RECOVER)?;
            witness.push((suffix, id.0, id.1, format!("{:x}", hash.finalize())));
            files.push((path, file));
        }
        Ok(Self {
            files,
            digest: agent_proto::digest(&witness),
        })
    }

    pub(super) fn verify(&self, root: &Root) -> Result<()> {
        let mut held = self.files.iter();
        for suffix in ["", "-wal", "-journal", "-shm"] {
            let path = root
                .path
                .join(LEDGER)
                .join(format!("extension-directory.sqlite3{suffix}"));
            if exists(&path)? {
                let (expected, file) = held.next().ok_or(RECOVER)?;
                if &path != expected || key(file)? != key(&checked(&path)?)? {
                    return Err(BIND);
                }
            }
        }
        if held.next().is_some() {
            return Err(RECOVER);
        }
        Ok(())
    }
}

pub(in crate::runtime::root) struct Configuration {
    pub path: PathBuf,
    _held: Vec<File>,
}

// Config::open may initialize missing directories. Audit must never cause
// registration or key provisioning, even on a fresh CLI-only workspace.
pub(in crate::runtime::root) fn configuration(test: Option<&Path>) -> Result<Configuration> {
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
        // Only the native client's per-scope lock survives a clean shutdown.
        // Verify the empty, single-link regular file before excluding it.
        // Unpublished .tmp files may represent an interrupted write. Never
        // ignore or remove them during either cutover or recovery.
        if depth == 0 && matches!(parts, ["pending-native-v1", _]) && name == LOCK {
            read(&dir.join(LOCK), 0)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::tests::Temp;

    #[test]
    fn unpublished_writes_and_disguised_slot_entries_block_cutover() {
        let app = Temp::new();
        let base = app.0.canonicalize().unwrap();
        let scope = "1".repeat(64);
        let data = base.join("empty");
        fresh(&data, &[]).unwrap();
        let tmp = format!("{}.tmp", "a".repeat(32));
        for (kind, depth) in [
            ("pending-native-v1", 0),
            ("pending-v1", 1),
            ("pending-context-v1", 1),
            ("pending-bot-v1", 1),
            ("pending-learning-v1", 2),
        ] {
            let mut leaf = base.clone();
            for name in std::iter::once(kind).chain(std::iter::repeat_n(scope.as_str(), depth + 1))
            {
                leaf.push(name);
                private(&leaf).unwrap();
            }
            let audit = || slots(&base, &[kind, &scope], depth, &mut Audit::new());
            assert_eq!(audit(), Ok(()));
            for name in [LOCK, tmp.as_str()] {
                let path = leaf.join(name);
                private(&path).unwrap();
                assert!(audit().is_err());
                fs::remove_dir(&path).unwrap();
                fs::hard_link(&data, &path).unwrap();
                assert!(audit().is_err());
                fs::remove_file(&path).unwrap();
                fresh(&path, &[]).unwrap();
                let blocked = OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(&path)
                    .unwrap();
                assert!(audit().is_err());
                drop(blocked);
                assert_eq!(audit().is_ok(), kind == "pending-native-v1" && name == LOCK);
                fs::remove_file(&path).unwrap();
            }
            assert_eq!(audit(), Ok(()));
        }
    }
}

pub(in crate::runtime::root) fn for_target<const V: i64>(
    ledger: &Ledger,
    app: &Path,
) -> Result<String> {
    if !matches!(V, 9 | 10 | 11) {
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
