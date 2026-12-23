//! What a typed request means before it reaches the brain. OS-neutral and
//! tested on any OS.
//!
//! The Windows client acts only inside one bound app (Private mode) and has
//! no launcher of its own, so "öffne Chrome und geh auf wetter.com" is split
//! here: Windive opens Chrome, binds the session to it, and sends only
//! "geh auf wetter.com" to the brain.

/// A request split into the app to open first and the rest for the brain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub open: Option<String>,
    pub rest: Option<String>,
}

/// With the forms speech recognition makes of "öffne" ("Öffna Chrome" sent
/// the request to the model, which then tried to type "start chrome" into a
/// terminal, 16.12.2026).
const OPEN_WORDS: [&str; 13] = [
    "öffne ", "öffna ", "öffnen ", "öffnet ", "offne ", "öfne ", "åbne ", "åben ", "starte ", "starten ", "open ",
    "start ", "mach ",
];
/// ", ": "Öffne Downloads, markiere die oberste Datei und …" (19.12.2026).
const AND_WORDS: [&str; 8] = [
    ", und dann ",
    ", und ",
    ", dann ",
    ", ",
    " und dann ",
    " und ",
    " and then ",
    " and ",
];
/// Words after the app name that belong to "mach X auf" / "öffne bitte X".
const FILLER: [&str; 8] = [
    "bitte ",
    "mal ",
    "das programm ",
    "die app ",
    "den ",
    "die ",
    "das ",
    "the ",
];

/// Greetings and fillers before a spoken request: "Hallo, öffne bitte Chrome."
/// "jarvis": the tail of the wake word often makes it into the recording.
const LEAD: [&str; 22] = [
    "hallo", "hey", "hi", "windive", "jarvis", "ok", "okay", "also", "bitte", "so", "äh", "ähm", "na", "ja", "gut",
    "nun", "jetzt", "dann", "und", "höre", "hör", "nochmal",
];
/// How a request begins. "Okay, lösche die Textdatei" was no request for
/// Windive itself because of the "Okay" (19.12.2026).
const VERBS: [&str; 25] = [
    "leer", "lehr", "schreib", "geh", "such", "klick", "scroll", "tipp", "zeig", "mach", "lösch", "schließ",
    "schliess", "beende", "lies", "spiel", "fass", "erinner", "merk", "speicher", "stopp", "wechsl", "stell", "leg",
    "google",
];

/// The request without a spoken greeting in front and a full stop behind.
/// Spoken "Hashtag Spaßhaben" -> "#Spaßhaben": the model wrote the word out
/// and the post went up as "…, Hashtag Spaßhaben" (17.12.2026).
pub fn hashtags(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let bare = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = bare(words[i]);
        // "Hash Tag" as two words.
        let skip = if matches!(w.as_str(), "hashtag" | "hastag" | "häschtag" | "hashteg" | "hashtags") {
            1
        } else if w == "hash" && words.get(i + 1).is_some_and(|n| bare(n) == "tag") {
            2
        } else {
            0
        };
        if skip > 0
            && let Some(next) = words.get(i + skip)
            && next.chars().next().is_some_and(char::is_alphanumeric)
        {
            // Keep what precedes "Hashtag" in its word ("(" or a quote).
            let lead: String = words[i].chars().take_while(|c| !c.is_alphanumeric()).collect();
            out.push(format!("{lead}#{next}"));
            i += skip + 1;
            continue;
        }
        out.push(words[i].to_string());
        i += 1;
    }
    out.join(" ")
}

/// "Öffne den Editor und schreib …" is meant for an empty page. Notepad and
/// Word come up with the documents of last time: the shopping list went
/// into an open log file (19.12.2026). `rest` is the request after the
/// opening, `title` the window's title.
pub fn wants_new_page(app: &str, rest: &str, title: &str) -> bool {
    let rest = rest.to_lowercase();
    let writes = ["schreib", "notier", "tipp", "verfass"]
        .iter()
        .any(|w| rest.starts_with(w));
    let there = [
        "darunter",
        "dahinter",
        "weiter",
        "dazu",
        "ans ende",
        "am ende",
        "an den anfang",
        "hier",
        "dort",
        "in die datei",
    ]
    .iter()
    .any(|w| rest.split(':').next().is_some_and(|head| head.contains(w)));
    let title = title.to_lowercase();
    let empty = title.starts_with("unbenannt") || title.starts_with("untitled");
    ["notepad", "winword"].contains(&app.to_lowercase().as_str()) && writes && !there && !empty
}

/// A whole German short command in the English words of the brain's instant
/// grammar, which runs it without a model. Only an exact phrase: "geh
/// zurück zu Amazon" is a task for the model and stays as it is.
pub fn instant_english(text: &str) -> Option<&'static str> {
    let t = text
        .trim()
        .trim_end_matches(['.', '!'])
        .trim_start_matches("bitte ")
        .trim_end_matches(" bitte")
        .to_lowercase();
    let t = t.trim();
    // "Schließe den Tab in Chrome", "Ich scrolle weiter", and what speech
    // recognition made of it on 19.12.2026: "Fließe", "Gließe", "Krolle",
    // "den Top".
    let t = t.strip_suffix(" in chrome").unwrap_or(t);
    let t = t.strip_prefix("ich ").unwrap_or(t);
    let heard = misheard(t);
    let t = heard.as_str();
    Some(match t {
        "scroll runter"
        | "scrolle runter"
        | "runterscrollen"
        | "nach unten scrollen"
        | "scroll nach unten"
        | "scrolle nach unten"
        | "scrolle weiter"
        | "scroll weiter"
        | "weiter scrollen"
        | "weiterscrollen"
        | "scrolle weiter runter"
        | "scroll weiter runter"
        | "scrolle wieder runter"
        | "scrolle weiter nach unten"
        | "weiter runter"
        | "weiter nach unten"
        | "runter"
        | "nach unten" => "scroll down",
        "scroll hoch" | "scrolle hoch" | "hochscrollen" | "nach oben scrollen" | "scroll nach oben"
        | "scrolle nach oben" | "hoch" | "nach oben" | "rauf" => "scroll up",
        "scrolle bis zum ende"
        | "scroll bis zum ende"
        | "scrolle ganz runter"
        | "scroll ganz runter"
        | "scrolle ganz nach unten"
        | "scroll ganz nach unten"
        | "ganz nach unten"
        | "bis zum ende" => "to the end",
        "scrolle ganz hoch"
        | "scroll ganz hoch"
        | "scrolle ganz nach oben"
        | "scroll ganz nach oben"
        | "ganz nach oben"
        | "scrolle zum anfang"
        | "zum anfang"
        | "zum seitenanfang" => "to the top",
        "scrolle weiter hoch"
        | "scroll weiter hoch"
        | "scrolle weiter nach oben"
        | "weiter hoch"
        | "weiter nach oben" => "scroll up",
        "scrolle wieder hoch" | "scroll wieder hoch" | "oben scrollen" | "scrolle wieder nach oben" => "scroll up",
        "seite runter" | "eine seite runter" | "bild runter" | "eine seite weiter" => "page down",
        "seite hoch" | "eine seite hoch" | "bild hoch" | "eine seite zurück" => "page up",
        "nächster tab" | "nächsten tab" | "nächster reiter" | "tab weiter" => "next tab",
        "vorheriger tab" | "vorherigen tab" | "voriger tab" | "letzter tab" | "tab zurück" => "previous tab",
        "zoom rein" | "reinzoomen" | "hineinzoomen" | "vergrößern" | "größer" => "zoom in",
        "zoom raus" | "rauszoomen" | "herauszoomen" | "verkleinern" | "kleiner" => "zoom out",
        "zurück" | "geh zurück" | "gehe zurück" | "seite zurück" => "go back",
        "vorwärts" | "geh vorwärts" | "gehe vorwärts" => "go forward",
        "neu laden" | "seite neu laden" | "aktualisieren" | "seite aktualisieren" => "reload",
        "neuer tab" | "neuen tab" | "neuen tab öffnen" | "öffne einen neuen tab" | "neues tab" => "new tab",
        "tab schließen"
        | "schließ den tab"
        | "schließe den tab"
        | "schließ diesen tab"
        | "schließe diesen tab"
        | "schließe den top"
        | "schließ den top"
        | "tab zu"
        | "mach den tab zu" => "close tab",
        "zoom normal" | "normale größe" | "normal" | "zoom zurücksetzen" | "zoom 100 prozent" => "reset zoom",
        "rückgängig" | "mach das rückgängig" | "mach es rückgängig" | "rückgängig machen" => "undo",
        "auf der seite suchen" | "suchleiste" | "suchen auf der seite" => "find",
        "nochmal" | "noch mal" | "nochmals" | "noch einmal" => "again",
        "ein bisschen mehr" | "etwas mehr" | "noch ein bisschen" | "ein stück mehr" => "a little more",
        "noch eine seite" | "eine seite mehr" => "another page",
        "klick" | "klicke" | "klicken" | "klick hier" => "click",
        "doppelklick" | "doppelklicken" => "double click",
        "rechtsklick" | "rechtsklicken" => "right click",
        _ => return None,
    })
}

pub fn tidy(text: &str) -> String {
    // Typed text may carry double spaces ("suche  nach lg tv" searched for
    // "nach lg tv", 17.12.2026).
    let text = hashtags(text);
    let mut t = text.trim().trim_end_matches(['.', '!', '?']).trim().to_string();
    loop {
        let lower = t.to_lowercase();
        // A greeting goes when punctuation follows it ("Hallo, ...") or a
        // command or another filler does ("hey windive öffne ..."); "Hallo
        // Welt" stays as it is.
        // Only before a command: "Hallo, ich teste mal …" is what the user
        // wants written, and losing its "Hallo," put a made-up text on X
        // (17.12.2026). Windive's own names go before anything.
        let command = |rest: &str| {
            OPEN_WORDS
                .iter()
                .chain(LEAD.iter())
                .any(|o| rest.starts_with(o.trim_end()))
                || VERBS.iter().any(|v| rest.starts_with(v))
        };
        let Some(word) = LEAD.iter().find(|w| {
            let Some(after) = lower.strip_prefix(*w) else {
                return false;
            };
            let rest = after.trim_start_matches([',', '!', '.', ' ']);
            (after.starts_with([',', '!', '.']) && (matches!(**w, "windive" | "jarvis") || command(rest)))
                || after.strip_prefix(' ').is_some_and(command)
        }) else {
            break;
        };
        t = t[word.len()..].trim_start_matches([',', '!', '.', ' ']).to_string();
    }
    t
}

