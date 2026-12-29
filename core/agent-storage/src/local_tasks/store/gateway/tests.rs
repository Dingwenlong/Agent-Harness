use super::*;
use std::sync::Mutex;
const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
fn path(s: &Store) -> PathBuf {
    Path::new(s.db.path().unwrap()).with_file_name("extension-directory.sqlite3")
}
fn install(s: &mut Store, packages: Vec<Value>) -> Arc<Mutex<Vec<Value>>> {
    let path = path(s);
    let id = digest(&"physical");
    let tag = digest(&s.owner);
    let packages = Arc::new(Mutex::new(packages));
    std::fs::File::create_new(&path).unwrap();
    let upgrade = Offline {
        path: &path,
        identity: &id,
        binding: &tag,
        verify_pins: &|| Ok(()),
    };
    upgrade
        .install(&digest(&"instance"), None, false, |_| Ok(()))
        .unwrap();
    let source = packages.clone();
    let space = project_id(&s.owner);
    s.attach_directory(
        move || Ok((path.clone(), tag.clone(), id.clone())),
        move |q| match field(q, "mode")? {
            "probe" | "project" => {
                Ok(json!({"identity":digest(&"root"),"packages":*source.lock().unwrap()}))
            }
            "board" => Ok(json!({"library":digest(&"library"),"space":space,"revision":1})),
            "deleted" => Ok(json!({"library":digest(&"library"),"deleted":true})),
            _ => Err(DENIED),
        },
    )
    .unwrap();
    packages
}
fn state(s: &Store, p: &str) -> Value {
    s.directory_gateway(p, &json!({"action":"state"}), 1)
        .unwrap()
}
fn request(s: &Store, p: &str, mut v: Value) -> Value {
    let n = state(s, p)["revision"].clone();
    v["operation"] = json!(&digest(&(&v, &n))[..32]);
    v["revision"] = n;
    v
}
fn write(s: &Store, p: &str, v: Value) -> Value {
    let req = request(s, p, v);
    s.directory_gateway(p, &req, 100)
        .unwrap_or_else(|e| panic!("{req} -> {e}"))
}
fn bind_root(s: &Store, p: &str) {
    write(
        s,
        p,
        json!({"action":"bind","path":"fixture","source":digest(&"source"),"identity":digest(&"root"),"label":"Example"}),
    );
}
fn item(kind: &str, id: &str, version: &str, body: &str, parent: Option<&Value>) -> Value {
    let source = digest(&"source");
    let slot = digest(&(kind, parent.map(|v| &v["slot"]), id));
    let parent = parent.map(|v| &v["key"]);
    let key = digest(&(&source, &slot, parent, version));
    json!({"key":key,"slot":slot,"source":source,"kind":kind,"slug":id,"version":version,"digest":digest(&version),"parent":parent,"body":body})
}
fn inspect(s: &Store, p: &str, mut items: Vec<Value>) -> Value {
    for i in &mut items {
        i.as_object_mut().unwrap().remove("body");
    }
    write(s, p, json!({"action":"inspect","items":items}))
}
fn enable(i: &Value) -> Value {
    json!({"action":"enable","item":i,"access":"read"})
}
pub(in crate::local_tasks::store) fn example(store: &mut Store, space: &str) -> Value {
    let text = include_str!("../../../../../../docs/v0.2.2/skills/product-co-creation/SKILL.md")
        .replace("\r\n", "\n");
    let body = text.trim();
    install(
        store,
        vec![
            json!({"kind":"skills","folder":"product-co-creation","hash":digest(&"1.0.0"),"entries":{"SKILL.md":body}}),
        ],
    );
    bind_root(store, space);
    let resource = item("skills", "product-co-creation", "1.0.0", body, None);
    inspect(store, space, vec![resource.clone()]);
    write(store, space, enable(&resource));
    let g = Gateway::new(&store.db, &store.owner, space).unwrap();
    g.live(resource["key"].as_str().unwrap()).unwrap()
}
fn fixture() -> (checklist::tests::Managed, Store, String) {
    let dir = checklist::tests::Managed::new();
    let mut store = Store::open(&dir.0, OWNER, true).unwrap();
    store.upgrade_test_v9().unwrap();
    store.upgrade_test_v10().unwrap();
    store.upgrade_test_v11().unwrap();
    (dir, store, project_id(OWNER))
}
#[test]
fn method_requires_both_ledgers_and_live_source() {
    let (_dir, mut s, p) = fixture();
    let r = example(&mut s, &p);
    let (_, body) = directory_method(&s.db, OWNER, &p, &r).unwrap();
    assert!(body.contains("愿景草案"));
    let db = migration::open(&path(&s), true).unwrap();
    assert!(db.execute_batch("DELETE FROM grants").is_err());
    write(&s, &p, json!({"action":"switch","on":false}));
    write(&s, &p, json!({"action":"switch","on":true}));
    assert!(directory_method(&s.db, OWNER, &p, &r).is_err());
}

