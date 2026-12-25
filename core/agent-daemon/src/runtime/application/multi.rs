//! Two real workspace writers with distinct registries, one isolated
//! application config. The child harness exists only in the Rust test binary.
use super::*;
use std::process::{Child, ChildStdout};

fn temporary(name: &str) -> PathBuf {
    let dir = PathBuf::from(std::env::var_os(name).unwrap());
    assert_eq!(dir.parent(), Some(std::env::temp_dir().as_path()));
    assert!(dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("r11-"));
    dir
}

// Exit at the actual SQLite transaction boundary, before any service-level
// notification or reply. No injectable crash branch in production code.
fn crash(app: &Application, input: &Value) -> ! {
    let after = input["after"].as_bool().unwrap();
    let key = input["key"].as_str().unwrap();
    let grant = grant(app);
    let s = &app.0.scope;
    let ns = agent_proto::digest(&("application-pending-v1", &s.id, &grant.id));
    let journal = Journal::application(&s.config, ROLE, &ns, &grant.id, &s.id).unwrap();
    let (slot, fresh) = journal
        .save(SET, key, &digest("en", 1, key).unwrap())
        .unwrap();
    assert!(fresh);
    let _pin = journal.pin(&slot).unwrap();
    let public = B64.encode(s.credentials(false, None).unwrap().public_key().as_ref());
    let owner = app.elect().unwrap().unwrap();
    let seen = std::cell::Cell::new(false);
    let command = serde_json::from_value(set("en", 1, key)).unwrap();
    let (_, committed) = owner
        .db
        .lock()
        .unwrap()
        .perform(&public, &grant, &command, || {
            if seen.replace(true) && !after {
                // The row update and receipt insert are still uncommitted.
                std::process::exit(23);
            }
            true
        })
        .unwrap();
    assert!(after && committed);
    std::process::exit(24)
}

fn output(v: Value) {
    writeln!(io::stdout(), "R2_REPLY={v}").unwrap();
    io::stdout().flush().unwrap();
}

#[test]
fn language_peer() {
    if std::env::var_os("R2_LANGUAGE_FIXTURE").is_none() {
        return;
    }
    let cfg = Config::open(Some(&temporary("R2_LANGUAGE_FIXTURE"))).unwrap();
    let root = Root::resolve(&temporary("R2_LANGUAGE_WORKSPACE")).unwrap();
    let _lock = root.lock().unwrap();
    let ledger = root::init(&root, None).unwrap();
    let mut registry = registry::Registry::start(
        cfg.fork().unwrap(),
        &ledger.workspace,
        &ledger.owner,
        &random(16).unwrap(),
    )
    .unwrap();
    let app = Application::start(&cfg, Arc::new(lite::Lite::spawn(|_| true).unwrap())).unwrap();
    let mut events = app.subscribe();
    output(json!({"workspace": ledger.workspace}));
    for line in io::stdin().lock().lines() {
        let input: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let answer = match input["fixture"].as_str() {
            Some("event") => json!(events.recv_timeout(Duration::from_secs(5)).ok()),
            Some("empty") => json!(events.try_recv().is_err()),
            Some("reconnect") => {
                // Sever the callback itself before the last write. Neither
                // Lite nor the replacement UI can rely on a queued hint.
                app.0.observer.lock().unwrap().take();
                events = app.subscribe();
                Value::Null
            }
            Some("elect") => json!(app.elect().unwrap().is_some()),
            Some("crash") => crash(&app, &input),
            Some(_) => panic!("unknown fixture action"),
            None => app
                .handle(input)
                .unwrap_or_else(|code| json!({"error":code})),
        };
        output(answer);
    }
    app.stop().unwrap();
    registry.finish().unwrap();
}

pub(in crate::runtime) struct Peer {
    child: Child,
    input: io::BufReader<ChildStdout>,
    _root: Temp,
    workspace: String,
}
impl Peer {
    pub(in crate::runtime) fn start(config: &Temp) -> Self {
        let root = Temp::new();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                concat!(module_path!(), "::language_peer")
                    .split_once("::")
                    .unwrap()
                    .1,
                "--test-threads=1",
                "--nocapture",
            ])
            .env("R2_LANGUAGE_FIXTURE", &config.0)
            .env("R2_LANGUAGE_WORKSPACE", &root.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = io::BufReader::new(child.stdout.take().unwrap());
        let mut peer = Self {
            child,
            input,
            _root: root,
            workspace: String::new(),
        };
        peer.workspace = peer.read()["workspace"].as_str().unwrap().into();
        assert!(config
            .0
            .join("runtime")
            .join(&peer.workspace)
            .join("registrations-v1.sqlite3")
            .exists());
        peer
    }
    fn send(&mut self, input: Value) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{input}").unwrap();
    }
    fn read(&mut self) -> Value {
        loop {
            let mut line = String::new();
            assert!(
                self.input.read_line(&mut line).unwrap() != 0,
                "peer closed before replying"
            );
            if let Some((_, data)) = line.split_once("R2_REPLY=") {
                return serde_json::from_str(data).unwrap();
            }
        }
    }
    pub(in crate::runtime) fn call(&mut self, input: Value) -> Value {
        self.send(input);
        self.read()
    }
    fn fixture(&mut self, name: &str) -> Value {
        self.call(json!({"fixture":name}))
    }
}
impl Drop for Peer {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let status = self.child.wait().unwrap();
        if !thread::panicking() {
            assert!(status.success() || matches!(status.code(), Some(23 | 24)));
        }
    }
}

