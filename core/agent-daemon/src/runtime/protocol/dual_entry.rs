//! R1-03/04. One desktop pipe and five native clients share one resident
//! writer. This fixture is only for disposable profiles on a local host.
use super::*;
use std::sync::mpsc;
#[path = "../../../tests/desktop/console_seed.rs"]
mod console_seed;

const SAMPLES: usize = 100;
const TIMEOUT: Duration = Duration::from_secs(8);

// Each child owns its authentication proof, NPFS pipe and project refs.
// The slow observer only peeks at the byte count, never at the responses.
pub(super) fn read_peer(root: &Root, app: &Path, space: &str, slow: bool) {
    let op = if slow {
        "client.observe.v1"
    } else {
        "checklist.local.v1"
    };
    let (mut pipe, peer, page) = authenticated(root, app, space, op);
    println!("REPLY={page}");
    let mut bytes = 0;
    for line in io::stdin().lock().lines() {
        let frame: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let name = frame["op"].as_str().unwrap();
        if slow {
            assert_eq!(name, "project.snapshot");
        } else {
            assert!(matches!(
                name,
                "task.get" | "project.open" | "operation.get" | "conversation.find"
            ));
        }
        send(&mut pipe, &frame).unwrap();
        if slow {
            let start = Instant::now();
            while pipe::available(&pipe).unwrap() == bytes {
                assert!(start.elapsed() < TIMEOUT);
                thread::sleep(TICK);
            }
            bytes = pipe::available(&pipe).unwrap();
            println!("REPLY={bytes}");
        } else {
            let reply: Value = read_history_reply(&mut pipe, TIMEOUT, || peer.alive()).unwrap();
            println!("REPLY={reply}");
        }
    }
}

struct Window {
    input: io::PipeWriter,
    replies: mpsc::Receiver<Value>,
    seq: usize,
}
impl Window {
    fn send(&mut self, payload: &Value) -> String {
        self.seq += 1;
        let id = format!("00000000-0000-4000-8000-{:012x}", self.seq);
        writeln!(
            self.input,
            "{}",
            json!({"id":id,"lane":"tasks","payload":payload})
        )
        .unwrap();
        id
    }
    fn request(&mut self, payload: &Value) -> Option<Value> {
        let id = self.send(payload);
        self.receive(&id, Instant::now() + TIMEOUT)
    }
    fn receive(&self, id: &str, until: Instant) -> Option<Value> {
        loop {
            let frame = match self
                .replies
                .recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                Ok(value) => value,
                Err(mpsc::RecvTimeoutError::Timeout) => return None,
                Err(_) => panic!("desktop pipe closed"),
            };
            if frame["id"] != id {
                continue; // late response for a previously charged timeout
            }
            assert!(frame["payload"].get("ok").is_some(), "{frame}");
            return Some(frame["payload"]["ok"].clone());
        }
    }
}

fn check_page(page: &Value, reviews: usize) {
    assert_eq!(page["rows"].as_array().unwrap().len(), 50);
    assert_eq!(page["counts"]["all"], 1002);
    assert_eq!(page["counts"]["active"], 2);
    assert_eq!(page["counts"]["acceptance"], 1000 - reviews);
    assert_eq!(page["counts"]["ended"], reviews);
}

