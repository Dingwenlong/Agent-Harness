//! A cloud prompt is never populated from a private document, trace or note.
//! A draft is a separate input. Only the native review may create the matching
//! sendable copy. The latest event wins, including edits, unloads and revocation.
use super::*;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Target {
    Preference,
    Skill,
}
impl Target {
    fn key(self) -> &'static str {
        match self {
            Self::Preference => "preference",
            Self::Skill => "skill",
        }
    }
    fn prefix(self) -> &'static str {
        match self {
            Self::Preference => "偏好：",
            Self::Skill => "技能提示：",
        }
    }
}
struct Subject {
    pin: String,
    version: i64,
    private: Vec<String>,
}
fn fold(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
fn check(text: &str, source: &Subject) -> Result<()> {
    let normalized = fold(text);
    let lower = text.to_ascii_lowercase();
    if !instruction::safe_line(text)
        || normalized.chars().count() < 4
        || text.contains(['<', '>', '@', '\\', '{', '}', '/', '|'])
        || [
            "sk-",
            "aiza",
            "bearer ",
            "token=",
            "api_key",
            "password=",
            "密码",
            "私钥",
        ]
        .iter()
        .any(|v| lower.contains(v))
        || text
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|s| s.len() >= 28)
        || source.private.iter().map(|s| fold(s)).any(|s| {
            !s.is_empty()
                && (s.contains(&normalized) || (s.chars().count() >= 4 && normalized.contains(&s)))
        })
    {
        return Err("ERR_PROMPT_UNSAFE");
    }
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Prompt {
    sid: String,
    target: Target,
    source: String,
    revision: i64,
    text: String,
    permit: Option<String>,
    draft: Option<String>,
}
const DRAFT: &str = "memory.prompt_draft";
const GRANT: &str = "memory.prompt_approval";
const REVOKE: &str = "memory.prompt_revoke";
impl MemoryPort<'_> {
    fn subject(&self, t: Target) -> Result<Option<Subject>> {
        let mut private = vec![];
        let (version, pin) = match t {
            Target::Preference => {
                let Some(n) = self.note()?.filter(|n| n.explicit && n.active()) else {
                    return Ok(None);
                };
                private.push(n.text);
                (n.version, digest(&(self.key(), t, n.version, &private)))
            }
            Target::Skill => {
                let Some(skill) = learn::loaded(self.db, self.owner, self.space, self.sid)? else {
                    return Ok(None);
                };
                let version = skill["version"].as_i64().ok_or(DENIED)?;
                let quality:i64=self.db.query_row(
                    "SELECT quality_revision FROM skills WHERE owner_id=? AND space_id=? AND slug=? AND version=? AND state='active'",
                    params![self.owner,self.space,skill["slug"].as_str().ok_or(DENIED)?,version],|r|r.get(0)).map_err(db_error)?;
                let pin = digest(&(
                    self.key(),
                    t,
                    &skill["slug"],
                    version,
                    &skill["digest"],
                    quality,
                ));
                private.push(skill["name"].as_str().ok_or(DENIED)?.into());
                private.extend(
                    skill["body"]
                        .as_str()
                        .ok_or(DENIED)?
                        .lines()
                        .filter(|s| s.chars().count() >= 4)
                        .map(str::to_owned),
                );
                if let Some(n) = self.note()? {
                    private.push(n.text)
                }
                (version, pin)
            }
        };
        Ok(Some(Subject {
            version,
            pin,
            private,
        }))
    }
    // Block direct reuse of instructions, corrections or the skill source.
    // This comparison is local only. No phrase is copied into the editor.
    fn check_source(&self, text: &str, target: Target, subject: &Subject) -> Result<()> {
        check(text, subject)?;
        let normalized = fold(text);
        let copied = |s: &str| {
            let private = fold(s);
            private.contains(&normalized)
                || (private.chars().count() >= 4 && normalized.contains(&private))
        };
        let mut q = self
            .db
            .prepare(
                "SELECT json_extract(payload_json,'$.text') FROM feedback_events
            WHERE owner_id=? AND space_id=? AND json_extract(payload_json,'$.sid')=?
              AND event_type='memory.correction' ORDER BY rowid DESC LIMIT 48",
            )
            .map_err(db_error)?;
        let rows = q
            .query_map(self.key(), |r| r.get::<_, String>(0))
            .map_err(db_error)?;
        for line in rows {
            if copied(&line.map_err(db_error)?) {
                return Err("ERR_PROMPT_UNSAFE");
            }
        }
        if target == Target::Skill {
            let mut q=self.db.prepare("SELECT t.goal FROM learned_selection s
                JOIN skills k USING(owner_id,space_id,slug,version,package_hash)
                JOIN tool_journal j ON j.owner_id=k.owner_id AND j.space_id=k.space_id AND j.execution_id=k.publish_id
                JOIN tasks t ON t.owner_id=j.owner_id AND t.space_id=j.space_id AND t.task_id=json_extract(j.request_json,'$.task')
                WHERE s.owner_id=? AND s.space_id=? AND s.session_id=? AND k.state='active'").map_err(db_error)?;
            let goal = q
                .query_row(self.key(), |r| r.get::<_, String>(0))
                .map_err(db_error)?;
            if copied(&goal) || goal.split(['；', ';', '。', '\n']).any(copied) {
                return Err("ERR_PROMPT_UNSAFE");
            }
        }
        Ok(())
    }
    fn latest(&self, target: Target) -> Result<Option<(String, Prompt)>> {
        let mut q=self.db.prepare(
            "SELECT event_type,event_id,payload_json,privacy_mode,scope_json FROM feedback_events
             WHERE owner_id=? AND space_id=? AND json_extract(payload_json,'$.sid')=?
               AND json_extract(payload_json,'$.target')=?
               AND event_type IN ('memory.prompt_draft','memory.prompt_approval','memory.prompt_revoke')
             ORDER BY rowid DESC LIMIT 1").map_err(db_error)?;
        let mut rows = q
            .query(params![self.owner, self.space, self.sid, target.key()])
            .map_err(db_error)?;
        let Some(r) = rows.next().map_err(db_error)? else {
            return Ok(None);
        };
        let field = |i| r.get::<_, String>(i).map_err(db_error);
        let kind = field(0)?;
        if kind == REVOKE {
            return Ok(None);
        }
        let approved = kind == GRANT;
        let id = field(1)?;
        let value: Prompt = serde_json::from_str(&field(2)?).map_err(|_| DENIED)?;
        let privacy = if approved {
            "sync_to_platform"
        } else {
            "local_only"
        };
        let mut expected = scope(self.owner, self.space, json!([]));
        expected["privacy_mode"] = json!(privacy);
        if value.sid != self.sid
            || value.target != target
            || approved != value.permit.is_some()
            || approved != value.draft.is_some()
            || id != self.prompt_id(&kind, &value)
            || field(3)? != privacy
            || record::parse(&field(4)?)? != expected
        {
            return Err(DENIED);
        }
        Ok(Some((id, value)))
    }
    fn prompt_id(&self, kind: &str, prompt: &Prompt) -> String {
        digest(&("session.prompt.v1", self.key(), kind, prompt))
    }
    fn write_prompt(&self, value: Prompt) -> Result<()> {
        let (kind, privacy) = if value.permit.is_some() {
            (GRANT, "sync_to_platform")
        } else {
            (DRAFT, "local_only")
        };
        let id = self.prompt_id(kind, &value);
        let mut local = scope(self.owner, self.space, json!([]));
        local["privacy_mode"] = json!(privacy);
        self.db.execute(
            "INSERT INTO feedback_events(owner_id,space_id,event_id,event_type,payload_json,privacy_mode,scope_json)
             VALUES(?,?,?,?,?,?,?)",params![self.owner,self.space,id,kind,json!(value).to_string(),privacy,local.to_string()]).map_err(db_error)?;
        event(
            self.db,
            self.owner,
            self.space,
            None,
            &format!("{kind}.{id}"),
            json!({"event":id,"rule":1}),
        )
    }
    pub(super) fn save_draft(&self, target: Target, source: &str, text: &str) -> Result<()> {
        let subject = self.subject(target)?.ok_or(DENIED)?;
        if subject.pin != source {
            return Err(REVISION);
        }
        self.check_source(text, target, &subject)?;
        self.write_prompt(Prompt {
            sid: self.sid.into(),
            target,
            source: subject.pin,
            revision: self.revision()?,
            text: text.into(),
            permit: None,
            draft: None,
        })
    }
    pub(super) fn approve_prompt(&self, target: Target, draft: &str) -> Result<()> {
        let (id, mut prompt) = self.latest(target)?.ok_or(DENIED)?;
        let subject = self.subject(target)?.ok_or(DENIED)?;
        if id != draft || prompt.source != subject.pin || prompt.permit.is_some() {
            return Err(REVISION);
        }
        self.check_source(&prompt.text, target, &subject)?;
        prompt.permit = Some(self.permit().ok_or(DENIED)?);
        prompt.revision = self.revision()?;
        prompt.draft = Some(id);
        self.write_prompt(prompt)
    }
    pub(super) fn reset_prompt(&self, target: Target) -> Result<()> {
        if let Some((_, mut prompt)) = self.latest(target)? {
            if prompt.permit.is_some() {
                return self.revoke_prompt(target);
            }
            // Preserve a locally prepared draft on first grant. Rotate its
            // review id so an in-flight dialog cannot approve it later.
            prompt.revision = self.revision()?;
            self.write_prompt(prompt)?;
        }
        Ok(())
    }
    pub(super) fn revoke_prompt(&self, target: Target) -> Result<()> {
        if let Some((id, _)) = self.latest(target)? {
            self.record_event(
                REVOKE,
                None,
                json!({"target":target,"previous":id,"revision":self.revision()?}),
            )?;
        }
        Ok(())
    }
    pub(super) fn projections(&self, entries: &[Entry]) -> Result<(Vec<String>, String, Value)> {
        let permit = self.permit();
        let mut allowed = entries
            .iter()
            .filter(|e| e.active() && e.explicit && e.permit.is_some() && e.permit == permit)
            .collect::<Vec<_>>();
        allowed.sort_by_key(|e| &e.id);
        let mut labels = allowed
            .iter()
            .map(|e| e.value.label().to_owned())
            .collect::<Vec<_>>();
        let mut grants = allowed
            .iter()
            .map(|e| digest(&(&e.id, e.revision)))
            .collect::<Vec<_>>();
        let mut cards = json!({});
        for target in [Target::Preference, Target::Skill] {
            let Some(subject) = self.subject(target)? else {
                continue;
            };
            let mut card =
                json!({"source":subject.pin,"version":subject.version,"prefix":target.prefix()});
            if let Some((id, p)) = self.latest(target)? {
                if p.source == subject.pin && check(&p.text, &subject).is_ok() {
                    let active = p.permit.is_some() && p.permit == permit;
                    if active {
                        labels.push(format!("{}{}", target.prefix(), p.text));
                        grants.push(id.clone());
                    }
                    card["id"] = json!(id);
                    card["text"] = json!(p.text);
                    card["state"] = json!(if active {
                        "approved"
                    } else if p.permit.is_some() {
                        "expired"
                    } else {
                        "draft"
                    });
                }
            }
            cards[target.key()] = card;
        }
        let binding = digest(&(self.key(), permit, labels.as_slice(), grants));
        Ok((labels, binding, cards))
    }
}
