//! Per-session memory. The only cloud inputs are approved labels and separately
//! authored, reviewed projections. Feedback and evidence always stay local.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod evidence;
mod instruction;
mod personal;
mod prompt;
mod suggestions;
use prompt::Target;
#[cfg(test)]
mod tests;
use evidence::Sample;

pub(super) const DDL: &str = r#"
CREATE INDEX memory_feedback ON feedback_events(owner_id,space_id,json_extract(payload_json,'$.sid'),event_type,created_at_ms);
CREATE INDEX memory_summary ON session_summaries(owner_id,space_id,session_id,invalidated_at_ms);
"#;
const REVISION: &str = "ERR_REVISION_CONFLICT";
const EXPLICIT: &str = "explicit_default";
const INFERRED: &str = "inferred_ref";

#[derive(Clone, Copy, Deserialize, Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Preference {
    Concise,
    Detailed,
    List,
    Report,
    Code,
}
impl Preference {
    fn label(self) -> &'static str {
        match self {
            Self::Concise => "简洁回答，先给结论",
            Self::Detailed => "详细说明步骤与依据",
            Self::List => "优先整理为清单",
            Self::Report => "优先整理为报告",
            Self::Code => "优先给出代码示例",
        }
    }
    fn slot(self) -> &'static str {
        match self {
            Self::Concise | Self::Detailed => "verbosity",
            _ => "format",
        }
    }
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Context {
        cache: Option<String>,
    },
    Search {
        query: String,
        limit: Option<usize>,
    },
    Mode {
        mode: String,
        revision: i64,
    },
    Feedback {
        task: String,
        positive: bool,
        revision: i64,
    },
    WithdrawFeedback {
        task: String,
        revision: i64,
    },
    SkillFeedback {
        task: String,
        digest: String,
        flagged: bool,
        revision: i64,
    },
    AdoptReference {
        id: String,
        revision: i64,
    },
    Suggestions {
        enabled: bool,
        revision: i64,
    },
    Note {
        text: String,
        revision: i64,
    },
    Correct {
        task: String,
        text: String,
        revision: i64,
    },
    DraftPrompt {
        target: Target,
        source: String,
        text: String,
        revision: i64,
    },
    ApprovePrompt {
        target: Target,
        draft: String,
        revision: i64,
    },
    RevokePrompt {
        target: Target,
        revision: i64,
    },
    Set {
        value: Preference,
        remote: bool,
        revision: i64,
    },
    Undo {
        id: String,
        revision: i64,
    },
    Restore {
        id: String,
        revision: i64,
    },
}
#[derive(Debug)]
struct Entry {
    confirmed: bool,
    id: String,
    value: Preference,
    explicit: bool,
    state: String,
    revision: i64,
    quality: String,
    last: i64,
    evidence: Vec<String>,
    permit: Option<String>,
}
impl Entry {
    fn active(&self) -> bool {
        self.confirmed && self.state == "current" && self.quality != "quarantined"
    }
    fn supported(&self, samples: &[Sample]) -> bool {
        support_score(samples, self.value, self.evidence.len()) >= 2
            && self.evidence.iter().all(|id| {
                samples
                    .iter()
                    .any(|s| s.source == *id && s.supports(self.value))
            })
    }
    fn restorable(&self, samples: &[Sample], entries: &[Entry]) -> bool {
        self.confirmed
            && (matches!(self.state.as_str(), "suppressed" | "revoked")
                || self.state == "current"
                    && matches!(self.quality.as_str(), "downranked" | "quarantined"))
            && (self.explicit || self.supported(samples))
            && !entries.iter().any(|e| {
                e.id != self.id && e.state == "current" && e.value.slot() == self.value.slot()
            })
    }
}
struct MemoryPort<'a> {
    db: &'a Connection,
    owner: &'a str,
    space: &'a str,
    sid: &'a str,
}
impl<'a> MemoryPort<'a> {
    fn bind(db: &'a Connection, owner: &'a str, space: &'a str, sid: &'a str) -> Result<Self> {
        if !valid_id(owner) || !valid_id(space) || !valid_id(sid) {
            return Err(DENIED);
        }
        transition::enabled(db, owner, space)?;
        sessions::head(db, owner, space, sid)?;
        Ok(Self {
            db,
            owner,
            space,
            sid,
        })
    }
    fn key(&self) -> [&str; 3] {
        [self.owner, self.space, self.sid]
    }
    fn memory_id(&self, value: Preference) -> String {
        digest(&("preference.v1", self.key(), value))
    }
    fn permit(&self) -> Option<String> {
        let p = cloud::permit(self.db, self.owner, self.space, self.sid).ok()?;
        cloud::allowed(self.db, self.owner, self.space, self.sid, &p)
            .ok()?
            .then_some(p)
    }
    // The existing local_spaces profile_revision is not a memory version.
    // Track a session's monotonically increasing local event/quality revisions.
    fn revision(&self) -> Result<i64> {
        self.db.query_row("SELECT 1+
            (SELECT count(*) FROM feedback_events f WHERE f.owner_id=?1 AND f.space_id=?2
             AND ((f.event_type GLOB 'memory.*' AND json_extract(f.payload_json,'$.sid')=?3)
             OR (f.event_type IN ('task.review','task.review.retract') AND EXISTS(
                SELECT 1 FROM tasks t WHERE t.owner_id=?1 AND t.space_id=?2 AND t.session_id=?3 AND t.task_id=f.task_id))))
           +(SELECT coalesce(sum(1+quality_revision),0) FROM memories
              WHERE owner_id=?1 AND space_id=?2 AND scope_id=?3)",self.key(),|r|r.get(0)).map_err(db_error)
    }
    fn mode(&self) -> Result<String> {
        self.db
            .query_row(
                "SELECT json_extract(payload_json,'$.mode') FROM feedback_events
            WHERE owner_id=? AND space_id=? AND json_extract(payload_json,'$.sid')=?
            AND event_type='memory.mode' AND privacy_mode='local_only' ORDER BY rowid DESC LIMIT 1",
                self.key(),
                |r| r.get(0),
            )
            .optional()
            .map_err(db_error)
            .map(|v| v.unwrap_or_else(|| "hybrid".to_owned()))
    }
    fn record_event(&self, kind: &str, task: Option<&str>, mut body: Value) -> Result<String> {
        body["sid"] = json!(self.sid);
        let id = digest(&("memory.v1", self.key(), kind, task, &body));
        let local = scope(self.owner, self.space, json!([]));
        let changed = self
            .db
            .execute(
                "INSERT INTO feedback_events
            (owner_id,space_id,event_id,task_id,event_type,payload_json,privacy_mode,scope_json)
            VALUES(?,?,?,?,?,?,'local_only',?) ON CONFLICT(owner_id,space_id,event_id) DO NOTHING",
                params![
                    self.owner,
                    self.space,
                    id,
                    task,
                    kind,
                    body.to_string(),
                    local.to_string()
                ],
            )
            .map_err(db_error)?;
        if changed != 0 {
            event(
                self.db,
                self.owner,
                self.space,
                task,
                &format!("{kind}.{id}"),
                json!({"event":id,"rule":1}),
            )?;
        }
        Ok(id)
    }
    fn entries(&self) -> Result<Vec<Entry>> {
        let mut q=self.db.prepare("SELECT memory_id,value_json,origin,state,revision,quality_state,
            max(created_at_ms,coalesce(last_used_at_ms,0)),evidence_json,privacy_mode,scope_json,value_hash,slot_key
            FROM memories m WHERE owner_id=? AND space_id=? AND scope_id=? AND is_head=1 AND deleted_at_ms IS NULL
              AND slot_key<>'instruction'
              AND NOT EXISTS(SELECT 1 FROM memories n WHERE n.owner_id=m.owner_id AND n.space_id=m.space_id
                              AND n.memory_id=m.memory_id AND n.revision>m.revision)
              AND (m.privacy_mode='local_only' OR EXISTS(
                  SELECT 1 FROM feedback_events f WHERE f.owner_id=m.owner_id AND f.space_id=m.space_id
                    AND f.event_id=m.source_event_id AND f.event_type='memory.set'
                    AND json_extract(f.payload_json,'$.sid')=m.scope_id
                    AND json_extract(f.payload_json,'$.remote')=1
                    AND json_extract(f.payload_json,'$.value')=json_extract(m.value_json,'$')))
            ORDER BY profile_revision DESC,memory_id LIMIT 6").map_err(db_error)?;
        let mut rows = q.query(self.key()).map_err(db_error)?;
        let mut out = Vec::new();
        while let Some(r) = rows.next().map_err(db_error)? {
            let field = |i| r.get::<_, String>(i).map_err(db_error);
            let raw = record::parse(&field(1)?)?;
            let value: Preference = serde_json::from_value(raw.clone()).map_err(|_| DENIED)?;
            let id = field(0)?;
            let explicit = field(2)? == EXPLICIT;
            let privacy = field(8)?;
            let origin = record::parse(&field(9)?)?;
            let permit = origin["model_permit"].as_str().map(str::to_owned);
            let mut expected_scope = scope(self.owner, self.space, json!([]));
            expected_scope["session_id"] = json!(self.sid);
            if let Some(p) = &permit {
                if !explicit || privacy != "sync_to_platform" || p.len() != 64 {
                    return Err(DENIED);
                }
                expected_scope["model_permit"] = json!(p);
                expected_scope["privacy_mode"] = json!(privacy);
            } else if privacy != "local_only" {
                return Err(DENIED);
            }
            if origin != expected_scope
                || self.memory_id(value) != id
                || digest(&raw) != field(10)?
                || value.slot() != field(11)?
            {
                return Err(DENIED);
            }
            let revision = r.get(4).map_err(db_error)?;
            let evidence: Vec<String> = serde_json::from_str(&field(7)?).map_err(|_| DENIED)?;
            let state = field(3)?;
            out.push(Entry {
                confirmed: explicit || self.confirmed(&id, revision, &state, &evidence)?,
                id,
                value,
                explicit,
                state,
                revision,
                quality: field(5)?,
                last: r.get(6).map_err(db_error)?,
                evidence,
                permit,
            });
        }
        Ok(out)
    }
    fn append(&self, entry: &Entry, source: &str) -> Result<()> {
        let permit = entry.permit.as_deref();
        if !entry.explicit && permit.is_some() {
            return Err(DENIED);
        }
        let mut local = scope(self.owner, self.space, json!([]));
        local["session_id"] = json!(self.sid);
        let privacy = if let Some(p) = permit {
            local["model_permit"] = json!(p);
            local["privacy_mode"] = json!("sync_to_platform");
            "sync_to_platform"
        } else {
            "local_only"
        };
        let previous = (entry.revision > 0).then_some(entry.revision);
        if let Some(version) = previous {
            let changed=self.db.execute("UPDATE memories SET is_head=0 WHERE owner_id=? AND space_id=? AND scope_id=? AND memory_id=? AND revision=? AND is_head=1",
                params![self.owner,self.space,self.sid,entry.id,version]).map_err(db_error)?;
            if changed != 1 {
                return Err(REVISION);
            }
        }
        let revision = self.revision()? + 1;
        let op = digest(&(self.key(), &entry.id, revision, source));
        let raw = json!(entry.value);
        let origin = if entry.explicit { EXPLICIT } else { INFERRED };
        self.db.execute("INSERT INTO memories(owner_id,space_id,memory_id,scope_id,slot_key,value_json,value_hash,
            origin,source_event_id,profile_revision,is_head,state,evidence_json,search_tokens,privacy_mode,scope_json,
            revision,base_revision,operation_id,origin_device_id)
            VALUES(?,?,?,?,?,?,?,?,?,?,1,?,?,?,?,?,?,?,?,?)",
            params![self.owner,self.space,entry.id,self.sid,entry.value.slot(),raw.to_string(),digest(&raw),origin,source,
                    revision,entry.state,json!(entry.evidence).to_string(),entry.value.label(),privacy,local.to_string(),
                    entry.revision+1,previous,op,digest(&(self.owner,"device"))]).map_err(db_error)?;
        event(
            self.db,
            self.owner,
            self.space,
            None,
            &format!("memory.revision.{op}"),
            json!({"event":source,"rule":1,"origin":origin,"from":previous,"to":entry.revision+1,
                "state":entry.state,"evidence":entry.evidence,"revision":revision}),
        )
    }

    fn manage(&self, request: &Request, samples: &[Sample]) -> Result<()> {
        let revision = match request {
            Request::Context { .. } | Request::Search { .. } => return Ok(()),
            Request::Mode { revision, .. }
            | Request::WithdrawFeedback { revision, .. }
            | Request::SkillFeedback { revision, .. }
            | Request::AdoptReference { revision, .. }
            | Request::Suggestions { revision, .. }
            | Request::Note { revision, .. }
            | Request::Correct { revision, .. }
            | Request::DraftPrompt { revision, .. }
            | Request::ApprovePrompt { revision, .. }
            | Request::RevokePrompt { revision, .. }
            | Request::Set { revision, .. }
            | Request::Undo { revision, .. }
            | Request::Restore { revision, .. }
            | Request::Feedback { revision, .. } => *revision,
        };
        if revision != self.revision()? {
            return Err(REVISION);
        }
        match request {
            Request::AdoptReference { id, .. } => self.adopt_reference(samples, id)?,
            Request::SkillFeedback {
                task,
                digest,
                flagged,
                ..
            } => self.skill_feedback(samples, task, digest, *flagged, revision)?,
            Request::Suggestions { enabled, .. } => {
                if self.suggestions_enabled()? != *enabled {
                    self.record_event(
                        "memory.suggestions",
                        None,
                        json!({"enabled":enabled,"revision":revision}),
                    )?;
                }
            }
            Request::WithdrawFeedback { task, .. } => {
                let sample = samples
                    .iter()
                    .find(|s| s.id == *task && s.accepted)
                    .ok_or(DENIED)?;
                if sample.positive.is_some() {
                    self.record_event("memory.feedback",Some(task),
                        json!({"positive":null,"review":sample.source,"root":sample.root,"revision":revision}))?;
                }
            }
            Request::Note { text, .. } => self.set_note(text)?,
            Request::Correct { task, text, .. } => self.correct(samples, task, text)?,
            Request::DraftPrompt {
                target,
                source,
                text,
                ..
            } => self.save_draft(*target, source, text)?,
            Request::ApprovePrompt { target, draft, .. } => self.approve_prompt(*target, draft)?,
            Request::RevokePrompt { target, .. } => self.revoke_prompt(*target)?,
            Request::Mode { mode, .. } => {
                if !matches!(mode.as_str(), "hybrid" | "deep_dialectic") {
                    return Err(INVALID);
                }
                if self.mode()? != *mode {
                    self.record_event(
                        "memory.mode",
                        None,
                        json!({"mode":mode,"revision":revision}),
                    )?;
                }
            }
            Request::Feedback { task, positive, .. } => {
                let sample = samples
                    .iter()
                    .find(|s| s.id == *task && s.accepted)
                    .ok_or(DENIED)?;
                if sample.positive != Some(*positive) {
                    let vote = self.record_event(
                        "memory.feedback",
                        Some(task),
                        json!({"positive":positive,
                        "review":sample.source,"root":sample.root,"revision":revision}),
                    )?;
                    if *positive {
                        self.verified_use(sample, &vote)?;
                    }
                }
            }
            Request::Set { value, remote, .. } => {
                let permit = if *remote {
                    Some(self.permit().ok_or(DENIED)?)
                } else {
                    None
                };
                let event = self.record_event(
                    "memory.set",
                    None,
                    json!({"value":value,"remote":remote,"revision":revision}),
                )?;
                let mut previous = 0;
                for mut old in self.entries()? {
                    if old.value == *value {
                        previous = old.revision;
                    } else if old.value.slot() == value.slot() && old.state == "current" {
                        old.state = if old.explicit {
                            "suppressed"
                        } else {
                            "revoked"
                        }
                        .to_owned();
                        old.permit = None;
                        self.append(&old, &event)?;
                    }
                }
                self.append(
                    &Entry {
                        confirmed: true,
                        id: self.memory_id(*value),
                        value: *value,
                        explicit: true,
                        state: "current".into(),
                        revision: previous,
                        quality: "active".into(),
                        last: 0,
                        evidence: vec![],
                        permit,
                    },
                    &event,
                )?;
            }
            Request::Undo { id, .. } | Request::Restore { id, .. } => {
                let undo = matches!(request, Request::Undo { .. });
                if id == &self.note_id() {
                    return self.toggle_note(samples, undo);
                }
                let mut entries = self.entries()?;
                let index = entries.iter().position(|e| e.id == *id).ok_or(DENIED)?;
                let mut entry = entries.swap_remove(index);
                if !undo {
                    if !entry.restorable(samples, &entries) {
                        return Err(DENIED);
                    }
                } else if entry.state != "current" {
                    return Err(REVISION);
                }
                let event = self.record_event(
                    if undo {
                        "memory.undo"
                    } else {
                        "memory.restore"
                    },
                    None,
                    json!({"id":id,"revision":revision}),
                )?;
                entry.state = if undo { "suppressed" } else { "current" }.to_owned();
                // A restore never restores a past network permission.
                entry.permit = None;
                self.append(&entry, &event)?;
                if !undo && !entry.explicit {
                    self.confirm_reference(id, entry.revision + 1, &entry.evidence)?;
                }
            }
            _ => return Err(INVALID),
        }
        Ok(())
    }
    fn refresh(
        &self,
        samples: &[Sample],
        changed_task: Option<&str>,
        changed_mode: bool,
        new_root: bool,
    ) -> Result<()> {
        self.refresh_instruction(samples)?;
        let now: i64 = self
            .db
            .query_row(
                "SELECT CAST(unixepoch('subsec')*1000 AS INTEGER)",
                [],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        let entries = self.entries()?;
        for e in entries
            .iter()
            .filter(|e| !e.explicit && e.state == "current")
        {
            let quality = if e.quality == "quarantined" || !e.supported(samples) {
                "quarantined"
            } else {
                idle_quality(now, e.last)
            };
            if quality != e.quality {
                self.db.execute("UPDATE memories SET quality_state=?,quality_revision=quality_revision+1
                    WHERE owner_id=? AND space_id=? AND scope_id=? AND memory_id=? AND revision=? AND is_head=1 AND origin='inferred_ref'",
                    params![quality,self.owner,self.space,self.sid,e.id,e.revision]).map_err(db_error)?;
                let revision = self.revision()?;
                let op = digest(&(self.key(), &e.id, revision));
                event(
                    self.db,
                    self.owner,
                    self.space,
                    None,
                    &format!("memory.quality.{op}"),
                    json!({"id":e.id,"from":e.quality,"to":quality,"revision":revision,"rule":1}),
                )?;
            }
        }
        if changed_task.is_none() && !changed_mode {
            return Ok(());
        }
        // A bounded local pro/contra pass. Hybrid checks the changed signal;
        // deep mode additionally revisits dormant hypotheses every two roots.
        let deep = self.mode()? == "deep_dialectic"
            && (changed_mode
                || if bots::learning::installed(self.db)? {
                    // Feedback or a replay of a pair's second member must
                    // not retrigger the already consumed review.
                    match changed_task.filter(|_| new_root) {
                        Some(task) => self
                            .db
                            .query_row(
                                "SELECT EXISTS(SELECT 1 FROM review_seen s
                        JOIN review_pair p ON p.owner_id=s.owner_id AND p.space_id=s.space_id
                        AND p.session_id=s.session_id AND p.second_id=s.id
                        WHERE s.owner_id=? AND s.space_id=? AND s.session_id=? AND s.root_id=?)",
                                [self.owner, self.space, self.sid, task],
                                |r| r.get(0),
                            )
                            .map_err(db_error)?,
                        None => false,
                    }
                } else {
                    samples.len() % 2 == 0
                });
        let candidates = [
            Preference::Concise,
            Preference::Detailed,
            Preference::List,
            Preference::Report,
            Preference::Code,
        ];
        for slot in ["verbosity", "format"] {
            if entries
                .iter()
                .any(|e| e.state == "current" && e.value.slot() == slot)
            {
                continue;
            }
            let mut ranked = Vec::new();
            for value in candidates.iter().copied().filter(|v| v.slot() == slot) {
                let prior = entries.iter().find(|e| e.value == value);
                if prior.is_some_and(|e| e.explicit || e.state == "suppressed") {
                    continue;
                }
                let sources = support(samples, value);
                let score = support_score(samples, value, sources.len());
                if score >= 2 {
                    ranked.push((value, sources, score, prior.map_or(0, |e| e.revision)));
                }
            }
            ranked.sort_by_key(|item| std::cmp::Reverse(item.2));
            let Some((value, evidence, score, revision)) = ranked.first() else {
                continue;
            };
            if ranked.get(1).is_some_and(|e| e.2 == *score) {
                continue;
            }
            if !deep
                && !samples
                    .iter()
                    .any(|s| Some(s.id.as_str()) == changed_task && s.supports(*value))
            {
                continue;
            }
            let source = &evidence[0];
            self.append(
                &Entry {
                    confirmed: false,
                    id: self.memory_id(*value),
                    value: *value,
                    explicit: false,
                    state: "current".into(),
                    revision: *revision,
                    quality: "active".into(),
                    last: now,
                    evidence: evidence.clone(),
                    permit: None,
                },
                source,
            )?;
        }
        Ok(())
    }
    fn search_memory(
        &self,
        entries: &[Entry],
        samples: &[Sample],
        request: &Request,
    ) -> Result<Vec<Value>> {
        let mut items = vec![];
        let filter = if let Request::Search { query, limit } = request {
            if query.len() > 128
                || query.chars().any(char::is_control)
                || !(1..=50).contains(&limit.unwrap_or(50))
            {
                return Err(INVALID);
            }
            Some((query.trim().to_lowercase(), limit.unwrap_or(50)))
        } else {
            None
        };
        for e in entries {
            if let Some((query, limit)) = &filter {
                if !e.active()
                    || items.len() >= *limit
                    || !(e.value.label().contains(query)
                        || json!(e.value).to_string().contains(query))
                {
                    continue;
                }
            }
            items.push(json!({"id":e.id,"value":e.value,"label":e.value.label(),"origin":if e.explicit{EXPLICIT}else{INFERRED},
                "state":e.state,"quality":e.quality,"count":e.evidence.len(),"remote":e.permit.is_some(),
                "confirmed":e.confirmed,"restorable":e.restorable(samples, entries),
                "sources":sources(samples,&e.evidence),"pending":!e.confirmed && e.state=="current" && e.quality!="quarantined"}));
        }
        Ok(items)
    }
    fn build_turn_context(
        &self,
        request: &Request,
        samples: &[Sample],
        complete: bool,
    ) -> Result<Value> {
        let mut entries = self.entries()?;
        if !complete {
            entries.retain(|e| e.explicit || e.supported(samples));
        }
        entries.sort_by_key(|e| (!e.explicit, e.quality != "active", e.id.clone()));
        let summary = self.summarize(samples, complete)?;
        let mut items = self.search_memory(&entries, samples, request)?;
        let personal = self.personal_defaults(&entries)?;
        let mut local = entries
            .iter()
            .filter(|e| e.active())
            .map(|e| e.value.label().to_string())
            .collect::<Vec<_>>();
        let note = self
            .note()?
            .filter(|n| complete || n.explicit || n.supported(samples));
        if let Some(n) = note.as_ref() {
            if n.active() && n.confirmed {
                local.push(n.text.clone());
            }
            let visible = match request {
                Request::Search { query, limit } => {
                    n.active()
                        && n.confirmed
                        && items.len() < limit.unwrap_or(50)
                        && n.text.to_lowercase().contains(&query.trim().to_lowercase())
                }
                _ => true,
            };
            if visible {
                let mut item = n.item(self, samples);
                item["sources"] = json!(sources(samples, &n.evidence));
                items.push(item);
            }
        }
        let (remote, _, prompts) = self.projections(&entries)?;
        let enabled = self.suggestions_enabled()?;
        items.retain(|i| i["confirmed"] == true || enabled && i["state"] == "current");
        let suggestions = self.suggestions(samples, enabled);
        let remote_allowed = self.permit().is_some();
        let mode = self.mode()?;
        let revision = self.revision()?;
        let cache = digest(&(
            self.key(),
            sessions::head(self.db, self.owner, self.space, self.sid)?.0,
            transition::gate(self.db, self.owner, self.space)?,
            context::profile(self.db, self.owner, self.space)?.0,
            revision,
            &mode,
            &items,
            &summary,
            &local,
            &personal,
            &remote,
            &prompts,
            &suggestions,
            remote_allowed,
            samples.iter().map(|s| &s.source).collect::<Vec<_>>(),
        ));
        let changed = !matches!(request,Request::Context{cache:Some(old)} if old==&cache);
        Ok(
            json!({"revision":revision,"items":items,"local":local,"personal":personal,"remote":remote,"mode":mode,"prompts":prompts,
            "summary":summary,"cache":cache,"changed":changed,"remoteAllowed":remote_allowed,"suggestions":suggestions,
            "delta":if changed{json!({"replace":local,"summary":summary})}else{Value::Null}}),
        )
    }
}

fn sources<'a>(samples: &'a [Sample], proof: &[String]) -> Vec<&'a str> {
    samples
        .iter()
        .filter(|s| s.accepted && proof.contains(&s.source))
        .map(|s| s.id.as_str())
        .collect()
}

