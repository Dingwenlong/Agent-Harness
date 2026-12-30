//! Rebuild the exact directory resource from the lock owner's fresh scan.
//! Discovery metadata is a lookup hint only. Paths are either registered
//! roots or the host's fixed profile, never a field of a method reference.
use super::*;

fn read(tasks: &Connection, q: Value) -> Result<Option<Value>> {
    let raw: Option<String> = tasks
        .query_row("SELECT directory_source(?)", [q.to_string()], |r| r.get(0))
        .map_err(|_| DENIED)?;
    raw.map(|s| serde_json::from_str(&s).map_err(|_| DENIED))
        .transpose()
}
pub(super) fn probe(tasks: &Connection, path: &str, identity: &str) -> Result<()> {
    let v = read(tasks, json!({"mode":"probe","path":path}))?.ok_or(DENIED)?;
    ensure(hex(identity, 64) && v["identity"] == identity)
}

fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}
fn text(s: &str) -> Result<&str> {
    let value = trim(s);
    ensure(
        !value.is_empty()
            && s.len() <= 65536
            && !s
                .chars()
                .any(|c| matches!(c,'\0'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')),
    )?;
    Ok(value)
}
fn token(s: &str, max: usize) -> Result<&str> {
    ensure(
        s.len() <= max
            && s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b)),
    )?;
    Ok(s)
}
fn slug(s: &str) -> Result<String> {
    ensure(!s.contains(".."))?;
    Ok(token(s, 80)?.to_ascii_lowercase())
}
fn front(body: &str, field: &str) -> Result<Option<String>> {
    if !body.starts_with("---\n") {
        return Ok(None);
    }
    let (head, rest) = body[4..].split_once("\n---").ok_or(STALE)?;
    ensure(head.encode_utf16().count() <= 8192 && !trim(rest).is_empty())?;
    let mut hit = None;
    for value in head.lines().filter_map(|line| line.strip_prefix(field)) {
        ensure(hit.is_none())?;
        let mut s = value.trim_start();
        for c in ['\'', '"'] {
            if let Some(stripped) = s.strip_prefix(c).and_then(|v| v.strip_suffix(c)) {
                s = stripped;
                break;
            }
        }
        hit = Some(s.to_owned())
    }
    Ok(hit)
}

pub(super) fn title(body: &str) -> String {
    front(body, "name:")
        .ok()
        .flatten()
        .or_else(|| {
            body.lines()
                .find_map(|line| line.strip_prefix("# ").map(str::to_string))
        })
        .filter(|s| !s.is_empty() && s.chars().count() <= 96 && !s.chars().any(char::is_control))
        .unwrap_or_else(|| "SKILL.md".into())
}

fn resource(
    source: &str,
    pack: &str,
    kind: &str,
    id: &str,
    version: &str,
    body: &str,
    parent: Option<&Value>,
) -> Result<Value> {
    let id = slug(id)?;
    let version = token(version, 64)?;
    let parent_slot = parent.map(|p| &p["slot"]);
    let parent_key = parent.map(|p| &p["key"]);
    let slot = digest(&(kind, parent_slot, &id));
    let key = digest(&(source, &slot, parent_key, version));
    Ok(
        json!({"source":source,"digest":pack,"kind":kind,"slug":id,"slot":slot,"key":key,"version":version,"body":text(body)?,"parent":parent_key}),
    )
}

