//! Everyday commands that need no model and no screen: media keys, volume,
//! the desktop, timers and reminders, reading the selection aloud, "noch
//! mal", and dictation on and off. Only the words are read here (tested);
//! ui.rs carries them out.

use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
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
    Remind {
        after: Duration,
        what: String,
    },
    /// "um 15 Uhr": at this hour and minute today (tomorrow if past).
    /// `twelve`: "viertel nach drei" may be 3:15 or 15:15.
    RemindAt {
        hour: u32,
        minute: u32,
        twelve: bool,
        tomorrow: bool,
        what: String,
    },
    /// Only an answer: "Timer 0 Minuten".
    Say(String),
    ReadSelection,
    Again,
    DictateOn,
    DictateOff,
    /// "Was ist 12 mal 7": the sum as said and its result.
    Calc {
        said: String,
        result: f64,
    },
    /// "Wie wird das Wetter (in Bremen)?"
    Weather(Option<String>),
    /// "Wie wird das Wetter morgen (in Bremen)?": 1 morgen, 2 übermorgen.
    WeatherDay(Option<String>, u8),
    ListAdd {
        list: String,
        items: Vec<String>,
    },
    ListRead(String),
    ListClear(String),
    Screenshot,
    Lock,
    Power(Power),
    /// "Lautstärke auf 30": the master volume in percent.
    VolumeSet(u32),
    /// "Klick auf Speichern": a control by name in the window in front.
    Press(String),
    /// "Zeig auf Suchen", "wo ist Speichern": drawn, not pressed.
    PointAt(String),
    ShowNumbers,
    HideNumbers,
    /// "Klick 3" after "Nummern zeigen".
    PressNumber(usize),
}

/// What is done to the PC itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Power {
    Shutdown,
    Restart,
    Sleep,
    Hibernate,
}

/// "Fahre den PC herunter", "Computer ausschalten", "starte den Rechner neu".
/// Every word must belong to it: "Wie fahre ich den PC herunter" does not.
pub fn power(text: &str) -> Option<Power> {
    let t = norm_keep(text);
    let mut machine = false;
    let mut said: Vec<&str> = Vec::new();
    for w in t.split(' ') {
        match w {
            "pc" | "computer" | "rechner" | "laptop" | "notebook" | "windows" | "system" => machine = true,
            "den" | "das" | "der" | "dem" | "mein" | "meinen" | "bitte" | "jetzt" | "mal" | "sofort" | "komplett"
            | "ganz" | "dann" | "und" => {}
            w => said.push(w),
        }
    }
    match said.join(" ").as_str() {
        "fahre herunter" | "fahr herunter" | "fahre runter" | "fahr runter" | "herunterfahren" | "runterfahren"
        | "fahre hinunter" => Some(Power::Shutdown),
        _ if !machine => None,
        "schalte aus" | "schalt aus" | "ausschalten" | "abschalten" | "schalte ab" | "schalt ab" | "mach aus"
        | "mache aus" | "aus" | "ausmachen" | "herunter" | "runter" | "fahren herunter" => Some(Power::Shutdown),
        "starte neu" | "start neu" | "neu starten" | "neustarten" | "neustart" => Some(Power::Restart),
        "in energiesparmodus"
        | "schicke in energiesparmodus"
        | "schick in energiesparmodus"
        | "versetze in energiesparmodus"
        | "setze in energiesparmodus"
        | "in standby"
        | "standby"
        | "energiesparmodus"
        | "energie sparen"
        | "schlafen legen"
        | "schlafen"
        | "leg schlafen"
        | "lege schlafen"
        | "schicke schlafen"
        | "schick schlafen"
        | "in schlafmodus" => Some(Power::Sleep),
        "ruhezustand"
        | "in ruhezustand"
        | "versetze in ruhezustand"
        | "schicke in ruhezustand"
        | "schick in ruhezustand"
        | "setze in ruhezustand" => Some(Power::Hibernate),
        _ => None,
    }
}

/// Lower case, words only, politeness at the start gone, but nothing cut
/// at the end: "klick auf mal" keeps its "mal".
fn norm_keep(text: &str) -> String {
    let t: String = text
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == ':' {
                c
            } else {
                ' '
            }
        })
        .collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    // Politeness and the address around the command.
    let mut t = t.as_str();
    for lead in ["bitte ", "windive ", "windy ", "mach ", "kannst du ", "könntest du "] {
        t = t.strip_prefix(lead).unwrap_or(t);
    }
    t.trim().to_string()
}

fn norm(text: &str) -> String {
    let k = norm_keep(text);
    let mut t = k.as_str();
    for tail in [" bitte", " mal", " machen"] {
        t = t.strip_suffix(tail).unwrap_or(t);
    }
    t.trim().to_string()
}

fn any(t: &str, words: &[&str]) -> bool {
    words.contains(&t)
}

const NUMBERS: [(&str, u64); 28] = [
    ("eine", 1),
    ("einer", 1),
    ("ein", 1),
    ("eins", 1),
    ("einen", 1),
    ("null", 0),
    ("zwei", 2),
    ("zwo", 2),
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
    ("sechzehn", 16),
    ("siebzehn", 17),
    ("zwanzig", 20),
    ("dreißig", 30),
    ("vierzig", 40),
    ("fünfzig", 50),
    ("sechzig", 60),
    ("siebzig", 70),
    ("achtzig", 80),
    ("neunzig", 90),
];