/// First words speech recognition got wrong: no request starts with these.
pub fn misheard(text: &str) -> String {
    const HEARD: [(&str, &str); 8] = [
        ("colle ", "scrolle "),
        ("kolle ", "scrolle "),
        ("scholle ", "scrolle "),
        ("fließe ", "schließe "),
        ("gließe ", "schließe "),
        ("fliesse ", "schließe "),
        ("krolle ", "scrolle "),
        ("rolle ", "scrolle "),
    ];
    let lower = text.to_lowercase();
    for (wrong, right) in HEARD {
        if lower.starts_with(wrong) {
            return format!("{right}{}", text.get(wrong.len()..).unwrap_or_default());
        }
    }
    text.to_string()
}

/// "Schließe Outlook", "beende Opera", "mach Outlook zu": the app's name.
pub fn close_name(text: &str) -> Option<String> {
    let mut t = misheard(&tidy(text));
    // "Schließe, Opera" (19.12.2026).
    if t.split_whitespace().next().is_some_and(|w| w.ends_with(',')) {
        t = t.replacen(',', "", 1);
    }
    let lower = t.to_lowercase();
    let mut name = None;
    for w in ["schließe ", "schliesse ", "schließ ", "beende ", "close ", "quit "] {
        if lower.starts_with(w) {
            name = Some(t[w.len()..].to_string());
            break;
        }
    }
    if name.is_none() && lower.starts_with("mach ") && (lower.ends_with(" zu") || lower.ends_with(" aus")) {
        name = Some(t[5..t.len() - 3].to_string());
    }
    let name = name?;
    let name = name
        .trim()
        .trim_start_matches("das ")
        .trim_start_matches("den ")
        .trim_start_matches("die ")
        .trim();
    // "Schließe das Fenster", "schließe den Tab": not an app's name.
    let generic = [
        "fenster", "tab", "top", "reiter", "dialog", "menü", "popup", "programm", "alles", "es",
    ];
    let low = name.to_lowercase();
    let folder = low.starts_with("ordner ") || low.ends_with(" ordner");
    (!name.is_empty() && (folder || !name.contains(' ')) && !generic.contains(&name.to_lowercase().as_str()))
        .then(|| name.to_string())
}

pub fn parse(text: &str) -> Request {
    let tidied = tidy(text);
    let t = tidied.as_str();
    let lower = t.to_lowercase();
    let Some(word) = OPEN_WORDS.iter().find(|w| lower.starts_with(*w)) else {
        return Request {
            open: None,
            rest: (!t.is_empty()).then(|| t.to_string()),
        };
    };
    // "mach" only opens with "auf" ("mach Chrome auf"); otherwise it is a task.
    let mut name_part = t[word.len()..].to_string();
    let mut rest = None;
    let lower_part = name_part.to_lowercase();
    if let Some((i, and)) = AND_WORDS
        .iter()
        .filter_map(|a| lower_part.find(a).map(|i| (i, *a)))
        .min_by_key(|(i, _)| *i)
    {
        let after = name_part[i + and.len()..].trim().to_string();
        rest = (!after.is_empty()).then_some(after);
        name_part.truncate(i);
    }
    let mut name = name_part.trim().to_string();
    if *word == "mach " {
        match name.to_lowercase().strip_suffix(" auf").map(str::len) {
            Some(n) => name.truncate(n),
            None => {
                return Request {
                    open: None,
                    rest: Some(t.to_string()),
                };
            }
        }
    }
    loop {
        let l = name.to_lowercase();
        match FILLER.iter().find(|f| l.starts_with(*f)) {
            Some(f) => name = name[f.len()..].trim().to_string(),
            None => break,
        }
    }
    let name = name
        .trim_matches(|c: char| c == '"' || c == '„' || c == '“' || c == '.' || c == ',' || c.is_whitespace())
        .to_string();
    // A sentence, not an app name ("öffne die Einstellungen von Chrome und ...")
    // goes to the brain whole.
    if name.is_empty() || name.split_whitespace().count() > 3 || name.len() > 60 {
        return Request {
            open: None,
            rest: Some(t.to_string()),
        };
    }
    Request { open: Some(name), rest }
}

/// Verbs before a web address: "geh auf wetter.com", "go to x.de".
const URL_VERBS: [&str; 14] = [
    "gehe zu ",
    "geh zu ",
    "gehe auf ",
    "geh auf ",
    "navigiere zu ",
    "öffne ",
    "starte ",
    "zeig mir ",
    "zeige ",
    "zeig ",
    "ruf ",
    "go to ",
    "open ",
    "",
];

/// A web address the request is only about ("geh auf wetter.com",
/// "wetter.com aufrufen"), with https:// added; None for anything else.
/// Windive opens it in the browser itself: the brain would press Ctrl+L,
/// and background input on Windows cannot send shortcuts.
pub fn url(text: &str) -> Option<String> {
    let low = lower_url(text)?;
    // Paths know capitals ("youtube.com/watch?v=dQw4…"): taken as typed.
    let said = low.split_once("://").map_or(low.as_str(), |(_, r)| r);
    let at = text.to_lowercase().find(said);
    let typed = at.and_then(|i| text.get(i..i + said.len()));
    Some(match typed {
        Some(t) if t.to_lowercase() == said => format!("{}{t}", &low[..low.len() - said.len()]),
        _ => low,
    })
}

fn lower_url(text: &str) -> Option<String> {
    // Spoken addresses come back as "wetter. com" or "wetter punkt com".
    let t = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    let t = t
        .replace(" punkt ", ".")
        .replace(" dot ", ".")
        .replace(". ", ".")
        .replace(" .", ".");
    let rest = URL_VERBS.iter().find_map(|v| t.strip_prefix(v))?;
    let rest = rest
        .trim()
        .trim_end_matches(" auf")
        .trim_end_matches(" aufrufen")
        .trim();
    // A misheard verb before "zu"/"auf" ("gege zu twitter.com", 17.12.2026):
    // one word, then the address.
    let rest = match rest.split_once(" zu ").or_else(|| rest.split_once(" auf ")) {
        Some((w, x)) if !w.contains(' ') => x.trim(),
        _ => rest,
    };
    let rest = rest
        .strip_prefix("die seite ")
        .or_else(|| rest.strip_prefix("die webseite "))
        .unwrap_or(rest)
        .trim();
    // "Öffne Wikipedia und suche dort nach Bremen" looked for a program
    // called Wikipedia (17.12.2026): well-known sites by their bare name.
    let rest = match rest {
        "wikipedia" => "de.wikipedia.org",
        "amazon" => "amazon.de",
        "ebay" => "ebay.de",
        "youtube" => "youtube.com",
        "google" => "google.de",
        "twitter" => "x.com",
        // Spoken without its dot (19.12.2026).
        "spiegel" | "spiegelde" | "spiegel de" => "spiegel.de",
        other => other,
    };
    if rest.contains(char::is_whitespace) || rest.is_empty() {
        return None;
    }
    let ok = |c: char| c.is_ascii_alphanumeric() || "-._~:/?#[]@!$&'()*+,;=%äöüß".contains(c);
    if !rest.chars().all(ok) {
        return None;
    }
    let (scheme, host) = match rest.split_once("://") {
        Some((s, h)) if s == "http" || s == "https" => (s, h),
        Some(_) => return None,
        None => ("https", rest),
    };
    let host_only = host.split(['/', '?', '#']).next().unwrap_or("");
    let tld = host_only.rsplit('.').next().unwrap_or("");
    let labels = host_only.split('.').count();
    if labels < 2 || !(2..=24).contains(&tld.len()) || !tld.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    Some(format!("{scheme}://{host}"))
}

/// Browsers whose executable takes a URL as its argument (a new tab in the
/// open window).
/// "Suche nach Chips" -> "Chips". Only the plain form: "such mir den
/// günstigsten Teppich raus" stays a task for the model.
pub fn search(text: &str) -> Option<String> {
    // "Suche nach X", "Ich suche nach X", "Such mal bitte X", "Wir suchen X",
    // "Finde X", "Google X": who, the verb, fillers, an optional "nach".
    const WHO: [&str; 2] = ["ich ", "wir "];
    const VERBS: [&str; 10] = [
        "suche ",
        "such ",
        "suchen ",
        "finde ",
        "find ",
        "search for ",
        "search ",
        "google ",
        "googel ",
        "googele ",
    ];
    // "suche da nach LG TV" (17.12.2026: went to the model).
    const FILL: [&str; 8] = ["mal ", "bitte ", "da ", "dort ", "hier ", "jetzt ", "nach ", "for "];
    let t = tidy(text);
    let lower = t.to_lowercase();
    let mut at = WHO.iter().find(|w| lower.starts_with(*w)).map_or(0, |w| w.len());
    at += VERBS.iter().find(|v| lower[at..].starts_with(*v))?.len();
    while let Some(f) = FILL.iter().find(|f| lower[at..].starts_with(*f)) {
        at += f.len();
    }
    let q = t[at..]
        .trim()
        .trim_matches(|c: char| c == '"' || c == '„' || c == '“' || c == '.');
    let q = q.strip_suffix(" auf amazon").unwrap_or(q);
    // "Such mir den günstigsten raus", "finde heraus, ob ...": a job for the
    // model, not a search box.
    let ql = q.to_lowercase();
    let job = ["mir ", "uns ", "heraus", "raus ", "aus,", "ob "]
        .iter()
        .any(|w| ql.starts_with(w))
        || ql.ends_with(" raus")
        || ql.ends_with(" heraus");
    (!q.is_empty() && !job && q.split_whitespace().count() <= 6).then(|| q.to_string())
}

