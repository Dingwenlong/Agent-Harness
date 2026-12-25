use super::*;
use service::{Challenge, RestoreProof};

#[test]
fn failed_finish_keeps_grants_frozen_on_restart_and_disconnects_notifications() {
    let t = Temp::new();
    let app = isolated(&t);
    app.handle(command("pair")).unwrap();
    let events = app.subscribe();
    app.elect().unwrap().unwrap().db.lock().unwrap().inject(
        "CREATE TEMP TRIGGER refuse_finish BEFORE UPDATE ON main.app_writer_state
         WHEN NEW.clean_shutdown=1 BEGIN SELECT RAISE(ABORT,'failed'); END;",
    );
    assert_eq!(app.stop(), Err(FAILED));
    assert_eq!(events.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    assert_eq!(app.handle(command("get")), Err(FAILED));
    assert_eq!(isolated(&t).handle(command("get")), Err(RESTORE));
}

fn freeze(app: &Application) -> Grant {
    app.handle(command("pair")).unwrap();
    app.elect()
        .unwrap()
        .unwrap()
        .db
        .lock()
        .unwrap()
        .inject("UPDATE app_clients SET state='frozen',auth_epoch=auth_epoch+1");
    grant(app)
}

#[test]
fn restore_requires_a_fresh_proof_for_the_unchanged_frozen_grant() {
    let t = Temp::new();
    let app = isolated(&t);
    let frozen = freeze(&app);
    let writer = app.elect().unwrap().unwrap();
    let scope = &app.0.scope;
    let key = scope.credentials(false, None).unwrap();
    let caller = transport::own().unwrap();
    let live = AtomicBool::new(true);
    let challenge = Challenge::new(&writer.epoch).unwrap();
    let request = challenge
        .sign(scope, &key, Action::Restore, None, caller)
        .unwrap();
    let signed = serde_json::to_value(&request).unwrap();
    let echo = serde_json::from_value(json!({"signature": signed["signature"]})).unwrap();
    assert_eq!(
        writer
            .handle(challenge, request, caller, &live, |_| Ok(echo))
            .err(),
        Some(DENIED)
    );
    let attempt = |respond: &mut dyn FnMut(&str) -> Result<RestoreProof>| {
        let challenge = Challenge::new(&writer.epoch).unwrap();
        let request = challenge
            .sign(scope, &key, Action::Restore, None, caller)
            .unwrap();
        writer
            .handle(challenge, request, caller, &live, respond)
            .err()
    };
    let mut captured = None;
    assert_eq!(
        attempt(&mut |digest| {
            assert!(writer.db.try_lock().is_ok());
            captured = Some(RestoreProof::sign(digest, &key)?);
            Err(DENIED)
        }),
        Some(DENIED)
    );
    assert_eq!(attempt(&mut |_| Ok(captured.take().unwrap())), Some(DENIED));
    assert_eq!(grant(&app), frozen);
    // A valid second signature does not unfreeze a record changed while
    // the caller was answering the challenge.
    let replace_registration = |id: &str| {
        assert!(hex(id, 32));
        writer
            .db
            .try_lock()
            .unwrap()
            .inject(&format!("UPDATE app_clients SET registration_id='{id}'"));
    };
    let other = random(16).unwrap();
    assert_eq!(
        attempt(&mut |digest| {
            replace_registration(&other);
            RestoreProof::sign(digest, &key)
        }),
        Some(DENIED)
    );
    assert_eq!(grant(&app).id, other);
    assert_eq!(grant(&app).state, "frozen");
    replace_registration(&frozen.id);
    // Even if the stored scope is corrupted after the original schema
    // validation, the writer must not silently grant the normal capability set.
    assert_eq!(
        attempt(&mut |digest| {
            writer.db.try_lock().unwrap().inject(
                "PRAGMA ignore_check_constraints=ON;
                 UPDATE app_clients SET capabilities='settings.locale.get';
                 PRAGMA ignore_check_constraints=OFF;",
            );
            RestoreProof::sign(digest, &key)
        }),
        Some(DENIED)
    );
    writer.db.try_lock().unwrap().inject(&format!(
        "UPDATE app_clients SET capabilities='{}'",
        db::CAPABILITIES
    ));
    assert_eq!(grant(&app), frozen);
    assert_eq!(
        attempt(&mut |digest| {
            writer
                .db
                .try_lock()
                .unwrap()
                .inject("UPDATE app_clients SET auth_epoch=auth_epoch+1");
            RestoreProof::sign(digest, &key)
        }),
        Some(DENIED)
    );
    assert_eq!(grant(&app).state, "frozen");
    app.handle(command("restore")).unwrap();
    let active = grant(&app);
    assert_eq!(active.id, frozen.id);
    assert_eq!(active.until, frozen.until);
    assert_eq!(active.epoch, frozen.epoch + 2);
    assert_eq!(active.state, "active");
    assert_eq!(app.handle(command("restore")), Err(REQUIRED));
}

#[test]
fn restore_over_authenticated_pipe() {
    const CHILD: &str =
        "runtime::application::tests::restore_tests::restore_over_authenticated_pipe";
    const FIXTURE: &str = "R15_RESTORE_FIXTURE";
    if let Some(path) = std::env::var_os(FIXTURE) {
        let path = PathBuf::from(path);
        assert_eq!(path.parent(), Some(std::env::temp_dir().as_path()));
        assert!(path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("r11-"));
        let follower = Application::start(
            &Config::open(Some(&path)).unwrap(),
            Arc::new(lite::Lite::spawn(|_| false).unwrap()),
        )
        .unwrap();
        assert!(follower.elect().unwrap().is_none());
        assert_eq!(follower.handle(command("get")), Err(RESTORE));
        let scope = &follower.0.scope;
        let key = scope.credentials(false, None).unwrap();
        let command_set = serde_json::from_value(set("en", 1, &random(16).unwrap())).unwrap();
        let route = endpoint::Route::follow(scope).unwrap();
        assert_eq!(
            route
                .exchange(scope, &key, command_set, None, &AtomicBool::new(true))
                .err(),
            Some(NOT_COMMITTED)
        );
        assert_eq!(follower.handle(command("restore")).unwrap()["revision"], 1);
        assert_eq!(follower.handle(command("get")).unwrap()["revision"], 1);
        return;
    }
    let t = Temp::new();
    let writer = isolated(&t);
    let frozen = freeze(&writer);
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", CHILD, "--test-threads=1"])
        .env(FIXTURE, &t.0)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let active = grant(&writer);
    assert_eq!(active.id, frozen.id);
    assert_eq!(active.epoch, frozen.epoch + 1);
    assert_eq!(active.until, frozen.until);
    assert_eq!(active.state, "active");
}
