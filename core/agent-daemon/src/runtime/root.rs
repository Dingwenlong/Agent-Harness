//! Physical identity and the sole lock shared by every managed writer.
use super::*;
use crate::personal::vault::secure;
use agent_storage::local_tasks::store::Store;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Component, Prefix},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use windows_sys::Win32::{Foundation::ERROR_SHARING_VIOLATION, Storage::FileSystem::*};

const LEDGER: &str = "project-tasks";
const STAGING: &str = ".init-staging";
const DB: &str = "tasks.sqlite3";
const BIND: &str = "binding_mismatch";
const LOCK: &str = "centaurus.lock";
mod cutover;
pub(super) mod directory_upgrade;
#[cfg(test)]
pub(crate) use cutover::migrate_9;
#[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
pub(super) use cutover::{audit_candidate, audit_fixture};
pub(super) use cutover::{
    migrate_10_for, migrate_11_for, migrate_9_for, verify_10, verify_11, verify_9,
};
#[cfg(test)]
pub(crate) fn with_bot_profile(exercise: impl FnMut(&Path, Ledger, i64)) {
    with_bot_profile_then(exercise, |_| {});
}

#[cfg(test)]
pub(crate) fn with_bot_profile_then(
    exercise: impl FnMut(&Path, Ledger, i64),
    reopen: impl FnOnce(&Path),
) {
    with_profile(10, exercise, reopen)
}

#[cfg(test)]
pub(crate) fn with_learning_profile(exercise: impl FnMut(&Path, Ledger, i64)) {
    with_profile(11, exercise, |_| {})
}

#[cfg(test)]
pub(crate) fn with_directory_profile(exercise: impl FnOnce(&Path, Ledger, &Path)) {
    with_directory_root(|root| {
        let source = super::tests::Temp::new();
        let _lock = root.lock().unwrap();
        exercise(&root.path, Ledger::open(root).unwrap(), &source.0);
    });
}

#[cfg(test)]
pub(crate) fn with_directory_root(exercise: impl FnOnce(&Root)) {
    with_profile(
        11,
        |_, _, _| {},
        |path| {
            let root = Root::resolve(path).unwrap();
            let app = super::tests::Temp::new();
            assert_eq!(
                directory_upgrade::run(&root, Some(&app.0), "--init-dir3"),
                Ok(3)
            );
            exercise(&root);
        },
    );
}

