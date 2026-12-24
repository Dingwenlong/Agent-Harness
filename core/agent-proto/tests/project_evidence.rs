//! Offline G0 vectors and journal doubles. No project or guest code is executed.
use agent_proto::project::*;
use agent_proto::{sha256, Error, TaskKey};
use serde_json::json;
use std::collections::BTreeMap;

fn hash(s: &str) -> String {
    sha256(s.as_bytes())
}

fn binding() -> RoundBinding {
    RoundBinding {
        task_key: TaskKey {
            owner_id: "owner".into(),
            space_id: "space".into(),
            task_id: "test".into(),
        },
        acceptance_revision: 2,
        plan_digest: hash("plan"),
        round: 1,
        patch_digest: hash("patch"),
        baseline_digest: hash("baseline"),
        candidate_digest: hash("candidate"),
        profile_digest: hash("profile"),
        suite_digest: hash("suite"),
    }
}

#[test]
fn e19_independent_canonical_vectors_and_byte_identity() {
    // Cross-checked with Python hashlib and json.dumps(ensure_ascii=False,
    // separators=(',', ':')) over fields recursively sorted by UTF-16BE.
    let body = json!({
        "\u{e000}": "\u{8}\n\t\r\u{1f}",
        "\u{1f9ea}": {"b": false, "a": 9_007_199_254_740_991_u64},
        "z": [0, "海蓝", null],
    });
    assert_eq!(
        versioned_digest("suite", &body).unwrap(),
        "1227d1edb8a86381b029f8ed0daafe1d34864794aaec9f26c4f91acedd710114"
    );
    for bad in [json!(-1), json!(1.5), json!(9_007_199_254_740_992_u64)] {
        assert!(versioned_digest("suite", &bad).is_err());
    }
    assert!(versioned_digest("a\0b", &body).is_err());

    let entry = |path: &str, s: &str| TreeEntry {
        path: path.into(),
        kind: "file".into(),
        byte_length: s.len() as u64,
        raw_sha256: hash(s),
        executable: false,
    };
    let a = entry("a.ts", "a\n");
    let b = entry("b.ts", "b\r\n");
    let d = tree_digest(&[b.clone(), a.clone()]).unwrap();
    assert_eq!(
        d,
        "00d436f5a1bb4d2f667d61e0e3a8907eae78dd7ad974fd8c58cbcf4338444568"
    );
    assert_eq!(tree_digest(&[a.clone(), b]).unwrap(), d);
    assert_ne!(tree_digest(&[a.clone(), entry("b.ts", "b\n")]).unwrap(), d);
    assert!(tree_digest(&[a.clone(), a]).is_err());
}

#[test]
fn e19_key_precedes_intent_and_actual_resource_binding() {
    let key = binding().case_key(Side::Candidate, "name").unwrap();
    assert_eq!(
        key,
        "e61da1e6e6190172ff759c98095a326b79b88a0ad32f50f7e34e49b05048c593"
    );
    let mut intent = Intent {
        action_key: &key,
        execution_id: "task:1",
        request_hash: &hash("request"),
        execution_epoch: 4,
        lease_generation: 5,
        input_digest: &hash("input"),
        prerequisite_receipts: &[hash("build")],
        challenge_nonce: "nonce",
    };
    let before = intent.digest().unwrap();
    assert_eq!(
        before,
        "df65ab5d70d348ef9c0d1f34639e8b025b29ff31e92a7cb1c67705dadc2343d2"
    );
    let mut dispatch = Dispatch {
        intent_digest: &before,
        effective_spec_digest: &hash("effective"),
        resource_identity: "vm:1",
    };
    let actual = dispatch.digest().unwrap();
    assert_eq!(
        actual,
        "9abd6629828971027e75984d6dbb534ba28768fe2037ec13b949b8146b01f979"
    );
    intent.lease_generation += 1;
    assert_ne!(intent.digest().unwrap(), before);
    dispatch.resource_identity = "vm:2";
    assert_ne!(dispatch.digest().unwrap(), actual);
}