fn plugin(v: &str) -> (Value, Vec<Value>) {
    let pkg = json!({"kind":"plugins","folder":"kit","hash":digest(&v),"entries":{
        "plugin.json":json!({"id":"kit","name":"kit","version":v,"skills":["skills/alpha","skills/beta"]}).to_string(),
        "skills/alpha/SKILL.md":"# Alpha","skills/beta/SKILL.md":"# Beta"
    }});
    let parent = item("plugins", "kit", v, "kit", None);
    let a = item("skills", "alpha", v, "# Alpha", Some(&parent));
    let b = item("skills", "beta", v, "# Beta", Some(&parent));
    (pkg, vec![parent, a, b])
}
#[test]
fn plugin_switch_barriers_late_readback_and_explicit_recovery() {
    let (_dir, mut s, p) = fixture();
    let (old, mut a) = plugin("1");
    let (new, b) = plugin("2");
    let sources = install(&mut s, vec![old, new]);
    bind_root(&s, &p);
    a.extend(b.clone());
    inspect(&s, &p, a.clone());
    let g = Gateway::new(&s.db, OWNER, &p).unwrap();
    let eligible = || {
        values(
            &s.db,
            "SELECT ref_json FROM directory_eligible WHERE owner_id=? AND space_id=?",
            [OWNER, &p],
        )
        .unwrap()
    };
    let reserve = |v: &Value| {
        let read = g.open(false).unwrap();
        let change = g.prepare(&read, v, &state(&s, &p), 100).unwrap().unwrap();
        let order = g.reserve(&change).unwrap();
        (order, change)
    };
    let recheck =
        |op: &str| s.directory_gateway(&p, &json!({"action":"reconcile","operation":op}), 101);
    for i in &a[..3] {
        write(&s, &p, enable(i));
    }
    assert_eq!(eligible().len(), 2);
    let refs = eligible();
    let before = request(&s, &p, enable(&b[0]));
    let parallel = request(&s, &p, enable(&a[1]));
    let loser = g
        .prepare(&g.open(false).unwrap(), &parallel, &state(&s, &p), 100)
        .unwrap()
        .unwrap();
    // Window B is stale before A has even touched the physical directory.
    let (first, _) = reserve(&before);
    assert!(g.reserve(&loser).is_err());
    assert_eq!(eligible().len(), 0);
    assert!(s.directory_gateway(&p, &before, 100).is_err());
    assert!(g.finish(&first).is_err());
    assert!(recheck(&"a".repeat(32)).is_err());
    assert!(recheck(&first.operation).is_ok());
    assert!(g.reserve(&loser).is_err());
    assert!(eligible().is_empty());
    assert!(s.directory_gateway(&p, &before, 100).is_err());
    // Aborted reservations are one-way. Fresh explicit authorizations only.
    for i in &a[..3] {
        write(&s, &p, enable(i));
    }
    assert_eq!(eligible().len(), 2);
    for r in &refs {
        assert!(directory_method(&s.db, OWNER, &p, r).is_err());
    }
    let change = request(&s, &p, enable(&b[0]));
    let (next, c) = reserve(&change);
    g.apply(&next, &c).unwrap();
    let reader = g.open(false).unwrap();
    assert_eq!(registry::count(&reader, &g.scope), Ok(1));
    assert!(eligible().is_empty());
    g.quarantine(&next).unwrap();
    assert!(g.finish(&next).is_err());
    assert!(recheck(&next.operation).is_err());
    let fence = state(&s, &p)["pending"].as_str().unwrap().to_owned();
    recheck(&fence).unwrap();
    assert!(g.live(field(&b[0], "key").unwrap()).is_err());
    let op = request(&s, &p, enable(&b[0]));
    let (last, c) = reserve(&op);
    g.apply(&last, &c).unwrap();
    assert!(g.live(field(&b[0], "key").unwrap()).is_err());
    recheck(&last.operation).unwrap();
    assert!(g.live(field(&b[0], "key").unwrap()).is_ok());
    assert!(eligible().is_empty());
    let rev = state(&s, &p)["revision"].clone();
    s.directory_gateway(&p, &op, 102).unwrap();
    assert_eq!(rev, state(&s, &p)["revision"]);
    let mut fraud = op.clone();
    fraud["access"] = json!("index");
    assert_eq!(s.directory_gateway(&p, &fraud, 102), Err(CONFLICT));
    for i in &b[1..] {
        write(&s, &p, enable(i));
    }
    assert_eq!(eligible().len(), 2);
    let saved = sources.lock().unwrap().clone();
    sources.lock().unwrap().clear();
    inspect(&s, &p, a.clone());
    *sources.lock().unwrap() = saved;
    inspect(&s, &p, a);
    assert!(eligible().is_empty());
}
#[test]
fn board_and_draft_do_not_grant_or_cross_quarantine() {
    let (_dir, mut s, p) = fixture();
    install(&mut s, vec![]);
    let rev = state(&s, &p)["revision"].clone();
    let id = "b".repeat(32);
    let data =
        json!({"draft":{"kind":"skills","slug":"test","version":"1","body":"draft"}}).to_string();
    write(
        &s,
        &p,
        json!({"action":"retain","kind":"skills","slug":"test","id":id,"content":data,"version":"1"}),
    );
    assert_eq!(
        s.directory_gateway(&p, &json!({"action":"draft","id":id,"revision":rev}), 100)
            .unwrap()["content"],
        data
    );
    let lib = digest(&"library");
    let mut v = json!({"action":"saveLayout","library":lib,"board":1,"layout":{"cards":[],"folded":["skills"],"revision":0}});
    write(&s, &p, v.clone());
    assert!(s
        .directory_gateway(&p, &request(&s, &p, v.clone()), 100)
        .is_err());
    let mut del = request(
        &s,
        &p,
        json!({"action":"board.begin","library":lib,"board":1}),
    );
    s.directory_gateway(&p, &del, 100).unwrap();
    v["layout"]["revision"] = json!(1);
    assert!(s.directory_gateway(&p, &request(&s, &p, v), 100).is_err());
    del["action"] = json!("board.finish");
    let mut forged = del.clone();
    forged["operation"] = json!("f".repeat(32));
    assert!(s.directory_gateway(&p, &forged, 100).is_err());
    s.directory_gateway(&p, &del, 100).unwrap();
    assert_eq!(
        s.directory_gateway(
            &p,
            &json!({"action":"layout","library":lib,"board":1,"revision":rev}),
            101
        )
        .unwrap()["revision"],
        0
    );
    write(&s, &p, json!({"action":"discard","id":id}));
    assert_eq!(state(&s, &p)["revision"], rev);
    assert_eq!(s.directory_offline_ready(), Ok(true));
}