/// "gehe zu amazon.de und suche nach LG TV" -> (the address, "LG TV").
pub fn go_and_search(text: &str) -> Option<(String, String)> {
    let lower = text.to_lowercase();
    for sep in [" und dann ", " und ", ", dann ", ", "] {
        if let Some(i) = lower.find(sep) {
            let (a, b) = (&text[..i], &text[i + sep.len()..]);
            if let (Some(u), Some(q)) = (url(a), search(b)) {
                return Some((u, q));
            }
        }
    }
    None
}

/// A request that names an address to open: where, in which browser when
/// one is said, and what to do there.
#[derive(Debug, PartialEq)]
pub struct Visit {
    pub url: String,
    pub browser: Option<&'static str>,
    pub rest: Option<String>,
}

/// "Öffne de.wikipedia.org/wiki/Bremen und scroll bis Geschichte" looked for
/// a program of that name. "httpbin.org/forms/post öffnen: füll …" and the
/// spoken "Öffne httpbin.org slash forms slash post in Chrom" went to the
/// model, which was bound to the Claude app and cannot leave it
/// (both 19.12.2026).
pub fn visit(text: &str) -> Option<Visit> {
    const BROWSERS: [(&str, &str); 8] = [
        ("google chrome", "chrome"),
        ("chrome", "chrome"),
        ("chrom", "chrome"),
        ("microsoft edge", "msedge"),
        ("edge", "msedge"),
        ("firefox", "firefox"),
        ("opera", "opera"),
        ("brave", "brave"),
    ];
    let lower = text.to_lowercase();
    if lower.len() != text.len() {
        return None;
    }
    let cut = [": ", ", und dann ", ", dann ", ", ", " und dann ", " und "]
        .iter()
        .filter_map(|sep| lower.find(sep).map(|i| (i, sep.len())))
        .min_by_key(|(i, len)| (*i, std::cmp::Reverse(*len)));
    let (head, rest) = match cut {
        Some((i, len)) => (text.get(..i)?, text.get(i + len..)?),
        None => (text, ""),
    };
    let mut head = head.trim().trim_end_matches(['.', '!', ':']).trim().to_string();
    for (said, sign) in [
        ("slash", "/"),
        ("Slash", "/"),
        ("Schrägstrich", "/"),
        ("schrägstrich", "/"),
    ] {
        head = head.replace(&format!(" {said} "), sign);
    }
    let ends = |h: &str, tail: &str| h.to_lowercase().ends_with(tail) && h.is_char_boundary(h.len() - tail.len());
    // "… öffnen", "… aufrufen": the verb comes last.
    let mut verb_last = false;
    for verb in [" öffnen", " aufrufen", " aufmachen"] {
        if ends(&head, verb) {
            head.truncate(head.len() - verb.len());
            verb_last = true;
        }
    }
    let mut browser = None;
    'found: for (said, stem) in BROWSERS {
        for pre in ["in", "im", "mit", "in den", "in dem"] {
            let tail = format!(" {pre} {said}");
            if ends(&head, &tail) {
                head.truncate(head.len() - tail.len());
                browser = Some(stem);
                break 'found;
            }
        }
    }
    for tail in [" im browser", " im internet"] {
        if ends(&head, tail) {
            head.truncate(head.len() - tail.len());
        }
    }
    let url = url(&head).or_else(|| verb_last.then(|| url(&format!("öffne {head}"))).flatten())?;
    let rest = rest
        .trim()
        .trim_end_matches('.')
        .trim_matches(['„', '“', '”', '"'])
        .trim();
    Some(Visit {
        url,
        browser,
        rest: (!rest.is_empty()).then(|| rest.to_string()),
    })
}

/// Speech recognition writes "Chrom" for the browser.
pub fn chrome_not_chrom(text: &str) -> String {
    let word = |w: &str| {
        let bare = w.trim_end_matches(['.', ',', '!', '?', ':']);
        if bare == "Chrom" || bare == "chrom" {
            format!("Chrome{}", &w[bare.len()..])
        } else {
            w.to_string()
        }
    };
    let dictated = text.to_lowercase();
    if ["schreib", "tipp", "diktier"].iter().any(|v| dictated.contains(v)) {
        return text.to_string();
    }
    text.split(' ').map(word).collect::<Vec<_>>().join(" ")
}

/// The site part of an address: "https://www.amazon.de/x" -> "www.amazon.de".
pub fn host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?.to_lowercase();
    (!host.is_empty()).then_some(host)
}

/// The search page for `query` on the site last opened, Google otherwise.
/// Typing into a page's search field needs Ctrl+A on Windows' background
/// input, which it cannot send; the address works in any browser.
/// Whether `search_url` knows the site's own search (else it is Google).
pub fn has_site_search(site: Option<&str>) -> bool {
    site.is_some() && !search_url(site, "x").starts_with("https://www.google.com/")
}

/// "Suche dort nach X", "such hier X": on the page that is open, not on
/// Google. A site without a known search URL then goes to the model, which
/// uses the page's own search box.
pub fn search_here(text: &str) -> bool {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| matches!(w, "dort" | "da" | "hier" | "drauf" | "darauf"))
}

/// "Wie spät ist es?", "welcher Tag ist heute": answered here from the clock
/// (17.12.2026: the model went looking for a chat window to ask).
pub fn asks_time(text: &str) -> bool {
    let t = tidy(text).to_lowercase();
    let t = t.trim_end_matches('?').trim();
    [
        "wie spät ist es",
        "wie spät ist",
        "wie spät isses",
        "wie spät haben wir",
        "wie spät",
        "wieviel uhr",
        "wie viel uhr",
        "wieviel uhr haben wir",
        "wie viel uhr haben wir",
        "wieviel uhr ist es",
        "wie viel uhr ist es",
        "uhrzeit",
        "welche uhrzeit haben wir",
        "welcher tag ist heute",
        "welches datum ist heute",
        "welches datum haben wir",
        "der wievielte ist heute",
        "what time is it",
        "what day is it",
    ]
    .contains(&t)
}

/// "Zeig mir, wo …", "wo finde ich …": a question about where something is,
/// shown with arrows and boxes (Zeigen) even when Windive is set to Handeln
/// (17.12.2026: answered in words only).
pub fn wants_showing(text: &str) -> bool {
    let t = tidy(text).to_lowercase();
    [
        "zeig mir",
        "zeige mir",
        "zeigt mir",
        "wo finde ich",
        "wo ist",
        "wo sind",
        "wie finde ich",
        "wie komme ich",
        "show me",
        "where is",
        "where do i find",
    ]
    .iter()
    .any(|p| t.starts_with(p))
}

pub fn search_url(site: Option<&str>, query: &str) -> String {
    let q = encode(query);
    let site = site.unwrap_or("");
    let bare = site.strip_prefix("www.").unwrap_or(site);
    if bare.starts_with("amazon.") {
        format!("https://www.{bare}/s?k={q}")
    } else if bare.starts_with("ebay.") {
        format!("https://www.{bare}/sch/i.html?_nkw={q}")
    } else if bare == "youtube.com" || bare == "m.youtube.com" {
        format!("https://www.youtube.com/results?search_query={q}")
    } else if bare.ends_with("wikipedia.org") {
        format!("https://{site}/w/index.php?search={q}")
    } else if bare == "wikipedia.de" {
        // The German portal has no search URL of its own (17.12.2026: went
        // to Google).
        format!("https://de.wikipedia.org/w/index.php?search={q}")
    } else {
        format!("https://www.google.com/search?q={q}")
    }
}

/// Percent-encoding for a query value (spaces as +).
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn is_browser(stem: &str) -> bool {
    ["chrome", "msedge", "firefox", "opera", "brave", "vivaldi", "launcher"]
        .iter()
        .any(|b| b.eq_ignore_ascii_case(stem))
}

/// The planner model for the keys that are set, first match wins. DeepSeek
/// Flash reads images (deepseek-v4-pro does not and cannot plan from the
/// screen). Without a key: the scripted demo model, no network.
pub fn provider(has_key: impl Fn(&str) -> bool) -> (&'static str, &'static str) {
    const CHOICES: [(&str, &str, &str); 5] = [
        // Best screen understanding first. DeepSeek Flash reads images but,
        // live on Amazon, never saw that its first click had worked and
        // wandered off; it stays the fallback and does the speech anyway.
        ("ANTHROPIC_API_KEY", "anthropic:claude-haiku-5-5", "Claude Haiku"),
        // Paid, so no free-tier overload; 0.8 s for a short reply (16.12.2026).
        (
            "OPENROUTER_API_KEY",
            "openrouter:anthropic/claude-haiku-5.5",
            "Claude Haiku über OpenRouter",
        ),
        // 3.5 Flash Lite: on the free tier 3.8 Flash and flash-latest answered
        // 503 "high demand" or not within 90 s (16.12.2026); Lite took 8 s.
        (
            "GEMINI_API_KEY",
            "gemini:gemini-3.5-flash-lite",
            "Gemini 3.5 Flash Lite",
        ),
        ("OPENAI_API_KEY", "openai:gpt-5-mini", "GPT mini"),
        ("DEEPSEEK_API_KEY", "deepseek:deepseek-flash", "DeepSeek Flash"),
    ];
    CHOICES
        .iter()
        .find(|(k, _, _)| has_key(k))
        .map(|(_, spec, label)| (*spec, *label))
        .unwrap_or(("fake:demo", "Demo (ohne Schlüssel, klickt nur zum Schein)"))
}

/// "Gründlich planen": Claude Sonnet instead of Haiku, for the keys that
/// reach it. Haiku pressed 7 x 5 for "12 mal 7" on the calculator although
/// its first plan was right (17.12.2026).
pub fn thorough_provider(has_key: impl Fn(&str) -> bool) -> Option<(&'static str, &'static str)> {
    if has_key("ANTHROPIC_API_KEY") {
        Some(("anthropic:claude-sonnet-5-5", "Claude Sonnet (gründlich)"))
    } else if has_key("OPENROUTER_API_KEY") {
        Some((
            "openrouter:anthropic/claude-sonnet-5.5",
            "Claude Sonnet über OpenRouter (gründlich)",
        ))
    } else {
        None
    }
}

