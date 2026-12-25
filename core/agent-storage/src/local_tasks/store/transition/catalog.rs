//! Only stable, authorized source keys are listed. All body/credential fields
//! stay private. A separately confirmed asset version is the sole byte channel.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    action: String,
    source: String,
    kind: String,
    #[serde(default)]
    offset: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Object {
    action: String,
    source: Option<String>,
    library: Option<String>,
    kind: String,
    id: String,
    version: i64,
    hash: Option<String>,
    receipt: Option<String>,
}

struct Entry {
    id: String,
    version: i64,
    name: String,
    state: String,
    hash: String,
}

pub(super) fn receipt(
    origin: &Connection,
    owner: &str,
    space: &str,
    source: &str,
    library: &str,
    kind: &str,
    id: &str,
    version: i64,
    hash: &str,
) -> Result<String> {
    // Replacing an asset with byte-identical content must not transfer the
    // mapping to a different series. Ignore mutable fields such as favorites.
    let identity: Option<String> = if source == "studio" && kind == "asset" {
        Some(
            origin
                .query_row(
                    "SELECT json_array(series,origin,mime,created,name) FROM assets
             WHERE id=?1 AND version=?2 AND hash=?3",
                    params![id, version, hash],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db_error)?
                .ok_or(DENIED)?,
        )
    } else {
        None
    };
    Ok(receipt_key(
        owner, space, source, library, kind, id, version, hash, identity,
    ))
}

pub(in crate::local_tasks::store) fn receipt_key(
    owner: &str,
    space: &str,
    source: &str,
    library: &str,
    kind: &str,
    id: &str,
    version: i64,
    hash: &str,
    identity: Option<String>,
) -> String {
    digest(&(
        "explicit-reference-v1",
        owner,
        space,
        source,
        library,
        kind,
        id,
        version,
        hash,
        identity,
        "local_only",
    ))
}

// The query text and page size are fixed here. Neither the caller nor a
// source record can supply a table/column name or cross-project predicate.
fn select(source: &str, kind: &str) -> Result<&'static str> {
    Ok(match (source,kind){
        ("studio","asset")=>"SELECT CAST(id AS TEXT),version,name,origin,hash FROM assets",
        ("studio","board")=>"SELECT CAST(id AS TEXT),revision,name,'view',scene FROM boards",
        ("studio","job")=>"SELECT CAST(id AS TEXT),CASE state WHEN 'pending' THEN 1 ELSE 2 END,
            title,state,json_array(operation,fingerprint,board,board_revision,inputs,output,state) FROM jobs",
        ("studio","mode")=>"SELECT CAST(id AS TEXT),revision,title,outcome,
            json_array(operation,fingerprint,preview_digest,board,board_revision,output,evidence,outcome) FROM current_modes",
        ("studio","run")=>"SELECT operation,CASE state WHEN 'running' THEN 1 WHEN 'stopping' THEN 2 ELSE 3 END,
            'Studio',state,json_array(fingerprint,board,job,mode_task,state) FROM chief_runs",
        ("project","task")=>"SELECT task_id,revision,json_extract(summary,'$.goal'),state,
            json_array(root_task_id,session_id,submit_hash,acceptance_revision,outcome,state) FROM project_status
            WHERE owner_id=?1 AND space_id=?2",
        ("project","plan")=>"SELECT m.turn_id,m.revision,coalesce(json_extract(m.body_json,'$.goal'),'计划'),'saved',
            json_array(m.message_id,m.body_json,m.plan_json) FROM messages m JOIN visible_sessions USING(owner_id,space_id,session_id)
            WHERE m.owner_id=?1 AND m.space_id=?2 AND m.operation_id='plan:'||m.turn_id AND m.role='assistant'
            AND m.deleted_at_ms IS NULL AND m.privacy_mode='local_only' AND m.plan_json IS NOT NULL
            AND json_extract(m.scope_json,'$.owner_id')=?1 AND json_extract(m.scope_json,'$.source_spaces')=json_array(?2)",
        ("project","message")=>"SELECT m.message_id,m.revision,m.role,'saved',m.body_json FROM messages m
            JOIN visible_sessions USING(owner_id,space_id,session_id)
            WHERE m.owner_id=?1 AND m.space_id=?2 AND m.operation_id NOT GLOB 'plan:*'
            AND m.deleted_at_ms IS NULL AND m.privacy_mode='local_only'
            AND json_extract(m.scope_json,'$.owner_id')=?1 AND json_extract(m.scope_json,'$.source_spaces')=json_array(?2)",
        ("project","execution")=>"SELECT j.execution_id,1,j.tool_name,j.state,j.request_hash FROM tool_journal j
            JOIN project_status t USING(owner_id,space_id,task_id)
            WHERE j.owner_id=?1 AND j.space_id=?2 AND j.privacy_mode='local_only'
            AND json_extract(j.scope_json,'$.owner_id')=?1 AND json_extract(j.scope_json,'$.source_spaces')=json_array(?2)",
        ("project","delivery")=>"SELECT d.deliverable_id,d.version,'交付',d.state,d.sha256 FROM deliverables d
            JOIN project_status t USING(owner_id,space_id,task_id)
            WHERE d.owner_id=?1 AND d.space_id=?2 AND d.privacy_mode='local_only'
            AND json_extract(d.scope_json,'$.owner_id')=?1 AND json_extract(d.scope_json,'$.source_spaces')=json_array(?2)",
        _=>return Err(INVALID),
    })
}

struct Context<'a> {
    core: &'a Connection,
    original: &'a Connection,
    owner: &'a str,
    space: &'a str,
    source: &'a str,
    library: &'a str,
    kind: &'a str,
}