/// "fünfundzwanzig", "dreizehn", "zweihundertfünfzig", "dreitausend".
fn number_word(w: &str) -> Option<u64> {
    if let Some((_, v)) = NUMBERS.iter().find(|(n, _)| *n == w) {
        return Some(*v);
    }
    for (big, value) in [("tausend", 1000), ("hundert", 100)] {
        if let Some((a, b)) = w.split_once(big) {
            let a = if a.is_empty() {
                1
            } else {
                number_word(a).filter(|n| *n < 1000)?
            };
            let b = b.strip_prefix("und").unwrap_or(b);
            let b = if b.is_empty() {
                0
            } else {
                number_word(b).filter(|n| *n < value)?
            };
            return Some(a * value + b);
        }
    }
    if let Some((a, b)) = w.split_once("und") {
        let (a, b) = (number_word(a)?, number_word(b)?);
        return (a < 10 && (20..100).contains(&b) && b % 10 == 0).then_some(a + b);
    }
    let a = number_word(w.strip_suffix("zehn")?)?;
    (3..10).contains(&a).then_some(a + 10)
}

/// "zwei komma fünf liter" -> "2,5 liter": the numbers around a spoken
/// "Komma". Any other "Komma" stays.
pub fn spoken_decimals(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        if words.get(i + 1).is_some_and(|w| w.eq_ignore_ascii_case("komma"))
            && let Some(a) = number(&words[i].to_lowercase())
        {
            let mut frac = String::new();
            let mut j = i + 2;
            while let Some(n) = words.get(j).and_then(|w| number(&w.to_lowercase())) {
                frac.push_str(&n.to_string());
                j += 1;
            }
            if !frac.is_empty() {
                out.push(format!("{a},{frac}"));
                i = j;
                continue;
            }
        }
        out.push(words[i].to_string());
        i += 1;
    }
    out.join(" ")
}

/// "1,5 stunden" -> "90 minuten": durations are whole numbers of a unit.
fn whole_durations(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<String> = words.iter().map(|w| w.to_string()).collect();
    for i in 1..words.len() {
        let unit = match words[i].to_lowercase() {
            u if u.starts_with("stunde") => "minuten",
            u if u.starts_with("minute") => "sekunden",
            _ => continue,
        };
        if words[i - 1].contains([',', '.'])
            && let Ok(v) = words[i - 1].replace(',', ".").parse::<f64>()
            && (0.0..10_000.0).contains(&v)
        {
            out[i - 1] = format!("{}", (v * 60.0).round() as u64);
            out[i] = unit.into();
        }
    }
    out.join(" ")
}

pub fn number(w: &str) -> Option<u64> {
    w.parse().ok().or_else(|| number_word(w))
}

/// "10 minuten", "eine stunde", "30 sekunden", "anderthalb stunden",
/// "eine halbe stunde", "1 stunde und 30 minuten": the duration and how
/// many words it took.
fn duration(words: &[&str]) -> Option<(Duration, usize)> {
    let (mut total, mut used) = one_duration(words)?;
    loop {
        let and = usize::from(words.get(used) == Some(&"und"));
        let Some((d, n)) = one_duration(&words[used + and..]).filter(|(d, _)| *d < total) else {
            break;
        };
        total = total.checked_add(d)?;
        used += and + n;
    }
    Some((total, used))
}

