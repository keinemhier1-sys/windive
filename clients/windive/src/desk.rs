//! Letters, mails and chats: one thread of its own that holds the running
//! dictation and does what is asked in Word, Outlook and WhatsApp. One
//! thread, because their objects belong to the thread that got them, and
//! because spoken sentences must go in one after the other while the next
//! one is already being said.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;

use crate::dictation::{Ctx, Next, Session};
use crate::mail::{Chat, Mail};
use crate::word::Doc;
use crate::{audio, dictate, mail, task, ui};

#[derive(Debug, Clone, PartialEq)]
pub enum Wish {
    /// "Schreib mit": into the window in front.
    Dictate,
    Letter {
        to: Option<String>,
        about: Option<String>,
    },
    Mail(Mail),
    Chat(Chat),
}

enum Job {
    Do(Wish, Sender<()>),
    /// A recording and when it ended.
    Voice(Vec<u8>, Instant),
    Text(String),
    End,
}

static JOBS: Mutex<Option<Sender<Job>>> = Mutex::new(None);
static DICTATING: AtomicBool = AtomicBool::new(false);
/// Recordings that wait or are being worked on.
static WAITING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn dictating() -> bool {
    DICTATING.load(Relaxed)
}

fn post(j: Job) {
    let mut tx = JOBS.lock().unwrap_or_else(|e| e.into_inner());
    let mut j = Some(j);
    if let Some(t) = tx.as_ref() {
        match t.send(j.take().expect("a job")) {
            Ok(()) => return,
            Err(e) => j = Some(e.0),
        }
    }
    let (t, rx) = channel();
    std::thread::spawn(move || work(rx));
    let _ = t.send(j.expect("a job"));
    *tx = Some(t);
}

pub fn voice(pcm: Vec<u8>) {
    WAITING.fetch_add(1, Relaxed);
    post(Job::Voice(pcm, Instant::now()));
}

pub fn text(t: String) {
    post(Job::Text(t));
}

pub fn end() {
    post(Job::End);
}

/// What `text` asks for here, if anything.
pub fn wish(text: &str) -> Option<Wish> {
    let text = &mail::whats(text);
    if crate::quick::parse(text) == Some(crate::quick::Quick::DictateOn) {
        return Some(Wish::Dictate);
    }
    if let Some(w) = letter(text) {
        return Some(w);
    }
    let front = crate::press::front_window();
    let app = front.map(app_of).unwrap_or_default().to_lowercase();
    let whatsapp = app.contains("whatsapp") || front.is_some_and(|h| title_of(h) == "WhatsApp");
    // "Ja, senden" right after a message was left in its field.
    let whatsapp = whatsapp
        || app != "outlook" && dictate::message_order(text) == Some(dictate::Op::Send) && crate::whatsapp::recent();
    mail::chat(text, whatsapp)
        .map(Wish::Chat)
        .or_else(|| mail::parse(text, app == "outlook").map(Wish::Mail))
}

/// "Schreib einen Brief an die Stadtwerke, dass ich kündige".
fn letter(text: &str) -> Option<Wish> {
    let t = dictate::norm(text);
    let t = t.trim_start_matches("bitte ").trim_end_matches(" bitte");
    if [
        "diktat in word",
        "diktiere in word",
        "diktieren in word",
        "brief diktieren",
        "neues word dokument",
    ]
    .contains(&t)
    {
        return Some(Wish::Letter { to: None, about: None });
    }
    let head = [
        "schreib mir einen brief",
        "schreib einen brief",
        "schreibe einen brief",
        "schreibe mir einen brief",
        "neuer brief",
        "neuen brief",
        "schreib einen neuen brief",
        "schreibe einen neuen brief",
        "ich möchte einen brief schreiben",
        "ich will einen brief schreiben",
        "diktiere einen brief",
        "ich möchte einen brief diktieren",
        "brief schreiben",
        "lass uns einen brief schreiben",
        "wir schreiben einen brief",
    ]
    .iter()
    .find(|h| t.strip_prefix(**h).is_some_and(|r| r.is_empty() || r.starts_with(' ')))?;
    let rest = t[head.len()..].trim();
    if rest.is_empty() || rest == "in word" {
        return Some(Wish::Letter { to: None, about: None });
    }
    // The words as said, from the same place.
    let words: Vec<&str> = text
        .split_whitespace()
        .filter(|w| !dictate::norm(w).is_empty())
        .collect();
    let said = &words[words.len().saturating_sub(rest.split(' ').count())..];
    let keys: Vec<String> = said.iter().map(|w| dictate::norm(w)).collect();
    let about = keys
        .iter()
        .position(|k| ["dass", "wegen", "über", "in"].contains(&k.as_str()));
    let clean = |w: &[&str]| {
        w.join(" ")
            .trim_matches(|c: char| ".,:;".contains(c) || c == ' ')
            .to_string()
    };
    let to = (keys[0] == "an").then(|| clean(&said[1..about.unwrap_or(said.len())]));
    if to.is_none() && about != Some(0) {
        return None;
    }
    Some(Wish::Letter {
        to: to.filter(|t| !t.is_empty()),
        about: about.filter(|i| keys[*i] != "in").map(|i| clean(&said[i..])),
    })
}

