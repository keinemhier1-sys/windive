//! Apps by name, for Windive: which app is in front, start one, bring a
//! minimized one back. The session binds to one app at a time (Private
//! mode), and Background mode has nothing to act in without that binding,
//! so the tray app picks the target here before a task starts.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsIconic, IsWindowVisible, PostMessageW, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow,
    ShowWindow, WM_CLOSE,
};
use windows::core::{HSTRING, PCWSTR};

use super::probe;
use crate::winlist;

/// The executable's file stem (`chrome` for `...\chrome.exe`).
pub fn stem(image_path: &str) -> String {
    let file = image_path.rsplit(['\\', '/']).next().unwrap_or(image_path);
    file.strip_suffix(".exe")
        .or_else(|| file.strip_suffix(".EXE"))
        .unwrap_or(file)
        .to_string()
}

/// The app that owns `h` (a Store app's frame resolves to the app inside).
fn app_of(h: HWND) -> Option<(u32, String)> {
    if h.0.is_null() {
        return None;
    }
    let (pid, _) = probe::owner_of(h);
    let image = probe::image_path(pid)?;
    Some((pid, stem(&image)))
}

/// Shell and desktop windows are no app to work in.
fn is_shell(stem: &str) -> bool {
    // ShellHost: Windows 11's quick settings and notification flyouts; it
    // was in front when Windive was called and became the "target".
    [
        "explorer",
        "ShellExperienceHost",
        "StartMenuExperienceHost",
        "SearchHost",
        "SearchApp",
        "ShellHost",
        "LockApp",
        "TextInputHost",
    ]
    .iter()
    .any(|s| s.eq_ignore_ascii_case(stem))
}

/// The app in front, unless it is this process or the shell. Its stem is
/// what `--private` takes.
pub fn foreground_app() -> Option<String> {
    // SAFETY: plain query.
    let h = unsafe { GetForegroundWindow() };
    let (pid, stem) = app_of(h)?;
    (pid != std::process::id() && !is_shell(&stem) && workable(h)).then_some(stem)
}

/// Large enough to work in. A printer monitor's invisible 30x30 window took
/// the front on the desktop, became the target, and every task saw nothing
/// but a black square (19.12.2026).
fn workable(h: HWND) -> bool {
    let mut r = windows::Win32::Foundation::RECT::default();
    // SAFETY: plain query with a valid out-pointer; a closed window fails.
    let ok = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(h, &mut r) }.is_ok();
    ok && workable_size(r.right - r.left, r.bottom - r.top)
}

fn workable_size(w: i32, h: i32) -> bool {
    w >= 120 && h >= 80
}

/// The last window in front that is not this app's own, as the app noted it.
static LAST_FRONT: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub fn note_front(raw: isize) {
    LAST_FRONT.store(raw, std::sync::atomic::Ordering::Relaxed);
}

/// The process of the window the user works in, for a session without a
/// target: the window in front or, while this app's own panel is in front (a
/// typed request), the one noted before it, else the topmost other one. None on the desktop, the taskbar and
/// the shell's flyouts; a File Explorer folder counts.
pub fn front_pid() -> Option<u32> {
    let me = std::process::id();
    // SAFETY: plain query.
    let h = unsafe { GetForegroundWindow() };
    let app = |h: HWND| {
        let (pid, stem) = app_of(h)?;
        let folder = matches!(probe::class_name(h).as_str(), "CabinetWClass" | "ExploreWClass");
        (pid != me && (folder || !is_shell(&stem)) && workable(h)).then_some(pid)
    };
    if probe::pid_of(h) != me {
        return app(h);
    }
    let last = probe::hwnd(LAST_FRONT.load(std::sync::atomic::Ordering::Relaxed));
    // SAFETY: plain queries; a closed window answers false.
    if !last.0.is_null() && unsafe { IsWindowVisible(last).as_bool() && !IsIconic(last).as_bool() } {
        return app(last);
    }
    // Overlays that always lie on top (no title, or a tool window) are no
    // app the user works in.
    probe::windows()
        .into_iter()
        .filter(|(raw, _)| !probe::raw_window(probe::hwnd(*raw)).tool && !probe::title(*raw).trim().is_empty())
        .find_map(|(raw, _)| app(probe::hwnd(raw)))
}

