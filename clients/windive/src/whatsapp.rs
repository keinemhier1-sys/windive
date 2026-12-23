//! WhatsApp for Windows through UI Automation: find the chat, check that it
//! is the right one, write, and send after a yes.

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::core::BSTR;

use crate::act;
use crate::com::Res;
use crate::dictate::norm;
use crate::dictation::{Ctx, short};
use crate::mail::Chat;

/// What Windive itself wrote into a field and did not send: a new message
/// takes its place without asking.
static LEFT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
/// When Windive last did something here.
static USED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

pub fn left(text: String) {
    *LEFT.lock().unwrap_or_else(|e| e.into_inner()) = Some(text);
}

/// Within the last minutes: then "senden" means the message here.
pub fn recent() -> bool {
    USED.lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(300))
}

struct App {
    uia: IUIAutomation,
    root: IUIAutomationElement,
    frame: HWND,
    page: HWND,
}

fn wait<T>(ms: u64, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let t = std::time::Instant::now();
    loop {
        if let Some(x) = f() {
            return Some(x);
        }
        if t.elapsed() > std::time::Duration::from_millis(ms) {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
}

/// (the frame, the page in it): both are called "WhatsApp", and only the
/// page has the controls.
fn window() -> Option<(HWND, HWND)> {
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindowVisible};
    use windows::core::w;
    // SAFETY: plain queries by class and title.
    unsafe {
        let page = FindWindowW(w!("Chrome_WidgetWin_1"), w!("WhatsApp")).ok()?;
        let frame = FindWindowW(w!("WinUIDesktopWin32WindowClass"), w!("WhatsApp")).unwrap_or(page);
        // Closed, WhatsApp stays there unseen and has to be opened again.
        (IsWindowVisible(frame).as_bool() && IsWindowVisible(page).as_bool()).then_some((frame, page))
    }
}

fn open() -> Res<App> {
    let (frame, page) = match window() {
        Some(h) => h,
        None => {
            crate::ui::open_app("WhatsApp")?;
            wait(15_000, window).ok_or("WhatsApp ging nicht auf.")?
        }
    };
    let uia = crate::press::automation().ok_or("Die Bedienungshilfen von Windows antworten nicht.")?;
    // SAFETY: a live window.
    let root = unsafe { uia.ElementFromHandle(page) }.map_err(|e| e.message())?;
    let w = App { uia, root, frame, page };
    w.front()?;
    Ok(w)
}

impl App {
    /// The page is a window of its own: with only the frame in front, keys
    /// go nowhere; with neither, they go into someone else's window.
    fn front(&self) -> Res<()> {
        if !self.in_front() {
            crate::desk::to_front(self.frame);
            crate::desk::to_front(self.page);
        }
        if self.in_front() {
            Ok(())
        } else {
            Err("WhatsApp kommt gerade nicht nach vorn. Ich tippe nichts.".into())
        }
    }

    fn in_front(&self) -> bool {
        // SAFETY: plain query.
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() == self.page }
    }

    /// Ready for keys: the page in front and the caret in `e`.
    fn focus(&self, e: &IUIAutomationElement) -> Res<()> {
        self.front()?;
        focus(e)?;
        self.front()
    }

    fn all(&self, kind: UIA_CONTROLTYPE_ID) -> Vec<(String, IUIAutomationElement)> {
        // SAFETY: UIA calls on this thread's client; results are checked.
        unsafe {
            let Ok(c) = self
                .uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind.0))
            else {
                return Vec::new();
            };
            let Ok(l) = self.root.FindAll(TreeScope_Descendants, &c) else {
                return Vec::new();
            };
            (0..l.Length().unwrap_or(0))
                .filter_map(|i| l.GetElement(i).ok())
                .map(|e| (e.CurrentName().map(|n| n.to_string()).unwrap_or_default(), e))
                .collect()
        }
    }

    /// Its name goes once it has been used: then it is the field that is
    /// nobody's message field.
    fn search_box(&self) -> Option<IUIAutomationElement> {
        let mut all = self.all(UIA_EditControlTypeId);
        all.retain(|(n, _)| recipient(n).is_none());
        let named = all
            .iter()
            .position(|(n, _)| norm(n).starts_with("such") || norm(n).starts_with("search"));
        let i = named.or_else(|| all.iter().position(|(n, _)| n.trim().is_empty()))?;
        Some(all.swap_remove(i).1)
    }

    /// The message field and whose chat it belongs to.
    fn field(&self) -> Option<(String, IUIAutomationElement)> {
        self.all(UIA_EditControlTypeId).into_iter().find_map(|(n, e)| {
            let who = recipient(&n)?;
            Some((who, e))
        })
    }

    fn rows(&self) -> Vec<(String, IUIAutomationElement)> {
        self.all(UIA_DataItemControlTypeId)
            .into_iter()
            .filter(|(n, _)| !n.trim().is_empty())
            .collect()
    }

    /// The messages in view, oldest first. Their rows stand beside the list
    /// of chats, over the message field, and only the page's text has the words.
    fn messages(&self, field: &IUIAutomationElement) -> Vec<Message> {
        // SAFETY: UIA calls on live elements; results are checked.
        unsafe {
            let Some(page) = self.all(UIA_DocumentControlTypeId).into_iter().find_map(|(_, d)| {
                d.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                    .ok()
            }) else {
                return Vec::new();
            };
            let Ok(f) = field.CurrentBoundingRectangle() else {
                return Vec::new();
            };
            self.all(UIA_DataItemControlTypeId)
                .into_iter()
                .filter(|(_, e)| {
                    e.CurrentBoundingRectangle()
                        .is_ok_and(|r| r.right > r.left && (r.left + r.right) / 2 > f.left)
                })
                .filter_map(|(_, e)| page.RangeFromChild(&e).and_then(|r| r.GetText(4000)).ok())
                .filter_map(|t| Message::of(&t.to_string()))
                .collect()
        }
    }

    /// Opens the chat with `said`; returns the name WhatsApp shows.
    fn chat(&self, said: &str) -> Res<(String, IUIAutomationElement)> {
        if let Some((n, e)) = self.field()
            && (same_person(said, &n) == 4 || sound(said) == sound(&n))
        {
            return Ok((n, e));
        }
        self.look_for(said)
    }

    /// "an Tom na du Schelm?": the recognizer sets no mark between name
    /// and text. The longest beginning that is a chat is the name; the rest
    /// is text when it is clearly more than a surname.
    fn name_and_text(&self, said: &str) -> Option<(String, String)> {
        let words: Vec<&str> = said.split_whitespace().collect();
        if words.len() < 2 || self.field().is_some_and(|f| same_person(said, &f.0) > 1) {
            return None;
        }
        let find = wait(6_000, || self.search_box())?;
        self.fill(&find, words[0]).ok()?;
        std::thread::sleep(std::time::Duration::from_millis(500));
        let k = wait(2_000, || {
            let rows = self.rows();
            (1..=words.len())
                .rev()
                .find(|k| rows.iter().any(|(n, _)| same_person(&words[..*k].join(" "), n) > 1))
        })?;
        let _ = self.fill(&find, "");
        split_said(&words, k)
    }

    fn look_for(&self, said: &str) -> Res<(String, IUIAutomationElement)> {
        let find = wait(6_000, || self.search_box()).ok_or("Das Suchfeld von WhatsApp ist nicht zu finden.")?;
        let before = self.field().map(|f| f.0);
        // Heard, a name may come in pieces ("Sonnen Blumen" for
        // "Sonnenblumen"): then the search wants it whole, or just its start.
        let mut hits = Vec::new();
        for (i, q) in queries(said).iter().enumerate() {
            self.fill(&find, q)?;
            std::thread::sleep(std::time::Duration::from_millis(500));
            let found = wait(if i == 0 { 2_500 } else { 1_500 }, || {
                let l: Vec<_> = self
                    .rows()
                    .into_iter()
                    .filter(|(n, _)| same_person(said, n) > 0)
                    .collect();
                (!l.is_empty()).then_some(l)
            });
            if let Some(l) = found {
                hits = l;
                break;
            }
        }
        if hits.is_empty() {
            self.fill(&find, "")?;
            return Err(format!("In WhatsApp finde ich „{said}“ nicht."));
        }
        let best = hits.iter().map(|(n, _)| same_person(said, n)).max().unwrap_or(0);
        hits.retain(|(n, _)| same_person(said, n) == best);
        // The list may still be moving: a click then lands beside the row,
        // or on another. Look again and press again.
        let mut got = None;
        for turn in 0..3 {
            if turn > 0 {
                hits = self.rows();
                hits.retain(|(n, _)| same_person(said, n) == best);
            }
            if hits.is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(300));
                continue;
            }
            press(&hits.remove(0).1);
            got = wait(1_500, || self.field().filter(|(n, _)| same_person(said, n) > 0));
            if got.is_some() {
                break;
            }
        }
        // Another chat than asked for: named below.
        let got = got.or_else(|| self.field().filter(|(n, _)| before.as_deref() != Some(n)));
        // An empty search shows the whole list again.
        if let Some(f) = self.search_box() {
            let _ = self.fill(&f, "");
        }
        let (n, _) = got.ok_or("Der Chat ging nicht auf.")?;
        // The one check that counts: whose field it is.
        if same_person(said, &n) == 0 {
            return Err(format!(
                "Geöffnet hat sich der Chat mit „{n}“, nicht „{said}“. Ich schreibe nichts."
            ));
        }
        self.field().ok_or_else(|| "Der Chat ging nicht auf.".into())
    }

    /// Asks, and sends what stands in the field of the chat with `n`.
    fn send(&self, n: &str, text: &str, c: &Ctx) -> Res<bool> {
        if !(c.ask)(&format!("An {n} senden?\n{}", short(text))) {
            (c.out)(format!("» Nicht gesendet. Der Text steht bei {n} im Feld."));
            left(text.to_string());
            return Ok(false);
        }
        // The question took the focus: back, and still the same chat?
        self.front()?;
        let (now, e) = self.field().ok_or("Der Chat ist nicht mehr offen, nicht gesendet.")?;
        if now != n {
            return Err(format!("Offen ist jetzt der Chat mit {now}, nicht gesendet."));
        }
        self.focus(&e)?;
        if !landed(text, &typed(&e)) {
            return Err(format!(
                "Bei {n} steht inzwischen etwas anderes im Feld, nicht gesendet."
            ));
        }
        act::key(act::VK_RETURN, 1);
        if wait(3_000, || (!landed(text, &typed(&e))).then_some(())).is_none() {
            return Err("Der Text steht noch im Feld, er ging wohl nicht raus.".into());
        }
        (c.out)(format!("💬 An {n} gesendet."));
        Ok(true)
    }

    /// Empties the message field `e` of the chat with `n`.
    fn clear(&self, n: &str, e: &IUIAutomationElement) -> Res<()> {
        let empty = || typed(e).is_empty() || is_hint(&typed(e));
        if empty() {
            return Ok(());
        }
        self.fill(e, "")?;
        wait(1_500, || empty().then_some(())).ok_or(format!("Der Text bei {n} ließ sich nicht löschen."))
    }

    fn fill(&self, e: &IUIAutomationElement, t: &str) -> Res<()> {
        self.focus(e)?;
        act::combo(&[act::VK_CONTROL, b'A' as u16]);
        act::key(0x08, 1);
        act::type_text(t);
        Ok(())
    }
}

