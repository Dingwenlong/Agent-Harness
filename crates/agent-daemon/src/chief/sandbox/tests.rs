//! Exercise the real review loop and Studio delivery. Only the model replies
//! and the compiler/VM observations are simulated. No helper process runs here.
use super::*;
use agent_kernel::studio::{modes::project::project_patch, produce};
use agent_proto::workspace::{Command as StudioCommand, Product};

const A: &str = r#"["return value !== '';"]"#;
const B: &str = r#"["return legacy || value !== '';"]"#;

fn setup(retries: u32) -> (Studio, FrozenTask) {
    let source = "export function allowed(legacy: boolean, value: string) {\n  return true;\n}\n";
    let file = Product {
        name: "guard.ts".into(),
        mime: "text/plain".into(),
        bytes: source.as_bytes().to_vec(),
    };
    let mut db = Studio::open(":memory:".as_ref(), vec![(file, 0., 0.)]).unwrap();
    let probe = |legacy: bool, value: &str, expected: bool| Probe {
        file: 1,
        symbol: "allowed".into(),
        args: vec![json!(legacy), json!(value)],
        expected: json!(expected),
    };
    let task = ChiefTask {
        key: "guard-01".into(),
        board: 1,
        revision: 1,
        goal: "只对新接口拒绝空值".into(),
        required: vec!["value !== ''".into()],
        retries,
        max_chars: None,
        inputs: vec![1],
        atoms: vec![],
        cases: vec![
            probe(false, "", false),
            probe(true, "", true),
            probe(false, "abc", true),
        ],
    };
    let input = db
        .start_project(
            task,
            vec![EditRange {
                id: 1,
                start: 2,
                end: 2,
            }],
        )
        .unwrap()
        .unwrap();
    (db, input)
}

fn reply(binding: &str, legacy: &str) -> Value {
    json!({
        "binding":binding,
        "before":{"status":"ok","values":["true","true","true"]},
        "after":{"status":"ok","values":["false",legacy,"true"]},
    })
}

struct Simulated<'a> {
    auth: Authority,
    input: &'a FrozenTask,
    calls: usize,
}

impl Host for Simulated<'_> {
    fn authority(&self) -> Authority {
        self.auth.clone()
    }
    fn now_ms(&self) -> Millis {
        now()
    }
    fn infer(&mut self, _: &Ticket, request: Request) -> Result<Response> {
        let output = match request.input {
            Input::Plan => Output::Plan("核对新旧接口".into()),
            Input::Execute { .. } => Output::Artifact(A.into()),
            Input::Test { .. } => Output::Tests("建议核对留空行为".into()),
            Input::Review { submission, .. } => Output::Review(coding::review(
                "通过，符合要求。",
                &submission,
                &request.criteria,
            )?),
            Input::Repair {
                candidate, fixes, ..
            } => {
                assert_eq!(candidate.artifact, A);
                assert!(fixes.values().any(|s| s.contains("case2 expected true")));
                Output::Artifact(B.into())
            }
            _ => panic!("unexpected inference"),
        };
        Ok(Response {
            output,
            usage: None,
        })
    }
    fn verify_tests(&mut self, candidate: &Candidate) -> Result<TestReport> {
        let project = self.input.project.as_ref().unwrap();
        let task = &self.input.task;
        let report = project::verify(candidate, project, &task.required);
        assert_eq!(report.failures, 0, "both edits pass the static checks");
        let legacy = match (self.calls, candidate.artifact.as_str()) {
            (0, A) => "false",
            (1, B) => "true",
            _ => panic!("unexpected candidate"),
        };
        self.calls += 1;
        let binding = digest(&(task, &report.candidate_digest));
        merge(report, &task.cases, &binding, &reply(&binding, legacy))
    }
}

fn simulate(input: &FrozenTask) -> ReviewLoop {
    let (spec, auth, budget) = spec(input);
    let key = spec.key.clone();
    let mut store = Store::memory("personal").unwrap();
    store.ensure_local_space(&key.space_id).unwrap();
    start(&mut store, spec, Some(budget), &auth).unwrap();
    let mut host = Simulated {
        auth,
        input,
        calls: 0,
    };
    let job = run(&mut store, &key, &mut host).unwrap();
    assert_eq!(host.calls, job.history.len());
    job
}

