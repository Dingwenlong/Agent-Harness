//! Offline G0 ledger and v2.8 gate fixtures. The adapter does not open files, execute commands or
//! communicate externally. The model does not issue any of these facts.
use agent_kernel::project::{delivery::*, *};
use agent_proto::{
    project::*, project_plan::*, sha256, workspace::TaskMode, ActiveIdentity, DataScope, Error,
    PrivacyMode, Result, SourceRef, TaskKey, WorkspaceMode,
};
use agent_storage::project::Ledger;
use std::cell::Cell;
use std::rc::Rc;

fn h(s: &str) -> String {
    sha256(s.as_bytes())
}

struct World {
    auth: Authority,
    time: Rc<Cell<i64>>,
    revoked: Rc<Cell<bool>>,
}
impl Live for World {
    fn now_ms(&self) -> i64 {
        self.time.get()
    }
    fn authority(&self) -> Authority {
        let mut current = self.auth.clone();
        if self.revoked.get() {
            current.enabled = false
        }
        current
    }
}
fn world() -> World {
    let key = TaskKey {
        owner_id: "owner".into(),
        space_id: "code".into(),
        task_id: "verify".into(),
    };
    let source = SourceRef {
        space_id: "code".into(),
        resource_ref: "snapshot-v1".into(),
        revision: 1,
        policy_revision: 1,
    };
    let binding = ProjectBinding {
        task_key: key.clone(),
        root_task_key: key,
        session_id: "session".into(),
        active_identity: ActiveIdentity {
            mode: WorkspaceMode::Personal,
            owner_id: "owner".into(),
            session_epoch: 1,
            config_revision: 1,
        },
        actor_id: "actor".into(),
        task_revision: 1,
        acceptance_revision: 1,
        mode_binding_digest: h("mode"),
        scope: DataScope {
            owner_id: "owner".into(),
            source_spaces: vec!["code".into()],
            source_refs: vec![source.clone()],
            privacy_mode: PrivacyMode::LocalOnly,
            policy_revision: 1,
        },
        source_refs: vec![source],
        policy_revision: 1,
        grant_revision: 1,
        execution_epoch: 1,
        knowledge_snapshot_ref: None,
    };
    let profile = ExecutionProfile {
        profile_id: "synthetic".into(),
        revision: 1,
        plugin_install_ref: Install {
            install_id: "offline".into(),
            generation: 1,
            signer_digest: h("signer"),
            package_digest: h("package"),
        },
        engine_ref: "isolated".into(),
        engine_epoch: 1,
        device_binding_ref: "local".into(),
        vm_instance_ref: "fixture".into(),
        platform_manifest_digest: h("platform"),
        platform: "linux/amd64".into(),
        image_manifest_digest: h("manifest"),
        image_id: h("image"),
        launcher_digest: h("launcher"),
        toolchain_digest: h("ts"),
        dependency_digest: h("deps"),
        action_catalog_digest: h("catalog"),
        verifier_digest: h("test-verifier"),
        issuer_ref: "collector".into(),
        collector_generation: 42,
        isolation_digest: h("isolation"),
        limits: Limits {
            memory_bytes: 1 << 30,
            vcpus: 2,
            pids: 64,
            root_seconds: 1200,
        },
    };
    World {
        auth: Authority {
            binding,
            caller: Caller::Main,
            mode: TaskMode::Coding,
            connection: "window-a".into(),
            versions: Versions {
                execution: 1,
                task_modes: 1,
                snapshot: 1,
                docker: 1,
                evidence: 1,
            },
            trusted_install: true,
            enabled: true,
            persistent_approval: true,
            recovery: true,
            local_engine: true,
            offline: true,
            can_read: true,
            can_execute: true,
            profile,
            policy: Policy::Allow,
        },
        time: Rc::new(Cell::new(1000)),
        revoked: Rc::new(Cell::new(false)),
    }
}

fn proposal(w: &World) -> Preview {
    let file = |path: &str, raw: &str| TreeEntry {
        kind: "file".into(),
        executable: false,
        path: path.into(),
        byte_length: raw.len() as u64,
        raw_sha256: h(raw),
    };
    let a = file("src/a.ts", "x");
    let b = file("src/a.ts", "y");
    let t = file("test.ts", "test");
    let changes = ChangeSet {
        root_ref: "snapshot-v1".into(),
        capture_generation: 1,
        selection_digest: h("selection"),
        inventory_digest: h("listing"),
        members_digest: h("members"),
        exclusions: vec!["vcs".into()],
        gaps: vec![],
        replayed_tree_digest: tree_digest(&[b.clone(), t.clone()]).unwrap(),
        files: vec![
            FilePair {
                role: FileRole::Editable,
                original: a,
                candidate: b,
            },
            FilePair {
                role: FileRole::ProtectedTest,
                original: t.clone(),
                candidate: t,
            },
        ],
        transform_version: 1,
        ordered_edits: vec![h("edit")],
        read_set_digest: h("reads"),
        write_set_digest: h("writes"),
        patch_digest: h("patch"),
    };
    let case = |id: &str| Case {
        case_id: id.into(),
        input_digest: h(id),
        expected_baseline: h("old"),
        expected_candidate: h("new"),
        comparison_revision: 1,
        timeout_ms: 1000,
        disclose_to_repair: false,
    };
    let suite = Suite {
        suite_id: "suite".into(),
        revision: 1,
        owner_ref: "owner".into(),
        harness_digest: h("harness"),
        required_cases: vec![case("required")],
        optional_cases: vec![case("optional")],
        baseline_policy: "paired".into(),
        visibility: "private".into(),
        oracle_ref: "oracle".into(),
    };
    Preview {
        task: w.auth.binding.task_key.clone(),
        round: 1,
        changes,
        suite,
        budget_ref: "budget".into(),
        deadline_ms: 1_201_000,
        expires_at_ms: 1_201_000,
    }
}

