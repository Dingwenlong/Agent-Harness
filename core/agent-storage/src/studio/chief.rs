mod probes;
mod windows;
use super::*;
use agent_proto::{
    Assessment, Disposition, Outcome, ReviewLoop, ReviewedRound, SourceRef, Stage, TaskState,
    Verdict,
};

pub(super) fn install(c: &Connection) -> Result<()> {
    let version = c
        .query_row(
            "SELECT v FROM preferences WHERE k='chief_schema'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .optional()
        .map_err(db)?;
    match version {
        None => c
            .execute_batch(include_str!("../../migrations/studio-chief-001.sql"))
            .map_err(db)?,
        Some(1) => (),
        Some(2) => return Ok(()),
        _ => return Err(Error::Invalid),
    }
    c.execute_batch(include_str!("../../migrations/studio-chief-002.sql"))
        .map_err(db)
}

const RUN_PROJECTION: &str = "SELECT json_object('task',json_remove(task,'$.targets'),
        'targets',json(coalesce(json_extract(task,'$.targets'),'[]')),
        'state',state,'progress',json(summary),'job',job,
        'coding',json(CASE coding WHEN 1 THEN 'true' ELSE 'false' END),'mode_task',mode_task,
        'placed',placed,'created',created) FROM chief_runs";

pub(super) fn runs(c: &Connection) -> Result<Vec<Value>> {
    list(c, &format!("{RUN_PROJECTION} ORDER BY created DESC"))
}

impl Studio {
    /// One indexed row, never the selected documents or the workspace history.
    pub fn chief_delta(&self, key: &str, known: Option<&str>) -> Result<Value> {
        if key.is_empty() || key.len() > 128 || known.is_some_and(|s| s.len() > 64) {
            return Err(Error::Invalid);
        }
        let row: String = self
            .0
            .query_row(&format!("{RUN_PROJECTION} WHERE operation=?"), [key], |r| {
                r.get(0)
            })
            .optional()
            .map_err(db)?
            .ok_or(Error::Stale)?;
        let revision = sha256(row.as_bytes());
        let run = if known == Some(revision.as_str()) {
            Value::Null
        } else {
            serde_json::from_str(&row).map_err(db)?
        };
        let mut delta = json!({"revision":revision,"run":run});
        // A delivery invalidates just its job, artifact and (for placed writing) one board.
        for (link, name, sql) in [
            ("job", "job", JOBS_SQL),
            ("mode_task", "mode", modes::MODES_SQL),
        ] {
            if let Some(id) = run[link].as_i64() {
                let job = projected(&self.0, sql, id)?;
                let output = job["output"].as_i64().ok_or(Error::Stale)?;
                delta["asset"] = projected(&self.0, ASSETS_SQL, output)?;
                delta[name] = job;
            }
        }
        if run["placed"] == 1 {
            let board = run["task"]["board"].as_i64().ok_or(Error::Stale)?;
            delta["board"] = projected(&self.0, BOARDS_SQL, board)?;
        }
        Ok(delta)
    }
}

#[derive(Copy, Clone)]
enum RunKind<'a> {
    Writing,
    Line,
    Project(&'a [EditRange]),
}

impl RunKind<'_> {
    fn coding(self) -> bool {
        !matches!(self, Self::Writing)
    }

    fn fingerprint(self, t: &ChiefTask) -> String {
        // Preserve the original digests for writing and single-line retries.
        match self {
            Self::Writing => digest(t),
            Self::Line => digest(&("code_start_v1", t)),
            Self::Project(targets) => digest(&("project_start_v1", t, targets)),
        }
    }

    fn stored_task(self, t: &ChiefTask) -> String {
        // This private JSON extension needs no DDL change. Existing task rows
        // and the renderer's typed ChiefTask stay unchanged.
        let mut data = json!(t);
        if let Self::Project(targets) = self {
            data["targets"] = json!(targets);
        }
        data.to_string()
    }
}

