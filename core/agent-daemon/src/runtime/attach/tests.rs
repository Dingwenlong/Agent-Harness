//! Entry points for runtimeAttach.mjs. Only the isolated unit-test binary
//! contains this code. The native helper still verifies its real parent and
//! starts the ordinary resident on a free lock.
use super::*;
use std::io::Write;
const MARK: &str = "isolated-package-flow";
fn packaged() -> bool {
    std::env::args().any(|v| v == MARK)
}
fn profile() -> (Root, PathBuf) {
    let temp = std::env::temp_dir().canonicalize().unwrap();
    let path = PathBuf::from(std::env::var_os("CENTAURUS_ATTACH_FIXTURE").unwrap());
    let root = Config::test_root(&path).unwrap();
    let base = root.path.parent().unwrap();
    assert_eq!(base.parent(), Some(temp.as_path()));
    assert!(base
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("r14-attach-"));
    let name = root.path.file_name().unwrap();
    assert!(name == "profile" || name == "Centaurus 2.9 Preview");
    let app = base.join("package/resources/runtime-test-app-root");
    (root, app)
}
#[test]
fn desktop_helper() {
    if !packaged() {
        return;
    }
    let (r, _) = profile();
    let first = std::env::args().any(|arg| arg == "fresh-package");
    if first {
        assert_eq!(r.path.file_name().unwrap(), "Centaurus 2.9 Preview");
        assert!(!r.path.join("project-tasks").exists());
        lite::FIRST_FIXTURE.set(Some(r.path.clone()));
    }
    crate::desktop::resident(&r.path, first).unwrap();
    assert!(lite::FIRST_FIXTURE.take().is_none());
}
#[test]
fn desktop_host() {
    if !packaged() {
        return;
    }
    let (r, config) = profile();
    let _guard = r.lock().unwrap();
    let mut ledger = Ledger::open(&r).unwrap();
    let home = agent_proto::digest(&("task_space_v1", &ledger.owner, "home"))[..32].to_owned();
    let actor = ledger.authority.reconnect().unwrap();
    let db = ledger.store.as_mut().unwrap();
    db.bind_authority(actor.clone());
    let goal = "检查安装包\n核对版本\n准备发布清单";
    let intent = db
        .prepare_checklist(
            &actor,
            &home,
            None,
            goal,
            &random(16).unwrap(),
            &random(16).unwrap(),
        )
        .unwrap();
    let (_, lease) = db.submit_checklist(&actor, &intent, || Ok(())).unwrap();
    db.checklist_advance(&home, intent.task_id(), &lease.unwrap())
        .unwrap();
    db.checklist_drain().unwrap();
    let row = db.detail(&home, intent.task_id()).unwrap();
    assert_eq!(row["state"], "completed");
    actor.disconnect();
    db.bind_authority(ledger.authority.clone());
    let service = Arc::new(Mutex::new(crate::local_tasks::Service::new(
        r.path.join("project-tasks/tasks.sqlite3"),
    )));
    let mut host = Host::with_ui(
        &r,
        &ledger,
        Config::open(Some(&config)).unwrap(),
        "standalone",
        limits::Limits::default(),
        lite::Lite::automated().unwrap(),
        service.clone(),
    )
    .unwrap();
    service.lock().unwrap().attach(ledger);
    writeln!(
        io::stdout(),
        "ATTACH_READY={}",
        row["hash"].as_str().unwrap()
    )
    .unwrap();
    // The Node launcher deliberately retains stdin until handoff completes.
    wait_launcher(&host).unwrap();
    host.stop().unwrap();
}

#[test]
fn private_frames_writes_and_borrowed_receipts_are_out_of_scope() {
    for raw in [
        json!({"op":"task.submit"}),
        json!({"op":"operation.get","space":"s","op_key":"key"}),
        json!({"op":"desktop.handoff","space":"s"}),
        json!({"op":"task.get","space":"s","task_ref":"k","takeover_op_key":"t"}),
        json!({"op":"studio"}),
        json!({"op":"profile.prepare"}),
    ] {
        assert!(serde_json::from_value::<Frame>(raw).is_err())
    }
    let mut view = View {
        space: "s".into(),
        until: Some(Instant::now() + SHORT),
        ..View::default()
    };
    let id = view.put("task_ref", "a").unwrap();
    assert_eq!(view.get("s", "task_ref", &id).unwrap(), "a");
    assert!(view.get("s", "session_ref", &id).is_err());
    assert!(view.get("other", "task_ref", &id).is_err());
    view.until = Some(Instant::now());
    assert!(view.get("s", "task_ref", &id).is_err());
}
#[test]
fn handoff_admission_requires_exclusive_authenticated_connection() {
    let limits = limits::Limits::default();
    let mut desktop = limits.admit(1024, false, true).unwrap();
    assert!(desktop.pause_if_alone().is_err());
    desktop.authenticated();
    let extra = limits.admit(1024, false, true).unwrap();
    assert!(desktop.pause_if_alone().is_err());
    drop(extra);
    let pause = desktop.pause_if_alone().unwrap();
    assert!(limits.admit(1024, false, true).is_err());
    assert!(limits.admit(1024, true, true).is_err());
    drop(pause);
    assert!(limits.admit(1024, false, true).is_ok());
}
