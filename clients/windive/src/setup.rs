//! "Windive einrichten": one window to enter, replace or remove the API keys.
//! They go to the Windows vault (`vault.rs`), never to a file or the
//! environment. Opened from the tray menu, and by itself on a start without
//! any key, so nobody has to type PowerShell to get going.

use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::{settings, task, vault};

/// Variable, name, what Windive uses it for. Order = order in the window.
pub const PROVIDERS: [(&str, &str, &str); 5] = [
    (
        "OPENROUTER_API_KEY",
        "OpenRouter",
        "empfohlen: steuert und prüft · openrouter.ai/keys",
    ),
    (
        "DEEPSEEK_API_KEY",
        "DeepSeek",
        "Sprache (Mikrofon) und Ausweich-Modell · platform.deepseek.com",
    ),
    (
        "ANTHROPIC_API_KEY",
        "Anthropic",
        "Claude direkt, ohne OpenRouter · console.anthropic.com",
    ),
    (
        "GEMINI_API_KEY",
        "Google Gemini",
        "Gratis-Kontingent, oft überlastet · aistudio.google.com",
    ),
    ("OPENAI_API_KEY", "OpenAI", "GPT mini und Sprache · platform.openai.com"),
];

const ID_EDIT: usize = 100;
const ID_REMOVE: usize = 200;
const ID_STATUS: usize = 300;
const ID_CLEAN_ENV: usize = 400;
const BM_GETCHECK: u32 = 0x00F0;
const BST_CHECKED: usize = 1;
const EM_SETPASSWORDCHAR: u32 = 0x00CC;
const COLOR_BTNFACE: isize = 15;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// The window told when keys changed, and the message it gets.
static OWNER: AtomicIsize = AtomicIsize::new(0);
static SAVED_MSG: AtomicIsize = AtomicIsize::new(0);

fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Where a key comes from now, as shown next to its name.
fn status(var: &str) -> &'static str {
    if vault::read(var).is_some() {
        "✓ im Windows-Tresor"
    } else if settings::user_var(var).is_some() {
        "• Umgebungsvariable (→ Tresor)"
    } else {
        "– fehlt"
    }
}

/// Lets Tab, Enter and Esc work in the window; call from the message loop.
pub fn dialog_message(msg: &MSG) -> bool {
    let w = WINDOW.load(Ordering::Relaxed);
    // SAFETY: w is our live window or 0.
    w != 0 && unsafe { IsDialogMessageW(hwnd(w), msg) }.as_bool()
}

