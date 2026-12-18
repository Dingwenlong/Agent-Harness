//! Owner-scoped local conversations. Drafts and turns cannot authorize execution.
use super::*;
use crate::local_tasks::Source;
use agent_proto::workspace::valid_target;

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::local_tasks) struct SessionWrite {
    space: String,
    id: String,
    generation: i64,
    goal: String,
    model: String,
    kind: String,
    sources: Vec<Source>,
    message: Option<Message>,
}
#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Message {
    goal: String,
    response: String,
    edit: bool,
    #[serde(default)]
    separate: bool,
}

pub(super) fn check_bindings(db: &Connection, owner: &str) -> Result<()> {
    let missing: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions s LEFT JOIN session_heads h
        USING(owner_id,space_id,session_id) WHERE h.session_id IS NULL)",
            [],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if missing {
        return Err(DENIED);
    }
    let mut q=db.prepare("SELECT s.space_id,h.session_id FROM spaces s LEFT JOIN session_heads h
        ON s.owner_id=h.owner_id AND s.space_id=h.space_id AND h.first_session=1 WHERE s.owner_id=?").map_err(db_error)?;
    let mut rows = q.query([owner]).map_err(db_error)?;
    while let Some(r) = rows.next().map_err(db_error)? {
        let space: String = r.get(0).map_err(db_error)?;
        if !valid_id(&space) || r.get::<_, String>(1).map_err(|_| DENIED)? != session(owner, &space)
        {
            return Err(DENIED);
        }
    }
    Ok(())
}