#[derive(Debug, PartialEq)]
struct Message {
    from: String,
    at: String,
    text: String,
}

impl Message {
    /// "Anna:⏎Bin da!⏎16:08⏎", pictures and buttons as U+FFFC.
    fn of(raw: &str) -> Option<Message> {
        let is_time = |l: &str| {
            l.split_once(':').is_some_and(|(h, m)| {
                (1..=2).contains(&h.len()) && m.len() == 2 && h.chars().chain(m.chars()).all(|c| c.is_ascii_digit())
            })
        };
        let plain = raw.replace('\u{fffc}', "\n").replace('\r', "\n");
        let mut l: Vec<&str> = plain.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        // Without a sender it is a date or a notice of WhatsApp's.
        let from = l.first()?.strip_suffix(':')?.to_string();
        l.remove(0);
        // The time stands last; one in the message itself stays.
        let at = l
            .iter()
            .rposition(|x| is_time(x))
            .map(|i| l.remove(i).to_string())
            .unwrap_or_default();
        Some(Message {
            from,
            at,
            text: l.join(" "),
        })
    }

    fn mine(&self) -> bool {
        matches!(norm(&self.from).as_str(), "du" | "you")
    }

    fn spoken(&self, chat: &str) -> String {
        let who = if self.mine() {
            format!("Zuletzt von dir an {chat}")
        } else {
            format!("Zuletzt von {}", self.from)
        };
        let at = if self.at.is_empty() {
            String::new()
        } else {
            format!(" um {}", self.at)
        };
        if self.text.is_empty() {
            format!("{who}{at}: eine Nachricht ohne Text.")
        } else {
            format!("{who}{at}: {}", short(&self.text))
        }
    }
}

