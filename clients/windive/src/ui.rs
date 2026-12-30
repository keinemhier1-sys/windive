//! The Win32 side of Windive: tray icon, shortcut, task window, brain.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use freefall_client_core::protocol::Mode;
use freefall_client_core::runner::{Args, Steer, steer};
use freefall_windows::brain::{self, StartedBrain};
use freefall_windows::win::{self, apps};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, DEFAULT_CHARSET, HFONT, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, SetFocus, VK_ESCAPE, VK_RETURN, VK_SPACE,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    SetWindowSubclass, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::companion::{self, Mood};
use crate::{audio, look, settings, setup, task, vault, wake};

/// Right Ctrl alone is a talk key too: held, Windive listens. Pressed with
/// another key (Ctrl+C with the right hand) it stays an ordinary Ctrl and
/// the recording is thrown away. A low-level hook, because RegisterHotKey
/// cannot take a modifier on its own or tell left from right.
static PTT_HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PTT_OTHER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static MAIN_RAW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

unsafe extern "system" fn key_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use std::sync::atomic::Ordering::Relaxed;
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_RCONTROL;
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lp points to a KBDLLHOOKSTRUCT.
        let k = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        let msg = wp.0 as u32;
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        // Keys Windive (or anyone) injects are not the user talking.
        let injected = k.flags.0 & LLKHF_INJECTED.0 != 0;
        // The user's own typing: a running dictation starts anew at the
        // cursor (dictation.rs). Shift, Ctrl and Alt alone move nothing.
        if down && !injected && !matches!(k.vkCode, 0x10..=0x12 | 0xA0..=0xA5) {
            crate::dictation::USER_ACTED.fetch_add(1, Relaxed);
        }
        if !injected && k.vkCode == VK_RCONTROL.0 as u32 {
            if down && !PTT_HELD.swap(true, Relaxed) {
                PTT_OTHER.store(false, Relaxed);
                // SAFETY: a plain post to Windive's main window.
                unsafe {
                    let _ = PostMessageW(Some(hwnd(MAIN_RAW.load(Relaxed))), WM_PTT, WPARAM(0), LPARAM(0));
                }
            } else if up {
                PTT_HELD.store(false, Relaxed);
            }
        } else if down && PTT_HELD.load(Relaxed) {
            PTT_OTHER.store(true, Relaxed);
        }
    }
    // SAFETY: passing the event on, as every hook must.
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

const WM_TRAY: u32 = WM_APP + 1;
const WM_LINE: u32 = WM_APP + 2;
const WM_DONE: u32 = WM_APP + 3;
const WM_SUBMIT: u32 = WM_APP + 4;
const WM_STATUS: u32 = WM_APP + 5;
/// Shows the task window (the worker asks for it before Guide runs).
const WM_SHOW_POPUP: u32 = WM_APP + 6;
/// From the worker before a Drive run: step aside.
const WM_HIDE_POPUP: u32 = WM_APP + 7;
/// From the setup window: keys were saved or removed.
const WM_KEYS_CHANGED: u32 = WM_APP + 8;
/// From the wake listener: "Hey Jarvis" was heard.
const WM_WAKE: u32 = WM_APP + 9;
/// From the wake listener or its setup: a boxed "ready", "installed",
/// "error:<text>" or "installerror:<text>".
const WM_WAKE_INFO: u32 = WM_APP + 10;
/// From the keyboard hook: right Ctrl went down on its own.
const WM_PTT: u32 = WM_APP + 11;
/// "Danke" heard in conversation mode: stop listening without the wake word.
const WM_FOLLOW_END: u32 = WM_APP + 12;
/// Words to run as a task (a correction that came after its task ended).
const WM_RUN_TEXT: u32 = WM_APP + 13;
/// A timer or reminder is due: the text to show and say.
const WM_REMIND: u32 = WM_APP + 14;
/// Keep listening without the wake word from now, if that is switched on.
const WM_FOLLOW_ON: u32 = WM_APP + 15;
/// The answer to `ask_drive` (wparam 1 = yes) and what waited for it.
const WM_DRIVE_ASKED: u32 = WM_APP + 16;

/// The last request that ran as a task, for "nochmal".
static LAST_TASK: Mutex<Option<String>> = Mutex::new(None);

const ID_SHOW: usize = 1;
const ID_PROBE: usize = 10;
const ID_ACT: usize = 11;
const ID_GUIDE: usize = 12;
const ID_DRIVE: usize = 13;
const ID_AUTOSTART: usize = 20;
const ID_SETUP: usize = 21;
const ID_WAKE: usize = 22;
const ID_COMPANION: usize = 23;
const ID_MEMORY: usize = 24;
const ID_FORGET: usize = 25;
const ID_SPEAK: usize = 26;
const ID_CONVERSATION: usize = 27;
const ID_KEYWORD: usize = 28;
const ID_DUCK: usize = 29;
/// "KI-Modus": ID_AI + index into settings::Ai::ALL.
const ID_AI: usize = 40;
const ID_UPDATES: usize = 31;
const ID_INSTALL_UPDATE: usize = 32;
const ID_LOCAL_STT: usize = 33;
const ID_DRIVE_OK: usize = 34;
const ID_EXACT_STT: usize = 60;
/// A newer release on GitHub ("v0.4.0"), found at start.
static UPDATE: Mutex<Option<String>> = Mutex::new(None);
const RELEASES: &str = "https://github.com/keinemhier1-sys/windive/releases";
/// "Nochmal …": the last tasks from memory, ID_AGAIN + index.
const ID_AGAIN: usize = 200;
const ID_QUIT: usize = 99;
const TIMER_FOREGROUND: usize = 7;
const TIMER_TALK: usize = 8;
const TIMER_WAKE: usize = 9;
/// Conversation mode: how long Windive keeps listening without the wake
/// word after the last request or the end of the last task.
const FOLLOW: Duration = Duration::from_secs(20);
/// The wake word is on but the microphone was missing: try again.
const TIMER_EAR_RETRY: usize = 10;
/// A dictation ends by itself after this long without a word.
const DICTATION_QUIET: Duration = Duration::from_secs(10 * 60);
/// Shorter than this is a tap: the task window opens for typing.
const TALK_MIN: Duration = Duration::from_millis(450);
/// The language Freefall's speech-to-text listens for.
const TALK_LANGUAGE: &str = "de";
// Edit-control messages and the window colour index (Win32_UI_Controls and
// Gdi would pull in a whole feature for three numbers).
const EM_SETSEL: u32 = 0x00B1;

/// Windive's own brain port, apart from Freefall's 8765, so a brain started
/// by hand with another model never answers Windive's tasks.
const BRAIN_URL: &str = "ws://127.0.0.1:8799/v1/session";
/// The longest a task may run before the client gives up on it.
const TASK_SECONDS: u64 = 180;

struct State {
    main: isize,
    popup: isize,
    input: isize,
    mode: Mode,
    /// The last app in front that is not Windive (or the shell).
    last_app: Option<String>,
    /// The app the task window was opened for.
    target: Option<String>,
    /// The app the last task ran in, and when it ended.
    worked_in: Option<(String, Instant)>,
    busy: bool,
    /// The site Windive last opened, for "suche nach ..." there.
    site: Option<String>,
    model: String,
    brain: String,
    hotkey: &'static str,
    /// Keys changed during a task: start the brain anew when it is done.
    restart_pending: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    main: 0,
    popup: 0,
    input: 0,
    mode: Mode::DryRun,
    last_app: None,
    target: None,
    worked_in: None,
    busy: false,
    site: None,
    model: String::new(),
    brain: String::new(),
    hotkey: "Strg+Leertaste",
    restart_pending: false,
});

static BRAIN: Mutex<Option<StartedBrain>> = Mutex::new(None);
/// The keys the brain was started with, for it and speech-to-text.
static KEYS: Mutex<Vec<(&'static str, String)>> = Mutex::new(Vec::new());

fn keys() -> Vec<(&'static str, String)> {
    KEYS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

thread_local! {
    /// The microphone while the shortcut is held (UI thread only).
    static TALK: std::cell::RefCell<Option<(audio::Recorder, std::time::Instant, u16)>> =
        const { std::cell::RefCell::new(None) };
    /// The open microphone of the wake word, when it is on (UI thread only).
    static EAR: std::cell::RefCell<Option<wake::Ear>> = const { std::cell::RefCell::new(None) };
    /// Set while the wake word waits for a microphone (said once, not every 5 s).
    static EAR_WAITING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// When the always-open microphone was last reopened because it stalled.
    static EAR_RESTART: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    /// Learning the own code word: the takes so far (UI thread only).
    static ENROLL: std::cell::RefCell<Option<Vec<Vec<u8>>>> = const { std::cell::RefCell::new(None) };
    /// Conversation mode was on at the last poll (to say when it ends).
    static WAS_FOLLOWING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A dictation ran at the last poll.
    static WAS_DICTATING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn scale(px: i32) -> i32 {
    // SAFETY: plain query.
    let dpi = unsafe { GetDpiForSystem() } as i32;
    px * dpi / 96
}

fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::DryRun => "Probe (zeigt nur, klickt nicht)",
        Mode::Background => "Handeln (klickt und tippt)",
        Mode::Guide => "Zeigen (erklärt, klickt nie)",
        Mode::Drive => "Steuern (echte Maus und Tastatur)",
    }
}

pub fn run() {
    // SAFETY: process-wide setting before any window exists.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    // A second Windive would fight over the shortcut and the brain port;
    // starting it again opens the running one's task window instead.
    // SAFETY: plain query by class name and a post to that window.
    if let Ok(running) = unsafe { FindWindowW(w!("WindiveMain"), PCWSTR::null()) }
        && !running.0.is_null()
    {
        let wanted = if setup_asked() {
            WPARAM(ID_SETUP)
        } else {
            WPARAM(ID_SHOW)
        };
        unsafe {
            let _ = PostMessageW(Some(running), WM_COMMAND, wanted, LPARAM(0));
        }
        return;
    }
    // Volumes a crash left lowered (duck.rs) come back first.
    crate::duck::recover();
    // SAFETY: standard window setup on this thread; every pointer passed
    // lives for the call.
    unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default();
        let main_class = WNDCLASSW {
            lpfnWndProc: Some(main_proc),
            hInstance: instance.into(),
            lpszClassName: w!("WindiveMain"),
            ..Default::default()
        };
        RegisterClassW(&main_class);
        let popup_class = WNDCLASSW {
            lpfnWndProc: Some(popup_proc),
            hInstance: instance.into(),
            lpszClassName: w!("WindivePopup"),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&popup_class);

        let main = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("WindiveMain"),
            w!("Windive"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .expect("main window");
        {
            let mut s = state();
            s.main = main.0 as isize;
            s.mode = settings::load_mode();
        }

        create_popup(instance.into());
        add_tray(main);
        register_hotkey(main);
        MAIN_RAW.store(main.0 as isize, std::sync::atomic::Ordering::Relaxed);
        let _ = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), Some(instance.into()), 0);
        let _ = SetTimer(Some(main), TIMER_FOREGROUND, 400, None);
        start_brain(main);
        // No key anywhere: nothing would work, so the setup comes first.
        if keys().is_empty() || setup_asked() {
            open_setup(main);
        }
        if settings::wake_on() {
            enable_wake(main);
        }
        check_update(main);
        restore_reminders();
        // The model loads in the background, so the first sentence is quick.
        if settings::local_stt_on()
            && crate::localstt::ready()
            && let Some(py) = python()
        {
            crate::localstt::warm(py, brain_src());
        } else if settings::local_stt_on()
            && let Some(py) = python()
        {
            // Switched on, but not set up for this Python (an update brought
            // a new one): set it up again in the background. The model is
            // already here, so only the packages load. Until then the cloud.
            let src = brain_src();
            std::thread::spawn(move || {
                // The wake word's setup installs into the same folder at
                // the same time: two pip runs there would trip over each
                // other. Wait for it (it takes about a minute).
                let start = std::time::Instant::now();
                while settings::wake_on() && !wake::ready() && start.elapsed() < Duration::from_secs(300) {
                    std::thread::sleep(Duration::from_secs(2));
                }
                if crate::localstt::install(&py, src.as_deref(), |_| {}).is_ok() {
                    crate::localstt::warm(py, src);
                }
            });
        }
        // Started by hand: show the window, so the start is seen. Started
        // with Windows (--autostart): stay quiet in the tray.
        if !std::env::args().any(|a| a == "--autostart") {
            show_popup();
            let hotkey = state().hotkey;
            append(&format!(
                "Windive ist bereit. Sprechen: rechte Strg-Taste halten (oder ein Startwort, im Menü am Symbol). Tippen: {hotkey}."
            ));
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if setup::dialog_message(&msg) {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        remove_tray(main);
    }
    // Dropping the brain stops it.
    BRAIN.lock().unwrap_or_else(|e| e.into_inner()).take();
}

unsafe fn create_popup(instance: windows::Win32::Foundation::HINSTANCE) {
    let (w, h) = (scale(460), scale(580));
    let mut work = RECT::default();
    // SAFETY: valid out pointer.
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    let x = work.right - w - scale(16);
    let y = work.bottom - h - scale(16);
    // SAFETY: window creation with valid class names and parent handles.
    unsafe {
        let popup = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("WindivePopup"),
            w!("Windive"),
            WS_POPUP | WS_CLIPCHILDREN,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(instance),
            None,
        )
        .expect("popup");
        let font = ui_font();
        let child = |class: PCWSTR, style: u32, x: i32, y: i32, w: i32, h: i32| {
            let c = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                x,
                y,
                w,
                h,
                Some(popup),
                None,
                Some(instance),
                None,
            )
            .expect("control");
            set_font(c, font);
            c
        };
        crate::panel::set_dpi(scale(96));
        let r = crate::panel::input_rect(popup);
        let input = child(
            w!("EDIT"),
            WS_TABSTOP.0 | ES_AUTOHSCROLL as u32,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
        );
        dark_frame(popup);
        let _ = SetWindowSubclass(input, Some(input_proc), 1, 0);
        let mut s = state();
        s.popup = popup.0 as isize;
        s.input = input.0 as isize;
        drop(s);
        // Windi: flies to each click and press the agent makes.
        companion::set_on(settings::companion_on());
        companion::create(popup.0 as isize, scale(88));
        if companion::demo_asked() {
            companion::demo();
        }
        // Handeln: a shortcut the brain sends (Ctrl+T, Ctrl+N) brings the
        // bound app to the front and goes out as real keys.
        freefall_windows::win::input::SHORTCUTS_TO_FRONT.store(true, std::sync::atomic::Ordering::Relaxed);
        // And "press #N" on a text field: the app comes forward, the field
        // gets the focus.
        freefall_client_core::session::FOCUS_TO_FRONT.store(true, std::sync::atomic::Ordering::Relaxed);
        freefall_windows::win::activity::listen(|a| match a {
            freefall_windows::win::activity::Activity::Point { x, y } => companion::act_at(x, y),
            freefall_windows::win::activity::Activity::Keys => companion::set_mood(Mood::Acting),
        });
        // Guide mode ("Zeigen"): what the brain points at and draws shows on
        // screen, and Windi flies to each pointed place.
        crate::ink::create(scale(96) as f32 / 96.0);
        freefall_client_core::show::listen(|s| {
            use freefall_client_core::show::Shown;
            match &s {
                Shown::Point { x, y, .. } | Shown::Circle { x, y, .. } => companion::act_at(*x as i32, *y as i32),
                Shown::Arrow { x2, y2, .. } => companion::act_at(*x2 as i32, *y2 as i32),
                Shown::Rect { x, y, w, h, .. } => companion::act_at((x + w / 2.0) as i32, (y + h / 2.0) as i32),
                Shown::Clear => {}
            }
            crate::ink::push(s);
        });
    }
}

/// Segoe UI at the system scale, made once and shared by all windows.
fn ui_font() -> HFONT {
    static FONT: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
    // SAFETY: a font object that lives until the process ends.
    HFONT(*FONT.get_or_init(|| unsafe {
        CreateFontW(
            -scale(15),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        )
        .0 as isize
    }) as *mut _)
}

fn set_font(h: HWND, font: HFONT) {
    // SAFETY: WM_SETFONT on a live control.
    unsafe {
        SendMessageW(h, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
    }
}

fn tray_data(main: HWND) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: main,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        ..Default::default()
    };
    nid.hIcon = tray_icon();
    let s = state();
    let tip = format!(
        "Windive – {} – {} – {}",
        s.hotkey,
        short_mode(s.mode),
        if s.brain.is_empty() { "startet …" } else { &s.brain }
    );
    for (i, c) in tip.encode_utf16().take(nid.szTip.len() - 1).enumerate() {
        nid.szTip[i] = c;
    }
    nid
}