fn one_duration(words: &[&str]) -> Option<(Duration, usize)> {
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
        ["halbe" | "halben", u, ..] if unit(u) == Some(3600) => Some((Duration::from_secs(1800), 2)),
        ["eine" | "einer", "viertelstunde", ..] => Some((Duration::from_secs(900), 2)),
        ["eine" | "einer", "dreiviertelstunde", ..] => Some((Duration::from_secs(2700), 2)),
        ["anderthalb", u, ..] | ["eineinhalb", u, ..] if unit(u).is_some() => {
            Some((Duration::from_secs(unit(u)? * 3 / 2), 2))
        }
        [n, u, ..] => Some((Duration::from_secs(number(n)?.checked_mul(unit(u)?)?), 2)),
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
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == ':' {
                c
            } else {
                ' '
            }
        })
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
        Quick::Remind { after, what } => Quick::Remind {
            after,
            what: own_words(text, &what),
        },
        Quick::RemindAt {
            hour,
            minute,
            twelve,
            tomorrow,
            what,
        } => Quick::RemindAt {
            hour,
            minute,
            twelve,
            tomorrow,
            what: own_words(text, &what),
        },
        Quick::ListAdd { list, items } => Quick::ListAdd {
            list,
            items: items.iter().map(|i| as_said(text, i)).collect(),
        },
        Quick::Weather(Some(p)) => Quick::Weather(Some(as_said(text, &p))),
        Quick::WeatherDay(Some(p), d) => Quick::WeatherDay(Some(as_said(text, &p)), d),
        Quick::Press(p) => Quick::Press(as_said(text, &p)),
        Quick::PointAt(p) => Quick::PointAt(as_said(text, &p)),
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
    if let Some(p) = power(text) {
        return Some(Power(p));
    }
    if let Some((said, result)) = calc(text) {
        return Some(Calc { said, result });
    }
    let t = norm(text);
    let t = t.as_str();
    if let Some(q) = press(norm_keep(text).trim_end_matches(" bitte")) {
        return Some(q);
    }
    if let Some(q) = weather(t).or_else(|| list(t)) {
        return Some(q);
    }
    if any(
        t,
        &[
            "screenshot",
            "bildschirmfoto",
            "einen screenshot",
            "ein bildschirmfoto",
            "screenshot machen",
            "bildschirm fotografieren",
        ],
    ) {
        return Some(Screenshot);
    }
    if any(
        t,
        &[
            "sperre den bildschirm",
            "bildschirm sperren",
            "pc sperren",
            "computer sperren",
            "sperre den pc",
            "sperre den computer",
        ],
    ) {
        return Some(Lock);
    }
    if let Some(rest) = [
        "lautstärke auf ",
        "stell die lautstärke auf ",
        "setz die lautstärke auf ",
        "lautstärke ",
    ]
    .iter()
    .find_map(|p| t.strip_prefix(p))
    {
        let rest = rest.trim_end_matches(" prozent").trim_end_matches(" %");
        if let Some(n) = number(rest).filter(|n| *n <= 100) {
            return Some(VolumeSet(n as u32));
        }
    }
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
        &[
            "nächster titel",
            "nächstes lied",
            "nächster song",
            "nächster track",
            "nächstes video",
            "titel weiter",
        ],
    ) {
        return Some(NextTrack);
    }
    if any(
        t,
        &[
            "vorheriger titel",
            "voriger titel",
            "letzter titel",
            "vorheriges lied",
            "letztes lied",
            "titel zurück",
        ],
    ) {
        return Some(PrevTrack);
    }
    if any(
        t,
        &[
            "ton aus",
            "stumm",
            "stummschalten",
            "ton an",
            "laut schalten",
            "stummschaltung aufheben",
        ],
    ) {
        return Some(Mute);
    }
    if any(
        t,
        &["lauter", "etwas lauter", "viel lauter", "mach lauter", "ton lauter"],
    ) {
        return Some(Volume(if t.starts_with("viel") { 10 } else { 5 }));
    }
    if any(
        t,
        &["leiser", "etwas leiser", "viel leiser", "mach leiser", "ton leiser"],
    ) {
        return Some(Volume(if t.starts_with("viel") { -10 } else { -5 }));
    }
    if any(
        t,
        &[
            "zeig den desktop",
            "zeige den desktop",
            "desktop zeigen",
            "alles minimieren",
            "alle fenster minimieren",
            "zum desktop",
        ],
    ) {
        return Some(Desktop);
    }
    if any(t, &["fenster minimieren", "minimiere das fenster", "minimieren"]) {
        return Some(Minimize);
    }
    if any(
        t,
        &[
            "fenster maximieren",
            "maximiere das fenster",
            "maximieren",
            "vollbild fenster",
        ],
    ) {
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
    if any(
        t,
        &[
            "nochmal",
            "noch mal",
            "noch einmal",
            "wiederhole das",
            "das gleiche nochmal",
            "mach das nochmal",
        ],
    ) {
        return Some(Again);
    }
    if any(
        t,
        &[
            "diktat",
            "diktieren",
            "diktiermodus",
            "schreib mit",
            "schreib alles mit",
            "diktat starten",
            "diktat an",
        ],
    ) {
        return Some(DictateOn);
    }
    if is_dictate_off(t) {
        return Some(DictateOff);
    }

    let t = norm(&whole_durations(&spoken_decimals(text)));
    let words: Vec<&str> = t.split(' ').collect();
    // "timer (auf|für) 10 minuten", "stell einen timer auf 5 minuten",
    // "wecker in 20 minuten"
    if let Some(i) = words
        .iter()
        .position(|w| *w == "timer" || *w == "wecker" || *w == "kurzzeitwecker")
    {
        let mut rest = &words[i + 1..];
        while let [w, tail @ ..] = rest
            && ["auf", "für", "in", "von", "stellen"].contains(w)
        {
            rest = tail;
        }
        if let Some((after, _)) = duration(rest) {
            return Some(remind(after, "Der Timer ist abgelaufen.".into()));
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
        // The time first ("in 20 minuten an die wäsche"), or last ("an die
        // wäsche in 20 minuten"): then it must end the sentence.
        if let Some((when, used)) = time(rest) {
            return Some(when.remind(&reminder_text(&rest[used..])));
        }
        for i in 1..rest.len() {
            if let Some((when, used)) = time(&rest[i..])
                && i + used == rest.len()
            {
                return Some(when.remind(&reminder_text(&rest[..i])));
            }
        }
    }
    None
}

enum When {
    After(Duration),
    At {
        hour: u32,
        minute: u32,
        twelve: bool,
        tomorrow: bool,
    },
}

impl When {
    fn remind(self, what: &str) -> Quick {
        let what = remind_line(what);
        match self {
            When::After(after) => remind(after, what),
            When::At {
                hour,
                minute,
                twelve,
                tomorrow,
            } => Quick::RemindAt {
                hour,
                minute,
                twelve,
                tomorrow,
                what,
            },
        }
    }
}

/// "in 20 minuten", "um 15 uhr", "morgen um halb acht", "um 9 uhr morgen".
fn time(words: &[&str]) -> Option<(When, usize)> {
    if let ["in", tail @ ..] = words {
        let (after, n) = duration(tail)?;
        return Some((When::After(after), n + 1));
    }
    let (day, rest) = match words {
        ["morgen" | "heute", tail @ ..] => (words.first(), tail),
        _ => (None, words),
    };
    let ["um", at, tail @ ..] = rest else { return None };
    let (hour, minute, twelve, n) = clock(at, tail)?;
    let mut used = usize::from(day.is_some()) + 2 + n;
    // "um 9 uhr morgen", but "um 9 uhr morgen früh aufstehen" stays.
    let after = words
        .get(used)
        .filter(|w| day.is_none() && ["morgen", "heute"].contains(w));
    used += usize::from(after.is_some());
    Some((
        When::At {
            hour,
            minute,
            twelve,
            tomorrow: day.or(after) == Some(&"morgen"),
        },
        used,
    ))
}

fn remind(after: Duration, what: String) -> Quick {
    match after.as_secs() {
        0 => Quick::Say("Null geht nicht. Sag mir eine Dauer, etwa „Timer 5 Minuten“.".into()),
        s if s > 366 * 86_400 => Quick::Say("Das ist mir zu lang, ein Jahr ist das Höchste.".into()),
        _ => Quick::Remind { after, what },
    }
}

/// Seconds from `now` (seconds since midnight) until a [`Quick::RemindAt`].
pub fn wait_until(now: u64, hour: u32, minute: u32, twelve: bool, tomorrow: bool) -> u64 {
    const DAY: u64 = 86_400;
    let at = u64::from(hour) * 3600 + u64::from(minute) * 60;
    if tomorrow {
        // "Morgen um drei" is the afternoon, "morgen um halb acht" is not.
        let at = if twelve && hour < 6 { at + DAY / 2 } else { at };
        return at + DAY - now;
    }
    let mut next = if at > now { at } else { at + DAY };
    if twelve && at + DAY / 2 > now && at + DAY / 2 < next {
        next = at + DAY / 2;
    }
    next - now
}

fn remind_line(what: &str) -> String {
    if what.is_empty() {
        "Erinnerung!".into()
    } else {
        format!("Erinnerung: {what}")
    }
}

/// "15 uhr", "15:30", "15 uhr 30", "halb vier", "viertel nach drei",
/// "zehn vor acht": hour, minute, whether it may be morning or afternoon,
/// and how many words of `tail` it took.
fn clock(time: &str, tail: &[&str]) -> Option<(u32, u32, bool, usize)> {
    let (h, m, mut twelve, mut used) = said_clock(time, tail)?;
    let mut hour = h;
    match tail.get(used) {
        Some(&("nachmittags" | "abends")) if h < 12 => (hour, twelve, used) = (h + 12, false, used + 1),
        Some(&("nachmittags" | "abends" | "morgens" | "früh" | "nachts" | "vormittags" | "mittags")) => {
            (twelve, used) = (false, used + 1);
        }
        _ => {}
    }
    Some((hour, m, twelve, used))
}

fn said_clock(time: &str, tail: &[&str]) -> Option<(u32, u32, bool, usize)> {
    let hour = |w: &&str| number(w).filter(|h| (1..=12).contains(h)).map(|h| h as u32 % 12);
    let before = |h: u32| (h + 11) % 12;
    let uhr = |n: usize| n + usize::from(tail.get(n) == Some(&"uhr"));
    match (time, tail) {
        ("halb", [h, ..]) => return Some((before(hour(h)?), 30, true, uhr(1))),
        ("dreiviertel", [h, ..]) => return Some((before(hour(h)?), 45, true, uhr(1))),
        ("viertel", ["nach", h, ..]) => return Some((hour(h)?, 15, true, uhr(2))),
        ("viertel", ["vor", h, ..]) => return Some((before(hour(h)?), 45, true, uhr(2))),
        (m, ["nach", h, ..]) => return Some((hour(h)?, number(m).filter(|m| *m < 30)? as u32, true, uhr(2))),
        (m, ["vor", h, ..]) => {
            let m = number(m).filter(|m| (1..30).contains(m))? as u32;
            return Some((before(hour(h)?), 60 - m, true, uhr(2)));
        }
        _ => {}
    }
    if let Some((h, m)) = time.split_once(':') {
        let (h, m) = (h.parse().ok()?, m.parse().ok()?);
        let used = usize::from(tail.first() == Some(&"uhr"));
        return (h < 24 && m < 60).then_some((h, m, false, used));
    }
    let h = u32::try_from(number(time)?).ok()?;
    if tail.first() != Some(&"uhr") {
        return None;
    }
    let m = tail.get(1).and_then(|w| number(w)).and_then(|m| u32::try_from(m).ok());
    // Nobody asks for "drei Uhr" at night without saying so.
    let twelve = (1..6).contains(&h);
    let used = 1 + usize::from(m.is_some());
    (h < 24 && m.unwrap_or(0) < 60).then_some((h, m.unwrap_or(0), twelve, used))
}

/// "klick auf den speichern knopf", "drück ok", "klick 3", "nummern zeigen"
fn press(t: &str) -> Option<Quick> {
    if any(
        t,
        &[
            "nummern zeigen",
            "zeig nummern",
            "zeige nummern",
            "zeig die nummern",
            "zeige die nummern",
            "nummern",
            "nummern an",
            "show numbers",
        ],
    ) {
        return Some(Quick::ShowNumbers);
    }
    if any(
        t,
        &[
            "nummern aus",
            "nummern weg",
            "keine nummern",
            "nummern ausblenden",
            "hide numbers",
        ],
    ) {
        return Some(Quick::HideNumbers);
    }
    const CLICK: &[&str] = &[
        "klick mal auf ",
        "klicke mal auf ",
        "drück mal auf ",
        "drück mal ",
        "drücke mal ",
        "klick auf ",
        "klicke auf ",
        "klick ",
        "klicke ",
        "drück auf ",
        "drücke auf ",
        "drück ",
        "drücke ",
        "tippe auf ",
        "tipp auf ",
        "nummer ",
        "click on ",
        "click ",
        "press ",
        "wähle ",
        "klicken auf ",
    ];
    const POINT: [&str; 6] = [
        "zeig auf ",
        "zeige auf ",
        "wo ist ",
        "wo ist der ",
        "wo ist die ",
        "point to ",
    ];
    let (rest, point) = if let Some(r) = POINT.iter().find_map(|p| t.strip_prefix(p)) {
        (r, true)
    } else {
        (CLICK.iter().find_map(|p| t.strip_prefix(p))?, false)
    };
    let mut r = rest.trim();
    for a in ["den ", "die ", "das ", "dem ", "der ", "auf ", "the "] {
        r = r.strip_prefix(a).unwrap_or(r);
    }
    for s in [
        " knopf",
        " button",
        " schaltfläche",
        " taste",
        " link",
        " feld",
        " reiter",
    ] {
        r = r.strip_suffix(s).unwrap_or(r);
    }
    if let Ok(n) = r.parse::<usize>() {
        return (!point && n > 0).then_some(Quick::PressNumber(n));
    }
    // A whole sentence ("klick auf den ersten treffer und kauf ihn") is a
    // task for the model, not a button name.
    if r.is_empty() || r.split(' ').count() > 4 || r.contains(" und ") {
        return None;
    }
    Some(if point {
        Quick::PointAt(r.to_string())
    } else {
        Quick::Press(r.to_string())
    })
}

const LISTS: [(&str, &str); 6] = [
    ("einkaufsliste", "Einkaufsliste"),
    ("einkaufszettel", "Einkaufsliste"),
    ("todo liste", "Aufgabenliste"),
    ("to do liste", "Aufgabenliste"),
    ("aufgabenliste", "Aufgabenliste"),
    ("merkliste", "Merkliste"),
];

/// "setz milch und eier auf die einkaufsliste", "was steht auf der
/// einkaufsliste", "lösche die einkaufsliste".
fn list(t: &str) -> Option<Quick> {
    let (key, name) = LISTS.iter().find(|(k, _)| t.contains(k))?;
    let name = name.to_string();
    let before = t.split(key).next()?.trim();
    if t.starts_with("was steht") || t.starts_with("lies") || t.starts_with("zeig") || before.is_empty() {
        return Some(Quick::ListRead(name));
    }
    if ["lösche", "leere", "lösch"].iter().any(|w| t.starts_with(w)) && before.split(' ').count() <= 3 {
        return Some(Quick::ListClear(name));
    }
    let mut what = before;
    for lead in [
        "setz ",
        "setze ",
        "schreib ",
        "schreibe ",
        "pack ",
        "füge ",
        "trag ",
        "nimm ",
    ] {
        what = what.strip_prefix(lead).unwrap_or(what);
    }
    for tail in [
        " auf die",
        " auf meine",
        " zur",
        " zu der",
        " zu meiner",
        " in die",
        " auf den",
        " auf",
    ] {
        what = what.strip_suffix(tail).unwrap_or(what);
    }
    let items: Vec<String> = what
        .replace(" und ", ",")
        .split(',')
        .map(|i| i.trim().to_string())
        .filter(|i| !i.is_empty())
        .collect();
    (!items.is_empty() && what != before).then_some(Quick::ListAdd { list: name, items })
}

/// "wie wird das wetter", "wetter in bremen", "wie ist das wetter in köln",
/// and with "morgen" or "übermorgen" anywhere in it the forecast for that
/// day. Without it, "wie wird das wetter morgen" went to the model, which
/// opened a weather site and set out to fill in its form (18.12.2026).
fn weather(t: &str) -> Option<Quick> {
    if !t.contains("wetter") {
        return None;
    }
    let words: Vec<&str> = t.split(' ').collect();
    let day = if words.contains(&"übermorgen") {
        2
    } else if words.contains(&"morgen") {
        1
    } else {
        0
    };
    if day > 0 {
        let rest: Vec<&str> = words
            .iter()
            .copied()
            .filter(|w| !matches!(*w, "morgen" | "übermorgen" | "früh" | "am" | "für"))
            .collect();
        return match weather_now(&rest.join(" "))? {
            Quick::Weather(p) => Some(Quick::WeatherDay(p, day)),
            _ => None,
        };
    }
    weather_now(t)
}

fn weather_now(t: &str) -> Option<Quick> {
    if t.split(' ').count() > 8 {
        return None;
    }
    let lead = [
        "wie wird das wetter",
        "wie ist das wetter",
        "wetter",
        "wie wird das wetter heute",
        "wie ist das wetter heute",
        "das wetter",
    ];
    if any(t, &lead) {
        return Some(Quick::Weather(None));
    }
    let (head, place) = t.rsplit_once(" in ")?;
    (lead.contains(&head) && !place.is_empty()).then(|| Quick::Weather(Some(place.to_string())))
}

const CALC_LEAD: [&str; 9] = [
    "was ist ",
    "was sind ",
    "wie viel ist ",
    "wieviel ist ",
    "wie viel sind ",
    "wieviel sind ",
    "berechne ",
    "rechne ",
    "was ergibt ",
];

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Op(char),
    Open,
    Close,
    Root,
}

