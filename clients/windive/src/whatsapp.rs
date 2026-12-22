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

struct App {
    uia: IUIAutomation,
    root: IUIAutomationElement,
    pub top: HWND,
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
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::w;
    // SAFETY: plain queries by class and title.
    unsafe {
        let page = FindWindowW(w!("Chrome_WidgetWin_1"), w!("WhatsApp")).ok()?;
        let frame = FindWindowW(w!("WinUIDesktopWin32WindowClass"), w!("WhatsApp")).unwrap_or(page);
        Some((frame, page))
    }
}

fn open() -> Res<App> {
    let (top, page) = match window() {
        Some(h) => h,
        None => {
            crate::ui::open_app("WhatsApp")?;
            wait(15_000, window).ok_or("WhatsApp ging nicht auf.")?
        }
    };
    crate::desk::to_front(top);
    let uia = crate::press::automation().ok_or("Die Bedienungshilfen von Windows antworten nicht.")?;
    // SAFETY: a live window.
    let root = unsafe { uia.ElementFromHandle(page) }.map_err(|e| e.message())?;
    Ok(App { uia, root, top })
}

impl App {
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

    /// Opens the chat with `said`; returns the name WhatsApp shows.
    fn chat(&self, said: &str) -> Res<(String, IUIAutomationElement)> {
        if let Some((n, e)) = self.field()
            && same_person(said, &n) == 2
        {
            return Ok((n, e));
        }
        self.look_for(said)
    }

    fn look_for(&self, said: &str) -> Res<(String, IUIAutomationElement)> {
        let find = wait(6_000, || self.search_box()).ok_or("Das Suchfeld von WhatsApp ist nicht zu finden.")?;
        let before = self.field().map(|f| f.0);
        self.fill(&find, said)?;
        std::thread::sleep(std::time::Duration::from_millis(500));
        let hits = wait(4_000, || {
            let l: Vec<_> = self
                .rows()
                .into_iter()
                .filter(|(n, _)| same_person(said, n) > 0)
                .collect();
            (!l.is_empty()).then_some(l)
        });
        let Some(mut hits) = hits else {
            self.fill(&find, "")?;
            return Err(format!("In WhatsApp finde ich „{said}“ nicht."));
        };
        let best = hits.iter().map(|(n, _)| same_person(said, n)).max().unwrap_or(0);
        hits.retain(|(n, _)| same_person(said, n) == best);
        let row = hits.remove(0).1;
        press(&row);
        let got = wait(4_000, || {
            self.field()
                .filter(|(n, _)| same_person(said, n) > 0 || before.as_deref() != Some(n))
        });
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

    fn fill(&self, e: &IUIAutomationElement, t: &str) -> Res<()> {
        crate::desk::to_front(self.top);
        focus(e)?;
        act::combo(&[act::VK_CONTROL, b'A' as u16]);
        act::key(0x08, 1);
        act::type_text(t);
        Ok(())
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

/// 2: that is the name; 1: every said word is in it; 0: someone else.
/// `shown` may go on ("Anna Beispiel 14:05"), a longer name may not pass
/// for a shorter one unasked: the question names the full one.
fn same_person(said: &str, shown: &str) -> u8 {
    let (a, b) = (norm(said), norm(shown));
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    if a == b {
        return 2;
    }
    let words: Vec<&str> = b.split(' ').collect();
    let mut at = 0;
    for w in a.split(' ') {
        match words[at..].iter().position(|h| *h == w) {
            // From the front of the name, not somewhere in a message.
            Some(i) if at + i <= 3 => at += i + 1,
            _ => return 0,
        }
    }
    1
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

/// Does it; true when the user should dictate into the chat now.
pub fn run(what: Chat, c: &Ctx) -> Res<Option<HWND>> {
    let w = open()?;
    match what {
        Chat::Open { to, dictate } => {
            let (n, e) = w.chat(&to)?;
            focus(&e)?;
            (c.out)(format!("💬 Chat mit {n}."));
            // SAFETY: plain query.
            let front = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
            return Ok(dictate.then_some(front));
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
            if !typed(&e).is_empty() && !is_hint(&typed(&e)) {
                return Err(format!(
                    "Bei {n} steht schon ein angefangener Text im Feld. Den lasse ich stehen."
                ));
            }
            focus(&e)?;
            for (i, l) in text.lines().enumerate() {
                if i > 0 {
                    act::combo(&[0x10, act::VK_RETURN]);
                }
                act::type_text(l);
            }
            if !(c.ask)(&format!("Soll ich die WhatsApp an {n} senden?\n{}", short(&text))) {
                (c.out)(format!("» Nicht gesendet. Der Text steht bei {n} im Feld."));
                return Ok(None);
            }
            // The question took the focus: back, and still the same chat?
            crate::desk::to_front(w.top);
            let (now, e) = w.field().ok_or("Der Chat ist nicht mehr offen, nicht gesendet.")?;
            if now != n {
                return Err(format!("Offen ist jetzt der Chat mit {now}, nicht gesendet."));
            }
            focus(&e)?;
            act::key(act::VK_RETURN, 1);
            let gone = wait(3_000, || {
                typed(&e).chars().take(12).ne(text.chars().take(12)).then_some(())
            });
            if gone.is_none() {
                return Err("Der Text steht noch im Feld, er ging wohl nicht raus.".into());
            }
            (c.out)(format!("💬 An {n} gesendet."));
        }
        Chat::Read(from) => {
            let (n, _) = w.chat(&from)?;
            std::thread::sleep(std::time::Duration::from_millis(400));
            let last: Vec<String> = w
                .rows()
                .into_iter()
                .map(|(t, _)| t)
                .filter(|t| same_person(&n, t) == 0 || t.len() > n.len() + 12)
                .collect();
            match last.last() {
                Some(t) => (c.say)(&format!("Zuletzt im Chat mit {n}: {}", short(t))),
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
        assert_eq!(same_person("anna beispiel", "Anna Beispiel"), 2);
        assert_eq!(same_person("Anna", "Anna Beispiel 14:05"), 1);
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
            focus(&e).unwrap();
            act::type_text("Test von Windive");
            std::thread::sleep(std::time::Duration::from_millis(300));
            assert_eq!(typed(&e), "Test von Windive");
            act::combo(&[act::VK_CONTROL, b'A' as u16]);
            act::key(0x08, 1);
            break;
        }
        let _ = w.look_for(&n);
    }
}
