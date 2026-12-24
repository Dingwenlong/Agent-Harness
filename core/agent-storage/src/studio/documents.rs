//! Keep the exact imported bytes alongside the extracted, searchable text.
//! No path, folder grant or watcher survives in SQLite.
use super::*;

pub(super) fn install(c: &Connection) -> Result<()> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS document_sources(
            asset INTEGER PRIMARY KEY REFERENCES assets(id),
            folder_key TEXT CHECK(length(folder_key)=64),
            original_hash TEXT CHECK(length(original_hash)=64),
            original BLOB,
            CHECK((original IS NULL) = (original_hash IS NULL)),
            CHECK(original IS NOT NULL OR folder_key IS NOT NULL)
        ) STRICT;
        CREATE INDEX IF NOT EXISTS document_versions ON document_sources(folder_key,asset);
        CREATE TRIGGER IF NOT EXISTS document_immutable BEFORE UPDATE ON document_sources
        BEGIN SELECT RAISE(ABORT,'immutable document'); END;",
    )
    .map_err(db)
}

pub(super) fn original(c: &Connection, id: i64) -> Result<Value> {
    let (bytes, hash): (Vec<u8>, String) = c
        .query_row(
            "SELECT original,original_hash FROM document_sources WHERE asset=? AND original IS NOT NULL",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db)?
        .ok_or(Error::Stale)?;
    if sha256(&bytes) != hash {
        return Err(Error::Invalid);
    }
    Ok(json!({"data": STANDARD.encode(bytes)}))
}

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

pub(super) fn import(
    c: &Connection,
    product: Product,
    original: Option<String>,
    previous: Option<i64>,
    mut folder_key: Option<String>,
) -> Result<i64> {
    if !valid_name(&product.name) || !validate_import(&product.mime, &product.bytes) {
        return Err(Error::Invalid);
    }
    let original = original
        .map(|s| STANDARD.decode(s).map_err(|_| Error::Invalid))
        .transpose()?;
    let ext = extension(&product.name);
    let raw = original.as_deref().unwrap_or(&product.bytes);
    let valid = match ext.as_str() {
        "txt" => product.mime == "text/plain",
        "md" | "markdown" => product.mime == "text/markdown",
        "csv" => product.mime == "text/csv",
        "pdf" => product.mime == "text/plain" && raw.starts_with(b"%PDF-"),
        "docx" | "xlsx" | "doc" | "xls" => {
            let mime = if ext.starts_with("xls") {
                "text/csv"
            } else {
                "text/plain"
            };
            product.mime == mime
                && if ext.ends_with('x') {
                    raw.starts_with(b"PK\x03\x04")
                } else {
                    raw.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1")
                }
        }
        _ => false,
    };
    let cap = if matches!(ext.as_str(), "md" | "markdown" | "txt" | "csv") {
        1024 * 1024
    } else {
        7 * 1024 * 1024
    };
    if !valid || raw.is_empty() || raw.len() > cap {
        return Err(Error::Invalid);
    }
    if matches!(ext.as_str(), "pdf" | "doc" | "docx" | "xls" | "xlsx") && original.is_none() {
        return Err(Error::Invalid);
    }
    if let Some(prior) = previous {
        let (name, stored): (String, Option<String>) = c
            .query_row(
                "SELECT name,folder_key FROM assets LEFT JOIN document_sources ON asset=id WHERE id=?",
                [prior],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db)?
            .ok_or(Error::Stale)?;
        if extension(&name) != ext || (folder_key.is_some() && folder_key != stored) {
            return Err(Error::Stale);
        }
        folder_key = stored;
    }
    if let Some(key) = &folder_key {
        if key.len() != 64
            || !key
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(Error::Invalid);
        }
        let last: Option<i64> = c
            .query_row(
                "SELECT max(asset) FROM document_sources WHERE folder_key=?",
                [key],
                |r| r.get(0),
            )
            .map_err(db)?;
        if last != previous {
            return Err(Error::Stale);
        }
    }
    let id = insert_version(c, product, "import", previous, true)?;
    if original.is_some() || folder_key.is_some() {
        let hash = original.as_deref().map(sha256);
        c.execute(
            "INSERT INTO document_sources(asset,folder_key,original_hash,original) VALUES(?,?,?,?)",
            params![id, folder_key, hash, original],
        )
        .map_err(db)?;
    }
    Ok(id)
}
