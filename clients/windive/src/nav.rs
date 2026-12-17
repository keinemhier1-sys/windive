//! Open a web address in the browser tab that is already in front, instead
//! of a new tab each time: "geh zu amazon.de", then "suche nach LG TV" left
//! three tabs behind, and the user lost track of where Windive was working.
//!
//! Only a tab that is empty (new tab page) or on the site Windive itself
//! went to last is reused; any other page of the user's stays, and the
//! address opens in a new tab as before.

use std::time::{Duration, Instant};

use freefall_windows::win::{apps, probe};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput,
    VIRTUAL_KEY, VK_CONTROL, VK_L, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextW, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
};

/// Titles of an empty tab, in the browser's language ("Neuer Tab - Google
/// Chrome", "New tab", "Neue Registerkarte" in Edge).
const EMPTY_TABS: [&str; 4] = ["neuer tab", "new tab", "neue registerkarte", "startseite"];

/// Whether a browser window titled `title` shows a tab Windive may reuse:
/// an empty one, or one on `site` (the host Windive went to last).
pub fn reusable(title: &str, site: Option<&str>) -> bool {
    let t = title.to_lowercase();
    if EMPTY_TABS.iter().any(|e| t.starts_with(e)) {
        return true;
    }
    // Page titles name the shop rather than the host: "Amazon.de : LG TV",
    // "Hisense 55E7DS … : Amazon.de: Elektronik & Foto".
    site.map(|s| s.trim_start_matches("www.").to_lowercase())
        .and_then(|s| s.split('.').next().map(str::to_string))
        .is_some_and(|name| name.len() >= 3 && t.contains(&name))
}

fn title(h: HWND) -> String {
    let mut buf = [0u16; 512];
    // SAFETY: buf is a valid buffer of its length.
    let n = unsafe { GetWindowTextW(h, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

/// The browser's frontmost visible window (EnumWindows lists in z-order).
fn front_window(browser: &str) -> Option<HWND> {
    probe::raw_windows()
        .into_iter()
        .filter(|w| w.visible && !w.cloaked && !w.tool)
        .find(|w| {
            probe::image_path(w.pid).is_some_and(|p| apps::stem(&p).eq_ignore_ascii_case(browser))
                && !title(probe::hwnd(w.hwnd)).is_empty()
        })
        .map(|w| probe::hwnd(w.hwnd))
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                ..Default::default()
            },
        },
    }
}

fn unicode(c: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wScan: c,
                dwFlags: if up {
                    KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
                } else {
                    KEYEVENTF_UNICODE
                },
                ..Default::default()
            },
        },
    }
}

fn send(inputs: &[INPUT]) {
    // SAFETY: a slice of well-formed keyboard inputs.
    unsafe {
        SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn in_front(h: HWND) -> bool {
    // SAFETY: plain query.
    let front = unsafe { GetForegroundWindow() };
    front == h
}

/// Types `url` into the address bar of the browser's front tab when that
/// tab may be reused. False: nothing was typed, open it the usual way.
/// Every key goes only while that window is in front; if the user switches
/// away in between, the rest is not sent.
pub fn in_current_tab(browser: &str, url: &str, site: Option<&str>) -> bool {
    let Some(h) = front_window(browser) else { return false };
    if !reusable(&title(h), site) {
        return false;
    }
    // SAFETY: plain calls on a live top-level window.
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
    let start = Instant::now();
    while !in_front(h) {
        if start.elapsed() > Duration::from_millis(800) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    std::thread::sleep(Duration::from_millis(80));
    // Ctrl+L: the address bar, its text selected.
    send(&[
        key(VK_CONTROL, false),
        key(VK_L, false),
        key(VK_L, true),
        key(VK_CONTROL, true),
    ]);
    std::thread::sleep(Duration::from_millis(150));
    if !in_front(h) {
        return false;
    }
    let mut text: Vec<INPUT> = Vec::new();
    for c in url.encode_utf16() {
        text.push(unicode(c, false));
        text.push(unicode(c, true));
    }
    send(&text);
    std::thread::sleep(Duration::from_millis(50));
    if !in_front(h) {
        return false;
    }
    send(&[key(VK_RETURN, false), key(VK_RETURN, true)]);
    true
}

#[cfg(test)]
mod tests {
    use super::reusable;

    #[test]
    fn only_empty_tabs_and_windives_own_site_are_reused() {
        assert!(reusable("Neuer Tab - Google Chrome", None));
        assert!(reusable("Amazon.de : LG TV - Google Chrome", Some("www.amazon.de")));
        assert!(reusable("Hisense 55E7DS … : Amazon.de: Elektronik", Some("amazon.de")));
        assert!(!reusable("Facebook - Google Chrome", Some("amazon.de")));
        assert!(
            !reusable("Amazon.de : LG TV - Google Chrome", None),
            "the user's own Amazon tab stays"
        );
    }
}
