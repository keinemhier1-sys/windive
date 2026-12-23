//! "Schreib eine Mail an Anna vom Konto Firma", "lösch die Mail von Post",
//! "öffne den Ordner Rechnungen": what the user wants from Outlook, and
//! from WhatsApp. Only words here; outlook.rs and whatsapp.rs do it.

use crate::dictate::norm;

/// Which mail is meant.
#[derive(Debug, Clone, PartialEq)]
pub enum Which {
    /// The open or the selected one.
    This,
    /// The newest, from this sender or about this, if named.
    Newest(Option<String>),
}

/// What a mail should say.
#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    /// "dass ich später komme": the model writes it out.
    About(String),
    /// "Text Hallo, neuer Absatz, bis später": as said.
    Text(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Mail {
    New {
        to: Option<String>,
        account: Option<String>,
        subject: Option<String>,
        body: Option<Body>,
    },
    Reply {
        which: Which,
        all: bool,
        body: Option<Body>,
    },
    Forward {
        which: Which,
        to: Option<String>,
    },
    Folder {
        name: String,
        account: Option<String>,
    },
    Open(Which),
    /// +1 the next (older) one, -1 the one before.
    Step(i32),
    Read(Which),
    /// How many are unread and from whom.
    Unread(Option<String>),
    Delete(Which),
    DeleteAll(String),
    Move {
        which: Which,
        folder: String,
        account: Option<String>,
    },
    MarkRead(Which, bool),
    Flag(Which),
    Search(String),
    /// Take back the last delete or move.
    Back,
    Send,
    Attach(String),
    Fetch,
    Account(String),
    To(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Chat {
    Write {
        to: String,
        text: String,
    },
    /// Send what already stands in the field, of this chat or the open one.
    Send(Option<String>),
    /// Empty the field.
    Clear(Option<String>),
    /// Open the chat; `dictate`: and write there.
    Open {
        to: String,
        dictate: bool,
    },
    Read(String),
    Unread,
}

struct Said<'a> {
    text: &'a str,
    words: Vec<&'a str>,
    n: Vec<String>,
}

impl<'a> Said<'a> {
    fn new(text: &'a str) -> Self {
        let words: Vec<&str> = text.split_whitespace().filter(|w| !norm(w).is_empty()).collect();
        // One key per spoken word, so that positions match: "E-Mail" → "email".
        let n = words
            .iter()
            .map(|w| {
                let k = norm(w).replace(' ', "");
                match k.as_str() {
                    "email" | "emails" | "mails" | "mail" | "mal" if k != "mal" => {
                        if k.ends_with('s') {
                            "mails".into()
                        } else {
                            "mail".into()
                        }
                    }
                    _ => k,
                }
            })
            .collect();
        Said { text, words, n }
    }

    /// The words `a..b` as said, outer punctuation off.
    fn part(&self, a: usize, b: usize) -> String {
        let b = b.min(self.words.len());
        if a >= b {
            return String::new();
        }
        self.words[a..b]
            .join(" ")
            .trim_matches(|c: char| ".,:;!?„“\"»«'".contains(c) || c.is_whitespace())
            .to_string()
    }

    fn has(&self, w: &[&str]) -> bool {
        self.n.iter().any(|x| w.contains(&x.as_str()))
    }

    fn at(&self, w: &[&str], from: usize) -> Option<usize> {
        (from..self.n.len()).find(|i| w.contains(&self.n[*i].as_str()))
    }

    fn starts(&self, w: &[&str]) -> bool {
        self.n.first().is_some_and(|x| w.contains(&x.as_str()))
    }

    /// Words at `i` that only announce the message: "mit dem Text",
    /// "folgenden Satz", "und schreib ihr". Where the message begins.
    fn intro(&self, i: usize) -> Option<usize> {
        let is = |i: usize, w: &[&str]| self.n.get(i).is_some_and(|x| w.contains(&x.as_str()));
        if is(i, &["und"]) {
            if is(i + 1, &["zwar"]) {
                return Some(i + 2);
            }
            if !is(i + 1, &["schreib", "schreibe", "sag", "sage"]) {
                return None;
            }
            let j = i + 2 + usize::from(is(i + 2, &["ihr", "ihm", "ihnen"]));
            return self.intro(j).or(Some(j));
        }
        if is(i, &["folgendes"]) {
            return Some(i + 1);
        }
        let with = is(i, &["mit"]);
        let mut j = i + usize::from(with);
        let a = j;
        while is(j, &["dem", "den", "der", "diesem", "diesen", "dieser"]) {
            j += 1;
        }
        let following = is(j, &["folgendem", "folgenden", "folgender"]);
        j += usize::from(following);
        if !is(j, &["text", "inhalt", "wortlaut", "satz", "worten", "nachricht"])
            || j == a && !with && !is(j, &["text", "inhalt", "wortlaut"])
        {
            return None;
        }
        // "an Tom, den Text schicke ich morgen" is a message.
        let marked = i > 0 && self.words[i - 1].ends_with([':', ',']);
        let clear = with || following || j == a || self.words[j].ends_with(':') || !marked;
        clear.then_some(j + 1)
    }
}

const MAIL: [&str; 7] = [
    "mail",
    "mails",
    "nachricht",
    "nachrichten",
    "mailadresse",
    "outlook",
    "antwort",
];

/// "info at firma punkt de" → "info@firma.de"
pub fn address(s: &str) -> String {
    let low = s.to_lowercase();
    if !low.contains('@') && !low.contains(" at ") && !low.contains(" ät ") && !low.contains("klammeraffe") {
        return s.trim().to_string();
    }
    // Written out already: the words around it do not belong to it.
    let whole = |w: &&str| w.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.'));
    if let Some(w) = low
        .split_whitespace()
        .map(|w| w.trim_matches([',', '.', ':', ';']))
        .find(whole)
    {
        return w.to_string();
    }
    let a = low
        .replace(" klammeraffe ", "@")
        .replace(" at ", "@")
        .replace(" ät ", "@")
        .replace(" punkt ", ".")
        .replace(" minus ", "-")
        .replace(" bindestrich ", "-")
        .replace(" unterstrich ", "_");
    a.split_whitespace().collect::<String>().trim_matches('.').to_string()
}

/// The end of a name that starts at `from`: where the next part begins.
fn name_end(s: &Said, from: usize) -> usize {
    let mut i = from;
    while i < s.n.len() {
        let w = s.n[i].as_str();
        let next = s.n.get(i + 1).map(String::as_str).unwrap_or("");
        let account = ["konto", "account", "adresse", "absender"];
        if i > from
            && ([
                "dass", "mit", "über", "wegen", "vom", "betreff", "und", "ob", "bitte", "zum", "zur", "in", "nach",
                "als", "vor", "per", "auf", "an", "text", "inhalt",
            ]
            .contains(&w)
                || (["von", "aus"].contains(&w))
                || (["dem", "meinem"].contains(&w) && account.contains(&next))
                || (["eine", "die", "neue"].contains(&w) && MAIL.contains(&next)))
        {
            break;
        }
        i += 1;
        // "an Anna: ich komme später"
        if s.words[i - 1].ends_with([':', ',']) && i > from {
            break;
        }
    }
    i
}

/// "vom Konto Firma", "von meiner Firma Adresse", "mit dem Konto X", "über X".
fn account(s: &Said) -> Option<(String, usize, usize)> {
    for i in 0..s.n.len() {
        let w = s.n[i].as_str();
        if ["konto", "account", "absender", "absenderadresse"].contains(&w) && i > 0 {
            // From the preposition before it.
            let mut a = i;
            while a > 0
                && [
                    "dem", "meinem", "das", "den", "vom", "von", "mit", "über", "im", "in", "aus", "als",
                ]
                .contains(&s.n[a - 1].as_str())
            {
                a -= 1;
            }
            if a == i {
                continue;
            }
            let e = name_end(s, i + 1);
            let name = s.part(i + 1, e);
            if !name.is_empty() {
                return Some((address(&name), a, e));
            }
        }
        // "von info@firma.de (aus)": an address behind "von" in a new mail.
        if ["von", "vom", "über"].contains(&w) && s.words.get(i + 1).is_some_and(|x| x.contains('@')) {
            return Some((address(&s.part(i + 1, i + 2)), i, i + 2));
        }
        if w == "von"
            && s.n.get(i + 1).is_some_and(|x| x == "meiner")
            && let Some(e) = s.at(&["adresse", "mailadresse"], i)
        {
            let name = s.part(i + 2, e);
            if !name.is_empty() {
                return Some((address(&name), i, e + 1));
            }
        }
    }
    None
}

/// "Text Hallo", "ich komme morgen" after a colon, "dass ich komme".
fn body(s: &Said, from: usize) -> Option<Body> {
    let end = s.words.len();
    // Its own punctuation stays: it is a piece of text.
    let rest = |i: usize| {
        let t = s.words[i.min(end)..].join(" ");
        let t = t.trim_matches([' ', ':', ',', '„', '“', '"']).to_string();
        (!t.is_empty()).then_some(Body::Text(t))
    };
    if let Some(i) = s.at(&["text", "inhalt", "wortlaut"], from) {
        return rest(i + 1);
    }
    let that = s.at(&["dass", "ob", "warum", "wann"], from);
    let colon = (from..end).find(|i| s.words[*i].ends_with(':') && s.n[*i] != "betreff");
    match (that, colon) {
        (t, Some(c)) if t.is_none_or(|t| c < t) => rest(c + 1),
        (Some(i), _) => {
            let t = s.part(i, end);
            (t.split(' ').count() > 1).then_some(Body::About(t))
        }
        _ => None,
    }
}

fn subject(s: &Said) -> Option<String> {
    let i = s.at(&["betreff"], 0)?;
    let e = (i + 1..s.n.len()).find(|j| {
        ["dass", "text", "inhalt"].contains(&s.n[*j].as_str())
            || (s.n[*j] == "an" && *j > i + 1)
            || (s.n[*j] == "vom" && s.n.get(j + 1).is_some_and(|w| w == "konto"))
    });
    let t = s.part(i + 1, e.unwrap_or(s.n.len()));
    (!t.is_empty()).then_some(t)
}

/// "die Mail von Anna", "die letzte Mail zum Thema X", "diese Mail".
fn which(s: &Said, upto: usize) -> Which {
    let von = (0..upto).find(|i| {
        ["von", "vom"].contains(&s.n[*i].as_str()) && s.n.get(i + 1).is_some_and(|w| w != "konto" && w != "dem")
            || ["thema", "betreff"].contains(&s.n[*i].as_str())
    });
    if let Some(i) = von {
        let e = name_end(s, i + 1).min(upto);
        let mut name = s.part(i + 1, e);
        for a in ["der ", "dem ", "Firma "] {
            name = name.strip_prefix(a).unwrap_or(&name).to_string();
        }
        if !name.is_empty() {
            return Which::Newest(Some(address(&name)));
        }
    }
    if (0..upto)
        .any(|i| ["letzte", "letzten", "neueste", "neuesten", "neuste", "neusten", "neue"].contains(&s.n[i].as_str()))
    {
        return Which::Newest(None);
    }
    Which::This
}

fn without_lead(text: &str) -> String {
    let mut t = text.trim();
    loop {
        let low = t.to_lowercase();
        let lead = [
            "bitte ",
            "kannst du ",
            "könntest du ",
            "jetzt ",
            "okay ",
            "okay, ",
            "ok ",
            "und ",
            "dann ",
            "mal ",
            "öffne outlook und ",
            "in outlook ",
        ]
        .iter()
        .find(|l| low.starts_with(**l));
        match lead {
            Some(l) => t = t[l.len()..].trim_start(),
            None => return t.to_string(),
        }
    }
}

/// `here`: Outlook is in front, so "lösch die" means a mail.
pub fn parse(text: &str, here: bool) -> Option<Mail> {
    let text = without_lead(text);
    let s = Said::new(&text);
    let full = s.n.join(" ");
    let t = full.trim_end_matches(" bitte");
    if s.has(&["whatsapp", "sms", "telegram", "signal", "teams"]) {
        return None;
    }
    // A "Nachricht" goes by WhatsApp (chat below), unless a mail is in front.
    if !here
        && s.starts(&["schreib", "schreibe", "schick", "schicke", "sende"])
        && s.has(&["nachricht"])
        && !s.has(&["mail", "email", "outlook", "betreff", "konto", "postfach"])
    {
        return None;
    }
    let mail = s.has(&MAIL);
    let end = s.n.len();
    match t {
        "sende die mail"
        | "mail senden"
        | "mail abschicken"
        | "schick die mail ab"
        | "schicke die mail ab"
        | "sende die mail ab"
        | "mail absenden" => return Some(Mail::Send),
        "mails abrufen"
        | "ruf die mails ab"
        | "ruf meine mails ab"
        | "rufe meine mails ab"
        | "rufe die mails ab"
        | "outlook aktualisieren"
        | "senden und empfangen" => return Some(Mail::Fetch),
        "hol die mail zurück"
        | "hole die mail zurück"
        | "mail zurückholen"
        | "mail wiederherstellen"
        | "stell die mail wieder her"
        | "stelle die mail wieder her"
        | "mail löschen rückgängig" => {
            return Some(Mail::Back);
        }
        "nächste mail" | "die nächste mail" | "zur nächsten mail" | "öffne die nächste mail" => {
            return Some(Mail::Step(1));
        }
        "vorherige mail" | "die vorherige mail" | "mail davor" | "öffne die vorherige mail" => {
            return Some(Mail::Step(-1));
        }
        _ => {}
    }
    if here {
        match t {
            "rückgängig" | "hol sie zurück" | "hol die zurück" | "mach das rückgängig" => {
                return Some(Mail::Back);
            }
            "nächste" | "die nächste" | "weiter" => return Some(Mail::Step(1)),
            "vorherige" | "die vorherige" | "zurück" => return Some(Mail::Step(-1)),
            "löschen" | "lösch das" | "lösche das" | "lösch die" | "lösche die" | "lösch sie" | "lösche sie"
            | "weg damit" | "in den papierkorb" => return Some(Mail::Delete(Which::This)),
            "antworten" | "antworte" | "antworte darauf" => {
                return Some(Mail::Reply {
                    which: Which::This,
                    all: false,
                    body: None,
                });
            }
            "senden" | "abschicken" | "absenden" => return Some(Mail::Send),
            "vorlesen" | "lies vor" | "lies sie vor" | "lies die vor" => return Some(Mail::Read(Which::This)),
            _ => {}
        }
    }
    // Reply
    let reply_all = t.contains("allen") || t.contains("alle ");
    if s.starts(&["antworte", "antwort", "beantworte"]) && (mail || here || s.has(&["von", "allen", "dass"]))
        || t.contains("auf die mail") && s.has(&["antworte", "antworten"])
        || ["allen antworten", "antworte allen"].contains(&t)
    {
        let stop = s.at(&["dass", "ob"], 0).unwrap_or(end);
        let colon = s.words.iter().position(|w| w.ends_with(':')).map_or(end, |i| i + 1);
        let mut w = which(&s, stop.min(colon));
        // "antworte Anna, dass …"
        if w == Which::This && !mail && !reply_all && end > 1 {
            let e = name_end(&s, 1).min(stop);
            let n = s.part(1, e);
            if !n.is_empty()
                && !["darauf", "ihm", "ihr", "ihnen", "auf"].contains(&norm(&n).as_str())
                && s.n[1] != "auf"
            {
                w = Which::Newest(Some(n));
            }
        }
        return Some(Mail::Reply {
            which: w,
            all: reply_all,
            body: body(&s, 1),
        });
    }
    if s.starts(&["leite", "leit", "weiterleiten"])
        && (mail || here)
        && (s.has(&["weiter"]) || s.starts(&["weiterleiten"]))
    {
        let an = s.at(&["an"], 0);
        let to = an.map(|i| s.part(i + 1, name_end(&s, i + 1)));
        let to = to
            .map(|t| t.trim_end_matches(" weiter").to_string())
            .filter(|t| !t.is_empty());
        return Some(Mail::Forward {
            which: which(&s, an.unwrap_or(end)),
            to: to.map(|t| address(&t)),
        });
    }
    // New
    let writes = s.starts(&[
        "schreib", "schreibe", "verfasse", "erstelle", "erstell", "neue", "schick", "schicke", "sende", "mach", "öffne",
    ]);
    if mail
        && writes
        && (s.has(&["neue", "eine", "ne", "ein"]) || s.has(&["mail"]) && s.has(&["an"]))
        && !s.has(&["mails", "ordner"])
        && (s.starts(&[
            "schreib", "schreibe", "verfasse", "erstelle", "erstell", "schick", "schicke", "sende",
        ]) || t.contains("neue mail"))
    {
        let acc = account(&s);
        let mail_at = s.at(&["mail", "nachricht"], 0).unwrap_or(0);
        let mut to = None;
        if let Some(i) = s
            .at(&["an"], 0)
            .filter(|i| s.at(&["dass", "betreff"], 0).is_none_or(|d| *i < d))
        {
            to = Some(s.part(i + 1, name_end(&s, i + 1)));
        } else if mail_at >= 2 {
            // "schreib Anna eine Mail"
            let e = s.at(&["eine", "ne", "die"], 1).unwrap_or(mail_at);
            to = Some(s.part(1, e));
        }
        return Some(Mail::New {
            to: to.map(|t| address(&t)).filter(|t| !t.is_empty()),
            account: acc.map(|a| a.0),
            subject: subject(&s),
            body: body(&s, mail_at),
        });
    }
    // Draft: account, recipient, attachment
    if let Some(r) = [
        "sende vom konto ",
        "nimm das konto ",
        "absender ",
        "konto wechseln auf ",
        "wechsle das konto auf ",
    ]
    .iter()
    .find(|p| t.starts_with(**p))
    {
        return Some(Mail::Account(address(&s.part(r.split_whitespace().count(), end))));
    }
    if here && s.starts(&["empfänger", "an"]) && end <= 6 && end > 1 {
        return Some(Mail::To(address(&s.part(1, end))));
    }
    if (s.starts(&["häng", "hänge"]) && s.n.last().is_some_and(|w| w == "an"))
        || t.starts_with("füge die datei ") && (here || mail)
    {
        let a = s.at(&["datei", "pdf"], 0).map_or(1, |i| i + 1);
        let e = (a..end)
            .rev()
            .find(|i| ["an", "hinzu", "ein"].contains(&s.n[*i].as_str()))
            .unwrap_or(end);
        let name = s.part(a, e);
        return (!name.is_empty()).then_some(Mail::Attach(name));
    }
    // Delete
    let deletes = s.starts(&["lösch", "lösche", "entferne", "entfern"]) || s.n.last().is_some_and(|w| w == "löschen");
    if deletes && (mail || here && s.has(&["von"])) && !s.has(&["datei", "ordner", "konto", "kontakt"]) {
        if s.has(&["alle", "mails", "nachrichten"]) {
            return match which(&s, end) {
                Which::Newest(Some(n)) => Some(Mail::DeleteAll(n.trim_end_matches(" löschen").to_string())),
                _ => None,
            };
        }
        return Some(Mail::Delete(match which(&s, end) {
            Which::Newest(Some(n)) => Which::Newest(Some(n.trim_end_matches(" löschen").to_string())),
            w => w,
        }));
    }
    // Move
    if s.starts(&[
        "verschiebe",
        "verschieb",
        "leg",
        "lege",
        "pack",
        "packe",
        "schieb",
        "schiebe",
    ]) && (mail || here)
    {
        let i = (1..end).rev().find(|i| {
            ["in", "nach", "ins", "unter"].contains(&s.n[*i].as_str())
                && s.n.get(i + 1).is_some_and(|w| w != "konto" && w != "dem")
        })?;
        let mut a = i + 1;
        while a < end && ["den", "das", "die", "ordner"].contains(&s.n[a].as_str()) {
            a += 1;
        }
        let acc = account(&s);
        let e = acc.as_ref().map_or(end, |x| x.1.max(a));
        let folder = s.part(a, e);
        let folder = folder.trim_end_matches(" ab").to_string();
        return (!folder.is_empty()).then(|| Mail::Move {
            which: which(&s, i),
            folder,
            account: acc.map(|x| x.0),
        });
    }
    // Read, unread, flag
    if s.starts(&["markiere", "markier", "kennzeichne"]) && (mail || here) {
        if s.has(&["ungelesen", "gelesen"]) {
            let stop = s.at(&["als"], 0).unwrap_or(end);
            return Some(Mail::MarkRead(which(&s, stop), s.has(&["gelesen"])));
        }
        if s.starts(&["kennzeichne"]) || s.has(&["wichtig"]) {
            return Some(Mail::Flag(which(&s, end)));
        }
    }
    let asks_new = s.has(&["neue", "neuen", "ungelesene", "ungelesenen"]);
    if s.has(&["mails", "nachrichten", "post"])
        && asks_new
        && !s.has(&["alle"])
        && (s.starts(&[
            "habe",
            "hab",
            "welche",
            "wie",
            "gibt",
            "zeig",
            "zeige",
            "was",
            "neue",
            "ungelesene",
            "lies",
            "sind",
        ]))
        || t == "habe ich post"
        || t == "habe ich neue mail"
    {
        return Some(Mail::Unread(account(&s).map(|a| a.0)));
    }
    if (s.starts(&["lies", "lese", "les"]) || t.starts_with("was steht in") || t.starts_with("was schreibt"))
        && (mail || here)
    {
        return Some(Mail::Read(match which(&s, end) {
            Which::Newest(Some(n)) => Which::Newest(Some(n.trim_end_matches(" vor").to_string())),
            w => w,
        }));
    }
    // Folder
    let opens = s.starts(&["öffne", "zeig", "zeige", "geh", "gehe", "wechsle", "wechsel", "spring"]);
    const KNOWN: [&str; 14] = [
        "posteingang",
        "eingang",
        "postausgang",
        "gesendet",
        "gesendete",
        "gesendeten",
        "entwürfe",
        "entwürfen",
        "spam",
        "junk",
        "archiv",
        "spamordner",
        "gelöschte",
        "gelöschten",
    ];
    if opens && (s.has(&KNOWN) || s.has(&["ordner"]) && (mail || here)) && !s.has(&["datei", "desktop", "downloads"]) {
        let acc = account(&s);
        let known = s.at(&KNOWN, 0);
        let a = s.at(&["ordner"], 0).map(|i| i + 1).filter(|i| *i < end).or(known)?;
        let e = acc.as_ref().map(|x| x.1).filter(|x| *x > a).unwrap_or(end);
        let e = (a + 1..e)
            .find(|i| ["von", "vom", "in"].contains(&s.n[*i].as_str()))
            .unwrap_or(e);
        let name = s.part(a, e);
        // "Posteingang von Firma"
        let from = (e < end && ["von", "vom"].contains(&s.n[e].as_str())).then(|| s.part(e + 1, end));
        return (!name.is_empty()).then(|| Mail::Folder {
            name,
            account: acc.map(|x| x.0).or(from.map(|f| address(&f))),
        });
    }
    if opens && mail && !s.has(&["outlook"]) && !s.has(&["mails"]) {
        return Some(Mail::Open(which(&s, end)));
    }
    if s.starts(&["such", "suche", "finde", "find", "zeig", "zeige"]) && mail && !s.has(&["google", "internet"]) {
        let a = s.at(&["nach", "von", "über", "mit", "zu", "zum"], 0)? + 1;
        // "suche nach Mails von X"
        let a = if s.n.get(a).is_some_and(|w| MAIL.contains(&w.as_str())) {
            s.at(&["von", "über", "mit", "zu", "zum"], a)? + 1
        } else {
            a
        };
        let e = (a..end)
            .find(|i| s.n[*i] == "in" && s.n.get(i + 1).is_some_and(|w| w == "outlook"))
            .unwrap_or(end);
        let q = s.part(a, e);
        return (!q.is_empty()).then_some(Mail::Search(q));
    }
    let _ = s.text;
    None
}

/// "Schreibe eine Nachricht an": the name is missing.
pub fn cut_off(text: &str) -> bool {
    let n = norm(&without_lead(text));
    let w: Vec<&str> = n.split(' ').collect();
    ["schreib", "schreibe", "schick", "schicke", "sende"].contains(&w[0])
        && w.last().is_some_and(|l| *l == "an")
        && w.iter()
            .any(|x| x.contains("nachricht") || x.contains("mail") || x.contains("whatsapp") || *x == "brief")
}

/// "Whats App", "Watson App", "Wats-App-Nachricht": as the recognizer hears
/// "WhatsApp".
pub fn whats(text: &str) -> String {
    const FIRST: [&str; 7] = ["whats", "what s", "watson", "watsons", "watts", "wats", "whatts"];
    const WHOLE: [&str; 5] = ["whatsapp", "watsapp", "whatsap", "watsap", "vatsapp"];
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    // What follows "app" stays: "-Nachricht", ":".
    let rest = |w: &str| {
        let low = w.to_ascii_lowercase();
        let at = low.find("app").map(|a| a + 3).or_else(|| low.find("ap").map(|a| a + 2));
        at.map_or("", |a| &w[a..]).to_string()
    };
    while i < words.len() {
        let n = norm(words[i]);
        let next = words.get(i + 1).map(|w| norm(w)).unwrap_or_default();
        let glued = FIRST.iter().any(|f| n.starts_with(&format!("{f} app")));
        if FIRST.contains(&n.as_str()) && next.split(' ').next() == Some("app") {
            out.push(format!("WhatsApp{}", rest(words[i + 1])));
            i += 2;
            continue;
        }
        if glued || WHOLE.contains(&n.split(' ').next().unwrap_or("")) {
            out.push(format!("WhatsApp{}", rest(words[i])));
        } else {
            out.push(words[i].to_string());
        }
        i += 1;
    }
    out.join(" ")
}

/// WhatsApp is named in the words, or it is in front (`here`).
pub fn chat(text: &str, here: bool) -> Option<Chat> {
    let text = whats(&without_lead(text));
    // "Sende die Nachricht in WhatsApp an Tom ab" became a new message with
    // the text "ab" (23.12.2026).
    let n = norm(&text);
    let mails = ["mail", "mails", "email", "outlook", "konto"];
    if !n.split(' ').any(|w| mails.contains(&w))
        && let Some((order, to)) = crate::dictate::message_order_to(&text)
        && (here || to.is_some() || n.contains("whatsapp"))
    {
        let to = to.map(|t| t.split(' ').map(crate::dictate::capital).collect::<Vec<_>>().join(" "));
        if order == crate::dictate::Op::Send {
            return Some(Chat::Send(to));
        }
        if ["lösch", "verw", "entfern"].iter().any(|v| n.contains(v)) {
            return Some(Chat::Clear(to));
        }
    }
    // "Öffne WhatsApp und schreib Anna …"
    let first = text
        .split_once(" und ")
        .filter(|(a, _)| {
            let a = norm(a);
            a.ends_with("whatsapp") && a.split(' ').count() <= 4 && !a.starts_with("schreib")
        })
        .map(|(_, b)| b.trim_start_matches("dann ").to_string());
    let opened = first.is_some();
    let text = first.unwrap_or(text);
    let s = Said::new(&text);
    let named = s.at(
        &["whatsapp", "whatsappnachricht", "whatsappchat", "whatsappnachrichten"],
        0,
    );
    let message = s.starts(&["schreib", "schreibe", "schick", "schicke", "sende"])
        && s.has(&["nachricht"])
        && !s.has(&[
            "sms", "telegram", "signal", "teams", "outlook", "betreff", "konto", "postfach",
        ]);
    let named = named.or((opened || message).then_some(0));
    if named.is_none() && !here || s.has(&["mail", "mails"]) {
        return None;
    }
    let end = s.n.len();
    // Cut off in the middle: "Schreibe eine Nachricht an".
    if s.n
        .last()
        .is_some_and(|w| ["an", "von", "mit", "und", "auf", "per"].contains(&w.as_str()))
    {
        return None;
    }
    let skip = [
        "whatsapp",
        "whatsappnachricht",
        "whatsappchat",
        "eine",
        "ne",
        "die",
        "den",
        "auf",
        "per",
        "über",
        "bei",
        "in",
        "nachricht",
        "chat",
        "mit",
        "von",
        "an",
        "neue",
        "letzte",
        "letzten",
        "zum",
        "mir",
    ];
    let name_from = |mut a: usize, e: usize| -> (String, usize) {
        while a < e && skip.contains(&s.n[a].as_str()) {
            a += 1;
        }
        let mut b = a;
        while b < e
            && !skip.contains(&s.n[b].as_str())
            && !["dass", "vor", "und"].contains(&s.n[b].as_str())
            && (b == a || s.intro(b).is_none())
        {
            b += 1;
            if s.words[b - 1].ends_with([':', ',']) {
                break;
            }
        }
        (s.part(a, b), b)
    };
    if s.starts(&["lies", "lese", "les"]) || s.starts(&["was"]) && s.has(&["schreibt", "geschrieben"]) {
        if s.has(&["ungelesene", "ungelesenen", "neuen", "neue"]) && !s.has(&["von"]) {
            return Some(Chat::Unread);
        }
        let from = s.at(&["von"], 0).unwrap_or(0) + 1;
        let (to, _) = name_from(from, end);
        return (!to.is_empty()).then_some(Chat::Read(to));
    }
    if s.has(&["ungelesene", "ungelesenen", "neue", "neuen"])
        && s.starts(&["habe", "hab", "welche", "gibt", "neue", "zeig", "zeige"])
    {
        return Some(Chat::Unread);
    }
    if s.starts(&["öffne", "zeig", "zeige", "geh", "gehe"])
        && (s.has(&["chat", "whatsappchat"]) || s.has(&["von", "mit"]))
    {
        let (to, _) = name_from(1, end);
        return (!to.is_empty()).then_some(Chat::Open { to, dictate: false });
    }
    if s.starts(&["schreib", "schreibe", "schick", "schicke", "sende", "antworte"]) {
        let (to, mut after) = name_from(1, end);
        if to.is_empty() || ["mit", "das", "es", "hier"].contains(&norm(&to).as_str()) {
            return None;
        }
        // "schreib Anna auf WhatsApp: …", "… eine WhatsApp, dass …"
        // Behind a colon everything is the message, behind a comma too,
        // unless "auf WhatsApp" or "mit dem Text" is still to come.
        let mut intro = None;
        while after < end {
            let before = s.words[after - 1];
            if before.ends_with(':') {
                break;
            }
            intro = s.intro(after);
            if let Some(i) = intro {
                after = i;
                break;
            }
            let app = || (after..end.min(after + 3)).any(|i| s.n[i].starts_with("whatsapp"));
            if !skip.contains(&s.n[after].as_str()) || before.ends_with(',') && !app() {
                break;
            }
            after += 1;
        }
        let text = s
            .words
            .get(after..)
            .map(|w| w.join(" "))
            .unwrap_or_default()
            .trim_matches([' ', ':', ',', '„', '“', '"'])
            .to_string();
        if text.is_empty() {
            // "an Tom na du?": whatsapp.rs finds where the name ends, and
            // the mark belongs to the text.
            let last = s.text.trim_end().chars().last();
            let mark = last.filter(|c| "?!".contains(*c) && to.contains(' '));
            let to = to + &mark.map(String::from).unwrap_or_default();
            return Some(Chat::Open { to, dictate: true });
        }
        // Without "WhatsApp" in the words only a clear form counts.
        if named.is_none()
            && intro.is_none()
            && !s.words[..after].iter().any(|w| w.ends_with([':', ',']))
            && s.n.get(after).is_none_or(|w| w != "dass")
        {
            return None;
        }
        return Some(Chat::Write { to, text });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(s: &str) -> Option<String> {
        Some(s.to_string())
    }
    fn new(to: Option<&str>, account: Option<&str>, subject: Option<&str>, about: Option<&str>) -> Option<Mail> {
        Some(Mail::New {
            to: to.map(str::to_string),
            account: account.map(str::to_string),
            subject: subject.map(str::to_string),
            body: about.map(|a| Body::About(a.to_string())),
        })
    }

    #[test]
    fn new_mails() {
        let p = |t: &str| parse(t, false);
        assert_eq!(p("Schreib eine neue Mail."), new(None, None, None, None));
        assert_eq!(
            p("Neue E-Mail an Anna Beispiel"),
            new(Some("Anna Beispiel"), None, None, None)
        );
        assert_eq!(
            p("Schreib eine Mail an info@example.org vom Konto Firma"),
            new(Some("info@example.org"), Some("Firma"), None, None)
        );
        assert_eq!(
            p("Schreib eine Mail an Anna von info@example.org mit dem Betreff Termin am Montag"),
            new(Some("Anna"), Some("info@example.org"), Some("Termin am Montag"), None)
        );
        assert_eq!(
            p("Schreib Anna eine Mail, dass ich morgen später komme."),
            new(Some("Anna"), None, None, Some("dass ich morgen später komme"))
        );
        assert_eq!(
            p("Bitte schreibe eine E-Mail an info at example punkt org"),
            new(Some("info@example.org"), None, None, None)
        );
    }

    #[test]
    fn the_account_before_the_recipient() {
        let want = |body: Option<Body>, subject: Option<&str>| {
            Some(Mail::New {
                to: some("info@b.de"),
                account: some("info@a.de"),
                subject: subject.map(str::to_string),
                body,
            })
        };
        for t in [
            "Schreib eine Mail vom Konto info@a.de an info@b.de, Betreff Termin, Text Hallo, neuer Absatz, bis Montag.",
            "Schreib vom Konto info@a.de eine Mail an info@b.de, Betreff Termin, Text Hallo, neuer Absatz, bis Montag.",
            "Schreib eine Mail an info@b.de vom Konto info@a.de, Betreff Termin, Text Hallo, neuer Absatz, bis Montag.",
            "Schreib eine Mail von info@a.de an info@b.de, Betreff Termin, Text Hallo, neuer Absatz, bis Montag.",
        ] {
            assert_eq!(
                parse(t, false),
                want(
                    Some(Body::Text("Hallo, neuer Absatz, bis Montag.".into())),
                    Some("Termin")
                ),
                "{t}"
            );
        }
        for t in [
            "Neue Mail mit dem Konto info@a.de an info@b.de",
            "Schreib eine Mail aus dem Konto info@a.de an info@b.de",
            "Schreib vom Konto info at a punkt de eine Mail an info@b.de",
        ] {
            assert_eq!(parse(t, false), want(None, None), "{t}");
        }
    }

    #[test]
    fn the_text_as_said() {
        assert_eq!(
            parse(
                "Öffne Outlook und schreib Anna eine Mail, Betreff Einkauf, Text Hallo, neuer Absatz, bis später.",
                false
            ),
            Some(Mail::New {
                to: some("Anna"),
                account: None,
                subject: some("Einkauf"),
                body: Some(Body::Text("Hallo, neuer Absatz, bis später.".into()))
            })
        );
        assert_eq!(
            parse("Antworte Anna: Ich komme gern.", true),
            Some(Mail::Reply {
                which: Which::Newest(some("Anna")),
                all: false,
                body: Some(Body::Text("Ich komme gern.".into()))
            })
        );
    }

    #[test]
    fn mails_that_are_there() {
        let p = |t: &str| parse(t, false);
        assert_eq!(
            p("Lösch die Mail von Post Service."),
            Some(Mail::Delete(Which::Newest(some("Post Service"))))
        );
        assert_eq!(p("Lösche diese Mail"), Some(Mail::Delete(Which::This)));
        assert_eq!(
            p("Lösche alle Mails von Newsletter Shop"),
            Some(Mail::DeleteAll("Newsletter Shop".into()))
        );
        assert_eq!(p("Lösche alle Mails"), None);
        assert_eq!(
            p("Verschiebe die Mail von Anna in den Ordner Rechnungen 2026"),
            Some(Mail::Move {
                which: Which::Newest(some("Anna")),
                folder: "Rechnungen 2026".into(),
                account: None
            })
        );
        assert_eq!(
            p("Antworte auf die Mail von Anna, dass es passt"),
            Some(Mail::Reply {
                which: Which::Newest(some("Anna")),
                all: false,
                body: Some(Body::About("dass es passt".into()))
            })
        );
        assert_eq!(
            p("Leite die Mail an Tom weiter"),
            Some(Mail::Forward {
                which: Which::This,
                to: some("Tom")
            })
        );
        assert_eq!(p("Lies die letzte Mail vor"), Some(Mail::Read(Which::Newest(None))));
        assert_eq!(
            p("Lies mir die Mail von Anna vor"),
            Some(Mail::Read(Which::Newest(some("Anna"))))
        );
        assert_eq!(p("Habe ich neue Mails?"), Some(Mail::Unread(None)));
        assert_eq!(p("Hol die Mail zurück"), Some(Mail::Back));
        assert_eq!(
            p("Markiere die Mail als ungelesen"),
            Some(Mail::MarkRead(Which::This, false))
        );
        assert_eq!(p("Suche Mails von Anna"), Some(Mail::Search("Anna".into())));
        assert_eq!(
            p("Häng die Datei rechnung.pdf an"),
            Some(Mail::Attach("rechnung.pdf".into()))
        );
    }

    #[test]
    fn folders() {
        let f = |t: &str, name: &str, a: Option<&str>| {
            assert_eq!(
                parse(t, false),
                Some(Mail::Folder {
                    name: name.into(),
                    account: a.map(str::to_string)
                }),
                "{t}"
            )
        };
        f("Öffne den Posteingang", "Posteingang", None);
        f("Öffne den Posteingang von Firma", "Posteingang", Some("Firma"));
        f(
            "Zeig die Gesendeten Elemente vom Konto Firma",
            "Gesendeten Elemente",
            Some("Firma"),
        );
        f("Öffne in Outlook den Ordner Rechnungen", "Rechnungen", None);
        assert_eq!(parse("Öffne den Ordner Downloads", false), None);
        assert_eq!(
            parse("Öffne den Ordner Rechnungen", false),
            None,
            "a folder on the disk"
        );
    }

    #[test]
    fn in_front_short_words_do() {
        assert_eq!(parse("Lösch die", true), Some(Mail::Delete(Which::This)));
        assert_eq!(parse("Lösch die", false), None);
        assert_eq!(parse("Nächste", true), Some(Mail::Step(1)));
        assert_eq!(
            parse("Antworte, dass ich komme", true),
            Some(Mail::Reply {
                which: Which::This,
                all: false,
                body: Some(Body::About("dass ich komme".into()))
            })
        );
    }

    #[test]
    fn other_requests_are_left_alone() {
        for t in [
            "Öffne Outlook",
            "Schreib einen Brief",
            "Lösche die Datei brief.txt",
            "Suche nach Schuhen",
            "Was ist eine Mail?",
            "Schreib Anna auf WhatsApp eine Nachricht",
            "Lösche den letzten Satz",
            "Öffne die Einstellungen",
        ] {
            assert_eq!(parse(t, false), None, "{t}");
        }
    }

    #[test]
    fn whatsapp() {
        let w = |t: &str, to: &str, text: &str| {
            assert_eq!(
                chat(t, false),
                Some(Chat::Write {
                    to: to.into(),
                    text: text.into()
                }),
                "{t}"
            )
        };
        w(
            "Schreib Anna auf WhatsApp: Ich komme später.",
            "Anna",
            "Ich komme später.",
        );
        w(
            "Schreib an Anna Beispiel per WhatsApp, dass ich später komme.",
            "Anna Beispiel",
            "dass ich später komme.",
        );
        w("Schick Tom eine WhatsApp-Nachricht: Bin da!", "Tom", "Bin da!");
        w("Schreibe eine Nachricht an Tom: Bin da!", "Tom", "Bin da!");
        // What only announces the message is not sent (23.12.2026).
        for t in [
            "Öffne WhatsApp und schreibe eine Nachricht an Sonnen Blumen Kind mit dem Text ich liebe dich.",
            "Schreibe eine WhatsApp-Nachricht an Sonnen Blumen Kind mit dem Text: ich liebe dich.",
            "Schreibe eine Nachricht an Sonnen Blumen Kind, mit dem Text, ich liebe dich.",
            "Schreibe eine Nachricht an Sonnen Blumen Kind mit folgendem Text: „ich liebe dich.“",
            "Schreibe eine Nachricht an Sonnen Blumen Kind mit den folgenden Worten ich liebe dich.",
            "Schreibe eine Nachricht an Sonnen Blumen Kind mit der Nachricht ich liebe dich.",
            "Schreibe eine Nachricht an Sonnen Blumen Kind Text ich liebe dich.",
            "Schreibe eine Nachricht an Sonnen Blumen Kind und schreib ihr ich liebe dich.",
            "Schick Sonnen Blumen Kind eine WhatsApp mit dem Inhalt ich liebe dich.",
            "Schreib Sonnen Blumen Kind auf WhatsApp folgendes: ich liebe dich.",
        ] {
            w(t, "Sonnen Blumen Kind", "ich liebe dich.");
        }
        w(
            "Schreib Tom eine WhatsApp mit dem Inhalt, dass ich später komme.",
            "Tom",
            "dass ich später komme.",
        );
        // The same words inside the message stay.
        w(
            "Schreib Tom auf WhatsApp: Mit dem Text bin ich fertig.",
            "Tom",
            "Mit dem Text bin ich fertig.",
        );
        w(
            "Schreibe eine Nachricht an Tom, den Text schicke ich morgen.",
            "Tom",
            "den Text schicke ich morgen.",
        );
        w(
            "Schreibe eine Nachricht an Tom: In einer Stunde.",
            "Tom",
            "In einer Stunde.",
        );
        w(
            "Schreibe eine Nachricht an Tom, die Kinder sind da.",
            "Tom",
            "die Kinder sind da.",
        );
        let o = |t: &str, n: &str| {
            assert_eq!(
                chat(t, false),
                Some(Chat::Open {
                    to: n.into(),
                    dictate: true
                }),
                "{t}"
            );
        };
        o(
            "Öffne WhatsApp und schreibe eine WhatsApp an Anna Beispiel.",
            "Anna Beispiel",
        );
        o("Geh in WhatsApp und schreib Anna eine Nachricht.", "Anna");
        o("Schreibe eine Nachricht an Tom.", "Tom");
        let send = |t: &str, here, to: Option<&str>| {
            assert_eq!(chat(t, here), Some(Chat::Send(to.map(str::to_string))), "{t}");
        };
        send("Sende die Nachricht in WhatsApp an Tom ab.", false, Some("Tom"));
        send(
            "Schick die Nachricht an Anna Beispiel ab.",
            false,
            Some("Anna Beispiel"),
        );
        send("Ja, senden.", true, None);
        assert_eq!(chat("Ja, senden.", false), None);
        assert_eq!(chat("Sende die Mail an Tom ab.", false), None);
        assert_eq!(
            chat("Lösche die Nachricht an Tom.", false),
            Some(Chat::Clear(Some("Tom".into())))
        );
        w(
            "Schreibe eine Watson App Nachricht an Tom mit dem Text Hey du Vogel, aufstehen!",
            "Tom",
            "Hey du Vogel, aufstehen!",
        );
        assert_eq!(
            whats("Eine Whats-App-Nachricht, What's App: ja"),
            "Eine WhatsApp-Nachricht, WhatsApp: ja"
        );
        assert_eq!(whats("Was hat Watson gesagt?"), "Was hat Watson gesagt?");
        o("Schreibe eine Nachricht an Tom mit dem Text", "Tom");
        o("Schreibe eine Nachricht an Tom na du ?", "Tom na du?");
        o("Schreibe eine Whats App an Tom.", "Tom");
        assert_eq!(chat("Schreibe eine Nachricht an", false), None);
        assert_eq!(parse("Schreibe eine Nachricht an", false), None);
        assert!(cut_off("Schreibe eine Nachricht an"));
        assert!(!cut_off("Schreibe eine Nachricht an Tom") && !cut_off("Mach das Licht an"));
        assert_eq!(
            chat("Öffne den WhatsApp-Chat mit Anna", false),
            Some(Chat::Open {
                to: "Anna".into(),
                dictate: false
            })
        );
        assert_eq!(
            chat("Schreib Anna eine WhatsApp", false),
            Some(Chat::Open {
                to: "Anna".into(),
                dictate: true
            })
        );
        assert_eq!(
            chat("Lies die letzte WhatsApp von Anna vor", false),
            Some(Chat::Read("Anna".into()))
        );
        assert_eq!(chat("Habe ich neue WhatsApp-Nachrichten?", false), Some(Chat::Unread));
        assert_eq!(chat("Schreib Anna: Ich komme", false), None);
        assert_eq!(chat("Öffne WhatsApp", false), None);
    }
}