/// Opens the window, or brings it forward when it is open. `saved_msg` is
/// posted to `owner` after keys were saved or removed.
pub fn open(owner: HWND, saved_msg: u32, font: HFONT, scale: fn(i32) -> i32) {
    let open = WINDOW.load(Ordering::Relaxed);
    if open != 0 {
        // SAFETY: our live window.
        unsafe {
            let _ = SetForegroundWindow(hwnd(open));
        }
        return;
    }
    OWNER.store(owner.0 as isize, Ordering::Relaxed);
    SAVED_MSG.store(saved_msg as isize, Ordering::Relaxed);
    // SAFETY: standard window setup on the UI thread; pointers live for
    // each call.
    unsafe {
        let instance: HINSTANCE = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)
            .unwrap_or_default()
            .into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc_),
            hInstance: instance,
            lpszClassName: w!("WindiveSetup"),
            hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH((COLOR_BTNFACE + 1) as *mut _),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&class);

        let has_env = PROVIDERS.iter().any(|(v, ..)| settings::user_var(v).is_some());
        let row = scale(64);
        let (w, h) = (
            scale(720),
            scale(150) + row * PROVIDERS.len() as i32 + if has_env { scale(36) } else { 0 },
        );
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let Ok(win) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_DLGMODALFRAME,
            w!("WindiveSetup"),
            w!("Windive einrichten"),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            work.left + (work.right - work.left - w) / 2,
            work.top + (work.bottom - work.top - h) / 2,
            w,
            h,
            None,
            None,
            Some(instance),
            None,
        ) else {
            return;
        };
        WINDOW.store(win.0 as isize, Ordering::Relaxed);
        let mut client = RECT::default();
        let _ = GetClientRect(win, &mut client);
        let cw = client.right - scale(32);
        let child = |class: PCWSTR, text: &str, style: u32, id: usize, x: i32, y: i32, w: i32, h: i32| {
            let t = wide(text);
            let c = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                PCWSTR(t.as_ptr()),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                x,
                y,
                w,
                h,
                Some(win),
                Some(HMENU(id as *mut _)),
                Some(instance),
                None,
            )
            .unwrap_or_default();
            SendMessageW(c, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            c
        };
        child(
            w!("STATIC"),
            "Schlüssel für die KI-Dienste. Windive legt sie im Windows-Tresor ab: nur dein \
             Windows-Konto kann sie lesen. Leeres Feld = bleibt, wie es ist.",
            0,
            0,
            scale(16),
            scale(12),
            cw,
            scale(40),
        );
        let mut y = scale(60);
        for (i, (var, name, use_)) in PROVIDERS.iter().enumerate() {
            child(
                w!("STATIC"),
                &format!("{name} – {use_}"),
                0,
                0,
                scale(16),
                y,
                cw,
                scale(20),
            );
            let edit = child(
                w!("EDIT"),
                "",
                (WS_BORDER.0 | WS_TABSTOP.0) | (ES_AUTOHSCROLL | ES_PASSWORD) as u32,
                ID_EDIT + i,
                scale(16),
                y + scale(22),
                scale(300),
                scale(26),
            );
            SendMessageW(edit, EM_SETPASSWORDCHAR, Some(WPARAM('•' as usize)), None);
            child(
                w!("STATIC"),
                status(var),
                0,
                ID_STATUS + i,
                scale(326),
                y + scale(26),
                client.right - scale(16 + 84 + 8 + 326),
                scale(20),
            );
            child(
                w!("BUTTON"),
                "Entfernen",
                WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
                ID_REMOVE + i,
                client.right - scale(16) - scale(84),
                y + scale(22),
                scale(84),
                scale(26),
            );
            y += row;
        }
        if has_env {
            child(
                w!("BUTTON"),
                "Alte Umgebungsvariablen danach löschen (andere Programme sehen sie dann nicht mehr)",
                WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
                ID_CLEAN_ENV,
                scale(16),
                y + scale(4),
                cw,
                scale(24),
            );
            y += scale(36);
        }
        let bw = scale(110);
        child(
            w!("BUTTON"),
            "Speichern",
            WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
            IDOK.0 as usize,
            client.right - scale(16) - 2 * bw - scale(8),
            y + scale(10),
            bw,
            scale(32),
        );
        child(
            w!("BUTTON"),
            "Abbrechen",
            WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
            IDCANCEL.0 as usize,
            client.right - scale(16) - bw,
            y + scale(10),
            bw,
            scale(32),
        );
        let _ = ShowWindow(win, SW_SHOW);
        let _ = SetForegroundWindow(win);
        if let Ok(first) = GetDlgItem(Some(win), ID_EDIT as i32) {
            let _ = SetFocus(Some(first));
        }
    }
}

fn edit_text(win: HWND, id: usize) -> String {
    // SAFETY: reading a live edit control into a sized buffer, then wiping
    // both the buffer and the control.
    unsafe {
        let Ok(e) = GetDlgItem(Some(win), id as i32) else {
            return String::new();
        };
        let len = GetWindowTextLengthW(e) as usize;
        let mut buf = vec![0u16; len + 1];
        let n = GetWindowTextW(e, &mut buf) as usize;
        let s = String::from_utf16_lossy(&buf[..n]).trim().to_string();
        buf.fill(0);
        let _ = SetWindowTextW(e, w!(""));
        s
    }
}

