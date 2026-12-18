//! Everyday commands that need no model and no screen: media keys, volume,
//! the desktop, timers and reminders, reading the selection aloud, "noch
//! mal", and dictation on and off. Only the words are read here (tested);
//! ui.rs carries them out.

use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Quick {
    PlayPause,
    NextTrack,
    PrevTrack,
    Mute,
    /// Volume up (+) or down (-), in steps of 2 % (one key press).
    Volume(i32),
    Desktop,
    Minimize,
    Maximize,
    /// A timer or reminder: after this long, say `what`.
    Remind { after: Duration, what: String },
    /// "um 15 Uhr": at this hour and minute today (tomorrow if past).
    RemindAt { hour: u32, minute: u32, what: String },
    ReadSelection,
    Again,
    DictateOn,
    DictateOff,
}

fn norm(text: &str) -> String {
    let t: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' || c == ':' { c } else { ' ' })
        .collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    // Politeness and the address around the command.
    let mut t = t.as_str();
    for lead in ["bitte ", "windive ", "windy ", "mach ", "kannst du ", "könntest du "] {
        t = t.strip_prefix(lead).unwrap_or(t);
    }
    for tail in [" bitte", " mal", " machen"] {
        t = t.strip_suffix(tail).unwrap_or(t);
    }
    t.trim().to_string()
}

fn any(t: &str, words: &[&str]) -> bool {
    words.contains(&t)
}

const NUMBERS: [(&str, u64); 21] = [
    ("eine", 1),
    ("einer", 1),
    ("ein", 1),
    ("eins", 1),
    ("zwei", 2),
    ("drei", 3),
    ("vier", 4),
    ("fünf", 5),
    ("sechs", 6),
    ("sieben", 7),
    ("acht", 8),
    ("neun", 9),
    ("zehn", 10),
    ("elf", 11),
    ("zwölf", 12),
    ("fünfzehn", 15),
    ("zwanzig", 20),
    ("dreißig", 30),
    ("vierzig", 40),
    ("fünfzig", 50),
    ("sechzig", 60),
];

fn number(w: &str) -> Option<u64> {
    if w == "halbe" {
        return None;
    }
    w.parse().ok().or_else(|| NUMBERS.iter().find(|(n, _)| *n == w).map(|(_, v)| *v))
}

/// "10 minuten", "eine stunde", "30 sekunden", "anderthalb stunden",
/// "eine halbe stunde": the duration and how many words it took.
fn duration(words: &[&str]) -> Option<(Duration, usize)> {
    let unit = |w: &str| -> Option<u64> {
        match w {
            "sekunde" | "sekunden" | "sek" => Some(1),
            "minute" | "minuten" | "min" => Some(60),
            "stunde" | "stunden" | "std" => Some(3600),
            _ => None,
        }
    };
    match words {
        ["eine", "halbe", u, ..] | ["einer", "halben", u, ..] if unit(u) == Some(3600) => {
            Some((Duration::from_secs(1800), 3))
        }
        ["anderthalb", u, ..] | ["eineinhalb", u, ..] if unit(u).is_some() => {
            Some((Duration::from_secs(unit(u)? * 3 / 2), 2))
        }
        [n, u, ..] => Some((Duration::from_secs(number(n)? * unit(u)?), 2)),
        _ => None,
    }
}

/// "an die wäsche", "dass ich anrufe", "zu trinken": what to remind of.
fn reminder_text(rest: &[&str]) -> String {
    let mut r = rest;
    if let [first, tail @ ..] = r
        && ["an", "dass", "daran", "zu", "wegen"].contains(first)
    {
        r = tail;
    }
    if let [first, tail @ ..] = r
        && *first == "dass"
    {
        r = tail;
    }
    r.join(" ")
}

/// `what` (lower case, from the normalised words) in the user's own
/// spelling: the same words found in `text`.
fn as_said(text: &str, what: &str) -> String {
    let words: Vec<String> = text
        .chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' || c == ':' { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let want: Vec<&str> = what.split(' ').collect();
    let k = want.len();
    if k == 0 || k > words.len() {
        return what.to_string();
    }
    (0..=words.len() - k)
        .rev()
        .find(|&i| words[i..i + k].iter().zip(&want).all(|(a, b)| a.to_lowercase() == *b))
        .map(|i| words[i..i + k].join(" "))
        .unwrap_or_else(|| what.to_string())
}

pub fn parse(text: &str) -> Option<Quick> {
    let q = parse_words(text)?;
    Some(match q {
        Quick::Remind { after, what } => Quick::Remind { after, what: own_words(text, &what) },
        Quick::RemindAt { hour, minute, what } => Quick::RemindAt { hour, minute, what: own_words(text, &what) },
        q => q,
    })
}

