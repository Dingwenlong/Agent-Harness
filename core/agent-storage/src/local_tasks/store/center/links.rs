//! All joins are scoped to one bound owner. A lost source removes inherited
//! visibility, a withdrawn decision merely invalidates downstream work.
use super::*;
use projections::Reference;

#[derive(Default)]
pub(super) struct Links {
    hidden: HashSet<Key>,
    pub invalid: HashSet<Key>,
    pub detached: HashSet<Key>,
    pub pins: HashMap<Key, BTreeSet<i64>>,
}

impl Links {
    pub fn hidden(&self, key: &Key) -> bool {
        self.hidden.contains(key)
    }
    fn expand(&mut self, edges: &HashMap<Key, Vec<Key>>) {
        for set in [&mut self.hidden, &mut self.invalid] {
            let mut pending = set.iter().cloned().collect::<Vec<_>>();
            while let Some(parent) = pending.pop() {
                if let Some(children) = edges.get(&parent) {
                    for child in children {
                        if set.insert(child.clone()) {
                            pending.push(child.clone());
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn load(
    page: &mut page::Page,
    owner: &str,
    db: &Connection,
    studio: Option<(&Connection, &str)>,
    plans: &HashMap<Key, plans::Saved>,
) -> Result<Links> {
    let mut output = Links::default();
    let mut open = HashSet::new();
    let mut q=db.prepare("SELECT space_id,view_id,library,closed,revision,layout FROM projection_views WHERE owner_id=? ORDER BY space_id,view_id").map_err(db_error)?;
    let mut rows = q.query([owner]).map_err(db_error)?;
    while let Some(r) = rows.next().map_err(db_error)? {
        let space: String = r.get(0).map_err(db_error)?;
        let board: i64 = r.get(1).map_err(db_error)?;
        let library: String = r.get(2).map_err(db_error)?;
        if !page.in_scope(&space) || r.get::<_, bool>(3).map_err(db_error)? {
            continue;
        }
        if studio.is_some_and(|(_, l)| l == library)
            && page.boards.get(&board).is_some_and(|(s, _)| s == &space)
        {
            page.stamps.push(json!([
                space,
                board,
                r.get::<_, i64>(4).map_err(db_error)?,
                r.get::<_, i64>(5).map_err(db_error)?
            ]));
            open.insert((space, board));
        } else if studio.is_none() {
            page.partial = true;
        }
    }
    let mut needed = BTreeSet::new();
    let mut pins = Vec::new();
    if !open.is_empty() {
        let mut q=db.prepare("SELECT space_id,view_id,reference FROM projection_nodes WHERE owner_id=? AND removed=0").map_err(db_error)?;
        let mut rows = q.query([owner]).map_err(db_error)?;
        while let Some(r) = rows.next().map_err(db_error)? {
            let space: String = r.get(0).map_err(db_error)?;
            let board: i64 = r.get(1).map_err(db_error)?;
            if !open.contains(&(space.clone(), board)) {
                continue;
            }
            let raw: String = r.get(2).map_err(db_error)?;
            match serde_json::from_str::<Reference>(&raw) {
                Ok(Reference::Task { id }) => {
                    output.pins.entry((space, id)).or_default().insert(board);
                }
                Ok(Reference::Artifact { id, version }) => {
                    let k = (space, id, version);
                    needed.insert(k.clone());
                    pins.push((k, board));
                }
                Ok(Reference::Session { .. }) => (),
                Err(_) => page.partial = true,
            }
        }
    }

    selections(page, owner, db, studio, &open, &mut output)?;
    let mut q = db
        .prepare(
            "SELECT space_id,task_id,producer,deliverable_id,version,acceptance_revision,
        decision,sha256,proof FROM artifact_inputs WHERE owner_id=?",
        )
        .map_err(db_error)?;
    let mut rows = q.query([owner]).map_err(db_error)?;
    let mut inputs = Vec::new();
    while let Some(r) = rows.next().map_err(db_error)? {
        let text = |i| r.get::<_, String>(i).map_err(db_error);
        let n = |i| r.get::<_, i64>(i).map_err(db_error);
        let space = text(0)?;
        if !page.in_scope(&space) {
            continue;
        }
        let artifact = (space.clone(), text(3)?, n(4)?);
        needed.insert(artifact.clone());
        inputs.push((
            artifact,
            (space.clone(), text(1)?),
            (space, text(2)?),
            n(5)?,
            n(6)?,
            text(7)?,
            text(8)?,
        ));
    }
    let knowledge =
        context::knowledge::Visibility::load(db, owner, studio, |space| page.in_scope(space))?;
    if studio.is_none() && knowledge.missing_studio() {
        page.partial = true;
    }
    output.hidden.extend(knowledge.hidden().cloned());
    let artifacts = outcomes::batch::read(db, owner, &needed, plans, &knowledge)?;
    let mut edges: HashMap<Key, Vec<Key>> = HashMap::new();
    for (artifact, child, parent, attempt, decision, hash, proof) in inputs {
        let Some(v) = artifacts.get(&artifact) else {
            output.hidden.insert(child);
            continue;
        };
        if v["usable"] != true
            || v["task"] != parent.1
            || v["attempt"] != attempt
            || v["decision"] != decision
            || v["hash"] != hash
            || v["proof"] != proof
        {
            output.invalid.insert(child.clone());
        }
        edges.entry(parent).or_default().push(child);
    }
    output.expand(&edges);
    for (artifact, board) in pins {
        if let Some(v) = artifacts.get(&artifact) {
            let task = (artifact.0, v["task"].as_str().ok_or(DENIED)?.to_owned());
            if v["status"] != "withdrawn"
                && !output.invalid.contains(&task)
                && !output.hidden(&task)
            {
                output.pins.entry(task).or_default().insert(board);
            }
        }
    }
    Ok(output)
}

fn selections(
    page: &mut page::Page,
    owner: &str,
    db: &Connection,
    studio: Option<(&Connection, &str)>,
    open: &HashSet<(String, i64)>,
    output: &mut Links,
) -> Result<()> {
    let mut q=db.prepare("SELECT p.space_id,p.task_id,p.payload,p.proof,p.state,p.view_id,v.library,
        t.space_id,t.session_id
        FROM projection_selections p JOIN tasks t ON t.owner_id=p.owner_id AND t.task_id=p.task_id
        LEFT JOIN projection_views v ON v.owner_id=p.owner_id AND v.space_id=p.space_id AND v.view_id=p.view_id
        WHERE p.owner_id=?").map_err(db_error)?;
    let mut rows = q.query([owner]).map_err(db_error)?;
    let mut claims = Vec::new();
    let mut ids = BTreeSet::new();
    while let Some(r) = rows.next().map_err(db_error)? {
        let text = |i| r.get::<_, String>(i).map_err(db_error);
        let key = (text(7)?, text(1)?);
        if !page.in_scope(&key.0) {
            continue;
        }
        let Ok(claim) = projections::center_claim(owner, &key.0, &key.1, &text(2)?, &text(3)?)
        else {
            output.hidden.insert(key);
            continue;
        };
        if text(0)? != key.0
            || text(4)? != "consumed"
            || claim.board != r.get::<_, i64>(5).map_err(db_error)?
            || claim.library != text(6)?
            || claim.session != text(8)?
        {
            output.hidden.insert(key);
            continue;
        }
        if open.contains(&(key.0.clone(), claim.board)) {
            output
                .pins
                .entry(key.clone())
                .or_default()
                .insert(claim.board);
        } else {
            output.detached.insert(key.clone());
        }
        if !claim.items.is_empty() {
            if !studio.is_some_and(|(_, l)| l == claim.library) {
                if studio.is_none() {
                    page.partial = true
                }
                output.hidden.insert(key);
                continue;
            }
            ids.extend(claim.items.iter().map(|i| i.0));
            claims.push((key, claim));
        }
    }
    if claims.is_empty() {
        return Ok(());
    }
    let (conn, library) = studio.ok_or(DENIED)?;
    let assets = transition::center_assets(conn, &ids)?;
    let mut q = db
        .prepare(
            "SELECT space_id,object_id,version,hash,receipt FROM source_imports
        WHERE owner_id=? AND library=? AND source='studio' AND kind='asset'",
        )
        .map_err(db_error)?;
    let mut rows = q.query(params![owner, library]).map_err(db_error)?;
    let mut granted = HashSet::new();
    while let Some(r) = rows.next().map_err(db_error)? {
        let text = |i| r.get::<_, String>(i).map_err(db_error);
        let id = text(1)?;
        let Some((v, h, _, stamp)) = id.parse::<i64>().ok().and_then(|id| assets.get(&id)) else {
            continue;
        };
        let space = text(0)?;
        let grant = text(4)?;
        if *v == r.get::<_, i64>(2).map_err(db_error)?
            && *h == text(3)?
            && grant
                == transition::receipt_key(
                    owner,
                    &space,
                    "studio",
                    library,
                    "asset",
                    &id,
                    *v,
                    h,
                    Some(stamp.clone()),
                )
        {
            granted.insert((space, id, grant));
        }
    }
    for (key, c) in claims {
        if !c.items.iter().all(|(id, v, h, name, receipt)| {
            granted.contains(&(key.0.clone(), id.to_string(), receipt.clone()))
                && assets
                    .get(id)
                    .is_some_and(|(ver, hash, n, _)| ver == v && hash == h && n == name)
        }) {
            output.hidden.insert(key);
        }
    }
    Ok(())
}
