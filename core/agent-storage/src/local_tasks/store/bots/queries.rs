//! Project reads never union with another project's members or trial evidence.
use super::*;

pub(super) fn profile(db: &Connection, owner: &str, bot: &str) -> Result<Value> {
    if !valid_id(bot) {
        return Err(INVALID);
    }
    db.query_row("SELECT label,display_rev,head_version,status,control_epoch FROM bot_profile WHERE owner_id=? AND bot_id=?",
        [owner,bot],|r|Ok(json!({"bot_id":bot,"label":r.get::<_,String>(0)?,"display_rev":r.get::<_,i64>(1)?,
            "head_version":r.get::<_,i64>(2)?,"status":r.get::<_,String>(3)?,"control_epoch":r.get::<_,i64>(4)?})))
        .optional().map_err(db_error)?.ok_or(DENIED)
}

pub(super) fn project(db: &Connection, owner: &str, space: &str) -> Result<Value> {
    transition::authorize(db, owner, space)?;
    let name:String=db.query_row("SELECT name FROM local_spaces JOIN visible_sessions USING(owner_id,space_id,session_id) WHERE owner_id=? AND space_id=? AND first_session=1",
        [owner,space],|r|r.get(0)).optional().map_err(db_error)?.ok_or(DENIED)?;
    Ok(json!({"space":space,"name":name,"gate":transition::gate(db,owner,space)?}))
}

pub(super) fn binding(db: &Connection, owner: &str, space: &str, bot: &str) -> Result<Value> {
    let state=db.query_row("SELECT b.binding_rev,b.change_rev,b.status,b.control_epoch,b.grant_epoch,v.version,
           a.checked_ms,a.stage,a.phase,v.config_digest
        FROM bot_binding b LEFT JOIN bot_binding_revision v USING(owner_id,space_id,bot_id,binding_rev)
        JOIN bot_activation a USING(owner_id,space_id,bot_id,change_rev)
        WHERE b.owner_id=? AND b.space_id=? AND b.bot_id=? ORDER BY a.stage DESC LIMIT 1",
        [owner,space,bot],|r|Ok(json!({"binding_rev":r.get::<_,Option<i64>>(0)?,"change_rev":r.get::<_,i64>(1)?,
          "status":r.get::<_,String>(2)?,"control_epoch":r.get::<_,i64>(3)?,"grant_epoch":r.get::<_,i64>(4)?,
          "version":r.get::<_,Option<i64>>(5)?,"checked_ms":r.get::<_,i64>(6)?,"stage":r.get::<_,i64>(7)?,
          "phase":r.get::<_,String>(8)?,"config_digest":r.get::<_,Option<String>>(9)?}))).optional().map_err(db_error)?;
    Ok(state.unwrap_or_else(|| json!({"status":"new","change_rev":0,"control_epoch":0})))
}

pub(super) fn affected(db: &Connection, owner: &str, bot: &str) -> Result<Value> {
    let mut stmt=db.prepare("SELECT space_id FROM bot_binding WHERE owner_id=? AND bot_id=? AND status<>'revoked' ORDER BY space_id").map_err(db_error)?;
    let mut all = Vec::new();
    for row in stmt
        .query_map([owner, bot], |r| r.get::<_, String>(0))
        .map_err(db_error)?
    {
        let space = row.map_err(db_error)?;
        all.push(
            json!({"project":project(db,owner,&space)?,"binding":binding(db,owner,&space,bot)?}),
        );
    }
    Ok(Value::Array(all))
}

pub(super) fn revision(db: &Connection, owner: &str, bot: &str, version: i64) -> Result<Value> {
    if version <= 0 {
        return Err(INVALID);
    }
    let (id, rev, raw, hash): (String, i64, String, String) = db
        .query_row(
            "SELECT d.draft_id,d.draft_rev,d.role_json,d.digest FROM bot_revision r
         JOIN bot_draft d USING(owner_id,bot_id,draft_id,draft_rev)
         WHERE r.owner_id=? AND r.bot_id=? AND r.version=?",
            params![owner, bot, version],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(db_error)?
        .ok_or(DENIED)?;
    let role: Value = serde_json::from_str(&raw).map_err(|_| DENIED)?;
    Ok(
        json!({"bot_id":bot,"version":version,"draft_id":id,"draft_rev":rev,"role":role,"digest":hash}),
    )
}

/// Only a verified activation advances this project's version floor. A
/// failed upgrade can still restore its verified predecessor. Revoking
/// a binding never resets the floor or disables reads of older revisions.
pub(super) fn activation_version(
    db: &Connection,
    owner: &str,
    space: &str,
    bot: &str,
    version: i64,
) -> Result<Value> {
    let downgrade:bool=db.query_row(
        "SELECT EXISTS(SELECT 1 FROM bot_activation a JOIN bot_binding_revision v
         ON v.owner_id=a.owner_id AND v.space_id=a.space_id AND v.bot_id=a.bot_id
           AND v.binding_rev=a.pointer
         WHERE a.owner_id=? AND a.space_id=? AND a.bot_id=? AND a.phase='verified' AND v.version>?)",
        params![owner,space,bot,version],|r|r.get(0)
    ).map_err(db_error)?;
    if downgrade {
        return Err(STALE);
    }
    revision(db, owner, bot, version)
}

