use super::super::tests::Profile;
use super::*;

const HOME: &str = "00000000000000000000000000000001";
const OTHER: &str = "00000000000000000000000000000002";

fn page(p: &Profile) -> Snapshot {
    let Probe::Open(c, library) = probe(&p.0) else {
        panic!("missing reader")
    };
    assert!(bound(&p.0, &c, &library));
    let tx = c.unchecked_transaction().unwrap();
    let result = read(&tx, HOME).unwrap();
    tx.commit().unwrap();
    assert!(bound(&p.0, &c, &library));
    result
}

#[test]
fn probe_is_read_only_and_never_falls_back_after_cutover() {
    let p = Profile::new();
    assert!(absent(&p.0));
    assert!(matches!(probe(&p.0), Probe::Absent));
    assert_eq!(fs::read_dir(&p.0).unwrap().count(), 0);
    for ext in SIDES {
        let path = p.0.join(format!("{LEGACY}{ext}"));
        fs::write(&path, b"orphan").unwrap();
        assert!(!absent(&p.0));
        assert!(matches!(probe(&p.0), Probe::Unavailable));
        fs::remove_file(&path).unwrap();
    }
    drop(p.seed());
    let Probe::Open(c, library) = probe(&p.0) else {
        panic!()
    };
    assert!(c.is_readonly(rusqlite::DatabaseName::Main).unwrap());
    for (name, n) in [
        ("query_only", 1),
        ("busy_timeout", 100),
        ("trusted_schema", 0),
    ] {
        let actual: i64 = c.pragma_query_value(None, name, |r| r.get(0)).unwrap();
        assert_eq!(actual, n);
    }
    assert!(!p.0.join(CURRENT).exists());
    drop(p.active().unwrap());
    assert!(!bound(&p.0, &c, &library));
    drop(c);
    let Probe::Open(current, key) = probe(&p.0) else {
        panic!()
    };
    assert_eq!(key, library);
    let seal = p.0.join(RECEIPT).join(IDENTITY);
    fs::write(&seal, "0".repeat(64)).unwrap();
    assert!(!bound(&p.0, &current, &key));
    assert!(matches!(probe(&p.0), Probe::Unavailable));
    fs::remove_file(&seal).unwrap();
    fs::remove_dir(p.0.join(RECEIPT)).unwrap();
    assert!(matches!(probe(&p.0), Probe::Unavailable));
    assert!(!p.0.join(RECEIPT).exists());
}

#[test]
fn exclusive_lock_and_alias_are_not_absence() {
    let p = Profile::new();
    drop(p.seed());
    let writer = Connection::open(p.legacy()).unwrap();
    writer
        .execute_batch("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE;")
        .unwrap();
    assert!(matches!(probe(&p.0), Probe::Unavailable));
    writer.execute_batch("ROLLBACK").unwrap();
    drop(writer);
    assert!(matches!(probe(&p.0), Probe::Open(..)));
    fs::hard_link(p.legacy(), p.0.join("moved")).unwrap();
    assert!(matches!(probe(&p.0), Probe::Unavailable));
}

#[test]
fn board_scope_requires_verified_schema_and_successful_reads() {
    let p = Profile::new();
    let studio = p.seed();
    let c = &studio.0;
    assert_eq!(page(&p).boards[&1].0, HOME);
    c.execute("INSERT INTO board_spaces VALUES (1,?)", [OTHER])
        .unwrap();
    assert_eq!(page(&p).boards[&1].0, OTHER);
    c.execute("UPDATE board_spaces SET space_id=?", ["!".repeat(32)])
        .unwrap();
    assert!(read(c, HOME).is_err());
    c.execute_batch(
        "DROP TABLE board_spaces; CREATE TABLE board_spaces(board INTEGER,space_id TEXT)",
    )
    .unwrap();
    assert!(matches!(probe(&p.0), Probe::Unavailable));
    assert!(read(c, HOME).is_err());
    c.execute_batch("DROP TABLE board_spaces; DROP TABLE asset_spaces; DROP TABLE job_plugins;")
        .unwrap();
    assert_eq!(page(&p).boards[&1].0, HOME);
}