fn add_tray(main: HWND) {
    let nid = tray_data(main);
    // SAFETY: nid is fully initialised.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

fn update_tray(main: HWND) {
    let nid = tray_data(main);
    // SAFETY: nid is fully initialised.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

fn remove_tray(main: HWND) {
    let nid = tray_data(main);
    // SAFETY: nid is fully initialised.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

fn register_hotkey(main: HWND) {
    // SAFETY: plain registration for this window.
    unsafe {
        if RegisterHotKey(Some(main), 1, MOD_CONTROL | MOD_NOREPEAT, VK_SPACE.0 as u32).is_ok() {
            state().hotkey = "Strg+Leertaste";
        } else if RegisterHotKey(Some(main), 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as u32).is_ok() {
            state().hotkey = "Strg+Alt+Leertaste";
        } else {
            state().hotkey = "Klick aufs Symbol";
        }
    }
}

/// Keys removed in the setup during this run. The process environment is a
/// copy from Windive's start and would bring them back until the next login.
static FORGOTTEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// Called by the setup after "Entfernen".
pub fn forget_key(name: &'static str) {
    FORGOTTEN.lock().unwrap_or_else(|e| e.into_inner()).push(name);
}

/// An API key: from the Windows vault (set in the setup), else the old way,
/// an environment variable of this process or, when Windive was started
/// before it was set, of the user in the registry.
pub(crate) fn key(name: &str) -> Option<String> {
    if let Some(v) = vault::read(name) {
        return Some(v);
    }
    if FORGOTTEN.lock().unwrap_or_else(|e| e.into_inner()).contains(&name) {
        return None;
    }
    if let Ok(v) = std::env::var(name)
        && !v.trim().is_empty()
    {
        return Some(v.trim().to_string());
    }
    settings::user_var(name)
}

/// Freefall's brain Python: WINDIVE_PYTHON, then a Freefall install next to
/// Windive (`..\brain\python`), then the Freefall MSI's folder.
pub(crate) fn python() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("WINDIVE_PYTHON")
        && Path::new(&p).is_file()
    {
        return Some(p.into());
    }
    let exe = std::env::current_exe().ok()?;
    if let Some(p) = brain::bundled_python(&exe) {
        return Some(p);
    }
    let installed = Path::new(r"C:\Program Files\Freefall\brain\python\python.exe");
    installed.is_file().then(|| installed.to_path_buf())
}

/// Windive's own copy of the brain's Python code (with its fixes):
/// WINDIVE_BRAIN_SRC, then `brain-src` next to Windive, then the source tree
/// it was built from. None: the installed Freefall package as it is.
pub fn brain_src() -> Option<PathBuf> {
    let has = |p: &Path| p.join("freefall").join("cli.py").is_file();
    if let Ok(p) = std::env::var("WINDIVE_BRAIN_SRC")
        && has(Path::new(&p))
    {
        return Some(p.into());
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("brain-src")))
        && has(&dir)
    {
        return Some(dir);
    }
    let built = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("src");
    has(&built).then_some(built)
}

/// The brain command: as Freefall's own launcher (isolated Python, exits
/// with Windive), but importing Windive's brain code first when there is one.
fn brain_command(py: &Path, addr: std::net::SocketAddr) -> Command {
    let Some(src) = brain_src() else {
        return brain::command(py, addr, &owner_token());
    };
    let mut cmd = Command::new(py);
    cmd.args(["-I", "-B", "-c", BRAIN_BOOT])
        .arg(&src)
        .args(["serve", "--host"])
        .arg(addr.ip().to_string())
        .arg("--port")
        .arg(addr.port().to_string())
        .env("FREEFALL_EXIT_WITH_APP", "1")
        // Freefall 0.3.0: the brain serves only the app holding this token,
        // so no other program on the computer can drive it.
        .env(freefall_client_core::owner::TOKEN_ENV, owner_token());
    cmd
}

/// The token of the brain Windive started: one per brain start.
static OWNER_TOKEN: Mutex<Option<String>> = Mutex::new(None);

fn owner_token() -> String {
    let t = freefall_client_core::owner::random_hex().unwrap_or_default();
    *OWNER_TOKEN.lock().unwrap_or_else(|e| e.into_inner()) = (!t.is_empty()).then(|| t.clone());
    t
}

/// `python -I -c BRAIN_BOOT <src> serve ...`: -I keeps PYTHONPATH and user
/// site-packages out, so the source folder is put on the path here.
const BRAIN_BOOT: &str = "import sys; sys.path.insert(0, sys.argv.pop(1));                           from freefall.cli import main; sys.exit(main(sys.argv[1:]))";

/// Stops the brain and starts it with the keys as they are now.
fn restart_brain(main: HWND) {
    if state().busy {
        state().restart_pending = true;
        append("Neue Schlüssel gelten, sobald der laufende Auftrag fertig ist.");
        return;
    }
    state().restart_pending = false;
    // Dropping it stops the process.
    let had = BRAIN.lock().unwrap_or_else(|e| e.into_inner()).take().is_some();
    state().brain = "Gehirn startet neu …".into();
    refresh_label();
    start_brain_after(main, had);
}

fn start_brain(main: HWND) {
    start_brain_after(main, false);
}

/// `stopped`: a brain of ours was just stopped; wait for its port to close.
fn start_brain_after(main: HWND, stopped: bool) {
    let keys: Vec<(&'static str, String)> = task::KEY_VARS.iter().filter_map(|k| key(k).map(|v| (*k, v))).collect();
    *KEYS.lock().unwrap_or_else(|e| e.into_inner()) = keys.clone();
    let has = |k: &str| keys.iter().any(|(n, _)| *n == k);
    let ai = settings::ai();
    let owned = |(s, l): (&str, &str)| (s.to_string(), l.to_string());
    let mut note = None;
    let local = if ai == settings::Ai::Local {
        let found = task::local_provider(&ollama_models());
        if found.is_none() {
            note = Some(format!(
                "Lokal: Ollama mit einem Bildmodell fehlt. ollama.com installieren, dann „ollama pull {}“. Bis dahin: Schnell.",
                task::LOCAL_SUGGESTION
            ));
        }
        found
    } else {
        None
    };
    let is_local = local.is_some();
    let (spec, label) = match (ai, local) {
        (_, Some(spec)) => {
            let label = format!("Lokal: {} (nichts verlässt den PC)", spec.trim_start_matches("ollama:"));
            (spec, label)
        }
        (settings::Ai::Thorough, None) => owned(task::thorough_provider(has).unwrap_or_else(|| task::provider(has))),
        _ => owned(task::provider(has)),
    };
    // Local: no key reaches the brain, so nothing it does can go online.
    let keys: Vec<(&'static str, String)> = if is_local { Vec::new() } else { keys.clone() };
    let (decider, decider_label) = if is_local { ("local", None) } else { task::decider(has) };
    let fallback = if is_local { None } else { task::fallback(&spec, has) };
    let stepup = task::stepup(ai, is_local, &spec, has);
    let live = (ai == settings::Ai::Live).then(|| task::live_provider(has)).flatten();
    if ai == settings::Ai::Live && live.is_none() {
        note = Some("Live braucht einen Gemini- oder OpenAI-Schlüssel (Einrichtung …). Bis dahin: Schnell.".into());
    }
    let mut model = match decider_label {
        Some(d) => format!("{label} + {d}"),
        None => label.clone(),
    };
    if let Some((_, l)) = live {
        model = format!("{model} · Live: {l}");
    }
    state().model = model;
    if let Some(n) = note {
        append(&n);
    }
    let main_raw = main.0 as isize;
    std::thread::spawn(move || {
        let status = (|| -> Result<String, String> {
            let addr = freefall_client_core::transport::loopback_addr(BRAIN_URL)?;
            if keys.is_empty() && !is_local {
                return Err("kein API-Schlüssel – im Menü am Symbol: Einrichtung …".into());
            }
            for _ in 0..50 {
                if !stopped || !brain::listening(addr) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if brain::listening(addr) {
                return Ok(format!("{label} (Gehirn lief schon)"));
            }
            let py =
                python().ok_or("Freefall-Gehirn nicht gefunden: Freefall installieren oder WINDIVE_PYTHON setzen")?;
            let mut cmd = brain_command(&py, addr);
            cmd.args(["--provider", spec.as_str(), "--decider", decider]);
            if let Some(f) = fallback {
                // A busy planner (503/429) hands that turn to this one
                // (src/freefall/providers/fallback.py).
                cmd.env("FREEFALL_FALLBACK_PROVIDER", f);
            }
            if let Some(s) = stepup {
                // A task the quick planner stalls on goes on with this one
                // (src/freefall/providers/stepup.py).
                cmd.env("FREEFALL_STEPUP_PROVIDER", s);
            }
            // One JSONL log per task in %APPDATA%/Windive/runs (local only):
            // without it, "stopped after 6 turns" could not be explained.
            if let Some(runs) = settings::dir().map(|d| d.join("runs")) {
                cmd.env("FREEFALL_LOG_SESSIONS", "1").env("FREEFALL_RUNS_DIR", runs);
            }
            // Six turns (Freefall's default outside Drive) end a web shop
            // task half-way: product page, scroll, button, check.
            cmd.env("FREEFALL_MAX_TURNS", "12");
            for (k, v) in &keys {
                cmd.env(k, v);
            }
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            }
            let started = StartedBrain::start(cmd, addr, brain::START_WAIT)?;
            *BRAIN.lock().unwrap_or_else(|e| e.into_inner()) = Some(started);
            Ok(label.to_string())
        })();
        let text = match status {
            Ok(s) => format!("bereit · {s}"),
            Err(e) => format!("Gehirn-Fehler: {e}"),
        };
        post_box(main_raw, WM_STATUS, text);
    });
}

fn post_box(main: isize, msg: u32, text: String) {
    let ptr = Box::into_raw(Box::new(text));
    // SAFETY: the receiver takes the box back with Box::from_raw.
    if unsafe { PostMessageW(Some(hwnd(main)), msg, WPARAM(0), LPARAM(ptr as isize)) }.is_err() {
        // SAFETY: not delivered, so still ours.
        drop(unsafe { Box::from_raw(ptr) });
    }
}

fn refresh_label() {
    if !ENROLL.with(|e| e.try_borrow().is_ok_and(|e| e.is_some())) {
        crate::panel::set_note(None); // the label asks for the next take
    }
    repaint();
}

/// Paint the task window anew (it draws from STATE and the panel).
fn repaint() {
    let popup = hwnd(state().popup);
    // SAFETY: invalidating our own window.
    unsafe {
        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(popup), None, false);
    }
}

/// Dark title-less frame with Windows 11's round corners and shadow.
fn dark_frame(popup: HWND) {
    use windows::Win32::Graphics::Dwm::{
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
    };
    // SAFETY: attributes on our own window, pointers live for the call;
    // older Windows ignores what it does not know.
    unsafe {
        let on: i32 = 1;
        let _ = DwmSetWindowAttribute(popup, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as *const _, 4);
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(popup, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const _, 4);
    }
}

fn append(text: &str) {
    crate::panel::push(text);
    repaint();
}

fn show_popup() {
    {
        let mut s = state();
        if !s.busy {
            s.target = s.last_app.clone();
        }
    }
    refresh_label();
    let (popup, input) = {
        let s = state();
        (hwnd(s.popup), hwnd(s.input))
    };
    // SAFETY: live windows of this thread.
    unsafe {
        // SW_SHOW leaves a minimized window minimized (a caption bar in the
        // corner, after Win+D): restore it, so the shortcut always shows it.
        let _ = ShowWindow(popup, if IsIconic(popup).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(popup);
        let _ = SetFocus(Some(input));
        SendMessageW(input, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        // The clock and the status move while it is open.
        let _ = SetTimer(Some(popup), 1, 500, None);
    }
}

fn hide_popup() {
    // Not inside the call: ShowWindow sends messages to this thread's
    // windows while it runs, and a handler that locks STATE would freeze.
    let popup = hwnd(state().popup);
    // SAFETY: live window.
    unsafe {
        let _ = KillTimer(Some(popup), 1);
        let _ = ShowWindow(popup, SW_HIDE);
    }
}

fn set_mode(m: Mode) {
    state().mode = m;
    settings::save_mode(m);
    refresh_label();
    // Read first, then call: a guard taken inside the call's arguments lives
    // until the end of the statement, and update_tray locks STATE again
    // (that froze Windive on the first mode change).
    let main = hwnd(state().main);
    update_tray(main);
}

fn short_mode(m: Mode) -> &'static str {
    match m {
        Mode::DryRun => "Probe",
        Mode::Background => "Handeln",
        Mode::Guide => "Zeigen",
        Mode::Drive => "Steuern",
    }
}

/// The drawn icon, made once (an HICON lives until the process ends).
fn tray_icon() -> HICON {
    static ICON: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
    HICON(*ICON.get_or_init(|| look::icon().0 as isize) as *mut _)
}

fn popup_visible() -> bool {
    // SAFETY: plain query on our own window.
    unsafe { IsWindowVisible(hwnd(state().popup)) }.as_bool()
}

fn ear_capturing() -> bool {
    EAR.with(|e| e.borrow().as_ref().is_some_and(|e| e.capturing()))
}

/// Wake word on: set it up the first time (in the background), then listen.
fn enable_wake(main: HWND) {
    if wake::ready() {
        start_ear(main);
        return;
    }
    let Some(py) = python() else {
        append("Startwort: Freefall-Gehirn nicht gefunden.");
        return;
    };
    append("Startwort wird einmalig eingerichtet (lädt etwa 115 MB, eine Minute) …");
    let raw = main.0 as isize;
    std::thread::spawn(move || {
        let text = match wake::install(&py) {
            Ok(()) => "installed".to_string(),
            Err(e) => format!("installerror:{e}"),
        };
        post_box(raw, WM_WAKE_INFO, text);
    });
}

fn start_ear(main: HWND) {
    if EAR.with(|e| e.borrow().is_some()) {
        return;
    }
    let Some(py) = python() else { return };
    let raw = main.0 as isize;
    let ear = wake::Ear::start(&py, move |event| match event {
        wake::Event::Wake => {
            // SAFETY: a plain post to Windive's main window.
            unsafe {
                let _ = PostMessageW(Some(hwnd(raw)), WM_WAKE, WPARAM(0), LPARAM(0));
            }
        }
        wake::Event::Ready => post_box(raw, WM_WAKE_INFO, "ready".into()),
        wake::Event::Error(e) => post_box(raw, WM_WAKE_INFO, format!("error:{e}")),
    });
    match ear {
        Ok(ear) => {
            EAR_WAITING.with(|w| w.set(false));
            // SAFETY: stopping this thread's own timer.
            unsafe {
                let _ = KillTimer(Some(main), TIMER_EAR_RETRY);
            }
            EAR.with(|e| *e.borrow_mut() = Some(ear));
            // SAFETY: a timer on this thread's window.
            unsafe {
                let _ = SetTimer(Some(main), TIMER_WAKE, 50, None);
            }
        }
        Err(e) => {
            // A Bluetooth headset is often not there yet (after start, while
            // it connects or switches to its hands-free profile): retry
            // quietly instead of giving up.
            if !EAR_WAITING.with(|w| w.replace(true)) {
                append(&format!("Startwort wartet aufs Mikrofon: {e}"));
            }
            // SAFETY: a timer on this thread's window.
            unsafe {
                let _ = SetTimer(Some(main), TIMER_EAR_RETRY, 5000, None);
            }
        }
    }
}

fn stop_ear(main: HWND) {
    // SAFETY: stopping this thread's own timers.
    unsafe {
        let _ = KillTimer(Some(main), TIMER_WAKE);
        let _ = KillTimer(Some(main), TIMER_EAR_RETRY);
    }
    EAR_WAITING.with(|w| w.set(false));
    // Dropping it closes the microphone and ends the listener, on a thread
    // of its own: waveInReset can block for good on a device that is going
    // away, and on the UI thread that froze Windive (17.12.2026).
    if let Some(ear) = EAR.with(|e| e.borrow_mut().take()) {
        std::thread::spawn(move || drop(ear));
    }
}

fn on_wake_info(main: HWND, text: &str) {
    match text {
        "installed" => {
            if settings::wake_on() {
                start_ear(main);
            }
        }
        "ready" => {
            append(&format!(
                "Startwort an: {} sagen, kurz warten, dann den Auftrag sprechen.",
                wake::word_name()
            ));
            if wake::has_keyword() && settings::keyword_text().is_none() {
                append(
                    "Tipp: Lerne dein Codewort einmal neu ein (Menü am Symbol). Dann merke ich mir, wie es geschrieben wird, \
                     und nehme es aus deinen Aufträgen heraus.",
                );
            }
        }
        _ => {
            if let Some(learned) = text.strip_prefix("learned:") {
                let (info, spoken) = learned.split_once('\t').unwrap_or((learned, ""));
                settings::set_keyword_text(spoken);
                // The listener reads the templates when it starts.
                stop_ear(main);
                start_ear(main);
                companion::set_mood(Mood::Happy);
                refresh_label();
                let spread = info.split_whitespace().collect::<Vec<_>>();
                if spread.contains(&"weak") {
                    append(
                        "⚠ Das Wort unterscheidet sich bei diesem Mikrofon kaum von normaler Sprache. \
                         Es kann aus Versehen wecken oder schlecht erkannt werden. Besser: in ruhiger Umgebung neu einlernen, \
                         deutlich sprechen, ein längeres oder ungewöhnlicheres Wort nehmen („Hallo Computer“).",
                    );
                }
                append(&format!(
                    "✅ Codewort gelernt (Schwelle {}, deine Aufnahmen {} auseinander, normaler Satz {}). \
                     Sag es jetzt zum Ausprobieren. „Hey Jarvis“ geht weiterhin.",
                    spread.first().unwrap_or(&"?"),
                    spread.get(1).unwrap_or(&"?"),
                    spread.get(2).unwrap_or(&"?")
                ));
                if !spoken.trim().is_empty() {
                    append(&format!(
                        "Ich schreibe es als „{}“ und nehme es aus deinen Aufträgen heraus, auch wenn du es mehrmals sagst.",
                        spoken.trim()
                    ));
                }
            } else if let Some(e) = text.strip_prefix("learnerror:") {
                companion::set_mood(Mood::Sad);
                refresh_label();
                append(&format!("🎓 Einlernen ging nicht: {e}. Bitte noch einmal versuchen."));
            } else if let Some(e) = text.strip_prefix("installerror:") {
                settings::set_wake(false);
                append(&format!("Startwort: {e}"));
            } else if let Some(e) = text.strip_prefix("error:") {
                append(&format!("Startwort-Erkennung: {e}"));
            }
        }
    }
}

/// "Hey Jarvis": answer with a sound and the window, then record. While a
/// task runs, what follows corrects that task (Skydive does this too: talk
/// over it, it changes course).
fn on_wake() {
    if crate::desk::dictating() {
        return; // the microphone is open anyway
    }
    if settings::ai() == settings::Ai::Live {
        if !live_running() {
            let main = state().main;
            toggle_live(hwnd(main));
        }
        return;
    }
    if TALK.with(|t| t.borrow().is_some()) || ear_capturing() || ENROLL.with(|e| e.borrow().is_some()) {
        return;
    }
    let busy = state().busy;
    if !busy {
        if let Some(app) = apps::foreground_app() {
            state().last_app = Some(app);
        }
        // Not during a task: the window taking the front would pull the
        // focus out of the app Windive is typing into.
        show_popup();
        keep_working_in_recent_app();
    }
    // SAFETY: plain system sound.
    unsafe {
        let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_OK);
    }
    set_label_text(if busy {
        "🎤 Ja? Was soll ich anders machen? („Stopp“ hält an, Pause = fertig)"
    } else {
        "🎤 Ja? Ich höre zu … (Pause = fertig)"
    });
    if !busy {
        companion::set_mood(Mood::Listening);
    }
    crate::speak::stop();
    EAR.with(|e| {
        if let Some(e) = e.borrow_mut().as_mut() {
            e.begin_capture();
        }
    });
}

/// Woken by voice, Windive keeps working in the app of its last task, if
/// that ended less than 3 minutes ago and the app is still open. The user
/// reads, talks, looks elsewhere: "Scrolle wieder hoch" scrolled the Claude
/// app, where the test list was open, instead of Opera, where Windive had
/// just scrolled down (17.12.2026). The shortcut keeps taking the app in
/// front: pressing it there is a choice.
fn keep_working_in_recent_app() {
    let recent = {
        let s = state();
        s.worked_in
            .clone()
            .filter(|(app, at)| at.elapsed() < Duration::from_secs(180) && s.target.as_deref() != Some(app.as_str()))
    };
    if let Some((app, _)) = recent.filter(|(app, _)| apps::visible(app)) {
        state().target = Some(app.clone());
        refresh_label();
        append(&format!(
            "→ weiter in {app}, wo ich gerade gearbeitet habe (für ein anderes Programm: es nach vorn holen und Strg+Leertaste)"
        ));
    }
}

fn poll_ear() {
    let busy = state().busy;
    let dictating = crate::desk::dictating();
    let turned = WAS_DICTATING.with(|w| w.replace(dictating)) != dictating;
    if dictating {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        // SAFETY: only reads key state; the low bit: pressed since last time.
        if unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } & 1 != 0 {
            crate::dictation::USER_ACTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let keep = if dictating { DICTATION_QUIET } else { FOLLOW };
    // (heard, was in conversation mode, still is)
    let (heard, following, now) = EAR.with(|e| {
        let mut e = e.borrow_mut();
        let Some(e) = e.as_mut() else {
            return (None, false, false);
        };
        // A question is answered without the wake word, also when the
        // conversation mode is off.
        let asked = question().is_some();
        e.dictation = dictating;
        if turned {
            if dictating || settings::conversation_on() {
                e.follow(keep);
            } else {
                e.end_follow();
            }
        }
        if asked != e.answer {
            e.answer = asked;
            if asked {
                e.headset = crate::act::output_is_headset();
                e.follow(keep);
            } else if !settings::conversation_on() && !dictating {
                e.end_follow();
            }
        }
        let was = e.following();
        if (busy && was) || asked {
            e.follow(keep); // a running task keeps the conversation open
        }
        (e.poll(), was, e.following())
    });
    if WAS_FOLLOWING.with(|w| w.replace(now)) != now {
        if !now && dictating {
            crate::desk::end();
        } else if !now {
            append(&format!(
                "💬 Gespräch beendet – wieder mit {} wecken.",
                wake::word_name()
            ));
        }
        refresh_label();
    }
    let Some(pcm) = heard else { return };
    if ENROLL.with(|e| e.borrow().is_some()) {
        enroll_take(pcm);
        return;
    }
    if pcm.is_empty() && dictating {
        return;
    }
    if pcm.is_empty() {
        append("🎤 Nach dem Startwort kam nichts – wieder bereit.");
        if !state().busy {
            companion::set_mood(Mood::Idle);
        }
        refresh_label();
        return;
    }
    if !dictating {
        append(&format!("🎤 {:.1} s gehört", audio::seconds(pcm.len())));
    }
    // After the first request, the next ones need no wake word (Skydive
    // listens all along; here for FOLLOW after the last one).
    if settings::conversation_on() || dictating {
        EAR.with(|e| {
            if let Some(e) = e.borrow_mut().as_mut() {
                e.follow(keep);
            }
        });
    }
    submit_voice(pcm, following);
}

/// Takes of the own code word, then one ordinary sentence (the negative).
const ENROLL_TAKES: usize = 5;

/// "Eigenes Codewort einlernen": five takes of the word, one sentence.
fn start_enroll(main: HWND) {
    // Also while a task runs: the takes go to the learning, never to the
    // task (17.12.2026: refused here, and the five "Hey Windy" then went to
    // the model one by one, as tasks).
    if EAR.with(|e| e.borrow().is_none()) {
        if !settings::wake_on() {
            settings::set_wake(true);
            enable_wake(main);
        }
        append(
            "Das Startwort wird gerade eingeschaltet. Sobald „Startwort an“ erscheint, den Menüpunkt bitte noch einmal wählen.",
        );
        return;
    }
    EAR.with(|e| {
        if let Some(e) = e.borrow_mut().as_mut() {
            e.end_follow();
        }
    });
    crate::speak::stop();
    ENROLL.with(|e| *e.borrow_mut() = Some(Vec::new()));
    show_popup();
    append(
        "🎓 Codewort einlernen: Sag dein Codewort fünfmal, jedes Mal wenn ich darum bitte, so wie du es später sagst. \
         Gut sind zwei bis drei Silben, die im Alltag selten vorkommen („Hey Windi“, „Hallo Computer“). \
         Danach einmal einen ganz normalen Satz. Die Aufnahmen bleiben auf diesem PC und werden nach dem Lernen gelöscht.",
    );
    enroll_next(0);
}

/// Ask for the next take (`have` so far) and listen for it.
fn enroll_next(have: usize) {
    set_label_text(&if have < ENROLL_TAKES {
        format!("🎓 Codewort {}/{ENROLL_TAKES}: jetzt dein Codewort sagen", have + 1)
    } else {
        "🎓 Zum Schluss: einen ganz normalen Satz sagen (z. B. was du heute vorhast)".to_string()
    });
    companion::set_mood(Mood::Listening);
    EAR.with(|e| {
        if let Some(e) = e.borrow_mut().as_mut() {
            e.begin_capture();
        }
    });
}

/// One recording while learning the code word.
fn enroll_take(pcm: Vec<u8>) {
    if pcm.is_empty() {
        append("🎓 Nichts gehört – bitte noch einmal.");
        let have = ENROLL.with(|e| e.borrow().as_ref().map_or(0, Vec::len));
        enroll_next(have);
        return;
    }
    let have = ENROLL.with(|e| {
        let mut e = e.borrow_mut();
        let takes = e.as_mut().expect("enrolling");
        takes.push(pcm);
        takes.len()
    });
    if have <= ENROLL_TAKES {
        append(&format!("🎓 {have}/{ENROLL_TAKES} ✓"));
        enroll_next(have);
        return;
    }
    let mut takes = ENROLL.with(|e| e.borrow_mut().take()).unwrap_or_default();
    let other = takes.pop().unwrap_or_default();
    let Some(py) = python() else {
        append("🎓 Freefall-Gehirn nicht gefunden.");
        return;
    };
    append("🎓 Lerne das Codewort … (ein paar Sekunden)");
    companion::set_mood(Mood::Thinking);
    let main = state().main;
    std::thread::spawn(move || {
        let text = match wake::learn(&py, &takes, &other) {
            Ok(info) => {
                // How speech recognition writes the word, to take it out of
                // requests later (task::strip_wake).
                let keys = keys();
                let _ = &keys;
                let spoken = hear(&takes[0], false).unwrap_or_default();
                format!("learned:{info}\t{spoken}")
            }
            Err(e) => format!("learnerror:{e}"),
        };
        post_box(main, WM_WAKE_INFO, text);
    });
}

/// What was heard without "Hey Jarvis" and the own code word; the words
/// themselves when nothing else was said (they are chatter then: "Ja?").
fn without_wake_words(heard: String) -> String {
    let rest = task::strip_wake(&task::without_wake(&heard), settings::keyword_text().as_deref());
    if rest.trim().is_empty() { heard } else { rest }
}

/// Other apps quieter while Windive listens: after the wake word, in
/// conversation mode, while push to talk is held, while learning the code
/// word (duck.rs).
fn update_duck() {
    thread_local! {
        static DUCKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let listening = TALK.with(|t| t.borrow().is_some())
        || EAR.with(|e| e.borrow().as_ref().is_some_and(|e| e.capturing() || e.following()))
        || ENROLL.with(|e| e.borrow().is_some());
    let want = listening && settings::duck_on();
    if DUCKED.with(|d| d.replace(want)) != want {
        crate::duck::set(want);
    }
}

/// Whether conversation mode is listening right now (UI thread).
fn following() -> bool {
    EAR.with(|e| {
        e.try_borrow()
            .ok()
            .is_some_and(|e| e.as_ref().is_some_and(|e| e.following()))
    })
}

/// `windive --setup` (installer, Start menu): open the setup window, in the
/// running Windive when there is one.
fn setup_asked() -> bool {
    std::env::args().any(|a| a == "--setup")
}

fn open_setup(main: HWND) {
    setup::open(main, WM_KEYS_CHANGED, ui_font(), scale);
}

fn tray_menu(main: HWND) {
    let mode = state().mode;
    // SAFETY: a menu built, shown and destroyed on this thread.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let item = |id: usize, text: &str, checked: bool| {
            let t = wide(text);
            let flags = if checked { MF_STRING | MF_CHECKED } else { MF_STRING };
            let _ = AppendMenuW(menu, flags, id, PCWSTR(t.as_ptr()));
        };
        let hotkey = state().hotkey;
        item(ID_SHOW, &format!("Auftrag … ({hotkey})"), false);
        let recent = if settings::memory_on() {
            crate::memory::load().tasks
        } else {
            Vec::new()
        };
        if !recent.is_empty()
            && let Ok(sub) = CreatePopupMenu()
        {
            for (i, t) in recent.iter().take(10).enumerate() {
                let short: String = t.chars().take(60).collect();
                let label = wide(&if short.len() < t.len() {
                    format!("{short} …")
                } else {
                    short
                });
                let _ = AppendMenuW(sub, MF_STRING, ID_AGAIN + i, PCWSTR(label.as_ptr()));
            }
            let t = wide("Nochmal …");
            let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, PCWSTR(t.as_ptr()));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        item(ID_PROBE, mode_name(Mode::DryRun), mode == Mode::DryRun);
        item(ID_ACT, mode_name(Mode::Background), mode == Mode::Background);
        item(ID_GUIDE, mode_name(Mode::Guide), mode == Mode::Guide);
        item(ID_DRIVE, mode_name(Mode::Drive), mode == Mode::Drive);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let model = wide(&format!("Modell: {}", state().model));
        let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, PCWSTR(model.as_ptr()));
        item(
            ID_WAKE,
            "Auf Startwort hören (Hey Jarvis, eigenes Codewort)",
            settings::wake_on(),
        );
        item(
            ID_KEYWORD,
            if wake::has_keyword() {
                "Eigenes Codewort neu einlernen …"
            } else {
                "Eigenes Codewort einlernen …"
            },
            false,
        );
        item(
            ID_CONVERSATION,
            "Gespräch: danach ohne „Hey Jarvis“ weiter zuhören",
            settings::conversation_on(),
        );
        item(
            ID_DUCK,
            "Andere Programme leiser, solange ich zuhöre",
            settings::duck_on(),
        );
        item(
            ID_DRIVE_OK,
            "Maus und Tastatur ohne Nachfrage (Live, Steuern)",
            settings::drive_ok(),
        );
        item(ID_COMPANION, "Begleiter „Windi“ zeigen", settings::companion_on());
        item(ID_SPEAK, "Antworten vorlesen", settings::speak_on());
        item(ID_MEMORY, "Letzte Aufträge und Vorlieben merken", settings::memory_on());
        item(ID_FORGET, "Gedächtnis löschen", false);
        {
            let sub = CreatePopupMenu().unwrap_or_default();
            let now = settings::ai();
            for (i, a) in settings::Ai::ALL.iter().enumerate() {
                let label = wide(ai_name(*a));
                let flags = if *a == now { MF_STRING | MF_CHECKED } else { MF_STRING };
                let _ = AppendMenuW(sub, flags, ID_AI + i, PCWSTR(label.as_ptr()));
            }
            let t = wide(&format!("KI-Modus: {}", ai_short(now)));
            let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, PCWSTR(t.as_ptr()));
        }
        item(
            ID_LOCAL_STT,
            &format!(
                "Spracherkennung auf diesem PC (offline{})",
                if crate::localstt::ready() {
                    String::new()
                } else {
                    format!(", einmalig {} MB", crate::localstt::SIZE_MB)
                }
            ),
            settings::local_stt_on(),
        );
        if settings::local_stt_on() {
            item(
                ID_EXACT_STT,
                &format!(
                    "    … genauer, mit der Grafikkarte{}",
                    if crate::localstt::exact_ready() {
                        String::new()
                    } else {
                        format!(" (einmalig {} MB)", crate::localstt::EXACT_MB)
                    }
                ),
                settings::exact_stt_on(),
            );
        }
        item(ID_SETUP, "Einrichtung …", false);
        item(
            ID_UPDATES,
            "Nach Updates suchen (GitHub, beim Start)",
            settings::updates_on(),
        );
        if let Some(v) = UPDATE.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            item(ID_INSTALL_UPDATE, &format!("Update auf {v} installieren …"), false);
        }
        item(ID_AUTOSTART, "Mit Windows starten", settings::autostart_enabled());
        item(ID_QUIT, "Beenden", false);
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        // The menu closes when clicked elsewhere only if its owner is in front.
        let _ = SetForegroundWindow(main);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, None, main, None);
        let _ = DestroyMenu(menu);
    }
}

