//! Personal and project knowledge. Only reviewed, current revisions are citable.
use super::*;

pub(super) fn install(tx: &Connection) -> Result<()> {
    tx.execute_batch(include_str!("../../migrations/studio-library-001.sql"))
        .map_err(db)
}

fn key(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn valid_scope(s: &str) -> bool {
    s == "personal"
        || s.len() == 32
            && s.bytes()
                .all(|x| x.is_ascii_hexdigit() && !x.is_ascii_uppercase())
}

fn rows(c: &Connection, scope: &str) -> Result<Vec<Value>> {
    if !valid_scope(scope) {
        return Err(Error::Invalid);
    }
    let mut q = c
        .prepare(&format!(
            "{ATOM} FROM library_status WHERE scope=?1 ORDER BY id DESC"
        ))
        .map_err(db)?;
    let mut records = q.query([scope]).map_err(db)?;
    let mut out = vec![];
    while let Some(row) = records.next().map_err(db)? {
        out.push(atom(row)?);
    }
    Ok(out)
}

const ATOM: &str = "SELECT json_object('id',id,'scope',scope,'name',name,'kind',kind,
        'version',version,'aliases',json(aliases),'body',body,'source',source,
        'quote',quote,'location',location,'state',state,'previous',previous,'fresh',fresh,
        'filename',filename,'series',series,'sourceVersion',source_version,'generator',generator,
        'created',created,'reviewed',reviewed,'sourceHash',source_hash)";

fn atom(row: &rusqlite::Row<'_>) -> Result<Value> {
    let mut item: Value =
        serde_json::from_str(&row.get::<_, String>(0).map_err(db)?).map_err(db)?;
    item["seal"] = json!(digest(&item));
    Ok(item)
}

// Resolve in the read-only Studio identified by the project service. Callers cannot
// substitute prose, a newly approved revision or a grant from a different project.
pub fn citations(c: &Connection, space: &str, seals: &[String]) -> Result<Value> {
    if !valid_scope(space)
        || space == "personal"
        || seals.len() > 5
        || seals.iter().collect::<HashSet<_>>().len() != seals.len()
    {
        return Err(Error::Denied);
    }
    let mut choices = rows(c, space)?;
    choices.extend(rows(c, "personal")?);
    let mut citations = vec![];
    for seal in seals {
        let a = choices
            .iter()
            .find(|v| v["seal"] == seal.as_str() && v["state"] == "active" && v["fresh"] == 1)
            .ok_or(Error::Stale)?;
        citations.push(citation(a, seal));
    }
    Ok(json!(citations))
}

fn citation(a: &Value, seal: &str) -> Value {
    json!({"id":a["id"],"name":a["name"],"body":a["body"],"scope":a["scope"],"version":a["version"],
            "source":a["source"],"filename":a["filename"],"sourceVersion":a["sourceVersion"],"location":a["location"],
            "sourceHash":a["sourceHash"],"quote":a["quote"],"seal":seal})
}

// Only the task store can revalidate an already frozen seal. Neither preview
// nor a new task may pin an inactive revision. Output assets require a live
// chain of approvals, so they are eligible only for the current-version mode.
pub(crate) fn resolve_versions(
    c: &Connection,
    space: &str,
    refs: &[(&str, bool)],
    pinned: Option<&[i64]>,
) -> Result<Vec<Option<Value>>> {
    if !valid_scope(space) || space == "personal" || refs.len() > 5 {
        return Err(Error::Denied);
    }
    let tx = c.unchecked_transaction().map_err(db)?;
    let versions = match pinned {
        Some(ids) => {
            let keys = ids
                .iter()
                .flat_map(|&id| [(space.to_owned(), id), ("personal".to_owned(), id)])
                .collect();
            Versions::pinned(&tx, &keys)?
        }
        None => Versions::query(&tx, "scope IN (?1,'personal')", [space])?,
    };
    versions.resolve(space, refs, pinned)
}

// A page holds one Studio snapshot. Read all requested IDs from that
// transaction, then recheck each attempt against only its own frozen IDs.
#[derive(Default)]
pub(crate) struct Versions(std::collections::HashMap<i64, (Value, bool)>);

impl Versions {
    pub(crate) fn pinned(
        c: &Connection,
        keys: &std::collections::BTreeSet<(String, i64)>,
    ) -> Result<Self> {
        if keys.is_empty() {
            return Ok(Self::default());
        }
        Self::query(
            c,
            "(scope,id) IN (SELECT value->>0,value->>1 FROM json_each(?1))",
            [json!(keys).to_string()],
        )
    }

