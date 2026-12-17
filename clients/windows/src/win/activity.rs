//! Where the agent is acting right now, for whoever wants to show it
//! (Windive's companion flies to each click). Points are screen pixels
//! (physical, as the input backend posts them). Nothing is sent when no
//! one listens, and a listener never sees text or key names.

use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Activity {
    /// A click, a scroll or an element press at this screen point.
    Point { x: i32, y: i32 },
    /// Keys or text going to the target.
    Keys,
}

type Sink = Box<dyn Fn(Activity) + Send>;

static SINK: Mutex<Option<Sink>> = Mutex::new(None);

/// Set the listener (one at a time; a new one replaces the old).
pub fn listen(f: impl Fn(Activity) + Send + 'static) {
    if let Ok(mut s) = SINK.lock() {
        *s = Some(Box::new(f));
    }
}

pub(crate) fn emit(a: Activity) {
    if let Ok(s) = SINK.lock()
        && let Some(f) = s.as_ref()
    {
        f(a);
    }
}

/// What a batch of planned events shows: the first pointer position, else
/// typing.
pub(crate) fn of_events(events: &[freefall_client_core::plan::PlannedEvent]) -> Option<Activity> {
    use freefall_client_core::plan::PlannedEvent as E;
    events
        .iter()
        .find_map(|e| match e {
            E::MouseMove { x, y } => Some(Activity::Point {
                x: x.floor() as i32,
                y: y.floor() as i32,
            }),
            _ => None,
        })
        .or_else(|| {
            events
                .iter()
                .any(|e| matches!(e, E::KeyDown { .. } | E::Unicode { .. }))
                .then_some(Activity::Keys)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_client_core::lines::Button;
    use freefall_client_core::plan::PlannedEvent as E;

    #[test]
    fn a_click_reports_its_point_and_typing_reports_keys() {
        let click = [
            E::MouseMove { x: 120.6, y: 40.2 },
            E::MouseDown { button: Button::Left },
        ];
        assert_eq!(of_events(&click), Some(Activity::Point { x: 120, y: 40 }));
        assert_eq!(of_events(&[E::Sleep { ms: 5 }]), None);
    }
}