fn support(samples: &[Sample], value: Preference) -> Vec<String> {
    samples
        .iter()
        .filter(|s| s.supports(value))
        .map(|s| s.source.clone())
        .collect()
}
fn support_score(samples: &[Sample], value: Preference, count: usize) -> usize {
    let opposed = samples
        .iter()
        .filter(|s| s.value == value && s.positive == Some(false))
        .count();
    count.saturating_sub(opposed)
}
fn idle_quality(now: i64, last: i64) -> &'static str {
    match now.saturating_sub(last) / 86_400_000 {
        180.. => "quarantined",
        90.. => "downranked",
        _ => "active",
    }
}

/// Called by both review commit paths. Old owners and disabled/archived
/// sessions may still settle their ledger; they cannot train this profile.
pub fn record_review(db: &Connection, owner: &str, space: &str, sid: &str, id: &str) -> Result<()> {
    if db.is_autocommit() {
        return Err(DENIED);
    }
    let new_root = if bots::learning::installed(db)? {
        // The same transaction appends a root at most once. Neither a
        // replay nor a projection read can advance the review clock.
        db.execute(
            "INSERT INTO review_seen(owner_id,space_id,session_id,root_id,event_id)
          SELECT r.owner_id,r.space_id,r.session_id,r.root_id,r.event_id FROM review_live r
          WHERE r.owner_id=? AND r.space_id=? AND r.session_id=? AND r.task_id=?
            AND NOT EXISTS(SELECT 1 FROM review_legacy_root l WHERE l.owner_id=r.owner_id
                AND l.space_id=r.space_id AND l.session_id=r.session_id AND l.root_id=r.root_id)
            AND NOT EXISTS(SELECT 1 FROM review_seen s WHERE s.owner_id=r.owner_id
                AND s.space_id=r.space_id AND s.session_id=r.session_id AND s.root_id=r.root_id)",
            [owner, space, sid, id],
        )
        .map_err(db_error)?
            == 1
    } else {
        false
    };
    let port = match MemoryPort::bind(db, owner, space, sid) {
        Ok(p) => p,
        Err(UNAVAILABLE) => return Err(UNAVAILABLE),
        Err(_) => return Ok(()),
    };
    port.cloud_review(id)?;
    let (samples, complete) = port.checked_samples()?;
    if complete && samples.iter().any(|s| s.id == id) {
        port.refresh(&samples, Some(id), false, new_root)?;
        port.summarize(&samples, true)?;
    }
    Ok(())
}

