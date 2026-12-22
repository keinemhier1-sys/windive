//! "Klick auf Speichern", "Zeig auf Suchen", "Nummern zeigen" → "Klick 3":
//! buttons found by name through UI Automation in the window in front and
//! pressed there, without a screenshot and without a model. That takes a
//! few milliseconds where the model takes seconds (Opensky does the same
//! and showed how much faster it feels, 18.12.2026). Whatever is not found
//! goes to the model as before.

use std::sync::Mutex;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{
    GW_HWNDNEXT, GWL_EXSTYLE, GetTopWindow, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowThreadProcessId,
    IsIconic, IsWindowVisible, WS_EX_TOOLWINDOW,
};

#[derive(Clone, Debug)]
pub struct Control {
    pub name: String,
    pub rect: [i32; 4],
    pub enabled: bool,
}

/// The numbered controls of the last "Nummern zeigen": the window and the
/// controls in their numbered order.
static NUMBERED: Mutex<Option<(isize, Vec<Control>)>> = Mutex::new(None);

/// Control types a person clicks: button, check box, combo box, edit,
/// hyperlink, list item, menu item, radio, tab item, tree item, split
/// button, menu bar item.
const CLICKABLE: [i32; 12] = [
    UIA_ButtonControlTypeId.0,
    UIA_CheckBoxControlTypeId.0,
    UIA_ComboBoxControlTypeId.0,
    UIA_EditControlTypeId.0,
    UIA_HyperlinkControlTypeId.0,
    UIA_ListItemControlTypeId.0,
    UIA_MenuItemControlTypeId.0,
    UIA_RadioButtonControlTypeId.0,
    UIA_TabItemControlTypeId.0,
    UIA_TreeItemControlTypeId.0,
    UIA_SplitButtonControlTypeId.0,
    UIA_DataItemControlTypeId.0,
];

/// The last window in front that was not Windive's own (ui.rs notes it
/// twice a second): the app the user works in. Taking the topmost window
/// instead pressed a button in whatever window lay above it (18.12.2026).
static LAST_FRONT: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub fn note_foreground() {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    // SAFETY: plain window queries.
    unsafe {
        let h = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if !h.0.is_null() && pid != std::process::id() && GetWindowTextLengthW(h) > 0 {
            LAST_FRONT.store(h.0 as isize, std::sync::atomic::Ordering::Relaxed);
            freefall_windows::win::apps::note_front(h.0 as isize);
        }
    }
}

pub fn front_window() -> Option<HWND> {
    use windows::Win32::UI::WindowsAndMessaging::IsWindow;
    let last = HWND(LAST_FRONT.load(std::sync::atomic::Ordering::Relaxed) as *mut _);
    // SAFETY: plain window queries.
    if !last.0.is_null()
        && unsafe { IsWindow(Some(last)).as_bool() && IsWindowVisible(last).as_bool() && !IsIconic(last).as_bool() }
    {
        return Some(last);
    }
    let me = std::process::id();
    // SAFETY: plain window queries over the z-order.
    unsafe {
        let mut h = GetTopWindow(None).ok()?;
        for _ in 0..2000 {
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            if pid != me
                && IsWindowVisible(h).as_bool()
                && !IsIconic(h).as_bool()
                && ex & WS_EX_TOOLWINDOW.0 == 0
                && GetWindowTextLengthW(h) > 0
            {
                return Some(h);
            }
            h = GetWindow(h, GW_HWNDNEXT).ok()?;
        }
    }
    None
}

pub fn automation() -> Option<IUIAutomation> {
    // SAFETY: COM on this thread (already initialised is fine).
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()
    }
}

