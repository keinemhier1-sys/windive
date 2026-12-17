//! Windi, Windive's companion: the drop from the icon, alive. It sits on
//! the task window, listens with green rings, thinks in purple, flies to
//! every click and press the agent makes, turns amber when it asks, and is
//! happy (or sorry) when a task ends.
//!
//! A layered, click-through, topmost window that never takes focus and is
//! left out of screen capture (WDA_EXCLUDEFROMCAPTURE): the model must not
//! see it, and a click can never land on it. Drawn in code like the icon
//! (`render` is plain pixels and tested); only `create` and the timer talk
//! to Windows.

use std::sync::Mutex;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Idle,
    Listening,
    Thinking,
    Acting,
    Asking,
    Happy,
    Sad,
}

impl Mood {
    fn colour(self) -> [f32; 3] {
        match self {
            Mood::Idle => [0.20, 0.55, 0.95],
            Mood::Listening => [0.12, 0.78, 0.55],
            Mood::Thinking => [0.56, 0.42, 0.96],
            Mood::Acting => [0.10, 0.62, 1.00],
            Mood::Asking => [1.00, 0.68, 0.12],
            Mood::Happy => [0.22, 0.80, 0.42],
            Mood::Sad => [0.92, 0.36, 0.36],
        }
    }
}

/// One picture of Windi.
#[derive(Debug, Clone, Copy)]
pub struct Pose {
    pub mood: Mood,
    pub colour: [f32; 3],
    /// Seconds, for breathing, rings and orbiting dots.
    pub t: f32,
    /// Where the pupils look, each -1..1.
    pub look: [f32; 2],
    /// 0 open .. 1 shut.
    pub blink: f32,
}

