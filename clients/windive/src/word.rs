//! Word, and the mail editor of Outlook, which is Word too: reads what
//! stands around the cursor, writes there and formats exact places.

use crate::com::{A, Obj, Res};
use crate::dictate::{self, Align, Change, List, Style, What};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetClassNameW, IsWindow, IsWindowVisible};
use windows::core::BOOL;

/// How new text looks, kept over a change to the text before it: after
/// "letztes Wort fett" the next words are not bold.
#[derive(Clone, Copy, PartialEq)]
struct Pen {
    bold: i32,
    italic: i32,
    underline: i32,
    size: f64,
    color: i32,
}

pub struct Doc {
    win: Obj,
    doc: Obj,
    pub top: isize,
    /// A mail in Outlook, not a document in Word.
    pub mail: bool,
    pen: Option<(i32, Pen)>,
}

fn class_of(h: HWND) -> String {
    let mut b = [0u16; 64];
    // SAFETY: a sized buffer.
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

unsafe extern "system" fn find_editor(h: HWND, lp: LPARAM) -> BOOL {
    // SAFETY: lp is the HWND slot of `editor` for the whole call.
    unsafe {
        if class_of(h) == "_WwG" && IsWindowVisible(h).as_bool() {
            *(lp.0 as *mut HWND) = h;
            return false.into();
        }
    }
    true.into()
}

fn editor(top: HWND) -> Option<HWND> {
    let mut found = HWND::default();
    // SAFETY: the slot outlives the enumeration.
    unsafe {
        let _ = EnumChildWindows(Some(top), Some(find_editor), LPARAM(&mut found as *mut HWND as isize));
    }
    (!found.0.is_null()).then_some(found)
}

impl Doc {
    /// The document in the window `top`, if it is Word or a mail.
    pub fn in_window(top: HWND) -> Option<Doc> {
        let class = class_of(top);
        if class != "OpusApp" && class != "rctrl_renwnd32" {
            return None;
        }
        Self::of(Obj::of_window(editor(top)?)?, top, class != "OpusApp")
    }

    fn of(win: Obj, top: HWND, mail: bool) -> Option<Doc> {
        let doc = win.obj("Document").ok()?;
        Some(Doc {
            win,
            doc,
            top: top.0 as isize,
            mail,
            pen: None,
        })
    }

    /// A new letter in Word: recipient, today's date, then the cursor.
    pub fn new_letter(to: Option<&str>) -> Res<Doc> {
        let app = match Obj::running("Word.Application") {
            Some(a) => a,
            None => Obj::start("Word.Application")?,
        };
        app.set("Visible", A::B(true))?;
        let doc = app.obj("Documents")?.call("Add", &[])?.obj()?;
        let _ = app.call("Activate", &[]);
        let win = doc.obj("ActiveWindow")?;
        let top = HWND(win.get("Hwnd")?.int() as isize as *mut _);
        let mut d = Self::of(win, top, false).ok_or("Word hat kein Dokument geöffnet.")?;
        if let Some(to) = to {
            d.insert(&dictate::addressee(to))?;
            d.gap()?;
            d.paragraph_break()?;
        }
        if to.is_some() {
            d.align(Align::Right)?;
            d.insert(&today())?;
            d.paragraph_break()?;
            d.align(Align::Left)?;
            d.paragraph_break()?;
        }
        Ok(d)
    }

    /// Word's document object of a mail that Outlook shows.
    pub fn of_mail(inspector: &Obj) -> Option<Doc> {
        let doc = inspector.obj("WordEditor").ok()?;
        // In Outlook no window is "active", and it does not tell its handle.
        let win = doc
            .obj("ActiveWindow")
            .or_else(|_| doc.obj("Windows").and_then(|w| w.item(1)))
            .ok()?;
        let title: Vec<u16> = inspector.text("Caption").encode_utf16().chain([0]).collect();
        // SAFETY: NUL-terminated strings for the call.
        let top = unsafe {
            windows::Win32::UI::WindowsAndMessaging::FindWindowW(
                windows::core::w!("rctrl_renwnd32"),
                windows::core::PCWSTR(title.as_ptr()),
            )
        }
        .ok()?;
        Self::of(win, top, true)
    }

    pub fn open(&self) -> bool {
        // SAFETY: plain window query.
        unsafe { IsWindow(Some(HWND(self.top as *mut _))) }.as_bool() && self.doc.get("Saved").is_ok()
    }

    pub fn name(&self) -> String {
        if self.mail {
            "der Mail".into()
        } else {
            self.doc.text("Name")
        }
    }

    fn sel(&self) -> Res<Obj> {
        self.win.obj("Selection")
    }

    /// The selection, start and end.
    pub fn at(&self) -> Res<(i32, i32)> {
        let s = self.sel()?;
        Ok((s.get("Start")?.int(), s.get("End")?.int()))
    }

    fn range(&self, s: i32, e: i32) -> Res<Obj> {
        self.doc.call("Range", &[A::I(s), A::I(e)])?.obj()
    }

    pub fn slice(&self, s: i32, e: i32) -> String {
        if s >= e {
            return String::new();
        }
        self.range(s, e).map(|r| r.text("Text")).unwrap_or_default()
    }

    /// The text right before the cursor.
    pub fn before(&self) -> String {
        let at = self.at().map(|a| a.0).unwrap_or(0);
        self.slice((at - 200).max(0), at)
    }

    pub fn set_cursor(&self, p: i32) -> Res<()> {
        self.select(p, p)
    }

    pub fn select(&self, s: i32, e: i32) -> Res<()> {
        self.sel()?.call("SetRange", &[A::I(s), A::I(e)]).map(|_| ())
    }

    pub fn to_edge(&self, end: bool) -> Res<()> {
        // wdStory
        self.sel()?
            .call(if end { "EndKey" } else { "HomeKey" }, &[A::I(6)])
            .map(|_| ())
    }

    /// Text around the cursor whose characters stand at `base` + index.
    /// Tables, fields and pictures break that count: then a smaller part.
    fn text_near(&self) -> Option<(Vec<char>, i32)> {
        let at = self.at().ok()?.1;
        let end = self.doc.obj("Content").ok()?.get("End").ok()?.int();
        for reach in [60_000, 4_000, 600, 150] {
            for (s, e) in [((at - reach).max(0), (at + reach).min(end)), ((at - reach).max(0), at)] {
                let t: Vec<char> = self.slice(s, e).chars().collect();
                if t.len() as i32 == e - s {
                    return Some((t, s));
                }
            }
        }
        None
    }

    /// Where `w` stands in the document.
    pub fn find(&self, w: &What) -> Option<(i32, i32)> {
        let (s, e) = self.at().ok()?;
        if *w == What::Selection {
            return (s < e).then_some((s, e));
        }
        if *w == What::All {
            let end = self.doc.obj("Content").ok()?.get("End").ok()?.int();
            return (end > 1).then_some((0, end - 1));
        }
        let (text, base) = self.text_near()?;
        let (a, b) = dictate::locate(w, &text, (e - base).max(0) as usize)?;
        Some((base + a as i32, base + b as i32))
    }

    fn read_pen(&self) -> Option<Pen> {
        let f = self.sel().ok()?.obj("Font").ok()?;
        let i = |n: &str| f.get(n).map(|v| v.int()).unwrap_or(0);
        Some(Pen {
            bold: i("Bold"),
            italic: i("Italic"),
            underline: i("Underline"),
            size: f.get("Size").map(|v| v.num()).unwrap_or(0.0),
            color: i("Color"),
        })
    }

    fn use_pen(&self, p: &Pen) -> Res<()> {
        let f = self.sel()?.obj("Font")?;
        let now = self.read_pen();
        if now == Some(*p) {
            return Ok(());
        }
        f.set("Bold", A::I(p.bold))?;
        f.set("Italic", A::I(p.italic))?;
        f.set("Underline", A::I(p.underline))?;
        if (1.0..1000.0).contains(&p.size) {
            f.set("Size", A::F(p.size))?;
        }
        f.set("Color", A::I(p.color))
    }

    /// Write at the cursor (over a selection). Returns where it stands.
    pub fn insert(&mut self, text: &str) -> Res<(i32, i32)> {
        let sel = self.sel()?;
        let (s, e) = self.at()?;
        if s < e {
            sel.call("Delete", &[])?;
        }
        if let Some((at, p)) = self.pen
            && at == s
        {
            self.use_pen(&p)?;
        }
        sel.call("TypeText", &[A::S(text)])
            .map_err(|e| format!("Hier lässt sich nicht schreiben ({e})"))?;
        let end = self.at()?.0;
        self.pen = self.pen.map(|(_, p)| (end, p));
        Ok((s, end))
    }

    fn carry_pen(&mut self) -> Res<()> {
        let at = self.at()?.0;
        self.pen = self.pen.map(|(_, p)| (at, p));
        Ok(())
    }

    fn enter(&mut self) -> Res<()> {
        self.sel()?.call("TypeParagraph", &[])?;
        self.carry_pen()
    }

    /// Whether paragraphs here stand apart by themselves.
    fn spaced(&self) -> bool {
        let Ok(f) = self.sel().and_then(|s| s.obj("ParagraphFormat")) else {
            return true;
        };
        let n = |k: &str| f.get(k).map(|v| v.num()).unwrap_or(0.0);
        n("SpaceAfter") >= 4.0
            || n("SpaceBefore") >= 4.0
            || f.get("SpaceAfterAuto").is_ok_and(|v| v.int() != 0)
            || self
                .sel()
                .and_then(|s| s.at("Range.ListFormat"))
                .is_ok_and(|l| l.get("ListType").is_ok_and(|v| v.int() != 0))
    }

    /// "Neuer Absatz": set apart from the one before, by the paragraph
    /// spacing or, where there is none (mails), by an empty line.
    pub fn paragraph_break(&mut self) -> Res<()> {
        let b = self.before();
        if b.is_empty() || b.ends_with("\r\r") {
            return if b.is_empty() { self.enter() } else { Ok(()) };
        }
        let spaced = self.spaced();
        self.enter()?;
        if !spaced && !b.ends_with('\r') {
            self.enter()
        } else {
            Ok(())
        }
    }

    pub fn line_break(&mut self) -> Res<()> {
        self.sel()?.call("TypeText", &[A::S("\u{b}")])?;
        self.carry_pen()
    }

    /// "Leerzeile": one more empty line.
    pub fn blank(&mut self) -> Res<()> {
        if !self.before().ends_with('\r') {
            self.enter()?;
        }
        self.enter()
    }

    /// An empty line above, unless there is one.
    pub fn gap(&mut self) -> Res<()> {
        let b = self.before();
        if b.is_empty() || b.ends_with("\r\r") {
            Ok(())
        } else {
            self.blank()
        }
    }

    pub fn page_break(&mut self) -> Res<()> {
        self.sel()?.call("InsertBreak", &[A::I(7)])?;
        self.carry_pen()
    }

    /// For what comes next.
    pub fn style(&mut self, s: Style, on: bool) -> Res<()> {
        let mut p = self.pen_now()?;
        match s {
            Style::Bold => p.bold = i32::from(on),
            Style::Italic => p.italic = i32::from(on),
            Style::Underline => p.underline = i32::from(on),
        }
        self.put_pen(p)
    }

    pub fn size(&mut self, n: f32) -> Res<()> {
        let mut p = self.pen_now()?;
        p.size = f64::from(n);
        self.put_pen(p)
    }

    pub fn plain(&mut self) -> Res<()> {
        self.sel()?.obj("Font")?.call("Reset", &[])?;
        let p = self.read_pen().ok_or("Schrift nicht lesbar")?;
        self.put_pen(p)
    }

    fn pen_now(&self) -> Res<Pen> {
        let at = self.at()?.0;
        match self.pen {
            Some((p, pen)) if p == at => Ok(pen),
            _ => self.read_pen().ok_or_else(|| "Schrift nicht lesbar".into()),
        }
    }

    fn put_pen(&mut self, p: Pen) -> Res<()> {
        self.pen = Some((self.at()?.0, p));
        self.use_pen(&p)
    }

    pub fn align(&self, a: Align) -> Res<()> {
        let n = match a {
            Align::Left => 0,
            Align::Center => 1,
            Align::Right => 2,
            Align::Block => 3,
        };
        self.sel()?.obj("ParagraphFormat")?.set("Alignment", A::I(n))
    }

    pub fn list(&mut self, l: List) -> Res<()> {
        let at = self.sel()?.at("Range.ListFormat")?;
        match l {
            List::Off => {
                at.call("RemoveNumbers", &[])?;
                Ok(())
            }
            l => {
                if at.get("ListType")?.int() != 0 {
                    at.call("RemoveNumbers", &[])?;
                }
                // The list starts on a line of its own.
                let b = self.before();
                if !b.is_empty() && !b.ends_with('\r') {
                    self.enter()?;
                }
                self.sel()?.at("Range.ListFormat")?.call(
                    if l == List::Bullets {
                        "ApplyBulletDefault"
                    } else {
                        "ApplyNumberDefault"
                    },
                    &[],
                )?;
                Ok(())
            }
        }
    }

    /// 1..3: a heading, 0: ordinary text.
    pub fn heading(&mut self, n: u8) -> Res<()> {
        // wdStyleHeading1 = -2, wdStyleNormal = -1
        self.sel()?.set("Style", A::I(-1 - i32::from(n)))?;
        self.pen = None;
        Ok(())
    }

    pub fn change(&mut self, s: i32, e: i32, c: &Change) -> Res<()> {
        let (cs, ce) = self.at()?;
        let pen = self.pen_now()?;
        let r = self.range(s, e)?;
        let f = r.obj("Font")?;
        match c {
            Change::Style(Style::Bold, on) => f.set("Bold", A::I(i32::from(*on)))?,
            Change::Style(Style::Italic, on) => f.set("Italic", A::I(i32::from(*on)))?,
            Change::Style(Style::Underline, on) => f.set("Underline", A::I(i32::from(*on)))?,
            Change::Size(n) => f.set("Size", A::F(f64::from(*n)))?,
            Change::Bigger => (0..2).try_for_each(|_| f.call("Grow", &[]).map(|_| ()))?,
            Change::Smaller => (0..2).try_for_each(|_| f.call("Shrink", &[]).map(|_| ()))?,
            Change::Upper => r.set("Case", A::I(1))?,
            Change::Lower => r.set("Case", A::I(0))?,
            Change::Capital => self.range(s, s + 1)?.set("Case", A::I(1))?,
            Change::Small => self.range(s, s + 1)?.set("Case", A::I(0))?,
            Change::Color(n) => f.set("Color", A::I(*n))?,
            Change::Plain => {
                f.call("Reset", &[])?;
            }
        }
        if cs == ce {
            // What is said next looks as it did before.
            self.pen = Some((cs, pen));
        }
        Ok(())
    }

    /// New text in place of `s..e`; the cursor stays behind the words it
    /// stood behind.
    pub fn replace(&mut self, s: i32, e: i32, new: &str) -> Res<i32> {
        let cur = self.at()?.1;
        let r = self.range(s, e)?;
        if new.is_empty() {
            r.call("Delete", &[])?;
        } else {
            r.set("Text", A::S(&new.replace('\n', "\r")))?;
        }
        let grown = new.chars().count() as i32 - (e - s);
        let to = if cur >= e { cur + grown } else { cur.min(s) };
        self.set_cursor(to)?;
        if let Some((_, p)) = self.pen {
            self.pen = Some((to, p));
        }
        Ok(grown)
    }

    /// Everything until `end_step` is one step for "rückgängig".
    pub fn begin_step(&self) {
        if let Ok(u) = self.doc.at("Application.UndoRecord") {
            let _ = u.call("StartCustomRecord", &[A::S("Windive-Diktat")]);
        }
    }

    pub fn end_step(&self) {
        if let Ok(u) = self.doc.at("Application.UndoRecord") {
            let _ = u.call("EndCustomRecord", &[]);
        }
    }

    pub fn undo(&self, back: bool) -> Res<bool> {
        Ok(self.doc.call(if back { "Undo" } else { "Redo" }, &[A::I(1)])?.yes())
    }

    /// Where the document is saved; "" when it never was.
    pub fn path(&self) -> String {
        if self.doc.text("Path").is_empty() {
            String::new()
        } else {
            self.doc.text("FullName")
        }
    }

    /// A free file name in Word's documents folder: nothing is overwritten.
    fn free_path(&self, name: &str, ext: &str) -> Res<std::path::PathBuf> {
        let dir = self
            .doc
            .at("Application.Options")?
            .call("DefaultFilePath", &[A::I(0)])?
            .str();
        let name = file_name(name);
        Ok((1..1000)
            .map(|i| {
                let n = if i == 1 { name.clone() } else { format!("{name} ({i})") };
                std::path::Path::new(&dir).join(format!("{n}.{ext}"))
            })
            .find(|p| !p.exists())
            .unwrap_or_default())
    }

    /// The first line with words in it, for a name.
    fn title(&self) -> String {
        let t = self.slice(0, 400);
        let line = t
            .split(['\r', '\u{b}'])
            .map(str::trim)
            .find(|l| l.len() > 3)
            .unwrap_or("Brief");
        line.split_whitespace().take(6).collect::<Vec<_>>().join(" ")
    }

    pub fn save(&self, name: Option<&str>) -> Res<String> {
        if name.is_none() && !self.path().is_empty() {
            self.doc.call("Save", &[])?;
            return Ok(self.path());
        }
        let auto = format!("{} {}", self.title(), today());
        let p = self.free_path(name.unwrap_or(&auto), "docx")?;
        // wdFormatXMLDocument
        self.doc.call("SaveAs2", &[A::S(&p.to_string_lossy()), A::I(12)])?;
        Ok(self.path())
    }

    pub fn pdf(&self) -> Res<String> {
        let name = match self.path() {
            p if p.is_empty() => format!("{} {}", self.title(), today()),
            p => std::path::Path::new(&p)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Brief".into()),
        };
        let p = self.free_path(&name, "pdf")?;
        let p = p.to_string_lossy().into_owned();
        self.doc.call("ExportAsFixedFormat", &[A::S(&p), A::I(17)])?;
        Ok(p)
    }

    pub fn print(&self) -> Res<()> {
        self.doc.call("PrintOut", &[]).map(|_| ())
    }

    pub fn printer(&self) -> String {
        self.doc
            .obj("Application")
            .map(|a| a.text("ActivePrinter"))
            .unwrap_or_default()
    }

    /// Words Word's spelling check does not know, with its first idea.
    pub fn spelling(&self) -> Res<Vec<(String, String)>> {
        let e = self.doc.obj("SpellingErrors")?;
        Ok(e.each()
            .take(8)
            .map(|r| {
                let better = r
                    .call("GetSpellingSuggestions", &[])
                    .and_then(|s| s.obj())
                    .and_then(|s| s.item(1))
                    .map(|s| s.text("Name"))
                    .unwrap_or_default();
                (r.text("Text"), better)
            })
            .collect())
    }

    #[cfg(test)]
    pub fn close_unsaved(self) {
        let _ = self.doc.set("Saved", A::B(true));
        let _ = self.doc.call("Close", &[A::B(false)]);
    }

    #[cfg(test)]
    pub fn look_at(&self, s: i32, e: i32, what: &str) -> i32 {
        self.range(s, e)
            .and_then(|r| r.obj("Font"))
            .and_then(|f| f.get(what))
            .map(|v| v.int())
            .unwrap_or(-1)
    }

    #[cfg(test)]
    pub fn on_new_instance() -> (Obj, Doc) {
        let app = Obj::start("Word.Application").unwrap();
        app.set("Visible", A::B(true)).unwrap();
        let doc = app.obj("Documents").unwrap().call("Add", &[]).unwrap().obj().unwrap();
        let win = doc.obj("ActiveWindow").unwrap();
        let top = HWND(win.get("Hwnd").unwrap().int() as isize as *mut _);
        (app, Doc::in_window(top).expect("Word window by its handle"))
    }
}

/// A name Windows takes.
fn file_name(s: &str) -> String {
    let n: String = s
        .chars()
        .map(|c| {
            if "\\/:*?\"<>|".contains(c) || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let n = n.split_whitespace().collect::<Vec<_>>().join(" ");
    let n: String = n.trim_matches([' ', '.', ',']).chars().take(80).collect();
    if n.is_empty() { "Brief".into() } else { n }
}

/// "22. Dezember 2026"
pub fn today() -> String {
    const M: [&str; 12] = [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ];
    // SAFETY: plain call.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{}. {} {}", t.wDay, M[(t.wMonth as usize - 1).min(11)], t.wYear)
}
