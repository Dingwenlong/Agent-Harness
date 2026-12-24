use super::*;
use crate::studio::content;
use agent_proto::workspace::{valid_target, PROJECT_BYTES};

pub(super) fn project_identity(db: &Connection, owner: &str) -> Result<String> {
    let path = Path::new(db.path().ok_or(DENIED)?);
    let file = content::physical(path).map_err(|_| DENIED)?;
    Ok(digest(&("CTSK", owner, file)))
}

pub(in crate::local_tasks::store) fn studio(db: &Connection) -> Result<(Connection, String)> {
    // No renderer path. The task ledger reads the exact library selected
    // by the profile's atomic cutover, without opening a workspace writer.
    let path = Path::new(db.path().ok_or(DENIED)?);
    let parent = path.parent().ok_or(DENIED)?;
    if !path.ends_with("project-tasks/tasks.sqlite3")
        || !std::fs::symlink_metadata(parent)
            .map_err(|_| DENIED)?
            .is_dir()
    {
        return Err(DENIED);
    }
    content::read(parent.parent().ok_or(DENIED)?).map_err(|_| DENIED)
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
