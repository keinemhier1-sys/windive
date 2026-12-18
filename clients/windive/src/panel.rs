//! The task window, drawn by hand: a dark panel with a header (name,
//! status, settings, close), the input field, the four modes, and a card
//! with the steps of the task in hand. Win32 controls would look like 1998
//! here; GDI paints all of it into one buffer, so nothing flickers. The only
//! real control is the input field, which ui.rs places on `input_rect`.
//!
//! The lines that used to go into a text box come in through `push`: a line
//! "> words" starts a task card, every other line is a step of it. The whole
//! history stays readable via "Verlauf" (a text file in Notepad), because
//! test logs get copied out of Windive.

use std::sync::Mutex;
use std::time::Instant;

use windows::Win32::Foundation::{COLORREF, HWND, RECT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx, GetClientRect, HICON};
use windows::core::PCWSTR;

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

pub const BG: COLORREF = rgb(0x15, 0x18, 0x1d);
pub const FIELD: COLORREF = rgb(0x1d, 0x21, 0x28);
pub const TEXT: COLORREF = rgb(0xe8, 0xec, 0xef);
pub const FAINT: COLORREF = rgb(0x6b, 0x73, 0x80);
const FIELD_LINE: COLORREF = rgb(0x2d, 0x33, 0x3c);
const CARD: COLORREF = rgb(0x1b, 0x1f, 0x25);
const LINE: COLORREF = rgb(0x26, 0x2b, 0x33);
const MUTED: COLORREF = rgb(0x8b, 0x93, 0xa1);
const TEAL: COLORREF = rgb(0x5d, 0xca, 0xa5);
const TEAL_RING: COLORREF = rgb(0x1d, 0x9e, 0x75);
const TEAL_DARK: COLORREF = rgb(0x0b, 0x2e, 0x26);
const TEAL_BAR: COLORREF = rgb(0x11, 0x23, 0x1e);
const TEAL_TEXT: COLORREF = rgb(0x9f, 0xe1, 0xcb);
const AMBER: COLORREF = rgb(0xfa, 0xc7, 0x75);
const RED: COLORREF = rgb(0xf0, 0x95, 0x95);
const RED_DOT: COLORREF = rgb(0xe2, 0x4b, 0x4a);
const RED_DARK: COLORREF = rgb(0x2b, 0x1d, 0x22);
const CORAL: COLORREF = rgb(0xf0, 0x99, 0x7b);
const CORAL_DARK: COLORREF = rgb(0x30, 0x1d, 0x16);
const SEG_ON: COLORREF = rgb(0x2b, 0x31, 0x3a);
const CHIP_LINE: COLORREF = rgb(0x3a, 0x41, 0x4c);

/// Segoe MDL2 Assets glyphs (Windows 10 and 11).
const G_SETTINGS: &str = "\u{E713}";
const G_CLOSE: &str = "\u{E8BB}";
const G_MIC: &str = "\u{E720}";
const G_CHECK: &str = "\u{E73E}";
const G_WARN: &str = "\u{E7BA}";
const G_CHAT: &str = "\u{E8BD}";
const G_LOG: &str = "\u{E8A5}";

/// Modes in the order of the switch; ui.rs maps the index to its menu id.
pub const MODES: [&str; 4] = ["Probe", "Zeigen", "Handeln", "Steuern"];
const MODE_TEXT: [&str; 4] = [
    "Probelauf: sagt nur, was es tun würde.",
    "Zeigt dir auf dem Bildschirm, wo es langgeht.",
    "Arbeitet im Hintergrund. Deine Maus bleibt frei.",
    "Übernimmt Maus und Tastatur. Esc zweimal stoppt.",
];

/// What the window shows besides the steps, read from ui.rs's state.
pub struct View<'a> {
    pub busy: bool,
    pub listening: bool,
    pub following: bool,
    pub mode: usize,
    pub target: Option<&'a str>,
    pub model: &'a str,
    pub brain: &'a str,
    pub hotkey: &'a str,
    pub icon: HICON,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    None,
    Caption,
    Close,
    Settings,
    Mic,
    Mode(usize),
    Stop,
    Log,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Plain,
    Warn,
    Fix,
}