/// Restore every minimized top-level window of `name`; capture never sees a
/// minimized window ("no visible window"). Returns whether one was restored.
pub fn restore(name: &str) -> bool {
    let mut any = false;
    for w in probe::raw_windows() {
        let h = probe::hwnd(w.hwnd);
        // SAFETY: plain queries and ShowWindow on a live top-level window.
        unsafe {
            if !IsIconic(h).as_bool() {
                continue;
            }
            if probe::image_path(probe::pid_of(h)).is_some_and(|p| winlist::exe_matches(&p, name)) {
                let _ = ShowWindow(h, SW_RESTORE);
                any = true;
            }
        }
    }
    any
}

/// Whether `name` has a window that capture can see.
pub fn visible(name: &str) -> bool {
    super::find_target(name).is_ok()
}

/// The program of a visible window titled exactly `name`.
fn titled(name: &str) -> Option<String> {
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindowVisible};
    let w: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: a NUL-terminated title that outlives the call; plain queries.
    let h = unsafe {
        FindWindowW(None, windows::core::PCWSTR(w.as_ptr()))
            .ok()
            .filter(|h| IsWindowVisible(*h).as_bool())
    }?;
    app_of(h).map(|(_, stem)| stem)
}

/// Start menu shortcuts whose name contains `name` ("Rechner", "Word").
fn start_menu_links(name: &str) -> Vec<PathBuf> {
    let want = name.to_lowercase();
    let mut roots = Vec::new();
    if let Ok(p) = std::env::var("ProgramData") {
        roots.push(Path::new(&p).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(p) = std::env::var("APPDATA") {
        roots.push(Path::new(&p).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    let mut found = Vec::new();
    let mut stack = roots;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
                && p.file_stem()
                    .is_some_and(|s| s.to_string_lossy().to_lowercase().contains(&want))
            {
                found.push(p);
            }
        }
    }
    // The closest name first: "Chrome" before "Chrome Remote Desktop".
    found.sort_by_key(|p| p.file_stem().map(|s| s.len()).unwrap_or(usize::MAX));
    found
}

fn shell_open(what: &str) -> bool {
    shell_open_with(what, None)
}

fn shell_open_with(what: &str, args: Option<&str>) -> bool {
    let args = args.map(HSTRING::from);
    // SAFETY: valid wide strings for the call; no parent window.
    let r = unsafe {
        ShellExecuteW(
            None,
            &HSTRING::from("open"),
            &HSTRING::from(what),
            args.as_ref().map(|a| PCWSTR(a.as_ptr())).unwrap_or(PCWSTR::null()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute returns a value above 32 on success.
    r.0 as isize > 32
}

/// Windows' own folders: how they are called, and whether the bare name is
/// enough ("Öffne Downloads") or "Ordner" must be said ("Öffne Musik" may
/// mean a player).
const FOLDERS: [(&str, &str, bool); 20] = [
    ("downloads", "shell:Downloads", true),
    ("download", "shell:Downloads", false),
    ("dokumente", "shell:Personal", true),
    ("eigene dokumente", "shell:Personal", true),
    ("eigene dateien", "shell:Personal", true),
    ("bilder", "shell:My Pictures", false),
    ("eigene bilder", "shell:My Pictures", true),
    ("musik", "shell:My Music", false),
    ("videos", "shell:My Video", false),
    ("desktop", "shell:Desktop", false),
    ("schreibtisch", "shell:Desktop", false),
    ("papierkorb", "shell:RecycleBinFolder", true),
    ("explorer", "shell:MyComputerFolder", true),
    ("datei-explorer", "shell:MyComputerFolder", true),
    ("datei explorer", "shell:MyComputerFolder", true),
    ("dateiexplorer", "shell:MyComputerFolder", true),
    ("windows explorer", "shell:MyComputerFolder", true),
    ("dateimanager", "shell:MyComputerFolder", true),
    ("dieser pc", "shell:MyComputerFolder", true),
    ("arbeitsplatz", "shell:MyComputerFolder", true),
];

/// What to open for a folder by name: "Downloads", "Ordner Rechnungen",
/// "Downloads-Ordner". A folder of the user's own must be called one, and is
/// looked for by its exact name where people keep them.
fn folder(name: &str) -> Option<String> {
    let low = name.trim().trim_matches('"').to_lowercase();
    let bare = ["ordner ", "verzeichnis "]
        .iter()
        .find_map(|p| low.strip_prefix(p))
        .or_else(|| low.strip_suffix("ordner").map(|n| n.trim_end_matches(['-', ' '])));
    let said = bare.unwrap_or(&low).trim();
    if let Some((_, path, _)) = FOLDERS
        .iter()
        .find(|(n, _, alone)| *n == said && (*alone || bare.is_some()))
    {
        return Some((*path).to_string());
    }
    let said = bare?.trim().to_string();
    let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
    ["Desktop", "Documents", "Downloads", "Pictures", ""]
        .iter()
        .filter_map(|d| std::fs::read_dir(home.join(d)).ok())
        .flat_map(|entries| entries.flatten())
        .find(|e| e.file_name().to_string_lossy().to_lowercase() == said && e.path().is_dir())
        .map(|e| e.path().to_string_lossy().into_owned())
}

/// Opens a folder window and waits for it. Explorer owns the desktop and
/// the taskbar too, so its process being there says nothing: the window in
/// front must be a folder's.
fn open_folder(path: &str, name: &str, wait: Duration) -> Result<String, String> {
    if !shell_open(path) {
        return Err(format!("{name} ließ sich nicht öffnen"));
    }
    let start = Instant::now();
    while start.elapsed() < wait {
        std::thread::sleep(Duration::from_millis(200));
        // SAFETY: plain query.
        let front = unsafe { GetForegroundWindow() };
        if probe::class_name(front) == "CabinetWClass" {
            return Ok("explorer".into());
        }
    }
    Err(format!("{name} wurde geöffnet, kam aber nicht nach vorn"))
}

/// German names of Windows' own programs and their executables.
const SYSTEM_APPS: [(&str, &str); 7] = [
    ("editor", "notepad"),
    ("texteditor", "notepad"),
    ("notizblock", "notepad"),
    ("task-manager", "taskmgr"),
    ("taskmanager", "taskmgr"),
    ("task manager", "taskmgr"),
    ("eingabeaufforderung", "cmd"),
];

/// Whether a start menu entry is called exactly `name`.
fn same_name(link: &Path, name: &str) -> bool {
    link.file_stem()
        .is_some_and(|s| s.to_string_lossy().to_lowercase() == name.to_lowercase())
}

/// Open `name` and return the stem of the app that came to the front, to
/// bind the session to. An app that is already open is brought forward.
/// Otherwise ShellExecute tries the name itself (App Paths: chrome, msedge,
/// notepad, calc, winword ...), then a Start menu shortcut whose name
/// contains it.
/// Whether `name` is an app Windive could open, without opening it: a
/// running window, a Start-menu entry or a program on PATH.
/// "Microsoft Outlook", "Microsoft Word": the start menu says "Outlook
/// (classic)", "Word" (17.12.2026: "Öffne Microsoft Outlook" went to the
/// model, "Öffne Outlook" worked).
fn plain(name: &str) -> &str {
    let name = name.trim().trim_matches('"');
    // What Windows itself calls them in German: "Öffne den Editor" found
    // "Registry Editor" in the start menu and opened that (19.12.2026).
    if let Some((_, exe)) = SYSTEM_APPS.iter().find(|(said, _)| name.to_lowercase() == *said) {
        return exe;
    }
    const PREFIX: &str = "microsoft ";
    let has = name.len() > PREFIX.len()
        && name.is_char_boundary(PREFIX.len())
        && name[..PREFIX.len()].eq_ignore_ascii_case(PREFIX);
    if has && super::find_target(name).is_err() && start_menu_links(name).is_empty() {
        name[PREFIX.len()..].trim()
    } else {
        name
    }
}

pub fn known(name: &str) -> bool {
    let name = plain(name);
    if name.is_empty() {
        return false;
    }
    if folder(name).is_some() || super::find_target(name).is_ok() || !start_menu_links(name).is_empty() {
        return true;
    }
    if store_app_id(name, false).is_some() {
        return true;
    }
    let exe = if name.to_lowercase().ends_with(".exe") {
        name.to_string()
    } else {
        format!("{name}.exe")
    };
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(&exe).is_file()))
}

/// Store apps (Rechner, Fotos, Uhr, Kamera ...) have no shortcut in the
/// Start-menu folders; Windows lists them only as start apps. "Öffne den
/// Rechner" failed with "weder als Programm noch im Startmenü" (17.12.2026).
/// Asks PowerShell's Get-StartApps for the first app whose name contains
/// `name`, exact names first (`exact`: only those): slow (about a second), so only as the last try.
fn store_app_id(name: &str, exact: bool) -> Option<String> {
    let clean: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '.')
        .collect();
    let clean = clean.trim();
    if clean.len() < 2 {
        return None;
    }
    let script = format!(
        "$a = @(Get-StartApps); $m = @($a | Where-Object {{ $_.Name -eq '{clean}' }}); if (-not {}) {{ $m += @($a | Where-Object {{ $_.Name -like '*{clean}*' }}) }}; if ($m) {{ $m[0].AppID }}",
        if exact { "$true" } else { "$false" }
    );
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok()?;
    let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!id.is_empty() && !id.contains('\n')).then_some(id)
}

pub fn open(name: &str, wait: Duration) -> Result<String, String> {
    let name = plain(name);
    if name.is_empty() {
        return Err("kein Programmname".into());
    }
    if let Some(path) = folder(name) {
        return open_folder(&path, name, wait);
    }
    if let Ok(t) = super::find_target(name).or_else(|_| {
        restore(name);
        super::find_target(name)
    }) {
        bring_forward(t.pid);
        return Ok(stem(&probe::image_path(t.pid).unwrap_or_else(|| name.into())));
    }
    // SAFETY: plain query.
    let before = unsafe { GetForegroundWindow() };
    // The exact name everywhere before one that only contains it.
    let links = start_menu_links(name);
    let link = |exact: bool| {
        links
            .iter()
            .find(|l| !exact || same_name(l, name))
            .is_some_and(|l| shell_open(&l.to_string_lossy()))
    };
    let store =
        |exact: bool| store_app_id(name, exact).is_some_and(|id| shell_open(&format!("shell:AppsFolder\\{id}")));
    let launched = shell_open(name) || link(true) || (!links.is_empty() && store(true)) || link(false) || store(false);
    if !launched {
        return Err(format!("„{name}“ wurde weder als Programm noch im Startmenü gefunden"));
    }
    // The new app's window comes to the front; take whichever app that is
    // (a launcher may hand over to another process, Store apps run in a frame).
    let start = Instant::now();
    while start.elapsed() < wait {
        std::thread::sleep(Duration::from_millis(250));
        // SAFETY: plain query.
        let now = unsafe { GetForegroundWindow() };
        if now != before
            && let Some((pid, stem)) = app_of(now)
            && pid != std::process::id()
            && !is_shell(&stem)
            && visible(&stem)
        {
            return Ok(stem);
        }
        if visible(name) {
            return Ok(name.to_string());
        }
        // The same app was in front before, or its program is called
        // otherwise (WhatsApp.Root): a window with that very title.
        if let Some(stem) = titled(name) {
            return Ok(stem);
        }
    }
    Err(format!("„{name}“ wurde gestartet, zeigte aber kein Fenster"))
}

/// Open a web address: in `browser` (an executable stem such as chrome,
/// which opens it as a new tab), else in the default browser.
pub fn open_url(url: &str, browser: Option<&str>) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:")) {
        return Err(format!("keine Webadresse: {url}"));
    }
    // A new mail goes to classic Outlook when it is installed (App Paths;
    // ShellExecute fails without it): the mailto handler may be the new
    // Outlook, never set up, which showed its welcome screen (18.12.2026).
    if let Some(rest) = url.strip_prefix("mailto:")
        && shell_open_with("outlook.exe", Some(&outlook_new_mail_args(rest)))
    {
        return Ok(());
    }
    let done = browser.is_some_and(|b| shell_open_with(b, Some(url))) || shell_open(url);
    if done {
        Ok(())
    } else {
        Err(format!("{url} ließ sich nicht öffnen"))
    }
}