/// Ollama model names that read images (Freefall's first_model.VISION_HINTS).
const VISION_HINTS: [&str; 13] = [
    "qwen3-vl",
    "qwen2.5vl",
    "qwen3.5",
    "holo",
    "llava",
    "llama3.2-vision",
    "minicpm-v",
    "moondream",
    "gemma3",
    "granite3.2-vision",
    "mistral-small3",
    "-vl",
    "vision",
];

/// What to pull when no vision model is there yet.
pub const LOCAL_SUGGESTION: &str = "qwen2.5vl:7b";

/// "Lokal": the first pulled Ollama model that reads the screen, as a
/// Freefall spec. None: Ollama has none (or is not running).
pub fn local_provider(models: &[String]) -> Option<String> {
    VISION_HINTS
        .iter()
        .find_map(|h| models.iter().find(|m| m.to_lowercase().contains(h)))
        .map(|m| format!("ollama:{m}"))
}

/// The model names in Ollama's /api/tags answer, without a JSON parser.
pub fn ollama_names(json: &str) -> Vec<String> {
    json.split("\"name\"")
        .skip(1)
        .filter_map(|rest| {
            let rest = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
            Some(rest[..rest.find('"')?].to_string())
        })
        .collect()
}

/// "Live": the realtime voice-and-screen model the keys reach.
pub fn live_provider(has_key: impl Fn(&str) -> bool) -> Option<(&'static str, &'static str)> {
    if has_key("GEMINI_API_KEY") {
        Some(("gemini-live:gemini-live-1", "Gemini Live"))
    } else if has_key("OPENAI_API_KEY") {
        Some(("openai-realtime:gpt-realtime-2.1", "OpenAI Realtime"))
    } else {
        None
    }
}

/// Whether the release tag `remote` ("v0.4.0") is newer than `local`
/// ("0.3.0"). Anything that is not three numbers is not newer.
pub fn newer(remote: &str, local: &str) -> bool {
    let parse = |v: &str| -> Option<(u32, u32, u32)> {
        let mut it = v
            .trim()
            .trim_start_matches('v')
            .split('.')
            .map(|p| p.parse::<u32>().ok());
        Some((it.next()??, it.next()??, it.next()??))
    };
    matches!((parse(remote), parse(local)), (Some(r), Some(l)) if r > l)
}

/// "tag_name" from GitHub's latest-release JSON, without a JSON parser.
pub fn tag_name(json: &str) -> Option<String> {
    let i = json.find("\"tag_name\"")?;
    let rest = &json[i + 10..];
    let start = rest.find('"')? + 1;
    let len = rest[start..].find('"')?;
    Some(rest[start..start + len].to_string())
}

/// Freefall's decider: it answers "is the task done?" after each turn that
/// acted (the task ends at 0.8) and scores risk. "local" is word lists and
/// says 0.5 to "done?" every time, so a weak planner never learned that its
/// first click had already finished the job. Gemini Decision 2 through
/// OpenRouter's Decisions API told an open product page (0.83) from an
/// unclicked result list (0.12) in 0.3 s.
pub fn decider(has_key: impl Fn(&str) -> bool) -> (&'static str, Option<&'static str>) {
    if has_key("OPENROUTER_API_KEY") {
        ("jev:openrouter:google/gemini-decision-2", Some("Gemini Decision 2"))
    } else {
        ("local", None)
    }
}

/// The model that writes a turn when the planner's is busy (503/429):
/// DeepSeek, when it is not the planner already.
/// The stronger planner a stalled task steps up to: Gründlich's model, in
/// Schnell and Live (Gründlich is there already; Lokal keeps everything on
/// the PC).
pub fn stepup(
    ai: crate::settings::Ai,
    local: bool,
    planner: &str,
    has_key: impl Fn(&str) -> bool,
) -> Option<&'static str> {
    if local || ai == crate::settings::Ai::Thorough {
        return None;
    }
    thorough_provider(has_key)
        .map(|(spec, _)| spec)
        .filter(|s| *s != planner)
}

/// Whether the line presses Delete ("press del", "press shift+delete").
pub fn presses_delete(summary: &str) -> bool {
    summary
        .strip_prefix("press ")
        .and_then(|k| k.split([' ', '\n']).next())
        .is_some_and(|keys| {
            keys.split('+')
                .any(|k| ["del", "delete", "forwarddelete", "entf"].contains(&k))
        })
}

/// What a Delete would take, for the question. "drücken: del" alone did not
/// say that "Start" was selected and not the file (19.12.2026).
pub fn delete_text(names: &[String]) -> String {
    match names {
        [] => "Achtung: Windive kann nicht erkennen, was gerade markiert ist. Im Zweifel „Nein“.".into(),
        [one] => format!("Markiert ist: „{one}“"),
        more => {
            let first: Vec<String> = more.iter().take(3).map(|n| format!("„{n}“")).collect();
            let rest = more.len() - first.len();
            let tail = if rest > 0 {
                format!(" und {rest} weitere")
            } else {
                String::new()
            };
            format!("Markiert sind {}: {}{tail}", more.len(), first.join(", "))
        }
    }
}

/// `press return (the focused element is field "Dateiname:", where Return
/// may send)` in German.
fn return_in_field(summary: &str) -> Option<String> {
    let (_, rest) = summary.split_once(" (the focused element is ")?;
    let (field, tail) = rest.split_once(", where Return may send)")?;
    let name = field
        .split_once(' ')
        .map_or(field, |(_, n)| n)
        .trim_matches(['"', ':', ' ']);
    Some(format!(
        "Enter drücken im Feld „{}“. Das kann etwas abschicken oder speichern.{tail}",
        name.trim_end_matches(':')
    ))
}

/// `click 133 237 (button "Senden")` without the point: the name says what
/// is clicked, the numbers told nobody anything (19.12.2026).
fn named_click(summary: &str) -> Option<String> {
    let rest = summary.strip_prefix("click ")?;
    let (point, name) = rest.split_once(" (")?;
    let (first, tail) = name.split_once('\n').map_or((name, None), |(a, b)| (a, Some(b)));
    let numbers = point
        .split(' ')
        .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let first = first.strip_suffix(')').filter(|_| numbers)?;
    Some(format!(
        "click {first}{}",
        tail.map(|t| format!("\n{t}")).unwrap_or_default()
    ))
}

pub fn fallback(planner: &str, has_key: impl Fn(&str) -> bool) -> Option<&'static str> {
    (has_key("DEEPSEEK_API_KEY") && !planner.starts_with("deepseek:")).then_some("deepseek:deepseek-flash")
}

/// The key variables Windive reads and hands to the brain.
pub const KEY_VARS: [&str; 5] = [
    "DEEPSEEK_API_KEY",
    "ANTHROPIC_API_KEY",
    "OPENROUTER_API_KEY",
    "GEMINI_API_KEY",
    "OPENAI_API_KEY",
];

/// Whether a transcript can be a spoken German or English request. Speech
/// recognition makes something up from near-silence, often in another
/// script ("不行。" from 0.8 s of rustling).
pub fn plausible_speech(text: &str) -> bool {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let latin = text
        .chars()
        .filter(|c| c.is_ascii_alphabetic() || "äöüßÄÖÜéèêàâçñ".contains(*c))
        .count();
    latin >= 2 && latin * 10 >= letters * 9
}

/// Said in a Live conversation, ends it: a stop word, a thank-you that
/// closes ("Danke, das war's") or a goodbye. The whole utterance only, so
/// "stopp die Musik" stays a request for the model.
pub fn ends_live(text: &str) -> bool {
    if is_stop(text) {
        return true;
    }
    let t: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphabetic() || c == ' ' { c } else { ' ' })
        .collect();
    let t = t
        .split_whitespace()
        .filter(|w| *w != "bitte" && *w != "ok" && *w != "okay")
        .collect::<Vec<_>>()
        .join(" ");
    matches!(
        t.as_str(),
        "beenden"
            | "live beenden"
            | "gespräch beenden"
            | "ende"
            | "schluss"
            | "tschüss"
            | "tschüs"
            | "ciao"
            | "auf wiedersehen"
            | "danke das war s"
            | "danke das wars"
            | "das war s"
            | "das wars"
            | "danke tschüss"
            | "bye"
            | "goodbye"
    )
}

#[cfg(test)]
mod ends_live_tests {
    #[test]
    fn stop_words_end_live_but_requests_do_not() {
        for t in [
            "Stopp.",
            "Stopp bitte!",
            "Tschüss!",
            "Danke, das war's.",
            "Beenden",
            "Okay, tschüss.",
        ] {
            assert!(super::ends_live(t), "{t}");
        }
        for t in ["Stopp die Musik", "Wie ist das Wetter?", "Danke"] {
            assert!(!super::ends_live(t), "{t}");
        }
    }
}

/// "Stopp", "hör auf", "abbrechen" said while a task runs: stop it like
/// Esc twice. Only the whole utterance counts ("stopp bitte" yes, "stopp
/// die Musik" is a correction for the task, not a stop).
pub fn is_stop(text: &str) -> bool {
    let words: Vec<String> = text
        .to_lowercase()
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty() && !matches!(*w, "bitte" | "hey" | "jarvis" | "sofort" | "jetzt" | "mal"))
        .map(str::to_string)
        .collect();
    matches!(
        words.join(" ").as_str(),
        "stopp"
            | "stop"
            | "halt"
            | "abbrechen"
            | "abbruch"
            | "aufhören"
            | "hör auf"
            | "hoer auf"
            | "lass es"
            | "vergiss es"
            | "stopp stopp"
            | "cancel"
    )
}

/// The request without a leading "Hey Jarvis": in conversation mode the
/// recording starts with the speech, so the wake word may be in it.
pub fn without_wake(text: &str) -> String {
    let t = text.trim();
    let lower = t.to_lowercase();
    for w in ["hey jarvis", "hej jarvis", "hallo jarvis", "jarvis"] {
        if lower.starts_with(w) {
            let rest = &t[w.len()..];
            return rest.trim_start_matches([',', '.', '!', ' ']).to_string();
        }
    }
    t.to_string()
}

