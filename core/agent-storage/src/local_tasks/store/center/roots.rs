use super::*;

pub(super) fn legacy(row: &Value) -> Result<&str> {
    let state = row["state"].as_str().ok_or(DENIED)?;
    let outcome = row["outcome"].as_str().ok_or(DENIED)?;
    Ok(if row["withdrawn"] == true {
        "withdrawn"
    } else if row["invalidated"] == true
        && state == "completed"
        && matches!(outcome, "pending" | "accepted")
    {
        "invalidated"
    } else if state == "needs_review" {
        "needs_review"
    } else if row["paused"] == 1 {
        "paused"
    } else if row["awaitingReceipt"] == true {
        "receipt"
    } else if state == "completed" {
        if outcome == "inconclusive" {
            "needs_review"
        } else {
            outcome
        }
    } else {
        state
    })
}

fn saved(owner: &str, p: &plans::Saved) -> Result<Value> {
    let goal = json!({"goal":p.goal,"action":p.action});
    let mode = if matches!(p.action.as_str(), "checklist" | "report") {
        "work"
    } else {
        "coding"
    };
    Ok(
        json!({"kind":"plan","id":p.id,"space":p.space,"session":p.session,"version":p.reference,
        "title":console::label(&goal,&p.id,owner,&p.space)?,"action":p.action,"mode":mode,
        "group":"attention","stage":"plan","outcome":"pending","legacyStatus":"plan",
        "created":p.created,"invalidated":false,"withdrawn":false,"boards":[],"detached":false}),
    )
}

pub(super) fn collect(
    page: &mut page::Page,
    reader: &Reader,
    db: &Connection,
    input: &Request,
    studio: Option<(&Connection, &str)>,
) -> Result<()> {
    let owner = &reader.owner;
    let mut saved_roots = HashMap::new();
    for p in plans::saved(db, owner, input.space.as_deref())? {
        if !page.projects.contains_key(&p.space) {
            continue;
        }
        if p.submitted.is_none() {
            page.rows.push(saved(owner, &p)?);
        } else {
            saved_roots.insert((p.space.clone(), p.id.clone()), p);
        }
    }
    let rights = links::load(page, owner, db, studio, &saved_roots)?;
    let waiting = reader
        .run
        .as_ref()
        .map(|r| r.waiting(db, owner))
        .transpose()?
        .unwrap_or(false);
    let active: HashSet<_> = reader
        .workers
        .iter()
        .map(|(space, key, _)| (space, key))
        .collect();
    let mut stmt = db
        .prepare_cached(include_str!("roots.sql"))
        .map_err(db_error)?;
    let mut q = stmt.query(params![owner, input.space]).map_err(db_error)?;
    while let Some(r) = q.next().map_err(db_error)? {
        let mut row = record::parse(&r.get::<_, String>(0).map_err(db_error)?)?;
        let space = row["space"].as_str().ok_or(DENIED)?.to_owned();
        let id = row["id"].as_str().ok_or(DENIED)?.to_owned();
        let key = (space.clone(), id.clone());
        if !page.projects.contains_key(&space) || !valid_id(&id) || rights.hidden(&key) {
            continue;
        }
        let session: String = r.get(1).map_err(db_error)?;
        if let Some(reference) = r.get::<_, Option<String>>(2).map_err(db_error)? {
            let submit: String = r.get(3).map_err(db_error)?;
            if !saved_roots.get(&key).is_some_and(|p| {
                p.session == session
                    && p.reference == reference
                    && p.submitted.as_ref() == Some(&submit)
            }) {
                continue;
            }
            let live = reader
                .run
                .as_ref()
                .is_some_and(|run| run.space == space && run.id == id && run.binding == submit);
            if live && waiting && row["state"] == "needs_review" {
                row["state"] = json!("running");
                row["awaitingReceipt"] = json!(true);
            } else if !live && row["state"] == "running" {
                row["state"] = json!("needs_review");
            }
        } else if r.get::<_, bool>(12).map_err(db_error)? {
            continue;
        } else if row["state"] == "needs_review"
            && row["managed"] == 1
            && r.get::<_, Option<String>>(9)
                .map_err(db_error)?
                .is_some_and(|k| active.contains(&(&space, &k)))
        {
            row["state"] = json!("running");
        }
        if let Some(expires) = r.get::<_, Option<i64>>(10).map_err(db_error)? {
            if expires > page.at {
                page.boundary = page.boundary.min(expires);
            }
        }
        row["invalidated"] = json!(rights.invalid.contains(&key));
        row["withdrawn"] = json!(r.get::<_, bool>(11).map_err(db_error)?);
        let old_status = legacy(&row)?.to_owned();
        console::dispatch_phase(r, &mut row)?;
        if let Some(run) = r.get::<_, Option<String>>(13).map_err(db_error)? {
            if matches!(row["state"].as_str(), Some("queued" | "needs_review"))
                && row["paused"] != 1
            {
                // A live lease may outlast a worker. It cannot explain a
                // dispatched effect, nor can an observer keep it alive.
                // Lease-only changes have no CTSK watermark: use C1a here.
                page.needs_lease_check = true;
                let owned = reader
                    .leases
                    .as_ref()
                    .map(|a| a.owns(owner, &space, &id, &dispatch::task_run_key(1, &run)));
                if owned != Some(true) {
                    let clean = owned == Some(false)
                        && reader.absent
                        && row["invalidated"] == false
                        && row["withdrawn"] == false
                        && row["action"] == "checklist"
                        && row["mode"] == "work"
                        && (row["state"] == "queued"
                            || r.get::<_, Option<String>>(9).map_err(db_error)?.as_deref()
                                == Some(&run))
                        && digest(&(owner, &space, &id, "local", 1i64)) == run
                        && r.get::<_, bool>(14).map_err(db_error)?;
                    row["state"] = json!("needs_review");
                    row["dispatchStage"] = json!(if !clean {
                        "reconcile"
                    } else if r.get::<_, bool>("dispatch_held").map_err(db_error)? {
                        "paused"
                    } else {
                        "awaiting_takeover"
                    });
                }
            }
        }
        let (group, stage) = console::phase(&row);
        let title = console::label(&row, &id, owner, &space)?;
        page.rows.push(json!({
            "kind":"task","id":id,"space":space,"session":session,"title":title,"mode":row["mode"],
            "created":row["created"],"revision":row["revision"],"attempt":row["attempt"],"state":row["state"],
            "action":row["action"],"outcome":row["outcome"],"group":group,"stage":stage,
            "legacyStatus":old_status,"invalidated":row["invalidated"],"withdrawn":row["withdrawn"],
            "boards":rights.pins.get(&key).cloned().unwrap_or_default(),"detached":rights.detached.contains(&key),
            "version":r.get::<_,String>(6).map_err(db_error)?,
            "done":r.get::<_,i64>(4).map_err(db_error)?,"total":r.get::<_,Option<i64>>(5).map_err(db_error)?,
        }));
    }
    Ok(())
}
