//! The overlay has its own single writer and receipts. A node contains a
//! typed pointer, not cached task data. Resolve rights on every snapshot.
use super::*;

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(in crate::local_tasks::store) enum Reference {
    Task { id: String },
    Session { id: String },
    Artifact { id: String, version: i64 },
}

impl Reference {
    fn raw(&self) -> String {
        json!(self).to_string()
    }
}

struct Pending {
    task: String,
    reference: Reference,
    conflict: bool,
}

fn label(value: &Value, key: &str) -> Result<String> {
    Ok(value[key]
        .as_str()
        .ok_or(DENIED)?
        .chars()
        .take(100)
        .collect())
}

impl View<'_> {
    // A session card only addresses a session. A task card is live, whereas
    // an artifact is always pinned to the exact version that was attached.
    fn resolve(&self, reference: &Reference) -> Result<Value> {
        let (db, owner, space) = (self.db, self.owner, self.space);
        match reference {
            Reference::Session { id } if valid_id(id) => {
                sessions::check_labels(db, owner, space, id)?;
                let (title,generation,archived):(String,i64,bool)=db.query_row(
                    "SELECT title,generation,archived FROM visible_sessions WHERE owner_id=? AND space_id=? AND session_id=?",
                    [owner,space,id], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))
                ).optional().map_err(db_error)?.ok_or(DENIED)?;
                Ok(
                    json!({"label":if title.is_empty(){"会话"}else{&title},"state":if archived{"archived"}else{"open"},
                    "revision":generation}),
                )
            }
            Reference::Task { id } if valid_id(id) => {
                let mut summary:Value=serde_json::from_str(
                    &db.query_row("SELECT summary FROM project_status WHERE owner_id=? AND space_id=? AND task_id=?",
                        [owner,space,id],|r|r.get::<_,String>(0)).optional().map_err(db_error)?.ok_or(DENIED)?
                ).map_err(|_| DENIED)?;
                outcomes::annotate(db, owner, space, id, &mut summary)?;
                if let Some(workers) = self.workers {
                    workers.project(db, owner, &mut summary);
                }
                if summary["planTask"] == 1
                    && summary["state"] == "running"
                    && !self.active.is_some_and(|run| run.owns(space, id))
                {
                    // A projection does not own a one-shot model grant.
                    summary["state"] = json!("needs_review");
                } else if summary["state"] != "needs_review" && summary["paused"] == 1 {
                    summary["state"] = json!("paused");
                }
                Ok(
                    json!({"label":label(&summary,"goal")?,"revision":summary["revision"],
                    "state":if summary["withdrawn"]==true {"withdrawn"} else if summary["invalidated"]==true {"invalidated"} else if summary["state"]=="completed"{summary["outcome"].as_str().ok_or(DENIED)?}else{summary["state"].as_str().ok_or(DENIED)?}}),
                )
            }
            Reference::Artifact { id, version } if valid_hash(id) && *version > 0 => {
                let row = outcomes::read(db, owner, space, id, *version)?;
                if row["status"] == "withdrawn" || row["invalidated"] == true {
                    return Err(DENIED);
                }
                let name = label(&row, "filename")?;
                Ok(json!({"label":if name.is_empty(){"文字成果"}else{&name},
                   "revision":row["decision"],"state":row["status"],"task":row["task"],"hash":row["hash"]}))
            }
            _ => Err(INVALID),
        }
    }

    fn pending(&self) -> Result<Vec<Pending>> {
        let mut query=self.db.prepare(
            "SELECT task_id,artifact,version,revision<>?4 OR layout<>?5 FROM projection_deliveries
            WHERE owner_id=?1 AND space_id=?2 AND view_id=?3 AND receipt IS NULL
            ORDER BY rowid"
        ).map_err(db_error)?;
        let rows = query
            .query_map(
                params![
                    self.owner,
                    self.space,
                    self.board,
                    self.revision,
                    self.layout
                ],
                |r| {
                    Ok(Pending {
                        task: r.get(0)?,
                        reference: Reference::Artifact {
                            id: r.get(1)?,
                            version: r.get(2)?,
                        },
                        conflict: r.get(3)?,
                    })
                },
            )
            .map_err(db_error)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db_error)
    }

    pub(super) fn snapshot(&self) -> Result<Value> {
        let mut query = self
            .db
            .prepare(
                "SELECT node,reference,x,y FROM projection_nodes
             WHERE owner_id=? AND space_id=? AND view_id=? AND removed=0 ORDER BY rowid",
            )
            .map_err(db_error)?;
        let mut rows = query
            .query(params![self.owner, self.space, self.board])
            .map_err(db_error)?;
        let mut cards = vec![];
        while let Some(r) = rows.next().map_err(db_error)? {
            let raw: String = r.get(1).map_err(db_error)?;
            let reference: Reference = serde_json::from_str(&raw).map_err(|_| DENIED)?;
            // Removed permissions leave no caption, count, path or body behind.
            let Ok(mut card) = self.resolve(&reference) else {
                continue;
            };
            card["node"] = json!(r.get::<_, String>(0).map_err(db_error)?);
            card["ref"] = json!(reference);
            card["x"] = json!(r.get::<_, f64>(2).map_err(db_error)?);
            card["y"] = json!(r.get::<_, f64>(3).map_err(db_error)?);
            cards.push(card);
        }
        let mut pending = vec![];
        for item in self.pending()? {
            if let Ok(visible) = self.resolve(&item.reference) {
                if visible["task"] == item.task {
                    pending.push(json!({"task":item.task,"ref":item.reference,"label":visible["label"],"conflict":item.conflict}));
                }
            }
        }
        Ok(
            json!({"space":self.space,"board":self.board,"revision":self.revision,
            "layout":self.layout,"cards":cards,"pending":pending}),
        )
    }

    pub(super) fn replayed(&self, key: &str, fingerprint: &str) -> Result<bool> {
        if !valid_id(key) {
            return Err(INVALID);
        }
        let existing:Option<String>=self.db.query_row(
            "SELECT fingerprint FROM projection_receipts WHERE owner_id=? AND space_id=? AND view_id=? AND operation=?",
            params![self.owner,self.space,self.board,key], |r|r.get(0)
        ).optional().map_err(db_error)?;
        match existing {
            Some(prior) if prior == fingerprint => Ok(true),
            Some(_) => Err(CONFLICT),
            None => Ok(false),
        }
    }

    fn receipt(&self, key: &str, fingerprint: &str, node: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO projection_receipts(owner_id,space_id,view_id,operation,fingerprint,node) VALUES(?,?,?,?,?,?)",
            params![self.owner,self.space,self.board,key,fingerprint,node]
        ).map_err(db_error)?;
        Ok(())
    }

    fn bump(&mut self) -> Result<()> {
        if self.db.execute(
            "UPDATE projection_views SET layout=layout+1 WHERE owner_id=? AND space_id=? AND view_id=?
             AND revision=? AND layout=? AND writable=1 AND closed=0",
            params![self.owner,self.space,self.board,self.revision,self.layout]
        ).map_err(db_error)?!=1 {return Err(STALE)}
        self.layout += 1;
        Ok(())
    }

    fn insert(
        &self,
        key: &str,
        fingerprint: &str,
        reference: &Reference,
        x: f64,
        y: f64,
    ) -> Result<bool> {
        if x.abs() > 1e6 || y.abs() > 1e6 {
            return Err(INVALID);
        }
        let raw = reference.raw();
        let existing:Option<String>=self.db.query_row(
            "SELECT node FROM projection_nodes WHERE owner_id=? AND space_id=? AND view_id=? AND reference=? AND removed=0",
            params![self.owner,self.space,self.board,raw],|r|r.get(0)
        ).optional().map_err(db_error)?;
        let inserted = existing.is_none();
        let node = if let Some(node) = existing {
            node
        } else {
            let n:usize=self.db.query_row("SELECT count(*) FROM projection_nodes WHERE owner_id=? AND space_id=? AND view_id=? AND removed=0",
                params![self.owner,self.space,self.board], |r|r.get(0)).map_err(db_error)?;
            if n + self.scene.nodes.len() >= 250 {
                return Err("ERR_RESULT_LIMIT");
            }
            let node = digest(&(self.owner, self.space, self.library, self.board, key));
            self.db
                .execute(
                    "INSERT INTO projection_nodes(owner_id,space_id,view_id,node,reference,x,y)
                 VALUES(?,?,?,?,?,?,?)",
                    params![self.owner, self.space, self.board, node, raw, x, y],
                )
                .map_err(db_error)?;
            node
        };
        self.receipt(key, fingerprint, &node)?;
        if let Reference::Artifact { id, version } = reference {
            self.db.execute(
                "UPDATE projection_deliveries SET receipt=? WHERE owner_id=? AND space_id=? AND view_id=?
                 AND artifact=? AND version=? AND receipt IS NULL",
                params![key,self.owner,self.space,self.board,id,version]
            ).map_err(db_error)?;
        }
        Ok(inserted)
    }

    pub(super) fn attach(
        &mut self,
        key: &str,
        fingerprint: &str,
        reference: &Reference,
        x: f64,
        y: f64,
    ) -> Result<()> {
        self.resolve(reference)?;
        if self.insert(key, fingerprint, reference, x, y)? {
            self.bump()?
        }
        Ok(())
    }

    pub(super) fn edit(
        &mut self,
        key: &str,
        fingerprint: &str,
        node: &str,
        point: Option<(f64, f64)>,
    ) -> Result<()> {
        if !valid_hash(node) {
            return Err(INVALID);
        }
        let raw:String=self.db.query_row(
            "SELECT reference FROM projection_nodes WHERE owner_id=? AND space_id=? AND view_id=? AND node=? AND removed=0",
            params![self.owner,self.space,self.board,node], |r|r.get(0)
        ).optional().map_err(db_error)?.ok_or(DENIED)?;
        self.resolve(&serde_json::from_str(&raw).map_err(|_| DENIED)?)?;
        let (x, y) = point.unwrap_or((0., 0.));
        if x.abs() > 1e6 || y.abs() > 1e6 {
            return Err(INVALID);
        }
        self.db.execute(
            "UPDATE projection_nodes SET x=?,y=?,removed=? WHERE owner_id=? AND space_id=? AND view_id=? AND node=? AND removed=0",
            params![x,y,point.is_none(),self.owner,self.space,self.board,node]
        ).map_err(db_error)?;
        self.receipt(key, fingerprint, node)?;
        self.bump()
    }

    // A delivery batch sees one expected layout. Each inserted version keeps
    // its own receipt, and the batch increments layout exactly once.
    pub(super) fn deliver(&mut self) -> Result<()> {
        let mut occupied = self
            .scene
            .nodes
            .iter()
            .map(|n| (n.x, n.y))
            .collect::<Vec<_>>();
        let mut query=self.db.prepare(
            "SELECT x,y FROM projection_nodes WHERE owner_id=? AND space_id=? AND view_id=? AND removed=0"
        ).map_err(db_error)?;
        let positions = query
            .query_map(params![self.owner, self.space, self.board], |r| {
                Ok((r.get::<_, f64>(0)?, r.get::<_, f64>(1)?))
            })
            .map_err(db_error)?;
        for p in positions {
            occupied.push(p.map_err(db_error)?)
        }
        drop(query);
        let mut changed = false;
        for item in self.pending()? {
            if item.conflict {
                continue;
            }
            if occupied.len() >= 250 {
                break;
            }
            let Ok(visible) = self.resolve(&item.reference) else {
                continue;
            };
            if visible["task"] != item.task {
                continue;
            }
            let key = digest(&(
                "deliver",
                self.owner,
                self.space,
                self.board,
                &item.reference,
            ));
            let fingerprint = digest(&(&key, self.revision, self.layout));
            let mut p = 0;
            let (x, y) = loop {
                let (x, y) = (48. + ((p % 4) * 320) as f64, 48. + ((p / 4) * 232) as f64);
                if occupied
                    .iter()
                    .all(|(a, b)| (x - a).abs() >= 300. || (y - b).abs() >= 210.)
                {
                    break (x, y);
                }
                p += 1;
            };
            if self.insert(&key, &fingerprint, &item.reference, x, y)? {
                occupied.push((x, y));
                changed = true;
            }
        }
        if changed {
            self.bump()?
        }
        Ok(())
    }
}
