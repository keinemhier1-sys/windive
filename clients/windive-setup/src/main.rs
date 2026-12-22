//! Windive-Setup.exe: one file to hand on. It carries the whole Windive
//! (app, brain, Python) as a .tar.gz, unpacks it with the tar.exe that
//! Windows 10 and 11 bring along into %LOCALAPPDATA%\Programs\Windive, and
//! lets the new windive.exe register itself (`--register`: Start menu,
//! "Apps & Features", autostart). Per user, no administrator, no download.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod win {
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::Duration;

    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{PCWSTR, w};

    static PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.tgz"));

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn message(text: &str, flags: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
        let t = wide(text);
        // SAFETY: NUL-terminated strings; no owner window.
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(t.as_ptr()),
                w!("Windive einrichten"),
                flags | MB_SETFOREGROUND,
            )
        }
    }

    trait NoWindow {
        fn hidden(&mut self) -> &mut Self;
    }

    impl NoWindow for Command {
        fn hidden(&mut self) -> &mut Self {
            use std::os::windows::process::CommandExt;
            self.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        }
    }

    /// A small "please wait" window while tar works (it takes a while for
    /// the Python inside); its messages are pumped so it stays drawn.
    fn wait_window() -> HWND {
        // SAFETY: a plain STATIC window on this thread.
        unsafe {
            let text = w!("Windive wird installiert …\n\nDas dauert etwa eine halbe Minute.");
            let h = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_DLGMODALFRAME,
                w!("STATIC"),
                text,
                WS_POPUP | WS_BORDER | WS_VISIBLE | WINDOW_STYLE(0x1 /* SS_CENTER */),
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
            .unwrap_or_default();
            let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let (w, hh) = (sw / 5, sh / 8);
            let _ = SetWindowPos(h, None, (sw - w) / 2, (sh - hh) / 2, w, hh, SWP_NOZORDER);
            h
        }
    }

    fn pump() {
        // SAFETY: standard message pump on this thread.
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }

    fn run_pumping(cmd: &mut Command) -> Result<bool, String> {
        let mut child = cmd.hidden().spawn().map_err(|e| e.to_string())?;
        loop {
            pump();
            if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
                return Ok(s.success());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn target() -> Option<PathBuf> {
        let local = std::env::var_os("LOCALAPPDATA")?;
        Some(Path::new(&local).join("Programs").join("Windive"))
    }

    /// End every process whose program lies under `dir` and wait for it.
    /// Windive's Python (brain, wake word) can outlive the app for a moment
    /// and holds its DLLs: tar then failed on 11 files and the whole setup
    /// with it (19.12.2026).
    fn close_all_in(dir: &Path) {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::ProcessStatus::EnumProcesses;
        use windows::Win32::System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
            QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
        };
        let root = format!("{}\\", dir.display()).to_lowercase();
        let mut pids = vec![0u32; 8192];
        let mut bytes = 0u32;
        // SAFETY: buffers with their real sizes; every handle is closed.
        unsafe {
            if EnumProcesses(pids.as_mut_ptr(), (pids.len() * 4) as u32, &mut bytes).is_err() {
                return;
            }
            for pid in &pids[..bytes as usize / 4] {
                if *pid == std::process::id() {
                    continue;
                }
                let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE;
                let Ok(h) = OpenProcess(access, false, *pid) else {
                    continue;
                };
                let mut name = [0u16; 1024];
                let mut len = name.len() as u32;
                if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(name.as_mut_ptr()), &mut len)
                    .is_ok()
                    && String::from_utf16_lossy(&name[..len as usize])
                        .to_lowercase()
                        .starts_with(&root)
                {
                    let _ = TerminateProcess(h, 1);
                    let _ = WaitForSingleObject(h, 5000);
                }
                let _ = CloseHandle(h);
            }
        }
    }

    pub fn main() -> i32 {
        if PAYLOAD.is_empty() {
            message(
                "Dieses Setup ist leer gebaut. Bitte mit build-installer.ps1 bauen.",
                MB_OK | MB_ICONERROR,
            );
            return 2;
        }
        let Some(dir) = target() else { return 1 };
        let ask = format!(
            "Windive installieren?\n\nOrdner: {}\n\nOhne Administratorrechte, nur für dich. Windive startet danach \
             und auf Wunsch mit Windows.",
            dir.display()
        );
        // "Nein" vorgewählt und kein Vordergrund-Zwang: eine Eingabetaste,
        // die gerade für ein anderes Fenster gedacht war, installiert nicht.
        let t = wide(&ask);
        // SAFETY: NUL-terminated strings; no owner window.
        let answer = unsafe {
            MessageBoxW(
                None,
                PCWSTR(t.as_ptr()),
                w!("Windive einrichten"),
                MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
            )
        };
        if answer != IDYES {
            return 1;
        }
        // A running Windive holds its exe: close it (the brain goes with it).
        // SAFETY: plain query by class name and a close request.
        unsafe {
            if let Ok(h) = FindWindowW(w!("WindiveMain"), PCWSTR::null())
                && !h.0.is_null()
            {
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                std::thread::sleep(Duration::from_millis(800));
            }
        }
        let _ = Command::new("taskkill.exe")
            .args(["/F", "/IM", "windive.exe"])
            .hidden()
            .status();
        let tmp = std::env::temp_dir().join(format!("windive-setup-{}.tgz", std::process::id()));
        if let Err(e) = std::fs::write(&tmp, PAYLOAD) {
            message(&format!("Konnte nicht entpacken: {e}"), MB_OK | MB_ICONERROR);
            return 1;
        }
        // The old app, brain and Python go first: two Python versions in one
        // folder kept the wake word from loading (22.12.2026).
        close_all_in(&dir);
        let _ = std::fs::remove_dir_all(dir.join("bin"));
        let _ = std::fs::remove_dir_all(dir.join("brain"));
        let _ = std::fs::create_dir_all(&dir);
        let wait = wait_window();
        let tar = Path::new(&std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
            .join("System32")
            .join("tar.exe");
        let mut ok = Ok(false);
        for _ in 0..3 {
            // A virus scanner may hold a fresh file for a moment: once more.
            close_all_in(&dir);
            ok = run_pumping(Command::new(&tar).arg("-xzf").arg(&tmp).arg("-C").arg(&dir));
            if ok == Ok(true) {
                break;
            }
            std::thread::sleep(Duration::from_millis(1500));
        }
        let _ = std::fs::remove_file(&tmp);
        let exe = dir.join("bin").join("windive.exe");
        let registered =
            ok == Ok(true) && exe.is_file() && run_pumping(Command::new(&exe).arg("--register")) == Ok(true);
        // SAFETY: closing our own window.
        unsafe {
            let _ = DestroyWindow(wait);
        }
        if !registered {
            message(
                &format!(
                    "Die Installation ist fehlgeschlagen ({ok:?}).\n\nMeist hält noch ein Programm eine Datei fest. \
                     Bitte das Setup noch einmal starten; hilft das nicht, den PC neu starten.\n\nOrdner: {}",
                    dir.display()
                ),
                MB_OK | MB_ICONERROR,
            );
            return 1;
        }
        let _ = Command::new(&exe).spawn();
        message(
            "Windive ist installiert und läuft.\n\nDas Symbol sitzt unten rechts im Infobereich (evtl. unter dem \
             Pfeil ^), Windi auf dem Auftragsfenster.\nSprechen: rechte Strg-Taste halten. Tippen: Strg+Leertaste.\n\
             Entfernen: Einstellungen › Apps › Windive.",
            MB_OK | MB_ICONINFORMATION,
        );
        0
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn a_running_program_in_the_folder_is_ended_and_its_file_freed() {
            let dir = std::env::temp_dir().join(format!("windive-setup-test-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let exe = dir.join("ping.exe");
            std::fs::copy("C:\\Windows\\System32\\ping.exe", &exe).unwrap();
            let mut child = std::process::Command::new(&exe)
                .args(["-n", "30", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            assert!(std::fs::remove_file(&exe).is_err(), "a running exe is locked");
            super::close_all_in(&dir);
            assert!(child.try_wait().unwrap().is_some());
            std::fs::remove_file(&exe).unwrap();
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

#[cfg(windows)]
fn main() {
    std::process::exit(win::main());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windive-Setup runs on Windows only.");
    std::process::exit(2);
}
