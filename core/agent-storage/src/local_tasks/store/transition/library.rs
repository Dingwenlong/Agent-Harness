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
    let src = studio
        .query_row(
            concat!(
                "SELECT a.name,a.body FROM assets a
          WHERE a.id=?1 AND a.version=?2 AND a.hash=?3 AND ",
                include_str!("asset.sql")
            ),
            params![id, version, hash, PROJECT_BYTES as i64],
            |r| {
                Ok(Source {
                    name: r.get(0)?,
                    text: r.get(1)?,
                })
            },
        )
        .optional()
        .map_err(db_error)?
        .ok_or(DENIED)?;
    validate_asset(src, hash)
}

fn validate_asset(src: Source, hash: &str) -> Result<Source> {
    if !valid_target(&src.name)
        || src.text.trim().is_empty()
        || src.text.contains('\0')
        || sha256(src.text.as_bytes()) != hash
    {
        return Err(DENIED);
    }
    Ok(src)
}

// Only inspect explicitly needed assets, using exactly the normal eligibility
// predicate. Bytes are verified and dropped here, never cached on a page.
pub(in crate::local_tasks::store) fn center_assets(
    studio: &Connection,
    ids: &std::collections::BTreeSet<i64>,
) -> Result<std::collections::HashMap<i64, (i64, String, String, String)>> {
    let mut result = std::collections::HashMap::new();
    if ids.is_empty() {
        return Ok(result);
    }
    let mut q=studio.prepare(concat!(
        "SELECT a.id,a.version,a.hash,a.name,a.body,json_array(a.series,a.origin,a.mime,a.created,a.name)
            FROM assets a WHERE a.id IN (SELECT value FROM json_each(?1)) AND ",
        include_str!("asset.sql")
    )).map_err(db_error)?;
    let mut rows = q
        .query(params![
            json!(ids).to_string(),
            None::<i64>,
            None::<i64>,
            PROJECT_BYTES as i64
        ])
        .map_err(db_error)?;
    while let Some(r) = rows.next().map_err(db_error)? {
        let id: i64 = r.get(0).map_err(db_error)?;
        let version: i64 = r.get(1).map_err(db_error)?;
        let hash: String = r.get(2).map_err(db_error)?;
        let src = Source {
            name: r.get(3).map_err(db_error)?,
            text: r.get(4).map_err(db_error)?,
        };
        if id > 0 && version > 0 && hex(&hash, 64) {
            if let Ok(src) = validate_asset(src, &hash) {
                result.insert(id, (version, hash, src.name, r.get(5).map_err(db_error)?));
            }
        }
    }
    Ok(result)
}
