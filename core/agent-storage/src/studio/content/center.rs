//! Read-only Studio evidence for a task-center page. The caller brackets the
//! two WAL snapshots with data_version and binding checks. No migration or
//! fallback to an old file after either cutover directory appears.
use super::*;
use std::{collections::BTreeMap, time::Duration};

mod legacy;
#[cfg(test)]
mod task_center_tests;

/// A short non-following check, also used by the event reader at subscription
/// time. Only explicit absence of *every* candidate proves no Studio exists.
pub fn absent(profile: &Path) -> bool {
    matches!(directory(profile), Ok(true))
        && [
            CURRENT,
            RECEIPT,
            LEGACY,
            "studio.sqlite3-wal",
            "studio.sqlite3-shm",
            "studio.sqlite3-journal",
        ]
        .iter()
        .all(|name| {
            matches!(fs::symlink_metadata(profile.join(name)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        })
}

pub(crate) enum Probe {
    Absent,
    Open(Connection, String),
    Unavailable,
}

pub(crate) fn probe(profile: &Path) -> Probe {
    if absent(profile) {
        return Probe::Absent;
    }
    match open_reader(profile) {
        Ok((conn, library)) => Probe::Open(conn, library),
        Err(_) => Probe::Unavailable,
    }
}

fn location(profile: &Path) -> Result<(PathBuf, bool)> {
    if !directory(profile)? {
        return Err(Error::Denied);
    }
    let active = profile.join(CURRENT);
    match (directory(&active)?, directory(&profile.join(RECEIPT))?) {
        (true, true) => Ok((active.join(FILE), true)),
        (false, false) => Ok((profile.join(LEGACY), false)),
        _ => Err(Error::Denied),
    }
}

fn open_reader(profile: &Path) -> Result<(Connection, String)> {
    let (path, _) = location(profile)?;
    let (conn, pinned) = connect_with_budget(&path, false, Some(Duration::from_millis(100)))?;
    let library = binding(profile, &conn, &pinned)?;
    Ok((conn, library))
}

fn binding(profile: &Path, conn: &Connection, pinned: &str) -> Result<String> {
    let (path, current) = location(profile)?;
    for suffix in SIDES {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        checked_file(Path::new(&name))?;
    }
    let actual = schema(conn)?;
    if conn
        .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
        .map_err(db)?
        != 2
    {
        return Err(Error::Denied);
    }
    let library = if current {
        if !compatible(&actual)? {
            return Err(Error::Denied);
        }
        let key: String = conn
            .query_row(
                "SELECT library FROM content_binding WHERE singleton=1 AND file_key=?",
                [pinned],
                |r| r.get(0),
            )
            .map_err(db)?;
        if key.len() != 64
            || !key
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            || receipt(profile)? != Some(digest(&("content-v1", pinned, &key)))
        {
            return Err(Error::Denied);
        }
        key
    } else {
        check_legacy(&actual)?;
        let known = expected()?;
        if actual
            .iter()
            .any(|entry| entry.0 == "content_binding" || !known.contains(entry))
        {
            return Err(Error::Denied);
        }
        digest(&("studio", pinned))
    };
    if physical(&path)? != pinned || location(profile)?.0 != path {
        return Err(Error::Stale);
    }
    Ok(library)
}

pub(crate) fn bound(profile: &Path, conn: &Connection, library: &str) -> bool {
    location(profile)
        .and_then(|(path, _)| physical(&path))
        .and_then(|pinned| binding(profile, conn, &pinned))
        .is_ok_and(|key| key == library)
}

#[derive(Default)]
pub(crate) struct Snapshot {
    pub partial: bool,
    pub boards: BTreeMap<i64, (String, String)>,
    pub rows: Vec<Value>,
}

pub(crate) fn read(conn: &Connection, home: &str) -> std::result::Result<Snapshot, &'static str> {
    snapshot(conn, home).map_err(|_| "ERR_STUDIO_UNAVAILABLE")
}

fn snapshot(conn: &Connection, home: &str) -> Result<Snapshot> {
    let actual = schema(conn)?;
    let expected = expected()?;
    let has = |name: &str| -> Result<bool> {
        match actual.iter().find(|e| e.0.eq_ignore_ascii_case(name)) {
            Some(entry) if expected.contains(entry) => Ok(true),
            Some(_) => Err(Error::Denied),
            None => Ok(false),
        }
    };
    let scoped = has("board_spaces")?;
    if scoped != has("asset_spaces")? {
        return Err(Error::Denied);
    }
    let sql = if scoped {
        "SELECT b.id,b.name,s.space_id FROM boards b LEFT JOIN board_spaces s ON s.board=b.id"
    } else {
        "SELECT id,name,NULL FROM boards"
    };
    let mut snapshot = Snapshot::default();
    let mut q = conn.prepare(sql).map_err(db)?;
    let mut rows = q.query([]).map_err(db)?;
    while let Some(row) = rows.next().map_err(db)? {
        let board: i64 = row.get(0).map_err(db)?;
        let name: String = row.get(1).map_err(db)?;
        let space: Option<String> = row.get(2).map_err(db)?;
        if board <= 0 || !valid_space(&space) {
            return Err(Error::Invalid);
        }
        snapshot
            .boards
            .insert(board, (space.unwrap_or_else(|| home.to_owned()), name));
    }
    legacy::collect(conn, &mut snapshot, has("job_plugins")?, scoped, home)?;
    Ok(snapshot)
}
