//! A project's immutable scope is only the ceiling. Each recipient needs
//! their own native approval; the denials in the signed views always win.
use super::*;
mod maintenance;
pub(super) use maintenance::authorizations;

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::local_tasks::store) struct Key {
    kind: String,
    id: String,
    version: Value,
    digest: String,
}

impl Key {
    pub(in crate::local_tasks::store) fn from_spec(spec: &Value) -> Result<Self> {
        let k = spec["kind"].as_str().ok_or(DENIED)?;
        let dir = k == "directory";
        let p = if dir { &spec["ref"] } else { spec };
        Ok(Self {
            kind: k.into(),
            id: p[if dir { "key" } else { "id" }]
                .as_str()
                .ok_or(DENIED)?
                .into(),
            version: p["version"].clone(),
            digest: spec["digest"].as_str().ok_or(DENIED)?.into(),
        })
    }
    pub(super) fn resolve(
        db: &Connection,
        o: &str,
        s: &str,
        id: &str,
        v: &Value,
        h: &str,
    ) -> Result<Value> {
        if !hex(h, 64) {
            return Err(INVALID);
        }
        if v.as_i64().is_some_and(|n| n > 0) && valid_id(id) {
            return Ok(
                json!({"kind":"skill","id":id,"version":v,"digest":h,"required":true,"purpose":"review"}),
            );
        }
        if !hex(id, 64) || !v.is_string() || version(db)? != 11 {
            return Err(INVALID);
        }
        let raw:String=db.query_row("SELECT ref_json FROM directory_eligible
              WHERE owner_id=? AND space_id=? AND grant_key=? AND digest=? AND json_extract(ref_json,'$.version')=?",
              params![o,s,id,h,v.as_str()],|r|r.get(0)).optional().map_err(db_error)?.ok_or(DENIED)?;
        let reference = record::parse(&raw)?;
        if digest(&reference) != h || reference.to_string() != raw {
            return Err(DENIED);
        }
        Ok(json!({"kind":"directory","purpose":"read","ref":reference,"digest":h,"required":true}))
    }
    fn target(&self, o: &str, s: &str, recipient: &str, usage: &str) -> String {
        digest(&("method.decision.v1", o, s, self, recipient, usage))
    }
    fn permissions(
        &self,
        db: &Connection,
        o: &str,
        s: &str,
        bot: &str,
    ) -> Result<(String, Option<String>, bool, bool)> {
        let raw = self.version.to_string();
        let row:Option<Option<String>>=db.query_row(
            "SELECT bot_id FROM method_scope WHERE owner_id=? AND space_id=? AND kind=? AND object_id=?
             AND method_version=json_extract(?,'$') AND digest=?",
            params![o,s,self.kind,self.id,raw,self.digest],|r|r.get(0)).optional().map_err(db_error)?;
        let usage = match &row {
            None => "none",
            Some(None) => "shared",
            Some(Some(_)) => "private",
        };
        let (disabled,approved):(bool,bool)=db.query_row("SELECT EXISTS(
            SELECT 1 FROM method_disable WHERE owner_id=?1 AND space_id=?2 AND kind=?3 AND object_id=?4
             AND method_version=json_extract(?5,'$') AND digest=?6 AND recipient IN ('',?7)),
            EXISTS(SELECT 1 FROM learning_decision d WHERE owner_id=?1 AND space_id=?2 AND target=?8
            AND revision=1 AND domain='project' AND action='learning.propose' AND kind='method'
            AND json_extract(draft_json,'$.conditions')=?9)",
            params![o,s,self.kind,self.id,raw,self.digest,bot,self.target(o,s,bot,usage),usage],
            |r|Ok((r.get(0)?,r.get(1)?))).map_err(db_error)?;
        let recipient = row.flatten();
        let granted = approved
            && usage != "none"
            && !disabled
            && !bot.is_empty()
            && recipient.as_deref().is_none_or(|id| id == bot);
        Ok((usage.into(), recipient, granted, disabled))
    }
    pub(in crate::local_tasks::store) fn check(
        &self,
        db: &Connection,
        o: &str,
        s: &str,
        bot: &str,
    ) -> Result<()> {
        let (scope, _, granted, _) = self.permissions(db, o, s, bot)?;
        if !granted {
            return Err(DENIED);
        }
        if self.kind == "skill" && scope == "shared" {
            let gate = learning::workflow::gate(
                db,
                o,
                s,
                &self.id,
                self.version.as_i64().ok_or(DENIED)?,
                &self.digest,
            )?;
            self.verify_promotion(db, o, s, bot, gate.require()?)?;
        }
        Ok(())
    }
    fn verify_promotion(
        &self,
        db: &Connection,
        o: &str,
        s: &str,
        bot: &str,
        proof: &str,
    ) -> Result<()> {
        let target = self.target(o, s, bot, "shared");
        let recorded:Option<String>=db.query_row("SELECT CASE WHEN json_type(draft_json,'$.restrictions')='text'
            THEN json_extract(draft_json,'$.restrictions') END FROM learning_decision
            WHERE owner_id=? AND space_id=? AND target=? AND revision=1 AND kind='method' AND action='learning.propose'",
            params![o,s,target],|r|r.get(0)).optional().map_err(db_error)?.flatten();
        (recorded.as_deref() == Some(proof))
            .then_some(())
            .ok_or(DENIED)
    }
    fn card(&self, db: &Connection, o: &str, s: &str, bot: &str) -> Result<Value> {
        let (scope, recipient, granted, disabled) = self.permissions(db, o, s, bot)?;
        if !bot.is_empty() && recipient.as_deref().is_some_and(|b| b != bot) {
            return Err(DENIED);
        }
        let spec = Self::resolve(db, o, s, &self.id, &self.version, &self.digest)?;
        if spec["kind"] != self.kind {
            return Err(INVALID);
        }
        if self.kind == "skill" && scope != "none" {
            let old: Option<(String,String)>=db.query_row(
                "SELECT j.session_id,json_extract(j.request_json,'$.name')
                 FROM skills k JOIN tool_journal j
                 ON j.execution_id=k.publish_id AND j.owner_id=k.owner_id AND j.space_id=k.space_id
                 WHERE k.owner_id=? AND k.space_id=? AND k.slug=? AND k.version=? AND k.package_hash=? AND k.state='archived'",
                params![o,s,self.id,self.version.as_i64(),self.digest], |r| Ok((r.get(0)?,r.get(1)?))).optional().map_err(db_error)?;
            if let Some((sid, name)) = old {
                if disabled || !granted && !(bot.is_empty() && scope == "shared") {
                    return Err(DENIED);
                }
                let pinned =
                    json!({"slug":self.id,"version":self.version,"digest":self.digest,"name":name});
                let (_, active) = learn::bot_source(db, o, s, &sid, &pinned)?;
                if active {
                    return Err(STALE);
                }
                // Read-only identity for history and withdrawal. Do not emit
                // the old instructions, checks or a new trial capability.
                return Ok(
                    json!({"kind":self.kind,"id":self.id,"version":self.version,"digest":self.digest,
                    "name":name,"body":"","checks":[],"scope":scope,"recipient":recipient,
                    "granted":granted,"disabled":false,"retired":true}),
                );
            }
        }
        let data = &methods(db, o, s, &json!([spec]))?[0];
        let (body, source) = if self.kind == "skill" {
            db.query_row("SELECT json_extract(j.request_json,'$.body'),json_extract(j.request_json,'$.task')
             FROM skills k JOIN tool_journal j
             ON j.execution_id=k.publish_id AND j.owner_id=k.owner_id AND j.space_id=k.space_id
             WHERE k.owner_id=? AND k.space_id=? AND k.slug=? AND k.version=? AND k.package_hash=? AND k.state='active'",
             params![o,s,self.id,self.version.as_i64(),self.digest],|r|Ok((r.get::<_,String>(0)?, Some(r.get::<_,String>(1)?)))).map_err(db_error)?
        } else {
            (data["body"].as_str().ok_or(DENIED)?.to_owned(), None)
        };
        if body.chars().count() > 8192 {
            return Err(DENIED);
        }
        let mut row = json!({"kind":self.kind,"id":self.id,"version":self.version,"digest":self.digest,
              "name":data["name"],"body":if disabled{""}else{&body},"checks":if disabled{json!([])}else{data["checks"].clone()},
              "scope":scope,"recipient":recipient,"granted":granted,"disabled":disabled});
        if self.kind == "skill" && !disabled {
            let gate = learning::workflow::gate(
                db,
                o,
                s,
                &self.id,
                self.version.as_i64().ok_or(DENIED)?,
                &self.digest,
            )?;
            row["gate"] = json!(gate.status);
            row["quality_revision"] = json!(gate.revision);
            if scope == "shared" && granted {
                // The original grant remains retractable even when its exact
                // witnesses are gone. Keep source and recipient checks above
                // strict, and never issue a fresh promotion for an old grant.
                match gate
                    .require()
                    .and_then(|p| self.verify_promotion(db, o, s, bot, p))
                {
                    Err(DENIED) => {
                        row["retired"] = json!(true);
                        row["body"] = json!("");
                        row["checks"] = json!([]);
                        return Ok(row);
                    }
                    result => result?,
                }
            }
            if gate.status == "eligible" {
                row["promotion"] = json!(gate.require()?);
            }
        }
        if let Some(source) = source.filter(|t| !disabled && valid_id(t)) {
            row["source_task"] = json!(source);
        }
        Ok(row)
    }
    pub(super) fn plan(
        &self,
        db: &Connection,
        o: &str,
        s: &str,
        recipient: Option<&str>,
        usage: &str,
    ) -> Result<Value> {
        let bot = recipient.unwrap_or_default();
        if matches!(usage, "remove" | "disable") {
            return self.restriction(db, o, s, recipient, usage);
        }
        let card = self.card(db, o, s, bot)?;
        let profile = recipient.map(|b| queries::profile(db, o, b)).transpose()?;
        if card["disabled"] == true
            || !match usage {
                "private" | "shared" => {
                    card["retired"] != true
                        && profile.as_ref().is_some_and(|p| p["status"] == "active")
                        && (card["scope"] == "none"
                            || usage == "shared"
                                && card["scope"] == "shared"
                                && card["granted"] == false)
                }
                _ => false,
            }
        {
            return Err(DENIED);
        }
        let mut proof = json!({"target":self.target(o,s,bot,usage),"title":card["name"],"method":self,
            "prior_scope":card["scope"],"prior_recipient":card["recipient"],"recipient":profile,
            "usage":usage,"content_digest":digest(&card["body"])});
        if usage == "shared" && self.kind == "skill" {
            proof["promotion"] = json!(card["promotion"].as_str().ok_or(DENIED)?);
            proof["quality_revision"] = card["quality_revision"].clone();
        }
        Ok(proof)
    }
    pub(super) fn apply(
        &self,
        db: &Connection,
        o: &str,
        s: &str,
        recipient: Option<&str>,
        usage: &str,
        decision: &str,
    ) -> Result<()> {
        let raw = self.version.to_string();
        if matches!(usage, "remove" | "disable") {
            db.execute("INSERT INTO method_disable(owner_id,space_id,kind,object_id,method_version,digest,recipient,decision_digest)
                VALUES(?,?,?,?,json_extract(?,'$'),?,?,?)",
                params![o,s,self.kind,self.id,raw,self.digest,recipient.unwrap_or_default(),decision]).map_err(db_error)?;
        } else {
            db.execute(
                "INSERT INTO method_scope VALUES(?,?,?,?,json_extract(?,'$'),?,?,?)
              ON CONFLICT(owner_id,space_id,kind,object_id,method_version,digest) DO NOTHING",
                params![
                    o,
                    s,
                    self.kind,
                    self.id,
                    raw,
                    self.digest,
                    recipient.filter(|_| usage == "private"),
                    decision
                ],
            )
            .map_err(db_error)?;
            self.check(db, o, s, recipient.ok_or(DENIED)?)?;
        }
        Ok(())
    }
}

