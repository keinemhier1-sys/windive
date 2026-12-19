//! Input. Background mode: window messages posted to the bound target only
//! (the window under the point, or the target's focused window), checked
//! against the target's pid and start time; the pointer never moves.
//! Drive mode: SendInput records tagged with EVENT_TAG in dwExtraInfo,
//! refused while the user holds a modifier (keys the agent holds aside), kept
//! on the target's window in Private mode; what the agent holds is tracked
//! and released (`keys::drive`, `Input::release_all`).

use std::time::Duration;

use freefall_client_core::backend::Input;
use freefall_client_core::plan::{Held, PlannedEvent};
use freefall_client_core::privacy::TargetBinding;
use freefall_client_core::protocol::Mode;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, HKL, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS,
    KEYBDINPUT, MAPVK_VK_TO_VSC, MOUSE_EVENT_FLAGS, MOUSEINPUT, MapVirtualKeyW, SendInput, VIRTUAL_KEY, VkKeyScanExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CWP_SKIPINVISIBLE, CWP_SKIPTRANSPARENT, ChildWindowFromPointEx, GUITHREADINFO, GetCursorPos, GetForegroundWindow,
    GetGUIThreadInfo, GetSystemMetrics, GetWindowThreadProcessId, PostMessageW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WindowFromPoint,
};

use super::{monitor, probe};
use crate::background::{self, Msg};
use crate::keys::{self, EXTRA_INFO, Record};
use crate::winlist;

/// Holds what the agent holds down in drive mode, so the modifier guard
/// skips it and `release_all` lets go of it.
#[derive(Default)]
pub struct WinInput {
    held: Held,
    /// The layout the keys in `held` went down with (public #1561).
    held_layout: keys::HeldLayout<HKL>,
}

fn err(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("input: {what}: {e}")
}

/// Background mode may bring the bound app to the front for a shortcut with
/// Ctrl, Alt, Shift or Win. Off by default: Background never takes the front.
pub static SHORTCUTS_TO_FRONT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Where a planned left click goes down, if the events hold one.
fn left_click_point(events: &[PlannedEvent]) -> Option<(f64, f64)> {
    let mut at = None;
    for e in events {
        match e {
            PlannedEvent::MouseMove { x, y } => at = Some((*x, *y)),
            PlannedEvent::MouseDown {
                button: freefall_client_core::lines::Button::Left,
            } => return at,
            _ => {}
        }
    }
    None
}

/// A posted click does not move the keyboard focus in every app: Outlook's
/// mail body (a Word editor) kept it in the subject, and the text typed next
/// went there (17.12.2026). When the click lands on a text field or
/// document of the bound app, it gets the focus through UI Automation (the
/// app comes to the front). Opt-in, with SHORTCUTS_TO_FRONT.
fn focus_text_at(x: f64, y: f64, target: TargetBinding) {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
    };
    // SAFETY: COM calls on this thread; every result is checked.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(uia) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) else {
            return;
        };
        let Ok(el) = uia.ElementFromPoint(POINT {
            x: x.floor() as i32,
            y: y.floor() as i32,
        }) else {
            return;
        };
        if el.CurrentProcessId().ok().map(|p| p as u32) != Some(target.pid) {
            return;
        }
        let kind = el.CurrentControlType().unwrap_or_default();
        if kind != UIA_EditControlTypeId && kind != UIA_DocumentControlTypeId {
            return;
        }
        if el.CurrentHasKeyboardFocus().is_ok_and(|b| b.as_bool()) {
            return;
        }
        super::apps::bring_forward(target.pid);
        std::thread::sleep(Duration::from_millis(150));
        let _ = el.SetFocus();
    }
}

/// The window is the bound instance's (same pid, same start time).
fn owned_by(h: HWND, target: TargetBinding) -> bool {
    !h.0.is_null() && probe::pid_of(h) == target.pid && probe::start_time(target.pid) == Some(target.start_time)
}

