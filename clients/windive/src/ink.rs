//! Guide mode on screen: what the brain points at and draws ("point X Y
//! "Hier klicken"", circle, arrow, highlight) as a glowing overlay over the
//! app, with the labels on dark tags. The overlay is one layered,
//! click-through window just as big as the drawings; it never takes a click
//! or the focus and is left out of screenshots, so the model never sees its
//! own ink. The drawings stay until `clear`, the next task, or a while after
//! the run.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use freefall_client_core::show::Shown;

/// Ink colour: Windi's blue.
const INK: [f32; 3] = [59.0, 130.0, 246.0];
/// After the run the drawings stay this long (the user follows them).
pub const KEEP_AFTER_RUN: Duration = Duration::from_secs(45);
/// And never longer than this after the last one came.
const KEEP_MAX: Duration = Duration::from_secs(180);

struct State {
    shapes: Vec<Shown>,
    last: Option<Instant>,
    until: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State {
    shapes: Vec::new(),
    last: None,
    until: None,
});

/// A new drawing (any thread). `clear` empties the board.
pub fn push(s: Shown) {
    if let Ok(mut st) = STATE.lock() {
        if s == Shown::Clear {
            st.shapes.clear();
        } else {
            st.shapes.push(s);
            // At most a dozen: an old drawing goes when a new one comes.
            let n = st.shapes.len();
            if n > 12 {
                st.shapes.drain(..n - 12);
            }
        }
        st.last = Some(Instant::now());
        st.until = None;
    }
    #[cfg(windows)]
    win::changed();
}

/// Wipe everything now (a new task starts).
pub fn clear() {
    push(Shown::Clear);
}

/// The run ended: keep the drawings a while, then let them go.
pub fn run_ended() {
    if let Ok(mut st) = STATE.lock()
        && !st.shapes.is_empty()
    {
        st.until = Some(Instant::now() + KEEP_AFTER_RUN);
    }
}

fn expired(st: &State, now: Instant) -> bool {
    !st.shapes.is_empty()
        && (st.until.is_some_and(|u| now >= u) || st.last.is_some_and(|l| now.duration_since(l) >= KEEP_MAX))
}

/// The screen rectangle a shape needs, its glow included (x0, y0, x1, y1).
fn bounds(s: &Shown, px: f32) -> Option<[f32; 4]> {
    let m = 14.0 * px;
    let b = match *s {
        Shown::Point { x, y, .. } => {
            let (x, y) = (x as f32, y as f32);
            [x - 26.0 * px, y - 26.0 * px, x + 26.0 * px, y + 26.0 * px]
        }
        Shown::Circle { x, y, r } => {
            let (x, y, r) = (x as f32, y as f32, r as f32);
            [x - r - m, y - r - m, x + r + m, y + r + m]
        }
        Shown::Arrow { x1, y1, x2, y2, .. } => {
            let (x1, y1, x2, y2) = (x1 as f32, y1 as f32, x2 as f32, y2 as f32);
            [
                x1.min(x2) - m * 2.0,
                y1.min(y2) - m * 2.0,
                x1.max(x2) + m * 2.0,
                y1.max(y2) + m * 2.0,
            ]
        }
        Shown::Rect { x, y, w, h, .. } => {
            let (x, y, w, h) = (x as f32, y as f32, w as f32, h as f32);
            [x - m, y - m, x + w + m, y + h + m]
        }
        Shown::Clear => return None,
    };
    Some(b)
}

/// Where a shape's label tag sits: its top-left corner in screen pixels.
fn label_at(s: &Shown, px: f32, tag_h: f32) -> Option<(f32, f32, &str)> {
    match s {
        Shown::Point { x, y, label } if !label.is_empty() => {
            Some((*x as f32 + 22.0 * px, *y as f32 + 14.0 * px, label))
        }
        Shown::Arrow { x1, y1, label, .. } if !label.is_empty() => {
            Some((*x1 as f32 + 8.0 * px, *y1 as f32 - tag_h - 8.0 * px, label))
        }
        Shown::Rect { x, y, label, .. } if !label.is_empty() => Some((*x as f32, *y as f32 - tag_h - 6.0 * px, label)),
        _ => None,
    }
}

/// Distance from p to the segment a-b.
fn seg(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = (dx * dx + dy * dy).max(1e-6);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0);
    ((p[0] - a[0] - t * dx).powi(2) + (p[1] - a[1] - t * dy).powi(2)).sqrt()
}