/// Do it and wait until it is done.
pub fn run(w: Wish) {
    let (tx, rx) = channel();
    post(Job::Do(w, tx));
    let _ = rx.recv();
}

/// Recognized together only this close to each other and up to this long.
const JOIN_GAP: Duration = Duration::from_secs(4);
const JOIN_SECONDS: f64 = 20.0;

fn work(rx: Receiver<Job>) {
    crate::com::init();
    let out = |s: String| ui::line(s);
    let say = |t: &str| {
        if crate::settings::speak_on() {
            crate::speak::say(t);
        }
        ui::line(format!("» {t}"));
    };
    let c = Ctx {
        out: &out,
        say: &say,
        ask: &ui::ask_own,
        think: &ui::think,
    };
    let mut session: Option<Session> = None;
    let mut before: Option<(Vec<u8>, Instant)> = None;
    for job in rx {
        match job {
            Job::Do(w, done) => {
                if let Some(s) = begin(w, &c) {
                    session = Some(s);
                    before = None;
                }
                let _ = done.send(());
            }
            Job::Voice(pcm, ended) => {
                if let Some(s) = session.as_mut() {
                    let then = spoken(s, pcm, ended, &mut before, &c);
                    go_on(then, &mut session, &mut before, &c);
                }
                WAITING.fetch_sub(1, Relaxed);
            }
            Job::Text(t) => {
                if let Some(s) = session.as_mut() {
                    before = None;
                    let then = one(s, &t, None, &c);
                    go_on(then, &mut session, &mut before, &c);
                }
            }
            Job::End => finish(&mut session, &out),
        }
    }
}

/// What comes after an utterance: more of the same, the end, or the end
/// and something else.
enum Then {
    Go,
    End,
    Do(Wish),
}

fn go_on(then: Then, session: &mut Option<Session>, before: &mut Option<(Vec<u8>, Instant)>, c: &Ctx) {
    match then {
        Then::Go => {}
        Then::End => finish(session, c.out),
        Then::Do(w) => {
            finish(session, c.out);
            *before = None;
            *session = begin(w, c);
        }
    }
}

/// Does it; a session when the user should dictate now.
fn begin(w: Wish, c: &Ctx) -> Option<Session> {
    match wanted(w, c) {
        Ok(s) => {
            let s = s?;
            (c.out)(format!(
                "✎ Diktat in {}: einfach sprechen. {} „Diktat Ende“ hört auf.",
                s.place(),
                if s.place() == "WhatsApp" {
                    "„Nachricht senden“, „Nachricht löschen“, „streich das“, „ersetze … durch …“;"
                } else {
                    "„Neuer Absatz“, „fett an“, „streich das“, „ersetze … durch …“;"
                }
            ));
            DICTATING.store(true, Relaxed);
            ui::dictation_began();
            Some(s)
        }
        Err(e) => {
            (c.say)(&e);
            None
        }
    }
}

