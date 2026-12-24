use super::*;
use crate::runtime::tests::Temp;

// Count actual server-side challenge admissions, not client button clicks.
#[test]
fn repeated_submit_uses_the_durable_receipt_without_a_second_window() {
    use std::sync::atomic::AtomicUsize;
    static QUESTIONS: AtomicUsize = AtomicUsize::new(0);
    let tmp = Temp::new();
    let app = Temp::new();
    let root = tmp.root();
    let _lock = root.lock().unwrap();
    let ledger = root::init(&root, None).unwrap();
    let until = registry::now().unwrap() + registry::TTL;
    let grant = Grant {
        history: false,
        id: random(16).unwrap(),
        until,
        epoch: 1,
        state: "active".into(),
        checklist: true,
    };
    let service = Arc::new(Mutex::new(crate::local_tasks::Service::new(
        root.path.join("project-tasks/tasks.sqlite3"),
    )));
    let lite = lite::Lite::spawn(|_| {
        QUESTIONS.fetch_add(1, Ordering::AcqRel);
        true
    })
    .unwrap();
    let mut host = Host::with_ui(
        &root,
        &ledger,
        Config::open(Some(&app.0)).unwrap(),
        "standalone",
        Default::default(),
        lite,
        service.clone(),
    )
    .unwrap();
    service.lock().unwrap().attach(ledger);
    let start = || {
        let actor = host
            .shared
            .authority
            .connect(&grant.id, 1, until as u64)
            .unwrap();
        Session {
            state: &host.shared,
            grant: grant.clone(),
            pid: std::process::id(),
            actor,
            view: View::default(),
        }
    };
    let mut first = start();
    let project = first.project(None, None, None).unwrap();
    let space = project["space"].as_str().unwrap().to_owned();
    // Existing checklist registrations do not inherit the history capability.
    let query = serde_json::from_value(json!({"op":"conversation.find","query":{
        "mode":"search","project_ref":space,"limit":1
    }}))
    .unwrap();
    assert_eq!(
        first.handle(query).unwrap(),
        json!({"type":"error","code":"unavailable"})
    );
    let key = random(16).unwrap();
    let stage = first
        .handle(Frame::Stage {
            space: space.clone(),
            text: "检查设备；核对清单".into(),
            mode: "new".into(),
            session_ref: None,
        })
        .unwrap();
    let input = stage["input_ref"].as_str().unwrap();
    let preview = first
        .prepare(space.clone(), input.into(), key.clone())
        .unwrap();
    assert!(preview.get("turn").is_none());
    assert!(first
        .prepare(space.clone(), input.into(), random(16).unwrap())
        .is_err());
    let submit = |op_key: String| Frame::Submit {
        space: space.clone(),
        intent_ref: preview["intent_ref"].as_str().unwrap().to_owned(),
        request_digest: preview["request_digest"].as_str().unwrap().to_owned(),
        intent_summary: preview["intent_summary"].clone(),
        op_key,
    };
    assert!(first.handle(submit(random(16).unwrap())).is_err());
    assert_eq!(QUESTIONS.load(Ordering::Acquire), 0);
    let result = first.handle(submit(key.clone())).unwrap();
    assert!(result["foreground"].is_object());
    let mut second = start();
    second.project(None, None, None).unwrap();
    let replay = second.handle(submit(key.clone())).unwrap();
    assert_eq!(replay["task_id"], result["task_id"]);
    assert_ne!(replay["task_ref"], result["task_ref"]);
    assert!(replay.get("foreground").is_none());
    let again = first.handle(submit(key)).unwrap();
    assert_eq!(again["revision"], 1);
    assert!(again.get("foreground").is_none());
    assert_eq!(QUESTIONS.load(Ordering::Acquire), 1);
    host.shared.work.drain().unwrap();
    first.actor.disconnect();
    second.actor.disconnect();
    host.stop().unwrap();
}