pub(super) fn catalog(
    db: &Connection,
    o: &str,
    s: &str,
    recipient: &str,
    page: u32,
) -> Result<Value> {
    queries::profile(db, o, recipient)?;
    // The offset is a navigation hint only. Filter other private methods
    // before counting rows and check each version independently on every read.
    let mut q=db.prepare("WITH items(kind,id,v,h) AS (
       SELECT 'skill',slug,version,package_hash FROM bot_active_skill WHERE owner_id=?1 AND space_id=?2
      UNION ALL SELECT 'skill',slug,version,package_hash FROM skills WHERE owner_id=?1 AND space_id=?2 AND state='archived'
      UNION ALL SELECT 'directory',grant_key,json_extract(ref_json,'$.version'),digest FROM directory_eligible
      WHERE owner_id=?1 AND space_id=?2)
      SELECT i.kind,i.id,i.v,i.h FROM items i LEFT JOIN method_scope m
        ON m.owner_id=?1 AND m.space_id=?2 AND m.kind=i.kind AND m.object_id=i.id
        AND m.method_version=i.v AND m.digest=i.h
      WHERE (m.bot_id IS NULL OR m.bot_id=?3)
        AND (m.object_id IS NOT NULL OR i.kind!='skill' OR EXISTS(
            SELECT 1 FROM bot_active_skill k WHERE k.owner_id=?1 AND k.space_id=?2 AND k.slug=i.id
            AND k.version=i.v AND k.package_hash=i.h))
      ORDER BY m.object_id IS NULL, m.bot_id IS NULL, i.kind,i.id,i.v,i.h
      LIMIT 257 OFFSET ?4").map_err(db_error)?;
    let keys = q
        .query_map(params![o, s, recipient, page], |r| {
            Ok(Key {
                kind: r.get(0)?,
                id: r.get(1)?,
                version: if r.get::<_, String>(0)? == "skill" {
                    json!(r.get::<_, i64>(2)?)
                } else {
                    json!(r.get::<_, String>(2)?)
                },
                digest: r.get(3)?,
            })
        })
        .map_err(db_error)?;
    let mut methods = vec![];
    let mut bytes = 0;
    let mut next = None;
    for (i, key) in keys.enumerate() {
        let key = key.map_err(db_error)?;
        if i == 256 || methods.len() == 64 {
            next = Some(page + i as u32);
            break;
        }
        match key.card(db, o, s, recipient) {
            Ok(row) => {
                bytes += row.to_string().len();
                if bytes > 192 * 1024 {
                    next = Some(page + i as u32);
                    break;
                }
                methods.push(row);
            }
            Err(UNAVAILABLE) => return Err(UNAVAILABLE),
            _ => continue,
        }
    }
    let history = history(db, o, s, recipient, &methods)?;
    let mut out = json!({"methods":methods,"history":history});
    if let Some(offset) = next {
        out["next"] = json!(offset);
    }
    Ok(out)
}

