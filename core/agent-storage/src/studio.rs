//! A private, offline workspace. The renderer never supplies a filesystem path.
mod chief;
pub mod content;
pub use content::center;
mod documents;
mod index;
mod knowledge;
pub mod library;
mod modes;
mod plugins;
mod portable;
use super::db;
use agent_proto::{digest, sha256, workspace::*, Error, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
pub use portable::directory as portable_directory;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;

pub(super) const SPACES_SQL: &str = "CREATE TABLE IF NOT EXISTS board_spaces(
                board INTEGER PRIMARY KEY REFERENCES boards(id) ON DELETE CASCADE,
                space_id TEXT NOT NULL CHECK(length(space_id)=32)
            ) STRICT;
            CREATE TABLE IF NOT EXISTS asset_spaces(
                asset INTEGER PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE,
                space_id TEXT NOT NULL CHECK(length(space_id)=32)
            ) STRICT;";

const SCHEMA: &str = include_str!("../migrations/studio-001.sql");
pub struct Studio(Connection);

/// Read only the board binding. A directory request must never initialize
/// Studio, enumerate assets or borrow an old board's portable grants.
pub fn directory_board(profile: &Path, board: i64) -> Result<Value> {
    let (c, library) = content::read(profile)?;
    let (revision, space): (i64, Option<String>) = c.query_row(
        "SELECT b.revision, s.space_id FROM boards b LEFT JOIN board_spaces s ON b.id=s.board WHERE b.id=?",
        [board], |r| Ok((r.get(0)?,r.get(1)?))
    ).map_err(db)?;
    Ok(json!({"revision":revision,"space":space,"library":library}))
}

/// The delete acknowledgement must come from the original readable library.
/// A missing database or a failed lookup never proves that a board is gone.
pub fn directory_deleted(profile: &Path, board: i64) -> Result<Value> {
    let (c, library) = content::read(profile)?;
    let deleted: bool = c
        .query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM boards WHERE id=?)",
            [board],
            |r| r.get(0),
        )
        .map_err(db)?;
    Ok(json!({"deleted":deleted,"library":library}))
}

fn valid_name(s: &str) -> bool {
    !s.trim().is_empty()
        && s.chars().count() <= 180
        && !s.chars().any(|c| c.is_control() || c == '/' || c == '\\')
}

fn valid_space(space: &Option<String>) -> bool {
    match space {
        None => true,
        Some(s) => s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
    }
}

pub(super) fn board_space(c: &Connection, board: i64) -> Result<Option<String>> {
    c.query_row(
        "SELECT space_id FROM board_spaces WHERE board=?",
        [board],
        |r| r.get(0),
    )
    .optional()
    .map_err(db)
}

fn asset_space(c: &Connection, asset: i64) -> Result<Option<String>> {
    c.query_row(
        "SELECT space_id FROM asset_spaces WHERE asset=?",
        [asset],
        |r| r.get(0),
    )
    .optional()
    .map_err(db)
}

pub(super) fn tag_asset(
    c: &Connection,
    asset: i64,
    previous: Option<i64>,
    space: Option<String>,
) -> Result<()> {
    let target = if let Some(prev) = previous {
        let existing = asset_space(c, prev)?;
        if space.is_some() && space != existing {
            return Err(Error::Denied);
        }
        existing
    } else {
        space
    };
    if let Some(s) = target {
        c.execute(
            "INSERT INTO asset_spaces(asset,space_id) VALUES(?,?)",
            params![asset, s],
        )
        .map_err(db)?;
    }
    Ok(())
}

fn validate_import(mime: &str, bytes: &[u8]) -> bool {
    match mime {
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => bytes.starts_with(&[255, 216, 255]),
        "image/webp" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(&b"WEBP"[..]),
        "application/pdf" => bytes.starts_with(b"%PDF-"),
        "text/plain" | "text/markdown" | "text/csv" | "application/json" => {
            bytes.len() <= 1_048_576 && !bytes.contains(&0) && std::str::from_utf8(bytes).is_ok()
        }
        _ => false,
    }
}

fn put(c: &Connection, p: Product, origin: &str, previous: Option<i64>) -> Result<i64> {
    if !valid_name(&p.name) {
        return Err(Error::Invalid);
    }
    insert_product(c, p, origin, previous)
}