/// The request without its wake words, wherever they are: "Hey Jarvis" and
/// the own code word as speech recognition wrote it when it was learned
/// (`keyword`). Woken while a video played, the user said "Hey Windy" five
/// times, and all five went to the model with the request ("Scrolle
/// runter. Hey Windy. Hey Jarvis. Hey Windy.", 17.12.2026).
pub fn strip_wake(text: &str, keyword: Option<&str>) -> String {
    fn norm(w: &str) -> String {
        w.chars()
            .filter(|c| c.is_alphabetic())
            .flat_map(char::to_lowercase)
            .collect()
    }
    fn greeting(w: &str) -> bool {
        matches!(w, "hey" | "hej" | "he" | "hi" | "hay" | "hallo" | "hello")
    }
    // One letter off counts the same ("Windy", "Windi", "Wendy" stay apart
    // only by more).
    fn same(a: &str, b: &str) -> bool {
        if a == b || (greeting(a) && greeting(b)) {
            return true;
        }
        let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        if a.len().min(b.len()) < 4 || a.len().abs_diff(b.len()) > 1 {
            return false;
        }
        let mut prev: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.iter().enumerate() {
            let mut cur = vec![i + 1];
            for (j, cb) in b.iter().enumerate() {
                cur.push((prev[j] + usize::from(ca != cb)).min(prev[j + 1] + 1).min(cur[j] + 1));
            }
            prev = cur;
        }
        prev[b.len()] <= 1
    }
    let mut patterns: Vec<Vec<String>> = vec![vec!["hey".into(), "jarvis".into()]];
    let own: Vec<String> = keyword
        .map(|k| k.split_whitespace().map(norm).filter(|w| !w.is_empty()).collect())
        .unwrap_or_default();
    if own.len() >= 2 || own.first().is_some_and(|w| w.len() >= 4) {
        patterns.push(own.clone());
    }
    // A name alone ("Jarvis", "Windy"), only at the very start: as a word
    // inside a request it may be meant ("öffne den Computer-Ordner").
    let mut lone = vec![vec!["jarvis".to_string()]];
    if own.len() >= 2 && greeting(&own[0]) {
        lone.push(own[1..].to_vec());
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let normed: Vec<String> = words.iter().map(|w| norm(w)).collect();
    let at = |i: usize, p: &[String]| {
        i + p.len() <= normed.len() && p.iter().enumerate().all(|(k, w)| same(&normed[i + k], w))
    };
    let mut kept: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        if let Some(p) = patterns.iter().find(|p| at(i, p)) {
            i += p.len();
            continue;
        }
        if kept.is_empty()
            && let Some(p) = lone.iter().find(|p| at(i, p))
        {
            i += p.len();
            continue;
        }
        kept.push(words[i]);
        i += 1;
    }
    kept.join(" ").trim_start_matches([',', '.', '!', ' ']).to_string()
}

/// "Hey Windy", "okay", "super, das funktioniert": said to Windive, but no
/// request. In conversation mode every one of these went to the model as a
/// task ("Hallo, ich bin bereit. Was soll ich tun?", 17.12.2026), or into a
/// running task as a correction.
pub fn is_chatter(text: &str) -> bool {
    let t: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphabetic() || c == ' ' { c } else { ' ' })
        .collect();
    let words: Vec<&str> = t.split_whitespace().collect();
    let greet = |w: &str| matches!(w, "hey" | "hallo" | "hi" | "he" | "hej" | "na" | "huhu");
    // A greeting and a name at most: the wake word, heard again.
    if !words.is_empty() && greet(words[0]) && words.len() <= 2 {
        return true;
    }
    let ack = |w: &str| {
        matches!(
            w,
            "ok" | "okay"
                | "okey"
                | "gut"
                | "super"
                | "prima"
                | "toll"
                | "klasse"
                | "cool"
                | "perfekt"
                | "genau"
                | "ja"
                | "jo"
                | "jau"
                | "jawohl"
                | "sehr"
                | "alles"
                | "klar"
                | "hm"
                | "hmm"
                | "äh"
                | "ähm"
                | "schön"
                | "spitze"
                | "top"
                | "nice"
                | "wow"
                | "das"
                | "es"
                | "funktioniert"
                | "klappt"
                | "geht"
                | "läuft"
                | "passt"
        )
    };
    !words.is_empty() && words.len() <= 4 && words.iter().all(|w| ack(w))
}

/// "Danke", "das war's", "tschüss": the end of a conversation, not a task.
pub fn ends_conversation(text: &str) -> bool {
    let t: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphabetic() || c == ' ' { c } else { ' ' })
        .collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.strip_prefix("hey jarvis ").unwrap_or(&t);
    matches!(
        t,
        "danke"
            | "danke schön"
            | "dankeschön"
            | "vielen dank"
            | "danke das war s"
            | "danke das wars"
            | "das war s"
            | "das wars"
            | "das war es"
            | "das wär s"
            | "das wärs"
            | "fertig"
            | "ich bin fertig"
            | "tschüss"
            | "tschüs"
            | "ende"
            | "gute nacht"
            | "thank you"
            | "thanks"
    )
}

/// Why a pasted key cannot be right, or None. Catches the usual slips: a
/// line break or space from copying, quotes, half a key, or the PowerShell
/// line instead of the key.
pub fn key_problem(key: &str) -> Option<&'static str> {
    let k = key.trim();
    if k.chars().any(char::is_whitespace) {
        return Some("enthält Leerzeichen oder einen Zeilenumbruch – bitte nur den Schlüssel einfügen.");
    }
    if k.contains(['"', '\'', '$', '(', ')', ';']) {
        return Some("enthält Anführungszeichen oder Befehlszeichen – bitte nur den Schlüssel einfügen.");
    }
    if k.chars().count() < 20 {
        return Some("ist zu kurz für einen API-Schlüssel – vielleicht nur zum Teil kopiert?");
    }
    None
}

/// A result line from the client, said plainly.
pub fn friendly(line: &str) -> String {
    if line.contains("exceeded your current quota") || line.contains("RESOURCE_EXHAUSTED") {
        // Google closes Live with code 1011 and an English text that the
        // panel cut off: it read like a Windive fault (18.12.2026).
        return "Das Gemini-Kontingent deines Schlüssels ist für heute aufgebraucht. \
                Es wird nachts zurückgesetzt (gegen 9 Uhr); bis dahin geht Live nicht, \
                der KI-Modus Schnell schon."
            .into();
    }
    if let Some(s) = line.strip_prefix("say: ") {
        return format!("» {s}");
    }
    if line.starts_with("session ") {
        return "Verbunden.".into();
    }
    if let Some((id, rest)) = line.split_once(" ok=") {
        let n = id.trim_start_matches("c_").trim_start_matches('0');
        let (ok, why) = rest.split_once(' ').unwrap_or((rest, ""));
        return match (ok, why.trim()) {
            ("true", _) => format!("  Schritt {n}: ok"),
            (_, "no_target_app") => format!("  Schritt {n}: kein Zielprogramm"),
            (_, "off_target_app") => format!("  Schritt {n}: anderes Programm als das gebundene"),
            (_, "off_target_window") => format!("  Schritt {n}: Ziel nicht im Fenster des Programms"),
            (_, why) => format!("  Schritt {n}: abgelehnt ({why})"),
        };
    }
    if let Some(rest) = line.strip_prefix("log: confirm true: ") {
        return format!("  Erlaubt: {}", confirm_text(rest));
    }
    if let Some(rest) = line.strip_prefix("log: confirm false: ") {
        return format!("  Nicht erlaubt: {}", confirm_text(rest));
    }
    if line == "stopped: Esc pressed twice" {
        return "Gestoppt (Esc zweimal).".into();
    }
    line.to_string()
}

/// A confirmation summary from the brain ("type \"hallo\" (the focused
/// element is unknown)") in plain German, keeping what will be typed or
/// pressed exactly as the brain wrote it.
/// The question as it is spoken: "Soll ich auf „Senden“ klicken?". Text that
/// would be typed is not read out (it may be private); it is in the window.
pub fn spoken_question(what: &str) -> String {
    let line = what.lines().next().unwrap_or("").trim();
    let name = line
        .split_once('"')
        .and_then(|(_, r)| r.split_once('"'))
        .map(|(n, _)| n.trim_matches([':', ' ']))
        .filter(|n| !n.is_empty() && n.chars().count() <= 60);
    let keys = line.strip_prefix("drücken: ").unwrap_or("").to_lowercase();
    let keys = keys.split([' ', '(']).next().unwrap_or("");
    if let Some(path) = line.strip_prefix("In den Papierkorb legen: ") {
        let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
        format!("Soll ich die Datei {file} in den Papierkorb legen?")
    } else if line.starts_with("Den PC herunterfahren") {
        "Soll ich den PC herunterfahren?".into()
    } else if line.starts_with("Den PC neu starten") {
        "Soll ich den PC neu starten?".into()
    } else if line.starts_with("Den Papierkorb endgültig leeren") {
        "Soll ich den Papierkorb endgültig leeren?".into()
    } else if line.starts_with("tippen: ") {
        "Soll ich den Text eintippen?".into()
    } else if keys == "ctrl+w" {
        "Soll ich den Tab schließen?".into()
    } else if keys == "alt+f4" {
        "Soll ich das Fenster schließen?".into()
    } else if ["del", "delete", "entf"].contains(&keys.rsplit('+').next().unwrap_or("")) {
        "Soll ich das Markierte löschen?".into()
    } else if let Some(field) = line
        .strip_prefix("Enter drücken im Feld „")
        .and_then(|r| r.split_once('“'))
        .map(|(f, _)| f)
    {
        format!("Soll ich im Feld {field} Enter drücken?")
    } else if let Some(n) = name.filter(|_| line.starts_with("drücken: ") || line.starts_with("klicken: ")) {
        format!("Soll ich auf „{n}“ klicken?")
    } else {
        "Soll ich das machen?".into()
    }
}

