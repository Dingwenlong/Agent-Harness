//! Local user decisions about inferred references. Neither a vote nor an
//! accepted result is consent to apply an inference to future tasks.
use super::*;
use std::collections::BTreeMap;

impl MemoryPort<'_> {
    pub(super) fn suggestions_enabled(&self) -> Result<bool> {
        self.db.query_row("SELECT json_extract(payload_json,'$.enabled') FROM feedback_events
            WHERE owner_id=? AND space_id=? AND json_extract(payload_json,'$.sid')=?
            AND event_type='memory.suggestions' AND privacy_mode='local_only' ORDER BY rowid DESC LIMIT 1",
            self.key(), |r|r.get(0)).optional().map_err(db_error).map(|v|v.unwrap_or(true))
    }

    fn reference(&self, id: &str, version: i64, evidence: &[String]) -> Value {
        json!({"sid":self.sid,"id":id,"version":version,"proof":digest(&evidence)})
    }

    pub(super) fn confirmed(
        &self,
        id: &str,
        version: i64,
        state: &str,
        evidence: &[String],
    ) -> Result<bool> {
        // Undo and replacement append a single inactive revision. Only the
        // exact predecessor with the same proof can authorize a restore.
        // A current candidate must always have its own adoption receipt.
        let version = match state {
            "current" => version,
            "suppressed" | "revoked" if version > 1 => version - 1,
            _ => return Ok(false),
        };
        let body = self.reference(id, version, evidence);
        let key = digest(&(
            "memory.v1",
            self.key(),
            "memory.reference",
            Option::<&str>::None,
            &body,
        ));
        self.db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM feedback_events
            WHERE owner_id=? AND space_id=? AND event_id=? AND task_id IS NULL
            AND event_type='memory.reference' AND privacy_mode='local_only' AND payload_json=?)",
                params![self.owner, self.space, key, body.to_string()],
                |r| r.get(0),
            )
            .map_err(db_error)
    }

    pub(super) fn confirm_reference(
        &self,
        id: &str,
        version: i64,
        evidence: &[String],
    ) -> Result<()> {
        self.record_event(
            "memory.reference",
            None,
            self.reference(id, version, evidence),
        )?;
        Ok(())
    }

    pub(super) fn adopt_reference(&self, samples: &[Sample], id: &str) -> Result<()> {
        if !self.suggestions_enabled()? {
            return Err(DENIED);
        }
        if id == self.note_id() {
            let note = self.note()?.ok_or(DENIED)?;
            if !note.active() || note.confirmed || !note.supported(samples) {
                return Err(DENIED);
            }
            return self.confirm_reference(id, note.version, &note.evidence);
        }
        let entry = self
            .entries()?
            .into_iter()
            .find(|e| e.id == id)
            .ok_or(DENIED)?;
        if entry.confirmed
            || entry.state != "current"
            || entry.quality != "active"
            || !entry.supported(samples)
        {
            return Err(DENIED);
        }
        self.confirm_reference(id, entry.revision, &entry.evidence)
    }

    // The user names a task and the digest they saw, never a skill identity or
    // a version to penalize. The run's frozen route supplies both.
    pub(super) fn skill_feedback(
        &self,
        samples: &[Sample],
        task: &str,
        hash: &str,
        flag: bool,
        revision: i64,
    ) -> Result<()> {
        let s = samples
            .iter()
            .find(|s| s.id == task && s.accepted)
            .ok_or(DENIED)?;
        let skill = s
            .skill
            .as_ref()
            .filter(|v| v["digest"] == hash)
            .ok_or(DENIED)?;
        if s.flagged != flag {
            self.record_event(
                "memory.skill_feedback",
                Some(task),
                json!({
                    "review":s.source,"root":s.root,"slug":skill["slug"],"version":skill["version"],
                    "digest":hash,"flagged":flag,"revision":revision
                }),
            )?;
        }
        Ok(())
    }

    pub(super) fn suggestions(&self, samples: &[Sample], enabled: bool) -> Value {
        let mut flags = BTreeMap::<(&str, i64, &str), Vec<&Sample>>::new();
        let mut decisions = Vec::new();
        for s in samples.iter().filter(|s| s.accepted) {
            decisions.push(json!({"task":s.id,"review":s.source,"vote":s.positive,
                "skill":s.skill,"flagged":s.flagged,"corrected":s.corrected}));
            if enabled && s.flagged && s.skill_active {
                if let Some(v) = &s.skill {
                    if let (Some(slug), Some(version), Some(hash)) = (
                        v["slug"].as_str(),
                        v["version"].as_i64(),
                        v["digest"].as_str(),
                    ) {
                        flags.entry((slug, version, hash)).or_default().push(s);
                    }
                }
            }
        }
        let skills = flags
            .into_values()
            .filter(|group| group.len() >= 2)
            .map(|group| {
                let sources = group.iter().map(|s| &s.id).collect::<Vec<_>>();
                json!({"skill":group[0].skill,"tasks":sources})
            })
            .collect::<Vec<_>>();
        json!({"enabled":enabled,"decisions":decisions,"skills":skills})
    }
}