/// The caller binds the authenticated project and session independently of
/// the request. All management operations and derived updates share one CAS.
pub fn handle(
    db: &mut Connection,
    owner: &str,
    space: &str,
    sid: &str,
    request: Value,
) -> Result<Value> {
    let command: Request = serde_json::from_value(request).map_err(|_| INVALID)?;
    let _resources = gateway::prefetch(db, owner, space)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let port = MemoryPort::bind(&tx, owner, space, sid)?;
    let (mut samples, mut complete) = port.checked_samples()?;
    let changed_mode = match &command {
        Request::Mode { mode, .. } => !bots::learning::installed(&tx)? || *mode != port.mode()?,
        _ => false,
    };
    port.manage(&command, &samples)?;
    if matches!(
        command,
        Request::Feedback { .. }
            | Request::WithdrawFeedback { .. }
            | Request::Correct { .. }
            | Request::SkillFeedback { .. }
    ) {
        (samples, complete) = port.checked_samples()?;
    }
    let feedback = match &command {
        Request::Feedback { task, .. }
        | Request::WithdrawFeedback { task, .. }
        | Request::Correct { task, .. } => Some(task.as_str()),
        _ => None,
    };
    if complete {
        port.refresh(&samples, feedback, changed_mode, false)?;
    }
    let result = port.build_turn_context(&command, &samples, complete)?;
    tx.commit().map_err(db_error)?;
    Ok(result)
}