fn submit() {
    let input = hwnd(state().input);
    // SAFETY: reading a live edit control into a sized buffer.
    let text = unsafe {
        let len = GetWindowTextLengthW(input) as usize;
        let mut buf = vec![0u16; len + 1];
        let n = GetWindowTextW(input, &mut buf) as usize;
        String::from_utf16_lossy(&buf[..n])
    };
    let text = text.trim().to_string();
    if text.is_empty() {
        return;
    }
    // A question of the dictation or of Live: no task runs that would take
    // the answer ("Ja" became a task of its own, 22.12.2026).
    if let Some(q) = question()
        && (crate::desk::dictating() || live_running() || !state().busy)
    {
        let out = |l: String| append(&l);
        let answered = answer_question(q, &text, &out) || (task::is_stop(&text) && answer_question(q, "nein", &out));
        if answered || !live_running() {
            // SAFETY: clearing a live edit control.
            unsafe {
                let _ = SetWindowTextW(input, w!(""));
            }
            if !answered {
                not_an_answer(q, &text, &out);
            }
            return;
        }
    }
    if live_running() {
        // Live: typed words go into the conversation.
        // SAFETY: clearing a live edit control.
        unsafe {
            let _ = SetWindowTextW(input, w!(""));
        }
        append(&format!("> {text}"));
        steer(if task::ends_live(&text) {
            Steer::Stop
        } else {
            Steer::Say(text)
        });
        return;
    }
    // SAFETY: clearing a live edit control.
    unsafe {
        let _ = SetWindowTextW(input, w!(""));
    }
    if crate::desk::dictating() {
        crate::desk::text(text);
        return;
    }
    if state().busy {
        // Typed while a task runs: a correction, as when it is spoken.
        if let Some(q) = question()
            && answer_question(q, &text, &|l| append(&l))
            && !task::is_stop(&text)
        {
            return;
        }
        if task::is_stop(&text) {
            steer(Steer::Stop);
            crate::speak::stop();
            append("✋ Stopp – Auftrag wird angehalten.");
        } else if for_windive(&text) {
            close_afterwards(text, &|l| append(&l));
        } else {
            append(&format!("↪ Korrektur: {text}"));
            steer(Steer::Say(text));
        }
        return;
    }
    start_text_task(text);
}

/// Run `text` as a task, as if it were typed (UI thread).
fn start_text_task(text: String) {
    let (busy, mode, target, main) = {
        let s = state();
        (s.busy, s.mode, s.target.clone(), s.main)
    };
    if busy {
        append(&format!("„{text}“: es läuft noch ein Auftrag. Esc zweimal stoppt ihn."));
        return;
    }
    append(&format!("\r\n> {text}"));
    state().busy = true;
    click_through(true);
    refresh_label();
    companion::set_mood(Mood::Thinking);
    std::thread::spawn(move || {
        let out = |s: String| post_box(main, WM_LINE, s);
        run_task(&text, mode, target, &out);
        // SAFETY: plain post to the main window.
        unsafe {
            let _ = PostMessageW(Some(hwnd(main)), WM_DONE, WPARAM(0), LPARAM(0));
        }
    });
}