fn focus(e: &IUIAutomationElement) -> Res<()> {
    // SAFETY: a live element.
    unsafe { e.SetFocus() }.map_err(|e| e.message())?;
    let ok = wait(1_200, || {
        // SAFETY: a live element.
        unsafe { e.CurrentHasKeyboardFocus() }.ok().filter(|b| b.as_bool())
    });
    ok.map(|_| ())
        .ok_or_else(|| "WhatsApp nimmt gerade keine Eingabe an.".into())
}

fn press(e: &IUIAutomationElement) {
    // SAFETY: UIA calls on a live element.
    unsafe {
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            && p.Invoke().is_ok()
        {
            return;
        }
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId) {
            let _ = p.ScrollIntoView();
        }
        if let Ok(r) = e.CurrentBoundingRectangle() {
            act::click_at((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        }
    }
}

/// "Nachricht an Anna schreiben" → "Anna"
fn recipient(field: &str) -> Option<String> {
    let f = field.trim();
    for (a, b) in [
        ("Nachricht an ", " schreiben"),
        ("Schreibe eine Nachricht an ", ""),
        ("Schreib eine Nachricht an ", ""),
        ("Gib eine Nachricht an ", " ein"),
        ("Type a message to ", ""),
        ("Type to ", ""),
        ("Nachricht an Gruppe ", " schreiben"),
    ] {
        if let Some(r) = f.strip_prefix(a) {
            let r = r.trim_end_matches(['.', '…']);
            return Some(
                r.strip_suffix(b)
                    .unwrap_or(r)
                    .trim_start_matches("Gruppe ")
                    .trim()
                    .to_string(),
            );
        }
    }
    None
}

fn split_said(words: &[&str], k: usize) -> Option<(String, String)> {
    let rest = words.get(k..).filter(|r| !r.is_empty())?;
    let small = rest[0].chars().next().is_some_and(char::is_lowercase);
    if rest.len() < 2 && !small || ["von", "van", "de"].contains(&rest[0]) {
        return None;
    }
    let text = rest.join(" ");
    let text = [" ?", " !", " .", " ,"].iter().fold(text, |t, m| t.replace(m, &m[1..]));
    Some((words[..k].join(" "), text))
}

/// What to type into the search, one after the other.
fn queries(said: &str) -> Vec<String> {
    let n = norm(said);
    let whole = n.replace(' ', "");
    let first = n.split(' ').next().unwrap_or_default().to_string();
    let start: String = whole.chars().take(4).collect();
    let mut l = vec![said.trim().to_string()];
    for q in [whole, first, start] {
        if q.chars().count() >= 3 && !l.iter().any(|x| norm(x) == q) {
            l.push(q);
        }
    }
    l
}

/// A name as it sounds: without spaces, and spellings nobody hears alike.
fn sound(name: &str) -> String {
    let mut t = norm(name).replace(' ', "");
    for (a, b) in [
        ("y", "i"),
        ("ph", "f"),
        ("ck", "k"),
        ("tz", "z"),
        ("th", "t"),
        ("ie", "i"),
        ("ae", "e"),
        ("ä", "e"),
        ("oe", "ö"),
        ("ue", "ü"),
        ("c", "k"),
        ("ß", "s"),
    ] {
        t = t.replace(a, b);
    }
    let mut l: Vec<char> = t.chars().collect();
    l.dedup();
    l.into_iter().collect()
}

/// 4: that is the name; 3: every said word is in it; 2: it sounds the same;
/// 1: nearly the same; 0: someone else. `shown` may go on ("Anna Beispiel
/// 14:05"); the question before sending names the full one.
fn same_person(said: &str, shown: &str) -> u8 {
    let (a, b) = (norm(said), norm(shown));
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    if a == b {
        return 4;
    }
    let words: Vec<&str> = b.split(' ').collect();
    let mut at = 0;
    let all = a.split(' ').all(|w| {
        // From the front of the name, not somewhere in a message.
        let i = words[at..].iter().position(|h| *h == w).filter(|i| at + i <= 3);
        at += i.map_or(0, |i| i + 1);
        i.is_some()
    });
    if all {
        return 3;
    }
    let want = sound(said);
    let far = (1..=words.len().min(4))
        .map(|k| crate::dictate::distance(&want, &sound(&words[..k].join(" "))))
        .min()
        .unwrap_or(usize::MAX);
    match far {
        0 => 2,
        // Short names differ by one letter and are two people.
        d if d <= want.chars().count() / 8 => 1,
        _ => 0,
    }
}

/// What the message field holds now.
fn typed(e: &IUIAutomationElement) -> String {
    // SAFETY: UIA calls on a live element.
    unsafe {
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            && let Ok(t) = p.DocumentRange().and_then(|r| r.GetText(4000))
        {
            return t.to_string().trim().to_string();
        }
        e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .and_then(|p| p.CurrentValue())
            .unwrap_or(BSTR::new())
            .to_string()
            .trim()
            .to_string()
    }
}

/// The same once it stands still: the last words may still be on their way
/// into the field. Empty for the grey hint.
fn settled(e: &IUIAutomationElement) -> String {
    let mut text = typed(e);
    let _ = wait(3_000, || {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let now = typed(e);
        let still = now == text;
        text = now;
        still.then_some(())
    });
    if is_hint(&text) { String::new() } else { text }
}

/// Whether the field holds the message. WhatsApp turns ":)" into a picture
/// and breaks lines its own way, so letters count, and nearly all of them.
fn landed(text: &str, field: &str) -> bool {
    let bare = |t: &str| -> Vec<char> { t.chars().filter(|c| c.is_alphanumeric()).collect() };
    let (want, got) = (bare(text), bare(field));
    if want.is_empty() {
        return !field.trim().is_empty() && !is_hint(field);
    }
    let n = want.len().min(8);
    got.len() * 10 >= want.len() * 9 && got.len() <= want.len() + 2 && got[..n.min(got.len())] == want[..n]
}

/// Does it; true when the user should dictate into the chat now.
pub fn run(what: Chat, c: &Ctx) -> Res<Option<HWND>> {
    let r = run_it(what, c);
    *USED.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now());
    r
}

