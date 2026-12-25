//! The old Studio database is a read-only import source. Publish a whole
//! checked content directory so a partial copy is never mistaken for current
//! content, and a missing database cannot fall back to an obsolete ledger.
use super::*;
use rusqlite::{
    backup::{Backup, StepResult},
    OpenFlags,
};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
    sync::OnceLock,
};

pub mod center;
#[cfg(test)]
mod tests;

const CURRENT: &str = "content";
const FILE: &str = "content.sqlite3";
const LEGACY: &str = "studio.sqlite3";
const RECEIPT: &str = "content.binding";
const IDENTITY: &str = "identity";
const SIDES: [&str; 3] = ["-wal", "-shm", "-journal"];
const BINDING: &str = "
CREATE TABLE content_binding(
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    library TEXT NOT NULL CHECK(length(library)=64),
    file_key TEXT NOT NULL CHECK(length(file_key)=64)
) STRICT;
CREATE TRIGGER binding_pinned BEFORE UPDATE ON content_binding
  BEGIN SELECT RAISE(ABORT,'immutable content binding'); END;
CREATE TRIGGER binding_retained BEFORE DELETE ON content_binding
  BEGIN SELECT RAISE(ABORT,'immutable content binding'); END;
CREATE TRIGGER jobs_closed BEFORE INSERT ON jobs
  BEGIN SELECT RAISE(ABORT,'task-entry-closed'); END;
CREATE TRIGGER modes_closed BEFORE INSERT ON mode_tasks
  BEGIN SELECT RAISE(ABORT,'task-entry-closed'); END;
CREATE TRIGGER chief_closed BEFORE INSERT ON chief_runs
  BEGIN SELECT RAISE(ABORT,'task-entry-closed'); END;";

#[cfg(windows)]
pub(crate) fn physical(path: &Path) -> Result<String> {
    use std::os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_OPEN_REPARSE_POINT,
    };
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| Error::Denied)?;
    let meta = file.metadata().map_err(|_| Error::Denied)?;
    if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(Error::Denied);
    }
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: the file owns this live handle for the duration of the call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
        return Err(Error::Denied);
    }
    // SAFETY: GetFileInformationByHandle initialized every field on success.
    let info = unsafe { info.assume_init() };
    if info.nNumberOfLinks != 1 {
        return Err(Error::Denied);
    }
    Ok(digest(&(
        "local-file-v1",
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
        info.ftCreationTime.dwHighDateTime,
        info.ftCreationTime.dwLowDateTime,
    )))
}

#[cfg(unix)]
pub(crate) fn physical(path: &Path) -> Result<String> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::symlink_metadata(path).map_err(|_| Error::Denied)?;
    if !meta.file_type().is_file() || meta.nlink() != 1 {
        return Err(Error::Denied);
    }
    Ok(digest(&("local-file-v1", meta.dev(), meta.ino())))
}

fn directory(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
                if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    return Err(Error::Denied);
                }
            }
            if !meta.is_dir() {
                return Err(Error::Denied);
            }
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Error::Denied),
    }
}

fn checked_file(path: &Path) -> Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Ok(_) => physical(path).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Error::Denied),
    }
}

fn connect(path: &Path, write: bool) -> Result<(Connection, String)> {
    connect_with_budget(path, write, None)
}

fn connect_with_budget(
    path: &Path,
    write: bool,
    timeout: Option<std::time::Duration>,
) -> Result<(Connection, String)> {
    let file = physical(path)?;
    for suffix in SIDES {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        checked_file(Path::new(&name))?;
    }
    let access = if write {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let c = Connection::open_with_flags(
        path,
        access | OpenFlags::SQLITE_OPEN_NOFOLLOW | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(db)?;
    if let Some(timeout) = timeout {
        c.busy_timeout(timeout).map_err(db)?;
    }
    c.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;").map_err(db)?;
    if !write {
        c.execute_batch("PRAGMA query_only=ON;").map_err(db)?;
    }
    let valid = c
        .query_row(
            "SELECT (SELECT application_id FROM pragma_application_id)=1213354804
        AND (SELECT user_version FROM pragma_user_version) IN (1,2)
        AND (SELECT journal_mode FROM pragma_journal_mode)='wal'",
            [],
            |r| r.get::<_, bool>(0),
        )
        .map_err(db)?;
    if !valid || physical(path)? != file {
        return Err(Error::Denied);
    }
    Ok((c, file))
}

type Schema = Vec<(String, String)>;
fn schema(c: &Connection) -> Result<Schema> {
    let mut q = c
        .prepare("SELECT name,sql FROM main.sqlite_schema WHERE sql IS NOT NULL ORDER BY type,name")
        .map_err(db)?;
    let rows = q
        .query_map([], |r| {
            Ok((r.get(0)?, r.get::<_, String>(1)?.replace("\r\n", "\n")))
        })
        .map_err(db)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db)
}

fn expected() -> Result<&'static Schema> {
    static EXPECTED: OnceLock<Schema> = OnceLock::new();
    if let Some(schema) = EXPECTED.get() {
        return Ok(schema);
    }
    let sample = Studio::open(Path::new(":memory:"), vec![])?;
    sample.0.execute_batch(BINDING).map_err(db)?;
    let value = schema(&sample.0)?;
    Ok(EXPECTED.get_or_init(|| value))
}

