//! Deterministic adapters for exercising the real kernel without network access.
use agent_kernel::*;
use agent_proto::*;
use agent_storage::Store;
use std::collections::BTreeMap;

pub struct Fixture {
    pub auth: Authority,
    pub calls: Vec<Ticket>,
    pub repeat_bug: bool,
    pub approve_everything: bool,
    pub omit_item: bool,
    pub now: Millis,
}

pub fn fixture(retries: u32) -> (ReviewSpec, TaskBudget, Fixture) {
    let key = TaskKey {
        owner_id: "personal".into(),
        space_id: "code".into(),
        task_id: "compat".into(),
    };
    let identity = ActiveIdentity {
        mode: WorkspaceMode::Personal,
        owner_id: key.owner_id.clone(),
        session_epoch: 1,
        config_revision: 1,
    };
    let scope = DataScope {
        owner_id: key.owner_id.clone(),
        source_spaces: vec![key.space_id.clone()],
        source_refs: vec![SourceRef {
            space_id: key.space_id.clone(),
            resource_ref: "requirements".into(),
            revision: 1,
            policy_revision: 1,
        }],
        privacy_mode: PrivacyMode::LocalOnly,
        policy_revision: 1,
    };
    let mut auth = Authority {
        identity,
        scope: scope.clone(),
        grants: vec![],
    };
    let mut stages = BTreeMap::new();
    for purpose in [
        Purpose::SpaceReasoning,
        Purpose::CriticalDecision,
        Purpose::TaskReview,
        Purpose::SubExecution,
        Purpose::TaskTesting,
        Purpose::TaskRepair,
    ] {
        let model = if matches!(
            purpose,
            Purpose::SpaceReasoning | Purpose::CriticalDecision | Purpose::TaskReview
        ) {
            "fixture-high"
        } else {
            "fixture-economy"
        };
        let route = RouteBinding {
            mode: WorkspaceMode::Personal,
            owner_id: key.owner_id.clone(),
            session_epoch: 1,
            config_revision: 1,
            backend: ModelBackend::LocalModel,
            endpoint_id: model.into(),
            provider: Provider::Local,
            auth_method: AuthMethod::None,
            billing_source: BillingSource::LocalCompute,
        };
        auth.grants.push((
            InferenceGrant {
                owner_id: key.owner_id.clone(),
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
                    tokens: 1000,
                    cost_micros: 0,
                },
            },
        );
    }
    let cases = |id: &str, entries: &[(&str, &str)]| Check {
        criterion_id: id.into(),
        required: true,
        rule: Rule::RequiredCases {
            expected: entries
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        },
    };
    let criteria = vec![
        cases("AC-01", &[("new.empty", "reject")]),
        cases("AC-02", &[("legacy.empty", "allow")]),
        cases(
            "AC-03",
            &[("legacy.valid", "allow"), ("new.valid", "allow")],
        ),
        cases(
            "AC-04",
            &[("legacy.empty", "allow"), ("new.empty", "reject")],
        ),
        Check {
            criterion_id: "AC-05".into(),
            required: true,
            rule: Rule::TestsPassed,
        },
    ];
    let spec = ReviewSpec {
        root: key.clone(),
        key,
        goal: "Validate new requests while keeping the legacy parameter optional".into(),
        scope,
        acceptance_revision: 1,
        criteria,
        policy: ModelSelectionPolicy {
            revision: 1,
            stages,
            escalated_repair: None,
        },
        max_rework_rounds: retries,
    };
    let budget = TaskBudget {
        max_model_attempts: 50,
        max_total_tokens: 50000,
        deadline_ms: 60000,
        cost_limits: BTreeMap::new(),
        attempts: BTreeMap::new(),
    };
    (
        spec,
        budget,
        Fixture {
            auth,
            calls: vec![],
            repeat_bug: false,
            approve_everything: false,
            omit_item: false,
            now: 1,
        },
    )
}

