//! API keys are entered in a daemon-owned Win32 dialog. The window receives
//! only public model metadata and never displays an existing secret.
use std::{
    cell::{Cell, RefCell},
    ptr::null_mut,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use windows_sys::Win32::{
    Foundation::{GetLastError, SetLastError, HWND, LPARAM, WPARAM},
    UI::{
        Controls::{EM_EMPTYUNDOBUFFER, EM_SETLIMITTEXT},
        WindowsAndMessaging::*,
    },
};
use zeroize::Zeroizing;

const INPUT: i32 = 100;
const LIMIT: usize = 4096;
const INVALID: &str = "ERR_CUSTOM_INPUT";
const FAILED: &str = "ERR_CUSTOM_STORE";
const SHOW: u32 = WM_APP + 1;

#[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
const CAPPED_SOL: &str = concat!(
    "隔离联网测试 · OpenAI · api.openai.com · gpt-6.1-sol\r\n\r\n",
    "点击「授权测试」仅授权本次最多 2 次固定合成请求。\r\n",
    "1. 试跑，请模型原样返回随机 B2 短码。\r\n",
    "2. 试跑通过后委托模型返回 B2-OK。\r\n",
    "第二次发出后模拟本机暂停与撤权，已发请求仍可能计费。\r\n",
    "不发送历史消息，不使用工具，不重试。\r\n\r\n",
    "两次按标准费率合计在本机预留最多 0.122880 美元。\r\n",
    "仅限已在服务商设置费用硬上限的专用测试密钥。\r\n",
    "密钥仅用 Windows DPAPI 加密存入临时资料根，测试结束清理。",
);

thread_local! {
    // DialogBox runs the callback synchronously on the calling thread.
    // No raw pointers to Rust memory are accepted from window messages.
    static ENTERED: Cell<Option<Zeroizing<Vec<u16>>>> = const { Cell::new(None) };
    static LEASE: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

fn decode(units: &[u16], existing: bool) -> Result<Zeroizing<String>, &'static str> {
    if units.is_empty() && existing {
        return Ok(Zeroizing::new(String::new()));
    }
    if !(8..=LIMIT).contains(&units.len()) || !units.iter().all(|c| (33..=126).contains(c)) {
        return Err(INVALID);
    }
    let mut key = Zeroizing::new(String::with_capacity(units.len()));
    key.extend(units.iter().map(|&c| c as u8 as char));
    Ok(key)
}

// Standard DLGTEMPLATE followed by DWORD-aligned DLGITEMTEMPLATE records.
// Only the fixed control classes below are instantiated.
fn template(details: &str, remove: bool) -> Vec<u32> {
    const BUTTON: u16 = 0x80;
    const EDIT: u16 = 0x81;
    const STATIC: u16 = 0x82;
    let style = WS_POPUP
        | WS_CAPTION
        | WS_SYSMENU
        | (DS_SETFONT | DS_MODALFRAME | DS_CENTER | DS_SETFOREGROUND) as u32;
    let bottom = if remove { 87 } else { 147 };
    let confirm = if remove { "移除" } else { "保存" };
    #[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
    let (bottom, confirm) = if !remove && details == CAPPED_SOL {
        (184, "授权测试")
    } else {
        (bottom, confirm)
    };
    let mut words = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        if remove { 3 } else { 4 },
        0,
        0,
        372,
        bottom + 28,
        0,
        0,
    ];
    words.extend("Centaurus · API Key\0".encode_utf16());
    words.push(9);
    words.extend("Microsoft YaHei UI\0".encode_utf16());
    let mut item = |class, id, [x, y, w, h]: [u16; 4], flags, label: &str| {
        if words.len() % 2 != 0 {
            words.push(0);
        }
        let style: u32 = WS_CHILD | WS_VISIBLE | flags;
        words.extend([
            style as u16,
            (style >> 16) as u16,
            0,
            0,
            x,
            y,
            w,
            h,
            id,
            0xffff,
            class,
        ]);
        words.extend(label.encode_utf16());
        words.extend([0, 0]); // End of title and zero creation data.
    };
    item(
        STATIC,
        101,
        [10, 9, 352, bottom - if remove { 12 } else { 36 }],
        0,
        details,
    );
    if !remove {
        item(
            EDIT,
            INPUT as u16,
            [10, bottom - 25, 352, 17],
            WS_TABSTOP | WS_BORDER | (ES_PASSWORD | ES_AUTOHSCROLL) as u32,
            "",
        );
    }
    item(
        BUTTON,
        IDCANCEL as u16,
        [246, bottom, 54, 18],
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        "取消",
    );
    item(
        BUTTON,
        IDOK as u16,
        [308, bottom, 54, 18],
        WS_TABSTOP,
        confirm,
    );
    if words.len() % 2 != 0 {
        words.push(0);
    }
    words
        .chunks_exact(2)
        .map(|p| u32::from(p[0]) | (u32::from(p[1]) << 16))
        .collect()
}

unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, w: WPARAM, _: LPARAM) -> isize {
    let mut result = match msg {
        WM_INITDIALOG => {
            // Allow one extra character to reject overlong pastes instead of
            // silently storing the first 4096 characters.
            SendDlgItemMessageW(hwnd, INPUT, EM_SETLIMITTEXT, LIMIT + 1, 0);
            if SetTimer(hwnd, 1, 120_000, None) == 0
                || SetTimer(hwnd, 2, 200, None) == 0
                || PostMessageW(hwnd, SHOW, 0, 0) == 0
            {
                EndDialog(hwnd, -1);
            }
            return 1;
        }
        SHOW => {
            // A hidden console launch may override the first ShowWindow call.
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            return 1;
        }
        WM_COMMAND if w as u16 == IDOK as u16 => IDOK as isize,
        WM_COMMAND if w as u16 == IDCANCEL as u16 => IDCANCEL as isize,
        WM_TIMER
            if w == 2
                && LEASE
                    .try_with(|s| {
                        s.borrow()
                            .as_ref()
                            .is_some_and(|v| v.load(Ordering::Acquire))
                    })
                    .unwrap_or(false) =>
        {
            return 1
        }
        WM_CLOSE | WM_TIMER => IDCANCEL as isize,
        _ => return 0,
    };
    KillTimer(hwnd, 1);
    KillTimer(hwnd, 2);
    if !GetDlgItem(hwnd, INPUT).is_null() {
        if result == IDOK as isize {
            let mut buf = Zeroizing::new(vec![0u16; LIMIT + 2]);
            SetLastError(0);
            let len = GetDlgItemTextW(hwnd, INPUT, buf.as_mut_ptr(), buf.len() as i32);
            if len == 0 && GetLastError() != 0 {
                result = -1;
            } else {
                buf.truncate(len as usize);
                if ENTERED.try_with(|slot| slot.set(Some(buf))).is_err() {
                    result = -1;
                }
            }
        }
        SetDlgItemTextW(hwnd, INPUT, [0].as_ptr());
        SendDlgItemMessageW(hwnd, INPUT, EM_EMPTYUNDOBUFFER, 0, 0);
    }
    EndDialog(hwnd, result);
    1
}

fn prompt(
    details: &str,
    remove: bool,
    live: &Arc<AtomicBool>,
) -> Result<Option<Zeroizing<Vec<u16>>>, &'static str> {
    // A NUL or an ordinal marker would shift the binary template's fields.
    if details.contains(['\0', '\u{ffff}']) || details.len() > 1024 {
        return Err(INVALID);
    }
    if !live.load(Ordering::Acquire) {
        return Ok(None);
    }
    LEASE.set(Some(live.clone()));
    let dlg = template(details, remove);
    ENTERED.set(None);
    // SAFETY: the DWORD-aligned template stays alive for the full modal loop.
    let choice = unsafe {
        DialogBoxIndirectParamW(null_mut(), dlg.as_ptr().cast(), null_mut(), Some(dialog), 0)
    };
    let value = ENTERED.take();
    LEASE.take();
    if !live.load(Ordering::Acquire) {
        return Ok(None);
    }
    match choice {
        n if n == IDOK as isize && remove => Ok(Some(Zeroizing::new(Vec::new()))),
        n if n == IDOK as isize => value.map(Some).ok_or(FAILED),
        n if n == IDCANCEL as isize => Ok(None),
        _ => Err(FAILED),
    }
}

fn display_model(model: &str) -> Result<String, &'static str> {
    if !(1..=128).contains(&model.len())
        || !model.as_bytes()[0].is_ascii_alphanumeric()
        || !model
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.:-/".contains(&c))
    {
        return Err(INVALID);
    }
    // Wrap long identifiers explicitly so the full destination is visible.
    Ok(model
        .as_bytes()
        .chunks(42)
        .map(|s| String::from_utf8_lossy(s))
        .collect::<Vec<_>>()
        .join("\r\n"))
}