fn measure(
    cli: &Caller<'_>,
    window: &mut Window,
    space: &str,
    receipt: Value,
    reviews: &[(String, i64, String)],
) {
    let request = json!({"op":"console.snapshot","watch":true,"space":space,
        "filter":{"mode":"all","group":"all","query":""}});
    for _ in 0..5 {
        check_page(&window.request(&request).unwrap(), 0);
    }
    let spawn = |kind| {
        let mut c = Client::spawn(cli, space, kind);
        let page = c.read();
        assert_eq!(page["space"], space);
        (c, page)
    };
    let (mut slow, _) = spawn("slow");
    let (mut lookup, _) = spawn("load");
    let (mut history, _) = spawn("load");
    let (mut detail, page) = spawn("load");
    let task = &page["tasks"][0];
    assert!(task["task_ref"].is_string());
    let marker = random(16).unwrap();
    let mut submit = Client::spawn(cli, space, "checklist");
    let (opened, release) = lite::wait_for_cancel(marker.clone());
    submit.send(json!({"action":"submit","text":format!("checklist {marker}")}));
    opened
        .recv_timeout(TIMEOUT)
        .expect("Lite confirmation not displayed");
    let mut samples = vec![];
    let mut timeouts = 0;
    let mut unread = 0;
    for (i, (id, revision, hash)) in reviews.iter().take(SAMPLES).enumerate() {
        // Refresh the receipt reader's page before its connection-local
        // reference quota fills. Other readers keep their own references.
        if i > 0 && i % 40 == 0 {
            assert_eq!(
                lookup.exchange(json!({"op":"project.open"}))["space"],
                space
            );
        }
        slow.send(json!({"op":"project.snapshot","space":space}));
        history.send(
            json!({"op":"conversation.find","query":{"project_ref":space,
            "query":"核对","mode":"search","limit":12}}),
        );
        lookup.send(receipt.clone());
        detail.send(json!({"op":"task.get","space":space,"task_ref":task["task_ref"]}));
        // These share the serial task lane. Enqueue the snapshot without
        // awaiting the write, so its timing includes any head-of-line wait.
        let review = window.send(&json!({"op":"task.review","space":space,"id":id,
            "revision":revision,"hash":hash,"accept":true}));
        let start = Instant::now();
        let snapshot = window.send(&request);
        let until = start + TIMEOUT;
        let page = window
            .receive(&review, until)
            .and_then(|_| window.receive(&snapshot, until));
        let elapsed = start.elapsed().as_micros();
        if page.is_none() || elapsed >= TIMEOUT.as_micros() {
            timeouts += 1;
        }
        samples.push(elapsed);
        if let Some(page) = page {
            check_page(&page, i + 1);
        }
        assert_eq!(detail.read()["task_id"], task["id"]);
        let found = history.read();
        assert_eq!(found["local_only"], true, "{found}");
        assert!(!found["items"].as_array().unwrap().is_empty());
        let recovered = lookup.read();
        assert_eq!(recovered["status"], "accepted", "{recovered}");
        assert_eq!(recovered["task_id"], task["id"]);
        let queued = slow.read().as_u64().unwrap();
        assert!(queued > unread);
        unread = queued;
    }
    release.send(()).expect("Lite did not stay open");
    assert_eq!(submit.read()["code"], "cancelled");
    check_page(&window.request(&request).unwrap(), SAMPLES);
    assert_eq!(samples.len(), SAMPLES);
    println!("dual_entry_reads microseconds {samples:?}");
    samples.sort_unstable();
    println!(
        "n={SAMPLES} timeouts={timeouts} p50={}us p95={}us max={}us unread={unread}B",
        samples[49], samples[94], samples[99]
    );
    assert_eq!(timeouts, 0);
    assert!(samples[94] <= 300_000);
}

#[test]
#[ignore = "release-only, dual-entry 1000-task performance fixture"]
fn dual_entry_reads() {
    let profile = Temp::new();
    let app = Temp::new();
    let cli = Caller {
        profile: &profile.0,
        app: &app.0,
    };
    let root = profile.root();
    let (owner, space, reviews) = {
        let _guard = root.lock().unwrap();
        let mut ledger = root::init(&root, None).unwrap();
        let (space, reviews) = console_seed::populate(ledger.store.as_mut().unwrap(), 999);
        (ledger.owner, space, reviews)
    };
    // The thousandth historical root has a genuine registration-bound
    // submission receipt and task reference on the new protocol.
    let receipt = cli.host(|host| {
        assert_eq!(call(&cli, &space, "pair")["type"], "paired");
        let mut c = Client::spawn(&cli, &space, "checklist");
        let result = c.exchange(json!({"action":"submit","text":GOAL}));
        assert_eq!(result["task"]["state"], "completed", "{result}");
        let (project, action, op_key, digest) =
            host.shared.work.accepted.lock().unwrap().pop().unwrap();
        assert_eq!(project, space);
        json!({"op":"operation.get", "space":space, "action":action,
            "op_key":op_key, "request_digest":digest})
    });
    let _guard = root.lock().unwrap();
    let ledger = Ledger::open(&root).unwrap();
    let limits = limits::Limits::default();
    let service = Arc::new(Mutex::new(crate::local_tasks::Service::new(
        root.path.join("project-tasks/tasks.sqlite3"),
    )));
    let mut host = Host::with_ui(
        &root,
        &ledger,
        Config::open(Some(cli.app)).unwrap(),
        "desktop",
        limits.clone(),
        lite::Lite::automated_cancel().unwrap(),
        service.clone(),
    )
    .unwrap();
    thread::scope(|scope| {
        let (input, writer) = io::pipe().unwrap();
        let (reader, output) = io::pipe().unwrap();
        let (tx, replies) = mpsc::channel();
        scope.spawn(move || {
            for line in BufReader::new(reader).lines() {
                if tx
                    .send(serde_json::from_str(&line.unwrap()).unwrap())
                    .is_err()
                {
                    break;
                }
            }
        });
        let desktop = &host;
        let root = &root.path;
        scope.spawn(move || {
            crate::desktop::benchmark_connection(
                root, ledger, desktop, service, limits, input, output,
            )
        });
        let mut window = Window {
            input: writer,
            replies,
            seq: 0,
        };
        let hello = window
            .request(&json!({"op":"task_space_v1","owner":owner,"create":false}))
            .unwrap();
        assert_eq!(hello["capability"], "task_space_v1");
        measure(&cli, &mut window, &space, receipt, &reviews);
    });
    drain(&host);
    host.stop().unwrap();
}
