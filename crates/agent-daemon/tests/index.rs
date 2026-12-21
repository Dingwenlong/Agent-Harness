use agent_kernel::studio::{modes::project::project_patch, produce};
use agent_proto::{sha256, workspace::*, Error};
use agent_storage::studio::Studio;
use serde_json::{json, Value};

fn indexed(path: &str, text: &str) -> Value {
    json!({"path":path,"text":text,"hash":sha256(text.as_bytes())})
}

fn import(files: Value) -> Command {
    serde_json::from_value(json!({
        "op":"index_import","board":1,"revision":1,"files":files
    }))
    .unwrap()
}

fn board(x: f64) -> Studio {
    Studio::open(
        ":memory:".as_ref(),
        vec![(
            Product {
                name: "preserve.txt".into(),
                mime: "text/plain".into(),
                bytes: b"preserve".to_vec(),
            },
            x,
            15.,
        )],
    )
    .unwrap()
}

fn task(inputs: Vec<i64>) -> ChiefTask {
    ChiefTask {
        key: "index-test".into(),
        board: 1,
        revision: 2,
        goal: "修改价格".into(),
        required: vec![],
        retries: 0,
        max_chars: None,
        cases: vec![],
        inputs,
        atoms: vec![],
    }
}

#[test]
fn batch_is_one_revision_preserving_existing_nodes_paths_order_and_bytes() {
    let mut db = board(20.);
    let source = "\u{feff}const 价格 = 1;\r\n";
    let files = json!([indexed("src/a.ts", source), indexed("参考/a.ts", "y\n")]);
    let result = db.apply(import(files.clone()), produce).unwrap();
    assert_eq!(result["ids"], json!([2, 3]));
    let board = &result["boards"][0];
    assert_eq!(board["revision"], 2);
    assert_eq!(
        board["scene"]["nodes"],
        json!([
            {"id":1,"x":20.0,"y":15.0},
            {"id":2,"x":375.0,"y":0.0},
            {"id":3,"x":375.0,"y":270.0}
        ])
    );
    assert_eq!(result["assets"][1]["hash"], sha256(source.as_bytes()));
    assert_eq!(result["assets"][1]["name"], "src/a.ts");
    assert_eq!(result["assets"][0]["name"], "参考/a.ts");
    assert_eq!(result["assets"][1]["excerpt"], source);
    assert_eq!(result["jobs"], json!([]));
    let state = db.apply(Command::State, produce).unwrap();
    assert!(matches!(
        db.apply(import(files), produce),
        Err(Error::Stale)
    ));
    assert_eq!(db.apply(Command::State, produce).unwrap(), state);
}

#[test]
fn bad_batches_and_ordinary_commands_cannot_create_path_labels() {
    let mut db = board(20.);
    let before = db.apply(Command::State, produce).unwrap();
    let ok = indexed("src/a.ts", "yes");
    for path in [
        "",
        "/a",
        "src//a",
        "./a",
        "src/../a",
        "src/./a",
        "src/",
        "x\\a",
        "C:/a",
        "src/a:ads",
        "src/.git/config",
        ".hidden/file",
        "src/.env",
        "A./b",
        "src /x",
        "COM1.js",
        "src/lpt¹.h",
        "aux/a",
        "src/PRN",
        "src/nul .ts",
        "src/\nfile",
        "SRC/a.ts",
        "src/a.ts/child",
        "SRC",
    ] {
        assert!(
            db.apply(import(json!([ok, indexed(path, "x")])), produce)
                .is_err(),
            "{path:?}"
        );
    }
    let mut bad_hash = indexed("other.ts", "original");
    bad_hash["text"] = json!("tampered");
    for batch in [
        json!([]),
        json!([ok, bad_hash]),
        json!([ok, indexed("b.ts", &"x".repeat(128 * 1024 + 1))]),
        json!([ok, indexed("b.ts", &"x\n".repeat(5001))]),
        json!([ok, indexed("b.ts", "bad\0source")]),
        json!([
            ok,
            indexed("b.ts", "a"),
            indexed("c.ts", "a"),
            indexed("d.ts", "a"),
            indexed("e.ts", "a")
        ]),
    ] {
        assert!(db.apply(import(batch), produce).is_err());
    }
    for cmd in [
        Command::Note {
            name: "src/a.ts".into(),
            text: "x".into(),
            previous: None,
            space: None,
        },
        Command::Import {
            name: "src/a.ts".into(),
            mime: "text/plain".into(),
            data: "eA==".into(),
            previous: None,
            space: None,
        },
    ] {
        assert!(db.apply(cmd, produce).is_err());
    }
    assert_eq!(db.apply(Command::State, produce).unwrap(), before);
}

