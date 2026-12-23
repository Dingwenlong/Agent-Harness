//! One personal library per local profile. Each board grants access to its own revision.
use super::*;

pub(super) fn install(c: &Connection) -> Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS portable_bundles(
      id INTEGER PRIMARY KEY,
      slug TEXT NOT NULL, version TEXT NOT NULL, digest TEXT NOT NULL,
      origin TEXT NOT NULL, connections INTEGER NOT NULL, files INTEGER NOT NULL, skills INTEGER NOT NULL,
      bundle TEXT NOT NULL CHECK(json_valid(bundle)),
      UNIQUE(slug,version), UNIQUE(id,slug)
    ) STRICT;
    CREATE INDEX IF NOT EXISTS portable_summary ON portable_bundles(
        id DESC,slug,version,digest,origin,connections,files,skills);
    CREATE TABLE IF NOT EXISTS portable_grants(
      board INTEGER NOT NULL REFERENCES boards(id),
      package INTEGER NOT NULL, slug TEXT NOT NULL,
      revision INTEGER NOT NULL CHECK(revision>=2),
      enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
      PRIMARY KEY(board,package),
      FOREIGN KEY(package,slug) REFERENCES portable_bundles(id,slug)
    ) STRICT;
    CREATE UNIQUE INDEX IF NOT EXISTS one_portable_version ON portable_grants(board,slug) WHERE enabled=1;").map_err(db)
}

fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 80
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-+".contains(&c))
}
fn validate(bundle: &PortableBundle) -> Result<()> {
    if !label(&bundle.slug)
        || !label(&bundle.version)
        || bundle.slug != bundle.slug.to_ascii_lowercase()
        || bundle.source_hash.len() != 64
        || !bundle.source_hash.bytes().all(|b| b.is_ascii_hexdigit())
        || bundle.files.len() > 32
        || bundle.connections.len() > 16
        || !bundle.connections.iter().all(|s| label(s))
        || (bundle.files.is_empty() && bundle.connections.is_empty())
    {
        return Err(Error::Invalid);
    }
    let mut seen = HashSet::new();
    let mut size = 0;
    for f in &bundle.files {
        size += f.body.len();
        if size > 1024 * 1024
            || f.body.trim().is_empty()
            || f.body.len() > 196608
            || f.path.len() > 260
            || f.path.split('/').count() > 8
            || f.path.split('/').any(|p| {
                !valid_name(p) || p.starts_with('.') || p.ends_with(['.', ' ']) || p.contains(':')
            })
            || !seen.insert(f.path.to_lowercase())
        {
            return Err(Error::Invalid);
        }
        let path = f.path.to_lowercase();
        match f.kind {
            ResourceKind::Image => {
                let data = STANDARD.decode(&f.body).map_err(|_| Error::Invalid)?;
                if data.len() > 131072
                    || !((path.ends_with(".png") && data.starts_with(b"\x89PNG\r\n\x1a\n"))
                        || ((path.ends_with(".jpg") || path.ends_with(".jpeg"))
                            && data.starts_with(&[255, 216, 255])))
                {
                    return Err(Error::Invalid);
                }
            }
            ResourceKind::Skill | ResourceKind::Document => {
                let skill = path.rsplit('/').next() == Some("skill.md");
                if f.body.len() > 65536
                    || f.body.contains('\0')
                    || !(path.ends_with(".md") || path.ends_with(".txt"))
                    || (f.kind == ResourceKind::Skill) != skill
                {
                    return Err(Error::Invalid);
                }
            }
        }
    }
    Ok(())
}
/// Owner-local portable snapshots only. Never initialize/migrate Studio or
/// join the per-board grants when resolving candidates for a project.
pub fn directory(profile: &Path) -> Result<Value> {
    if ["content", "content.binding", "studio.sqlite3"]
        .iter()
        .all(|name| {
            std::fs::symlink_metadata(profile.join(name))
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        })
    {
        return Ok(json!({"rows":[],"rejected":false}));
    }
    let (dbase, library) = content::read(profile)?;
    let mut q=dbase.prepare(
        "SELECT slug,version,digest,CASE WHEN length(CAST(bundle AS BLOB))<=2097152 THEN bundle END
         FROM portable_bundles ORDER BY id LIMIT 65").map_err(db)?;
    let mut rows = q.query([]).map_err(db)?;
    let mut items = Vec::new();
    let mut bytes = 0;
    let mut rejected = false;
    while let Some(row) = rows.next().map_err(db)? {
        let read = || -> Result<Value> {
            let raw: String = row.get(3).map_err(db)?;
            let mut bundle: PortableBundle =
                serde_json::from_str(&raw).map_err(|_| Error::Denied)?;
            let hash: String = row.get(2).map_err(db)?;
            if digest(&bundle) != hash
                || row.get::<_, String>(0).map_err(db)? != bundle.slug
                || row.get::<_, String>(1).map_err(db)? != bundle.version
            {
                return Err(Error::Denied);
            }
            validate(&bundle)?;
            bundle.files.retain(|f| f.kind == ResourceKind::Skill);
            Ok(
                json!({"slug":bundle.slug,"version":bundle.version,"origin":bundle.origin,
                "digest":hash,"connections":bundle.connections.len(),"files":bundle.files}),
            )
        };
        if let Ok(value) = read() {
            let size = value.to_string().len();
            if items.len() < 64 && bytes + size <= 2 * 1024 * 1024 {
                bytes += size;
                items.push(value);
                continue;
            }
        }
        rejected = true;
    }
    Ok(json!({"library":library,"rows":items,"rejected":rejected}))
}

fn index(c: &Connection, board: i64) -> Result<Value> {
    // Use a covering index so opening a task never reads package bodies or images.
    let mut q = c
        .prepare(
            "SELECT b.id,b.slug,b.version,coalesce(g.revision,1),coalesce(g.enabled,0),
               b.digest,b.origin,b.connections,b.files,b.skills
        FROM portable_bundles AS b INDEXED BY portable_summary
        LEFT JOIN portable_grants AS g ON g.package=b.id AND g.board=? ORDER BY b.id DESC",
        )
        .map_err(db)?;
    let rows=q.query_map([board],|r|Ok(json!({
        "id":r.get::<_,i64>(0)?,"slug":r.get::<_,String>(1)?,"version":r.get::<_,String>(2)?,
        "revision":r.get::<_,i64>(3)?,"enabled":r.get::<_,bool>(4)?,"digest":r.get::<_,String>(5)?,
        "origin":r.get::<_,String>(6)?,"connections":r.get::<_,i64>(7)?,"files":r.get::<_,i64>(8)?,"skills":r.get::<_,i64>(9)?
    }))).map_err(db)?;
    Ok(Value::Array(
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db)?,
    ))
}
fn lookup(c: &Connection, board: i64, id: i64, revision: i64) -> Result<(PortableBundle, bool)> {
    let (data, hash, enabled): (String, String, bool) = c
        .query_row(
            "SELECT b.bundle,b.digest,coalesce(g.enabled,0)
        FROM portable_bundles b LEFT JOIN portable_grants g ON g.package=b.id AND g.board=?
        WHERE b.id=? AND coalesce(g.revision,1)=?",
            params![board, id, revision],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(db)?
        .ok_or(Error::Stale)?;
    let bundle: PortableBundle = serde_json::from_str(&data).map_err(|_| Error::Denied)?;
    if digest(&bundle) != hash {
        return Err(Error::Denied);
    }
    validate(&bundle)?;
    Ok((bundle, enabled))
}
impl Studio {
    pub fn portable(&mut self, cmd: Command) -> Result<Value> {
        let board = match &cmd {
            Command::PortableList { board }
            | Command::PortableSave { board, .. }
            | Command::PortableRead { board, .. }
            | Command::PortableSwitch { board, .. }
            | Command::PortableUse { board, .. } => *board,
            _ => return Err(Error::Denied),
        };
        let tx = self
            .0
            .transaction_with_behavior(
                if matches!(
                    cmd,
                    Command::PortableSave { .. } | Command::PortableSwitch { .. }
                ) {
                    TransactionBehavior::Immediate
                } else {
                    TransactionBehavior::Deferred
                },
            )
            .map_err(db)?;
        let exists: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM boards WHERE id=?)",
                [board],
                |r| r.get(0),
            )
            .map_err(db)?;
        if !exists {
            return Err(Error::Stale);
        }
        match cmd {
            Command::PortableList { .. } => (),
            Command::PortableSave { bundle, .. } => {
                validate(&bundle)?;
                let hash = digest(&bundle);
                let old: Option<String> = tx
                    .query_row(
                        "SELECT digest FROM portable_bundles WHERE slug=? AND version=?",
                        params![bundle.slug, bundle.version],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(db)?;
                match old {
                    Some(prev) if prev != hash => {
                        return Err(Error::Storage("portable-conflict".into()))
                    }
                    Some(_) => (),
                    None => {
                        let count: usize = tx
                            .query_row("SELECT count(*) FROM portable_bundles", [], |r| r.get(0))
                            .map_err(db)?;
                        if count >= 64 {
                            return Err(Error::Storage("portable-capacity".into()));
                        }
                        let skills = bundle
                            .files
                            .iter()
                            .filter(|f| f.kind == ResourceKind::Skill)
                            .count();
                        let origin = json!(bundle.origin);
                        tx.execute("INSERT INTO portable_bundles(slug,version,digest,origin,connections,files,skills,bundle)
                            VALUES(?,?,?,?,?,?,?,?)",
                            params![bundle.slug,bundle.version,hash,origin.as_str(),bundle.connections.len(),bundle.files.len(),skills,json!(bundle).to_string()]).map_err(db)?;
                    }
                }
            }
            Command::PortableRead { id, revision, .. } => {
                return Ok(json!(lookup(&tx, board, id, revision)?.0))
            }
            Command::PortableUse {
                id, revision, item, ..
            } => {
                let (bundle, enabled) = lookup(&tx, board, id, revision)?;
                let file = bundle.files.get(item).ok_or(Error::Denied)?;
                if !enabled || file.kind != ResourceKind::Skill {
                    return Err(Error::Denied);
                }
                return Ok(json!({"text":file.body,"digest":digest(&bundle)}));
            }
            Command::PortableSwitch {
                id,
                revision,
                enabled,
                ..
            } => {
                let (bundle, current) = lookup(&tx, board, id, revision)?;
                if enabled && !bundle.files.iter().any(|f| f.kind == ResourceKind::Skill) {
                    return Err(Error::Denied);
                }
                if enabled != current {
                    if enabled {
                        tx.execute("UPDATE portable_grants SET enabled=0,revision=revision+1 WHERE board=? AND slug=? AND enabled=1",
                            params![board,bundle.slug]).map_err(db)?;
                    }
                    // Revision 1 denotes an absent grant. Keep disabled grants to reject stale actions.
                    let changed = tx
                        .execute(
                            "INSERT INTO portable_grants(board,package,slug,revision,enabled)
                        VALUES(?,?,?,2,?) ON CONFLICT(board,package) DO UPDATE SET
                        enabled=excluded.enabled,revision=portable_grants.revision+1
                        WHERE portable_grants.revision=?",
                            params![board, id, bundle.slug, enabled, revision],
                        )
                        .map_err(db)?;
                    if changed != 1 {
                        return Err(Error::Stale);
                    }
                }
            }
            _ => return Err(Error::Denied),
        }
        let rows = index(&tx, board)?;
        tx.commit().map_err(db)?;
        Ok(rows)
    }
}
