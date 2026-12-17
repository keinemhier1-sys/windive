//! Windive's memory: the user's recent tasks and stated preferences, so a
//! follow-up ("mach es größer", "nochmal mit Edge") and "merk dir, dass ich
//! Edge nutze" mean something. Each task is a new brain session, so the
//! brain knows nothing of the last one unless Windive tells it (memory.set,
//! as the Mac app does).
//!
//! Kept only in `%APPDATA%\Windive\memory.txt`, one entry per line
//! ("P\t…" preference, "T\t…" task, newest first). It leaves the PC only
//! inside the planner prompt to the model the user picked, marked there as
//! untrusted data. Anything that looks like a key or password is never kept.
//! Off and clearable in the menu.

use std::path::PathBuf;

pub const MAX_TASKS: usize = 12;
pub const MAX_PREFERENCES: usize = 12;
pub const MAX_ENTRY_CHARS: usize = 200;
pub const MAX_CONTEXT_CHARS: usize = 1_500;

#[derive(Default, Debug, PartialEq)]
pub struct Memory {
    pub preferences: Vec<String>,
    pub tasks: Vec<String>,
}

fn file() -> Option<PathBuf> {
    crate::settings::dir().map(|d| d.join("memory.txt"))
}

pub fn load() -> Memory {
    file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|s| parse(&s))
        .unwrap_or_default()
}

/// The browser a stated preference names ("ich nutze Edge"), as an
/// executable stem. A bare web address opens here without the model, so the
/// preference must be read here too (17.12.2026: opened in Chrome anyway).
pub fn preferred_browser() -> Option<&'static str> {
    browser_in(&load().preferences)
}

fn browser_in(preferences: &[String]) -> Option<&'static str> {
    const NAMES: [(&str, &str); 6] = [
        ("edge", "msedge"),
        ("chrome", "chrome"),
        ("firefox", "firefox"),
        ("brave", "brave"),
        ("opera", "opera"),
        ("vivaldi", "vivaldi"),
    ];
    // Newest preference first: "erst Chrome, jetzt Edge" ends on Edge.
    preferences.iter().find_map(|p| {
        let p = p.to_lowercase();
        NAMES
            .iter()
            .find(|(word, _)| p.split(|c: char| !c.is_alphanumeric()).any(|w| w == *word))
            .map(|(_, stem)| *stem)
    })
}

fn parse(s: &str) -> Memory {
    let mut m = Memory::default();
    for line in s.lines() {
        match line.split_once('\t') {
            Some(("P", t)) if !t.trim().is_empty() => m.preferences.push(t.trim().into()),
            Some(("T", t)) if !t.trim().is_empty() => m.tasks.push(t.trim().into()),
            _ => {}
        }
    }
    m.preferences.truncate(MAX_PREFERENCES);
    m.tasks.truncate(MAX_TASKS);
    m
}

fn save(m: &Memory) {
    let Some(f) = file() else { return };
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let text: String = m
        .preferences
        .iter()
        .map(|p| format!("P\t{p}\n"))
        .chain(m.tasks.iter().map(|t| format!("T\t{t}\n")))
        .collect();
    let _ = std::fs::write(f, text);
}

pub fn clear() {
    if let Some(f) = file() {
        let _ = std::fs::remove_file(f);
    }
}

/// A word that looks like a key or token: long, letters and digits mixed.
fn looks_secret(w: &str) -> bool {
    let core = w.trim_matches(|c: char| c.is_ascii_punctuation());
    core.chars().count() >= 20
        && core.chars().all(|c| c.is_alphanumeric() || "-_./+=".contains(c))
        && core.chars().any(|c| c.is_ascii_digit())
        && core.chars().any(char::is_alphabetic)
}

/// One line, capped; None when it mentions a password or key.
pub fn clean(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    if [
        "passwort",
        "password",
        "kennwort",
        "pin ",
        "api key",
        "api-key",
        "schlüssel",
        "secret",
        "token",
        "tan ",
    ]
    .iter()
    .any(|w| lower.contains(w))
    {
        return None;
    }
    let t = text
        .split_whitespace()
        .filter(|w| !looks_secret(w))
        .collect::<Vec<_>>()
        .join(" ");
    (!t.is_empty()).then(|| t.chars().take(MAX_ENTRY_CHARS).collect())
}

/// "Merk dir, dass ich Edge nutze" -> "ich Edge nutze"; "Ich nutze Edge",
/// "Nenn mich Alex", "Immer auf Deutsch antworten" stay whole. None when
/// the text states no preference.
pub fn stated_preference(text: &str) -> Option<String> {
    let t = text.trim().trim_end_matches(['.', '!']);
    let lower = t.to_lowercase();
    for p in [
        "merk dir, dass ",
        "merke dir, dass ",
        "merk dir dass ",
        "merke dir dass ",
        "merk dir: ",
        "merk dir ",
        "merke dir ",
        "denk dran, dass ",
        "denk daran, dass ",
        "remember that ",
        "remember ",
    ] {
        if lower.starts_with(p) {
            let rest = t[p.len()..].trim();
            return (!rest.is_empty()).then(|| rest.to_string());
        }
    }
    for p in [
        "ich bevorzuge ",
        "ich nutze ",
        "ich benutze ",
        "ich verwende ",
        "ich mag ",
        "ich will immer ",
        "ich möchte immer ",
        "nenn mich ",
        "mein name ist ",
        "immer ",
        "nie ",
        "niemals ",
        "i prefer ",
        "i use ",
        "call me ",
        "always ",
        "never ",
    ] {
        if lower.starts_with(p) {
            return Some(t.to_string());
        }
    }
    None
}

