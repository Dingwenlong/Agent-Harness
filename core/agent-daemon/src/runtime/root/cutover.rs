//! Explicit, offline upgrade only. The launcher never calls this on open.
//! A restart can prove that the file is intact, but cannot roll it back.
use super::*;
use agent_storage::local_tasks::store::{cloud, ctsk9::Migration};
use std::cell::OnceCell;
pub(super) mod audit;

pub(super) const MARKER_9: &str = "ctsk9.pending";
pub(super) const MARKER_10: &str = "ctsk10.pending";
pub(super) const MARKER_11: &str = "ctsk11.pending";
pub(super) const MARKERS: [&str; 4] = [MARKER_9, MARKER_10, MARKER_11, directory_upgrade::MARKER];

pub(super) fn require_no_other_marker(root: &Root, own: Option<&str>) -> Result<()> {
    for name in MARKERS {
        if own != Some(name) && exists(&root.path.join(name))? {
            return Err(RECOVER);
        }
    }
    Ok(())
}
#[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
pub(in crate::runtime) fn audit_fixture(ledger: &Ledger, app: &Path) -> Result<String> {
    audit::for_target::<10>(ledger, app)
}
#[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
pub(in crate::runtime) fn audit_candidate(ledger: &Ledger, app: &Path) -> Result<String> {
    audit::for_target::<11>(ledger, app)
}
const SCOPES: &str = "original-scopes.sha256";
const MARK_SIZE: usize = 32 + 64 + 64;

struct Layout {
    marker: &'static str,
    domain: &'static str,
    copies: &'static str,
    copy: &'static str,
}

struct Backup<const V: i64> {
    name: String,
    fence: OnceCell<String>,
    catalogue: Option<audit::Catalogue>,
    parent: File,
    dir: File,
    copy: File,
    path: PathBuf,
}

impl<const V: i64> Backup<V> {
    // Never reinterpret a prior generation's seal or backup.
    const FILES: Layout = match V {
        9 => Layout {
            marker: MARKER_9,
            domain: "ctsk9-pending-v1",
            copies: "ctsk9-backups",
            copy: "verified-v8.sqlite3",
        },
        10 => Layout {
            marker: MARKER_10,
            domain: "ctsk10-pending-v1",
            copies: "ctsk10-backups",
            copy: "verified-v9.sqlite3",
        },
        11 => Layout {
            marker: MARKER_11,
            domain: "ctsk11-pending-v1",
            copies: "ctsk11-backups",
            copy: "verified-v10.sqlite3",
        },
        _ => panic!("unsupported cutover"),
    };

