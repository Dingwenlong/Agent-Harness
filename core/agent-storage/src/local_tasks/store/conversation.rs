//! Narrow, read-only views. No historical drafts, raw evidence or model messages.
use super::*;

#[derive(serde::Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct TextRange {
    pub(super) session: String,
    pub(super) position: i64,
    pub(super) version: i64,
    pub(super) role: String,
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) digest: Option<String>,
}

fn turn(
    db: &Connection,
    owner: &str,
    space: &str,
    session: &str,
    pos: i64,
    version: i64,
) -> Result<(String, String, Option<String>)> {
    let (current, goal, response, task): (i64, String, String, Option<String>) = db
        .query_row(
            "SELECT version,goal,response,bound_task FROM linked_turns
         WHERE owner_id=? AND space_id=? AND session_id=? AND position=?
         ORDER BY version DESC LIMIT 1",
            params![owner, space, session, pos],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(db_error)?
        .ok_or(DENIED)?;
    if current != version {
        return Err(STALE);
    }
    Ok((goal, response, task))
}

pub(super) fn source_excerpt(
    db: &Connection,
    owner: &str,
    space: &str,
    r: &TextRange,
) -> Result<Value> {
    if !valid_id(&r.session) || r.start >= r.end || r.end - r.start > 4096 {
        return Err(INVALID);
    }
    db.query_row(
        "SELECT 1 FROM visible_sessions WHERE owner_id=? AND space_id=? AND session_id=? AND archived=0",
        [owner,space,&r.session], |_|Ok(()),
    ).optional().map_err(db_error)?.ok_or(DENIED)?;
    let (goal, response, task) = turn(db, owner, space, &r.session, r.position, r.version)?;
    if let Some(id) = &task {
        outcomes::readable(db, owner, space, id)?;
        let mut state = lifecycle::status(db, owner, space, id)?;
        outcomes::annotate(db, owner, space, id, &mut state)?;
        if state["invalidated"] == true || state["withdrawn"] == true {
            return Err(DENIED);
        }
    }
    let body = match r.role.as_str() {
        "user" => goal,
        "assistant" if task.is_none() => response,
        _ => return Err(DENIED),
    };
    // DOM Range offsets are UTF-16 code units. Reject a split surrogate pair.
    let units: Vec<_> = body.encode_utf16().collect();
    let text =
        String::from_utf16(units.get(r.start..r.end).ok_or(INVALID)?).map_err(|_| INVALID)?;
    if text.trim().is_empty() {
        return Err(INVALID);
    }
    let hash = digest(&(
        owner, space, &r.session, r.position, r.version, &r.role, r.start, r.end, &body,
    ));
    if r.digest.as_ref().is_some_and(|h| h != &hash) {
        return Err(STALE);
    }
    Ok(json!({"text":text,"digest":hash,"bound":task.is_some()}))
}

fn excerpt(db: &Connection, owner: &str, space: &str, r: &TextRange) -> Result<Value> {
    let mut item = source_excerpt(db, owner, space, r)?;
    sessions::check_labels(db, owner, space, &r.session)?;
    let title:String=db.query_row("SELECT title FROM visible_sessions WHERE owner_id=? AND space_id=? AND session_id=? AND archived=0",
        [owner,space,&r.session],|row|row.get(0)).optional().map_err(db_error)?.ok_or(DENIED)?;
    item["title"] = json!(title);
    Ok(item)
}

impl Store {
    pub fn excerpts(&self, space: &str, session: &str, ranges: &[TextRange]) -> Result<Value> {
        if ranges.len() > 16 {
            return Err(INVALID);
        }
        let db = self.db.unchecked_transaction().map_err(db_error)?;
        home(&db, &self.owner)?;
        transition::authorize(&db, &self.owner, space)?;
        sessions::head(&db, &self.owner, space, session)?;
        let mut result = Vec::new();
        for range in ranges {
            result.push(match excerpt(&db, &self.owner, space, range) {
                Ok(item) => item,
                Err(DENIED | STALE | INVALID) => Value::Null,
                Err(error) => return Err(error),
            });
        }
        Ok(Value::Array(result))
    }

    // A task detail can read its own history. An inline message must also
    // match the exact active turn, including its current revision.
    pub fn execution(
        &self,
        space: &str,
        session: &str,
        id: &str,
        message: Option<(i64, i64)>,
        records: bool,
    ) -> Result<Value> {
        self.execution_read(space, session, id, message, records, false)
            .map(|(row, _)| row)
    }

    pub fn execution_read(
        &self,
        space: &str,
        session: &str,
        id: &str,
        message: Option<(i64, i64)>,
        records: bool,
        watch: bool,
    ) -> Result<(Value, Option<events::Watch>)> {
        let owner = &self.owner;
        let live = self.console_lifetimes(space);
        let active = self.workers.live_keys();
        let db = self.db.unchecked_transaction().map_err(db_error)?;
        transition::authorize(&db, owner, space)?;
        if let Some((pos,version)) = message {
            sessions::head(&db,owner,space,session)?;
            if turn(&db,owner,space,session,pos,version)?.2.as_deref() != Some(id) {
                return Err(DENIED);
            }
        } else if !db.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE owner_id=? AND space_id=? AND session_id=? AND task_id=?)",
            [owner,space,session,id],|r| r.get::<_,bool>(0)).map_err(db_error)? {
            return Err(DENIED);
        }
        let mut row = lifecycle::status(&db, owner, space, id)?;
        self.project_root(&db, &mut row, &active, true)?;
        let steps = console::steps(&db, owner, space, &row)?;
        let mut attempts = Vec::new();
        if records {
            let mut query = db.prepare(
                "SELECT r.attempt,r.version,j.state,a.state,j.result_hash IS NOT NULL
                 FROM task_runs r JOIN tool_journal j USING(execution_id,owner_id,space_id,task_id,session_id)
                 JOIN approvals a USING(execution_id,owner_id,space_id)
                 WHERE r.owner_id=? AND r.space_id=? AND r.task_id=? AND j.privacy_mode='local_only'
                 ORDER BY r.attempt").map_err(db_error)?;
            let mut rows = query.query([owner, space, id]).map_err(db_error)?;
            while let Some(r) = rows.next().map_err(db_error)? {
                attempts.push(json!({"attempt":r.get::<_,i64>(0).map_err(db_error)?,
                    "version":r.get::<_,i64>(1).map_err(db_error)?,
                    "state":r.get::<_,String>(2).map_err(db_error)?,
                    "approval":r.get::<_,String>(3).map_err(db_error)?,
                    "result":r.get::<_,bool>(4).map_err(db_error)?}));
            }
        }
        dispatch::annotate(&db, owner, space, id, &mut row)?;
        self.annotate_recovery(&db, &mut row)?;
        let stage = console::phase(&row).1;
        let mut subscription = None;
        if watch
            && matches!(
                stage,
                "queued"
                    | "running"
                    | "receipt"
                    | "pausing"
                    | "paused"
                    | "editing"
                    | "awaiting_takeover"
            )
        {
            if let Some(mark) = events::Head::read(&db, owner, space)? {
                let at = db
                    .query_row(
                        "SELECT CAST(unixepoch('subsec')*1000 AS INTEGER)",
                        [],
                        |r| r.get(0),
                    )
                    .map_err(db_error)?;
                let w = events::Watch::new(self, space, mark, at, vec![id.into()], live, Some(id))?;
                w.check(&db)?;
                subscription = Some(w)
            }
        }
        Ok((
            json!({"stage":stage,"dispatch":self.dispatch_view(&db,space,id,&row)?,"revision":row["revision"],
            "attempt":row["attempt"],"outcome":row["outcome"],"withdrawn":row["withdrawn"]==true,
            "invalidated":row["invalidated"]==true,"failure":console::failure(&row["reason"]),
            "steps":steps,"attempts":attempts,"dynamic":row["planTask"]==1}),
            subscription,
        ))
    }
}
