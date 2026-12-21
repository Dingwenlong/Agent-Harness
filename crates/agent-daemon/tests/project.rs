use agent_kernel::studio::produce;
use agent_proto::{workspace::*, Error};
use agent_storage::studio::Studio;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

struct TestDb(PathBuf);

impl TestDb {
    fn create() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("harness-project-{}-{stamp}.db", std::process::id()));
        std::fs::File::create_new(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).unwrap();
    }
}

fn files() -> Vec<(Product, f64, f64)> {
    [
        (
            "price.ts",
            "export const price = 2;\r\nexport const tax = 1;\r\n",
        ),
        ("invoice.ts", "export const total = 3;\n"),
        ("reference.ts", "export const discount = 0;\n"),
        ("private.ts", "export const unrelated = 10;\n"),
        ("extra.ts", "export const spare = 0;\n"),
    ]
    .into_iter()
    .map(|(name, text)| {
        (
            Product {
                name: name.into(),
                mime: "text/plain".into(),
                bytes: text.as_bytes().to_vec(),
            },
            0.,
            0.,
        )
    })
    .collect()
}

fn task() -> ChiefTask {
    ChiefTask {
        key: "project-001".into(),
        board: 1,
        revision: 1,
        goal: "同步修改单价与合计".into(),
        required: vec!["price = 3".into(), "total = 4".into()],
        retries: 1,
        max_chars: None,
        cases: vec![],
        inputs: vec![1, 2, 3],
        atoms: vec![],
    }
}

fn probe() -> Probe {
    Probe {
        file: 3,
        symbol: "quote".into(),
        args: vec![json!(2)],
        expected: json!(6),
    }
}

fn span(id: i64, start: usize, end: usize) -> EditRange {
    EditRange { id, start, end }
}

fn targets() -> Vec<EditRange> {
    vec![span(1, 1, 2), span(2, 1, 1)]
}

fn state(db: &mut Studio) -> Value {
    db.apply(Command::State, produce).unwrap()
}

#[test]
fn probe_manifest_is_data_only_and_restricted_to_selected_modules() {
    let mut db = Studio::open(":memory:".as_ref(), files()).unwrap();
    let with = |cases| ChiefTask { cases, ..task() };
    let mut bad = json!(probe());
    bad["observed"] = json!(6);
    assert!(serde_json::from_value::<Probe>(bad).is_err());
    for file in [0, 4, 99] {
        assert!(db
            .start_project(with(vec![Probe { file, ..probe() }]), targets())
            .is_err());
    }
    for symbol in [
        "",
        "get()",
        "0run",
        "obj.fn",
        "__proto__",
        "constructor",
        "prototype",
        &"a".repeat(49),
    ] {
        let p = Probe {
            symbol: symbol.into(),
            ..probe()
        };
        assert!(db.start_project(with(vec![p]), targets()).is_err());
    }
    for invalid in [
        json!([]),
        json!({}),
        json!(1.25),
        json!(2_147_483_648_i64),
        json!("x".repeat(65)),
        json!("line\nbreak"),
        json!("a\u{202e}"),
        json!("<|token"),
    ] {
        let arg = Probe {
            args: vec![invalid.clone()],
            ..probe()
        };
        let expected = Probe {
            expected: invalid,
            ..probe()
        };
        for p in [arg, expected] {
            assert!(db.start_project(with(vec![p]), targets()).is_err());
        }
    }
    let many = (1..=5)
        .map(|i| Probe {
            args: vec![json!(i)],
            ..probe()
        })
        .collect();
    for cases in [
        many,
        vec![
            probe(),
            Probe {
                expected: json!(9),
                ..probe()
            },
        ],
        vec![Probe {
            args: vec![Value::Null; 5],
            ..probe()
        }],
    ] {
        assert!(db.start_project(with(cases), targets()).is_err());
    }
    let mut single = with(vec![probe()]);
    single.inputs = vec![3];
    assert!(db.start_code(single.clone()).is_err());
    assert!(db.start_chief(single).is_err());
    assert_eq!(state(&mut db)["runs"], json!([]));
}