fn count(t: &Temp, sql: &str) -> i64 {
    reader(t).query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn legacy_language_is_read_only_on_first_initialization() {
    let t = Temp::new();
    let scope = Arc::new(Scope::new(&Config::open(Some(&t.0)).unwrap()).unwrap());
    let open = |read: fn() -> Result<Option<&'static str>>| {
        db::Database::open_with_legacy(scope.clone(), &random(16).unwrap(), read)
    };
    assert!(open(|| Err(FAILED)).is_err());
    assert!(!t.0.join("preferences.bound").exists());
    assert!(!t.0.join("preferences-v1.sqlite3").exists());
    open(|| Ok(Some("zh-TW"))).unwrap().finish().unwrap();
    open(|| panic!("must not read legacy data again"))
        .unwrap()
        .finish()
        .unwrap();

    // Both live workspaces must use the imported revision without creating a receipt.
    let mut owner = Peer::start(&t);
    let mut follower = Peer::start(&t);
    assert_ne!(owner.workspace, follower.workspace);
    let imported = json!({"uiLocale":"zh-TW","revision":1});
    assert_eq!(owner.call(command("pair")), imported);
    assert_eq!(follower.call(command("get")), imported);
    assert_eq!(
        count(
            &t,
            "SELECT count(*) FROM locale_settings WHERE legacy_state='imported'"
        ),
        1
    );
    assert_eq!(count(&t, "SELECT count(*) FROM locale_receipts"), 0);
}

#[test]
fn application_pair() {
    let t = Temp::new();
    let mut owner = Peer::start(&t);
    let mut follower = Peer::start(&t);
    assert_ne!(owner.workspace, follower.workspace);
    owner.send(command("pair"));
    follower.send(command("pair"));
    for client in [&mut owner, &mut follower] {
        let mut response = client.read();
        if response["error"] == BUSY {
            response = client.call(command("get"));
        }
        assert_eq!(response, json!({"uiLocale":"zh-CN","revision":1}));
    }
    assert_eq!(count(&t, "SELECT count(*) FROM app_clients"), 1);
    assert_eq!(
        follower.call(json!({"op":"settings.locale.subscribe","suffix":random(16).unwrap()})),
        json!({"error":INVALID})
    );
    assert_eq!(
        owner.call(set("en", 1, &random(16).unwrap()))["status"],
        "committed"
    );
    assert_eq!(follower.fixture("event"), 2);
    // Lose the final hint while replacing a desktop, then recover by Get.
    follower.fixture("reconnect");
    assert_eq!(
        owner.call(set("zh-TW", 2, &random(16).unwrap()))["result_revision"],
        3
    );
    assert_eq!(follower.fixture("empty"), true);
    assert_eq!(
        follower.call(command("get")),
        json!({"uiLocale":"zh-TW","revision":3})
    );
    assert_eq!(follower.fixture("empty"), true);
    drop(owner);
    assert_eq!(follower.fixture("elect"), true);
    assert_eq!(follower.call(command("get"))["revision"], 3);
    let mut next = Peer::start(&t);
    assert_eq!(next.call(command("get"))["revision"], 3);
    let receipt = follower.call(set("en", 3, &random(16).unwrap()));
    assert_eq!(next.fixture("event"), 4);
    let lookup = json!({"op":"operation.get","op_ref":receipt["op_ref"]});
    assert_eq!(next.call(lookup.clone()), receipt);
    assert_eq!(follower.call(command("revoke"))["revoked"], true);
    assert_eq!(next.call(command("get")), json!({"error":REQUIRED}));
    assert_eq!(follower.call(command("pair"))["revision"], 4);
    assert_eq!(next.call(lookup.clone()), Value::Null);
    assert_eq!(
        follower.call(set("zh-CN", 4, &random(16).unwrap()))["status"],
        "committed"
    );
    assert_eq!(next.fixture("empty"), true);
    let isolated = Temp::new();
    let mut other = Peer::start(&isolated);
    assert_eq!(other.call(command("get")), json!({"error":REQUIRED}));
    assert_eq!(other.call(command("pair"))["revision"], 1);
    assert_eq!(other.call(lookup), Value::Null);
}