fn run_it(what: Chat, c: &Ctx) -> Res<Option<HWND>> {
    let w = open()?;
    let there = |to: Option<String>| match to {
        Some(to) => w.chat(&to),
        None => w.field().ok_or("In WhatsApp ist kein Chat offen.".into()),
    };
    let what = match what {
        Chat::Open { to, dictate: true } => match w.name_and_text(&to) {
            Some((to, text)) => Chat::Write { to, text },
            None => Chat::Open { to, dictate: true },
        },
        other => other,
    };
    match what {
        Chat::Open { to, dictate } => {
            let (n, e) = w.chat(&to)?;
            w.focus(&e)?;
            (c.out)(format!("💬 Chat mit {n}."));
            return Ok(dictate.then_some(w.page));
        }
        Chat::Write { to, text } => {
            let text = if text.starts_with("dass ") || text.starts_with("ob ") {
                (c.think)(&format!(
                    "Schreibe eine kurze, natürliche Chat-Nachricht auf Deutsch, in Ich-Form des Absenders, ohne \
                     Anrede und Gruß. Inhalt in seinen Worten: {text}"
                ))?
            } else {
                crate::dictate::capital(&text)
            };
            let (n, e) = w.chat(&to)?;
            let before = settled(&e);
            if landed(&text, &before) {
                w.send(&n, &before, c)?;
                return Ok(None);
            }
            if !before.is_empty() {
                let own = LEFT.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if !own.is_some_and(|t| landed(&t, &before))
                    && !(c.ask)(&format!(
                        "Bei {n} steht noch etwas im Feld. Soll ich es ersetzen?\n{}",
                        short(&before)
                    ))
                {
                    (c.out)(format!("» Den Text bei {n} lasse ich stehen."));
                    return Ok(None);
                }
                w.clear(&n, &e)?;
            }
            w.focus(&e)?;
            for (i, l) in text.lines().enumerate() {
                if i > 0 {
                    act::combo(&[0x10, act::VK_RETURN]);
                }
                act::type_text(l);
            }
            // Asked only about what is really there.
            if wait(2_000, || landed(&text, &typed(&e)).then_some(())).is_none() {
                return Err(format!(
                    "Der Text ist bei {n} nicht richtig im Feld angekommen. Ich sende nichts."
                ));
            }
            w.send(&n, &text, c)?;
        }
        Chat::Send(to) => {
            let named = to.is_some();
            let (n, e) = there(to)?;
            let text = settled(&e);
            if text.is_empty() {
                if !named {
                    return Err(format!("Bei {n} steht nichts im Feld."));
                }
                w.focus(&e)?;
                (c.say)(&format!("Bei {n} steht noch nichts im Feld. Was soll ich schreiben?"));
                return Ok(Some(w.page));
            }
            w.send(&n, &text, c)?;
        }
        Chat::Clear(to) => {
            let (n, e) = there(to)?;
            w.clear(&n, &e)?;
            (c.out)(format!("🗑 Der Text bei {n} ist gelöscht."));
        }
        Chat::Read(from) => {
            let (n, e) = w.chat(&from)?;
            let l = wait(3_000, || Some(w.messages(&e)).filter(|l| !l.is_empty())).unwrap_or_default();
            // "von Anna": what she wrote; one's own only if there is nothing else.
            match l.iter().rev().find(|m| !m.mine()).or(l.last()) {
                Some(m) => (c.say)(&m.spoken(&n)),
                None => return Err(format!("Im Chat mit {n} kann ich keine Nachricht lesen.")),
            }
        }
        Chat::Unread => {
            let l: Vec<String> = w
                .rows()
                .into_iter()
                .map(|(t, _)| t)
                .filter(|t| t.to_lowercase().contains("ungelesen") || t.to_lowercase().contains("unread"))
                .take(6)
                .map(|t| t.chars().take(90).collect())
                .collect();
            if l.is_empty() {
                (c.say)("Keine ungelesenen WhatsApp-Nachrichten.");
            } else {
                (c.say)(&format!("Ungelesen: {}", l.join(". ")));
            }
        }
    }
    Ok(None)
}