/// The visible clickable controls of `window` with their live elements,
/// in reading order (top to bottom, left to right).
fn elements(uia: &IUIAutomation, window: HWND) -> Vec<(Control, IUIAutomationElement)> {
    let mut out = Vec::new();
    // SAFETY: UIA calls on this thread's client; every result is checked.
    unsafe {
        let Ok(root) = uia.ElementFromHandle(window) else {
            return out;
        };
        let Ok(win) = root.CurrentBoundingRectangle() else {
            return out;
        };
        let Ok(cache) = uia.CreateCacheRequest() else {
            return out;
        };
        for id in [
            UIA_NamePropertyId,
            UIA_ControlTypePropertyId,
            UIA_BoundingRectanglePropertyId,
            UIA_IsOffscreenPropertyId,
            UIA_IsEnabledPropertyId,
        ] {
            let _ = cache.AddProperty(id);
        }
        let Ok(cond) = uia.ControlViewCondition() else {
            return out;
        };
        let Ok(all) = root.FindAllBuildCache(TreeScope_Descendants, &cond, &cache) else {
            return out;
        };
        let n = all.Length().unwrap_or(0).min(3000);
        for i in 0..n {
            let Ok(e) = all.GetElement(i) else { continue };
            let ct = e.CachedControlType().map(|c| c.0).unwrap_or(0);
            if !CLICKABLE.contains(&ct) || e.CachedIsOffscreen().is_ok_and(|b| b.as_bool()) {
                continue;
            }
            let r: RECT = e.CachedBoundingRectangle().unwrap_or_default();
            // Inside the window and of a size a person can click.
            if r.right - r.left < 4
                || r.bottom - r.top < 4
                || r.left >= win.right
                || r.right <= win.left
                || r.top >= win.bottom
                || r.bottom <= win.top
            {
                continue;
            }
            let name = e.CachedName().map(|s| s.to_string()).unwrap_or_default();
            out.push((
                Control {
                    name: name.trim().to_string(),
                    rect: [r.left, r.top, r.right - r.left, r.bottom - r.top],
                    enabled: e.CachedIsEnabled().is_ok_and(|b| b.as_bool()),
                },
                e,
            ));
        }
    }
    out.sort_by_key(|(c, _)| (c.rect[1] / 12, c.rect[0]));
    out
}

