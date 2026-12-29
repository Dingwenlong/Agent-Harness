//! The directory has an independent offline switch. CTSK cutover never
//! creates this file and a normal desktop open never accepts a new one.
use super::*;
use agent_proto::{digest, local_tasks::hex};
use agent_storage::local_tasks::store::gateway::Offline;

pub(super) const MARKER: &str = "dir3.pending";
const NAME: &str = "extension-directory.sqlite3";
const BACKUPS: &str = "dir3-backups";
const SAVED: &str = "verified-dir2.sqlite3";

fn identity(pins: &Pins, file: &File) -> Result<String> {
    pins.verify()?;
    check_db(&pins.path, NAME)?;
    let id = key(file)?;
    let parent = key(&pins.dir)?;
    if id != key(&checked(&pins.path.join(NAME))?)?
        || id.0 != pins.root.id.0
        || id == key(&pins.db)?
    {
        return Err(BIND);
    }
    Ok(digest(&(
        "DIR3",
        pins.root.id.0,
        pins.root.id.1,
        parent.1,
        id.1,
    )))
}

pub(super) fn attach(ledger: &mut Ledger) -> Result<()> {
    let store = ledger.store.as_mut().ok_or(RECOVER)?;
    let pins = ledger.pins.clone();
    let path = pins.path.join(NAME);
    if store.schema_version()? != 11 || !exists(&path)? {
        return Ok(());
    }
    let file = checked(&path)?;
    let profile = pins.root.path.clone();
    store.attach_directory(
        move || {
            let physical = identity(&pins, &file)?;
            Ok((path.clone(), pins.binding.clone(), physical))
        },
        move |v| crate::local_tasks::directory::gateway_source(&profile, v),
    )
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Fence {
    instance: String,
    identity: String,
    binding: String,
    workspace: String,
    app: String,
    before: String,
    backup: Option<String>,
    target: i64,
}
fn backup_id(f: &File) -> Result<String> {
    let id = key(f)?;
    Ok(digest(&(id.0, id.1)))
}
fn source(offline: &Offline<'_>, backup: &Path, fence: &Fence) -> Result<()> {
    if let Some(id) = &fence.backup {
        let saved = checked(backup)?;
        if backup_id(&saved)? != *id {
            return Err(BIND);
        }
        let original = Offline {
            path: backup,
            ..*offline
        };
        if original.intact_source()? != fence.before {
            return Err(RECOVER);
        }
    }
    Ok(())
}
pub(in crate::runtime) fn run(root: &Root, test: Option<&Path>, cmd: &str) -> Result<i64> {
    let _lock = root.lock()?;
    let verify = cmd == "--verify-dir3";
    let initialize = cmd == "--init-dir3";
    let rehearse = cmd == "--rehearse-dir3";
    cutover::require_no_other_marker(root, verify.then_some(MARKER))?;
    if exists(&root.path.join(STAGING))? {
        return Err(RECOVER);
    }
    let ledger = Ledger::existing(root, None, Store::existing)?;
    let store = ledger.store.as_ref().ok_or(RECOVER)?;
    if store.schema_version()? != 11 || !store.directory_offline_ready()? {
        return Err(RECOVER);
    }
    let app = cutover::audit::configuration(test)?;
    let scopes = cutover::audit::for_target::<11>(&ledger, &app.path)?;
    let pins = &*ledger.pins;
    let path = pins.path.join(NAME);
    let marker = root.path.join(MARKER);
    if initialize {
        for suffix in ["", "-journal", "-wal", "-shm"] {
            if exists(&pins.path.join(format!("{NAME}{suffix}")))? {
                return Err(RECOVER);
            }
        }
        fresh(&path, &[])?;
    }
    sidecars(&pins.path, NAME, true)?;
    let file = checked(&path)?;
    let physical = identity(pins, &file)?;
    let prior = if verify {
        Some(serde_json::from_slice::<Fence>(&read(&marker, 2048)?).map_err(|_| RECOVER)?)
    } else {
        None
    };
    let instance = match &prior {
        Some(f) if hex(&f.instance, 64) => f.instance.clone(),
        Some(_) => return Err(BIND),
        None => random(32)?,
    };
    let base = root.path.join(BACKUPS);
    let parent = if verify {
        directory(&base)?
    } else {
        private(&base)?
    };
    let dest = base.join(&instance);
    if !verify {
        secure::create_new_private(&dest).map_err(|_| RECOVER)?;
    }
    let folder = directory(&dest)?;
    let backup = dest.join(SAVED);
    let check = || {
        if identity(pins, &file)? != physical
            || key(&parent)? != key(&directory(&base)?)?
            || key(&folder)? != key(&directory(&dest)?)?
            || cutover::audit::for_target::<11>(&ledger, &app.path)? != scopes
        {
            return Err(BIND);
        }
        cutover::require_no_other_marker(root, Some(MARKER))
    };
    let offline = Offline {
        path: &path,
        identity: &physical,
        binding: &pins.binding,
        verify_pins: &check,
    };
    if !verify {
        let handle = if initialize {
            None
        } else {
            fresh(&backup, &[])?;
            Some(checked(&backup)?)
        };
        offline.install(
            &instance,
            handle.as_ref().map(|_| backup.as_path()),
            rehearse,
            |before| {
                check()?;
                let fence = Fence {
                    instance: instance.clone(),
                    identity: physical.clone(),
                    binding: pins.binding.clone(),
                    workspace: ledger.workspace.clone(),
                    app: scopes.clone(),
                    before: before.to_owned(),
                    backup: handle.as_ref().map(backup_id).transpose()?,
                    target: if rehearse { 2 } else { 3 },
                };
                source(&offline, &backup, &fence)?;
                let data = serde_json::to_vec(&fence).map_err(|_| RECOVER)?;
                let preparing = dest.join("preparing");
                fresh(&preparing, &data)?;
                secure::publish(&preparing, &marker, false).map_err(|_| RECOVER)?;
                if read(&marker, 2048)? != data {
                    return Err(BIND);
                }
                Ok(())
            },
        )?;
    }
    let bytes = read(&marker, 2048)?;
    let fence: Fence = serde_json::from_slice(&bytes).map_err(|_| RECOVER)?;
    if fence.instance != instance
        || fence.identity != physical
        || fence.binding != pins.binding
        || fence.workspace != ledger.workspace
        || fence.app != scopes
    {
        return Err(BIND);
    }
    source(&offline, &backup, &fence)?;
    let version = if offline.verify().ok().as_ref() == Some(&instance) {
        if fence.target != 3 || offline.intact_target()? != fence.before {
            return Err(RECOVER);
        }
        3
    } else {
        if offline.intact_source()? != fence.before {
            return Err(RECOVER);
        }
        2
    };
    if !verify && version != fence.target {
        return Err(RECOVER);
    }
    check()?;
    let published = dest.join("verified");
    secure::publish(&marker, &published, false).map_err(|_| RECOVER)?;
    if exists(&marker)? || read(&published, 2048)? != bytes {
        return Err(BIND);
    }
    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::tests::Temp;
    use rusqlite::Connection;
    #[test]
    fn dir3_cutover_refuses_live_handles_and_verifies_in_place_rehearsal() {
        let profile = Temp::new();
        let app = Temp::new();
        let test = Some(app.0.as_path());
        let root = profile.root();
        {
            let _lock = root.lock().unwrap();
            init(&root, None).unwrap();
        }
        assert!(run(&root, test, "--init-dir3").is_err());
        migrate_9_for(&root, test, false).unwrap();
        migrate_10_for(&root, test, false).unwrap();
        migrate_11_for(&root, test, false).unwrap();
        let path = root.path.join(LEDGER).join(NAME);
        assert!(!path.exists());
        let old = Connection::open(&path).unwrap();
        old.execute_batch(include_str!(
            "../../../../agent-storage/src/local_tasks/store/gateway/dir2.sql"
        ))
        .unwrap();
        old.execute_batch(
            "INSERT INTO package_drafts VALUES('demo','a','skills','title','1','draft')",
        )
        .unwrap();
        let original = key(&checked(&path).unwrap()).unwrap();
        assert_eq!(run(&root, test, "--to-dir3"), Err(RECOVER));
        drop(old);
        assert_eq!(run(&root, test, "--rehearse-dir3"), Ok(2));
        assert_eq!(key(&checked(&path).unwrap()).unwrap(), original);
        assert_eq!(run(&root, test, "--to-dir3"), Ok(3));
        assert_eq!(key(&checked(&path).unwrap()).unwrap(), original);
        assert_eq!(run(&root, test, "--init-dir3"), Err(RECOVER));
        let db = Connection::open(&path).unwrap();
        let content: String = db
            .query_row("SELECT content FROM package_drafts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(content, "draft");
        assert!(db.execute_batch("DELETE FROM package_drafts").is_err());
        drop(db);
        // Simulate loss of the final reply before the maintenance flag is published.
        let instance: String = Connection::open(&path)
            .unwrap()
            .query_row("SELECT instance FROM dir3_instance", [], |r| r.get(0))
            .unwrap();
        let final_path = root.path.join(BACKUPS).join(instance).join("verified");
        fs::rename(&final_path, root.path.join(MARKER)).unwrap();
        assert!(Ledger::open(&root).is_err());
        assert_eq!(run(&root, test, "--verify-dir3"), Ok(3));
        assert!(final_path.is_file());
        assert!(Ledger::open(&root).is_ok());
    }
}
