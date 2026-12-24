//! All UI state, handles and gesture checks belong to this thread only.
use super::*;
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    ptr::null_mut,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{RemoteDesktop::*, StationsAndDesktops::*},
    UI::{
        Controls::EM_GETLINECOUNT,
        Input::{KeyboardAndMouse::*, *},
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
pub struct Question {
    pub text: String,
    pub live: Arc<AtomicBool>,
    pub until: Instant,
}
struct Job {
    question: Question,
    reply: SyncSender<bool>,
}
pub struct Lite {
    tx: Option<SyncSender<Job>>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Lite {
    pub fn start() -> Result<Self> {
        Self::spawn(
            #[cfg(test)]
            show,
        )
    }
    pub(super) fn spawn(#[cfg(test)] display: fn(&Question) -> bool) -> Result<Self> {
        #[cfg(not(test))]
        let display = show;
        let (tx, rx) = mpsc::sync_channel::<Job>(8);
        let thread = std::thread::Builder::new()
            .name("runtime-native-confirm".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    let q = &job.question;
                    let yes = catch_unwind(AssertUnwindSafe(|| valid(q) && display(q) && valid(q)));
                    let failed = yes.is_err() || CALLBACK_FAILED.with(|x| x.get());
                    let _ = job.reply.try_send(!failed && yes.unwrap_or(false));
                    if failed {
                        let cancelled: Vec<_> = rx.try_iter().collect();
                        drop(rx);
                        for next in cancelled {
                            let _ = next.reply.try_send(false);
                        }
                        break;
                    }
                }
            })
            .map_err(|_| DENIED)?;
        Ok(Self {
            tx: Some(tx),
            thread: Some(thread),
        })
    }
    pub fn submit(&self, q: Question) -> Result<Receiver<bool>> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.tx
            .as_ref()
            .ok_or(DENIED)?
            .try_send(Job {
                question: q,
                reply: tx,
            })
            .map_err(|_| "busy")?;
        Ok(rx)
    }
}
impl Drop for Lite {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}
fn valid(q: &Question) -> bool {
    q.live.load(Ordering::Acquire) && Instant::now() < q.until
}
pub fn first(path: &Path) -> Result<()> {
    let q=Question{text:format!("首次启动 Centaurus\r\n\r\n在以下新建的资料目录创建项目库、默认项目与本机身份。保留桌面设置和缓存。不会发送任何内容，不会运行任务。\r\n\r\n{}",path.display()),live:Arc::new(AtomicBool::new(true)),until:Instant::now()+Duration::from_secs(120)};
    let ui = Lite::start()?;
    if ui.submit(q)?.recv() == Ok(true) {
        Ok(())
    } else {
        Err(DENIED)
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(self.0) != 0 {
                DestroyWindow(self.0);
            }
        }
    }
}
thread_local! {static CALLBACK_FAILED:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
struct Gesture {
    parent: HWND,
    body: HWND,
    pressed: u32,
    decision: Option<bool>,
}
unsafe fn bottom(body: HWND) -> bool {
    let mut info: SCROLLINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<SCROLLINFO>() as u32;
    info.fMask = SIF_RANGE | SIF_PAGE | SIF_POS;
    let lines = SendMessageW(body, EM_GETLINECOUNT, 0, 0);
    lines > 0
        && GetScrollInfo(body, SB_VERT, &mut info) != 0
        && info.nPage > 0
        && i64::from(info.nPos) + i64::from(info.nPage) >= lines as i64
}
// SAFETY: the child is destroyed on the creating thread before its boxed state.
// No unwind may cross the Win32 callback boundary.
unsafe extern "system" fn button(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    let checked = catch_unwind(AssertUnwindSafe(|| {
        if !matches!(
            msg,
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_KEYDOWN | WM_KEYUP | WM_KILLFOCUS | WM_CANCELMODE
        ) {
            return;
        }
        let state = data as *mut Gesture;
        let mut src = std::mem::zeroed();
        let key = matches!(msg, WM_KEYDOWN | WM_KEYUP);
        let hardware = GetCurrentInputMessageSource(&mut src) != 0
            && src.originId == IMO_HARDWARE
            && (if key {
                src.deviceType == IMDT_KEYBOARD
            } else {
                src.deviceType == IMDT_MOUSE
            });
        if hardware && msg == WM_LBUTTONDOWN {
            SetFocus(h);
        }
        let ok = hardware
            && GetForegroundWindow() == (*state).parent
            && GetFocus() == h
            && IsWindowVisible(h) != 0
            && IsWindowEnabled(h) != 0
            && bottom((*state).body);
        if !ok || msg == WM_CANCELMODE || msg == WM_KILLFOCUS {
            (*state).pressed = 0;
            return;
        }
        if key && w != VK_SPACE as usize {
            (*state).pressed = 0;
            return;
        }
        match msg {
            WM_LBUTTONDOWN => (*state).pressed = WM_LBUTTONDOWN,
            WM_KEYDOWN if l & (1 << 30) == 0 => (*state).pressed = WM_KEYDOWN,
            WM_KEYUP | WM_LBUTTONUP => {
                let down = std::mem::take(&mut (*state).pressed);
                let mut r = std::mem::zeroed();
                let point = POINT {
                    x: l as i16 as i32,
                    y: (l >> 16) as i16 as i32,
                };
                if key && down == WM_KEYDOWN
                    || !key
                        && down == WM_LBUTTONDOWN
                        && GetClientRect(h, &mut r) != 0
                        && point.x >= 0
                        && point.y >= 0
                        && point.x < r.right
                        && point.y < r.bottom
                {
                    (*state).decision = Some(true);
                }
            }
            _ => {}
        }
    }));
    if checked.is_err() {
        CALLBACK_FAILED.with(|x| x.set(true));
        (*(data as *mut Gesture)).decision = Some(false);
        return 0;
    }

    DefSubclassProc(h, msg, w, l)
}
unsafe fn unchanged(body: HWND, text: &str) -> bool {
    let expected = wide(text);
    let mut actual = vec![0u16; expected.len()];
    GetWindowTextLengthW(body) as usize + 1 == expected.len()
        && GetWindowTextW(body, actual.as_mut_ptr(), actual.len() as i32) as usize + 1
            == expected.len()
        && actual == expected
}
fn show(q: &Question) -> bool {
    // System window classes have no application-defined command handler. Only
    // the private button subclass can deliver a positive decision.
    unsafe {
        let mut state = Box::new(Gesture {
            parent: null_mut(),
            body: null_mut(),
            pressed: 0,
            decision: None,
        });
        let create =
            |class: &str, text: &str, style: u32, x: i32, y: i32, w: i32, h: i32, parent: HWND| {
                CreateWindowExW(
                    0,
                    wide(class).as_ptr(),
                    wide(text).as_ptr(),
                    style,
                    x,
                    y,
                    w,
                    h,
                    parent,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
        let owner = Window(create("STATIC", "", WS_POPUP, 0, 0, 1, 1, null_mut()));
        if owner.0.is_null() {
            return false;
        }
        let win = Window(create(
            "STATIC",
            "Centaurus · 本机确认",
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            (GetSystemMetrics(SM_CXSCREEN) - 570) / 2,
            (GetSystemMetrics(SM_CYSCREEN) - 400) / 2,
            570,
            400,
            owner.0,
        ));
        if win.0.is_null() {
            return false;
        }
        let parent = win.0;
        let style = WS_CHILD | WS_VISIBLE | WS_TABSTOP;
        let body = create(
            "EDIT",
            &q.text,
            style | WS_VSCROLL | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32,
            16,
            16,
            520,
            262,
            parent,
        );
        let no = create("BUTTON", "取消", style, 282, 298, 110, 38, parent);
        let yes = create(
            "BUTTON",
            "确认并继续",
            style | WS_DISABLED,
            402,
            298,
            134,
            38,
            parent,
        );
        if body.is_null() || yes.is_null() || no.is_null() || !unchanged(body, &q.text) {
            return false;
        }
        state.parent = parent;
        state.body = body;
        if SetWindowSubclass(yes, Some(button), 1, (&mut *state as *mut Gesture) as usize) == 0
            || WTSRegisterSessionNotification(parent, 0) == 0
        {
            return false;
        }
        ShowWindow(parent, SW_SHOW);
        SetForegroundWindow(parent);
        SetFocus(no);
        let mut msg = std::mem::zeroed();
        while valid(q) && IsWindow(parent) != 0 && state.decision.is_none() {
            let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
            if desktop.is_null() {
                break;
            }
            CloseDesktop(desktop);
            if !unchanged(body, &q.text) {
                break;
            }
            EnableWindow(yes, bottom(body) as i32);
            if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                std::thread::sleep(Duration::from_millis(15));
                continue;
            }
            if matches!(
                msg.message,
                WM_QUIT | WM_CLOSE | WM_WTSSESSION_CHANGE | WM_DPICHANGED
            ) || msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize
                || msg.hwnd == no
                    && (msg.message == WM_LBUTTONUP
                        || msg.message == WM_KEYDOWN && matches!(msg.wParam, 13 | 32))
            {
                break;
            }
            if msg.message == WM_KEYDOWN && msg.wParam == VK_TAB as usize {
                let focus = GetFocus();
                SetFocus(if focus == no {
                    body
                } else if focus == body && IsWindowEnabled(yes) != 0 {
                    yes
                } else {
                    no
                });
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        WTSUnRegisterSessionNotification(parent);
        state.decision == Some(true)
            && valid(q)
            && GetForegroundWindow() == parent
            && bottom(body)
            && unchanged(body, &q.text)
    }
}

#[cfg(test)]
#[test]
fn native_disclosure_scroll() {
    use windows_sys::Win32::UI::Controls::EM_LINESCROLL;
    // Hidden Win32 controls verify the real edit control metrics. No gesture or
    // approval is generated and no foreground window is requested.
    unsafe {
        let win = Window(CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide("").as_ptr(),
            WS_POPUP,
            0,
            0,
            510,
            300,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        ));
        assert!(!win.0.is_null());
        let short = "确认本机配对";
        let style = WS_CHILD | WS_VSCROLL | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32;
        let body = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            wide(short).as_ptr(),
            style,
            0,
            0,
            500,
            250,
            win.0,
            null_mut(),
            null_mut(),
            null_mut(),
        );
        assert!(unchanged(body, short) && bottom(body));
        let long = "授权范围\r\n".repeat(80) + "结束";
        SetWindowTextW(body, wide(&long).as_ptr());
        assert!(!unchanged(body, short) && unchanged(body, &long) && !bottom(body));
        SendMessageW(body, EM_LINESCROLL, 0, 90);
        assert!(bottom(body))
    }
}