#[cfg(test)]
fn with_profile(
    target: i64,
    mut exercise: impl FnMut(&Path, Ledger, i64),
    reopen: impl FnOnce(&Path),
) {
    use super::tests::Temp;
    let profile = Temp::new();
    let app = Temp::new();
    let root = profile.root();
    {
        let _lock = root.lock().unwrap();
        exercise(&root.path, init(&root, None).unwrap(), 8);
    }
    for (version, migrate) in [
        (
            9,
            migrate_9_for as fn(&Root, Option<&Path>, bool) -> Result<i64>,
        ),
        (10, migrate_10_for),
        (11, migrate_11_for),
    ] {
        if version > target {
            break;
        }
        assert_eq!(migrate(&root, Some(&app.0), false), Ok(version));
        let _lock = root.lock().unwrap();
        exercise(&root.path, Ledger::open(&root).unwrap(), version);
    }
    // A second process may only open the disposable profile after the last
    // store and the writer lock have both been dropped.
    reopen(&root.path);
}
#[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
pub(super) fn probe_fixture(root: &Root) -> Result<i64> {
    Ledger::existing(root, None, Store::existing_pre_bots)?
        .store
        .ok_or(RECOVER)?
        .schema_version()
}
#[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
pub(super) fn probe_before_learning(root: &Root) -> Result<i64> {
    Ledger::existing(root, None, Store::existing_pre_learning)?
        .store
        .ok_or(RECOVER)?
        .schema_version()
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RootKey(pub u64, pub [u8; 16]);
pub fn key(f: &File) -> Result<RootKey> {
    let mut i: FILE_ID_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is live, the buffer exactly matches FileIdInfo.
    if unsafe {
        GetFileInformationByHandleEx(
            f.as_raw_handle(),
            FileIdInfo,
            (&mut i as *mut FILE_ID_INFO).cast(),
            std::mem::size_of_val(&i) as u32,
        )
    } == 0
        || i.VolumeSerialNumber == 0
        || i.FileId.Identifier == [0; 16]
    {
        return Err(DENIED);
    }
    Ok(RootKey(i.VolumeSerialNumber, i.FileId.Identifier))
}
fn legacy_id(f: &File) -> Result<String> {
    let i = secure::info(f).map_err(|_| DENIED)?;
    let ino = (u64::from(i.nFileIndexHigh) << 32) | u64::from(i.nFileIndexLow);
    if i.dwVolumeSerialNumber == 0 || ino == 0 {
        return Err(BIND);
    }
    Ok(format!("{}-{ino}", i.dwVolumeSerialNumber))
}
fn local(p: &Path) -> Result<()> {
    let Some(Component::Prefix(prefix)) = p.components().next() else {
        return Err(DENIED);
    };
    let drive = match prefix.kind() {
        Prefix::Disk(x) | Prefix::VerbatimDisk(x) => x,
        _ => return Err(DENIED),
    };
    let root = [drive as u16, 58, 92, 0];
    if !p.is_absolute() || unsafe { GetDriveTypeW(root.as_ptr()) } != 3 {
        return Err(DENIED);
    }
    Ok(())
}
pub fn directory(p: &Path) -> Result<File> {
    let f = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(p)
        .map_err(|_| RECOVER)?;
    if secure::info(&f).map_err(|_| DENIED)?.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
        return Err(DENIED);
    }
    secure::project_acl(&f).map_err(|_| DENIED)?;
    Ok(f)
}
pub fn exists(p: &Path) -> Result<bool> {
    match p.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(DENIED),
    }
}
pub fn private(p: &Path) -> Result<File> {
    if !exists(p)? && secure::create_new_private(p).is_err() && !exists(p)? {
        return Err(RECOVER);
    }
    directory(p)
}
pub fn checked(p: &Path) -> Result<File> {
    secure::project_file(p).map(|(f, _)| f).map_err(|_| RECOVER)
}
pub fn read(p: &Path, max: usize) -> Result<Vec<u8>> {
    let mut b = vec![];
    checked(p)?
        .take((max + 1) as u64)
        .read_to_end(&mut b)
        .map_err(|_| RECOVER)?;
    if b.len() > max {
        return Err(RECOVER);
    }
    Ok(b)
}
pub fn fresh(p: &Path, data: &[u8]) -> Result<()> {
    let mut f = OpenOptions::new()
        .share_mode(0)
        .create_new(true)
        .write(true)
        .open(p)
        .map_err(|_| RECOVER)?;
    f.write_all(data)
        .and_then(|_| f.sync_all())
        .map_err(|_| RECOVER)?;
    drop(f);
    if read(p, data.len())? != data {
        return Err(RECOVER);
    }
    Ok(())
}

#[derive(Clone)]
pub struct Root {
    pub path: PathBuf,
    pub id: RootKey,
    entry: PathBuf,
    dir: Arc<File>,
}
impl Root {
    pub fn resolve(entry: &Path) -> Result<Self> {
        local(entry)?;
        let path = entry.canonicalize().map_err(|_| DENIED)?;
        local(&path)?;
        // Only the resolved root is pinned. Never deny delete on public ancestors.
        for p in path.ancestors().skip(1) {
            let a = OpenOptions::new()
                .access_mode(FILE_READ_ATTRIBUTES)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(p)
                .map_err(|_| DENIED)?;
            secure::info(&a).map_err(|_| DENIED)?;
        }
        let dir = directory(&path)?;
        let mut name = [0u16; 32];
        let nil = std::ptr::null_mut();
        if unsafe {
            GetVolumeInformationByHandleW(
                dir.as_raw_handle(),
                nil,
                0,
                nil.cast(),
                nil.cast(),
                nil.cast(),
                name.as_mut_ptr(),
                32,
            )
        } == 0
            || !name.starts_with(&[78, 84, 70, 83, 0])
        {
            return Err(DENIED);
        }
        let id = key(&dir)?;
        let root = Self {
            path,
            id,
            entry: entry.into(),
            dir: Arc::new(dir),
        };
        root.verify()?;
        Ok(root)
    }
    pub fn verify(&self) -> Result<()> {
        let p = self.entry.canonicalize().map_err(|_| DENIED)?;
        if p != self.path || key(&directory(&p)?)? != self.id || key(&self.dir)? != self.id {
            return Err(DENIED);
        }
        Ok(())
    }
    pub fn lock(&self) -> Result<File> {
        self.verify()?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(self.path.join(LOCK))
            .map_err(|e| {
                if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) {
                    BUSY
                } else {
                    DENIED
                }
            })?;
        let info = secure::info(&file).map_err(|_| DENIED)?;
        if info.nNumberOfLinks != 1 || info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
            return Err(DENIED);
        }
        secure::project_acl(&file).map_err(|_| DENIED)?;
        self.verify()?;
        Ok(file)
    }
}