/// A request for something else in the middle of a dictation: "Öffne den
/// WhatsApp-Chat mit Anna" was typed into the open chat as text
/// (22.12.2026). Only what orders by its first word and names the place;
/// everything else is the user's text.
fn aside(text: &str) -> Option<Wish> {
    let text = &mail::whats(text);
    let t = dictate::norm(&task::tidy(text));
    let mut w = t.split(' ');
    let first = w.next()?;
    let shows = ["öffne", "zeig", "zeige"].contains(&first);
    let writes = ["schreib", "schreibe", "schick", "schicke", "sende", "neue"].contains(&first);
    let reads = ["lies", "lese"].contains(&first);
    if !(shows || writes || reads) || w.any(|w| w == "sie") {
        return None;
    }
    if t.contains("whatsapp") || first.starts_with("schreib") && t.contains(" nachricht an ") {
        return mail::chat(text, false).map(Wish::Chat);
    }
    match mail::parse(text, false)? {
        m @ Mail::New { .. } if writes => Some(Wish::Mail(m)),
        m @ (Mail::Folder { .. } | Mail::Open(_)) if shows => Some(Wish::Mail(m)),
        _ => None,
    }
}

fn finish(s: &mut Option<Session>, out: &dyn Fn(String)) {
    if let Some(s) = s.take() {
        if let Some(t) = s.chat_text() {
            crate::whatsapp::left(t);
        }
        DICTATING.store(false, Relaxed);
        // SAFETY: plain system sound.
        unsafe {
            let _ =
                windows::Win32::System::Diagnostics::Debug::MessageBeep(windows::Win32::UI::WindowsAndMessaging::MB_OK);
        }
        out("Diktat beendet.".into());
        ui::dictation_ended();
    }
}

fn spoken(s: &mut Session, pcm: Vec<u8>, ended: Instant, before: &mut Option<(Vec<u8>, Instant)>, c: &Ctx) -> Then {
    let text = match ui::hear(&pcm, false) {
        Ok(t) => t,
        Err(e) => {
            (c.out)(e);
            return Then::Go;
        }
    };
    if !task::plausible_speech(&text) {
        return Then::Go;
    }
    // Together with the words right before, when it is cheap: a thinking
    // pause is no full stop, and more words around a word help to hear it.
    let began = ended
        .checked_sub(Duration::from_secs_f64(audio::seconds(pcm.len()) as f64))
        .unwrap_or(ended);
    let joined = before
        .as_ref()
        .filter(|(p, at)| {
            s.can_join(&text)
                && ui::hears_here()
                && began.saturating_duration_since(*at) < JOIN_GAP
                && audio::seconds(p.len() + pcm.len()) as f64 <= JOIN_SECONDS
        })
        .map(|(p, _)| [&p[..], &pcm[..]].concat());
    let whole = joined.as_ref().and_then(|j| ui::hear(j, false).ok());
    // Something got lost on the way: better the single sentence.
    let whole = whole.filter(|w| w.split_whitespace().count() > text.split_whitespace().count());
    let next = one(s, &text, whole.as_deref(), c);
    *before = Some((if whole.is_some() { joined.unwrap_or(pcm) } else { pcm }, ended));
    next
}

fn one(s: &mut Session, text: &str, whole: Option<&str>, c: &Ctx) -> Then {
    // About the mail itself, not its words.
    if s.is_mail()
        && let Some(m) = mail::parse(text, true)
        && matches!(m, Mail::To(_) | Mail::Account(_) | Mail::Attach(_))
    {
        (c.out)(format!("> {text}"));
        if let Err(e) = crate::outlook::run(m, c) {
            (c.say)(&e);
        }
        return Then::Go;
    }
    if s.order(text).is_none()
        && let Some(w) = aside(text)
    {
        (c.out)(format!("> {text}"));
        return Then::Do(w);
    }
    match s.say(text, whole, c) {
        Next::Go => Then::Go,
        Next::End => Then::End,
    }
}

fn wanted(w: Wish, c: &Ctx) -> Result<Option<Session>, String> {
    match w {
        Wish::Dictate => {
            let h = crate::press::front_window().ok_or("Es ist kein Fenster offen, in das ich schreiben kann.")?;
            to_front(h);
            Ok(Some(Session::new(h)))
        }
        Wish::Letter { to, about } => {
            let mut d = Doc::new_letter(to.as_deref())?;
            to_front(HWND(d.top as *mut _));
            if let Some(a) = about {
                (c.out)("… schreibe den Brief".into());
                let t = (c.think)(&format!(
                    "Schreibe einen Brief auf Deutsch: Anrede, Text, zum Schluss „Mit freundlichen Grüßen“ ohne Namen. \
                     Keine Anschrift, kein Datum. Fehlende Angaben als […]. Empfänger: {}. Anliegen des Absenders, in \
                     seinen Worten: {a}",
                    to.as_deref().unwrap_or("unbekannt")
                ))?;
                for (i, p) in t.split('\n').map(str::trim).filter(|p| !p.is_empty()).enumerate() {
                    if i > 0 {
                        d.paragraph_break()?;
                    }
                    d.insert(p)?;
                }
                (c.say)("Der Brief steht. Sag, was ich ändern soll.");
            }
            Ok(Some(Session::in_doc(d)))
        }
        Wish::Mail(m) => crate::outlook::run(m, c),
        Wish::Chat(m) => Ok(crate::whatsapp::run(m, c)?.map(Session::new)),
    }
}