// Call only after validating the flat name or the entire indexed path set.
fn insert_product(c: &Connection, p: Product, origin: &str, previous: Option<i64>) -> Result<i64> {
    insert_version(c, p, origin, previous, false)
}

fn insert_version(
    c: &Connection,
    p: Product,
    origin: &str,
    previous: Option<i64>,
    parsed_document: bool,
) -> Result<i64> {
    if p.bytes.is_empty()
        || p.bytes.len() > 8 * 1024 * 1024
        || (p.mime == "image/svg+xml" && !matches!(origin, "sample" | "output"))
    {
        return Err(Error::Invalid);
    }
    let text = if p.mime.starts_with("text/") || p.mime == "application/json" {
        Some(std::str::from_utf8(&p.bytes).map_err(|_| Error::Invalid)?)
    } else {
        None
    };
    let (series, version) = if let Some(prev) = previous {
        let (s, v, m, old_origin, linked): (i64, i64, String, String, bool) = c
            .query_row(
                "SELECT series,version,mime,origin,folder_key IS NOT NULL
                 FROM assets LEFT JOIN document_sources ON asset=id WHERE id=?",
                [prev],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .map_err(db)?;
        // Only the document path checks and carries a folder's source key forward.
        if old_origin == "output" || (linked && !parsed_document) {
            return Err(Error::Denied);
        }
        let max: i64 = c
            .query_row("SELECT max(version) FROM assets WHERE series=?", [s], |r| {
                r.get(0)
            })
            .map_err(db)?;
        // Previous builds stored only the PDF bytes. A new parsed PDF may
        // advance the series, preserving the older, directly exportable asset.
        let pdf_upgrade = parsed_document && m == "application/pdf" && p.mime == "text/plain";
        if v != max || (m != p.mime && !pdf_upgrade) {
            return Err(Error::Stale);
        }
        (Some(s), v + 1)
    } else {
        (None, 1)
    };
    c.execute("INSERT INTO assets(series,version,name,mime,hash,bytes,body,origin) VALUES(?,?,?,?,?,?,?,?)",
        params![series,version,p.name,p.mime,sha256(&p.bytes),p.bytes,text,origin]).map_err(db)?;
    let id = c.last_insert_rowid();
    if series.is_none() {
        c.execute("UPDATE assets SET series=id WHERE id=?", [id])
            .map_err(db)?;
    }
    Ok(id)
}

fn get_scene(c: &Connection, id: i64, revision: i64) -> Result<Scene> {
    let data: String = c
        .query_row(
            "SELECT scene FROM boards WHERE id=? AND revision=?",
            params![id, revision],
            |r| r.get(0),
        )
        .map_err(|_| Error::Stale)?;
    serde_json::from_str(&data).map_err(db)
}

fn save(c: &Connection, id: i64, rev: i64, scene: &Scene) -> Result<()> {
    let mut seen = HashSet::new();
    if scene.nodes.len() > 250
        || !(0.15..=3.0).contains(&scene.zoom)
        || scene.x.abs() > 1e7
        || scene.y.abs() > 1e7
    {
        return Err(Error::Invalid);
    }
    let owner_space = board_space(c, id)?;
    for n in &scene.nodes {
        if !seen.insert(n.id)
            || n.group == Some(0)
            || n.x.abs() > 1e6
            || n.y.abs() > 1e6
            || !c
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM assets WHERE id=?)",
                    [n.id],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(db)?
            || asset_space(c, n.id)? != owner_space
        {
            return Err(Error::Invalid);
        }
    }
    if c.execute(
        "UPDATE boards SET scene=?,revision=revision+1 WHERE id=? AND revision=?",
        params![json!(scene).to_string(), id, rev],
    )
    .map_err(db)?
        != 1
    {
        return Err(Error::Stale);
    }
    Ok(())
}

fn list(c: &Connection, sql: &str) -> Result<Vec<Value>> {
    let mut q = c.prepare(sql).map_err(db)?;
    let rows = q.query_map([], |r| r.get::<_, String>(0)).map_err(db)?;
    rows.map(|r| serde_json::from_str(&r.map_err(db)?).map_err(db))
        .collect()
}