#[test]
fn application_race() {
    let t = Temp::new();
    let mut a = Peer::start(&t);
    let mut b = Peer::start(&t);
    assert_eq!(a.call(command("pair"))["revision"], 1);
    assert_eq!(b.call(command("get"))["revision"], 1);
    let key = random(16).unwrap();
    let first = set("en", 1, &key);
    let second = set("zh-TW", 1, &random(16).unwrap());
    b.send(second.clone());
    a.send(first.clone());
    let one = a.read();
    let two = b.read();
    assert!(matches!(
        (one["status"].as_str(), two["status"].as_str()),
        (Some("committed"), Some("conflict")) | (Some("conflict"), Some("committed"))
    ));
    assert_eq!(one["result_revision"], 2);
    assert_eq!(two["result_revision"], 2);
    assert_eq!(one["result_locale"], two["result_locale"]);
    assert_eq!(a.fixture("event"), 2);
    assert_eq!(b.fixture("event"), 2);
    assert_eq!(b.call(first), one);
    assert_eq!(a.call(second), two);
    assert_eq!(b.call(set("zh-TW", 1, &key)), json!({"error":CONFLICT}));
    assert_eq!(
        b.call(json!({"op":"operation.get","op_key":key,"request_digest":"0".repeat(64)})),
        Value::Null
    );
    assert_eq!(b.call(command("recover"))["pending"], 0);
    assert_eq!(b.fixture("empty"), true);
    assert_eq!(count(&t, "SELECT count(*) FROM locale_receipts"), 2);
}

#[test]
fn application_writer_failover() {
    for after in [false, true] {
        let t = Temp::new();
        let mut owner = Peer::start(&t);
        let mut a = Peer::start(&t);
        let mut b = Peer::start(&t);
        assert_eq!(owner.call(command("pair"))["revision"], 1);
        for client in [&mut a, &mut b] {
            assert_eq!(client.call(command("get"))["revision"], 1);
        }
        let scope = Scope::new(&Config::open(Some(&t.0)).unwrap()).unwrap();
        let route = endpoint::Route::follow(&scope).unwrap();
        let old = endpoint::Endpoint::read(&scope).unwrap();
        let until = Instant::now() + transport::SHORT;
        let lingering = loop {
            match transport::connect(&old.name()) {
                Err(BUSY) if Instant::now() < until => thread::sleep(transport::TICK),
                other => break other.unwrap(),
            }
        };
        let old_peer = transport::Trust::new()
            .unwrap()
            .verify(&lingering, false)
            .unwrap();
        let key = random(16).unwrap();
        owner.send(json!({"fixture":"crash","after":after,"key":key}));
        assert_eq!(
            owner.child.wait().unwrap().code(),
            Some(if after { 24 } else { 23 })
        );
        assert!(!old_peer.alive());
        a.send(json!({"fixture":"elect"}));
        b.send(json!({"fixture":"elect"}));
        let won = a.read().as_bool().unwrap();
        assert_ne!(b.read(), won);
        let (writer, reader) = if won {
            (&mut a, &mut b)
        } else {
            (&mut b, &mut a)
        };
        let next = endpoint::Endpoint::read(&scope).unwrap();
        assert_ne!(old.name(), next.name());
        assert_ne!(
            serde_json::to_value(old).unwrap()["writer_epoch"],
            serde_json::to_value(next).unwrap()["writer_epoch"]
        );
        let credential = scope.credentials(false, None).unwrap();
        assert_eq!(
            route
                .exchange(
                    &scope,
                    &credential,
                    Action::Get,
                    None,
                    &AtomicBool::new(true)
                )
                .err(),
            Some(FAILED)
        );
        let lookup = json!({"op":"operation.get","op_key":key,"request_digest":digest("en",1,&key).unwrap()});
        assert_eq!(reader.call(lookup.clone()), json!({"error":RESTORE}));
        assert_eq!(reader.call(command("recover")), json!({"error":RESTORE}));
        let revision = if after { 2 } else { 1 };
        assert_eq!(reader.call(command("restore"))["revision"], revision);
        assert_eq!(writer.call(command("get"))["revision"], revision);
        let recovered = reader.call(command("recover"));
        let receipt = reader.call(lookup);
        assert_eq!(
            count(&t, "SELECT count(*) FROM locale_receipts"),
            i64::from(after)
        );
        assert_eq!(count(&t, "SELECT count(*) FROM app_clients"), 1);
        if after {
            assert_eq!(receipt["status"], "committed");
            assert_eq!(recovered, json!({"receipts":[receipt],"pending":0}));
            assert_eq!(reader.fixture("empty"), true);
            assert_eq!(
                writer.call(set("zh-TW", 2, &random(16).unwrap()))["result_revision"],
                3
            );
            assert_eq!(reader.fixture("event"), 3);
        } else {
            assert_eq!(receipt, Value::Null);
            assert_eq!(recovered["pending"], 1);
            assert_eq!(reader.call(set("en", 1, &key)), json!({"error":UNKNOWN}));
            assert_eq!(count(&t, "SELECT count(*) FROM locale_receipts"), 0);
        }
        drop(lingering);
    }
}