/// The title of the window in front.
pub fn front_title() -> String {
    // SAFETY: plain query.
    probe::title(unsafe { GetForegroundWindow() }.0 as isize)
}

/// Bring the topmost window of `name` to the front (Drive mode types only
/// into the app in front). Returns whether one was found.
pub fn focus(name: &str) -> bool {
    // One of its windows is in front already (a new mail over Outlook's main
    // window): leave it there. Restoring and raising the first window put
    // the main window over the draft, and the click for Send landed on the
    // inbox (18.12.2026).
    if let Ok(t) = super::find_target(name)
        // SAFETY: plain queries on the foreground window.
        && probe::pid_of(unsafe { GetForegroundWindow() }) == t.pid
    {
        return true;
    }
    restore(name);
    match super::find_target(name) {
        Ok(t) => {
            bring_forward(t.pid);
            true
        }
        Err(_) => false,
    }
}

/// Close the app `name` as its close button does (WM_CLOSE to each visible
/// window): it may still ask to save. Returns whether a window was found.
/// "Schließe Outlook" went to the model, which asked for Alt+F4 three times
/// (17.12.2026).
pub fn close(name: &str) -> bool {
    if let Some(done) = close_folder(name) {
        return done;
    }
    let name = plain(name);
    let Ok(t) = super::find_target(name) else { return false };
    let mut any = false;
    for w in probe::raw_windows() {
        let h = probe::hwnd(w.hwnd);
        if probe::pid_of(h) == t.pid && w.visible {
            // SAFETY: posting to a live window of that app; failure is harmless.
            any |= unsafe { PostMessageW(Some(h), WM_CLOSE, Default::default(), Default::default()) }.is_ok();
        }
    }
    any
}