    fn open(root: &Root, prior: Option<(&str, &str)>) -> Result<Self> {
        let catalogue = if V == 11 {
            Some(audit::Catalogue::hold(root)?)
        } else {
            None
        };
        let base = root.path.join(Self::FILES.copies);
        let parent = if prior.is_none() {
            private(&base)?
        } else {
            directory(&base)?
        };
        let (name, fence) = match prior {
            Some((s, data)) if agent_proto::local_tasks::hex(s, 32) => {
                (s.to_owned(), OnceCell::from(data.to_owned()))
            }
            Some(_) => return Err(RECOVER),
            None => (random(16)?, OnceCell::new()),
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
            fresh(&path.join(Self::FILES.copy), &[])?;
        }
        let copy = checked(&path.join(Self::FILES.copy))?;
        let backup = Self {
            name,
            fence,
            catalogue,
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
        // Storage calls this before restore and immediately before COMMIT.
        // A second cutover or a removed/replaced fence invalidates the proof.
        let marker = root.path.join(Self::FILES.marker);
        require_no_other_marker(root, Some(Self::FILES.marker))?;
        if let Some(catalogue) = &self.catalogue {
            catalogue.verify(root)?;
        }
        if exists(&root.path.join(STAGING))?
            || match self.fence.get() {
                Some(expected) => read(&marker, MARK_SIZE)? != expected.as_bytes(),
                None => exists(&marker)?,
            }
        {
            return Err(RECOVER);
        }
        check_db(&self.path, Self::FILES.copy)?;
        for (held, current) in [
            (
                &self.parent,
                directory(&root.path.join(Self::FILES.copies))?,
            ),
            (&self.dir, directory(&self.path)?),
            (&self.copy, checked(&self.path.join(Self::FILES.copy))?),
        ] {
            if key(held)?.0 != root.id.0 || key(held)? != key(&current)? {
                return Err(BIND);
            }
        }
        Ok(())
    }

    fn seal(&self, workspace: &str, digest: &str) -> Result<String> {
        let id = key(&self.copy)?;
        let seal = agent_proto::digest(&(
            Self::FILES.domain,
            workspace,
            &self.name,
            id.0,
            id.1,
            digest,
            read(&self.path.join(SCOPES), 64)?,
        ));
        // Keep the two previously published marker formats byte-identical.
        Ok(match &self.catalogue {
            Some(catalogue) => agent_proto::digest(&(seal, &catalogue.digest)),
            None => seal,
        })
    }

    fn fence(&self, root: &Root, workspace: &str, digest: &str) -> Result<()> {
        self.verify(root)?;
        let data = format!("{}{digest}{}", self.name, self.seal(workspace, digest)?);
        let source = self.path.join("preparing");
        fresh(&source, data.as_bytes())?;
        let marker = root.path.join(Self::FILES.marker);
        secure::publish(&source, &marker, false).map_err(|_| RECOVER)?;
        self.fence.set(data).map_err(|_| RECOVER)?;
        self.verify(root)
    }
}

fn with_pins<T, const V: i64>(
    pins: &Pins,
    backup: &Backup<V>,
    test: impl FnOnce(Migration<'_, V>) -> Result<T>,
) -> Result<T> {
    let path = pins.path.join(DB);
    let copy = backup.path.join(Backup::<V>::FILES.copy);
    let (f, file_id) = secure::project_file(&path).map_err(|_| BIND)?;
    if key(&f)? != key(&pins.db)? || key(&f)? == key(&backup.copy)? {
        return Err(BIND);
    }
    let verify = || {
        pins.verify()?;
        backup.verify(&pins.root)
    };
    verify()?;
    test(Migration {
        ledger: &path,
        backup: &copy,
        owner: &pins.owner,
        file_id: &file_id,
        verify_pins: &verify,
    })
}

// The file and schema are rechecked under the same root lock on both
// paths. This cannot create a backup, invent a binding, or install a table.
fn release<const V: i64>(root: &Root, app: &Path, expected: Option<i64>) -> Result<i64> {
    let files = Backup::<V>::FILES;
    require_no_other_marker(root, Some(files.marker))?;
    if exists(&root.path.join(STAGING))? {
        return Err(RECOVER);
    }
    let marker = root.path.join(files.marker);
    let data = String::from_utf8(read(&marker, MARK_SIZE)?).map_err(|_| RECOVER)?;
    if !agent_proto::local_tasks::hex(&data, MARK_SIZE) {
        return Err(RECOVER);
    }
    let (name, rest) = data.split_at(32);
    let (digest, seal) = rest.split_at(64);
    let backup = Backup::<V>::open(root, Some((name, &data)))?;
    let mut ledger = Ledger::existing(
        root,
        None,
        match V {
            9 => Store::existing_pre_bots,
            10 => Store::existing_pre_learning,
            11 => Store::existing,
            _ => return Err(RECOVER),
        },
    )?;
    let version = ledger.store.take().ok_or(RECOVER)?.schema_version()?;
    if (version != V - 1 && version != V) || expected.is_some_and(|v| v != version) {
        return Err(RECOVER);
    }
    let verify_scope = || {
        backup.verify(root)?;
        if backup.seal(&ledger.workspace, digest)? != seal
            || read(&backup.path.join(SCOPES), 64)?
                != audit::for_target::<V>(&ledger, app)?.as_bytes()
        {
            return Err(BIND);
        }
        ledger.pins.verify()
    };
    verify_scope()?;
    with_pins(&ledger.pins, &backup, |f| {
        f.verify_recovery(digest, version)?;
        drop(cloud::connection(f.ledger, f.owner)?);
        (f.verify_pins)()
    })?;
    verify_scope()?;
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
    release::<9>(root, &app.path, None)
}

pub(crate) fn verify_10(root: &Root, test: Option<&Path>) -> Result<i64> {
    let _lock = root.lock()?;
    let app = audit::configuration(test)?;
    release::<10>(root, &app.path, None)
}

pub(crate) fn verify_11(root: &Root, test: Option<&Path>) -> Result<i64> {
    let _lock = root.lock()?;
    let app = audit::configuration(test)?;
    release::<11>(root, &app.path, None)
}

#[cfg(test)]
pub(crate) fn migrate_9(root: &Root, rehearsal: bool) -> Result<i64> {
    let temp = crate::runtime::tests::Temp::new();
    migrate_9_for(root, Some(&temp.0), rehearsal)
}

pub(crate) fn migrate_9_for(root: &Root, test: Option<&Path>, rehearsal: bool) -> Result<i64> {
    migrate::<9>(root, test, rehearsal)
}

pub(crate) fn migrate_10_for(root: &Root, test: Option<&Path>, rehearsal: bool) -> Result<i64> {
    migrate::<10>(root, test, rehearsal)
}

pub(crate) fn migrate_11_for(root: &Root, test: Option<&Path>, rehearsal: bool) -> Result<i64> {
    migrate::<11>(root, test, rehearsal)
}

fn migrate<const V: i64>(root: &Root, test: Option<&Path>, rehearsal: bool) -> Result<i64> {
    let _lock = root.lock()?;
    if maintenance(root)? {
        return Err(RECOVER);
    }
    let mut ledger = match V {
        9 => Ledger::open_v8(root)?,
        10 => Ledger::existing(root, None, Store::existing_pre_bots)?,
        11 => Ledger::existing(root, None, Store::existing_pre_learning)?,
        _ => return Err(RECOVER),
    };
    if ledger.store.take().ok_or(RECOVER)?.schema_version()? != V - 1 {
        return Err("schema_incompatible");
    }
    let app = audit::configuration(test)?;
    let audit = audit::for_target::<V>(&ledger, &app.path)?;
    let backup = Backup::<V>::open(root, None)?;
    fresh(&backup.path.join(SCOPES), audit.as_bytes())?;
    let verify_scope = || {
        backup.verify(root)?;
        if audit::for_target::<V>(&ledger, &app.path)? != audit
            || read(&backup.path.join(SCOPES), 64)? != audit.as_bytes()
        {
            return Err(BIND);
        }
        ledger.pins.verify()
    };
    with_pins(&ledger.pins, &backup, |f| {
        let prepared = f.prepare(|digest| {
            verify_scope()?;
            backup.fence(root, &ledger.workspace, digest)
        })?;
        // Reopen the restore proof through the original version's checks.
        let source = match V {
            9 => Store::existing_v8,
            10 => Store::existing_pre_bots,
            11 => Store::existing_pre_learning,
            _ => return Err(RECOVER),
        };
        let proof = Ledger::existing(root, None, source)?;
        if proof.workspace != ledger.workspace
            || proof.store.ok_or(RECOVER)?.schema_version()? != V - 1
        {
            return Err(BIND);
        }
        verify_scope()?;
        let installed = prepared.install()?;
        verify_scope()?;
        if rehearsal {
            installed.rollback()?;
            verify_scope()?;
        }
        Ok(())
    })?;
    ledger.pins.verify()?;
    release::<V>(root, &app.path, Some(if rehearsal { V - 1 } else { V }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::tests::Temp;

    fn existing_9(root: &Root, app: &Temp) -> String {
        let workspace = {
            let _guard = root.lock().unwrap();
            init(root, None).unwrap().workspace
        };
        assert_eq!(migrate_9_for(root, Some(&app.0), false), Ok(9));
        workspace
    }

    #[test]
    fn ctsk11_recovery_checks_workspace_slots_and_independent_catalogue() {
        let profile = Temp::new();
        let root = profile.root();
        let app = Temp::new();
        let test = Some(app.0.as_path());
        let workspace = existing_9(&root, &app);
        assert_eq!(
            migrate_11_for(&root, test, false),
            Err("schema_incompatible")
        );
        assert_eq!(migrate_10_for(&root, test, false), Ok(10));
        let owner = Ledger::open(&root).unwrap().owner;
        let scope = agent_proto::digest(&("learning-workspace-v1", &workspace, &owner));
        let app_pending = Temp::new();
        let mut path = app_pending.0.canonicalize().unwrap();
        for part in [
            "pending-learning-v1",
            &scope,
            &"a".repeat(64),
            &"b".repeat(64),
        ] {
            path.push(part);
            private(&path).unwrap();
        }
        fresh(&path.join("c".repeat(64)), b"orphan").unwrap();
        assert_eq!(
            migrate_11_for(&root, Some(&app_pending.0), false),
            Err(RECOVER)
        );
        assert!(!root.path.join(Backup::<11>::FILES.copies).exists());
        let file = root.path.join(LEDGER).join("extension-directory.sqlite3");
        let catalogue = rusqlite::Connection::open(&file).unwrap();
        catalogue
            .execute_batch("CREATE TABLE witness(v TEXT);INSERT INTO witness VALUES('old')")
            .unwrap();
        assert_eq!(migrate_11_for(&root, test, false), Err(RECOVER));
        assert!(!root.path.join(MARKER_11).exists());
        drop(catalogue);
        for installed in [false, true] {
            {
                let _lock = root.lock().unwrap();
                let mut ledger = Ledger::open(&root).unwrap();
                drop(ledger.store.take());
                let audit = audit::for_target::<11>(&ledger, &app.0).unwrap();
                let backup = Backup::<11>::open(&root, None).unwrap();
                assert!(OpenOptions::new().write(true).open(&file).is_err());
                fresh(&backup.path.join(SCOPES), audit.as_bytes()).unwrap();
                with_pins(&ledger.pins, &backup, |f| {
                    let prepared = f.prepare(|digest| backup.fence(&root, &workspace, digest))?;
                    if installed {
                        prepared.install()?;
                    }
                    Ok(())
                })
                .unwrap();
            }
            let reopened = profile.root();
            assert_eq!(Ledger::open(&reopened).err(), Some(RECOVER));
            assert_eq!(verify_9(&reopened, test), Err(RECOVER));
            assert_eq!(verify_10(&reopened, test), Err(RECOVER));
            if installed {
                // Same bytes and filename, different physical DIR identity.
                let held = app.0.join("original.sqlite3");
                fs::rename(&file, &held).unwrap();
                fs::copy(&held, &file).unwrap();
                assert!(verify_11(&reopened, test).is_err());
                assert_eq!(Ledger::open(&reopened).err(), Some(RECOVER));
                fs::rename(&file, app.0.join("replacement.sqlite3")).unwrap();
                fs::rename(held, &file).unwrap();
                assert!(verify_11(&reopened, Some(&app_pending.0)).is_err());
            }
            assert_eq!(
                verify_11(&reopened, test),
                Ok(if installed { 11 } else { 10 })
            );
            assert_eq!(Ledger::open(&reopened).unwrap().workspace, workspace);
            assert!(!root.path.join(MARKER_11).exists());
        }
    }

    #[test]
    fn ctsk10_requires_a_reconciled_v9_then_preserves_its_file_and_authority() {
        let tmp = Temp::new();
        let app = Temp::new();
        let test = Some(app.0.as_path());
        let root = tmp.root();
        let workspace = {
            let _guard = root.lock().unwrap();
            let ledger = init(&root, None).unwrap();
            assert_eq!(migrate_10_for(&root, test, false), Err(BUSY));
            ledger.workspace
        };
        assert_eq!(
            migrate_10_for(&root, test, false),
            Err("schema_incompatible")
        );
        assert!(!root.path.join(Backup::<10>::FILES.copies).exists());
        assert_eq!(migrate_9_for(&root, test, false), Ok(9));
        assert_eq!(migrate_10_for(&root, test, true), Ok(9));
        let reopened = Ledger::open(&root).unwrap();
        assert_eq!(reopened.workspace, workspace);
        assert_eq!(reopened.store.unwrap().schema_version(), Ok(9));
        let client = reopened.authority.client_id();
        assert_eq!(migrate_10_for(&root, test, false), Ok(10));
        let current = Ledger::open(&root).unwrap();
        assert_eq!(current.workspace, workspace);
        assert_eq!(current.authority.client_id(), client);
        assert_eq!(current.store.unwrap().schema_version(), Ok(10));
        assert_eq!(
            migrate_10_for(&root, test, false),
            Err("schema_incompatible")
        );
        assert_eq!(
            migrate_9_for(&root, test, false),
            Err("schema_incompatible")
        );
        assert!(verify_10(&root, test).is_err());
        assert!(Ledger::open_v8(&root).is_err());
        assert!(Ledger::existing(&root, None, Store::existing_pre_bots).is_err());
    }

    fn orphan_slot(app: &Path, client: &str, kind: &str) {
        let mut path = app.to_owned();
        for part in [kind, client, &"a".repeat(64)] {
            path.push(part);
            private(&path).unwrap();
        }
        fresh(&path.join("b".repeat(64)), b"unresolved").unwrap();
    }

    #[test]
    fn ctsk10_refuses_unknown_desktop_slots_before_creating_a_backup() {
        let tmp = Temp::new();
        let root = tmp.root();
        existing_9(&root, &Temp::new());
        let client = Ledger::open(&root).unwrap().authority.client_id();
        for kind in ["pending-v1", "pending-context-v1", "pending-bot-v1"] {
            let app = Temp::new();
            orphan_slot(&app.0, &client, kind);
            assert_eq!(migrate_10_for(&root, Some(&app.0), false), Err(RECOVER));
            assert!(!root.path.join(Backup::<10>::FILES.copies).exists());
            assert!(!root.path.join(MARKER_10).exists());
        }
    }

    #[test]
    fn ctsk10_restart_can_verify_only_intact_source_or_target() {
        for (install, damage) in [
            (false, ""),
            (true, ""),
            (true, "backup"),
            (true, "pending"),
            (true, "conflict"),
        ] {
            let tmp = Temp::new();
            let app = Temp::new();
            let test = Some(app.0.as_path());
            let root = tmp.root();
            let workspace = existing_9(&root, &app);
            {
                let _guard = root.lock().unwrap();
                let mut ledger = Ledger::open(&root).unwrap();
                drop(ledger.store.take());
                let audit = audit::for_target::<10>(&ledger, &app.0).unwrap();
                let backup = Backup::<10>::open(&root, None).unwrap();
                fresh(&backup.path.join(SCOPES), audit.as_bytes()).unwrap();
                with_pins(&ledger.pins, &backup, |f| {
                    let prepared = f.prepare(|digest| backup.fence(&root, &workspace, digest))?;
                    if install {
                        prepared.install()?;
                    }
                    Ok(())
                })
                .unwrap();
                match damage {
                    "backup" => {
                        rusqlite::Connection::open(backup.path.join(Backup::<10>::FILES.copy))
                            .unwrap()
                            .execute_batch("CREATE TABLE drift(value)")
                            .unwrap()
                    }
                    "pending" => {
                        orphan_slot(&app.0, &ledger.authority.client_id(), "pending-bot-v1")
                    }
                    "conflict" => fresh(&root.path.join(MARKER_9), b"other cutover").unwrap(),
                    "" => (),
                    _ => unreachable!(),
                }
            }
            let reopened = tmp.root();
            assert_eq!(Ledger::open(&reopened).err(), Some(RECOVER));
            assert_eq!(verify_9(&reopened, test), Err(RECOVER));
            assert_eq!(migrate_10_for(&reopened, test, false), Err(RECOVER));
            if damage.is_empty() {
                let version = if install { 10 } else { 9 };
                assert_eq!(verify_10(&reopened, test), Ok(version));
                let current = Ledger::open(&reopened).unwrap();
                assert_eq!(current.workspace, workspace);
                assert_eq!(current.store.unwrap().schema_version(), Ok(version));
                assert!(!reopened.path.join(MARKER_10).exists());
            } else {
                assert!(verify_10(&reopened, test).is_err());
                assert!(reopened.path.join(MARKER_10).exists());
                assert_eq!(Ledger::open(&reopened).err(), Some(RECOVER));
            }
        }
    }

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
                let audit = audit::for_target::<9>(&ledger, &app.0).unwrap();
                let pins = ledger.pins.clone();
                let workspace = ledger.workspace.clone();
                drop(ledger);
                let backup = Backup::<9>::open(&root, None).unwrap();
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
                    rusqlite::Connection::open(backup.path.join(Backup::<9>::FILES.copy))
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
