//! Provenance of an ordered selection. Never serialize a whole scene, adjacent
//! text, a model/tool grant, or an executable command in an input proof.
use super::*;
use crate::local_tasks::Source;

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Item {
    id: i64,
    version: i64,
    name: String,
    hash: String,
    identity: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    library: String,
    board: i64,
    revision: i64,
    layout: i64,
    session: String,
    generation: i64,
    items: Vec<Item>,
    backfill: bool,
}

impl Selection {
    fn proof(&self, owner: &str, space: &str, task: &str) -> String {
        digest(&("canvas_refs_v1", owner, space, task, self))
    }
}

fn source(
    db: &Connection,
    owner: &str,
    space: &str,
    studio: &Connection,
    library: &str,
    id: i64,
) -> Result<(Item, Source)> {
    let (version, hash): (i64, String) = studio
        .query_row("SELECT version,hash FROM assets WHERE id=?", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()
        .map_err(db_error)?
        .ok_or(DENIED)?;
    // The receipt pins name, series, origin, MIME and creation time. An id
    // reused by byte-identical content cannot resurrect a deleted grant.
    let identity = transition::mapped(db, studio, owner, space, library, id, version, &hash)?;
    let value = transition::asset(studio, id, version, &hash)?;
    let item = Item {
        id,
        version,
        name: value.name.clone(),
        hash,
        identity,
    };
    Ok((item, value))
}

impl View<'_> {
    pub(super) fn read_items(&self, ids: &[i64]) -> Result<(Vec<Item>, Vec<Source>)> {
        if ids.len() > 8 {
            return Err(INVALID);
        }
        let mut items = Vec::new();
        let mut sources = Vec::new();
        let mut seen = HashSet::new();
        for id in ids {
            if !seen.insert(*id) || !self.scene.nodes.iter().any(|n| n.id == *id) {
                return Err(STALE);
            }
            let (item, value) = source(
                self.db,
                self.owner,
                self.space,
                self.studio,
                self.library,
                *id,
            )?;
            sources.push(value);
            items.push(item);
        }
        Ok((items, sources))
    }

    pub(super) fn select(
        &self,
        task: &str,
        session: &str,
        items: Vec<Item>,
        backfill: bool,
    ) -> Result<Value> {
        if !valid_id(task) || !valid_id(session) || items.len() > 8 {
            return Err(INVALID);
        }
        let db = self.db;
        let generation = db
            .query_row(
                "SELECT generation FROM visible_sessions
             WHERE owner_id=?1 AND space_id=?2 AND session_id=?3 AND archived=0
             AND NOT EXISTS(SELECT 1 FROM tasks WHERE owner_id=?1 AND task_id=?4)",
                params![self.owner, self.space, session, task],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .map_err(db_error)?
            .ok_or(DENIED)?;
        let input = Selection {
            library: self.library.to_owned(),
            board: self.board,
            revision: self.revision,
            layout: self.layout,
            session: session.to_owned(),
            generation,
            items,
            backfill,
        };
        let proof = input.proof(self.owner, self.space, task);
        let prior: Option<(String, bool)> = db
            .query_row(
                "SELECT proof,state='preview' AND expires>unixepoch() FROM projection_selections
             WHERE owner_id=? AND task_id=?",
                [self.owner, task],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_error)?;
        if let Some((prior, valid)) = &prior {
            if prior != &proof || !valid {
                db.execute(
                    "UPDATE projection_selections SET state='invalid'
                   WHERE owner_id=? AND task_id=? AND state='preview'",
                    [self.owner, task],
                )
                .map_err(db_error)?;
                return Err(STALE);
            }
        }
        self.verify(&input)?;
        if prior.is_none() {
            db.execute("INSERT INTO projection_selections(owner_id,space_id,task_id,view_id,payload,proof,expires)
                  VALUES(?,?,?,?,?,?,unixepoch()+600)",
                params![self.owner,self.space,task,self.board,json!(input).to_string(),proof]
            ).map_err(db_error)?;
        }
        Ok(json!({"proof":proof}))
    }

    fn verify(&self, input: &Selection) -> Result<()> {
        self.check(input.layout, input.backfill)?;
        let ids = input.items.iter().map(|i| i.id).collect::<Vec<_>>();
        if self.read_items(&ids)?.0 != input.items {
            return Err(STALE);
        }
        Ok(())
    }
}

struct Claim {
    input: Selection,
    proof: String,
    used: bool,
}

fn claim(db: &Connection, owner: &str, space: &str, task: &str) -> Result<Option<Claim>> {
    let row: Option<(String, String, String, bool, bool)> = db
        .query_row(
            "SELECT space_id,payload,proof,state='consumed',state='preview' AND expires>unixepoch()
         FROM projection_selections WHERE owner_id=? AND task_id=?",
            [owner, task],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .map_err(db_error)?;
    let Some((actual, body, proof, used, active)) = row else {
        return Ok(None);
    };
    if !used && !active {
        return Err(STALE);
    }
    let input: Selection = serde_json::from_str(&body).map_err(|_| DENIED)?;
    if space != actual || input.proof(owner, space, task) != proof {
        return Err(DENIED);
    }
    Ok(Some(Claim { input, proof, used }))
}

pub(in crate::local_tasks::store) struct SourceClaim {
    pub board: i64,
    pub session: String,
    pub library: String,
    pub items: Vec<(i64, i64, String, String, String)>,
}

pub(in crate::local_tasks::store) fn center_claim(
    owner: &str,
    space: &str,
    task: &str,
    raw: &str,
    proof: &str,
) -> Result<SourceClaim> {
    let input: Selection = serde_json::from_str(raw).map_err(|_| DENIED)?;
    if input.proof(owner, space, task) != proof || input.items.len() > 8 {
        return Err(DENIED);
    }
    Ok(SourceClaim {
        board: input.board,
        session: input.session,
        library: input.library,
        items: input
            .items
            .into_iter()
            .map(|i| (i.id, i.version, i.hash, i.name, i.identity))
            .collect(),
    })
}

pub(super) fn origin(
    db: &Connection,
    owner: &str,
    space: &str,
    task: &str,
) -> Result<Option<(String, i64)>> {
    Ok(claim(db, owner, space, task)?
        .filter(|c| c.used)
        .map(|c| (c.input.library, c.input.board)))
}

impl Claim {
    fn check(&self, db: &Connection, owner: &str, d: &Draft) -> Result<()> {
        let input = &self.input;
        if input.session != d.session
            || (!self.used && d.generation != Some(input.generation))
            || d.sources.len() < input.items.len()
            || input
                .items
                .iter()
                .zip(&d.sources)
                .any(|(item, s)| item.name != s.name || item.hash != sha256(s.text.as_bytes()))
        {
            return Err(STALE);
        }
        // Only a live preview depends on the current selection. Reconciliation
        // checks the original proof, never a new layout or a new version.
        if self.used {
            return Ok(());
        }
        let (connection, library) = transition::studio(db)?;
        if input.library != library {
            return Err(DENIED);
        }
        let studio = connection.unchecked_transaction().map_err(db_error)?;
        View::open(
            db,
            owner,
            &d.space,
            input.board,
            input.revision,
            &studio,
            &library,
        )?
        .verify(input)
    }
}

// Selected materials are temporary until the task is committed. They are
// never saved as ordinary session attachments that could bypass revocation.
pub(in crate::local_tasks::store) fn prefix(
    db: &Connection,
    owner: &str,
    d: &Draft,
) -> Result<usize> {
    let Some(c) = claim(db, owner, &d.space, &d.id)? else {
        return Ok(0);
    };
    let count = c.input.items.len();
    if c.input.session != d.session
        || (!c.used && d.generation != Some(c.input.generation))
        || count > d.sources.len()
        || d.bindings.iter().any(|b| b.index < count)
    {
        return Err(STALE);
    }
    Ok(count)
}

pub(in crate::local_tasks::store) fn binding(
    db: &Connection,
    owner: &str,
    d: &Draft,
    base: &str,
) -> Result<String> {
    let Some(c) = claim(db, owner, &d.space, &d.id)? else {
        return Ok(base.to_owned());
    };
    c.check(db, owner, d)?;
    Ok(digest(&("canvas_refs_v1", base, c.proof)))
}

pub(in crate::local_tasks::store) fn consume(
    db: &Connection,
    owner: &str,
    d: &Draft,
) -> Result<()> {
    let Some(c) = claim(db, owner, &d.space, &d.id)? else {
        return Ok(());
    };
    if c.used {
        return Err(CONFLICT);
    }
    c.check(db, owner, d)?;
    if db.execute(
        "UPDATE projection_selections SET state='consumed'
         WHERE owner_id=? AND space_id=? AND task_id=? AND proof=? AND state='preview' AND expires>unixepoch()",
        params![owner,d.space,d.id,c.proof]
    ).map_err(db_error)?!=1 {return Err(STALE)}
    Ok(())
}

// Frozen inputs survive removal of their nodes or of their view. Access to
// the underlying resources, including inherited restrictions, remains live.
pub(in crate::local_tasks::store) fn readable(
    db: &Connection,
    owner: &str,
    space: &str,
    task: &str,
) -> Result<()> {
    let Some(c) = claim(db, owner, space, task)? else {
        return Ok(());
    };
    if !c.used {
        return Err(STALE);
    }
    if c.input.items.is_empty() {
        return Ok(());
    }
    let (connection, library) = transition::studio(db)?;
    if c.input.library != library {
        return Err(DENIED);
    }
    let studio = connection.unchecked_transaction().map_err(db_error)?;
    for item in &c.input.items {
        if source(db, owner, space, &studio, &library, item.id)?.0 != *item {
            return Err(DENIED);
        }
    }
    Ok(())
}

// Invoked inside the artifact transaction. Intentionally performs no Studio
// I/O: even a deleted view or a stopped projection worker must not lose work.
pub(in crate::local_tasks::store) fn enqueue(
    db: &Connection,
    owner: &str,
    space: &str,
    task: &str,
    artifact: &str,
    version: i64,
) -> Result<()> {
    db.execute(
        "INSERT INTO projection_deliveries(owner_id,space_id,view_id,task_id,artifact,version,revision,layout)
         SELECT owner_id,space_id,view_id,task_id,?4,?5,
           json_extract(payload,'$.revision'),json_extract(payload,'$.layout')
         FROM projection_selections WHERE owner_id=?1 AND space_id=?2 AND task_id=?3
         AND state='consumed' AND json_extract(payload,'$.backfill')=1
         ON CONFLICT(owner_id,space_id,view_id,artifact,version) DO NOTHING",
        params![owner,space,task,artifact,version]
    ).map_err(db_error)?;
    Ok(())
}