// The current desktop recipient picker can dispatch only local checklists.
// Keep a verified model binding visible for maintenance and receipt lookup.
fn recipient(row: &mut Value, live: Result<Value>) -> Option<Value> {
    row["available"] = json!(false);
    let config = live.ok()?;
    let local = config["config"]["route"] == json!({"channel":"local","meter":"local"})
        && config["config"]["actions"] == json!(["checklist"]);
    row["available"] = json!(local);
    if config["config"]["route"]["channel"] == "model" {
        row["model_member"] = json!(true);
    }
    local.then_some(config)
}

// A CTSK 10 trial sealed at migration is evidence for its old binding
// only. A new activation needs a fresh-format trial, even before expiry.
pub(super) fn fresh_trial(db: &Connection, owner: &str, space: &str, trial: &str) -> Result<bool> {
    match version(db)? {
        10 => Ok(true),
        11 => db
            .query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM legacy_bot_trial
                WHERE owner_id=? AND space_id=? AND trial_id=?)",
                [owner, space, trial],
                |r| r.get(0),
            )
            .map_err(db_error),
        _ => Err(DENIED),
    }
}

fn detail(db: &Connection, owner: &str, space: &str, bot: &str) -> Result<Value> {
    let mut row = profile(db, owner, bot)?;
    if space.is_empty() {
        let mut stmt=db.prepare("SELECT draft_id,draft_rev,base_version,role_json,digest FROM bot_draft d
            WHERE owner_id=? AND bot_id=? AND draft_rev=(SELECT max(draft_rev) FROM bot_draft
                WHERE owner_id=d.owner_id AND bot_id=d.bot_id AND draft_id=d.draft_id)
            AND NOT EXISTS(SELECT 1 FROM bot_revision r WHERE r.owner_id=d.owner_id AND r.bot_id=d.bot_id AND r.draft_id=d.draft_id)
            ORDER BY draft_id").map_err(db_error)?;
        let mut drafts = vec![];
        for draft in stmt
            .query_map([owner, bot], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })
            .map_err(db_error)?
        {
            let (id, rev, base, raw, hash) = draft.map_err(db_error)?;
            let role: Value = serde_json::from_str(&raw).map_err(|_| DENIED)?;
            drafts.push(json!({"draft_id":id,"draft_rev":rev,"base_version":base,"role":role,"digest":hash}));
        }
        row["drafts"] = Value::Array(drafts);
    } else {
        let state = binding(db, owner, space, bot)?;
        let mut stmt=db.prepare("SELECT t.trial_id,t.draft_id,t.draft_rev,t.expires_ms,r.verdict,r.checked_ms,r.positive_digest,r.denied_digest,r.gaps_json
              FROM bot_trial t JOIN bot_trial_result r USING(owner_id,space_id,trial_id)
              WHERE t.owner_id=? AND t.space_id=? AND t.bot_id=? ORDER BY r.checked_ms DESC,t.trial_id LIMIT 20").map_err(db_error)?;
        let mut trials = vec![];
        for item in stmt.query_map([owner,space,bot],|r|Ok(json!({"trial_id":r.get::<_,String>(0)?,"draft_id":r.get::<_,String>(1)?,
            "draft_rev":r.get::<_,i64>(2)?,"expires_ms":r.get::<_,i64>(3)?,"verdict":r.get::<_,String>(4)?,
            "checked_ms":r.get::<_,i64>(5)?,"positive_digest":r.get::<_,String>(6)?,"denied_digest":r.get::<_,String>(7)?,
            "gaps":r.get::<_,String>(8)?}))).map_err(db_error)? {
            let mut item=item.map_err(db_error)?;
            item["gaps"]=serde_json::from_str(item["gaps"].as_str().ok_or(DENIED)?).map_err(|_|DENIED)?;
            let id=item["trial_id"].as_str().ok_or(DENIED)?;
            let current=if row["status"]=="active" && fresh_trial(db, owner, space, id)? {
                trial::verified(db,owner,space,bot,id).ok().filter(|t|t.profile_epoch==row["control_epoch"]
                    && t.binding_epoch==state["control_epoch"] && learning::require_methods(db,&t.config).is_ok())
            }else{None};
            item["current"]=json!(current.is_some());
            if let Some(deps)=current.as_ref().and_then(|t|t.config["methods"].as_array()){
                item["method_digests"]=json!(deps.iter().map(|m|&m["digest"]).collect::<Vec<_>>());
            }
            trials.push(item);
        }
        if state["status"] == "new" && trials.is_empty() {
            return Err(DENIED);
        }
        row["binding"] = state;
        row["trials"] = Value::Array(trials);
        let live = live_config(db, owner, space, bot);
        if let Some(live) = recipient(&mut row, live) {
            row["skills"] = methods(db, owner, space, order::list(&live["config"])?)?;
        }
    }
    Ok(row)
}

// Directory packages and archived or untraceable methods never appear as
// selectable checks. Re-resolve the exact tuple again at trial and claim.
fn choices(db: &Connection, owner: &str, space: &str) -> Result<Value> {
    // In 11 the picker must have a named recipient, even for shared methods.
    if version(db)? == 11 || !transition::gate(db, owner, space)?.0 {
        return Ok(json!([]));
    }
    let mut stmt=db.prepare("SELECT slug,version,package_hash FROM bot_active_skill WHERE owner_id=? AND space_id=? ORDER BY slug,version").map_err(db_error)?;
    let mut options = vec![];
    for row in stmt
        .query_map([owner, space], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(db_error)?
    {
        let (id, version, hash) = row.map_err(db_error)?;
        let spec = json!([{"kind":"skill","id":id,"version":version,"digest":hash,"required":true,"purpose":"review"}]);
        match methods(db, owner, space, &spec) {
            Ok(Value::Array(items)) => options.extend(items),
            Err(UNAVAILABLE) => return Err(UNAVAILABLE),
            _ => continue,
        }
    }
    Ok(Value::Array(options))
}

fn list(db: &Connection, owner: &str, space: &str) -> Result<Value> {
    let mut stmt = db
        .prepare(
            "SELECT p.bot_id FROM bot_profile p
        WHERE p.owner_id=?1 AND (?2='' OR EXISTS (SELECT 1 FROM bot_binding b
            WHERE b.owner_id=p.owner_id AND b.bot_id=p.bot_id AND b.space_id=?2)
            OR EXISTS (SELECT 1 FROM bot_trial t WHERE t.owner_id=p.owner_id AND t.bot_id=p.bot_id AND t.space_id=?2))
        ORDER BY p.label,p.bot_id",
        )
        .map_err(db_error)?;
    let mut items = vec![];
    for id in stmt
        .query_map([owner, space], |r| r.get::<_, String>(0))
        .map_err(db_error)?
    {
        let bot = id.map_err(db_error)?;
        let mut row = profile(db, owner, &bot)?;
        if !space.is_empty() {
            row["binding"] = binding(db, owner, space, &bot)?;
            recipient(&mut row, live_config(db, owner, space, &bot));
        }
        items.push(row);
    }
    Ok(json!({"items":items}))
}

#[derive(Deserialize)]
#[serde(tag = "action", deny_unknown_fields)]
enum Query {
    #[serde(rename = "bot.list")]
    List {},
    #[serde(rename = "bot.get")]
    Get { bot_id: String },
    #[serde(rename = "bot.revision.get")]
    Revision { bot_id: String, version: i64 },
    #[serde(rename = "bot.revision.diff")]
    Diff {
        bot_id: String,
        version: i64,
        base_version: i64,
    },
    #[serde(rename = "bot.binding.list")]
    Bindings {},
    #[serde(rename = "bot.binding.get")]
    Binding { bot_id: String },
    #[serde(rename = "bot.binding.preview")]
    Preview {
        bot_id: String,
        version: i64,
        trial_id: String,
    },
}

pub(super) fn read(db: &Connection, owner: &str, ctx: &Caller, request: &Value) -> Result<Value> {
    if matches!(
        request["action"].as_str(),
        Some("assignment.list" | "assignment.get")
    ) {
        return super::assignment::read(db, owner, ctx, request);
    }
    let query = serde_json::from_value(request.clone()).map_err(|_| INVALID)?;
    match (ctx.space.as_deref(), query) {
        (None, Query::List {}) => list(db, owner, ""),
        (Some(space), Query::Bindings {}) => {
            let mut result = list(db, owner, space)?;
            if ctx.enabled {
                result["skills"] = choices(db, owner, space)?;
            }
            Ok(result)
        }
        (None, Query::Get { bot_id }) | (Some(_), Query::Binding { bot_id }) => {
            detail(db, owner, ctx.project(), &bot_id)
        }
        (None, Query::Revision { bot_id, version }) => revision(db, owner, &bot_id, version),
        (
            None,
            Query::Diff {
                bot_id,
                version,
                base_version,
            },
        ) => Ok(json!({"before":revision(db,owner,&bot_id,base_version)?,
            "after":revision(db,owner,&bot_id,version)?})),
        (
            Some(space),
            Query::Preview {
                bot_id,
                version,
                trial_id,
            },
        ) => {
            if !fresh_trial(db, owner, space, &trial_id)? {
                return Err(STALE);
            }
            let t = trial::verified(db, owner, space, &bot_id, &trial_id)?;
            learning::require_methods(db, &t.config)?;
            let v = activation_version(db, owner, space, &bot_id, version)?;
            if t.draft != v["draft_id"] || t.rev != v["draft_rev"] {
                return Err(STALE);
            }
            Ok(
                json!({"before":binding(db,owner,space,&bot_id)?,"after":v,"config":t.config,"expires_ms":t.expires}),
            )
        }
        _ => Err(DENIED),
    }
}
