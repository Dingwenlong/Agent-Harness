use agent_kernel::studio::{modes::produce_mode, produce};
use agent_proto::{workspace::*, Error};
use agent_storage::studio::Studio;
use serde_json::{json, Value};

const SOURCE: &str = "export const price = 2;\r\n";

fn fixture() -> Studio {
    let samples = [
        ("price.ts", SOURCE),
        ("long.ts", &"a".repeat(2049)),
        ("long-lines.ts", &"a\n".repeat(81)),
        ("CON.ts", SOURCE),
        ("conflict.ts", "<<<<<<< HEAD\nconst price = 2;"),
    ]
    .into_iter()
    .map(|(name, body)| {
        (
            Product {
                name: name.into(),
                mime: "text/plain".into(),
                bytes: body.as_bytes().to_owned(),
            },
            0.,
            0.,
        )
    })
    .collect();
    Studio::open(":memory:".as_ref(), samples).unwrap()
}

fn task() -> ChiefTask {
    ChiefTask {
        key: "code-frozen-01".into(),
        board: 1,
        revision: 1,
        goal: "改价格为 3".into(),
        required: vec!["price = 3".into()],
        retries: 1,
        max_chars: None,
        cases: vec![],
        inputs: vec![1],
        atoms: vec![],
    }
}

fn state(db: &mut Studio) -> Value {
    db.apply(Command::State, produce).unwrap()
}

#[test]
fn requires_one_safe_scoped_snapshot_and_unforgeable_request_shape() {
    let mut db = fixture();
    let before = state(&mut db);
    for inputs in [
        vec![],
        vec![1, 1],
        vec![1, 2],
        vec![2],
        vec![3],
        vec![4],
        vec![5],
        vec![50],
    ] {
        let t = ChiefTask { inputs, ..task() };
        assert!(db.start_code(t).is_err());
    }
    assert!(db
        .start_code(ChiefTask {
            max_chars: Some(10),
            ..task()
        })
        .is_err());
    assert!(db
        .start_code(ChiefTask {
            atoms: vec![42],
            ..task()
        })
        .is_err());
    assert!(db
        .start_code(ChiefTask {
            revision: 2,
            ..task()
        })
        .is_err());
    let mut cmd = json!({"op":"code_start","task":task()});
    cmd["task"]["candidate"] = json!("export const price = 3;");
    assert!(serde_json::from_value::<Command>(cmd).is_err());
    assert_eq!(before, state(&mut db));
}

#[test]
fn code_operation_replay_is_scoped_to_the_original_mode_and_inputs() {
    let mut db = fixture();
    let input = db.start_code(task()).unwrap().unwrap();
    assert_eq!(input.code.as_ref().unwrap().text.as_deref(), Some(SOURCE));
    assert_eq!(input.sources.len(), 2);
    assert!(db.start_code(task()).unwrap().is_none());
    assert!(matches!(db.start_chief(task()), Err(Error::Stale)));
    assert!(matches!(
        db.start_code(ChiefTask {
            goal: "改成 4".into(),
            ..task()
        }),
        Err(Error::Stale)
    ));
    assert!(db
        .apply_mode(
            Command::ModePreview {
                draft: ModeDraft {
                    key: task().key,
                    board: 1,
                    revision: 1,
                    task_mode: TaskMode::Coding,
                    action: ModeAction::Review,
                    title: "复核".into(),
                    inputs: vec![1],
                    atoms: vec![],
                    after: None,
                }
            },
            produce_mode
        )
        .is_err());
    assert!(db
        .apply(
            Command::Run {
                key: task().key,
                board: 1,
                revision: 1,
                kind: Work::Todo,
                title: "旁路".into(),
                inputs: vec![1],
                atoms: vec![],
                after: None,
            },
            produce
        )
        .is_err());
    db.apply(
        Command::Save {
            board: 1,
            revision: 1,
            scene: Scene::default(),
        },
        produce,
    )
    .unwrap();
    db.recover_chief().unwrap();
    assert!(db.start_code(task()).unwrap().is_none());
    assert!(db
        .start_code(ChiefTask {
            revision: 2,
            key: "another-op".into(),
            ..task()
        })
        .is_err());
    let s = state(&mut db);
    assert_eq!(s["runs"].as_array().unwrap().len(), 1);
    assert_eq!(s["runs"][0]["coding"], true);
    assert_eq!(s["runs"][0]["state"], "interrupted");
    assert!(s["runs"][0]["mode_task"].is_null());
    assert_eq!(s["jobs"], json!([]));
    assert_eq!(s["mode_tasks"], json!([]));
}

#[test]
fn legacy_output_on_the_board_is_not_a_code_source() {
    let mut db = fixture();
    let s = db
        .apply(
            Command::Run {
                key: "legacy-run".into(),
                board: 1,
                revision: 1,
                kind: Work::Brief,
                title: "report".into(),
                inputs: vec![1],
                atoms: vec![],
                after: None,
            },
            produce,
        )
        .unwrap();
    let out = s["jobs"][0]["output"].as_i64().unwrap();
    let rev = s["boards"][0]["revision"].as_i64().unwrap();
    assert!(matches!(
        db.start_code(ChiefTask {
            inputs: vec![out],
            revision: rev,
            ..task()
        }),
        Err(Error::Denied)
    ));
    assert!(matches!(
        db.start_code(ChiefTask {
            key: "legacy-run".into(),
            revision: rev,
            ..task()
        }),
        Err(Error::Stale)
    ));
    assert_eq!(state(&mut db)["runs"], json!([]));
}

#[test]
fn only_selected_approved_knowledge_is_included() {
    let mut db = fixture();
    let item = Command::Propose {
        board: 1,
        draft: AtomDraft {
            name: "金额".into(),
            kind: AtomKind::Rule,
            aliases: vec![],
            body: "金额必须为正".into(),
            source: 1,
            quote: "price = 2".into(),
            previous: None,
            requires: None,
        },
    };
    db.apply(item, produce).unwrap();
    let t = ChiefTask {
        atoms: vec![1],
        ..task()
    };
    assert!(matches!(db.start_code(t.clone()), Err(Error::Denied)));
    db.apply(
        Command::ReviewAtom {
            board: 1,
            id: 1,
            decision: AtomDecision::Approve,
        },
        produce,
    )
    .unwrap();
    let input = db.start_code(t).unwrap().unwrap();
    assert!(input.context.contains("金额必须为正"));
    assert_eq!(input.sources.len(), 3);
    db.close_chief(&input.task.key, "cancelled", "停止")
        .unwrap();
    let other = db
        .start_code(ChiefTask {
            key: "another-op".into(),
            ..task()
        })
        .unwrap()
        .unwrap();
    assert!(!other.context.contains("金额必须为正"));
    assert_eq!(other.sources.len(), 2);
}