impl Host for Fixture {
    fn authority(&self) -> Authority {
        self.auth.clone()
    }
    fn now_ms(&self) -> Millis {
        self.now
    }
    fn infer(&mut self, ticket: &Ticket, request: Request) -> Result<Response> {
        self.calls.push(ticket.clone());
        let output = match request.input {
            Input::Plan => Output::Plan("Separate the legacy and new validation rules".into()),
            Input::Execute { .. } => Output::Artifact("require_all".into()),
            Input::Test { .. } => Output::Tests(
                if ticket.round == 1 {
                    "new.empty legacy.valid new.valid"
                } else {
                    "new.empty legacy.valid new.valid legacy.empty"
                }
                .into(),
            ),
            Input::Repair { fixes, .. } => {
                if fixes.is_empty() {
                    return Err(Error::Invalid);
                }
                Output::Artifact(
                    if self.repeat_bug {
                        "require_all"
                    } else {
                        "require_new_only"
                    }
                    .into(),
                )
            }
            Input::Decide { .. } => {
                Output::Guidance("Split the shared validator by API version".into())
            }
            Input::Review { submission: s, .. } => {
                let mut items = vec![];
                for check in s.checks {
                    let mut item = ReviewItem {
                        criterion_id: check.criterion_id.clone(),
                        assessment: Assessment::Satisfied,
                        evidence_ids: check.evidence_ids,
                        reason: "matches the requirement".into(),
                        issues: vec![],
                    };
                    let legacy =
                        check.criterion_id == "AC-02" && s.candidate.artifact == "require_all";
                    if check.verdict == Verdict::WaitingHuman {
                        item.assessment = Assessment::HumanRequired;
                    } else if !self.approve_everything && (legacy || check.verdict == Verdict::Fail)
                    {
                        item.assessment = Assessment::ChangesNeeded;
                        item.reason = check.reason.clone();
                        item.issues.push(Issue {
                            severity: Severity::Blocking,
                            location_ref: check.criterion_id,
                            observed: check.reason,
                            expected: "preserve legacy compatibility".into(),
                            instruction: if legacy {
                                "Restore the optional legacy parameter"
                            } else {
                                "Add and rerun missing regression cases"
                            }
                            .into(),
                            verification: "Run both API versions with empty and valid parameters"
                                .into(),
                        });
                    }
                    items.push(item);
                }
                if self.omit_item {
                    items.pop();
                }
                Output::Review(items)
            }
        };
        Ok(Response {
            output,
            usage: Some(Usage {
                tokens: 100,
                cost_micros: 0,
            }),
        })
    }

    fn verify_tests(&mut self, candidate: &Candidate) -> Result<TestReport> {
        // Only the built-in fixture runs. No candidate string is executed as code.
        let strict_legacy = match candidate.artifact.as_str() {
            "require_all" => true,
            "require_new_only" => false,
            _ => return Err(Error::Invalid),
        };
        let mut observed = BTreeMap::new();
        let mut failures = 0;
        for case in candidate.tests.split_whitespace() {
            let (legacy, empty) = match case {
                "new.empty" => (false, true),
                "legacy.empty" => (true, true),
                "new.valid" => (false, false),
                "legacy.valid" => (true, false),
                _ => return Err(Error::Invalid),
            };
            let rejected = empty && (!legacy || strict_legacy);
            failures += u64::from(rejected != (empty && !legacy));
            if observed
                .insert(
                    case.into(),
                    if rejected { "reject" } else { "allow" }.into(),
                )
                .is_some()
            {
                return Err(Error::Invalid);
            }
        }
        Ok(TestReport {
            candidate_digest: digest(candidate),
            environment: "fixture-v1".into(),
            complete: true,
            executed: observed.len() as u64,
            failures,
            errors: 0,
            observed,
        })
    }
}

pub fn run(mut args: impl Iterator<Item = String>) -> Result<()> {
    if args.next().as_deref() != Some("review-demo") {
        println!("Usage: agent-daemon review-demo [--max-rework N] [--repeat-bug]");
        return Err(Error::Invalid);
    }
    let mut retries = 2;
    let mut repeat = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--max-rework" => {
                retries = args
                    .next()
                    .ok_or(Error::Invalid)?
                    .parse()
                    .map_err(|_| Error::Invalid)?
            }
            "--repeat-bug" => repeat = true,
            _ => return Err(Error::Invalid),
        }
    }
    let (spec, budget, mut host) = fixture(retries);
    host.repeat_bug = repeat;
    let key = spec.key.clone();
    let mut store = Store::memory(&key.owner_id)?;
    store.add_space(&key.space_id, spec.scope.privacy_mode, 1)?;
    start(&mut store, spec, Some(budget), &host.auth)?;
    let job = agent_kernel::run(&mut store, &key, &mut host)?;
    println!("Offline fixture | no API requests");
    for call in host.calls {
        println!(
            "round {}  {:<16} {:?}",
            call.round, call.model.model, call.purpose
        );
    }
    for h in &job.history {
        let sub = &h.submission;
        println!(
            "round {}  tests={}  failures={}  {:?}",
            sub.round, sub.report.executed, sub.report.failures, h.review.disposition
        );
        for (check, item) in sub.checks.iter().zip(&h.review.items) {
            println!(
                "  {} {:?} {:?} {}",
                check.criterion_id, check.verdict, item.assessment, check.reason
            );
        }
    }
    println!(
        "outcome={:?}  rework={}  attempts={}",
        job.outcome,
        job.round - 1,
        store.budget(&key)?.attempts.len()
    );
    Ok(())
}