fn side_fixture(side: Side, cases: &[FrozenCase]) -> (RecordedRun, Vec<CaseReceiptV1>) {
    let build = format!("build-{side:?}");
    let mut run = RecordedRun {
        build_execution_id: build.clone(),
        build_receipt_digest: hash(&build),
        executable_digest: hash(&format!("binary-{side:?}")),
        by_case_id: BTreeMap::new(),
    };
    let mut receipts = Vec::new();
    for spec in cases {
        let execution_id = format!("{side:?}/{}", spec.case_id);
        let mut r = CaseReceiptV1 {
            dispatch_digest: hash(&execution_id),
            execution_id: execution_id.clone(),
            action_key: binding().case_key(side, &spec.case_id).unwrap(),
            side,
            case_id: spec.case_id.clone(),
            attempt_no: 1,
            build_receipt_digest: run.build_receipt_digest.clone(),
            executable_digest: run.executable_digest.clone(),
            input_digest: spec.input_digest.clone(),
            comparison_revision: 1,
            observed_ref: Some(format!("observation/{execution_id}")),
            observed_digest: Some(if side == Side::Baseline {
                spec.expected_baseline.clone()
            } else {
                spec.expected_candidate.clone()
            }),
            exit_kind: ExitKind::Success,
            started: true,
            finished: true,
            output_complete: true,
            resource_usage: ResourceUsage {
                elapsed_ms: 100,
                cpu_ms: 10,
                peak_memory_bytes: 4096,
                io_bytes: 256,
            },
            collector_ref: "collector".into(),
            receipt_digest: String::new(),
        };
        r.receipt_digest = r.compute_digest().unwrap();
        run.by_case_id.insert(
            spec.case_id.clone(),
            RecordedCase {
                execution_id,
                started: true,
                dispatch_digest: r.dispatch_digest.clone(),
                authenticated_digest: Some(r.receipt_digest.clone()),
            },
        );
        receipts.push(r);
    }
    (run, receipts)
}

fn fixture() -> (RoundFacts, RoundCasesV1) {
    let cases: Vec<_> = ["new-empty", "old-empty", "new-valid", "old-valid", "extra"]
        .into_iter()
        .map(|name| FrozenCase {
            case_id: name.into(),
            required: name != "extra",
            input_digest: hash(name),
            comparison_revision: 1,
            expected_baseline: hash("true"),
            expected_candidate: hash(if name == "new-empty" { "false" } else { "true" }),
        })
        .collect();
    let (baseline, old) = side_fixture(Side::Baseline, &cases);
    let (candidate, new) = side_fixture(Side::Candidate, &cases);
    let facts = RoundFacts {
        binding: binding(),
        collector_ref: "collector".into(),
        cases,
        baseline,
        candidate,
    };
    (
        facts,
        RoundCasesV1 {
            binding: binding(),
            baseline: old,
            candidate: new,
        },
    )
}

#[test]
fn e18_count_frozen_cases_independently_from_actual_starts() {
    let (mut facts, mut batch) = fixture();
    let report = verify_round(&facts, &batch).unwrap();
    assert!(report.required_cases_match());
    assert_eq!(report.baseline.required.verified(), 4);
    assert_eq!(report.candidate.optional.verified(), 1);
    batch.candidate.remove(1);
    let partial = verify_round(&facts, &batch).unwrap();
    assert!(!partial.required_cases_match());
    let counts = partial.candidate.required;
    assert_eq!(
        (counts.verified(), counts.results.len(), counts.started),
        (3, 4, 4)
    );
    assert_eq!(counts.results["old-empty"], CaseOutcome::Missing);
    facts.candidate.by_case_id.remove("old-empty");
    assert_eq!(
        verify_round(&facts, &batch)
            .unwrap()
            .candidate
            .required
            .started,
        3
    );
}

#[test]
fn e18_rejects_extra_duplicate_disordered_and_empty_required_sets() {
    let (mut facts, batch) = fixture();
    let mut bad = batch.clone();
    bad.baseline.push(batch.baseline[0].clone());
    assert!(verify_round(&facts, &bad).is_err());
    let mut bad = batch.clone();
    bad.candidate[0].case_id = "unknown".into();
    assert!(verify_round(&facts, &bad).is_err());
    let mut bad = batch.clone();
    bad.candidate.swap(0, 1);
    assert!(verify_round(&facts, &bad).is_err());
    for case in &mut facts.cases {
        case.required = false;
    }
    assert!(verify_round(&facts, &batch).is_err());
}

#[test]
fn e19_rejects_replay_even_with_fresh_public_hashes() {
    let (facts, batch) = fixture();
    let mut bad = batch.clone();
    bad.candidate[1].observed_digest = Some(hash("false"));
    assert!(verify_round(&facts, &bad).is_err());

    let changes: &[fn(&mut RoundBinding)] = &[
        |b| b.task_key.owner_id.push('x'),
        |b| b.task_key.space_id.push('x'),
        |b| b.task_key.task_id.push('x'),
        |b| b.acceptance_revision += 1,
        |b| b.round += 1,
        |b| b.plan_digest = hash("old"),
        |b| b.profile_digest = hash("old"),
        |b| b.suite_digest = hash("old"),
        |b| b.patch_digest = hash("old"),
        |b| b.baseline_digest = hash("old"),
        |b| b.candidate_digest = hash("old"),
    ];
    for change in changes {
        let mut bad = batch.clone();
        change(&mut bad.binding);
        assert_eq!(verify_round(&facts, &bad).unwrap_err(), Error::Stale);
    }
    let edits: &[fn(&mut CaseReceiptV1)] = &[
        |r| r.execution_id.push('x'),
        |r| r.action_key = hash("old"),
        |r| r.dispatch_digest = hash("other lease"),
        |r| r.side = Side::Baseline,
        |r| r.attempt_no += 1,
        |r| r.build_receipt_digest = hash("other build"),
        |r| r.executable_digest = hash("other binary"),
        |r| r.input_digest = hash("other input"),
        |r| r.comparison_revision += 1,
        |r| r.collector_ref.push('x'),
        |r| r.observed_digest = Some(hash("false")),
        |r| r.resource_usage.cpu_ms += 1,
    ];
    for edit in edits {
        let mut bad = batch.clone();
        let r = &mut bad.candidate[1];
        edit(r);
        r.receipt_digest = r.compute_digest().unwrap();
        assert!(verify_round(&facts, &bad).is_err());
    }
}

