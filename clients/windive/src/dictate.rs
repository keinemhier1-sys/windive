//! What dictated words mean: text, a new paragraph, "fett an", or a
//! correction ("ersetze Montag durch Dienstag", "letzten Satz löschen").
//! Only words here, no window: word.rs and dictation.rs carry it out.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Style {
    Bold,
    Italic,
    Underline,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
    Block,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum List {
    Bullets,
    Numbers,
    Off,
}

/// Which words a command is about.
#[derive(Debug, Clone, PartialEq)]
pub enum What {
    /// What was just said.
    Piece,
    Word,
    Sentence,
    Paragraph,
    All,
    Selection,
    /// These words, the last time they occur.
    Phrase(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Style(Style, bool),
    Size(f32),
    Bigger,
    Smaller,
    /// ALLES GROSS
    Upper,
    /// alles klein
    Lower,
    /// Erster Buchstabe groß
    Capital,
    Small,
    /// Word's colour value (BGR).
    Color(i32),
    Plain,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Text(String),
    Paragraph,
    Line,
    Blank,
    /// An empty line above, unless there is one.
    Gap,
    Page,
    Tab,
    /// For what is said next.
    Turn(Style, bool),
    Plain,
    Size(f32),
    Place(Align),
    Points(List),
    Heading(u8),
    Look(What, Change),
    Delete(What),
    Select(What),
    Replace(String, String),
    /// "Korrektur: …" in place of what was just said.
    Rewrite(String),
    Undo,
    Redo,
    Date,
    Subject(String),
    Save(Option<String>),
    Pdf,
    Print,
    Send,
    Read(What),
    Spelling,
    /// The model rewrites it: what, and how the user wants it.
    Improve(What, String),
    ToEnd,
    ToStart,
    Here,
    Pause,
    Resume,
    End,
}

/// Lower case words without punctuation.
pub fn norm(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '%' { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Everything one utterance asks for, in order. A command counts only when
/// it is the whole utterance; paragraph marks, "fett an" and punctuation
/// also in the middle of a sentence.
pub fn parse(text: &str) -> Vec<Op> {
    parse_as(text, true)
}

/// `letter`: a salutation gets its comma and an empty line, a closing its
/// place. In a chat "Hallo, du Vogel!" stays as said.
fn parse_as(text: &str, letter: bool) -> Vec<Op> {
    let text = text.trim();
    let low = text.to_lowercase();
    for p in ["wörtlich", "wortwörtlich"] {
        if let Some(rest) = low.strip_prefix(p)
            && rest.starts_with([' ', ':', ','])
        {
            let rest = text[text.len() - rest.len()..].trim_start_matches([' ', ':', ',']);
            return if rest.is_empty() {
                vec![]
            } else {
                vec![Op::Text(rest.to_string())]
            };
        }
    }
    if let Some(ops) = command(text) {
        return ops;
    }
    if letter && let Some(ops) = letter_parts(text) {
        return ops;
    }
    inline(text)
}

/// "Schreibe: Na du?" → "Na du?". The order is one with a mark behind it,
/// or as the first word of all (`fresh`) when nobody is addressed: "Schreib
/// mir bald" is text.
pub fn without_order(text: &str, fresh: bool) -> &str {
    let t = text.trim();
    let Some(first) = t.split_whitespace().next() else {
        return t;
    };
    if !["schreib", "schreibe", "text", "nachricht"].contains(&norm(first).as_str()) {
        return t;
    }
    let rest = t[first.len()..].trim_start();
    let marked = first.ends_with([':', '.', ',']);
    let next = norm(rest.split_whitespace().next().unwrap_or(""));
    let order = norm(first).starts_with("schreib");
    let addressed = [
        "mir", "uns", "ihm", "ihr", "ihnen", "dir", "euch", "doch", "mal", "bitte", "sie", "wir", "ich", "dann",
        "wann", "wenn", "was", "an", "eine", "einen", "den", "die", "das", "nicht",
    ]
    .contains(&next.as_str());
    if marked && (order || first.ends_with(':')) || fresh && order && !addressed {
        rest
    } else {
        t
    }
}

/// Whether the whole utterance is a command (then it is never merged with
/// the words before it).
pub fn is_command(text: &str) -> bool {
    command(text).is_some()
}

/// "Die Nachricht senden", "sende die Nachricht an Tom ab", "die Nachricht
/// löschen", "neue Nachricht": about the message as a whole. They were
/// typed into the chat (23.12.2026). Only for chats and mails: in a letter
/// "neue Nachricht" is text. Counts only when nothing else is said.
pub fn message_order(text: &str) -> Option<Op> {
    message_order_to(text).map(|o| o.0)
}

/// The order and whom it names ("an Tom"), in small letters.
pub fn message_order_to(text: &str) -> Option<(Op, Option<String>)> {
    const SMALL_TALK: [&str; 13] = [
        "bitte", "okay", "ok", "und", "jetzt", "so", "ja", "gut", "dann", "nun", "mal", "eben", "noch",
    ];
    let t = norm(text);
    let mut w: Vec<&str> = t.split(' ').filter(|w| !SMALL_TALK.contains(w)).collect();
    if [
        "neue nachricht",
        "eine neue nachricht",
        "nochmal neu",
        "neu anfangen",
        "nochmal anfangen",
        "von vorne",
        "nochmal von vorne",
        "fang neu an",
        "fang nochmal an",
        "fang von vorne an",
    ]
    .contains(&w.join(" ").as_str())
    {
        return Some((Op::Delete(What::All), None));
    }
    // "Sende die Nachricht in WhatsApp an Tom ab": the place says nothing new.
    while let Some(i) = w
        .windows(2)
        .position(|p| ["in", "auf", "per", "über", "bei"].contains(&p[0]) && p[1] == "whatsapp")
    {
        w.drain(i..i + 2);
        w.push("whatsapp");
    }
    const THING: [&str; 5] = ["nachricht", "whatsapp", "text", "mail", "email"];
    // "… an Tom ab": to whom is shown in the question before sending.
    let mut to = None;
    if let Some(i) = w.iter().position(|w| *w == "an")
        && w[..i].iter().any(|w| THING.contains(w))
    {
        const VERBS: [&str; 7] = [
            "ab",
            "whatsapp",
            "senden",
            "absenden",
            "abschicken",
            "schicken",
            "löschen",
        ];
        let name = w[i + 1..].iter().take_while(|w| !VERBS.contains(w)).count();
        if !(1..=4).contains(&name) {
            return None;
        }
        let said: Vec<&str> = w.drain(i..=i + name).skip(1).collect();
        to = Some(said.join(" "));
    }
    let thing = w.iter().any(|w| THING.contains(w));
    let (mut order, mut whole, mut away, mut bare) = (None, false, false, false);
    for x in &w {
        match *x {
            "senden" | "absenden" | "abschicken" | "losschicken" | "rausschicken" | "versenden" | "verschicken"
            | "schicken" => order = Some(Op::Send),
            "sende" | "send" | "sendet" | "schick" | "schicke" | "schickt" => {
                order = Some(Op::Send);
                bare = true;
            }
            "löschen" | "lösche" | "lösch" | "löscht" | "verwerfen" | "verwirf" | "entfernen" | "entferne" => {
                order = Some(Op::Delete(What::All));
            }
            "ab" | "los" | "raus" | "weg" => away = true,
            "alles" | "ganze" | "ganzen" | "komplette" | "kompletten" => whole = true,
            "die" | "das" | "den" | "sie" | "es" | "diese" | "diesen" | "wieder" | "nochmal" | "e" => {}
            x if THING.contains(&x) => {}
            _ => return None,
        }
    }
    let order = order?;
    let clear = match order {
        Op::Send => thing || away || !bare || w.contains(&"das"),
        _ => thing || whole,
    };
    clear.then_some((order, to))
}

/// What an utterance in a chat asks for: an order may also stand before or
/// behind the text, as a sentence of its own ("Bin gleich da. Nachricht
/// senden.").
/// `letter`: it may also be a mail, as in a browser.
pub fn message_ops(text: &str, letter: bool) -> Vec<Op> {
    if let Some(o) = message_order(text) {
        return vec![o];
    }
    let mut rest = text.trim();
    let (mut first, mut last) = (None, None);
    if !norm(rest).starts_with("wörtlich") && !norm(rest).starts_with("wortwörtlich") {
        let ends: Vec<usize> = rest
            .match_indices(['.', '!', '?'])
            .map(|(i, _)| i + 1)
            .filter(|i| rest[*i..].starts_with(' '))
            .collect();
        if let Some(i) = ends.last()
            && message_order(&rest[*i..]) == Some(Op::Send)
        {
            last = Some(Op::Send);
            rest = rest[..*i].trim();
        }
        if let Some(i) = ends.first()
            && *i < rest.len()
            && let Some(o @ Op::Delete(_)) = message_order(&rest[..*i])
        {
            first = Some(o);
            rest = rest[*i..].trim();
        }
    }
    first.into_iter().chain(parse_as(rest, letter)).chain(last).collect()
}

/// Whether `text` may go on the sentence `last`, so that the two are worth
/// hearing together: the last one was not finished, or this one starts like
/// a continuation. A salutation or a closing always stands on its own.
pub fn continues(last: &str, text: &str) -> bool {
    let first = text.split_whitespace().next().unwrap_or("");
    command(text).is_none()
        && letter_parts(text).is_none()
        && (!last.trim_end().ends_with(['.', '!', '?', ':'])
            || !is_capital(first)
            || SMALL.contains(&norm(first).as_str()))
}

/// The words as said, from the first word `skip` on, `cut` words off the end.
fn words_as_said(text: &str, skip: usize, cut: usize) -> String {
    let w: Vec<&str> = text.split_whitespace().filter(|w| !norm(w).is_empty()).collect();
    if skip + cut >= w.len() {
        return String::new();
    }
    w[skip..w.len() - cut]
        .join(" ")
        .trim_matches(|c: char| ".,:;!?„“\"»«".contains(c) || c.is_whitespace())
        .to_string()
}

fn number(w: &str) -> Option<f32> {
    if let Ok(n) = w.replace(',', ".").parse::<f32>() {
        return Some(n);
    }
    const N: [(&str, f32); 21] = [
        ("fünf", 5.0),
        ("sechs", 6.0),
        ("sieben", 7.0),
        ("fünfzehn", 15.0),
        ("eins", 1.0),
        ("zwei", 2.0),
        ("drei", 3.0),
        ("vier", 4.0),
        ("acht", 8.0),
        ("neun", 9.0),
        ("zehn", 10.0),
        ("elf", 11.0),
        ("zwölf", 12.0),
        ("vierzehn", 14.0),
        ("sechzehn", 16.0),
        ("achtzehn", 18.0),
        ("zwanzig", 20.0),
        ("vierundzwanzig", 24.0),
        ("achtundzwanzig", 28.0),
        ("sechsunddreißig", 36.0),
        ("achtundvierzig", 48.0),
    ];
    N.iter().find(|(n, _)| *n == w).map(|(_, v)| *v)
}

/// "das letzte wort", "den letzten satz", "alles". None: not one of these.
fn known_what(t: &str) -> Option<What> {
    let mut w: Vec<&str> = t.split(' ').filter(|w| !w.is_empty()).collect();
    while let Some(f) = w.first()
        && [
            "das", "den", "die", "der", "dem", "diesen", "dieses", "mir", "bitte", "mal", "gesamten", "ganzen", "ganze",
        ]
        .contains(f)
        && w.len() > 1
    {
        w.remove(0);
    }
    Some(match w.join(" ").as_str() {
        "das" | "es" | "letzte" | "eben" | "gerade gesagte" | "letzte stück" => What::Piece,
        "wort" | "letzte wort" | "letztes wort" => What::Word,
        "satz" | "letzten satz" | "letzter satz" | "letzte satz" => What::Sentence,
        "absatz" | "letzten absatz" | "letzter absatz" | "letzte absatz" => What::Paragraph,
        "alles" | "text" | "brief" | "dokument" | "mail" | "e mail" | "nachricht" => What::All,
        "markierung" | "markierte" | "markierten text" | "auswahl" => What::Selection,
        _ => return None,
    })
}

/// `t` normalized, `said` as spoken: a known part of the text or the words
/// themselves. "das wort rechnung" is the phrase "Rechnung".
fn what(t: &str, text: &str, skip: usize, cut: usize) -> Option<What> {
    if let Some(w) = known_what(t) {
        return Some(w);
    }
    let extra = ["das wort ", "wort ", "die wörter ", "den satz ", "den text "]
        .iter()
        .find(|p| t.starts_with(**p))
        .map_or(0, |p| p.split_whitespace().count());
    let said = words_as_said(text, skip + extra, cut);
    (!said.is_empty()).then_some(What::Phrase(said))
}

/// The look a word names, and how many words it took ("in großbuchstaben").
fn look(end: &str) -> Option<(Change, usize)> {
    use Change::{Bigger, Capital, Color, Lower, Plain, Size, Small, Smaller, Upper};
    const LOOKS: [(&str, Change); 34] = [
        ("nicht fett", Change::Style(Style::Bold, false)),
        ("nicht mehr fett", Change::Style(Style::Bold, false)),
        ("nicht kursiv", Change::Style(Style::Italic, false)),
        ("nicht mehr kursiv", Change::Style(Style::Italic, false)),
        ("nicht unterstrichen", Change::Style(Style::Underline, false)),
        ("nicht mehr unterstrichen", Change::Style(Style::Underline, false)),
        ("fett", Change::Style(Style::Bold, true)),
        ("fettgedruckt", Change::Style(Style::Bold, true)),
        ("in fett", Change::Style(Style::Bold, true)),
        ("fett gedruckt", Change::Style(Style::Bold, true)),
        ("kursiv", Change::Style(Style::Italic, true)),
        ("in kursiv", Change::Style(Style::Italic, true)),
        ("unterstrichen", Change::Style(Style::Underline, true)),
        ("unterstreichen", Change::Style(Style::Underline, true)),
        ("in großbuchstaben", Upper),
        ("großbuchstaben", Upper),
        ("ganz groß", Upper),
        ("in kleinbuchstaben", Lower),
        ("kleinbuchstaben", Lower),
        ("ganz klein", Lower),
        ("groß", Capital),
        ("klein", Small),
        ("größer", Bigger),
        ("kleiner", Smaller),
        ("normal", Plain),
        ("rot", Color(0x0000C0)),
        ("blau", Color(0xC07000)),
        ("grün", Color(0x50B000)),
        ("schwarz", Color(0x000000)),
        ("in rot", Color(0x0000C0)),
        ("in blau", Color(0xC07000)),
        ("in grün", Color(0x50B000)),
        ("in schwarz", Color(0x000000)),
        ("wieder normal", Plain),
    ];
    let mut best: Option<(Change, usize)> = None;
    for (say, c) in LOOKS {
        let n = say.split(' ').count();
        if (end == say || end.ends_with(&format!(" {say}"))) && best.as_ref().is_none_or(|(_, m)| n > *m) {
            best = Some((c, n));
        }
    }
    if best.is_some() {
        return best;
    }
    // "auf 16 punkt", "in schriftgröße 14", "auf größe 12"
    let w: Vec<&str> = end.split(' ').collect();
    let (at, unit) = match w.last() {
        Some(&"punkt") if w.len() >= 2 => (w.len() - 2, true),
        _ => (w.len().checked_sub(1)?, false),
    };
    let n = number(w[at]).filter(|n| (4.0..=200.0).contains(n))?;
    let before = &w[..at];
    let named = before.last().is_some_and(|x| ["schriftgröße", "größe"].contains(x));
    if !unit && !named {
        return None;
    }
    let mut used = w.len() - at + usize::from(named);
    if before
        .len()
        .checked_sub(1 + usize::from(named))
        .is_some_and(|i| ["auf", "in", "mit"].contains(&before[i]))
    {
        used += 1;
    }
    Some((Size(n), used))
}

fn command(text: &str) -> Option<Vec<Op>> {
    use Op::*;
    let full = norm(text);
    let mut t = full.as_str();
    let mut skip = 0;
    for p in ["bitte ", "okay ", "und ", "jetzt ", "so "] {
        if let Some(r) = t.strip_prefix(p) {
            t = r;
            skip += 1;
        }
    }
    let mut cut = 0;
    if let Some(r) = t.strip_suffix(" bitte") {
        t = r;
        cut += 1;
    }
    // "Streich das" is often heard as "Streicht das".
    let heard;
    if let Some((v, rest)) = t.split_once(' ')
        && [
            "streicht",
            "löscht",
            "ersetzt",
            "korrigiert",
            "unterstreicht",
            "markiert",
        ]
        .contains(&v)
        && (rest == "das" || known_what(rest).is_some() || v == "ersetzt" && rest.contains(" durch "))
    {
        heard = format!("{} {rest}", v.trim_end_matches('t'));
        t = &heard;
    }
    let one = |o: Op| Some(vec![o]);
    match t {
        "absatz" | "neuer absatz" | "nächster absatz" | "neuer abschnitt" | "nächster punkt" | "neuer punkt" => {
            return one(Paragraph);
        }
        "neue zeile" | "nächste zeile" | "zeilenumbruch" | "zeile" => return one(Line),
        "leerzeile"
        | "eine leerzeile"
        | "neue leerzeile"
        | "leere zeile"
        | "eine leere zeile"
        | "leerzeile einfügen" => {
            return one(Blank);
        }
        "zwei leerzeilen" => return Some(vec![Blank, Line]),
        "neue seite" | "seitenumbruch" | "nächste seite" => return one(Page),
        "tabulator" | "tab" | "einrücken" => return one(Tab),
        "fett" | "fett an" | "fett ein" | "fett schreiben" | "in fett" | "ab jetzt fett" | "fettschrift"
        | "fettschrift an" | "fettdruck" | "fettdruck an" => return one(Turn(Style::Bold, true)),
        "fett aus" | "fett ende" | "ende fett" | "nicht mehr fett" | "nicht fett" | "fettschrift aus"
        | "fettdruck aus" => return one(Turn(Style::Bold, false)),
        "kursiv" | "kursiv an" | "kursiv ein" | "kursiv schreiben" => return one(Turn(Style::Italic, true)),
        "kursiv aus" | "kursiv ende" | "nicht mehr kursiv" | "nicht kursiv" => {
            return one(Turn(Style::Italic, false));
        }
        "unterstrichen" | "unterstrichen an" | "unterstreichen an" | "unterstreichen" => {
            return one(Turn(Style::Underline, true));
        }
        "unterstrichen aus" | "unterstreichen aus" | "nicht mehr unterstrichen" | "nicht unterstrichen" => {
            return one(Turn(Style::Underline, false));
        }
        "normal" | "normale schrift" | "normal schreiben" | "formatierung aus" | "alles normal" | "wieder normal" => {
            return one(Plain);
        }
        "schrift größer" | "größere schrift" | "größer" => return one(Look(What::Piece, Change::Bigger)),
        "schrift kleiner" | "kleinere schrift" | "kleiner" => {
            return one(Look(What::Piece, Change::Smaller));
        }
        "linksbündig" | "links ausrichten" => return one(Place(Align::Left)),
        "rechtsbündig" | "rechts ausrichten" => return one(Place(Align::Right)),
        "zentriert" | "zentrieren" | "mittig" => return one(Place(Align::Center)),
        "blocksatz" => return one(Place(Align::Block)),
        "aufzählung"
        | "aufzählung an"
        | "aufzählung anfangen"
        | "aufzählung starten"
        | "liste an"
        | "liste anfangen"
        | "liste starten"
        | "stichpunkte"
        | "aufzählungszeichen" => return one(Points(List::Bullets)),
        "nummerierung" | "nummerierung an" | "nummerierte liste" | "nummerierte aufzählung" => {
            return one(Points(List::Numbers));
        }
        "aufzählung aus"
        | "aufzählung ende"
        | "aufzählung beenden"
        | "ende der aufzählung"
        | "ende aufzählung"
        | "liste ende"
        | "liste aus"
        | "liste beenden"
        | "ende der liste"
        | "nummerierung aus"
        | "nummerierung ende" => {
            return one(Points(List::Off));
        }
        "überschrift" | "als überschrift" | "das als überschrift" => return one(Heading(1)),
        "rückgängig"
        | "mach das rückgängig"
        | "das rückgängig machen"
        | "rückgängig machen"
        | "zurücknehmen"
        | "nimm das zurück" => return one(Undo),
        "wiederherstellen" | "wiederholen" | "doch nicht rückgängig" => return one(Redo),
        "streich das" | "streiche das" | "lösch das" | "lösche das" | "das löschen" | "das streichen" | "das weg"
        | "weg damit" | "lösch das wieder" | "streich das wieder" | "vergiss das" => return one(Delete(What::Piece)),
        "datum"
        | "datum einfügen"
        | "heutiges datum"
        | "das heutige datum"
        | "füge das datum ein"
        | "heutiges datum einfügen"
        | "aktuelles datum" => return one(Date),
        "speichern"
        | "speicher das"
        | "speichere das"
        | "speicher den brief"
        | "speichere den brief"
        | "brief speichern"
        | "dokument speichern"
        | "speichere das dokument" => return one(Save(None)),
        "als pdf speichern"
        | "speichere das als pdf"
        | "speichern als pdf"
        | "speicher das als pdf"
        | "speichere den brief als pdf"
        | "pdf erstellen"
        | "brief als pdf speichern"
        | "mach ein pdf daraus" => {
            return one(Pdf);
        }
        "drucken"
        | "ausdrucken"
        | "druck das aus"
        | "drucke das aus"
        | "druck den brief aus"
        | "drucke den brief aus"
        | "drucke den brief"
        | "brief drucken"
        | "brief ausdrucken"
        | "das ausdrucken" => return one(Print),
        "senden"
        | "abschicken"
        | "absenden"
        | "mail senden"
        | "mail abschicken"
        | "sende die mail"
        | "nachricht senden"
        | "schick die mail ab"
        | "schicke die mail ab"
        | "schick das ab"
        | "sende das"
        | "e mail senden"
        | "sende die nachricht"
        | "schick die nachricht ab" => return one(Send),
        "rechtschreibung prüfen" | "rechtschreibprüfung" | "prüfe die rechtschreibung" | "rechtschreibung" => {
            return one(Spelling);
        }
        "ans ende" | "gehe ans ende" | "geh ans ende" | "zum ende" | "cursor ans ende" => return one(ToEnd),
        "an den anfang" | "gehe an den anfang" | "geh an den anfang" | "zum anfang" => return one(ToStart),
        "hier weiter" | "hier weiterschreiben" | "schreib hier weiter" | "diktat hier" | "diktiere hier" => {
            return one(Here);
        }
        "diktat pause" | "pause diktat" | "diktat pausieren" | "diktat anhalten" => return one(Pause),
        "diktat weiter" | "weiter diktieren" | "diktat fortsetzen" | "weiter mit dem diktat" => return one(Resume),
        "stopp" | "stop" | "stopp stopp" | "fertig" | "bin fertig" => return one(End),
        _ => {}
    }
    if crate::quick::is_dictate_off(t) {
        return one(End);
    }
    if let Some(n) = [
        "schriftgröße ",
        "schrift ",
        "schrift größe ",
        "schrift auf ",
        "schriftgröße auf ",
    ]
    .iter()
    .filter_map(|p| t.strip_prefix(p))
    .find_map(|r| number(r.trim_end_matches(" punkt")))
    .filter(|n| (4.0..=200.0).contains(n))
    {
        return one(Size(n));
    }
    let count = |s: &str| s.split_whitespace().count();
    // "speichere den brief als kündigung strom"
    for p in [
        "speichere den brief als ",
        "speicher den brief als ",
        "speichere das als ",
        "speicher das als ",
        "speichern als ",
        "speichere das dokument als ",
        "brief speichern als ",
        "speichern unter ",
        "speichere unter ",
    ] {
        if t.strip_prefix(p).is_some() {
            let name = words_as_said(text, skip + count(p), cut);
            return (!name.is_empty()).then(|| vec![Save(Some(name))]);
        }
    }
    // "ersetze montag durch dienstag", "ändere x in y"
    for (verb, mids) in [
        ("ersetze ", &["durch", "mit"][..]),
        ("ersetz ", &["durch", "mit"]),
        ("tausche ", &["gegen", "durch"]),
        ("ändere ", &["in", "zu", "auf"]),
        ("änder ", &["in", "zu", "auf"]),
        ("korrigiere ", &["zu", "in", "auf"]),
        ("verbessere ", &["zu", "in"]),
        ("mach aus ", &["ein", "eine"]),
    ] {
        if let Some(r) = t.strip_prefix(verb) {
            let w: Vec<&str> = r.split(' ').collect();
            let at = (1..w.len().saturating_sub(1)).find(|i| mids.contains(&w[*i]));
            if let Some(i) = at {
                let first = skip + count(verb);
                let mut from = first;
                for p in [&["das", "wort"][..], &["das"], &["den"], &["die"]] {
                    if w.starts_with(p) && i > p.len() {
                        from += p.len();
                        break;
                    }
                }
                let total = count(&full);
                let old = words_as_said(text, from, total - (first + i));
                let new = words_as_said(text, first + i + 1, cut);
                if !old.is_empty() && !new.is_empty() {
                    return one(Replace(old, new));
                }
            }
        }
    }
    for p in [
        "korrektur ",
        "ich korrigiere ",
        "nein ich meine ",
        "nein ich meinte ",
        "ich meinte ",
    ] {
        if t.strip_prefix(p).is_some() {
            // The user's own punctuation stays: it is a whole piece of text.
            let new = after_words(text, skip + count(p));
            return (!new.is_empty()).then(|| vec![Rewrite(new)]);
        }
    }
    if let Some(o) = improve(t) {
        return one(o);
    }
    for p in ["betreff ", "der betreff ist ", "betreff ist "] {
        if t.strip_prefix(p).is_some() && count(t) <= 14 {
            let s = words_as_said(text, skip + count(p), cut);
            return (!s.is_empty()).then(|| vec![Subject(s)]);
        }
    }
    for p in ["überschrift ", "neue überschrift "] {
        if t.strip_prefix(p).is_some() && count(t) <= 9 {
            let s = words_as_said(text, skip + count(p), cut);
            return (!s.is_empty()).then(|| vec![Heading(1), Text(s), Paragraph, Heading(0)]);
        }
    }
    for p in ["lies mir ", "lies "] {
        if let Some(w) = t
            .strip_prefix(p)
            .and_then(|r| r.strip_suffix(" vor"))
            .and_then(known_what)
        {
            return one(Read(w));
        }
    }
    if ["vorlesen", "lies vor", "lies mal vor"].contains(&t) {
        return one(Read(What::All));
    }
    for p in ["markiere ", "markier "] {
        if let Some(r) = t.strip_prefix(p) {
            // "markiere Rechnung fett" is a look, below.
            if look(r).is_none() {
                return what(r, text, skip + 1, cut).map(|w| vec![Select(w)]);
            }
        }
    }
    for p in [
        "lösche ",
        "lösch ",
        "streiche ",
        "streich ",
        "entferne ",
        "entfern ",
        "nimm ",
    ] {
        if let Some(r) = t.strip_prefix(p) {
            let (r, c) = match (p, r.strip_suffix(" raus").or_else(|| r.strip_suffix(" weg"))) {
                (_, Some(r)) => (r, cut + 1),
                ("nimm ", None) => return None,
                _ => (r, cut),
            };
            return what(r, text, skip + 1, c).map(|w| vec![Delete(w)]);
        }
    }
    for s in [" löschen", " streichen", " entfernen", " weg"] {
        if let Some(r) = t.strip_suffix(s) {
            if let Some(w) = known_what(r) {
                return one(Delete(w));
            }
            if r.starts_with("das wort ") {
                return what(r, text, skip, cut + 1).map(|w| vec![Delete(w)]);
            }
        }
    }
    // "unterstreiche den letzten satz"
    for p in ["unterstreiche ", "unterstreich "] {
        if let Some(r) = t.strip_prefix(p) {
            return what(r, text, skip + 1, cut).map(|w| vec![Look(w, Change::Style(Style::Underline, true))]);
        }
    }
    // "(mach) … fett (machen)"
    let mut body = t;
    let mut verb = false;
    let mut tail = cut;
    for s in [
        " machen",
        " setzen",
        " schreiben",
        " formatieren",
        " drucken",
        " stellen",
        " markieren",
    ] {
        if let Some(r) = body.strip_suffix(s) {
            body = r;
            tail += 1;
            verb = true;
            break;
        }
    }
    let mut head = skip;
    for p in [
        "mach ",
        "mache ",
        "setz ",
        "setze ",
        "schreib ",
        "schreibe ",
        "stell ",
        "stelle ",
        "formatier ",
        "formatiere ",
        "druck ",
        "drucke ",
        "markier ",
        "markiere ",
    ] {
        if let Some(r) = body.strip_prefix(p) {
            body = r;
            head += 1;
            verb = true;
            break;
        }
    }
    if let Some((c, n)) = look(body) {
        let w: Vec<&str> = body.split(' ').collect();
        if w.len() <= n {
            // "mach fett": what was just said.
            return verb.then(|| vec![Look(What::Piece, c)]);
        }
        let target = w[..w.len() - n].join(" ");
        if let Some(k) = known_what(&target) {
            return one(Look(k, c));
        }
        // "Rechnung fett" alone may be text; with "das Wort" or a verb it
        // is meant.
        if (verb || target.starts_with("das wort ") || target.starts_with("wort ")) && w.len() - n <= 12 {
            return what(&target, text, head, tail + n).map(|w| vec![Look(w, c)]);
        }
    }
    None
}

/// "korrigiere den Text", "formuliere den letzten Absatz höflicher".
fn improve(t: &str) -> Option<Op> {
    let part = |r: &str| known_what(r).filter(|w| *w != What::Word);
    for p in ["korrigiere ", "korrigier ", "verbessere ", "verbesser "] {
        if let Some(w) = t.strip_prefix(p).and_then(part) {
            return Some(Op::Improve(
                w,
                "Korrigiere Rechtschreibung, Grammatik und Zeichensetzung".into(),
            ));
        }
    }
    for p in ["formuliere ", "formulier ", "schreib ", "schreibe ", "mach ", "mache "] {
        let Some(r) = t.strip_prefix(p) else { continue };
        let w: Vec<&str> = r.split(' ').collect();
        for i in 1..w.len() {
            let how = w[i..].join(" ");
            let how = how.trim_end_matches(" um").trim_end_matches(" formulieren");
            let ok = [
                "höflicher",
                "freundlicher",
                "kürzer",
                "förmlicher",
                "sachlicher",
                "länger",
                "ausführlicher",
                "bestimmter",
                "einfacher",
                "besser",
                "lockerer",
            ]
            .iter()
            .any(|k| how == *k || how == format!("etwas {k}") || how == format!("viel {k}"));
            if ok && let Some(x) = part(&w[..i].join(" ")) {
                return Some(Op::Improve(
                    x,
                    format!("Formuliere es {how}, Inhalt und Fakten bleiben gleich"),
                ));
            }
        }
    }
    None
}

/// The text after the first `n` words, punctuation kept.
fn after_words(text: &str, n: usize) -> String {
    let w: Vec<&str> = text.split_whitespace().filter(|w| !norm(w).is_empty()).collect();
    w.get(n..)
        .map(|r| r.join(" "))
        .unwrap_or_default()
        .trim_start_matches([',', ':', ' '])
        .to_string()
}

/// A salutation or a closing said on its own gets its place in the letter:
/// comma and an empty line, or an empty line before it.
fn letter_parts(text: &str) -> Option<Vec<Op>> {
    let t = norm(text);
    let n = t.split(' ').count();
    let bare = text.trim().trim_end_matches(['.', ',', '!', ':']).trim();
    if marks_inside(text) {
        return None;
    }
    if (t.starts_with("sehr geehrte") && n <= 8)
        || ((t.starts_with("liebe ") || t.starts_with("lieber ")) && n <= 4 && !t.starts_with("liebe grüße"))
        || (t.starts_with("guten tag ") && n <= 5)
        || (t.starts_with("hallo ") && n <= 3)
    {
        return Some(vec![Op::Text(format!("{bare},")), Op::Blank]);
    }
    const CLOSINGS: [&str; 9] = [
        "mit freundlichen grüßen",
        "mit freundlichem gruß",
        "mit besten grüßen",
        "freundliche grüße",
        "beste grüße",
        "liebe grüße",
        "viele grüße",
        "herzliche grüße",
        "hochachtungsvoll",
    ];
    let c = CLOSINGS.iter().find(|c| t == **c || t.starts_with(&format!("{c} ")))?;
    let k = c.split(' ').count();
    if n > k + 4 {
        return None;
    }
    let words: Vec<&str> = bare.split_whitespace().collect();
    let close = words[..k.min(words.len())].join(" ");
    let mut ops = vec![Op::Gap, Op::Text(close.trim_end_matches(',').to_string()), Op::Blank];
    let name = words[k.min(words.len())..].join(" ");
    if !name.is_empty() {
        ops.push(Op::Text(name));
    }
    Some(ops)
}

fn marks_inside(text: &str) -> bool {
    inline(text).len() > 1
}

const ARTICLES: [&str; 24] = [
    "ein", "eine", "einen", "einem", "einer", "eines", "der", "die", "das", "den", "dem", "des", "dieser", "diese",
    "diesen", "diesem", "jede", "jeder", "jeden", "kein", "keine", "keinen", "ihre", "im",
];

/// Marks inside the words: "neuer Absatz", "fett an", "Fragezeichen".
fn inline(text: &str) -> Vec<Op> {
    enum M {
        O(Op),
        /// Punctuation that sticks to the word before.
        P(&'static str),
        /// Opens: sticks to the word after.
        Q(&'static str),
        /// Joins both sides ("Schrägstrich").
        J(&'static str),
    }
    let marks: [(&str, M); 45] = [
        ("neuer absatz", M::O(Op::Paragraph)),
        ("nächster absatz", M::O(Op::Paragraph)),
        ("neue zeile", M::O(Op::Line)),
        ("nächste zeile", M::O(Op::Line)),
        ("zeilenumbruch", M::O(Op::Line)),
        ("neue leerzeile", M::O(Op::Blank)),
        ("leerzeile", M::O(Op::Blank)),
        ("fett an", M::O(Op::Turn(Style::Bold, true))),
        ("fett ein", M::O(Op::Turn(Style::Bold, true))),
        ("fett aus", M::O(Op::Turn(Style::Bold, false))),
        ("fett ende", M::O(Op::Turn(Style::Bold, false))),
        ("kursiv an", M::O(Op::Turn(Style::Italic, true))),
        ("kursiv aus", M::O(Op::Turn(Style::Italic, false))),
        ("kursiv ende", M::O(Op::Turn(Style::Italic, false))),
        ("unterstrichen an", M::O(Op::Turn(Style::Underline, true))),
        ("unterstrichen aus", M::O(Op::Turn(Style::Underline, false))),
        ("unterstrichen ende", M::O(Op::Turn(Style::Underline, false))),
        ("fragezeichen", M::P("?")),
        ("ausrufezeichen", M::P("!")),
        ("ausrufungszeichen", M::P("!")),
        ("doppelpunkt", M::P(":")),
        ("semikolon", M::P(";")),
        ("strichpunkt", M::P(";")),
        ("komma", M::P(",")),
        ("auslassungspunkte", M::P(" …")),
        ("drei punkte", M::P(" …")),
        ("gedankenstrich", M::P(" –")),
        ("punkt", M::P(".")),
        ("prozentzeichen", M::P(" %")),
        ("eurozeichen", M::P(" €")),
        ("klammer auf", M::Q("(")),
        ("klammer zu", M::P(")")),
        ("anführungszeichen auf", M::Q("„")),
        ("anführungszeichen unten", M::Q("„")),
        ("anführungsstriche auf", M::Q("„")),
        ("anführungsstriche unten", M::Q("„")),
        ("anführungszeichen zu", M::P("“")),
        ("anführungszeichen oben", M::P("“")),
        ("anführungsstriche zu", M::P("“")),
        ("anführungsstriche oben", M::P("“")),
        ("schrägstrich", M::J("/")),
        ("bindestrich", M::J("-")),
        ("unterstrich", M::J("_")),
        ("klammeraffe", M::J("@")),
        ("at zeichen", M::J("@")),
    ];
    let words: Vec<&str> = text.split_whitespace().collect();
    let keys: Vec<String> = words.iter().map(|w| norm(w)).collect();
    let mut ops: Vec<Op> = Vec::new();
    let mut cur = String::new();
    let mut glue = false;
    let mut fresh = false; // right after a break: the next word starts a sentence
    let flush = |cur: &mut String, ops: &mut Vec<Op>| {
        let t = cur.trim();
        if !t.is_empty() {
            ops.push(Op::Text(t.to_string()));
        }
        cur.clear();
    };
    let mut i = 0;
    while i < words.len() {
        let k = &keys[i];
        if ["äh", "ähm", "öhm", "ähh", "hm", "hmm"].contains(&k.as_str()) {
            i += 1;
            continue;
        }
        let before = if i > 0 { keys[i - 1].as_str() } else { "" };
        let hit = marks.iter().find(|(m, _)| {
            let n = m.split(' ').count();
            i + n <= keys.len() && keys[i..i + n].join(" ") == **m
        });
        let hit = hit.filter(|(m, _)| {
            if ARTICLES.contains(&before) {
                return false; // "eine neue Zeile" is said about one
            }
            // "Punkt" is a word more often than a mark: only at the end of
            // the utterance or before a capital, never after an adjective
            // or number word ("letzter Punkt", "Punkt 3").
            if **m == *"punkt" {
                let next = keys.get(i + 1).map(String::as_str);
                let closes = next.is_none() || words[i].ends_with(['.', ',']) || is_capital(words[i + 1]);
                let about = before.is_empty()
                    || (before.ends_with("er") || before.ends_with("en") || before.ends_with("em"))
                        && !is_capital(words[i - 1])
                        && !is_verb_like(before)
                    // "der wichtigste Punkt"
                    || (i > 1 && ARTICLES.contains(&keys[i - 2].as_str()) && !is_capital(words[i - 1]))
                    || ["zum", "am", "vom", "beim", "auf", "nächster", "auch"].contains(&before);
                return closes && !about && next.is_none_or(|n| n.parse::<u32>().is_err());
            }
            true
        });
        if let Some((m, what)) = hit {
            let n = m.split(' ').count();
            let last = words[i + n - 1];
            match what {
                M::O(op) => {
                    // "… wichtig fett aus." The full stop ends the sentence.
                    if matches!(op, Op::Turn(_, false))
                        && let Some(p) = last.chars().last().filter(|c| ",.;:!?".contains(*c))
                        && cur.ends_with(|c: char| c.is_alphanumeric())
                    {
                        cur.push(p);
                    }
                    flush(&mut cur, &mut ops);
                    ops.push(op.clone());
                    fresh = matches!(op, Op::Paragraph | Op::Line | Op::Blank);
                    glue = false;
                }
                M::P(p) => {
                    // The recognizer may have written the mark as well.
                    while cur.ends_with([',', '.', '?', '!', ';', ':']) && !p.starts_with(' ') && *p != "“" && *p != ")"
                    {
                        cur.pop();
                    }
                    cur.push_str(p);
                    // Brackets keep the comma behind them.
                    if (*p == ")" || *p == "“")
                        && let Some(c) = last.chars().last().filter(|c| ",.;:!?".contains(*c))
                    {
                        cur.push(c);
                    }
                    glue = false;
                }
                M::Q(p) => {
                    if !cur.is_empty() && !cur.ends_with(' ') {
                        cur.push(' ');
                    }
                    cur.push_str(p);
                    glue = true;
                }
                M::J(p) => {
                    let t = cur.trim_end_matches([',', '.']).to_string();
                    cur = t + p;
                    glue = true;
                }
            }
            i += n;
            continue;
        }
        if !cur.is_empty() && !glue && !cur.ends_with(' ') {
            cur.push(' ');
        }
        glue = false;
        if fresh && cur.is_empty() {
            cur.push_str(&capital(words[i]));
        } else {
            cur.push_str(words[i]);
        }
        fresh = false;
        i += 1;
    }
    flush(&mut cur, &mut ops);
    // A lone leftover "." between two marks is the recognizer's, not text.
    ops.retain(|o| !matches!(o, Op::Text(t) if t.chars().all(|c| ".,".contains(c))));
    if ops.is_empty() && text.chars().any(|c| ",.?!:;".contains(c)) && norm(text).is_empty() {
        return vec![];
    }
    ops
}

fn is_capital(w: &str) -> bool {
    w.chars().find(|c| c.is_alphabetic()).is_some_and(char::is_uppercase)
}

/// "wir kommen Punkt": an -en word that is a verb, not "am letzten Punkt".
fn is_verb_like(w: &str) -> bool {
    w.ends_with("en")
        && ![
            "letzten",
            "ersten",
            "nächsten",
            "wichtigen",
            "wichtigsten",
            "guten",
            "zweiten",
            "dritten",
            "einzelnen",
        ]
        .contains(&w)
}

pub fn capital(w: &str) -> String {
    let mut out = String::with_capacity(w.len());
    let mut done = false;
    for c in w.chars() {
        if !done && c.is_alphabetic() {
            out.extend(c.to_uppercase());
            done = true;
        } else {
            out.push(c);
        }
    }
    out
}

pub fn small(w: &str) -> String {
    let mut c = w.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Words that are small in the middle of a sentence. The recognizer starts
/// every utterance with a capital, also after a thinking pause.
const SMALL: [&str; 74] = [
    "und",
    "oder",
    "aber",
    "denn",
    "sondern",
    "dass",
    "weil",
    "wenn",
    "ob",
    "als",
    "wie",
    "da",
    "damit",
    "obwohl",
    "ich",
    "du",
    "er",
    "es",
    "wir",
    "ihr",
    "mir",
    "mich",
    "uns",
    "der",
    "die",
    "das",
    "den",
    "dem",
    "des",
    "ein",
    "eine",
    "einen",
    "einem",
    "einer",
    "in",
    "im",
    "an",
    "am",
    "auf",
    "aus",
    "bei",
    "beim",
    "bis",
    "durch",
    "für",
    "gegen",
    "mit",
    "nach",
    "ohne",
    "seit",
    "über",
    "um",
    "unter",
    "von",
    "vom",
    "vor",
    "wegen",
    "zu",
    "zum",
    "zur",
    "hiermit",
    "vielen",
    "leider",
    "gerne",
    "gern",
    "anbei",
    "bitte",
    "danke",
    "nicht",
    "auch",
    "noch",
    "sehr",
    "herzlichen",
    "bezugnehmend",
];

/// `text` as it goes in behind `before`: the space, and the first letter
/// large or small as the sentence needs it.
pub fn fit(before: &str, text: &str) -> String {
    let text = text.trim();
    let Some(first) = text.chars().next() else {
        return String::new();
    };
    let end = before.trim_end_matches([' ', '\u{a0}']);
    let last = end.chars().last();
    let new_line = matches!(last, None | Some('\r' | '\n' | '\u{b}' | '\u{c}' | '\u{7}' | '\t'));
    let word = norm(text.split_whitespace().next().unwrap_or(""));
    // "Sehr geehrte Frau Meier," and an empty line: German goes on small.
    let after_salutation = new_line && end.trim_end_matches(['\r', '\n', '\u{b}', ' ']).ends_with(',');
    let cased = if after_salutation || last.is_some_and(|c| c == ',' || c == ';' || c.is_alphanumeric() || c == '–') {
        if SMALL.contains(&word.as_str()) {
            small(text)
        } else {
            text.to_string()
        }
    } else if new_line || matches!(last, Some('.' | '!' | '?')) && !abbreviated(end) {
        capital(text)
    } else {
        text.to_string()
    };
    let open = matches!(last, Some('(' | '„' | '/' | '@' | '['));
    let sticks = ",.;:!?)“".contains(first);
    if new_line || open || sticks || before.ends_with([' ', '\u{a0}']) {
        cased
    } else {
        format!(" {cased}")
    }
}

/// A name said after the closing: "Alex muster." → "Alex Muster".
pub fn signature(before: &str, text: &str) -> Option<String> {
    let t = norm(before.trim_end().rsplit(['\r', '\n']).next()?);
    let words: Vec<&str> = text.trim().trim_end_matches(['.', ',']).split_whitespace().collect();
    if !before.ends_with(['\r', '\n']) || !closing(&t) || words.is_empty() || words.len() > 4 {
        return None;
    }
    let name = |w: &&str| {
        if ["von", "van", "der", "de", "zu", "und"].contains(w) {
            w.to_string()
        } else {
            capital(w)
        }
    };
    Some(words.iter().map(name).collect::<Vec<_>>().join(" "))
}

fn closing(line: &str) -> bool {
    let t = norm(line);
    t.ends_with("grüßen") || t.ends_with("grüße") || t == "hochachtungsvoll" || t.ends_with("gruß")
}

/// Where the text ends before "Mit freundlichen Grüßen" and the name, when
/// the cursor is in or behind them: nobody wants their name rewritten.
pub fn before_closing(text: &[char], cursor: usize) -> Option<usize> {
    let paragraph = |at: usize| locate(&What::Paragraph, text, at);
    let line = |(s, e): (usize, usize)| text[s..e].iter().collect::<String>();
    let last = paragraph(cursor)?;
    if closing(&line(last)) {
        return Some(last.0);
    }
    let above = paragraph(last.0)?;
    (line(last).split_whitespace().count() <= 4 && closing(&line(above))).then_some(above.0)
}

/// "die Muster GmbH" → "Muster GmbH", as it stands in an address.
pub fn addressee(to: &str) -> String {
    let t = to.trim();
    match t.split_once(' ') {
        Some((a, rest)) if ["die", "der", "das", "den", "dem"].contains(&a.to_lowercase().as_str()) => {
            capital(rest.trim())
        }
        _ => capital(t),
    }
}

/// "z. B.", "Nr.", "am 3.": this dot ends no sentence.
fn abbreviated(end: &str) -> bool {
    let w = end
        .trim_end_matches('.')
        .rsplit([' ', '\r', '\n', '.'])
        .next()
        .unwrap_or("");
    w.chars().count() == 1 && end.ends_with('.') && w.chars().all(char::is_alphabetic)
        || (!w.is_empty() && w.len() <= 2 && w.chars().all(|c| c.is_ascii_digit()))
        || [
            "nr", "str", "dr", "ca", "bzw", "usw", "evtl", "ggf", "inkl", "zzgl", "abs", "tel", "prof",
        ]
        .contains(&w.to_lowercase().as_str())
}

/// Where `what` is in `text` (character positions), seen from the cursor.
pub fn locate(what: &What, text: &[char], cursor: usize) -> Option<(usize, usize)> {
    let cursor = cursor.min(text.len());
    let space = |c: char| c.is_whitespace() || c == '\u{b}' || c == '\u{7}';
    let brk = |c: char| matches!(c, '\r' | '\n' | '\u{7}' | '\u{c}');
    let mut end = cursor;
    while end > 0 && space(text[end - 1]) {
        end -= 1;
    }
    match what {
        What::Piece | What::Selection => None,
        What::All => (!text.is_empty()).then_some((0, text.len())),
        What::Word => {
            let mut e = end;
            while e > 0 && !text[e - 1].is_alphanumeric() {
                e -= 1;
            }
            let mut s = e;
            while s > 0 && (text[s - 1].is_alphanumeric() || (text[s - 1] == '-' && s > 1)) {
                s -= 1;
            }
            (s < e).then_some((s, e))
        }
        What::Sentence => {
            let mut s = end;
            // Over the marks that close this sentence.
            while s > 0 && ".!?“)".contains(text[s - 1]) {
                s -= 1;
            }
            while s > 0 {
                let c = text[s - 1];
                if brk(c) || c == '\u{b}' {
                    break;
                }
                if ".!?".contains(c) && text.get(s).is_some_and(|n| space(*n)) {
                    let head: String = text[s.saturating_sub(12)..s].iter().collect();
                    if !abbreviated(&head) {
                        break;
                    }
                }
                s -= 1;
            }
            while s < end && space(text[s]) {
                s += 1;
            }
            (s < end).then_some((s, end))
        }
        What::Paragraph => {
            let mut s = end;
            while s > 0 && !brk(text[s - 1]) {
                s -= 1;
            }
            (s < end).then_some((s, end))
        }
        What::Phrase(p) => phrase(p, text, cursor),
    }
}

/// The last place before the cursor that says `p`, else the first after it.
/// Case and punctuation do not count; one long word may be misheard by a
/// letter or two.
fn phrase(p: &str, text: &[char], cursor: usize) -> Option<(usize, usize)> {
    let mut words: Vec<(usize, usize, String)> = Vec::new();
    let mut i = 0;
    while i < text.len() {
        if text[i].is_alphanumeric() {
            let s = i;
            while i < text.len() && text[i].is_alphanumeric() {
                i += 1;
            }
            words.push((s, i, text[s..i].iter().collect::<String>().to_lowercase()));
        } else {
            i += 1;
        }
    }
    let want: Vec<String> = norm(p).split(' ').map(str::to_string).collect();
    if want.is_empty() || want[0].is_empty() || words.len() < want.len() {
        return None;
    }
    let pick = |same: &dyn Fn(&str, &str) -> bool| {
        let hits: Vec<(usize, usize)> = words
            .windows(want.len())
            .filter(|w| w.iter().zip(&want).all(|(a, b)| same(&a.2, b)))
            .map(|w| (w[0].0, w[want.len() - 1].1))
            .collect();
        hits.iter()
            .rev()
            .find(|(_, e)| *e <= cursor)
            .or_else(|| hits.first())
            .copied()
    };
    // The recognizer writes "2 Wochen" now and "zwei Wochen" another time.
    let same_number = |a: &str, b: &str| number(a).is_some() && number(a) == number(b);
    pick(&|a, b| a == b || same_number(a, b)).or_else(|| {
        pick(&|a, b| {
            let n = b.chars().count();
            a == b || same_number(a, b) || n >= 5 && distance(a, b) <= if n >= 9 { 2 } else { 1 }
        })
    })
}

/// Letters to change, add or drop to turn `a` into `b`.
pub fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (diag + usize::from(ca != *cb)).min(row[j] + 1).min(row[j + 1] + 1);
            diag = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// New words in the place of old ones: no full stop the old ones lacked,
/// and the old first letter's size where a sentence starts.
pub fn replacement(old: &str, new: &str, starts_sentence: bool) -> String {
    let mut n = new.trim().to_string();
    if !old.trim_end().ends_with(['.', '!', '?']) {
        n = n.trim_end_matches(['.', '!', '?', ',']).to_string();
    }
    if starts_sentence { capital(&n) } else { n }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Op::*;

    fn t(s: &str) -> Op {
        Text(s.into())
    }
    fn p(s: &str) -> What {
        What::Phrase(s.into())
    }

    #[test]
    fn the_name_below_a_letter_is_no_paragraph_of_it() {
        let end = |t: &str| {
            let c: Vec<char> = t.chars().collect();
            before_closing(&c, c.len()).map(|e| c[..e].iter().collect::<String>())
        };
        let body = Some("Bitte bestätigen Sie.\r\r".to_string());
        assert_eq!(
            end("Bitte bestätigen Sie.\r\rMit freundlichen Grüßen\r\rAlex Muster"),
            body
        );
        assert_eq!(end("Bitte bestätigen Sie.\r\rMit freundlichen Grüßen\r"), body);
        assert_eq!(end("Hallo.\rBis morgen."), None);
        assert_eq!(addressee("die Muster GmbH"), "Muster GmbH");
        assert_eq!(addressee("Herrn Muster"), "Herrn Muster");
    }

    #[test]
    fn breaks_and_marks_inside_a_sentence() {
        assert_eq!(
            parse("Hallo Anna, neuer Absatz. Bis morgen neue Zeile Gruß"),
            [t("Hallo Anna,"), Paragraph, t("Bis morgen"), Line, t("Gruß")]
        );
        assert_eq!(parse("Neuer Absatz."), [Paragraph]);
        assert_eq!(parse("Leerzeile."), [Blank]);
        assert_eq!(
            parse("Der Preis beträgt fett an 100 Euro fett aus inklusive Versand."),
            [
                t("Der Preis beträgt"),
                Turn(Style::Bold, true),
                t("100 Euro"),
                Turn(Style::Bold, false),
                t("inklusive Versand.")
            ]
        );
        assert_eq!(parse("Kommen Sie morgen Fragezeichen"), [t("Kommen Sie morgen?")]);
        assert_eq!(parse("Kommen Sie morgen, Fragezeichen."), [t("Kommen Sie morgen?")]);
        assert_eq!(
            parse("Herr Müller Klammer auf Vertrieb Klammer zu ruft an."),
            [t("Herr Müller (Vertrieb) ruft an.")]
        );
        assert_eq!(parse("Wir kommen Punkt"), [t("Wir kommen.")]);
    }

    #[test]
    fn the_full_stop_after_bold_stays() {
        assert_eq!(
            parse("Das ist fett an wichtig fett aus."),
            [
                t("Das ist"),
                Turn(super::Style::Bold, true),
                t("wichtig."),
                Turn(super::Style::Bold, false)
            ]
        );
    }

    #[test]
    fn words_that_only_look_like_marks_stay() {
        for s in [
            "Das ist der wichtigste Punkt.",
            "Ich brauche eine neue Zeile in der Tabelle.",
            "Dazu komme ich im nächsten Punkt.",
            "Er war fett.",
            "Bitte löschen Sie meine Daten.",
            "Wir bitten um Rückgabe.",
            "Der Betreff fehlt in Ihrer Mail an uns und an die Kollegen aus dem Vertrieb.",
            "Das Datum passt uns gut.",
            "Der Text ist rot.",
        ] {
            assert_eq!(parse(s), [t(s)], "{s}");
        }
        assert_eq!(parse("Wörtlich: neuer Absatz"), [t("neuer Absatz")]);
        assert_eq!(parse("Ähm, wir kommen ähm morgen."), [t("wir kommen morgen.")]);
    }

    #[test]
    fn looks_for_words_already_there() {
        use super::Change as C;
        use super::Style::*;
        assert_eq!(parse("Letztes Wort fett."), [Look(What::Word, C::Style(Bold, true))]);
        assert_eq!(
            parse("Mach den letzten Satz fett"),
            [Look(What::Sentence, C::Style(Bold, true))]
        );
        assert_eq!(parse("Das fett"), [Look(What::Piece, C::Style(Bold, true))]);
        assert_eq!(
            parse("Mach Rechnung fett."),
            [Look(p("Rechnung"), C::Style(Bold, true))]
        );
        assert_eq!(
            parse("Mach das Wort Rechnung bitte fett"),
            [Look(p("Rechnung bitte"), C::Style(Bold, true))]
        );
        assert_eq!(
            parse("Unterstreiche den letzten Absatz"),
            [Look(What::Paragraph, C::Style(Underline, true))]
        );
        assert_eq!(
            parse("Mach alles nicht mehr fett"),
            [Look(What::All, C::Style(Bold, false))]
        );
        assert_eq!(parse("Setz Angebot auf 16 Punkt"), [Look(p("Angebot"), C::Size(16.0))]);
        assert_eq!(parse("Schreib Müller groß"), [Look(p("Müller"), C::Capital)]);
        assert_eq!(parse("Letztes Wort in Großbuchstaben"), [Look(What::Word, C::Upper)]);
        assert_eq!(parse("Schriftgröße 14."), [Size(14.0)]);
        assert_eq!(parse("Fett an"), [Turn(Bold, true)]);
        assert_eq!(parse("Zentriert."), [Place(Align::Center)]);
        assert_eq!(parse("Markiere den letzten Satz"), [Select(What::Sentence)]);
        assert_eq!(
            parse("Markiere Rechnung fett"),
            [Look(p("Rechnung"), C::Style(Bold, true))]
        );
    }

    #[test]
    fn corrections() {
        assert_eq!(
            parse("Ersetze Montag durch Dienstag."),
            [Replace("Montag".into(), "Dienstag".into())]
        );
        assert_eq!(
            parse("Ändere das Wort Müller in Meier Schmidt"),
            [Replace("Müller".into(), "Meier Schmidt".into())]
        );
        assert_eq!(parse("Streich das."), [Delete(What::Piece)]);
        assert_eq!(parse("Letztes Wort löschen"), [Delete(What::Word)]);
        assert_eq!(parse("Lösche den letzten Satz bitte"), [Delete(What::Sentence)]);
        assert_eq!(parse("Lösche unverzüglich"), [Delete(p("unverzüglich"))]);
        assert_eq!(
            parse("Korrektur, wir kommen am Dienstag."),
            [Rewrite("wir kommen am Dienstag.".into())]
        );
        assert_eq!(parse("Rückgängig"), [Undo]);
        assert_eq!(
            parse("Korrigiere den Text"),
            [Improve(
                What::All,
                "Korrigiere Rechtschreibung, Grammatik und Zeichensetzung".into()
            )]
        );
        assert!(matches!(
            &parse("Formuliere den letzten Absatz etwas höflicher")[..],
            [Improve(What::Paragraph, _)]
        ));
    }

    #[test]
    fn as_the_recognizer_wrote_it() {
        assert_eq!(parse("Streicht das."), [Delete(What::Piece)]);
        assert_eq!(
            parse("Ersetzt 2 Wochen durch 3 Wochen"),
            [Replace("2 Wochen".into(), "3 Wochen".into())]
        );
        let s: Vec<char> = "Es dauert zwei Wochen.".chars().collect();
        assert_eq!(locate(&p("2 Wochen"), &s, s.len()), Some((10, 21)));
        assert!(continues("Wir kommen am", "Montag."));
        assert!(continues("Wir kommen morgen.", "Um drei Uhr."));
        assert!(!continues("Wir kommen morgen.", "Danach essen wir."));
        assert!(!continues("Haben Sie Fragen", "Mit freundlichen Grüßen."));
    }

    #[test]
    fn orders_about_the_message() {
        // As they were said and typed instead (23.12.2026).
        for t in [
            "Die Nachricht senden.",
            "Sende die Nachricht ab.",
            "Sende die Nachricht an Tom ab.",
            "Schick die Nachricht an Anna Beispiel.",
            "Sende die Nachricht in WhatsApp an Tom ab.",
            "Die Nachricht an Tom auf WhatsApp absenden.",
            "Ja, senden.",
            "Nachricht absenden",
            "Okay, dann schick das jetzt ab.",
            "Schick ab!",
            "WhatsApp senden",
            "Bitte die E-Mail abschicken.",
            "Senden.",
        ] {
            assert_eq!(message_order(t), Some(Op::Send), "{t}");
        }
        for t in [
            "Die Nachricht löschen.",
            "Nachricht löschen.",
            "Die Nachricht senden löschen.",
            "Lösche den ganzen Text.",
            "Alles löschen",
            "Neue Nachricht.",
            "Nochmal von vorne.",
        ] {
            assert_eq!(message_order(t), Some(Delete(What::All)), "{t}");
        }
        for t in [
            "Hallo Tom, du Vogel!",
            "Ich sende dir die Nachricht morgen.",
            "Schick mir die Nachricht.",
            "Schick eine Nachricht an Tom.",
            "Sende",
            "Die Nachricht.",
            "Hast du die Nachricht gelöscht?",
            "Kannst du das löschen?",
            "Lösche das Wort Text",
            "Lösche den letzten Satz",
            "Das löschen",
            "Neue Nachricht von Anna.",
            "Ab.",
            "",
        ] {
            assert_eq!(message_order(t), None, "{t}");
        }
        let message_ops = |t: &str| message_ops(t, false);
        assert_eq!(message_ops("Hallo, du Vogel!"), [t("Hallo, du Vogel!")]);
        assert_eq!(
            message_ops("Bin gleich da. Nachricht senden."),
            [t("Bin gleich da."), Send]
        );
        assert_eq!(
            message_ops("Neue Nachricht. Hallo Tom, du Vogel. Aufstehen."),
            [Delete(What::All), t("Hallo Tom, du Vogel. Aufstehen.")]
        );
        assert_eq!(message_ops("Hallo Tom, du Vogel!"), [t("Hallo Tom, du Vogel!")]);
        assert_eq!(message_ops("Wörtlich: Nachricht senden."), [t("Nachricht senden.")]);
    }

    #[test]
    fn letters_save_and_the_end() {
        assert_eq!(
            parse("Sehr geehrte Damen und Herren."),
            [t("Sehr geehrte Damen und Herren,"), Blank]
        );
        assert_eq!(
            parse("Mit freundlichen Grüßen, Alex Beispiel."),
            [Gap, t("Mit freundlichen Grüßen"), Blank, t("Alex Beispiel")]
        );
        assert_eq!(
            parse("Betreff: Kündigung meines Vertrags."),
            [Subject("Kündigung meines Vertrags".into())]
        );
        assert_eq!(
            parse("Speichere den Brief als Kündigung Strom."),
            [Save(Some("Kündigung Strom".into()))]
        );
        assert_eq!(parse("Als PDF speichern"), [Pdf]);
        assert_eq!(
            parse("Überschrift Unser Angebot"),
            [Heading(1), t("Unser Angebot"), Paragraph, Heading(0)]
        );
        assert_eq!(parse("Diktat Ende."), [End]);
        assert_eq!(parse("Fertig."), [End]);
        assert_eq!(without_order("Schreibe: Na du?", false), "Na du?");
        assert_eq!(without_order("Schreibe. Na du?", true), "Na du?");
        assert_eq!(without_order("Schreibe na du", true), "na du");
        assert_eq!(without_order("Schreibe.", true), "");
        assert_eq!(without_order("Schreibe na du", false), "Schreibe na du");
        assert_eq!(without_order("Schreib mir bald.", true), "Schreib mir bald.");
        assert_eq!(without_order("Nachricht angekommen.", true), "Nachricht angekommen.");
        assert_eq!(parse("Danke."), [t("Danke.")], "a dictated thank-you is text");
        assert_eq!(parse("Senden."), [Send]);
    }

    #[test]
    fn the_name_below_a_letter() {
        let b = "Text.\r\rMit freundlichen Grüßen\r\r";
        assert_eq!(signature(b, "Alex muster.").as_deref(), Some("Alex Muster"));
        assert_eq!(signature("Wir kommen.\r\r", "Alex muster."), None);
        assert_eq!(signature(b, "Ich habe noch eine Frage zu Ihrem Angebot."), None);
    }

    #[test]
    fn the_first_letter_and_the_space() {
        assert_eq!(fit("", "hallo"), "Hallo");
        assert_eq!(fit("Wir kommen.", "danach essen wir."), " Danach essen wir.");
        assert_eq!(fit("Wir kommen", "Und bringen Kuchen mit."), " und bringen Kuchen mit.");
        assert_eq!(fit("Wir kommen", "Montag."), " Montag.");
        assert_eq!(
            fit("Sehr geehrte Damen und Herren,\r\r", "Wir danken Ihnen."),
            "wir danken Ihnen."
        );
        assert_eq!(fit("Hallo", ", ja"), ", ja");
        assert_eq!(fit("Hallo ", "Anna"), "Anna");
        assert_eq!(fit("am 3.", "Mai"), " Mai");
    }

    #[test]
    fn finds_words_sentences_and_phrases() {
        let s: Vec<char> = "Guten Tag.\rWir liefern am 3. Mai. Die Rechnung liegt bei. "
            .chars()
            .collect();
        let at = |w: What| locate(&w, &s, s.len()).map(|(a, b)| s[a..b].iter().collect::<String>());
        assert_eq!(at(What::Word).as_deref(), Some("bei"));
        assert_eq!(at(What::Sentence).as_deref(), Some("Die Rechnung liegt bei."));
        assert_eq!(
            at(What::Paragraph).as_deref(),
            Some("Wir liefern am 3. Mai. Die Rechnung liegt bei.")
        );
        assert_eq!(at(p("rechnung")).as_deref(), Some("Rechnung"));
        assert_eq!(at(p("die Rechnungen")).as_deref(), Some("Die Rechnung"));
        assert_eq!(at(p("Kuchen")), None);
        let one: Vec<char> = "Wir liefern am 3. Mai.".chars().collect();
        assert_eq!(locate(&What::Sentence, &one, one.len()), Some((0, one.len())));
    }

    #[test]
    fn replacements_keep_the_sentence() {
        assert_eq!(replacement("Montag", "Dienstag.", false), "Dienstag");
        assert_eq!(replacement("Wir kommen.", "wir gehen.", true), "Wir gehen.");
    }
}