fn output(c: &Connection) -> i64 {
    put(
        c,
        Product {
            name: "plan.md".into(),
            mime: "text/markdown".into(),
            bytes: b"ok".to_vec(),
        },
        "output",
        None,
    )
    .unwrap()
}

fn mode(c: &Connection, id: i64, state: &str, inputs: &[i64]) -> i64 {
    let out = output(c);
    c.execute(
        "INSERT INTO mode_tasks(id,operation,fingerprint,preview_digest,board,board_revision,
        task_mode,action,title,manifest,evidence,output)
        VALUES(?1,?2,?3,?3,1,1,'work','report','report',?4,?5,?6)",
        params![
            id,
            format!("operation-{id}"),
            "f".repeat(64),
            json!({"profile_revision":1,"inputs":inputs,"atoms":[]}).to_string(),
            json!({"hash":sha256(b"ok"),"covered":inputs.len(),"total":inputs.len()}).to_string(),
            out
        ],
    )
    .unwrap();
    c.execute(
        "INSERT INTO mode_decisions(task,revision,outcome) VALUES(?,1,?)",
        params![id, state],
    )
    .unwrap();
    out
}

fn job(c: &Connection, id: i64, state: &str, out: Option<i64>) {
    c.execute("INSERT INTO jobs(id,operation,fingerprint,board,board_revision,kind,title,inputs,output,state)
        VALUES(?,?,'x',1,1,'inspect','job','[1]',?,?)",params![id,format!("inspect-{id}"),out,state]).unwrap();
}

fn run(c: &Connection, key: &str, state: &str, job: Option<i64>) {
    c.execute(
        "INSERT INTO chief_runs(operation,fingerprint,board,task,state,summary,job)
        VALUES(?,'x',1,?,?,'{}',?)",
        params![
            key,
            json!({"board":1,"key":key,"goal":"goal\n【本机工具反馈】hidden"}).to_string(),
            state,
            job
        ],
    )
    .unwrap();
}

fn find<'a>(s: &'a Snapshot, id: &str) -> &'a Value {
    s.rows.iter().find(|r| r["id"] == id).unwrap()
}

#[test]
fn mode_groups_use_latest_decision_and_never_conflate_partial_with_approval() {
    let p = Profile::new();
    let studio = p.seed();
    let c = &studio.0;
    let outcomes = [
        "pending", "blocked", "stale", "accepted", "rejected", "revoked", "partial",
    ];
    for (i, status) in outcomes.iter().enumerate() {
        mode(c, i as i64 + 1, status, &[1]);
    }
    c.execute_batch("INSERT INTO mode_decisions VALUES(4,2,'revoked',9999)")
        .unwrap();
    let snapshot = page(&p);
    assert!(!snapshot.partial);
    assert_eq!(snapshot.rows.len(), 7);
    for (i, expected) in [
        "acceptance",
        "attention",
        "attention",
        "ended",
        "ended",
        "ended",
        "ended",
    ]
    .iter()
    .enumerate()
    {
        let row = find(&snapshot, &format!("mode:{}", i + 1));
        assert_eq!(row["group"], *expected);
        assert_eq!(
            row["legacyStatus"],
            if i == 3 { "revoked" } else { outcomes[i] }
        );
    }
    assert_eq!(find(&snapshot, "mode:4")["withdrawn"], true);
    assert_eq!(find(&snapshot, "mode:3")["invalidated"], true);
    assert_eq!(find(&snapshot, "mode:7")["stage"], "partial");
}

