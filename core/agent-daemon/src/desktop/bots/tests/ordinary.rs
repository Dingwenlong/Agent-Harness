//! Replay adjacent ordinary handlers on the same worker. Excludes pipe,
//! renderer and display time. TEMP/TMP select the device for all three roots.
use super::*;
use crate::local_tasks::directory::{gateway_source, DISCOVERY};
use agent_proto::digest;
use std::{fs, path::Path};

const PACKAGES: usize = 48;
const SAMPLES: usize = 40;

fn enable(tasks: &Tasks, home: &str, root: &Path, project: &Path) {
    let gateway = tasks.method_access(home).unwrap().unwrap();
    let request = |v: Value| {
        gateway
            .request(
                &tasks.authority,
                &|| true,
                false,
                home,
                &v,
                runtime::now().unwrap(),
            )
            .unwrap_or_else(|e| panic!("{}: {e}", v["action"]))
    };
    let write = |mut v: Value| {
        v["revision"] = request(json!({"action":"state"}))["revision"].clone();
        v["operation"] = json!(&nonce().unwrap()[..32]);
        request(v);
    };
    let body = "---\nname: Example\nversion: 1.0.0\n---\n# Example\nVerify the checklist.";
    for i in 0..PACKAGES {
        let folder = project.join(".agents/skills").join(format!("example-{i}"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("SKILL.md"), body).unwrap();
        fs::write(folder.join("README.md"), "x".repeat(12 * 1024)).unwrap();
    }
    let scan = |q: Value| gateway_source(root, &q).unwrap();
    let id = scan(json!({"mode":"probe","path":project}))["identity"].clone();
    let source = digest(&("project", &id));
    write(json!({"action":"bind","path":project,"source":source,"identity":id,"label":"Example"}));
    let data = scan(json!({"mode":"project","identity":id,"path":project}));
    assert_eq!(data["issues"], json!([]));
    let packages = data["packages"].as_array().unwrap();
    assert_eq!(packages.len(), PACKAGES);
    let package = packages
        .iter()
        .find(|p| p["folder"] == "example-0")
        .unwrap();
    let slot = digest(&("skills", Value::Null, "example-0"));
    let key = digest(&(&source, &slot, Value::Null, "1.0.0"));
    let mut item = json!({"key":key,"slot":slot,"source":source,"kind":"skills",
        "slug":"example-0","version":"1.0.0","digest":package["hash"],"parent":null});
    write(json!({"action":"inspect","items":[item]}));
    item["body"] = json!(body);
    write(json!({"action":"enable","access":"read","item":item}));
}

fn stats(name: &str, mut us: Vec<u128>) {
    let first = us.remove(0);
    assert_eq!(us.len(), SAMPLES);
    us.sort_unstable();
    println!(
        "ordinary {name} us first={first} n={SAMPLES} p50={} p95={} max={}",
        us[SAMPLES / 2 - 1],
        us[SAMPLES * 95 / 100 - 1],
        us[SAMPLES - 1]
    );
}

#[test]
#[ignore = "disk benchmark on an isolated CTSK 11 and DIR3 pair"]
fn b3_ordinary() {
    runtime::root::with_directory_profile(|root, ledger, project| {
        let mut t = Tasks::new(root, ledger.authority.clone());
        let owner = ledger.owner.clone();
        let home = &digest(&("task_space_v1", &owner, "home"))[..32];
        t.inner.lock().unwrap().attach(ledger);
        let mut hello = t
            .call(json!({"op":"task_space_v1","create":false,"owner":owner}))
            .unwrap();
        let mut channel = Channel::new(Some(Arc::new(Lite::automated().unwrap())));
        channel.negotiate(&mut t, true, true, &mut hello);
        assert!(t.center_bots);
        let sid = &nonce().unwrap()[..32];
        store(&t, Some(home), true, |db, _| {
            db.write_session(
                serde_json::from_value(json!({
                    "space":home,"id":sid,"generation":0,"goal":"Verify the checklist",
                    "model":"auto","kind":"","sources":[],"message":null
                }))
                .unwrap(),
            )
        })
        .unwrap();
        let sink = Output::new(io::sink());
        let mut bridge = crate::desktop::events::Bridge::default();
        let memory = json!({"op":"bot.read","space":home,"request":{"action":"memory.list","domain":"project"}}).to_string();
        let session = json!({"op":"session.learning","space":home,"session":sid,"kind":"memory","input":{"action":"context"}}).to_string();
        let snapshot = json!({"op":"console.snapshot","space":home,"filter":{"group":"all","mode":"all","query":""}}).to_string();
        let access = t.method_access(home).unwrap().unwrap();
        for case in ["empty", "methods", "session", "recovery"] {
            if case == "methods" {
                enable(&t, home, root, project);
            }
            let mut handler = Vec::new();
            let mut console = Vec::new();
            let mut combined = Vec::new();
            let mut disk = Vec::new();
            let mut scans = 0;
            for _ in 0..=SAMPLES {
                DISCOVERY.set((0, 0));
                let start = Instant::now();
                match case {
                    "session" => {
                        t.handle(&session, true).unwrap();
                    }
                    "recovery" => {
                        access
                            .recover_bindings(&t.authority, true, runtime::now().unwrap())
                            .unwrap();
                    }
                    _ => {
                        let list = channel.handle(&t, &memory, &sink, "read").unwrap().unwrap();
                        assert!(list["items"].is_array());
                    }
                }
                handler.push(start.elapsed().as_micros());
                let (n, micros) = DISCOVERY.get();
                if case == "methods" {
                    assert!(n > 0);
                }
                if case == "empty" {
                    assert_eq!(n, 0);
                }
                scans += n;
                disk.push(micros);
                let next = Instant::now();
                let page = bridge.request(&t, &snapshot, &sink).unwrap();
                console.push(next.elapsed().as_micros());
                combined.push(start.elapsed().as_micros());
                assert!(page["rows"].is_array());
            }
            println!("ordinary {case} successful_project_scans={scans}");
            stats(&format!("{case}.discover"), disk);
            stats(&format!("{case}.handler"), handler);
            stats(&format!("{case}.console"), console);
            stats(&format!("{case}.combined"), combined);
        }
    });
}