pub(super) fn upgrade(db: &Connection, owner: &str) -> Result<()> {
    // Inside the same IMMEDIATE transaction as the v1 schema and owner checks.
    let mut q=db.prepare("SELECT w.space_id,s.session_id FROM spaces w LEFT JOIN local_spaces s USING(owner_id,space_id)").map_err(db_error)?;
    let mut rows = q.query([]).map_err(db_error)?;
    while let Some(r) = rows.next().map_err(db_error)? {
        let space: String = r.get(0).map_err(db_error)?;
        if !valid_id(&space) || r.get::<_, String>(1).map_err(|_| DENIED)? != session(owner, &space)
        {
            return Err(DENIED);
        }
    }
    drop(rows);
    drop(q);
    db.execute_batch(SESSIONS).map_err(db_error)?;
    let complete: bool = db
        .query_row(
            "SELECT (SELECT count(*) FROM tasks WHERE state='completed')=
        (SELECT count(*) FROM visible_entries)",
            [],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if !complete {
        return Err(DENIED);
    }
    // Do not manufacture successful results for unfinished legacy executions.
    let mut q=db.prepare("SELECT e.space_id,e.task_id,e.draft FROM local_entries e
        JOIN messages m ON m.owner_id=e.owner_id AND m.space_id=e.space_id AND m.message_id=json_extract(e.grant_json,'$.input')
        WHERE e.owner_id=? ORDER BY e.created_at_ms,m.ordinal").map_err(db_error)?;
    let mut rows = q.query([owner]).map_err(db_error)?;
    while let Some(r) = rows.next().map_err(db_error)? {
        let field = |n| r.get::<_, String>(n).map_err(db_error);
        let d: Draft = serde_json::from_str(&field(2)?).map_err(|_| DENIED)?;
        if d.generation.is_some() || d.session != session(owner, &d.space) {
            return Err(DENIED);
        }
        record::read(db, owner, &field(0)?, &field(1)?)?;
        completed(db, owner, &d)?;
    }
    Ok(())
}

pub(super) fn refs(files: &[Source]) -> Value {
    Value::Array(
        files
            .iter()
            .map(|f| json!({"name":f.name,"hash":sha256(f.text.as_bytes())}))
            .collect(),
    )
}
pub(super) fn brief(s: &str, max: usize) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect()
}
pub(super) fn head(db: &Connection, owner: &str, space: &str, id: &str) -> Result<(i64, String)> {
    db.query_row(
        "SELECT generation,draft FROM visible_sessions
        WHERE owner_id=? AND space_id=? AND session_id=? AND archived=0",
        [owner, space, id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(db_error)?
    .ok_or(DENIED)
}

pub(super) fn latest(db: &Connection, owner: &str, space: &str, id: &str) -> Result<(i64, i64)> {
    Ok(db.query_row("SELECT position,version FROM session_turns WHERE owner_id=? AND space_id=? AND session_id=?
        ORDER BY position DESC,version DESC LIMIT 1",[owner,space,id],|r|Ok((r.get(0)?,r.get(1)?)))
        .optional().map_err(db_error)?.unwrap_or((0,0)))
}

pub(super) fn pending(db: &Connection, owner: &str, d: &Draft) -> Result<()> {
    let (generation, body) = head(db, owner, &d.space, &d.session)?;
    let Some(expected) = d.generation else {
        return if d.session == session(owner, &d.space) {
            Ok(())
        } else {
            Err(DENIED)
        };
    };
    let draft: Value = serde_json::from_str(&body).map_err(|_| DENIED)?;
    let current:Option<(String,Option<String>)>=db.query_row("SELECT goal,bound_task FROM linked_turns
        WHERE owner_id=? AND space_id=? AND session_id=? ORDER BY position DESC,version DESC LIMIT 1",
        [owner,&d.space,&d.session],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(db_error)?;
    if matches!(current, Some((_, Some(_)))) {
        return Err(CONFLICT);
    }
    if generation != expected
        || current != Some((d.goal.clone(), None))
        || draft["sources"] != refs(&d.sources)
        || (!d.sources.is_empty() && draft["kind"] != d.action)
        || draft["model"] != "auto"
    {
        return Err(STALE);
    }
    Ok(())
}

pub(super) fn completed(db: &Connection, owner: &str, d: &Draft) -> Result<()> {
    let (pos, version) = latest(db, owner, &d.space, &d.session)?;
    let files = refs(&d.sources).to_string();
    if d.generation.is_some() {
        pending(db, owner, d)?;
        db.execute(
            "UPDATE session_turns SET task_id=?1,response='已创建任务',refs=?2
          WHERE owner_id=?3 AND space_id=?4 AND session_id=?5 AND position=?6 AND version=?7",
            params![d.id, files, owner, d.space, d.session, pos, version],
        )
        .map_err(db_error)?;
    } else {
        db.execute(
            "INSERT INTO session_turns VALUES(?,?,?,?,1,?,'已生成成果',?,?)",
            params![owner, d.space, d.session, pos + 1, d.goal, files, d.id],
        )
        .map_err(db_error)?;
    }
    db.execute("UPDATE session_heads SET touched=(SELECT max(touched)+1 FROM session_heads),
        title=CASE WHEN ?4 THEN ?5 ELSE title END,summary=?6,generation=generation+1,last_write=NULL,
        draft=CASE WHEN ?7 THEN json_set(draft,'$.sources',json('[]'),'$.kind','') ELSE draft END
        WHERE owner_id=?1 AND space_id=?2 AND session_id=?3",
        params![owner,d.space,d.session,pos==0||pos==1&&d.generation.is_some(),brief(&d.goal,32),brief(&d.goal,100),d.generation.is_some()]).map_err(db_error)?;
    Ok(())
}

const PAGE: usize = 20;
impl Store {
    pub(in crate::local_tasks) fn sessions(
        &self,
        space: Option<&str>,
        archived: bool,
        before: Option<i64>,
    ) -> Result<Value> {
        let db = self.db.unchecked_transaction().map_err(db_error)?;
        home(&db, &self.owner)?;
        if let Some(s) = space {
            if !valid_id(s)||!db.query_row("SELECT EXISTS(SELECT 1 FROM visible_sessions WHERE owner_id=? AND space_id=? AND first_session=1)",
            [&self.owner,s],|r|r.get::<_,bool>(0)).map_err(db_error)?{return Err(DENIED)}
        }
        let mut q = db
            .prepare(
                "SELECT space_id,session_id,generation,title,summary,first_session,touched,
            json_extract(draft,'$.goal')<>'' OR json_array_length(draft,'$.sources')>0
            FROM visible_sessions WHERE owner_id=?1 AND (?2 IS NULL OR space_id=?2) AND archived=?3
            AND (?4 IS NULL OR touched<?4) AND (?2 IS NOT NULL OR title<>'' OR archived=1)
            ORDER BY touched DESC LIMIT ?5",
            )
            .map_err(db_error)?;
        let mut rows = q
            .query(params![self.owner, space, archived, before, PAGE + 1])
            .map_err(db_error)?;
        let mut entries = vec![];
        let mut cursor = None;
        while let Some(r) = rows.next().map_err(db_error)? {
            let val = |n| r.get::<_, String>(n).map_err(db_error);
            let num = |n| r.get::<_, i64>(n).map_err(db_error);
            entries.push(
                json!({"space":val(0)?,"id":val(1)?,"generation":num(2)?,"title":val(3)?,
                "summary":val(4)?,"first":num(5)?==1,"draft":num(7)?==1}),
            );
            if entries.len() == PAGE {
                cursor = Some(num(6)?);
            }
        }
        if entries.len() <= PAGE {
            cursor = None;
        }
        entries.truncate(PAGE);
        Ok(json!({"entries":entries,"before":cursor}))
    }

    pub(in crate::local_tasks) fn open_session(
        &self,
        space: &str,
        id: &str,
        before: Option<i64>,
    ) -> Result<Value> {
        let db = self.db.unchecked_transaction().map_err(db_error)?;
        home(&db, &self.owner)?;
        let (generation, body) = head(&db, &self.owner, space, id)?;
        let mut draft: Value = serde_json::from_str(&body).map_err(|_| DENIED)?;
        let mut files = vec![];
        for f in draft["sources"].as_array().ok_or(DENIED)? {
            let hash = f["hash"].as_str().ok_or(DENIED)?;
            let name = f["name"].as_str().ok_or(DENIED)?;
            let text:String=db.query_row("SELECT body FROM session_files WHERE owner_id=? AND space_id=? AND session_id=? AND hash=?",
                [&self.owner,space,id,hash],|r|r.get(0)).map_err(|_|DENIED)?;
            if sha256(text.as_bytes()) != hash || !valid_target(name) {
                return Err(DENIED);
            }
            files.push(json!({"name":name,"text":text}))
        }
        draft["sources"] = Value::Array(files);
        let mut q=db.prepare("SELECT position,version,goal,response,refs,bound_task,linked FROM linked_turns t
            WHERE owner_id=?1 AND space_id=?2 AND session_id=?3 AND (?4 IS NULL OR position<?4)
            AND version=(SELECT max(version) FROM session_turns u WHERE u.owner_id=?1 AND u.space_id=?2
                AND u.session_id=?3 AND u.position=t.position)
            ORDER BY position DESC LIMIT ?5").map_err(db_error)?;
        let mut rows = q
            .query(params![self.owner, space, id, before, PAGE + 1])
            .map_err(db_error)?;
        let mut turns = vec![];
        let mut cursor = None;
        while let Some(r) = rows.next().map_err(db_error)? {
            let val = |n| r.get::<_, String>(n).map_err(db_error);
            let position: i64 = r.get(0).map_err(db_error)?;
            let version: i64 = r.get(1).map_err(db_error)?;
            let task: Option<String> = r.get(5).map_err(db_error)?;
            let refs: Value = serde_json::from_str(&val(4)?).map_err(|_| DENIED)?;
            turns.push(json!({"position":position,"version":version,"goal":val(2)?,"response":val(3)?,"refs":refs,"task":task,"linked":r.get::<_,bool>(6).map_err(db_error)?}));
            if turns.len() == PAGE {
                cursor = Some(position);
            }
        }
        if turns.len() <= PAGE {
            cursor = None
        }
        turns.truncate(PAGE);
        turns.reverse();
        Ok(
            json!({"space":space,"id":id,"generation":generation,"draft":draft,"turns":turns,"before":cursor}),
        )
    }

    pub(in crate::local_tasks) fn write_session(&mut self, input: SessionWrite) -> Result<Value> {
        let owner = &self.owner;
        let space = &input.space;
        let id = &input.id;
        if !valid_id(space)
            || !valid_id(id)
            || input.generation < 0
            || input.goal.len() > 32768
            || !matches!(input.model.as_str(), "auto" | "local" | "chatgpt")
            || (!input.sources.is_empty()
                && !matches!(input.kind.as_str(), "report" | "review" | "patch"))
            || (input.sources.is_empty() && !input.kind.is_empty())
            || input.sources.len() > 8
            || input.sources.iter().any(|f| {
                !valid_target(&f.name)
                    || f.text.len() > 131072
                    || f.text.contains('\0')
                    || f.text.trim().is_empty()
            })
            || input.message.as_ref().is_some_and(|m| {
                m.goal.trim().is_empty() || m.goal.len() > 32768 || m.response.len() > 2048
            })
        {
            return Err(INVALID);
        }
        let op = digest(&input);
        let db = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        home(&db, owner)?;
        let binding: Option<(i64, Option<String>)> = db
            .query_row(
                "SELECT generation,last_write FROM visible_sessions
            WHERE owner_id=? AND space_id=? AND session_id=? AND archived=0",
                [owner, space, id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_error)?;
        match binding {
            Some((generation, write)) => {
                if write.as_ref() == Some(&op) {
                    return Ok(json!(generation));
                }
                if input.generation != generation {
                    return Err(STALE);
                }
            }
            None => {
                if input.generation!=0||db.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE owner_id=? AND session_id=?)",[owner,id],|r|r.get::<_,bool>(0)).map_err(db_error)?{return Err(DENIED)}
                if db.execute("INSERT INTO sessions(owner_id,space_id,session_id,privacy_mode,scope_json)
                    SELECT owner_id,space_id,?3,'local_only',?4 FROM visible_sessions WHERE owner_id=?1 AND space_id=?2 AND first_session=1",
                    params![owner,space,id,scope(owner,space,json!([])).to_string()]).map_err(db_error)?!=1{return Err(DENIED)}
            }
        }
        let files = refs(&input.sources);
        for (file, reference) in input.sources.iter().zip(files.as_array().ok_or(INVALID)?) {
            db.execute(
                "INSERT INTO session_files VALUES(?,?,?,?,?) ON CONFLICT DO NOTHING",
                params![
                    owner,
                    space,
                    id,
                    reference["hash"].as_str().ok_or(INVALID)?,
                    file.text
                ],
            )
            .map_err(db_error)?;
        }
        let draft =
            json!({"goal":input.goal,"model":input.model,"kind":input.kind,"sources":files});
        let (pos, version) = latest(&db, owner, space, id)?;
        let mut title = None;
        let mut summary = None;
        if let Some(m) = &input.message {
            if (m.edit && pos == 0) || (m.separate && !m.edit) {
                return Err(STALE);
            }
            if m.edit && db.query_row("SELECT EXISTS(SELECT 1 FROM linked_turns l JOIN tasks t
                ON t.owner_id=l.owner_id AND t.space_id=l.space_id AND t.task_id=l.bound_task
                WHERE l.owner_id=? AND l.space_id=? AND l.session_id=? AND l.position=? AND l.version=?
                AND (t.state='needs_review' OR EXISTS(SELECT 1 FROM unsettled_roots u
                WHERE u.owner_id=t.owner_id AND u.space_id=t.space_id AND u.task_id=t.task_id)
                OR l.linked=1 OR json_extract(t.grant_json,'$.hold') IS NOT NULL
                OR (json_extract(t.grant_json,'$.lifecycle')=1 AND t.outcome='pending' AND NOT (?6 AND t.state='completed'))))",
                params![owner,space,id,pos,version,m.separate],|r|r.get::<_,bool>(0)).map_err(db_error)?{return Err(STALE)}
            let (position, v) = if m.edit {
                (pos, version + 1)
            } else {
                (pos + 1, 1)
            };
            db.execute(
                "INSERT INTO session_turns VALUES(?,?,?,?,?,?,?,?,NULL)",
                params![
                    owner,
                    space,
                    id,
                    position,
                    v,
                    m.goal,
                    m.response,
                    files.to_string()
                ],
            )
            .map_err(db_error)?;
            if position == 1 {
                title = Some(brief(&m.goal, 32))
            }
            summary = Some(brief(&m.goal, 100));
        } else if pos == 0 {
            let label = if input.goal.trim().is_empty() {
                input.sources.first().map_or("", |f| f.name.as_str())
            } else {
                &input.goal
            };
            title = Some(brief(label, 32))
        }
        let generation = input.generation.checked_add(1).ok_or(INVALID)?;
        db.execute("UPDATE session_heads SET generation=?4,title=coalesce(?5,title),summary=coalesce(?6,summary),draft=?7,
            last_write=?8,touched=(SELECT max(touched)+1 FROM session_heads) WHERE owner_id=?1 AND space_id=?2 AND session_id=?3",
            params![owner,space,id,generation,title,summary,draft.to_string(),op]).map_err(db_error)?;
        db.execute("DELETE FROM session_files AS f WHERE owner_id=?1 AND space_id=?2 AND session_id=?3
            AND NOT EXISTS(SELECT 1 FROM json_each(?4) WHERE json_extract(value,'$.hash')=f.hash)
            AND NOT EXISTS(SELECT 1 FROM session_turns t,json_each(t.refs) j WHERE t.owner_id=?1 AND t.space_id=?2
              AND t.session_id=?3 AND json_extract(j.value,'$.hash')=f.hash)",params![owner,space,id,files.to_string()]).map_err(db_error)?;
        db.commit().map_err(db_error)?;
        Ok(json!(generation))
    }

    pub(in crate::local_tasks) fn archive(
        &mut self,
        space: &str,
        id: &str,
        generation: i64,
        archived: bool,
    ) -> Result<Value> {
        let db = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        home(&db, &self.owner)?;
        if db.execute("UPDATE session_heads SET archived=?4,generation=generation+1,last_write=NULL,
            touched=(SELECT max(touched)+1 FROM session_heads) WHERE owner_id=?1 AND space_id=?2 AND session_id=?3
            AND generation=?5 AND archived<>?4 AND EXISTS(SELECT 1 FROM visible_sessions
                WHERE owner_id=?1 AND space_id=?2 AND session_id=?3)",
            params![self.owner,space,id,archived,generation]).map_err(db_error)?!=1{return Err(STALE)}
        db.commit().map_err(db_error)?;
        Ok(json!(generation + 1))
    }
}