fn set_status(win: HWND, i: usize) {
    let t = wide(status(PROVIDERS[i].0));
    // SAFETY: a live child of our window.
    unsafe {
        if let Ok(s) = GetDlgItem(Some(win), (ID_STATUS + i) as i32) {
            let _ = SetWindowTextW(s, PCWSTR(t.as_ptr()));
        }
    }
}

fn changed() {
    let (owner, msg) = (OWNER.load(Ordering::Relaxed), SAVED_MSG.load(Ordering::Relaxed));
    // SAFETY: a plain post to Windive's main window.
    unsafe {
        let _ = PostMessageW(Some(hwnd(owner)), msg as u32, WPARAM(0), LPARAM(0));
    }
}

fn error(win: HWND, text: &str) {
    let t = wide(text);
    // SAFETY: NUL-terminated strings, owner is our window.
    unsafe {
        MessageBoxW(
            Some(win),
            PCWSTR(t.as_ptr()),
            w!("Windive einrichten"),
            MB_OK | MB_ICONWARNING,
        );
    }
}

/// Saves what was typed, moves keys from the environment into the vault,
/// and closes. Stays open on an error.
fn save(win: HWND) {
    // SAFETY: reading our checkbox.
    let clean_env = unsafe { GetDlgItem(Some(win), ID_CLEAN_ENV as i32) }
        .map(|c| unsafe { SendMessageW(c, BM_GETCHECK, None, None) }.0 as usize == BST_CHECKED)
        .unwrap_or(false);
    for (i, (var, name, _)) in PROVIDERS.iter().enumerate() {
        let typed = edit_text(win, ID_EDIT + i);
        let value = if !typed.is_empty() {
            if let Some(why) = task::key_problem(&typed) {
                error(win, &format!("{name}: {why}"));
                return;
            }
            Some(typed)
        } else if vault::read(var).is_none() {
            settings::user_var(var)
        } else {
            None
        };
        if let Some(v) = value
            && let Err(e) = vault::write(var, &v)
        {
            error(win, &format!("{name} ließ sich nicht im Tresor speichern: {e}"));
            return;
        }
        if clean_env && vault::read(var).is_some() && settings::user_var(var).is_some() {
            settings::remove_user_var(var);
        }
    }
    changed();
    close(win);
}

fn remove(win: HWND, i: usize) {
    let (var, name, _) = PROVIDERS[i];
    let env = settings::user_var(var).is_some();
    let text = wide(&if env {
        format!("{name}-Schlüssel aus dem Tresor und aus den Umgebungsvariablen entfernen?")
    } else {
        format!("{name}-Schlüssel aus dem Tresor entfernen?")
    });
    // SAFETY: NUL-terminated strings, owner is our window.
    let yes = unsafe {
        MessageBoxW(
            Some(win),
            PCWSTR(text.as_ptr()),
            w!("Windive einrichten"),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        )
    } == IDYES;
    if !yes {
        return;
    }
    vault::delete(var);
    if env {
        settings::remove_user_var(var);
    }
    crate::ui::forget_key(var);
    set_status(win, i);
    changed();
}

fn close(win: HWND) {
    WINDOW.store(0, Ordering::Relaxed);
    // SAFETY: our own window.
    unsafe {
        let _ = DestroyWindow(win);
    }
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = wp.0 & 0xFFFF;
            match id {
                _ if id == IDOK.0 as usize => save(h),
                _ if id == IDCANCEL.0 as usize => close(h),
                _ if (ID_REMOVE..ID_REMOVE + PROVIDERS.len()).contains(&id) => remove(h, id - ID_REMOVE),
                _ => {}
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            close(h);
            LRESULT(0)
        }
        // SAFETY: default handling.
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_windive_reads_can_be_set_up() {
        for var in task::KEY_VARS {
            assert!(
                PROVIDERS.iter().any(|(v, ..)| *v == var),
                "{var} fehlt in der Einrichtung"
            );
        }
        assert_eq!(PROVIDERS.len(), task::KEY_VARS.len());
    }
}
