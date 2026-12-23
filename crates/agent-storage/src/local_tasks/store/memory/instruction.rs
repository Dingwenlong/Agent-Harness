//! Free-form directions are always local. Only a repeated, prospective direction
//! can become a reference. A correction replaces the signal from that root.
use super::*;
use std::collections::BTreeMap;

pub(super) fn safe_line(text: &str) -> bool {
    !text.is_empty()
        && text.trim() == text
        && text.len() <= 720
        && text.chars().count() <= 240
        && text.chars().any(char::is_alphanumeric)
        && text.chars().all(|c| {
            !c.is_control()
                && !matches!(c,
        '\u{ad}'|'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|
        '\u{2060}'..='\u{206f}'|'\u{feff}')
        })
}
pub(super) fn normalize(text: &str) -> Option<String> {
    let mut clean = text.trim().trim_end_matches(['。', '！', '.', '!']).trim();
    for prefix in ["以后", "下次", "今后", "每次", "请始终", "请"] {
        if let Some(rest) = clean.strip_prefix(prefix) {
            clean = rest.trim_start_matches(['，', ',', ' ']);
        }
    }
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    (safe_line(&clean) && clean.chars().count() >= 4).then_some(clean)
}
pub(super) fn from_goal(goal: &str) -> Option<String> {
    // Avoid mining arbitrary prose, quoted examples or the model's response.
    goal.split(['。', '！', '；', ';', '\n'])
        .map(str::trim)
        .filter(|s| {
            ["以后", "下次", "今后", "每次", "请始终"]
                .iter()
                .any(|p| s.starts_with(p))
        })
        .find_map(normalize)
}
pub(super) struct Note {
    pub confirmed: bool,
    pub text: String,
    pub version: i64,
    pub explicit: bool,
    state: String,
    pub evidence: Vec<String>,
}
impl Note {
    pub fn active(&self) -> bool {
        self.state == "current"
    }
    pub fn supported(&self, samples: &[Sample]) -> bool {
        self.evidence.len() >= 2
            && self.evidence.iter().all(|id| {
                samples.iter().any(|s| {
                    s.source == *id && s.accepted && s.instruction.as_deref() == Some(&self.text)
                })
            })
    }
    fn restorable(&self, samples: &[Sample]) -> bool {
        self.state == "suppressed" && self.confirmed && (self.explicit || self.supported(samples))
    }
    pub fn item(&self, p: &MemoryPort<'_>, samples: &[Sample]) -> Value {
        json!({"id":p.note_id(),"value":"instruction","label":self.text,"version":self.version,
            "origin":if self.explicit {EXPLICIT}else{INFERRED},"state":self.state,"quality":"active",
            "confirmed":self.confirmed,"restorable":self.restorable(samples),
            "count":self.evidence.len(),"remote":false,"pending":self.active() && !self.confirmed})
    }
}
impl MemoryPort<'_> {
    pub(super) fn note_id(&self) -> String {
        digest(&("instruction.v1", self.key()))
    }
    pub(super) fn note(&self) -> Result<Option<Note>> {
        let mut stmt = self
            .db
            .prepare(
                "SELECT value_json,origin,state,revision,evidence_json,value_hash,scope_json
            FROM memories WHERE owner_id=? AND space_id=? AND scope_id=? AND memory_id=?
            AND slot_key='instruction' AND is_head=1 AND privacy_mode='local_only'
            AND deleted_at_ms IS NULL AND quality_state='active'
            AND revision=(SELECT MAX(revision) FROM memories n WHERE n.owner_id=memories.owner_id
              AND n.space_id=memories.space_id AND n.memory_id=memories.memory_id)",
            )
            .map_err(db_error)?;
        let mut rows = stmt
            .query(params![self.owner, self.space, self.sid, self.note_id()])
            .map_err(db_error)?;
        let Some(r) = rows.next().map_err(db_error)? else {
            return Ok(None);
        };
        let field = |n| r.get::<_, String>(n).map_err(db_error);
        let text: String = serde_json::from_str(&field(0)?).map_err(|_| DENIED)?;
        let mut expected = scope(self.owner, self.space, json!([]));
        expected["session_id"] = json!(self.sid);
        if !safe_line(&text) || digest(&text) != field(5)? || record::parse(&field(6)?)? != expected
        {
            return Err(DENIED);
        }
        let version = r.get(3).map_err(db_error)?;
        let evidence: Vec<String> = serde_json::from_str(&field(4)?).map_err(|_| DENIED)?;
        let explicit = field(1)? == EXPLICIT;
        let state = field(2)?;
        Ok(Some(Note {
            confirmed: explicit || self.confirmed(&self.note_id(), version, &state, &evidence)?,
            text,
            explicit,
            state,
            version,
            evidence,
        }))
    }
    fn write_note(&self, n: &Note) -> Result<()> {
        if !safe_line(&n.text) {
            return Err(INVALID);
        }
        self.revoke_prompt(Target::Preference)?;
        let id = self.note_id();
        let hash = digest(&n.text);
        let origin = if n.explicit { EXPLICIT } else { INFERRED };
        let event = self.record_event(
            "memory.instruction",
            None,
            json!({"id":id,"version":n.version+1,
            "origin":origin,"state":n.state,"hash":hash,"evidence":n.evidence}),
        )?;
        let previous = (n.version > 0).then_some(n.version);
        if previous.is_some()&&self.db.execute(
            "UPDATE memories SET is_head=0 WHERE owner_id=? AND space_id=? AND scope_id=? AND memory_id=? AND revision=? AND is_head=1",
            params![self.owner,self.space,self.sid,id,n.version]).map_err(db_error)?!=1{return Err(REVISION)}
        let mut local = scope(self.owner, self.space, json!([]));
        local["session_id"] = json!(self.sid);
        self.db.execute(
          "INSERT INTO memories(owner_id,space_id,scope_id,memory_id,slot_key,value_json,value_hash,
             origin,source_event_id,profile_revision,is_head,state,evidence_json,search_tokens,privacy_mode,scope_json,
             revision,base_revision,operation_id,origin_device_id)
           VALUES(?,?,?,?,'instruction',?,?,?,?,?,1,?,?,?,'local_only',?,?,?,?,?)",
           params![self.owner,self.space,self.sid,id,json!(n.text).to_string(),hash,origin,event,
             self.revision()?+1,n.state,json!(n.evidence).to_string(),n.text,local.to_string(),
             n.version+1,previous,event,digest(&(self.owner,"device"))]).map_err(db_error)?;
        Ok(())
    }
    pub(super) fn set_note(&self, text: &str) -> Result<()> {
        self.write_note(&Note {
            confirmed: true,
            text: text.to_owned(),
            version: self.note()?.map_or(0, |n| n.version),
            explicit: true,
            state: "current".into(),
            evidence: vec![],
        })
    }
    pub(super) fn toggle_note(&self, samples: &[Sample], undo: bool) -> Result<()> {
        let mut n = self.note()?.ok_or(DENIED)?;
        if undo && !n.active() {
            return Err(REVISION);
        }
        if !undo && !n.restorable(samples) {
            return Err(DENIED);
        }
        n.state = if undo { "suppressed" } else { "current" }.into();
        self.write_note(&n)?;
        if !undo && !n.explicit {
            self.confirm_reference(&self.note_id(), n.version + 1, &n.evidence)?;
        }
        Ok(())
    }
    pub(super) fn correct(&self, samples: &[Sample], task: &str, text: &str) -> Result<()> {
        let sample = samples
            .iter()
            .find(|s| s.accepted && s.id == task)
            .ok_or(DENIED)?;
        if !text.is_empty() && (!safe_line(text) || normalize(text).is_none()) {
            return Err(INVALID);
        }
        self.record_event(
            "memory.correction",
            Some(task),
            json!({"text":text,"review":sample.source,
          "root":sample.root,"revision":self.revision()?}),
        )?;
        Ok(())
    }
    pub(super) fn refresh_instruction(&self, samples: &[Sample]) -> Result<()> {
        let current = self.note()?;
        if current.as_ref().is_some_and(|n| {
            n.explicit
                || n.state == "suppressed"
                || n.active() && n.confirmed && n.supported(samples)
        }) {
            return Ok(());
        }
        let mut support = BTreeMap::<&str, Vec<String>>::new();
        for sample in samples.iter().filter(|s| s.accepted) {
            if let Some(text) = &sample.instruction {
                support.entry(text).or_default().push(sample.source.clone());
            }
        }
        let mut ranked = support
            .into_iter()
            .filter(|(_, v)| v.len() >= 2)
            .collect::<Vec<_>>();
        ranked.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
        if let Some((text, proof)) = ranked
            .first()
            .filter(|(_, p)| ranked.get(1).is_none_or(|(_, q)| p.len() > q.len()))
        {
            if current
                .as_ref()
                .is_some_and(|n| n.active() && n.text == *text && n.evidence == *proof)
            {
                return Ok(());
            }
            return self.write_note(&Note {
                confirmed: false,
                text: (*text).to_owned(),
                version: current.map_or(0, |n| n.version),
                explicit: false,
                state: "current".into(),
                evidence: proof.clone(),
            });
        }
        if let Some(mut n) = current.filter(Note::active) {
            n.state = "revoked".into();
            self.write_note(&n)?;
        }
        Ok(())
    }
}
