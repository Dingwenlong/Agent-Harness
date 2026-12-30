use super::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

fn setup() -> (Managed, Store, Caller, Value, Arc<AtomicBool>) {
    let (dir, mut s, space) = fixture();
    s.upgrade_test_v11().unwrap();
    let r = gateway::tests::example(&mut s, &space);
    let method =
        json!({"kind":"directory","id":r["key"],"version":r["version"],"digest":digest(&r)});
    let gate = Arc::new(AtomicBool::new(true));
    s.enable_learning_recall(gate.clone()).unwrap();
    let c = s.bot_caller(Some(space), true).unwrap();
    (dir, s, c, method, gate)
}

fn decision(method: &Value, bot: Option<&str>, usage: &str) -> Value {
    let mut request = json!({"action":"learning.propose","domain":"project","expected":0,
        "kind":"method","method":method,"usage":usage});
    if let Some(id) = bot {
        request["recipient"] = json!(id);
    }
    request
}

fn apply(s: &mut Store, c: &Caller, request: Value) {
    let i = s
        .learning_prepare(c, &nonce().unwrap()[..32], &request, NOW)
        .unwrap();
    s.learning_commit(c, i, &nonce().unwrap(), NOW).unwrap();
}

fn publish_method(s: &mut Store, c: &Caller, method: &Value) -> (String, String) {
    let bot = create(s);
    apply(s, c, decision(method, Some(&bot), "shared"));
    let mut trial = trial_request(&bot, &draft(s, &bot, 0), 0);
    trial["skills"] =
        json!([{"slug":method["id"],"version":method["version"],"digest":method["digest"]}]);
    let id = call(s, Some(c.project()), trial)["target_id"]
        .as_str()
        .unwrap()
        .to_owned();
    call(
        s,
        None,
        json!({"action":"bot.revision.publish","bot_id":bot,
        "space":c.project(),"trial_id":id,"expected":0}),
    );
    (bot, id)
}

fn no_io(s: &mut Store) -> Arc<AtomicBool> {
    let tried = Arc::new(AtomicBool::new(false));
    let pin = tried.clone();
    let read = tried.clone();
    s.attach_directory(
        move || {
            pin.store(true, Ordering::Release);
            Err(DENIED)
        },
        move |_| {
            read.store(true, Ordering::Release);
            Err(DENIED)
        },
    )
    .unwrap();
    tried
}