fn executors() -> agent_proto::local_tasks::Executors {
    agent_kernel::local_tasks::executors(crate::chief::project_cases)
}
fn sidecars(p: &Path, name: &str, exclusive: bool) -> Result<()> {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let file = p.join(format!("{name}{suffix}"));
        if !exists(&file)? {
            if suffix.is_empty() {
                return Err(RECOVER);
            }
            continue;
        }
        drop(checked(&file)?);
        if exclusive {
            OpenOptions::new()
                .read(true)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(file)
                .map_err(|_| RECOVER)?;
        }
    }
    Ok(())
}
pub fn check_db(p: &Path, name: &str) -> Result<()> {
    sidecars(p, name, false)
}
pub struct Ledger {
    pub authority: agent_storage::local_tasks::authority::ExecutionAuthority,
    pub owner: String,
    pub workspace: String,
    pub store: Option<Store>,
    pub pins: Arc<Pins>,
}
pub struct Pins {
    root: Root,
    invalid: AtomicBool,
    dir: File,
    db: File,
    path: PathBuf,
    owner: String,
    binding: String,
}
impl Pins {
    pub fn verify(&self) -> Result<()> {
        // A junction can be redirected while the original target is still
        // pinned. Once drift was observed this host must not resume accepting.
        if self.invalid.load(Ordering::Acquire) {
            return Err(BIND);
        }
        self.verify_bound()
            .inspect_err(|_| self.invalid.store(true, Ordering::Release))?;
        if self.invalid.load(Ordering::Acquire) {
            return Err(BIND);
        }
        Ok(())
    }
    fn verify_bound(&self) -> Result<()> {
        self.root.verify()?;
        check_db(&self.path, DB)?;
        if key(&directory(&self.path)?)? != key(&self.dir)?
            || key(&checked(&self.path.join(DB))?)? != key(&self.db)?
            || read(&self.path.join("owner"), 32)? != self.owner.as_bytes()
            || read(&self.path.join("binding"), 64)? != self.binding.as_bytes()
        {
            return Err(BIND);
        }
        Ok(())
    }
}
fn maintenance(root: &Root) -> Result<bool> {
    for marker in cutover::MARKERS {
        if exists(&root.path.join(marker))? {
            return Ok(true);
        }
    }
    exists(&root.path.join(STAGING))
}
impl Ledger {
    pub fn open(root: &Root) -> Result<Self> {
        if maintenance(root)? {
            return Err(RECOVER);
        }
        let mut ledger = Self::existing(root, None, Store::existing)?;
        directory_upgrade::attach(&mut ledger)?;
        Ok(ledger)
    }
    pub(super) fn open_v8(root: &Root) -> Result<Self> {
        if maintenance(root)? {
            return Err(RECOVER);
        }
        Self::existing(root, None, Store::existing_v8)
    }
    fn existing(
        root: &Root,
        published: Option<(RootKey, RootKey, String)>,
        open: fn(&Path, &str, agent_proto::local_tasks::Executors) -> Result<Store>,
    ) -> Result<Self> {
        root.verify()?;
        let p = root.path.join(LEDGER);
        let dir = directory(&p)?;
        let f = checked(&p.join(DB))?;
        let id = key(&f)?;
        let directory_id = key(&dir)?;
        let legacy = legacy_id(&f)?;
        if id.0 != root.id.0
            || directory_id.0 != root.id.0
            || published.is_some_and(|x| x != (directory_id, id, legacy.clone()))
        {
            return Err(RECOVER);
        }
        let owner = String::from_utf8(read(&p.join("owner"), 32)?).map_err(|_| BIND)?;
        if !agent_proto::local_tasks::hex(&owner, 32) {
            return Err(BIND);
        }
        let binding = agent_proto::sha256(format!("{owner}:{legacy}").as_bytes());
        let pins = Pins {
            root: root.clone(),
            invalid: AtomicBool::new(false),
            dir,
            db: f,
            path: p.clone(),
            owner: owner.clone(),
            binding: binding.clone(),
        };
        pins.verify()?;
        let mut store = open(&p.join(DB), &owner, executors()).map_err(|e| {
            if e == "schema_incompatible" {
                e
            } else {
                RECOVER
            }
        })?;
        let (model_pin, file_id) = secure::project_file(&p.join(DB)).map_err(|_| BIND)?;
        if key(&model_pin)? != id {
            return Err(BIND);
        }
        store.verify_model_file(&file_id).map_err(|_| BIND)?;
        pins.verify()?;
        root.verify()?;
        let workspace =
            agent_proto::digest(&("workspace-v1", root.id.0, root.id.1, id.0, id.1, binding));
        let authority =
            agent_storage::local_tasks::authority::ExecutionAuthority::desktop(&workspace, &owner)?;
        store.bind_authority(authority.clone());
        Ok(Self {
            authority,
            owner,
            workspace,
            store: Some(store),
            pins: Arc::new(pins),
        })
    }
}

