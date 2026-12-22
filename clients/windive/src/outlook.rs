//! Outlook through its object model: the right account, the right folder,
//! the right mail, without clicking. Sending, and deleting or moving what
//! was not on the screen, asks first and names what it is about. Deleting
//! moves into "Gelöschte Elemente", never further.

use std::sync::Mutex;

use crate::com::{A, Obj, Res};
use crate::dictate::{distance, norm};
use crate::dictation::{Ctx, Session, short};
use crate::mail::{Body, Mail, Which};
use crate::word::Doc;

/// olMail
const ITEM_MAIL: i32 = 43;

/// What the last delete or move did, for "hol die Mail zurück":
/// (entry id, store id, folder entry id, folder store id).
static LAST: Mutex<Vec<[String; 4]>> = Mutex::new(Vec::new());
struct App {
    app: Obj,
    ns: Obj,
}

struct Account {
    obj: Obj,
    address: String,
    name: String,
}

fn open() -> Res<App> {
    let app = match Obj::running("Outlook.Application") {
        Some(a) => a,
        None => Obj::start("Outlook.Application")?,
    };
    let ns = app.call("GetNamespace", &[A::S("MAPI")])?.obj()?;
    // Without its main window Outlook ends with the last mail window, right
    // after "Senden", and the mail may stay in the outbox (22.12.2026).
    if app.obj("Explorers").is_ok_and(|e| e.count() == 0) {
        let inbox = ns.call("GetDefaultFolder", &[A::I(6)])?.obj()?;
        inbox.call("Display", &[])?;
        if let Ok(e) = app.call("ActiveExplorer", &[]).and_then(|v| v.obj()) {
            let _ = e.set("WindowState", A::I(1)); // minimized
        }
    }
    Ok(App { app, ns })
}

/// How well `said` names `have`: 0 not at all, 3 exactly.
fn likeness(said: &str, have: &str) -> u32 {
    let (a, b) = (norm(said), norm(have));
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    let (ja, jb) = (a.replace(' ', ""), b.replace(' ', ""));
    if ja == jb {
        return 3;
    }
    if a.split(' ').all(|w| b.split(' ').any(|h| h == w)) {
        return 2;
    }
    // "akme" for "acme", "müller" for "mueller"
    let plain = |s: &str| {
        s.replace('ü', "ue")
            .replace('ö', "oe")
            .replace('ä', "ae")
            .replace('ß', "ss")
    };
    let (pa, pb) = (plain(&ja), plain(&jb));
    if pa.len() >= 4 && (pb.contains(&pa) || pa.len() >= 5 && distance(&pa, &pb) <= pa.len() / 5) {
        return 1;
    }
    let near = |w: &str| {
        let w = plain(w);
        b.split(' ').any(|h| {
            let h = plain(h);
            h == w || w.len() >= 4 && h.starts_with(&w) || w.len() >= 4 && distance(&w, &h) <= w.len() / 4
        })
    };
    u32::from(a.split(' ').all(near))
}

/// The best of `have` for `said`; several equally good ones: their names.
fn pick<'a, T>(said: &str, have: &'a [T], name: impl Fn(&T) -> Vec<String>) -> Result<&'a T, Vec<String>> {
    let score = |t: &T| name(t).iter().map(|n| likeness(said, n)).max().unwrap_or(0);
    let best = have.iter().map(score).max().unwrap_or(0);
    let hits: Vec<&T> = have.iter().filter(|t| best > 0 && score(t) == best).collect();
    match hits[..] {
        [one] => Ok(one),
        _ => Err(hits.iter().filter_map(|t| name(t).into_iter().next()).collect()),
    }
}