pub fn normalize(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The best match for what was said among `names`: the same name, then a
/// name that starts with it ("Speichern" for "Speichern unter …" only when
/// nothing is called just "Speichern"), then one that has it as whole
/// words. None when nothing fits.
pub fn best(said: &str, names: &[(String, bool)]) -> Option<usize> {
    best_exact(said, names).or_else(|| {
        // What people say for what the label says: the calculator's "×" is
        // "Multiplizieren mit" (18.12.2026: "Klick auf Mal" went to the model).
        const SAID_FOR: [(&str, &str); 12] = [
            ("mal", "multiplizieren"),
            ("x", "multiplizieren"),
            ("geteilt", "dividieren"),
            ("geteilt durch", "dividieren"),
            ("durch", "dividieren"),
            ("gleich", "ist gleich"),
            ("ergebnis", "ist gleich"),
            ("komma", "dezimaltrennzeichen"),
            ("zurück", "zurück"),
            ("weiter", "weiter"),
            ("ok", "okay"),
            ("x schließen", "schließen"),
        ];
        let q = normalize(said);
        SAID_FOR
            .iter()
            .find(|(s, _)| *s == q)
            .and_then(|(_, label)| best_exact(label, names))
    })
}

fn best_exact(said: &str, names: &[(String, bool)]) -> Option<usize> {
    let q = normalize(said);
    if q.is_empty() {
        return None;
    }
    let score = |n: &str| -> u8 {
        let n = normalize(n);
        if n == q {
            3
        } else if n.starts_with(&format!("{q} ")) {
            2
        } else if format!(" {n} ").contains(&format!(" {q} ")) {
            1
        } else {
            0
        }
    };
    names
        .iter()
        .enumerate()
        .map(|(i, (n, enabled))| (i, score(n) * 2 + u8::from(*enabled)))
        .filter(|(_, s)| *s >= 2)
        .max_by_key(|(i, s)| (*s, std::cmp::Reverse(*i)))
        .map(|(i, _)| i)
}

/// Words on a button that need the user's yes first, as in the model's
/// own gate.
pub fn risky(name: &str) -> bool {
    let n = normalize(name);
    [
        "senden",
        "absenden",
        "abschicken",
        "send",
        "löschen",
        "entfernen",
        "delete",
        "remove",
        "kaufen",
        "bestellen",
        "buy",
        "order",
        "bezahlen",
        "zahlen",
        "zahlungspflichtig",
        "pay",
        "veröffentlichen",
        "posten",
        "post",
        "submit",
        "überweisen",
        "abonnieren",
    ]
    .iter()
    .any(|w| n.split(' ').any(|t| t == *w || (w.len() > 5 && t.starts_with(w))))
}

/// Presses `e`: Invoke, else select, toggle or expand, else focus and a
/// click in its middle.
fn activate(e: &IUIAutomationElement, rect: [i32; 4]) -> bool {
    // SAFETY: UIA calls on a live element of this thread's client.
    unsafe {
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            && p.Invoke().is_ok()
        {
            return true;
        }
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
            && p.Select().is_ok()
        {
            return true;
        }
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
            && p.Toggle().is_ok()
        {
            return true;
        }
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
            && p.Expand().is_ok()
        {
            return true;
        }
        let _ = e.SetFocus();
    }
    crate::act::click_at(rect[0] + rect[2] / 2, rect[1] + rect[3] / 2);
    true
}

#[allow(clippy::enum_variant_names)]
pub enum Found {
    /// Pressed (or pointed at) this control.
    Done(Control),
    /// A button that sends, deletes or pays: not pressed without a yes.
    Risky(Control),
    NotFound,
}

/// "Klick auf `said`" in the window in front. `confirm` is asked first for
/// a risky button; `only_point` draws instead of pressing.
pub fn press(said: &str, only_point: bool, confirm: &dyn Fn(&str) -> bool) -> Found {
    let Some(uia) = automation() else {
        return Found::NotFound;
    };
    let Some(window) = front_window() else {
        return Found::NotFound;
    };
    let all = elements(&uia, window);
    let names: Vec<(String, bool)> = all.iter().map(|(c, _)| (c.name.clone(), c.enabled)).collect();
    let Some(i) = best(said, &names) else {
        return Found::NotFound;
    };
    let (c, e) = &all[i];
    show(c, &c.name);
    if only_point {
        return Found::Done(c.clone());
    }
    if risky(&c.name) && !confirm(&c.name) {
        return Found::Risky(c.clone());
    }
    activate(e, c.rect);
    Found::Done(c.clone())
}

fn show(c: &Control, label: &str) {
    use freefall_client_core::show::Shown;
    crate::ink::clear();
    crate::ink::push(Shown::Rect {
        x: f64::from(c.rect[0] - 4),
        y: f64::from(c.rect[1] - 4),
        w: f64::from(c.rect[2] + 8),
        h: f64::from(c.rect[3] + 8),
        label: label.to_string(),
    });
    crate::ink::run_ended();
}

/// "Nummern zeigen": every clickable control in the window in front gets a
/// number on screen; returns how many.
pub fn number() -> usize {
    use freefall_client_core::show::Shown;
    let Some(uia) = automation() else { return 0 };
    let Some(window) = front_window() else { return 0 };
    let all: Vec<Control> = elements(&uia, window).into_iter().map(|(c, _)| c).take(99).collect();
    crate::ink::clear();
    for (i, c) in all.iter().enumerate() {
        crate::ink::push(Shown::Rect {
            x: f64::from(c.rect[0]),
            y: f64::from(c.rect[1]),
            w: f64::from(c.rect[2]),
            h: f64::from(c.rect[3]),
            label: (i + 1).to_string(),
        });
    }
    crate::ink::run_ended();
    let n = all.len();
    *NUMBERED.lock().unwrap_or_else(|e| e.into_inner()) = Some((window.0 as isize, all));
    n
}

/// "Klick 3" after "Nummern zeigen".
pub fn press_number(n: usize, confirm: &dyn Fn(&str) -> bool) -> Found {
    let Some((window, list)) = NUMBERED.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return Found::NotFound;
    };
    let Some(c) = n.checked_sub(1).and_then(|i| list.get(i)).cloned() else {
        return Found::NotFound;
    };
    if risky(&c.name) && !confirm(&c.name) {
        return Found::Risky(c);
    }
    crate::ink::clear();
    // The same control in a fresh read (same place), pressed through UIA;
    // if the window changed, a click where the number was.
    let live = automation().and_then(|uia| {
        elements(&uia, HWND(window as *mut _))
            .into_iter()
            .find(|(d, _)| d.rect == c.rect && d.name == c.name)
    });
    match live {
        Some((_, e)) => {
            activate(&e, c.rect);
        }
        None => crate::act::click_at(c.rect[0] + c.rect[2] / 2, c.rect[1] + c.rect[3] / 2),
    }
    show(&c, &format!("{n}"));
    Found::Done(c)
}

