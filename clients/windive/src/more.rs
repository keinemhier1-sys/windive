//! More everyday commands without a model: windows to the side and to
//! the front by name, unit conversion, dates ("wie viele Tage bis
//! Weihnachten"), the running timers, and the clipboard read aloud. Only
//! the words and the arithmetic are here (tested); ui.rs carries them out.

#[derive(Debug, Clone, PartialEq)]
pub enum More {
    SnapLeft,
    SnapRight,
    /// "Wechsle zu Outlook": that app's window to the front.
    SwitchTo(String),
    /// "5 Meilen in Kilometer": the answer, ready to say.
    Convert(String),
    /// Days from today until this date (next one when no year is said).
    DaysUntil {
        day: u32,
        month: u32,
        year: Option<i32>,
        name: String,
    },
    /// "Welcher Wochentag ist der 24.12.?"
    Weekday {
        day: u32,
        month: u32,
        year: Option<i32>,
    },
    Week,
    TimersList,
    TimersClear,
    ReadClipboard,
}

/// Lowercase words; dots, commas and slashes stay (dates, decimals, km/h).
fn words(text: &str) -> String {
    let t: String = text
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " .,/°".contains(c) {
                c
            } else {
                ' '
            }
        })
        .collect();
    let mut t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    while t.ends_with('.') || t.ends_with(',') {
        t.pop();
    }
    let mut s = t.as_str();
    for lead in [
        "bitte ",
        "windive ",
        "windy ",
        "kannst du ",
        "könntest du ",
        "sag mir ",
        "sag mal ",
    ] {
        s = s.strip_prefix(lead).unwrap_or(s);
    }
    s.trim_end_matches(" bitte").trim().to_string()
}

pub fn parse(text: &str) -> Option<More> {
    use More::*;
    // `words` drops the sign: "-5 Grad" was converted as 5 (19.12.2026).
    let signed: Vec<String> = text
        .split_whitespace()
        .map(|w| match w.strip_prefix(['-', '−', '–']) {
            Some(n) if n.starts_with(|c: char| c.is_ascii_digit()) => format!("minus {n}"),
            _ => w.to_string(),
        })
        .collect();
    let t = words(&crate::quick::spoken_decimals(&signed.join(" ")));
    let t = t.as_str();
    let is = |list: &[&str]| list.contains(&t);
    if is(&[
        "fenster links",
        "fenster nach links",
        "fenster an den linken rand",
        "fenster links andocken",
        "links andocken",
        "nach links andocken",
        "fenster auf die linke seite",
    ]) {
        return Some(SnapLeft);
    }
    if is(&[
        "fenster rechts",
        "fenster nach rechts",
        "fenster an den rechten rand",
        "fenster rechts andocken",
        "rechts andocken",
        "nach rechts andocken",
        "fenster auf die rechte seite",
    ]) {
        return Some(SnapRight);
    }
    if is(&[
        "welche timer laufen",
        "welche timer laufen gerade",
        "welche erinnerungen gibt es",
        "welche erinnerungen habe ich",
        "welche erinnerungen laufen",
        "zeig die timer",
        "zeig meine erinnerungen",
        "timer anzeigen",
        "erinnerungen anzeigen",
        "laufende timer",
    ]) {
        return Some(TimersList);
    }
    if is(&[
        "timer löschen",
        "alle timer löschen",
        "timer abbrechen",
        "alle timer abbrechen",
        "erinnerungen löschen",
        "alle erinnerungen löschen",
        "timer aus",
        "timer stoppen",
    ]) {
        return Some(TimersClear);
    }
    if is(&[
        "lies die zwischenablage vor",
        "zwischenablage vorlesen",
        "was ist in der zwischenablage",
        "was steht in der zwischenablage",
        "was habe ich kopiert",
        "was hab ich kopiert",
        "lies vor was ich kopiert habe",
    ]) {
        return Some(ReadClipboard);
    }
    if is(&[
        "welche kalenderwoche haben wir",
        "welche kalenderwoche ist",
        "welche kalenderwoche ist heute",
        "welche kw haben wir",
        "welche woche haben wir",
        "kalenderwoche",
    ]) {
        return Some(Week);
    }
    if let Some(app) = switch(t) {
        return Some(SwitchTo(app));
    }
    if let Some(d) = date(t) {
        return Some(d);
    }
    convert(t).map(Convert)
}

