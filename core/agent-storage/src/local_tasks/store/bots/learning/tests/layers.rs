use super::*;

const REQUIRED: &str = "required_context_unavailable";

fn query(row: &Value, depth: usize) -> Value {
    let mut layers = [1024, 2048, 2048, 8192];
    layers[depth + 1..].fill(0);
    json!({"action":"memory.explain","domain":"project","budget":{
        "purpose":"local_review","total":16384,"execution":2048,"output":1024,"layers":layers,
        "items":[{"target":row["target"],"revision":row["revision"],"required":true}]
    }})
}

#[test]
fn work07_local_layers_use_only_live_evidence_at_the_requested_depth() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    let active = Arc::new(AtomicBool::new(true));
    db.enable_learning_recall(active.clone()).unwrap();
    let row = local(&mut db, 71);
    let artifact = &row["artifacts"][0];
    let sid = session(O, c.project());
    let permit = cloud::permit(&db.db, O, c.project(), &sid).unwrap();
    cloud::grant(&mut db.db, O, c.project(), &sid, &permit).unwrap();
    let remote = |db: &Store| memory::remote_projection(&db.db, O, c.project(), &sid).unwrap();
    let before = remote(&db);
    let source = save(
        &mut db,
        &c,
        json!({"action":"learning.propose","domain":"project","task":artifact["task"],"expected":0}),
    );
    let note = save(
        &mut db,
        &c,
        json!({"action":"memory.correct","domain":"project","expected":0,
        "source":source["target"],"source_rev":1,"content":"本机偏好","usage":"detail"}),
    );
    let read = |db: &Store, depth| db.learning_read(&c, &query(&note, depth));
    let mut previous = Value::Null;
    for depth in 0..=3 {
        let v = read(&db, depth).unwrap();
        assert_eq!(v["mode"], "full");
        assert_ne!(previous, v["baseline"]);
        previous = v["baseline"].clone();
        let frames = v["frames"].as_array().unwrap();
        assert_eq!(frames.len(), depth + 1);
        let mut left = 16384 - 2048 - 1024;
        for (i, frame) in frames.iter().enumerate() {
            let cost = frame.to_string().len() + if i == 0 { 2 } else { 1 };
            assert_eq!(frame["level"], i);
            assert_eq!(v["coverage"][i], 1);
            assert_eq!(v["bytes"][i], cost);
            assert!(cost <= [1024, 2048, 2048, 8192][i]);
            left -= cost;
        }
        assert_eq!(v["remaining"], left);
        assert_eq!(left + v["frames"].to_string().len(), 16384 - 2048 - 1024);
        assert_eq!(v["frames"].to_string().len(), [85, 153, 255, 434][depth]);
        if depth < 3 {
            assert!(!v.to_string().contains("准备独立复核清单"));
        }
        assert_eq!(frames[0]["body"]["hint"], "本机偏好");
        match depth {
            1 => assert_eq!(frames[1]["body"]["method"], "本机偏好"),
            2 => {
                assert_eq!(frames[2]["body"]["condition"], "local_checklist");
                assert_eq!(frames[2]["body"]["except"], "withdrawn_source");
            }
            3 => {
                assert_eq!(frames[3]["body"]["goal"], "准备独立复核清单");
                assert_eq!(frames[3]["body"]["receipt"], row["evidence"]);
            }
            _ => (),
        }
    }
    let method = db.learning_read(&c, &query(&source, 1)).unwrap();
    assert_eq!(method["frames"][1]["body"]["method"], "checklist");
    assert!(!method["frames"][1]["body"]["steps"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(read(&db, 3).unwrap()["baseline"], previous);
    // A real local cloud grant exists, yet the eligible outbound prompt
    // and even its binding exclude both local text and derived statistics.
    assert!(before.0.is_empty());
    assert_eq!(remote(&db), before);
    let mut wrong = query(&note, 3);
    wrong["budget"]["purpose"] = json!("cloud");
    assert_eq!(db.learning_read(&c, &wrong), Err(INVALID));
    let mut wrong = query(&note, 3);
    wrong["budget"]["items"][0]["revision"] = json!(2);
    assert_eq!(db.learning_read(&c, &wrong), Err(REQUIRED));
    let mut wrong = query(&note, 3);
    wrong["domain"] = json!("session");
    wrong["session"] = json!(session(O, c.project()));
    assert!(db.learning_read(&c, &wrong).is_err());
    let other = "d".repeat(32);
    db.create_space(&other, "隔离项目").unwrap();
    let recipient = db.bot_caller(Some(other), true).unwrap();
    assert!(db.learning_read(&recipient, &query(&note, 3)).is_err());
    let disabled = db.bot_caller(c.space.clone(), false).unwrap();
    assert!(db.learning_read(&disabled, &query(&note, 0)).is_err());
    active.store(false, Ordering::Release);
    let request = Request::parse(&query(&note, 0)).unwrap();
    assert!(matches!(Domain::bind(&db.db, O, &c, &request), Err(DENIED)));
    assert_eq!(read(&db, 0), Err(DENIED));
    active.store(true, Ordering::Release);
    read(&db, 2).unwrap();
    db.outcomes(
        json!({"space":c.space,"action":"withdraw","artifact":artifact["artifact"],
        "version":artifact["version"],"hash":artifact["hash"],"decision":artifact["decision"]}),
    )
    .unwrap();
    // Direct and two-hop hits cannot bypass source revocation, even at L0.
    for selection in [&source, &note] {
        for level in 0..=3 {
            assert_eq!(
                db.learning_read(&c, &query(selection, level)),
                Err(REQUIRED)
            );
        }
    }
}

#[test]
fn work07_reserves_required_frames_before_optional_and_charges_utf8() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    db.enable_learning_recall(Arc::new(AtomicBool::new(true)))
        .unwrap();
    let mut items = vec![];
    let mut first = Value::Null;
    for i in 0..4 {
        let r = save(
            &mut db,
            &c,
            json!({"action":"memory.correct","domain":"project","expected":0,
            "content":format!("🙂「{i}」\n\t\"\\{}", "长".repeat(100))}),
        );
        let q = query(&r, 3);
        let mut item = q["budget"]["items"][0].clone();
        item["required"] = json!(i == 3);
        items.push(item);
        if i == 0 {
            first = q;
        }
    }
    let read = |q: &Value| db.learning_read(&c, q);
    let v = read(&first).unwrap();
    assert_eq!(v["frames"][0]["body"]["shortened"], true);
    let cost = v["bytes"][0].as_u64().unwrap();
    let mut q = first.clone();
    q["budget"]["items"] = json!(items);
    let many = read(&q).unwrap();
    assert_eq!(many["coverage"], json!([4, 2, 1, 1]));
    assert_eq!(many["frames"][3]["index"], 3);
    assert!(many["frames"][0]["body"]["hint"]
        .as_str()
        .unwrap()
        .contains("「3」"));
    let mut stale = q.clone();
    stale["budget"]["items"][0]["revision"] = json!(2);
    assert_eq!(read(&stale), Err(STALE));
    stale["budget"]["items"][3]["revision"] = json!(2);
    assert_eq!(read(&stale), Err(REQUIRED));
    stale["budget"]["items"].as_array_mut().unwrap().reverse();
    assert_eq!(read(&stale), Err(REQUIRED));
    q["budget"]["items"][0]["required"] = json!(true);
    assert_eq!(read(&q), Err(REQUIRED));
    q["budget"]["items"][0]["required"] = json!(false);
    q["budget"]["layers"] = json!([cost, 0, 0, 0]);
    q["budget"]["total"] = json!(3072 + cost);
    assert_eq!(read(&q).unwrap()["remaining"], 0);
    let mut too_small = q.clone();
    too_small["budget"]["total"] = json!(3071 + cost);
    assert_eq!(read(&too_small), Err(REQUIRED));
    q["budget"]["layers"][0] = json!(cost - 1);
    assert_eq!(read(&q), Err(REQUIRED));
    q["budget"]["items"][3]["required"] = json!(false);
    for total in [3072usize, 3073, 3074, 3075] {
        q["budget"]["total"] = json!(total);
        if total < 3074 {
            assert_eq!(read(&q), Err(REQUIRED));
            continue;
        }
        let empty = read(&q).unwrap();
        assert_eq!(empty["frames"], json!([]));
        assert_eq!(empty["coverage"], json!([0, 0, 0, 0]));
        assert_eq!(empty["bytes"], json!([2, 0, 0, 0]));
        assert_eq!(
            empty["remaining"],
            total - 3072 - empty["frames"].to_string().len()
        );
    }
    q["budget"]["layers"][0] = json!(1);
    assert_eq!(read(&q), Err(REQUIRED));
    q["budget"]["layers"][0] = json!(2);
    assert_eq!(read(&q).unwrap()["remaining"], 1);
    q["budget"]["layers"] = json!([1024, 0, 0, 8192]);
    assert_eq!(read(&q), Err(INVALID));
    first["budget"]["items"][0]["target"] = json!("0".repeat(32));
    assert_eq!(read(&first), Err(INVALID));
}