struct Step {
    text: String,
    at: Instant,
    kind: Kind,
}

struct Panel {
    title: Option<String>,
    started: Option<Instant>,
    ended: Option<Instant>,
    steps: Vec<Step>,
    note: Option<String>,
    log: Vec<String>,
}

static PANEL: Mutex<Panel> = Mutex::new(Panel {
    title: None,
    started: None,
    ended: None,
    steps: Vec::new(),
    note: None,
    log: Vec::new(),
});

static DPI: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(96);

fn panel() -> std::sync::MutexGuard<'static, Panel> {
    PANEL.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_dpi(dpi: i32) {
    DPI.store(dpi.max(96), std::sync::atomic::Ordering::Relaxed);
}

fn sc(v: i32) -> i32 {
    v * DPI.load(std::sync::atomic::Ordering::Relaxed) / 96
}

fn kind_of(line: &str) -> Kind {
    let l = line.to_lowercase();
    if line.starts_with('→') || line.starts_with('↳') || l.contains("korrektur") {
        Kind::Fix
    } else if line.starts_with('⚠')
        || line.starts_with('✗')
        || [
            "fehler",
            "ging nicht",
            "nicht gefunden",
            "wurde weder",
            "konnte nicht",
            "fehlgeschlagen",
        ]
        .iter()
        .any(|w| l.contains(w))
    {
        Kind::Warn
    } else {
        Kind::Plain
    }
}

/// Lines for the window: "> words" starts a task, the rest are its steps.
pub fn push(text: &str) {
    let now = Instant::now();
    let mut p = panel();
    for line in text.split(['\r', '\n']) {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        p.log.push(t.to_string());
        if p.log.len() > 3000 {
            p.log.drain(..500);
        }
        if let Some(task) = t.strip_prefix("> ") {
            p.title = Some(task.trim().to_string());
            p.started = Some(now);
            p.ended = None;
            p.steps.clear();
        } else {
            p.steps.push(Step {
                text: t.to_string(),
                at: now,
                kind: kind_of(t),
            });
            if p.steps.len() > 80 {
                p.steps.remove(0);
            }
        }
    }
}

pub fn task_ended() {
    let mut p = panel();
    if p.started.is_some() && p.ended.is_none() {
        p.ended = Some(Instant::now());
    }
}

/// A line that stands in for the info line until `None` (listening, the
/// next take of the code word).
pub fn set_note(note: Option<&str>) {
    panel().note = note.map(str::to_string);
}

/// Everything pushed so far, one line each, for the "Verlauf" file.
pub fn log_text() -> String {
    let mut s = panel().log.join("\r\n");
    s.push_str("\r\n");
    s
}

struct Layout {
    close: RECT,
    settings: RECT,
    input: RECT,
    mic: RECT,
    chip: RECT,
    seg: RECT,
    desc: RECT,
    info: RECT,
    divider: i32,
    label: RECT,
    card: RECT,
    stop: RECT,
    bar: Option<RECT>,
}

fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

fn layout(w: i32, h: i32, following: bool) -> Layout {
    let p = sc(16);
    let close = rect(w - p - sc(26), sc(13), w - p, sc(39));
    let settings = rect(close.left - sc(32), sc(13), close.left - sc(6), sc(39));
    let input = rect(p, sc(52), w - p, sc(100));
    let mic = rect(p + sc(8), sc(60), p + sc(40), sc(92));
    let chip = rect(w - p - sc(10) - sc(80), sc(64), w - p - sc(10), sc(88));
    let seg = rect(p, sc(110), w - p, sc(144));
    let desc = rect(p + sc(2), sc(150), w - p, sc(169));
    let info = rect(p + sc(2), sc(169), w - p, sc(188));
    let bar = following.then(|| rect(0, h - sc(38), w, h));
    let bottom = bar.map_or(h, |b| b.top) - sc(14);
    let card = rect(p, sc(224), w - p, bottom.max(sc(300)));
    let stop = rect(
        card.right - sc(14) - sc(80),
        card.top + sc(11),
        card.right - sc(14),
        card.top + sc(37),
    );
    Layout {
        close,
        settings,
        input,
        mic,
        chip,
        seg,
        desc,
        info,
        divider: sc(198),
        label: rect(p + sc(2), sc(204), w - p, sc(220)),
        card,
        stop,
        bar,
    }
}

