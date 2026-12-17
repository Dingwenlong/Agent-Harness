//! Offline G0 only. The adapter does not open files, execute commands or
//! communicate externally. The model does not issue any of these facts.
use agent_kernel::project::*;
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
            "project.build" => Some(h("compiled")),
            "project.diff" => Some(h("patch")),
            "project.case" if self.extra_artifact => Some(h("unexpected")),
            _ => None,
        };
        let case = if action.stage == "project.case" {
            let bad = self.regress && action.unit_id == "required";
            let value = if action.side == Side::Baseline {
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
