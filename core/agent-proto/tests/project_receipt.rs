//! G0 E19. The fixed journal and collector double are independent of the
//! payload under test. No tool, engine or external credential is needed.
use agent_proto::project::*;
use agent_proto::{sha256, Digest, Error, TaskKey};
use serde_json::{json, Value};

fn vectors() -> Value {
    serde_json::from_str(include_str!("project_receipt_vectors.json")).unwrap()
}

fn build_fixture() -> (RoundBinding, Receipt, Vec<Digest>) {
    let fixture = vectors();
    let values = &fixture["values"];
    let action = &values["action"];
    let binding = RoundBinding {
        task_key: serde_json::from_value::<TaskKey>(action["task_key"].clone()).unwrap(),
        acceptance_revision: 2,
        plan_digest: action["plan"].as_str().unwrap().into(),
        round: 1,
        patch_digest: sha256(b"patch"),
        baseline_digest: sha256(b"baseline"),
        candidate_digest: sha256(b"candidate"),
        profile_digest: sha256(b"profile"),
        suite_digest: sha256(b"suite"),
    };
    let mut body = values["receipt"].clone();
    body["receipt_digest"] = fixture["digests"]["receipt"].clone();
    let receipt = serde_json::from_value(body).unwrap();
    let deps = serde_json::from_value(values["intent"]["prerequisite_receipts"].clone()).unwrap();
    (binding, receipt, deps)
}

// Test double for the journal snapshot taken before loading any report.
fn facts<'a>(
    b: &'a RoundBinding,
    side: Side,
    journal: &'a Receipt,
    prior: &'a [Digest],
) -> ReceiptFacts<'a> {
    let case = journal.artifact_digest.is_none();
    ReceiptFacts {
        action: ActionKey {
            task_key: &b.task_key,
            acceptance_revision: b.acceptance_revision,
            plan: &b.plan_digest,
            round: b.round,
            side,
            stage: if case {
                "project.case"
            } else {
                "project.build"
            },
            unit_id: if case { "name" } else { "package" },
            attempt_no: 1,
        },
        intent: Intent {
            action_key: &journal.action_key,
            execution_id: &journal.execution_id,
            request_hash: &journal.request_hash,
            execution_epoch: 4,
            lease_generation: 5,
            input_digest: &journal.input_digest,
            prerequisite_receipts: prior,
            challenge_nonce: "fixture-nonce",
        },
        dispatch: Dispatch {
            intent_digest: &journal.intent_digest,
            effective_spec_digest: &journal.effective_spec_digest,
            resource_identity: "fixture-vm",
        },
        actual_tree_digest: &journal.actual_tree_digest,
        artifact_digest: journal.artifact_digest.as_deref(),
        observations_ref: journal.observations_ref.as_deref(),
        issuer_ref: "fixture-issuer",
        collector_generation: 5,
        sequence: 9,
    }
}

fn proof(frame: &Receipt) -> CollectorProof<'_> {
    CollectorProof {
        issuer_ref: &frame.issuer_ref,
        collector_generation: frame.collector_generation,
        sequence: frame.sequence,
        receipt_digest: &frame.receipt_digest,
    }
}

#[test]
fn e19_matches_independent_node_vectors_and_typed_preimages() {
    let data = vectors();
    let values = &data["values"];
    for tag in [
        "suite", "tree", "action", "request", "intent", "dispatch", "receipt",
    ] {
        let hash = if tag == "request" {
            canonical_digest(&values[tag]).unwrap()
        } else {
            versioned_digest(tag, &values[tag]).unwrap()
        };
        assert_eq!(hash, data["digests"][tag].as_str().unwrap(), "{tag}");
    }
    let (binding, journal, prior) = build_fixture();
    let expected = facts(&binding, Side::Candidate, &journal, &prior);
    verify_receipt(&expected, &proof(&journal), &journal).unwrap();
    assert_eq!(journal.compute_digest().unwrap(), journal.receipt_digest);
}

