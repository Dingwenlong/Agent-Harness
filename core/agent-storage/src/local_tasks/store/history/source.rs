//! All locators resolve again on the caller's snapshot. Bound the graph
//! before reading fragments; never copy text from a client or from labels.
use super::*;
use std::rc::Rc;

pub(super) struct Turn {
    pub task: String,
    pub sid: String,
    pub epoch: i64,
    pub pos: i64,
    pub goal: String,
    pub answer: String,
    scope: String,
    manifest: String,
    count: i64,
}
#[derive(Clone)]
pub(super) struct Piece {
    pub id: String,
    pub turn: Rc<Turn>,
    pub assistant: bool,
    pub how: &'static str,
}
impl Piece {
    pub fn text(&self) -> &str {
        if self.assistant {
            &self.turn.answer
        } else {
            &self.turn.goal
        }
    }
    pub fn role(&self) -> &'static str {
        if self.assistant {
            "assistant"
        } else {
            "user"
        }
    }
    pub fn preview(&self) -> Value {
        json!({"id":self.id,"session":self.turn.sid,"position":self.turn.pos,"version":1,
            "role":self.role(),"text":self.text(),"selection":self.how,
            "provenance":"verified","availability":"available","reason_code":"ok"})
    }
    pub fn parts(&self, out: &mut Vec<Value>) -> Result<()> {
        let mut start = 0usize;
        let mut offset = 0;
        let mut units = 0;
        let mut append = |text: &str, lo: usize, hi: usize| -> Result<()> {
            if out.len() >= 256 || text.is_empty() {
                return Err(LIMIT);
            }
            out.push(json!([
                out.len() + 1,
                self.turn.task,
                self.role(),
                lo,
                hi,
                sha256(text.as_bytes()),
                self.turn.epoch,
                self.how
            ]));
            Ok(())
        };
        for (byte, c) in self.text().char_indices() {
            if units + c.len_utf16() > 4096 {
                append(&self.text()[offset..byte], start, start + units)?;
                start += units;
                offset = byte;
                units = 0;
            }
            units += c.len_utf16();
        }
        append(&self.text()[offset..], start, start + units)
    }
}
pub(super) struct Reader<'a> {
    pub db: &'a Connection,
    pub t: Target<'a>,
    pub read: &'a str,
    pub future: &'a str,
    pub recipient: String,
    checked: HashMap<String, (Rc<Turn>, usize)>,
    visiting: HashSet<String>,
    graph_full: bool,
}
impl<'a> Reader<'a> {
    pub fn new(db: &'a Connection, t: Target<'a>, read: &'a str, future: &'a str) -> Self {
        Self {
            db,
            t,
            read,
            future,
            recipient: t.recipient(),
            checked: HashMap::new(),
            visiting: HashSet::new(),
            graph_full: false,
        }
    }

    fn load(&self, task: &str) -> Result<Turn> {
        let t = &self.t;
        // Upstream authority is independent of content selection. A corrected
        // answer may cite the old source without making that source selectable.
        let relation = if proof::required(self.db)? {
            "history_access"
        } else {
            "history_eligible"
        };
        let mut stmt = self
            .db
            .prepare_cached(&format!(
                "SELECT a.task_id,a.session_id,a.source_epoch,b.position,
              a.goal,a.response,a.future_scope,a.manifest_digest,a.source_count,a.network_digest
          FROM {relation} a JOIN history_turns b USING(owner_id,space_id,task_id,session_id)
          JOIN personal_inference i USING(owner_id,space_id,task_id)
          WHERE a.owner_id=?1 AND a.space_id=?2 AND a.task_id=?3 AND a.recipient=?4
            AND b.input_digest=ctsk9_sha256(a.goal) AND b.output_digest=ctsk9_sha256(a.response)
            AND i.scope_json=json_object('approval_digest',a.approval_digest,'owner_id',a.owner_id,
            'privacy_mode','conversation_reuse_v1','request_digest',a.request_digest,
            'session_id',a.session_id,'space_id',a.space_id,'task_id',a.task_id)"
            ))
            .map_err(db_error)?;
        let (turn, permit) = stmt
            .query_row([t.owner, t.space, task, &self.recipient], |r| {
                Ok((
                    Turn {
                        task: r.get(0)?,
                        sid: r.get(1)?,
                        epoch: r.get(2)?,
                        pos: r.get(3)?,
                        goal: r.get(4)?,
                        answer: r.get(5)?,
                        scope: r.get(6)?,
                        manifest: r.get(7)?,
                        count: r.get(8)?,
                    },
                    r.get::<_, String>(9)?,
                ))
            })
            .optional()
            .map_err(db_error)?
            .ok_or(ABSENT)?;
        if self.read == "none"
            || (turn.sid != t.session && (self.read != "project" || turn.scope != "project"))
            || (self.future == "project" && turn.scope != "project")
            || turn.goal.is_empty()
            || turn.answer.is_empty()
            || turn.goal.contains("\n\n> ")
            || !cloud::allowed(self.db, t.owner, t.space, &turn.sid, &permit).map_err(|_| ABSENT)?
        {
            return Err(ABSENT);
        }
        Ok(turn)
    }