fn client(h: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    // SAFETY: valid out pointer, live window.
    unsafe {
        let _ = GetClientRect(h, &mut r);
    }
    (r.right, r.bottom)
}

/// Where ui.rs puts the input field (inside the drawn box).
pub fn input_rect(h: HWND) -> RECT {
    let (w, hh) = client(h);
    let l = layout(w, hh, false);
    let mid = (l.input.top + l.input.bottom) / 2;
    rect(l.mic.right + sc(12), mid - sc(11), l.chip.left - sc(10), mid + sc(11))
}

fn inside(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// What a point in the client area is.
pub fn hit(h: HWND, x: i32, y: i32, busy: bool, following: bool) -> Hit {
    let (w, hh) = client(h);
    let l = layout(w, hh, following);
    if inside(&l.close, x, y) {
        return Hit::Close;
    }
    if inside(&l.settings, x, y) {
        return Hit::Settings;
    }
    if y < sc(48) {
        return Hit::Caption;
    }
    if inside(&l.mic, x, y) {
        return Hit::Mic;
    }
    if inside(&l.seg, x, y) {
        let each = (l.seg.right - l.seg.left) / MODES.len() as i32;
        return Hit::Mode((((x - l.seg.left) / each.max(1)) as usize).min(MODES.len() - 1));
    }
    if inside(&l.stop, x, y) {
        return if busy { Hit::Stop } else { Hit::Log };
    }
    Hit::None
}

// ---- drawing ---------------------------------------------------------------

fn font(size: i32, weight: i32, face: &str) -> HFONT {
    static FONTS: Mutex<Vec<(i32, i32, String, isize)>> = Mutex::new(Vec::new());
    let size = sc(size);
    let mut fonts = FONTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(f) = fonts.iter().find(|f| f.0 == size && f.1 == weight && f.2 == face) {
        return HFONT(f.3 as *mut _);
    }
    let name: Vec<u16> = face.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a font that lives until the process ends.
    let f = unsafe {
        CreateFontW(
            -size,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            PCWSTR(name.as_ptr()),
        )
    };
    fonts.push((size, weight, face.to_string(), f.0 as isize));
    f
}

fn ui(size: i32) -> HFONT {
    font(size, 400, "Segoe UI")
}
fn bold(size: i32) -> HFONT {
    font(size, 600, "Segoe UI")
}
fn mono(size: i32) -> HFONT {
    font(size, 400, "Cascadia Mono")
}
fn glyphs(size: i32) -> HFONT {
    font(size, 400, "Segoe MDL2 Assets")
}

struct Dc(HDC);

impl Dc {
    fn round(&self, r: RECT, radius: i32, fill: COLORREF, border: Option<COLORREF>) {
        // SAFETY: GDI objects made, selected, restored and deleted here.
        unsafe {
            let brush = CreateSolidBrush(fill);
            let pen = CreatePen(PS_SOLID, 1, border.unwrap_or(fill));
            let ob = SelectObject(self.0, brush.into());
            let op = SelectObject(self.0, pen.into());
            let d = sc(radius) * 2;
            let _ = RoundRect(self.0, r.left, r.top, r.right, r.bottom, d, d);
            SelectObject(self.0, ob);
            SelectObject(self.0, op);
            let _ = DeleteObject(brush.into());
            let _ = DeleteObject(pen.into());
        }
    }

    fn ring(&self, r: RECT, width: i32, color: COLORREF) {
        // SAFETY: as in `round`.
        unsafe {
            let pen = CreatePen(PS_SOLID, sc(width), color);
            let op = SelectObject(self.0, pen.into());
            let ob = SelectObject(self.0, GetStockObject(NULL_BRUSH));
            let _ = Ellipse(self.0, r.left, r.top, r.right, r.bottom);
            SelectObject(self.0, ob);
            SelectObject(self.0, op);
            let _ = DeleteObject(pen.into());
        }
    }

    fn dot(&self, cx: i32, cy: i32, radius: i32, color: COLORREF) {
        let r = sc(radius);
        self.round(rect(cx - r, cy - r, cx + r + 1, cy + r + 1), radius, color, None);
    }

    fn text(&self, s: &str, mut r: RECT, f: HFONT, color: COLORREF, flags: DRAW_TEXT_FORMAT) {
        let mut w: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: a live DC and a text buffer that outlives the call.
        unsafe {
            SelectObject(self.0, f.into());
            SetTextColor(self.0, color);
            DrawTextW(
                self.0,
                &mut w,
                &mut r,
                flags | DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
            );
        }
    }

    fn width(&self, s: &str, f: HFONT) -> i32 {
        let w: Vec<u16> = s.encode_utf16().collect();
        let mut size = SIZE::default();
        // SAFETY: a live DC and buffer.
        unsafe {
            SelectObject(self.0, f.into());
            let _ = GetTextExtentPoint32W(self.0, &w, &mut size);
        }
        size.cx
    }

    fn fill(&self, r: RECT, color: COLORREF) {
        // SAFETY: a brush made and deleted here.
        unsafe {
            let b = CreateSolidBrush(color);
            FillRect(self.0, &r, b);
            let _ = DeleteObject(b.into());
        }
    }
}

fn clock(d: std::time::Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

fn secs(d: std::time::Duration) -> String {
    format!("{:.1} s", d.as_secs_f32()).replace('.', ",")
}

/// Paints the whole window (WM_PAINT).
pub fn paint(h: HWND, v: &View) {
    let (w, hh) = client(h);
    let l = layout(w, hh, v.following);
    // SAFETY: Begin/EndPaint pair; an off-screen bitmap made, blitted and
    // deleted within this call.
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let screen = BeginPaint(h, &mut ps);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w.max(1), hh.max(1));
        let old = SelectObject(mem, bmp.into());
        SetBkMode(mem, TRANSPARENT);
        draw(&Dc(mem), w, hh, &l, v);
        let _ = BitBlt(screen, 0, 0, w, hh, Some(mem), 0, 0, SRCCOPY);
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        let _ = EndPaint(h, &ps);
    }
}

