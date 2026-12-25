//! Unit tests only. Use a private, inactive Win32 desktop and this UI thread's
//! own HWNDs. Never switch the user's desktop, move the cursor or send input
//! to a global queue. The thread-local ticket exists for one SendMessage call.
use super::*;
use std::cell::Cell;
use windows_sys::Win32::UI::Controls::EM_LINESCROLL;

thread_local! {
    static ACCEPT: Cell<bool> = const {Cell::new(false)};
    static PRIVATE: Cell<HDESK> = const {Cell::new(null_mut())};
    static EVENT: Cell<Option<(HWND,u32)>> = const {Cell::new(None)};
    static SESSION_CHANGE: Cell<Option<u32>> = const {Cell::new(None)};
}

pub(super) struct Desktop {
    original: HDESK,
    handle: HDESK,
}
impl Desktop {
    pub(super) fn enter(accept: bool) -> Self {
        ACCEPT.with(|v| v.set(accept));
        unsafe {
            let original = GetThreadDesktop(GetCurrentThreadId());
            assert!(!original.is_null());
            let name = wide(&format!("centaurus-lite-test-{}", random(16).unwrap()));
            let handle = CreateDesktopW(
                name.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                DESKTOP_CREATEWINDOW
                    | DESKTOP_READOBJECTS
                    | DESKTOP_WRITEOBJECTS
                    | DESKTOP_CREATEMENU,
                std::ptr::null(),
            );
            assert!(
                !handle.is_null(),
                "create private desktop: {}",
                std::io::Error::last_os_error()
            );
            let desktop = Desktop { original, handle };
            assert_ne!(
                SetThreadDesktop(handle),
                0,
                "attach private desktop: {}",
                std::io::Error::last_os_error()
            );
            assert_eq!(
                desktop_name(GetThreadDesktop(GetCurrentThreadId())),
                Some(name)
            );
            assert!(!input_desktop());
            PRIVATE.with(|p| p.set(handle));
            desktop
        }
    }
}
impl Drop for Desktop {
    fn drop(&mut self) {
        PRIVATE.with(|p| p.set(null_mut()));
        unsafe {
            SetThreadDesktop(self.original);
            CloseDesktop(self.handle);
        }
    }
}

pub(super) fn isolated() -> bool {
    PRIVATE.with(|p| !p.get().is_null())
}
pub(super) fn event(hwnd: HWND, msg: u32) -> bool {
    isolated() && EVENT.with(|e| e.get() == Some((hwnd, msg)))
}
unsafe fn local(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) {
    assert!(isolated() && !input_desktop());
    assert_eq!(
        GetWindowThreadProcessId(hwnd, null_mut()),
        GetCurrentThreadId()
    );
    assert!(EVENT.with(|e| e.replace(Some((hwnd, msg)))).is_none());
    SendMessageW(hwnd, msg, w, l);
    EVENT.with(|e| e.set(None));
}

pub(super) unsafe fn drive(parent: HWND, body: HWND, no: HWND, yes: HWND, state: *const Gesture) {
    assert!(isolated() && !input_desktop());
    assert_eq!(GetActiveWindow(), parent);
    assert_eq!(GetFocus(), no);
    assert_eq!(IsWindowEnabled(yes), 0);
    for child in [no, body, yes] {
        assert_ne!(IsChild(parent, child), 0);
        assert_eq!(
            GetWindowThreadProcessId(child, null_mut()),
            GetCurrentThreadId()
        );
    }
    // Default focus, pressing Enter, or a notification alone must not grant.
    local(parent, WM_COMMAND, 0, yes as isize);
    local(yes, WM_KEYDOWN, VK_RETURN as usize, 0);
    local(yes, WM_KEYUP, VK_RETURN as usize, 0);
    assert!((*state).decision.is_none());
    let point = (12 << 16) | 12;
    if !ACCEPT.with(Cell::get) {
        // The regular PeekMessage loop consumes the release on Cancel.
        assert_ne!(PostMessageW(no, WM_LBUTTONUP, 0, point), 0);
        return;
    }
    if !bottom(body) {
        local(yes, WM_LBUTTONDOWN, 1, point);
        local(yes, WM_LBUTTONUP, 0, point);
        assert!((*state).decision.is_none());
        SetFocus(body);
        assert_eq!(GetFocus(), body);
        let lines = SendMessageW(body, EM_GETLINECOUNT, 0, 0);
        assert!(lines > 0);
        local(body, EM_LINESCROLL, 0, lines);
    }
    assert!(bottom(body) && complete(body));
    EnableWindow(yes, 1);
    SetFocus(yes);
    assert_eq!(GetFocus(), yes);
    // A release alone, or switching controls between press and release, fails.
    local(yes, WM_LBUTTONUP, 0, point);
    local(yes, WM_LBUTTONDOWN, 1, point);
    assert_eq!((*state).pressed, WM_LBUTTONDOWN);
    SetFocus(no);
    SetFocus(yes);
    local(yes, WM_LBUTTONUP, 0, point);
    assert!((*state).decision.is_none());
    local(yes, WM_LBUTTONDOWN, 1, point);
    assert!((*state).decision.is_none());
    if let Some(reason) = SESSION_CHANGE.take() {
        // Deliver only to this private window. Never change the OS session.
        assert_eq!((*state).pressed, WM_LBUTTONDOWN);
        local(parent, WM_WTSSESSION_CHANGE, reason as WPARAM, 0);
        assert!((*state).cancelled);
        local(yes, WM_LBUTTONUP, 0, point);
        assert!((*state).decision.is_none());
        return;
    }
    local(yes, WM_LBUTTONUP, 0, point);
    assert!(matches!((*state).decision, Some(Input::Mouse)));
    assert_eq!(IsWindowEnabled(yes), 0);
}

#[test]
fn session_change_invalidates_a_pending_native_click() {
    let _desktop = Desktop::enter(true);
    let question = || Question {
        chrome: disclosure::chrome("zh-TW").unwrap(),
        text: "本機授權範圍\r\n".repeat(80) + "末行",
        until: Instant::now() + Duration::from_secs(15),
        live: Arc::new(AtomicBool::new(true)),
    };
    for reason in [WTS_SESSION_LOCK, WTS_SESSION_UNLOCK, WTS_REMOTE_DISCONNECT] {
        SESSION_CHANGE.set(Some(reason));
        assert!(show(&question()).is_none());
        assert!(SESSION_CHANGE.take().is_none());
    }
    assert!(show(&question()).is_some());
}

#[test]
fn automated_native_click() {
    let ui = Lite::automated().unwrap();
    let long = Question {
        chrome: disclosure::chrome("zh-CN").unwrap(),
        text: "复核本机客户端授权范围\r\n".repeat(80) + "末行",
        until: Instant::now() + Duration::from_secs(15),
        live: Arc::new(AtomicBool::new(true)),
    };
    assert!(ui
        .submit(long)
        .unwrap()
        .recv_timeout(Duration::from_secs(15))
        .unwrap());
    first_with(&ui, Path::new("isolated-profile")).unwrap();
}
