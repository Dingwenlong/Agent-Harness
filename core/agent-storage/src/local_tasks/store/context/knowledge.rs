//! A preview approves a ceiling. A claim can omit an explicit optional reference,
//! never add one. The claim and its exact selection commit together.
use super::*;

const REQUIRED: &str = "ERR_REQUIRED_CONTEXT_UNAVAILABLE";
const LIMIT: i64 = 8000;

pub(super) fn capacity(db: &Connection, owner: &str, space: &str) -> Result<(i64, i64)> {
    let (revision, bytes) = db
        .query_row(
            "SELECT json_extract(payload_json,'$.revision'),json_extract(payload_json,'$.bytes')
         FROM feedback_events WHERE owner_id=? AND space_id=? AND task_id IS NULL
           AND event_type='knowledge.capacity' AND privacy_mode='local_only'
         ORDER BY 1 DESC LIMIT 1",
            [owner, space],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db_error)?
        .unwrap_or((1, LIMIT));
    if !(0..=LIMIT).contains(&bytes) || revision < 1 {
        return Err(DENIED);
    }
    Ok((revision, bytes))
}

pub(super) fn resize(
    db: &Connection,
    owner: &str,
    space: &str,
    expected: i64,
    bytes: i64,
) -> Result<()> {
    transition::authorize(db, owner, space)?;
    if !bots::learning::enabled(db)? {
        return Err(DENIED);
    }
    if !(0..=LIMIT).contains(&bytes) {
        return Err(INVALID);
    }
    let (current, old) = capacity(db, owner, space)?;
    if expected != current {
        return Err(STALE);
    }
    if bytes == old {
        return Ok(());
    }
    let revision = current.checked_add(1).ok_or(INVALID)?;
    let payload = json!({"revision":revision,"bytes":bytes});
    let id = digest(&("knowledge.capacity", owner, space, revision));
    db.execute("INSERT INTO feedback_events(owner_id,space_id,event_id,event_type,payload_json,privacy_mode,scope_json)
        VALUES(?,?,?,'knowledge.capacity',?,'local_only',?)",params![owner,space,id,payload.to_string(),scope(owner,space,json!([])).to_string()]).map_err(db_error)?;
    event(
        db,
        owner,
        space,
        None,
        &format!("knowledge.capacity.{revision}"),
        payload,
    )
}

pub(in crate::local_tasks::store) fn tagged(d: &Draft) -> bool {
    d.knowledge.iter().any(|s| s.contains(':'))
}

pub(in crate::local_tasks::store) fn bind(base: String, route: &Value) -> String {
    match route.get("knowledgePolicy") {
        Some(policy) => digest(&("knowledge.v1", base, &route["knowledgeLibrary"], policy)),
        None => base,
    }
}

pub(in crate::local_tasks::store) fn receipt(
    db: &Connection,
    owner: &str,
    d: &Draft,
    base: String,
) -> Result<String> {
    if !tagged(d) {
        return Ok(base);
    }
    let route: String = db
        .query_row(
            "SELECT e.route FROM task_runs t JOIN execution_routes e USING(execution_id)
        WHERE t.owner_id=? AND t.space_id=? AND t.task_id=? AND t.attempt=1",
            params![owner, d.space, d.id],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    Ok(bind(base, &record::parse(&route)?))
}

fn refs(d: &Draft) -> Result<Vec<(&str, &str)>> {
    if d.knowledge.len() > 5 || !matches!(d.executor.as_deref().unwrap_or("tool"), "tool" | "skill")
    {
        return Err(INVALID);
    }
    let mut seen = std::collections::HashSet::new();
    d.knowledge
        .iter()
        .map(|s| {
            let (mode, seal) = s.split_once(':').ok_or(INVALID)?;
            if !matches!(mode, "fixed" | "current" | "optional")
                || !crate::local_tasks::hex(seal, 64)
                || !seen.insert(seal)
            {
                return Err(INVALID);
            }
            Ok((mode, seal))
        })
        .collect()
}

mod snapshot;
pub(in crate::local_tasks::store) use snapshot::Visibility;

enum Source<'a> {
    Local(&'a Connection),
    // Missing Studio is a final answer. Never open another database here.
    Snapshot(Option<(&'a crate::studio::library::Versions, &'a str)>),
}

fn lookup(
    source: Source<'_>,
    space: &str,
    refs: &[(&str, &str)],
    route: &mut Value,
    frozen: bool,
) -> Result<Vec<Option<Value>>> {
    if refs.is_empty() {
        return Ok(vec![]);
    }
    let pinned = if frozen {
        let keys = route["knowledge"]
            .as_array()
            .ok_or(DENIED)?
            .iter()
            .map(|item| item["id"].as_i64().ok_or(DENIED))
            .collect::<Result<Vec<_>>>()?;
        if keys.is_empty() {
            return Ok(vec![None; refs.len()]);
        }
        Some(keys)
    } else {
        None
    };
    let seals = refs
        .iter()
        .map(|&(mode, seal)| (seal, mode == "fixed"))
        .collect::<Vec<_>>();
    match source {
        Source::Snapshot(Some((versions, library)))
            if frozen && route["knowledgeLibrary"] == library =>
        {
            versions.resolve(space, &seals, pinned.as_deref())
        }
        Source::Snapshot(_) => return Err(DENIED),
        Source::Local(db) => {
            let (source, library) = transition::studio(db)?;
            if !frozen {
                route["knowledgeLibrary"] = json!(library);
            } else if route["knowledgeLibrary"] != library {
                return Err(DENIED);
            }
            crate::studio::library::resolve_versions(&source, space, &seals, pinned.as_deref())
        }
    }
    .map_err(|_| DENIED)
}

pub(super) fn select(
    db: &Connection,
    owner: &str,
    d: &Draft,
    route: &mut Value,
    previous: Option<&Value>,
) -> Result<()> {
    if !bots::learning::enabled(db)? {
        return Err(DENIED);
    }
    let refs = refs(d)?;
    // Only replays of this execution use its pinned IDs. An amendment is
    // resolved once against live entries, then restricted by the old grant
    // before charging bytes. Never look up a second time in a trimmed array.
    let mut items = lookup(
        Source::Local(db),
        &d.space,
        &refs,
        route,
        previous.is_some(),
    )?;
    let prior;
    let ceiling = match previous {
        Some(frozen) => Some(frozen),
        None => {
            prior = prior_policy(db, owner, d, route)?;
            prior.as_ref()
        }
    };
    let mut policy = Vec::new();
    for (i, &(mode, _)) in refs.iter().enumerate() {
        let mut status = "used";
        if let Some(prev) = ceiling {
            if prev[i]["mode"] != mode {
                return Err(DENIED);
            }
            status = prev[i]["status"].as_str().ok_or(DENIED)?;
            if status != "used" {
                if mode != "optional" || !matches!(status, "unavailable" | "capacity") {
                    return Err(DENIED);
                }
                items[i] = None;
            }
        }
        policy.push(json!({"mode":mode,"status":status}));
    }
    // Charge the exact UTF-8 JSON array, reserving required entries first.
    // Preserve the user's original order in both the material and the status list.
    let mut remaining = capacity(db, owner, &d.space)?.1;
    let mut first = true;
    for optional in [false, true] {
        for (i, &(mode, _)) in refs.iter().enumerate() {
            if (mode == "optional") != optional || policy[i]["status"] != "used" {
                continue;
            }
            if let Some(item) = &items[i] {
                let cost = item.to_string().len() as i64 + if first { 2 } else { 1 };
                if cost <= remaining {
                    first = false;
                    remaining -= cost;
                    continue;
                }
                policy[i]["status"] = json!("capacity");
                items[i] = None;
            } else {
                policy[i]["status"] = json!("unavailable");
            }
            if !optional {
                return Err(REQUIRED);
            }
        }
    }
    route["knowledge"] = json!(items.into_iter().flatten().collect::<Vec<_>>());
    route["knowledgePolicy"] = json!(policy);
    Ok(())
}

fn decision(db: &Connection, owner: &str, space: &str, execution: &str) -> Result<Option<Value>> {
    let id = digest(&("knowledge.used", execution));
    let raw:Option<String>=db.query_row(
        "SELECT payload_json FROM feedback_events WHERE owner_id=? AND space_id=? AND event_id=?
         AND event_type='knowledge.used' AND privacy_mode='local_only'",
        params![owner,space,id],|r|r.get(0)
    ).optional().map_err(db_error)?;
    raw.map(|s| record::parse(&s)).transpose()
}

// No prose in the claim journal. Every item is indexed by the ordered,
// sealed request in execution_routes, including skipped optional inputs.
pub(super) fn claim(
    db: &Connection,
    owner: &str,
    d: &Draft,
    execution: &str,
    route: &Value,
) -> Result<()> {
    if !tagged(d) {
        return Ok(());
    }
    if !bots::learning::enabled(db)? {
        return Err(DENIED);
    }
    let id = digest(&("knowledge.used", execution));
    let payload = json!({"policy":route["knowledgePolicy"],"hash":digest(&route["knowledge"])});
    db.execute("INSERT INTO feedback_events(owner_id,space_id,event_id,task_id,event_type,payload_json,privacy_mode,scope_json)
        VALUES(?,?,?,?,'knowledge.used',?,'local_only',?)",params![owner,d.space,id,d.id,payload.to_string(),scope(owner,&d.space,json!([])).to_string()]).map_err(db_error)?;
    Ok(())
}

// A revised goal gets a new execution key, never an expanded grant.
// Re-apply the prior claim (or preview if unclaimed) before freezing again.
fn prior_policy(db: &Connection, owner: &str, d: &Draft, route: &Value) -> Result<Option<Value>> {
    let previous:Option<(String,String)>=db.query_row(
        "SELECT e.execution_id,e.route FROM task_runs r JOIN execution_routes e USING(execution_id)
         WHERE r.owner_id=? AND r.space_id=? AND r.task_id=? ORDER BY r.attempt DESC LIMIT 1",
        params![owner,d.space,d.id],|r|Ok((r.get(0)?,r.get(1)?))
    ).optional().map_err(db_error)?;
    if let Some((key, raw)) = previous {
        let old = record::parse(&raw)?;
        if old["knowledgeLibrary"] != route["knowledgeLibrary"] {
            return Err(STALE);
        }
        let ceiling = match decision(db, owner, &d.space, &key)? {
            Some(facts) => facts["policy"].clone(),
            None => old["knowledgePolicy"].clone(),
        };
        if ceiling.as_array().map(Vec::len) != Some(d.knowledge.len()) {
            return Err(DENIED);
        }
        return Ok(Some(ceiling));
    }
    Ok(None)
}

fn verify_claim(facts: &Value, route: &Value) -> Result<()> {
    if facts["policy"] != route["knowledgePolicy"] || facts["hash"] != digest(&route["knowledge"]) {
        return Err(DENIED);
    }
    Ok(())
}

pub(super) fn pinned(
    executors: Executors,
    db: &Connection,
    owner: &str,
    d: &Draft,
    key: &str,
) -> Result<Value> {
    let (raw, hash): (String, String) = db
        .query_row(
            "SELECT route,fingerprint FROM execution_routes WHERE execution_id=?",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(db_error)?;
    let frozen = record::parse(&raw)?;
    let (revision, profile) = profile(db, owner, &d.space)?;
    let mut route = build(executors, d, &profile, revision)?;
    if let Some(v) = turn(db, owner, d)? {
        route["turn"] = v
    }
    route["knowledgeLibrary"] = frozen["knowledgeLibrary"].clone();
    route["knowledge"] = frozen["knowledge"].clone();
    route["knowledgePolicy"] = frozen["knowledgePolicy"].clone();
    if hash != digest(&(d, &route)) {
        return Err(STALE);
    }
    let actual = decision(db, owner, &d.space, key)?;
    let previous = actual
        .as_ref()
        .map(|a| &a["policy"])
        .unwrap_or(&frozen["knowledgePolicy"]);
    select(db, owner, d, &mut route, Some(previous))?;
    if let Some(a) = actual {
        verify_claim(&a, &route)?
    }
    Ok(route)
}

// A historical read verifies content rights independently of today's byte
// budget. A smaller future budget must not rewrite a receipt retroactively.
fn historical(source: Source<'_>, space: &str, route: &mut Value, used: &Value) -> Result<()> {
    let frozen = route["knowledge"].clone();
    let entries = frozen.as_array().ok_or(DENIED)?;
    let original = route["knowledgePolicy"].clone();
    let policy = original.as_array().ok_or(DENIED)?;
    let mut entries = entries.iter();
    let mut refs = Vec::new();
    for (i, p) in policy.iter().enumerate() {
        if p["status"] == "used" {
            let item = entries.next().ok_or(DENIED)?;
            if used["policy"][i]["status"] == "used" {
                refs.push((
                    p["mode"].as_str().ok_or(DENIED)?,
                    item["seal"].as_str().ok_or(DENIED)?,
                ));
            }
        }
    }
    let actual = lookup(source, space, &refs, route, true)?
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or(DENIED)?;
    route["knowledge"] = json!(actual);
    route["knowledgePolicy"] = used["policy"].clone();
    verify_claim(used, route)
}

pub(in crate::local_tasks::store) fn show(
    db: &Connection,
    owner: &str,
    d: &Draft,
    key: &str,
    route: &mut Value,
) -> Result<()> {
    if !tagged(d) {
        return Ok(());
    }
    if let Some(used) = decision(db, owner, &d.space, key)? {
        historical(Source::Local(db), &d.space, route, &used)?;
        route
            .as_object_mut()
            .ok_or(DENIED)?
            .remove("knowledgeLibrary");
        return Ok(());
    }
    let prev = route["knowledgePolicy"].clone();
    if select(db, owner, d, route, Some(&prev)).is_err() {
        route["knowledge"] = json!([]);
        route["knowledgeBlocked"] = json!(true);
        route
            .as_object_mut()
            .ok_or(DENIED)?
            .remove("knowledgePolicy");
    }
    route
        .as_object_mut()
        .ok_or(DENIED)?
        .remove("knowledgeLibrary");
    Ok(())
}

const COMPLETED: &str = "SELECT e.execution_id,e.route,r.space_id,r.task_id FROM task_runs r
    JOIN execution_routes e USING(execution_id)
    JOIN task_units u ON u.execution_id=r.execution_id AND u.ordinal=1
    WHERE r.owner_id=? AND u.state='completed' AND json_type(e.route,'$.knowledgePolicy')='array'";

pub(in crate::local_tasks::store) fn readable(
    db: &Connection,
    owner: &str,
    space: &str,
    task: &str,
) -> Result<()> {
    if !bots::learning::installed(db)? {
        return Ok(());
    }
    let mut stmt = db
        .prepare_cached(&format!("{COMPLETED} AND r.space_id=? AND r.task_id=?"))
        .map_err(db_error)?;
    let mut rows = stmt.query([owner, space, task]).map_err(db_error)?;
    while let Some(row) = rows.next().map_err(db_error)? {
        let key: String = row.get(0).map_err(db_error)?;
        let mut route = record::parse(&row.get::<_, String>(1).map_err(db_error)?)?;
        let used = decision(db, owner, space, &key)?.ok_or(DENIED)?;
        historical(Source::Local(db), space, &mut route, &used)?;
    }
    Ok(())
}