pub(super) fn first_layout(root: &Root, host: bool) -> Result<Vec<(String, RootKey)>> {
    layout(root, host, None)
}
// Chromium holds its singleton file open for deletion. Query metadata and
// the security descriptor only. Never read its contents or obstruct cleanup.
fn host_file(path: &Path) -> Result<File> {
    let f = OpenOptions::new()
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| RECOVER)?;
    let info = secure::info(&f).map_err(|_| RECOVER)?;
    if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 || info.nNumberOfLinks != 1 {
        return Err(RECOVER);
    }
    secure::project_acl(&f).map_err(|_| RECOVER)?;
    Ok(f)
}
fn layout(root: &Root, host: bool, stage: Option<RootKey>) -> Result<Vec<(String, RootKey)>> {
    let mut entries = vec![];
    let mut staging = None;
    for row in fs::read_dir(&root.path).map_err(|_| RECOVER)? {
        let row = row.map_err(|_| RECOVER)?;
        let n = row.file_name().into_string().map_err(|_| RECOVER)?;
        if n == LOCK {
            continue;
        }
        if n == STAGING {
            staging = Some(key(&directory(&row.path())?)?);
            continue;
        }
        if !host {
            return Err(RECOVER);
        }
        let f = match n.as_str() {
            #[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
            "DevToolsActivePort" => checked(&row.path())?,
            "lockfile" => host_file(&row.path())?,
            "Local State"
            | "Preferences"
            | "Last Version"
            | "declarative_performance_observer.db"
            | "declarative_performance_observer.db-journal"
            | "DIPS"
            | "DIPS-wal"
            | "Network Persistent State" => checked(&row.path())?,
            "Cache" | "Network" | "Shared Dictionary" => {
                let f = OpenOptions::new()
                    .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
                    .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
                    .open(row.path())
                    .map_err(|_| RECOVER)?;
                secure::chromium_cache_acl(&f).map_err(|_| RECOVER)?;
                f
            }
            "Dictionaries" | "Extension State" | "GPUPersistentCache" | "GrShaderCache"
            | "Crashpad" | "Code Cache" | "GPUCache" | "DawnGraphiteCache" | "DawnWebGPUCache"
            | "ShaderCache" | "GraphiteDawnCache" | "Local Storage" | "Session Storage"
            | "blob_storage" | "WebStorage" => directory(&row.path())?,
            _ => return Err(RECOVER),
        };
        entries.push((n, key(&f)?))
    }
    if staging != stage {
        return Err(RECOVER);
    }
    for (aux, parent) in [
        (
            "declarative_performance_observer.db-journal",
            "declarative_performance_observer.db",
        ),
        ("DIPS-wal", "DIPS"),
    ] {
        if entries.iter().any(|(n, _)| n == aux) && !entries.iter().any(|(n, _)| n == parent) {
            return Err(RECOVER);
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}
pub(super) fn before_publish(
    root: &Root,
    host: bool,
    before: &[(String, RootKey)],
    stage_pin: &File,
) -> Result<()> {
    root.verify()?;
    if layout(root, host, Some(key(stage_pin)?))? != before {
        return Err(RECOVER);
    }
    // Never rename an unrecognized staging tree into the application.
    let stage = root.path.join(STAGING);
    for row in fs::read_dir(&stage).map_err(|_| RECOVER)? {
        if row.map_err(|_| RECOVER)?.file_name() != LEDGER {
            return Err(RECOVER);
        }
    }
    let p = stage.join(LEDGER);
    for row in fs::read_dir(&p).map_err(|_| RECOVER)? {
        if !matches!(
            row.map_err(|_| RECOVER)?.file_name().to_str(),
            Some("owner" | "binding" | DB | "tasks.sqlite3-wal" | "tasks.sqlite3-shm")
        ) {
            return Err(RECOVER);
        }
    }
    sidecars(&p, DB, true)
}
pub fn init(root: &Root, desktop_proof: Option<&str>) -> Result<Ledger> {
    init_checked(
        root,
        desktop_proof,
        #[cfg(test)]
        super::lite::first,
    )
}
pub(super) fn init_checked(
    root: &Root,
    desktop_proof: Option<&str>,
    #[cfg(test)] approve: impl FnOnce(&Path) -> Result<()>,
) -> Result<Ledger> {
    #[cfg(not(test))]
    let approve = super::lite::first;
    if maintenance(root)? {
        return Err(RECOVER);
    }
    if exists(&root.path.join(LEDGER))? {
        Ledger::open(root)?;
        return Err("already_initialized");
    }
    let before = first_layout(root, desktop_proof.is_some())?;
    if let Some(proof) = desktop_proof {
        if legacy_id(&root.dir)? != proof {
            return Err(DENIED);
        }
        approve(&root.path)?;
        if before != first_layout(root, true)? {
            return Err(RECOVER);
        }
    }
    root.verify()?;
    let stage = root.path.join(STAGING);
    secure::create_new_private(&stage).map_err(|_| RECOVER)?;
    let stage_pin = directory(&stage)?;
    if key(&stage_pin)?.0 != root.id.0 {
        return Err(RECOVER);
    }
    let p = stage.join(LEDGER);
    secure::create_new_private(&p).map_err(|_| RECOVER)?;
    let d = directory(&p)?;
    let owner = random(16)?;
    fresh(&p.join("owner"), owner.as_bytes())?;
    fresh(&p.join(DB), &[])?;
    Store::open_with(&p.join(DB), &owner, true, executors())
        .and_then(Store::finish_initialization)
        .map_err(|_| RECOVER)?;
    sidecars(&p, DB, true)?;
    let db = checked(&p.join(DB))?;
    let old = legacy_id(&db)?;
    let binding = agent_proto::sha256(format!("{owner}:{old}").as_bytes());
    let ids = (key(&d)?, key(&db)?, old);
    fresh(&p.join("binding"), binding.as_bytes())?;
    drop(db);
    before_publish(root, desktop_proof.is_some(), &before, &stage_pin)?;
    if key(&directory(&p)?)? != ids.0
        || key(&checked(&p.join(DB))?)? != ids.1
        || read(&p.join("owner"), 32)? != owner.as_bytes()
        || read(&p.join("binding"), 64)? != binding.as_bytes()
    {
        return Err(RECOVER);
    }
    drop(d);
    secure::publish(&p, &root.path.join(LEDGER), false).map_err(|_| RECOVER)?;
    let ledger = Ledger::existing(root, Some(ids), Store::existing_v8).map_err(|_| RECOVER)?;
    if ledger.owner != owner {
        return Err(RECOVER);
    }
    drop(stage_pin);
    fs::remove_dir(&stage).map_err(|_| RECOVER)?;
    Ok(ledger)
}