#[test]
fn simulated_regression_blocks_delivery_despite_positive_model_review() {
    let (mut db, input) = setup(0);
    let job = simulate(&input);
    assert_eq!(job.outcome, Outcome::Rejected);
    let first = &job.history[0];
    assert_eq!(first.review.items[0].assessment, Assessment::Satisfied);
    assert_eq!(first.review.disposition, Disposition::RequestChanges);
    assert_eq!(first.submission.report.failures, 1);
    assert_eq!(first.submission.report.observed["case2"], "false");
    assert!(db.deliver_project(&input, &job, project_patch).is_err());
    let state = db.apply(StudioCommand::State, produce).unwrap();
    assert_eq!(state["mode_tasks"], json!([]));
}

#[test]
fn simulated_repair_reruns_all_frozen_cases_and_only_b_can_be_delivered_once() {
    let (mut db, mut input) = setup(1);
    let job = simulate(&input);
    assert_eq!(job.outcome, Outcome::Accepted);
    assert_eq!(job.history.len(), 2);
    let first = &job.history[0];
    let second = &job.history[1];
    assert_eq!(first.review.disposition, Disposition::RequestChanges);
    assert_eq!(second.review.disposition, Disposition::Approve);
    assert_ne!(
        first.review.candidate_digest,
        second.review.candidate_digest
    );
    assert_ne!(first.review.evidence_digest, second.review.evidence_digest);
    let progress = report(&job, 7);
    for (i, round) in job.history.iter().enumerate() {
        let r = &round.submission.report;
        assert_eq!(r.executed, 11);
        assert_eq!(r.observed["base2"], "true");
        assert_eq!(r.observed["case1"], "false");
        assert_eq!(r.observed["case2"], if i == 0 { "false" } else { "true" });
        assert_eq!(r.observed["case3"], "true");
        let view = &progress["history"][i]["verification"];
        assert_eq!(view["results"].as_array().unwrap().len(), 3);
        assert_eq!(view["results"][1]["passed"], i == 1);
        assert_eq!(view["digest"], r.candidate_digest);
    }
    // A stale receipt, an edited observation and a different manifest must all
    // fail without consuming the real delivery authorization.
    let mut stale = job.clone();
    stale.history[1].submission.report = first.submission.report.clone();
    assert!(db.deliver_project(&input, &stale, project_patch).is_err());
    let mut tampered = job.clone();
    tampered.history[1]
        .submission
        .report
        .observed
        .insert("base1".into(), "false".into());
    assert!(db
        .deliver_project(&input, &tampered, project_patch)
        .is_err());
    input.task.cases[1].args[1] = json!("changed");
    assert!(db.deliver_project(&input, &job, project_patch).is_err());
    input.task.cases[1].args[1] = json!("");
    db.chief_progress(&input.task.key, &progress).unwrap();
    db.deliver_project(&input, &job, project_patch).unwrap();
    assert!(db.deliver_project(&input, &job, project_patch).is_err());
    let state = db.apply(StudioCommand::State, produce).unwrap();
    assert_eq!(state["mode_tasks"].as_array().unwrap().len(), 1);
    assert_eq!(state["mode_tasks"][0]["outcome"], "pending");
    assert_eq!(state["runs"][0]["task"]["cases"], json!(input.task.cases));
    assert_eq!(state["runs"][0]["progress"], progress);
}

#[test]
fn simulated_helper_cannot_reuse_a_binding_or_omit_a_result() {
    let (_, input) = setup(1);
    let candidate = Candidate {
        artifact: B.into(),
        tests: "suggestion".into(),
    };
    let report = project::verify(
        &candidate,
        input.project.as_ref().unwrap(),
        &input.task.required,
    );
    let check = |value: &Value| merge(report.clone(), &input.task.cases, "bound", value);
    assert!(check(&reply("stale", "true")).is_err());
    for side in ["before", "after"] {
        let mut response = reply("bound", "true");
        for invalid in [
            json!(null),
            json!(["false", "true"]),
            json!(["false", true, "true"]),
        ] {
            response[side]["values"] = invalid;
            assert!(check(&response).is_err());
        }
    }
    let mut invalid = reply("bound", "true");
    invalid["after"]["status"] = json!("!compile");
    assert!(check(&invalid).is_err());
    invalid["after"]["values"] = json!(["!skipped", "!skipped", "!skipped"]);
    assert_eq!(check(&invalid).unwrap().failures, 4);
}