const ASSETS_SQL: &str = "SELECT json_patch(json_object('id',id,'series',series,'version',version,'name',name,'mime',mime,
        'size',length(bytes),'hash',hash,'favorite',favorite,'origin',origin,'created',created,'excerpt',substr(body,1,160),
        'space',(SELECT space_id FROM asset_spaces WHERE asset=assets.id)),
        coalesce((SELECT json_object('original_hash',original_hash,'folder_key',folder_key)
          FROM document_sources WHERE asset=assets.id),'{}'))
        FROM assets";
const BOARDS_SQL: &str = "SELECT json_object('id',id,'name',name,'revision',revision,'default_task_mode',default_task_mode,'space',(SELECT space_id FROM board_spaces WHERE board=boards.id),'scene',json(scene)) FROM boards";
const JOBS_SQL: &str = "SELECT json_object('id',id,'board',board,'kind',kind,'title',title,'inputs',json(inputs),'output',output,
        'atoms',(SELECT json_group_array(atom ORDER BY ordinal) FROM job_knowledge WHERE job=jobs.id),
        'plugin',json((SELECT binding FROM job_plugins WHERE job=jobs.id)),
        'after',dependency,'state',state,'created',created) FROM jobs";

fn projected(c: &Connection, sql: &str, id: i64) -> Result<Value> {
    let row: String = c
        .query_row(&format!("{sql} WHERE id=?"), [id], |r| r.get(0))
        .map_err(db)?;
    serde_json::from_str(&row).map_err(db)
}

fn snapshot(c: &Connection) -> Result<Value> {
    let assets = list(c, &format!("{ASSETS_SQL} ORDER BY id DESC"))?;
    let boards = list(c, &format!("{BOARDS_SQL} ORDER BY id"))?;
    let jobs = list(c, &format!("{JOBS_SQL} ORDER BY id DESC"))?;
    let inspect = plugins::enabled(c, INSPECTOR_ID)?;
    let atoms = knowledge::snapshot(c)?;
    Ok(
        json!({"mode_tasks":modes::snapshot(c)?,"assets":assets,"boards":boards,"jobs":jobs,"inspect":inspect,"atoms":atoms,"runs":chief::runs(c)?}),
    )
}

impl Studio {
    pub fn open(path: &Path, samples: Vec<(Product, f64, f64)>) -> Result<Self> {
        Self::initialize(Connection::open(path).map_err(db)?, samples)
    }