fn switch(t: &str) -> Option<String> {
    let rest = [
        "wechsel zu ",
        "wechsle zu ",
        "wechsele zu ",
        "wechsel zum ",
        "wechsle zum ",
        "wechsel auf ",
        "wechsle auf ",
        "wechsel in ",
        "wechsle in ",
        "zurück zu ",
        "zurück zum ",
        "hol ",
        "bring ",
    ]
    .iter()
    .find_map(|p| t.strip_prefix(p))?;
    let rest = rest
        .trim_end_matches(" nach vorne")
        .trim_end_matches(" nach vorn")
        .trim_end_matches(" in den vordergrund")
        .trim_end_matches(" wechseln");
    let rest = ["das ", "den ", "die ", "dem "]
        .iter()
        .find_map(|a| rest.strip_prefix(a))
        .unwrap_or(rest);
    let rest = rest.trim_end_matches(" fenster").trim();
    // A name, not a sentence: "hol mir einen Kaffee" goes to the model.
    (!rest.is_empty() && rest.split(' ').count() <= 2 && !rest.contains(" und ") && !rest.starts_with("mir "))
        .then(|| rest.to_string())
}

/// A day: "24.12.", "24.12.2027", "weihnachten", "silvester", "neujahr",
/// "heiligabend".
fn day(s: &str) -> Option<(u32, u32, Option<i32>, String)> {
    let s = s
        .trim()
        .trim_start_matches("zum ")
        .trim_start_matches("den ")
        .trim_start_matches("der ")
        .trim();
    let named = [
        ("weihnachten", 24, 12, "Weihnachten"),
        ("heiligabend", 24, 12, "Heiligabend"),
        ("silvester", 31, 12, "Silvester"),
        ("neujahr", 1, 1, "Neujahr"),
    ];
    if let Some((_, d, m, n)) = named.iter().find(|(w, ..)| s == *w) {
        return Some((*d, *m, None, (*n).to_string()));
    }
    let parts: Vec<&str> = s.split('.').filter(|p| !p.is_empty()).collect();
    let (d, m) = (parts.first()?.parse().ok()?, parts.get(1)?.parse().ok()?);
    let y = match parts.get(2) {
        // "24.12.27"
        Some(y) => Some(y.parse().map(|n: i32| if y.len() <= 2 { 2000 + n } else { n }).ok()?),
        None => None,
    };
    (parts.len() <= 3 && (1..=31).contains(&d) && (1..=12).contains(&m)).then(|| (d, m, y, s.to_string()))
}

fn date(t: &str) -> Option<More> {
    for lead in [
        "wie viele tage noch bis ",
        "wie viele tage bis ",
        "wieviele tage bis ",
        "wieviele tage noch bis ",
        "wie lange noch bis ",
        "wie lange ist es noch bis ",
        "tage bis ",
    ] {
        if let Some((day, month, year, name)) = t.strip_prefix(lead).and_then(day) {
            return Some(More::DaysUntil { day, month, year, name });
        }
    }
    for lead in [
        "welcher wochentag ist der ",
        "welcher tag ist der ",
        "was für ein tag ist der ",
        "welcher wochentag ist ",
        "was für ein wochentag ist der ",
        "auf welchen tag fällt der ",
        "auf welchen tag fällt ",
        "auf welchen wochentag fällt ",
    ] {
        if let Some((day, month, year, _)) = t.strip_prefix(lead).and_then(day) {
            return Some(More::Weekday { day, month, year });
        }
    }
    None
}

/// Days since 1970-01-01 for a date (proleptic Gregorian).
pub fn days(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

const WEEKDAYS: [&str; 7] = [
    "Donnerstag",
    "Freitag",
    "Samstag",
    "Sonntag",
    "Montag",
    "Dienstag",
    "Mittwoch",
];

/// The 31st of April and the 29th of February 2027 do not exist.
fn exists(y: i32, m: u32, d: u32) -> bool {
    let next = if m == 12 { days(y + 1, 1, 1) } else { days(y, m + 1, 1) };
    days(y, m, d) < next
}

fn weekday(y: i32, m: u32, d: u32) -> &'static str {
    WEEKDAYS[days(y, m, d).rem_euclid(7) as usize]
}

