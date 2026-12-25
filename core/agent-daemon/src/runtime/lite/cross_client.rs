//! LANG-09. A second native process changes the application preference
//! while the test host's real, private Win32 disclosure is partway through.
use super::*;
use crate::runtime::{
    application::{Application, LocalePeer},
    registry::Grant,
    tests::Temp,
};
use windows_sys::Win32::UI::Controls::EM_LINESCROLL;

const TIMEOUT: Duration = Duration::from_secs(40);

struct Probe {
    live: Arc<AtomicBool>,
    locale: &'static str,
    deadline: Instant,
    shown: SyncSender<()>,
    resume: Receiver<()>,
}
static PROBE: Mutex<Option<Probe>> = Mutex::new(None);

// Scope the pause to a fresh, synthetic request in the dual-entry fixture.
// Its isolated Lite driver will cancel once the measurement ends.
struct Wait {
    marker: String,
    shown: SyncSender<()>,
    resume: Receiver<()>,
}
static WAIT: Mutex<Option<Wait>> = Mutex::new(None);
pub(in crate::runtime) fn wait_for_cancel(marker: String) -> (Receiver<()>, SyncSender<()>) {
    let (shown, opened) = mpsc::sync_channel(1);
    let (release, resume) = mpsc::sync_channel(1);
    assert!(WAIT
        .lock()
        .unwrap()
        .replace(Wait {
            marker,
            shown,
            resume
        })
        .is_none());
    (opened, release)
}

// Only the exact question armed by this test can stop the test driver.
// Other Lite tests run on separate private desktops and never wait here.
pub(super) unsafe fn during_read(q: &Question, parent: HWND, body: HWND, no: HWND, yes: HWND) {
    let hold = WAIT.lock().unwrap().take_if(|p| q.text.contains(&p.marker));
    if let Some(p) = hold {
        assert!(automated::isolated() && !input_desktop());
        assert_eq!(GetFocus(), no);
        assert_eq!(IsWindowEnabled(yes), 0);
        p.shown.send(()).unwrap();
        let _ = p.resume.recv_timeout(Duration::from_secs(110));
        assert!(unchanged(body, &q.text));
        return;
    }
    let probe = PROBE
        .lock()
        .unwrap()
        .take_if(|p| Arc::ptr_eq(&p.live, &q.live));
    let Some(p) = probe else { return };
    assert!(automated::isolated() && !input_desktop());
    assert!(!bottom(body));
    SendMessageW(body, EM_LINESCROLL, 0, 2);
    let check = || {
        let mut s: SCROLLINFO = std::mem::zeroed();
        s.cbSize = std::mem::size_of::<SCROLLINFO>() as u32;
        s.fMask = SIF_POS;
        assert_ne!(GetScrollInfo(body, SB_VERT, &mut s), 0);
        assert!(s.nPos > 0 && !bottom(body));
        assert_eq!(IsWindowEnabled(yes), 0);
        assert_eq!(q.until, p.deadline);
        assert!(q.text.contains("Meeting 會議 核对"));
        let chrome = disclosure::chrome(p.locale).unwrap();
        assert!(
            unchanged(parent, chrome[0]) && unchanged(no, chrome[1]) && unchanged(yes, chrome[2])
        );
        assert!(unchanged(body, &q.text));
        s.nPos
    };
    let pos = check();
    p.shown.send(()).unwrap();
    p.resume.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(check(), pos);
}

#[test]
fn live_disclosure_keeps_its_language_across_clients() {
    let app_root = Temp::new();
    let profile = Temp::new();
    let root = profile.root();
    let _lock = root.lock().unwrap();
    let mut ledger = root::init(&root, None).unwrap();
    let config = Config::open(Some(&app_root.0)).unwrap();
    let mut writer = LocalePeer::start(&app_root);
    let initial = writer.call(json!({"op":"settings.locale.pair"}));
    assert_eq!(initial, json!({"uiLocale":"zh-CN","revision":1}));
    // This standalone Runtime is a follower with no Electron subscriber.
    // Its native approval must also see authenticated application updates.
    let ui = Arc::new(Lite::automated().unwrap());
    let follower = Application::start(&config, ui.clone()).unwrap();
    let space = agent_proto::digest(&("task_space_v1", &ledger.owner, "home"))[..32].to_owned();
    let grant = Grant {
        project: Some(space.clone()),
        history: true,
        checklist: true,
        id: random(16).unwrap(),
        epoch: 1,
        until: registry::now().unwrap() + registry::TTL,
        state: "active".into(),
    };
    let actor = ledger
        .authority
        .connect(&grant.id, 1, grant.until as u64)
        .unwrap();
    let store = ledger.store.as_mut().unwrap();
    store.bind_authority(actor.clone());
    let mut enqueue = |locale| {
        let op = random(16).unwrap();
        let staged = store
            .prepare_checklist(
                &actor,
                &space,
                None,
                &"Meeting 會議 核对设备并整理清单".repeat(20),
                &op,
                &random(16).unwrap(),
            )
            .unwrap();
        let digest = staged.request_digest().to_owned();
        let live = Arc::new(AtomicBool::new(true));
        let deadline = Instant::now() + TIMEOUT;
        let (shown, opened) = mpsc::sync_channel(1);
        let (release, resume) = mpsc::sync_channel(1);
        assert!(PROBE
            .lock()
            .unwrap()
            .replace(Probe {
                live: live.clone(),
                locale,
                deadline,
                shown,
                resume
            })
            .is_none());
        let result = ui
            .local(
                LocalDecision {
                    caller: &actor,
                    grant: &grant,
                    pid: std::process::id(),
                    space: &space,
                    op_key: &op,
                    digest: &digest,
                    data: &staged.preview(),
                    action: "task.submit",
                },
                live,
                deadline,
            )
            .unwrap();
        (opened, release, result, digest)
    };
    let mut active = enqueue("zh-CN");
    for (i, language) in ["en", "zh-TW", "zh-CN"].into_iter().enumerate() {
        let (opened, release, result, digest) = active;
        opened.recv_timeout(TIMEOUT).unwrap();
        let previous = ui.fifo.locale.load(Ordering::Acquire);
        // A queued request freezes at display, not at enqueue.
        active = enqueue(language);
        let reply = writer.call(json!({"op":"settings.locale.set","uiLocale":language,
            "expected_revision":i+1,"op_key":random(16).unwrap()}));
        assert_eq!(reply["status"], "committed", "{reply}");
        assert_eq!(reply["result_revision"], i + 2);
        assert_eq!(reply["result_locale"], language);
        let limit = Instant::now() + Duration::from_secs(8);
        while ui.fifo.locale.load(Ordering::Acquire) == previous {
            assert!(Instant::now() < limit, "standalone Lite missed {language}");
            std::thread::sleep(Duration::from_millis(10));
        }
        release.send(()).unwrap();
        let receipt = result.recv_timeout(TIMEOUT).unwrap();
        receipt
            .consume_task(&actor, "task.submit", &digest)
            .unwrap();
        assert!(result.try_recv().is_err());
    }
    let (opened, release, result, digest) = active;
    opened.recv_timeout(TIMEOUT).unwrap();
    release.send(()).unwrap();
    result
        .recv_timeout(TIMEOUT)
        .unwrap()
        .consume_task(&actor, "task.submit", &digest)
        .unwrap();
    // No submit or dispatch, even when all readbacks were accepted.
    assert!(store.list().unwrap()["tasks"]
        .as_array()
        .unwrap()
        .is_empty());
    follower.stop().unwrap();
}
