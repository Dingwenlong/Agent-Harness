use super::*;
use std::process::{Command, Stdio};

#[path = "multi.rs"]
pub(super) mod multi;
#[path = "restore_tests.rs"]
mod restore_tests;

const CHILD: &str = "runtime::application::tests::writer_during_failure";
#[test]
fn repeated_reattachments_replace_the_only_authorized_sink() {
    let t = Temp::new();
    let app = isolated(&t);
    let mut receiver = app.subscribe();
    app.handle(command("pair")).unwrap();
    for _ in 0..100 {
        let next = app.subscribe();
        assert_eq!(receiver.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        assert!(app.0.updates.lock().unwrap().grant.is_none());
        receiver = next;
    }
    app.handle(set("en", 1, &random(16).unwrap())).unwrap();
    assert_eq!(receiver.try_recv(), Ok(2));
    app.handle(command("revoke")).unwrap();
    assert!(app.0.updates.lock().unwrap().grant.is_none());
    assert_eq!(receiver.try_recv(), Err(mpsc::TryRecvError::Empty));
}
#[test]
fn locale_import_once() {
    assert_eq!(db::initial(Ok(None)), Ok(("zh-CN", "absent")));
    assert_eq!(db::initial(Ok(Some("zh-TW"))), Ok(("zh-TW", "imported")));
    assert_eq!(db::initial(Ok(Some("en-US"))), Ok(("zh-CN", "invalid")));
    assert_eq!(db::initial(Err(FAILED)), Err(FAILED));
    let t = Temp::new();
    let c = Config::open(Some(&t.0)).unwrap();
    root::fresh(&c.path.join("centaurus.prototype.v0.2.1.uiLocale"), b"en").unwrap();
    let app = isolated(&t);
    assert_eq!(app.handle(command("pair")).unwrap()["uiLocale"], "zh-CN");
    app.handle(set("zh-TW", 1, &random(16).unwrap())).unwrap();
    drop(app);
    assert_eq!(
        isolated(&t).handle(command("get")).unwrap(),
        json!({"uiLocale":"zh-TW","revision":2})
    );
}
#[test]
fn concurrent_provisioning_publishes_one_dpapi_key() {
    let t = Temp::new();
    let scope = Scope::new(&Config::open(Some(&t.0)).unwrap()).unwrap();
    let gate = std::sync::Barrier::new(2);
    let pair = || {
        gate.wait();
        B64.encode(scope.credentials(true, None).unwrap().public_key().as_ref())
    };
    let (a, b) = thread::scope(|s| {
        let worker = s.spawn(pair);
        (pair(), worker.join().unwrap())
    });
    assert_eq!(a, b);
    assert_eq!(
        a,
        B64.encode(
            scope
                .credentials(false, None)
                .unwrap()
                .public_key()
                .as_ref()
        )
    );
}
#[test]
fn transaction_aborts_if_the_receipt_does_not_persist() {
    let t = Temp::new();
    let app = isolated(&t);
    app.handle(command("pair")).unwrap();
    let events = app.subscribe();
    let db = app.elect().unwrap().unwrap();
    db.db.lock().unwrap().inject(
        "CREATE TEMP TRIGGER refuse_receipt BEFORE INSERT ON main.locale_receipts
        BEGIN SELECT RAISE(ABORT,'failed'); END;",
    );
    let request = set("en", 1, &random(16).unwrap());
    assert_eq!(app.handle(request.clone()), Err(NOT_COMMITTED));
    assert_eq!(
        app.handle(command("get")).unwrap(),
        json!({"uiLocale":"zh-CN","revision":1})
    );
    assert!(events.try_recv().is_err());
    assert_eq!(app.handle(command("recover")).unwrap()["pending"], 0);
    db.db.lock().unwrap().inject("DROP TRIGGER refuse_receipt");
    assert_eq!(app.handle(request).unwrap()["result_revision"], 2);
    assert_eq!(events.try_recv().unwrap(), 2);
}
#[test]
fn readonly_locale_writer_allows_manual_retry_only() {
    let t = Temp::new();
    let app = isolated(&t);
    app.handle(command("pair")).unwrap();
    let db = app.elect().unwrap().unwrap();
    db.db.lock().unwrap().inject("PRAGMA query_only=ON");
    assert_eq!(
        app.handle(set("en", 1, &random(16).unwrap())),
        Err(NOT_COMMITTED)
    );
    db.db.lock().unwrap().inject("PRAGMA query_only=OFF");
    assert_eq!(
        app.handle(command("recover")).unwrap(),
        json!({"pending":0,"receipts":[]})
    );
    assert_eq!(app.handle(command("get")).unwrap()["revision"], 1);
    assert_eq!(
        app.handle(set("en", 1, &random(16).unwrap())).unwrap()["result_revision"],
        2
    );
    assert_eq!(
        reader(&t)
            .query_row("SELECT count(*) FROM locale_receipts", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
}
#[test]
fn commit_failure_requires_explicit_resolution_bound_to_saved_state() {
    let t = Temp::new();
    let app = isolated(&t);
    app.handle(command("pair")).unwrap();
    let writer = app.elect().unwrap().unwrap();
    // A deferred foreign key fails at COMMIT, after both writes succeeded.
    writer.db.lock().unwrap().inject(
        "CREATE TEMP TABLE parent(id INTEGER PRIMARY KEY);
         CREATE TEMP TABLE child(id REFERENCES parent(id) DEFERRABLE INITIALLY DEFERRED);
         CREATE TEMP TRIGGER fail_commit AFTER INSERT ON main.locale_receipts
         BEGIN INSERT INTO child VALUES(1); END;",
    );
    assert_eq!(app.handle(set("en", 1, &random(16).unwrap())), Err(FAILED));
    writer.db.lock().unwrap().inject("DROP TRIGGER fail_commit");
    let recover = || app.handle(command("recover")).unwrap();
    let resolve = |r: &Value| {
        app.handle(json!({"op":"settings.locale.resolve_unknown","slot":r["unknown"]["slot"]}))
    };
    let before = recover();
    assert_eq!(before["pending"], 1);
    assert_eq!(
        before["unknown"]["current"],
        json!({"uiLocale":"zh-CN","revision":1})
    );
    assert_eq!(app.handle(set("en", 1, &random(16).unwrap())), Err(UNKNOWN));
    writer
        .db
        .lock()
        .unwrap()
        .inject("UPDATE locale_settings SET revision=2");
    assert_eq!(resolve(&before), Err(CONFLICT));
    let current = recover();
    assert_eq!(current["pending"], 1);
    assert_eq!(current["unknown"]["current"]["revision"], 2);
    assert_eq!(
        resolve(&current),
        Ok(json!({"status":"unknown","cleared":true}))
    );
    assert_eq!(resolve(&current), Err(CONFLICT));
    assert_eq!(recover(), json!({"pending":0,"receipts":[]}));
    assert_eq!(app.handle(command("get")).unwrap()["revision"], 2);
    assert_eq!(
        app.handle(set("en", 2, &random(16).unwrap())).unwrap()["result_revision"],
        3
    );
}
#[test]
fn no_guessed_role_or_workspace_and_expired_user_requires_new_key() {
    let t = Temp::new();
    let app = isolated(&t);
    for input in [
        json!({"op":"settings.locale.get","space":"id"}),
        json!({"op":"settings.locale.pair","client":"external-sdk"}),
        json!({"op":SET,"uiLocale":"en","expected_revision":1,"op_key":null}),
        set("EN", 1, &random(16).unwrap()),
    ] {
        assert_eq!(app.handle(input), Err(INVALID));
    }
    app.handle(command("pair")).unwrap();
    let grant_id = grant(&app).id;
    let path = t.0.join("clients").join(format!("{ROLE}.dpapi"));
    let key = fs::read(&path).unwrap();
    app.elect()
        .unwrap()
        .unwrap()
        .db
        .lock()
        .unwrap()
        .inject("UPDATE app_clients SET valid_until=1");
    assert_eq!(app.handle(command("get")), Err(REQUIRED));
    assert_eq!(app.handle(command("restore")), Err(REQUIRED));
    assert_eq!(fs::read(&path).unwrap(), key);
    app.handle(command("pair")).unwrap();
    assert_ne!(fs::read(&path).unwrap(), key);
    assert_ne!(grant(&app).id, grant_id);
}
#[test]
fn writer_during_failure() {
    let Some(path) = std::env::var_os("R15_WRITER_FIXTURE") else {
        return;
    };
    let folder = PathBuf::from(path);
    assert_eq!(folder.parent(), Some(std::env::temp_dir().as_path()));
    assert!(folder
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("r11-"));
    let app = Application::start(
        &Config::open(Some(&folder)).unwrap(),
        Arc::new(lite::Lite::spawn(|_| true).unwrap()),
    )
    .unwrap();
    app.handle(command("pair")).unwrap();
    writeln!(io::stdout(), "APP_READY").unwrap();
    let mut stop = String::new();
    io::stdin().read_line(&mut stop).unwrap();
    if stop == "crash\n" {
        // This process contains a disposable writer only. Exit without Rust
        // destructors, leaving NPFS and WAL recovery to the next election.
        std::process::exit(0)
    }
}
#[test]
fn same_login_authenticated_rpc_and_crash_while_npfs_handle_survives() {
    let t = Temp::new();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", CHILD, "--nocapture", "--test-threads=1"])
        .env("R15_WRITER_FIXTURE", &t.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = io::BufReader::new(child.stdout.take().unwrap());
    let phase = (|| -> Result<()> {
        let mut line = String::new();
        while !line.contains("APP_READY") {
            if output.read_line(&mut line).unwrap() == 0 {
                return Err(FAILED);
            }
        }
        let follower = isolated(&t);
        assert!(follower.elect()?.is_none());
        let before = endpoint::Endpoint::read(&follower.0.scope)?;
        let saved = follower.handle(set("zh-TW", 1, &random(16)?))?;
        assert_eq!(saved["result_revision"], 2);
        let registration = reader(&t)
            .query_row("SELECT registration_id FROM app_clients", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap();
        let lookup = json!({"op":"operation.get","op_ref":saved["op_ref"]});
        let trusted = transport::Trust::new()?;
        let pinned = before.preflight(&trusted, |pid| {
            let mut value = 0;
            if unsafe {
                windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId(pid, &mut value)
            } == 0
            {
                return Err(DIFFERENT);
            }
            Ok(value)
        })?;
        assert!(pinned.alive());
        // The listener may still be retiring the Set connection. Wait for
        // this same endpoint to accept the idle handle, without replaying Set.
        let until = Instant::now() + transport::SHORT;
        let old = loop {
            match transport::connect(&before.name()) {
                Err(BUSY)
                    if Instant::now() < until
                        && pinned.alive()
                        && endpoint::Endpoint::read(&follower.0.scope)? == before =>
                {
                    thread::sleep(transport::TICK)
                }
                result => break result?,
            }
        };
        trusted.verify(&old, false)?;
        child.stdin.as_mut().unwrap().write_all(b"crash\n").unwrap();
        assert!(child.wait().unwrap().success());
        assert_eq!(follower.handle(lookup.clone()), Err(RESTORE));
        let now = endpoint::Endpoint::read(&follower.0.scope)?;
        assert_ne!(before.name(), now.name());
        let frozen = grant(&follower);
        assert_eq!(frozen.id, registration);
        assert_eq!(frozen.state, "frozen");
        assert_eq!(follower.handle(command("restore"))?["revision"], 2);
        let active = grant(&follower);
        assert_eq!(active.id, frozen.id);
        assert!(active.epoch > frozen.epoch);
        assert_eq!(follower.handle(lookup)?, saved);
        drop(old);
        Ok(())
    })();
    drop(child.stdin.take());
    child.wait().unwrap();
    phase.unwrap();
}
use crate::runtime::tests::Temp;
fn isolated(t: &Temp) -> Application {
    let config = Config::open(Some(&t.0)).unwrap();
    let lite = Arc::new(lite::Lite::spawn(|_| true).unwrap());
    Application::start(&config, lite).unwrap()
}
#[test]
fn pair_and_read_default() {
    let t = Temp::new();
    let app = isolated(&t);
    assert_eq!(
        app.handle(json!({"op":"settings.locale.get"})),
        Err(REQUIRED)
    );
    assert_eq!(
        app.handle(json!({"op":"settings.locale.pair"})).unwrap(),
        json!({"uiLocale":"zh-CN","revision":1})
    );
}
fn command(op: &str) -> Value {
    json!({"op":format!("settings.locale.{op}")})
}
fn set(language: &str, revision: i64, key: &str) -> Value {
    json!({"op":SET,"uiLocale":language,"expected_revision":revision,"op_key":key})
}
fn grant(app: &Application) -> Grant {
    app.elect()
        .unwrap()
        .unwrap()
        .db
        .lock()
        .unwrap()
        .current(None)
        .unwrap()
        .unwrap()
}
fn reader(t: &Temp) -> rusqlite::Connection {
    rusqlite::Connection::open_with_flags(
        t.0.join("preferences-v1.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap()
}
#[test]
fn cas_receipts_conflicts_notifications_and_clean_restart() {
    let t = Temp::new();
    let other = Temp::new();
    let key = random(16).unwrap();
    let mut id = String::new();
    let saved;
    {
        let app = isolated(&t);
        let notifications = app.subscribe();
        app.handle(command("pair")).unwrap();
        id.push_str(&grant(&app).id);
        let request = set("en", 1, &key);
        saved = app.handle(request.clone()).unwrap();
        assert_eq!(saved["status"], "committed");
        assert_eq!(notifications.try_recv().unwrap(), 2);
        let stale = set("zh-TW", 1, &random(16).unwrap());
        let conflict = app.handle(stale.clone()).unwrap();
        assert_eq!(conflict["status"], "conflict");
        assert_eq!(conflict["result_revision"], 2);
        assert_eq!(conflict["result_locale"], "en");
        assert!(notifications.try_recv().is_err());
        assert_eq!(
            app.handle(set("zh-TW", 2, &random(16).unwrap())).unwrap()["result_revision"],
            3
        );
        assert_eq!(notifications.try_recv().unwrap(), 3);
        assert_eq!(app.handle(request).unwrap(), saved);
        assert_eq!(app.handle(stale).unwrap(), conflict);
        assert_eq!(app.handle(set("zh-CN", 3, &key)), Err(CONFLICT));
        assert!(notifications.try_recv().is_err());
        assert_eq!(
            app.handle(command("get")).unwrap(),
            json!({"uiLocale":"zh-TW","revision":3})
        );
        assert_eq!(app.handle(json!({"op":"operation.get","op_key":key,"request_digest":digest("en",1,&key).unwrap()})).unwrap(),saved);
        assert_eq!(
            app.handle(json!({"op":"operation.get","op_key":key,"request_digest":"0".repeat(64)}))
                .unwrap(),
            Value::Null
        );
        assert_eq!(
            reader(&t)
                .query_row("SELECT count(*) FROM locale_receipts", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            3
        );
    }
    assert!(!t.0.join("preferences.endpoint").exists());
    assert_eq!(
        reader(&t)
            .query_row("SELECT clean_shutdown FROM app_writer_state", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
    let app = isolated(&t);
    assert_eq!(grant(&app).id, id);
    let lookup = json!({"op":"operation.get","op_ref":saved["op_ref"]});
    assert_eq!(app.handle(lookup.clone()).unwrap(), saved);
    let isolated_app = isolated(&other);
    assert_eq!(
        isolated_app.handle(command("pair")).unwrap()["uiLocale"],
        "zh-CN"
    );
    assert_eq!(isolated_app.handle(lookup).unwrap(), Value::Null);
    assert_eq!(
        reader(&t)
            .query_row("SELECT legacy_state FROM locale_settings", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "absent"
    );
}
#[test]
fn revoke_repair_and_old_receipt_isolation() {
    let t = Temp::new();
    let app = isolated(&t);
    app.handle(command("pair")).unwrap();
    let id = grant(&app).id;
    let saved = app.handle(set("en", 1, &random(16).unwrap())).unwrap();
    let lookup = json!({"op":"operation.get","op_ref":saved["op_ref"]});
    app.handle(command("revoke")).unwrap();
    assert_eq!(app.handle(command("get")), Err(REQUIRED));
    assert_eq!(app.handle(lookup.clone()), Err(REQUIRED));
    drop(app);
    let app = isolated(&t);
    assert_eq!(app.handle(command("restore")), Err(REQUIRED));
    assert_eq!(app.handle(command("pair")).unwrap()["uiLocale"], "en");
    assert_ne!(grant(&app).id, id);
    assert_eq!(app.handle(lookup).unwrap(), Value::Null);
    assert_eq!(
        reader(&t)
            .query_row(
                "SELECT count(*) FROM app_clients WHERE state='revoked'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
}
#[test]
fn pending_failure_never_dispatches_and_lost_response_queries_only() {
    let t = Temp::new();
    let app = isolated(&t);
    app.handle(command("pair")).unwrap();
    let dir = t.0.join("pending-application-v1");
    root::fresh(&dir, b"unavailable").unwrap();
    let key = random(16).unwrap();
    assert!(app.handle(set("zh-TW", 1, &key)).is_err());
    assert_eq!(app.handle(command("get")).unwrap()["revision"], 1);
    assert_eq!(
        reader(&t)
            .query_row("SELECT count(*) FROM locale_receipts", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    fs::remove_file(&dir).unwrap();
    let s = &app.0.scope;
    let id = grant(&app).id;
    let namespace = agent_proto::digest(&("application-pending-v1", &s.id, &id));
    let journal = Journal::application(&s.config, ROLE, &namespace, &id, &s.id).unwrap();
    let action = set("en", 1, &key);
    let d = digest("en", 1, &key).unwrap();
    let (record, new) = journal.save(SET, &key, &d).unwrap();
    assert!(new);
    let attempt = app.handle(command("recover")).unwrap();
    assert_eq!(attempt["pending"], 1);
    let pinned = journal.pin(&record).unwrap();
    let clear = json!({"op":"settings.locale.resolve_unknown","slot":attempt["unknown"]["slot"]});
    assert!(app.handle(clear.clone()).is_err());
    drop(pinned);
    assert_eq!(
        app.handle(set("zh-TW", 1, &random(16).unwrap())),
        Err(UNKNOWN)
    );
    assert_eq!(journal.read_all().unwrap(), [record]);
    let route = endpoint::Route::Local(app.elect().unwrap().unwrap());
    let identity = s.credentials(false, None).unwrap();
    let committed = route
        .exchange(
            s,
            &identity,
            serde_json::from_value(action).unwrap(),
            Some(&id),
            &AtomicBool::new(true),
        )
        .unwrap();
    drop(route);
    assert_eq!(app.handle(clear), Err(CONFLICT));
    drop(app);
    let app = isolated(&t);
    assert_eq!(
        app.handle(command("recover")).unwrap(),
        json!({"pending":0,"receipts":[committed.value]})
    );
    assert_eq!(
        app.handle(command("recover")).unwrap(),
        json!({"pending":0,"receipts":[]})
    );
    assert_eq!(app.handle(command("get")).unwrap()["revision"], 2);
}
#[test]
fn preflight_rejects_unknown_or_different_session_without_connect() {
    let endpoint = endpoint::Endpoint::new().unwrap();
    let trust = transport::Trust::new().unwrap();
    let seq = std::cell::Cell::new(0);
    assert_eq!(
        endpoint
            .preflight(&trust, |_| {
                let n = seq.get();
                seq.set(n + 1);
                Ok(n)
            })
            .err(),
        Some(DIFFERENT)
    );
    assert_eq!(seq.get(), 2);
    assert_eq!(
        endpoint.preflight(&trust, |_| Err(DIFFERENT)).err(),
        Some(DIFFERENT)
    );
}
#[test]
fn disconnection_forbids_pair_and_unknown_db_is_preserved() {
    let t = Temp::new();
    let app = isolated(&t);
    assert_eq!(
        app.handle_live(command("pair"), Arc::new(false.into())),
        Err(DENIED)
    );
    assert!(app
        .elect()
        .unwrap()
        .unwrap()
        .db
        .lock()
        .unwrap()
        .current(None)
        .unwrap()
        .is_none());
    drop(app);
    let conn = rusqlite::Connection::open(t.0.join("preferences-v1.sqlite3")).unwrap();
    conn.execute_batch("PRAGMA user_version=7").unwrap();
    drop(conn);
    let config = Config::open(Some(&t.0)).unwrap();
    assert!(Application::start(&config, Arc::new(lite::Lite::spawn(|_| false).unwrap())).is_err());
    assert_eq!(
        reader(&t)
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        7
    );
}
