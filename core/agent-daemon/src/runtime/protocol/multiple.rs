//! Two independent native processes, real DPAPI keys, Win32 confirmation
//! and authenticated pipes. No process inherits the host's file handles.
use super::*;
#[path = "dual_entry.rs"]
mod dual_entry;
use std::{
    io::BufReader,
    process::{Child, ChildStdout},
};

const PEER: &str = "runtime::protocol::flow_tests::multiple::peer";
const MARKER: &str = "project-peer-fixture";
const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn seed(cli: &Caller<'_>) {
    let root = Root::resolve(cli.profile).unwrap();
    let _lock = root.lock().unwrap();
    let mut ledger = root::init(&root, None).unwrap();
    let store = ledger.store.as_mut().unwrap();
    store.create_space(A, "项目甲").unwrap();
    store.create_space(B, "项目乙").unwrap();
}

fn child_client() {
    let (profile, app) = test_roots();
    let space = line(&mut io::stdin().lock(), 32).unwrap();
    let action = line(&mut io::stdin().lock(), 32).unwrap();
    let root = Root::resolve(&profile).unwrap();
    if action == "unread" {
        return unread(&root, &app, &space);
    }
    if action == "load" || action == "slow" {
        return dual_entry::read_peer(&root, &app, &space, action == "slow");
    }
    let result = invoke(&root, Some(&app), &action, Some(&space), None)
        .unwrap_or_else(|code| json!({"type":"error","code":code}));
    println!("REPLY={result}");
}

fn authenticated(root: &Root, app: &Path, space: &str, op: &str) -> (File, Peer, Value) {
    let (mut pipe, peer) = dial(root, false).unwrap();
    send(
        &mut pipe,
        &json!({"type":"hello","protocol":"centaurus.runtime","min":1,"max":1}),
    )
    .unwrap();
    let hello: Welcome = recv(&mut pipe, SHORT, || peer.alive()).unwrap();
    let mut config = Config::open(Some(app)).unwrap();
    let signing = keypair(&mut config, root, Some(space), false, None).unwrap();
    let key = B64.encode(signing.public_key().as_ref());
    let digest = proof(
        &hello.instance_epoch,
        &hello.nonce,
        op,
        false,
        own().unwrap(),
        identity(&peer),
        &tag(root).unwrap(),
        &key,
        Some(space),
    );
    send(
        &mut pipe,
        &json!({"op":op,"project":space,"public_key":key,
        "signature":B64.encode(signing.sign(digest.as_bytes()).as_ref())}),
    )
    .unwrap();
    let session: Value = recv(&mut pipe, SHORT, || peer.alive()).unwrap();
    assert_eq!(session["type"], "session.describe", "{session}");
    if op == "client.observe.v1" {
        assert_eq!(session["capabilities"], json!(observer::CAPABILITIES));
    }
    send(&mut pipe, &json!({"op":"project.open"})).unwrap();
    let page: Value = recv(&mut pipe, SHORT, || peer.alive()).unwrap();
    assert_eq!(page["space"], space);
    (pipe, peer, page)
}

// Bypass the well-behaved stdin bridge in this test peer only. Peek at
// accumulated bytes for pacing, but never take a snapshot response off NPFS.
fn unread(root: &Root, app: &Path, space: &str) {
    let (mut pipe, _peer, _) = authenticated(root, app, space, "client.observe.v1");
    let mut bytes = 0;
    let mut frames = 0;
    'fill: loop {
        let last = bytes;
        if send(&mut pipe, &json!({"op":"project.snapshot","space":space})).is_err() {
            break;
        }
        frames += 1;
        let until = Instant::now() + Duration::from_secs(2);
        loop {
            let Ok(n) = pipe::available(&pipe) else {
                break 'fill;
            };
            if n > last {
                bytes = n;
                break;
            }
            if Instant::now() >= until {
                break 'fill;
            }
            thread::sleep(TICK);
        }
        assert!(frames < 1024);
    }
    println!("REPLY={}", json!({"bytes":bytes,"frames":frames}));
    // Keep the local handle open until the parent checks the server budget.
    let mut done = String::new();
    io::stdin().read_line(&mut done).unwrap();
    drop(pipe);
}
struct Client {
    child: Child,
    out: BufReader<ChildStdout>,
}
impl Drop for Client {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        self.child.wait().unwrap();
    }
}
impl Client {
    fn spawn(cli: &Caller<'_>, space: &str, action: &str) -> Self {
        let mut child = isolated(PEER, MARKER);
        writeln!(
            child.stdin.as_mut().unwrap(),
            "{}\n{}\n{space}\n{action}",
            cli.profile.display(),
            cli.app.display()
        )
        .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Self { child, out }
    }
    fn send(&mut self, v: Value) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{v}").unwrap();
    }
    fn read(&mut self) -> Value {
        let mut buf = String::new();
        loop {
            buf.clear();
            assert!(
                self.out.read_line(&mut buf).unwrap() > 0,
                "native peer closed"
            );
            if let Some((_, s)) = buf
                .split_once("OBSERVE=")
                .or_else(|| buf.split_once("REPLY="))
            {
                return serde_json::from_str(s.trim()).unwrap();
            }
        }
    }
    fn exchange(&mut self, v: Value) -> Value {
        self.send(v);
        self.read()
    }
    fn observe(cli: &Caller<'_>, space: &str) -> Self {
        let mut c = Self::spawn(cli, space, "observe");
        let desc = c.read();
        assert_eq!(desc["project"], space, "{desc}");
        assert_eq!(desc["capabilities"], json!(observer::CAPABILITIES));
        let page = c.exchange(json!({"op":"project.open"}));
        assert_eq!(page["space"], space, "{page}");
        c
    }
    fn snapshot(&mut self, space: &str) -> Value {
        let page = self.exchange(json!({"op":"project.snapshot","space":space}));
        assert_eq!(page["subscription"]["seq"], 0, "{page}");
        page
    }
}
fn call(cli: &Caller<'_>, space: &str, action: &str) -> Value {
    Client::spawn(cli, space, action).read()
}
fn setup(cli: &Caller<'_>) {
    let a = call(cli, A, "pair");
    let b = call(cli, B, "pair");
    assert_eq!(a["type"], "paired", "{a}");
    assert_eq!(b["type"], "paired", "{b}");
    assert_ne!(a["registration_id"], b["registration_id"]);
}