/// ISO calendar week.
pub fn iso_week(y: i32, m: u32, d: u32) -> u32 {
    let n = days(y, m, d);
    let wd = (n + 3).rem_euclid(7); // Monday 0
    let thursday = n - wd + 3;
    // The year of that Thursday owns the week.
    let mut ty = y;
    if thursday < days(ty, 1, 1) {
        ty -= 1;
    } else if thursday >= days(ty + 1, 1, 1) {
        ty += 1;
    }
    ((thursday - days(ty, 1, 1)) / 7 + 1) as u32
}

/// The sentence for a date question, given today.
pub fn date_answer(q: &More, today: (i32, u32, u32)) -> Option<String> {
    let (ty, tm, td) = today;
    let now = days(ty, tm, td);
    match q {
        More::Week => Some(format!("Wir haben Kalenderwoche {}.", iso_week(ty, tm, td))),
        More::Weekday { day, month, year } => {
            let y = year.unwrap_or(ty);
            if !exists(y, *month, *day) {
                return Some(format!("Den {day}.{month}.{y} gibt es nicht."));
            }
            Some(format!("Der {day}.{month}.{y} ist ein {}.", weekday(y, *month, *day)))
        }
        More::DaysUntil { day, month, year, name } => {
            let mut y = year.unwrap_or(ty);
            if year.is_none() && days(y, *month, *day) < now {
                y += 1;
            }
            if !exists(y, *month, *day) {
                return Some(format!("Den {day}.{month}.{y} gibt es nicht."));
            }
            let n = days(y, *month, *day) - now;
            let name = if name.contains('.') {
                format!("zum {day}.{month}.{y}")
            } else {
                format!("{name} {y}")
            };
            Some(match n {
                0 => format!("{name} ist heute."),
                1 => format!("Noch 1 Tag bis {name}."),
                n if n < 0 => format!("{name} ist schon {} Tage her.", -n),
                n => format!("Noch {n} Tage bis {name} ({}).", weekday(y, *month, *day)),
            })
        }
        _ => None,
    }
}

/// Units: (said forms, kind, factor to the base unit, name to say).
const UNITS: [(&[&str], &str, f64, &str); 22] = [
    (&["km", "kilometer", "kilometern"], "len", 1000.0, "Kilometer"),
    (&["m", "meter", "metern"], "len", 1.0, "Meter"),
    (&["cm", "zentimeter", "zentimetern"], "len", 0.01, "Zentimeter"),
    (&["mm", "millimeter", "millimetern"], "len", 0.001, "Millimeter"),
    (&["meile", "meilen"], "len", 1609.344, "Meilen"),
    (&["fuß", "fuss", "feet", "ft"], "len", 0.3048, "Fuß"),
    (&["zoll", "inch", "inches"], "len", 0.0254, "Zoll"),
    (&["yard", "yards"], "len", 0.9144, "Yard"),
    (&["kg", "kilo", "kilogramm"], "mass", 1000.0, "Kilogramm"),
    (&["g", "gramm"], "mass", 1.0, "Gramm"),
    (&["t", "tonne", "tonnen"], "mass", 1_000_000.0, "Tonnen"),
    (
        &["pfund", "lb", "lbs", "pound", "pounds"],
        "mass",
        453.592_37,
        "Pfund (lb)",
    ),
    (
        &["unze", "unzen", "oz", "ounce", "ounces"],
        "mass",
        28.349_523_125,
        "Unzen",
    ),
    (&["l", "liter", "litern"], "vol", 1.0, "Liter"),
    (&["ml", "milliliter"], "vol", 0.001, "Milliliter"),
    (
        &["gallone", "gallonen", "gallon", "gallons"],
        "vol",
        3.785_411_784,
        "Gallonen",
    ),
    (
        &["km/h", "kmh", "kilometer pro stunde", "stundenkilometer"],
        "speed",
        1.0,
        "km/h",
    ),
    (&["mph", "meilen pro stunde"], "speed", 1.609_344, "mph"),
    (&["knoten"], "speed", 1.852, "Knoten"),
    (&["celsius", "grad celsius", "°c", "grad"], "temp", 0.0, "Grad Celsius"),
    (&["fahrenheit", "grad fahrenheit", "°f"], "temp", 0.0, "Grad Fahrenheit"),
    (&["kelvin"], "temp", 0.0, "Kelvin"),
];