#[test]
fn probes_refuse_non_script_and_ambiguous_reference_files() {
    for name in ["data.json", "app.d.ts", "PRICE.js"] {
        let mut sample = files();
        sample[2].0.name = name.into();
        let mut db = Studio::open(":memory:".as_ref(), sample).unwrap();
        let mut request = task();
        request.cases.push(Probe { file: 1, ..probe() });
        assert!(db.start_project(request, targets()).is_err());
        // The same source may still be used as plain text.
        assert!(db.start_project(task(), targets()).unwrap().is_some());
    }
}

#[test]
fn replay_and_restart_pin_the_full_probe_manifest_without_changing_legacy_json() {
    let path = TestDb::create();
    let mut db = Studio::open(&path.0, files()).unwrap();
    let legacy = json!(task());
    assert!(legacy.get("cases").is_none());
    let mut original: ChiefTask = serde_json::from_value(legacy).unwrap();
    original.cases = vec![
        probe(),
        Probe {
            args: vec![
                Value::Null,
                json!(false),
                json!(i32::MIN),
                json!("中文".repeat(32)),
            ],
            expected: json!("6"),
            ..probe()
        },
    ];
    let frozen = db
        .start_project(original.clone(), targets())
        .unwrap()
        .unwrap();
    assert_eq!(json!(frozen.task.cases), json!(original.cases));
    for replacement in [
        Probe { file: 1, ..probe() },
        Probe {
            args: vec![json!("2")],
            ..probe()
        },
        Probe {
            symbol: "other".into(),
            ..probe()
        },
        Probe {
            expected: json!("6"),
            ..probe()
        },
    ] {
        let mut changed = original.clone();
        changed.cases[0] = replacement;
        assert!(matches!(
            db.start_project(changed, targets()),
            Err(Error::Stale)
        ));
    }
    assert!(matches!(
        db.start_project(task(), targets()),
        Err(Error::Stale)
    ));
    drop(db);
    let mut db = Studio::open(&path.0, vec![]).unwrap();
    db.recover_chief().unwrap();
    assert!(db
        .start_project(original.clone(), targets())
        .unwrap()
        .is_none());
    let snapshot = state(&mut db);
    assert_eq!(snapshot["runs"][0]["task"], json!(original));
    assert_eq!(snapshot["runs"][0]["state"], "interrupted");
    assert_eq!(snapshot["mode_tasks"], json!([]));
}

#[test]
fn rejects_out_of_scope_ranges_and_invalid_input_sets_before_reserving_work() {
    let mut db = Studio::open(":memory:".as_ref(), files()).unwrap();
    let before = state(&mut db);
    for invalid in [
        vec![],
        vec![span(1, 0, 2)],
        vec![span(1, 1, 3)],
        vec![span(1, 2, 1)],
        vec![span(4, 1, 1)],
        vec![span(1, 1, 1), span(1, 2, 2)],
        vec![span(2, 1, 1), span(1, 1, 2)],
    ] {
        assert!(db.start_project(task(), invalid).is_err());
    }
    for inputs in [vec![], vec![1, 1, 2], vec![1, 2, 3, 4, 5], vec![1, 2, 999]] {
        assert!(db
            .start_project(ChiefTask { inputs, ..task() }, targets())
            .is_err());
    }
    assert!(db
        .start_project(
            ChiefTask {
                max_chars: Some(50),
                ..task()
            },
            targets()
        )
        .is_err());
    assert!(db
        .start_project(
            ChiefTask {
                revision: 2,
                ..task()
            },
            targets()
        )
        .is_err());
    assert_eq!(state(&mut db), before);
}

#[test]
fn read_only_references_need_the_same_origin_and_board_authority_as_targets() {
    let mut db = Studio::open(":memory:".as_ref(), files()).unwrap();
    let note = db
        .apply(
            Command::Note {
                name: "outside.ts".into(),
                text: "outside".into(),
                previous: None,
                space: None,
            },
            produce,
        )
        .unwrap();
    let with_reference = |id, revision| ChiefTask {
        inputs: vec![1, 2, id],
        revision,
        ..task()
    };
    let outside = note["result"].as_i64().unwrap();
    assert!(matches!(
        db.start_project(with_reference(outside, 1), targets()),
        Err(Error::Denied)
    ));
    let old = db
        .apply(
            Command::Run {
                key: "older-task".into(),
                board: 1,
                revision: 1,
                title: "汇总".into(),
                inputs: vec![1],
                kind: Work::Brief,
                atoms: vec![],
                after: None,
            },
            produce,
        )
        .unwrap();
    let output = old["jobs"][0]["output"].as_i64().unwrap();
    let revision = old["boards"][0]["revision"].as_i64().unwrap();
    assert!(matches!(
        db.start_project(with_reference(output, revision), targets()),
        Err(Error::Denied)
    ));
    assert_eq!(state(&mut db)["runs"], json!([]));
}

