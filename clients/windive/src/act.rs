//! Small direct actions for the quick commands: media and window keys,
//! typing dictated text, and the clipboard (to read the selection aloud).
//! All of it goes to whatever has the focus, like the user's own keys.

use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput,
    VIRTUAL_KEY,
};

const CF_UNICODETEXT: u32 = 13;
pub const VK_SNAPSHOT: u16 = 0x2C;

/// The default output device's master volume, 0..=100.
pub fn set_volume(percent: u32) -> bool {
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
    // SAFETY: COM on this thread (already initialised is fine); each result
    // is checked.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
            return false;
        };
        let Ok(dev) = en.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return false;
        };
        let Ok(vol) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) else {
            return false;
        };
        let _ = vol.SetMute(false, std::ptr::null());
        vol.SetMasterVolumeLevelScalar(percent.min(100) as f32 / 100.0, std::ptr::null())
            .is_ok()
    }
}

/// Whether the default output is headphones or a headset: then the
/// microphone cannot hear the speakers, and Live may listen while it talks.
pub fn output_is_headset() -> bool {
    matches!(output_form_factor(), Some(3 | 5 | 8))
}

/// The default output's EndpointFormFactor (Speakers 1, Headphones 3,
/// Headset 5, Handset 8, ...).
pub fn output_form_factor() -> Option<u32> {
    form_factor(false)
}

fn form_factor(capture: bool) -> Option<u32> {
    use windows::Win32::Media::Audio::{
        IMMDeviceEnumerator, MMDeviceEnumerator, PKEY_AudioEndpoint_FormFactor, eCapture, eConsole, eRender,
    };
    use windows::Win32::System::Com::StructuredStorage::PropVariantToUInt32;
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, STGM_READ};
    // EndpointFormFactor: Headphones 3, Headset 5, Handset 8.
    // SAFETY: COM on this thread (already initialised is fine); each result
    // is checked.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let en = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = en
            .GetDefaultAudioEndpoint(if capture { eCapture } else { eRender }, eConsole)
            .ok()?;
        let store = dev.OpenPropertyStore(STGM_READ).ok()?;
        let v = store.GetValue(&PKEY_AudioEndpoint_FormFactor).ok()?;
        PropVariantToUInt32(&v).ok()
    }
}

/// A left click at screen point (x, y); the pointer goes back to where
/// the user had it.
pub fn click_at(x: i32, y: i32) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, SetCursorPos};
    let mouse = |flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    // SAFETY: pointer calls and fully initialised INPUT records.
    unsafe {
        let mut was = POINT::default();
        let _ = GetCursorPos(&mut was);
        let _ = SetCursorPos(x, y);
        std::thread::sleep(std::time::Duration::from_millis(20));
        send(&[mouse(MOUSEEVENTF_LEFTDOWN), mouse(MOUSEEVENTF_LEFTUP)]);
        std::thread::sleep(std::time::Duration::from_millis(40));
        let _ = SetCursorPos(was.x, was.y);
    }
}

pub fn lock() {
    // SAFETY: plain call.
    unsafe {
        let _ = windows::Win32::System::Shutdown::LockWorkStation();
    }
}

/// Shut down, restart, sleep or hibernate. Nothing is forced: a program with
/// unsaved work holds Windows up and asks, as from the start menu.
pub fn power(p: crate::quick::Power) -> Result<(), String> {
    if cfg!(debug_assertions) {
        return Err("Testfassung, der PC bleibt an.".into());
    }
    use crate::quick::Power::*;
    let args: &[&str] = match p {
        Shutdown => &["/s", "/hybrid", "/t", "0"],
        Restart => &["/r", "/t", "0"],
        Sleep | Hibernate => {
            // SAFETY: plain call; not forced, wake events stay on.
            let ok = unsafe { windows::Win32::System::Power::SetSuspendState(p == Hibernate, false, false) };
            return if ok {
                Ok(())
            } else {
                Err(windows::core::Error::from_thread().message())
            };
        }
    };
    let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
        .join(r"System32\shutdown.exe");
    use std::os::windows::process::CommandExt;
    let o = std::process::Command::new(exe)
        .args(args)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(())
    } else {
        Err(format!("shutdown.exe meldet {}", o.status.code().unwrap_or(-1)))
    }
}

pub const VK_PLAY_PAUSE: u16 = 0xB3;
pub const VK_NEXT_TRACK: u16 = 0xB0;
pub const VK_PREV_TRACK: u16 = 0xB1;
pub const VK_MUTE: u16 = 0xAD;
pub const VK_VOLUME_DOWN: u16 = 0xAE;
pub const VK_VOLUME_UP: u16 = 0xAF;
pub const VK_LWIN: u16 = 0x5B;
pub const VK_CONTROL: u16 = 0x11;
pub const VK_RETURN: u16 = 0x0D;
pub const VK_UP: u16 = 0x26;
pub const VK_LEFT: u16 = 0x25;
pub const VK_RIGHT: u16 = 0x27;
pub const VK_DOWN: u16 = 0x28;