fn start(w: &World) -> (Run, Ledger) {
    let mut db = Ledger::memory(&w.auth.context().unwrap(), 1_200_000).unwrap();
    let plan = preview(&w.auth, proposal(w), w.now_ms()).unwrap();
    let submit = plan.submit_request("op".into());
    let run = Run::submit(plan, &submit, &mut db, w).unwrap();
    (run, db)
}
fn approve(run: &mut Run, db: &mut Ledger, w: &World) {
    let view = run.inspect(db, w).unwrap();
    run.decide(db, w, view, Decision::Approve).unwrap()
}

#[derive(Default)]
struct Effects {
    discovered: usize,
    connected: usize,
    started: usize,
    writes: usize,
    installed: usize,
    commands: usize,
}
impl Effects {
    fn engine(&mut self) {
        self.discovered += 1;
        self.connected += 1;
    }
    fn file_commit(&mut self) {
        self.writes += 1;
    }
    fn install(&mut self) {
        self.installed += 1;
    }
    fn host(&mut self) {
        self.commands += 1;
    }
    fn counts(&self) -> [usize; 6] {
        [
            self.discovered,
            self.connected,
            self.started,
            self.writes,
            self.installed,
            self.commands,
        ]
    }
}
#[derive(Default)]
struct Port {
    behavior: Option<[[&'static str; 4]; 2]>,
    patch: Option<String>,
    builds: usize,
    cases: usize,
    counters: Effects,
    corrupt: bool,
    wrong_dependency: bool,
    wrong_issuer: bool,
    exhausted: bool,
    slow_case: bool,
    extra_artifact: bool,
    delay_prepare: Option<(Rc<Cell<i64>>, i64)>,
    bad_lease: bool,
    fail_cleanup: bool,
    regress: bool,
    lose_reply: bool,
    revoke_after_prepare: Option<Rc<Cell<bool>>>,
}

impl ProjectPort for Port {
    fn prepare(&mut self, permit: &Reservation<'_>) -> Result<Resource> {
        self.counters.engine();
        if let Some((clock, time)) = &self.delay_prepare {
            clock.set(*time);
        }
        if let Some(flag) = &self.revoke_after_prepare {
            flag.set(true)
        }
        Ok(Resource {
            engine_ref: "isolated".into(),
            engine_epoch: if self.bad_lease { 2 } else { 1 },
            identity: format!("resource-{}", permit.execution_id),
            effective_spec_digest: permit.expected_spec.into(),
        })
    }
    fn execute(&mut self, t: Ticket<'_>) -> Result<Observation> {
        self.counters.started += 1;
        if self.lose_reply {
            return Err(Error::NeedsReview);
        }
        let r = t.reservation;
        let action = r.action;
        let usage = ResourceUsage {
            elapsed_ms: if action.stage == "project.case" && self.slow_case {
                1001
            } else {
                1
            },
            cpu_ms: 1,
            peak_memory_bytes: if self.exhausted { (1 << 30) + 1 } else { 256 },
            io_bytes: 2,
        };
        let artifact = match action.stage {
            "dependency.prepare" => Some(h(if self.wrong_dependency {
                "different"
            } else {
                "deps"
            })),
            "project.build" => {
                self.builds += 1;
                Some(h("compiled"))
            }
            "project.diff" => Some(self.patch.clone().unwrap_or_else(|| h("patch"))),
            "project.case" if self.extra_artifact => Some(h("unexpected")),
            _ => None,
        };
        let case = if action.stage == "project.case" {
            let bad = self.regress && action.unit_id == "required";
            self.cases += 1;
            let value = if let Some(values) = self.behavior {
                let index = LEGACY_CASES
                    .iter()
                    .position(|&name| action.unit_id == name)
                    .unwrap();
                values[usize::from(action.side == Side::Candidate)][index]
            } else if action.side == Side::Baseline {
                "old"
            } else if bad {
                "regression"
            } else {
                "new"
            };
            let mut case = CaseReceiptV1 {
                execution_id: r.execution_id.into(),
                action_key: t.action_key.into(),
                dispatch_digest: t.dispatch_digest.into(),
                side: action.side,
                case_id: action.unit_id.clone(),
                attempt_no: 1,
                build_receipt_digest: t.prerequisites[1].clone(),
                executable_digest: h("compiled"),
                input_digest: t.input_digest.into(),
                comparison_revision: 1,
                observed_ref: Some("observation".into()),
                observed_digest: Some(h(value)),
                exit_kind: ExitKind::Success,
                started: true,
                finished: true,
                output_complete: true,
                resource_usage: usage.clone(),
                collector_ref: t.issuer.into(),
                receipt_digest: String::new(),
            };
            case.receipt_digest = case.compute_digest()?;
            Some(case)
        } else {
            None
        };
        let mut receipt = Receipt {
            action_key: t.action_key.into(),
            execution_id: r.execution_id.into(),
            request_hash: t.request_hash.into(),
            intent_digest: r.intent_digest.into(),
            dispatch_digest: t.dispatch_digest.into(),
            input_digest: t.input_digest.into(),
            effective_spec_digest: r.expected_spec.into(),
            actual_tree_digest: t.tree_digest.into(),
            artifact_digest: artifact.clone(),
            observations_ref: case.as_ref().map(|c| c.receipt_digest.clone()),
            exit_kind: ExitKind::Success,
            resource_usage: usage,
            started_at_ms: 1000,
            ended_at_ms: 1000,
            cleanup_state: if self.fail_cleanup {
                CleanupState::Pending
            } else {
                CleanupState::Complete
            },
            issuer_ref: t.issuer.into(),
            collector_generation: t.generation,
            sequence: t.sequence,
            receipt_digest: String::new(),
        };
        if self.wrong_issuer {
            receipt.issuer_ref = "other".into();
        }
        receipt.receipt_digest = receipt.compute_digest()?;
        let signed = receipt.receipt_digest.clone();
        if self.corrupt {
            receipt.input_digest = h("different");
            receipt.receipt_digest = receipt.compute_digest()?;
        }
        Ok(Observation {
            issuer: receipt.issuer_ref.clone(),
            receipt,
            generation: t.generation,
            sequence: t.sequence,
            authenticated_digest: signed,
            artifact_readback: artifact,
            case,
            started: true,
        })
    }
}

#[test]
fn e01_counted_positive_then_unavailable_profile_never_falls_back() {
    let w = world();
    let (mut run, mut db) = start(&w);
    let mut p = Port::default();
    approve(&mut run, &mut db, &w);
    run.advance(&mut db, &w, &mut p).unwrap();
    assert_eq!(p.counters.counts(), [0; 6]);
    run.prepare(&mut db, &w).unwrap();
    run.advance(&mut db, &w, &mut p).unwrap();
    p.counters.file_commit();
    p.counters.host();
    p.counters.install();
    assert_eq!(p.counters.counts(), [1; 6]);
    run.cancel(&mut db, &w).unwrap();

    p.counters = Effects::default();
    let (mut run, mut db) = start(&w);
    approve(&mut run, &mut db, &w);
    run.advance(&mut db, &w, &mut p).unwrap();
    run.prepare(&mut db, &w).unwrap();
    w.revoked.set(true);
    assert_eq!(
        negotiate(&w.authority(), &w.auth.binding.task_key),
        Err(Blocker::Unavailable)
    );
    assert!(run.advance(&mut db, &w, &mut p).is_err());
    assert_eq!(p.counters.counts(), [0; 6]);
}

#[test]
fn e02_explicit_versions_and_trusted_origin_are_all_required() {
    let w = world();
    let task = &w.auth.binding.task_key;
    assert_eq!(negotiate(&w.auth, task), Ok(PROTOCOL));
    for caller in [
        Caller::Renderer,
        Caller::WorkTool,
        Caller::Reviewer,
        Caller::Ptc,
        Caller::ExternalAgent,
    ] {
        let mut auth = w.auth.clone();
        auth.caller = caller;
        assert_eq!(negotiate(&auth, task), Err(Blocker::Denied));
    }
    let changes: &[fn(&mut Authority)] = &[
        |a| a.versions.snapshot = 0,
        |a| a.versions.execution = 0,
        |a| a.versions.docker = 2,
        |a| a.versions.evidence = 2,
        |a| a.versions.task_modes = 0,
        |a| a.mode = TaskMode::Work,
        |a| a.can_execute = false,
        |a| a.can_read = false,
        |a| a.binding.active_identity.owner_id = "other".into(),
        |a| a.binding.root_task_key.owner_id = "other".into(),
        |a| a.binding.root_task_key.task_id = "other".into(),
        |a| a.binding.scope.source_spaces.push("other".into()),
        |a| a.policy = Policy::Deny,
        |a| a.persistent_approval = false,
        |a| a.recovery = false,
        |a| a.local_engine = false,
        |a| a.offline = false,
        |a| a.profile.platform = "remote".into(),
        |a| a.trusted_install = false,
        |a| a.binding.source_refs.clear(),
    ];
    for mutate in changes {
        let mut a = w.auth.clone();
        mutate(&mut a);
        assert!(preview(&a, proposal(&w), 1000).is_err());
    }
    let mut task = task.clone();
    task.owner_id = "other".into();
    assert_eq!(negotiate(&w.auth, &task), Err(Blocker::Denied));
}

#[test]
fn e02_preview_requires_an_immutable_candidate_and_frozen_denominator() {
    let w = world();
    let changes: &[fn(&mut Preview)] = &[
        |p| p.changes.files[0].role = FileRole::ReadOnly,
        |p| p.changes.files[1].candidate.raw_sha256 = h("mutated"),
        |p| p.changes.gaps.push("missing".into()),
        |p| p.changes.root_ref = "unbound".into(),
        |p| p.changes.capture_generation += 1,
        |p| p.changes.replayed_tree_digest = h("drift"),
        |p| p.suite.owner_ref = "other".into(),
        |p| p.suite.required_cases.clear(),
        |p| p.suite.optional_cases.clone_from(&p.suite.required_cases),
        |p| p.round = 0,
        |p| p.expires_at_ms = 60_000,
        |p| p.task.task_id = "other".into(),
    ];
    for mutate in changes {
        let mut p = proposal(&w);
        mutate(&mut p);
        assert!(preview(&w.auth, p, 1000).is_err())
    }
    let p = preview(&w.auth, proposal(&w), 1000).unwrap();
    let json = serde_json::to_string(&p.submit_request("test".into())).unwrap();
    for field in [
        "approved",
        "actor",
        "command",
        "plan_ref",
        "docker_args",
        "host_path",
    ] {
        let bad = format!(r#"{{"{field}":true,{}"#, &json[1..]);
        assert!(serde_json::from_str::<Submit>(&bad).is_err());
    }
}

#[test]
fn e03_unconsumed_approvals_die_on_identity_policy_install_or_input_change() {
    let changes: &[fn(&mut Authority)] = &[
        |a| a.enabled = false,
        |a| a.profile.plugin_install_ref.generation += 1,
        |a| a.profile.plugin_install_ref.package_digest = h("replacement"),
        |a| a.profile.plugin_install_ref.signer_digest = h("resigned"),
        |a| a.binding.active_identity.config_revision += 1,
        |a| a.binding.active_identity.session_epoch += 1,
        |a| a.binding.execution_epoch += 1,
        |a| a.binding.actor_id = "other".into(),
        |a| a.binding.grant_revision += 1,
        |a| a.binding.task_revision += 1,
        |a| a.binding.acceptance_revision += 1,
        |a| a.profile.engine_epoch += 1,
        |a| a.profile.collector_generation += 1,
        |a| a.profile.issuer_ref = "replaced".into(),
        |a| a.binding.mode_binding_digest = h("new"),
        |a| a.binding.knowledge_snapshot_ref = Some("rev-2".into()),
        |a| {
            a.binding.source_refs[0].revision += 1;
            a.binding.scope.source_refs = a.binding.source_refs.clone()
        },
        |a| {
            a.binding.policy_revision += 1;
            a.binding.scope.policy_revision += 1;
            a.binding.source_refs[0].policy_revision += 1;
            a.binding.scope.source_refs = a.binding.source_refs.clone()
        },
    ];
    for change in changes {
        let mut w = world();
        let (mut run, mut db) = start(&w);
        let ctx = w.auth.context().unwrap();
        let mut port = Port::default();
        approve(&mut run, &mut db, &w);
        let id = run.current_id().unwrap().to_owned();
        change(&mut w.auth);
        assert!(run.advance(&mut db, &w, &mut port).is_err());
        let old = db.snapshot(&ctx, &id).unwrap();
        assert_eq!(old.approval.as_deref(), Some("invalidated"));
        assert_eq!(old.state, "denied");
        assert!(run.advance(&mut db, &world(), &mut port).is_err());
        assert_eq!(port.counters.counts(), [0; 6]);
    }
}

#[test]
fn e03_revoke_after_claim_fences_before_source_transfer() {
    let w = world();
    let ctx = w.auth.context().unwrap();
    let (mut run, mut db) = start(&w);
    let mut p = Port {
        revoke_after_prepare: Some(w.revoked.clone()),
        ..Port::default()
    };
    approve(&mut run, &mut db, &w);
    run.advance(&mut db, &w, &mut p).unwrap();
    let id = run.prepare(&mut db, &w).unwrap();
    assert!(run.advance(&mut db, &w, &mut p).is_err());
    assert_eq!(p.counters.counts(), [1, 1, 0, 0, 0, 0]);
    let old = db.snapshot(&ctx, &id).unwrap();
    assert_eq!(old.state, "needs_review");
    assert!(old.reserved_ms > 0);
    assert!(old.dispatch_digest.is_none());
    assert!(old.receipt_digest.is_none());
    reconcile(&mut db, &ctx, &id);
}

#[test]
fn e15_single_view_challenge_bound_to_window_time_and_action() {
    let mut w = world();
    let (mut run, mut db) = start(&w);
    let mut p = Port::default();
    assert!(run.advance(&mut db, &w, &mut p).is_err());
    let first = run.inspect(&mut db, &w).unwrap();
    let second = run.inspect(&mut db, &w).unwrap();
    assert!(run.decide(&mut db, &w, first, Decision::Approve).is_err());
    w.auth.connection = "refreshed".into();
    assert!(run.decide(&mut db, &w, second, Decision::Approve).is_err());
    let expired = run.inspect(&mut db, &w).unwrap();
    assert_eq!(expired.expires_at_ms, w.now_ms() + 120_000);
    w.time.set(expired.expires_at_ms);
    assert!(run.decide(&mut db, &w, expired, Decision::Approve).is_err());
    let mut forged = run.inspect(&mut db, &w).unwrap();
    forged.request_hash = h("wrong");
    assert!(run.decide(&mut db, &w, forged, Decision::Approve).is_err());
    let denied = run.inspect(&mut db, &w).unwrap();
    run.decide(&mut db, &w, denied, Decision::Reject).unwrap();
    assert!(run.inspect(&mut db, &w).is_err());
    assert!(run.advance(&mut db, &w, &mut p).is_err());
    assert_eq!(p.counters.counts(), [0; 6]);
}

#[test]
fn e15_insufficient_root_budget_never_creates_a_pending_approval() {
    let w = world();
    let ctx = w.auth.context().unwrap();
    let plan = preview(&w.auth, proposal(&w), w.now_ms()).unwrap();
    let mut db = Ledger::memory(&ctx, plan.required_ms() - 1).unwrap();
    let before = db.projection(&ctx).unwrap();
    let submit = plan.submit_request("too-big".into());
    assert!(matches!(
        Run::submit(plan, &submit, &mut db, &w),
        Err(Error::Budget)
    ));
    assert!(db.pending(&ctx).unwrap().is_empty());
    assert_eq!(db.projection(&ctx).unwrap(), before);
}

#[test]
fn e15_cancellation_does_not_require_remaining_compute_time() {
    let w = world();
    let ctx = w.auth.context().unwrap();
    let (mut run, mut db) = start(&w);
    approve(&mut run, &mut db, &w);
    let id = run.current_id().unwrap().to_owned();
    w.time.set(proposal(&w).expires_at_ms - 1);
    run.cancel(&mut db, &w).unwrap();
    let stopped = db.snapshot(&ctx, &id).unwrap();
    assert_eq!(stopped.state, "cancelled");
    assert_eq!(stopped.approval.as_deref(), Some("invalidated"));
    assert!(stopped.intent_digest.is_none());
    let mut port = Port::default();
    assert!(run.advance(&mut db, &w, &mut port).is_err());
    assert_eq!(port.counters.counts(), [0; 6]);
}

#[test]
fn e15_per_step_ask_does_not_reuse_the_plan_permit() {
    let mut w = world();
    w.auth.policy = Policy::Ask;
    let (mut run, mut db) = start(&w);
    let mut p = Port::default();
    let mut ids = std::collections::BTreeSet::new();
    for expected in 0..3 {
        let id = run.prepare(&mut db, &w).unwrap();
        assert!(ids.insert(id.clone()));
        assert_eq!(id, run.prepare(&mut db, &w).unwrap());
        assert!(run.advance(&mut db, &w, &mut p).is_err());
        approve(&mut run, &mut db, &w);
        assert!(run.inspect(&mut db, &w).is_err());
        run.advance(&mut db, &w, &mut p).unwrap();
        assert_eq!(p.counters.started, expected);
        assert_eq!(
            db.snapshot(&w.auth.context().unwrap(), &id)
                .unwrap()
                .approval
                .as_deref(),
            Some("consumed")
        );
    }
    run.cancel(&mut db, &w).unwrap();
    assert!(run.prepare(&mut db, &w).is_err());
}

#[test]
fn e19_verified_receipts_for_both_sides_do_not_mask_a_behavior_regression() {
    for regress in [false, true] {
        let w = world();
        let ctx = w.auth.context().unwrap();
        let (mut run, mut db) = start(&w);
        let mut p = Port {
            regress,
            ..Port::default()
        };
        assert_eq!(run.plan().required_ms(), 751_000);
        let count = run.plan().actions().len();
        assert_eq!(count, 9);
        approve(&mut run, &mut db, &w);
        let mut receipts = std::collections::BTreeSet::new();
        for _ in 0..count {
            let id = run.prepare(&mut db, &w).unwrap();
            run.advance(&mut db, &w, &mut p).unwrap();
            let out = db.snapshot(&ctx, &id).unwrap();
            assert_eq!(out.state, "completed");
            assert!(receipts.insert(out.receipt_digest.unwrap()));
        }
        assert_eq!(p.counters.counts(), [8, 8, 8, 0, 0, 0]);
        assert!(run.prepare(&mut db, &w).is_err());
        let report = run.coverage(&w).unwrap();
        assert_eq!(report.required_cases_match(), !regress);
        assert_eq!(report.baseline.required.started, 1);
        assert_eq!(report.candidate.required.started, 1);
        assert_eq!(report.candidate.optional.verified(), 1);
        assert_eq!(
            report.candidate.required.results["required"],
            if regress {
                CaseOutcome::Failed
            } else {
                CaseOutcome::Passed
            }
        );
    }
}

#[test]
fn e19_untrusted_or_incomplete_execution_stays_reserved_and_never_replays() {
    for mut p in [
        Port {
            corrupt: true,
            ..Port::default()
        },
        Port {
            fail_cleanup: true,
            ..Port::default()
        },
        Port {
            bad_lease: true,
            ..Port::default()
        },
        Port {
            lose_reply: true,
            ..Port::default()
        },
        Port {
            wrong_dependency: true,
            ..Port::default()
        },
        Port {
            wrong_issuer: true,
            ..Port::default()
        },
        Port {
            exhausted: true,
            ..Port::default()
        },
    ] {
        let w = world();
        let ctx = w.auth.context().unwrap();
        let (mut run, mut db) = start(&w);
        approve(&mut run, &mut db, &w);
        run.advance(&mut db, &w, &mut p).unwrap();
        let id = run.prepare(&mut db, &w).unwrap();
        assert!(run.advance(&mut db, &w, &mut p).is_err());
        let old = db.snapshot(&ctx, &id).unwrap();
        assert_eq!(old.state, "needs_review");
        assert_eq!(old.reserved_ms, 150_000);
        assert!(old.receipt_digest.is_none());
        assert!(run.advance(&mut db, &w, &mut p).is_err());
        assert_eq!(p.counters.started, usize::from(!p.bad_lease));
        assert!(run.coverage(&w).is_err());
        reconcile(&mut db, &ctx, &id);
    }
}

fn reconcile(db: &mut Ledger, ctx: &agent_storage::project::Context, id: &str) {
    reconcile_at(db, ctx, id, 1200);
}

fn reconcile_at(db: &mut Ledger, ctx: &agent_storage::project::Context, id: &str, now: i64) {
    // Only the original supervisor can report cleanup. No business effect is retried.
    let old = db.snapshot(ctx, id).unwrap();
    let intent = old.intent_digest.unwrap();
    let proof = h(&format!("cleanup/{id}/{intent}"));
    assert!(db.prepare_downgrade(ctx).is_err());
    db.reconcile(ctx, id, &intent, &proof, 1, now).unwrap();
    let final_state = db.snapshot(ctx, id).unwrap();
    assert_eq!(final_state.reserved_ms, 0);
    assert_eq!(final_state.state, "interrupted");
}

#[test]
fn e15_late_resource_cannot_consume_cleanup_time_or_start() {
    let w = world();
    let ctx = w.auth.context().unwrap();
    let mut db = Ledger::memory(&ctx, 1_200_000).unwrap();
    let mut input = proposal(&w);
    input.expires_at_ms = 752_000;
    let mut port = Port {
        delay_prepare: Some((w.time.clone(), input.expires_at_ms - 1)),
        ..Port::default()
    };
    let plan = preview(&w.auth, input, w.now_ms()).unwrap();
    let request = plan.submit_request("late".into());
    let mut run = Run::submit(plan, &request, &mut db, &w).unwrap();
    approve(&mut run, &mut db, &w);
    run.advance(&mut db, &w, &mut port).unwrap();
    let id = run.prepare(&mut db, &w).unwrap();
    assert_eq!(run.advance(&mut db, &w, &mut port), Err(Error::Budget));
    assert_eq!(port.counters.counts(), [1, 1, 0, 0, 0, 0]);
    assert!(db.snapshot(&ctx, &id).unwrap().dispatch_digest.is_none());
    reconcile_at(&mut db, &ctx, &id, w.now_ms() + 10);
}

#[test]
fn e19_case_rejects_matching_but_unexpected_artifact() {
    let w = world();
    let ctx = w.auth.context().unwrap();
    let (mut run, mut db) = start(&w);
    let mut port = Port {
        extra_artifact: true,
        ..Port::default()
    };
    approve(&mut run, &mut db, &w);
    for _ in 0..3 {
        run.prepare(&mut db, &w).unwrap();
        run.advance(&mut db, &w, &mut port).unwrap();
    }
    let id = run.prepare(&mut db, &w).unwrap();
    assert_eq!(run.advance(&mut db, &w, &mut port), Err(Error::Invalid));
    assert_eq!(db.snapshot(&ctx, &id).unwrap().state, "needs_review");
    assert!(run.coverage(&w).is_err());
    reconcile(&mut db, &ctx, &id);
}

#[test]
fn e19_case_time_limit_never_borrows_from_cleanup() {
    let w = world();
    let ctx = w.auth.context().unwrap();
    let (mut run, mut db) = start(&w);
    let mut p = Port {
        slow_case: true,
        ..Port::default()
    };
    approve(&mut run, &mut db, &w);
    for _ in 0..3 {
        run.prepare(&mut db, &w).unwrap();
        run.advance(&mut db, &w, &mut p).unwrap();
    }
    let id = run.prepare(&mut db, &w).unwrap();
    assert_eq!(run.advance(&mut db, &w, &mut p), Err(Error::Budget));
    assert_eq!(db.snapshot(&ctx, &id).unwrap().state, "needs_review");
    assert_eq!(p.counters.started, 3);
    reconcile(&mut db, &ctx, &id);
}

#[test]
fn e03_new_preview_changes_plan_and_always_requires_a_new_grant() {
    let mut w = world();
    let (mut first, mut db) = start(&w);
    let id = first.current_id().unwrap().to_owned();
    let original = first.plan().binding().plan_digest.clone();
    let ctx = w.auth.context().unwrap();
    let mut p = Port::default();
    approve(&mut first, &mut db, &w);
    w.auth.profile.plugin_install_ref.generation += 1;
    assert!(first.advance(&mut db, &w, &mut p).is_err());
    let closed = db.snapshot(&ctx, &id).unwrap();
    assert_eq!(closed.approval.as_deref(), Some("invalidated"));
    w.auth.binding.task_revision = closed.task_revision;
    let plan = preview(&w.auth, proposal(&w), w.now_ms()).unwrap();
    assert_ne!(original, plan.binding().plan_digest);
    let request = plan.submit_request("new-op".into());
    let mut next = Run::submit(plan, &request, &mut db, &w).unwrap();
    assert!(next.advance(&mut db, &w, &mut p).is_err());
    approve(&mut next, &mut db, &w);
    next.advance(&mut db, &w, &mut p).unwrap();
    next.cancel(&mut db, &w).unwrap();
    assert_eq!(p.counters.started, 0);
}

fn byte_inventory(
    before: &'static str,
    after: &'static str,
) -> (ChangeSet, [FileBytes<'static>; 2]) {
    let mut changes = proposal(&world()).changes;
    let pair = &mut changes.files[0];
    pair.original.raw_sha256 = h(before);
    pair.original.byte_length = before.len() as u64;
    pair.candidate.raw_sha256 = h(after);
    pair.candidate.byte_length = after.len() as u64;
    changes.replayed_tree_digest = tree_digest(
        &changes
            .files
            .iter()
            .map(|p| p.candidate.clone())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    // The broker's enumeration order is deliberately different from the plan.
    let inventory = [
        FileBytes {
            path: "test.ts",
            original: b"test",
            candidate: b"test",
        },
        FileBytes {
            path: "src/a.ts",
            original: before.as_bytes(),
            candidate: after.as_bytes(),
        },
    ];
    (changes, inventory)
}

#[test]
fn e20_exact_replay_preserves_bom_crlf_and_unterminated_lines() {
    for (before, after) in [
        ("\u{feff}a\r\nb", "\u{feff}a\nb\n"),
        ("", "\n"),
        ("x\n", ""),
        ("a\r\n", "a\n"),
    ] {
        let (mut changes, inventory) = byte_inventory(before, after);
        let patch = prepare_patch(&changes.files, &inventory).unwrap();
        if before.starts_with('\u{feff}') {
            assert_eq!(patch, "diff --git a/src/a.ts b/src/a.ts\n--- a/src/a.ts\n+++ b/src/a.ts\n@@ -1,2 +1,2 @@\n-\u{feff}a\r\n-b\n\\ No newline at end of file\n+\u{feff}a\n+b\n".as_bytes());
        }
        changes.patch_digest = sha256(&patch);
        verify_patch(&changes, &inventory, &patch).unwrap();
        let mut tampered = patch.clone();
        tampered.extend_from_slice(b"extra");
        changes.patch_digest = sha256(&tampered);
        assert!(verify_patch(&changes, &inventory, &tampered).is_err());
        let mut altered = patch;
        let last = altered.len() - 1;
        altered[last] = b'!';
        changes.patch_digest = sha256(&altered);
        assert!(verify_patch(&changes, &inventory, &altered).is_err());
    }
}

#[test]
fn e20_scope_mode_binary_and_inventory_drift_are_rejected() {
    for role in [
        FileRole::ProtectedTest,
        FileRole::Dependency,
        FileRole::BuildInput,
        FileRole::ReadOnly,
        FileRole::Fixture,
    ] {
        let (mut changes, inventory) = byte_inventory("old", "new");
        changes.files[0].role = role;
        assert!(prepare_patch(&changes.files, &inventory).is_err());
    }
    let (mut changes, mut inventory) = byte_inventory("old", "new");
    changes.files[0].candidate.executable = true;
    assert!(prepare_patch(&changes.files, &inventory).is_err());
    changes.files[0].candidate.executable = false;
    assert!(prepare_patch(&changes.files, &inventory[..1]).is_err());
    inventory[0].candidate = b"EDIT";
    assert!(prepare_patch(&changes.files, &inventory).is_err());
    let (changes, inventory) = byte_inventory("old", "new\0");
    assert!(prepare_patch(&changes.files, &inventory).is_err());
    for path in [
        "../a.ts",
        "C:/a.ts",
        "s/a.ts\n+",
        "src/.git/config",
        "AUX.ts",
        "a. /b",
    ] {
        let (mut changes, mut inventory) = byte_inventory("old", "new");
        changes.files[0].original.path = path.into();
        changes.files[0].candidate.path = path.into();
        inventory[1].path = path;
        assert!(prepare_patch(&changes.files, &inventory).is_err());
    }
}

// Synthetic collector observations. No compiler or project runs on the host.
const LEGACY_CASES: [&str; 4] = ["new-empty", "old-empty", "new-name", "old-name"];
const BASELINE: [&str; 4] = ["true", "true", "true", "true"];
const A: [&str; 4] = ["false", "false", "true", "true"];
const B: [&str; 4] = ["false", "true", "true", "true"];

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    Reject,
    Unit,
    Replay,
    Executable,
    Case,
    Baseline,
    Roles,
}

fn regression_round(
    w: &mut World,
    db: &mut Ledger,
    port: &mut Port,
    round: u32,
    key: &str,
    fault: Fault,
) -> Result<DeliveryReport> {
    let candidate = if round == 1 { A } else { B };
    let (mut changes, inventory) = byte_inventory(
        "return true;",
        if round == 1 {
            "return !!name;"
        } else {
            "return legacy || !!name;"
        },
    );
    let patch = prepare_patch(&changes.files, &inventory)?;
    changes.patch_digest = sha256(&patch);
    let mut preview_input = proposal(w);
    preview_input.round = round;
    preview_input.changes = changes.clone();
    preview_input.suite.optional_cases.clear();
    preview_input.suite.required_cases = LEGACY_CASES
        .iter()
        .enumerate()
        .map(|(i, &name)| Case {
            case_id: name.into(),
            input_digest: h(name),
            expected_baseline: h(BASELINE[i]),
            expected_candidate: h(B[i]),
            comparison_revision: 1,
            timeout_ms: 1000,
            disclose_to_repair: false,
        })
        .collect();
    let plan = preview(&w.auth, preview_input, w.now_ms())?;
    let request = plan.submit_request(key.into());
    let mut run = Run::submit(plan, &request, db, w)?;
    let context = w.auth.context()?;
    if fault == Fault::Reject {
        let view = run.inspect(db, w)?;
        let id = view.execution_id.clone();
        run.decide(db, w, view, Decision::Reject)?;
        assert!(run.advance(db, w, port).is_err());
        w.auth.binding.task_revision = db.snapshot(&context, &id)?.task_revision;
        return Err(Error::Denied);
    }
    approve(&mut run, db, w);
    let mut old = BASELINE;
    if fault == Fault::Baseline {
        old[1] = "false";
    }
    port.behavior = Some([old, candidate]);
    port.patch = Some(changes.patch_digest.clone());
    let mut builds = Vec::new();
    let mut last_revision = 0;
    for i in 0..run.plan().actions().len() {
        let id = run.prepare(db, w)?;
        run.advance(db, w, port)?;
        let snapshot = db.snapshot(&context, &id)?;
        last_revision = snapshot.task_revision;
        if run.plan().actions()[i].stage == "project.build" {
            builds.push(snapshot.receipt_digest.unwrap());
        }
    }
    assert_eq!(builds.len(), 2);
    let before: Vec<_> = changes.files.iter().map(|p| p.original.clone()).collect();
    let mut after: Vec<_> = changes.files.iter().map(|p| p.candidate.clone()).collect();
    if fault == Fault::Unit {
        after.pop();
    }
    let proof =
        |i: usize, units: &[TreeEntry]| unit_frame_digest("collector", 42, &builds[i], units);
    let old_frame = proof(0, &before)?;
    let new_frame = proof(if fault == Fault::Replay { 0 } else { 1 }, &after)?;
    let outputs = old.map(str::as_bytes);
    let mut observed = candidate.map(str::as_bytes);
    if fault == Fault::Case {
        observed[0] = b"JUnit: passed";
    }
    if fault == Fault::Roles {
        changes.files[1].role = FileRole::ReadOnly;
    }
    let result = run.review_delivery(
        w,
        db,
        &changes,
        &inventory,
        &patch,
        [
            BuildReadback {
                authenticated_unit_frame: &old_frame,
                units: &before,
                executable: b"compiled",
                observations: &outputs,
            },
            BuildReadback {
                authenticated_unit_frame: &new_frame,
                units: &after,
                executable: if fault == Fault::Executable {
                    b"swapped"
                } else {
                    b"compiled"
                },
                observations: &observed,
            },
        ],
    );
    w.auth.binding.task_revision = last_revision;
    result
}

#[test]
fn e21_paired_observations_reject_a_require_new_approval_and_recheck_b() {
    let mut w = world();
    let mut db = Ledger::memory(&w.auth.context().unwrap(), 1_200_000).unwrap();
    let mut port = Port::default();
    let a = regression_round(&mut w, &mut db, &mut port, 1, "a", Fault::None).unwrap();
    assert_eq!(a.state, DeliveryState::CandidateRegression);
    assert_eq!(
        a.coverage.candidate.required.results["old-empty"],
        CaseOutcome::Failed
    );
    assert_eq!(a.coverage.candidate.required.verified(), 4);
    let counts = port.counters.counts();
    assert!(matches!(
        regression_round(&mut w, &mut db, &mut port, 2, "deny-b", Fault::Reject),
        Err(Error::Denied)
    ));
    assert_eq!(counts, port.counters.counts());
    let b = regression_round(&mut w, &mut db, &mut port, 2, "b", Fault::None).unwrap();
    assert_eq!(b.state, DeliveryState::AwaitingReview);
    assert_eq!(a.binding.baseline_digest, b.binding.baseline_digest);
    assert_eq!(a.binding.suite_digest, b.binding.suite_digest);
    assert_ne!(a.binding.plan_digest, b.binding.plan_digest);
    assert_ne!(a.binding.patch_digest, b.binding.patch_digest);
    assert_eq!(port.builds, 4);
    assert_eq!(port.cases, 16);
    assert_eq!(port.counters.counts(), [24, 24, 24, 0, 0, 0]); // includes 2 local diff calls
}

#[test]
fn e17_e19_e20_readback_mismatch_never_reaches_review() {
    for fault in [
        Fault::Case,
        Fault::Unit,
        Fault::Replay,
        Fault::Executable,
        Fault::Roles,
    ] {
        let mut w = world();
        let mut db = Ledger::memory(&w.auth.context().unwrap(), 1_200_000).unwrap();
        let mut port = Port::default();
        assert!(matches!(
            regression_round(&mut w, &mut db, &mut port, 2, "b", fault),
            Err(Error::Stale)
        ));
    }
}

#[test]
fn e22_baseline_mismatch_blocks_candidate_regression_attribution() {
    let mut w = world();
    let mut db = Ledger::memory(&w.auth.context().unwrap(), 1_200_000).unwrap();
    let mut port = Port::default();
    let report = regression_round(&mut w, &mut db, &mut port, 1, "a", Fault::Baseline).unwrap();
    assert_eq!(report.state, DeliveryState::BaselineMismatch);
    assert_eq!(port.cases, 8);
}

#[path = "project_g0/isolation.rs"]
mod isolation;

#[test]
fn e22_execution_and_objective_failures_take_precedence_over_acceptance() {
    use agent_proto::{Outcome as O, TaskState as T, Verdict as V};
    use delivery::evaluate;
    for state in [
        T::Queued,
        T::Running,
        T::WaitingApproval,
        T::Blocked,
        T::NeedsReview,
    ] {
        assert_eq!(evaluate(state, None, &[V::Fail]), O::Pending);
    }
    assert_eq!(evaluate(T::Cancelled, None, &[V::Fail]), O::Cancelled);
    assert_eq!(evaluate(T::Failed, None, &[V::Fail]), O::Rejected);
    assert_eq!(evaluate(T::Failed, None, &[V::Pass]), O::Inconclusive);
    assert_eq!(evaluate(T::Completed, None, &[V::Pass]), O::Inconclusive);
    let mut w = world();
    let mut db = Ledger::memory(&w.auth.context().unwrap(), 1_200_000).unwrap();
    let mut port = Port::default();
    let a = regression_round(&mut w, &mut db, &mut port, 1, "a", Fault::None).unwrap();
    assert_eq!(evaluate(T::Completed, Some(&a), &[V::Pass]), O::Rejected);
    let b = regression_round(&mut w, &mut db, &mut port, 2, "b", Fault::None).unwrap();
    for (check, result) in [
        (V::Unknown, O::Inconclusive),
        (V::Partial, O::Partial),
        (V::WaitingHuman, O::Pending),
        (V::Pass, O::Accepted),
        (V::Fail, O::Rejected),
    ] {
        assert_eq!(evaluate(T::Completed, Some(&b), &[check]), result)
    }
}

#[test]
fn e23_only_same_domain_progress_receives_minimal_counts() {
    use delivery::Destination::*;
    let mut w = world();
    let mut db = Ledger::memory(&w.auth.context().unwrap(), 1_200_000).unwrap();
    let a = regression_round(
        &mut w,
        &mut db,
        &mut Port::default(),
        1,
        "private-marker",
        Fault::None,
    )
    .unwrap();
    let counts = a.counts(&w.auth, LocalProgress).unwrap();
    assert_eq!(
        serde_json::to_value(counts).unwrap(),
        serde_json::json!({
            "required":4,"baseline_started":4,"candidate_started":4,"candidate_verified":4
        })
    );
    for sink in [Model, Chief, Library, Learning, Log, Crash, Audit, Engine] {
        assert_eq!(a.counts(&w.auth, sink), Err(Error::Denied));
    }
    for n in 0..6 {
        let mut other = w.auth.clone();
        match n {
            0 => other.binding.scope.privacy_mode = PrivacyMode::SyncToPlatform,
            1 => other.binding.active_identity.session_epoch += 1,
            2 => other.binding.scope.owner_id = "another".into(),
            3 => other.binding.grant_revision += 1,
            4 => other.binding.task_revision += 1,
            _ => other.binding.scope.source_spaces.push("another".into()),
        }
        assert!(a.counts(&other, LocalProgress).is_err());
    }
}