/// Signed distance to a rounded box centred at c with half size h.
fn rbox(p: [f32; 2], c: [f32; 2], h: [f32; 2], r: f32) -> f32 {
    let qx = (p[0] - c[0]).abs() - h[0] + r;
    let qy = (p[1] - c[1]).abs() - h[1] + r;
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

/// "Over" a premultiplied BGRA pixel with colour c at alpha a.
fn over(px: &mut [u8], c: [f32; 3], a: f32) {
    if a <= 0.002 {
        return;
    }
    let a = a.min(1.0);
    let keep = 1.0 - a;
    px[0] = (c[2] * a + px[0] as f32 * keep).round() as u8;
    px[1] = (c[1] * a + px[1] as f32 * keep).round() as u8;
    px[2] = (c[0] * a + px[2] as f32 * keep).round() as u8;
    px[3] = (255.0 * a + px[3] as f32 * keep).round() as u8;
}

/// Paint the shapes into a premultiplied BGRA buffer of w x h pixels whose
/// top-left is the screen point `origin`; `px` is the screen scale (1 at
/// 96 dpi). Labels are not drawn here (GDI does text).
pub fn paint(buf: &mut [u8], w: usize, h: usize, origin: [f32; 2], shapes: &[Shown], px: f32) {
    let stroke = 2.2 * px; // half width of a line
    let glow = 9.0 * px;
    for s in shapes {
        let Some(b) = bounds(s, px) else { continue };
        let x0 = ((b[0] - origin[0]).floor().max(0.0)) as usize;
        let y0 = ((b[1] - origin[1]).floor().max(0.0)) as usize;
        let x1 = ((b[2] - origin[0]).ceil().max(0.0) as usize).min(w);
        let y1 = ((b[3] - origin[1]).ceil().max(0.0) as usize).min(h);
        for yy in y0..y1 {
            for xx in x0..x1 {
                let p = [origin[0] + xx as f32 + 0.5, origin[1] + yy as f32 + 0.5];
                // d: distance to the stroke's centre line; fill: inside a solid part.
                let (d, fill) = match *s {
                    Shown::Point { x, y, .. } => {
                        let r = ((p[0] - x as f32).powi(2) + (p[1] - y as f32).powi(2)).sqrt();
                        ((r - 15.0 * px).abs(), r - 5.5 * px)
                    }
                    Shown::Circle { x, y, r } => {
                        let d = ((p[0] - x as f32).powi(2) + (p[1] - y as f32).powi(2)).sqrt();
                        ((d - r as f32).abs(), f32::MAX)
                    }
                    Shown::Rect { x, y, w, h, .. } => {
                        let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
                        let d = rbox(p, [x as f32 + hw, y as f32 + hh], [hw, hh], 8.0 * px);
                        (d.abs(), f32::MAX)
                    }
                    Shown::Arrow { x1, y1, x2, y2, .. } => {
                        let (a, t) = ([x1 as f32, y1 as f32], [x2 as f32, y2 as f32]);
                        let (dx, dy) = (t[0] - a[0], t[1] - a[1]);
                        let len = (dx * dx + dy * dy).sqrt().max(1e-3);
                        let (ux, uy) = (dx / len, dy / len);
                        let head = (14.0 * px).min(len * 0.5);
                        let back = [t[0] - ux * head, t[1] - uy * head];
                        let l = [back[0] - uy * head * 0.6, back[1] + ux * head * 0.6];
                        let r = [back[0] + uy * head * 0.6, back[1] - ux * head * 0.6];
                        let d = seg(p, a, back).min(seg(p, t, l)).min(seg(p, t, r));
                        (d, f32::MAX)
                    }
                    Shown::Clear => continue,
                };
                let i = (yy * w + xx) * 4;
                let px_ = &mut buf[i..i + 4];
                let edge = d - stroke;
                if edge < glow {
                    let g = (1.0 - edge.max(0.0) / glow).powi(2) * 0.38;
                    over(px_, INK, g);
                }
                over(
                    px_,
                    [255.0, 255.0, 255.0],
                    (stroke + 1.4 * px - d).clamp(0.0, 1.0) * 0.9,
                );
                over(px_, INK, (stroke + 0.5 - d).clamp(0.0, 1.0));
                if fill < 1.0 {
                    over(px_, INK, (0.5 - fill).clamp(0.0, 1.0));
                }
            }
        }
    }
}

#[cfg(windows)]
pub use win::create;

#[cfg(windows)]
mod win {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CLEARTYPE_QUALITY,
        CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS,
        DT_NOPREFIX, DT_SINGLELINE, DeleteDC, DeleteObject, DrawTextW, FF_DONTCARE, FW_SEMIBOLD, GdiFlush, GetDC,
        GetTextExtentPoint32W, HFONT, OUT_DEFAULT_PRECIS, ReleaseDC, SelectObject, SetBkMode, SetTextColor,
        TRANSPARENT,
    };
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    const WM_INK: u32 = WM_APP + 41;
    const TIMER: usize = 1;
    static HWND_: AtomicIsize = AtomicIsize::new(0);
    static PENDING: AtomicBool = AtomicBool::new(false);
    static SCALE: Mutex<f32> = Mutex::new(1.0);
    static FONT: AtomicIsize = AtomicIsize::new(0);

    /// Create the overlay on the UI thread; `px`: the screen scale.
    pub fn create(px: f32) {
        *SCALE.lock().unwrap() = px;
        // SAFETY: standard window setup on this thread.
        unsafe {
            let instance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc_),
                hInstance: instance.into(),
                lpszClassName: w!("WindiveInk"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let Ok(hwnd) = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                w!("WindiveInk"),
                w!("Windive zeigt"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance.into()),
                None,
            ) else {
                return;
            };
            if !crate::companion::demo_asked() {
                let _ = SetWindowDisplayAffinity(hwnd, WINDOW_DISPLAY_AFFINITY(0x11));
            }
            let font = CreateFontW(
                -(15.0 * px).round() as i32,
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                FF_DONTCARE.0 as u32,
                w!("Segoe UI"),
            );
            FONT.store(font.0 as isize, Ordering::Relaxed);
            HWND_.store(hwnd.0 as isize, Ordering::Relaxed);
            SetTimer(Some(hwnd), TIMER, 1000, None);
        }
    }

    /// From any thread: redraw on the UI thread (once per burst).
    pub fn changed() {
        let h = HWND_.load(Ordering::Relaxed);
        if h != 0 && !PENDING.swap(true, Ordering::AcqRel) {
            // SAFETY: posting to our own window; a closed one just fails.
            unsafe {
                let _ = PostMessageW(Some(HWND(h as *mut _)), WM_INK, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn redraw(hwnd: HWND) {
        PENDING.store(false, Ordering::Release);
        let shapes = STATE.lock().map(|s| s.shapes.clone()).unwrap_or_default();
        // SAFETY: hiding our own window.
        if shapes.is_empty() {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            return;
        }
        let px = *SCALE.lock().unwrap();
        let font = HFONT(FONT.load(Ordering::Relaxed) as *mut _);
        // SAFETY: GDI on this thread; every handle made here is freed here,
        // and the DIB's bits are used only while it lives.
        unsafe {
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            ReleaseDC(None, screen);
            let old_font = SelectObject(dc, font.into());
            let pad = [9.0 * px, 5.0 * px];
            let mut tags = Vec::new();
            let mut area = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            let mut grow = |b: [f32; 4]| {
                area = [
                    area[0].min(b[0]),
                    area[1].min(b[1]),
                    area[2].max(b[2]),
                    area[3].max(b[3]),
                ];
            };
            for s in &shapes {
                if let Some(b) = bounds(s, px) {
                    grow(b);
                }
            }
            for s in &shapes {
                let text = match s {
                    Shown::Point { label, .. } | Shown::Arrow { label, .. } | Shown::Rect { label, .. } => label,
                    _ => continue,
                };
                if text.is_empty() {
                    continue;
                }
                let t = wide(text);
                let mut size = SIZE::default();
                let _ = GetTextExtentPoint32W(dc, &t, &mut size);
                let tag_h = size.cy as f32 + 2.0 * pad[1];
                let Some((x, y, _)) = label_at(s, px, tag_h) else {
                    continue;
                };
                let tw = size.cx as f32 + 2.0 * pad[0];
                tags.push(([x, y, x + tw, y + tag_h], t));
                grow([x - 2.0, y - 2.0, x + tw + 2.0, y + tag_h + 2.0]);
            }
            // Keep it on the virtual screen.
            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN) as f32;
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN) as f32;
            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN) as f32;
            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN) as f32;
            let x0 = area[0].max(vx).floor();
            let y0 = area[1].max(vy).floor();
            let w = (area[2].min(vx + vw) - x0).ceil().max(1.0) as i32;
            let h = (area[3].min(vy + vh) - y0).ceil().max(1.0) as i32;
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                SelectObject(dc, old_font);
                let _ = DeleteDC(dc);
                return;
            };
            let old_bmp = SelectObject(dc, bmp.into());
            let buf = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
            buf.fill(0);
            paint(buf, w as usize, h as usize, [x0, y0], &shapes, px);
            // Tags: a dark rounded plate, then the text on it with GDI,
            // then the plate made opaque again (GDI leaves alpha at 0).
            let plate = [31.0, 41.0, 55.0];
            for (r, _) in &tags {
                let c = [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
                let hs = [(r[2] - r[0]) / 2.0, (r[3] - r[1]) / 2.0];
                for yy in (r[1] - y0).floor().max(0.0) as i32..((r[3] - y0).ceil() as i32).min(h) {
                    for xx in (r[0] - x0).floor().max(0.0) as i32..((r[2] - x0).ceil() as i32).min(w) {
                        let p = [x0 + xx as f32 + 0.5, y0 + yy as f32 + 0.5];
                        let d = rbox(p, c, hs, hs[1].min(8.0 * px));
                        let i = ((yy * w + xx) * 4) as usize;
                        over(&mut buf[i..i + 4], plate, (0.5 - d).clamp(0.0, 1.0));
                    }
                }
            }
            let _ = GdiFlush();
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0x00FF_FFFF));
            for (r, t) in &tags {
                let mut rc = RECT {
                    left: (r[0] - x0 + pad[0]).round() as i32,
                    top: (r[1] - y0 + pad[1]).round() as i32,
                    right: (r[2] - x0).round() as i32,
                    bottom: (r[3] - y0).round() as i32,
                };
                let mut t = t.clone();
                DrawTextW(dc, &mut t, &mut rc, DT_SINGLELINE | DT_NOPREFIX);
            }
            let _ = GdiFlush();
            for (r, _) in &tags {
                let c = [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
                let hs = [(r[2] - r[0]) / 2.0, (r[3] - r[1]) / 2.0];
                for yy in (r[1] - y0).floor().max(0.0) as i32..((r[3] - y0).ceil() as i32).min(h) {
                    for xx in (r[0] - x0).floor().max(0.0) as i32..((r[2] - x0).ceil() as i32).min(w) {
                        let p = [x0 + xx as f32 + 0.5, y0 + yy as f32 + 0.5];
                        if rbox(p, c, hs, hs[1].min(8.0 * px)) < -0.5 {
                            buf[((yy * w + xx) * 4 + 3) as usize] = 255;
                        }
                    }
                }
            }
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&POINT {
                    x: x0 as i32,
                    y: y0 as i32,
                }),
                Some(&SIZE { cx: w, cy: h }),
                Some(dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(dc, old_bmp);
            SelectObject(dc, old_font);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_INK => {
                redraw(h);
                LRESULT(0)
            }
            WM_TIMER => {
                let gone = STATE.lock().is_ok_and(|mut st| {
                    let e = expired(&st, Instant::now());
                    if e {
                        st.shapes.clear();
                        st.until = None;
                    }
                    e
                });
                if gone {
                    redraw(h);
                }
                LRESULT(0)
            }
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            // SAFETY: default handling for everything else.
            _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(buf: &[u8], w: usize, x: usize, y: usize) -> u8 {
        buf[(y * w + x) * 4 + 3]
    }

    #[test]
    fn a_point_draws_a_ring_and_a_dot_and_leaves_the_rest_clear() {
        let (w, h) = (100, 100);
        let mut buf = vec![0u8; w * h * 4];
        paint(
            &mut buf,
            w,
            h,
            [0.0, 0.0],
            &[Shown::Point {
                x: 50.0,
                y: 50.0,
                label: "OK".into(),
            }],
            1.0,
        );
        assert!(alpha(&buf, w, 50, 50) > 240, "the dot");
        assert!(alpha(&buf, w, 65, 50) > 200, "the ring");
        assert!(alpha(&buf, w, 59, 50) < 160, "between dot and ring it is light");
        assert_eq!(alpha(&buf, w, 2, 2), 0, "far away nothing");
    }

    #[test]
    fn an_arrow_and_a_box_draw_their_outline() {
        let (w, h) = (200, 120);
        let mut buf = vec![0u8; w * h * 4];
        let shapes = [
            Shown::Arrow {
                x1: 20.0,
                y1: 60.0,
                x2: 120.0,
                y2: 60.0,
                label: String::new(),
            },
            Shown::Rect {
                x: 140.0,
                y: 20.0,
                w: 40.0,
                h: 80.0,
                label: String::new(),
            },
        ];
        paint(&mut buf, w, h, [0.0, 0.0], &shapes, 1.0);
        assert!(alpha(&buf, w, 70, 60) > 200, "the shaft");
        assert!(alpha(&buf, w, 140, 60) > 200, "the box's left edge");
        assert!(alpha(&buf, w, 160, 60) < 60, "inside the box stays see-through");
        assert!(alpha(&buf, w, 70, 110) == 0);
    }

    #[test]
    fn labels_sit_beside_their_shape() {
        let p = Shown::Point {
            x: 100.0,
            y: 100.0,
            label: "Hier".into(),
        };
        let (x, y, t) = label_at(&p, 1.0, 24.0).unwrap();
        assert!(x > 100.0 && y > 100.0 && t == "Hier");
        assert!(label_at(&Shown::Circle { x: 1.0, y: 1.0, r: 5.0 }, 1.0, 24.0).is_none());
    }

    #[test]
    fn drawings_go_after_the_run_or_when_too_old() {
        let now = Instant::now();
        let mut st = State {
            shapes: vec![Shown::Clear],
            last: Some(now),
            until: None,
        };
        assert!(!expired(&st, now));
        st.until = Some(now);
        assert!(expired(&st, now));
        st.until = None;
        assert!(expired(&st, now + KEEP_MAX));
    }
}