/// One task on a worker thread: open the app if asked, bind to the target,
/// run the Freefall client, report each line.
/// "Lösch die Datei x.txt (auf dem Desktop)". False: not such a request.
fn trash_file(text: &str, mode: Mode, out: &dyn Fn(String)) -> bool {
    let Some((name, dir)) = crate::trash::parse(text) else {
        return false;
    };
    let Some(home) = std::env::var_os("USERPROFILE") else {
        return false;
    };
    let found = crate::trash::find(std::path::Path::new(&home), &name, dir);
    let path = match found.as_slice() {
        // "Lösche die markierte Datei": not a name, a task for the model.
        [] if !crate::trash::has_extension(&name) => return false,
        [] => {
            let place = dir.map_or("auf dem Desktop, in Downloads oder Dokumente".into(), |d| {
                format!("in {d}")
            });
            out(format!("» Ich finde {place} keine Datei „{name}“."));
            return true;
        }
        [one] => one.clone(),
        more => {
            let places: Vec<String> = more.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            out(format!(
                "» „{name}“ gibt es mehrmals: {}. Sag den Ordner dazu.",
                places.join(", ")
            ));
            return true;
        }
    };
    if mode == Mode::DryRun || mode == Mode::Guide {
        out(format!("(Probe) Würde {} in den Papierkorb legen.", path.display()));
        return true;
    }
    let yes = confirm(&freefall_client_core::protocol::ConfirmRequest {
        confirm_id: "trash".into(),
        cmd_id: None,
        summary: format!("In den Papierkorb legen: {}", path.display()),
        countdown_s: 0.0,
    });
    out(if !yes {
        "» Nicht gelöscht.".into()
    } else {
        match crate::trash::trash(&path) {
            Ok(()) => format!(
                "» „{}“ liegt im Papierkorb.",
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
            Err(e) => format!("» Nicht gelöscht: {e}"),
        }
    });
    true
}

fn run_task(text: &str, mode: Mode, mut target: Option<String>, out: &dyn Fn(String)) {
    // Tidied words have lost their last mark; a mail or letter keeps it.
    let mark = text.trim().chars().last().filter(|c| ".!?".contains(*c));
    let text_said = text;
    let text = &task::chrome_not_chrom(&task::tidy(text));
    if task::is_stop(text) {
        // "Stopp" went to the model as a task, and the next request then
        // counted as its correction (19.12.2026).
        crate::speak::stop();
        out("Es läuft gerade nichts.".into());
        return;
    }
    // Without a question a "Nein" is nobody's order; the model would look
    // for something to refuse (22.12.2026).
    if text.split_whitespace().count() <= 2 && task::spoken_answer(text).is_some() {
        out("Es ist gerade keine Frage offen.".into());
        return;
    }
    if crate::mail::cut_off(text) {
        let q = "An wen? Sag bitte den ganzen Satz noch einmal.";
        out(format!("» {q}"));
        if settings::speak_on() {
            crate::speak::say(q);
        }
        return;
    }
    let ended = format!("{text}{}", mark.map(String::from).unwrap_or_default());
    if let Some(w) = crate::desk::wish(&ended) {
        if mode == Mode::DryRun || mode == Mode::Guide {
            out("(Probe) Das macht Windive nur im Modus „Handeln“ oder „Steuern“.".into());
        } else {
            companion::set_mood(Mood::Acting);
            crate::desk::run(w);
        }
        return;
    }
    // "Ja, senden" to a question that is gone: the model typed "Ja" into the
    // chat of whatever app was in front (23.12.2026).
    if task::only_answers(text_said) {
        out("» Es ist gerade keine Frage offen. Sag bitte den ganzen Auftrag.".into());
        return;
    }
    if let Some(q) = crate::quick::parse(text)
        && quick(q, mode, target.clone(), out)
    {
        return;
    }
    if let Some(m) = crate::more::parse(text)
        && more(m, target.clone(), out)
    {
        return;
    }
    *LAST_TASK.lock().unwrap_or_else(|e| e.into_inner()) = Some(text.to_string());
    // Last task's drawings go when a new one starts.
    crate::ink::clear();
    crate::speak::stop();
    // "Merk dir, dass ich Edge nutze": kept here, no model needed. Every
    // task goes into the memory too, for follow-ups in the next one.
    let remembered = if settings::memory_on() {
        if crate::memory::only_remember(text) {
            match crate::memory::stated_preference(text)
                .as_deref()
                .and_then(crate::memory::clean)
            {
                Some(p) => {
                    crate::memory::record(text);
                    out(format!("Gemerkt: {p}"));
                }
                None => out("Das merke ich mir nicht (leer, oder es sieht nach Passwort oder Schlüssel aus).".into()),
            }
            return;
        }
        Some(crate::memory::record(text))
    } else {
        None
    };
    if let Err(e) = win::init() {
        out(format!("Fehler: {e}"));
        return;
    }
    if trash_file(text, mode, out) {
        return;
    }
    if task::empties_bin(text) {
        empty_bin(mode, out);
        return;
    }
    if let Some(name) = task::close_name(text) {
        if mode == Mode::DryRun || mode == Mode::Guide {
            out(format!("(Probe) Würde {name} schließen."));
        } else if apps::close(&name) {
            let mut s = state();
            if s.target.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(&name)) {
                s.target = None;
            }
            drop(s);
            out(format!("{name} wird geschlossen."));
        } else {
            out(format!("„{name}“ ist nicht offen."));
        }
        return;
    }
    if task::asks_time(text) {
        let now = clock();
        if settings::speak_on() {
            crate::speak::say(&now);
        }
        out(format!("» {now}"));
        return;
    }
    // "Zeig mir, wo …" while set to Handeln: shown with arrows and boxes,
    // not done and not only told.
    let mode = if mode == Mode::Background && task::wants_showing(text) {
        out("Ich zeige es dir auf dem Bildschirm …".into());
        Mode::Guide
    } else {
        mode
    };
    // "Merk dir, dass ich Edge nutze": addresses open there.
    if settings::memory_on()
        && let Some(b) = crate::memory::preferred_browser()
        && target.as_deref() != Some(b)
        && task::visit(&task::tidy(text)).is_some()
    {
        state().target = Some(b.to_string());
        target = Some(b.to_string());
    }
    // "gehe zu amazon.de und suche nach LG TV": the search on that site
    // (went to the model, which typed the address into a field, 17.12.2026).
    if let Some((u, q)) = task::go_and_search(&task::tidy(text)) {
        state().site = task::host(&u);
        out(format!("Suche „{q}“ …"));
        open_url(
            &task::search_url(task::host(&u).as_deref(), &q),
            mode,
            target.as_deref(),
            out,
        );
        return;
    }
    // A web address needs no model: open it in the browser. What is to be
    // done there goes on in that browser, whatever was in front before.
    if let Some(v) = task::visit(&task::tidy(text)) {
        if let Some(b) = v.browser {
            target = Some(b.to_string());
        }
        open_url(&v.url, mode, target.as_deref(), out);
        if mode == Mode::DryRun || mode == Mode::Guide {
            return;
        }
        let start = Instant::now();
        let browser = loop {
            if let Some(b) = apps::foreground_app().filter(|f| task::is_browser(f)) {
                break b;
            }
            if start.elapsed() > Duration::from_secs(8) {
                if v.rest.is_some() {
                    out("Die Seite ist offen, aber der Browser kam nicht nach vorn.".into());
                }
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        state().target = Some(browser.clone());
        if let Some(rest) = v.rest {
            std::thread::sleep(Duration::from_millis(2000));
            run_task(&rest, mode, Some(browser), out);
        }
        return;
    }
    let mut req = task::parse(text);
    // "Öffne die Produktseite", "öffne Lazy Red Paprika" in a browser mean
    // the page, not a program: no app of that name, so the whole sentence
    // goes to the model in the browser (16.12.2026: "wurde weder als
    // Programm noch im Startmenü gefunden").
    if let Some(name) = req.open.clone()
        && target.as_deref().is_some_and(task::is_browser)
        && !apps::known(&name)
    {
        req.open = None;
        req.rest = Some(task::tidy(text));
    }
    if let Some(name) = &req.open {
        if mode == Mode::DryRun && !apps::visible(name) && !apps::restore(name) {
            out(format!(
                "(Probe) Würde „{name}“ öffnen. Für den Rest muss es offen sein."
            ));
            return;
        }
        out(format!("Öffne {name} …"));
        match apps::open(name, Duration::from_secs(20)) {
            Ok(stem) => {
                out(format!("{stem} ist offen, Windive arbeitet jetzt darin."));
                state().target = Some(stem.clone());
                if let Some(rest) = &req.rest
                    && mode != Mode::DryRun
                {
                    // Notepad brings its tabs back a moment after its window.
                    std::thread::sleep(Duration::from_millis(700));
                    if task::wants_new_page(&stem, rest, &apps::front_title())
                        && apps::foreground_app().is_some_and(|f| f.eq_ignore_ascii_case(&stem))
                        && let Some(keys) = crate::shortcut::combo("new page")
                    {
                        let _ = crate::shortcut::press(keys);
                        std::thread::sleep(Duration::from_millis(500));
                    }
                }
                target = Some(stem);
            }
            Err(e) => {
                out(e);
                return;
            }
        }
    }
    let Some(rest) = req.rest else { return };
    // "Öffne den Ordner Desktop und lösch die Datei x.txt"
    if trash_file(&rest, mode, out) {
        return;
    }
    if let Some(u) = task::url(&rest) {
        open_url(&u, mode, target.as_deref(), out);
        return;
    }
    let site = state().site.clone();
    if target.as_deref().is_some_and(task::is_browser)
        && let Some(q) = task::search(&rest)
        // "Suche dort nach X" on a site whose search Windive does not know:
        // the model uses the page's own search box.
        && !(task::search_here(&rest) && site.is_some() && !task::has_site_search(site.as_deref()))
    {
        out(format!("Suche „{q}“ …"));
        open_url(&task::search_url(site.as_deref(), &q), mode, target.as_deref(), out);
        return;
    }
    // In conversation mode no popup opens, and only the popup takes the app
    // in front as the target: "Hallo, wie geht es dir?" heard freely found
    // none (17.12.2026). The app in front before Windive, as the popup would.
    // The lock is taken and released on its own line: inside the `if let`
    // its guard lived through the block, which locked state() again and
    // hung Windive for good ("verstehe …", 18.12.2026).
    let last_app = state().last_app.clone();
    if target.is_none()
        && let Some(app) = last_app.filter(|a| apps::visible(a))
    {
        state().target = Some(app.clone());
        target = Some(app);
    }
    if target.is_none() && matches!(mode, Mode::Background | Mode::Drive) {
        out(
            "Kein Zielprogramm. Hol erst das Programm nach vorn und drück dann das Tastenkürzel,              oder sag „öffne Chrome und …“."
                .into(),
        );
        return;
    }
    if let Some(t) = &target {
        apps::restore(t);
    }
    // "Neuer Tab", "größer", "rückgängig": the brain cannot hold Ctrl or Alt
    // in Handeln mode, so Windive presses the shortcut in the bound app.
    // Strg+W closes the whole document in Word: only a browser has tabs to
    // close. The brain does not know these two at all.
    let word = task::instant_english(&rest);
    let own = matches!(word, Some("close tab" | "reset zoom" | "to the top" | "to the end"));
    if (mode == Mode::Background || (own && mode == Mode::Drive))
        && (!own || target.as_deref().is_some_and(task::is_browser))
        && let Some(keys) = word.and_then(crate::shortcut::combo)
    {
        if let Some(t) = &target {
            apps::focus(t);
            std::thread::sleep(Duration::from_millis(200));
        }
        match crate::shortcut::press(keys) {
            Ok(()) => out(format!("{rest} – erledigt.")),
            Err(e) => out(e),
        }
        return;
    }
    let drive = mode == Mode::Drive;
    if drive {
        // Drive types into the app in front, and only while the bound app
        // is in front: Windive's own window steps aside for the run.
        post(WM_HIDE_POPUP);
        std::thread::sleep(Duration::from_millis(250));
        if let Some(t) = &target {
            apps::focus(t);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let a = Args {
        brain: BRAIN_URL.into(),
        // "scroll runter", "nächster Tab": the brain's instant commands (no
        // model, about a millisecond) know English and Spanish only.
        text: Some(word.filter(|_| !own).map(str::to_string).unwrap_or(rest)),
        mode,
        private: target.clone(),
        fake: false,
        seconds: TASK_SECONDS,
        drive_consent: drive,
        memory: remembered,
        // The setup window names the provider the key goes to, and the
        // user chose it there: Freefall's terminal question before the
        // first frame has no terminal to ask in here.
        yes: true,
        live: None,
    };
    // The question box takes the front; in Drive mode the target gets it
    // back before the next key goes out.
    let refocus = target.clone().filter(|_| drive);
    let ask: freefall_client_core::session::Confirmer = Box::new(move |r| {
        let yes = confirm(r);
        if let Some(t) = &refocus {
            apps::focus(t);
            std::thread::sleep(Duration::from_millis(200));
        }
        yes
    });
    let speak = settings::speak_on();
    let token = OWNER_TOKEN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    match freefall_windows::run_real_with(&a, Some(ask), token, |line| {
        if speak && let Some(said) = line.strip_prefix("say: ") {
            crate::speak::say(said);
        }
        out(task::friendly(&line))
    }) {
        Ok(()) => {
            companion::set_mood(Mood::Happy);
            out("Fertig.".into())
        }
        Err(e) => {
            ABORTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            companion::set_mood(Mood::Sad);
            out(format!("Abbruch: {e}"))
        }
    }
    if drive {
        post(WM_SHOW_POPUP);
    }
}

/// Tasks that ended in an error or were aborted.
static ABORTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Seconds between the "Ja" and the PC going down, to think again.
const POWER_WAIT: u64 = 8;

/// "Fahre den PC herunter": asked, then counted down; "Stopp" or Esc keeps
/// the PC on.
fn power(p: crate::quick::Power, mode: Mode, out: &dyn Fn(String)) {
    use crate::quick::Power::*;
    let (what, doing) = match p {
        Shutdown => ("Den PC herunterfahren", "Der PC fährt herunter"),
        Restart => ("Den PC neu starten", "Der PC startet neu"),
        Sleep => ("Den PC in den Energiesparmodus schicken", "Der PC geht schlafen"),
        Hibernate => ("Den PC in den Ruhezustand schicken", "Der PC geht in den Ruhezustand"),
    };
    if mode == Mode::DryRun || mode == Mode::Guide {
        out(format!("(Probe) Würde: {what}."));
        return;
    }
    // Sleeping loses nothing and is not asked.
    let asks = matches!(p, Shutdown | Restart);
    if asks {
        let yes = confirm(&freefall_client_core::protocol::ConfirmRequest {
            confirm_id: "power".into(),
            cmd_id: None,
            summary: format!("{what}. Offene Programme werden geschlossen."),
            countdown_s: 0.0,
        });
        if !yes {
            out("» Der PC bleibt an.".into());
            return;
        }
    }
    let wait = if asks { POWER_WAIT } else { 3 };
    out(format!("⏻ {doing} in {wait} Sekunden. „Stopp“ oder Esc bricht ab."));
    if settings::speak_on() {
        crate::speak::say(&format!("{doing}. Sag Stopp, wenn nicht."));
    }
    let stops = freefall_client_core::runner::stops();
    let start = Instant::now();
    // Forget an Esc from before; from here a short tap counts too.
    // SAFETY: plain key state query.
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x1B) };
    while start.elapsed() < Duration::from_secs(wait) {
        // SAFETY: plain key state query.
        let esc = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x1B) } != 0;
        if esc || freefall_client_core::runner::stops() != stops {
            crate::speak::stop();
            out("» Abgebrochen. Der PC bleibt an.".into());
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if let Err(e) = crate::act::power(p) {
        out(format!("» Das ging nicht: {e}"));
    }
}

/// "Leere den Papierkorb": asked with the number of files, and only a click
/// on "Ja" counts, because nothing brings them back.
fn empty_bin(mode: Mode, out: &dyn Fn(String)) {
    let n = match crate::trash::bin_count() {
        Some(0) => {
            out("» Der Papierkorb ist schon leer.".into());
            return;
        }
        Some(1) => "1 Eintrag".to_string(),
        Some(n) => format!("{n} Einträge"),
        None => "alle Einträge".into(),
    };
    if mode == Mode::DryRun || mode == Mode::Guide {
        out(format!("(Probe) Würde den Papierkorb leeren: {n}."));
        return;
    }
    let yes = confirm(&freefall_client_core::protocol::ConfirmRequest {
        confirm_id: "empty-bin".into(),
        cmd_id: None,
        summary: format!("Den Papierkorb endgültig leeren: {n}"),
        countdown_s: 0.0,
    });
    out(if !yes {
        "» Papierkorb nicht geleert.".into()
    } else {
        match crate::trash::empty_bin() {
            Ok(()) => "» Der Papierkorb ist leer.".into(),
            Err(e) => format!("» Nicht geleert: {e}"),
        }
    });
}

/// A request Windive does itself, so no correction for the running task.
fn for_windive(text: &str) -> bool {
    task::close_name(text).is_some()
        || crate::quick::power(text).is_some()
        || task::empties_bin(text)
        || crate::trash::parse(&task::tidy(text)).is_some_and(|(name, _)| crate::trash::has_extension(&name))
}

/// "Schließe den Editor" while a task works: Windive closes it itself once
/// the task is through. As a correction the model tried X and Alt+F4 in
/// turn and ended in "command failed or denied" (19.12.2026).
fn close_afterwards(text: String, out: &dyn Fn(String)) {
    out(format!("⏳ Sobald der Auftrag fertig ist: {text}"));
    let ended = || {
        (
            freefall_client_core::runner::stops(),
            ABORTED.load(std::sync::atomic::Ordering::Relaxed),
        )
    };
    let before = ended();
    let main = state().main;
    std::thread::spawn(move || {
        while state().busy {
            std::thread::sleep(Duration::from_millis(200));
        }
        // "Stopp", Esc twice or a failed task ends this too.
        if ended() == before {
            post_box(main, WM_RUN_TEXT, text);
        }
    });
}

/// The commands of more.rs. False when it could not (no app of that
/// name running): the request goes to the model.
fn more(m: crate::more::More, target: Option<String>, out: &dyn Fn(String)) -> bool {
    use crate::act;
    use crate::more::More::*;
    let say = |t: &str| {
        if settings::speak_on() {
            crate::speak::say(t);
        }
        out(format!("» {t}"));
    };
    match m {
        SnapLeft | SnapRight => {
            if let Some(t) = &target {
                apps::focus(t);
                std::thread::sleep(Duration::from_millis(250));
            }
            act::combo(&[act::VK_LWIN, if m == SnapLeft { act::VK_LEFT } else { act::VK_RIGHT }]);
            out(if m == SnapLeft {
                "◧ Fenster links."
            } else {
                "◨ Fenster rechts."
            }
            .into());
        }
        SwitchTo(app) => {
            if !apps::focus(&app) {
                // Nothing the model could do either: it only works in the
                // windows that are there.
                say(&if apps::known(&app) {
                    format!("{app} ist nicht offen. Sag „öffne {app}“, dann starte ich es.")
                } else {
                    format!("Ich finde kein Fenster mit dem Namen „{app}“.")
                });
                return true;
            }
            state().target = Some(app.clone());
            out(format!("↪ {app} ist vorne."));
        }
        Convert(answer) => say(&answer),
        Week | Weekday { .. } | DaysUntil { .. } => {
            use windows::Win32::System::SystemInformation::GetLocalTime;
            // SAFETY: plain call.
            let t = unsafe { GetLocalTime() };
            let today = (i32::from(t.wYear), u32::from(t.wMonth), u32::from(t.wDay));
            match crate::more::date_answer(&m, today) {
                Some(a) => say(&a),
                None => return false,
            }
        }
        TimersList => {
            let now = epoch();
            let lines: Vec<String> = reminders_path()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .unwrap_or_default()
                .lines()
                .filter_map(|l| {
                    let (due, what) = l.split_once('\t')?;
                    let left = due.parse::<u64>().ok()?.saturating_sub(now);
                    // What is said when it rings, shortened to what it is.
                    let what = match what {
                        "Der Timer ist abgelaufen." => "Timer",
                        "Erinnerung!" => "Erinnerung",
                        w => w.strip_prefix("Erinnerung: ").unwrap_or(w),
                    };
                    Some(format!(
                        "{what} – in {}",
                        spoken_duration(Duration::from_secs(left.max(1)))
                    ))
                })
                .collect();
            if lines.is_empty() {
                say("Es laufen keine Timer oder Erinnerungen.");
            } else {
                for l in &lines {
                    out(format!("⏰ {l}"));
                }
                say(&match lines.len() {
                    1 => format!("Ein Timer: {}.", lines[0]),
                    n => format!("{n} Timer laufen, der nächste: {}.", lines[0]),
                });
            }
        }
        TimersClear => {
            if let Some(p) = reminders_path() {
                let _g = REMINDERS.lock().unwrap_or_else(|e| e.into_inner());
                let _ = std::fs::write(p, "");
            }
            say("Alle Timer und Erinnerungen gelöscht.");
        }
        ReadClipboard => match act::clipboard().filter(|t| !t.trim().is_empty()) {
            Some(text) => {
                let short: String = text.chars().take(400).collect();
                out(format!(
                    "» {short}{}",
                    if text.chars().count() > 400 { " …" } else { "" }
                ));
                crate::speak::say(&text);
            }
            None => say("Die Zwischenablage ist leer (oder enthält keinen Text)."),
        },
    }
    true
}

/// "Es ist 14:05 Uhr, Donnerstag, 17. Dezember 2026."
/// Carries out a quick command (quick.rs): no model, no screen. False when
/// it could not (no button of that name): the request goes to the model.
fn quick(q: crate::quick::Quick, mode: Mode, target: Option<String>, out: &dyn Fn(String)) -> bool {
    use crate::act;
    use crate::quick::Quick::*;
    let is_point = matches!(q, PointAt(_));
    let say = |t: &str| {
        if settings::speak_on() {
            crate::speak::say(t);
        }
        out(format!("» {t}"));
    };
    // Keys go to the app in front: when the task window took the front,
    // give it back to the app the user was in.
    let back_to_app = || {
        if let Some(t) = &target {
            apps::focus(t);
            std::thread::sleep(Duration::from_millis(250));
        }
    };
    match q {
        PlayPause => {
            act::key(act::VK_PLAY_PAUSE, 1);
            out("⏯ Wiedergabe umgeschaltet.".into());
        }
        NextTrack => {
            act::key(act::VK_NEXT_TRACK, 1);
            out("⏭ Nächster Titel.".into());
        }
        PrevTrack => {
            act::key(act::VK_PREV_TRACK, 1);
            out("⏮ Vorheriger Titel.".into());
        }
        Mute => {
            act::key(act::VK_MUTE, 1);
            out("🔇 Ton umgeschaltet.".into());
        }
        Volume(n) => {
            act::key(
                if n > 0 { act::VK_VOLUME_UP } else { act::VK_VOLUME_DOWN },
                n.unsigned_abs(),
            );
            out(format!(
                "🔊 {} ({}{} %).",
                if n > 0 { "Lauter" } else { "Leiser" },
                if n > 0 { "+" } else { "−" },
                n.abs() * 2
            ));
        }
        Desktop => {
            act::combo(&[act::VK_LWIN, b'D' as u16]);
            out("Desktop.".into());
        }
        Minimize | Maximize => {
            back_to_app();
            act::combo(&[act::VK_LWIN, if q == Minimize { act::VK_DOWN } else { act::VK_UP }]);
            out(format!(
                "{} {}.",
                target.as_deref().unwrap_or("Fenster"),
                if q == Minimize { "minimiert" } else { "maximiert" }
            ));
        }
        Remind { after, what } => {
            schedule(after, what.clone());
            say(&format!("Okay, in {}.", spoken_duration(after)));
        }
        Say(text) => say(&text),
        RemindAt {
            hour,
            minute,
            twelve,
            tomorrow,
            what,
        } => {
            use windows::Win32::System::SystemInformation::GetLocalTime;
            // SAFETY: plain call.
            let t = unsafe { GetLocalTime() };
            let now = u64::from(t.wHour) * 3600 + u64::from(t.wMinute) * 60 + u64::from(t.wSecond);
            let wait = crate::quick::wait_until(now, hour, minute, twelve, tomorrow);
            schedule(Duration::from_secs(wait), what);
            let at = now + wait;
            say(&format!(
                "Okay, {}um {}:{minute:02} Uhr.",
                if at >= 86_400 { "morgen " } else { "" },
                at % 86_400 / 3600
            ));
        }
        ReadSelection => {
            back_to_app();
            match act::selection() {
                Some(text) => {
                    let short: String = text.chars().take(400).collect();
                    out(format!(
                        "» {short}{}",
                        if text.chars().count() > 400 { " …" } else { "" }
                    ));
                    crate::speak::say(&text);
                }
                None => out("Nichts markiert: erst Text markieren, dann „lies das vor“.".into()),
            }
        }
        Again => {
            let last = LAST_TASK.lock().unwrap_or_else(|e| e.into_inner()).clone();
            match last {
                Some(t) => {
                    out(format!("Nochmal: „{t}“"));
                    run_task(&t, mode, target, out);
                }
                None => out("Es gab noch keinen Auftrag, den ich wiederholen kann.".into()),
            }
        }
        // run_task hands it to desk.rs before it comes here.
        DictateOn => return false,
        DictateOff => {
            if crate::desk::dictating() {
                crate::desk::end();
            } else {
                say("Es läuft kein Diktat.");
            }
        }
        Calc { said, result } => {
            let n = crate::quick::german_number(result);
            out(format!("» {said} = {n}"));
            if settings::speak_on() {
                crate::speak::say(&format!("Das ist {n}."));
            }
        }
        Weather(place) => match weather(place.as_deref()) {
            Some(w) => say(&w),
            None => out("Das Wetter ließ sich gerade nicht abrufen (keine Verbindung zu wttr.in?).".into()),
        },
        WeatherDay(place, day) => match forecast(place.as_deref(), day) {
            Some(w) => say(&w),
            None => out("Die Vorhersage ließ sich gerade nicht abrufen (keine Verbindung zu wttr.in?).".into()),
        },
        ListAdd { list, items } => {
            let mut have = read_list(&list);
            let mut added = Vec::new();
            for i in items {
                if !have.iter().any(|h| h.eq_ignore_ascii_case(&i)) {
                    have.push(i.clone());
                    added.push(i);
                }
            }
            write_list(&list, &have);
            if added.is_empty() {
                say(&format!("Steht schon auf der {list}."));
            } else {
                say(&format!("{} auf die {list} gesetzt.", added.join(" und ")));
            }
        }
        ListRead(list) => {
            let have = read_list(&list);
            if have.is_empty() {
                say(&format!("Die {list} ist leer."));
            } else {
                say(&format!("Auf der {list}: {}.", have.join(", ")));
            }
        }
        ListClear(list) => {
            // Kept once as …-alt.txt: "lösche" by mistake is not the end.
            if let Some(p) = list_path(&list) {
                let _ = std::fs::rename(&p, p.with_file_name(format!("{list}-alt.txt")));
            }
            say(&format!("Die {list} ist jetzt leer."));
        }
        Screenshot => {
            act::combo(&[act::VK_LWIN, act::VK_SNAPSHOT]);
            out("📷 Screenshot gespeichert (Bilder → Screenshots).".into());
        }
        Lock => {
            out("Bildschirm gesperrt.".into());
            act::lock();
        }
        Power(p) => power(p, mode, out),
        VolumeSet(n) => {
            if act::set_volume(n) {
                out(format!("🔊 Lautstärke {n} %."));
            } else {
                out("Die Lautstärke ließ sich nicht setzen.".into());
            }
        }
        Press(name) | PointAt(name) => {
            if mode == Mode::DryRun {
                out(format!(
                    "(Probe) Würde „{name}“ {}.",
                    if is_point { "zeigen" } else { "klicken" }
                ));
                return true;
            }
            let point = is_point || mode == Mode::Guide;
            let started = std::time::Instant::now();
            let typed_here = popup_in_front();
            let found = crate::press::press(&name, point, &ask_click);
            if typed_here {
                // Typed in the task window: the next line goes there too, not
                // into the app that took the focus with the click (the
                // calculator got "Klick auf Mal" and its Enter, 18.12.2026).
                std::thread::sleep(Duration::from_millis(150));
                post_command(ID_SHOW);
            }
            match found {
                crate::press::Found::Done(c) => {
                    let ms = started.elapsed().as_millis();
                    out(if point {
                        format!("👉 {} (eingerahmt, {ms} ms).", show_name(&c.name))
                    } else {
                        format!("✓ {} geklickt ({ms} ms, ohne KI).", show_name(&c.name))
                    });
                }
                crate::press::Found::Risky(c) => out(format!("Nicht geklickt: „{}“ (abgelehnt).", c.name)),
                // Not a button there: the model looks at the screen.
                crate::press::Found::NotFound => return false,
            }
        }
        ShowNumbers => {
            let n = crate::press::number();
            if n == 0 {
                out("Im Fenster vorne habe ich nichts zum Anklicken gefunden.".into());
            } else {
                out(format!(
                    "{n} Nummern gezeigt. Sag „Klick 3“ (oder die Nummer, die du willst)."
                ));
            }
        }
        HideNumbers => {
            crate::press::clear_numbers();
            out("Nummern ausgeblendet.".into());
        }
        PressNumber(n) => {
            if mode == Mode::DryRun {
                out(format!("(Probe) Würde Nummer {n} klicken."));
                return true;
            }
            let typed_here = popup_in_front();
            let found = crate::press::press_number(n, &ask_click);
            if typed_here {
                std::thread::sleep(Duration::from_millis(150));
                post_command(ID_SHOW);
            }
            match found {
                crate::press::Found::Done(c) => out(format!("✓ {n}: {} geklickt.", show_name(&c.name))),
                crate::press::Found::Risky(c) => out(format!("Nicht geklickt: „{}“ (abgelehnt).", c.name)),
                crate::press::Found::NotFound => out(format!("Nummer {n} gibt es nicht. Erst „Nummern zeigen“.")),
            }
        }
    }
    true
}

fn popup_in_front() -> bool {
    // SAFETY: plain window query.
    unsafe { GetForegroundWindow() == hwnd(state().popup) }
}

fn post_command(id: usize) {
    // SAFETY: plain post to the main window.
    unsafe {
        let _ = PostMessageW(Some(hwnd(state().main)), WM_COMMAND, WPARAM(id), LPARAM(0));
    }
}

/// A risky button pressed without the model: the same yes as the model's
/// gate asks.
fn ask_click(name: &str) -> bool {
    confirm(&freefall_client_core::protocol::ConfirmRequest {
        confirm_id: "local".into(),
        cmd_id: None,
        summary: format!("click \"{name}\""),
        countdown_s: 0.0,
    })
}

fn show_name(name: &str) -> String {
    if name.is_empty() {
        "Unbenanntes Element".into()
    } else {
        format!("„{name}“")
    }
}

fn list_path(list: &str) -> Option<std::path::PathBuf> {
    Some(settings::dir()?.join("listen").join(format!("{list}.txt")))
}

fn read_list(list: &str) -> Vec<String> {
    list_path(list)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|s| {
            s.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn write_list(list: &str, items: &[String]) {
    if let Some(p) = list_path(list) {
        let _ = std::fs::create_dir_all(p.parent().unwrap_or(&p));
        let _ = std::fs::write(p, items.join("\r\n") + "\r\n");
    }
}

fn url_part(place: Option<&str>) -> String {
    place
        .unwrap_or("")
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// The forecast for `day` days ahead (1 morgen, 2 übermorgen) from wttr.in's
/// JSON: "Bremen morgen: Örtlich Regen, 6 bis 9 Grad, Regen bis 48 Prozent".
fn forecast(place: Option<&str>, day: u8) -> Option<String> {
    let mut cmd = Command::new("curl.exe");
    cmd.args(["-s", "-f", "-m", "10", "-G"])
        .args(["--data-urlencode", "format=j1"])
        .args(["--data-urlencode", "lang=de"])
        .arg(format!("https://wttr.in/{}", url_part(place)));
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let o = cmd.output().ok()?;
    if !o.status.success() {
        return None;
    }
    forecast_text(&String::from_utf8_lossy(&o.stdout), day)
}

fn forecast_text(json: &str, day: u8) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let w = v.get("weather")?.get(usize::from(day))?;
    let area = v
        .pointer("/nearest_area/0/areaName/0/value")
        .and_then(|a| a.as_str())
        .unwrap_or("");
    let hourly = w.get("hourly")?.as_array()?;
    // Midday, else the middle of the day's entries.
    let noon = hourly
        .iter()
        .find(|h| h.get("time").and_then(|t| t.as_str()) == Some("1200"))
        .or_else(|| hourly.get(hourly.len() / 2))?;
    let sky = noon
        .pointer("/lang_de/0/value")
        .or_else(|| noon.pointer("/weatherDesc/0/value"))
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .trim();
    let num = |k: &str| w.get(k).and_then(|x| x.as_str()).map(str::to_string);
    let (low, high) = (num("mintempC")?, num("maxtempC")?);
    let rain = hourly
        .iter()
        .filter_map(|h| h.get("chanceofrain")?.as_str()?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    let when = if day == 2 { "übermorgen" } else { "morgen" };
    let mut out = if area.is_empty() {
        format!("{when}: ")
    } else {
        format!("{area} {when}: ")
    };
    if !sky.is_empty() {
        out.push_str(&format!("{sky}, "));
    }
    out.push_str(&format!("{low} bis {high} Grad"));
    if rain >= 20 {
        out.push_str(&format!(", Regen bis {rain} Prozent"));
    }
    Some(out)
}

/// The weather from wttr.in (no key; the place, or without one the
/// location of the internet connection, goes there).
fn weather(place: Option<&str>) -> Option<String> {
    let enc = url_part(place);
    let mut cmd = Command::new("curl.exe");
    cmd.args(["-s", "-f", "-m", "10", "-G"])
        // ASCII only: curl.exe gets its arguments in the ANSI code page, and
        // "gefühlt" came back as "gef\u{fffd}hlt" (18.12.2026).
        .args(["--data-urlencode", "format=%l: %C, %t, FEELS %f, Wind %w, Regen %p"])
        .args(["--data-urlencode", "lang=de"])
        .arg(format!("https://wttr.in/{enc}"));
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let o = cmd.output().ok()?;
    let w = String::from_utf8_lossy(&o.stdout).trim().to_string();
    (o.status.success() && !w.is_empty() && !w.contains('<')).then(|| tidy_weather(&w))
}

/// "Bremen: Örtlich Regen, +6°C, FEELS +3°C, Wind ↖17km/h, Regen 0.0mm"
/// as it is read aloud: no arrows, no dry rain, German decimals.
fn tidy_weather(w: &str) -> String {
    w.split(", ")
        .filter(|part| part.trim() != "Regen 0.0mm")
        .collect::<Vec<_>>()
        .join(", ")
        .replace("FEELS", "gefühlt")
        .replace(['←', '↑', '→', '↓', '↖', '↗', '↘', '↙'], "")
        .replace('+', "")
        .replace("°C", " Grad")
        .replace("km/h", " km/h")
        .replace("mm", " mm")
        .replace('.', ",")
}

fn spoken_duration(d: Duration) -> String {
    let s = d.as_secs();
    match (s / 3600, (s % 3600) / 60, s % 60) {
        (0, 0, 1) => "einer Sekunde".into(),
        (0, 0, sec) => format!("{sec} Sekunden"),
        (0, 1, sec) if sec > 0 => format!("einer Minute und {sec} Sekunden"),
        (1, m, _) if m > 0 && m != 30 => format!("einer Stunde und {m} Minuten"),
        (0, 1, 0) => "einer Minute".into(),
        (0, m, 0) => format!("{m} Minuten"),
        (0, m, sec) => format!("{m} Minuten und {sec} Sekunden"),
        (1, 0, _) => "einer Stunde".into(),
        (1, 30, _) => "anderthalb Stunden".into(),
        (h, 0, _) => format!("{h} Stunden"),
        (h, m, _) => format!("{h} Stunden und {m} Minuten"),
    }
}

fn epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn reminders_path() -> Option<std::path::PathBuf> {
    Some(settings::dir()?.join("erinnerungen.txt"))
}

static REMINDERS: Mutex<()> = Mutex::new(());

/// After `after`, the main window shows and says `what`. Written to
/// erinnerungen.txt as "due<TAB>text", so a restart (or a reboot) keeps it.
fn schedule(after: Duration, what: String) {
    let line = format!("{}\t{}", epoch() + after.as_secs(), what.replace(['\r', '\n'], " "));
    if let Some(p) = reminders_path() {
        let _g = REMINDERS.lock().unwrap_or_else(|e| e.into_inner());
        let mut s = std::fs::read_to_string(&p).unwrap_or_default();
        s.push_str(&line);
        s.push('\n');
        let _ = std::fs::write(&p, s);
    }
    wait_for(line);
}

fn wait_for(line: String) {
    let main = state().main;
    std::thread::spawn(move || {
        let Some((due, what)) = line.split_once('\t') else {
            return;
        };
        let due: u64 = due.parse().unwrap_or(0);
        let late = epoch() > due + 120;
        std::thread::sleep(Duration::from_secs(due.saturating_sub(epoch())));
        if let Some(p) = reminders_path() {
            let _g = REMINDERS.lock().unwrap_or_else(|e| e.into_inner());
            let s = std::fs::read_to_string(&p).unwrap_or_default();
            // "Alle Timer löschen" took it out meanwhile: stay quiet.
            if !s.lines().any(|l| l == line) {
                return;
            }
            let rest: String = s.lines().filter(|l| *l != line).map(|l| format!("{l}\n")).collect();
            let _ = std::fs::write(&p, rest);
        }
        post_box(
            main,
            WM_REMIND,
            if late {
                format!("{what} (verpasst, Windive war aus)")
            } else {
                what.to_string()
            },
        );
    });
}

/// At start: the reminders from last time wait again.
fn restore_reminders() {
    let Some(p) = reminders_path() else { return };
    for l in std::fs::read_to_string(p)
        .unwrap_or_default()
        .lines()
        .filter(|l| l.contains('\t'))
    {
        wait_for(l.to_string());
    }
}

/// At start: asks GitHub for the latest release (curl ships with Windows).
/// Only the release's version is read; nothing about the user is sent
/// beyond the request itself.
fn check_update(main: HWND) {
    if !settings::updates_on() {
        return;
    }
    let main = main.0 as isize;
    std::thread::spawn(move || {
        let mut cmd = Command::new("curl.exe");
        cmd.args(["-s", "-m", "10", "-H", "Accept: application/vnd.github+json"])
            .arg("https://api.github.com/repos/keinemhier1-sys/windive/releases/latest");
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let Ok(o) = cmd.output() else { return };
        let Some(tag) = task::tag_name(&String::from_utf8_lossy(&o.stdout)) else {
            return;
        };
        if task::newer(&tag, env!("CARGO_PKG_VERSION")) {
            *UPDATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(tag.clone());
            post_box(
                main,
                WM_LINE,
                format!(
                    "⬆ Windive {tag} ist da. Installieren: Rechtsklick aufs Symbol → „Update auf {tag} installieren …“"
                ),
            );
        }
    });
}

/// Downloads the new setup and starts it; Windive quits so the setup can
/// replace it. The setup asks before it changes anything.
fn install_update(main: HWND) {
    let Some(tag) = UPDATE.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return;
    };
    append(&format!("Lade Windive {tag} …"));
    let main = main.0 as isize;
    std::thread::spawn(move || {
        let path = std::env::temp_dir().join("Windive-Setup.exe");
        let mut cmd = Command::new("curl.exe");
        cmd.args(["-s", "-L", "-f", "-m", "300", "-o"])
            .arg(&path)
            .arg(format!("{RELEASES}/download/{tag}/Windive-Setup.exe"));
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let ok = cmd.status().is_ok_and(|s| s.success()) && path.metadata().is_ok_and(|m| m.len() > 1_000_000);
        if !ok {
            post_box(
                main,
                WM_LINE,
                format!("Download ging nicht. Von Hand: {RELEASES}/latest"),
            );
            return;
        }
        // Through Explorer: started from here it would inherit Windive's
        // package redirection (see the note on explorer.exe in the docs).
        let _ = Command::new("explorer.exe").arg(&path).spawn();
        std::thread::sleep(Duration::from_secs(2));
        // SAFETY: plain post to the main window.
        unsafe {
            let _ = PostMessageW(Some(hwnd(main)), WM_COMMAND, WPARAM(ID_QUIT), LPARAM(0));
        }
    });
}

fn clock() -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: plain call, no arguments.
    let t = unsafe { GetLocalTime() };
    const DAYS: [&str; 7] = [
        "Sonntag",
        "Montag",
        "Dienstag",
        "Mittwoch",
        "Donnerstag",
        "Freitag",
        "Samstag",
    ];
    const MONTHS: [&str; 12] = [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ];
    format!(
        "Es ist {}:{:02} Uhr, {}, {}. {} {}.",
        t.wHour,
        t.wMinute,
        DAYS[usize::from(t.wDayOfWeek) % 7],
        t.wDay,
        MONTHS[usize::from(t.wMonth.clamp(1, 12)) - 1],
        t.wYear
    )
}

fn open_url(url: &str, mode: Mode, target: Option<&str>, out: &dyn Fn(String)) {
    let browser = target.filter(|t| task::is_browser(t));
    if mode == Mode::DryRun || mode == Mode::Guide {
        out(format!("(Probe) Würde {url} im Browser öffnen."));
        return;
    }
    // The tab in front when it is empty or on Windive's last site; else a
    // new tab, as the browser does it.
    let site = state().site.clone();
    let reused = browser.is_some_and(|b| crate::nav::in_current_tab(b, url, site.as_deref()));
    match if reused { Ok(()) } else { apps::open_url(url, browser) } {
        Ok(()) => {
            // A search page keeps the site it searched on.
            if let Some(h) = task::host(url).filter(|h| !h.ends_with("google.com")) {
                state().site = Some(h);
            }
            out(format!("{url} ist offen."))
        }
        Err(e) => out(e),
    }
}

/// A message to the main window from a worker thread.
fn post(msg: u32) {
    let main = state().main;
    // SAFETY: plain post to the main window.
    unsafe {
        let _ = PostMessageW(Some(hwnd(main)), msg, WPARAM(0), LPARAM(0));
    }
}

/// The brain asks before sending, deleting, paying, typing where it cannot
/// see the focused field and the like. A Yes/No box on top of everything;
/// the worker thread waits for it, as the brain waits for the reply.
fn confirm(r: &freefall_client_core::protocol::ConfirmRequest) -> bool {
    let mut what = task::confirm_text(&r.summary);
    if task::presses_delete(&r.summary)
        && let Some(names) = win::ax::selected()
    {
        what = format!("{what}\n{}", task::delete_text(&names));
    }
    // Windive's own question (desk.rs) says it itself in the first line. A
    // mail about an order costs nothing.
    let own = r.confirm_id == OWN_QUESTION;
    let (question, click) = if own {
        what = r.summary.clone();
        (what.lines().next().unwrap_or("").to_string(), None)
    } else {
        (task::spoken_question(&what), task::needs_click(&what))
    };
    let hint = match click {
        Some(why) => format!("\n({why} Bitte hier anklicken, ein gesprochenes „Ja“ reicht nicht.)"),
        None => "\n(Du kannst auch „Ja“ oder „Nein“ sagen.)".into(),
    };
    let text = wide(&if own {
        format!("{what}\n{hint}")
    } else {
        format!("Windive möchte jetzt:\n\n{what}\n\n{question}{hint}")
    });
    let popup = state().popup;
    post_box(
        state().main,
        WM_LINE,
        "❓ Rückfrage offen – Ja oder Nein im Fenster über diesem.".into(),
    );
    // A message box opens in the middle of the screen; on a 49-inch screen
    // that is a metre from Chrome and Windive, and a task waited unseen for
    // "In den Einkaufswagen" (16.12.2026). A CBT hook on this thread moves
    // the box above Windive's window as it appears.
    CONFIRM_NEAR.with(|c| c.set(popup));
    // SAFETY: a thread-local hook, removed right after the box closes;
    // NUL-terminated strings for the call.
    let asked = std::time::Instant::now();
    let before = companion::mood();
    companion::set_mood(Mood::Asking);
    CONFIRM_BOX.store(0, std::sync::atomic::Ordering::Relaxed);
    let open = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let keeper = keep_confirm_on_top(open.clone());
    // In Live too: voice.rs takes the microphone and the voice from the
    // agent while the question is open. The answer counted only as a click
    // there, and a spoken "Ja" went to the agent instead (19.12.2026).
    *QUESTION.lock().unwrap_or_else(|e| e.into_inner()) = Some(Question {
        asked,
        sends: own && question.ends_with(" senden?"),
        click,
    });
    if settings::speak_on() {
        crate::speak::say(&match click {
            Some(why) => format!("{question} {why} Bitte klick im Fenster."),
            None => question.clone(),
        });
    }
    let answer = unsafe {
        let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONQUESTION);
        let hook = SetWindowsHookExW(
            WH_CBT,
            Some(place_confirm),
            None,
            windows::Win32::System::Threading::GetCurrentThreadId(),
        );
        let a = MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            w!("Windive fragt nach"),
            MB_YESNO | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND | MB_DEFBUTTON2,
        );
        if let Ok(h) = hook {
            let _ = UnhookWindowsHookEx(h);
        }
        a
    };
    open.store(false, std::sync::atomic::Ordering::Relaxed);
    if QUESTION.lock().unwrap_or_else(|e| e.into_inner()).take().is_some() {
        crate::speak::stop();
    }
    let _ = keeper.join();
    companion::set_mood(if before == Mood::Asking { Mood::Thinking } else { before });
    // A yes after minutes acts on a screen the model saw minutes ago, and
    // the brain has long given up on the connection ("Erlaubt", then "no
    // frame" and a dropped connection, 16.12.2026).
    if answer == IDYES && asked.elapsed() > CONFIRM_STALE {
        post_box(
            state().main,
            WM_LINE,
            "Die Rückfrage war zu alt, nichts getan. Bitte den Auftrag noch einmal geben.".into(),
        );
        return false;
    }
    answer == IDYES
}

/// `ConfirmRequest::confirm_id` of questions Windive asks by itself.
const OWN_QUESTION: &str = "windive-desk";

/// Ask the user; the first line is spoken.
pub fn ask_own(q: &str) -> bool {
    confirm(&freefall_client_core::protocol::ConfirmRequest {
        confirm_id: OWN_QUESTION.into(),
        cmd_id: None,
        summary: q.into(),
        countdown_s: 0.0,
    })
}

/// A line in the task window, from any thread.
pub fn line(s: String) {
    post_box(state().main, WM_LINE, s);
}

pub fn dictation_began() {
    // SAFETY: plain system sound.
    unsafe {
        let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_OK);
    }
    if !settings::wake_on() {
        line("Das Startwort ist aus: zum Diktieren Strg+Leertaste halten und sprechen.".into());
    }
}