#[test]
fn linked_runs_use_the_job_once_and_round_sources_are_typed_and_pinned() {
    let p = Profile::new();
    let studio = p.seed();
    let c = &studio.0;
    let report = mode(c, 1, "accepted", &[1]);
    let inspect = output(c);
    job(c, 1, "accepted", Some(inspect));
    c.execute(
        "INSERT INTO job_plugins VALUES(1,?)",
        [
            json!({"tool":"harness.asset-inspector.inspect","task_mode":"work","board":1})
                .to_string(),
        ],
    )
    .unwrap();
    let r = format!("wp2-r1-b1-o{report}");
    let i = format!("wp2-i1-b1-o{inspect}");
    let keys = [
        r.as_str(),
        i.as_str(),
        "wp2-r1-b2-o2",
        "wp2-bad",
        "wp2-r01-b1-o2",
        "unrelated",
    ];
    for (idx, key) in keys.iter().enumerate() {
        let id = idx as i64 + 2;
        job(
            c,
            id,
            if idx == 3 { "accepted" } else { "pending" },
            Some(output(c)),
        );
        run(c, key, "delivered", Some(id));
    }
    job(c, 8, "pending", None);
    c.execute("UPDATE jobs SET dependency=2 WHERE id=8", [])
        .unwrap();
    job(c, 9, "pending", None);
    let initial = page(&p);
    assert_eq!(initial.rows.len(), 10);
    assert!(!initial.partial);
    for key in [&r, &i] {
        let row = find(&initial, key);
        assert_eq!(row["title"], "goal");
        assert_eq!(row["group"], "acceptance");
        assert_eq!(row["invalidated"], false);
    }
    assert_eq!(find(&initial, keys[2])["stage"], "invalidated");
    assert_eq!(find(&initial, keys[3])["group"], "ended");
    assert_eq!(find(&initial, keys[3])["invalidated"], true);
    assert_eq!(find(&initial, keys[4])["invalidated"], true);
    assert_eq!(find(&initial, keys[5])["invalidated"], false);
    assert_eq!(find(&initial, "job:8")["stage"], "blocked");
    assert_eq!(find(&initial, "job:9")["stage"], "processing");
    c.execute_batch("INSERT INTO mode_decisions VALUES(1,2,'revoked',9999)")
        .unwrap();
    let changed = page(&p);
    assert_eq!(find(&changed, &r)["group"], "attention");
    assert_eq!(find(&changed, &i)["group"], "acceptance");
    c.execute_batch("UPDATE job_plugins SET binding='{}'")
        .unwrap();
    assert_eq!(find(&page(&p), &i)["invalidated"], true);
}

#[test]
fn cross_board_link_and_unproven_inputs_cannot_authorize_a_round() {
    let p = Profile::new();
    let studio = p.seed();
    let c = &studio.0;
    for (i, inputs) in [vec![], vec![1, 1], vec![999], vec![2]].iter().enumerate() {
        let id = i as i64 + 1;
        let out = mode(c, id, "accepted", inputs);
        job(c, id, "pending", Some(output(c)));
        run(c, &format!("wp2-r{id}-b1-o{out}"), "delivered", Some(id));
    }
    let snapshot = page(&p);
    assert_eq!(
        snapshot
            .rows
            .iter()
            .filter(|r| r["invalidated"] == true)
            .count(),
        4
    );
    c.execute_batch(
        "INSERT INTO boards(name,scene) VALUES ('other','{}'); UPDATE jobs SET board=2 WHERE id=1",
    )
    .unwrap();
    c.execute("INSERT INTO board_spaces VALUES(2,?)", [OTHER])
        .unwrap();
    let snapshot = page(&p);
    assert!(snapshot.partial);
    assert!(!snapshot
        .rows
        .iter()
        .any(|r| r["id"] == "job:1" || r["id"] == "wp2-r1-b1-o2"));
}

#[test]
fn persisted_runs_have_no_liveness_and_orphan_delivery_is_partial() {
    let p = Profile::new();
    let studio = p.seed();
    let c = &studio.0;
    for state in ["running", "failed", "cancelled", "interrupted", "rejected"] {
        run(c, state, state, None);
    }
    let snapshot = page(&p);
    assert_eq!(find(&snapshot, "running")["stage"], "needs_review");
    assert_eq!(find(&snapshot, "failed")["group"], "attention");
    assert_eq!(find(&snapshot, "interrupted")["group"], "attention");
    assert_eq!(find(&snapshot, "cancelled")["group"], "ended");
    assert_eq!(find(&snapshot, "rejected")["stage"], "run_rejected");
    assert!(!snapshot.partial);
    c.execute_batch("UPDATE chief_runs SET state='stopping' WHERE state='running'")
        .unwrap();
    run(c, "orphan", "delivered", None);
    let snapshot = page(&p);
    assert!(snapshot.partial);
    assert_eq!(find(&snapshot, "running")["group"], "attention");
    assert_eq!(find(&snapshot, "orphan")["stage"], "needs_review");
}
