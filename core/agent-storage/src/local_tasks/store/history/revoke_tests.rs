use super::*;

pub(super) fn rules(
    store: &mut Store,
    space: &str,
    revision: i64,
    no_model: bool,
    required: &str,
) -> Result<Value> {
    store.context(json!({"action":"set","space":space,"revision":revision,
        "settings":{"skill":false,"inspector":false,"model":"off",
            "no_model":no_model,"required":required}}))
}

pub(super) fn active(db: &Connection, space: &str) -> i64 {
    db.query_row(
        "SELECT count(*) FROM history_current WHERE owner_id=? AND space_id=?
         AND (read_scope<>'none' OR future_scope<>'none')",
        [OWNER, space],
        |r| r.get(0),
    )
    .unwrap()
}

fn closed(db: &Connection, case: &Case) {
    let p = policy(db, &case.target()).unwrap();
    for field in ["read", "future", "project", "projectFuture"] {
        assert_eq!(p[field], "none", "{field}");
    }
}

#[test]
fn model_ban_retires_all_recipients_and_new_sessions_do_not_inherit_on_reopen() {
    let (_dir, mut store, first) = fixture();
    first.policy(&store.db, "project", "project");
    let mut second = Case::new(&mut store.db, Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"));
    second.account = digest(&"other subscription");
    second.policy(&store.db, "project", "project");
    assert_eq!(active(&store.db, &first.space), 6);

    let space = "cccccccccccccccccccccccccccccccc";
    store.create_space(space, "Other").unwrap();
    let sid = session(OWNER, space);
    let permit = cloud::permit(&store.db, OWNER, space, &sid).unwrap();
    cloud::grant(&mut store.db, OWNER, space, &sid, &permit).unwrap();
    let other = Case {
        space: space.into(),
        sid,
        account: first.account.clone(),
        permit,
        prefs: String::new(),
    };
    other.policy(&store.db, "project", "project");

    rules(&mut store, &first.space, 1, true, "").unwrap();
    assert_eq!(active(&store.db, &first.space), 0);
    assert_eq!(active(&store.db, space), 3);
    assert!(cloud::permit(&store.db, OWNER, &first.space, &first.sid).is_err());
    rules(&mut store, &first.space, 2, false, "").unwrap();
    closed(&store.db, &first);
    closed(&store.db, &second);
    let mut fresh = Case::new(&mut store.db, Some("dddddddddddddddddddddddddddddddd"));
    closed(&store.db, &fresh);
    fresh.account = second.account;
    closed(&store.db, &fresh);
    assert_eq!(
        policy(&store.db, &other.target()).unwrap()["read"],
        "project"
    );
}

#[test]
fn required_text_retires_standalone_defaults_atomically_with_profile() {
    let (_dir, mut store, case) = fixture();
    case.policy(&store.db, "project", "project");
    case.policy(&store.db, "none", "none");
    assert_eq!(active(&store.db, &case.space), 1);
    let before = policy(&store.db, &case.target()).unwrap();
    assert_eq!(before["project"], "project");
    assert!(store
        .db
        .execute(
            "UPDATE spaces SET privacy_mode='local_only' WHERE owner_id=? AND space_id=?",
            [OWNER, &case.space],
        )
        .is_err());
    store
        .db
        .execute_batch(
            "CREATE TEMP TRIGGER refuse_profile BEFORE INSERT ON main.task_profiles
         BEGIN SELECT RAISE(ABORT,'refuse profile'); END;",
        )
        .unwrap();
    assert!(rules(&mut store, &case.space, 1, false, "核对").is_err());
    assert_eq!(policy(&store.db, &case.target()).unwrap(), before);
    store
        .db
        .execute_batch("DROP TRIGGER temp.refuse_profile")
        .unwrap();

    rules(&mut store, &case.space, 1, false, "核对").unwrap();
    assert_eq!(active(&store.db, &case.space), 0);
    rules(&mut store, &case.space, 2, false, "").unwrap();
    closed(&store.db, &case);
    let fresh = Case::new(&mut store.db, Some("dddddddddddddddddddddddddddddddd"));
    closed(&store.db, &fresh);
}

#[test]
fn ctsk8_project_rules_work_without_history_tables() {
    let dir = Managed::new();
    let mut store = Store::open(&dir.0, OWNER, true).unwrap();
    let case = Case::new(&mut store.db, None);
    rules(&mut store, &case.space, 1, true, "").unwrap();
    rules(&mut store, &case.space, 2, false, "核对").unwrap();
    rules(&mut store, &case.space, 3, false, "").unwrap();
    assert!(!enabled(&store.db).unwrap());
    assert_eq!(policy(&store.db, &case.target()), Err(ABSENT));
}