fn integrity(c: &Connection) -> Result<()> {
    if !c
        .query_row(
            "SELECT NOT EXISTS (SELECT 1 FROM pragma_foreign_key_check)
        AND (SELECT quick_check FROM pragma_quick_check LIMIT 1)='ok'",
            [],
            |r| r.get::<_, bool>(0),
        )
        .map_err(db)?
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

fn compatible(actual: &Schema) -> Result<bool> {
    let want = expected()?;
    if actual == want {
        return Ok(true);
    }
    let prior: Schema = want
        .iter()
        .filter(|(name, _)| !matches!(name.as_str(), "board_spaces" | "asset_spaces"))
        .cloned()
        .collect();
    Ok(actual == &prior)
}

fn current(path: &Path, write: bool) -> Result<(Connection, String, String)> {
    let (mut c, file) = connect(path, write)?;
    let actual = schema(&c)?;
    if !compatible(&actual)?
        || c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .map_err(db)?
            != 2
    {
        return Err(Error::Denied);
    }
    if write && &actual != expected()? {
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db)?;
        tx.execute_batch(SPACES_SQL).map_err(db)?;
        tx.commit().map_err(db)?;
        if &schema(&c)? != expected()? {
            return Err(Error::Denied);
        }
    }
    let library: String = c
        .query_row(
            "SELECT library FROM content_binding WHERE singleton=1 AND file_key=?",
            [&file],
            |r| r.get(0),
        )
        .map_err(db)?;
    if library.len() != 64
        || !library
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || physical(path)? != file
    {
        return Err(Error::Denied);
    }
    Ok((c, library, file))
}

// This receipt deliberately lives outside content/. Losing the entire
// directory must never re-enable an obsolete Studio catalog or its approvals.
fn receipt(profile: &Path) -> Result<Option<String>> {
    let dir = profile.join(RECEIPT);
    if !directory(&dir)? {
        return Ok(None);
    }
    let path = dir.join(IDENTITY);
    let pinned = physical(&path)?;
    let mut key = String::new();
    fs::File::open(&path)
        .map_err(db)?
        .take(65)
        .read_to_string(&mut key)
        .map_err(db)?;
    if key.len() != 64 || physical(&path)? != pinned {
        return Err(Error::Denied);
    }
    Ok(Some(key))
}

fn nonce() -> Result<String> {
    Connection::open_in_memory()
        .map_err(db)?
        .query_row("SELECT hex(randomblob(16))", [], |r| r.get(0))
        .map_err(db)
}

fn seal(profile: &Path, key: &str) -> Result<()> {
    // Publish a non-empty directory: concurrent first opens cannot replace
    // an existing receipt, including on systems where rename replaces files.
    let stage = profile.join(format!(".content-binding-{}", nonce()?));
    fs::create_dir(&stage).map_err(db)?;
    let path = stage.join(IDENTITY);
    let publish = || {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        f.write_all(key.as_bytes())?;
        f.sync_all()?;
        drop(f);
        fs::rename(&stage, profile.join(RECEIPT))
    };
    if let Err(error) = publish() {
        if matches!(directory(&stage), Ok(true)) {
            let _ = fs::remove_file(&path);
            let _ = fs::remove_dir(&stage);
        }
        if receipt(profile)?.as_deref() != Some(key) {
            return Err(db(error));
        }
    }
    if receipt(profile)?.as_deref() != Some(key) {
        return Err(Error::Stale);
    }
    Ok(())
}

fn authority(profile: &Path, write: bool) -> Result<(Connection, String)> {
    let path = profile.join(CURRENT).join(FILE);
    let (reader, library, file) = current(&path, false)?;
    let key = digest(&("content-v1", &file, &library));
    match receipt(profile)? {
        Some(v) if v != key => return Err(Error::Denied),
        Some(_) => {}
        None => {
            // Recover an older cutover or a crash between the two atomic
            // publications. No writer can have changed a new copy yet.
            if library != digest(&("studio", &file))
                && library != digest(&("studio", physical(&profile.join(LEGACY))?))
            {
                return Err(Error::Denied);
            }
            if write {
                integrity(&reader)?;
                seal(profile, &key)?;
            }
        }
    }
    if !write {
        return Ok((reader, library));
    }
    drop(reader);
    let (writer, active, selected) = current(&path, true)?;
    if selected != file || active != library || receipt(profile)?.as_deref() != Some(&key) {
        return Err(Error::Stale);
    }
    Ok((writer, library))
}