fn drain(host: &Host) {
    let until = Instant::now() + SHORT;
    while host.shared.limits.usage().0 > 0 && Instant::now() < until {
        thread::sleep(TICK)
    }
    let (connections, pending, bytes, _, _) = host.shared.limits.usage();
    assert_eq!((connections, pending, bytes), (0, 0, 0));
}
#[test]
fn peer() {
    if std::env::args().any(|s| s == MARKER) {
        return child_client();
    }
    let profile = Temp::new();
    let app = Temp::new();
    let cli = Caller {
        profile: &profile.0,
        app: &app.0,
    };
    seed(&cli);
    cli.host(|host| exercise(host, &cli));
    cli.host(|_| {
        assert_eq!(call(&cli, A, "status")["code"], "pairing_required");
        assert_eq!(call(&cli, B, "status")["project"], B);
    });
}

fn exercise(host: &Host, cli: &Caller<'_>) {
    setup(cli);
    assert_eq!(cli.call("status", Value::Null)["code"], "pairing_required");
    let mut a = Client::observe(cli, A);
    let mut b = Client::observe(cli, B);
    let first = a.snapshot(A);
    let second = b.snapshot(B);
    let next = |space: &str, page: &Value, wait: u64| json!({"op":"events.next","space":space,"cursor":page["subscription"]["cursor"],"wait_ms":wait});
    assert_eq!(b.exchange(next(B, &first, 0)), json!({"status":"reset"}));
    for forged in [
        json!({"op":"project.open","space":B}),
        json!({"op":"project.open","space":A,"owner_id":"forged"}),
        json!({"op":"input.stage","space":A,"mode":"new","text":"read-only"}),
    ] {
        let mut stranger = Client::observe(cli, A);
        let result = stranger.exchange(forged);
        assert_eq!(result["type"], "error", "{result}");
        assert!(result.get("sessions").is_none() && result.get("tasks").is_none());
    }
    // Do not consume A's next response. B can still submit through its
    // separate execution channel and the observer may only resnapshot.
    a.send(next(A, &first, 1000));
    let mut writer = Client::spawn(cli, B, "checklist");
    let receipt = writer.exchange(json!({"action":"submit","text":GOAL}));
    assert_eq!(receipt["status"], "accepted", "{receipt}");
    drop(writer);
    assert_eq!(b.exchange(next(B, &second, 0))["status"], "reset");
    let page = b.snapshot(B);
    assert_eq!(page["tasks"].as_array().unwrap().len(), 1);
    assert!(page["tasks"][0]["task_ref"].is_string());
    assert!(!page
        .to_string()
        .contains(receipt["task_id"].as_str().unwrap()));
    assert!(page.get("sessions").is_none() && page.get("recovery_revision").is_none());
    assert_eq!(a.read()["status"], "idle");
    let snapshot = a.snapshot(A);
    assert_eq!(snapshot["tasks"], json!([]));
    // Keep 13 tabs idle after their snapshots. All 15 ordinary slots
    // now belong to real, authenticated native connections.
    let mut tabs = vec![];
    for _ in 0..13 {
        let mut tab = Client::observe(cli, A);
        assert_eq!(tab.snapshot(A)["tasks"], json!([]));
        tabs.push(tab);
    }
    assert_eq!(host.shared.limits.usage().0, 15);
    assert_eq!(call(cli, B, "status")["code"], "busy");
    let mut times = vec![];
    for _ in 0..20 {
        let now = Instant::now();
        assert_eq!(b.exchange(next(B, &page, 0))["status"], "idle");
        times.push(now.elapsed());
    }
    times.sort();
    a.send(next(A, &snapshot, 1000));
    let start = Instant::now();
    assert_eq!(call(cli, A, "revoke")["type"], "revoked");
    let elapsed = start.elapsed();
    let mut stopped = a.read();
    if stopped["status"] == "idle" {
        stopped = a.read();
    }
    assert_eq!(stopped["type"], "error");
    for mut tab in tabs {
        // Revocation must be observable even with the parent's stdin
        // still open and without any further frames.
        let deadline = Instant::now() + SHORT;
        while tab.child.try_wait().unwrap().is_none() && Instant::now() < deadline {
            thread::sleep(TICK);
        }
        assert!(tab.child.try_wait().unwrap().is_some());
        assert_eq!(tab.read()["type"], "error");
    }
    assert_eq!(b.exchange(next(B, &page, 0))["status"], "idle");
    println!(
        "observer RTT p50={:?} p95={:?} revoke incl. process={elapsed:?}, budget={:?}",
        times[9],
        times[18],
        host.shared.limits.usage()
    );
    drop((a, b));
    drain(host);
    assert_eq!(call(cli, A, "restore")["code"], "pairing_required");
    assert_eq!(call(cli, B, "status")["project"], B);
}

