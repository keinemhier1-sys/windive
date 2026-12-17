//! Guide mode's drawings in screen pixels, for whoever draws them (Windive's
//! overlay). The session maps each show line from the frame it was planned
//! on; without a listener nothing happens.

use std::sync::Mutex;

use crate::lines::Show;
use crate::plan::Mapping;

#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    Point {
        x: f64,
        y: f64,
        label: String,
    },
    Circle {
        x: f64,
        y: f64,
        r: f64,
    },
    Arrow {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        label: String,
    },
    Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        label: String,
    },
    Clear,
}

type Sink = Box<dyn Fn(Shown) + Send>;
static SINK: Mutex<Option<Sink>> = Mutex::new(None);

pub fn listen(f: impl Fn(Shown) + Send + 'static) {
    if let Ok(mut s) = SINK.lock() {
        *s = Some(Box::new(f));
    }
}

pub fn emit(s: Shown) {
    if let Ok(sink) = SINK.lock()
        && let Some(f) = sink.as_ref()
    {
        f(s);
    }
}

/// A show line in screen pixels; a point outside the frame is an error.
pub fn map(show: &Show, m: &Mapping) -> Result<Shown, String> {
    let sx = m.region[2] / m.frame[0].max(1) as f64;
    let sy = m.region[3] / m.frame[1].max(1) as f64;
    Ok(match show {
        Show::Point { x, y, label } => {
            let (x, y) = m.to_global(*x, *y)?;
            Shown::Point {
                x,
                y,
                label: label.clone(),
            }
        }
        Show::Circle { x, y, r } => {
            let (x, y) = m.to_global(*x, *y)?;
            Shown::Circle {
                x,
                y,
                r: (*r).max(1) as f64 * sx,
            }
        }
        Show::Arrow { x1, y1, x2, y2, label } => {
            let (x1, y1) = m.to_global(*x1, *y1)?;
            let (x2, y2) = m.to_global(*x2, *y2)?;
            Shown::Arrow {
                x1,
                y1,
                x2,
                y2,
                label: label.clone(),
            }
        }
        Show::Rect { x, y, w, h, label } => {
            let (gx, gy) = m.to_global(*x, *y)?;
            Shown::Rect {
                x: gx - 0.5 * sx,
                y: gy - 0.5 * sy,
                w: (*w).max(1) as f64 * sx,
                h: (*h).max(1) as f64 * sy,
                label: label.clone(),
            }
        }
        Show::Clear => Shown::Clear,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::{Line, parse};

    fn shown(line: &str) -> Shown {
        let m = Mapping {
            region: [100.0, 50.0, 2000.0, 1000.0],
            frame: [1000, 500],
        };
        let Line::Show(s) = parse(line).unwrap() else {
            panic!("{line} is no show line")
        };
        map(&s, &m).unwrap()
    }

    #[test]
    fn show_lines_land_in_screen_pixels() {
        assert_eq!(
            shown(r#"point 10 20 "Hier klicken""#),
            Shown::Point {
                x: 121.0,
                y: 91.0,
                label: "Hier klicken".into()
            }
        );
        assert_eq!(
            shown("circle 10 20 5"),
            Shown::Circle {
                x: 121.0,
                y: 91.0,
                r: 10.0
            }
        );
        assert!(
            matches!(shown(r#"highlight 0 0 100 50 "Menü""#), Shown::Rect { w, h, .. } if w == 200.0 && h == 100.0)
        );
        assert!(matches!(shown("arrow 0 0 10 10"), Shown::Arrow { label, .. } if label.is_empty()));
        assert_eq!(shown("clear"), Shown::Clear);
    }

    #[test]
    fn a_point_at_an_element_is_still_no_input_and_no_drawing() {
        assert!(matches!(parse("point #4 \"OK\"").unwrap(), Line::NoInput { .. }));
        assert!(!parse("point 1 2").unwrap().posts_input());
    }
}