#[test]
fn changed_source_during_readback_requires_fresh_grant_even_after_restore() {
    let (_dir, mut s, p) = fixture();
    let (pkg, items) = plugin("1");
    let src = install(&mut s, vec![pkg.clone()]);
    bind_root(&s, &p);
    let mut forged = items[0].clone();
    forged["digest"] = json!(digest(&"unverified"));
    let before = state(&s, &p);
    let report = inspect(&s, &p, vec![forged]);
    assert_eq!(report["conflicts"], json!([items[0]["key"]]));
    assert_eq!(before, state(&s, &p));
    inspect(&s, &p, items.clone());
    let input = request(&s, &p, enable(&items[0]));
    let g = Gateway::new(&s.db, OWNER, &p).unwrap();
    let change = g
        .prepare(&g.open(false).unwrap(), &input, &state(&s, &p), 100)
        .unwrap()
        .unwrap();
    let o = g.reserve(&change).unwrap();
    g.apply(&o, &change).unwrap();
    src.lock().unwrap().clear();
    assert!(g.finish(&o).is_err());
    src.lock().unwrap().push(pkg);
    let fence = state(&s, &p)["pending"].as_str().unwrap().to_owned();
    assert_ne!(fence, o.operation);
    assert!(g.reconcile(&o.operation).is_err());
    g.reconcile(&fence).unwrap();
    assert!(s.directory_gateway(&p, &input, 101).is_err());
    assert!(g.live(field(&items[0], "key").unwrap()).is_err());
    let result = inspect(&s, &p, items.clone());
    assert_eq!(result["grants"][0]["stale"], 1);
    write(&s, &p, enable(&items[0]));
    write(&s, &p, enable(&items[1]));
    let r = g.live(field(&items[1], "key").unwrap()).unwrap();
    directory_method(&s.db, OWNER, &p, &r).unwrap();
    s.db.execute_batch(
        "UPDATE submission_gates SET enabled=0,generation=generation+1;
        UPDATE submission_gates SET enabled=1,generation=generation+1",
    )
    .unwrap();
    assert!(directory_method(&s.db, OWNER, &p, &r).is_err());
    let before = state(&s, &p);
    // Neither an old authority snapshot nor a file with the right shape
    // but a different instance is sufficient after a one-sided restore.
    let mut saved = Connection::open_in_memory().unwrap();
    migration::copy(&g.open(false).unwrap(), &mut saved).unwrap();
    write(
        &s,
        &p,
        json!({"action":"remove","source":digest(&"source")}),
    );
    assert_ne!(state(&s, &p), before);
    assert!(g.observe(&saved, None).is_err());
    assert!(directory_method(&s.db, OWNER, &p, &r).is_err());
}