pub fn dictation_ended() {
    companion::set_mood(Mood::Idle);
}

/// Speech is recognized on this PC (then twice costs nothing).
pub fn hears_here() -> bool {
    settings::local_stt_on() && crate::localstt::ready()
}

/// A text from the model (think.rs), on this PC when that is chosen.
pub fn think(task: &str) -> Result<String, String> {
    let local = (settings::ai() == settings::Ai::Local)
        .then(|| task::local_provider(&ollama_models()))
        .flatten();
    let model = local.as_deref().map(|m| m.split_once(':').map_or(m, |(_, m)| m));
    crate::think::ask(&keys(), model, task)
}

/// Bring the app `name` to the front.
pub fn bring(name: &str) {
    apps::focus(name);
}

pub fn open_app(name: &str) -> Result<(), String> {
    apps::open(name, Duration::from_secs(20)).map(|_| ())
}

/// The open confirmation, for an answer by voice.
#[derive(Clone, Copy, PartialEq)]
struct Question {
    asked: Instant,
    /// "An Anna senden?": "Ja, senden" and "abschicken" are a yes too.
    sends: bool,
    /// Why only a click on "Ja" counts.
    click: Option<&'static str>,
}

static QUESTION: std::sync::Mutex<Option<Question>> = std::sync::Mutex::new(None);