    fn initialize(mut c: Connection, samples: Vec<(Product, f64, f64)>) -> Result<Self> {
        c.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL;",
        )
        .map_err(db)?;
        let (app, v): (i64, i64) = c
            .query_row(
                "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(db)?;
        if (app, v) == (0, 0) {
            let count: u32 = c
                .query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))
                .map_err(db)?;
            if count != 0 {
                return Err(Error::Invalid);
            }
            c.execute_batch("PRAGMA journal_mode=WAL;").map_err(db)?;
            let tx = c
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db)?;
            tx.execute_batch(SCHEMA).map_err(db)?;
            let mut scene = Scene::default();
            for (sample, x, y) in samples {
                scene.nodes.push(Node {
                    id: put(&tx, sample, "sample", None)?,
                    x,
                    y,
                    group: None,
                });
            }
            tx.execute(
                "INSERT INTO boards(name,scene) VALUES('潮汐发布会 · 示例',?)",
                [json!(scene).to_string()],
            )
            .map_err(db)?;
            tx.commit().map_err(db)?;
        } else if app != 1213354804 || !matches!(v, 1 | 2) {
            return Err(Error::Invalid);
        }
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db)?;
        knowledge::install(&tx)?;
        modes::install(&tx, v)?;
        chief::install(&tx)?;
        plugins::install(&tx)?;
        portable::install(&tx)?;
        documents::install(&tx)?;
        library::install(&tx)?;
        tx.execute_batch(SPACES_SQL).map_err(db)?;
        tx.commit().map_err(db)?;
        Ok(Self(c))
    }

    pub fn apply(
        &mut self,
        cmd: Command,
        produce: fn(Work, &str, &[Material], &[Citation]) -> Result<Product>,
    ) -> Result<Value> {
        self.apply_inner(cmd, produce, None)
    }

    /// The pipe accepts bound requests only. The old, in-process API is retained for native callers.
    pub fn apply_registered(
        &mut self,
        cmd: Command,
        produce: impl FnOnce(Work, &str, &[Material], &[Citation]) -> Result<Product>,
        package: Option<&PluginPackages>,
    ) -> Result<Value> {
        if matches!(
            cmd,
            Command::App { .. }
                | Command::Run {
                    kind: Work::Inspect | Work::Poster,
                    ..
                }
        ) {
            return Err(Error::Denied);
        }
        self.apply_inner(cmd, produce, package)
    }

    fn apply_inner(
        &mut self,
        cmd: Command,
        produce: impl FnOnce(Work, &str, &[Material], &[Citation]) -> Result<Product>,
        package: Option<&PluginPackages>,
    ) -> Result<Value> {
        let fingerprint = digest(&cmd);
        let is_poster = matches!(&cmd, Command::PosterSelection { .. });
        let (cmd, binding) = match cmd {
            Command::PosterSelection {
                key,
                binding,
                title,
                inputs,
            }
            | Command::InspectSelection {
                key,
                binding,
                title,
                inputs,
            } => (
                Command::Run {
                    key,
                    board: binding.board,
                    revision: binding.board_revision,
                    kind: if is_poster {
                        Work::Poster
                    } else {
                        Work::Inspect
                    },
                    title,
                    inputs,
                    after: None,
                    atoms: vec![],
                },
                Some(binding),
            ),
            other => (other, None),
        };
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db)?;
        let mut id = None;
        let mut imported = None;
        match cmd {
            Command::State => {}
            Command::ReadOriginal { id } => return documents::original(&tx, id),
            Command::Read { id } => {
                let (bytes, hash): (Vec<u8>, String) = tx
                    .query_row("SELECT bytes,hash FROM assets WHERE id=?", [id], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })
                    .map_err(db)?;
                if sha256(&bytes) != hash {
                    return Err(Error::Invalid);
                }
                return Ok(json!({"data":STANDARD.encode(&bytes)}));
            }
            Command::Search { query } => {
                if query.len() > 512 {
                    return Err(Error::Invalid);
                }
                let mut q=tx.prepare("SELECT id FROM assets WHERE instr(lower(name),lower(?1))>0 OR instr(lower(body),lower(?1))>0").map_err(db)?;
                let ids = q
                    .query_map([query], |r| r.get::<_, i64>(0))
                    .map_err(db)?
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(db)?;
                return Ok(json!({"ids":ids}));
            }
            Command::Board { name, space } if valid_name(&name) && valid_space(&space) => {
                tx.execute(
                    "INSERT INTO boards(name,scene) VALUES(?,?)",
                    params![name, json!(Scene::default()).to_string()],
                )
                .map_err(db)?;
                let board_id = tx.last_insert_rowid();
                if let Some(s) = space {
                    tx.execute(
                        "INSERT INTO board_spaces(board,space_id) VALUES(?,?)",
                        params![board_id, s],
                    )
                    .map_err(db)?;
                }
                id = Some(board_id);
            }
            Command::Rename { board, name } if valid_name(&name) => {
                if tx
                    .execute("UPDATE boards SET name=? WHERE id=?", params![name, board])
                    .map_err(db)?
                    != 1
                {
                    return Err(Error::Invalid);
                }
            }
            Command::DeleteBoard { board, revision } => {
                let scene = get_scene(&tx, board, revision)?;
                if !scene.nodes.is_empty() {
                    return Err(Error::Denied);
                }
                let total_boards: i64 = tx
                    .query_row("SELECT count(*) FROM boards", [], |r| r.get(0))
                    .map_err(db)?;
                if total_boards <= 1 {
                    return Err(Error::Denied);
                }
                let referenced: bool = tx
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM jobs WHERE board=?1)
                            OR EXISTS(SELECT 1 FROM chief_runs WHERE board=?1)
                            OR EXISTS(SELECT 1 FROM knowledge_atoms WHERE board=?1)
                            OR EXISTS(SELECT 1 FROM mode_tasks WHERE board=?1)
                            OR EXISTS(SELECT 1 FROM portable_grants WHERE board=?1)",
                        [board],
                        |r| r.get(0),
                    )
                    .map_err(db)?;
                if referenced {
                    return Err(Error::Denied);
                }
                if tx
                    .execute(
                        "DELETE FROM boards WHERE id=? AND revision=?",
                        params![board, revision],
                    )
                    .map_err(db)?
                    != 1
                {
                    return Err(Error::Stale);
                }
            }
            Command::Save {
                board,
                revision,
                scene,
            } => save(&tx, board, revision, &scene)?,
            Command::Favorite { id, value } => {
                if tx
                    .execute(
                        "UPDATE assets SET favorite=? WHERE id=?",
                        params![value, id],
                    )
                    .map_err(db)?
                    != 1
                {
                    return Err(Error::Invalid);
                }
            }
            Command::IndexImport {
                board,
                revision,
                files,
            } => {
                imported = Some(index::attach(&tx, board, revision, files)?);
            }
            Command::ImportDocument {
                name,
                mime,
                data,
                original,
                previous,
                folder_key,
                space,
            } if valid_space(&space) => {
                let bytes = STANDARD.decode(data).map_err(|_| Error::Invalid)?;
                let asset = documents::import(
                    &tx,
                    Product { name, mime, bytes },
                    original,
                    previous,
                    folder_key,
                )?;
                tag_asset(&tx, asset, previous, space)?;
                id = Some(asset);
            }
            Command::Import {
                name,
                mime,
                data,
                previous,
                space,
            } if valid_space(&space) => {
                let bytes = STANDARD.decode(data).map_err(|_| Error::Invalid)?;
                if !validate_import(&mime, &bytes) {
                    return Err(Error::Invalid);
                }
                let asset = put(&tx, Product { name, mime, bytes }, "import", previous)?;
                tag_asset(&tx, asset, previous, space)?;
                id = Some(asset);
            }
            Command::Note {
                name,
                text,
                previous,
                space,
            } if !text.trim().is_empty() && text.len() <= 1_048_576 && valid_space(&space) => {
                let asset = put(
                    &tx,
                    Product {
                        name,
                        mime: "text/markdown".into(),
                        bytes: text.into_bytes(),
                    },
                    "note",
                    previous,
                )?;
                tag_asset(&tx, asset, previous, space)?;
                id = Some(asset);
            }
            Command::Propose { board, draft } => {
                id = Some(knowledge::propose(&tx, board, draft)?);
            }
            Command::ReviewAtom {
                board,
                id: atom,
                decision,
            } => {
                knowledge::review(&tx, board, atom, decision)?;
                id = Some(atom);
            }
            Command::App { enabled } => {
                plugins::set(&tx, INSPECTOR_ID, enabled)?;
            }
            Command::PluginConfigure {
                id,
                expected_revision,
                enabled,
            } => {
                if !matches!(id.as_str(), INSPECTOR_ID | POSTER_ID) {
                    return Err(Error::Denied);
                }
                let (_, _, current) = plugins::status(&tx, package.ok_or(Error::Denied)?)?;
                if current != expected_revision {
                    return Err(Error::Stale);
                }
                plugins::set(&tx, &id, enabled)?;
            }
            Command::Decide { id, accept } => {
                let n=tx.execute("UPDATE jobs SET state=? WHERE id=? AND state='pending'
                    AND (?=0 OR dependency IS NULL OR EXISTS(SELECT 1 FROM jobs p WHERE p.id=jobs.dependency AND p.state='accepted'))",
                    params![if accept{"accepted"}else{"rejected"},id,accept]).map_err(db)?;
                if n != 1 {
                    return Err(Error::Stale);
                }
            }
            Command::Run {
                key,
                board,
                revision,
                kind,
                title,
                inputs,
                after,
                atoms,
            } => {
                modes::guard_legacy(&tx, &key, &inputs)?;
                let existing: Option<(i64, String)> = tx
                    .query_row(
                        "SELECT id,fingerprint FROM jobs WHERE operation=?",
                        [&key],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()
                    .map_err(db)?;
                if let Some((job, hash)) = existing {
                    if hash != fingerprint {
                        return Err(Error::Stale);
                    }
                    id = Some(job);
                } else {
                    if key.len() < 8
                        || key.len() > 128
                        || !valid_name(&title)
                        || title.chars().count() > 96
                        || (inputs.is_empty() && atoms.is_empty() && kind != Work::Todo)
                        || (!atoms.is_empty() && kind != Work::Brief)
                        || inputs.len() > 32
                        || (after.is_some() && kind != Work::Todo)
                    {
                        return Err(Error::Invalid);
                    }
                    if matches!(kind, Work::Inspect | Work::Poster) {
                        let (plugin, tool) = if kind == Work::Inspect {
                            (INSPECTOR_ID, INSPECT_TOOL)
                        } else {
                            (POSTER_ID, POSTER_TOOL)
                        };
                        if let Some(reference) = &binding {
                            if reference.tool != tool {
                                return Err(Error::Denied);
                            }
                            plugins::validate(&tx, package.ok_or(Error::Denied)?, reference)?;
                        } else if !plugins::enabled(&tx, plugin)? {
                            return Err(Error::Denied);
                        }
                    }
                    let mut scene = get_scene(&tx, board, revision)?;
                    let citations = knowledge::resolve(&tx, board, &atoms)?;
                    if let Some(parent) = after {
                        let available: bool = tx
                            .query_row(
                                "SELECT EXISTS(SELECT 1 FROM jobs WHERE id=? AND state='pending')",
                                [parent],
                                |r| r.get(0),
                            )
                            .map_err(db)?;
                        if !available {
                            return Err(Error::Stale);
                        }
                    }
                    let mut seen = HashSet::new();
                    let mut materials = vec![];
                    let mut needs_cover = kind == Work::Poster;
                    for i in &inputs {
                        if !seen.insert(i) || !scene.nodes.iter().any(|n| n.id == *i) {
                            return Err(Error::Invalid);
                        }
                        let mut m=tx.query_row("SELECT id,name,version,mime,length(bytes),hash,CASE WHEN ? THEN substr(body,1,480) END FROM assets WHERE id=?",
                            params![kind==Work::Brief,i],|r|Ok(Material{id:r.get(0)?,name:r.get(1)?,version:r.get(2)?,mime:r.get(3)?,
                                bytes:r.get(4)?,hash:r.get(5)?,text:r.get(6)?,raster_base64:None})).map_err(db)?;
                        if needs_cover
                            && matches!(m.mime.as_str(), "image/png" | "image/jpeg" | "image/webp")
                        {
                            // Leave room for base64 and SVG markup inside the output size limit.
                            if m.bytes > 5 * 1024 * 1024 {
                                return Err(Error::Invalid);
                            }
                            let bytes: Vec<u8> = tx
                                .query_row("SELECT bytes FROM assets WHERE id=?", [i], |r| r.get(0))
                                .map_err(db)?;
                            if sha256(&bytes) != m.hash || !validate_import(&m.mime, &bytes) {
                                return Err(Error::Invalid);
                            }
                            m.raster_base64 = Some(STANDARD.encode(bytes));
                            needs_cover = false;
                        }
                        materials.push(m);
                    }
                    let output = if kind == Work::Todo {
                        None
                    } else {
                        // Only bounded local transforms; no network or model calls inside this transaction.
                        let out = put(
                            &tx,
                            produce(kind, &title, &materials, &citations)?,
                            "output",
                            None,
                        )?;
                        tag_asset(&tx, out, None, board_space(&tx, board)?)?;
                        if scene.nodes.len() < 250 {
                            let x = scene.nodes.iter().map(|n| n.x).fold(0., f64::max) + 360.;
                            let y = scene
                                .nodes
                                .iter()
                                .find(|n| Some(&n.id) == inputs.first())
                                .map(|n| n.y)
                                .unwrap_or(0.);
                            if x <= 1e6 {
                                scene.nodes.push(Node {
                                    id: out,
                                    x,
                                    y,
                                    group: None,
                                });
                                scene.zoom = 1.0;
                                scene.x = 185. - x;
                                scene.y = 150. - y;
                                save(&tx, board, revision, &scene)?;
                            }
                        }
                        Some(out)
                    };
                    tx.execute("INSERT INTO jobs(operation,fingerprint,board,board_revision,kind,title,inputs,output,dependency,state)
                        VALUES(?,?,?,?,?,?,?,?,?,'pending')",
                        params![key,fingerprint,board,revision,json!(kind).as_str(),title,json!(inputs).to_string(),output,after]).map_err(db)?;
                    let job = tx.last_insert_rowid();
                    if let Some(reference) = &binding {
                        tx.execute(
                            "INSERT INTO job_plugins(job,binding) VALUES(?,?)",
                            params![job, json!(reference).to_string()],
                        )
                        .map_err(db)?;
                    }
                    for (ordinal, atom) in atoms.iter().enumerate() {
                        tx.execute(
                            "INSERT INTO job_knowledge(job,atom,ordinal) VALUES(?,?,?)",
                            params![job, atom, ordinal],
                        )
                        .map_err(db)?;
                    }
                    id = Some(job);
                }
            }
            _ => return Err(Error::Invalid),
        }
        let mut result = snapshot(&tx)?;
        result["result"] = json!(id);
        if let Some(ids) = imported {
            result["ids"] = json!(ids);
        }
        tx.commit().map_err(db)?;
        Ok(result)
    }
}