/// Read-only task projection. The caller already pins the preview transaction.
/// Recheck evidence and time even when no UI context has been built recently.
pub fn local(db: &Connection, owner: &str, space: &str, sid: &str) -> Result<Vec<String>> {
    Ok(local_turn(db, owner, space, sid, true)?.0)
}

pub(super) fn local_turn(
    db: &Connection,
    owner: &str,
    space: &str,
    sid: &str,
    checklist: bool,
) -> Result<(Vec<String>, Option<String>)> {
    let version: i64 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(db_error)?;
    if version < 6 {
        return Ok((vec![], None));
    }
    let port = match MemoryPort::bind(db, owner, space, sid) {
        Ok(port) => port,
        Err(UNAVAILABLE) => return Err(UNAVAILABLE),
        Err(_) => return Ok((vec![], None)),
    };
    local_values(db, &port, None, checklist)
}

pub(super) struct CheckedLocal {
    pub labels: Vec<String>,
    pub learning: Option<String>,
    pub versions: Vec<(String, i64)>,
}

// The standalone protocol must distinguish an empty projection from a failed binding.
pub(super) fn checked_local(
    db: &Connection,
    owner: &str,
    space: &str,
    sid: &str,
) -> Result<CheckedLocal> {
    let port = MemoryPort::bind(db, owner, space, sid)?;
    let mut versions = Vec::new();
    let (labels, learning) = local_values(db, &port, Some(&mut versions), true)?;
    versions.sort_unstable();
    Ok(CheckedLocal {
        labels,
        versions,
        learning,
    })
}