#[test]
fn e19_rejects_each_wire_field_swap_with_or_without_rehashing() {
    let (binding, journal, prior) = build_fixture();
    let expected = facts(&binding, Side::Candidate, &journal, &prior);
    let other = sha256(b"other");
    let substitutions = json!({
        "action_key":other, "execution_id":"build-2", "request_hash":other,
        "intent_digest":other, "dispatch_digest":other, "input_digest":other,
        "effective_spec_digest":other, "actual_tree_digest":other,
        "artifact_digest":other, "observations_ref":"other", "exit_kind":"failed",
        "resource_usage":{"elapsed_ms":100, "cpu_ms":41, "peak_memory_bytes":65536, "io_bytes":512},
        "started_at_ms":1001, "ended_at_ms":1101, "cleanup_state":"pending",
        "issuer_ref":"other", "collector_generation":6, "sequence":10, "receipt_digest":other,
    });
    let body = serde_json::to_value(&journal).unwrap();
    assert_eq!(
        substitutions.as_object().unwrap().len(),
        body.as_object().unwrap().len()
    );
    for (key, replacement) in substitutions.as_object().unwrap() {
        let mut modified = body.clone();
        assert_ne!(&modified[key], replacement);
        modified[key] = replacement.clone();
        let mut r: Receipt = serde_json::from_value(modified).unwrap();
        assert!(
            verify_receipt(&expected, &proof(&journal), &r).is_err(),
            "{key}"
        );
        if key == "receipt_digest" {
            continue;
        }
        r.receipt_digest = r.compute_digest().unwrap();
        assert!(
            verify_receipt(&expected, &proof(&journal), &r).is_err(),
            "{key}"
        );
        // Even a real message from another valid operation must not settle this one.
        if !matches!(
            key.as_str(),
            "exit_kind" | "resource_usage" | "started_at_ms" | "ended_at_ms" | "cleanup_state"
        ) {
            assert!(verify_receipt(&expected, &proof(&r), &r).is_err(), "{key}");
        }
    }
}

#[test]
fn e19_recomputes_each_link_and_matches_channel_to_next_ordinal() {
    let (binding, journal, prior) = build_fixture();
    let check = |expected: &ReceiptFacts<'_>, channel: &CollectorProof<'_>| {
        assert!(verify_receipt(expected, channel, &journal).is_err());
    };
    let original = || facts(&binding, Side::Candidate, &journal, &prior);
    let channel = proof(&journal);
    let mut another_workspace = binding.clone();
    another_workspace.task_key.space_id.push('2');
    check(
        &facts(&another_workspace, Side::Candidate, &journal, &prior),
        &channel,
    );
    for change in [
        (|f: &mut ReceiptFacts<'_>| f.action.round += 1) as fn(&mut ReceiptFacts<'_>),
        |f| f.action.acceptance_revision += 1,
        |f| f.action.plan = f.intent.input_digest,
        |f| f.action.side = Side::Baseline,
        |f| f.action.stage = "project.case",
        |f| f.action.unit_id = "other",
        |f| f.action.attempt_no += 1,
        |f| f.intent.action_key = f.action.plan,
        |f| f.intent.execution_id = "other",
        |f| f.intent.request_hash = f.action.plan,
        |f| f.intent.input_digest = f.action.plan,
        |f| f.intent.execution_epoch += 1,
        |f| f.intent.lease_generation += 1,
        |f| f.intent.challenge_nonce = "other",
        |f| f.intent.prerequisite_receipts = &[],
        |f| f.dispatch.intent_digest = f.action.plan,
        |f| f.dispatch.effective_spec_digest = f.action.plan,
        |f| f.dispatch.resource_identity = "other",
        |f| f.actual_tree_digest = f.action.plan,
        |f| f.artifact_digest = None,
        |f| f.observations_ref = Some("other"),
        |f| f.issuer_ref = "other",
        |f| f.collector_generation += 1,
        |f| f.sequence += 1,
    ] {
        let mut expected = original();
        change(&mut expected);
        check(&expected, &channel);
    }
    check(
        &original(),
        &CollectorProof {
            issuer_ref: "other",
            ..channel
        },
    );
    check(
        &original(),
        &CollectorProof {
            collector_generation: 6,
            ..channel
        },
    );
    check(
        &original(),
        &CollectorProof {
            sequence: 10,
            ..channel
        },
    );
}

#[test]
fn e19_malformed_receipts_do_not_become_valid_via_default_fields() {
    let (binding, journal, prior) = build_fixture();
    let expected = facts(&binding, Side::Candidate, &journal, &prior);
    let body = serde_json::to_value(&journal).unwrap();
    for field in ["artifact_digest", "observations_ref"] {
        let mut missing = body.clone();
        missing.as_object_mut().unwrap().remove(field);
        assert!(serde_json::from_value::<Receipt>(missing).is_err());
    }
    let text = body.to_string();
    for field in ["\"sequence\":9,", "\"authenticated\":true,"] {
        let duplicate = text.replacen('{', &format!("{{{field}"), 1);
        assert!(serde_json::from_str::<Receipt>(&duplicate).is_err());
    }
    let mut invalid = journal.clone();
    invalid.ended_at_ms = invalid.started_at_ms - 1;
    invalid.receipt_digest = invalid.compute_digest().unwrap();
    assert!(verify_receipt(&expected, &proof(&invalid), &invalid).is_err());
    invalid.resource_usage.io_bytes = 1 << 53;
    assert!(invalid.compute_digest().is_err());
    invalid = journal.clone();
    invalid.cleanup_state = CleanupState::Pending;
    invalid.receipt_digest = invalid.compute_digest().unwrap();
    verify_receipt(&expected, &proof(&invalid), &invalid).unwrap();
    assert!(matches!(
        CollectedRun::from_build_receipt(&binding, &expected, &proof(&invalid), &invalid),
        Err(Error::NeedsReview)
    ));
}