    fn query(c: &Connection, filter: &str, bindings: impl rusqlite::Params) -> Result<Self> {
        let mut q = c.prepare(&format!("{ATOM},
            EXISTS(SELECT 1 FROM assets a WHERE a.id=k.source AND a.origin IN ('sample','note','import')
                   AND a.hash=k.source_hash AND a.version=k.source_version)
            FROM library_status k WHERE {filter}")).map_err(db)?;
        let mut rows = q.query(bindings).map_err(db)?;
        let mut result = Self::default();
        while let Some(row) = rows.next().map_err(db)? {
            let item = atom(row)?;
            let id = item["id"].as_i64().ok_or(Error::Denied)?;
            result.0.insert(id, (item, row.get(1).map_err(db)?));
        }
        Ok(result)
    }

    pub(crate) fn resolve(
        &self,
        space: &str,
        refs: &[(&str, bool)],
        pinned: Option<&[i64]>,
    ) -> Result<Vec<Option<Value>>> {
        if !valid_scope(space) || space == "personal" || refs.len() > 5 {
            return Err(Error::Denied);
        }
        let mut result = Vec::with_capacity(refs.len());
        for &(seal, fixed) in refs {
            let find = |(a, pinnable): &(Value, bool)| {
                if (a["scope"] != space && a["scope"] != "personal") || fixed && !pinnable {
                    return None;
                }
                let matches = if pinned.is_some() && fixed {
                    if !matches!(a["state"].as_str(), Some("active" | "superseded"))
                        || !a["reviewed"].is_i64()
                    {
                        return None;
                    }
                    // Currency alone may change. The original review, body,
                    // scope and source hash remain bound by the approved seal.
                    let mut original = a.clone();
                    original.as_object_mut()?.remove("seal");
                    original["state"] = json!("active");
                    original["fresh"] = json!(1);
                    digest(&original) == seal
                } else {
                    a["state"] == "active" && a["fresh"] == 1 && a["seal"] == seal
                };
                matches.then(|| citation(a, seal))
            };
            result.push(match pinned {
                Some(ids) => ids.iter().filter_map(|id| self.0.get(id)).find_map(find),
                None => self.0.values().find_map(find),
            });
        }
        Ok(result)
    }
}

fn source_text(c: &Connection, id: i64) -> Result<String> {
    c.query_row(
        "SELECT replace(body,char(13)||char(10),char(10)) FROM library_sources
        WHERE id=? AND body IS NOT NULL AND eligible",
        [id],
        |r| r.get(0),
    )
    .optional()
    .map_err(db)?
    .ok_or(Error::Stale)
}

fn locate(text: &str, quote: &str) -> Result<String> {
    let start = text.find(quote).ok_or(Error::Invalid)?;
    let line = text[..start].bytes().filter(|&b| b == b'\n').count() + 1;
    let end = line + quote.bytes().filter(|&b| b == b'\n').count();
    let range = if end == line {
        format!("第 {line} 行")
    } else {
        format!("第 {line}–{end} 行")
    };
    // Keep a page, paragraph or sheet range even when the quote is the
    // second sentence of a longer paragraph. Always retain the line number.
    let offset = text[..start].rfind('\n').map_or(0, |n| n + 1);
    let label = text[offset..]
        .lines()
        .next()
        .and_then(|s| s.strip_prefix('【'))
        .and_then(|s| s.split_once('】'))
        .map(|(head, _)| head)
        .filter(|s| !s.is_empty() && s.chars().count() <= 80 && !s.chars().any(char::is_control));
    Ok(match label {
        Some(head) => format!("{head} · {range}"),
        None => range,
    })
}

fn decide(tx: &Connection, scope: &str, id: i64, decision: &AtomDecision) -> Result<()> {
    let (before, after) = match decision {
        AtomDecision::Approve => {
            let prev: Option<i64> = tx
                .query_row(
                    "SELECT previous FROM library_status
                WHERE id=? AND scope=? AND state='candidate' AND fresh",
                    params![id, scope],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db)?
                .ok_or(Error::Stale)?;
            if let Some(previous) = prev {
                if tx.execute("UPDATE library_atoms SET state='superseded' WHERE id=? AND scope=? AND state='active'",
                    params![previous,scope]).map_err(db)?!=1{return Err(Error::Stale)}
            }
            ("candidate", "active")
        }
        AtomDecision::Reject => ("candidate", "rejected"),
        AtomDecision::Retire => {
            if tx.execute("UPDATE library_atoms SET state='retired' WHERE scope=? AND id=? AND state='superseded'",params![scope,id]).map_err(db)?==1 {return Ok(())}
            ("active", "retired")
        }
    };
    if tx.execute("UPDATE library_atoms SET state=?,reviewed=coalesce(reviewed,CAST(unixepoch('subsec')*1000 AS INTEGER))
        WHERE scope=? AND id=? AND state=?",params![after,scope,id,before]).map_err(db)?!=1{
        return Err(Error::Stale)
    }
    Ok(())
}

fn stage(
    tx: &Connection,
    scope: &str,
    drafts: Vec<LibraryDraft>,
    generator: &str,
    edit: Option<i64>,
) -> Result<Value> {
    if !valid_scope(scope)
        || drafts.is_empty()
        || drafts.len() > 256
        || !matches!(generator, "manual" | "local")
        || edit.is_some() && (drafts.len() != 1 || generator != "manual")
    {
        return Err(Error::Invalid);
    }
    if let Some(id) = edit {
        decide(tx, scope, id, &AtomDecision::Reject)?
    }
    let mut added = vec![];
    let mut duplicates = vec![];
    let mut blocked = vec![];
    let mut sources = std::collections::HashMap::<i64, String>::new();
    let mut known = rows(tx, scope)?;
    known.retain(|v| v["state"] == "active" || v["state"] == "candidate");
    for d in drafts {
        let name = d.name.trim();
        let body = d.body.trim();
        let quote = d.quote.trim();
        let label = |s: &str| {
            !s.trim().is_empty() && s.chars().count() <= 80 && !s.chars().any(char::is_control)
        };
        let name_key = key(name);
        let mut unique = HashSet::from([name_key.clone()]);
        if !label(name)
            || d.aliases.len() > 12
            || d.aliases
                .iter()
                .any(|s| !label(s) || !unique.insert(key(s)))
            || body.is_empty()
            || body.chars().count() > 2400
            || body.contains('\0')
            || quote.is_empty()
            || quote.chars().count() > 2400
        {
            return Err(Error::Invalid);
        }
        if let std::collections::hash_map::Entry::Vacant(slot) = sources.entry(d.source) {
            slot.insert(source_text(tx, d.source)?);
        }
        let location = locate(&sources[&d.source], quote)?;
        let same_name = |v: &&Value| key(v["name"].as_str().unwrap_or_default()) == name_key;
        let pending = known
            .iter()
            .filter(same_name)
            .find(|v| v["state"] == "candidate");
        let active = known
            .iter()
            .filter(same_name)
            .find(|v| v["state"] == "active");
        let normalized = key(body);
        let duplicate = known
            .iter()
            .any(|v| v["fresh"] == 1 && key(v["body"].as_str().unwrap_or_default()) == normalized);
        if duplicate || pending.is_some_and(|v| v["fresh"] == 1) {
            if generator == "manual" {
                return Err(Error::Storage("library-conflict".into()));
            }
            if duplicate {
                duplicates.push(name.to_owned())
            } else {
                blocked.push(name.to_owned())
            }
            continue;
        }
        // A candidate whose source was replaced can never be approved. Preserve it as history.
        if let Some(old) = pending {
            decide(
                tx,
                scope,
                old["id"].as_i64().ok_or(Error::Invalid)?,
                &AtomDecision::Reject,
            )?;
        }
        let previous = active.and_then(|v| v["id"].as_i64());
        let version: i64 = tx
            .query_row(
                "SELECT coalesce(max(version),0)+1 FROM library_atoms
            WHERE scope=? AND name_key=?",
                params![scope, name_key],
                |r| r.get(0),
            )
            .map_err(db)?;
        tx.execute("INSERT INTO library_atoms(scope,name,name_key,version,previous,kind,aliases,body,source,quote,location,generator,state)
            VALUES(?,?,?,?,?,?,?,?,?,?,?,?,'candidate')",params![scope,name,name_key,version,previous,
                json!(d.kind).as_str(),json!(d.aliases).to_string(),body,d.source,quote,location,generator]).map_err(db)?;
        let id = tx.last_insert_rowid();
        added.push(id);
        known.insert(
            0,
            json!({"id":id,"name":name,"state":"candidate","fresh":1,"body":body}),
        );
    }
    Ok(json!({"added":added,"duplicates":duplicates,"blocked":blocked}))
}

impl Studio {
    pub fn library(&mut self, command: Command) -> Result<Value> {
        if let Command::LibraryList { scope } = command {
            return Ok(json!(rows(&self.0, &scope)?));
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db)?;
        let response = match command {
            Command::LibraryPropose {
                scope,
                drafts,
                generator,
                edit,
            } => stage(&tx, &scope, drafts, &generator, edit)?,
            Command::LibraryReview {
                scope,
                ids,
                decision,
            } => {
                if !valid_scope(&scope)
                    || ids.is_empty()
                    || ids.len() > 256
                    || ids.iter().collect::<HashSet<_>>().len() != ids.len()
                {
                    return Err(Error::Invalid);
                }
                for id in ids {
                    decide(&tx, &scope, id, &decision)?
                }
                json!(rows(&tx, &scope)?)
            }
            _ => return Err(Error::Denied),
        };
        tx.commit().map_err(db)?;
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str, body: &str) -> LibraryDraft {
        LibraryDraft {
            name: name.into(),
            body: body.into(),
            aliases: vec![],
            source: 1,
            kind: AtomKind::Rule,
            quote: "提交凭证".into(),
        }
    }

