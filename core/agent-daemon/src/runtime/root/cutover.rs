//! Explicit, offline upgrade only. The launcher never calls this on open.
//! A restart can prove that the file is intact, but cannot roll it back.
use super::*;
use agent_storage::local_tasks::store::{cloud, ctsk9::Offline};
mod audit;

pub(super) const MARKER: &str = "ctsk9.pending";
#[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
pub(in crate::runtime) fn audit_fixture(ledger: &Ledger, app: &Path) -> Result<String> {
    audit::collect(ledger, app)
}
const COPIES: &str = "ctsk9-backups";
const COPY: &str = "verified-v8.sqlite3";
const SCOPES: &str = "original-scopes.sha256";
const MARK_SIZE: usize = 32 + 64 + 64;

struct Backup {
    name: String,
    parent: File,
    dir: File,
    copy: File,
    path: PathBuf,
}

impl Backup {
    fn open(root: &Root, prior: Option<&str>) -> Result<Self> {
        let base = root.path.join(COPIES);
        let parent = if prior.is_none() {
            private(&base)?
        } else {
            directory(&base)?
        };
        let name = match prior {
            Some(s) if agent_proto::local_tasks::hex(s, 32) => s.to_owned(),
            Some(_) => return Err(RECOVER),
            None => random(16)?,
        };
        let path = base.join(&name);
        if prior.is_none() {
            secure::create_new_private(&path).map_err(|_| RECOVER)?;
        }
        let dir = directory(&path)?;
        if prior.is_none() {
            if fs::read_dir(&path).map_err(|_| RECOVER)?.next().is_some() {
                return Err(RECOVER);
            }
            fresh(&path.join(COPY), &[])?;
        }
        let copy = checked(&path.join(COPY))?;
        let backup = Self {
            name,
            parent,
            dir,
            copy,
            path,
        };
        backup.verify(root)?;
        Ok(backup)
    }

    fn verify(&self, root: &Root) -> Result<()> {
        root.verify()?;
        check_db(&self.path, COPY)?;
        for (held, current) in [
            (&self.parent, directory(&root.path.join(COPIES))?),
            (&self.dir, directory(&self.path)?),
            (&self.copy, checked(&self.path.join(COPY))?),
        ] {
            if key(held)?.0 != root.id.0 || key(held)? != key(&current)? {
                return Err(BIND);
            }
        }
        Ok(())
    }

    fn seal(&self, workspace: &str, digest: &str) -> Result<String> {
        let id = key(&self.copy)?;
        Ok(agent_proto::digest(&(
            "ctsk9-pending-v1",
            workspace,
            &self.name,
            id.0,
            id.1,
            digest,
            read(&self.path.join(SCOPES), 64)?,
        )))
    }

    fn fence(&self, root: &Root, workspace: &str, digest: &str) -> Result<()> {
        self.verify(root)?;
        let data = format!("{}{digest}{}", self.name, self.seal(workspace, digest)?);
        let source = self.path.join("preparing");
        fresh(&source, data.as_bytes())?;
        secure::publish(&source, &root.path.join(MARKER), false).map_err(|_| RECOVER)?;
        if read(&root.path.join(MARKER), MARK_SIZE)? != data.as_bytes() {
            return Err(RECOVER);
        }
        Ok(())
    }
}

