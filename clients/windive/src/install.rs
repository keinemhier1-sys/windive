//! Windive as an installed app: `--register` (run by Windive-Setup.exe
//! after unpacking) adds the Start menu entry, the "Apps & Features" entry
//! and the autostart; `--uninstall` (from "Apps & Features") takes them away
//! again and deletes the install folder. Everything is per user (HKCU, the
//! user's Start menu, %LOCALAPPDATA%\Programs): no administrator needed.
//! The keys in the Windows vault and the settings stay unless the user asks.

use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RegDeleteTreeW, RegSetKeyValueW};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO, MessageBoxW, PostMessageW, WM_CLOSE,
};
use windows::core::{PCWSTR, w};

const UNINSTALL: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Windive");

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// `<install>\bin\windive.exe` -> `<install>`.
fn install_dir(exe: &Path) -> Option<PathBuf> {
    let bin = exe.parent()?;
    (bin.file_name()?.to_string_lossy().eq_ignore_ascii_case("bin")).then(|| bin.parent().map(Path::to_path_buf))?
}

fn shortcut() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(Path::new(&appdata).join(r"Microsoft\Windows\Start Menu\Programs\Windive.lnk"))
}

fn set_string(name: PCWSTR, value: &str) {
    let v = wide(value);
    // SAFETY: a NUL-terminated UTF-16 value of the given size under the
    // user's own uninstall key.
    unsafe {
        let _ = RegSetKeyValueW(
            HKEY_CURRENT_USER,
            UNINSTALL,
            name,
            REG_SZ.0,
            Some(v.as_ptr() as *const _),
            (v.len() * 2) as u32,
        );
    }
}

fn set_dword(name: PCWSTR, value: u32) {
    // SAFETY: a u32 value under the user's own uninstall key.
    unsafe {
        let _ = RegSetKeyValueW(
            HKEY_CURRENT_USER,
            UNINSTALL,
            name,
            REG_DWORD.0,
            Some(&value as *const u32 as *const _),
            4,
        );
    }
}

/// A Start menu shortcut through the Windows Script Host, which every
/// Windows has; COM's IShellLink by hand would be four times the code.
fn make_shortcut(lnk: &Path, exe: &Path) {
    let ps = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';\
         $s.Description='Windive: sprechen oder tippen, Windive klickt';$s.Save()",
        lnk.display().to_string().replace('\'', "''"),
        exe.display().to_string().replace('\'', "''"),
        exe.parent().unwrap_or(exe).display().to_string().replace('\'', "''"),
    );
    let _ = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &ps,
        ])
        .creation_flags_no_window()
        .status();
}

trait NoWindow {
    fn creation_flags_no_window(&mut self) -> &mut Self;
}

impl NoWindow for Command {
    fn creation_flags_no_window(&mut self) -> &mut Self {
        use std::os::windows::process::CommandExt;
        self.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
    }
}

fn folder_size_kb(dir: &Path) -> u64 {
    fn walk(d: &Path) -> u64 {
        std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| match e.metadata() {
                Ok(m) if m.is_dir() => walk(&e.path()),
                Ok(m) => m.len(),
                Err(_) => 0,
            })
            .sum()
    }
    walk(dir) / 1024
}

/// `windive --register`: after Windive-Setup.exe unpacked the files.
pub fn register() -> i32 {
    let Ok(exe) = std::env::current_exe() else { return 1 };
    let Some(dir) = install_dir(&exe) else { return 1 };
    if let Some(lnk) = shortcut() {
        make_shortcut(&lnk, &exe);
    }
    set_string(w!("DisplayName"), "Windive");
    set_string(w!("DisplayVersion"), env!("CARGO_PKG_VERSION"));
    set_string(w!("Publisher"), "Windive");
    set_string(w!("DisplayIcon"), &exe.display().to_string());
    set_string(w!("InstallLocation"), &dir.display().to_string());
    set_string(w!("UninstallString"), &format!("\"{}\" --uninstall", exe.display()));
    set_dword(w!("NoModify"), 1);
    set_dword(w!("NoRepair"), 1);
    set_dword(w!("EstimatedSize"), folder_size_kb(&dir).min(u32::MAX as u64) as u32);
    let _ = crate::settings::set_autostart(true);
    0
}

/// `windive --uninstall`: asked first; the keys stay in the vault unless
/// the user says to delete them too.
pub fn uninstall() -> i32 {
    let Ok(exe) = std::env::current_exe() else { return 1 };
    let Some(dir) = install_dir(&exe) else {
        // SAFETY: NUL-terminated strings; no owner window.
        unsafe {
            MessageBoxW(
                None,
                w!("Diese Windive-Kopie ist nicht installiert."),
                w!("Windive"),
                MB_OK | MB_ICONINFORMATION,
            );
        }
        return 1;
    };
    // SAFETY: NUL-terminated strings; no owner window.
    let sure = unsafe {
        MessageBoxW(
            None,
            w!("Windive wirklich entfernen?\n\nStartmenü-Eintrag, Autostart und Programmordner werden gelöscht."),
            w!("Windive entfernen"),
            MB_YESNO | MB_ICONQUESTION,
        )
    };
    if sure != IDYES {
        return 1;
    }
    // SAFETY: NUL-terminated strings; no owner window.
    let keys = unsafe {
        MessageBoxW(
            None,
            w!(
                "Auch die gespeicherten Schlüssel (Windows-Tresor) und Einstellungen löschen?\n\nNein: sie bleiben für eine spätere Installation."
            ),
            w!("Windive entfernen"),
            MB_YESNO | MB_ICONQUESTION,
        )
    } == IDYES;
    // The running Windive closes first (its brain goes with it).
    // SAFETY: plain query by class name and a close request.
    unsafe {
        if let Ok(h) = FindWindowW(w!("WindiveMain"), PCWSTR::null())
            && !h.0.is_null()
        {
            let _ = PostMessageW(Some(h), WM_CLOSE, Default::default(), Default::default());
        }
    }
    let _ = Command::new("taskkill.exe")
        .args([
            "/F",
            "/IM",
            "windive.exe",
            "/FI",
            &format!("PID ne {}", std::process::id()),
        ])
        .creation_flags_no_window()
        .status();
    let _ = crate::settings::set_autostart(false);
    if let Some(lnk) = shortcut() {
        let _ = std::fs::remove_file(lnk);
    }
    // SAFETY: deletes the user's own uninstall key for Windive.
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, UNINSTALL);
    }
    if keys {
        for (var, _, _) in crate::setup::PROVIDERS {
            crate::vault::delete(var);
        }
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let _ = std::fs::remove_dir_all(Path::new(&appdata).join("Windive"));
        }
    }
    // This exe is in the folder: a detached shell deletes it once we exit.
    let _ = Command::new("cmd.exe")
        .args([
            "/C",
            &format!("ping -n 3 127.0.0.1 >nul & rmdir /S /Q \"{}\"", dir.display()),
        ])
        .creation_flags_no_window()
        .spawn();
    // SAFETY: NUL-terminated strings; no owner window.
    unsafe {
        MessageBoxW(
            None,
            w!("Windive ist entfernt."),
            w!("Windive"),
            MB_OK | MB_ICONINFORMATION,
        );
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_install_folder_is_the_parent_of_bin() {
        assert_eq!(
            install_dir(Path::new(r"C:\Users\x\AppData\Local\Programs\Windive\bin\windive.exe")),
            Some(PathBuf::from(r"C:\Users\x\AppData\Local\Programs\Windive"))
        );
        assert_eq!(install_dir(Path::new(r"C:\ft\debug\windive.exe")), None);
    }
}