    fn sample() -> Studio {
        let product = Product {
            name: "差旅.txt".into(),
            bytes: "【差旅 A2:B2】提交凭证\n保留发票".as_bytes().to_vec(),
            mime: "text/plain".into(),
        };
        Studio::open(Path::new(":memory:"), vec![(product, 0., 0.)]).unwrap()
    }

    #[test]
    fn stage_deduplicates_and_review_is_atomic() {
        let mut studio = sample();
        let scope = "personal";
        let receipt = stage(
            &studio.0,
            scope,
            vec![
                draft("凭证", "提交凭证"),
                draft("其他", "提交凭证"),
                draft("凭证", "冲突"),
                draft("留存", "保留发票"),
            ],
            "local",
            None,
        )
        .unwrap();
        assert_eq!(
            receipt,
            json!({"added":[1,2],"duplicates":["其他"],"blocked":["凭证"]})
        );
        let approve = |ids| Command::LibraryReview {
            scope: scope.into(),
            ids,
            decision: AtomDecision::Approve,
        };
        assert_eq!(studio.library(approve(vec![1, 9])), Err(Error::Stale));
        assert!(rows(&studio.0, scope)
            .unwrap()
            .iter()
            .all(|v| v["state"] == "candidate"));
        let active = studio.library(approve(vec![1, 2])).unwrap();
        assert_eq!(active[1]["location"], "差旅 A2:B2 · 第 1 行");
        stage(
            &studio.0,
            scope,
            vec![draft("凭证", "提交有效凭证")],
            "local",
            None,
        )
        .unwrap();
        let pending = rows(&studio.0, scope).unwrap();
        assert_eq!(pending[0]["previous"], 1);
        assert_eq!(pending[2]["state"], "active");
        let updated = studio.library(approve(vec![3])).unwrap();
        assert_eq!(updated[2]["state"], "superseded");
        assert_eq!(updated[0]["version"], 2);
    }