pub(super) fn ask(
    provider: &str,
    model: &str,
    url: &str,
    existing: bool,
    live: &Arc<AtomicBool>,
) -> Result<Option<Zeroizing<String>>, &'static str> {
    let model = display_model(model)?;
    let hint = if existing {
        "输入新密钥，留空可沿用已保存的密钥。"
    } else {
        "输入服务商提供的密钥。"
    };
    let details = format!("{provider} · {model}\r\n{url}\r\n\r\n密钥由 Windows 加密保存在本机。保存时不会发送请求。\r\nAPI Key   {hint}");
    prompt(&details, false, live)?
        .map(|buf| decode(&buf, existing))
        .transpose()
}

#[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
pub(super) fn capped_sol(
    live: &Arc<AtomicBool>,
) -> Result<Option<Zeroizing<String>>, &'static str> {
    prompt(CAPPED_SOL, false, live)?
        .map(|buf| decode(&buf, false))
        .transpose()
}

pub(super) fn confirm_remove(provider: &str, model: &str, live: &Arc<AtomicBool>) -> bool {
    let Ok(model) = display_model(model) else {
        return false;
    };
    let details = format!(
        "移除 {provider} 在本机的模型配置和密钥？\r\n{model}\r\n\r\n服务商平台上的密钥仍然有效。"
    );
    matches!(prompt(&details, true, live), Ok(Some(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(test, debug_assertions, feature = "runtime-isolation"))]
    #[test]
    fn capped_sol_discloses_the_test_and_defaults_to_cancel() {
        let closed = Arc::new(AtomicBool::new(false));
        assert!(matches!(capped_sol(&closed), Ok(None)));
        let dlg = template(CAPPED_SOL, false);
        let default = WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON as u32;
        let button = dlg.iter().position(|&v| v == default).unwrap();
        assert_eq!(dlg[button + 4] as u16, IDCANCEL as u16);
        assert_eq!(dlg.iter().filter(|&&v| v == default).count(), 1);
        let labels = |details: &str| {
            let units: Vec<_> = template(details, false)
                .into_iter()
                .flat_map(|v| [v as u16, (v >> 16) as u16])
                .collect();
            String::from_utf16_lossy(&units)
        };
        let shown = labels(CAPPED_SOL);
        assert!(shown.contains(CAPPED_SOL));
        assert!(shown.contains("0.122880 美元"));
        assert!(shown.contains("授权测试\0"));
        assert!(!shown.contains("保存\0"));
        assert!(!labels("OpenAI").contains("授权测试\0"));
    }

    #[test]
    fn key_limits_and_keep_existing_require_explicit_state() {
        assert!(decode(&[], false).is_err());
        assert!(decode(&[], true).unwrap().is_empty());
        assert!(decode(&[65; 7], false).is_err());
        assert_eq!(decode(&[65; 8], false).unwrap().len(), 8);
        assert_eq!(decode(&[65; LIMIT], true).unwrap().len(), LIMIT);
        assert!(decode(&[65; LIMIT + 1], true).is_err());
        for invalid in [0, 9, 10, 13, 32, 127, 0x200b, 0xd800] {
            let mut key = [65; 8];
            key[4] = invalid;
            assert!(matches!(decode(&key, true), Err(INVALID)));
        }
    }

    #[test]
    fn metadata_and_templates_do_not_expose_cleartext_fields() {
        for m in [
            "",
            "/path",
            "hidden\0tail",
            "invalid\r\nname",
            "bad&label",
            "a b",
        ] {
            assert!(display_model(m).is_err());
        }
        let closed = Arc::new(AtomicBool::new(false));
        assert!(matches!(
            prompt("bad\0caption", false, &closed),
            Err(INVALID)
        ));
        assert!(matches!(
            prompt("\u{ffff}ordinal", true, &closed),
            Err(INVALID)
        ));
        assert!(matches!(prompt("expired", false, &closed), Ok(None)));
        assert_eq!(display_model(&"a".repeat(128)).unwrap().lines().count(), 4);
        assert!(display_model(&"a".repeat(129)).is_err());
        let style =
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | (ES_PASSWORD | ES_AUTOHSCROLL) as u32;
        for title in ["Claude", "Gemini API Key", "密钥"] {
            let set = template(title, false);
            let remove = template(title, true);
            assert_eq!(set[2] & 0xffff, 4);
            assert_eq!(remove[2] & 0xffff, 3);
            assert_eq!(set.iter().filter(|&&v| v == style).count(), 1);
            assert!(!remove.contains(&style));
        }
    }
}