/// The target's control that takes keys: the thread's focused or caret child
/// window (drilling into an editable child when it is a wrapper container),
/// else the largest visible editable child belonging to the target (for
/// example Windows 11 Notepad's `RichEditD2DPT`, #1966), else the thread's
/// active window, else the topmost window. Every chosen handle must belong to
/// the target.
fn focus_window(target: TargetBinding) -> Result<HWND, String> {
    let windows = probe::windows();
    let top = winlist::paint_order(&windows, target)
        .last()
        .map(|(h, _)| probe::hwnd(*h))
        .ok_or("off_target_window")?;
    // A Store app's input thread is its CoreWindow's, not the frame host's.
    let top = probe::hwnd(probe::owner_of(top).1);
    // SAFETY: plain queries on a window of the target.
    unsafe {
        let thread = GetWindowThreadProcessId(top, None);
        let mut gui = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let (focus, caret, active) = if GetGUIThreadInfo(thread, &mut gui).is_ok() {
            (
                gui.hwndFocus.0 as isize,
                gui.hwndCaret.0 as isize,
                gui.hwndActive.0 as isize,
            )
        } else {
            (0, 0, 0)
        };
        let children = probe::child_windows(top);
        let h = probe::hwnd(winlist::key_target(
            focus,
            caret,
            active,
            top.0 as isize,
            target.pid,
            &children,
        ));
        if !owned_by(h, target) {
            return Err("off_target_window".into());
        }
        Ok(h)
    }
}

/// The target's window under `screen`. Background input is posted to the
/// target, never to what lies on top, so a window of another app over the
/// point does not refuse it: the brain sees the target window whole, even
/// covered, and the message goes to the target's own window there. Refused
/// at a YouTube window over Opera (17.12.2026) as "scroll 960 400". Only a
/// point outside every window of the target is refused.
fn target_window_at(screen: POINT, target: TargetBinding) -> Result<HWND, String> {
    // SAFETY: plain queries; the result is checked before use.
    let on_top = unsafe { WindowFromPoint(screen) };
    if owned_by(on_top, target) {
        return Ok(on_top);
    }
    let (x, y) = (f64::from(screen.x), f64::from(screen.y));
    let top = winlist::paint_order(&probe::windows(), target)
        .into_iter()
        .rev()
        .find(|(_, [l, t, w, h])| x >= *l && y >= *t && x < l + w && y < t + h)
        .map(|(h, _)| probe::hwnd(h))
        .ok_or("off_target_window")?;
    // Down to the deepest visible child at the point (Chromium renders into
    // a child window).
    let mut h = top;
    for _ in 0..16 {
        let mut client = screen;
        // SAFETY: valid window and out pointer; plain queries.
        let child = unsafe {
            let _ = ScreenToClient(h, &mut client);
            ChildWindowFromPointEx(h, client, CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT)
        };
        if child.0.is_null() || child == h {
            break;
        }
        h = child;
    }
    if !owned_by(h, target) {
        return Err("off_target_window".into());
    }
    Ok(h)
}

fn post(h: HWND, msg: u32, wparam: usize, lparam: isize) -> Result<(), String> {
    // SAFETY: PostMessageW copies the values; the window was checked to be the target's.
    unsafe { PostMessageW(Some(h), msg, WPARAM(wparam), LPARAM(lparam)) }.map_err(err("post"))
}

/// How long Excel gets to finish one cell before the next one is typed.
const EXCEL_CELL_GAP: Duration = Duration::from_millis(120);