// A new version invalidates dispatch immediately, but doesn't erase the
// source of a finished run. Authorize the *entire* original ordered set,
// independent of which page of methods the member is inspecting.
fn history(
    db: &Connection,
    o: &str,
    s: &str,
    recipient: &str,
    methods: &[Value],
) -> Result<Vec<Value>> {
    use std::collections::btree_map::Entry;

    let mut history = vec![];
    let mut checked = std::collections::BTreeMap::new();
    let mut q = db
        .prepare(
            "SELECT u.task_id,a.bot_id,u.ordinal,u.action,u.use_id,h.methods,c.assignment_id IS NULL
         FROM method_use u JOIN assignment a USING(owner_id,space_id,assignment_id,task_id,run_id)
         JOIN assignment_complete_order h USING(owner_id,space_id,assignment_id,task_id,run_id)
         JOIN visible_sessions v USING(owner_id,space_id,session_id)
         LEFT JOIN assignment_method_current c USING(owner_id,space_id,assignment_id,task_id,run_id)
         WHERE u.owner_id=? AND u.space_id=? AND a.bot_id=?3 AND v.archived=0
           AND h.method_digest=ctsk9_sha256(h.methods)
         ORDER BY u.rowid DESC LIMIT 64",
        )
        .map_err(db_error)?;
    let mut rows = q.query(params![o, s, recipient]).map_err(db_error)?;
    while let Some(r) = rows.next().map_err(db_error)? {
        let field = |i| r.get::<_, String>(i).map_err(db_error);
        let task = field(0)?;
        let order = record::parse(&field(5)?)?;
        let specs = order
            .as_array()
            .filter(|a| !a.is_empty() && a.len() <= 8)
            .ok_or(DENIED)?;
        let ordinal = r.get::<_, usize>(2).map_err(db_error)?;
        let mut selected = None;
        let mut retired = r.get::<_, bool>(6).map_err(db_error)?;
        for (i, spec) in specs.iter().enumerate() {
            let key = Key::from_spec(spec)?;
            // Use the full identity, including the typed version. Equal
            // content alone does not imply equal recipient grants.
            let identity = (
                key.kind.clone(),
                key.id.clone(),
                key.version.to_string(),
                key.digest.clone(),
            );
            let m = match checked.entry(identity) {
                Entry::Occupied(e) => e.into_mut(),
                Entry::Vacant(e) => {
                    let view = match methods.iter().find(|m| {
                        m["kind"] == key.kind
                            && m["digest"] == key.digest
                            && m["id"] == key.id
                            && m["version"] == key.version
                    }) {
                        Some(v) => v.clone(),
                        None => match key.card(db, o, s, recipient) {
                            Ok(v) => v,
                            Err(UNAVAILABLE) => return Err(UNAVAILABLE),
                            _ => Value::Null,
                        },
                    };
                    e.insert(json!({"granted":view["granted"],"retired":view["retired"],
                        "name":view["name"],"id":view["id"],"version":view["version"]}))
                }
            };
            if m["granted"] != true || m["id"] != key.id || m["version"] != key.version {
                selected = None;
                break;
            }
            // Losing one proof retires every use in the same ordered set.
            retired |= m["retired"] == true;
            if i + 1 == ordinal {
                selected = Some(
                    json!({"name":m["name"],"version":m["version"],"digest":key.digest,
                  "task":task,"bot_id":field(1)?,"ordinal":ordinal,"action":field(3)?,"use_id":field(4)?}),
                );
            }
        }
        if let Some(mut row) = selected {
            if projections::readable(db, o, s, &task).is_ok()
                && outcomes::readable(db, o, s, &task).is_ok()
            {
                if retired {
                    row["retired"] = json!(true);
                }
                history.push(row);
            }
        }
    }
    history.reverse();
    Ok(history)
}