    fn walk(&mut self, task: &str, depth: usize) -> Result<(Rc<Turn>, usize)> {
        if depth > 16 || self.visiting.contains(task) {
            return Err(ABSENT);
        }
        if let Some((turn, h)) = self.checked.get(task) {
            if depth + h > 16 {
                return Err(ABSENT);
            }
            return Ok((turn.clone(), *h));
        }
        if self.checked.len() + self.visiting.len() >= 256 {
            self.graph_full = true;
            return Err(ABSENT);
        }
        let turn = Rc::new(self.load(task)?);
        self.visiting.insert(task.into());
        let result = self.validate_manifest(&turn.task, turn.count, &turn.manifest, depth);
        self.visiting.remove(task);
        let h = result?;
        self.checked.insert(task.into(), (turn.clone(), h));
        Ok((turn, h))
    }

    pub fn validate_manifest(
        &mut self,
        task: &str,
        count: i64,
        manifest: &str,
        depth: usize,
    ) -> Result<usize> {
        let mut q=self.db.prepare_cached("SELECT ordinal,source_task,role,start_u16,end_u16,fragment_digest,
            source_epoch,selection FROM history_sources WHERE owner_id=? AND space_id=? AND consumer_task=?
            ORDER BY ordinal LIMIT 257").map_err(db_error)?;
        let edges = q
            .query_map([self.t.owner, self.t.space, task], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, usize>(3)?,
                    r.get::<_, usize>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, String>(7)?,
                ))
            })
            .map_err(db_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_error)?;
        drop(q);
        if edges.len() > 256 || count != edges.len() as i64 || digest(&edges) != manifest {
            return Err(ABSENT);
        }
        let mut height = 0;
        for (index, (ordinal, id, role, lo, hi, hash, epoch, _)) in edges.into_iter().enumerate() {
            if ordinal != index as i64 + 1 || hi <= lo || hi - lo > 4096 {
                return Err(ABSENT);
            }
            let (source, h) = self.walk(&id, depth + 1)?;
            let text = match role.as_str() {
                "assistant" => &source.answer,
                "user" => &source.goal,
                _ => return Err(ABSENT),
            };
            let chars: Vec<_> = text.encode_utf16().skip(lo).take(hi - lo).collect();
            if chars.len() != hi - lo
                || source.epoch != epoch
                || sha256(String::from_utf16(&chars).map_err(|_| ABSENT)?.as_bytes()) != hash
            {
                return Err(ABSENT);
            }
            height = height.max(h + 1);
        }
        Ok(height)
    }

    // Role selection is independent of access to the whole source graph.
    // Never reconstruct a missing side of a turn from its surviving side.
    fn pieces(&mut self, task: &str, how: &'static str) -> Result<[Option<Piece>; 2]> {
        let (turn, _) = self.walk(task, 1)?;
        let roles = if proof::required(self.db)? {
            self.db
                .query_row(
                    "SELECT count(*) FILTER (WHERE role='user')=1,
                        count(*) FILTER (WHERE role='assistant')=1 FROM history_eligible
                  WHERE owner_id=? AND space_id=? AND task_id=? AND recipient=? AND source_epoch=?",
                    params![self.t.owner, self.t.space, task, self.recipient, turn.epoch],
                    |r| Ok([r.get::<_, bool>(0)?, r.get::<_, bool>(1)?]),
                )
                .map_err(db_error)?
        } else {
            [true, true]
        };
        Ok(self.for_roles(turn, roles, how))
    }

    fn for_roles(&self, turn: Rc<Turn>, roles: [bool; 2], how: &'static str) -> [Option<Piece>; 2] {
        [false, true].map(|assistant| {
            if !roles[usize::from(assistant)] {
                return None;
            }
            let id = digest(&(
                "ctsk9.message.v1",
                self.t.owner,
                self.t.space,
                self.t.registration,
                &self.recipient,
                &turn.task,
                turn.epoch,
                if assistant { "assistant" } else { "user" },
            ));
            Some(Piece {
                id,
                turn: turn.clone(),
                assistant,
                how,
            })
        })
    }

    pub fn piece(&mut self, task: &str, role: &str, how: &'static str) -> Result<Piece> {
        self.pieces(task, how)?
            .into_iter()
            .flatten()
            .find(|p| p.role() == role)
            .ok_or(ABSENT)
    }

    fn identified(&mut self, task: &str, id: &str) -> Result<Piece> {
        self.pieces(task, "manual")?
            .into_iter()
            .flatten()
            .find(|p| p.id == id)
            .ok_or(ABSENT)
    }

    pub fn manual(&mut self, id: &str) -> Result<Piece> {
        // The target may now have a new session id (a blank draft). The
        // source, account, registration, epoch and recipient are unchanged.
        let t = &self.t;
        let task: String = self
            .db
            .query_row(
                "SELECT a.task_id FROM history_attempts a
            WHERE a.owner_id=?1 AND a.space_id=?2 AND a.recipient=?3
            AND ?5 IN (ctsk9_sha256(json_array('ctsk9.message.v1',a.owner_id,a.space_id,?4,
                a.recipient,a.task_id,a.source_epoch,'user')),
                ctsk9_sha256(json_array('ctsk9.message.v1',a.owner_id,a.space_id,?4,
                a.recipient,a.task_id,a.source_epoch,'assistant'))) LIMIT 1",
                [t.owner, t.space, &self.recipient, t.registration, id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_error)?
            .ok_or(ABSENT)?;
        self.identified(&task, id)
    }

    pub fn recent(&mut self, position: i64, how: &'static str) -> Result<[Piece; 2]> {
        if position < 1 {
            return Err(MISSING);
        }
        let t = &self.t;
        let row:Option<(i64,Option<String>)>=self.db.query_row("SELECT s.version,b.task_id
            FROM session_turns s LEFT JOIN history_turns b USING(owner_id,space_id,session_id,position,version)
            WHERE s.owner_id=? AND s.space_id=? AND s.session_id=? AND s.position=?
            ORDER BY s.version DESC LIMIT 1",params![t.owner,t.space,t.session,position],|r|Ok((r.get(0)?,r.get(1)?)))
            .optional().map_err(db_error)?;
        let (version, id) = row.ok_or(MISSING)?;
        if version != 1 {
            return Err(REVISED);
        }
        let id = id.ok_or(UNVERIFIED)?;
        if how == "previous" {
            // A later failed or stopped model attempt can have no saved
            // session_turn. Do not accidentally substitute the prior answer.
            let later:bool=self.db.query_row("SELECT EXISTS(SELECT 1 FROM personal_inference n
               JOIN personal_text p USING(owner_id,space_id,task_id)
               WHERE n.owner_id=?1 AND n.space_id=?2 AND p.session_id=?3 AND n.rowid>
                 (SELECT rowid FROM personal_inference WHERE owner_id=?1 AND space_id=?2 AND task_id=?4))",
               [t.owner,t.space,t.session,&id],|r|r.get(0)).map_err(db_error)?;
            if later {
                return Err(ABSENT);
            }
        }
        let [user, assistant] = self.pieces(&id, how)?;
        Ok([user.ok_or(ABSENT)?, assistant.ok_or(ABSENT)?])
    }

    /// CTSK 11. Rank matching, selectable roles *before* taking 64 verified
    /// turns. Retain opaque task IDs and scores only, never a second corpus.
    /// The two roles may have independent correction decisions.
    pub fn ranked<K: Ord>(
        &self,
        mut score: impl FnMut([Option<&str>; 2], [bool; 2]) -> Option<K>,
        mut visit: impl FnMut(K, [Option<Piece>; 2]) -> bool,
    ) -> Result<()> {
        if self.read == "none" {
            return Ok(());
        }
        let t = self.t;
        let mut q = self
            .db
            .prepare_cached(
                "SELECT e.task_id,
             max(e.goal) FILTER (WHERE e.role='user'),
             max(e.response) FILTER (WHERE e.role='assistant'),
             max(e.role='user' AND json_array_length(e.chain,'$[2]')>0),
             max(e.role='assistant' AND json_array_length(e.chain,'$[2]')>0),e.source_epoch
             FROM history_eligible e JOIN personal_inference i USING(owner_id,space_id,task_id)
             WHERE e.owner_id=?1 AND e.space_id=?2 AND e.recipient=?3
               AND (e.session_id=?4 OR (?5 AND e.future_scope='project'))
               AND (NOT ?6 OR e.future_scope='project')
             GROUP BY e.task_id ORDER BY i.created_at_ms DESC,i.rowid DESC",
            )
            .map_err(db_error)?;
        let mut rows = q
            .query(params![
                t.owner,
                t.space,
                self.recipient,
                t.session,
                self.read == "project",
                self.future == "project"
            ])
            .map_err(db_error)?;
        let mut ordered = Vec::new();
        while let Some(row) = rows.next().map_err(db_error)? {
            let body = |column| {
                row.get_ref(column)
                    .map_err(db_error)?
                    .as_str_or_null()
                    .map_err(|_| ABSENT)
            };
            let fixed = [row.get(3).map_err(db_error)?, row.get(4).map_err(db_error)?];
            let body = [body(1)?, body(2)?];
            if let Some(key) = score(body, fixed) {
                ordered.push((
                    key,
                    row.get::<_, String>(0).map_err(db_error)?,
                    row.get::<_, i64>(5).map_err(db_error)?,
                    body.map(|s| s.is_some()),
                ));
            }
        }
        ordered.sort_by(|a, b| b.0.cmp(&a.0));
        let mut accepted = 0;
        for (key, task, epoch, roles) in ordered {
            // Separate graph budget for each match, then re-verify the
            // selected union on the assembly reader. The role mask already
            // came from history_eligible in this same read transaction.
            let mut reader = Self::new(self.db, t, self.read, self.future);
            match reader.walk(&task, 1) {
                Ok((turn, _)) => {
                    if turn.epoch != epoch {
                        return Err(ABSENT);
                    }
                    let pair = reader.for_roles(turn, roles, "manual");
                    accepted += 1;
                    if !visit(key, pair) || accepted == 64 {
                        break;
                    }
                }
                Err(ABSENT) => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    // Stream in stable receipt order. Only a fully verified graph takes a
    // place in the 64-turn window, or gets an order used for tie-breaking.
    // Do not charge unrelated or rejected graphs to the eventual send.
    pub fn candidates(
        &self,
        query: &str,
        other_only: bool,
        mut visit: impl FnMut(usize, [Option<Piece>; 2]) -> bool,
    ) -> Result<()> {
        let t = &self.t;
        if self.read == "none" || other_only && self.read != "project" {
            return Ok(());
        }
        // Drive indexed turn lookups from personal_recent, prefiltering
        // archived/revoked rows without materializing the eligibility view
        // for an entire project. Each role is still checked by pieces().
        let mut q = self.db.prepare_cached(
            "SELECT i.task_id FROM personal_inference i INDEXED BY personal_recent
            CROSS JOIN history_turns b USING(owner_id,space_id,task_id)
            CROSS JOIN history_attempts a USING(owner_id,space_id,task_id,session_id)
            CROSS JOIN session_heads h USING(owner_id,space_id,session_id)
            CROSS JOIN history_current s ON s.owner_id=a.owner_id AND s.space_id=a.space_id
              AND s.recipient=a.recipient AND s.subject_kind='source' AND s.subject_id=a.session_id
            CROSS JOIN session_turns v USING(owner_id,space_id,session_id,position,version)
            WHERE i.owner_id=?1 AND i.space_id=?2 AND a.recipient=?3
              AND h.archived=0 AND s.epoch=a.source_epoch
              AND ((a.session_id=?4 AND NOT ?5) OR (a.session_id<>?4 AND ?6 AND a.future_scope='project'))
              AND (?7='' OR instr(lower(v.goal),lower(?7)) OR instr(lower(v.response),lower(?7)))
            ORDER BY i.created_at_ms DESC,i.rowid DESC",
        ).map_err(db_error)?;
        let rows = q
            .query_map(
                params![
                    t.owner,
                    t.space,
                    self.recipient,
                    t.session,
                    other_only,
                    self.read == "project",
                    query
                ],
                |r| r.get::<_, String>(0),
            )
            .map_err(db_error)?;
        let mut accepted = 0;
        let needle = query.to_lowercase();
        let how = if other_only { "project" } else { "manual" };
        let mut reader = Self::new(self.db, *t, self.read, self.future);
        for row in rows {
            let id = row.map_err(db_error)?;
            // Reuse verified ancestors within this snapshot. If the scan
            // cache fills, retry just this graph once with its full budget.
            if reader.graph_full {
                reader = Self::new(self.db, *t, self.read, self.future);
            }
            let reused = !reader.checked.is_empty();
            let mut result = reader.pieces(&id, how);
            if reused && reader.graph_full {
                reader = Self::new(self.db, *t, self.read, self.future);
                result = reader.pieces(&id, how);
            }
            let pieces = match result {
                Ok(pair) => pair,
                Err(ABSENT) => continue,
                Err(e) => return Err(e),
            };
            // A match on a superseded side must not consume the search
            // budget. Project matching always selects an answer.
            let matches = pieces.map(|entry| {
                entry.filter(|p| needle.is_empty() || p.text().to_lowercase().contains(&needle))
            });
            if matches[1].is_none() && (other_only || matches[0].is_none()) {
                continue;
            }
            if !visit(accepted, matches) {
                break;
            }
            accepted += 1;
            if accepted == 64 {
                break;
            }
        }
        Ok(())
    }
}

/// The caller resolves the exact anchor in history_anchor. Reconstruct its
/// authenticated target and check the original graph, including superseded
/// sources, independently of which side is currently selectable.
pub(in crate::local_tasks::store) fn correction_readable(
    db: &Connection,
    owner: &str,
    space: &str,
    recipient: &str,
    raw: &str,
) -> Result<bool> {
    let mut query = db
        .prepare_cached(
            "SELECT a.session_id,a.account_ref,a.auth_epoch,o.registration_id,
                a.read_scope,a.future_scope,a.task_id
         FROM history_attempts a JOIN history_operations o USING(owner_id,space_id,op_ref)
         WHERE a.owner_id=?1 AND a.space_id=?2 AND a.recipient=?3
           AND a.task_id=json_extract(?4,'$[5]') AND a.future_scope IN ('session','project')
           AND o.action='send' AND o.request_digest=a.request_digest AND o.result_ref=a.task_id",
        )
        .map_err(db_error)?;
    let mut rows = query
        .query([owner, space, recipient, raw])
        .map_err(db_error)?;
    let Some(row) = rows.next().map_err(db_error)? else {
        return Ok(false);
    };
    let s = |idx| {
        row.get_ref(idx)
            .map_err(db_error)?
            .as_str()
            .map_err(|_| DENIED)
    };
    let t = Target {
        owner,
        space,
        session: s(0)?,
        account_ref: s(1)?,
        auth_epoch: row.get(2).map_err(db_error)?,
        registration: s(3)?,
    };
    if t.recipient() != recipient {
        return Ok(false);
    }
    // An independently authored source can be shared even if the original
    // writer opted out of reading prior messages for that request.
    let read = match s(4)? {
        "none" | "session" => "session",
        "project" => "project",
        _ => return Ok(false),
    };
    match Reader::new(db, t, read, s(5)?).walk(s(6)?, 1) {
        Ok(_) => Ok(true),
        Err(ABSENT) => Ok(false),
        Err(e) => Err(e),
    }
}

pub fn find(db: &Connection, t: &Target, query: &str) -> Result<Value> {
    if query.len() > 1024 || query.contains('\0') {
        return Err(INVALID);
    }
    let g = policy::grants(db, t)?;
    let reader = Reader::new(db, *t, g.read()?, "none");
    let mut items = Vec::new();
    let mut bytes = 0;
    let mut emit = |pieces: [Option<Piece>; 2]| {
        for p in pieces.into_iter().flatten() {
            let item = p.preview();
            let len = item.to_string().len();
            if bytes + len <= 60 * 1024 {
                items.push(item);
                bytes += len;
                if items.len() == 20 {
                    return false;
                }
            }
        }
        true
    };
    if proof::required(db)? {
        let needle = query.trim().to_lowercase();
        reader.ranked(
            |body, fixed| {
                let rank = |role: usize| {
                    let text = body[role]?.to_lowercase();
                    text.contains(&needle).then(|| {
                        let exact = needle.is_empty()
                            || !needle.is_ascii()
                            || super::assembly::words(&text).any(|word| word == needle);
                        (exact, fixed[role])
                    })
                };
                let (user, assistant) = (rank(0), rank(1));
                Some((user.max(assistant)?, assistant > user))
            },
            |(_, answer_first), pair| {
                let mut matched =
                    pair.map(|p| p.filter(|p| p.text().to_lowercase().contains(&needle)));
                if answer_first {
                    matched.reverse();
                }
                emit(matched)
            },
        )?;
    } else {
        reader.candidates(query.trim(), false, |_, pieces| emit(pieces))?;
    }
    Ok(json!({"items":items}))
}

/// Resolve the host's exact locator using the unique turn index. Neither
/// the coordinate nor the message digest grants access to the source.
pub fn locate(
    db: &Connection,
    t: &Target,
    source_session: &str,
    position: i64,
    source: &str,
) -> Result<Value> {
    if !valid_id(source_session) || position < 1 || !hash(source) {
        return Err(INVALID);
    }
    let g = policy::grants(db, t)?;
    let mut reader = Reader::new(db, *t, g.read()?, "none");
    let task: String = db
        .query_row(
            "SELECT task_id FROM history_turns WHERE owner_id=? AND space_id=?
             AND session_id=? AND position=? AND version=1",
            params![t.owner, t.space, source_session, position],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_error)?
        .ok_or(ABSENT)?;
    let item = reader.identified(&task, source)?;
    Ok(json!({"items":[item.preview()]}))
}

#[cfg(test)]
pub(super) fn sample(answer: String, how: &'static str) -> Piece {
    Piece {
        id: "old".into(),
        assistant: true,
        how,
        turn: Rc::new(Turn {
            task: "1".into(),
            sid: "s".into(),
            epoch: 1,
            pos: 1,
            goal: "旧问题".into(),
            answer,
            scope: "session".into(),
            manifest: digest(&json!([])),
            count: 0,
        }),
    }
}

/// Read the committed manifest, never re-run topic matching. A consumer
/// with future_scope=none still has a receipt, but is never itself a source.
pub fn sources(db: &Connection, t: &Target, position: i64, version: i64) -> Result<Value> {
    if !valid_id(t.session) || position < 1 || version != 1 {
        return Ok(json!({"items":[]}));
    }
    match disclosed(db, t, position) {
        Ok(items) => Ok(json!({"items":items})),
        Err(ABSENT | STALE | DENIED | LIMIT) => Ok(json!({"items":[]})),
        Err(e) => Err(e),
    }
}

fn disclosed(db: &Connection, t: &Target, position: i64) -> Result<Vec<Value>> {
    let grants = policy::grants(db, t)?;
    let mut q=db.prepare_cached("SELECT a.task_id,a.read_scope,a.future_scope,a.source_count,
                a.manifest_digest,a.network_digest
          FROM history_live a JOIN history_operations o USING(owner_id,space_id,op_ref)
          JOIN personal_inference i USING(owner_id,space_id,task_id)
          JOIN tasks u USING(owner_id,space_id,session_id,task_id)
          JOIN session_turns v USING(owner_id,space_id,session_id)
          WHERE a.owner_id=?1 AND a.space_id=?2 AND a.session_id=?3 AND a.recipient=?4
            AND a.tail_position+1=?5 AND v.position=?5 AND v.version=1 AND v.task_id IS NULL AND v.refs='[]'
            AND a.source_count>0 AND o.registration_id=?6 AND o.op_ref=a.op_ref AND o.action='send'
            AND o.request_digest=a.request_digest AND i.request_digest=a.request_digest AND o.result_ref=a.task_id
            AND i.status='completed' AND i.answer=v.response AND u.goal=v.goal
            AND ((u.state='needs_review' AND u.outcome='pending') OR (u.state='completed' AND u.outcome='accepted'))
            AND u.result_ref=ctsk9_sha256(json_array(a.task_id,i.answer))
            AND json_extract(u.evidence_json,'$[0].scope')=i.scope_json
            AND NOT EXISTS (SELECT 1 FROM session_turns n WHERE n.owner_id=?1 AND n.space_id=?2
                AND n.session_id=?3 AND n.position=?5 AND n.version>1)
            AND ((a.future_scope='none' AND json_extract(i.scope_json,'$.privacy_mode')='local_only'
               AND NOT EXISTS (SELECT 1 FROM history_turns h WHERE h.owner_id=?1 AND h.space_id=?2
                 AND h.session_id=?3 AND h.position=?5))
               OR (a.future_scope<>'none' AND EXISTS (SELECT 1 FROM history_turns h WHERE h.owner_id=?1
                 AND h.space_id=?2 AND h.task_id=a.task_id AND h.session_id=?3 AND h.position=?5
                 AND h.result_ref=u.result_ref AND h.input_digest=ctsk9_sha256(v.goal)
                 AND h.output_digest=ctsk9_sha256(v.response))))
          LIMIT 2").map_err(db_error)?;
    let mut rows = q
        .query(params![
            t.owner,
            t.space,
            t.session,
            t.recipient(),
            position,
            t.registration
        ])
        .map_err(db_error)?;
    let row = rows.next().map_err(db_error)?.ok_or(ABSENT)?;
    let task: String = row.get(0).map_err(db_error)?;
    let read: String = row.get(1).map_err(db_error)?;
    let future: String = row.get(2).map_err(db_error)?;
    let count: i64 = row.get(3).map_err(db_error)?;
    let manifest: String = row.get(4).map_err(db_error)?;
    let permit: String = row.get(5).map_err(db_error)?;
    if rows.next().map_err(db_error)?.is_some()
        || policy::narrow(grants.read()?, &read)? != read
        || policy::narrow(grants.future()?, &future)? != future
        || !cloud::allowed(db, t.owner, t.space, t.session, &permit)?
    {
        return Err(ABSENT);
    }
    proof::recheck(db, t, &task)?;
    let mut reader = Reader::new(db, *t, &read, &future);
    reader.validate_manifest(&task, count, &manifest, 0)?;
    // The v1 assembler sends whole messages. Rebuild the ordered segment
    // hashes so an incomplete segment set cannot disclose extra text.
    let mut parts = Vec::new();
    let mut items = Vec::new();
    let mut q = db
        .prepare(
            "SELECT source_task,role,selection FROM history_sources
         WHERE owner_id=? AND space_id=? AND consumer_task=? AND start_u16=0 ORDER BY ordinal",
        )
        .map_err(db_error)?;
    let mut rows = q.query([t.owner, t.space, &task]).map_err(db_error)?;
    while let Some(row) = rows.next().map_err(db_error)? {
        let s = |idx| {
            row.get_ref(idx)
                .map_err(db_error)?
                .as_str()
                .map_err(|_| ABSENT)
        };
        let how = match s(2)? {
            "manual" => "manual",
            "recent" => "recent",
            "previous" => "previous",
            "project" => "project",
            _ => return Err(ABSENT),
        };
        let role = s(1)?;
        let piece = reader.piece(s(0)?, role, how)?;
        piece.parts(&mut parts)?;
        items.push(piece.preview());
    }
    if digest(&parts) != manifest {
        return Err(ABSENT);
    }
    Ok(items)
}
