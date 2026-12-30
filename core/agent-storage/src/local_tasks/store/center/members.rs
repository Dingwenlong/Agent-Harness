use super::*;

// The project rail is neither a second cockpit nor a filtered first page.
// Fold all authorized roots before paging, retaining one representative per
// member. The page already puts attention before active work before history.
pub(super) fn summarize(page: &mut page::Page) -> Result<()> {
    let mut seen = HashSet::new();
    let mut tasks = HashSet::new();
    let mut rows = Vec::new();
    let mut omitted = Vec::new();
    for r in page.rows.drain(..) {
        let Some(bot) = r.get("bot") else {
            continue;
        };
        if !tasks.insert(r["id"].as_str().ok_or(DENIED)?.to_owned()) {
            return Err(DENIED);
        }
        if seen.insert(bot["id"].as_str().ok_or(DENIED)?.to_owned()) {
            rows.push(r);
        } else {
            omitted.push(r);
        }
    }
    if rows.len() > PAGE {
        page.partial = true;
    }
    if !page.partial {
        // Keep non-displayed work in the seal, not in the project watermarks
        // used to recheck unrelated concurrent commits.
        if !omitted.is_empty() {
            let first = rows.first_mut().ok_or(DENIED)?;
            first["version"] = json!([first["version"], digest(&omitted)]);
        }
        page.rows = rows;
    }
    Ok(())
}

// Read model roots in the same WAL snapshot as local roots. Attribution
// below may only annotate those visible roots, never create rows or grant
// the renderer capabilities. The host replaces locators with page aliases.
pub(super) fn collect(
    page: &mut page::Page,
    reader: &Reader,
    db: &Connection,
    space: Option<&str>,
) -> Result<()> {
    let owner = &reader.owner;
    // Both projections INNER JOIN assignment. Check only for absence in
    // this exact snapshot. A positive result never establishes visibility.
    // NULL = no assignment, false = local only, true = at least one model.
    let model: Option<bool> = db
        .query_row(
            "SELECT max(kind='bot_model') FROM assignment
             WHERE owner_id=?1 AND (?2 IS NULL OR space_id=?2)",
            params![owner, space],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if model == Some(true) {
        model::collect(page, reader, db, space)?;
    }
    let mut visible = HashMap::new();
    for row in &mut page.rows {
        if row["kind"] == "task" || row["kind"] == "bot_model" {
            let key = (
                row["space"].as_str().ok_or(DENIED)?.to_owned(),
                row["id"].as_str().ok_or(DENIED)?.to_owned(),
            );
            if visible.insert(key, row).is_some() {
                return Err(DENIED);
            }
        }
    }
    if model.is_none() || visible.is_empty() {
        return Ok(());
    }
    let mut query = db
        .prepare_cached(include_str!("members.sql"))
        .map_err(db_error)?;
    let mut members = query.query(params![owner, space]).map_err(db_error)?;
    while let Some(r) = members.next().map_err(db_error)? {
        let key: Key = (r.get(0).map_err(db_error)?, r.get(1).map_err(db_error)?);
        let Some(row) = visible.get_mut(&key) else {
            continue;
        };
        let sid: String = r.get(2).map_err(db_error)?;
        let id: String = r.get(3).map_err(db_error)?;
        let label: String = r.get(4).map_err(db_error)?;
        let kind: String = r.get(6).map_err(db_error)?;
        if row["session"] != sid
            || row["kind"] != (if kind == "local" { "task" } else { "bot_model" })
            || row.get("bot").is_some()
            || !valid_id(&id)
            || label.trim().is_empty()
            || label.chars().count() > 64
            || label.chars().any(char::is_control)
        {
            return Err(DENIED);
        }
        row["bot"] = json!({"space":key.0,"id":id,"label":label});
        // Page::finish includes both parts in its fingerprint, then omits
        // version entirely. No assignment, run or control key crosses IPC.
        row["version"] = json!([row["version"], r.get::<_, String>(5).map_err(db_error)?]);
    }
    Ok(())
}

#[cfg(test)]
pub(in crate::local_tasks::store) fn assert_local_member(
    store: &Store,
    space: &str,
    task: &str,
    bot: &str,
) {
    let reader = store.center_reader().unwrap();
    let read = |input: Value| {
        reader
            .page(serde_json::from_value(input).unwrap())
            .unwrap()
            .0
    };
    let mut input = json!({"source":"all","space":space,"mode":"all","group":"all","query":""});
    let plain = read(input.clone());
    input["bots"] = json!(true);
    let page = read(input.clone());
    let mut rail = input.clone();
    rail["rail"] = json!(true);
    let sidebar = read(rail.clone());
    assert_eq!(sidebar["rows"].as_array().unwrap().len(), 1);
    assert_eq!(sidebar["rows"][0]["bot"]["id"], bot);
    assert_ne!(sidebar["snapshot"], page["snapshot"]);
    assert_eq!(sidebar["scopes"].as_array().unwrap().len(), 1);
    for (field, value) in [
        ("space", Value::Null),
        ("query", json!("x")),
        ("bots", json!(false)),
        ("group", json!("active")),
        ("cursor", json!({"snapshot":sidebar["snapshot"],"offset":0})),
    ] {
        let mut forged = rail.clone();
        forged[field] = value;
        assert_eq!(
            reader.page(serde_json::from_value(forged).unwrap()).err(),
            Some(INVALID)
        );
    }
    assert_eq!(page["counts"], plain["counts"]);
    assert_ne!(page["snapshot"], plain["snapshot"]);
    assert!(plain["rows"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r.get("bot").is_none()));
    let mut members = page["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["id"] == task && r["space"] == space);
    let row = members.next().unwrap();
    assert!(members.next().is_none());
    assert_eq!(row["bot"]["id"], bot);
    assert_eq!(row["bot"]["space"], space);
    assert!(!row["bot"]["label"].as_str().unwrap().is_empty());
    assert!(row.get("version").is_none());
    input["resolve"] = json!({"snapshot":page["snapshot"],"space":space,"id":task,"kind":"task"});
    let resolved = read(input);
    assert_eq!(resolved["id"], task);
    assert!(resolved.get("bot").is_none());
}
