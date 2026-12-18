use super::*;
use agent_proto::workspace::{valid_target, PROJECT_BYTES};
use std::{fs, path::PathBuf};

#[cfg(windows)]
fn physical(path: &Path) -> Result<String> {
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
        .map_err(|_| DENIED)?;
    let meta = file.metadata().map_err(|_| DENIED)?;
    if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(DENIED);
    }
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: the file owns this live handle for the duration of the call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
        return Err(DENIED);
    }
    // SAFETY: GetFileInformationByHandle initialized every field on success.
    let info = unsafe { info.assume_init() };
    if info.nNumberOfLinks != 1 {
        return Err(DENIED);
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
fn physical(path: &Path) -> Result<String> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::symlink_metadata(path).map_err(|_| DENIED)?;
    if !meta.file_type().is_file() || meta.nlink() != 1 {
        return Err(DENIED);
    }
    Ok(digest(&("local-file-v1", meta.dev(), meta.ino())))
}

pub(super) fn project_identity(db: &Connection, owner: &str) -> Result<String> {
    let path = Path::new(db.path().ok_or(DENIED)?);
    Ok(digest(&("CTSK", owner, physical(path)?)))
}

fn studio_path(db: &Connection) -> Result<PathBuf> {
    // Never accept a renderer path. The task pipe only opens the active user
    // profile's fixed sibling. Refuse unbound files, links or aliases.
    let path = Path::new(db.path().ok_or(DENIED)?);
    let parent = path.parent().ok_or(DENIED)?;
    if !path.ends_with("project-tasks/tasks.sqlite3")
        || !fs::symlink_metadata(parent).map_err(|_| DENIED)?.is_dir()
    {
        return Err(DENIED);
    }
    let profile = parent.parent().ok_or(DENIED)?;
    for extra in ["-wal", "-shm", "-journal"] {
        let side = profile.join(format!("studio.sqlite3{extra}"));
        match fs::symlink_metadata(&side) {
            Ok(_) => {
                physical(&side)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(DENIED),
        }
    }
    Ok(profile.join("studio.sqlite3"))
}

fn structure(conn: &Connection) -> Result<Vec<(String, String)>> {
    let mut stmt = conn
        .prepare(
            "SELECT name,sql FROM main.sqlite_schema WHERE name IN
        ('assets','boards','jobs','preferences','pinned_version','mode_tasks','mode_decisions',
         'current_modes','chief_runs','job_knowledge','knowledge_atoms') ORDER BY name",
        )
        .map_err(db_error)?;
    // The original migration SQL is embedded by the build. Checkouts on
    // Windows may have used CRLF even when a later build uses LF.
    let rows = stmt
        .query_map([], |r| {
            Ok((r.get(0)?, r.get::<_, String>(1)?.replace("\r\n", "\n")))
        })
        .map_err(db_error)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_error)
}

fn expected() -> Result<&'static Vec<(String, String)>> {
    use std::sync::OnceLock;
    static EXPECTED: OnceLock<Vec<(String, String)>> = OnceLock::new();
    if let Some(value) = EXPECTED.get() {
        return Ok(value);
    }
    let c = Connection::open_in_memory().map_err(db_error)?;
    for sql in [
        include_str!("../../../../../agent-storage/migrations/studio-001.sql"),
        include_str!("../../../../../agent-storage/migrations/studio-knowledge-001.sql"),
        include_str!("../../../../../agent-storage/migrations/studio-modes-001.sql"),
        include_str!("../../../../../agent-storage/migrations/studio-chief-001.sql"),
        include_str!("../../../../../agent-storage/migrations/studio-chief-002.sql"),
    ] {
        c.execute_batch(sql).map_err(db_error)?;
    }
    let value = structure(&c)?;
    Ok(EXPECTED.get_or_init(|| value))
}

pub(in crate::local_tasks::store) fn studio(db: &Connection) -> Result<(Connection, String)> {
    let path = studio_path(db)?;
    let key = physical(&path)?;
    let original = Connection::open_with_flags(
        &path,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(|_| DENIED)?;
    original
        .execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; PRAGMA temp_store=MEMORY;")
        .map_err(db_error)?;
    let is_studio = original
        .query_row(
            "SELECT (SELECT application_id FROM pragma_application_id)=1213354804
         AND (SELECT user_version FROM pragma_user_version)=2
         AND (SELECT journal_mode FROM pragma_journal_mode)='wal'",
            [],
            |r| r.get::<_, bool>(0),
        )
        .map_err(|_| DENIED)?;
    if !is_studio || &structure(&original)? != expected()? || physical(&path)? != key {
        return Err(DENIED);
    }
    Ok((original, digest(&("studio", key))))
}

pub(in crate::local_tasks::store) fn asset(
    studio: &Connection,
    id: i64,
    version: i64,
    hash: &str,
) -> Result<Source> {
    if id <= 0 || version <= 0 || !hex(hash, 64) {
        return Err(INVALID);
    }
    // The source ledger decides whether an output is still reusable. Merely
    // having a matching name, text or receipt does not grant permission.
    let src=studio.query_row(
        "SELECT a.name,a.body FROM assets a
          WHERE a.id=?1 AND a.version=?2 AND a.hash=?3 AND a.series IS NOT NULL
          AND a.mime IN ('text/plain','text/csv','text/markdown','application/json')
          AND length(a.bytes) BETWEEN 1 AND ?4 AND a.bytes=CAST(a.body AS BLOB)
          AND (a.origin IN ('sample','import','note') OR
            (a.origin='output'
             AND (SELECT count(*) FROM jobs WHERE output=a.id)+(SELECT count(*) FROM mode_tasks WHERE output=a.id)=1
             AND (EXISTS(SELECT 1 FROM jobs j LEFT JOIN jobs p ON p.id=j.dependency
                    WHERE j.output=a.id AND j.state='accepted' AND (j.dependency IS NULL OR (p.state='accepted' AND p.board=j.board)))
                  OR EXISTS(SELECT 1 FROM current_modes m LEFT JOIN current_modes p ON p.id=m.dependency
                    WHERE m.output=a.id AND m.outcome='accepted' AND json_extract(m.evidence,'$.hash')=a.hash
                    AND (m.dependency IS NULL OR (p.board=m.board AND p.outcome='accepted' AND p.revision=m.dependency_revision))))))",
        params![id,version,hash,PROJECT_BYTES as i64],|r| Ok(Source{name:r.get(0)?,text:r.get(1)?})).optional().map_err(db_error)?.ok_or(DENIED)?;
    if !valid_target(&src.name)
        || src.text.trim().is_empty()
        || src.text.contains('\0')
        || sha256(src.text.as_bytes()) != hash
    {
        return Err(DENIED);
    }
    Ok(src)
}