/// The program a window belongs to ("WINWORD").
pub fn app_of(h: HWND) -> String {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    // SAFETY: plain queries with sized buffers; the handle is closed.
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut b = [0u16; 512];
        let mut n = b.len() as u32;
        let ok =
            QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, windows::core::PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        let path = if ok {
            String::from_utf16_lossy(&b[..n as usize])
        } else {
            String::new()
        };
        std::path::Path::new(&path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

pub fn title_of(h: HWND) -> String {
    let mut b = [0u16; 256];
    // SAFETY: a sized buffer.
    let n = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// Bring a window to the front; Windows allows that only to the thread the
/// user works with, so ours joins it for the moment. True: it is there.
pub fn to_front(h: HWND) -> bool {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, SW_RESTORE, SetForegroundWindow,
        ShowWindow,
    };
    // SAFETY: plain window calls; the threads part again.
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        for i in 0..8 {
            if GetForegroundWindow() == h {
                return true;
            }
            let me = GetCurrentThreadId();
            let them = GetWindowThreadProcessId(GetForegroundWindow(), None);
            let joined = i > 0 && them != 0 && them != me && AttachThreadInput(me, them, true).as_bool();
            let _ = SetForegroundWindow(h);
            let _ = BringWindowToTop(h);
            if joined {
                let _ = AttachThreadInput(me, them, false);
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        GetForegroundWindow() == h
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_request_ends_the_dictation() {
        for t in [
            "Öffne den WhatsApp-Chat mit Anna Beispiel.",
            "Okay, schreib Tom eine WhatsApp.",
            "Schreib Anna auf WhatsApp: Bin da!",
            "Schreibe eine Nachricht an Anna.",
            "Lies die letzte WhatsApp von Anna vor.",
            "Schreib eine neue Mail an Anna.",
            "Öffne den Posteingang.",
        ] {
            assert!(aside(t).is_some(), "{t}");
        }
        for t in [
            "Ich habe dir auf WhatsApp geschrieben.",
            "Schreiben Sie mir bitte eine Mail.",
            "Schicken Sie mir das per WhatsApp.",
            "Schreib mir, wenn du da bist.",
            "Öffne bitte das Fenster, wenn du heimkommst.",
            "Lies dir das bitte in Ruhe durch.",
            "Neue Zeile",
            "Neuer Absatz",
            "Löschen",
            "Senden",
        ] {
            assert!(aside(t).is_none(), "{t}");
        }
    }

    #[test]
    fn letters() {
        let l = |to: Option<&str>, about: Option<&str>| {
            Some(Wish::Letter {
                to: to.map(str::to_string),
                about: about.map(str::to_string),
            })
        };
        assert_eq!(letter("Neuer Brief."), l(None, None));
        assert_eq!(
            letter("Schreib einen Brief an die Stadtwerke Beispiel"),
            l(Some("die Stadtwerke Beispiel"), None)
        );
        assert_eq!(letter("Schreib bitte einen Brief"), None, "left to the usual way");
        assert_eq!(
            letter("Schreibe einen Brief an die Bank, dass ich das Konto kündige."),
            l(Some("die Bank"), Some("dass ich das Konto kündige"))
        );
        assert_eq!(letter("Brief ausdrucken"), None);
    }

    fn voice_of(text: &str, i: usize) -> Vec<u8> {
        let p = std::env::temp_dir().join(format!("windive-say-{}-{i}.wav", std::process::id()));
        crate::speak::to_file(text, &p).unwrap();
        let wav = std::fs::read(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        // The pre-roll and the pause around it, as the microphone has them.
        let mut pcm = vec![0; 19_200];
        pcm.extend_from_slice(&wav[44..]);
        pcm.extend(std::iter::repeat_n(0, 33_600));
        pcm
    }

    /// Spoken by a voice, heard by the recognizer, written into Word:
    /// `cargo test -- --ignored spoken_letter`.
    #[test]
    #[ignore = "needs the speech model and starts Word"]
    fn spoken_letter() {
        let said = [
            "Sehr geehrte Frau Beispiel",
            "wir bedanken uns für Ihre Anfrage vom",
            "fünften Dezember und schicken Ihnen heute unser Angebot.",
            "Neuer Absatz",
            "Die Lieferung dauert fett an zwei Wochen fett aus nach Eingang der Bestellung.",
            "Ersetze zwei Wochen durch drei Wochen",
            "Letztes Wort unterstreichen",
            "Neuer Absatz",
            "Das hier ist ein falscher Satz.",
            "Streich das",
            "Haben Sie noch Fragen Fragezeichen",
            "Mit freundlichen Grüßen",
            "Alex Muster",
        ];
        let sound: Vec<Vec<u8>> = said.iter().enumerate().map(|(i, t)| voice_of(t, i)).collect();
        let _ = ui::hear(&sound[0], false).unwrap(); // the model loads
        let (app, doc) = Doc::on_new_instance();
        let mut s = Session::in_doc(doc);
        let c = Ctx {
            out: &|l| println!("{l}"),
            say: &|l| println!("» {l}"),
            ask: &|_| false,
            think: &|_| Err("none".into()),
        };
        let mut before = None;
        let mut ended = Instant::now();
        for p in sound {
            ended += Duration::from_secs_f64(audio::seconds(p.len()));
            let t = Instant::now();
            spoken(&mut s, p, ended, &mut before, &c);
            println!("   {} ms", t.elapsed().as_millis());
        }
        println!("----\n{}\n----", s.whole().replace('\r', "\n"));
        s.close_unsaved();
        let _ = app.call("Quit", &[crate::com::A::B(false)]);
        crate::localstt::stop();
    }

    /// With the keyboard into Notepad.
    #[test]
    #[ignore = "types into Notepad on this desktop"]
    fn into_notepad() {
        let p = std::env::temp_dir().join(format!("windive-test-{}.txt", std::process::id()));
        std::fs::write(&p, "").unwrap();
        let name = p.file_stem().unwrap().to_string_lossy().into_owned();
        std::process::Command::new("notepad.exe").arg(&p).spawn().unwrap();
        let find = || {
            use windows::Win32::UI::WindowsAndMessaging::{GW_HWNDNEXT, GetTopWindow, GetWindow};
            // SAFETY: plain walk over the z-order.
            unsafe {
                let mut h = GetTopWindow(None).ok()?;
                loop {
                    if title_of(h).contains(&name) {
                        return Some(h);
                    }
                    h = GetWindow(h, GW_HWNDNEXT).ok()?;
                }
            }
        };
        let h = (0..50)
            .find_map(|_| {
                std::thread::sleep(Duration::from_millis(100));
                find()
            })
            .expect("Notepad");
        assert!(to_front(h), "in front");
        std::thread::sleep(Duration::from_millis(600));
        crate::com::init();
        let c = Ctx {
            out: &|l| println!("{l}"),
            say: &|l| println!("» {l}"),
            ask: &|_| false,
            think: &|_| Err("none".into()),
        };
        let mut s = Session::new(h);
        for (t, w) in [
            ("Hallo Anna, wir kommen am", None),
            ("Montag.", Some("Hallo Anna, wir kommen am Montag.")),
            ("Ersetze Montag durch Dienstag", None),
            ("Neue Zeile", None),
            ("das ist falsch", None),
            ("Streich das", None),
            ("Bis dann.", None),
            ("Schreib dann in Großbuchstaben", None),
        ] {
            s.say(t, w, &c);
        }
        std::thread::sleep(Duration::from_millis(300));
        let got = crate::press::text_before_caret();
        crate::act::combo(&[crate::act::VK_CONTROL, b'S' as u16]);
        std::thread::sleep(Duration::from_millis(500));
        crate::act::combo(&[crate::act::VK_CONTROL, b'W' as u16]);
        let file = std::fs::read_to_string(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        println!("{got:?}\n{file:?}");
        assert_eq!(
            file.replace("\r\n", "\n"),
            "Hallo Anna, wir kommen am Dienstag.\nBis DANN."
        );
        assert!(got.unwrap().ends_with("Bis DANN."));
    }
}