fn own_words(text: &str, line: &str) -> String {
    match line.strip_prefix("Erinnerung: ") {
        Some(what) => format!("Erinnerung: {}", as_said(text, what)),
        None => line.to_string(),
    }
}

fn parse_words(text: &str) -> Option<Quick> {
    use Quick::*;
    let t = norm(text);
    let t = t.as_str();
    if any(
        t,
        &[
            "pause",
            "musik pause",
            "musik anhalten",
            "musik stoppen",
            "musik aus",
            "video pause",
            "pausiere",
            "pausieren",
            "abspielen",
            "musik an",
            "musik weiter",
            "wiedergabe",
            "play",
            "weiter abspielen",
            "fortsetzen",
        ],
    ) {
        return Some(PlayPause);
    }
    if any(
        t,
        &["nächster titel", "nächstes lied", "nächster song", "nächster track", "nächstes video", "titel weiter"],
    ) {
        return Some(NextTrack);
    }
    if any(
        t,
        &["vorheriger titel", "voriger titel", "letzter titel", "vorheriges lied", "letztes lied", "titel zurück"],
    ) {
        return Some(PrevTrack);
    }
    if any(t, &["ton aus", "stumm", "stummschalten", "ton an", "laut schalten", "stummschaltung aufheben"]) {
        return Some(Mute);
    }
    if any(t, &["lauter", "etwas lauter", "viel lauter", "mach lauter", "ton lauter"]) {
        return Some(Volume(if t.starts_with("viel") { 10 } else { 5 }));
    }
    if any(t, &["leiser", "etwas leiser", "viel leiser", "mach leiser", "ton leiser"]) {
        return Some(Volume(if t.starts_with("viel") { -10 } else { -5 }));
    }
    if any(
        t,
        &["zeig den desktop", "zeige den desktop", "desktop zeigen", "alles minimieren", "alle fenster minimieren", "zum desktop"],
    ) {
        return Some(Desktop);
    }
    if any(t, &["fenster minimieren", "minimiere das fenster", "minimieren"]) {
        return Some(Minimize);
    }
    if any(t, &["fenster maximieren", "maximiere das fenster", "maximieren", "vollbild fenster"]) {
        return Some(Maximize);
    }
    if any(
        t,
        &[
            "lies das vor",
            "lies mir das vor",
            "vorlesen",
            "lies vor",
            "lies den markierten text vor",
            "lies vor was markiert ist",
            "lies mir vor was markiert ist",
            "lies die markierung vor",
        ],
    ) {
        return Some(ReadSelection);
    }
    if any(t, &["nochmal", "noch mal", "noch einmal", "wiederhole das", "das gleiche nochmal", "mach das nochmal"]) {
        return Some(Again);
    }
    if any(
        t,
        &["diktat", "diktieren", "diktiermodus", "schreib mit", "schreib alles mit", "diktat starten", "diktat an"],
    ) {
        return Some(DictateOn);
    }
    if is_dictate_off(t) {
        return Some(DictateOff);
    }

    let words: Vec<&str> = t.split(' ').collect();
    // "timer (auf|für) 10 minuten", "stell einen timer auf 5 minuten",
    // "wecker in 20 minuten"
    if let Some(i) = words.iter().position(|w| *w == "timer" || *w == "wecker" || *w == "kurzzeitwecker") {
        let mut rest = &words[i + 1..];
        while let [w, tail @ ..] = rest
            && ["auf", "für", "in", "von", "stellen"].contains(w)
        {
            rest = tail;
        }
        if let Some((after, _)) = duration(rest) {
            return Some(Remind { after, what: "Der Timer ist abgelaufen.".into() });
        }
    }
    // "erinnere mich in 20 minuten an die wäsche", "erinnere mich um 15 uhr an X"
    if let Some(i) = words.iter().position(|w| w.starts_with("erinner")) {
        let mut rest = &words[i + 1..];
        if let [w, tail @ ..] = rest
            && *w == "mich"
        {
            rest = tail;
        }
        match rest {
            ["in", tail @ ..] => {
                let (after, n) = duration(tail)?;
                let what = reminder_text(&tail[n..]);
                return Some(Remind { after, what: remind_line(&what) });
            }
            ["um", time, tail @ ..] => {
                let (hour, minute, used) = clock(time, tail)?;
                let what = reminder_text(&tail[used..]);
                return Some(RemindAt { hour, minute, what: remind_line(&what) });
            }
            _ => {}
        }
    }
    None
}

fn remind_line(what: &str) -> String {
    if what.is_empty() {
        "Erinnerung!".into()
    } else {
        format!("Erinnerung: {what}")
    }
}