#[test]
fn method_gate_closes_live_queries_and_both_activation_reads_without_source_io() {
    for first_read in [false, true] {
        let (_dir, mut s, c, method, gate) = setup();
        let (bot, id) = publish_method(&mut s, &c, &method);
        let detail = |store: &Store, member: &str| {
            store
                .bot_read(&c, &json!({"action":"bot.binding.get","bot_id":member}))
                .unwrap()
        };
        assert_eq!(detail(&s, &bot)["trials"][0]["current"], true);
        let r = enable(&bot, &id, 1, 0);
        let intent = s
            .bot_prepare(&c, &nonce().unwrap()[..32], &r, NOW + 5000)
            .unwrap();
        s.directory_access()
            .unwrap()
            .unwrap()
            .enable_binding(
                s.authority.as_ref().unwrap(),
                &c,
                intent,
                &nonce().unwrap(),
                NOW + 5000,
            )
            .unwrap();
        assert_eq!(detail(&s, &bot)["available"], true);
        let (other, trial) = publish_method(&mut s, &c, &method);
        let (pending, id) = publish_method(&mut s, &c, &method);
        let change = interrupted(&mut s, &c, &enable(&pending, &id, 1, 0), first_read);
        gate.store(false, Ordering::Release);
        let tried = no_io(&mut s);
        let active = detail(&s, &bot);
        assert_eq!(active["available"], false);
        assert!(active.get("skills").is_none());
        let row = &detail(&s, &other)["trials"][0];
        assert_eq!(row["trial_id"], trial);
        assert_eq!(row["current"], false);
        assert!(row.get("method_digests").is_none());
        let list = s
            .bot_read(&c, &json!({"action":"bot.binding.list"}))
            .unwrap();
        assert!(list["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["available"] == false));
        let failed = s.finish_binding(&c, &pending, change, NOW + 6000).unwrap();
        assert_eq!(failed["status"], "failed");
        assert!(failed["binding_rev"].is_null());
        assert!(!tried.load(Ordering::Acquire));
    }
}

#[test]
fn method_recovery_requires_live_recall_on_writer_and_independent_reader() {
    for enabled in [false, true] {
        let (_dir, mut s, c, method, gate) = setup();
        let (bot, id) = publish_method(&mut s, &c, &method);
        call(&mut s, Some(c.project()), enable(&bot, &id, 1, 0));
        let next = publish(&mut s, c.project(), &bot, 1, 1);
        interrupted(&mut s, &c, &enable(&bot, &next, 2, 1), true);
        gate.store(enabled, Ordering::Release);
        let tried = (!enabled).then(|| no_io(&mut s));
        s.directory_access()
            .unwrap()
            .unwrap()
            .recover_bindings(s.authority.as_ref().unwrap(), true, NOW + 10000)
            .unwrap();
        let state = queries::binding(&s.db, OWNER, c.project(), &bot).unwrap();
        if enabled {
            assert_eq!(state["stage"], 4);
            assert_eq!(state["status"], "verified");
            assert_eq!(state["version"], 1);
        } else {
            assert_eq!(state["stage"], 3);
            assert_eq!(state["status"], "failed");
            assert!(state["binding_rev"].is_null());
            assert!(!tried.unwrap().load(Ordering::Acquire));
        }
    }
}

#[test]
fn method_maintenance_only_lists_approved_recipients_and_can_tighten_without_a_package() {
    for scope in ["private", "shared"] {
        let (_dir, mut s, c, method, gate) = setup();
        let bot = create(&mut s);
        let other = create(&mut s);
        apply(&mut s, &c, decision(&method, Some(&bot), scope));
        gate.store(false, Ordering::Release);
        let tried = no_io(&mut s);
        let off = s.bot_caller(c.space.clone(), false).unwrap();
        let query = json!({"action":"learning.authorizations","domain":"project"});
        let list = |s: &Store| s.learning_read(&off, &query).unwrap()["items"].clone();
        let rows = list(&s);
        let items = rows.as_array().unwrap();
        assert_eq!(items.len(), if scope == "shared" { 2 } else { 1 });
        let first = items.last().unwrap();
        assert_eq!(first["recipient"], bot);
        assert_eq!(first["usage"], scope);
        assert_eq!(first["method"], method);
        assert_eq!(first["label"], "清单助理");
        assert!(first.get("body").is_none());
        assert!(first.get("source_task").is_none());
        assert!(!rows.to_string().contains("愿景草案"));
        assert!(!rows.to_string().contains(&other));
        let reject = |v| {
            assert!(s
                .learning_prepare(&off, &nonce().unwrap()[..32], &v, NOW)
                .is_err())
        };
        for action in ["private", "shared", "remove"] {
            reject(decision(&method, Some(&other), action));
        }
        if scope == "private" {
            reject(decision(&method, None, "disable"));
        }
        assert!(s
            .learning_read(
                &off,
                &json!({"action":"learning.list","domain":"project","recipient":bot})
            )
            .is_err());
        assert!(s
            .learning_read(
                &off,
                &json!({"action":"learning.authorizations","domain":"project","recipient":bot})
            )
            .is_err());
        let remove = decision(&method, Some(&bot), "remove");
        apply(&mut s, &off, remove.clone());
        assert!(s
            .learning_prepare(&off, &nonce().unwrap()[..32], &remove, NOW)
            .is_err());
        if scope == "shared" {
            assert_eq!(list(&s), json!([items[0]]));
            assert!(items[0].get("recipient").is_none());
            apply(&mut s, &off, decision(&method, None, "disable"));
        }
        assert_eq!(list(&s), json!([]));
        assert!(!tried.load(Ordering::Acquire));
    }
}