/// Folder windows by their name: "Papierkorb", "Ordner Downloads"; "Explorer"
/// is all of them, "Ordner" the topmost. They belong to the Explorer, as do
/// the desktop and the taskbar, so closing by process must never reach it.
/// None when the name is no folder window's.
fn close_folder(name: &str) -> Option<bool> {
    let want = folder_said(name);
    let open: Vec<(HWND, String)> = probe::raw_windows()
        .into_iter()
        .filter(|w| w.visible)
        .map(|w| probe::hwnd(w.hwnd))
        .filter(|h| matches!(probe::class_name(*h).as_str(), "CabinetWClass" | "ExploreWClass"))
        .map(|h| (h, folder_title(&probe::title(h.0 as isize))))
        .collect();
    let all = matches!(
        want.as_str(),
        "explorer" | "datei-explorer" | "dateiexplorer" | "dateimanager"
    );
    let hit: Vec<HWND> = if want.is_empty() {
        open.iter().take(1).map(|(h, _)| *h).collect()
    } else {
        open.iter()
            .filter(|(_, t)| all || *t == want)
            .map(|(h, _)| *h)
            .collect()
    };
    if hit.is_empty() {
        return (all || want.is_empty()).then_some(false);
    }
    let mut any = false;
    for h in hit {
        // SAFETY: posting to a live folder window; failure is harmless.
        any |= unsafe { PostMessageW(Some(h), WM_CLOSE, Default::default(), Default::default()) }.is_ok();
    }
    Some(any)
}