fn local_values(
    db: &Connection,
    port: &MemoryPort<'_>,
    mut versions: Option<&mut Vec<(String, i64)>>,
    checklist: bool,
) -> Result<(Vec<String>, Option<String>)> {
    let mut entries = port.entries()?;
    let note = port.note()?;
    if versions.is_some() {
        // The desktop projection may filter invalid or revoked rows. A current
        // head dropped by a source/permission predicate cannot prove absence.
        let count: i64 = db
            .query_row(
                "SELECT count(*) FROM memories WHERE owner_id=? AND space_id=?
            AND scope_id=? AND is_head=1 AND deleted_at_ms IS NULL AND state='current'",
                port.key(),
                |r| r.get(0),
            )
            .map_err(db_error)?;
        if count
            != entries.iter().filter(|e| e.state == "current").count() as i64
                + i64::from(note.as_ref().is_some_and(|n| n.active()))
            || entries
                .iter()
                .any(|e| e.confirmed && e.state == "current" && !e.active())
        {
            return Err(DENIED);
        }
    }
    entries.retain(Entry::active);
    if entries.iter().any(|e| !e.explicit) {
        let samples = port.samples()?;
        let now: i64 = db
            .query_row(
                "SELECT CAST(unixepoch('subsec')*1000 AS INTEGER)",
                [],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        for e in entries.iter_mut().filter(|e| !e.explicit) {
            e.quality = if e.supported(&samples) {
                idle_quality(now, e.last)
            } else {
                "quarantined"
            }
            .into();
        }
    }
    entries.sort_by_key(|e| (!e.explicit, e.quality != "active", e.id.clone()));
    let (personal, revision) = port.personal_defaults_versioned(&entries)?;
    if let Some(proof) = versions.as_mut() {
        for entry in &entries {
            if !entry.active() {
                return Err(DENIED);
            }
            proof.push((entry.id.clone(), entry.revision));
        }
        if !personal.is_empty() {
            proof.push(("personal".into(), revision));
        }
    }
    let mut local = entries
        .into_iter()
        .filter(Entry::active)
        .map(|e| e.value)
        .chain(personal)
        .map(|v| v.label().to_owned())
        .collect::<Vec<_>>();
    if let Some(n) = note.filter(|n| n.active() && n.confirmed) {
        if n.explicit || n.supported(&port.samples()?) {
            if let Some(proof) = versions.as_mut() {
                proof.push((port.note_id(), n.version));
            }
            local.push(n.text);
        } else if versions.is_some() {
            return Err(DENIED);
        }
    }
    let mut learning = None;
    if checklist
        && !local
            .iter()
            .any(|s| s == Preference::Concise.label() || s == Preference::Detailed.label())
        && bots::learning::installed(db)?
    {
        if let Some(source) = bots::learning::detail_source(db, port.owner, port.space, port.sid)? {
            local.push(Preference::Detailed.label().to_owned());
            learning = Some(digest(&source));
            if let Some(v) = versions {
                v.push(source);
            }
        }
    }
    Ok((local, learning))
}

/// Production senders must re-query this projection at disclosure and again
/// at reservation; a renderer-provided cache or a summary is never accepted.
pub fn remote(db: &Connection, owner: &str, space: &str, sid: &str) -> Result<Vec<String>> {
    Ok(remote_projection(db, owner, space, sid)?.0)
}

pub fn remote_binding(db: &Connection, owner: &str, space: &str, sid: &str) -> Result<String> {
    Ok(remote_projection(db, owner, space, sid)?.1)
}

/// A new model grant cannot restore an earlier human decision, even when
/// the model policy digest happens to be the same.
pub(super) fn reset_grants(db: &Connection, owner: &str, space: &str, sid: &str) -> Result<()> {
    let port = MemoryPort::bind(db, owner, space, sid)?;
    port.reset_prompt(Target::Preference)?;
    port.reset_prompt(Target::Skill)?;
    for mut entry in port.entries()?.into_iter().filter(|e| e.permit.is_some()) {
        entry.permit = None;
        let event = port.record_event(
            "memory.reset",
            None,
            json!({"id":entry.id,"revision":port.revision()?}),
        )?;
        port.append(&entry, &event)?;
    }
    Ok(())
}

pub(super) fn clear_skill_prompt(
    db: &Connection,
    owner: &str,
    space: &str,
    sid: &str,
) -> Result<()> {
    MemoryPort::bind(db, owner, space, sid)?.revoke_prompt(Target::Skill)
}

/// Scope directory evidence to this synchronous operation. Outer callers
/// open their own transaction after this call, never across network I/O.
pub fn prepare_evidence(db: &Connection, owner: &str, space: &str) -> Result<impl Drop> {
    gateway::prefetch(db, owner, space)
}

/// Use one snapshot for both the disclosed text and the non-exportable approval
/// fingerprint. Equal text approved a second time must invalidate the old send.
pub fn remote_projection(
    db: &Connection,
    owner: &str,
    space: &str,
    sid: &str,
) -> Result<(Vec<String>, String)> {
    let read = |db: &Connection| {
        let port = MemoryPort::bind(db, owner, space, sid)?;
        let mut entries = port.entries()?;
        entries.sort_by_key(|e| e.id.clone());
        let (labels, binding, _) = port.projections(&entries)?;
        Ok((labels, binding))
    };
    if db.is_autocommit() {
        let _resources = prepare_evidence(db, owner, space)?;
        let tx = db.unchecked_transaction().map_err(db_error)?;
        read(&tx)
    } else {
        read(db)
    }
}