fn question() -> Option<Question> {
    *QUESTION.lock().unwrap_or_else(|e| e.into_inner())
}

/// Words said or typed while `q` is open. True when they were its answer.
fn answer_question(q: Question, text: &str, out: &dyn Fn(String)) -> bool {
    let sends = q.sends && crate::dictate::message_order(text) == Some(crate::dictate::Op::Send);
    let Some(yes) = task::spoken_answer(text).or(sends.then_some(true)) else {
        return false;
    };
    if yes && let Some(why) = q.click {
        out(format!("{why} Bitte „Ja“ im Fenster anklicken."));
        if settings::speak_on() {
            crate::speak::say("Bitte klick dafür im Fenster auf Ja.");
        }
        return true;
    }
    // Held while the button is pressed: the answer never reaches the next
    // question's box.
    let open = QUESTION.lock().unwrap_or_else(|e| e.into_inner());
    let raw = CONFIRM_BOX.load(std::sync::atomic::Ordering::Relaxed);
    if *open != Some(q) || raw == 0 {
        out("Die Rückfrage war schon beantwortet.".into());
        return true;
    }
    let id = if yes { IDYES } else { IDNO };
    // SAFETY: a plain post to the box of this process; a closed one refuses.
    unsafe {
        let _ = PostMessageW(Some(hwnd(raw)), WM_COMMAND, WPARAM(id.0 as usize), LPARAM(0));
    }
    drop(open);
    out(if yes { "✓ Ja" } else { "✗ Nein" }.into());
    true
}

