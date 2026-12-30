//! Owner-scoped local conversations. Drafts and turns cannot authorize execution.
use super::*;
use crate::local_tasks::{OutcomeBinding, Source};
use agent_proto::workspace::valid_target;

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct SessionWrite {
    space: String,
    id: String,
    generation: i64,
    goal: String,
    model: String,
    kind: String,
    sources: Vec<Source>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bindings: Vec<OutcomeBinding>,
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

impl SessionWrite {
    pub(super) fn checklist(space: &str, id: &str, generation: i64, goal: &str) -> Self {
        Self {
            space: space.into(),
            id: id.into(),
            generation,
            goal: String::new(),
            model: "auto".into(),
            kind: String::new(),
            sources: vec![],
            bindings: vec![],
            message: Some(Message {
                goal: goal.into(),
                response: String::new(),
                edit: false,
                separate: false,
            }),
        }
    }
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
        record::verify_legacy(db, owner, &field(0)?, &field(1)?)?;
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
fn draft_refs(files: &[Source], bindings: &[OutcomeBinding]) -> Result<Value> {
    let mut result = refs(files);
    let mut versions = std::collections::HashSet::new();
    let mut revising = false;
    for binding in bindings {
        let entry = result.get_mut(binding.index).ok_or(INVALID)?;
        if entry.get("binding").is_some()
            || !versions.insert((&binding.artifact, binding.version))
            || (binding.purpose == "revise" && revising)
        {
            return Err(INVALID);
        }
        revising |= binding.purpose == "revise";
        entry["binding"] = json!(binding);
    }
    Ok(result)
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
        return if d.session == session(owner, &d.space)
            || (d.policy.is_some() && plans::belongs(db, owner, &d.space, &d.session, &d.id)?)
        {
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
    // Canvas selection is authorized and frozen independently of the draft.
    let prefix = projections::prefix(db, owner, d)?;
    let sources = d.sources.get(prefix..).ok_or(INVALID)?;
    let mut bindings = d.bindings.clone();
    for binding in &mut bindings {
        binding.index = binding.index.checked_sub(prefix).ok_or(INVALID)?;
    }
    if generation != expected
        || current != Some((d.goal.clone(), None))
        || draft["sources"] != draft_refs(sources, &bindings)?
        || (!sources.is_empty() && draft["kind"] != d.action)
        || !(draft["model"] == "auto"
            || draft["model"] == "local"
                && (matches!(
                    d.executor.as_deref(),
                    Some("write" | "repair" | "inspect" | "skill" | "poster" | "checked_patch")
                ) || (d.action == "patch" && d.executor.as_deref() == Some("tool"))))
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

// Headers may retain a title from an earlier version even after an edit.
// Keep pagination stable but never disclose the cached labels of a restricted thread.
pub(super) fn check_labels(db: &Connection, owner: &str, space: &str, id: &str) -> Result<()> {
    let mut query = db
        .prepare(
            "SELECT DISTINCT bound_task FROM linked_turns
         WHERE owner_id=? AND space_id=? AND session_id=? AND bound_task IS NOT NULL",
        )
        .map_err(db_error)?;
    let tasks = query
        .query_map([owner, space, id], |r| r.get::<_, String>(0))
        .map_err(db_error)?;
    for task in tasks {
        outcomes::readable(db, owner, space, &task.map_err(db_error)?)?;
    }
    Ok(())
}

const PAGE: usize = 20;
impl Store {
    pub fn sessions(
        &self,
        space: Option<&str>,
        archived: bool,
        before: Option<i64>,
    ) -> Result<Value> {
        self.session_page(space, archived, before, false)
    }

    // Draft recovery and attachment targets also need sessions without turns.
    // Only the project tree lists conversations, using the same turns as open_session.
    pub fn project_conversations(
        &self,
        space: &str,
        archived: bool,
        before: Option<i64>,
    ) -> Result<Value> {
        self.session_page(Some(space), archived, before, true)
    }

    fn session_page(
        &self,
        space: Option<&str>,
        archived: bool,
        before: Option<i64>,
        turns_only: bool,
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
            FROM visible_sessions h WHERE owner_id=?1 AND (?2 IS NULL OR space_id=?2) AND archived=?3
            AND (?4 IS NULL OR touched<?4) AND (?2 IS NOT NULL OR title<>'' OR archived=1)
            AND (NOT ?6 OR EXISTS(SELECT 1 FROM session_turns t
                WHERE t.owner_id=h.owner_id AND t.space_id=h.space_id AND t.session_id=h.session_id))
            ORDER BY touched DESC LIMIT ?5",
            )
            .map_err(db_error)?;
        let mut rows = q
            .query(params![
                self.owner,
                space,
                archived,
                before,
                PAGE + 1,
                turns_only
            ])
            .map_err(db_error)?;
        let mut entries = vec![];
        let mut cursor = None;
        while let Some(r) = rows.next().map_err(db_error)? {
            let val = |n| r.get::<_, String>(n).map_err(db_error);
            let num = |n| r.get::<_, i64>(n).map_err(db_error);
            let (space, id) = (val(0)?, val(1)?);
            let (title, summary) = if check_labels(&db, &self.owner, &space, &id).is_ok() {
                (val(3)?, val(4)?)
            } else {
                ("受限会话".to_string(), String::new())
            };
            entries.push(
                json!({"space":space,"id":id,"generation":num(2)?,"title":title,
                "summary":summary,"first":num(5)?==1,"draft":num(7)?==1}),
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

    pub fn open_session(&self, space: &str, id: &str, before: Option<i64>) -> Result<Value> {
        let db = self.db.unchecked_transaction().map_err(db_error)?;
        home(&db, &self.owner)?;
        let (generation, body) = head(&db, &self.owner, space, id)?;
        let mut draft: Value = serde_json::from_str(&body).map_err(|_| DENIED)?;
        let mut files = vec![];
        let mut bindings = vec![];
        let mut invalidated = false;
        for (index, f) in draft["sources"]
            .as_array()
            .ok_or(DENIED)?
            .iter()
            .enumerate()
        {
            let hash = f["hash"].as_str().ok_or(DENIED)?;
            let name = f["name"].as_str().ok_or(DENIED)?;
            if let Some(raw) = f.get("binding") {
                let mut binding: OutcomeBinding =
                    serde_json::from_value(raw.clone()).map_err(|_| DENIED)?;
                if binding.index != index || binding.hash != hash {
                    return Err(DENIED);
                }
                let action = draft["kind"].as_str().ok_or(DENIED)?;
                match outcomes::draft_input(&db, &self.owner, space, action, &binding) {
                    Ok(source) if source.name == name => {
                        binding.index = files.len();
                        files.push(json!(source));
                        bindings.push(binding);
                    }
                    Ok(_) | Err(DENIED | STALE) => invalidated = true,
                    Err(e) => return Err(e),
                }
                continue;
            }
            let text:String=db.query_row("SELECT body FROM session_files WHERE owner_id=? AND space_id=? AND session_id=? AND hash=?",
                [&self.owner,space,id,hash],|r|r.get(0)).map_err(|_|DENIED)?;
            if sha256(text.as_bytes()) != hash || !valid_target(name) {
                return Err(DENIED);
            }
            files.push(json!({"name":name,"text":text}))
        }
        if invalidated {
            draft["invalidated"] = json!(true);
            if files.is_empty() {
                draft["kind"] = json!("");
            }
        }
        if !bindings.is_empty() {
            draft["bindings"] = json!(bindings);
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
            if task
                .as_ref()
                .is_some_and(|key| outcomes::readable(&db, &self.owner, space, key).is_err())
            {
                turns.push(json!({"position":position,"version":version,"goal":"内容已受限",
                    "response":"来源访问权限已失效。","refs":[],"task":null,"linked":false,"restricted":true}));
            } else {
                let refs: Value = serde_json::from_str(&val(4)?).map_err(|_| DENIED)?;
                turns.push(json!({"position":position,"version":version,"goal":val(2)?,"response":val(3)?,"refs":refs,"task":task,"linked":r.get::<_,bool>(6).map_err(db_error)?}));
            }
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

    pub fn write_session(&mut self, input: SessionWrite) -> Result<Value> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let generation = Self::write_session_in(&tx, &self.owner, input)?;
        tx.commit().map_err(db_error)?;
        Ok(json!(generation))
    }

    pub(super) fn write_session_in(
        db: &rusqlite::Transaction<'_>,
        owner: &str,
        input: SessionWrite,
    ) -> Result<i64> {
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
            || (!input.bindings.is_empty() && input.model == "chatgpt")
            || input.sources.iter().any(|f| {
                !valid_target(&f.name)
                    || f.text.len() > 131072
                    || f.text.contains('\0')
                    || f.text.trim().is_empty()
            })
            || input.message.as_ref().is_some_and(|m| {
                let max_reply = if input.model == "chatgpt" {
                    65536
                } else {
                    2048
                };
                m.goal.trim().is_empty()
                    || m.goal.len() > 32768
                    || bots::is_learn_command(&m.goal)
                    || m.response.len() > max_reply
            })
        {
            return Err(INVALID);
        }
        let op = digest(&input);
        home(db, owner)?;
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
                    return Ok(generation);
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
        let bound = draft_refs(&input.sources, &input.bindings)?;
        for binding in &input.bindings {
            let source = outcomes::draft_input(db, owner, space, &input.kind, binding)?;
            let file = &input.sources[binding.index];
            if source.name != file.name || source.text != file.text {
                return Err(DENIED);
            }
        }
        for (file, reference) in input.sources.iter().zip(bound.as_array().ok_or(INVALID)?) {
            if reference.get("binding").is_some() {
                continue;
            }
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
            json!({"goal":input.goal,"model":input.model,"kind":input.kind,"sources":bound});
        let (pos, version) = latest(db, owner, space, id)?;
        let mut title = None;
        let mut summary = None;
        if let Some(m) = &input.message {
            if (m.edit && pos == 0) || (m.separate && !m.edit) {
                return Err(STALE);
            }
            if m.edit {
                let task: Option<String> = db
                    .query_row(
                        "SELECT bound_task FROM linked_turns WHERE owner_id=? AND space_id=?
                     AND session_id=? AND position=? AND version=?",
                        params![owner, space, id, pos, version],
                        |r| r.get(0),
                    )
                    .map_err(db_error)?;
                if let Some(key) = task {
                    outcomes::readable(db, owner, space, &key)?;
                }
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
        Ok(generation)
    }

    pub fn archive(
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
        if archived {
            history::revoke_session(&db, &self.owner, space, id)?;
        }
        if db.execute("UPDATE session_heads SET archived=?4,generation=generation+1,last_write=NULL,
            touched=(SELECT max(touched)+1 FROM session_heads) WHERE owner_id=?1 AND space_id=?2 AND session_id=?3
            AND generation=?5 AND archived<>?4 AND EXISTS(SELECT 1 FROM visible_sessions
                WHERE owner_id=?1 AND space_id=?2 AND session_id=?3)",
            params![self.owner,space,id,archived,generation]).map_err(db_error)?!=1{return Err(STALE)}
        bots::learning::workflow::reconcile(&db, &self.owner, Some(space))?;
        db.commit().map_err(db_error)?;
        Ok(json!(generation + 1))
    }
}