#[test]
fn work07_memory_correct_preserves_only_disclosable_notes() {
    let dir = Managed::new();
    let (mut db, c) = open(&dir, true);
    db.enable_learning_recall(Arc::new(AtomicBool::new(true)))
        .unwrap();
    let correct = |content: &str| json!({"action":"memory.correct","domain":"project","expected":0,"content":content});
    let body = "记录\n\t🐱".to_owned() + &"文".repeat(507);
    assert_eq!(body.chars().count(), 512);
    let note = save(&mut db, &c, correct(&body));
    for bad in [
        "a\u{061c}b",
        "a\u{200f}b",
        "a\u{202e}b",
        "a\u{2066}b",
        "\u{feff}",
        "a\r\nb",
        "a\u{0085}b",
        &(body.clone() + "x"),
    ] {
        let mut edit = correct(bad);
        edit["expected"] = json!(1);
        edit["target"] = note["target"].clone();
        assert!(matches!(
            db.learning_prepare(&c, &nonce().unwrap()[..32], &edit, NOW),
            Err(INVALID)
        ));
    }
    let read = db.learning_read(&c, &query(&note, 3)).unwrap();
    assert_eq!(read["frames"][3]["body"]["original"], body);
}

#[test]
fn work07_strict_local_only_request_never_falls_back_to_the_list() {
    let q = query(&json!({"target":"a".repeat(64),"revision":1}), 0);
    assert!(Request::parse(&q).is_ok());
    #[derive(Deserialize)]
    struct Cases {
        forbidden: Vec<[char; 2]>,
        extra: Vec<String>,
        blank: Vec<String>,
        pair: String,
        max_utf16: usize,
    }
    let cases: Cases = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/regression/disclosure.json"
    )))
    .unwrap();
    let limit = cases.pair.repeat(cases.max_utf16 / 2);
    let invalid = cases
        .forbidden
        .into_iter()
        .flat_map(|[a, b]| a..=b)
        .map(|c| c.to_string())
        .chain(cases.extra)
        .chain(cases.blank)
        .chain([limit.clone(), limit + "x"]);
    for dirty in invalid {
        let mut bad = q.clone();
        bad["budget"]["items"][0]["target"] = json!(format!("{}{dirty}", "a".repeat(63)));
        assert!(Request::parse(&bad).is_err());
    }
    for (name, value) in [
        ("recipient", json!("cloud")),
        ("action", json!("memory.list")),
        ("budget", Value::Null),
        ("target", json!("b".repeat(64))),
    ] {
        let mut bad = q.clone();
        bad[name] = value;
        assert!(Request::parse(&bad).is_err());
    }
}