fn tokens(e: &str) -> Option<Vec<Tok>> {
    let mut out = Vec::new();
    let words: Vec<String> = e
        .replace("geteilt durch", " / ")
        .replace("dividiert durch", " / ")
        .replace("multipliziert mit", " * ")
        .replace("prozent von", " % ")
        .replace("% von", " % ")
        .replace("wurzel aus", " √ ")
        .replace("hoch", " ^ ")
        .chars()
        .flat_map(|c| match c {
            '+' | '*' | '/' | '^' | '(' | ')' | '×' | '÷' | '√' => vec![' ', c, ' '],
            _ => vec![c],
        })
        .collect::<String>()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    for w in &words {
        let w = w.trim_end_matches(['?', '!']);
        let w = w.strip_suffix('.').unwrap_or(w);
        let op = match w {
            "+" | "plus" => Some('+'),
            "-" | "minus" | "weniger" => Some('-'),
            "*" | "x" | "×" | "mal" => Some('*'),
            "/" | ":" | "÷" | "durch" => Some('/'),
            "^" => Some('^'),
            "%" => Some('%'),
            _ => None,
        };
        if let Some(o) = op {
            out.push(Tok::Op(o));
        } else if w == "(" {
            out.push(Tok::Open);
        } else if w == ")" {
            out.push(Tok::Close);
        } else if w == "√" {
            out.push(Tok::Root);
        } else if w.is_empty() {
        } else if let Some(n) = number(w) {
            out.push(Tok::Num(n as f64));
        } else {
            // "1.000", "12,5", "3.5", "-4"
            let n = if w.len() > 4 && w.split('.').skip(1).all(|g| g.len() == 3) && !w.contains(',') {
                w.replace('.', "")
            } else {
                w.replace(',', ".")
            };
            out.push(Tok::Num(n.parse().ok()?));
        }
    }
    Some(out)
}