#[test]
fn interrupted_project_keeps_scope_but_never_replays_or_switches_modes() {
    let path = TestDb::create();
    let mut db = Studio::open(&path.0, files()).unwrap();
    let input = db.start_project(task(), targets()).unwrap().unwrap();
    assert!(input.code.is_none());
    let project = input.project.as_ref().unwrap();
    assert_eq!(project.targets, targets());
    assert_eq!(
        project.files.iter().map(|m| m.id).collect::<Vec<_>>(),
        task().inputs
    );
    assert_eq!(input.sources.len(), 4);
    assert!(input.context.contains("discount"));
    assert!(!input.context.contains("unrelated"));
    assert!(db.start_project(task(), targets()).unwrap().is_none());
    assert!(matches!(
        db.start_project(task(), vec![span(1, 1, 1)]),
        Err(Error::Stale)
    ));
    assert!(matches!(
        db.start_project(
            ChiefTask {
                inputs: vec![1, 2],
                ..task()
            },
            targets()
        ),
        Err(Error::Stale)
    ));
    assert!(matches!(db.start_code(task()), Err(Error::Stale)));
    assert!(matches!(db.start_chief(task()), Err(Error::Stale)));
    db.apply(
        Command::Save {
            board: 1,
            revision: 1,
            scene: Scene::default(),
        },
        produce,
    )
    .unwrap();
    drop(db);
    let mut db = Studio::open(&path.0, vec![]).unwrap();
    db.recover_chief().unwrap();
    assert!(db.start_project(task(), targets()).unwrap().is_none());
    let snapshot = state(&mut db);
    let runs = snapshot["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["coding"], true);
    assert_eq!(runs[0]["targets"], json!(targets()));
    assert_eq!(runs[0]["task"], json!(task()));
    assert_eq!(runs[0]["state"], "interrupted");
    assert!(runs[0]["mode_task"].is_null());
    assert_eq!(snapshot["jobs"], json!([]));
    assert_eq!(snapshot["mode_tasks"], json!([]));
}

#[test]
fn line_and_project_requests_are_distinct_even_for_identical_single_inputs() {
    let mut db = Studio::open(":memory:".as_ref(), files()).unwrap();
    let t = ChiefTask {
        inputs: vec![1],
        ..task()
    };
    db.start_code(t.clone()).unwrap().unwrap();
    db.close_chief(&t.key, "cancelled", "停止").unwrap();
    assert!(matches!(
        db.start_project(t.clone(), vec![span(1, 1, 1)]),
        Err(Error::Stale)
    ));
    assert_eq!(state(&mut db)["runs"][0]["targets"], json!([]));

    let mut next = t;
    next.key = "project-002".into();
    db.start_project(next.clone(), vec![span(1, 1, 1)])
        .unwrap()
        .unwrap();
    db.cancel_chief(&next.key).unwrap();
    db.close_chief(&next.key, "failed", "操作停止").unwrap();
    assert!(matches!(db.start_code(next.clone()), Err(Error::Stale)));
    let snapshot = state(&mut db);
    let run = snapshot["runs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["task"]["key"] == next.key)
        .unwrap();
    assert_eq!(run["state"], "cancelled");
    assert_eq!(run["targets"], json!([span(1, 1, 1)]));
    assert!(snapshot["mode_tasks"].as_array().unwrap().is_empty());
}

#[test]
fn all_selected_files_count_toward_the_shared_context_limit() {
    let mut sample = files();
    for (p, ..) in sample.iter_mut().take(3) {
        p.bytes = vec![b'a'; 2000];
    }
    let mut db = Studio::open(":memory:".as_ref(), sample).unwrap();
    assert!(matches!(
        db.start_project(task(), vec![span(1, 1, 1)]),
        Err(Error::Budget)
    ));
    assert_eq!(state(&mut db)["runs"], json!([]));
}