#[test]
fn unread_pipe_and_idle_observer_return_their_reservations() {
    let profile = Temp::new();
    let app = Temp::new();
    let cli = Caller {
        profile: &profile.0,
        app: &app.0,
    };
    seed(&cli);
    cli.host(|host| {
        setup(&cli);
        let mut idle = Client::observe(&cli, B);
        let start = Instant::now();
        let mut slow = Client::spawn(&cli, A, "unread");
        let full = slow.read();
        assert!(full["bytes"].as_u64().unwrap() >= 60 * 1024, "{full}");
        let end = Instant::now() + SHORT;
        while host.shared.limits.usage().0 > 1 && Instant::now() < end {
            thread::sleep(TICK);
        }
        let (count, pending, allocated, _, _) = host.shared.limits.usage();
        assert_eq!((count, pending, allocated), (1, 0, limits::SESSION));
        assert!(slow.child.try_wait().unwrap().is_none());
        assert_eq!(call(&cli, A, "status")["project"], A);
        drop(slow);
        let until = start + Duration::from_secs(36);
        while idle.child.try_wait().unwrap().is_none() && Instant::now() < until {
            thread::sleep(TICK);
        }
        assert!(idle.child.try_wait().unwrap().is_some());
        assert!(start.elapsed() >= Duration::from_secs(29));
        assert_eq!(idle.read()["type"], "error");
        drain(host);
        println!(
            "unread pipe {full}, idle exit {:?}, budgets drained",
            start.elapsed()
        );
    });
}

#[test]
fn revoke_during_confirmation_blocks_only_that_registration() {
    static WAIT: AtomicBool = AtomicBool::new(false);
    static DISPLAYED: AtomicBool = AtomicBool::new(false);
    let profile = Temp::new();
    let app = Temp::new();
    let cli = Caller {
        profile: &profile.0,
        app: &app.0,
    };
    seed(&cli);
    let ui = lite::Lite::spawn(|_| {
        if WAIT.load(Ordering::Acquire) {
            DISPLAYED.store(true, Ordering::Release);
            let end = Instant::now() + Duration::from_secs(15);
            while WAIT.load(Ordering::Acquire) && Instant::now() < end {
                thread::sleep(TICK)
            }
        }
        true
    })
    .unwrap();
    cli.with_ui(ui, |host| {
        setup(&cli);
        WAIT.store(true, Ordering::Release);
        let mut pending = Client::spawn(&cli, A, "checklist");
        pending.send(json!({"action":"submit","text":GOAL}));
        let end = Instant::now() + Duration::from_secs(15);
        while !DISPLAYED.load(Ordering::Acquire) && Instant::now() < end {
            thread::sleep(TICK)
        }
        assert!(DISPLAYED.load(Ordering::Acquire));
        let revoked = call(&cli, A, "revoke");
        WAIT.store(false, Ordering::Release);
        assert_eq!(revoked["type"], "revoked");
        assert_eq!(pending.read()["type"], "error");
        assert!(host.shared.work.accepted.lock().unwrap().is_empty());
        let mut b = Client::spawn(&cli, B, "checklist");
        assert_eq!(
            b.exchange(json!({"action":"submit","text":GOAL}))["status"],
            "accepted"
        );
        let accepted = host.shared.work.accepted.lock().unwrap();
        assert_eq!(accepted.len(), 1);
        assert_eq!(accepted[0].0, B);
    });
}

#[test]
#[ignore = "requires the built desktop SDK test consumer and Node"]
fn sdk_consumer() {
    let profile = Temp::new();
    let app = Temp::new();
    let cli = Caller {
        profile: &profile.0,
        app: &app.0,
    };
    seed(&cli);
    cli.host(|host| {
        setup(&cli);
        let status = Command::new("node")
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop"))
            .arg("test/harnessObserve.mjs")
            .arg(std::env::current_exe().unwrap())
            .arg(cli.profile)
            .arg(cli.app)
            .arg(A)
            .status()
            .unwrap();
        assert!(status.success());
        drain(host);
    })
}