/// "Ordner Downloads", "Downloads-Ordner" -> "downloads"; "Ordner" -> "".
fn folder_said(name: &str) -> String {
    let low = name.trim().trim_matches('"').to_lowercase();
    let bare = low.strip_prefix("ordner").or_else(|| low.strip_suffix("ordner"));
    bare.unwrap_or(&low).trim_matches(['-', ' ']).to_string()
}

/// The folder in a window title: "Papierkorb – Explorer" -> "papierkorb".
fn folder_title(title: &str) -> String {
    let low = title.to_lowercase();
    [" – ", " - "]
        .iter()
        .find_map(|sep| {
            low.rsplit_once(sep)
                .filter(|(_, app)| app.contains("explorer"))
                .map(|(t, _)| t)
        })
        .unwrap_or(&low)
        .trim()
        .to_string()
}

pub(crate) fn bring_forward(pid: u32) {
    for w in probe::raw_windows() {
        let h = probe::hwnd(w.hwnd);
        if probe::pid_of(h) == pid && w.visible {
            // SAFETY: plain calls on a live window; failure is harmless.
            unsafe {
                if IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                let _ = SetForegroundWindow(h);
            }
            return;
        }
    }
}

#[cfg(test)]
mod tests {

    /// Needs a Windows with the Calculator app: cargo test -- --ignored
    #[test]
    #[ignore]
    fn the_calculator_is_found_as_a_start_app() {
        assert!(super::store_app_id("Rechner", false).is_some_and(|id| id.contains("WindowsCalculator")));
        assert!(super::store_app_id("Gibtsnichtxyz", false).is_none());
    }