#[cfg(test)]
mod delete_board_tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn dummy_produce(_: Work, _: &str, _: &[Material], _: &[Citation]) -> Result<Product> {
        Err(Error::Denied)
    }

    fn temp_studio() -> (Studio, std::path::PathBuf) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "centaurus-delete-board-{}-{nanos}.sqlite3",
            std::process::id()
        ));
        let studio = Studio::open(&path, vec![]).unwrap();
        (studio, path)
    }

    #[test]
    fn delete_empty_board_enforces_empty_revision_and_min_one_board() {
        let (mut studio, path) = temp_studio();
        let initial = studio.apply(Command::State, dummy_produce).unwrap();
        let first_id = initial["boards"][0]["id"].as_i64().unwrap();
        // Cannot delete the last remaining board even when empty.
        assert_eq!(
            studio.apply(
                Command::DeleteBoard {
                    board: first_id,
                    revision: 1,
                },
                dummy_produce,
            ),
            Err(Error::Denied)
        );
        // Create an empty board scoped to a secondary project space.
        let space = "a".repeat(32);
        let created = studio
            .apply(
                Command::Board {
                    name: "测试空画布".into(),
                    space: Some(space.clone()),
                },
                dummy_produce,
            )
            .unwrap();
        let second_id = created["result"].as_i64().unwrap();
        assert_eq!(created["boards"].as_array().unwrap().len(), 2);
        // Stale revision is rejected.
        assert_eq!(
            studio.apply(
                Command::DeleteBoard {
                    board: second_id,
                    revision: 99,
                },
                dummy_produce,
            ),
            Err(Error::Stale)
        );
        // Add a note and place it on the second board -> non-empty board is rejected.
        let noted = studio
            .apply(
                Command::Note {
                    name: "note.md".into(),
                    text: "hello".into(),
                    previous: None,
                    space: Some(space.clone()),
                },
                dummy_produce,
            )
            .unwrap();
        let note_id = noted["result"].as_i64().unwrap();
        studio
            .apply(
                Command::Save {
                    board: second_id,
                    revision: 1,
                    scene: Scene {
                        nodes: vec![Node {
                            id: note_id,
                            x: 0.0,
                            y: 0.0,
                            group: None,
                        }],
                        zoom: 1.0,
                        x: 0.0,
                        y: 0.0,
                    },
                },
                dummy_produce,
            )
            .unwrap();
        assert_eq!(
            studio.apply(
                Command::DeleteBoard {
                    board: second_id,
                    revision: 2,
                },
                dummy_produce,
            ),
            Err(Error::Denied)
        );
        // Clear the node from the board -> now empty and deletable.
        studio
            .apply(
                Command::Save {
                    board: second_id,
                    revision: 2,
                    scene: Scene::default(),
                },
                dummy_produce,
            )
            .unwrap();
        let after = studio
            .apply(
                Command::DeleteBoard {
                    board: second_id,
                    revision: 3,
                },
                dummy_produce,
            )
            .unwrap();
        assert_eq!(after["boards"].as_array().unwrap().len(), 1);
        assert_eq!(after["boards"][0]["id"].as_i64().unwrap(), first_id);
        drop(studio);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("sqlite3-wal"));
        let _ = std::fs::remove_file(path.with_extension("sqlite3-shm"));
    }
}