fn unit(s: &str) -> Option<&'static (&'static [&'static str], &'static str, f64, &'static str)> {
    UNITS.iter().find(|(forms, ..)| forms.contains(&s.trim()))
}

fn amount(s: &str) -> Option<f64> {
    let s = s.trim();
    if let Some(rest) = s.strip_prefix("minus ").or_else(|| s.strip_prefix('-')) {
        return amount(rest).map(|v| -v);
    }
    if let Some(n) = crate::quick::number(s) {
        return Some(n as f64);
    }
    let small = [
        ("ein", 1.0),
        ("eine", 1.0),
        ("einen", 1.0),
        ("einem", 1.0),
        ("zwei", 2.0),
        ("drei", 3.0),
        ("vier", 4.0),
        ("fünf", 5.0),
        ("zehn", 10.0),
        ("hundert", 100.0),
        ("tausend", 1000.0),
    ];
    if let Some((_, v)) = small.iter().find(|(w, _)| *w == s) {
        return Some(*v);
    }
    let s = if s.contains(',') {
        s.replace('.', "").replace(',', ".")
    } else {
        s.to_string()
    };
    s.parse().ok()
}

fn to_celsius(v: f64, name: &str) -> f64 {
    match name {
        "Grad Fahrenheit" => (v - 32.0) * 5.0 / 9.0,
        "Kelvin" => v - 273.15,
        _ => v,
    }
}

fn from_celsius(c: f64, name: &str) -> f64 {
    match name {
        "Grad Fahrenheit" => c * 9.0 / 5.0 + 32.0,
        "Kelvin" => c + 273.15,
        _ => c,
    }
}

/// "1.234,5", at most two decimals, no trailing zeros.
fn say(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    let s = format!("{r:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    let (int, frac) = s.split_once('.').map_or((s, ""), |(a, b)| (a, b));
    let neg = int.starts_with('-');
    let digits = int.trim_start_matches('-');
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(c);
    }
    let int = if neg { format!("-{grouped}") } else { grouped };
    if frac.is_empty() { int } else { format!("{int},{frac}") }
}