impl Context<'_> {
    fn lookup(&self, key: Option<&Object>, offset: i64) -> Result<Vec<Entry>> {
        let rows = select(self.source, self.kind)?;
        let query = format!(
            "WITH records(object_id,version,name,state,proof) AS ({rows})
            SELECT object_id,version,substr(name,1,180),state,proof FROM records
            WHERE (?3 IS NULL OR (object_id=?3 AND version=?4))
            ORDER BY object_id,version DESC LIMIT 21 OFFSET ?5"
        );
        let mut stmt = self.original.prepare(&query).map_err(db_error)?;
        let entries = stmt
            .query_map(
                params![
                    self.owner,
                    self.space,
                    key.map(|k| &k.id),
                    key.map(|k| k.version),
                    offset
                ],
                |r| {
                    let proof: String = r.get(4)?;
                    let hash = if matches!(self.kind, "asset" | "delivery" | "execution") {
                        proof
                    } else {
                        sha256(proof.as_bytes())
                    };
                    Ok(Entry {
                        id: r.get(0)?,
                        version: r.get(1)?,
                        name: r.get(2)?,
                        state: r.get(3)?,
                        hash,
                    })
                },
            )
            .map_err(db_error)?;
        entries
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_error)
    }

    fn describe(&self, entry: &Entry, cmd: Option<&Object>) -> Result<Value> {
        let Self {
            core,
            original,
            owner,
            space,
            source,
            library,
            kind,
        } = *self;
        let Entry {
            id,
            version,
            name,
            state,
            hash,
        } = entry;
        if !hex(hash, 64) || id.is_empty() || *version < 1 {
            return Err(DENIED);
        }
        let token = receipt(
            original, owner, space, source, library, kind, id, *version, hash,
        )?;
        let previous=core.query_row(
            "SELECT hash,receipt FROM source_imports WHERE owner_id=? AND space_id=? AND source=?
              AND library=? AND kind=? AND object_id=? AND version=?",
              params![owner,space,source,library,kind,id,version],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))
            .optional().map_err(db_error)?;
        if previous
            .as_ref()
            .is_some_and(|(h, r)| h != hash || r != &token)
        {
            return Err(CONFLICT);
        }
        let mut recorded = previous.is_some();
        let text = if kind == "asset" {
            match asset(original, id.parse().map_err(|_| DENIED)?, *version, hash) {
                Ok(s) => Some(s.text),
                Err(DENIED) => None,
                Err(e) => return Err(e),
            }
        } else {
            None
        };
        let eligible = kind != "asset" || text.is_some();
        let mut result = json!({"library":library,"source":source,"kind":kind,"id":id,
            "version":version,"name":name,"state":state,"hash":hash,"eligible":eligible,
            "receipt":token,"localOnly":true});
        if let Some(obj) = cmd {
            if obj.library.as_ref().is_some_and(|l| l != library)
                || obj.hash.as_ref().is_some_and(|h| h != hash)
            {
                return Err(STALE);
            }
            if obj.action != "preview" {
                if obj.receipt.as_ref() != Some(&token) || !eligible {
                    return Err(DENIED);
                }
                if !recorded {
                    if obj.action != "import" {
                        return Err(DENIED);
                    }
                    enabled(core, owner, space)?;
                    core.execute("INSERT INTO source_imports(owner_id,space_id,source,library,kind,object_id,version,hash,receipt)
                         VALUES(?,?,?,?,?,?,?,?,?)",params![owner,space,source,library,kind,id,version,hash,token]).map_err(db_error)?;
                    event(
                        core,
                        owner,
                        space,
                        None,
                        &format!("source.import.{token}"),
                        json!({"receipt":token,"source":source,"kind":kind,"version":version}),
                    )?;
                    recorded = true;
                }
                if let Some(text) = text {
                    result["text"] = json!(text);
                }
            }
        }
        result["mapped"] = json!(recorded);
        Ok(result)
    }
}

pub(super) fn command(db: &Connection, owner: &str, space: &str, input: Value) -> Result<Value> {
    let obj: Option<Object>;
    let (source, kind, offset) = if input["action"] == "catalog" {
        let page: Page = serde_json::from_value(input).map_err(|_| INVALID)?;
        if page.action != "catalog" || !(0..=1_000_000).contains(&page.offset) {
            return Err(INVALID);
        }
        obj = None;
        (page.source, page.kind, page.offset)
    } else {
        let item: Object = serde_json::from_value(input).map_err(|_| INVALID)?;
        if item.id.is_empty()
            || item.id.len() > 256
            || item.version < 1
            || !matches!(item.action.as_str(), "preview" | "import" | "resolve")
        {
            return Err(INVALID);
        }
        let source = item.source.clone().unwrap_or_else(|| "studio".to_owned());
        let kind = item.kind.clone();
        obj = Some(item);
        (source, kind, 0)
    };
    select(&source, &kind)?;
    let mut legacy;
    let snapshot;
    let library;
    let original = if source == "studio" {
        (legacy, library) = studio(db)?;
        snapshot = legacy.transaction().map_err(db_error)?;
        &*snapshot
    } else {
        library = library::project_identity(db, owner)?;
        db
    };
    let ctx = Context {
        core: db,
        original,
        owner,
        space,
        source: &source,
        library: &library,
        kind: &kind,
    };
    let entries = ctx.lookup(obj.as_ref(), offset)?;
    if obj.is_some() {
        if entries.len() != 1 {
            return Err(DENIED);
        }
        return ctx.describe(&entries[0], obj.as_ref());
    }
    let page = entries
        .iter()
        .take(20)
        .map(|e| ctx.describe(e, None))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"library":library,"entries":page,"more":entries.len()>20}))
}