    #[test]
    fn revoked_parent_disables_legacy_brief_knowledge() {
        let mut studio = sample();
        let db = &studio.0;
        let output = |name: &str| {
            put(
                db,
                Product {
                    name: name.into(),
                    mime: "text/plain".into(),
                    bytes: "提交凭证".as_bytes().to_vec(),
                },
                "output",
                None,
            )
            .unwrap()
        };
        assert_eq!(output("report.txt"), 2);
        assert_eq!(output("brief.txt"), 3);
        db.execute_batch("INSERT INTO mode_tasks(operation,fingerprint,preview_digest,board,board_revision,task_mode,action,title,manifest,evidence,output)
          VALUES('report',hex(zeroblob(32)),hex(zeroblob(32)),1,1,'work','report','report','{}','{}',2);
          INSERT INTO mode_decisions(task,revision,outcome) VALUES(1,1,'accepted');
          INSERT INTO jobs(operation,fingerprint,board,board_revision,kind,title,inputs,output,state)
          VALUES('wp2-r1-b1-o2','x',1,1,'brief','brief','[2]',3,'accepted');
          INSERT INTO chief_runs(operation,fingerprint,board,task,state,summary,job)
          VALUES('wp2-r1-b1-o2','x',1,'{}','delivered','{}',1);").unwrap();
        let mut first = draft("财务", "提交凭证");
        let mut second = draft("留存", "保存凭证");
        first.source = 3;
        second.source = 3;
        stage(db, "personal", vec![first, second], "local", None).unwrap();
        decide(db, "personal", 1, &AtomDecision::Approve).unwrap();
        let seal = rows(db, "personal").unwrap()[1]["seal"]
            .as_str()
            .unwrap()
            .to_owned();
        db.execute(
            "INSERT INTO mode_decisions(task,revision,outcome) VALUES(1,2,'revoked')",
            [],
        )
        .unwrap();
        assert_eq!(source_text(db, 3), Err(Error::Stale));
        assert_eq!(citations(db, &"a".repeat(32), &[seal]), Err(Error::Stale));
        assert_eq!(
            studio.library(Command::LibraryReview {
                scope: "personal".into(),
                ids: vec![2],
                decision: AtomDecision::Approve
            }),
            Err(Error::Stale)
        );
    }
}