fn from_file(
    source: &str,
    pack: &str,
    kind: &str,
    folder: &str,
    raw: &str,
    parent: Option<&Value>,
) -> Result<Value> {
    let folder = slug(folder)?;
    let inherited = parent.and_then(|p| p["version"].as_str());
    if kind == "skills" {
        let body = text(raw)?.replace("\r\n", "\n");
        let release = front(&body, "version:")?;
        let release = release.as_deref().or(inherited).unwrap_or(&pack[..12]);
        return resource(source, pack, kind, &folder, release, &body, parent);
    }
    ensure(matches!(kind, "plugins" | "tools"))?;
    let data: Value = serde_json::from_str(text(raw)?).map_err(|_| STALE)?;
    let name = data["name"].as_str();
    let id = slug(
        data["id"]
            .as_str()
            .or_else(|| name.filter(|_| kind == "plugins"))
            .unwrap_or(&folder),
    )?;
    ensure(parent.is_none() || id == folder)?;
    ensure(kind != "plugins" || !matches!(id.as_str(), "asset-inspector" | "poster"))?;
    let release = data["version"].as_str().or(inherited).ok_or(STALE)?;
    let body = data["description"].as_str().or(name).unwrap_or(&id);
    resource(source, pack, kind, &id, release, body, parent)
}

fn package(source: &str, row: &Value) -> Result<Vec<Value>> {
    let pack = field(row, "hash")?;
    ensure(hex(pack, 64))?;
    let kind = field(row, "kind")?;
    let name = match kind {
        "plugins" => "plugin.json",
        "skills" => "SKILL.md",
        "tools" => "tool.json",
        _ => return Err(STALE),
    };
    let raw = field(&row["entries"], name)?;
    let parent = from_file(source, pack, kind, field(row, "folder")?, raw, None)?;
    if kind != "plugins" {
        return Ok(vec![parent]);
    }
    let manifest: Value = serde_json::from_str(text(raw)?).map_err(|_| STALE)?;
    let nested = &manifest["contributes"];
    ensure(nested.is_null() || nested.is_object())?;
    let mut out = vec![parent];
    let mut paths = BTreeSet::new();
    for (child, file) in [("skills", "SKILL.md"), ("tools", "tool.json")] {
        ensure(nested.get(child).is_none() || manifest.get(child).is_none())?;
        let Some(list) = nested.get(child).or_else(|| manifest.get(child)) else {
            continue;
        };
        for spec in list.as_array().filter(|a| a.len() <= 24).ok_or(STALE)? {
            let relative = spec
                .as_str()
                .or_else(|| spec["path"].as_str())
                .ok_or(STALE)?;
            let mut parts = relative.split('/');
            ensure(parts.next() == Some(child))?;
            let folder = parts.next().ok_or(STALE)?;
            ensure(parts.next().unwrap_or(file) == file && parts.next().is_none())?;
            let id = slug(folder)?;
            if let Some(claim) = spec.get("id") {
                ensure(slug(claim.as_str().ok_or(STALE)?)? == id)?;
            }
            let key = format!("{child}/{folder}/{file}");
            ensure(paths.insert(key.to_ascii_lowercase()))?;
            let r = from_file(
                source,
                pack,
                child,
                folder,
                field(&row["entries"], &key)?,
                Some(&out[0]),
            )?;
            out.push(r);
        }
    }
    Ok(out)
}

fn portable(source: &str, library: &str, row: &Value) -> Result<Vec<Value>> {
    let origin = field(row, "origin")?;
    ensure(digest(&("portable", library, origin)) == source)?;
    let pack = field(row, "digest")?;
    ensure(hex(pack, 64))?;
    let id = slug(field(row, "slug")?)?;
    let release = field(row, "version")?;
    let files = row["files"].as_array().ok_or(STALE)?;
    ensure(files.iter().all(|f| f["kind"] == "skill"))?;
    if origin == "skill" {
        ensure(files.len() == 1)?;
        return Ok(vec![resource(
            source,
            pack,
            "skills",
            &id,
            release,
            field(&files[0], "body")?,
            None,
        )?]);
    }
    let body = format!("{id} · {} 份技能说明", files.len());
    let mut out = vec![resource(
        source, pack, "plugins", &id, release, &body, None,
    )?];
    let mut seen = BTreeSet::new();
    for f in files {
        let folder = field(f, "path")?.rsplit('/').nth(1).unwrap_or(&id);
        let id = slug(folder)?;
        ensure(seen.insert(id.clone()))?;
        let body = text(field(f, "body")?)?.replace("\r\n", "\n");
        out.push(resource(
            source,
            pack,
            "skills",
            &id,
            release,
            &body,
            Some(&out[0]),
        )?);
    }
    Ok(out)
}

