//! Read and tighten past permissions without opening any package. A lost
//! source, a stopped project or a retired member must never prevent removal.
use super::*;

impl Key {
    fn short_name(&self) -> Result<String> {
        if !hex(&self.digest, 64)
            || !match self.kind.as_str() {
                "directory" => hex(&self.id, 64) && self.version.is_string(),
                "skill" => valid_id(&self.id) && self.version.as_i64().is_some_and(|n| n > 0),
                _ => false,
            }
        {
            return Err(DENIED);
        }
        Ok(format!("#{}", &self.digest[..12]))
    }

    pub(super) fn restriction(
        &self,
        db: &Connection,
        o: &str,
        s: &str,
        recipient: Option<&str>,
        usage: &str,
    ) -> Result<Value> {
        let title = self.short_name()?;
        let bot = recipient.unwrap_or_default();
        let (scope, prior, granted, disabled) = self.permissions(db, o, s, bot)?;
        let allowed = match (usage, recipient) {
            ("remove", Some(_)) => granted,
            ("disable", None) => scope == "shared",
            _ => false,
        };
        if disabled || !allowed {
            return Err(DENIED);
        }
        let profile = recipient
            .map(|id| queries::profile(db, o, id))
            .transpose()?;
        Ok(
            json!({"target":self.target(o,s,bot,usage),"title":title,"method":self,
             "prior_scope":scope,"prior_recipient":prior,"recipient":profile,
             "usage":usage,"content_digest":self.digest}),
        )
    }
}

pub(in crate::local_tasks::store::bots) fn authorizations(
    db: &Connection,
    o: &str,
    s: &str,
    page: u32,
) -> Result<Value> {
    // Only the digest of a member's individual approval is retained. Match
    // the serialized Key::target tuple, never infer recipients from a shared
    // ceiling or from the set of members using the package today. A shared
    // ceiling also has a project-wide disable handle (empty recipient).
    let mut stmt = db.prepare(
        "WITH members(id,label) AS (
            SELECT '', '' UNION ALL SELECT bot_id,label FROM bot_profile WHERE owner_id=?1)
         SELECT m.kind,m.object_id,m.method_version,m.digest,m.bot_id IS NULL,b.id,b.label
         FROM method_scope m JOIN members b ON m.bot_id IS NULL OR m.bot_id=b.id
         WHERE m.owner_id=?1 AND m.space_id=?2
          AND NOT EXISTS(SELECT 1 FROM method_disable x WHERE x.owner_id=?1 AND x.space_id=?2
             AND x.kind=m.kind AND x.object_id=m.object_id AND x.method_version=m.method_version
             AND x.digest=m.digest AND x.recipient IN ('',b.id))
          AND (b.id='' OR EXISTS(SELECT 1 FROM learning_decision d
             WHERE d.owner_id=?1 AND d.space_id=?2 AND d.domain='project' AND d.revision=1
             AND d.action='learning.propose' AND d.kind='method'
             AND json_extract(d.draft_json,'$.conditions')=iif(m.bot_id IS NULL,'shared','private')
             AND d.target=ctsk9_sha256(json_array('method.decision.v1',?1,?2,
                 json_object('kind',m.kind,'id',m.object_id,'version',m.method_version,'digest',m.digest),
                 b.id,iif(m.bot_id IS NULL,'shared','private')))))
         ORDER BY m.kind,m.object_id,m.method_version,m.digest,b.id LIMIT 65 OFFSET ?3"
    ).map_err(db_error)?;
    let rows = stmt
        .query_map(params![o, s, page], |r| {
            let kind: String = r.get(0)?;
            let version = if kind == "skill" {
                json!(r.get::<_, i64>(2)?)
            } else {
                json!(r.get::<_, String>(2)?)
            };
            let key = Key {
                kind,
                id: r.get(1)?,
                version,
                digest: r.get(3)?,
            };
            Ok((
                key,
                r.get::<_, bool>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
            ))
        })
        .map_err(db_error)?;
    let mut items = Vec::new();
    for row in rows {
        let (key, shared, id, label) = row.map_err(db_error)?;
        if items.len() == 64 {
            return Ok(json!({"items":items,"next":page+64}));
        }
        let mut item = json!({"method":key,"name":key.short_name()?,
            "usage":if shared {"shared"} else {"private"}});
        if !id.is_empty() {
            item["recipient"] = json!(id);
            item["label"] = json!(label);
        }
        items.push(item);
    }
    Ok(json!({"items":items}))
}