pub fn clear_numbers() {
    *NUMBERED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    crate::ink::clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: &[&str]) -> Vec<(String, bool)> {
        n.iter().map(|s| (s.to_string(), true)).collect()
    }

    #[test]
    fn finds_the_button_meant() {
        let n = names(&["Speichern unter …", "Speichern", "Datei"]);
        assert_eq!(best("speichern", &n), Some(1));
        assert_eq!(best("Speichern unter", &n), Some(0));
        assert_eq!(best("datei", &n), Some(2));
        assert_eq!(best("Drucken", &n), None);
        // Words, not letters: "Neu" is not in "Neuigkeiten".
        assert_eq!(best("neu", &names(&["Neuigkeiten", "Neu laden"])), Some(1));
        assert_eq!(best("Mal", &names(&["Multiplizieren mit", "Minus"])), Some(0));
        assert_eq!(best("gleich", &names(&["Ist gleich", "Plus"])), Some(0));
        // Enabled wins among equals.
        assert_eq!(best("ok", &[("OK".into(), false), ("OK".into(), true)]), Some(1));
    }

    #[test]
    fn senders_and_payers_are_risky() {
        assert!(risky("Senden"));
        assert!(risky("Jetzt kaufen"));
        assert!(risky("Zahlungspflichtig bestellen"));
        assert!(risky("Löschen"));
        assert!(!risky("Speichern"));
        assert!(!risky("Postfach"));
        assert!(!risky("Einstellungen"));
    }
}

/// The text right before the cursor in the focused field, where the app
/// tells (browsers, Notepad, WhatsApp).
pub fn text_before_caret() -> Option<String> {
    use windows::Win32::UI::Accessibility::*;
    let uia = automation()?;
    // SAFETY: UIA calls on this thread's client; every result is checked.
    unsafe {
        let e = uia.GetFocusedElement().ok()?;
        let p: IUIAutomationTextPattern = e.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
        let r = p.GetSelection().ok()?.GetElement(0).ok()?.Clone().ok()?;
        r.MoveEndpointByRange(TextPatternRangeEndpoint_End, &r, TextPatternRangeEndpoint_Start)
            .ok()?;
        r.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -60)
            .ok()?;
        // Web pages let the range run out of the field into what stands
        // before it: the names in WhatsApp's list are not the user's text.
        if let Ok(own) = p.DocumentRange()
            && r.CompareEndpoints(TextPatternRangeEndpoint_Start, &own, TextPatternRangeEndpoint_Start)
                .is_ok_and(|c| c < 0)
        {
            let _ = r.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &own, TextPatternRangeEndpoint_Start);
        }
        let t = r.GetText(60).ok()?.to_string();
        // An empty rich field holds a line break or a filler of its own.
        Some(if t.trim_matches(['\r', '\n', '\u{fffc}', '\u{feff}']).is_empty() {
            String::new()
        } else {
            t
        })
    }
}