/// "wie viel sind 5 meilen in kilometer" -> "5 Meilen sind 8,05 Kilometer."
pub fn convert(t: &str) -> Option<String> {
    let mut s = t;
    for lead in [
        "wie viel sind ",
        "wieviel sind ",
        "wie viele sind ",
        "was sind ",
        "rechne ",
        "umrechnen ",
        "wandle ",
        "konvertiere ",
        "wie viel ist ",
        "wieviel ist ",
    ] {
        s = s.strip_prefix(lead).unwrap_or(s);
    }
    let s = s
        .trim_end_matches(" um")
        .trim_end_matches(" umrechnen")
        .trim_end_matches(" sind das")
        .trim_end_matches(" ist das");
    let (from, to) = s.rsplit_once(" in ")?;
    let from = from.trim();
    // "minus 5 grad": the sign belongs to the number.
    let cut = from.strip_prefix("minus ").map_or(0, |_| "minus ".len());
    let gap = cut + from[cut..].find(' ')?;
    let (num, from_unit) = (&from[..gap], &from[gap + 1..]);
    let v = amount(num)?;
    let a = unit(from_unit)?;
    let b = unit(to.trim_start_matches("grad ").trim()).or_else(|| unit(to))?;
    if a.1 != b.1 {
        return None;
    }
    let r = if a.1 == "temp" {
        from_celsius(to_celsius(v, a.3), b.3)
    } else {
        v * a.2 / b.2
    };
    Some(format!("{} {} sind {} {}.", say(v), a.3, say(r), b.3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_and_switching() {
        assert_eq!(parse("Fenster nach links"), Some(More::SnapLeft));
        assert_eq!(parse("bitte Fenster rechts andocken"), Some(More::SnapRight));
        assert_eq!(parse("Wechsle zu Outlook"), Some(More::SwitchTo("outlook".into())));
        assert_eq!(
            parse("Bring das Chrome Fenster nach vorne"),
            Some(More::SwitchTo("chrome".into()))
        );
        assert_eq!(parse("Hol mir einen Kaffee"), None);
        assert_eq!(parse("wechsle zu Outlook und schreib Anna"), None);
    }

    #[test]
    fn converts_units_and_temperatures() {
        assert_eq!(
            parse("Wie viel sind 5 Meilen in Kilometer?").unwrap(),
            More::Convert("5 Meilen sind 8,05 Kilometer.".into())
        );
        assert_eq!(
            convert("100 fahrenheit in celsius").unwrap(),
            "100 Grad Fahrenheit sind 37,78 Grad Celsius."
        );
        assert_eq!(
            convert("rechne 2,5 kg in pfund um").unwrap(),
            "2,5 Kilogramm sind 5,51 Pfund (lb)."
        );
        assert_eq!(convert("1500 m in km").unwrap(), "1.500 Meter sind 1,5 Kilometer.");
        assert_eq!(
            convert("20 grad in fahrenheit").unwrap(),
            "20 Grad Celsius sind 68 Grad Fahrenheit."
        );
        let c = |t: &str| match parse(t) {
            Some(More::Convert(s)) => s,
            q => panic!("{t}: {q:?}"),
        };
        assert_eq!(
            c("Minus 5 Grad in Fahrenheit"),
            "-5 Grad Celsius sind 23 Grad Fahrenheit."
        );
        assert_eq!(c("-5 Grad in Fahrenheit"), "-5 Grad Celsius sind 23 Grad Fahrenheit.");
        assert_eq!(
            c("0 Fahrenheit in Celsius"),
            "0 Grad Fahrenheit sind -17,78 Grad Celsius."
        );
        assert_eq!(c("1,5 Meilen in Kilometer"), "1,5 Meilen sind 2,41 Kilometer.");
        assert_eq!(c("zwei komma fünf Liter in Gallonen"), "2,5 Liter sind 0,66 Gallonen.");
        assert_eq!(c("zwanzig Zoll in Zentimeter"), "20 Zoll sind 50,8 Zentimeter.");
        assert_eq!(convert("5 meilen in kilogramm"), None);
        assert_eq!(convert("100 euro in dollar"), None);
    }

    #[test]
    fn dates() {
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(weekday(2026, 12, 18), "Freitag");
        assert_eq!(weekday(2027, 12, 24), "Freitag");
        assert_eq!(iso_week(2026, 12, 18), 51);
        assert_eq!(iso_week(2027, 1, 1), 53);
        let today = (2026, 12, 18);
        let q = parse("Wie viele Tage bis Weihnachten?").unwrap();
        assert_eq!(
            date_answer(&q, today).unwrap(),
            "Noch 6 Tage bis Weihnachten 2026 (Donnerstag)."
        );
        let q = parse("wie viele tage noch bis zum 1.3.").unwrap();
        assert_eq!(
            date_answer(&q, today).unwrap(),
            "Noch 73 Tage bis zum 1.3.2027 (Montag)."
        );
        let q = parse("Welcher Wochentag ist der 24.12.2027?").unwrap();
        assert_eq!(date_answer(&q, today).unwrap(), "Der 24.12.2027 ist ein Freitag.");
        for (t, a) in [
            ("Welcher Wochentag ist der 30.2.2027?", "Den 30.2.2027 gibt es nicht."),
            ("Wie viele Tage bis zum 31.4.?", "Den 31.4.2027 gibt es nicht."),
            (
                "Welcher Wochentag ist der 29.2.2028?",
                "Der 29.2.2028 ist ein Dienstag.",
            ),
            ("Welcher Wochentag ist der 24.12.27?", "Der 24.12.2027 ist ein Freitag."),
        ] {
            assert_eq!(date_answer(&parse(t).unwrap(), today).unwrap(), a);
        }
        assert_eq!(
            date_answer(&parse("Welche KW haben wir?").unwrap(), today).unwrap(),
            "Wir haben Kalenderwoche 51."
        );
    }

    #[test]
    fn timers_and_clipboard() {
        assert_eq!(parse("Welche Timer laufen?"), Some(More::TimersList));
        assert_eq!(parse("Alle Timer löschen"), Some(More::TimersClear));
        assert_eq!(parse("Lies die Zwischenablage vor"), Some(More::ReadClipboard));
        assert_eq!(parse("Öffne Outlook"), None);
    }
}