fn with_pins<T>(
    pins: &Pins,
    backup: &Backup,
    test: impl FnOnce(Offline<'_>) -> Result<T>,
) -> Result<T> {
    let path = pins.path.join(DB);
    let copy = backup.path.join(COPY);
    let (f, file_id) = secure::project_file(&path).map_err(|_| BIND)?;
    if key(&f)? != key(&pins.db)? || key(&f)? == key(&backup.copy)? {
        return Err(BIND);
    }
    let verify = || {
        pins.verify()?;
        backup.verify(&pins.root)
    };
    verify()?;
    test(Offline {
        ledger: &path,
        backup: &copy,
        owner: &pins.owner,
        file_id: &file_id,
        verify_pins: &verify,
    })
}

// The file and schema are rechecked under the same root lock on both
// paths. This cannot create a backup, invent a binding, or install a table.
fn release(root: &Root, app: &Path, expected: Option<i64>) -> Result<i64> {
    if exists(&root.path.join(STAGING))? || exists(&root.path.join(NEXT_MARKER))? {
        return Err(RECOVER);
    }
    let marker = root.path.join(MARKER);
    let data = String::from_utf8(read(&marker, MARK_SIZE)?).map_err(|_| RECOVER)?;
    if !agent_proto::local_tasks::hex(&data, MARK_SIZE) {
        return Err(RECOVER);
    }
    let (name, rest) = data.split_at(32);
    let (digest, seal) = rest.split_at(64);
    let backup = Backup::open(root, Some(name))?;
    let ledger = Ledger::existing(root, None, true)?;
    if backup.seal(&ledger.workspace, digest)? != seal
        || read(&backup.path.join(SCOPES), 64)? != audit::collect(&ledger, app)?.as_bytes()
    {
        return Err(BIND);
    }
    let version = ledger.store.as_ref().ok_or(RECOVER)?.schema_version()?;
    if expected.is_some_and(|v| v != version) {
        return Err(RECOVER);
    }
    let pins = ledger.pins.clone();
    drop(ledger);
    with_pins(&pins, &backup, |f| {
        f.verify_recovery(digest, version)?;
        drop(cloud::connection(f.ledger, f.owner)?);
        (f.verify_pins)()
    })?;
    if read(&marker, MARK_SIZE)? != data.as_bytes() {
        return Err(RECOVER);
    }
    let verified = backup.path.join("verified");
    secure::publish(&marker, &verified, false).map_err(|_| RECOVER)?;
    if exists(&marker)? || read(&verified, MARK_SIZE)? != data.as_bytes() {
        return Err(RECOVER);
    }
    Ok(version)
}

pub(crate) fn verify_9(root: &Root, test: Option<&Path>) -> Result<i64> {
    let _lock = root.lock()?;
    let app = audit::configuration(test)?;
    release(root, &app.path, None)
}

#[cfg(test)]
pub(crate) fn migrate_9(root: &Root, rehearsal: bool) -> Result<i64> {
    let temp = crate::runtime::tests::Temp::new();
    migrate_9_for(root, Some(&temp.0), rehearsal)
}

pub(crate) fn migrate_9_for(root: &Root, test: Option<&Path>, rehearsal: bool) -> Result<i64> {
    let _lock = root.lock()?;
    let ledger = Ledger::open_v8(root)?;
    let app = audit::configuration(test)?;
    let audit = audit::collect(&ledger, &app.path)?;
    let pins = ledger.pins.clone();
    let workspace = ledger.workspace.clone();
    drop(ledger);
    let backup = Backup::open(root, None)?;
    fresh(&backup.path.join(SCOPES), audit.as_bytes())?;
    with_pins(&pins, &backup, |f| {
        let prepared = f.prepare(|digest| backup.fence(root, &workspace, digest))?;
        // The restore proof must reopen through the unmodified v8 checks.
        drop(Ledger::existing(root, None, false)?);
        let installed = prepared.install()?;
        if rehearsal {
            installed.rollback()?;
        }
        Ok(())
    })?;
    pins.verify()?;
    release(root, &app.path, Some(if rehearsal { 8 } else { 9 }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::tests::Temp;

    #[test]
    fn exclusive_upgrade_rehearsal_preserves_the_v8_identity_then_reopens_v9() {
        let tmp = Temp::new();
        let root = tmp.root();
        let workspace = {
            let _guard = root.lock().unwrap();
            let ledger = init(&root, None).unwrap();
            assert_eq!(migrate_9(&root, false), Err(BUSY));
            ledger.workspace
        };
        assert_eq!(migrate_9(&root, true), Ok(8));
        assert_eq!(Ledger::open_v8(&root).unwrap().workspace, workspace);
        assert_eq!(migrate_9(&root, false), Ok(9));
        assert_eq!(migrate_9(&root, false), Err("schema_incompatible"));
        assert!(Ledger::open_v8(&root).is_err());
        let ledger = Ledger::open(&root).unwrap();
        assert_eq!(ledger.workspace, workspace);
        assert_eq!(ledger.store.unwrap().schema_version(), Ok(9));
    }

    #[test]
    fn interrupted_migration_reopens_only_after_explicit_bound_verification() {
        for (install, tamper) in [(false, false), (true, false), (true, true)] {
            let tmp = Temp::new();
            let app = Temp::new();
            let root = tmp.root();
            {
                let _guard = root.lock().unwrap();
                let ledger = init(&root, None).unwrap();
                let audit = audit::collect(&ledger, &app.0).unwrap();
                let pins = ledger.pins.clone();
                let workspace = ledger.workspace.clone();
                drop(ledger);
                let backup = Backup::open(&root, None).unwrap();
                fresh(&backup.path.join(SCOPES), audit.as_bytes()).unwrap();
                with_pins(&pins, &backup, |f| {
                    let prepared = f.prepare(|digest| backup.fence(&root, &workspace, digest))?;
                    if install {
                        prepared.install()?;
                    }
                    Ok(())
                })
                .unwrap();
                if tamper {
                    rusqlite::Connection::open(backup.path.join(COPY))
                        .unwrap()
                        .execute_batch("CREATE TABLE unexpected_v8_backup_change(value);")
                        .unwrap();
                }
            }
            assert!(matches!(Ledger::open(&root), Err(RECOVER)));
            assert_eq!(migrate_9(&root, false), Err(RECOVER));
            if tamper {
                assert!(verify_9(&root, Some(&app.0)).is_err());
                assert!(matches!(Ledger::open(&root), Err(RECOVER)));
            } else {
                let version = if install { 9 } else { 8 };
                assert_eq!(verify_9(&root, Some(&app.0)), Ok(version));
                assert_eq!(
                    Ledger::open(&root).unwrap().store.unwrap().schema_version(),
                    Ok(version)
                );
            }
        }
    }
}