fn background(events: &[PlannedEvent], target: TargetBinding) -> Result<&'static str, String> {
    let msgs = background::messages(events)?;
    let mut focus: Option<HWND> = None;
    for m in msgs {
        match m {
            Msg::Mouse { msg, x, y, wparam } => {
                let screen = POINT {
                    x: x.floor() as i32,
                    y: y.floor() as i32,
                };
                let h = target_window_at(screen, target)?;
                let mut client = screen;
                // SAFETY: valid window and out pointer.
                unsafe {
                    let _ = ScreenToClient(h, &mut client);
                }
                post(h, msg, wparam, background::point_lparam(client.x, client.y))?;
            }
            Msg::Wheel { msg, x, y, delta } => {
                let screen = POINT {
                    x: x.floor() as i32,
                    y: y.floor() as i32,
                };
                let h = target_window_at(screen, target)?;
                post(
                    h,
                    msg,
                    ((delta as u16) as usize) << 16,
                    background::point_lparam(screen.x, screen.y),
                )?;
            }
            Msg::Key { msg, vk } => {
                let h = match focus {
                    Some(h) => h,
                    None => *focus.insert(focus_window(target)?),
                };
                // SAFETY: a pure mapping call.
                let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) };
                let extended = keys::EXTENDED_VKS.contains(&vk);
                post(h, msg, vk as usize, background::key_lparam(msg, scan, extended))?;
                // Excel takes the next WM_CHAR out of its queue together with
                // a Return or Tab. Posted without a pause that was the first
                // character of the next cell: "5\n7\n9\n=SUM(…)" left 5, two
                // empty cells and "SUM(…)" (19.12.2026).
                if msg == background::WM_KEYUP
                    && matches!(vk, keys::VK_RETURN | keys::VK_TAB)
                    && probe::class_name(h).to_ascii_uppercase().starts_with("EXCEL")
                {
                    std::thread::sleep(EXCEL_CELL_GAP);
                }
            }
            Msg::Char { unit } => {
                let h = match focus {
                    Some(h) => h,
                    None => *focus.insert(focus_window(target)?),
                };
                post(h, background::WM_CHAR, unit as usize, 1)?;
            }
            Msg::Sleep { ms } => std::thread::sleep(Duration::from_millis(ms)),
        }
    }
    Ok("pid-events")
}

fn input(r: &Record) -> Option<INPUT> {
    Some(match *r {
        Record::Mouse { dx, dy, data, flags } => INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: data as u32,
                    dwFlags: MOUSE_EVENT_FLAGS(flags),
                    time: 0,
                    dwExtraInfo: EXTRA_INFO,
                },
            },
        },
        Record::Key { vk, scan, flags } => INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: scan,
                    dwFlags: KEYBD_EVENT_FLAGS(flags),
                    time: 0,
                    dwExtraInfo: EXTRA_INFO,
                },
            },
        },
        Record::Sleep { .. } => return None,
    })
}

/// One SendInput call; returns how many records Windows accepted.
fn send(records: &[Record]) -> usize {
    let inputs: Vec<INPUT> = records.iter().filter_map(input).collect();
    if inputs.is_empty() {
        return records.len();
    }
    // SAFETY: a slice of fully initialized INPUT records.
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) as usize }
}

/// The virtual screen and the foreground thread's keyboard layout.
fn screen_and_layout() -> (keys::VirtualScreen, HKL) {
    // SAFETY: system metrics and the foreground thread's layout are plain reads.
    unsafe {
        let screen = [
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        ];
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        (screen, GetKeyboardLayout(thread))
    }
}

fn layout_fn(layout: HKL) -> impl Fn(char) -> Option<i16> {
    move |c| {
        let mut units = [0u16; 2];
        // SAFETY: VkKeyScanExW is a pure lookup in the layout.
        (c.encode_utf16(&mut units).len() == 1).then(|| unsafe { VkKeyScanExW(units[0], layout) })
    }
}