/// "Senden" while dictating into WhatsApp: names the open chat and what
/// really stands in its field.
pub fn send_open(c: &Ctx) -> Res<bool> {
    let w = open()?;
    let (n, e) = w.field().ok_or("In WhatsApp ist kein Chat offen.")?;
    let text = settled(&e);
    if text.is_empty() {
        return Err(format!("Bei {n} steht nichts im Feld."));
    }
    w.send(&n, &text, c)
}

/// Empties the message field of the open chat.
pub fn clear_open() -> Res<()> {
    let w = open()?;
    let (n, e) = w.field().ok_or("In WhatsApp ist kein Chat offen.")?;
    w.clear(&n, &e)
}

/// What stands in the message field of the open chat.
#[cfg(test)]
pub fn draft() -> Res<String> {
    let (_, e) = open()?.field().ok_or("In WhatsApp ist kein Chat offen.")?;
    Ok(Some(typed(&e)).filter(|t| !is_hint(t)).unwrap_or_default())
}

/// The grey words of an empty field.
fn is_hint(t: &str) -> bool {
    [
        "nachricht eingeben",
        "gib eine nachricht ein",
        "schreib eine nachricht",
        "type a message",
        "nachricht schreiben",
    ]
    .contains(&norm(t).as_str())
        || recipient(t).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whose_chat_it_is() {
        assert_eq!(
            recipient("Nachricht an Anna Beispiel schreiben").as_deref(),
            Some("Anna Beispiel")
        );
        assert_eq!(recipient("Suchen oder neuen Chat beginnen"), None);
        assert_eq!(same_person("anna beispiel", "Anna Beispiel"), 4);
        assert_eq!(same_person("Anna", "Anna Beispiel 14:05"), 3);
        assert_eq!(same_person("Anna", "Tom schreibt über den Besuch bei Anna"), 0);
        assert_eq!(same_person("Anna Muster", "Anna Beispiel"), 0);
    }

    /// Searches for the chat that is open (nobody else's is touched), then
    /// for the user's own; types a draft only there and takes it out again.
    #[test]
    #[ignore = "uses WhatsApp on this desktop"]
    fn finds_chats_and_types_only_to_oneself() {
        let w = open().unwrap();
        let (n, _) = wait(8_000, || w.field()).expect("an open chat");
        let t = std::time::Instant::now();
        let (again, _) = w.look_for(&n).unwrap();
        println!("found the open chat again in {:?}: {}", t.elapsed(), again == n);
        assert_eq!(again, n);
        let r = w.look_for("Zzgibtsnicht Niemand");
        println!("{:?}", r.as_ref().err());
        assert!(r.is_err());
        for me in ["Du", "Nachricht an mich"] {
            let Ok((who, e)) = w.look_for(me) else { continue };
            println!("own chat: {}", who.contains("(Du)") || who == "Du");
            if !(who.contains("(Du)") || who == "Du") || !(typed(&e).is_empty() || is_hint(&typed(&e))) {
                continue;
            }
            w.focus(&e).unwrap();
            act::type_text("Test von Windive");
            std::thread::sleep(std::time::Duration::from_millis(300));
            assert_eq!(typed(&e), "Test von Windive");
            act::combo(&[act::VK_CONTROL, b'A' as u16]);
            act::key(0x08, 1);
            break;
        }
        let _ = w.look_for(&n);
    }

    #[test]
    fn names_as_they_are_heard() {
        assert_eq!(same_person("Sonnen Blumen Kind", "Sonnenblumenkind"), 2);
        assert_eq!(
            same_person("Sonnen Blumen Kind", "Sonnenblumenkind 16:42 Bis gleich"),
            2
        );
        assert_eq!(same_person("Sonne Blumen Kind", "Sonnenblumenkind"), 1);
        assert_eq!(same_person("Sonnenblumenkind", "Sonnen Blumenkind"), 2);
        assert_eq!(same_person("Mayer Stefan", "Maier Stephan"), 2);
        assert_eq!(same_person("Anna", "Hanna"), 0);
        assert_eq!(same_person("Andreas", "Andrea"), 0);
        assert_eq!(same_person("Andrea", "Andreas"), 0);
        assert_eq!(same_person("Tom", "Tim"), 0);
        assert_eq!(same_person("Sonnen Blumen Kind", "Sonntag"), 0);
        assert_eq!(
            queries("Sonnen Blumen Kind"),
            ["Sonnen Blumen Kind", "sonnenblumenkind", "sonnen", "sonn"]
        );
        assert_eq!(queries("Tom"), ["Tom"]);
    }

    #[test]
    fn name_and_text_without_a_mark() {
        let s = |t: &str, k| split_said(&t.split(' ').collect::<Vec<_>>(), k);
        assert_eq!(s("Tom na du Schelm ?", 1), Some(("Tom".into(), "na du Schelm?".into())));
        assert_eq!(
            s("Anna Beispiel bin da", 2),
            Some(("Anna Beispiel".into(), "bin da".into()))
        );
        assert_eq!(s("Anna Beispiel", 1), None, "a surname, another Anna");
        assert_eq!(s("Anna von Beispiel", 1), None);
        assert_eq!(s("Anna Beispiel", 2), None);
    }

    #[test]
    fn a_message_as_the_page_gives_it() {
        let m = Message::of("Anna Beispiel:\nBin um\n14:30\nda 🙂\n16:08\n\u{fffc}\n\u{fffc}").unwrap();
        assert_eq!(
            m.spoken("Anna Beispiel"),
            "Zuletzt von Anna Beispiel um 16:08: Bin um 14:30 da 🙂"
        );
        let m = Message::of("Du:\nBis gleich!\n16:42\n\u{fffc}").unwrap();
        assert!(m.mine());
        assert_eq!(m.spoken("Anna"), "Zuletzt von dir an Anna um 16:42: Bis gleich!");
        let m = Message::of("Anna:\n\u{fffc}16:09").unwrap();
        assert_eq!(m.spoken("Anna"), "Zuletzt von Anna um 16:09: eine Nachricht ohne Text.");
        assert_eq!(Message::of("Heute"), None);
        assert_eq!(Message::of("\u{fffc}"), None);
    }

    /// Only counts, prints nobody's words.
    #[test]
    #[ignore = "uses WhatsApp on this desktop"]
    fn reads_the_open_chat() {
        let w = open().unwrap();
        let (_, e) = wait(8_000, || w.field()).expect("an open chat");
        let l = w.messages(&e);
        println!(
            "{} messages, {} mine, {} timed",
            l.len(),
            l.iter().filter(|m| m.mine()).count(),
            l.iter().filter(|m| !m.at.is_empty()).count()
        );
        assert!(!l.is_empty());
    }

    #[test]
    fn the_text_must_have_landed() {
        let t = "Hallo Anna,\nich komme später. Viele Grüße!";
        assert!(landed(t, "Hallo Anna,\n\nich komme später. Viele Grüße!\n"));
        assert!(!landed(t, ""));
        assert!(!landed(t, "Hallo Anna,"));
        assert!(!landed(t, "Gib eine Nachricht ein."));
        assert!(!landed(
            t,
            "Hallo Anna, ich komme später. Viele Grüße! Und noch etwas dazu"
        ));
        assert!(landed("Bin da :)", "Bin da 🙂"));
        assert!(landed("👍", "👍"));
        assert!(!landed("👍", ""));
        assert!(!landed("👍", "Gib eine Nachricht ein."));
    }

    /// Types a draft into the chat named in WINDIVE_CHAT and takes it out
    /// again. Never sends.
    /// A message over one that still stands there, and sending what stands
    /// there. "… senden?" is always answered with no; the user's draft in the
    /// chat of WINDIVE_CHAT is put back at the end.
    #[test]
    #[ignore = "uses WhatsApp on this desktop"]
    fn a_message_over_a_draft() {
        crate::com::init();
        let to = std::env::var("WINDIVE_CHAT").unwrap();
        let asked = std::cell::RefCell::new(Vec::new());
        let replace = std::cell::Cell::new(false);
        let c = Ctx {
            out: &|s| println!("{s}"),
            say: &|s| println!("» {s}"),
            ask: &|q| {
                println!("? {q}");
                asked.borrow_mut().push(q.lines().next().unwrap_or("").to_string());
                q.contains("Soll ich es ersetzen?") && replace.get()
            },
            think: &|_| Err("no model".into()),
        };
        let say = |t: String| {
            println!("> {t}");
            let what = crate::mail::chat(&t, false).unwrap();
            let r = run(what, &c).unwrap();
            (r.is_some(), draft().unwrap())
        };
        run(
            Chat::Open {
                to: to.clone(),
                dictate: false,
            },
            &c,
        )
        .unwrap();
        let users = draft().unwrap();
        clear_open().unwrap();
        left("etwas anderes".into());
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let write = |t: &str| format!("Schreibe eine WhatsApp-Nachricht an {to} mit dem Text {t}");
            let send = format!("Sende die Nachricht in WhatsApp an {to} ab.");
            // Nothing there yet: now dictate.
            assert_eq!(say(send.clone()), (true, String::new()));
            assert!(asked.borrow().is_empty());
            // Somebody else's words: asked, no and yes.
            let e = open().unwrap().field().unwrap().1;
            open().unwrap().focus(&e).unwrap();
            act::type_text("Ein alter Text.");
            assert_eq!(say(write("Erster Versuch.")).1, "Ein alter Text.");
            replace.set(true);
            assert_eq!(say(write("Erster Versuch.")).1, "Erster Versuch.");
            // Its own unsent words: replaced without asking.
            replace.set(false);
            assert_eq!(say(write("Zweiter Versuch.")).1, "Zweiter Versuch.");
            assert_eq!(say(write("Zweiter Versuch.")).1, "Zweiter Versuch.");
            assert_eq!(say(send), (false, "Zweiter Versuch.".into()));
            assert_eq!(say(format!("Lösche die Nachricht an {to}.")).1, "");
            assert!(recent());
        }));
        clear_open().unwrap();
        if !users.is_empty() {
            let w = open().unwrap();
            w.focus(&w.field().unwrap().1).unwrap();
            act::type_text(&users);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!(draft().unwrap(), users, "the user's draft is back");
        println!("{:#?}", asked.borrow());
        r.unwrap();
        assert_eq!(asked.borrow().len(), 6);
    }

    /// Shows what stands in the open chat of WINDIVE_CHAT; with
    /// WINDIVE_CLEAR=1 it goes. Nothing is sent.
    #[test]
    #[ignore = "uses WhatsApp on this desktop"]
    fn empties_the_open_field() {
        let to = std::env::var("WINDIVE_CHAT").unwrap();
        let w = open().unwrap();
        let (n, e) = wait(8_000, || w.field()).expect("an open chat");
        assert!(same_person(&to, &n) > 1, "another chat is open");
        println!("FIELD {:?}", typed(&e));
        if std::env::var("WINDIVE_CLEAR").is_ok() {
            clear_open().unwrap();
            println!("AFTER {:?}", typed(&e));
        }
    }

    #[test]
    #[ignore = "uses WhatsApp on this desktop"]
    fn a_draft_and_out_again() {
        let to = std::env::var("WINDIVE_CHAT").unwrap();
        let w = open().unwrap();
        let (n, e) = w.look_for(&to).unwrap();
        assert!(same_person(&to, &n) > 0);
        assert!(typed(&e).is_empty() || is_hint(&typed(&e)), "a draft of the user's");
        w.focus(&e).unwrap();
        let text = "Test von Windive, schöne Grüße!";
        act::type_text(text);
        let ok = wait(2_000, || landed(text, &typed(&e)).then_some(())).is_some();
        w.focus(&e).unwrap();
        act::combo(&[act::VK_CONTROL, b'A' as u16]);
        act::key(0x08, 1);
        assert!(ok);
    }
}