fn smooth(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Coverage of a shape with signed distance `d` (negative inside), with an
/// edge `aa` wide.
fn fill(d: f32, aa: f32) -> f32 {
    1.0 - smooth(-aa, aa, d)
}

fn len(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

/// A ring segment: centre, radius, half thickness; `keep(y)` chooses the
/// half (relative y).
fn arc(x: f32, y: f32, cx: f32, cy: f32, r: f32, th: f32, lower: bool) -> f32 {
    let (dx, dy) = (x - cx, y - cy);
    let ring = (len(dx, dy) - r).abs() - th;
    let side = if lower { -dy } else { dy };
    // Outside the chosen half: distance to the nearer end cap.
    if side > 0.0 {
        let ex = len(dx.abs() - r, dy) - th;
        ex.max(ring.min(ex))
    } else {
        ring
    }
}

/// Premultiplied BGRA, `size` x `size`.
pub fn render(buf: &mut [u8], size: u32, p: &Pose) {
    let n = size as usize;
    debug_assert_eq!(buf.len(), n * n * 4);
    let aa = 2.4 / size as f32;
    let [cr, cg, cb] = p.colour;
    let breathe = (p.t * 2.2).sin();
    let (sx, sy) = match p.mood {
        // Listening swells with each "word"; happy bounces.
        Mood::Listening => (1.0 + 0.04 * (p.t * 9.0).sin(), 1.0 - 0.04 * (p.t * 9.0).sin()),
        Mood::Happy => (
            1.0 - 0.05 * (p.t * 10.0).sin().abs(),
            1.0 + 0.06 * (p.t * 10.0).sin().abs(),
        ),
        _ => (1.0 + 0.015 * breathe, 1.0 - 0.015 * breathe),
    };
    let bob = match p.mood {
        Mood::Happy => -0.10 * (p.t * 10.0).sin().abs(),
        Mood::Sad => 0.06,
        _ => 0.025 * breathe,
    };
    for py in 0..n {
        for px in 0..n {
            let x = (px as f32 + 0.5) / size as f32 * 2.0 - 1.0;
            let y = (py as f32 + 0.5) / size as f32 * 2.0 - 1.0;
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            let mut over = |cov: f32, col: [f32; 3], alpha: f32| {
                let k = (cov * alpha).clamp(0.0, 1.0);
                r = r * (1.0 - k) + col[0] * k;
                g = g * (1.0 - k) + col[1] * k;
                b = b * (1.0 - k) + col[2] * k;
                a = a * (1.0 - k) + k;
            };

            // Body: a drop, narrower at the top, centred a little low.
            let (bx, by) = (x / sx, (y - 0.14 - bob) / sy);
            let body = len(bx / (1.0 + 0.08 * by), by) - 0.50;
            // Pointed top: a cone from the crown at y -0.80, blended into
            // the round body (smooth minimum).
            let cone = (bx.abs() - (by + 0.80) * 0.50).max(-(by + 0.80)).max(by + 0.10) * 0.85;
            let k = 0.10;
            let h = (0.5 + 0.5 * (cone - body) / k).clamp(0.0, 1.0);
            let body = cone * (1.0 - h) + body * h - k * h * (1.0 - h);

            // Glow around the body.
            if body > 0.0 {
                let glow = (-body * 9.0).exp() * 0.42;
                over(1.0, [cr, cg, cb], glow);
            }
            // Listening: rings going out.
            if p.mood == Mood::Listening {
                for k in 0..2 {
                    let ph = (p.t * 0.9 + k as f32 * 0.5) % 1.0;
                    let rr = 0.62 + ph * 0.34;
                    let ring = (len(bx, by) - rr).abs() - 0.018;
                    over(fill(ring, aa), [cr, cg, cb], (1.0 - ph) * 0.8);
                }
            }

            let inside = fill(body, aa);
            if inside > 0.0 {
                // Light from the top left, darker below.
                let light = (0.30 - 0.55 * by - 0.25 * bx).clamp(-0.4, 0.5);
                let col = [
                    (cr + light * 0.45).clamp(0.0, 1.0),
                    (cg + light * 0.45).clamp(0.0, 1.0),
                    (cb + light * 0.35).clamp(0.0, 1.0),
                ];
                over(inside, col, 1.0);
                // Shine.
                let shine = len((bx + 0.24) / 1.4, by + 0.20) - 0.09;
                over(fill(shine, aa * 2.0), [1.0, 1.0, 1.0], 0.55);
            }

            // Face, in body space.
            let ink = [0.10, 0.13, 0.24];
            let white = [1.0, 1.0, 1.0];
            let eye_y = 0.06;
            for side in [-1.0f32, 1.0] {
                let ex = side * 0.20;
                match p.mood {
                    Mood::Happy => {
                        // ^ ^
                        let d = arc(bx, by, ex, eye_y + 0.05, 0.10, 0.028, false);
                        over(fill(d, aa), ink, inside);
                    }
                    _ => {
                        let open = (1.0 - p.blink).max(0.08);
                        let (rx, ry) = (0.12, 0.15 * open);
                        let e = len((bx - ex) / rx, (by - eye_y) / ry) - 1.0;
                        let e = e * rx.min(ry);
                        over(fill(e, aa), white, inside);
                        if open > 0.3 {
                            let (lx, ly) = (p.look[0] * 0.05, p.look[1] * 0.06);
                            let pupil = len(bx - ex - lx, by - eye_y - ly) - 0.062;
                            over(fill(pupil, aa) * fill(e, aa), ink, inside);
                            let glint = len(bx - ex - lx + 0.022, by - eye_y - ly + 0.025) - 0.018;
                            over(fill(glint, aa), white, inside);
                        }
                        if p.mood == Mood::Sad {
                            // Brows down at the outside.
                            let bxr = bx - ex;
                            let bd = ((by - (eye_y - 0.21 + side * bxr * 0.5)).abs() - 0.02).max(bxr.abs() - 0.11);
                            over(fill(bd, aa), ink, inside);
                        }
                    }
                }
            }
            let mouth = match p.mood {
                Mood::Listening => {
                    let open = 0.045 + 0.03 * (p.t * 9.0).sin().abs();
                    len(bx / 0.07, (by - 0.30) / open) - 1.0
                }
                Mood::Sad => arc(bx, by, 0.0, 0.40, 0.11, 0.024, false),
                Mood::Asking | Mood::Thinking => ((by - 0.31).abs() - 0.022).max(bx.abs() - 0.07),
                Mood::Happy => arc(bx, by, 0.0, 0.23, 0.15, 0.03, true),
                _ => arc(bx, by, 0.0, 0.24, 0.12, 0.026, true),
            };
            let mouth = if p.mood == Mood::Listening { mouth * 0.05 } else { mouth };
            over(fill(mouth, aa), ink, inside);

            // Thinking: three dots circling above the head.
            if p.mood == Mood::Thinking {
                for k in 0..3 {
                    let ang = p.t * 3.2 + k as f32 * 2.094;
                    let (dx, dy) = (0.62 + 0.13 * ang.cos(), -0.62 + 0.13 * ang.sin());
                    let dot = len(x - dx, y - dy) - 0.045;
                    over(fill(dot, aa), [cr, cg, cb], 0.95);
                }
            }
            // Asking: a "?" in a bubble at the top right.
            if p.mood == Mood::Asking {
                let (qx, qy) = (0.62, -0.62);
                let bubble = len(x - qx, y - qy) - 0.27;
                over(fill(bubble, aa), white, 0.96);
                let hook = arc(x, y, qx, qy - 0.06, 0.085, 0.03, false).min({
                    // right side going down into the stem
                    let (dx, dy) = (x - qx, y - qy + 0.06);
                    if dx > 0.0 && dy > -0.02 && dy < 0.09 {
                        (len(dx, dy) - 0.085).abs() - 0.03
                    } else {
                        f32::MAX
                    }
                });
                let stem = ((x - qx).abs() - 0.03).max((y - qy - 0.07).abs() - 0.045);
                let dot = len(x - qx, y - qy - 0.17) - 0.035;
                over(fill(hook.min(stem).min(dot), aa), [cr * 0.8, cg * 0.6, cb * 0.2], 1.0);
            }

            let i = (py * n + px) * 4;
            buf[i] = (b * a * 255.0) as u8;
            buf[i + 1] = (g * a * 255.0) as u8;
            buf[i + 2] = (r * a * 255.0) as u8;
            buf[i + 3] = (a * 255.0) as u8;
        }
    }
}

/// What the rest of Windive tells Windi, from any thread.
struct Shared {
    mood: Mood,
    since: Instant,
    /// The last point the agent acted at, and when.
    target: Option<(i32, i32, Instant)>,
    on: bool,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Shared) -> R) -> Option<R> {
    let mut g = SHARED.lock().ok()?;
    let s = g.get_or_insert_with(|| Shared {
        mood: Mood::Idle,
        since: Instant::now(),
        target: None,
        on: true,
    });
    Some(f(s))
}

pub fn set_mood(m: Mood) {
    with(|s| {
        if s.mood != m {
            s.mood = m;
            s.since = Instant::now();
        }
        if matches!(m, Mood::Idle | Mood::Listening) {
            s.target = None;
        }
    });
}

pub fn mood() -> Mood {
    with(|s| s.mood).unwrap_or(Mood::Idle)
}

pub fn set_on(on: bool) {
    with(|s| s.on = on);
}

/// The agent acts at `x, y` (screen pixels): fly there.
pub fn act_at(x: i32, y: i32) {
    with(|s| {
        s.target = Some((x, y, Instant::now()));
        if !matches!(s.mood, Mood::Asking) {
            s.mood = Mood::Acting;
            s.since = Instant::now();
        }
    });
}

#[cfg(windows)]
pub use win::create;

/// `windive --windi-demo`: Windi shows every mood once and flies a round.
pub fn demo_asked() -> bool {
    std::env::args().any(|a| a == "--windi-demo")
}

pub fn demo() {
    std::thread::spawn(|| {
        let pause = |s: f32| std::thread::sleep(std::time::Duration::from_secs_f32(s));
        pause(1.5);
        for m in [Mood::Listening, Mood::Thinking] {
            set_mood(m);
            pause(2.5);
        }
        for (x, y) in [(500, 300), (1400, 260), (900, 700)] {
            act_at(x, y);
            pause(2.0);
        }
        // Guide mode's ink, as the brain would draw it.
        use freefall_client_core::show::Shown;
        crate::ink::push(Shown::Rect {
            x: 300.0,
            y: 200.0,
            w: 360.0,
            h: 120.0,
            label: "Das Menü".into(),
        });
        crate::ink::push(Shown::Arrow {
            x1: 760.0,
            y1: 520.0,
            x2: 1000.0,
            y2: 360.0,
            label: "dorthin".into(),
        });
        crate::ink::push(Shown::Circle {
            x: 1300.0,
            y: 300.0,
            r: 50.0,
        });
        crate::ink::push(Shown::Point {
            x: 1000.0,
            y: 360.0,
            label: "Hier klicken".into(),
        });
        act_at(1000, 360);
        pause(4.0);
        set_mood(Mood::Asking);
        pause(2.5);
        set_mood(Mood::Happy);
        pause(3.2);
        set_mood(Mood::Sad);
    });
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC,
        CreateDIBSection, DIB_RGB_COLORS, GetDC, HBITMAP, HDC, ReleaseDC, SelectObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    const TIMER: usize = 1;
    static POPUP: AtomicIsize = AtomicIsize::new(0);

    struct Win {
        hwnd: HWND,
        dc: HDC,
        bits: *mut u8,
        _bmp: HBITMAP,
        size: i32,
        pos: (f32, f32),
        colour: [f32; 3],
        start: Instant,
        look: [f32; 2],
        next_blink: f32,
        visible: bool,
    }

    // The window lives on the UI thread only; the pointer never leaves it.
    unsafe impl Send for Win {}

    static WIN: Mutex<Option<Win>> = Mutex::new(None);

    /// Create Windi on the UI thread. `popup`: Windive's task window, where
    /// Windi sits when idle. `size`: pixels.
    pub fn create(popup: isize, size: i32) {
        POPUP.store(popup, Ordering::Relaxed);
        // SAFETY: standard window and GDI setup on this thread; every
        // pointer passed lives for the call.
        unsafe {
            let instance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc_),
                hInstance: instance.into(),
                lpszClassName: w!("WindiveCompanion"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let Ok(hwnd) = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                w!("WindiveCompanion"),
                w!("Windi"),
                WS_POPUP,
                0,
                0,
                size,
                size,
                None,
                None,
                Some(instance.into()),
                None,
            ) else {
                return;
            };
            // Never in a screenshot: the model sees the app, not Windi.
            // `--windi-demo` shows it to screenshots, to look at it.
            if !demo_asked() {
                let _ = SetWindowDisplayAffinity(hwnd, WINDOW_DISPLAY_AFFINITY(0x11));
            }
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            ReleaseDC(None, screen);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size,
                    biHeight: -size,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                return;
            };
            SelectObject(dc, bmp.into());
            let home = home(size);
            *WIN.lock().unwrap() = Some(Win {
                hwnd,
                dc,
                bits: bits as *mut u8,
                _bmp: bmp,
                size,
                pos: (home.0 as f32, home.1 as f32),
                colour: Mood::Idle.colour(),
                start: Instant::now(),
                look: [0.0, 0.0],
                next_blink: 2.5,
                visible: false,
            });
            SetTimer(Some(hwnd), TIMER, 40, None);
        }
    }

    /// Where Windi sits when it has nowhere to fly: on the top edge of the
    /// task window when it shows, else above the clock.
    fn home(size: i32) -> (i32, i32) {
        let popup = HWND(POPUP.load(Ordering::Relaxed) as *mut _);
        let mut r = RECT::default();
        // SAFETY: plain queries; a dead handle reads as not visible.
        unsafe {
            if !popup.0.is_null() && IsWindowVisible(popup).as_bool() && GetWindowRect(popup, &mut r).is_ok() {
                return (r.right - size - size / 4, r.top - size + size / 6);
            }
            let mut work = RECT::default();
            let _ = SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut work as *mut _ as *mut _),
                Default::default(),
            );
            (work.right - size - size / 3, work.bottom - size - size / 6)
        }
    }

    fn tick() {
        let (mood, target, on) = match with(|s| {
            // Happy and sorry last a moment, then Windi rests again.
            if matches!(s.mood, Mood::Happy | Mood::Sad) && s.since.elapsed().as_secs_f32() > 3.0 {
                s.mood = Mood::Idle;
                s.target = None;
            }
            (s.mood, s.target, s.on)
        }) {
            Some(v) => v,
            None => return,
        };
        let mut g = match WIN.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let Some(w) = g.as_mut() else { return };
        // SAFETY: the window and DC were created on this thread; plain calls.
        unsafe {
            if !on {
                if w.visible {
                    let _ = ShowWindow(w.hwnd, SW_HIDE);
                    w.visible = false;
                }
                return;
            }
            let t = w.start.elapsed().as_secs_f32();
            let size = w.size;
            // Beside the point the agent acts at, not on it: the target
            // stays visible to the user.
            let want = match target {
                Some((x, y, at)) if at.elapsed().as_secs_f32() < 12.0 => ((x + size / 5) as f32, (y + size / 6) as f32),
                _ => {
                    let h = home(size);
                    (h.0 as f32, h.1 as f32)
                }
            };
            let (dx, dy) = (want.0 - w.pos.0, want.1 - w.pos.1);
            w.pos.0 += dx * 0.16;
            w.pos.1 += dy * 0.16;
            // Eyes: where it flies, else at the acted point, else the mouse.
            let mut look = if dx.abs() + dy.abs() > 20.0 {
                [
                    dx.signum() * (dx.abs() / 200.0).min(1.0),
                    dy.signum() * (dy.abs() / 200.0).min(1.0),
                ]
            } else if let Some((x, y, _)) = target {
                let c = (w.pos.0 + size as f32 / 2.0, w.pos.1 + size as f32 / 2.0);
                [
                    ((x as f32 - c.0) / 120.0).clamp(-1.0, 1.0),
                    ((y as f32 - c.1) / 120.0).clamp(-1.0, 1.0),
                ]
            } else {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let c = (w.pos.0 + size as f32 / 2.0, w.pos.1 + size as f32 / 2.0);
                [
                    ((p.x as f32 - c.0) / 300.0).clamp(-1.0, 1.0),
                    ((p.y as f32 - c.1) / 300.0).clamp(-1.0, 1.0),
                ]
            };
            if mood == Mood::Thinking {
                look = [0.5, -0.9];
            }
            w.look[0] += (look[0] - w.look[0]) * 0.25;
            w.look[1] += (look[1] - w.look[1]) * 0.25;
            let goal = mood.colour();
            for k in 0..3 {
                w.colour[k] += (goal[k] - w.colour[k]) * 0.15;
            }
            if t > w.next_blink + 0.16 {
                w.next_blink = t + 2.5 + (t * 7.3).sin().abs() * 3.0;
            }
            let blink = if t > w.next_blink {
                1.0 - ((t - w.next_blink) / 0.08 - 1.0).abs()
            } else {
                0.0
            };
            let pose = Pose {
                mood,
                colour: w.colour,
                t,
                look: w.look,
                blink: blink.clamp(0.0, 1.0),
            };
            let buf = std::slice::from_raw_parts_mut(w.bits, (size * size * 4) as usize);
            render(buf, size as u32, &pose);
            let pt_dst = POINT {
                x: w.pos.0 as i32,
                y: w.pos.1 as i32,
            };
            let sz = SIZE { cx: size, cy: size };
            let pt_src = POINT::default();
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                w.hwnd,
                None,
                Some(&pt_dst),
                Some(&sz),
                Some(w.dc),
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            if !w.visible {
                let _ = ShowWindow(w.hwnd, SW_SHOWNOACTIVATE);
                w.visible = true;
            }
            // Stay above the task window, which is topmost too.
            let _ = SetWindowPos(
                w.hwnd,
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
            WM_TIMER => {
                tick();
                LRESULT(0)
            }
            // Never take a click or the focus.
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            // SAFETY: default handling.
            _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(mood: Mood) -> Pose {
        Pose {
            mood,
            colour: mood.colour(),
            t: 1.3,
            look: [0.0, 0.0],
            blink: 0.0,
        }
    }

    fn alpha(buf: &[u8], size: usize, x: usize, y: usize) -> u8 {
        buf[(y * size + x) * 4 + 3]
    }

    #[test]
    fn windi_has_a_body_and_clear_corners_in_every_mood() {
        let size = 96;
        for m in [
            Mood::Idle,
            Mood::Listening,
            Mood::Thinking,
            Mood::Acting,
            Mood::Asking,
            Mood::Happy,
            Mood::Sad,
        ] {
            let mut buf = vec![0u8; size * size * 4];
            render(&mut buf, size as u32, &pose(m));
            assert_eq!(
                alpha(&buf, size, size / 2, size * 3 / 4),
                255,
                "{m:?}: body below the face"
            );
            assert!(
                alpha(&buf, size, 0, size - 1) < 40,
                "{m:?}: bottom-left corner stays see-through"
            );
            // Premultiplied: no channel above alpha.
            assert!(
                buf.chunks(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]),
                "{m:?}"
            );
        }
    }

    #[test]
    fn asking_shows_a_bubble_and_thinking_does_not() {
        let size = 96;
        let at = |m| {
            let mut buf = vec![0u8; size * size * 4];
            render(&mut buf, size as u32, &pose(m));
            alpha(&buf, size, (size as f32 * 0.81) as usize, (size as f32 * 0.16) as usize)
        };
        assert!(at(Mood::Asking) > 200);
        assert!(at(Mood::Idle) < 120);
    }

    #[test]
    fn acting_flies_and_idle_drops_the_point() {
        act_at(500, 300);
        assert!(with(|s| s.mood == Mood::Acting && s.target.is_some()).unwrap());
        set_mood(Mood::Idle);
        assert!(with(|s| s.target.is_none()).unwrap());
    }
}

#[cfg(test)]
mod picture {
    use super::*;

    /// `cargo test -p windive windi_sheet -- --ignored`: every mood side
    /// by side as raw RGBA in WINDI_SHEET (a path), to look at.
    #[test]
    #[ignore]
    fn windi_sheet() {
        let Ok(path) = std::env::var("WINDI_SHEET") else { return };
        let size = 160usize;
        let moods = [
            Mood::Idle,
            Mood::Listening,
            Mood::Thinking,
            Mood::Acting,
            Mood::Asking,
            Mood::Happy,
            Mood::Sad,
        ];
        let w = size * moods.len();
        let mut sheet = vec![0u8; w * size * 4];
        for (k, m) in moods.iter().enumerate() {
            let mut buf = vec![0u8; size * size * 4];
            let p = Pose {
                mood: *m,
                colour: m.colour(),
                t: 0.37,
                look: [0.4, 0.2],
                blink: 0.0,
            };
            render(&mut buf, size as u32, &p);
            for y in 0..size {
                for x in 0..size {
                    let s = (y * size + x) * 4;
                    let d = (y * w + k * size + x) * 4;
                    // BGRA premultiplied -> RGBA over a light grey.
                    let a = buf[s + 3] as f32 / 255.0;
                    let bg = 232.0 * (1.0 - a);
                    sheet[d] = (buf[s + 2] as f32 + bg) as u8;
                    sheet[d + 1] = (buf[s + 1] as f32 + bg) as u8;
                    sheet[d + 2] = (buf[s] as f32 + bg) as u8;
                    sheet[d + 3] = 255;
                }
            }
        }
        std::fs::write(&path, &sheet).unwrap();
        std::fs::write(format!("{path}.size"), format!("{w} {size}")).unwrap();
    }
}