impl WinInput {
    fn drive(&mut self, events: &[PlannedEvent], target: Option<TargetBinding>) -> Result<&'static str, String> {
        // SAFETY: GetAsyncKeyState only reads key state.
        keys::modifier_guard(
            &|vk| unsafe { GetAsyncKeyState(vk as i32) } < 0,
            &keys::held_vks(&self.held),
        )?;
        if let Some(target) = target {
            // Private mode: the pointer and the keys stay on the bound app,
            // as in background mode. Checked before anything is sent.
            let mut cursor = POINT::default();
            // SAFETY: plain reads; results are checked before use.
            let (cursor, front) = unsafe {
                let _ = GetCursorPos(&mut cursor);
                (cursor, GetForegroundWindow())
            };
            let on_target = |x: f64, y: f64| {
                // SAFETY: a plain query; the window is checked against the target.
                owned_by(
                    unsafe {
                        WindowFromPoint(POINT {
                            x: x.floor() as i32,
                            y: y.floor() as i32,
                        })
                    },
                    target,
                )
            };
            keys::require_on_target(
                events,
                (cursor.x as f64, cursor.y as f64),
                &on_target,
                owned_by(front, target),
            )?;
        }
        let (screen, front_layout) = screen_and_layout();
        let layout = self.held_layout.for_batch(front_layout);
        // Checked again before each typed character after the first (#939
        // review): Esc, a takeover, a held modifier or another window in
        // front stops the line within one pause.
        let user_input = monitor::user_input_count;
        // SAFETY: GetAsyncKeyState only reads key state.
        let modifiers =
            |held: &Held| keys::modifier_guard(&|vk| unsafe { GetAsyncKeyState(vk as i32) } < 0, &keys::held_vks(held));
        // SAFETY: a plain read.
        let front = || unsafe { GetForegroundWindow() }.0 as isize;
        let on_target = |w: isize| target.is_none_or(|t| owned_by(HWND(w as *mut _), t));
        let mut watch = keys::TypingWatch::new(&user_input, &modifiers, &front, &on_target);
        let driven = keys::drive(
            events,
            screen,
            &layout_fn(layout),
            &mut self.held,
            &mut send,
            &mut |ms| std::thread::sleep(Duration::from_millis(ms)),
            &mut |ms, held| {
                std::thread::sleep(Duration::from_millis(ms));
                watch.check(held)
            },
        );
        self.held_layout.after_batch(&self.held, layout);
        driven?;
        Ok("hid-events")
    }
}

impl Input for WinInput {
    fn name(&self) -> &'static str {
        "win32"
    }

    /// The session already checked that `name` is the bound app; bring its
    /// minimized windows back so capture sees them. Starting another app
    /// would leave the binding, so that happens in Windive before a task.
    fn open(&mut self, name: &str, target: Option<TargetBinding>) -> Result<&'static str, String> {
        // Live works on the whole screen, with no bound app. There open
        // starts the app or brings it forward: Live asked to "open the
        // calculator" pressed the Windows key, the Start menu came up, and
        // the turn stalled there (18.12.2026, headset test).
        if target.is_none() {
            // A web address opens in the browser: "öffne YouTube" found no
            // program, and searching by typing into the page asked at every
            // space and Return (18.12.2026). A search address needs neither.
            if let Some(url) = web_address(name) {
                // In the browser in front, as a new tab ("in Chrome"); else the default one.
                let front = (!url.starts_with("mailto:"))
                    .then(super::apps::foreground_app)
                    .flatten()
                    .filter(|a| {
                        ["chrome", "msedge", "firefox", "opera", "brave", "vivaldi"]
                            .contains(&a.to_lowercase().as_str())
                    });
                super::apps::open_url(&url, front.as_deref())?;
                return Ok("open-url");
            }
            super::apps::open(name, std::time::Duration::from_secs(6))?;
            return Ok("open-launch");
        }
        super::apps::restore(name);
        Ok("open-restore")
    }

    fn post(
        &mut self,
        events: &[PlannedEvent],
        mode: Mode,
        target: Option<TargetBinding>,
    ) -> Result<&'static str, String> {
        if matches!(mode, Mode::Background | Mode::Drive)
            && let Some(a) = super::activity::of_events(events)
        {
            super::activity::emit(a);
        }
        match mode {
            // Opt-in (Windive): a shortcut brings the bound app to the front
            // and goes out as real keys, which window messages cannot carry
            // ("neuen Tab in Opera", "neue Mail" in Outlook, 17.12.2026).
            Mode::Background
                if SHORTCUTS_TO_FRONT.load(std::sync::atomic::Ordering::Relaxed)
                    && background::is_modifier_shortcut(events) =>
            {
                let t = target.ok_or("no_target_app")?;
                super::apps::bring_forward(t.pid);
                std::thread::sleep(Duration::from_millis(200));
                self.drive(events, Some(t)).map(|_| "front-shortcut")
            }
            Mode::Background => {
                let t = target.ok_or("no_target_app")?;
                let via = background(events, t)?;
                if SHORTCUTS_TO_FRONT.load(std::sync::atomic::Ordering::Relaxed)
                    && let Some((x, y)) = left_click_point(events)
                {
                    focus_text_at(x, y, t);
                }
                Ok(via)
            }
            Mode::Drive => self.drive(events, target),
            Mode::DryRun | Mode::Guide => Err("bad_command: nothing is posted in this mode".into()),
        }
    }

    fn held(&self) -> Vec<String> {
        self.held.names()
    }

    fn release_all(&mut self) -> Result<Vec<String>, String> {
        self.release_with(keys::release_records)
    }

    fn let_go(&mut self) -> Result<Vec<String>, String> {
        self.release_with(keys::let_go_records)
    }
}