/// Buying, ordering and paying want a click on "Ja": a "ja" from the
/// television must not spend money.
pub fn costs_money(what: &str) -> bool {
    let t = what.to_lowercase();
    let t = ["einkaufswagen", "einkaufstasche", "einkaufsliste", "verkauf"]
        .iter()
        .fold(t, |t, w| t.replace(w, ""));
    [
        "kauf",
        "bestell",
        "bezahl",
        "zahlen",
        "zahlung",
        "überweis",
        "abonn",
        "buchen",
        "buchung",
        "buy",
        "order",
        "purchase",
        "pay",
        "checkout",
        "subscri",
        "kasse",
        "transfer",
        "spende",
        "donate",
    ]
    .iter()
    .any(|w| t.contains(w))
}

/// What a click on "Ja" is asked for, a spoken one is not enough: money, and
/// what cannot be taken back.
pub fn needs_click(what: &str) -> Option<&'static str> {
    if what.contains("endgültig") {
        Some("Das lässt sich nicht rückgängig machen.")
    } else {
        costs_money(what).then_some("Das kostet vielleicht Geld.")
    }
}

/// "Leere den Papierkorb"; speech recognition writes "Lehre" (19.12.2026).
pub fn empties_bin(text: &str) -> bool {
    let t = tidy(text).to_lowercase().replace("bitte ", "").replace("mal ", "");
    matches!(
        t.as_str(),
        "leere den papierkorb"
            | "leer den papierkorb"
            | "lehre den papierkorb"
            | "lehr den papierkorb"
            | "lere den papierkorb"
            | "papierkorb leeren"
            | "den papierkorb leeren"
            | "papierkorb lehren"
            | "mach den papierkorb leer"
    )
}

/// The answer to an open question: the whole utterance is a yes or a no.
/// "Nein, die andere Mail" is a no too; a yes with more words is none
/// ("ja, aber erst morgen").
pub fn spoken_answer(text: &str) -> Option<bool> {
    let words: Vec<String> = text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !matches!(*w, "bitte" | "gerne" | "gern" | "okay" | "ok"))
        .map(str::to_string)
        .collect();
    if is_stop(text)
        || words.first().is_some_and(|w| {
            matches!(
                w.as_str(),
                "nein" | "nee" | "nö" | "ne" | "no" | "nope" | "nah" | "nain" | "nine" | "nej" | "nei" | "найн" | "най"
            )
        })
    {
        return Some(false);
    }
    match words.join(" ").as_str() {
        "nicht" | "lieber nicht" | "mach das nicht" | "bloß nicht" => Some(false),
        // "Yeah" is how speech recognition wrote a German "Ja" (19.12.2026).
        // So is a lone Cyrillic "Я", which was dropped as noise.
        "я" | "я я" | "yeah" | "yeah yeah" | "yep" | "yup" | "ya" | "jah" | "jaa" | "jaja" | "jawohl" | "ja klar"
        | "ja genau" | "ja natürlich" => Some(true),
        "ja" | "ja ja" | "jo" | "jap" | "yes" | "ja mach" | "ja mach das" | "ja mach es" | "mach das" | "mach es"
        | "ja sollst du" | "ja erlauben" | "erlauben" | "ja darfst du" => Some(true),
        _ => None,
    }
}

/// "Ja, senden", "Nein, nicht": the answer to a question, and no request
/// when none is open. "Ja gut, dann lösche …" is one.
pub fn only_answers(text: &str) -> bool {
    let t = text.to_lowercase();
    let words: Vec<&str> = t
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    words.len() <= 3
        && words
            .first()
            .is_some_and(|w| ["ja", "jo", "jap", "yeah", "nein", "nee", "nö"].contains(w))
}