/// The open confirmation box (raw HWND), 0 for none.
static CONFIRM_BOX: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Keep the box above every window while it is open. MB_TOPMOST is not enough:
/// when Windows refuses to bring the box forward (another app just came to the
/// front, as Live opening a mail window does) it lost the flag and lay behind a
/// maximized Chrome, so the question ran out unseen (19.12.2026).
fn keep_confirm_on_top(open: std::sync::Arc<std::sync::atomic::AtomicBool>) -> std::thread::JoinHandle<()> {
    use std::sync::atomic::Ordering::Relaxed;
    std::thread::spawn(move || {
        while open.load(Relaxed) {
            let raw = CONFIRM_BOX.load(Relaxed);
            // SAFETY: plain window calls; a box closed meanwhile is refused.
            // ASYNC: never waits for the thread that shows the box.
            unsafe {
                if raw != 0 && GetWindowLongW(hwnd(raw), GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 {
                    // Asking for "topmost" alone answers yes and changes
                    // nothing: Windows still counts the box as topmost.
                    for layer in [HWND_NOTOPMOST, HWND_TOPMOST] {
                        let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
                        let _ = SetWindowPos(hwnd(raw), Some(layer), 0, 0, 0, 0, keep);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    })
}

/// A confirmation answered later than this is treated as "no".
const CONFIRM_STALE: Duration = Duration::from_secs(90);

thread_local! {
    /// The window the next confirmation box is placed above (raw HWND).
    static CONFIRM_NEAR: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

unsafe extern "system" fn place_confirm(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HCBT_ACTIVATE as i32 {
        let near = CONFIRM_NEAR.with(|c| c.replace(0));
        if near != 0 {
            let (bx, ar) = (HWND(wp.0 as *mut _), &mut RECT::default());
            let mut box_rect = RECT::default();
            CONFIRM_BOX.store(bx.0 as isize, std::sync::atomic::Ordering::Relaxed);
            // SAFETY: both windows are live; plain geometry calls.
            unsafe {
                let _ = GetWindowRect(hwnd(near), ar);
                let _ = GetWindowRect(bx, &mut box_rect);
                let (w, h) = (box_rect.right - box_rect.left, box_rect.bottom - box_rect.top);
                // Above the popup, right-aligned with it; below it when the
                // popup is hidden at the top edge.
                let x = (ar.right - w).max(ar.left);
                let y = if ar.top - h - 8 > 0 {
                    ar.top - h - 8
                } else {
                    ar.bottom + 8
                };
                let _ = SetWindowPos(bx, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
    }
    // SAFETY: passing the event on.
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

/// Shortcut down: record while it is held. A tap ends up as typing.
fn start_talk(main: HWND, key: u16) {
    if settings::ai() == settings::Ai::Live && !crate::desk::dictating() {
        toggle_live(main);
        return;
    }
    if busy_in_drive() || !can_hear() {
        return;
    }
    match audio::Recorder::start() {
        Ok(rec) => {
            TALK.with(|t| *t.borrow_mut() = Some((rec, std::time::Instant::now(), key)));
            // SAFETY: a timer on this thread's window.
            unsafe {
                let _ = SetTimer(Some(main), TIMER_TALK, 50, None);
            }
        }
        Err(e) => append(&e),
    }
}

/// While recording: collect audio; once the talk key is up, decide tap or
/// talk.
fn poll_talk(main: HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_RCONTROL};
    let Some(key) = TALK.with(|t| t.borrow().as_ref().map(|(_, _, k)| *k)) else {
        return;
    };
    let right_ctrl = key == VK_RCONTROL.0;
    if right_ctrl && PTT_OTHER.load(std::sync::atomic::Ordering::Relaxed) {
        // Ctrl+something with the right hand: not meant for Windive.
        // SAFETY: stopping this thread's own timer.
        unsafe {
            let _ = KillTimer(Some(main), TIMER_TALK);
        }
        TALK.with(|t| t.borrow_mut().take());
        companion::set_mood(Mood::Idle);
        refresh_label();
        return;
    }
    // SAFETY: GetAsyncKeyState only reads key state.
    let held = unsafe { GetAsyncKeyState(key as i32) } < 0;
    // (held long enough, sound arrived yet)
    let status = TALK.with(|t| {
        let mut t = t.borrow_mut();
        let (rec, since, _) = t.as_mut()?;
        rec.poll();
        (since.elapsed() >= TALK_MIN && held).then_some(rec.sound_at.is_some())
    });
    if status.is_some() {
        companion::set_mood(Mood::Listening);
        crate::speak::stop();
    }
    if status.is_some() && right_ctrl && !popup_visible() {
        // Right Ctrl shows the window only once it is clearly talk, not a
        // tap or the start of a shortcut.
        show_popup();
    }
    match status {
        Some(true) => {
            set_label_text("🎤 Ich höre zu … jetzt sprechen (halten, loslassen zum Senden)");
            return;
        }
        Some(false) => {
            set_label_text("⏳ Mikrofon startet … gleich sprechen (weiter halten)");
            return;
        }
        None => {}
    }
    if held {
        return;
    }
    // SAFETY: stopping this thread's own timer.
    unsafe {
        let _ = KillTimer(Some(main), TIMER_TALK);
    }
    let Some((rec, since, _)) = TALK.with(|t| t.borrow_mut().take()) else {
        return;
    };
    let spoken = since.elapsed();
    let mut rec = rec;
    rec.poll();
    let sound_at = rec.sound_at;
    let pcm = rec.finish();
    if spoken < TALK_MIN {
        companion::set_mood(Mood::Idle);
        refresh_label(); // a tap: type instead (Ctrl+Space), or nothing (right Ctrl)
        return;
    }
    // Length and loudness, so a muted or wrong microphone shows as 0 %.
    append(&format!(
        "🎤 {:.1} s aufgenommen, Pegel {} %, {}",
        audio::seconds(pcm.len()),
        audio::peak_percent(&pcm),
        match sound_at {
            Some(b) => format!("Ton ab {:.1} s", audio::seconds(b)),
            None => "kein Ton vom Mikrofon".into(),
        }
    ));
    // Near silence (a held key with nothing said) costs a transcription
    // call and comes back as "nothing understood" anyway.
    if audio::peak_percent(&pcm) < 2 {
        append("Zu leise, nichts gesendet. Halten, auf „Ich höre zu“ warten, dann sprechen.");
        companion::set_mood(Mood::Idle);
        refresh_label();
        return;
    }
    submit_voice(pcm, false);
}

/// While a task runs, the task window lets clicks through and is a little
/// see-through: it stays on top to show progress, but the client refuses a
/// click whose point is covered by another window (WindowFromPoint), and
/// the model, seeing only the target app, cannot know Windive is there.
/// Layered + transparent windows are skipped by hit-testing.
fn click_through(on: bool) {
    let popup = hwnd(state().popup);
    // SAFETY: a timer on our own live window.
    unsafe {
        if on {
            SetTimer(Some(popup), HOVER_TIMER, 40, None);
        } else {
            let _ = KillTimer(Some(popup), HOVER_TIMER);
        }
    }
    pass_clicks(on);
}

const HOVER_TIMER: usize = 77;

/// While a task runs: with the user's mouse on the window it takes clicks.
/// Before, the red Stop button and the input line were air, a click on them
/// hit the app behind, and what was typed next went into an Excel cell
/// (19.12.2026). In Drive mode the pointer is the model's, so the window
/// stays air there (Esc twice and "Stopp" still work).
fn hover_check(popup: HWND) {
    let (busy, drive) = {
        let s = state();
        (s.busy, s.mode == Mode::Drive)
    };
    if !busy || drive {
        return;
    }
    let mut p = POINT::default();
    let mut r = windows::Win32::Foundation::RECT::default();
    // SAFETY: plain queries with valid out pointers.
    let (inside, air) = unsafe {
        let ok = GetCursorPos(&mut p).is_ok() && GetWindowRect(popup, &mut r).is_ok();
        (
            ok && p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom,
            GetWindowLongPtrW(popup, GWL_EXSTYLE) & WS_EX_TRANSPARENT.0 as isize != 0,
        )
    };
    if inside == air {
        pass_clicks(!inside);
    }
}

fn pass_clicks(on: bool) {
    let popup = hwnd(state().popup);
    // SAFETY: style bits on our own live window.
    unsafe {
        let ex = GetWindowLongPtrW(popup, GWL_EXSTYLE);
        let bits = (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as isize;
        if on {
            SetWindowLongPtrW(popup, GWL_EXSTYLE, ex | bits);
            let _ = SetLayeredWindowAttributes(popup, COLORREF(0), 215, LWA_ALPHA);
        } else {
            SetWindowLongPtrW(popup, GWL_EXSTYLE, ex & !bits);
        }
    }
}

fn set_label_text(text: &str) {
    crate::panel::set_note(Some(text));
    repaint();
}

/// A recording: transcribe it with Freefall's speech code, then run the
/// words as if they were typed (so "öffne Chrome und …" works spoken too).
/// `heard_freely`: it came in conversation mode, without the wake word or a
/// key: noise is then dropped without a word, and "danke" ends the mode.
/// The models Ollama on this PC has pulled (none when it is not running).
fn ollama_models() -> Vec<String> {
    let mut cmd = Command::new("curl.exe");
    cmd.args(["-s", "-m", "2", "http://127.0.0.1:11434/api/tags"]);
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.output()
        .map(|o| task::ollama_names(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

/// Speech to text: on this PC when that is switched on and set up, else
/// through the cloud service a key reaches.
///
/// `answer`: a yes or no is expected.
pub fn hear(pcm: &[u8], answer: bool) -> Result<String, String> {
    let py = python().ok_or("Freefall-Gehirn nicht gefunden")?;
    if settings::local_stt_on() && crate::localstt::ready() {
        return crate::localstt::transcribe(&py, brain_src().as_deref(), pcm, answer);
    }
    let keys = keys();
    match audio::stt_spec(|n| keys.iter().any(|(m, _)| *m == n)) {
        Some(spec) => audio::transcribe(&py, brain_src().as_deref(), spec, TALK_LANGUAGE, &keys, pcm),
        None => Err(
            "Für Sprache fehlt ein DeepSeek- oder OpenAI-Schlüssel, oder die Spracherkennung auf diesem PC (Menü)."
                .into(),
        ),
    }
}

/// Whether spoken words can be understood at all.
fn can_hear() -> bool {
    (settings::local_stt_on() && crate::localstt::ready())
        || audio::stt_spec(|n| keys().iter().any(|(m, _)| *m == n)).is_some()
}

/// Menu: speech recognition on this PC on or off; the first time it
/// installs the packages and downloads the model.
fn toggle_local_stt(main: HWND) {
    if settings::local_stt_on() {
        settings::set_local_stt(false);
        crate::localstt::stop();
        append("Spracherkennung wieder über die Cloud.");
        return;
    }
    let Some(py) = python() else {
        append("Freefall-Gehirn nicht gefunden.");
        return;
    };
    let src = brain_src();
    if crate::localstt::ready() {
        settings::set_local_stt(true);
        crate::localstt::warm(py, src);
        append("🎙 Spracherkennung auf diesem PC: an. Deine Stimme verlässt den PC nicht mehr.");
        return;
    }
    append(&format!(
        "Richte die Spracherkennung auf diesem PC ein: einmalig etwa {} MB, geprüft per Prüfsumme …",
        crate::localstt::SIZE_MB
    ));
    let raw = main.0 as isize;
    std::thread::spawn(move || {
        let r = crate::localstt::install(&py, src.as_deref(), |p| {
            post_box(raw, WM_LINE, format!("… {p} %"));
        });
        let text = match r {
            Ok(()) => {
                settings::set_local_stt(true);
                crate::localstt::warm(py, src);
                "🎙 Spracherkennung auf diesem PC: eingerichtet und an. Deine Stimme verlässt den PC nicht mehr."
                    .to_string()
            }
            Err(e) => e,
        };
        post_box(raw, WM_LINE, text);
    });
}

/// Menu: the exact recognition on the graphics card on or off.
fn toggle_exact_stt(main: HWND) {
    let Some(py) = python() else {
        append("Freefall-Gehirn nicht gefunden.");
        return;
    };
    let src = brain_src();
    if settings::exact_stt_on() {
        settings::set_exact_stt(false);
        crate::localstt::stop();
        crate::localstt::warm(py, src);
        append("Spracherkennung wieder ohne Grafikkarte.");
        return;
    }
    append(&format!(
        "Richte die genauere Spracherkennung ein: einmalig etwa {} MB, geprüft per Prüfsumme …",
        crate::localstt::EXACT_MB
    ));
    let raw = main.0 as isize;
    std::thread::spawn(move || {
        let r = crate::localstt::install_exact(&py, src.as_deref(), |p| {
            post_box(raw, WM_LINE, format!("… {p} %"));
        });
        let text = match r {
            Ok(()) => {
                settings::set_exact_stt(true);
                crate::localstt::stop();
                crate::localstt::warm(py, src);
                "🎙 Genauere Spracherkennung: an. Sie läuft auf deiner Grafikkarte, deine Stimme bleibt auf dem PC."
                    .to_string()
            }
            Err(e) => e,
        };
        post_box(raw, WM_LINE, text);
    });
}

fn ai_name(a: settings::Ai) -> &'static str {
    match a {
        settings::Ai::Fast => "Schnell – Claude Haiku (Standard, günstig)",
        settings::Ai::Thorough => "Gründlich – Claude Sonnet (weniger Fehlklicks, teurer)",
        settings::Ai::Local => "Lokal – Ollama auf diesem PC (nichts geht ins Netz, kostenlos)",
        settings::Ai::Live => "Live – Dauergespräch, sieht den Bildschirm (Gemini Live / OpenAI)",
    }
}

fn ai_short(a: settings::Ai) -> &'static str {
    match a {
        settings::Ai::Fast => "Schnell",
        settings::Ai::Thorough => "Gründlich",
        settings::Ai::Local => "Lokal",
        settings::Ai::Live => "Live",
    }
}

fn ai_hint(a: settings::Ai) -> &'static str {
    match a {
        settings::Ai::Fast => "Das Gehirn startet neu …",
        settings::Ai::Thorough => "Das Gehirn startet neu (Claude Sonnet) …",
        settings::Ai::Local => {
            "Bildschirm und Planung bleiben auf dem PC. Für die Stimme im Menü „Spracherkennung auf diesem PC“ einschalten."
        }
        settings::Ai::Live => {
            "Sprechtaste oder „Hey Jarvis“ startet das Gespräch, nochmal drücken oder Esc Esc beendet es."
        }
    }
}

fn live_running() -> bool {
    LIVE_RUNNING.load(std::sync::atomic::Ordering::Relaxed)
}

/// A live session runs (from start until its thread ended).
static LIVE_RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// A live session ends after this long without being stopped.
const LIVE_SECONDS: u64 = 15 * 60;

/// Live mode: the talk key starts an always-on voice-and-screen session,
/// pressed again it ends it.
fn toggle_live(main: HWND) {
    if live_running() {
        steer(Steer::Stop);
        set_label_text("Live wird beendet …");
        return;
    }
    let keys = keys();
    if task::live_provider(|n| keys.iter().any(|(m, _)| *m == n)).is_none() {
        show_popup();
        append("Live braucht einen Gemini- oder OpenAI-Schlüssel (Menü am Symbol: Einrichtung …).");
        return;
    }
    let (busy, mode) = {
        let s = state();
        (s.busy, s.mode)
    };
    if busy {
        append("Erst den laufenden Auftrag beenden (Esc Esc), dann Live starten.");
        return;
    }
    // Handeln clicks only inside a bound window and cannot start programs
    // (open only restores the bound app), so Live asked to "open the
    // calculator" pressed the Windows key and was refused over and over
    // (18.12.2026, headset test). Live in Handeln therefore uses the real
    // mouse and keyboard, as Steuern does, after a yes to that.
    if mode != Mode::Background {
        go_live(main, mode);
    } else if settings::drive_ok() {
        go_live(main, Mode::Drive);
    } else {
        ask_drive(main, THEN_LIVE);
    }
}

/// Starts the live session.
fn go_live(main: HWND, mode: Mode) {
    use std::sync::atomic::Ordering::Relaxed;
    let keys = keys();
    let Some((spec, label)) = task::live_provider(|n| keys.iter().any(|(m, _)| *m == n)) else {
        return;
    };
    // Live sees the whole screen. It used to take the remembered target
    // app, so it saw only that window and every click elsewhere came back
    // refused (18.12.2026: a weather question ended in "something with the
    // browser does not work").
    let target: Option<String> = None;
    match mode {
        Mode::Drive => {
            append("🖱 Live arbeitet mit echter Maus und Tastatur. Maus bewegen unterbricht, Esc Esc stoppt.")
        }
        Mode::Background => append("Live redet, sieht und sucht – klicken und öffnen kann es so nicht."),
        _ => {}
    }
    LIVE_RUNNING.store(true, Relaxed);
    state().busy = true;
    show_popup();
    refresh_label();
    crate::speak::stop();
    companion::set_mood(Mood::Listening);
    append(&format!(
        "🔴 Live mit {label}: einfach sprechen. Taste nochmal oder Esc Esc beendet."
    ));
    let main_raw = main.0 as isize;
    std::thread::spawn(move || {
        let out = |s: String| post_box(main_raw, WM_LINE, s);
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ears = {
            let stop = stop.clone();
            let play = settings::speak_on();
            std::thread::spawn(move || {
                crate::voice::run(
                    stop,
                    play,
                    |e| post_box(main_raw, WM_LINE, e),
                    || question().is_some(),
                    |pcm| live_answer(pcm, main_raw),
                )
            })
        };
        let a = Args {
            brain: BRAIN_URL.into(),
            text: Some("Live".into()),
            mode,
            private: target.clone(),
            fake: false,
            seconds: LIVE_SECONDS,
            drive_consent: mode == Mode::Drive,
            memory: None,
            yes: true,
            live: Some(spec.into()),
        };
        let ask: freefall_client_core::session::Confirmer = Box::new(confirm);
        let token = OWNER_TOKEN.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut power: Option<String> = None;
        let result = freefall_windows::run_real_with(&a, Some(ask), token, |line| {
            // "Fahre den PC herunter": Windive does that itself, with its own
            // question; the agent would hunt for the button in the start menu.
            if let Some(said) = line.strip_prefix("live.user: ")
                && crate::quick::power(&task::tidy(said)).is_some()
            {
                power = Some(said.to_string());
                steer(Steer::Stop);
            }
            // Letters, mails and WhatsApp: done here directly, the agent
            // would click its way there.
            if let Some(said) = line.strip_prefix("live.user: ")
                && power.is_none()
                && crate::desk::wish(&without_wake_words(said.to_string())).is_some()
            {
                power = Some(without_wake_words(said.to_string()));
                steer(Steer::Stop);
            }
            // "Stopp", "Tschüss", "Danke, das war's" end the session: the
            // model only said "ich halte an" and went on listening.
            if let Some(said) = line.strip_prefix("live.user: ")
                && task::ends_live(said)
            {
                steer(Steer::Stop);
            }
            if let Some(l) = live_friendly(&line) {
                out(l);
            }
        });
        stop.store(true, Relaxed);
        let _ = ears.join();
        out(match result {
            Ok(()) => "⏹ Live beendet.".into(),
            Err(e) => format!("Live beendet: {}", task::friendly(&e)),
        });
        LIVE_RUNNING.store(false, Relaxed);
        // SAFETY: plain post to the main window.
        unsafe {
            let _ = PostMessageW(Some(hwnd(main_raw)), WM_DONE, WPARAM(0), LPARAM(0));
        }
        if let Some(text) = power {
            post(WM_FOLLOW_ON);
            post_box(main_raw, WM_RUN_TEXT, text);
        }
    });
}

/// The live run's lines for the panel: what was said both ways; the
/// session's housekeeping is left out.
fn live_friendly(line: &str) -> Option<String> {
    if let Some(t) = line.strip_prefix("live.user: ") {
        return Some(format!("> {t}"));
    }
    if let Some(t) = line.strip_prefix("live.agent: ") {
        return Some(format!("» {t}"));
    }
    if line.starts_with("live: on ") {
        return Some("🎤 Live hört zu.".into());
    }
    if line.starts_with("session ") || line.starts_with("brain verified") || line.starts_with("say: ") {
        return None;
    }
    let f = task::friendly(line);
    (!f.trim().is_empty()).then_some(f)
}

fn submit_voice(pcm: Vec<u8>, heard_freely: bool) {
    if live_running() {
        return; // the live session hears the microphone itself
    }
    // An open question gets the words, whoever asked it. One asked right
    // after a dictation, with no task running, did not: "Ja" was a request
    // of its own (23.12.2026).
    if question().is_some() && !state().busy {
        live_answer(pcm, state().main);
        return;
    }
    if crate::desk::dictating() {
        crate::desk::voice(pcm);
        return;
    }
    let (busy, mode, target, main) = {
        let s = state();
        (s.busy, s.mode, s.target.clone(), s.main)
    };
    if busy {
        steer_voice(pcm, main, heard_freely);
        return;
    }
    state().busy = true;
    click_through(true);
    refresh_label();
    append("verstehe …");
    companion::set_mood(Mood::Thinking);
    std::thread::spawn(move || {
        let out = |s: String| post_box(main, WM_LINE, s);
        let heard = hear(&pcm, false).map(without_wake_words);
        match heard {
            Ok(text) if !task::plausible_speech(&text) => {
                if !heard_freely {
                    out(
                        "Nichts verstanden (nur Rauschen?). Erst „Ich höre zu“ abwarten, dann deutlich sprechen."
                            .into(),
                    )
                }
            }
            Ok(text) if task::is_chatter(&text) => chatter(&text, &out),
            Ok(text) if task::ends_conversation(&text) => {
                out(format!("> {text}"));
                post(WM_FOLLOW_END);
                if settings::speak_on() {
                    crate::speak::say("Gern.");
                }
            }
            Ok(text) => {
                out(format!("> {text}"));
                run_task(&text, mode, target, &out);
            }
            Err(e) => out(e),
        }
        // SAFETY: plain post to the main window.
        unsafe {
            let _ = PostMessageW(Some(hwnd(main)), WM_DONE, WPARAM(0), LPARAM(0));
        }
    });
}

/// A task runs and Drive mode is on: Windive holds the real keyboard, so a
/// held talk key would count as the user taking over. The wake word still
/// works there.
fn busy_in_drive() -> bool {
    let s = state();
    s.busy && s.mode == Mode::Drive
}

/// Words said in Live while a question is open: its answer or nothing.
fn live_answer(pcm: Vec<u8>, main: isize) {
    let Some(q) = question() else { return };
    std::thread::spawn(move || {
        let out = |s: String| post_box(main, WM_LINE, s);
        match hear(&pcm, true) {
            Ok(text) if answer_question(q, &text, &out) => {}
            Ok(text) => not_an_answer(q, &text, &out),
            Err(e) => out(e),
        }
    });
}

/// What was said is neither yes nor no: say so, unless it was noise.
fn not_an_answer(q: Question, text: &str, out: &dyn Fn(String)) {
    if question() == Some(q) && task::plausible_speech(text) {
        out(format!("Gehört: „{text}“. Bitte nur „Ja“ oder „Nein“ sagen."));
    }
}

/// Said during a task: transcribe it and hand it to that task, as a
/// correction, or as a stop for "Stopp".
fn steer_voice(pcm: Vec<u8>, main: isize, heard_freely: bool) {
    refresh_label();
    // Only words begun after the question are its answer.
    let began = Duration::from_secs_f32(audio::seconds(pcm.len()) as f32);
    let asked = question().filter(|q| q.asked.elapsed() > began);
    append(if asked.is_some() {
        "verstehe die Antwort …"
    } else {
        "verstehe die Korrektur …"
    });
    std::thread::spawn(move || {
        let out = |s: String| post_box(main, WM_LINE, s);
        let heard = hear(&pcm, asked.is_some()).map(without_wake_words);
        let heard = match (heard, asked) {
            (Ok(text), Some(q)) if answer_question(q, &text, &out) => {
                // "Nein, die andere Mail": the rest is a correction.
                if !task::is_stop(&text) && text.split_whitespace().count() <= 2
                    || task::spoken_answer(&text) == Some(true)
                {
                    return;
                }
                Ok(text)
            }
            (Ok(text), Some(q)) if question() == Some(q) => {
                not_an_answer(q, &text, &out);
                return;
            }
            (heard, _) => heard,
        };
        match heard {
            Ok(text) if !task::plausible_speech(&text) => {
                if !heard_freely {
                    out("Korrektur nicht verstanden (nur Rauschen?).".into())
                }
            }
            Ok(text) if task::is_chatter(&text) => chatter(&text, &out),
            // The task ended while the words were transcribed: they are the
            // next request then.
            Ok(text) if !state().busy => {
                if !task::is_stop(&text) {
                    post_box(main, WM_RUN_TEXT, text);
                }
            }
            Ok(text) if task::is_stop(&text) => {
                freefall_client_core::runner::steer(freefall_client_core::runner::Steer::Stop);
                crate::speak::stop();
                out("✋ Stopp – Auftrag wird angehalten.".into());
            }
            Ok(text) if for_windive(&text) => close_afterwards(text, &out),
            Ok(text) => {
                freefall_client_core::runner::steer(freefall_client_core::runner::Steer::Say(text.clone()));
                out(format!("↪ Korrektur: {text}"));
            }
            Err(e) => out(e),
        }
    });
}

/// Heard but no request ("Hey Windy", "okay"): answered here, the model
/// never sees it, and the conversation goes on.
fn chatter(text: &str, out: &dyn Fn(String)) {
    out(format!("> {text}"));
    out("» Ja? (sag einfach, was ich tun soll)".into());
    if settings::speak_on() {
        crate::speak::say("Ja?");
    }
}

/// Drive mode moves the real pointer and presses real keys: asked before the
/// first time, as every other question with an answer by voice, and a yes is
/// kept. Asked at every start of Live it was a silent box in the way of each
/// "Hey Windy" (23.12.2026). The menu takes the yes back.
/// `then` runs through WM_DRIVE_ASKED; the wake listener on this thread has
/// to go on hearing, so the question waits on a thread of its own.
fn ask_drive(main: HWND, then: usize) {
    state().busy = true;
    show_popup();
    refresh_label();
    let main = main.0 as isize;
    std::thread::spawn(move || {
        let yes = ask_own(DRIVE_QUESTION);
        if yes {
            settings::set_drive_ok(true);
        }
        // SAFETY: plain post to the main window.
        unsafe {
            let _ = PostMessageW(
                Some(hwnd(main)),
                WM_DRIVE_ASKED,
                WPARAM(usize::from(yes)),
                LPARAM(then as isize),
            );
        }
    });
}

const DRIVE_QUESTION: &str = "Darf ich deine Maus und Tastatur benutzen?

• Während ein Auftrag läuft: Maus und Tastatur nicht anfassen.
• Bewegst du die Maus oder tippst, höre ich sofort auf.
• Esc zweimal schnell stoppt alles.
• Vor Senden, Löschen und Bezahlen frage ich weiterhin.

Ein Ja merke ich mir. Zurücknehmen: Menü am Symbol, „Maus und Tastatur ohne Nachfrage“.";

/// What waited for the answer to `ask_drive`.
const THEN_MODE: usize = 0;
const THEN_LIVE: usize = 1;

unsafe extern "system" fn main_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // Logoff or shutdown: nothing may stay pressed in the next session.
        WM_ENDSESSION => {
            if wp.0 != 0 {
                crate::act::let_go_everything();
                crate::duck::quit();
            }
            LRESULT(0)
        }
        WM_TRAY => {
            match (lp.0 as u32) & 0xFFFF {
                WM_LBUTTONUP => show_popup(),
                WM_RBUTTONUP => tray_menu(h),
                _ => {}
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            if state().busy {
                // Held during a task: a spoken correction, without the window
                // taking the front from the app Windive works in.
                start_talk(h, VK_SPACE.0);
                return LRESULT(0);
            }
            // Remember the app in front right now, before the popup takes it.
            if let Some(app) = apps::foreground_app() {
                state().last_app = Some(app);
            }
            show_popup();
            start_talk(h, VK_SPACE.0);
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_TALK => {
            poll_talk(h);
            update_duck();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_FOREGROUND => {
            crate::press::note_foreground();
            if let Some(app) = apps::foreground_app() {
                state().last_app = Some(app);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wp.0 & 0xFFFF {
                id @ ID_AGAIN..=209 => {
                    // The task as it was asked, in the task window, sent.
                    if let Some(t) = crate::memory::load().tasks.get(id - ID_AGAIN) {
                        show_popup();
                        let w = wide(t);
                        // SAFETY: setting a live edit control's text.
                        unsafe {
                            let _ = SetWindowTextW(hwnd(state().input), PCWSTR(w.as_ptr()));
                        }
                        submit();
                    }
                }
                ID_SHOW => show_popup(),
                ID_PROBE => set_mode(Mode::DryRun),
                ID_ACT => set_mode(Mode::Background),
                ID_GUIDE => set_mode(Mode::Guide),
                ID_DRIVE => {
                    if settings::drive_ok() {
                        set_mode(Mode::Drive);
                    } else if !state().busy {
                        ask_drive(h, THEN_MODE);
                    }
                }
                ID_DRIVE_OK => settings::set_drive_ok(!settings::drive_ok()),
                ID_SETUP => open_setup(h),
                ID_KEYWORD => start_enroll(h),
                ID_DUCK => {
                    settings::set_duck(!settings::duck_on());
                    update_duck();
                }
                ID_CONVERSATION => {
                    let on = !settings::conversation_on();
                    settings::set_conversation(on);
                    if !on {
                        EAR.with(|e| {
                            if let Some(e) = e.borrow_mut().as_mut() {
                                e.end_follow();
                            }
                        });
                    }
                    refresh_label();
                }
                ID_SPEAK => {
                    let on = !settings::speak_on();
                    settings::set_speak(on);
                    if on {
                        crate::speak::say("Ich lese die Antworten jetzt vor.");
                    } else {
                        crate::speak::stop();
                    }
                }
                ID_MEMORY => {
                    let on = !settings::memory_on();
                    settings::set_memory(on);
                    append(if on {
                        "Windive merkt sich die letzten Aufträge und was du mit „merk dir …“ sagst."
                    } else {
                        "Windive merkt sich nichts mehr (Gespeichertes bleibt, bis du es löschst)."
                    });
                }
                ID_FORGET => {
                    crate::memory::clear();
                    append("Gedächtnis gelöscht.");
                }
                ID_COMPANION => {
                    let on = !settings::companion_on();
                    settings::set_companion(on);
                    companion::set_on(on);
                }
                ID_WAKE => {
                    if settings::wake_on() {
                        settings::set_wake(false);
                        stop_ear(h);
                        append("Startwort aus. Sprechen geht weiter mit rechter Strg-Taste halten.");
                    } else {
                        settings::set_wake(true);
                        enable_wake(h);
                    }
                }
                ID_AUTOSTART => {
                    if let Err(e) = settings::set_autostart(!settings::autostart_enabled()) {
                        append(&format!("Autostart: {e}"));
                    }
                }
                // SAFETY: ends this thread's message loop.
                id if (ID_AI..ID_AI + settings::Ai::ALL.len()).contains(&id) => {
                    let a = settings::Ai::ALL[id - ID_AI];
                    if live_running() {
                        steer(Steer::Stop);
                    }
                    settings::set_ai(a);
                    append(&format!("KI-Modus: {}. {}", ai_short(a), ai_hint(a)));
                    restart_brain(h);
                }
                ID_UPDATES => settings::set_updates(!settings::updates_on()),
                ID_LOCAL_STT => toggle_local_stt(h),
                ID_EXACT_STT => toggle_exact_stt(h),
                ID_INSTALL_UPDATE => install_update(h),
                ID_QUIT => {
                    crate::act::let_go_everything();
                    crate::duck::quit();
                    unsafe { PostQuitMessage(0) }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_PTT => {
            if !busy_in_drive() && TALK.with(|t| t.borrow().is_none()) && !ear_capturing() {
                if !state().busy
                    && let Some(app) = apps::foreground_app()
                {
                    state().last_app = Some(app);
                }
                start_talk(h, windows::Win32::UI::Input::KeyboardAndMouse::VK_RCONTROL.0);
            }
            LRESULT(0)
        }
        WM_WAKE => {
            on_wake();
            LRESULT(0)
        }
        WM_FOLLOW_END => {
            EAR.with(|e| {
                if let Some(e) = e.borrow_mut().as_mut() {
                    e.end_follow();
                }
            });
            LRESULT(0)
        }
        WM_WAKE_INFO => {
            // SAFETY: posted by post_box with a leaked Box<String>.
            let text = *unsafe { Box::from_raw(lp.0 as *mut String) };
            on_wake_info(h, &text);
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_EAR_RETRY => {
            if settings::wake_on() {
                start_ear(h);
            } else {
                stop_ear(h);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_WAKE => {
            // Not while a capture runs or the code word is learned: a
            // restart would drop the words.
            let stalled = EAR.with(|e| e.borrow().as_ref().is_some_and(|e| e.stalled() && !e.capturing()))
                && ENROLL.with(|e| e.borrow().is_none());
            // At most every 10 s, and said once until a restart helps.
            let due = EAR_RESTART.with(|r| r.get().is_none_or(|t| t.elapsed() > Duration::from_secs(10)));
            if stalled && due {
                let first = EAR_RESTART.with(|r| r.replace(Some(Instant::now()))).is_none();
                stop_ear(h);
                if first {
                    append(
                        "🎤 Das Mikrofon ist weg (Akku leer?). Windive nimmt jetzt das Standard-Mikrofon von Windows.",
                    );
                }
                start_ear(h);
                return LRESULT(0);
            }
            if !stalled && EAR_RESTART.with(|r| r.get().is_some_and(|t| t.elapsed() > Duration::from_secs(20))) {
                EAR_RESTART.with(|r| r.set(None));
            }
            poll_ear();
            update_duck();
            LRESULT(0)
        }
        WM_KEYS_CHANGED => {
            show_popup();
            append("Schlüssel gespeichert (Windows-Tresor). Windive startet das Gehirn damit neu …");
            restart_brain(h);
            LRESULT(0)
        }
        WM_SHOW_POPUP => {
            show_popup();
            LRESULT(0)
        }
        WM_HIDE_POPUP => {
            hide_popup();
            LRESULT(0)
        }
        WM_SUBMIT => {
            submit();
            LRESULT(0)
        }
        WM_REMIND => {
            // SAFETY: posted by post_box with a leaked Box<String>.
            let text = *unsafe { Box::from_raw(lp.0 as *mut String) };
            show_popup();
            append(&format!("⏰ {text}"));
            // SAFETY: plain system sound.
            unsafe {
                let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONEXCLAMATION);
            }
            crate::speak::say(&text);
            LRESULT(0)
        }
        WM_FOLLOW_ON => {
            if settings::conversation_on() {
                EAR.with(|e| {
                    if let Some(e) = e.borrow_mut().as_mut() {
                        e.follow(FOLLOW);
                    }
                });
            }
            LRESULT(0)
        }
        WM_DRIVE_ASKED => {
            state().busy = false;
            refresh_label();
            let yes = wp.0 == 1;
            if lp.0 as usize == THEN_LIVE {
                go_live(h, if yes { Mode::Drive } else { Mode::Background });
            } else if yes {
                set_mode(Mode::Drive);
            }
            LRESULT(0)
        }
        WM_RUN_TEXT => {
            // SAFETY: posted by post_box with a leaked Box<String>.
            let text = *unsafe { Box::from_raw(lp.0 as *mut String) };
            start_text_task(text);
            LRESULT(0)
        }
        WM_LINE | WM_STATUS => {
            // SAFETY: posted by post_box with a leaked Box<String>.
            let text = *unsafe { Box::from_raw(lp.0 as *mut String) };
            if msg == WM_LINE {
                append(&text);
            } else {
                state().brain = text;
                refresh_label();
                update_tray(h);
            }
            LRESULT(0)
        }
        WM_DONE => {
            crate::ink::run_ended();
            // Ended without a verdict (an app opened, nothing understood):
            // Windi rests; Happy and Sad end by themselves.
            if matches!(
                companion::mood(),
                Mood::Thinking | Mood::Acting | Mood::Asking | Mood::Listening
            ) {
                companion::set_mood(Mood::Idle);
            }
            crate::panel::task_ended();
            {
                let mut s = state();
                s.busy = false;
                s.worked_in = s.target.clone().map(|t| (t, Instant::now()));
            }
            click_through(false);
            // The conversation goes on from the end of the task, not from
            // when it was asked for.
            EAR.with(|e| {
                if let Some(e) = e.borrow_mut().as_mut()
                    && e.following()
                {
                    e.follow(FOLLOW);
                }
            });
            refresh_label();
            if state().restart_pending {
                restart_brain(h);
            }
            // Typed or said in the moment the task ended.
            if let Some(text) = freefall_client_core::runner::unheard().pop() {
                post_box(h.0 as isize, WM_RUN_TEXT, text);
            }
            LRESULT(0)
        }
        // SAFETY: default handling.
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

fn panel_view_paint(h: HWND) {
    let listening = ear_capturing_now() || TALK.with(|t| t.try_borrow().is_ok_and(|t| t.is_some()));
    let following = following();
    let s = state();
    let mode = match s.mode {
        Mode::DryRun => 0,
        Mode::Guide => 1,
        Mode::Background => 2,
        Mode::Drive => 3,
    };
    let (target, model, brain, busy, hotkey) = (s.target.clone(), s.model.clone(), s.brain.clone(), s.busy, s.hotkey);
    drop(s);
    let v = crate::panel::View {
        busy,
        listening,
        following,
        mode,
        target: target.as_deref(),
        model: &model,
        brain: &brain,
        hotkey,
        icon: tray_icon(),
    };
    crate::panel::paint(h, &v);
}

/// Like ear_capturing, but safe inside a paint that may come while the
/// ear is borrowed.
fn ear_capturing_now() -> bool {
    EAR.with(|e| {
        e.try_borrow()
            .ok()
            .is_some_and(|e| e.as_ref().is_some_and(|e| e.capturing()))
    })
}

fn panel_hit(h: HWND, lp: LPARAM) -> crate::panel::Hit {
    let x = (lp.0 & 0xFFFF) as i16 as i32;
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
    crate::panel::hit(h, x, y, state().busy, following())
}

/// The whole history in Notepad: test logs get copied from there.
fn open_log() {
    let Some(dir) = settings::dir() else { return };
    let path = dir.join("verlauf.txt");
    if std::fs::write(&path, crate::panel::log_text()).is_ok() {
        let _ = Command::new("notepad.exe").arg(&path).spawn();
    }
}

unsafe extern "system" fn popup_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use crate::panel::Hit;
    match msg {
        WM_CLOSE => {
            hide_popup();
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            panel_view_paint(h);
            LRESULT(0)
        }
        WM_TIMER if wp.0 == HOVER_TIMER => {
            hover_check(h);
            LRESULT(0)
        }
        WM_TIMER => {
            repaint();
            LRESULT(0)
        }
        // The header drags the window (it has no title bar).
        WM_NCHITTEST => {
            // SAFETY: default handling first.
            let r = unsafe { DefWindowProcW(h, msg, wp, lp) };
            if r.0 as u32 != HTCLIENT {
                return r;
            }
            let mut pt = POINT {
                x: (lp.0 & 0xFFFF) as i16 as i32,
                y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            // SAFETY: valid out pointer, live window.
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut pt);
            }
            let hit = crate::panel::hit(h, pt.x, pt.y, false, false);
            LRESULT(if hit == Hit::Caption {
                HTCAPTION as isize
            } else {
                HTCLIENT as isize
            })
        }
        WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT => {
            let mut pt = POINT::default();
            // SAFETY: plain cursor queries on our own window.
            unsafe {
                let _ = GetCursorPos(&mut pt);
                let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut pt);
                let hit = crate::panel::hit(h, pt.x, pt.y, state().busy, following());
                if !matches!(hit, Hit::None | Hit::Caption) && wp.0 as isize != state().input {
                    let _ = SetCursor(LoadCursorW(None, IDC_HAND).ok());
                    return LRESULT(1);
                }
                DefWindowProcW(h, msg, wp, lp)
            }
        }
        WM_LBUTTONUP => {
            let main = hwnd(state().main);
            let command = |id: usize| {
                // SAFETY: a plain post to the main window.
                unsafe {
                    let _ = PostMessageW(Some(main), WM_COMMAND, WPARAM(id), LPARAM(0));
                }
            };
            match panel_hit(h, lp) {
                Hit::Close => hide_popup(),
                Hit::Settings => tray_menu(main),
                Hit::Mic if settings::ai() == settings::Ai::Live => toggle_live(main),
                Hit::Mic => {
                    // SAFETY: a plain post to the main window.
                    unsafe {
                        let _ = PostMessageW(Some(main), WM_WAKE, WPARAM(0), LPARAM(0));
                    }
                }
                Hit::Mode(i) => command([ID_PROBE, ID_GUIDE, ID_ACT, ID_DRIVE][i]),
                Hit::Stop => freefall_client_core::runner::steer(freefall_client_core::runner::Steer::Stop),
                Hit::Log => open_log(),
                Hit::None | Hit::Caption => {}
            }
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            static BRUSH: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
            let dc = windows::Win32::Graphics::Gdi::HDC(wp.0 as *mut _);
            // SAFETY: colors on the DC Windows hands us; a brush that lives
            // until the process ends.
            unsafe {
                windows::Win32::Graphics::Gdi::SetTextColor(dc, crate::panel::TEXT);
                windows::Win32::Graphics::Gdi::SetBkColor(dc, crate::panel::FIELD);
                let b = *BRUSH
                    .get_or_init(|| windows::Win32::Graphics::Gdi::CreateSolidBrush(crate::panel::FIELD).0 as isize);
                LRESULT(b)
            }
        }
        // Typing repaints the field, so the placeholder goes away cleanly.
        WM_COMMAND if (wp.0 >> 16) as u32 == EN_CHANGE => {
            // SAFETY: invalidating our own control.
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(HWND(lp.0 as *mut _)), None, true);
            }
            LRESULT(0)
        }
        // Minimizing (Win+D included) hides it instead: a minimized popup
        // was a tiny bar nobody saw, and Windive seemed not to react.
        WM_SYSCOMMAND if (wp.0 & 0xFFF0) as u32 == SC_MINIMIZE => {
            hide_popup();
            LRESULT(0)
        }
        // SAFETY: default handling.
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// Enter sends the task, Esc hides the window.
unsafe extern "system" fn input_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if msg == WM_KEYDOWN && wp.0 as u16 == VK_RETURN.0 {
        let main = state().main;
        // SAFETY: plain post to the main window.
        unsafe {
            let _ = PostMessageW(Some(hwnd(main)), WM_SUBMIT, WPARAM(0), LPARAM(0));
        }
        return LRESULT(0);
    }
    if msg == WM_KEYDOWN && wp.0 as u16 == VK_ESCAPE.0 {
        hide_popup();
        return LRESULT(0);
    }
    // The field has no cue banner without common controls 6: the
    // placeholder is drawn over the empty field.
    // Focus and selection draw the field directly, over the placeholder:
    // paint it anew afterwards.
    if matches!(msg, WM_SETFOCUS | WM_KILLFOCUS | EM_SETSEL) {
        // SAFETY: default handling, then invalidating our own control.
        unsafe {
            let r = DefSubclassProc(h, msg, wp, lp);
            if GetWindowTextLengthW(h) == 0 {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(h), None, true);
            }
            return r;
        }
    }
    if msg == WM_PAINT {
        // SAFETY: default painting, then text on the control's own DC.
        unsafe {
            let r = DefSubclassProc(h, msg, wp, lp);
            if GetWindowTextLengthW(h) == 0 {
                use windows::Win32::Graphics::Gdi::*;
                let dc = GetDC(Some(h));
                let mut rc = RECT::default();
                let _ = GetClientRect(h, &mut rc);
                rc.left += 2;
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, crate::panel::FAINT);
                SelectObject(dc, ui_font().into());
                let mut t: Vec<u16> = "Sag oder tippe, was ich tun soll".encode_utf16().collect();
                DrawTextW(dc, &mut t, &mut rc, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
                ReleaseDC(Some(h), dc);
            }
            return r;
        }
    }
    // Swallow the ding of Enter and Esc in a single-line edit.
    if msg == WM_CHAR && (wp.0 == 13 || wp.0 == 27) {
        return LRESULT(0);
    }
    // SAFETY: default subclass handling.
    unsafe { DefSubclassProc(h, msg, wp, lp) }
}

#[cfg(test)]
mod weather_tests {
    #[test]
    fn the_forecast_reads_well() {
        let json = r#"{"nearest_area":[{"areaName":[{"value":"Bremen"}]}],"weather":[{},
            {"mintempC":"6","maxtempC":"9","hourly":[{"time":"900","chanceofrain":"10"},
            {"time":"1200","chanceofrain":"48","lang_de":[{"value":"Örtlich Regen"}]}]}]}"#;
        assert_eq!(
            super::forecast_text(json, 1).as_deref(),
            Some("Bremen morgen: Örtlich Regen, 6 bis 9 Grad, Regen bis 48 Prozent")
        );
        assert_eq!(super::forecast_text(json, 2), None);
    }

    #[test]
    fn weather_reads_well() {
        assert_eq!(
            super::tidy_weather("Bremen: Örtlich Regen, +6°C, FEELS +3°C, Wind ↖17km/h, Regen 0.0mm"),
            "Bremen: Örtlich Regen, 6 Grad, gefühlt 3 Grad, Wind 17 km/h"
        );
        assert_eq!(
            super::tidy_weather("Köln: Regen, -1°C, FEELS -4°C, Wind →5km/h, Regen 1.2mm"),
            "Köln: Regen, -1 Grad, gefühlt -4 Grad, Wind 5 km/h, Regen 1,2 mm"
        );
    }
}