struct P {
    t: Vec<Tok>,
    i: usize,
}

impl P {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        while let Some(Tok::Op(o @ ('+' | '-'))) = self.peek().cloned() {
            self.i += 1;
            let r = self.product()?;
            v = if o == '+' { v + r } else { v - r };
        }
        Some(v)
    }
    fn product(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        while let Some(Tok::Op(o @ ('*' | '/' | '%'))) = self.peek().cloned() {
            self.i += 1;
            let r = self.power()?;
            v = match o {
                '*' => v * r,
                '/' => v / r,
                _ => v / 100.0 * r,
            };
        }
        Some(v)
    }
    fn power(&mut self) -> Option<f64> {
        let b = self.atom()?;
        if let Some(Tok::Op('^')) = self.peek() {
            self.i += 1;
            return Some(b.powf(self.power()?));
        }
        Some(b)
    }
    fn atom(&mut self) -> Option<f64> {
        let t = self.peek()?.clone();
        self.i += 1;
        match t {
            Tok::Num(n) => Some(n),
            Tok::Op('-') => Some(-self.atom()?),
            Tok::Root => Some(self.atom()?.sqrt()),
            Tok::Open => {
                let v = self.sum()?;
                (self.peek() == Some(&Tok::Close)).then(|| self.i += 1)?;
                Some(v)
            }
            _ => None,
        }
    }
}