// Simulate T3 and T4 in their actual dependency order. The complete receipt is
// finalized last, after the case has produced immutable evidence.
fn dispatch(b: &RoundBinding, side: Side, journal: &mut Receipt, prior: &[Digest]) {
    journal.action_key = facts(b, side, journal, prior).action.digest().unwrap();
    journal.request_hash = canonical_digest(&json!({
        "tool_name": facts(b, side, journal, prior).action.stage,
        "tool_version": 1,
        "arguments": {
            "plan_digest": b.plan_digest,
            "action_key": journal.action_key,
            "input_digest": journal.input_digest,
        },
        "target_refs": [],
    }))
    .unwrap();
    journal.intent_digest = facts(b, side, journal, prior).intent.digest().unwrap();
    journal.dispatch_digest = facts(b, side, journal, prior).dispatch.digest().unwrap();
}

fn collect(binding: &RoundBinding, side: Side) -> (CollectedRun, CaseReceiptV1) {
    let (_, mut build, prior) = build_fixture();
    build.execution_id = format!("build-{side:?}");
    dispatch(binding, side, &mut build, &prior);
    build.receipt_digest = build.compute_digest().unwrap();
    let mut run = CollectedRun::from_build_receipt(
        binding,
        &facts(binding, side, &build, &prior),
        &proof(&build),
        &build,
    )
    .unwrap();

    let mut action = build.clone();
    action.execution_id = format!("case-{side:?}");
    action.input_digest = sha256(b"name");
    action.artifact_digest = None;
    let deps = [build.receipt_digest.clone()];
    dispatch(binding, side, &mut action, &deps);
    let mut case = CaseReceiptV1 {
        execution_id: action.execution_id.clone(),
        action_key: action.action_key.clone(),
        dispatch_digest: action.dispatch_digest.clone(),
        side,
        case_id: "name".into(),
        attempt_no: 1,
        build_receipt_digest: build.receipt_digest,
        executable_digest: build.artifact_digest.unwrap(),
        input_digest: action.input_digest.clone(),
        comparison_revision: 1,
        observed_ref: Some("obs".into()),
        observed_digest: Some(sha256(b"true")),
        exit_kind: action.exit_kind,
        started: true,
        finished: true,
        output_complete: true,
        resource_usage: action.resource_usage.clone(),
        collector_ref: action.issuer_ref.clone(),
        receipt_digest: String::new(),
    };
    case.receipt_digest = case.compute_digest().unwrap();
    action.observations_ref = Some(case.receipt_digest.clone());
    action.receipt_digest = action.compute_digest().unwrap();
    let f = facts(binding, side, &action, &deps);
    let channel = proof(&action);
    let mut forged = case.clone();
    forged.observed_digest = Some(sha256(b"false"));
    forged.receipt_digest = forged.compute_digest().unwrap();
    assert!(run
        .record_case(&f, &channel, &action, &forged, true)
        .is_err());
    assert!(run
        .record_case(&f, &channel, &action, &case, false)
        .is_err());
    run.record_case(&f, &channel, &action, &case, true).unwrap();
    assert!(run.record_case(&f, &channel, &action, &case, true).is_err());
    (run, case)
}

#[test]
fn e19_verified_actions_feed_separate_case_runs_and_cannot_mix_rounds() {
    let (binding, _, _) = build_fixture();
    let (old, baseline) = collect(&binding, Side::Baseline);
    let (new, candidate) = collect(&binding, Side::Candidate);
    let cases = vec![FrozenCase {
        case_id: "name".into(),
        required: true,
        input_digest: sha256(b"name"),
        comparison_revision: 1,
        expected_baseline: sha256(b"true"),
        expected_candidate: sha256(b"true"),
    }];
    let verified = RoundFacts::from_collected_runs(cases, old, new).unwrap();
    let batch = RoundCasesV1 {
        binding: binding.clone(),
        baseline: vec![baseline],
        candidate: vec![candidate],
    };
    assert!(verify_round(&verified, &batch)
        .unwrap()
        .required_cases_match());

    let mut next = binding.clone();
    next.round += 1;
    let (old, _) = collect(&binding, Side::Baseline);
    let (new, _) = collect(&next, Side::Candidate);
    assert!(matches!(
        RoundFacts::from_collected_runs(verified.cases, old, new),
        Err(Error::Stale)
    ));
}