fn matching<'a>(rows: impl Iterator<Item = &'a Value>, item: &Value) -> Result<String> {
    let mut found = None;
    for row in rows.filter(|r| r["key"] == item["key"]) {
        ensure(
            [
                "source", "slot", "key", "kind", "version", "digest", "parent",
            ]
            .iter()
            .all(|k| row[k] == item[k]),
        )?;
        for key in ["body", "slug"] {
            if let Some(claim) = item.get(key) {
                ensure(claim == &row[key])?;
            }
        }
        let body = field(row, "body")?;
        if let Some(earlier) = &found {
            ensure(body == earlier)?;
        }
        found = Some(body.to_owned());
    }
    found.ok_or(STALE)
}

#[cfg(test)]
fn match_row(rows: impl Iterator<Item = Result<Vec<Value>>>, item: &Value) -> Result<String> {
    let records = rows.flatten().flatten().collect::<Vec<_>>();
    matching(records.iter(), item)
}

impl Gateway<'_> {
    // A method snapshot can contain many skills under the same root. Keep
    // one scan per physical query for this snapshot only. Mutating gateway
    // commands must always rescan at the independent readback.
    fn scan_once(&self, query: Value) -> Result<Option<Value>> {
        if self.permit.is_some() || !self.cache_sources {
            return read(self.tasks, query);
        }
        let key = query.to_string();
        if let Some(hit) = self.scans.borrow().get(&key) {
            return Ok(hit.clone());
        }
        let result = read(self.tasks, query)?;
        self.scans.borrow_mut().insert(key, result.clone());
        Ok(result)
    }
    pub(super) fn resolve(&self, dir: &Connection, item: &Value) -> Result<(String, String)> {
        let (root, records) = self.records(dir, field(item, "source")?)?;
        Ok((root, matching(records.iter(), item)?))
    }

    // Discovery never gets to pin an unverified first digest. Re-scan at
    // most once per source and never cache these bytes beyond this intent.
    pub(super) fn checked_versions(
        &self,
        dir: &Connection,
        v: &Value,
        mut additions: Vec<(String, String)>,
    ) -> Result<Vec<(String, String)>> {
        use std::collections::BTreeMap;
        if additions.is_empty() {
            return Ok(additions);
        }
        let wanted = additions
            .iter()
            .map(|(k, _)| k.as_str())
            .collect::<BTreeSet<_>>();
        let mut groups = BTreeMap::<&str, Vec<&Value>>::new();
        for item in v["items"].as_array().ok_or(INVALID)? {
            if wanted.contains(field(item, "key")?) {
                groups.entry(field(item, "source")?).or_default().push(item);
            }
        }
        // Eight project roots, home, and at most one group per Bundle origin
        // (codex, legacy, dsh, skill, native).
        ensure(groups.len() <= 8 + 1 + 5)?;
        let mut checked = BTreeSet::new();
        for (source, items) in groups {
            let Ok((_, records)) = self.records(dir, source) else {
                continue;
            };
            let mut candidates = BTreeMap::<&str, Vec<&Value>>::new();
            for row in &records {
                candidates.entry(field(row, "key")?).or_default().push(row);
            }
            for item in items {
                let key = field(item, "key")?;
                if let Some(rows) = candidates.get(key) {
                    if matching(rows.iter().copied(), item).is_ok() {
                        checked.insert(key);
                    }
                }
            }
        }
        additions.retain(|(k, _)| checked.contains(k.as_str()));
        Ok(additions)
    }
    fn records(&self, dir: &Connection, source: &str) -> Result<(String, Vec<Value>)> {
        ensure(hex(source, 64))?;
        let project: Option<(String, String)> = dir
            .query_row(
                "SELECT path,identity FROM roots WHERE scope=? AND source=?",
                [&self.scope, source],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_error)?;
        let (data, root) = if let Some((path, identity)) = project {
            let reply = self
                .scan_once(json!({"mode":"project","path":path,"identity":identity}))?
                .ok_or(DENIED)?;
            ensure(reply["identity"] == identity)?;
            (reply, identity)
        } else if let Some(reply) = self.scan_once(json!({"mode":"user","source":source}))? {
            let identity = field(&reply, "identity")?.to_owned();
            ensure(digest(&("personal", &identity)) == source)?;
            (reply, identity)
        } else {
            let reply = self.scan_once(json!({"mode":"portable"}))?.ok_or(DENIED)?;
            let library = field(&reply, "library")?.to_owned();
            ensure(hex(&library, 64))?;
            let rows = reply["rows"].as_array().ok_or(DENIED)?;
            let records = rows
                .iter()
                .filter_map(|row| portable(source, &library, row).ok())
                .flatten()
                .collect();
            return Ok((library, records));
        };
        ensure(hex(&root, 64))?;
        let rows = data["packages"].as_array().ok_or(DENIED)?;
        let records = rows
            .iter()
            .filter_map(|row| package(source, row).ok())
            .flatten()
            .collect();
        Ok((root, records))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_version_or_changed_parent_cannot_reuse_a_method() {
        let source = "1".repeat(64);
        let mut pack = json!({"kind":"plugins","hash":"2".repeat(64),"folder":"sample","entries":{
            "plugin.json":json!({"id":"owner","version":"1.2","contributes":{"skills":["skills/Read"],"tools":["tools/fmt/tool.json"]}}).to_string(),
            "skills/Read/SKILL.md":"---\r\nname: Sample\r\nversion: 2.4\r\n---\r\n# First",
            "tools/fmt/tool.json":json!({"id":"fmt","name":"Format"}).to_string()
        }});
        let rows = package(&source, &pack).unwrap();
        assert_eq!(rows.len(), 3);
        let v = &rows[1];
        let parent_slot = digest(&("plugins", Value::Null, "owner"));
        let parent_key = digest(&(&source, &parent_slot, Value::Null, "1.2"));
        let slot = digest(&("skills", &parent_slot, "read"));
        assert_eq!(v["key"], digest(&(&source, &slot, &parent_key, "2.4")));
        assert_eq!(rows[2]["version"], "1.2");
        let body = match_row([Ok(rows.clone())].into_iter(), v).unwrap();
        assert!(!body.contains('\r'));
        assert_eq!(title(&body), "Sample");
        for key in [
            "kind", "key", "source", "slot", "parent", "body", "version", "digest", "slug",
        ] {
            let mut changed = v.clone();
            changed[key] = json!("other");
            assert!(match_row([Ok(rows.clone())].into_iter(), &changed).is_err());
        }
        let mut other = v.clone();
        other["digest"] = json!("3".repeat(64));
        assert!(match_row([Ok(rows.clone()), Ok(vec![other])].into_iter(), v).is_err());
        pack["entries"]["plugin.json"] =
            json!(json!({"version":"1","skills":["skills/Read","skills/read"]}).to_string());
        assert!(package(&source, &pack).is_err());
    }
    #[test]
    fn portable_authority_needs_the_same_library_and_unique_skill_slugs() {
        let library = digest(&"library");
        let source = digest(&("portable", &library, "legacy"));
        let mut input = json!({"origin":"legacy","version":"2","slug":"package","digest":"a".repeat(64),
            "files":[{"kind":"skill","path":"skills/intro/SKILL.md","body":"# Intro"}]});
        let items = portable(&source, &library, &input).unwrap();
        assert_eq!(items[1]["parent"], items[0]["key"]);
        assert_eq!(title(field(&items[1], "body").unwrap()), "Intro");
        assert!(portable(&source, &digest(&"other"), &input).is_err());
        input["files"]
            .as_array_mut()
            .unwrap()
            .push(json!({"kind":"skill","path":"skills/INTRO/SKILL.md","body":"# Intro"}));
        assert!(portable(&source, &library, &input).is_err());
    }
}