/// "Was ist 12 mal 7?", "rechne 15 prozent von 80", "wurzel aus 144":
/// only when the whole rest is a sum with at least one operation.
pub fn calc(text: &str) -> Option<(String, f64)> {
    let t = spoken_decimals(text).to_lowercase();
    let t = t.trim_end_matches(['?', '!', '.']).trim();
    let rest = CALC_LEAD.iter().find_map(|l| t.strip_prefix(l)).unwrap_or(t);
    let toks = tokens(rest)?;
    if !toks.iter().any(|k| matches!(k, Tok::Op(_) | Tok::Root))
        || !matches!(toks.first(), Some(Tok::Num(_) | Tok::Root | Tok::Open | Tok::Op('-')))
    {
        return None;
    }
    let mut p = P { t: toks, i: 0 };
    let v = p.sum()?;
    (p.i == p.t.len() && v.is_finite()).then(|| (rest.to_string(), v))
}

/// 84 → "84", 2.5 → "2,5", 1/3 → "0,333333"; thousands with dots.
pub fn german_number(v: f64) -> String {
    let r = (v * 1e6).round() / 1e6;
    let s = format!("{r:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    let (sign, digits) = int.strip_prefix('-').map_or(("", int), |d| ("-", d));
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(c);
    }
    if frac.is_empty() {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped},{frac}")
    }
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
    out = out
        .replace("\n\n. ", "\n\n")
        .replace("\n\n, ", "\n\n")
        .replace("\n. ", "\n")
        .replace("\n, ", "\n");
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
            Some(Remind {
                after: Duration::from_secs(600),
                what: "Der Timer ist abgelaufen.".into()
            })
        );
        assert_eq!(
            parse("Timer fünf Minuten"),
            Some(Remind {
                after: Duration::from_secs(300),
                what: "Der Timer ist abgelaufen.".into()
            })
        );
        assert_eq!(
            parse("Erinnere mich in 20 Minuten an die Wäsche"),
            Some(Remind {
                after: Duration::from_secs(1200),
                what: "Erinnerung: die Wäsche".into()
            })
        );
        assert_eq!(
            parse("Erinnere mich in einer halben Stunde, dass ich Anna anrufe"),
            Some(Remind {
                after: Duration::from_secs(1800),
                what: "Erinnerung: ich Anna anrufe".into()
            })
        );
        assert_eq!(
            parse("Erinnere mich um 15 Uhr an den Termin"),
            Some(RemindAt {
                hour: 15,
                minute: 0,
                twelve: false,
                tomorrow: false,
                what: "Erinnerung: den Termin".into()
            })
        );
        assert_eq!(
            parse("erinnere mich um 9:30 an Tabletten"),
            Some(RemindAt {
                hour: 9,
                minute: 30,
                twelve: false,
                tomorrow: false,
                what: "Erinnerung: Tabletten".into()
            })
        );
        assert_eq!(parse("Erinnere mich irgendwann"), None);
    }

    #[test]
    fn spoken_numbers_and_times() {
        for (w, n) in [
            ("neunzig", 90),
            ("fünfundzwanzig", 25),
            ("einundzwanzig", 21),
            ("dreizehn", 13),
            ("siebzehn", 17),
            ("zweihundertfünfzig", 250),
            ("tausend", 1000),
            ("dreitausendzweihundert", 3200),
        ] {
            assert_eq!(number(w), Some(n), "{w}");
        }
        for w in ["hund", "undzwanzig", "zehnzehn", "und", "hundertx", ""] {
            assert_eq!(number(w), None, "{w}");
        }
        let after = |t: &str| match parse(t) {
            Some(Remind { after, .. }) => after.as_secs(),
            q => panic!("{t}: {q:?}"),
        };
        assert_eq!(after("Timer neunzig Sekunden"), 90);
        assert_eq!(after("Timer 1 Stunde und 30 Minuten"), 5400);
        assert_eq!(after("Timer 1,5 Stunden"), 5400);
        assert_eq!(after("Timer zwei Komma fünf Minuten"), 150);
        assert_eq!(after("Timer eine Viertelstunde"), 900);
        assert_eq!(after("Timer 5000 Stunden"), 18_000_000);
        for t in ["Timer 0 Minuten", "Timer 99999 Stunden"] {
            assert!(matches!(parse(t), Some(Say(_))), "{t}");
        }
        assert_eq!(parse("Timer 99999999999999999 Stunden"), None);
        assert_eq!(
            parse("Erinnere mich an den Tee in zehn Minuten"),
            Some(Remind {
                after: Duration::from_secs(600),
                what: "Erinnerung: den Tee".into()
            })
        );
        let at = |t: &str| match parse(t) {
            Some(RemindAt {
                hour,
                minute,
                twelve,
                tomorrow,
                what,
            }) => (hour, minute, twelve, tomorrow, what),
            q => panic!("{t}: {q:?}"),
        };
        let bare = || "Erinnerung!".to_string();
        assert_eq!(at("Erinnere mich um viertel nach drei"), (3, 15, true, false, bare()));
        assert_eq!(at("Erinnere mich um viertel vor eins"), (0, 45, true, false, bare()));
        assert_eq!(at("Erinnere mich um halb acht abends"), (19, 30, false, false, bare()));
        assert_eq!(at("Erinnere mich um zehn vor acht"), (7, 50, true, false, bare()));
        assert_eq!(
            at("Erinnere mich morgen um 9 Uhr an den Zahnarzt"),
            (9, 0, false, true, "Erinnerung: den Zahnarzt".into())
        );
        assert_eq!(
            at("Erinnere mich an den Zahnarzt morgen um 9 Uhr"),
            (9, 0, false, true, "Erinnerung: den Zahnarzt".into())
        );
        let h = |h: u64| h * 3600;
        // Ten in the morning: a quarter past three is this afternoon.
        assert_eq!(wait_until(h(10), 3, 15, true, false), h(5) + 900);
        assert_eq!(wait_until(h(16), 3, 15, true, false), h(11) + 900);
        assert_eq!(wait_until(h(1), 3, 15, true, false), h(2) + 900);
        assert_eq!(wait_until(h(10), 9, 0, false, false), h(23));
        assert_eq!(wait_until(h(10), 7, 30, true, true), h(21) + 1800);
        assert_eq!(wait_until(h(10), 3, 0, true, true), h(29));
    }

    #[test]
    fn sums() {
        let c = |t: &str| calc(t).map(|(_, v)| v);
        assert_eq!(c("Was ist 12 mal 7?"), Some(84.0));
        assert_eq!(c("rechne 15 Prozent von 80"), Some(12.0));
        assert_eq!(c("wie viel ist 2 hoch 10"), Some(1024.0));
        assert_eq!(c("12,5 + 7,5"), Some(20.0));
        assert_eq!(c("was ist 1.000 geteilt durch 8"), Some(125.0));
        assert_eq!(c("Was ist (3 + 4) * 2"), Some(14.0));
        assert_eq!(c("Wurzel aus 144"), Some(12.0));
        assert_eq!(c("was ist drei mal vier"), Some(12.0));
        assert_eq!(c("was ist zwei komma fünf mal vier"), Some(10.0));
        assert_eq!(c("was sind fünfundzwanzig Prozent von zweihundert"), Some(50.0));
        assert_eq!(c("Was ist das?"), None);
        assert_eq!(c("was ist 42"), None);
        assert_eq!(c("öffne Outlook"), None);
        assert_eq!(german_number(84.0), "84");
        assert_eq!(german_number(1234567.5), "1.234.567,5");
        assert_eq!(german_number(1.0 / 3.0), "0,333333");
        assert_eq!(german_number(-2.0), "-2");
    }

    #[test]
    fn weather_lists_and_more() {
        assert_eq!(parse("Wie wird das Wetter?"), Some(Weather(None)));
        assert_eq!(parse("Wie wird das Wetter morgen?"), Some(WeatherDay(None, 1)));
        assert_eq!(parse("Wie wird morgen das Wetter"), Some(WeatherDay(None, 1)));
        assert_eq!(parse("Wetter übermorgen"), Some(WeatherDay(None, 2)));
        assert_eq!(
            parse("Wie wird das Wetter morgen in Bremen"),
            Some(WeatherDay(Some("Bremen".into()), 1))
        );
        assert_eq!(parse("Öffne die Wetter-App morgen"), None);
        assert_eq!(
            parse("Wie ist das Wetter in Bremen"),
            Some(Weather(Some("Bremen".into())))
        );
        assert_eq!(parse("Öffne die Wetter-App und suche Bremen"), None);
        assert_eq!(
            parse("Setz Milch und Eier auf die Einkaufsliste"),
            Some(ListAdd {
                list: "Einkaufsliste".into(),
                items: vec!["Milch".into(), "Eier".into()]
            })
        );
        assert_eq!(
            parse("Was steht auf der Einkaufsliste?"),
            Some(ListRead("Einkaufsliste".into()))
        );
        assert_eq!(parse("Einkaufsliste"), Some(ListRead("Einkaufsliste".into())));
        assert_eq!(
            parse("Lösche die Einkaufsliste"),
            Some(ListClear("Einkaufsliste".into()))
        );
        assert_eq!(
            parse("schreib Zahnarzt anrufen auf die To-do-Liste"),
            Some(ListAdd {
                list: "Aufgabenliste".into(),
                items: vec!["Zahnarzt anrufen".into()]
            })
        );
        assert_eq!(parse("Mach einen Screenshot"), Some(Screenshot));
        assert_eq!(parse("Sperre den Bildschirm"), Some(Lock));
        for (t, p) in [
            ("Fahre den PC herunter.", super::Power::Shutdown),
            ("Fahr den Computer runter", super::Power::Shutdown),
            ("PC ausschalten", super::Power::Shutdown),
            ("Mach den Rechner aus", super::Power::Shutdown),
            ("Schalte bitte den PC aus!", super::Power::Shutdown),
            ("Herunterfahren", super::Power::Shutdown),
            ("Starte den PC neu", super::Power::Restart),
            ("Windows neu starten", super::Power::Restart),
            ("Schicke den PC in den Energiesparmodus", super::Power::Sleep),
            ("Versetze den PC in den Ruhezustand", super::Power::Hibernate),
        ] {
            assert_eq!(parse(t), Some(Power(p)), "{t}");
        }
        for t in [
            "Wie fahre ich den PC herunter",
            "Fahre den PC nicht herunter",
            "Öffne den Rechner",
            "Schalte die Musik aus",
            "Ausschalten",
            "PC",
            "Schreibe PC ausschalten",
        ] {
            assert!(super::power(t).is_none(), "{t}");
        }
        assert_eq!(parse("Lautstärke auf 30 Prozent"), Some(VolumeSet(30)));
        assert_eq!(parse("Lautstärke auf zwanzig"), Some(VolumeSet(20)));
    }

    #[test]
    fn buttons_by_name_and_number() {
        assert_eq!(parse("Klick auf Speichern"), Some(Press("Speichern".into())));
        assert_eq!(parse("Drück den OK-Knopf"), Some(Press("OK".into())));
        assert_eq!(parse("Zeig auf Suchen"), Some(PointAt("Suchen".into())));
        assert_eq!(parse("Nummern zeigen"), Some(ShowNumbers));
        assert_eq!(parse("Klick 3"), Some(PressNumber(3)));
        assert_eq!(parse("Nummer 12"), Some(PressNumber(12)));
        assert_eq!(parse("Klick auf Mal"), Some(Press("Mal".into())));
        assert_eq!(parse("Klick mal auf Speichern"), Some(Press("Speichern".into())));
        assert_eq!(parse("klick auf das erste Produkt und leg es in den Warenkorb"), None);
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