#[test]
fn e19_journal_cannot_reuse_build_or_dispatch_identity_even_when_bytes_match() {
    let (mut facts, mut batch) = fixture();
    facts.candidate.executable_digest = facts.baseline.executable_digest.clone();
    for case in &mut batch.candidate {
        case.executable_digest = facts.baseline.executable_digest.clone();
        case.receipt_digest = case.compute_digest().unwrap();
        facts
            .candidate
            .by_case_id
            .get_mut(&case.case_id)
            .unwrap()
            .authenticated_digest = Some(case.receipt_digest.clone());
    }
    assert!(verify_round(&facts, &batch).unwrap().required_cases_match());
    batch.candidate.clear();
    facts
        .candidate
        .by_case_id
        .get_mut("old-empty")
        .unwrap()
        .dispatch_digest = facts.baseline.by_case_id["old-empty"]
        .dispatch_digest
        .clone();
    assert!(verify_round(&facts, &batch).is_err());
    facts.candidate.by_case_id.clear();
    facts.candidate.build_receipt_digest = facts.baseline.build_receipt_digest.clone();
    assert!(verify_round(&facts, &batch).is_err());
}

#[test]
fn authenticated_observations_are_compared_outside_the_guest() {
    for (exit, complete, expected) in [
        (ExitKind::Success, true, CaseOutcome::Failed),
        (ExitKind::Success, false, CaseOutcome::Unknown),
        (ExitKind::OutOfMemory, true, CaseOutcome::Error),
        (ExitKind::Skipped, false, CaseOutcome::Skipped),
    ] {
        let (mut facts, mut batch) = fixture();
        let r = &mut batch.candidate[1];
        r.observed_digest = Some(hash("false"));
        r.output_complete = complete;
        r.exit_kind = exit;
        r.started = exit != ExitKind::Skipped;
        if !r.started {
            r.finished = false;
            r.observed_ref = None;
            r.observed_digest = None;
        }
        r.receipt_digest = r.compute_digest().unwrap();
        let record = facts.candidate.by_case_id.get_mut(&r.case_id).unwrap();
        record.authenticated_digest = Some(r.receipt_digest.clone());
        record.started = r.started;
        let outcome = verify_round(&facts, &batch).unwrap();
        assert_eq!(outcome.candidate.required.results["old-empty"], expected);
        assert!(!outcome.required_cases_match());
    }
}

#[test]
fn unstarted_cases_cannot_have_observations_or_completion() {
    for mutate in [
        (|r: &mut CaseReceiptV1| r.finished = true) as fn(&mut CaseReceiptV1),
        |r| r.output_complete = true,
        |r| r.observed_ref = Some("result".into()),
        |r| r.observed_digest = Some(hash("output")),
    ] {
        let (mut facts, mut batch) = fixture();
        let r = &mut batch.candidate[0];
        r.exit_kind = ExitKind::Skipped;
        r.started = false;
        r.finished = false;
        r.output_complete = false;
        r.observed_ref = None;
        r.observed_digest = None;
        mutate(r);
        r.receipt_digest = r.compute_digest().unwrap();
        let record = facts.candidate.by_case_id.get_mut(&r.case_id).unwrap();
        record.authenticated_digest = Some(r.receipt_digest.clone());
        record.started = false;
        assert_eq!(verify_round(&facts, &batch).unwrap_err(), Error::Invalid);
    }
}

#[test]
fn zero_round_is_invalid_even_without_receipts() {
    let (mut facts, mut batch) = fixture();
    batch.binding.round = 0;
    facts.binding.round = 0;
    batch.candidate.clear();
    batch.baseline.clear();
    assert!(facts.binding.case_key(Side::Baseline, "case").is_err());
    assert_eq!(verify_round(&facts, &batch).unwrap_err(), Error::Invalid);
}

#[test]
fn strictly_decode_wire_objects_before_hashing() {
    let json = serde_json::to_string(&fixture().1).unwrap();
    serde_json::from_str::<RoundCasesV1>(&json).unwrap();
    for key in ["\"passed\":true,", "\"attempt_no\":1,"] {
        let bad = json.replacen("\"attempt_no\":", &format!("{key}\"attempt_no\":"), 1);
        assert!(serde_json::from_str::<RoundCasesV1>(&bad).is_err());
    }
}