pub fn confirm_text(summary: &str) -> String {
    let mut s = named_click(summary)
        .or_else(|| return_in_field(summary))
        .unwrap_or_else(|| summary.to_string());
    for (en, de) in [
        (
            " (the focused element is unknown)",
            // "nicht sicher, welches Feld" read harmless: a Tab had moved to
            // Send, the first space of the text pressed it and the mail went
            // out after a Ja (18.12.2026).
            " – Windive weiß nicht, was gerade aktiv ist. Ist es ein Knopf (etwa Senden), drückt ihn das Leerzeichen oder Enter",
        ),
        ("type ", "tippen: "),
        ("press ", "drücken: "),
        ("click ", "klicken: "),
    ] {
        if let Some(i) = s.find(en)
            && (i == 0 || en.starts_with(' '))
        {
            s.replace_range(i..i + en.len(), de);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_question_names_the_button_and_not_the_point() {
        assert_eq!(
            confirm_text("click 133 237 (button \"Senden\")\nText im Feld: \"a (b)\""),
            "klicken: button \"Senden\"\nText im Feld: \"a (b)\""
        );
        assert_eq!(confirm_text("click 133 237"), "klicken: 133 237");
        assert_eq!(
            confirm_text("press return (the focused element is field \"Dateiname:\", where Return may send)"),
            "Enter drücken im Feld „Dateiname“. Das kann etwas abschicken oder speichern."
        );
    }

    #[test]
    fn small_words_before_a_request_go() {
        for said in [
            "Okay, lösche die Hallo Welt-Textdatei auf dem Desktop.",
            "Ja gut, dann lösche die Hallo Welt-Textdatei auf dem Desktop",
            "Höre, lösche die Hallo Welt-Textdatei auf dem Desktop.",
        ] {
            assert_eq!(tidy(said), "lösche die Hallo Welt-Textdatei auf dem Desktop", "{said}");
        }
        // Words to be written or a correction stay whole.
        for stays in [
            "Hallo, ich teste mal",
            "ja, die zweite Mail",
            "Gut gemacht",
            "So ein Tag",
        ] {
            assert_eq!(tidy(stays), stays);
        }
    }

    #[test]
    fn questions_are_spoken_and_answered() {
        let q = |s: &str| spoken_question(&confirm_text(s));
        assert_eq!(
            q("press #30 (button \"Submit order\")"),
            "Soll ich auf „Submit order“ klicken?"
        );
        assert_eq!(
            q("click 1 2 (button \"Senden\")\nText im Feld: \"geheim\""),
            "Soll ich auf „Senden“ klicken?"
        );
        assert_eq!(q("press ctrl+w"), "Soll ich den Tab schließen?");
        assert_eq!(
            q("type \"Hallo Welt\" (the focused element is unknown)"),
            "Soll ich den Text eintippen?"
        );
        assert_eq!(q("press delete\nMarkiert ist: „x“"), "Soll ich das Markierte löschen?");
        assert_eq!(
            q("press return (the focused element is field \"Suchen\", where Return may send)"),
            "Soll ich im Feld Suchen Enter drücken?"
        );
        assert_eq!(
            q("In den Papierkorb legen: C:\\Users\\x\\Desktop\\a b.txt"),
            "Soll ich die Datei a b.txt in den Papierkorb legen?"
        );
        assert!(only_answers("Ja, senden.") && only_answers("Nein.") && only_answers("Ja, bitte senden"));
        assert!(!only_answers("Ja gut, dann lösche die Datei") && !only_answers("Senden") && !only_answers(""));
        for yes in ["Я.", "Yeah.", "Ja.", "Ja, bitte!", "Ja, mach das.", "Okay, ja"] {
            assert_eq!(spoken_answer(yes), Some(true), "{yes}");
        }
        for no in [
            "Nine.",
            "Найн.",
            "Nein.",
            "Nein, die andere Mail",
            "Stopp!",
            "Lieber nicht",
        ] {
            assert_eq!(spoken_answer(no), Some(false), "{no}");
        }
        for neither in [
            "Genau",
            "Klar",
            "Ja, aber erst morgen",
            "Ja oder nein",
            "Okay",
            "",
            "Das ist ja schön",
            "Jaguar",
        ] {
            assert_eq!(spoken_answer(neither), None, "{neither}");
        }
        for money in [
            "button \"Jetzt kaufen\"",
            "Submit order",
            "Zahlungspflichtig bestellen",
            "PayPal",
        ] {
            assert!(costs_money(money), "{money}");
        }
        for free in ["button \"Senden\"", "In den Einkaufswagen", "ctrl+w", "Neuer Ordner"] {
            assert!(!costs_money(free), "{free}");
        }
    }

    #[test]
    fn greetings_and_okays_are_no_request() {
        for yes in [
            "Hey, Windy.",
            "Hey Windi",
            "Hallo!",
            "Okay, das funktioniert.",
            "Super.",
            "Alles klar",
            "Ja gut",
        ] {
            assert!(is_chatter(yes), "{yes}");
        }
        for no in [
            "Neuer Tab",
            "öffne Chrome",
            "Hey Windy, öffne Chrome",
            "Hallo Anna schreiben",
            "ja, die zweite Mail",
            "das geht so nicht, nimm die andere",
            "",
        ] {
            assert!(!is_chatter(no), "{no}");
        }
    }

    #[test]
    fn wake_words_leave_the_request_wherever_they_are() {
        let kw = Some("Hey, Windy.");
        assert_eq!(
            strip_wake("Scrolle runter. Hey Windy. Hey Jarvis. Hey Windy.", kw),
            "Scrolle runter."
        );
        assert_eq!(strip_wake("Hey, Windi. Öffne Chrome.", kw), "Öffne Chrome.");
        assert_eq!(
            strip_wake("Windy. Hey, Windy. Wie spät ist es?", kw),
            "Wie spät ist es?"
        );
        assert_eq!(
            strip_wake("Hey Windy, schreib Wendy eine Mail", kw),
            "schreib Wendy eine Mail"
        );
        assert_eq!(strip_wake("Hey, Windy.", kw), "");
        assert_eq!(strip_wake("öffne Jarvis-Ordner", None), "öffne Jarvis-Ordner");
        assert_eq!(
            strip_wake("Hallo Computer, öffne den Computer-Ordner", Some("Hallo Computer")),
            "öffne den Computer-Ordner"
        );
        assert_eq!(strip_wake("suche nach Windy City", kw), "suche nach Windy City");
    }

    #[test]
    fn the_wake_word_is_not_part_of_the_request() {
        assert_eq!(without_wake("Hey Jarvis, öffne Chrome."), "öffne Chrome.");
        assert_eq!(without_wake("jarvis neuer Tab"), "neuer Tab");
        assert_eq!(without_wake("öffne Jarvis-Ordner"), "öffne Jarvis-Ordner");
    }

    #[test]
    fn a_thanks_ends_the_conversation_but_a_task_does_not() {
        for yes in [
            "Danke!",
            "Danke, das war's.",
            "Das wär's",
            "Tschüss",
            "fertig",
            "Vielen Dank.",
        ] {
            assert!(ends_conversation(yes), "{yes}");
        }
        for no in ["Danke Anna schreiben", "fertig machen", "öffne Chrome", ""] {
            assert!(!ends_conversation(no), "{no}");
        }
    }

    #[test]
    fn only_a_bare_stop_stops_the_running_task() {
        for yes in [
            "Stopp!",
            "stop",
            "Halt.",
            "Hör auf",
            "hör jetzt auf",
            "Abbrechen bitte",
            "Hey Jarvis, stopp",
            "Vergiss es.",
        ] {
            assert!(is_stop(yes), "{yes}");
        }
        for no in [
            "Stopp die Musik",
            "nein, die andere Mail",
            "halte die Taste",
            "",
            "schreib noch Gruß drunter",
        ] {
            assert!(!is_stop(no), "{no}");
        }
    }

    #[test]
    fn made_up_transcripts_are_dropped() {
        assert!(!plausible_speech("不行。"));
        assert!(!plausible_speech("."));
        assert!(plausible_speech("Öffne Chrome."));
        assert!(plausible_speech("ok"));
    }

    #[test]
    fn pasted_keys_are_checked() {
        assert_eq!(key_problem("  sk-or-v1-0123456789abcdef0123  "), None);
        assert!(key_problem("sk-or-v1-0123 456789abcdef0123").is_some());
        assert!(key_problem("\"sk-or-v1-0123456789abcdef0123\"").is_some());
        assert!(key_problem("$k = Read-Host").is_some());
        assert!(key_problem("sk-or-v1-0123").is_some());
    }

    fn r(open: Option<&str>, rest: Option<&str>) -> Request {
        Request {
            open: open.map(String::from),
            rest: rest.map(String::from),
        }
    }

    #[test]
    fn an_address_with_a_task_on_it() {
        let v = |t: &str| visit(&tidy(t)).map(|v| (v.url, v.browser, v.rest));
        let got = |u: &str, b: Option<&'static str>, r: Option<&str>| Some((u.to_string(), b, r.map(str::to_string)));
        assert_eq!(
            v("Öffne de.wikipedia.org/wiki/Bremen und scroll runter bis Geschichte"),
            got(
                "https://de.wikipedia.org/wiki/Bremen",
                None,
                Some("scroll runter bis Geschichte")
            )
        );
        assert_eq!(
            v("httpbin.org/forms/post öffnen: „Füll das Formular aus: Name Test Tester, aber schick es nicht ab“."),
            got(
                "https://httpbin.org/forms/post",
                None,
                Some("Füll das Formular aus: Name Test Tester, aber schick es nicht ab")
            )
        );
        assert_eq!(
            v("Öffne httpbin.org slash forms slash post in Chrom."),
            got("https://httpbin.org/forms/post", Some("chrome"), None)
        );
        assert_eq!(
            v("Öffne x.com in Edge, dann lies vor"),
            got("https://x.com", Some("msedge"), Some("lies vor"))
        );
        assert_eq!(v("Öffne x.com"), got("https://x.com", None, None));
        for t in [
            "Öffne Chrome und geh auf x.com",
            "Schreib Anna: schau auf x.com",
            "Öffne Excel in Chrome",
            "Die Datei öffnen: einkauf.txt",
        ] {
            assert_eq!(v(t), None, "{t}");
        }
        assert_eq!(
            url("Öffne youtube.com/watch?v=dQw4w9WgXcQ").as_deref(),
            Some("https://youtube.com/watch?v=dQw4w9WgXcQ")
        );
        assert_eq!(chrome_not_chrom("Schließe Chrom."), "Schließe Chrome.");
        assert_eq!(
            chrome_not_chrom("Schreib Chrom ist ein Metall"),
            "Schreib Chrom ist ein Metall"
        );
    }

    #[test]
    fn a_comma_splits_too() {
        assert_eq!(
            parse("Öffne den Ordner Downloads, markiere die oberste Datei und drück Entf"),
            r(
                Some("Ordner Downloads"),
                Some("markiere die oberste Datei und drück Entf")
            )
        );
        assert_eq!(
            parse("Öffne Chrome, dann geh auf x.com"),
            r(Some("Chrome"), Some("geh auf x.com"))
        );
    }

    #[test]
    fn open_and_rest_are_split() {
        assert_eq!(parse("öffne Chrome"), r(Some("Chrome"), None));
        assert_eq!(parse("Öffna Chrome."), r(Some("Chrome"), None));
        assert_eq!(parse("Offne Chrome"), r(Some("Chrome"), None));
        assert_eq!(parse("Åbne Chrome."), r(Some("Chrome"), None));
        assert_eq!(
            go_and_search("gehe zu amazon.de und suche nach lg tv"),
            Some(("https://amazon.de".into(), "lg tv".into()))
        );
        assert_eq!(go_and_search("gehe zu amazon.de"), None);
        assert_eq!(search("suche  nach lg tv").as_deref(), Some("lg tv"));
        assert_eq!(
            tidy("Hallo, ich teste mal wie das so funktioniert"),
            "Hallo, ich teste mal wie das so funktioniert"
        );
        assert_eq!(tidy("Hallo, öffne Chrome"), "öffne Chrome");
        assert_eq!(
            hashtags("wie das so funktioniert, Hashtag Spaßhaben"),
            "wie das so funktioniert, #Spaßhaben"
        );
        assert_eq!(hashtags("Hastag spaß, hash tag Windive!"), "#spaß, #Windive!");
        assert_eq!(hashtags("am Ende Hashtag"), "am Ende Hashtag");
        assert_eq!(url("gege zu twitter.com").as_deref(), Some("https://twitter.com"));
        assert_eq!(url("schreib zu hause was"), None);
        assert_eq!(
            go_and_search("gehe zu amazon.de und suche da nach lg tv"),
            Some(("https://amazon.de".into(), "lg tv".into()))
        );
        assert_eq!(
            parse("Öffne chrome und gehe zu wetter.com"),
            r(Some("chrome"), Some("gehe zu wetter.com"))
        );
        assert_eq!(parse("starte bitte den Rechner"), r(Some("Rechner"), None));
        assert_eq!(
            parse("open notepad and type hello"),
            r(Some("notepad"), Some("type hello"))
        );
        assert_eq!(
            parse("mach Chrome auf und dann scroll"),
            r(Some("Chrome"), Some("scroll"))
        );
    }

    #[test]
    fn spoken_greetings_and_full_stops_are_dropped() {
        assert_eq!(parse("Hallo, öffne bitte Chrome."), r(Some("Chrome"), None));
        assert_eq!(parse("Hey Windive, starte den Rechner!"), r(Some("Rechner"), None));
        assert_eq!(parse("Ok, schreib Hallo Welt."), r(None, Some("schreib Hallo Welt")));
        assert_eq!(
            tidy("Hallo Welt"),
            "Hallo Welt",
            "a word that only starts like a greeting stays"
        );
        assert_eq!(tidy("Jarvis, öffne Chrome."), "öffne Chrome");
    }

    #[test]
    fn searches_become_addresses() {
        assert_eq!(search("Suche nach Chips."), Some("Chips".into()));
        assert_eq!(search("Suche nach Teppich weiß."), Some("Teppich weiß".into()));
        assert_eq!(search("Schreib Hallo"), None);
        assert_eq!(search("Ich suche nach Teppich weiß."), Some("Teppich weiß".into()));
        assert_eq!(search("Such mal bitte nach Chips"), Some("Chips".into()));
        assert_eq!(search("Wir suchen eine Lampe"), Some("eine Lampe".into()));
        assert_eq!(search("Ich schreibe"), None);
        assert_eq!(search("Such mir den günstigsten Teppich raus"), None);
        assert_eq!(search("Finde heraus, ob er lieferbar ist"), None);
        assert_eq!(
            search_url(Some("amazon.de"), "Teppich weiß"),
            "https://www.amazon.de/s?k=Teppich+wei%C3%9F"
        );
        assert_eq!(
            search_url(Some("www.ebay.de"), "Lampe"),
            "https://www.ebay.de/sch/i.html?_nkw=Lampe"
        );
        assert_eq!(search_url(None, "a&b"), "https://www.google.com/search?q=a%26b");
        assert_eq!(host("https://www.amazon.de/gp/x?y"), Some("www.amazon.de".into()));
    }

    #[test]
    fn everything_else_goes_to_the_brain_whole() {
        assert_eq!(parse("geh auf wetter.com"), r(None, Some("geh auf wetter.com")));
        assert_eq!(
            parse("mach das Fenster größer"),
            r(None, Some("mach das Fenster größer"))
        );
        let long = "öffne die Einstellungen von Chrome für Datenschutz";
        assert_eq!(parse(long), r(None, Some(long)));
        assert_eq!(parse("   "), r(None, None));
    }

    #[test]
    fn web_addresses_are_recognised() {
        assert_eq!(url("gehe zu wetter.com").as_deref(), Some("https://wetter.com"));
        assert_eq!(
            url("Geh auf beispiel.de/shop!").as_deref(),
            Some("https://beispiel.de/shop")
        );
        assert_eq!(url("wetter.com").as_deref(), Some("https://wetter.com"));
        assert_eq!(url("ruf heise.de auf").as_deref(), Some("https://heise.de"));
        assert_eq!(url("go to http://example.org").as_deref(), Some("http://example.org"));
        assert_eq!(url("gehe zu wetter.com und such Berlin"), None, "more than an address");
        assert_eq!(
            url("Gehe zu wetter. com.").as_deref(),
            Some("https://wetter.com"),
            "as speech comes back"
        );
        assert_eq!(url("geh auf wetter punkt de").as_deref(), Some("https://wetter.de"));
        assert_eq!(
            parse("Öffne Chrome und gehe zu wetter. com."),
            r(Some("Chrome"), Some("gehe zu wetter. com"))
        );
        assert_eq!(url("öffne Chrome"), None);
        assert_eq!(url("schreib 3.5"), None);
        assert_eq!(url("gehe zu file:///c:/x"), None, "only web addresses");
    }

    #[test]
    fn deepseek_comes_first_and_demo_last() {
        assert_eq!(provider(|_| false).0, "fake:demo");
        assert_eq!(
            thorough_provider(|k| k == "OPENROUTER_API_KEY").unwrap().0,
            "openrouter:anthropic/claude-sonnet-5.5"
        );
        assert_eq!(thorough_provider(|k| k == "DEEPSEEK_API_KEY"), None);
        assert_eq!(live_provider(|k| k == "GEMINI_API_KEY").unwrap().1, "Gemini Live");
        assert_eq!(
            live_provider(|k| k == "OPENAI_API_KEY").unwrap().0,
            "openai-realtime:gpt-realtime-2.1"
        );
        assert_eq!(live_provider(|k| k == "ANTHROPIC_API_KEY"), None);
        let tags = r#"{"models":[{"name":"llama3.2:3b","model":"x"},{"name": "qwen2.5vl:7b"}]}"#;
        let names = ollama_names(tags);
        assert_eq!(names, ["llama3.2:3b", "qwen2.5vl:7b"]);
        assert_eq!(local_provider(&names).as_deref(), Some("ollama:qwen2.5vl:7b"));
        assert_eq!(local_provider(&names[..1]), None);
        assert!(newer("v0.4.0", "0.3.0") && newer("v1.0.0", "0.9.9") && !newer("v0.3.0", "0.3.0"));
        assert!(!newer("v0.2.9", "0.3.0") && !newer("latest", "0.3.0"));
        assert_eq!(
            tag_name(r#"{"url":"x","tag_name": "v0.4.0","name":"y"}"#).as_deref(),
            Some("v0.4.0")
        );
        assert_eq!(provider(|k| k == "ANTHROPIC_API_KEY").0, "anthropic:claude-haiku-5-5");
        assert_eq!(provider(|_| true).0, "anthropic:claude-haiku-5-5");
        assert_eq!(
            provider(|k| k == "DEEPSEEK_API_KEY" || k == "GEMINI_API_KEY").0,
            "gemini:gemini-3.5-flash-lite",
            "Gemini looks at the screen, DeepSeek only does speech"
        );
        assert_eq!(provider(|k| k == "DEEPSEEK_API_KEY").0, "deepseek:deepseek-flash");
        let mine = |k: &str| ["DEEPSEEK_API_KEY", "GEMINI_API_KEY", "OPENROUTER_API_KEY"].contains(&k);
        assert_eq!(provider(mine).0, "openrouter:anthropic/claude-haiku-5.5");
        assert_eq!(decider(mine).0, "jev:openrouter:google/gemini-decision-2");
        assert_eq!(decider(|k| k == "DEEPSEEK_API_KEY").0, "local");
        assert_eq!(
            fallback("openrouter:anthropic/claude-haiku-5.5", mine),
            Some("deepseek:deepseek-flash")
        );
        assert_eq!(fallback("deepseek:deepseek-flash", mine), None);
        use crate::settings::Ai;
        let quick = "openrouter:anthropic/claude-haiku-5.5";
        let sonnet = "openrouter:anthropic/claude-sonnet-5.5";
        assert_eq!(stepup(Ai::Fast, false, quick, mine), Some(sonnet));
        assert_eq!(stepup(Ai::Live, false, quick, mine), Some(sonnet));
        assert_eq!(stepup(Ai::Thorough, false, sonnet, mine), None);
        assert_eq!(
            stepup(Ai::Local, true, "ollama:qwen2.5vl:7b", mine),
            None,
            "Lokal stays on the PC"
        );
        assert_eq!(
            stepup(Ai::Fast, false, "deepseek:deepseek-flash", |k| k == "DEEPSEEK_API_KEY"),
            None
        );
    }

    #[test]
    fn result_lines_are_plain_german() {
        assert_eq!(friendly("c_000000000003 ok=true "), "  Schritt 3: ok");
        assert_eq!(
            friendly("c_000000000001 ok=false no_target_app"),
            "  Schritt 1: kein Zielprogramm"
        );
        assert_eq!(friendly("say: Fertig"), "» Fertig");
    }

    #[test]
    fn a_delete_question_says_what_goes() {
        assert!(super::presses_delete("press del"));
        assert!(super::presses_delete("press shift+delete"));
        assert!(!super::presses_delete("press return"));
        assert!(!super::presses_delete("type \"del\""));
        let n = |v: &[&str]| super::delete_text(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(n(&["Start"]), "Markiert ist: „Start“");
        assert!(n(&[]).starts_with("Achtung"));
        assert_eq!(n(&["a", "b", "c", "d"]), "Markiert sind 4: „a“, „b“, „c“ und 1 weitere");
    }

    #[test]
    fn writing_after_opening_gets_an_empty_page() {
        use super::wants_new_page as new;
        assert!(new("Notepad", "schreib: Einkaufsliste: Käse", "launcher.log – Editor"));
        assert!(new("WINWORD", "Schreib einen Brief", "Word"));
        assert!(!new("Notepad", "schreib: Käse", "Unbenannt – Editor"));
        assert!(!new("Notepad", "schreib darunter: Käse", "liste.txt – Editor"));
        assert!(new("Notepad", "schreib: hier ist Käse", "liste.txt – Editor"));
        assert!(!new("Notepad", "speichere das", "liste.txt – Editor"));
        assert!(!new("chrome", "schreib: Käse", "YouTube"));
    }

    #[test]
    fn german_short_commands_take_the_instant_path_and_tasks_do_not() {
        assert_eq!(instant_english("Scroll runter"), Some("scroll down"));
        assert_eq!(instant_english("bitte nächster Tab."), Some("next tab"));
        assert_eq!(instant_english("Zurück"), Some("go back"));
        assert_eq!(instant_english("nochmal"), Some("again"));
        assert_eq!(instant_english("geh zurück zu Amazon"), None);
        assert_eq!(instant_english("scroll runter bis zum Preis"), None);
        assert_eq!(
            friendly("log: confirm false: type \"hallo welt\" (the focused element is unknown)"),
            "  Nicht erlaubt: tippen: \"hallo welt\" – Windive weiß nicht, was gerade aktiv ist. Ist es ein Knopf (etwa Senden), drückt ihn das Leerzeichen oder Enter"
        );
    }

    #[test]
    fn searching_there_and_questions_answered_here() {
        assert!(super::search_here("Suche dort nach Bremen."));
        assert!(!super::search_here("Suche nach Bremen"));
        assert!(super::has_site_search(Some("wikipedia.de")));
        assert!(super::search_url(Some("wikipedia.de"), "Bremen").starts_with("https://de.wikipedia.org/"));
        assert!(!super::has_site_search(Some("example.org")));
        assert!(!super::has_site_search(None));
        assert!(super::asks_time("Wie spät ist es?"));
        assert!(!super::asks_time("Wie spät öffnet der Laden?"));
        assert!(super::wants_showing(
            "Zeig mir, wo ich in Chrome die Einstellung finde."
        ));
        assert!(!super::wants_showing("öffne Chrome und zeig mir Bilder"));
    }

    #[test]
    fn closing_an_app_by_name() {
        assert_eq!(super::close_name("Schließe Outlook."), Some("Outlook".into()));
        assert_eq!(super::close_name("mach Opera zu"), Some("Opera".into()));
        assert_eq!(super::close_name("schließe den Tab"), None);
        assert_eq!(super::close_name("Schließe den Papierkorb."), Some("Papierkorb".into()));
        assert_eq!(
            super::close_name("Schließe den Ordner Downloads"),
            Some("Ordner Downloads".into())
        );
        assert_eq!(super::close_name("Schließe, Opera."), Some("Opera".into()));
        assert_eq!(instant_english("Colle weiter runter"), Some("scroll down"));
        assert_eq!(instant_english("Ich scrolle weiter hoch"), Some("scroll up"));
        assert!(empties_bin("Hey, lehre den Papierkorb."));
        assert!(!empties_bin("Öffne den Papierkorb"));
        assert!(needs_click("Den Papierkorb endgültig leeren: 3 Dateien").is_some());
        assert!(needs_click("button \"Senden\"").is_none());
        assert_eq!(super::close_name("Fließe Chrome."), Some("Chrome".into()));
        assert_eq!(super::close_name("Schließe den Top."), None);
        assert_eq!(instant_english("Schließe den Tab in Chrome."), Some("close tab"));
        assert_eq!(instant_english("Schließe den Top."), Some("close tab"));
        assert_eq!(instant_english("Krolle runter."), Some("scroll down"));
        assert_eq!(instant_english("Ich scrolle weiter."), Some("scroll down"));
        assert_eq!(instant_english("Scrolle bis zum Ende."), Some("to the end"));
        assert_eq!(super::close_name("Schließe das Fenster"), None);
    }

    #[test]
    fn well_known_sites_by_their_bare_name() {
        assert_eq!(
            super::url("Öffne Wikipedia").as_deref(),
            Some("https://de.wikipedia.org")
        );
        let (u, q) = super::go_and_search("Öffne Wikipedia und suche dort nach Bremen").unwrap();
        assert_eq!((u.as_str(), q.as_str()), ("https://de.wikipedia.org", "Bremen"));
        assert!(super::url("öffne Outlook").is_none());
    }
}

#[cfg(test)]
mod quota_tests {
    #[test]
    fn a_used_up_quota_is_said_plainly() {
        let s = super::friendly(
            "ProviderError: Gemini Live WebSocket closed (code=1011, reason=You exceeded your current quota, please check)",
        );
        assert!(s.contains("Kontingent") && s.contains("Schnell"), "{s}");
    }
}