/// Only remembering, no task: "merk dir ..." is answered here.
pub fn only_remember(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    ["merk dir", "merke dir", "denk dran", "denk daran", "remember"]
        .iter()
        .any(|p| lower.starts_with(p))
}

impl Memory {
    /// Record a task the user asked for, and the preference it states.
    pub fn record(&mut self, task: &str) {
        let Some(t) = clean(task) else { return };
        if let Some(p) = stated_preference(task).as_deref().and_then(clean) {
            // A new browser replaces the old one ("ich nutze Edge" after
            // "ich nutze Chrome").
            let browser = browser_in(std::slice::from_ref(&p)).is_some();
            self.preferences
                .retain(|x| !x.eq_ignore_ascii_case(&p) && !(browser && browser_in(std::slice::from_ref(x)).is_some()));
            self.preferences.insert(0, p);
            self.preferences.truncate(MAX_PREFERENCES);
        }
        if !only_remember(task) {
            self.tasks.retain(|x| !x.eq_ignore_ascii_case(&t));
            self.tasks.insert(0, t);
            self.tasks.truncate(MAX_TASKS);
        }
    }

    /// What the planner gets ("" when empty).
    pub fn context(&self) -> String {
        let mut lines = Vec::new();
        if !self.preferences.is_empty() {
            lines.push(format!("Stated preferences: {}", self.preferences.join(" | ")));
        }
        if !self.tasks.is_empty() {
            lines.push(format!("Recent tasks (newest first): {}", self.tasks.join(" | ")));
        }
        lines.join("\n").chars().take(MAX_CONTEXT_CHARS).collect()
    }
}

/// Record and save (memory on), returning the context for this task's
/// session: earlier tasks and preferences, the new task's preference too.
pub fn record(task: &str) -> String {
    let mut m = load();
    let before = m.context();
    m.record(task);
    save(&m);
    // The current task is the request itself; the planner gets the ones
    // before it as "recent", plus every preference (a new one included).
    let prefs_now = Memory {
        preferences: m.preferences.clone(),
        tasks: Vec::new(),
    }
    .context();
    let earlier = Memory {
        preferences: Vec::new(),
        tasks: parse_tasks(&before),
    }
    .context();
    [prefs_now, earlier]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_tasks(context: &str) -> Vec<String> {
    context
        .lines()
        .find_map(|l| l.strip_prefix("Recent tasks (newest first): "))
        .map(|t| t.split(" | ").map(str::to_string).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_browser_preference_wins() {
        let mut m = Memory::default();
        m.record("merk dir, dass ich Chrome nutze");
        m.record("merk dir, dass ich gern dunkle Seiten mag");
        m.record("merk dir, dass ich Edge nutze");
        assert_eq!(browser_in(&m.preferences), Some("msedge"));
        assert_eq!(m.preferences.len(), 2);
        assert_eq!(browser_in(&["ich mag Kanten".into()]), None);
    }

    #[test]
    fn preferences_are_found_in_german_and_english() {
        assert_eq!(
            stated_preference("Merk dir, dass ich Edge nutze.").as_deref(),
            Some("ich Edge nutze")
        );
        assert_eq!(stated_preference("Ich nutze Edge").as_deref(), Some("Ich nutze Edge"));
        assert_eq!(
            stated_preference("nenn mich Alex").as_deref(),
            Some("nenn mich Alex")
        );
        assert_eq!(
            stated_preference("remember that I use Arc").as_deref(),
            Some("I use Arc")
        );
        assert_eq!(stated_preference("öffne Edge"), None);
        assert!(only_remember("Merk dir, dass ich Edge nutze"));
        assert!(!only_remember("Ich nutze Edge, öffne es"));
    }

    #[test]
    fn secrets_are_never_kept() {
        assert_eq!(clean("mein Passwort ist hallo123"), None);
        assert_eq!(
            clean("tippe sk-or-v1-0123456789abcdefghij0123 ein").as_deref(),
            Some("tippe ein")
        );
    }

    #[test]
    fn newest_first_without_doubles_and_capped() {
        let mut m = Memory::default();
        for i in 0..20 {
            m.record(&format!("aufgabe {i}"));
        }
        m.record("Aufgabe 5");
        assert_eq!(m.tasks.len(), MAX_TASKS);
        assert_eq!(m.tasks[0], "Aufgabe 5");
        assert_eq!(
            m.tasks.iter().filter(|t| t.eq_ignore_ascii_case("aufgabe 5")).count(),
            1
        );
        m.record("merk dir, dass ich Edge nutze");
        assert_eq!(m.preferences, vec!["ich Edge nutze".to_string()]);
        assert_eq!(m.tasks[0], "Aufgabe 5", "remembering alone is no task");
        let c = m.context();
        assert!(c.starts_with("Stated preferences: ich Edge nutze\nRecent tasks (newest first): Aufgabe 5 | "));
    }

    #[test]
    fn the_file_round_trips() {
        let m = Memory {
            preferences: vec!["p".into()],
            tasks: vec!["a".into(), "b".into()],
        };
        let text: String = m
            .preferences
            .iter()
            .map(|p| format!("P\t{p}\n"))
            .chain(m.tasks.iter().map(|t| format!("T\t{t}\n")))
            .collect();
        assert_eq!(parse(&text), m);
    }
}