type Records = fn(&Held, keys::VirtualScreen, &dyn Fn(char) -> Option<i16>) -> Vec<keys::Record>;

impl WinInput {
    fn release_with(&mut self, records_for: Records) -> Result<Vec<String>, String> {
        if self.held.is_empty() {
            return Ok(Vec::new());
        }
        let names = self.held.names();
        let (screen, front_layout) = screen_and_layout();
        let layout = self.held_layout.for_release(front_layout);
        let records = records_for(&self.held, screen, &layout_fn(layout));
        // Forget them either way: retrying a blocked release would only repeat.
        self.held.clear();
        if send(&records) < records.len() {
            return Err(format!("input: Windows blocked releasing {}", names.join(", ")));
        }
        Ok(names)
    }
}

/// `name` as a web address to open, or None: http(s) addresses as they are,
/// and a bare host with a dot and no spaces ("youtube.com/results?…").
fn web_address(name: &str) -> Option<String> {
    let n = name.trim();
    let lower = n.to_ascii_lowercase();
    if lower.starts_with("mailto:") {
        // A new mail with recipient, subject and text filled in, in the
        // default mail app (Live typed the address into the text, 18.12.2026).
        return (!n.contains(char::is_whitespace)).then(|| format!("mailto:{}", &n[7..]));
    }
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return (!n.contains(char::is_whitespace)).then(|| n.to_string());
    }
    let host = lower.split(['/', '?']).next().unwrap_or_default();
    let looks_like_host = host.contains('.')
        && !host.ends_with(".exe")
        && !host.ends_with(".lnk")
        && host
            .split('.')
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        && host
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()));
    (looks_like_host && !n.contains(char::is_whitespace)).then(|| format!("https://{n}"))
}

#[cfg(test)]
mod web_address_tests {
    use super::web_address;

    #[test]
    fn addresses_open_in_the_browser_and_programs_do_not() {
        assert_eq!(
            web_address("https://www.youtube.com/results?search_query=coldplay+yellow").as_deref(),
            Some("https://www.youtube.com/results?search_query=coldplay+yellow")
        );
        assert_eq!(web_address("youtube.com").as_deref(), Some("https://youtube.com"));
        assert_eq!(
            web_address("mailto:a@example.com?subject=Test&body=Hallo%20du").as_deref(),
            Some("mailto:a@example.com?subject=Test&body=Hallo%20du")
        );
        assert_eq!(web_address("mailto:a@example.com?subject=zwei Wörter"), None);
        assert_eq!(
            web_address("www.wetter.de/bremen").as_deref(),
            Some("https://www.wetter.de/bremen")
        );
        for app in [
            "Rechner",
            "chrome",
            "notepad.exe",
            "Microsoft Edge",
            "Outlook",
            "app.lnk",
            "1.5",
            "C:\\x\\a.exe",
        ] {
            assert_eq!(web_address(app), None, "{app}");
        }
    }
}
