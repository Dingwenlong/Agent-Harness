//! The model branch shares the dispatch reader's content checks. It runs
//! before filtering, grouping and paging, in the same snapshot as local roots.
use super::*;

// Read only after the original page and current scope have both matched.
// Neither this object nor any account, answer or credential is list data.
pub(in crate::local_tasks::store) fn receipt(
    db: &Connection,
    owner: &str,
    space: &str,
    id: &str,
) -> Result<Value> {
    let (model,provider,billing,version,meter,attempts):(String,String,String,i64,String,i64)=db.query_row(
        "SELECT i.model,json_extract(a.route,'$.provider'),json_extract(a.route,'$.billing'),
             a.version,json_extract(a.route,'$.meter'),
             (SELECT count(*) FROM assignment_attempt x WHERE x.owner_id=a.owner_id
              AND x.space_id=a.space_id AND x.assignment_id=a.assignment_id AND x.execution_key=a.task_id
              AND x.call_kind=CASE json_extract(a.route,'$.meter') WHEN 'single' THEN 'single' ELSE 'round' END)
         FROM bot_model_status s JOIN assignment a USING(owner_id,space_id,task_id,session_id,run_id,assignment_id)
         JOIN personal_inference i USING(owner_id,space_id,task_id)
         WHERE s.owner_id=? AND s.space_id=? AND s.task_id=? AND i.model=json_extract(a.route,'$.model')
            AND i.config_revision=json_extract(a.route,'$.config_revision')",
        [owner,space,id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?)))
        .optional().map_err(db_error)?.ok_or(DENIED)?;
    if !model
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        || model.len() > 128
        || model.contains("//")
        || model.contains("..")
        || model.contains(":/")
        || !model
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.:/-".contains(&c))
        || !(1..=9_007_199_254_740_991).contains(&version)
        || !matches!(
            (
                meter.as_str(),
                billing.as_str(),
                provider.as_str(),
                attempts
            ),
            ("single", "chatgpt_plan", "openai", 1)
                | (
                    "rounds",
                    "api_project",
                    "openai" | "anthropic" | "google" | "deepseek",
                    0..=6
                )
        )
    {
        return Err(DENIED);
    }
    Ok(
        json!({"model":model,"provider":provider,"billing":billing,"version":version,"attempts":attempts}),
    )
}

pub(super) fn collect(
    page: &mut page::Page,
    reader: &Reader,
    db: &Connection,
    space: Option<&str>,
) -> Result<()> {
    let owner = &reader.owner;
    let mut stmt = db
        .prepare_cached(dispatch::model::SELECT)
        .map_err(db_error)?;
    let mut records = stmt
        .query(params![owner, space, Option::<&str>::None])
        .map_err(db_error)?;
    while let Some(r) = records.next().map_err(db_error)? {
        let space: String = r.get("space_id").map_err(db_error)?;
        if !page.in_scope(&space) {
            continue;
        }
        let id: String = r.get("task_id").map_err(db_error)?;
        let run: String = r.get("run_id").map_err(db_error)?;
        let mut row = dispatch::model::project(r).map_err(db_error)?;
        if row["state"] == "running" {
            page.needs_lease_check = true;
            if !reader
                .leases
                .as_ref()
                .is_some_and(|l| l.owns(owner, &space, &id, &run))
            {
                // An old in-flight reservation is not proof of a live worker.
                row["dispatchStage"] = json!("reconcile");
            }
        }
        let (group, stage) = console::phase(&row);
        let single = r.get::<_, String>("meter").map_err(db_error)? == "single";
        let done = if single {
            i64::from(r.get::<_, String>("status").map_err(db_error)? == "completed")
        } else {
            r.get::<_, i64>("settled").map_err(db_error)?
        };
        let title = console::label(&row, &id, owner, &space)?;
        // Keep the usage and execution seal local. API limits count attempts,
        // not planned steps, so there is no estimated denominator.
        page.rows.push(json!({
            "kind":"bot_model","id":id,"space":space,"session":row["session"],
            "mode":"work","title":title,"created":r.get::<_,i64>("created_at_ms").map_err(db_error)?,
            "revision":row["revision"],"state":row["state"],"action":"model","outcome":row["outcome"],
            "group":group,"stage":stage,"legacyStatus":if stage=="acceptance"{"pending"}else{roots::legacy(&row)?},
            "invalidated":false,"withdrawn":false,"boards":[],"detached":false,
            "version":r.get::<_,String>("seal").map_err(db_error)?,
            "done":done,"total":single.then_some(1),
        }));
    }
    Ok(())
}
