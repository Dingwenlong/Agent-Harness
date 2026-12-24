//! Background writing and code tasks. The renderer can request work, but cannot supply a route,
//! substitute evidence, consume a ticket, or submit a successful result.
mod coding;
mod inference;
mod knowledge;
mod planning;
mod process_guard;
mod project;
mod sandbox;
pub(crate) use sandbox::project_cases;
#[cfg(test)]
mod tests;
use agent_kernel::*;
use agent_proto::{
    workspace::{ChiefTask, EditRange, FrozenTask, PROBE_PROFILE, PROJECT_PROFILE},
    *,
};
use agent_storage::{studio::Studio, Store};
use inference::*;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

fn now() -> Millis {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn spec(f: &FrozenTask) -> (ReviewSpec, Authority, TaskBudget) {
    let owner = "personal".to_string();
    let key = TaskKey {
        owner_id: owner.clone(),
        space_id: format!("board-{}", f.task.board),
        task_id: f.task.key.clone(),
    };
    let scope = DataScope {
        owner_id: owner.clone(),
        source_spaces: vec![key.space_id.clone()],
        source_refs: f.sources.clone(),
        privacy_mode: PrivacyMode::LocalOnly,
        policy_revision: 1,
    };
    let mut auth = Authority {
        identity: ActiveIdentity {
            mode: WorkspaceMode::Personal,
            owner_id: owner.clone(),
            session_epoch: 1,
            config_revision: 1,
        },
        scope: scope.clone(),
        grants: vec![],
    };
    let mut stages = BTreeMap::new();
    for purpose in [
        Purpose::SpaceReasoning,
        Purpose::SubExecution,
        Purpose::TaskTesting,
        Purpose::TaskReview,
        Purpose::TaskRepair,
        Purpose::CriticalDecision,
    ] {
        let model = match purpose {
            Purpose::SpaceReasoning | Purpose::CriticalDecision | Purpose::TaskReview => HIGH,
            _ => LOW,
        };
        let route = RouteBinding {
            mode: WorkspaceMode::Personal,
            owner_id: owner.clone(),
            session_epoch: 1,
            config_revision: 1,
            backend: ModelBackend::LocalModel,
            endpoint_id: "local-adapter".into(),
            provider: Provider::Local,
            auth_method: AuthMethod::None,
            billing_source: BillingSource::LocalCompute,
        };
        auth.grants.push((
            InferenceGrant {
                owner_id: owner.clone(),
                source_spaces: scope.source_spaces.clone(),
                purpose,
                backend: route.backend,
                endpoint_id: route.endpoint_id.clone(),
                provider: route.provider,
                auth_method: route.auth_method,
                billing_source: route.billing_source,
                config_revision: 1,
            },
            model.into(),
        ));
        stages.insert(
            purpose,
            ModelTarget {
                model: model.into(),
                route,
                limit: Usage {
                    tokens: 16384,
                    cost_micros: 0,
                },
            },
        );
    }
    let mut criteria = if f.project.is_some() {
        project::criteria()
    } else if f.code.is_some() {
        coding::criteria()
    } else {
        vec![
            Check {
                criterion_id: "目标与依据".into(),
                required: true,
                rule: Rule::RequiredCases {
                    expected: BTreeMap::from([("body".into(), "nonempty".into())]),
                },
            },
            Check {
                criterion_id: format!("正文不超过 {} 字", f.task.limit()),
                required: true,
                rule: Rule::RequiredCases {
                    expected: BTreeMap::from([("length".into(), "within_limit".into())]),
                },
            },
        ]
    };
    for (i, term) in f.task.required.iter().enumerate() {
        criteria.push(Check {
            criterion_id: format!("必含「{term}」"),
            required: true,
            rule: Rule::RequiredCases {
                expected: BTreeMap::from([(format!("term{}", i + 1), "present".into())]),
            },
        })
    }
    criteria.extend(sandbox::criteria(&f.task.cases));
    let spec = ReviewSpec {
        key: key.clone(),
        root: key,
        goal: f.task.goal.clone(),
        scope,
        criteria,
        acceptance_revision: 1,
        policy: ModelSelectionPolicy {
            revision: 1,
            stages,
            escalated_repair: None,
        },
        max_rework_rounds: f.task.retries,
    };
    let attempts = 4 + 3 * f.task.retries + f.task.retries.saturating_sub(1);
    (
        spec,
        auth,
        TaskBudget {
            max_model_attempts: attempts,
            max_total_tokens: u64::from(attempts) * 16384,
            deadline_ms: now() + 900_000,
            cost_limits: BTreeMap::new(),
            attempts: BTreeMap::new(),
        },
    )
}

fn report(job: &ReviewLoop, attempts: usize) -> Value {
    let mut history = Vec::new();
    for h in &job.history {
        let mut items = Vec::new();
        let body = &h.submission.candidate.artifact;
        for (index, (r, c)) in h.review.items.iter().zip(&h.submission.checks).enumerate() {
            let valid = c.verdict == Verdict::Pass;
            let measured = if matches!(
                h.submission.report.environment.as_str(),
                PROJECT_PROFILE | PROBE_PROFILE
            ) {
                sandbox::measurement(&job.spec.criteria[index], &h.submission.report)
                    .unwrap_or_else(|| project::measurement(index, valid).into())
            } else if h.submission.report.environment == coding::ENV {
                coding::measurement(index, valid).into()
            } else {
                match index {
                    0 if valid => "正文非空".into(),
                    0 => "正文为空".into(),
                    1 => format!("实测 {} 字", body.chars().count()),
                    _ if valid => "已在正文中找到原词".into(),
                    _ => "正文缺少原词".into(),
                }
            };
            items.push(json!({
                "criterion":r.criterion_id, "passed":valid && r.assessment==Assessment::Satisfied,
                "measured":measured, "reason":r.reason, "validated":valid
            }));
        }
        let mut entry = json!({
            "round":h.review.round, "items":items,"tests":h.submission.candidate.tests,
            "chars":body.chars().count(), "failures":h.submission.report.failures,
            "executed":h.submission.report.executed, "disposition":h.review.disposition
        });
        if let Some(verification) = sandbox::summary(&job.spec.criteria, &h.submission.report) {
            entry["verification"] = verification;
        }
        history.push(entry);
    }
    json!({"stage":job.stage,"round":job.round,"plan":job.plan,"calls":attempts,"history":history,
        "high":HIGH,"low":LOW,"advice":job.guidance})
}

fn drive(
    studio: &mut Studio,
    path: &Path,
    input: &FrozenTask,
    model: LocalModel,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
) -> Result<()> {
    let (spec, auth, budget) = spec(input);
    let key = spec.key.clone();
    let mut store = Store::open(path.with_extension("review.sqlite3"), &key.owner_id)?;
    store.ensure_local_space(&key.space_id)?;
    start(&mut store, spec, Some(budget), &auth)?;
    let mut host = Local {
        auth,
        model,
        input,
        stop: stop.clone(),
    };
    let mut job = store.load(&key)?;
    loop {
        // An in-flight inference may finish. Do not start another step or deliver while editing.
        while paused.load(Ordering::Acquire) && !stop.load(Ordering::Acquire) {
            thread::park_timeout(Duration::from_millis(200));
        }
        if stop.load(Ordering::Acquire) {
            if job.stage != Stage::Stopped {
                let _ = cancel(&mut store, &key, job.revision);
            }
            return Err(Error::Denied);
        }
        let count = store.budget(&key)?.attempts.len();
        studio.chief_progress(&key.task_id, &report(&job, count))?;
        if job.state != TaskState::Running {
            break;
        }
        match step(&mut store, &key, &mut host) {
            Ok(next) => job = next,
            Err(e) => {
                if let Ok(j) = store.load(&key) {
                    let _ = studio.chief_progress(
                        &key.task_id,
                        &report(&j, store.budget(&key)?.attempts.len()),
                    );
                }
                return Err(e);
            }
        }
    }
    if job.outcome == Outcome::Accepted {
        if input.project.is_some() {
            studio.deliver_project(
                input,
                &job,
                agent_kernel::studio::modes::project::project_patch,
            )
        } else if input.code.is_some() {
            studio.deliver_code(input, &job, agent_kernel::studio::modes::patch)
        } else {
            studio.deliver_chief(input, &job)
        }
    } else {
        studio.close_chief(
            &key.task_id,
            "rejected",
            "未通过全部验收项，已达到返工上限。",
        )
    }
}

struct Worker {
    key: String,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    join: thread::JoinHandle<Result<()>>,
}
pub enum TaskKind {
    Writing,
    Line,
    Project(Vec<EditRange>),
}

pub struct Chief {
    path: PathBuf,
    model: Option<LocalModel>,
    worker: Option<Worker>,
    selector: Option<planning::Selector>,
    extraction: Option<knowledge::Extraction>,
}
impl Chief {
    pub fn new(path: &Path, _legacy_source: workspace::ModelSource) -> Result<Self> {
        Ok(Self {
            path: path.into(),
            model: None,
            worker: None,
            selector: None,
            extraction: None,
        })
    }
    pub fn model_select(&mut self, db: &mut Studio, source: workspace::ModelSource) -> Result<()> {
        // Older profiles may still name a bundled or imported model. Those
        // values grant no inference rights and never select a network model.
        if source != workspace::ModelSource::Off {
            return Err(Error::Denied);
        }
        db.set_model_source(source)
    }
    pub fn model_status(&self) -> Value {
        json!({"source":"off","bundled":false,"installed":false,"blocked":false})
    }
    pub fn available(&self) -> bool {
        self.model.is_some()
    }
    pub fn start(&mut self, studio: &mut Studio, t: ChiefTask, mode: TaskKind) -> Result<()> {
        let model = self.model.clone().ok_or(Error::Denied)?;
        self.reap(studio)?;
        if self.choosing()
            || self.extracting()
            || self.worker.as_ref().is_some_and(|w| w.key != t.key)
        {
            return Err(Error::Stale);
        }
        let frozen = match mode {
            TaskKind::Writing => studio.start_chief(t)?,
            TaskKind::Line => studio.start_code(t)?,
            TaskKind::Project(targets) => studio.start_project(t, targets)?,
        };
        let Some(input) = frozen else {
            return Ok(());
        };
        let key = input.task.key.clone();
        let path = self.path.clone();
        let flag = Arc::new(AtomicBool::new(false));
        let stop = flag.clone();
        let paused = Arc::new(AtomicBool::new(false));
        let hold = paused.clone();
        let join = thread::spawn(move || {
            let mut db = Studio::open(&path, vec![])?;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                drive(&mut db, &path, &input, model, stop.clone(), hold)
            }))
            .unwrap_or(Err(Error::Invalid));
            if let Err(err) = result {
                let (state, reason) = if stop.load(Ordering::Acquire) {
                    ("cancelled", "用户已停止任务。")
                } else {
                    (
                        "failed",
                        match err {
                            Error::Budget => "达到时间或上下文上限，请精简输入。",
                            Error::Denied | Error::Stale => {
                                "输入依据或任务状态已变化，请重新检查。"
                            }
                            Error::Storage(s) if s == "isolated-verification" => {
                                "隔离验证器不可用、超时或报告无效，已停止交付。请检查应用组件。"
                            }
                            Error::Storage(_) => {
                                "本地模型或任务库不可用，请检查程序文件与磁盘空间。"
                            }
                            _ => "模型输出不完整或审查格式无效。请缩短要求后重新发起。",
                        },
                    )
                };
                db.close_chief(&input.task.key, state, reason)?;
            }
            Ok::<(), Error>(())
        });
        self.worker = Some(Worker {
            key,
            stop: flag,
            paused,
            join,
        });
        Ok(())
    }
    pub fn reap(&mut self, db: &mut Studio) -> Result<()> {
        if self.worker.as_ref().is_some_and(|w| w.join.is_finished()) {
            if let Some(w) = self.worker.take() {
                if !matches!(w.join.join(), Ok(Ok(()))) {
                    db.close_chief(&w.key, "failed", "任务进程异常退出。")?;
                }
            }
        }
        Ok(())
    }
    pub fn hold(&self, key: &str, paused: bool) -> Result<()> {
        let w = self
            .worker
            .as_ref()
            .filter(|w| w.key == key && !w.join.is_finished() && !w.stop.load(Ordering::Acquire))
            .ok_or(Error::Stale)?;
        w.paused.store(paused, Ordering::Release);
        if !paused {
            w.join.thread().unpark();
        }
        Ok(())
    }
    pub fn cancel(&self, studio: &mut Studio, key: &str) -> Result<()> {
        let w = self
            .worker
            .as_ref()
            .filter(|w| w.key == key)
            .ok_or(Error::Stale)?;
        studio.cancel_chief(key)?;
        w.stop.store(true, Ordering::Release);
        Ok(())
    }
}
impl Drop for Chief {
    fn drop(&mut self) {
        if let Some(w) = self.worker.take() {
            w.stop.store(true, Ordering::Release);
            let _ = w.join.join();
        }
    }
}