fn input(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send(inputs: &[INPUT]) {
    // SAFETY: a slice of fully initialised INPUT records.
    unsafe {
        SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Emergency release: every modifier key and mouse button that Windows
/// reports as down goes up. For logoff, shutdown, a crash and quitting,
/// when the session that pressed them never gets to let go (the Freefall
/// Windows preview releases on console close for the same reason). Keys the
/// user holds go up too, which is right in those moments.
pub fn let_go_everything() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT_MOUSE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEUP,
        MOUSEEVENTF_RIGHTUP, MOUSEINPUT,
    };
    // SAFETY: a plain state query.
    let down = |vk: u16| unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8000 != 0;
    let mut v: Vec<INPUT> = [0xA0u16, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C, 0x10, 0x11, 0x12]
        .into_iter()
        .filter(|k| down(*k))
        .map(|k| input(k, 0, KEYEVENTF_KEYUP))
        .collect();
    let mouse = |flags: MOUSE_EVENT_FLAGS| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    for (vk, up) in [
        (0x01u16, MOUSEEVENTF_LEFTUP),
        (0x02, MOUSEEVENTF_RIGHTUP),
        (0x04, MOUSEEVENTF_MIDDLEUP),
    ] {
        if down(vk) {
            v.push(mouse(up));
        }
    }
    if !v.is_empty() {
        send(&v);
    }
}

/// Press and release `keys` together (`[VK_LWIN, b'D']`), in order down,
/// reversed up.
pub fn combo(keys: &[u16]) {
    let mut v: Vec<INPUT> = keys.iter().map(|k| input(*k, 0, KEYBD_EVENT_FLAGS(0))).collect();
    v.extend(keys.iter().rev().map(|k| input(*k, 0, KEYEVENTF_KEYUP)));
    send(&v);
}

pub fn key(vk: u16, times: u32) {
    let gap = typing_gap();
    for i in 0..times {
        if i > 0 {
            std::thread::sleep(gap);
        }
        combo(&[vk]);
    }
}

/// The pause between typed letters. Windows 11's Notepad loses and repeats
/// letters that come in one burst ("NNNNNN…" instead of a sentence,
/// 22.12.2026); Freefall measured that 15 ms are exact there. Other apps
/// take them faster.
pub fn typing_gap() -> std::time::Duration {
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow};
    let mut b = [0u16; 32];
    // SAFETY: a sized buffer for a plain query.
    let n = unsafe { GetClassNameW(GetForegroundWindow(), &mut b) };
    let notepad = String::from_utf16_lossy(&b[..n.max(0) as usize]) == "Notepad";
    std::time::Duration::from_millis(if notepad { 15 } else { 3 })
}

/// Types `text` as Unicode characters, one by one; line breaks go out as
/// Enter, so a mail body gets real paragraphs.
pub fn type_text(text: &str) {
    let gap = typing_gap();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            combo(&[VK_RETURN]);
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        for c in line.chars() {
            let mut b = [0u16; 2];
            // Both halves of an emoji in one go.
            let v: Vec<INPUT> = c
                .encode_utf16(&mut b)
                .iter()
                .flat_map(|u| {
                    [
                        input(0, *u, KEYEVENTF_UNICODE),
                        input(0, *u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
                    ]
                })
                .collect();
            send(&v);
            std::thread::sleep(gap);
        }
    }
}

/// The clipboard's text, if it holds any.
pub fn clipboard() -> Option<String> {
    // SAFETY: open, read through a locked global and close again; the data
    // is copied out before the lock goes.
    unsafe {
        OpenClipboard(None).ok()?;
        let text = (|| {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let g = windows::Win32::Foundation::HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let max = GlobalSize(g) / 2;
            let len = (0..max).take_while(|i| *p.add(*i) != 0).count();
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            let _ = GlobalUnlock(g);
            Some(s)
        })();
        let _ = CloseClipboard();
        text
    }
}

/// Puts `text` on the clipboard (to give back what was there before).
pub fn set_clipboard(text: &str) {
    let w: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a moveable global filled while locked, handed to the
    // clipboard, which then owns it.
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
            let p = GlobalLock(g) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                let _ = GlobalUnlock(g);
                let _ = SetClipboardData(CF_UNICODETEXT, Some(windows::Win32::Foundation::HANDLE(g.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

/// Copies the selection in the app in front (Ctrl+C) and returns it; the
/// clipboard gets its old text back.
pub fn selection() -> Option<String> {
    let before = clipboard();
    set_clipboard("");
    combo(&[VK_CONTROL, b'C' as u16]);
    let mut got = None;
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(60));
        if let Some(t) = clipboard().filter(|t| !t.trim().is_empty()) {
            got = Some(t);
            break;
        }
    }
    set_clipboard(before.as_deref().unwrap_or(""));
    got
}

#[cfg(test)]
mod let_go_tests {
    /// Presses Left Shift for real and lets go: `cargo test -- --ignored`.
    #[test]
    #[ignore = "presses a real key on this desktop"]
    fn a_pressed_shift_goes_up() {
        use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        // SAFETY: plain state queries.
        let down = || unsafe { GetAsyncKeyState(0xA0) } as u16 & 0x8000 != 0;
        super::send(&[super::input(0xA0, 0, super::KEYBD_EVENT_FLAGS(0))]);
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(down(), "Shift did not go down");
        super::let_go_everything();
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!down(), "Shift stayed down");
    }
}

#[cfg(test)]
mod headset_probe {
    /// On this PC: what the default output is (run with --ignored --nocapture).
    #[test]
    #[ignore]
    fn print_whether_the_output_is_a_headset() {
        println!(
            "headset={} form={:?} mic={:?}",
            super::output_is_headset(),
            super::output_form_factor(),
            super::form_factor(true)
        );
    }
}
