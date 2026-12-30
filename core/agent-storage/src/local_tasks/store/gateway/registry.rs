use super::*;
use std::collections::BTreeMap;
pub(super) fn revision(db: &Connection, s: &str) -> Result<i64> {
    db.query_row(
        "SELECT coalesce(max(revision),0) FROM decisions WHERE scope=?",
        [s],
        |r| r.get(0),
    )
    .map_err(db_error)
}
pub(super) fn state(db: &Connection, s: &str) -> Result<Value> {
    let discover = db
        .query_row("SELECT discover FROM directory WHERE scope=?", [s], |r| {
            r.get::<_, bool>(0)
        })
        .optional()
        .map_err(db_error)?
        .unwrap_or(true);
    let roots=values(db,"SELECT json_object('source',source,'path',path,'identity',identity,'label',label) FROM roots WHERE scope=? ORDER BY source",[s])?;
    Ok(json!({"roots":roots,"discover":discover,"revision":revision(db,s)?}))
}
pub(super) fn count(db: &Connection, s: &str) -> Result<i64> {
    db.query_row(
        "SELECT count(*) FROM grants WHERE scope=? AND stale=0",
        [s],
        |r| r.get(0),
    )
    .map_err(db_error)
}
pub(super) fn grants(db: &Connection, s: &str) -> Result<Vec<Value>> {
    values(db,"SELECT json_object('slot',slot,'key',key,'kind',kind,'source',source,'parent',parent,'digest',digest,'access',access,'revision',revision,'stale',stale)
        FROM grants WHERE scope=? ORDER BY key",[s])
}
pub(super) struct Change {
    pub epoch: i64,
    pub op: String,
    pub action: String,
    pub prior: Option<String>,
    pub reference: Option<String>,
    v: Value,
    at: i64,
    remove: Vec<Value>,
    suspend: Vec<Value>,
    versions: Vec<(String, String)>,
}
fn audit(
    db: &Connection,
    s: &str,
    at: i64,
    action: &str,
    kind: &str,
    key: &str,
    seal: &str,
) -> Result<i64> {
    let rev = revision(db, s)? + 1;
    db.execute(
        "INSERT INTO decisions VALUES(?,?,?,?,?,?,?)",
        params![s, rev, at, action, kind, key, seal],
    )
    .map_err(db_error)?;
    Ok(rev)
}
impl Change {
    pub fn tightens(&self) -> bool {
        !self.suspend.is_empty()
    }
    pub fn write(&self, db: &Connection, s: &str) -> Result<()> {
        let v = &self.v;
        ensure(revision(db, s)? == number(v, "revision")?)?;
        let at = self.at;
        for g in &self.remove {
            let k = field(g, "key")?;
            ensure(
                db.execute(
                    "DELETE FROM grants WHERE scope=? AND key=? AND revision=?",
                    params![s, k, number(g, "revision")?],
                )
                .map_err(db_error)?
                    == 1,
            )?;
            audit(
                db,
                s,
                at,
                "项目停用",
                field(g, "kind")?,
                k,
                field(g, "digest")?,
            )?;
        }
        for g in &self.suspend {
            let k = field(g, "key")?;
            ensure(
                db.execute(
                    "UPDATE grants SET stale=1 WHERE scope=? AND key=? AND revision=? AND stale=0",
                    params![s, k, number(g, "revision")?],
                )
                .map_err(db_error)?
                    == 1,
            )?;
            audit(
                db,
                s,
                at,
                "来源待复核",
                field(g, "kind")?,
                k,
                field(g, "digest")?,
            )?;
        }
        for (key, value) in &self.versions {
            db.execute("INSERT INTO versions VALUES(?,?,?)", [s, key, value])
                .map_err(db_error)?;
        }
        let reason = match field(v, "action")? {
            "inspect" => "核对版本",
            "bind" => {
                db.execute(
                    "INSERT INTO roots VALUES(?,?,?,?,?)",
                    [
                        s,
                        field(v, "source")?,
                        field(v, "path")?,
                        field(v, "identity")?,
                        field(v, "label")?,
                    ],
                )
                .map_err(db_error)?;
                "授权发现"
            }
            "remove" => {
                ensure(
                    db.execute(
                        "DELETE FROM roots WHERE scope=? AND source=?",
                        [s, field(v, "source")?],
                    )
                    .map_err(db_error)?
                        == 1,
                )?;
                "撤销发现"
            }
            "switch" => {
                let on = v["on"].as_bool().ok_or(INVALID)?;
                db.execute(
                    "INSERT OR REPLACE INTO directory VALUES(?,?)",
                    params![s, on],
                )
                .map_err(db_error)?;
                if on {
                    "恢复发现"
                } else {
                    "关闭发现"
                }
            }
            "enable" => {
                let r: Value = serde_json::from_str(self.reference.as_ref().ok_or(INVALID)?)
                    .map_err(|_| INVALID)?;
                let access = field(&r, "access")?;
                let key = field(&r, "key")?;
                let pack = field(&r, "digest")?;
                if access == "read" {
                    let body = field(&v["item"], "body")?;
                    db.execute(
                        "INSERT OR IGNORE INTO snapshots VALUES(?,?,?,?)",
                        [s, key, body, field(&r, "seal")?],
                    )
                    .map_err(db_error)?;
                    ensure(snapshot_text(db, s, &r)? == body)?;
                }
                let rev = audit(
                    db,
                    s,
                    at,
                    if access == "read" {
                        "允许本机阅读"
                    } else {
                        "仅登记版本"
                    },
                    field(&r, "kind")?,
                    key,
                    pack,
                )?;
                ensure(rev == number(&r, "revision")?)?;
                db.execute(
                    "INSERT INTO grants VALUES(?,?,?,?,?,?,?,?,?,0)",
                    params![
                        s,
                        field(&r, "slot")?,
                        key,
                        field(&r, "source")?,
                        field(&r, "kind")?,
                        r["parent"].as_str(),
                        pack,
                        access,
                        rev
                    ],
                )
                .map_err(db_error)?;
                "核对授权"
            }
            "disable" => "撤销授权",
            _ => return Err(INVALID),
        };
        // Includes the typed intent in the sealed state. The signed DDL binds
        // the previous and resulting state digests to the same operation.
        audit(db, s, at, reason, "directory", &self.op, &digest(v))?;
        Ok(())
    }
}

fn snapshot_text(db: &Connection, s: &str, r: &Value) -> Result<String> {
    let body: String = db
        .query_row(
            "SELECT body FROM snapshots WHERE scope=? AND key=? AND seal=?",
            [s, field(r, "key")?, field(r, "seal")?],
            |row| row.get(0),
        )
        .map_err(|_| STALE)?;
    ensure(r["seal"] == digest(&(field(r, "digest")?, &body)))?;
    Ok(body)
}
fn registered(db: &Connection, s: &str, key: &str) -> Result<Option<String>> {
    db.query_row(
        "SELECT digest FROM versions WHERE scope=? AND key=?",
        [s, key],
        |r| r.get(0),
    )
    .optional()
    .map_err(db_error)
}
fn validate(item: &Value, body: bool) -> Result<()> {
    let mut fields = vec![
        "source", "key", "slot", "digest", "kind", "slug", "version", "parent",
    ];
    if body {
        fields.push("body");
        ensure(field(item, "body")?.len() <= 65536)?;
    }
    exact(item, &fields)?;
    for key in ["key", "slot", "digest"] {
        ensure(hex(field(item, key)?, 64))?;
    }
    let source = field(item, "source")?;
    ensure(hex(source, 64) || valid_id(source))?;
    ensure(item["parent"].is_null() || hex(field(item, "parent")?, 64))?;
    ensure(
        matches!(field(item, "kind")?, "plugins" | "skills" | "tools")
            && field(item, "slug")?.len() <= 80
            && field(item, "version")?.len() <= 64,
    )?;
    ensure(item["key"] == digest(&(source, &item["slot"], &item["parent"], &item["version"])))
}
#[derive(Default)]
struct Scan {
    seen: BTreeMap<String, String>,
    add: Vec<(String, String)>,
    conflicts: BTreeSet<String>,
}
fn scan(db: &Connection, s: &str, v: &Value) -> Result<Scan> {
    exact(v, &["action", "revision", "operation", "items"])?;
    let mut scan = Scan::default();
    let items = v["items"]
        .as_array()
        .filter(|a| a.len() <= 4096)
        .ok_or(INVALID)?;
    for item in items {
        validate(item, false)?;
        let k = field(item, "key")?;
        let pack = field(item, "digest")?;
        if scan
            .seen
            .insert(k.to_owned(), pack.to_owned())
            .is_some_and(|old| old != pack)
        {
            scan.conflicts.insert(k.to_owned());
        }
    }
    for (k, d) in &scan.seen {
        if scan.conflicts.contains(k) {
            continue;
        }
        match registered(db, s, k)? {
            None => scan.add.push((k.clone(), d.clone())),
            Some(old) if &old != d => {
                scan.conflicts.insert(k.clone());
            }
            _ => {}
        }
    }
    Ok(scan)
}
impl Gateway<'_> {
    pub(super) fn live(&self, key: &str) -> Result<Value> {
        let rows = values(
            self.tasks,
            "SELECT ref_json FROM directory_live WHERE owner_id=? AND space_id=? AND grant_key=?",
            [self.owner, self.space, key],
        )?;
        ensure(rows.len() == 1)?;
        rows.into_iter().next().ok_or(STALE)
    }
    pub(super) fn attest(&self, db: &Connection, r: &Value) -> Result<String> {
        let (enabled, generation) = transition::gate(self.tasks, self.owner, self.space)?;
        ensure(enabled && r["generation"] == generation)?;
        let key = field(r, "key")?;
        let s = self.scope.as_str();
        let (root, body) = self.resolve(db, r)?;
        let pack = field(r, "digest")?;
        ensure(
            r["root"] == root
                && r["seal"] == digest(&(pack, &body))
                && registered(db, s, key)?.as_deref() == Some(pack),
        )?;
        ensure(state(db, s)?["discover"] == true)?;
        ensure(grants(db, s)?.iter().any(|g| {
            g["stale"] == 0
                && [
                    "key", "slot", "source", "parent", "kind", "revision", "access", "digest",
                ]
                .iter()
                .all(|k| g[k] == r[k])
        }))?;
        if let Some(parent) = r["parent"].as_str() {
            let p = self.live(parent)?;
            ensure(
                p["kind"] == "plugins"
                    && p["parent"].is_null()
                    && p["access"] == "read"
                    && p["epoch"] == r["parent_epoch"]
                    && p["revision"] == r["parent_revision"]
                    && p["version"] == r["parent_version"],
            )?;
            self.attest(db, &p)?;
        }
        if r["access"] == "read" {
            ensure(snapshot_text(db, s, r)? == body)?;
        }
        Ok(body)
    }
    pub(super) fn snapshot(&self, db: &Connection, key: &str) -> Result<(Value, String)> {
        transition::enabled(self.tasks, self.owner, self.space)?;
        let r = self.live(key)?;
        ensure(r["access"] == "read")?;
        let body = self.attest(db, &r)?;
        Ok((r, body))
    }
    pub(super) fn inspection(&self, db: &Connection, v: &Value) -> Result<Value> {
        let s = self.scope.as_str();
        let mut ver = scan(db, s, v)?;
        // Candidates not reproduced by the daemon remain unavailable until
        // a new scan, without poisoning the permanent version registry.
        ver.conflicts
            .extend(ver.add.into_iter().map(|(key, _)| key));
        let log=values(db,"SELECT json_object('revision',revision,'at',at,'action',action,'kind',kind,'digest',digest) FROM decisions
            WHERE scope=? ORDER BY revision DESC LIMIT 30",[s])?;
        let drafts=values(db,"SELECT json_object('id',id,'kind',kind,'slug',slug,'version',version) FROM package_drafts WHERE scope=? ORDER BY rowid DESC",[s])?;
        Ok(
            json!({"revision":revision(db,s)?,"grants":grants(db,s)?,"conflicts":ver.conflicts,"log":log,"drafts":drafts}),
        )
    }
}

impl Gateway<'_> {
    pub(super) fn prepare(
        &self,
        db: &Connection,
        v: &Value,
        state: &Value,
        now: i64,
    ) -> Result<Option<Change>> {
        let s = self.scope.as_str();
        let epoch = self.epoch()?;
        let rows = grants(db, s)?;
        let op = field(v, "operation")?.to_owned();
        let marker = digest(&("directory-metadata", &op));
        ensure(
            !rows
                .iter()
                .any(|g| g["key"] == marker || g["parent"] == marker),
        )?;
        // A metadata-only order advances the same chain, with an empty cut.
        let mut change = Change {
            epoch,
            op,
            action: "suspend".into(),
            prior: Some(marker),
            reference: None,
            v: v.clone(),
            at: now,
            remove: vec![],
            suspend: vec![],
            versions: vec![],
        };
        let discover = state["discover"] == true;
        let closure = |key: &str| {
            rows.iter()
                .filter(|g| g["key"] == key || g["parent"] == key)
                .cloned()
                .collect::<Vec<_>>()
        };
        match field(v, "action")? {
            "bind" => {
                exact(
                    v,
                    &[
                        "action",
                        "revision",
                        "operation",
                        "source",
                        "path",
                        "identity",
                        "label",
                    ],
                )?;
                ensure(
                    discover
                        && state["roots"].as_array().ok_or(STALE)?.len() < 8
                        && hex(field(v, "source")?, 64)
                        && hex(field(v, "identity")?, 64)
                        && field(v, "label")?.len() <= 384,
                )?;
                source::probe(self.tasks, field(v, "path")?, field(v, "identity")?)?;
            }
            "remove" => {
                exact(v, &["action", "revision", "operation", "source"])?;
                let source = field(v, "source")?;
                ensure(valid_id(source) || hex(source, 64))?;
                change.action = "remove".into();
                change.prior = Some(if valid_id(source) {
                    digest(&("legacy", source))
                } else {
                    source.into()
                });
                change.remove = rows
                    .iter()
                    .filter(|g| g["source"] == source)
                    .cloned()
                    .collect();
            }
            "switch" => {
                exact(v, &["action", "revision", "operation", "on"])?;
                let on = v["on"].as_bool().ok_or(INVALID)?;
                ensure(on != discover)?;
                if !on {
                    change.action = "off".into();
                    change.prior = None;
                    change.suspend = rows.into_iter().filter(|g| g["stale"] == 0).collect();
                }
            }
            "disable" => {
                exact(v, &["action", "revision", "operation", "key"])?;
                let k = field(v, "key")?;
                ensure(hex(k, 64) && rows.iter().any(|g| g["key"] == k))?;
                change.action = "disable".into();
                change.prior = Some(k.into());
                change.remove = closure(k);
            }
            "inspect" => {
                let scan = scan(db, s, v)?;
                change.versions = self.checked_versions(db, v, scan.add)?;
                let mut cuts = BTreeSet::new();
                for g in rows.iter().filter(|g| g["stale"] == 0) {
                    let key = field(g, "key")?;
                    let lost = !discover
                        || scan.conflicts.contains(key)
                        || scan.seen.get(key).map(String::as_str) != g["digest"].as_str()
                        || self.live(key).and_then(|r| self.attest(db, &r)).is_err();
                    if lost {
                        cuts.insert(key.to_owned());
                    }
                }

                if let Some(key) = rows
                    .iter()
                    .find(|g| {
                        g["parent"].is_null() && g["key"].as_str().is_some_and(|k| cuts.contains(k))
                    })
                    .and_then(|g| g["key"].as_str())
                    .or_else(|| cuts.first().map(String::as_str))
                {
                    change.prior = Some(key.to_owned());
                    change.suspend = closure(key)
                        .into_iter()
                        .filter(|g| g["stale"] == 0)
                        .collect();
                }
                if change.versions.is_empty() && change.suspend.is_empty() {
                    return Ok(None);
                }
            }
            "enable" => {
                exact(v, &["action", "revision", "operation", "item", "access"])?;
                let item = &v["item"];
                validate(item, true)?;
                let access = field(v, "access")?;
                let key = field(item, "key")?;
                let pack = field(item, "digest")?;
                ensure(
                    discover
                        && matches!(access, "index" | "read")
                        && hex(field(item, "source")?, 64)
                        && registered(db, s, key)?.as_deref() == Some(pack),
                )?;
                let (root, body) = self.resolve(db, item)?;
                ensure(body == item["body"])?;
                let parent = if let Some(p) = item["parent"].as_str() {
                    let pre = self.snapshot(db, p)?.0;
                    ensure(
                        pre["source"] == item["source"]
                            && pre["root"] == root
                            && pre["kind"] == "plugins",
                    )?;
                    pre
                } else {
                    Value::Null
                };
                let old = rows.iter().find(|g| g["slot"] == item["slot"]);
                if let Some(g) = old {
                    change.remove = closure(field(g, "key")?);
                }
                change.action = "enable".into();
                change.prior=self.tasks.query_row("SELECT grant_key FROM directory_owned WHERE owner_id=? AND space_id=? AND slot=?",
                    [self.owner,self.space,field(item,"slot")?],|r|r.get(0)).optional().map_err(db_error)?;
                if let Some(prior) = &change.prior {
                    ensure(old.is_some_and(|g| g["key"] == *prior))?;
                }
                let revision = number(state, "revision")? + change.remove.len() as i64 + 1;
                let reference = json!({
                    "scope":s,"instance":self.instance,"epoch":epoch,"purpose":"local_method","kind":item["kind"],"access":access,
                    "source":item["source"],"root":root,"slot":item["slot"],"key":key,"version":item["version"],"digest":pack,
                    "seal":digest(&(pack,body)),"revision":revision,
                    "discovery":parent["discovery"].as_i64().unwrap_or(epoch),
                    "generation":transition::gate(self.tasks,self.owner,self.space)?.1,
                    "root_revision":parent["root_revision"].as_i64().unwrap_or(epoch),
                    "parent":item["parent"],"parent_version":parent["version"],"parent_epoch":parent["epoch"],"parent_revision":parent["revision"]
                });
                change.reference = Some(reference.to_string());
            }
            _ => return Err(INVALID),
        }
        Ok(Some(change))
    }
}