impl App {
    fn accounts(&self) -> Vec<Account> {
        self.ns
            .obj("Accounts")
            .map(|a| {
                a.each()
                    .map(|o| Account {
                        address: o.text("SmtpAddress"),
                        name: o.text("DisplayName"),
                        obj: o,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn account(&self, said: &str) -> Res<Account> {
        let mut all = self.accounts();
        let names: Vec<(usize, Vec<String>)> = all
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let (user, host) = a.address.split_once('@').unwrap_or((&a.address, ""));
                let firm = host.rsplit_once('.').map_or(host, |h| h.0);
                (
                    i,
                    vec![
                        a.address.clone(),
                        a.name.clone(),
                        firm.to_string(),
                        host.to_string(),
                        format!("{user} {firm}"),
                        format!("{firm} {user}"),
                        user.to_string(),
                    ],
                )
            })
            .collect();
        match pick(said, &names, |n| n.1.clone()) {
            Ok((i, _)) => {
                let i = *i;
                Ok(all.swap_remove(i))
            }
            Err(l) if l.is_empty() => Err(format!(
                "Ein Konto „{said}“ gibt es in Outlook nicht. Vorhanden: {}.",
                all.iter().map(|a| a.address.as_str()).collect::<Vec<_>>().join(", ")
            )),
            Err(l) => Err(format!(
                "„{said}“ passt auf mehrere Konten: {}. Welches?",
                l.join(" oder ")
            )),
        }
    }

    fn stores(&self) -> Vec<Obj> {
        self.ns.obj("Stores").map(|s| s.each().collect()).unwrap_or_default()
    }

    /// Outlook's main window, opened when there is none.
    fn explorer(&self) -> Res<Obj> {
        if let Ok(e) = self.app.call("ActiveExplorer", &[]).and_then(|v| v.obj()) {
            return Ok(e);
        }
        let inbox = self.ns.call("GetDefaultFolder", &[A::I(6)])?.obj()?;
        inbox.call("Display", &[])?;
        self.app.call("ActiveExplorer", &[])?.obj()
    }

    fn show(&self, w: &Obj) {
        // olMinimized
        if w.get("WindowState").is_ok_and(|s| s.int() == 1) {
            let _ = w.set("WindowState", A::I(2));
        }
        let _ = w.call("Activate", &[]);
        crate::ui::bring("outlook");
        let _ = w.call("Activate", &[]);
    }

    /// The mail that is open in front, else the selected one.
    fn this(&self) -> Res<Obj> {
        let w = self.app.call("ActiveWindow", &[]).and_then(|v| v.obj());
        if let Ok(w) = w {
            if let Ok(i) = w.obj("CurrentItem") {
                return Ok(i);
            }
            if let Ok(s) = w.obj("Selection")
                && s.count() > 0
            {
                return s.item(1);
            }
        }
        Err("Es ist keine Mail geöffnet oder markiert.".into())
    }

    fn inboxes(&self) -> Vec<Obj> {
        self.stores().iter().filter_map(|s| special(s, 6)).collect()
    }

    /// Newest mails first, over `folders`: from or about `said`.
    fn search(&self, said: Option<&str>, folders: &[Obj], max: i32) -> Vec<Obj> {
        let mut hits: Vec<(f64, Obj)> = Vec::new();
        for f in folders {
            let Ok(items) = f.obj("Items") else { continue };
            let items = match said {
                Some(q) => match items.call("Restrict", &[A::S(&filter(q))]).and_then(|v| v.obj()) {
                    Ok(i) => i,
                    Err(_) => continue,
                },
                None => items,
            };
            let _ = items.call("Sort", &[A::S("[ReceivedTime]"), A::B(true)]);
            let mut next = items.call("GetFirst", &[]).and_then(|v| v.obj());
            for _ in 0..max {
                let Ok(m) = next else { break };
                if m.get("Class").is_ok_and(|c| c.int() == ITEM_MAIL) {
                    let at = m.get("ReceivedTime").map(|t| t.num()).unwrap_or(0.0);
                    hits.push((at, m));
                }
                next = items.call("GetNext", &[]).and_then(|v| v.obj());
            }
        }
        hits.sort_by(|a, b| b.0.total_cmp(&a.0));
        hits.into_iter().take(max as usize).map(|h| h.1).collect()
    }

    fn find(&self, w: &Which) -> Res<Obj> {
        match w {
            Which::This => self.this(),
            Which::Newest(None) => self
                .search(None, &self.inboxes(), 1)
                .pop()
                .ok_or_else(|| "Der Posteingang ist leer.".into()),
            Which::Newest(Some(q)) => {
                // The folder on the screen first, then every inbox.
                let here: Vec<Obj> = self
                    .app
                    .call("ActiveExplorer", &[])
                    .and_then(|v| v.obj())
                    .and_then(|e| e.obj("CurrentFolder"))
                    .into_iter()
                    .collect();
                self.search(Some(q), &here, 1)
                    .pop()
                    .or_else(|| self.search(Some(q), &self.inboxes(), 1).pop())
                    .ok_or_else(|| format!("Ich finde keine Mail von oder über „{q}“."))
            }
        }
    }

    /// Every folder below the stores' roots, with its path.
    fn folders(&self, stores: &[Obj]) -> Vec<(Obj, Vec<String>)> {
        fn walk(f: &Obj, depth: u32, out: &mut Vec<(Obj, Vec<String>)>) {
            let Ok(sub) = f.obj("Folders") else { return };
            for s in sub.each() {
                if out.len() > 600 {
                    return;
                }
                // Mail folders only (olMailItem).
                if s.get("DefaultItemType").is_ok_and(|t| t.int() == 0) {
                    let name = s.text("Name");
                    if depth < 5 {
                        walk(&s, depth + 1, out);
                    }
                    out.push((s, vec![name]));
                }
            }
        }
        let mut out = Vec::new();
        for s in stores {
            if let Ok(r) = s.call("GetRootFolder", &[]).and_then(|v| v.obj()) {
                walk(&r, 0, &mut out);
            }
        }
        out
    }

    /// `account`: that one; else the store of the mail or folder on the
    /// screen first, then all.
    fn folder(&self, name: &str, account: Option<&str>, near: Option<&Obj>) -> Res<Obj> {
        let mut stores = Vec::new();
        if let Some(a) = account {
            stores.push(self.account(a)?.obj.obj("DeliveryStore")?);
        } else {
            let here = near.cloned().or_else(|| {
                self.app
                    .call("ActiveExplorer", &[])
                    .and_then(|v| v.obj())
                    .and_then(|e| e.obj("CurrentFolder"))
                    .ok()
            });
            if let Some(s) = here.and_then(|f| f.obj("Store").ok()) {
                stores.push(s);
            }
        }
        if let Some(kind) = kind(name) {
            let s = match stores.first() {
                Some(s) => s.clone(),
                None => self.ns.obj("DefaultStore")?,
            };
            return special(&s, kind).ok_or_else(|| format!("{} hat keinen Ordner „{name}“.", s.text("DisplayName")));
        }
        let tries: Vec<Vec<Obj>> = match account {
            Some(_) => vec![stores],
            None => vec![stores, self.stores()],
        };
        for t in tries {
            let all = self.folders(&t);
            match pick(name, &all, |f| f.1.clone()) {
                Ok((f, _)) => return Ok(f.clone()),
                Err(l) if l.is_empty() => {}
                Err(_) => {
                    let paths: Vec<String> = all
                        .iter()
                        .filter(|f| likeness(name, &f.1[0]) > 0)
                        .map(|f| f.0.text("FolderPath").trim_start_matches('\\').replace('\\', " → "))
                        .collect();
                    return Err(format!(
                        "Den Ordner „{name}“ gibt es mehrmals: {}. Sag das Konto dazu.",
                        paths.join(", ")
                    ));
                }
            }
        }
        Err(format!("Einen Ordner „{name}“ gibt es in Outlook nicht."))
    }

    /// A name to an address: as typed, one of the own accounts, Outlook's
    /// contacts, or someone who wrote before.
    fn person(&self, said: &str) -> Res<String> {
        if said.contains('@') {
            return Ok(said.to_string());
        }
        if let Ok(r) = self.ns.call("CreateRecipient", &[A::S(said)]).and_then(|v| v.obj())
            && r.call("Resolve", &[]).is_ok_and(|v| v.yes())
        {
            let a = r.at("AddressEntry").map(|e| address_of(&e)).unwrap_or_default();
            if a.contains('@') {
                return Ok(a);
            }
        }
        let mut seen: Vec<(String, Vec<String>)> = Vec::new();
        for m in self.search(Some(said), &self.inboxes(), 40) {
            let a = sender(&m);
            if a.contains('@') && !seen.iter().any(|s| s.0.eq_ignore_ascii_case(&a)) {
                let name = m.text("SenderName");
                if likeness(said, &name) > 0 || likeness(said, a.split('@').next().unwrap_or("")) > 0 {
                    seen.push((a.clone(), vec![format!("{name} <{a}>"), name, a]));
                }
            }
        }
        match pick(said, &seen, |s| s.1.clone()) {
            Ok(s) => Ok(s.0.clone()),
            Err(l) if l.is_empty() => Err(format!(
                "Zu „{said}“ kenne ich keine Mailadresse. Sag oder tippe sie bitte."
            )),
            Err(l) => Err(format!(
                "„{said}“ passt auf mehrere: {}. Welche Adresse?",
                l.join(" oder ")
            )),
        }
    }

    fn mv(&self, m: &Obj, to: &Obj) -> Res<()> {
        let from = m.obj("Parent")?;
        let new = m.call("Move", &[A::O(to)])?.obj()?;
        LAST.lock().unwrap_or_else(|e| e.into_inner()).push([
            new.text("EntryID"),
            to.text("StoreID"),
            from.text("EntryID"),
            from.text("StoreID"),
        ]);
        Ok(())
    }

    fn trash_of(&self, m: &Obj) -> Res<Obj> {
        let f = m.obj("Parent")?;
        let s = f.obj("Store")?;
        let t = special(&s, 3).ok_or("Zu diesem Konto finde ich „Gelöschte Elemente“ nicht, nichts gelöscht.")?;
        if t.text("EntryID") == f.text("EntryID") {
            return Err("Die Mail liegt schon in „Gelöschte Elemente“. Endgültig lösche ich nichts.".into());
        }
        Ok(t)
    }

    fn write(&self, item: &Obj) -> Res<Doc> {
        item.call("Display", &[])?;
        let i = item.obj("GetInspector")?;
        self.show(&i);
        for _ in 0..30 {
            if let Some(d) = Doc::of_mail(&i) {
                return Ok(d);
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        Err("Der Text der Mail lässt sich hier nicht bearbeiten.".into())
    }
}

/// A store's own folder of that kind, by number or by its usual names.
fn special(store: &Obj, kind: i32) -> Option<Obj> {
    if let Ok(f) = store.call("GetDefaultFolder", &[A::I(kind)]).and_then(|v| v.obj()) {
        return Some(f);
    }
    let names: &[&str] = match kind {
        3 => &[
            "Gelöschte Elemente",
            "Gelöschte Objekte",
            "Papierkorb",
            "Trash",
            "Deleted Items",
            "Deleted Messages",
        ],
        5 => &[
            "Gesendete Elemente",
            "Gesendete Objekte",
            "Gesendet",
            "Sent",
            "Sent Items",
            "Sent Messages",
        ],
        6 => &["Posteingang", "Inbox", "INBOX"],
        16 => &["Entwürfe", "Drafts"],
        23 => &["Junk-E-Mail", "Spam", "Junk"],
        _ => return None,
    };
    fn below(f: &Obj, names: &[&str], depth: u32) -> Option<Obj> {
        let subs: Vec<Obj> = f.obj("Folders").ok()?.each().collect();
        subs.iter()
            .find(|s| names.iter().any(|n| s.text("Name").eq_ignore_ascii_case(n)))
            .cloned()
            .or_else(|| (depth < 1).then(|| subs.iter().find_map(|s| below(s, names, depth + 1)))?)
    }
    below(&store.call("GetRootFolder", &[]).ok()?.obj().ok()?, names, 0)
}

/// "Gesendete", "Papierkorb", "Spam": Outlook's number for the folder.
fn kind(name: &str) -> Option<i32> {
    let n = norm(name);
    let is = |l: &[&str]| l.iter().any(|x| n == *x);
    if is(&["posteingang", "eingang", "inbox", "hauptordner"]) {
        Some(6)
    } else if n.starts_with("gesendet") || is(&["sent", "ausgang der gesendeten"]) {
        Some(5)
    } else if n.starts_with("gelöscht") || is(&["papierkorb", "trash", "müll"]) {
        Some(3)
    } else if n.starts_with("entwürfe") || n.starts_with("entwurf") {
        Some(16)
    } else if is(&["spam", "junk", "junk e mail", "spamordner", "spam ordner", "junk mail"]) {
        Some(23)
    } else if n == "postausgang" {
        Some(4)
    } else {
        None
    }
}

/// Outlook's search language; quotes and wildcards in `q` taken out.
fn filter(q: &str) -> String {
    let q: String = q.chars().filter(|c| !"'\"%[]".contains(*c)).collect();
    let q = q.trim();
    [
        "urn:schemas:httpmail:fromname",
        "urn:schemas:httpmail:fromemail",
        "urn:schemas:httpmail:subject",
    ]
    .iter()
    .map(|f| format!("\"{f}\" LIKE '%{q}%'"))
    .collect::<Vec<_>>()
    .join(" OR ")
    .replacen('"', "@SQL=\"", 1)
}

fn address_of(e: &Obj) -> String {
    let a = e.text("Address");
    if a.contains('@') {
        return a;
    }
    // Exchange people have another kind of address.
    e.call("GetExchangeUser", &[])
        .and_then(|v| v.obj())
        .map(|u| u.text("PrimarySmtpAddress"))
        .unwrap_or_default()
}

fn sender(m: &Obj) -> String {
    let a = m.text("SenderEmailAddress");
    if a.contains('@') {
        a
    } else {
        m.obj("Sender").map(|s| address_of(&s)).unwrap_or_default()
    }
}

fn title(m: &Obj) -> String {
    let who = m.text("SenderName");
    let s = m.text("Subject");
    format!(
        "{}: {}",
        if who.is_empty() { "ohne Absender" } else { &who },
        if s.is_empty() { "(ohne Betreff)" } else { &s }
    )
}

/// The mail's words without quoted history and web addresses.
fn body(m: &Obj, max: usize) -> String {
    let b = m.text("Body");
    let mut out = String::new();
    for l in b.lines().map(str::trim) {
        if !out.is_empty()
            && (l.starts_with("Von:")
                || l.starts_with("From:")
                || l.starts_with("-----Urspr")
                || l.starts_with("________"))
        {
            break;
        }
        if l.is_empty() || l.starts_with('>') {
            continue;
        }
        let words: Vec<&str> = l
            .split_whitespace()
            .filter(|w| !w.contains("http://") && !w.contains("https://"))
            .collect();
        if !words.is_empty() {
            out.push_str(&words.join(" "));
            out.push('\n');
        }
        if out.chars().count() > max {
            break;
        }
    }
    let t: String = out.chars().take(max).collect();
    t.trim().to_string()
}

/// The draft in the window in front.
fn draft() -> Res<Obj> {
    let a = open()?;
    let i = a
        .app
        .call("ActiveInspector", &[])
        .and_then(|v| v.obj())
        .and_then(|i| i.obj("CurrentItem"))
        .or_else(|_| {
            a.app
                .call("ActiveExplorer", &[])
                .and_then(|v| v.obj())
                .and_then(|e| e.obj("ActiveInlineResponse"))
        })
        .map_err(|_| "Es ist keine Mail zum Schreiben offen.".to_string())?;
    if i.get("Sent")?.yes() {
        return Err("Die Mail im Fenster vorne ist schon gesendet oder empfangen, kein Entwurf.".into());
    }
    Ok(i)
}

pub fn set_subject(s: &str) -> Res<()> {
    draft()?.set("Subject", A::S(s))
}

/// Send the draft in front, after a yes that names account, recipients,
/// subject and text.
pub fn send_front(c: &Ctx) -> Res<bool> {
    send(&draft()?, c)
}

fn send(m: &Obj, c: &Ctx) -> Res<bool> {
    let rec = m.obj("Recipients")?;
    if rec.count() == 0 {
        return Err("Es steht noch kein Empfänger drin. Sag „Empfänger …“ oder trag ihn ein.".into());
    }
    if !rec.call("ResolveAll", &[])?.yes() {
        let bad: Vec<String> = rec
            .each()
            .filter(|r| !r.get("Resolved").is_ok_and(|v| v.yes()))
            .map(|r| r.text("Name"))
            .collect();
        return Err(format!("Diesen Empfänger kennt Outlook nicht: {}.", bad.join(", ")));
    }
    let to: Vec<String> = rec
        .each()
        .map(|r| {
            let a = r.at("AddressEntry").map(|e| address_of(&e)).unwrap_or_default();
            if a.is_empty() { r.text("Name") } else { a }
        })
        .collect();
    let from = m
        .obj("SendUsingAccount")
        .map(|a| a.text("SmtpAddress"))
        .unwrap_or_default();
    let subject = m.text("Subject");
    let text = body(m, 300);
    let files = m.obj("Attachments").map(|a| a.count()).unwrap_or(0);
    let low = text.to_lowercase();
    let mut notes = String::new();
    if subject.trim().is_empty() {
        notes.push_str("\n⚠ Ohne Betreff.");
    }
    if files == 0
        && ["anhang", "angehängt", "anbei", "beigefügt"]
            .iter()
            .any(|w| low.contains(w))
    {
        notes.push_str("\n⚠ Der Text spricht von einem Anhang, es hängt aber nichts an.");
    } else if files > 0 {
        let names: Vec<String> = m
            .obj("Attachments")
            .map(|a| a.each().map(|f| f.text("FileName")).collect())
            .unwrap_or_default();
        notes.push_str(&format!("\nAnhang: {}", names.join(", ")));
    }
    let q = format!(
        "Soll ich die Mail an {} senden?\nVon: {}\nAn: {}\nBetreff: {}{notes}\n\n{}",
        if to.len() == 1 {
            to[0].clone()
        } else {
            format!("{} Empfänger", to.len())
        },
        if from.is_empty() { "Standardkonto" } else { &from },
        to.join(", "),
        subject,
        short(&text)
    );
    if !(c.ask)(&q) {
        (c.out)("» Nicht gesendet, die Mail bleibt offen.".into());
        return Ok(false);
    }
    m.call("Send", &[])?;
    (c.out)(format!("✉ Gesendet an {}.", to.join(", ")));
    Ok(true)
}

fn mails(n: usize) -> String {
    if n == 1 { "1 Mail".into() } else { format!("{n} Mails") }
}

/// The words go in as if they were dictated.
fn as_said(d: Doc, text: &str, c: &Ctx) -> Res<Option<Session>> {
    let mut s = Session::in_doc(d);
    s.say(text, None, c);
    (c.say)("Steht. Sag „senden“, oder sprich weiter.");
    Ok(Some(s))
}

/// Does it; a dictation comes back when the user should go on in the mail.
pub fn run(what: Mail, c: &Ctx) -> Res<Option<Session>> {
    let o = open()?;
    match what {
        Mail::New {
            to,
            account,
            subject,
            body: say,
        } => {
            let acc = match &account {
                Some(a) => Some(o.account(a)?),
                None => None,
            };
            let mut hint = None;
            let to = match &to {
                Some(t) => match o.person(t) {
                    Ok(a) => Some(a),
                    Err(e) => {
                        hint = Some(e);
                        None
                    }
                },
                None => None,
            };
            let m = o.app.call("CreateItem", &[A::I(0)])?.obj()?;
            if let Some(a) = &acc {
                m.set_ref("SendUsingAccount", &a.obj)?;
            }
            if let Some(t) = &to {
                m.obj("Recipients")?.call("Add", &[A::S(t)])?;
                let _ = m.obj("Recipients")?.call("ResolveAll", &[]);
            }
            if let Some(s) = &subject {
                m.set("Subject", A::S(&crate::dictate::capital(s)))?;
            }
            let mut d = o.write(&m)?;
            d.to_edge(false)?;
            (c.out)(format!(
                "✉ Neue Mail{}{}.",
                to.as_deref().map(|t| format!(" an {t}")).unwrap_or_default(),
                acc.map(|a| format!(" von {}", a.address)).unwrap_or_default()
            ));
            if let Some(h) = hint {
                (c.say)(&h);
            }
            match say {
                Some(Body::About(a)) => compose(&m, &mut d, &a, to.as_deref(), None, subject.is_none(), c)?,
                Some(Body::Text(t)) => return as_said(d, &t, c),
                None => {}
            }
            return Ok(Some(Session::in_doc(d)));
        }
        Mail::Reply { which, all, body: say } => {
            let m = o.find(&which)?;
            if !m.get("Sent")?.yes() {
                return Err("Das ist ein Entwurf, darauf kann ich nicht antworten.".into());
            }
            let r = m.call(if all { "ReplyAll" } else { "Reply" }, &[])?.obj()?;
            let mut d = o.write(&r)?;
            d.to_edge(false)?;
            (c.out)(format!("↩ Antwort auf {}", title(&m)));
            match say {
                Some(Body::About(a)) => compose(
                    &r,
                    &mut d,
                    &a,
                    Some(&m.text("SenderName")),
                    Some(&body(&m, 3000)),
                    false,
                    c,
                )?,
                Some(Body::Text(t)) => return as_said(d, &t, c),
                None => {}
            }
            return Ok(Some(Session::in_doc(d)));
        }
        Mail::Forward { which, to } => {
            let m = o.find(&which)?;
            let to = to.map(|t| o.person(&t)).transpose()?;
            let f = m.call("Forward", &[])?.obj()?;
            if let Some(t) = &to {
                f.obj("Recipients")?.call("Add", &[A::S(t)])?;
                let _ = f.obj("Recipients")?.call("ResolveAll", &[]);
            }
            let d = o.write(&f)?;
            d.to_edge(false)?;
            (c.out)(format!(
                "↪ Weiterleitung von {}{}. „Senden“ schickt sie ab.",
                title(&m),
                to.map(|t| format!(" an {t}")).unwrap_or_default()
            ));
            return Ok(Some(Session::in_doc(d)));
        }
        Mail::Folder { name, account } => {
            let f = o.folder(&name, account.as_deref(), None)?;
            let e = o.explorer()?;
            e.set_ref("CurrentFolder", &f)
                .or_else(|_| e.set("CurrentFolder", A::O(&f)))?;
            o.show(&e);
            let n = f.get("UnReadItemCount").map(|v| v.int()).unwrap_or(0);
            (c.out)(format!(
                "📂 {} ({}){}",
                f.text("Name"),
                f.obj("Store").map(|s| s.text("DisplayName")).unwrap_or_default(),
                if n > 0 {
                    format!(", {n} ungelesen")
                } else {
                    String::new()
                }
            ));
        }
        Mail::Open(w) => {
            let m = o.find(&w)?;
            m.call("Display", &[])?;
            o.show(&m.obj("GetInspector")?);
            (c.out)(format!("✉ {}", title(&m)));
        }
        Mail::Step(n) => {
            // An open mail: Outlook's own next and previous. Else the list.
            let w = o.app.call("ActiveWindow", &[])?.obj()?;
            if w.obj("CurrentItem").is_ok() {
                w.obj("CommandBars")?
                    .call("ExecuteMso", &[A::S(if n > 0 { "NextItem" } else { "PreviousItem" })])?;
            } else {
                o.show(&w);
                crate::act::key(if n > 0 { crate::act::VK_DOWN } else { crate::act::VK_UP }, 1);
            }
            std::thread::sleep(std::time::Duration::from_millis(400));
            if let Ok(m) = o.this() {
                (c.out)(format!("✉ {}", title(&m)));
            }
        }
        Mail::Read(w) => {
            let m = o.find(&w)?;
            (c.say)(&format!("{}. {}", title(&m), body(&m, 1500)));
        }
        Mail::Unread(account) => {
            let boxes: Vec<Obj> = match &account {
                Some(a) => special(&o.account(a)?.obj.obj("DeliveryStore")?, 6)
                    .into_iter()
                    .collect(),
                None => o.inboxes(),
            };
            let mut n = 0;
            let mut lines = Vec::new();
            for b in &boxes {
                let k = b.get("UnReadItemCount").map(|v| v.int()).unwrap_or(0);
                if k > 0 {
                    n += k;
                    lines.push(format!(
                        "{}: {k}",
                        b.obj("Store").map(|s| s.text("DisplayName")).unwrap_or_default()
                    ));
                }
            }
            if n == 0 {
                (c.say)("Keine ungelesenen Mails.");
                return Ok(None);
            }
            let mut newest: Vec<(f64, String)> = Vec::new();
            for b in &boxes {
                let Ok(items) = b
                    .obj("Items")
                    .and_then(|i| i.call("Restrict", &[A::S("[UnRead] = True")]))
                    .and_then(|v| v.obj())
                else {
                    continue;
                };
                let _ = items.call("Sort", &[A::S("[ReceivedTime]"), A::B(true)]);
                newest.extend(
                    items
                        .each()
                        .take(4)
                        .map(|m| (m.get("ReceivedTime").map(|t| t.num()).unwrap_or(0.0), title(&m))),
                );
            }
            newest.sort_by(|a, b| b.0.total_cmp(&a.0));
            (c.out)(lines.join("\r\n"));
            let top: Vec<String> = newest.into_iter().take(4).map(|x| x.1).collect();
            (c.say)(&format!(
                "{}. {}",
                if n == 1 {
                    "Eine ungelesene Mail".into()
                } else {
                    format!("{n} ungelesene Mails, die neuesten")
                },
                top.join(". ")
            ));
        }
        Mail::Delete(w) => {
            let m = o.find(&w)?;
            if !m.get("Sent").is_ok_and(|v| v.yes()) && w != Which::This {
                return Err("Das ist ein Entwurf, den lösche ich so nicht.".into());
            }
            let t = o.trash_of(&m)?;
            let name = title(&m);
            if !(c.ask)(&format!(
                "Soll ich die Mail löschen?\n{name}\n(Sie kommt in „Gelöschte Elemente“.)"
            )) {
                (c.out)("» Nicht gelöscht.".into());
                return Ok(None);
            }
            LAST.lock().unwrap_or_else(|e| e.into_inner()).clear();
            o.mv(&m, &t)?;
            (c.out)(format!(
                "🗑 In „Gelöschte Elemente“: {name} („hol die Mail zurück“ holt sie wieder)"
            ));
        }
        Mail::DeleteAll(q) => {
            let e = o.explorer()?;
            let f = e.obj("CurrentFolder")?;
            let hits = o.search(Some(&q), std::slice::from_ref(&f), 200);
            if hits.is_empty() {
                return Err(format!("In „{}“ ist keine Mail von oder über „{q}“.", f.text("Name")));
            }
            let mut names: Vec<String> = hits.iter().take(6).map(title).collect();
            if hits.len() > 6 {
                names.push(format!("… und {} weitere", hits.len() - 6));
            }
            let t = o.trash_of(&hits[0])?;
            if !(c.ask)(&format!(
                "Soll ich {} aus „{}“ löschen?\n{}\n(Das kommt in „Gelöschte Elemente“.)",
                mails(hits.len()),
                f.text("Name"),
                names.join("\n")
            )) {
                (c.out)("» Nichts gelöscht.".into());
                return Ok(None);
            }
            LAST.lock().unwrap_or_else(|e| e.into_inner()).clear();
            let n = hits.iter().filter(|m| o.mv(m, &t).is_ok()).count();
            (c.out)(format!(
                "🗑 {} in „Gelöschte Elemente“ („hol die Mail zurück“ holt alles wieder).",
                mails(n)
            ));
        }
        Mail::Move { which, folder, account } => {
            let m = o.find(&which)?;
            let from = m.obj("Parent")?;
            let f = o.folder(&folder, account.as_deref(), Some(&from))?;
            let name = title(&m);
            // The mail on the screen goes at once, a searched one after a yes.
            if which != Which::This
                && !(c.ask)(&format!(
                    "Soll ich die Mail nach „{}“ verschieben?\n{name}",
                    f.text("Name")
                ))
            {
                return Ok(None);
            }
            LAST.lock().unwrap_or_else(|e| e.into_inner()).clear();
            o.mv(&m, &f)?;
            (c.out)(format!("📁 Nach „{}“ verschoben: {name}", f.text("Name")));
        }
        Mail::MarkRead(w, read) => {
            let m = o.find(&w)?;
            m.set("UnRead", A::B(!read))?;
            m.call("Save", &[])?;
            (c.out)(format!("{}: {}", if read { "Gelesen" } else { "Ungelesen" }, title(&m)));
        }
        Mail::Flag(w) => {
            let m = o.find(&w)?;
            m.call("MarkAsTask", &[A::I(4)])?;
            m.call("Save", &[])?;
            (c.out)(format!("🚩 Gekennzeichnet: {}", title(&m)));
        }
        Mail::Search(q) => {
            let e = o.explorer()?;
            o.show(&e);
            // 1: olSearchScopeAllFolders
            e.call("Search", &[A::S(&q), A::I(1)])?;
            (c.out)(format!("🔍 Outlook sucht „{q}“ in allen Ordnern."));
        }
        Mail::Back => {
            let last = std::mem::take(&mut *LAST.lock().unwrap_or_else(|e| e.into_inner()));
            if last.is_empty() {
                return Err("Es gibt nichts zurückzuholen.".into());
            }
            let mut n = 0;
            for [id, store, folder, fstore] in &last {
                let done = (|| -> Res<()> {
                    let m = o.ns.call("GetItemFromID", &[A::S(id), A::S(store)])?.obj()?;
                    let f = o.ns.call("GetFolderFromID", &[A::S(folder), A::S(fstore)])?.obj()?;
                    m.call("Move", &[A::O(&f)]).map(|_| ())
                })();
                n += usize::from(done.is_ok());
            }
            if n < last.len() {
                return Err(format!(
                    "{n} von {} Mails zurückgeholt, der Rest liegt noch im Zielordner.",
                    last.len()
                ));
            }
            (c.out)(if n == 1 {
                "↩ Die Mail ist wieder da, wo sie war.".into()
            } else {
                format!("↩ {n} Mails zurückgeholt.")
            });
        }
        Mail::Send => {
            send(&draft()?, c)?;
        }
        Mail::Attach(name) => {
            let m = draft()?;
            let home = std::env::var_os("USERPROFILE").ok_or("kein Benutzerordner")?;
            let found = crate::trash::find(std::path::Path::new(&home), &name, None);
            match &found[..] {
                [p] => {
                    m.obj("Attachments")?.call("Add", &[A::S(&p.to_string_lossy())])?;
                    (c.out)(format!("📎 Angehängt: {}", p.display()));
                }
                [] => {
                    return Err(format!(
                        "Auf dem Desktop, in Downloads oder Dokumente ist keine Datei „{name}“."
                    ));
                }
                l => {
                    let l: Vec<String> = l.iter().map(|p| p.display().to_string()).collect();
                    return Err(format!("„{name}“ gibt es mehrmals: {}.", l.join(", ")));
                }
            }
        }
        Mail::Fetch => {
            o.ns.call("SendAndReceive", &[A::B(false)])?;
            (c.out)("✉ Outlook holt neue Mails.".into());
        }
        Mail::Account(a) => {
            let m = draft()?;
            let a = o.account(&a)?;
            m.set_ref("SendUsingAccount", &a.obj)?;
            (c.out)(format!("Absender: {}", a.address));
        }
        Mail::To(t) => {
            let m = draft()?;
            let a = o.person(&t)?;
            m.obj("Recipients")?.call("Add", &[A::S(&a)])?;
            let _ = m.obj("Recipients")?.call("ResolveAll", &[]);
            (c.out)(format!("Empfänger: {a}"));
        }
    }
    Ok(None)
}

/// The model writes the mail; the user reads it before "Senden".
fn compose(
    m: &Obj,
    d: &mut Doc,
    about: &str,
    to: Option<&str>,
    answers: Option<&str>,
    subject: bool,
    c: &Ctx,
) -> Res<()> {
    (c.out)("… schreibe den Text".into());
    let mut task = format!(
        "Schreibe den Text einer {} auf Deutsch mit passender Anrede, ohne Grußformel und ohne Namen am Ende (die \
         Signatur steht schon da). Empfänger: {}. Anliegen des Absenders, in seinen Worten: {about}.",
        if answers.is_some() { "Antwort-Mail" } else { "Mail" },
        to.unwrap_or("unbekannt")
    );
    if let Some(a) = answers {
        task.push_str(&format!(
            " Die Mail, auf die geantwortet wird, als Material:\n<<<\n{a}\n>>>"
        ));
    }
    if subject {
        task.push_str(" Setze in die erste Zeile „Betreff: …“.");
    }
    let mut text = (c.think)(&task)?;
    if subject
        && let Some((first, rest)) = text.clone().split_once('\n')
        && let Some(s) = first.trim().strip_prefix("Betreff:")
    {
        m.set("Subject", A::S(s.trim()))?;
        text = rest.trim().to_string();
    }
    d.insert(&text.replace("\n\n", "\r\r").replace('\n', "\r"))?;
    (c.say)("Der Text steht. Ändere ihn, oder sag „senden“.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_as_they_are_heard() {
        assert_eq!(likeness("Firma", "firma"), 3);
        assert!(likeness("Beispiel", "Anna Beispiel") >= 1);
        assert!(likeness("Rechnung", "Rechnungen") >= 1);
        assert!(likeness("Büffel", "bueffel shop") >= 1);
        assert_eq!(likeness("Anna", "Tom"), 0);
        assert_eq!(likeness("Post", "Tom Beispiel"), 0);
        let l = ["Rechnungen", "Rechnungen alt", "Privat"].map(str::to_string);
        assert_eq!(pick("Rechnungen", &l, |s| vec![s.clone()]).unwrap(), "Rechnungen");
    }

    #[test]
    fn a_search_cannot_leave_its_quotes() {
        let f = filter("x' OR \"a\" LIKE '%");
        assert!(
            f.starts_with("@SQL=\"urn:schemas:httpmail:fromname\" LIKE '%x OR a LIKE%'"),
            "{f}"
        );
    }

    #[test]
    fn usual_folders() {
        for (n, k) in [
            ("Posteingang", 6),
            ("Gesendeten Elemente", 5),
            ("Papierkorb", 3),
            ("Entwürfe", 16),
            ("Spam", 23),
        ] {
            assert_eq!(kind(n), Some(k), "{n}");
        }
        assert_eq!(kind("Rechnungen"), None);
    }

    /// A mail there and back between two own accounts, sorted, deleted and
    /// brought back. Touches only what it made itself:
    /// `WINDIVE_MAIL_A=… WINDIVE_MAIL_B=… cargo test -- --ignored there_and_back`.
    #[test]
    #[ignore = "sends mail between two own accounts"]
    fn there_and_back() {
        let a = std::env::var("WINDIVE_MAIL_A").expect("WINDIVE_MAIL_A");
        let b = std::env::var("WINDIVE_MAIL_B").expect("WINDIVE_MAIL_B");
        let mark = format!("Windive-Test {}", std::process::id());
        let asked = std::cell::RefCell::new(Vec::<String>::new());
        let ask = |q: &str| {
            println!("? {}", q.replace('\n', " | "));
            asked.borrow_mut().push(q.to_string());
            // Nothing but the test's own mail.
            q.contains(&mark)
        };
        let c = Ctx {
            out: &|l| println!("{l}"),
            say: &|l| println!("» {l}"),
            ask: &ask,
            think: &|_| Ok("Hallo,\n\ndas ist die Antwort.".into()),
        };
        let step = |w: Mail| {
            let t = std::time::Instant::now();
            let r = run(w, &c);
            println!("  {} ms", t.elapsed().as_millis());
            r
        };
        let o = open().unwrap();
        // Account, recipient, subject, text.
        let mut s = step(Mail::New {
            to: Some(b.clone()),
            account: Some(a.clone()),
            subject: Some(mark.clone()),
            body: None,
        })
        .unwrap()
        .expect("a mail to write in");
        for u in [
            "Hallo zusammen",
            "Das ist fett an wichtig fett aus.",
            "Neuer Absatz",
            "Bis morgen.",
        ] {
            s.say(u, None, &c);
        }
        assert_eq!(s.say("Senden", None, &c), crate::dictation::Next::End);
        let q = asked.borrow().last().unwrap().clone();
        assert!(
            q.contains(&format!("Von: {a}")) && q.contains(&format!("An: {b}")),
            "{q}"
        );
        // It arrives in the other account.
        let store = o.account(&b).unwrap().obj.obj("DeliveryStore").unwrap();
        let inbox = special(&store, 6).unwrap();
        let start = std::time::Instant::now();
        let m = loop {
            let _ = o.ns.call("SendAndReceive", &[A::B(false)]);
            if let Some(m) = o.search(Some(&mark), std::slice::from_ref(&inbox), 1).pop() {
                break m;
            }
            assert!(start.elapsed().as_secs() < 90, "no mail after 90 s");
            std::thread::sleep(std::time::Duration::from_secs(3));
        };
        println!(
            "arrived after {:?}: {}",
            start.elapsed(),
            body(&m, 200).replace('\n', " | ")
        );
        assert!(m.text("HTMLBody").to_lowercase().contains("<b>"), "bold arrived");
        let this = Which::Newest(Some(mark.clone()));
        step(Mail::Folder {
            name: "Posteingang".into(),
            account: Some(b.clone()),
        })
        .unwrap();
        step(Mail::Read(this.clone())).unwrap();
        // Into a folder of the test's own and back.
        let own = inbox
            .obj("Folders")
            .unwrap()
            .call("Add", &[A::S(&mark)])
            .unwrap()
            .obj()
            .unwrap();
        let there = |f: &Obj| o.search(Some(&mark), std::slice::from_ref(f), 5).len();
        step(Mail::Move {
            which: this.clone(),
            folder: mark.clone(),
            account: Some(b.clone()),
        })
        .unwrap();
        assert_eq!((there(&inbox), there(&own)), (0, 1));
        step(Mail::Back).unwrap();
        assert_eq!((there(&inbox), there(&own)), (1, 0));
        step(Mail::Delete(this.clone())).unwrap();
        assert_eq!(there(&inbox), 0);
        let bin = special(&store, 3).unwrap();
        assert_eq!(there(&bin), 1);
        step(Mail::Back).unwrap();
        assert_eq!((there(&inbox), there(&bin)), (1, 0));
        // The answer goes out from the account the mail came to.
        let d = step(Mail::Reply {
            which: this.clone(),
            all: false,
            body: Some(Body::About("dass es passt".into())),
        })
        .unwrap()
        .expect("an answer to write in");
        drop(d);
        assert!(send_front(&c).unwrap());
        let q = asked.borrow().last().unwrap().clone();
        assert!(
            q.contains(&format!("Von: {b}")) && q.contains(&format!("An: {a}")),
            "{q}"
        );
        // Clean up: the test's mail and folder go to the deleted ones.
        step(Mail::Delete(this)).unwrap();
        own.call("Delete", &[]).unwrap();
        println!("no such account: {:?}", o.account("gibtsnicht").map(|a| a.address));
    }
}