/// Resolving a projection does not create content or migrate a profile.
pub(crate) fn read(profile: &Path) -> Result<(Connection, String)> {
    if !directory(profile)? {
        return Err(Error::Denied);
    }
    let active = profile.join(CURRENT);
    if directory(&active)? {
        return authority(profile, false);
    }
    if directory(&profile.join(RECEIPT))? {
        return Err(Error::Denied);
    }
    let (c, file) = connect(&profile.join(LEGACY), false)?;
    check_legacy(&schema(&c)?)?;
    if directory(&active)? || directory(&profile.join(RECEIPT))? {
        return Err(Error::Stale);
    }
    Ok((c, digest(&("studio", file))))
}

fn check_legacy(actual: &Schema) -> Result<()> {
    // A historical catalog can predate optional document and library tables.
    for entry in expected()? {
        if matches!(
            entry.0.as_str(),
            "assets"
                | "boards"
                | "jobs"
                | "preferences"
                | "pinned_version"
                | "mode_tasks"
                | "mode_decisions"
                | "current_modes"
                | "chief_runs"
                | "job_knowledge"
                | "knowledge_atoms"
        ) && !actual.contains(entry)
        {
            return Err(Error::Denied);
        }
    }
    Ok(())
}

// An interrupted unpublished copy is not an authority. Remove only files
// created in our private staging directory, never a pre-existing directory.
struct Stage(PathBuf);
impl Drop for Stage {
    fn drop(&mut self) {
        if !matches!(directory(&self.0), Ok(true)) {
            return;
        }
        for ext in SIDES.into_iter().chain([""]) {
            let _ = fs::remove_file(self.0.join(format!("{FILE}{ext}")));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

fn data_version(c: &Connection) -> Result<i64> {
    c.query_row("PRAGMA data_version", [], |r| r.get(0))
        .map_err(db)
}

fn publish(profile: &Path, samples: Vec<(Product, f64, f64)>) -> Result<()> {
    let old = profile.join(LEGACY);
    let source = match checked_file(&old)? {
        None => None,
        Some(file) => {
            let (c, identity) = connect(&old, false)?;
            if file != identity {
                return Err(Error::Stale);
            }
            let version = data_version(&c)?;
            integrity(&c)?;
            Some((c, file, version))
        }
    };
    let nonce = nonce()?;
    let staging = profile.join(format!(".content-{nonce}"));
    fs::create_dir(&staging).map_err(db)?;
    let stage = Stage(staging);
    let path = stage.0.join(FILE);
    let mut destination = Connection::open_with_flags(
        &path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NOFOLLOW
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(db)?;
    let file = physical(&path)?;
    let library = if let Some((original, identity, _)) = &source {
        // SQLite's backup API sees committed WAL frames, unlike copying the
        // main file. Never checkpoint, repair or install tables on the source.
        let backup = Backup::new(original, &mut destination).map_err(db)?;
        if !matches!(backup.step(-1).map_err(db)?, StepResult::Done) {
            return Err(Error::Stale);
        }
        digest(&("studio", identity))
    } else {
        digest(&("studio", &file))
    };
    {
        let mut staged = Studio::initialize(destination, samples)?;
        let tx = staged
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db)?;
        tx.execute_batch(BINDING).map_err(db)?;
        tx.execute(
            "INSERT INTO content_binding VALUES(1,?,?)",
            params![library, file],
        )
        .map_err(db)?;
        if &schema(&tx)? != expected()? {
            return Err(Error::Denied);
        }
        integrity(&tx)?;
        tx.commit().map_err(db)?;
    }
    // Reopen the staged file before publication. The directory move preserves
    // file identity and is atomic even when the database has WAL sidecars.
    let (check, key, selected) = current(&path, false)?;
    if key != library || selected != file {
        return Err(Error::Stale);
    }
    drop(check);
    match source {
        Some((c, key, version)) if data_version(&c)? == version && physical(&old)? == key => {}
        None if checked_file(&old)?.is_none() => {}
        _ => return Err(Error::Stale),
    }
    let active = profile.join(CURRENT);
    if directory(&active)? || directory(&profile.join(RECEIPT))? {
        return Err(Error::Stale);
    }
    fs::rename(&stage.0, active).map_err(db)
}

/// The historical CLI filename selects the profile, never a writable DB.
pub fn open(path: &Path, samples: Vec<(Product, f64, f64)>) -> Result<(Studio, PathBuf)> {
    if path == Path::new(":memory:") {
        return Ok((Studio::open(path, samples)?, path.into()));
    }
    if !path.ends_with(LEGACY) {
        return Err(Error::Denied);
    }
    let profile = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if !directory(profile)? {
        return Err(Error::Denied);
    }
    let active = profile.join(CURRENT);
    if !directory(&active)? {
        if directory(&profile.join(RECEIPT))? {
            return Err(Error::Denied);
        }
        publish(profile, samples)?;
    }
    let path = active.join(FILE);
    let (c, _) = authority(profile, true)?;
    Ok((Studio(c), path))
}
