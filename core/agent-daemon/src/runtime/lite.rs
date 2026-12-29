//! All UI state, handles and gesture checks belong to this thread only.
use super::*;
#[cfg(test)]
mod automated;
#[cfg(test)]
mod cross_client;
#[cfg(test)]
pub(super) use cross_client::wait_for_cancel;
mod disclosure;
pub(crate) use disclosure::BotModel;
pub(crate) use disclosure::{capabilities, LocalDecision, Pairing, Receipt};
use std::{
    collections::VecDeque,
    panic::{catch_unwind, AssertUnwindSafe},
    ptr::null_mut,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc, Condvar, Mutex,
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{RemoteDesktop::*, StationsAndDesktops::*, Threading::GetCurrentThreadId},
    UI::{
        Controls::{EM_GETLINECOUNT, EM_GETRECT},
        Input::{KeyboardAndMouse::*, *},
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
pub struct Question {
    pub chrome: [&'static str; 3],
    pub text: String,
    pub live: Arc<AtomicBool>,
    pub until: Instant,
}
#[derive(Clone, Copy)]
enum Input {
    Mouse,
    Space,
}
struct Readback {
    input: Input,
    text: String,
}
struct Display {
    #[cfg(test)]
    stub: Option<fn(&Question) -> bool>,
    #[cfg(test)]
    automated: Option<bool>,
}
impl Display {
    fn show(&self, q: &Question) -> Option<Readback> {
        #[cfg(test)]
        if let Some(display) = self.stub {
            return display(q).then(|| Readback {
                input: Input::Space,
                text: q.text.clone(),
            });
        }
        show(q)
    }
}
enum Job {
    First(Question, SyncSender<bool>),
    Pair(Box<disclosure::Pending>),
}
impl Job {
    fn cancel(self) {
        if let Self::First(_, reply) = self {
            let _ = reply.try_send(false);
        }
    }
}
#[derive(Default)]
struct Queue {
    waiting: VecDeque<Job>,
    recalls: Vec<std::sync::Weak<AtomicBool>>,
    closed: bool,
}
#[derive(Default)]
struct Fifo {
    queue: Mutex<Queue>,
    signal: Condvar,
    invalidated: Arc<AtomicBool>,
    locale: std::sync::atomic::AtomicUsize,
}
impl Fifo {
    fn next(&self) -> Option<Job> {
        let mut q = self.queue.lock().ok()?;
        while !q.closed && q.waiting.is_empty() {
            q = self.signal.wait(q).ok()?;
        }
        q.waiting.pop_front()
    }
    fn close(&self) {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.closed = true;
        // Revoke both the foreground and worker SQL gates even when the
        // client sends no more frames after the confirmation thread exits.
        for live in q.recalls.drain(..).filter_map(|gate| gate.upgrade()) {
            live.store(false, Ordering::Release);
        }
        self.invalidated.store(true, Ordering::Release);
        let cancelled = std::mem::take(&mut q.waiting);
        self.signal.notify_one();
        drop(q);
        for job in cancelled {
            job.cancel();
        }
    }
}
pub struct Lite {
    fifo: Arc<Fifo>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Lite {
    // Activation and shutdown use the same lock. A late negotiation cannot
    // re-enable recall after shutdown or keep an old channel alive.
    pub(crate) fn activate_recall(&self, gate: &Arc<AtomicBool>) -> bool {
        let Ok(mut q) = self.fifo.queue.lock() else {
            return false;
        };
        if q.closed {
            return false;
        }
        q.recalls.retain(|r| r.strong_count() != 0);
        q.recalls.push(Arc::downgrade(gate));
        gate.store(true, Ordering::Release);
        true
    }
    #[cfg(test)]
    pub(crate) fn stop_for_test(&self) {
        self.fifo.close();
    }

    pub fn start() -> Result<Self> {
        Self::start_with(Display {
            #[cfg(test)]
            stub: None,
            #[cfg(test)]
            automated: None,
        })
    }
    #[cfg(test)]
    pub(crate) fn spawn(display: fn(&Question) -> bool) -> Result<Self> {
        Self::start_with(Display {
            stub: Some(display),
            automated: None,
        })
    }
    #[cfg(test)]
    pub(crate) fn automated() -> Result<Self> {
        Self::start_with(Display {
            stub: None,
            automated: Some(true),
        })
    }
    #[cfg(test)]
    pub(crate) fn automated_cancel() -> Result<Self> {
        Self::start_with(Display {
            stub: None,
            automated: Some(false),
        })
    }
    fn start_with(display: Display) -> Result<Self> {
        let fifo = Arc::new(Fifo::default());
        let jobs = fifo.clone();
        let session = random(16)?;
        let thread = std::thread::Builder::new()
            .name("runtime-native-confirm".into())
            .spawn(move || {
                let _ = catch_unwind(AssertUnwindSafe(|| {
                    #[cfg(test)]
                    let _desktop = display.automated.map(automated::Desktop::enter);
                    let mut sequence = 0u64;
                    while let Some(job) = jobs.next() {
                        let Some(next) = sequence.checked_add(1) else {
                            job.cancel();
                            break;
                        };
                        sequence = next;
                        match job {
                            Job::First(q, reply) => {
                                let yes = catch_unwind(AssertUnwindSafe(|| {
                                    valid(&q) && display.show(&q).is_some() && valid(&q)
                                }));
                                let failed = yes.is_err() || CALLBACK_FAILED.with(|x| x.get());
                                let _ = reply.try_send(!failed && yes.unwrap_or(false));
                                if failed {
                                    break;
                                }
                            }
                            Job::Pair(pending) => {
                                let _ = pending.pop(
                                    &session,
                                    sequence,
                                    &display,
                                    &jobs.invalidated,
                                    jobs.locale.load(Ordering::Acquire),
                                );
                                if CALLBACK_FAILED.with(|x| x.get()) {
                                    break;
                                }
                            }
                        }
                    }
                }));
                jobs.close();
            })
            .map_err(|_| DENIED)?;
        Ok(Self {
            fifo,
            thread: Some(thread),
        })
    }
    fn enqueue(&self, job: Job) -> Result<()> {
        let mut q = self.fifo.queue.lock().map_err(|_| DENIED)?;
        if q.closed {
            return Err(DENIED);
        }
        q.waiting.retain(|j| !matches!(j,Job::Pair(p) if !p.live()));
        if q.waiting.len() >= 8 {
            return Err("busy");
        }
        q.waiting.push_back(job);
        self.fifo.signal.notify_one();
        Ok(())
    }
    // Bootstrap is the only raw-text prompt. It can never return a Receipt.
    fn bootstrap(&self, q: Question) -> Result<Receiver<bool>> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.enqueue(Job::First(q, tx))?;
        Ok(rx)
    }
    #[cfg(test)]
    pub fn submit(&self, q: Question) -> Result<Receiver<bool>> {
        self.bootstrap(q)
    }
}
impl Drop for Lite {
    fn drop(&mut self) {
        self.fifo.close();
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}
fn valid(q: &Question) -> bool {
    q.live.load(Ordering::Acquire) && Instant::now() < q.until
}
#[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
thread_local! {
    // Only the verified package fixture can arm a single launch on its
    // own test thread. No command line, environment or IPC approval flag.
    pub(in crate::runtime) static FIRST_FIXTURE: std::cell::Cell<Option<PathBuf>> =
        const { std::cell::Cell::new(None) };
}
pub fn first(path: &Path) -> Result<()> {
    #[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
    if let Some(expected) = FIRST_FIXTURE.take() {
        assert_eq!(path, expected);
        return first_with(&Lite::automated()?, path);
    }
    first_with(&Lite::start()?, path)
}
pub(super) fn first_with(ui: &Lite, path: &Path) -> Result<()> {
    let q=Question{chrome:disclosure::chrome("zh-CN")?,text:format!("首次启动 Centaurus\r\n\r\n在以下新建的资料目录创建项目库、默认项目与本机身份。保留桌面设置和缓存。不会发送任何内容，不会运行任务。\r\n\r\n{}",path.display()),live:Arc::new(AtomicBool::new(true)),until:Instant::now()+Duration::from_secs(120)};
    if ui.bootstrap(q)?.recv() == Ok(true) {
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
    decision: Option<Input>,
    cancelled: bool,
}
unsafe fn desktop_name(desktop: HDESK) -> Option<Vec<u16>> {
    let mut name = vec![0u16; 256];
    let mut n = 0;
    if GetUserObjectInformationW(desktop, UOI_NAME, name.as_mut_ptr().cast(), 512, &mut n) == 0
        || !(4..=512).contains(&n)
        || n % 2 != 0
    {
        return None;
    }
    name.truncate(n as usize / 2);
    Some(name)
}
// An input desktop being openable is insufficient when disconnected or locked.
// Both handles must name the same desktop in the process window station.
unsafe fn input_desktop() -> bool {
    let current = GetThreadDesktop(GetCurrentThreadId());
    let input = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
    if input.is_null() {
        return false;
    }
    let expected = desktop_name(input);
    CloseDesktop(input);
    expected.is_some() && !current.is_null() && expected == desktop_name(current)
}
unsafe fn interactive() -> bool {
    #[cfg(test)]
    if automated::isolated() {
        return true;
    }
    if !input_desktop() {
        return false;
    }
    let mut data = null_mut();
    let mut bytes = 0;
    if WTSQuerySessionInformationW(
        WTS_CURRENT_SERVER_HANDLE,
        WTS_CURRENT_SESSION,
        WTSSessionInfoEx,
        &mut data,
        &mut bytes,
    ) == 0
        || data.is_null()
    {
        return false;
    }
    let open = if bytes as usize >= std::mem::size_of::<WTSINFOEXW>() {
        let info = &*data.cast::<WTSINFOEXW>();
        info.Level == 1
            && info.Data.WTSInfoExLevel1.SessionState == WTSActive
            && info.Data.WTSInfoExLevel1.SessionFlags as u32 == WTS_SESSIONSTATE_UNLOCK
    } else {
        false
    };
    WTSFreeMemory(data.cast());
    open
}
unsafe fn foreground(parent: HWND) -> bool {
    #[cfg(test)]
    if automated::isolated() {
        return GetActiveWindow() == parent;
    }
    GetForegroundWindow() == parent
}
unsafe fn present(parent: HWND, no: HWND) {
    #[cfg(test)]
    if automated::isolated() {
        ShowWindow(parent, SW_SHOWNOACTIVATE);
        SetActiveWindow(parent);
        SetFocus(no);
        return;
    }
    ShowWindow(parent, SW_SHOW);
    SetForegroundWindow(parent);
    SetFocus(no);
}
unsafe fn complete(body: HWND) -> bool {
    let style = GetWindowLongW(body, GWL_STYLE) as u32;
    let required = (ES_MULTILINE | ES_READONLY) as u32;
    let mut area: RECT = std::mem::zeroed();
    let mut client: RECT = std::mem::zeroed();
    SendMessageW(body, EM_GETRECT, 0, (&mut area as *mut RECT) as isize);
    style & required == required
        && style & (WS_HSCROLL | ES_AUTOHSCROLL as u32) == 0
        && GetClientRect(body, &mut client) != 0
        && area.left >= 0
        && area.top >= 0
        && area.right <= client.right
        && area.bottom <= client.bottom
        && area.right - area.left >= 120
        && area.bottom > area.top
}
unsafe fn bottom(body: HWND) -> bool {
    let mut info: SCROLLINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<SCROLLINFO>() as u32;
    info.fMask = SIF_RANGE | SIF_PAGE | SIF_POS;
    let lines = SendMessageW(body, EM_GETLINECOUNT, 0, 0);
    lines > 0
        && complete(body)
        && GetScrollInfo(body, SB_VERT, &mut info) != 0
        && info.nPage > 0
        && i64::from(info.nPos) + i64::from(info.nPage) >= lines as i64
}
// WTS and DPI changes can arrive synchronously, without a queued MSG.
unsafe extern "system" fn owner_event(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    let checked = catch_unwind(AssertUnwindSafe(|| {
        if matches!(
            msg,
            WM_WTSSESSION_CHANGE | WM_DPICHANGED | WM_DISPLAYCHANGE | WM_FONTCHANGE | WM_CLOSE
        ) {
            (*(data as *mut Gesture)).cancelled = true;
        }
    }));
    if checked.is_err() {
        CALLBACK_FAILED.with(|x| x.set(true));
        (*(data as *mut Gesture)).cancelled = true;
        return 0;
    }
    DefSubclassProc(h, msg, w, l)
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
        #[cfg(test)]
        let hardware = if automated::isolated() {
            automated::event(h, msg)
        } else {
            hardware
        };
        if hardware && msg == WM_LBUTTONDOWN {
            SetFocus(h);
        }
        let ok = hardware
            && !(*state).cancelled
            && (*state).decision.is_none()
            && foreground((*state).parent)
            && GetFocus() == h
            && IsWindowVisible(h) != 0
            && IsWindowEnabled(h) != 0
            && bottom((*state).body)
            && interactive();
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
                    (*state).decision = Some(if key { Input::Space } else { Input::Mouse });
                    EnableWindow(h, 0);
                }
            }
            _ => {}
        }
    }));
    if checked.is_err() {
        CALLBACK_FAILED.with(|x| x.set(true));
        (*(data as *mut Gesture)).cancelled = true;
        return 0;
    }

    // Never let a synthetic mouse message capture the system pointer.
    #[cfg(test)]
    if automated::event(h, msg) {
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
fn show(q: &Question) -> Option<Readback> {
    // System window classes have no application-defined command handler. Only
    // the private button subclass can deliver a positive decision.
    unsafe {
        if !interactive() {
            return None;
        }
        let mut state = Box::new(Gesture {
            parent: null_mut(),
            body: null_mut(),
            pressed: 0,
            decision: None,
            cancelled: false,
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
            return None;
        }
        let win = Window(create(
            "STATIC",
            q.chrome[0],
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            (GetSystemMetrics(SM_CXSCREEN) - 570) / 2,
            (GetSystemMetrics(SM_CYSCREEN) - 400) / 2,
            570,
            400,
            owner.0,
        ));
        if win.0.is_null() {
            return None;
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
        let no = create("BUTTON", q.chrome[1], style, 282, 298, 110, 38, parent);
        let yes = create(
            "BUTTON",
            q.chrome[2],
            style | WS_DISABLED,
            402,
            298,
            134,
            38,
            parent,
        );
        if body.is_null() || yes.is_null() || no.is_null() || !unchanged(body, &q.text) {
            return None;
        }
        let intact = || {
            unchanged(body, &q.text)
                && unchanged(parent, q.chrome[0])
                && unchanged(yes, q.chrome[2])
                && unchanged(no, q.chrome[1])
        };
        state.parent = parent;
        state.body = body;
        let context = std::ptr::addr_of_mut!(*state) as usize;
        if SetWindowSubclass(yes, Some(button), 1, context) == 0
            || SetWindowSubclass(parent, Some(owner_event), 1, context) == 0
            || WTSRegisterSessionNotification(parent, 0) == 0
        {
            return None;
        }
        present(parent, no);
        #[cfg(test)]
        if automated::isolated() {
            cross_client::during_read(q, parent, body, no, yes);
            automated::drive(parent, body, no, yes, std::ptr::addr_of!(*state));
        }
        let mut msg = std::mem::zeroed();
        while valid(q) && IsWindow(parent) != 0 && state.decision.is_none() && !state.cancelled {
            if !input_desktop() || !intact() {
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
        let input = state.decision?;
        if !state.cancelled
            && !CALLBACK_FAILED.with(|x| x.get())
            && valid(q)
            && interactive()
            && foreground(parent)
            && bottom(body)
            && intact()
        {
            // The immutable source is byte-for-byte identical to native readback.
            Some(Readback {
                input,
                text: q.text.clone(),
            })
        } else {
            None
        }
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