    use super::*;

    #[test]
    fn a_tiny_helper_window_is_no_target() {
        assert!(!workable_size(30, 30));
        assert!(workable_size(320, 240));
    }

    #[test]
    fn folder_windows_are_closed_by_name() {
        assert_eq!(folder_said("Papierkorb"), "papierkorb");
        assert_eq!(folder_said("Ordner Downloads"), "downloads");
        assert_eq!(folder_said("Downloads-Ordner"), "downloads");
        assert_eq!(folder_said("Ordner"), "");
        assert_eq!(folder_title("Papierkorb – Explorer"), "papierkorb");
        assert_eq!(folder_title("Papierkorb - Datei-Explorer"), "papierkorb");
        assert_eq!(folder_title("Papierkorb"), "papierkorb");
        assert_eq!(folder_title("A - B – Explorer"), "a - b");
    }

    #[test]
    fn folders_are_opened_by_name() {
        assert_eq!(folder("Ordner Downloads").as_deref(), Some("shell:Downloads"));
        assert_eq!(folder("Download-Ordner").as_deref(), Some("shell:Downloads"));
        assert_eq!(folder("Explorer").as_deref(), Some("shell:MyComputerFolder"));
        assert_eq!(folder("Ordner Musik").as_deref(), Some("shell:My Music"));
        assert_eq!(folder("Musik"), None);
        assert_eq!(folder("Outlook"), None);
        assert_eq!(folder("Ordner Gibtsnichtxyz"), None);
    }

    #[test]
    fn the_editor_is_notepad_and_not_the_registry_editor() {
        assert_eq!(plain("Editor"), "notepad");
        assert_eq!(plain(" \"Task-Manager\" "), "taskmgr");
        assert!(same_name(Path::new(r"C:\x\Word.lnk"), "word"));
        assert!(!same_name(Path::new(r"C:\x\Registry Editor.lnk"), "editor"));
    }

    #[test]
    fn stem_drops_folder_and_exe() {
        assert_eq!(stem(r"C:\Program Files\Google\Chrome\Application\chrome.exe"), "chrome");
        assert_eq!(stem("NOTEPAD.EXE"), "NOTEPAD");
        assert_eq!(stem("calc"), "calc");
    }

    #[test]
    fn the_shell_is_no_target() {
        assert!(is_shell("explorer"));
        assert!(is_shell("SearchHost"));
        assert!(!is_shell("chrome"));
    }
}

/// Classic Outlook's command line for a new mail from the part of a mailto
/// address after "mailto:": `/c ipm.note /m "to?subject=..&body=.."` (with
/// "&" after the address it put everything into the To line).
fn outlook_new_mail_args(rest: &str) -> String {
    format!("/c ipm.note /m \"{}\"", rest.replace('"', "%22"))
}

#[cfg(test)]
mod outlook_tests {
    #[test]
    fn a_mailto_becomes_outlooks_new_mail_switch() {
        assert_eq!(
            super::outlook_new_mail_args("a@example.com?subject=Test&body=Hallo%20du"),
            "/c ipm.note /m \"a@example.com?subject=Test&body=Hallo%20du\""
        );
    }
}