// The board revision is checked on entry. Later layout edits do not invalidate
// pinned assets or get overwritten by delivery. Active rules are checked again.
fn frozen(
    t: &ChiefTask,
    tx: &Connection,
    kind: RunKind<'_>,
) -> Result<(FrozenTask, Vec<Citation>)> {
    if t.key.len() < 8
        || t.key.len() > 80
        || !t
            .key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        || t.goal.trim().is_empty()
        || t.goal.chars().count() > 500
        || t.goal.contains('\0')
        || t.required.len() > 3
        || t.required.iter().any(|s| {
            s.trim() != s
                || s.is_empty()
                || s.chars().count() > 36
                || s.chars().any(char::is_control)
        })
        || t.required.iter().collect::<HashSet<_>>().len() != t.required.len()
        || (!kind.coding() && t.limit() == 0)
        || (kind.coding() && t.max_chars.is_some())
        || (matches!(kind, RunKind::Line) && t.inputs.len() != 1)
        || (matches!(kind, RunKind::Project(_)) && !(1..=4).contains(&t.inputs.len()))
        || (!matches!(kind, RunKind::Project(_)) && !t.cases.is_empty())
        || t.retries > 2
        || t.inputs.len() > 8
        || t.inputs.iter().collect::<HashSet<_>>().len() != t.inputs.len()
        || t.atoms.len() > 8
    {
        return Err(Error::Invalid);
    }
    let mut code = None;
    let mut project = match kind {
        RunKind::Project(targets) => Some(CodeProject {
            files: Vec::new(),
            targets: targets.to_vec(),
        }),
        _ => None,
    };
    let mut inputs = vec![];
    let space = format!("board-{}", t.board);
    let reference = |resource_ref: String, revision: u64| SourceRef {
        space_id: space.clone(),
        resource_ref,
        revision,
        policy_revision: 1,
    };
    let mut sources = vec![reference(format!("goal:{}", kind.fingerprint(t)), 1)];
    for &id in &t.inputs {
        let item = modes::material(tx, id, kind.coding().then_some(false))?;
        let body = item.text.as_deref().ok_or(Error::Invalid)?;
        if sha256(body.as_bytes()) != item.hash {
            return Err(Error::Stale);
        }
        sources.push(reference(
            format!("asset:{id}:{}", item.hash),
            item.version as u64,
        ));
        if let Some(project) = &mut project {
            project.files.push(item);
            continue;
        }
        inputs.push(json!({"name":item.name,"version":item.version,"text":body}));
        if matches!(kind, RunKind::Line) {
            if !valid_code_source(&item) {
                return Err(Error::Invalid);
            }
            code = Some(item);
        }
    }
    if let Some(project) = &project {
        project.validate()?;
        probes::validate(&project.files, &t.cases)?;
    }
    let mut rules = vec![];
    let refs = knowledge::resolve(tx, t.board, &t.atoms)?;
    for a in &refs {
        sources.push(reference(
            format!("atom:{}:{}", a.id, digest(&a.body)),
            a.version as u64,
        ));
        rules.push(json!({"name":a.name,"version":a.version,"text":a.body}));
    }
    let context = if let Some(project) = &project {
        windows::context(project, &t.goal, rules)?
    } else {
        json!({"资料":inputs,"知识":rules}).to_string()
    };
    if context.len() > windows::BUDGET {
        return Err(Error::Budget);
    }
    Ok((
        FrozenTask {
            task: t.clone(),
            context,
            sources,
            code,
            project,
        },
        refs,
    ))
}

