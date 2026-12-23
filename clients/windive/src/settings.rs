//! What Windive remembers between starts: the mode, in
//! `%APPDATA%\Windive\settings.txt` as plain `key=value` lines; and whether
//! it starts with Windows (the user's Run key). The API keys live in
//! `vault.rs`; here only the old user environment variables they came from.

use std::path::PathBuf;

use freefall_client_core::protocol::Mode;

/// `%APPDATA%\Windive`, Windive's own folder.
pub fn dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Windive"))
}

fn file() -> Option<PathBuf> {
    Some(dir()?.join("settings.txt"))
}

/// `mode=` from the settings text; dry-run when missing or unknown, so a
/// broken file never makes Windive act.
pub fn parse_mode(text: &str) -> Mode {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("mode="))
        .filter_map(|m| Mode::parse(m.trim()))
        .find(|m| *m != Mode::Drive)
        .unwrap_or(Mode::DryRun)
}

fn read() -> String {
    file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default()
}

/// The text with `key=value` set, other lines kept as they are.
pub fn with(text: &str, key: &str, value: &str) -> String {
    let prefix = format!("{key}=");
    let mut out: String = text
        .lines()
        .filter(|l| !l.trim().starts_with(&prefix))
        .map(|l| {
            format!(
                "{l}
"
            )
        })
        .collect();
    out.push_str(&format!(
        "{key}={value}
"
    ));
    out
}

fn set(key: &str, value: &str) {
    if let Some(f) = file() {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(f, with(&read(), key, value));
    }
}

pub fn load_mode() -> Mode {
    parse_mode(&read())
}

pub fn save_mode(m: Mode) {
    set("mode", m.as_str());
}

/// Whether Windive listens for its wake word (`wake=on`); off by default,
/// since it keeps the microphone open.
pub fn wake_on() -> bool {
    read().lines().any(|l| l.trim() == "wake=on")
}

pub fn set_wake(on: bool) {
    set("wake", if on { "on" } else { "off" });
}

/// Windi, the companion: on unless switched off.
pub fn companion_on() -> bool {
    !read().lines().any(|l| l.trim() == "companion=off")
}

pub fn set_companion(on: bool) {
    set("companion", if on { "on" } else { "off" });
}

/// Windive remembers recent tasks and stated preferences (default on).
pub fn memory_on() -> bool {
    !read().lines().any(|l| l.trim() == "memory=off")
}

pub fn set_memory(on: bool) {
    set("memory", if on { "on" } else { "off" });
}

/// Answers are read aloud with a Windows voice (default off, as on the Mac).
/// On unless switched off: "wie spät ist es" gave no voice, because the
/// menu item had never been ticked (17.12.2026).
pub fn speak_on() -> bool {
    !read().lines().any(|l| l.trim() == "speak=off")
}

pub fn set_speak(on: bool) {
    set("speak", if on { "on" } else { "off" });
}

/// Conversation mode: after the wake word, keep listening without it while
/// the user keeps talking (on unless switched off).
pub fn conversation_on() -> bool {
    !read().lines().any(|l| l.trim() == "conversation=off")
}

pub fn set_conversation(on: bool) {
    set("conversation", if on { "on" } else { "off" });
}

/// How speech recognition writes the own code word ("Hey, Windy."), to take
/// it out of requests; None before one was learned.
pub fn keyword_text() -> Option<String> {
    read()
        .lines()
        .find_map(|l| l.trim().strip_prefix("keyword_text=").map(str::to_string))
        .filter(|t| !t.is_empty())
}

pub fn set_keyword_text(text: &str) {
    let one_line: String = text.chars().filter(|c| *c != '\n' && *c != '\r').collect();
    set("keyword_text", one_line.trim());
}

/// The user has said yes to the real mouse and keyboard; asked again until
/// then. Only this exact line counts.
pub fn drive_ok() -> bool {
    read().lines().any(|l| l.trim() == "drive_ok=on")
}

pub fn set_drive_ok(on: bool) {
    set("drive_ok", if on { "on" } else { "off" });
}

/// Other apps' sound quieter while Windive listens (on unless switched off).
pub fn duck_on() -> bool {
    !read().lines().any(|l| l.trim() == "duck=off")
}

pub fn set_duck(on: bool) {
    set("duck", if on { "on" } else { "off" });
}

/// How Windive thinks: the menu's "KI-Modus".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ai {
    /// Claude Haiku or the first model a key reaches: quick and cheap.
    Fast,
    /// Claude Sonnet: fewer wrong clicks, costs more.
    Thorough,
    /// A vision model in Ollama on this PC: no screen leaves it, no costs.
    Local,
    /// One always-on voice-and-screen session (Gemini Live, OpenAI
    /// Realtime): the talk key starts and ends it.
    Live,
}

impl Ai {
    pub const ALL: [Ai; 4] = [Ai::Fast, Ai::Thorough, Ai::Local, Ai::Live];

    pub fn word(self) -> &'static str {
        match self {
            Ai::Fast => "fast",
            Ai::Thorough => "thorough",
            Ai::Local => "local",
            Ai::Live => "live",
        }
    }
}