fn draw(dc: &Dc, w: i32, h: i32, l: &Layout, v: &View) {
    let p = sc(16);
    dc.fill(rect(0, 0, w, h), BG);

    // Header: icon, name, status, settings, close.
    // SAFETY: drawing a live icon into a live DC.
    unsafe {
        let _ = DrawIconEx(dc.0, p, sc(14), v.icon, sc(24), sc(24), 0, None, DI_NORMAL);
    }
    dc.text(
        "Windive",
        rect(p + sc(34), sc(10), w / 2, sc(42)),
        bold(16),
        TEXT,
        DT_LEFT,
    );
    let (label, dot, bg, fg) = if v.listening {
        ("Hört zu", CORAL, CORAL_DARK, CORAL)
    } else if v.busy {
        ("Arbeitet", TEAL, TEAL_DARK, TEAL_TEXT)
    } else if v.following {
        ("Gespräch", TEAL, TEAL_DARK, TEAL_TEXT)
    } else {
        ("Bereit", MUTED, FIELD, MUTED)
    };
    let pw = dc.width(label, ui(12)) + sc(30);
    let pill = rect(l.settings.left - sc(8) - pw, sc(14), l.settings.left - sc(8), sc(38));
    dc.round(pill, 12, bg, None);
    dc.dot(pill.left + sc(12), (pill.top + pill.bottom) / 2, 3, dot);
    dc.text(
        label,
        rect(pill.left + sc(21), pill.top, pill.right, pill.bottom),
        ui(12),
        fg,
        DT_LEFT,
    );
    dc.text(G_SETTINGS, l.settings, glyphs(15), MUTED, DT_CENTER);
    dc.text(G_CLOSE, l.close, glyphs(12), MUTED, DT_CENTER);

    // Input: mic ring, the field (a real control on top), the shortcut chip.
    dc.round(l.input, 12, FIELD, Some(FIELD_LINE));
    dc.ring(l.mic, 2, if v.listening { CORAL } else { TEAL_RING });
    dc.text(
        G_MIC,
        l.mic,
        glyphs(15),
        if v.listening { CORAL } else { TEAL },
        DT_CENTER,
    );
    let chip_text = v.hotkey.replace("Leertaste", "Leer");
    let cw = dc.width(&chip_text, mono(11)) + sc(14);
    let chip = rect(l.chip.right - cw, l.chip.top, l.chip.right, l.chip.bottom);
    dc.round(chip, 6, FIELD, Some(CHIP_LINE));
    dc.text(&chip_text, chip, mono(11), MUTED, DT_CENTER);

    // Modes.
    dc.round(l.seg, 10, FIELD, None);
    let each = (l.seg.right - l.seg.left - sc(6)) / MODES.len() as i32;
    for (i, name) in MODES.iter().enumerate() {
        let x = l.seg.left + sc(3) + each * i as i32;
        let r = rect(x, l.seg.top + sc(3), x + each, l.seg.bottom - sc(3));
        if i == v.mode {
            dc.round(r, 8, SEG_ON, None);
            dc.text(name, r, bold(13), TEXT, DT_CENTER);
        } else {
            dc.text(name, r, ui(13), MUTED, DT_CENTER);
        }
    }
    dc.text(MODE_TEXT[v.mode.min(3)], l.desc, ui(12), MUTED, DT_LEFT);
    let note = panel().note.clone();
    match note {
        Some(n) => dc.text(&n, l.info, ui(12), AMBER, DT_LEFT),
        None if v.busy => dc.text(
            "„Stopp“ oder Esc zweimal hält an · einfach dazwischenreden",
            l.info,
            ui(12),
            FAINT,
            DT_LEFT,
        ),
        None => {
            let mut s = format!("Ziel: {}", v.target.unwrap_or("ganzer Bildschirm"));
            if !v.model.is_empty() {
                s.push_str(&format!("  ·  {}", v.model));
            }
            if !v.brain.is_empty() {
                s.push_str(&format!("  ·  {}", v.brain));
            }
            dc.text(&s, l.info, ui(12), FAINT, DT_LEFT);
        }
    }
    dc.fill(rect(0, l.divider, w, l.divider + 1), LINE);

    // The task card.
    let p_ = panel();
    dc.text(
        if v.busy { "Jetzt" } else { "Zuletzt" },
        l.label,
        ui(12),
        FAINT,
        DT_LEFT,
    );
    dc.round(l.card, 12, CARD, Some(LINE));
    let c = l.card;
    let head = rect(c.left + sc(14), c.top + sc(10), l.stop.left - sc(52), c.top + sc(38));
    match &p_.title {
        Some(t) => dc.text(&format!("„{t}“"), head, bold(14), TEXT, DT_LEFT),
        None => dc.text("Noch kein Auftrag", head, bold(14), TEXT, DT_LEFT),
    }
    if let Some(start) = p_.started {
        let end = p_.ended.unwrap_or_else(Instant::now);
        let t = rect(l.stop.left - sc(52), l.stop.top, l.stop.left - sc(6), l.stop.bottom);
        dc.text(&clock(end - start), t, mono(12), MUTED, DT_RIGHT);
    }
    if v.busy {
        dc.round(l.stop, 13, RED_DARK, None);
        let cy = (l.stop.top + l.stop.bottom) / 2;
        dc.round(
            rect(l.stop.left + sc(12), cy - sc(4), l.stop.left + sc(20), cy + sc(4)),
            2,
            RED_DOT,
            None,
        );
        dc.text(
            "Stopp",
            rect(l.stop.left + sc(26), l.stop.top, l.stop.right, l.stop.bottom),
            bold(12),
            RED,
            DT_LEFT,
        );
    } else {
        dc.round(l.stop, 13, FIELD, None);
        dc.text(
            G_LOG,
            rect(l.stop.left + sc(10), l.stop.top, l.stop.left + sc(26), l.stop.bottom),
            glyphs(12),
            MUTED,
            DT_CENTER,
        );
        dc.text(
            "Verlauf",
            rect(l.stop.left + sc(30), l.stop.top, l.stop.right, l.stop.bottom),
            ui(12),
            MUTED,
            DT_LEFT,
        );
    }

    let row = sc(26);
    let top = c.top + sc(46);
    let fit = ((c.bottom - sc(10) - top) / row).max(0) as usize;
    let steps = &p_.steps;
    if steps.is_empty() {
        let hint = if p_.title.is_some() {
            "verstehe …"
        } else {
            "Sag dein Codewort, halte die rechte Strg-Taste oder tippe oben."
        };
        dc.text(
            hint,
            rect(c.left + sc(14), top, c.right - sc(14), top + row),
            ui(13),
            FAINT,
            DT_LEFT,
        );
    }
    let from = steps.len().saturating_sub(fit);
    for (n, (i, s)) in steps.iter().enumerate().skip(from).enumerate() {
        let y = top + row * n as i32;
        let running = v.busy && i + 1 == steps.len();
        let icon = rect(c.left + sc(12), y, c.left + sc(32), y + row);
        let cy = y + row / 2;
        let text_color = match s.kind {
            Kind::Warn => RED,
            Kind::Fix => AMBER,
            Kind::Plain if running => TEXT,
            Kind::Plain => rgb(0xc9, 0xcf, 0xd6),
        };
        match (s.kind, running) {
            (Kind::Warn, _) => dc.text(G_WARN, icon, glyphs(13), RED, DT_CENTER),
            (Kind::Fix, _) => dc.text("↳", icon, ui(15), AMBER, DT_CENTER),
            (Kind::Plain, true) => {
                let cx = (icon.left + icon.right) / 2;
                dc.ring(rect(cx - sc(7), cy - sc(7), cx + sc(8), cy + sc(8)), 2, TEAL);
                dc.dot(cx, cy, 2, TEAL);
            }
            (Kind::Plain, false) => dc.text(G_CHECK, icon, glyphs(12), TEAL, DT_CENTER),
        }
        let f = if running { bold(13) } else { ui(13) };
        dc.text(
            &s.text,
            rect(c.left + sc(42), y, c.right - sc(66), y + row),
            f,
            text_color,
            DT_LEFT,
        );
        let time = if running {
            Some(("läuft".to_string(), TEAL))
        } else {
            let next = steps.get(i + 1).map(|n| n.at).or(p_.ended);
            next.map(|t| (secs(t - s.at), FAINT))
        };
        if let Some((t, col)) = time {
            dc.text(
                &t,
                rect(c.right - sc(66), y, c.right - sc(14), y + row),
                mono(11),
                col,
                DT_RIGHT,
            );
        }
    }
    drop(p_);

    if let Some(bar) = l.bar {
        dc.fill(bar, TEAL_BAR);
        dc.text(
            G_CHAT,
            rect(p, bar.top, p + sc(20), bar.bottom),
            glyphs(13),
            TEAL_TEXT,
            DT_LEFT,
        );
        dc.text(
            "Gespräch offen · einfach weitersprechen",
            rect(p + sc(26), bar.top, w - p, bar.bottom),
            ui(12),
            TEAL_TEXT,
            DT_LEFT,
        );
        dc.text(
            "„Danke“ beendet",
            rect(p, bar.top, w - p, bar.bottom),
            ui(12),
            TEAL,
            DT_RIGHT,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_line_starts_a_card_and_the_rest_are_its_steps() {
        push("\r\n> schreib Anna eine Mail");
        push(
            "Outlook geöffnet\r\nverstehe die Korrektur …\r\n„Rechner“ wurde weder als Programm noch im Startmenü gefunden",
        );
        let p = panel();
        assert_eq!(p.title.as_deref(), Some("schreib Anna eine Mail"));
        let kinds: Vec<Kind> = p.steps.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, [Kind::Plain, Kind::Fix, Kind::Warn]);
        assert!(p.log.iter().any(|l| l == "> schreib Anna eine Mail"));
    }
}