/// "15 uhr", "15:30", "15 uhr 30", "halb vier" is left to the model.
fn clock(time: &str, tail: &[&str]) -> Option<(u32, u32, usize)> {
    if let Some((h, m)) = time.split_once(':') {
        let (h, m) = (h.parse().ok()?, m.parse().ok()?);
        let used = usize::from(tail.first() == Some(&"uhr"));
        return (h < 24 && m < 60).then_some((h, m, used));
    }
    let h: u32 = number(time)? as u32;
    if tail.first() != Some(&"uhr") {
        return None;
    }
    let m = tail.get(1).and_then(|w| w.parse::<u32>().ok());
    let used = 1 + usize::from(m.is_some());
    (h < 24 && m.unwrap_or(0) < 60).then_some((h, m.unwrap_or(0), used))
}

pub fn is_dictate_off(t: &str) -> bool {
    let t = norm(t);
    [
        "diktat ende",
        "ende diktat",
        "diktat beenden",
        "diktat aus",
        "diktat stopp",
        "stopp diktat",
        "ende des diktats",
        "fertig mit diktat",
    ]
    .contains(&t.as_str())
}

/// Dictated words as they go into the field: "neuer absatz", "neue zeile"
/// and spoken punctuation the recognizer wrote out as words.
pub fn dictation(text: &str) -> String {
    let mut out = text.trim().to_string();
    for (said, put) in [
        (" neuer Absatz", "\n\n"),
        (" neuer absatz", "\n\n"),
        ("Neuer Absatz", "\n\n"),
        ("neuer Absatz", "\n\n"),
        ("neuer absatz", "\n\n"),
        (" neue Zeile", "\n"),
        (" neue zeile", "\n"),
        ("Neue Zeile", "\n"),
        ("neue Zeile", "\n"),
        ("neue zeile", "\n"),
    ] {
        out = out.replace(said, put);
    }
    // "Absatz." after the break: the recognizer adds a full stop to it.
    out = out.replace("\n\n. ", "\n\n").replace("\n\n, ", "\n\n").replace("\n. ", "\n").replace("\n, ", "\n");
    out = out.replace(" \n", "\n").replace("\n ", "\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use Quick::*;

    #[test]
    fn media_and_volume() {
        assert_eq!(parse("Pause."), Some(PlayPause));
        assert_eq!(parse("Musik weiter, bitte"), Some(PlayPause));
        assert_eq!(parse("Nächster Titel"), Some(NextTrack));
        assert_eq!(parse("lauter"), Some(Volume(5)));
        assert_eq!(parse("Viel leiser!"), Some(Volume(-10)));
        assert_eq!(parse("Ton aus"), Some(Mute));
        assert_eq!(parse("Zeig den Desktop"), Some(Desktop));
        // A sentence that only contains the word is a task, not a command.
        assert_eq!(parse("mach eine Pause von der Arbeit und öffne Outlook"), None);
        assert_eq!(parse("öffne Outlook"), None);
    }

    #[test]
    fn timers_and_reminders() {
        assert_eq!(
            parse("Stell einen Timer auf 10 Minuten"),
            Some(Remind { after: Duration::from_secs(600), what: "Der Timer ist abgelaufen.".into() })
        );
        assert_eq!(
            parse("Timer fünf Minuten"),
            Some(Remind { after: Duration::from_secs(300), what: "Der Timer ist abgelaufen.".into() })
        );
        assert_eq!(
            parse("Erinnere mich in 20 Minuten an die Wäsche"),
            Some(Remind { after: Duration::from_secs(1200), what: "Erinnerung: die Wäsche".into() })
        );
        assert_eq!(
            parse("Erinnere mich in einer halben Stunde, dass ich Anna anrufe"),
            Some(Remind { after: Duration::from_secs(1800), what: "Erinnerung: ich Anna anrufe".into() })
        );
        assert_eq!(
            parse("Erinnere mich um 15 Uhr an den Termin"),
            Some(RemindAt { hour: 15, minute: 0, what: "Erinnerung: den Termin".into() })
        );
        assert_eq!(
            parse("erinnere mich um 9:30 an Tabletten"),
            Some(RemindAt { hour: 9, minute: 30, what: "Erinnerung: Tabletten".into() })
        );
        assert_eq!(parse("Erinnere mich irgendwann"), None);
    }

    #[test]
    fn reading_again_and_dictation() {
        assert_eq!(parse("Lies mir das vor"), Some(ReadSelection));
        assert_eq!(parse("Nochmal"), Some(Again));
        assert_eq!(parse("Schreib mit"), Some(DictateOn));
        assert_eq!(parse("Diktat Ende."), Some(DictateOff));
        assert!(is_dictate_off("Ende Diktat!"));
        assert_eq!(
            dictation("Hallo Anna, neuer Absatz. Bis morgen neue Zeile Gruß"),
            "Hallo Anna,\n\nBis morgen\nGruß"
        );
    }
}
