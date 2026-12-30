//! Review receipts are authoritative. A UI request can identify a task but
//! cannot supply its result, its root, the learned preference or its verdict.
use super::*;

pub(super) struct Sample {
    pub id: String,
    pub root: String,
    pub source: String,
    pub value: Preference,
    pub accepted: bool,
    pub positive: Option<bool>,
    pub instruction: Option<String>,
    pub skill: Option<Value>,
    pub skill_active: bool,
    pub flagged: bool,
    pub corrected: bool,
}
impl Sample {
    pub fn supports(&self, value: Preference) -> bool {
        self.accepted && self.value == value && self.positive != Some(false)
    }
}

fn classify(action: &str, answer: &str) -> Option<Preference> {
    match action {
        "checklist" => Some(Preference::List),
        "report" => Some(Preference::Report),
        "review" | "patch" => Some(Preference::Code),
        "text" if answer.contains("```") => Some(Preference::Code),
        "text"
            if answer
                .lines()
                .filter(|line| line.trim_start().starts_with("- "))
                .count()
                >= 2 =>
        {
            Some(Preference::List)
        }
        "text" if answer.chars().count() <= 240 => Some(Preference::Concise),
        "text" => Some(Preference::Detailed),
        _ => None,
    }
}
impl MemoryPort<'_> {
    /// Mere disclosure is not evidence of use. Require the reviewed run's
    /// pinned choice, the matching output category and a positive human vote.
    pub fn verified_use(&self, s: &Sample, vote: &str) -> Result<()> {
        let id = self.memory_id(s.value);
        let changed=self.db.execute("UPDATE memories AS m SET last_used_at_ms=CAST(unixepoch('subsec')*1000 AS INTEGER),
           quality_revision=quality_revision+1,quality_state='active'
           WHERE owner_id=?1 AND space_id=?2 AND scope_id=?3 AND memory_id=?4 AND is_head=1
             AND state='current' AND quality_state<>'quarantined' AND origin='inferred_ref'
             AND coalesce(m.last_used_at_ms,m.created_at_ms)>CAST(unixepoch('subsec')*1000 AS INTEGER)-15552000000
             AND EXISTS(SELECT 1 FROM tasks t JOIN task_runs r USING(owner_id,space_id,session_id,task_id)
               JOIN execution_routes x USING(execution_id) JOIN json_each(x.route,'$.turn.preferences') p
               WHERE t.owner_id=?1 AND t.space_id=?2 AND t.session_id=?3 AND t.task_id=?5
                 AND t.state='completed' AND t.outcome='accepted' AND t.acceptance_revision=r.attempt
                 AND t.created_at_ms>=m.created_at_ms AND p.value=?6)",
            params![self.owner,self.space,self.sid,id,s.id,s.value.label()]).map_err(db_error)?;
        if changed == 1 {
            event(
                self.db,
                self.owner,
                self.space,
                Some(&s.id),
                &format!("memory.verified.{vote}"),
                json!({"id":id,"event":vote,"review":s.source,"rule":1}),
            )?;
        }
        Ok(())
    }

    // Read only the reviewed response, never a planning decision or a prior
    // CTPA transcript. Cloud submissions still have local-only evidence.
    pub fn cloud_review(&self, id: &str) -> Result<()> {
        let current = self
            .db
            .query_row(
                "SELECT t.outcome,t.evaluation_revision,t.result_ref,
                json_extract(t.budget_json,'$.team.root'),i.answer
           FROM tasks t JOIN personal_text p USING(owner_id,space_id,session_id,task_id)
           JOIN personal_inference i USING(owner_id,space_id,task_id)
           WHERE t.owner_id=? AND t.space_id=? AND t.session_id=? AND t.task_id=?
             AND t.state='completed' AND t.outcome IN ('accepted','rejected')
             AND json_extract(t.evaluation_json,'$.task_id')=t.task_id
             AND json_extract(t.evaluation_json,'$.outcome')=t.outcome
             AND json_type(t.budget_json,'$.decision_for') IS NULL
             AND instr(t.goal,'Centaurus · 复盘建议 v1'||char(10))<>1
             AND p.grant_revision=1 AND i.status='completed'",
                params![self.owner, self.space, self.sid, id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                },
            )
            .optional()
            .map_err(db_error)?;
        if let Some((outcome, revision, reference, root, answer)) = current {
            let root = root.as_deref().unwrap_or(id);
            let proof = digest(&json!([id, answer]));
            if proof != reference {
                return Err(DENIED);
            }
            let receipt = self.record_event(
                "memory.review",
                Some(id),
                json!({"outcome":outcome,
                "hash":proof,"evaluation_revision":revision,"root":root}),
            )?;
            let key = digest(&(self.key(), root, id, revision));
            self.db.execute("INSERT INTO evidence_candidates(owner_id,space_id,candidate_id,source_event_id,
                  target_ref,signal,independence_key,evidence_json,privacy_mode,scope_json)
               VALUES(?,?,?,?,?,'memory.review',?,?,'local_only',?)
               ON CONFLICT(owner_id,space_id,candidate_id) DO NOTHING",
               params![self.owner,self.space,key,receipt,proof,root,json!({"task":id,"revision":revision}).to_string(),
                       scope(self.owner,self.space,json!([])).to_string()]).map_err(db_error)?;
        }
        Ok(())
    }
    // The rolling context is bounded independently of total archive size.
    // Re-read eligibility on every turn. Cached IDs carry no authorization.
    pub fn samples(&self) -> Result<Vec<Sample>> {
        Ok(self.checked_samples()?.0)
    }

    // Unavailable negotiation or a missing snapshot must suppress use, but
    // cannot serve as durable evidence that a previously valid source was lost.
    pub(super) fn checked_samples(&self) -> Result<(Vec<Sample>, bool)> {
        let mut complete = true;
        let mut q=self.db.prepare("SELECT t.task_id,coalesce(json_extract(t.budget_json,'$.team.root'),t.root_task_id),
              f.event_id,t.outcome,json_extract(f.payload_json,'$.hash'),f.event_type,
              (SELECT json_extract(v.payload_json,'$.positive') FROM feedback_events v
               WHERE v.owner_id=t.owner_id AND v.space_id=t.space_id AND v.task_id=t.task_id
               AND v.event_type='memory.feedback' AND v.privacy_mode='local_only' AND json_extract(v.payload_json,'$.sid')=t.session_id
                AND json_extract(v.payload_json,'$.review')=f.event_id ORDER BY v.rowid DESC LIMIT 1),
              (SELECT json_extract(c.payload_json,'$.text') FROM feedback_events c
               WHERE c.owner_id=t.owner_id AND c.space_id=t.space_id AND c.task_id=t.task_id
                AND c.event_type='memory.correction' AND c.privacy_mode='local_only'
                AND json_extract(c.payload_json,'$.sid')=t.session_id AND json_extract(c.payload_json,'$.review')=f.event_id
                ORDER BY c.rowid DESC LIMIT 1),
              CASE WHEN json_type(t.budget_json,'$.team') IS NULL AND json_type(t.budget_json,'$.decision_for') IS NULL
                THEN substr(t.goal,1,2048) ELSE '' END,
              (SELECT x.payload_json FROM feedback_events x
               WHERE x.owner_id=t.owner_id AND x.space_id=t.space_id AND x.task_id=t.task_id
               AND x.event_type='memory.skill_feedback' AND x.privacy_mode='local_only'
               AND json_extract(x.payload_json,'$.sid')=t.session_id
               AND json_extract(x.payload_json,'$.review')=f.event_id ORDER BY x.rowid DESC LIMIT 1),
              json_type(t.budget_json,'$.team') IS NOT NULL
            FROM feedback_events f JOIN tasks t USING(owner_id,space_id,task_id)
            WHERE t.owner_id=? AND t.space_id=? AND t.session_id=? AND t.root_space_id=t.space_id
             AND t.state='completed' AND t.outcome IN ('accepted','rejected')
             AND t.evaluation_revision>0 AND json_extract(t.evaluation_json,'$.task_id')=t.task_id
             AND json_extract(t.evaluation_json,'$.outcome')=t.outcome
             AND json_extract(t.evaluation_json,'$.evaluation_revision')=t.evaluation_revision
             AND f.privacy_mode='local_only' AND json_extract(f.payload_json,'$.outcome')=t.outcome
             AND ((f.event_type='task.review' AND f.scope_json=t.scope_json
               AND json_extract(f.payload_json,'$.acceptance_revision')=t.acceptance_revision
               AND json_extract(f.payload_json,'$.evidence_digest')=json_extract(t.evaluation_json,'$.evidence_digest'))
             OR (f.event_type='memory.review' AND instr(t.goal,'Centaurus · 复盘建议 v1'||char(10))<>1
               AND json_extract(f.payload_json,'$.sid')=t.session_id
               AND json_extract(f.payload_json,'$.evaluation_revision')=t.evaluation_revision))
             AND NOT EXISTS(SELECT 1 FROM feedback_events x WHERE x.owner_id=f.owner_id AND x.space_id=f.space_id
               AND x.task_id=f.task_id AND x.event_type='task.review.retract'
               AND json_extract(x.payload_json,'$.retracts_event_id')=f.event_id)
             ORDER BY f.rowid DESC LIMIT (CASE (SELECT user_version FROM pragma_user_version)
                WHEN 11 THEN -1 ELSE 48 END)").map_err(db_error)?;
        let mut rows = q.query(self.key()).map_err(db_error)?;
        let mut roots = BTreeSet::new();
        // Revalidate each distinct archive once per read, never across turns.
        let mut verified = std::collections::BTreeMap::new();
        let mut samples = Vec::new();
        while let Some(r) = rows.next().map_err(db_error)? {
            let field = |i| r.get::<_, String>(i).map_err(db_error);
            let id = field(0)?;
            let root = field(1)?;
            let source = field(2)?;
            let accepted = field(3)? == "accepted";
            let hash = field(4)?;
            let mut skill = None;
            let mut skill_active = false;
            let value = if field(5)? == "task.review" {
                let Ok(row) = lifecycle::detail(self.db, self.owner, self.space, &id) else {
                    continue;
                };
                // The legacy sampler has no dependency graph for learned inputs.
                if !row["routing"]["turn"]["learning"].is_null()
                    || row["session"] != self.sid
                    || row["invalidated"] == true
                    || row["hash"] != hash
                {
                    continue;
                }
                if accepted
                    && row["artifacts"]
                        .as_array()
                        .is_some_and(|items| items.iter().any(|item| item["usable"] != true))
                {
                    continue;
                }
                if accepted && !row["routing"]["turn"]["skill"].is_null() {
                    let pinned = &row["routing"]["turn"]["skill"];
                    match verified.entry(digest(pinned)).or_insert_with(|| {
                        learn::verified_source(self.db, self.owner, self.space, self.sid, pinned)
                    }) {
                        Ok((info, active)) => {
                            skill = Some(info.clone());
                            skill_active = *active;
                        }
                        Err(e) if *e == gateway::NO_SNAPSHOT => {
                            complete = false;
                            continue;
                        }
                        Err(_) => continue,
                    }
                }
                classify(row["action"].as_str().unwrap_or(""), "")
            } else {
                if accepted
                    && r.get::<_, bool>(10).map_err(db_error)?
                    && !learn::reviewed_team(self.db, self.owner, self.space, self.sid, &id)
                {
                    continue;
                }
                let answer = self
                    .db
                    .query_row(
                        "SELECT i.answer FROM personal_inference i
                    JOIN personal_text p USING(owner_id,space_id,task_id)
                    JOIN messages m USING(owner_id,space_id,session_id,message_id)
                    WHERE i.owner_id=? AND i.space_id=? AND p.session_id=? AND i.task_id=?
                     AND p.grant_revision=1 AND m.deleted_at_ms IS NULL AND i.status='completed'",
                        params![self.owner, self.space, self.sid, id],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()
                    .map_err(db_error)?;
                let Some(answer) = answer else { continue };
                if digest(&json!([id, answer])) != hash {
                    continue;
                }
                classify("text", &answer)
            };
            let Some(value) = value else { continue };
            if roots.insert(root.clone()) {
                let correction: Option<String> = r.get(7).map_err(db_error)?;
                let corrected = correction.as_ref().is_some_and(|s| !s.is_empty());
                let flag: Option<String> = r.get(9).map_err(db_error)?;
                let flagged = if let (Some(v), Some(raw)) = (&skill, flag) {
                    let vote = record::parse(&raw)?;
                    vote["flagged"] == true
                        && vote["root"] == root
                        && vote["slug"] == v["slug"]
                        && vote["version"] == v["version"]
                        && vote["digest"] == v["digest"]
                } else {
                    false
                };
                let positive: Option<bool> = r.get(6).map_err(db_error)?;
                let instruction = if accepted {
                    match correction {
                        Some(text) => instruction::normalize(&text),
                        None if positive != Some(false) => instruction::from_goal(&field(8)?),
                        _ => None,
                    }
                } else {
                    None
                };
                samples.push(Sample {
                    skill,
                    skill_active,
                    flagged,
                    corrected,
                    id,
                    root,
                    source,
                    value,
                    accepted,
                    positive,
                    instruction,
                });
            }
        }
        Ok((samples, complete))
    }
    pub fn summarize(&self, samples: &[Sample], persist: bool) -> Result<String> {
        let recent = samples.iter().take(8).collect::<Vec<_>>();
        let accepted = recent.iter().filter(|s| s.accepted).count();
        let mut text = if recent.is_empty() {
            String::new()
        } else {
            let labels = recent
                .iter()
                .take(3)
                .map(|s| {
                    format!(
                        "{}（{}）",
                        s.value.label(),
                        if s.accepted { "已验收" } else { "已退回" }
                    )
                })
                .collect::<Vec<_>>()
                .join("、");
            format!(
                "最近 {} 项任务通过 {} 项，退回 {} 项。最近的结果为{labels}。",
                recent.len(),
                accepted,
                recent.len() - accepted
            )
        };
        // Dialectic mode examines complete pairs of independent roots. Only
        // exact human corrections count against a preference. A rejected task
        // alone says nothing about the reason for the rejection.
        if self.mode()? == "deep_dialectic" && recent.len() >= 2 {
            let slice = if bots::learning::installed(self.db)? {
                samples
            } else {
                &samples[recent.len() % 2..recent.len()]
            };
            let mut seen = BTreeSet::new();
            for topic in slice.iter().map(|s| s.value) {
                if !seen.insert(topic.label()) {
                    continue;
                }
                let pro = slice.iter().filter(|s| s.supports(topic)).count();
                let contra = slice
                    .iter()
                    .filter(|s| s.value == topic && s.positive == Some(false))
                    .count();
                let other = slice
                    .iter()
                    .filter(|s| {
                        s.value != topic && s.value.slot() == topic.slot() && s.supports(s.value)
                    })
                    .count();
                if pro + contra == 0 {
                    continue;
                }
                let assessment = if pro >= contra + 2 && pro > other {
                    "可作参考"
                } else {
                    "不足以确定偏好"
                };
                text.push_str(&format!("\n本机复核「{}」有 {pro} 项支持、{contra} 项明确反对、{other} 项采用其他形式，{assessment}。",topic.label()));
            }
        }
        if !persist {
            return Ok(text);
        }
        let refs = recent
            .iter()
            .map(|s| (&s.source, &s.root))
            .collect::<Vec<_>>();
        let body = json!({"text":text,"refs":refs});
        let hash = digest(&(self.key(), &body));
        let current=self.db.query_row("SELECT context_hash FROM session_summaries WHERE owner_id=? AND space_id=? AND session_id=?
           AND invalidated_at_ms IS NULL AND deleted_at_ms IS NULL ORDER BY rowid DESC LIMIT 1",self.key(),|r|r.get::<_,String>(0))
           .optional().map_err(db_error)?;
        if current.as_deref() != Some(&hash) {
            self.db.execute("UPDATE session_summaries SET invalidated_at_ms=CAST(unixepoch('subsec')*1000 AS INTEGER)
                WHERE owner_id=? AND space_id=? AND session_id=? AND invalidated_at_ms IS NULL",
                self.key()).map_err(db_error)?;
            if !recent.is_empty() {
                let seq:i64=self.db.query_row("SELECT count(*) FROM session_summaries WHERE owner_id=? AND space_id=? AND session_id=?",self.key(),|r|r.get(0)).map_err(db_error)?;
                let id = digest(&(self.key(), &hash, seq));
                self.db.execute("INSERT INTO session_summaries(owner_id,space_id,session_id,summary_id,body_json,
                        context_hash,privacy_mode,scope_json,operation_id,origin_device_id)
                    VALUES(?,?,?,?,?,?,'local_only',?,?,?)",
                    params![self.owner,self.space,self.sid,id,body.to_string(),hash,
                        scope(self.owner,self.space,json!(refs)).to_string(),id,digest(&(self.owner,"device"))]).map_err(db_error)?;
            }
        }
        Ok(text)
    }
}