#[test]
fn failing_to_place_cards_after_inserts_rolls_back_every_asset() {
    let mut db = board(1_000_000.);
    let before = db.apply(Command::State, produce).unwrap();
    assert!(db
        .apply(
            import(json!([indexed("a.ts", "a"), indexed("b.ts", "b")])),
            produce
        )
        .is_err());
    assert_eq!(db.apply(Command::State, produce).unwrap(), before);
}

#[test]
fn large_project_uses_bounded_windows_but_renders_at_original_offsets() {
    let mut db = board(0.);
    let source = format!(
        "// outside-target\r\n{}const adjusted = basePrice;\r\nreturn adjusted;\r\n{}",
        "// before\r\n".repeat(3998),
        "// after\r\n".repeat(999)
    );
    let reference = format!(
        "// outside-reference\n{}export const basePrice = 20;\n{}",
        "// other\n".repeat(128),
        "// other\n".repeat(50)
    );
    let files = json!([
        indexed("src/a.ts", &source),
        indexed("lib/a.ts", &reference)
    ]);
    db.apply(import(files), produce).unwrap();
    let f = db
        .start_project(
            task(vec![2, 3]),
            vec![EditRange {
                id: 2,
                start: 4000,
                end: 4001,
            }],
        )
        .unwrap()
        .unwrap();
    assert!(f.context.len() <= 6000);
    assert!(f.context.contains("export const basePrice = 20;"));
    assert!(!f.context.contains("outside-"));
    let project = f.project.unwrap();
    assert_eq!(project.files[0].text.as_deref(), Some(source.as_str()));
    assert_eq!(project.files[1].hash, sha256(reference.as_bytes()));
    let patch = project_patch(
        &project,
        r#"["const adjusted = basePrice + 1;","return adjusted;"]"#,
        &[],
        "price",
    )
    .unwrap();
    let diff = String::from_utf8(patch.product.bytes).unwrap();
    assert!(diff.starts_with("--- a/src/a.ts\n+++ b/src/a.ts\n@@ -3997,7 +3997,7 @@\n"));
    assert!(diff.contains(
        "-const adjusted = basePrice;\r\n+const adjusted = basePrice + 1;\r\n return adjusted;\r\n"
    ));
    assert!(!diff.contains("lib/a.ts"));
}

#[test]
fn deleting_repeated_lines_stays_inside_the_selected_range() {
    let mut db = board(0.);
    db.apply(
        import(json!([indexed("same.ts", &"x\n".repeat(100))])),
        produce,
    )
    .unwrap();
    assert!(matches!(db.start_code(task(vec![2])), Err(Error::Invalid)));
    let f = db
        .start_project(
            task(vec![2]),
            vec![EditRange {
                id: 2,
                start: 50,
                end: 50,
            }],
        )
        .unwrap()
        .unwrap();
    let patch = project_patch(&f.project.unwrap(), r#"[""]"#, &[], "delete").unwrap();
    let diff = String::from_utf8(patch.product.bytes).unwrap();
    assert!(diff.contains("@@ -47,7 +47,6 @@\n x\n x\n x\n-x\n x\n x\n x\n"));
}

#[test]
fn selected_lines_must_fit_after_json_escaping_before_reserving_any_work() {
    let mut db = board(0.);
    db.apply(
        import(json!([indexed("wide.ts", &"\"".repeat(3200))])),
        produce,
    )
    .unwrap();
    assert!(matches!(db.start_code(task(vec![2])), Err(Error::Invalid)));
    let edit = EditRange {
        id: 2,
        start: 1,
        end: 1,
    };
    assert!(matches!(
        db.start_project(task(vec![2]), vec![edit]),
        Err(Error::Budget)
    ));
    assert_eq!(
        db.apply(Command::State, produce).unwrap()["runs"],
        json!([])
    );
}