/// The chosen mode. "thorough=on" from 0.6 means Thorough.
pub fn ai() -> Ai {
    ai_from(&read())
}

pub fn ai_from(text: &str) -> Ai {
    let mut ai = Ai::Fast;
    for l in text.lines().map(str::trim) {
        if l == "thorough=on" {
            ai = Ai::Thorough;
        }
        if let Some(w) = l.strip_prefix("ai=")
            && let Some(a) = Ai::ALL.iter().find(|a| a.word() == w)
        {
            ai = *a;
        }
    }
    ai
}

pub fn set_ai(ai: Ai) {
    set("thorough", "off");
    set("ai", ai.word());
}

/// Speech recognition on this PC (Parakeet) instead of a cloud service.
/// Off unless switched on.
pub fn local_stt_on() -> bool {
    read().lines().any(|l| l.trim() == "local_stt=on")
}

/// The exact speech recognition on the graphics card.
pub fn exact_stt_on() -> bool {
    read().lines().any(|l| l.trim() == "exact_stt=on")
}

pub fn set_exact_stt(on: bool) {
    set("exact_stt", if on { "on" } else { "off" });
}

pub fn set_local_stt(on: bool) {
    set("local_stt", if on { "on" } else { "off" });
}

/// Ask GitHub at start whether a newer Windive is out (on unless off).
pub fn updates_on() -> bool {
    !read().lines().any(|l| l.trim() == "updates=off")
}

pub fn set_updates(on: bool) {
    set("updates", if on { "on" } else { "off" });
}

#[cfg(windows)]
mod autostart {
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };
    use windows::core::w;

    const RUN: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

    pub fn enabled() -> bool {
        // SAFETY: a size query only; no buffer.
        unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, w!("Windive"), RRF_RT_REG_SZ, None, None, None) }.is_ok()
    }

    /// Start Windive with Windows (this exe), or stop doing so.
    pub fn set(on: bool) -> Result<(), String> {
        if !on {
            // SAFETY: deletes one value under the user's own Run key.
            return unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Windive")) }
                .ok()
                .map_err(|e| e.to_string());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let value: Vec<u16> = format!("\"{}\" --autostart", exe.display())
            .encode_utf16()
            .chain([0])
            .collect();
        // SAFETY: value is a NUL-terminated UTF-16 string of the given size.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                w!("Windive"),
                REG_SZ.0,
                Some(value.as_ptr() as *const _),
                (value.len() * 2) as u32,
            )
        }
        .ok()
        .map_err(|e| e.to_string())
    }
}

#[cfg(windows)]
pub use autostart::{enabled as autostart_enabled, set as set_autostart};

#[cfg(windows)]
mod environment {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW};
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    use windows::core::{PCWSTR, w};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// A user environment variable as it is now in the registry (a process
    /// started earlier still has the old copy in its own environment).
    pub fn user_var(name: &str) -> Option<String> {
        let mut buf = vec![0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        let n = wide(name);
        // SAFETY: buf holds size bytes; size is updated to the written length.
        let r = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!("Environment"),
                PCWSTR(n.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut _),
                Some(&mut size),
            )
        };
        if r.is_err() {
            return None;
        }
        let len = (size as usize / 2).saturating_sub(1);
        let v = String::from_utf16_lossy(&buf[..len]);
        buf.fill(0);
        (!v.trim().is_empty()).then(|| v.trim().to_string())
    }

    /// Deletes a user environment variable and tells running programs, as
    /// the System settings dialog does.
    pub fn remove_user_var(name: &str) {
        let n = wide(name);
        // SAFETY: deletes one value under the user's own Environment key;
        // the broadcast waits at most 2 s for hung windows.
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, w!("Environment"), PCWSTR(n.as_ptr()));
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(w!("Environment").as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                2000,
                None,
            );
        }
    }
}

#[cfg(windows)]
pub use environment::{remove_user_var, user_var};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_mode_reads_the_old_thorough_switch() {
        assert_eq!(ai_from(""), Ai::Fast);
        assert_eq!(ai_from("thorough=on\n"), Ai::Thorough);
        assert_eq!(ai_from("thorough=off\nai=live\n"), Ai::Live);
        assert_eq!(ai_from("ai=local\n"), Ai::Local);
        assert_eq!(ai_from("ai=quatsch\n"), Ai::Fast);
    }

    #[test]
    fn mode_is_read_and_never_drive() {
        assert_eq!(parse_mode("mode=background\n"), Mode::Background);
        assert_eq!(parse_mode("mode=guide"), Mode::Guide);
        assert_eq!(parse_mode("mode=drive"), Mode::DryRun, "drive is never restored");
        assert_eq!(parse_mode("murks"), Mode::DryRun);
        assert_eq!(parse_mode(""), Mode::DryRun);
    }

    #[test]
    fn one_setting_changes_and_the_others_stay() {
        let t = with(
            "mode=guide
wake=off
",
            "wake",
            "on",
        );
        assert_eq!(
            t,
            "mode=guide
wake=on
"
        );
        assert_eq!(parse_mode(&with(&t, "mode", "background")), Mode::Background);
        assert!(with(&t, "mode", "background").contains("wake=on"));
    }
}