/// An accepted opinion without matching local evidence is insufficient for
/// publishing either artifact. The review ledger is private to the worker.
fn approved<'a>(input: &FrozenTask, job: &'a ReviewLoop) -> Result<&'a ReviewedRound> {
    let t = &input.task;
    let spec = &job.spec;
    let last = job.history.last().ok_or(Error::Denied)?;
    let sub = &last.submission;
    let review = &last.review;
    let evidence = digest(&(&spec.key, spec.acceptance_revision, job.round, &sub.report));
    let probe_checks = if t.cases.is_empty() {
        0
    } else {
        if input.project.is_none() || !probes::matches_report(t, &spec.criteria, &sub.report) {
            return Err(Error::Denied);
        }
        1 + t.cases.len()
    };
    if spec.key.task_id != t.key
        || spec.key.owner_id != "personal"
        || spec.key.space_id != format!("board-{}", t.board)
        || spec.scope.owner_id != spec.key.owner_id
        || spec.scope.source_spaces != [spec.key.space_id.clone()]
        || spec.scope.privacy_mode != agent_proto::PrivacyMode::LocalOnly
        || spec.scope.source_refs != input.sources
        || spec.goal != t.goal
        || job.outcome != Outcome::Accepted
        || job.state != TaskState::Completed
        || job.stage != Stage::Stopped
        || job.round != sub.round
        || job.round != review.round
        || review.disposition != Disposition::Approve
        || review.scope != spec.scope
        || review.task_key != spec.key
        || review.acceptance_revision != spec.acceptance_revision
        || review.evidence_digest != evidence
        || sub.evidence_digest != evidence
        || review.candidate_digest != sub.report.candidate_digest
        || review.candidate_digest != digest(&sub.candidate)
        || sub.candidate.artifact != job.artifact
        || job.artifact.trim().is_empty()
        || !sub.report.complete
        || sub.report.failures != 0
        || sub.report.errors != 0
        || sub.checks.len() != 2 + t.required.len() + probe_checks
        || !spec
            .criteria
            .iter()
            .map(|c| &c.criterion_id)
            .eq(sub.checks.iter().map(|v| &v.criterion_id))
        || review.items.len() != sub.checks.len()
        || sub.checks.iter().zip(&review.items).any(|(check, item)| {
            check.verdict != Verdict::Pass
                || item.assessment != Assessment::Satisfied
                || check.criterion_id != item.criterion_id
                || !check.evidence_ids.contains(&evidence)
                || !item.evidence_ids.contains(&evidence)
        })
    {
        return Err(Error::Denied);
    }
    Ok(last)
}

fn code_inputs(input: &FrozenTask) -> Result<&[Material]> {
    match (&input.code, &input.project) {
        (Some(file), None) => Ok(std::slice::from_ref(file)),
        (None, Some(project)) => Ok(&project.files),
        _ => Err(Error::Denied),
    }
}

impl Studio {
    pub fn recover_chief(&mut self) -> Result<()> {
        self.0
            .execute(
                "UPDATE chief_runs SET state='interrupted' WHERE state IN ('running','stopping')",
                [],
            )
            .map_err(db)?;
        Ok(())
    }
    pub fn start_chief(&mut self, t: ChiefTask) -> Result<Option<FrozenTask>> {
        self.start_scoped(t, RunKind::Writing)
    }
    pub fn start_code(&mut self, t: ChiefTask) -> Result<Option<FrozenTask>> {
        self.start_scoped(t, RunKind::Line)
    }
    pub fn start_project(
        &mut self,
        t: ChiefTask,
        targets: Vec<EditRange>,
    ) -> Result<Option<FrozenTask>> {
        if targets.is_empty() || targets.len() > t.inputs.len() {
            return Err(Error::Invalid);
        }
        self.start_scoped(t, RunKind::Project(&targets))
    }
    fn start_scoped(&mut self, t: ChiefTask, kind: RunKind<'_>) -> Result<Option<FrozenTask>> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db)?;
        let fp = kind.fingerprint(&t);
        let prior: Option<String> = tx
            .query_row(
                "SELECT fingerprint FROM chief_runs WHERE operation=?",
                [&t.key],
                |r| r.get(0),
            )
            .optional()
            .map_err(db)?;
        if let Some(p) = prior {
            return if p == fp { Ok(None) } else { Err(Error::Stale) };
        }
        modes::guard_legacy(&tx, &t.key, &t.inputs)?;
        if tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM jobs WHERE operation=?)",
                [&t.key],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db)?
        {
            return Err(Error::Stale);
        }
        let scene = get_scene(&tx, t.board, t.revision)?;
        if t.inputs
            .iter()
            .any(|id| !scene.nodes.iter().any(|node| node.id == *id))
        {
            return Err(Error::Denied);
        }
        let (input, _) = frozen(&t, &tx, kind)?;
        tx.execute("INSERT INTO chief_runs(operation,fingerprint,board,task,state,summary,coding) VALUES(?,?,?,?,'running','{}',?)",
            params![t.key,fp,t.board,kind.stored_task(&t),kind.coding()]).map_err(db)?;
        tx.commit().map_err(db)?;
        Ok(Some(input))
    }
    pub fn cancel_chief(&mut self, key: &str) -> Result<()> {
        if self
            .0
            .execute(
                "UPDATE chief_runs SET state='stopping' WHERE operation=? AND state='running'",
                [key],
            )
            .map_err(db)?
            != 1
        {
            return Err(Error::Stale);
        }
        Ok(())
    }
    pub fn chief_progress(&mut self, key: &str, progress: &Value) -> Result<()> {
        if self
            .0
            .execute(
                "UPDATE chief_runs SET summary=? WHERE operation=? AND state='running'",
                params![progress.to_string(), key],
            )
            .map_err(db)?
            != 1
        {
            return Err(Error::Stale);
        }
        Ok(())
    }
    pub fn close_chief(&mut self, key: &str, state: &str, reason: &str) -> Result<()> {
        if !matches!(state, "cancelled" | "failed" | "rejected") {
            return Err(Error::Invalid);
        }
        self.0.execute("UPDATE chief_runs SET state=CASE WHEN state='stopping' THEN 'cancelled' ELSE ? END,
            summary=json_set(summary,'$.reason',?) WHERE operation=? AND state IN ('running','stopping')",
            params![state,reason,key]).map_err(db)?;
        Ok(())
    }

    pub fn deliver_code(
        &mut self,
        input: &FrozenTask,
        job: &ReviewLoop,
        make_patch: fn(&str, &Material, &Material) -> Result<ModeOutput>,
    ) -> Result<()> {
        if input.project.is_some() || input.code.is_none() {
            return Err(Error::Denied);
        }
        self.deliver_patch(input, job, RunKind::Line, |current, title| {
            let base = current.code.as_ref().ok_or(Error::Denied)?;
            let line = changed_line(base.text.as_deref().ok_or(Error::Denied)?, &job.artifact)
                .ok_or(Error::Denied)?;
            if input.task.required.iter().any(|term| !line.contains(term)) {
                return Err(Error::Denied);
            }
            let candidate = Material {
                id: 0,
                name: base.name.clone(),
                version: base.version,
                mime: base.mime.clone(),
                bytes: job.artifact.len() as i64,
                hash: sha256(job.artifact.as_bytes()),
                text: Some(job.artifact.clone()),
                raster_base64: None,
            };
            let mut patch = make_patch(title, base, &candidate)?;
            if patch.added != 1 || patch.removed != 1 {
                return Err(Error::Invalid);
            }
            // The generated candidate does not count as a user input.
            patch.covered = 1;
            patch.total = 1;
            Ok(patch)
        })
    }

    pub fn deliver_project(
        &mut self,
        input: &FrozenTask,
        job: &ReviewLoop,
        make_patch: fn(&CodeProject, &str, &[String], &str) -> Result<ModeOutput>,
    ) -> Result<()> {
        let project = input.project.as_ref().ok_or(Error::Denied)?;
        if input.code.is_some() {
            return Err(Error::Denied);
        }
        self.deliver_patch(
            input,
            job,
            RunKind::Project(&project.targets),
            |current, title| {
                // Rebuild the complete patch from reloaded snapshots. The trusted
                // kernel verifies every edit boundary and every required term.
                let pinned = current.project.as_ref().ok_or(Error::Denied)?;
                make_patch(pinned, &job.artifact, &input.task.required, title)
            },
        )
    }

    /// Commit one complete diff, its input manifest and the pending human
    /// decision in the same transaction that claims the still-running task.
    fn deliver_patch(
        &mut self,
        input: &FrozenTask,
        job: &ReviewLoop,
        kind: RunKind<'_>,
        render: impl FnOnce(&FrozenTask, &str) -> Result<ModeOutput>,
    ) -> Result<()> {
        let t = &input.task;
        let last = approved(input, job)?;
        let report = &last.submission.report;
        let profile = match kind {
            RunKind::Line => CODE_PROFILE,
            RunKind::Project(_) if !t.cases.is_empty() => PROBE_PROFILE,
            RunKind::Project(_) => PROJECT_PROFILE,
            RunKind::Writing => return Err(Error::Denied),
        };
        let baseline = if t.cases.is_empty() {
            0
        } else {
            1 + t.cases.len()
        };
        if report.environment != profile
            || report.executed != (last.submission.checks.len() + baseline) as u64
        {
            return Err(Error::Denied);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db)?;
        let fp = kind.fingerprint(t);
        let live: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM chief_runs
                 WHERE operation=? AND fingerprint=? AND task=? AND coding=1 AND state='running')",
                params![t.key, fp, kind.stored_task(t)],
                |r| r.get(0),
            )
            .map_err(db)?;
        if !live {
            return Err(Error::Stale);
        }
        let (current, refs) = frozen(t, &tx, kind)?;
        let files = code_inputs(&current)?;
        let pinned = code_inputs(input)?;
        if current.sources != input.sources
            || current.context != input.context
            || files.len() != pinned.len()
            || files.iter().zip(pinned).any(|(a, b)| {
                a.id != b.id
                    || a.version != b.version
                    || a.name != b.name
                    || a.hash != b.hash
                    || a.text != b.text
                    || a.mime != b.mime
                    || a.bytes != b.bytes
            })
        {
            return Err(Error::Stale);
        }
        let patch = render(&current, &format!("代码补丁-{}", &t.key[..8]))?;
        let mut proof = json!({"candidate_sha256":sha256(job.artifact.as_bytes()),
            "report_id":last.review.report_id, "evidence_digest":last.review.evidence_digest,
            "round":job.round,"environment":report.environment});
        if let RunKind::Project(targets) = kind {
            proof["targets"] = json!(targets);
        }
        if !t.cases.is_empty() {
            proof["cases"] = json!(t.cases);
            proof["observed"] = json!(report.observed);
            proof["candidate_digest"] = json!(report.candidate_digest);
        }
        let id = modes::insert_code(&tx, t, files, &refs, patch, proof, &fp)?;
        let updated = tx
            .execute(
                "UPDATE chief_runs SET state='delivered',mode_task=?
                 WHERE operation=? AND coding=1 AND state='running'",
                params![id, t.key],
            )
            .map_err(db)?;
        if updated != 1 {
            return Err(Error::Stale);
        }
        tx.commit().map_err(db)
    }

    /// No inference in this transaction. Commit exactly once and never replace a newer layout.
    pub fn deliver_chief(&mut self, input: &FrozenTask, job: &ReviewLoop) -> Result<()> {
        let t = &input.task;
        approved(input, job)?;
        if input.code.is_some()
            || input.project.is_some()
            || job.artifact.chars().count() > t.limit()
            || t.required.iter().any(|term| !job.artifact.contains(term))
        {
            return Err(Error::Denied);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db)?;
        let valid:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chief_runs WHERE operation=? AND fingerprint=? AND coding=0 AND state='running')",
            params![t.key,digest(t)],|r|r.get(0)).map_err(db)?;
        if !valid {
            return Err(Error::Stale);
        }
        let refs = knowledge::resolve(&tx, t.board, &t.atoms)?;
        let mut text = job.artifact.clone();
        if !refs.is_empty() {
            text.push_str("\n\n---\n\n## 知识依据\n");
            for r in refs {
                text.push_str(&format!(
                    "\n- {} · v{} · K{}（{} v{}）",
                    r.name, r.version, r.id, r.source, r.source_version
                ))
            }
        }
        let title: String = t
            .goal
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(52)
            .collect();
        let output = put(
            &tx,
            Product {
                name: format!("管家文稿-{}.md", &t.key[..8]),
                mime: "text/markdown".into(),
                bytes: text.into_bytes(),
            },
            "output",
            None,
        )?;
        let mut placed = false;
        if let Ok(mut scene) = get_scene(&tx, t.board, t.revision) {
            let x = scene.nodes.iter().map(|n| n.x).fold(0., f64::max) + 355.;
            if x <= 1e6 && scene.nodes.len() < 250 {
                scene.nodes.push(Node {
                    id: output,
                    x,
                    y: 0.,
                    group: None,
                });
                scene.x = 185. - x;
                scene.y = 150.;
                scene.zoom = 1.;
                save(&tx, t.board, t.revision, &scene)?;
                placed = true;
            }
        }
        tx.execute("INSERT INTO jobs(operation,fingerprint,board,board_revision,kind,title,inputs,output,state)
            VALUES(?,?,?,?,'brief',?,?,?,'pending')",params![format!("chief:{}",t.key),digest(t),t.board,t.revision,title,json!(t.inputs).to_string(),output]).map_err(db)?;
        let jid = tx.last_insert_rowid();
        for (ordinal, atom) in t.atoms.iter().enumerate() {
            tx.execute(
                "INSERT INTO job_knowledge(job,atom,ordinal) VALUES(?,?,?)",
                params![jid, atom, ordinal],
            )
            .map_err(db)?;
        }
        tx.execute(
            "UPDATE chief_runs SET state='delivered',job=?,placed=? WHERE operation=?",
            params![jid, placed, t.key],
        )
        .map_err(db)?;
        tx.commit().map_err(db)
    }
}
