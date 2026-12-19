//! What a client may capture and read.
//!
//! Two capture scopes. Full screen is the default: the display the user picked.
//! Private mode binds the session to one app instance (pid plus process start
//! time) and fails closed: frames hold only that process's windows, a frame
//! from anything else or after the process is gone stops capture for good, and
//! no window means no frame (never a fallback to the full display).
//!
//! Accessibility reads are always limited to the bound target: element tables
//! never hold another process's elements, and secure (password) fields and
//! everything under them are never listed. The OS crates normalize roles
//! (UI Automation control types, AT-SPI roles) before calling in here.

use crate::protocol::{AxElement, DisplayInfo};

/// One app instance. A pid alone can be reused; the start time pins it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TargetBinding {
    pub pid: u32,
    /// OS process start time (Windows: creation FILETIME, Linux: /proc start ticks).
    pub start_time: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CaptureScope {
    FullScreen {
        display: u32,
    },
    Private {
        display: u32,
        binding: TargetBinding,
        name: String,
    },
}

impl CaptureScope {
    pub fn binding(&self) -> Option<TargetBinding> {
        match self {
            CaptureScope::Private { binding, .. } => Some(*binding),
            CaptureScope::FullScreen { .. } => None,
        }
    }
    pub fn display(&self) -> u32 {
        match self {
            CaptureScope::FullScreen { display } | CaptureScope::Private { display, .. } => *display,
        }
    }
}

/// A top-level window as the OS lists it, rect in global points.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowInfo {
    pub owner: TargetBinding,
    pub rect: [f64; 4],
    pub on_screen: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CapturePlan {
    /// Area captured, `[x, y, w, h]` in global points.
    pub region: [f64; 4],
    /// Private mode: everything outside these rects (global points) is blacked out.
    pub keep: Option<Vec<[f64; 4]>>,
    /// Private mode: number of the target's windows in the frame.
    pub windows: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Private mode and the target has no on-screen window: capture nothing.
    NoTargetWindow,
}

pub const CROP_PADDING_PT: f64 = 8.0;

fn intersect(a: [f64; 4], b: [f64; 4]) -> Option<[f64; 4]> {
    let x1 = a[0].max(b[0]);
    let y1 = a[1].max(b[1]);
    let x2 = (a[0] + a[2]).min(b[0] + b[2]);
    let y2 = (a[1] + a[3]).min(b[1] + b[3]);
    (x2 > x1 && y2 > y1).then_some([x1, y1, x2 - x1, y2 - y1])
}

/// Windows lists windows topmost first. For the first visible window of
/// this app instance, pick the display showing the largest part of it.
/// On equal areas keep the earlier display (primary first).
pub(crate) fn private_display(binding: TargetBinding, displays: &[DisplayInfo], windows: &[WindowInfo]) -> Option<u32> {
    for window in windows.iter().filter(|w| w.owner == binding && w.on_screen) {
        let mut best = None;
        let mut area = 0.0;
        for d in displays {
            let [x, y] = d.origin;
            if let Some([_, _, w, h]) = intersect(window.rect, [x, y, d.width_pt, d.height_pt])
                && w * h > area
            {
                area = w * h;
                best = Some(d.id);
            }
        }
        if best.is_some() {
            return best;
        }
    }
    None
}

/// Decide what one frame may show.
pub fn plan_capture(
    scope: &CaptureScope,
    display_bounds: [f64; 4],
    windows: &[WindowInfo],
) -> Result<CapturePlan, Refusal> {
    let binding = match scope {
        CaptureScope::FullScreen { .. } => {
            return Ok(CapturePlan {
                region: display_bounds,
                keep: None,
                windows: None,
            });
        }
        CaptureScope::Private { binding, .. } => *binding,
    };
    let mine: Vec<[f64; 4]> = windows
        .iter()
        .filter(|w| w.owner == binding && w.on_screen && w.rect[2] > 0.0 && w.rect[3] > 0.0)
        .filter_map(|w| intersect(w.rect, display_bounds))
        .collect();
    if mine.is_empty() {
        return Err(Refusal::NoTargetWindow);
    }
    let (mut x1, mut y1, mut x2, mut y2) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for r in &mine {
        x1 = x1.min(r[0]);
        y1 = y1.min(r[1]);
        x2 = x2.max(r[0] + r[2]);
        y2 = y2.max(r[1] + r[3]);
    }
    let p = CROP_PADDING_PT;
    let region = intersect([x1 - p, y1 - p, x2 - x1 + 2.0 * p, y2 - y1 + 2.0 * p], display_bounds)
        .ok_or(Refusal::NoTargetWindow)?;
    Ok(CapturePlan {
        region,
        windows: Some(mine.len() as u32),
        keep: Some(mine),
    })
}

/// Answers whether a pid is still the same process.
pub trait ProcessProbe {
    fn start_time(&self, pid: u32) -> Option<u64>;
}

/// Checks every frame before it is sent. In Private mode the first frame from
/// another process, or any frame after the target exited or its pid was
/// reused, latches the guard: capture stops for the rest of the session.
#[derive(Debug, Clone)]
pub struct FrameGuard {
    binding: Option<TargetBinding>,
    tripped: Option<String>,
}

impl FrameGuard {
    pub fn new(scope: &CaptureScope) -> Self {
        FrameGuard {
            binding: scope.binding(),
            tripped: None,
        }
    }
    pub fn tripped(&self) -> Option<&str> {
        self.tripped.as_deref()
    }
    /// `owner` is the process the capture backend says the frame came from.
    pub fn allow(&mut self, owner: Option<TargetBinding>, probe: &dyn ProcessProbe) -> bool {
        if self.tripped.is_some() {
            return false;
        }
        let Some(binding) = self.binding else { return true };
        let why = if owner != Some(binding) {
            Some("frame not from the bound target")
        } else if probe.start_time(binding.pid) != Some(binding.start_time) {
            Some("target exited or its pid was reused")
        } else {
            None
        };
        if let Some(why) = why {
            self.tripped = Some(why.to_string());
            return false;
        }
        true
    }
}

/// One accessibility node as an OS backend reads it, rect in frame pixels.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AxNode {
    /// Normalized role: button, field, link, tab, menuitem, cell, row, checkbox,
    /// radio, combobox, slider, text, image, group, window, ...
    pub role: String,
    pub title: Option<String>,
    pub label: Option<String>,
    pub placeholder: Option<String>,
    pub id: Option<String>,
    pub value: Option<String>,
    pub enabled: bool,
    /// Password or other protected text: never listed, nor anything under it.
    pub secure: bool,
    pub owner: Option<TargetBinding>,
    pub rect: [i64; 4],
    /// A dialog, sheet or alert (AT-SPI dialog, alert or file chooser; a UI
    /// Automation dialog or modal window). Its title and text become the
    /// `dialog` of every element under it, as on macOS: the gate reads an OK
    /// button under "Delete Report 12? This cannot be undone." as a delete.
    pub dialog: bool,
    pub children: Vec<AxNode>,
}

/// Longest `dialog` text, in characters (as on macOS).
pub const DIALOG_LIMIT: usize = 200;
/// Nodes read under a dialog for its text.
const DIALOG_NODES: usize = 80;

/// A dialog's title (its name, else its description), then the text nodes
/// under it, whitespace collapsed, repeats dropped, on one line and capped
/// at DIALOG_LIMIT characters. A bounded walk that never reads under a
/// secure field nor into another process's nodes.
pub fn dialog_text(d: &AxNode, binding: TargetBinding) -> String {
    let own = d
        .title
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .or(d.label.as_deref());
    let mut parts: Vec<&str> = own.into_iter().collect();
    let mut stack: Vec<&AxNode> = d.children.iter().rev().collect();
    let mut seen = 0;
    while let Some(n) = stack.pop() {
        if seen >= DIALOG_NODES {
            break;
        }
        seen += 1;
        if n.secure || n.owner != Some(binding) {
            continue; // and nothing under it
        }
        if n.role == "text"
            && let Some(t) = n.title.as_deref().or(n.value.as_deref())
        {
            parts.push(t);
        }
        stack.extend(n.children.iter().rev());
    }
    let mut out: Vec<String> = Vec::new();
    for p in parts {
        let p = p.split_whitespace().collect::<Vec<_>>().join(" ");
        if !p.is_empty() && !out.contains(&p) {
            out.push(p);
        }
    }
    out.join(" ").chars().take(DIALOG_LIMIT).collect()
}

pub const MAX_ELEMENTS: usize = 150;
const CONTROLS: [&str; 13] = [
    "button", "field", "link", "tab", "menuitem", "cell", "row", "checkbox", "radio", "combobox", "slider", "document",
    "terminal",
];
const CONTENT: [&str; 2] = ["text", "image"];

/// Build the numbered element table of the bound target: enabled controls,
/// then disabled ones, then text and images, each in reading order; at most
/// 150 (`truncated` when more). Nodes of other processes, secure fields and
/// their subtrees, and nodes whose centre is outside the frame are dropped.
pub fn element_table(roots: &[AxNode], binding: TargetBinding, frame: [u32; 2]) -> (Vec<AxElement>, bool) {
    // (group, in a web document, node, dialog text, outermost tree row)
    type Found<'a> = Vec<(u8, bool, &'a AxNode, Option<String>, Option<&'a str>)>;
    let mut found: Found = Vec::new();
    /// `dialog`: the text of the innermost dialog `n` sits in. A dialog with
    /// no text keeps the one around it: the field is never dropped.
    fn walk<'a>(
        n: &'a AxNode,
        binding: TargetBinding,
        frame: [u32; 2],
        in_doc: bool,
        dialog: Option<&str>,
        under: Option<&'a str>,
        out: &mut Found<'a>,
    ) {
        if n.secure || n.owner != Some(binding) {
            return; // the whole subtree
        }
        let (cx, cy) = (n.rect[0] + n.rect[2] / 2, n.rect[1] + n.rect[3] / 2);
        let inside = cx >= 0 && cy >= 0 && cx < frame[0] as i64 && cy < frame[1] as i64;
        let group = if wraps_same_named_control(n) {
            // A web list item around a link of the same name (Amazon's
            // category bar and filter list: "row Gutscheine" + "link
            // Gutscheine"): the row is the duplicate, and pressing it does
            // nothing. On a search page they filled a third of the table and
            // pushed the products out of it (16.12.2026).
            None
        } else if CONTROLS.contains(&n.role.as_str()) {
            Some(if n.enabled { 0 } else { 1 })
        } else if CONTENT.contains(&n.role.as_str()) {
            Some(2)
        } else {
            None
        };
        if let (Some(g), true) = (group, inside) {
            out.push((g, in_doc, n, dialog.map(str::to_string), under));
        }
        let in_doc = in_doc || n.role == "document";
        let own = n.dialog.then(|| dialog_text(n, binding)).filter(|t| !t.is_empty());
        let inner = own.as_deref().or(dialog);
        // A native tree: Outlook lists each account's folders under it, and
        // every account has a "Posteingang". The outermost row names which
        // one (web pages nest list items for layout only: left out).
        let under = under.or_else(|| (n.role == "row" && !in_doc).then_some(n.title.as_deref()).flatten());
        for c in &n.children {
            walk(c, binding, frame, in_doc, inner, under, out);
        }
    }
    // Windows come upper first (the Windows client reads them so), and the
    // upper window's controls come first: sorted by position across all
    // windows, Outlook's mail list in the main window filled the table and
    // the body of the reply on top fell off the end; the reply was typed
    // into the subject line and sent like that (18.12.2026).
    let mut window_of: Vec<usize> = Vec::new();
    for (w, r) in roots.iter().enumerate() {
        walk(r, binding, frame, false, None, None, &mut found);
        window_of.resize(found.len(), w);
    }
    let mut found: Vec<(usize, _)> = window_of.into_iter().zip(found).collect();
    found.sort_by_key(|(w, (g, _, n, _, _))| (*g, *w, n.rect[1], n.rect[0]));
    let mut found: Found = found.into_iter().map(|(_, f)| f).collect();
    // Over the budget, a web page's rows and cells go first: they frame
    // links and buttons that are listed anyway, and pressing them does
    // nothing. The "In den Einkaufswagen" button fell off the end, so a
    // pixel click on it ran without the gate knowing what it was.
    // (Native tables keep theirs: there the cells are the content.)
    if found.len() > MAX_ELEMENTS {
        found.retain(|(_, in_doc, n, _, _)| !(*in_doc && matches!(n.role.as_str(), "row" | "cell")));
    }
    let truncated = found.len() > MAX_ELEMENTS;
    let table = found
        .into_iter()
        .take(MAX_ELEMENTS)
        .enumerate()
        .map(|(i, (_, _, n, dialog, under))| AxElement {
            n: Some(i as u32 + 1),
            role: n.role.clone(),
            title: n.title.clone(),
            label: n.label.clone(),
            placeholder: n.placeholder.clone(),
            id: n.id.clone(),
            value: n.value.clone(),
            enabled: (!n.enabled).then_some(false),
            dialog,
            under: under.map(str::to_string),
            x: n.rect[0],
            y: n.rect[1],
            w: n.rect[2],
            h: n.rect[3],
        })
        .collect();
    (table, truncated)
}

/// A row or cell whose subtree holds a link or button with the same title,
/// or one its title contains: a product tile "GesponsertLG OLED77 … 1.299 €"
/// around the link "LG OLED77 …".
fn wraps_same_named_control(n: &AxNode) -> bool {
    if !matches!(n.role.as_str(), "row" | "cell") {
        return false;
    }
    let Some(title) = n.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) else {
        return false;
    };
    fn has(n: &AxNode, title: &str) -> bool {
        n.children.iter().any(|c| {
            let named = c.title.as_deref().map(str::trim).filter(|t| !t.is_empty());
            (matches!(c.role.as_str(), "link" | "button")
                && named.is_some_and(|t| t == title || (t.chars().count() >= 8 && title.contains(t))))
                || has(c, title)
        })
    }
    has(n, title)
}

/// `client.state.frontmost_app`: the target's name when it is frontmost, else
/// None. Another app's name never leaves the client.
pub fn frontmost_for_wire(frontmost: Option<TargetBinding>, scope: &CaptureScope) -> Option<String> {
    match scope {
        CaptureScope::Private { binding, name, .. } if frontmost == Some(*binding) => Some(name.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: TargetBinding = TargetBinding {
        pid: 42,
        start_time: 1000,
    };
    const OTHER: TargetBinding = TargetBinding { pid: 7, start_time: 5 };
    const REUSED: TargetBinding = TargetBinding {
        pid: 42,
        start_time: 2000,
    };

    fn private() -> CaptureScope {
        CaptureScope::Private {
            display: 1,
            binding: APP,
            name: "FixtureApp".into(),
        }
    }

    struct Probe(Option<u64>);
    impl ProcessProbe for Probe {
        fn start_time(&self, _pid: u32) -> Option<u64> {
            self.0
        }
    }

    #[test]
    fn full_screen_is_the_default_scope_and_captures_the_display() {
        let plan = plan_capture(
            &CaptureScope::FullScreen { display: 1 },
            [0.0, 0.0, 1920.0, 1080.0],
            &[],
        )
        .unwrap();
        assert_eq!(
            plan,
            CapturePlan {
                region: [0.0, 0.0, 1920.0, 1080.0],
                keep: None,
                windows: None
            }
        );
    }

    #[test]
    fn private_display_follows_the_top_window_of_the_bound_instance() {
        let display = |id, origin| DisplayInfo {
            id,
            origin,
            width_pt: 1280.0,
            height_pt: 800.0,
            scale: 1.0,
        };
        let displays = [display(1, [0.0, 0.0]), display(7, [-1280.0, -200.0])];
        let win = |owner, rect, on_screen| WindowInfo { owner, rect, on_screen };
        let primary = [50.0, 50.0, 800.0, 500.0];
        let windows = [
            win(OTHER, primary, true),
            win(REUSED, primary, true),
            win(APP, primary, false),
            win(APP, [10.0, -150.0, 100.0, 50.0], true), // gap between displays
            win(APP, [-320.0, 50.0, 400.0, 200.0], true),
            win(APP, primary, true),
        ];
        assert_eq!(private_display(APP, &displays, &windows), Some(7));
        assert_eq!(private_display(APP, &displays, &windows[..4]), None);
        let tie = win(APP, [-100.0, 10.0, 200.0, 50.0], true);
        assert_eq!(private_display(APP, &displays, &[tie]), Some(1));
    }

    #[test]
    fn private_mode_crops_to_the_target_and_fails_closed() {
        let win = |owner, rect, on_screen| WindowInfo { owner, rect, on_screen };
        let windows = [
            win(APP, [100.0, 100.0, 400.0, 300.0], true),
            win(APP, [600.0, 120.0, 100.0, 100.0], true),
            win(OTHER, [0.0, 0.0, 1920.0, 1080.0], true),
            win(REUSED, [50.0, 50.0, 10.0, 10.0], true),
            win(APP, [900.0, 900.0, 50.0, 50.0], false),
        ];
        let plan = plan_capture(&private(), [0.0, 0.0, 1920.0, 1080.0], &windows).unwrap();
        assert_eq!(plan.region, [92.0, 92.0, 616.0, 316.0]);
        assert_eq!(plan.windows, Some(2));
        assert_eq!(plan.keep.unwrap().len(), 2);
        // Only other apps' windows, or the target minimized: nothing at all.
        assert_eq!(
            plan_capture(&private(), [0.0, 0.0, 1920.0, 1080.0], &windows[2..]),
            Err(Refusal::NoTargetWindow)
        );
    }

    #[test]
    fn frame_guard_latches_on_a_foreign_frame_or_pid_reuse() {
        let alive = Probe(Some(1000));
        let mut g = FrameGuard::new(&private());
        assert!(g.allow(Some(APP), &alive));
        assert!(!g.allow(Some(OTHER), &alive));
        assert!(!g.allow(Some(APP), &alive), "stays stopped for good");
        let mut g = FrameGuard::new(&private());
        assert!(!g.allow(Some(APP), &Probe(Some(2000))), "pid reused");
        let mut g = FrameGuard::new(&private());
        assert!(!g.allow(None, &alive), "unknown owner");
        let mut g = FrameGuard::new(&CaptureScope::FullScreen { display: 1 });
        assert!(g.allow(None, &Probe(None)));
    }

    fn node(role: &str, title: &str, owner: TargetBinding, rect: [i64; 4]) -> AxNode {
        AxNode {
            role: role.into(),
            title: Some(title.into()),
            enabled: true,
            owner: Some(owner),
            rect,
            ..Default::default()
        }
    }

    #[test]
    fn element_table_holds_only_the_target_and_skips_secure_fields() {
        let mut login = node("group", "login", APP, [0, 0, 400, 300]);
        let mut password = node("field", "Password", APP, [10, 50, 200, 20]);
        password.secure = true;
        password.children.push(node("text", "inner", APP, [12, 52, 10, 10]));
        let mut disabled = node("button", "Later", APP, [10, 10, 50, 20]);
        disabled.enabled = false;
        login.children = vec![
            node("text", "Welcome", APP, [10, 0, 80, 10]),
            password,
            node("button", "Sign in", APP, [100, 100, 60, 20]),
            disabled,
            node("field", "User", APP, [10, 20, 200, 20]),
            node("button", "Other app", OTHER, [10, 200, 60, 20]),
            node("button", "Offscreen", APP, [5000, 5000, 10, 10]),
        ];
        let (table, truncated) = element_table(&[login], APP, [400, 300]);
        let names: Vec<_> = table
            .iter()
            .map(|e| (e.n.unwrap(), e.title.clone().unwrap(), e.enabled))
            .collect();
        assert_eq!(
            names,
            vec![
                (1, "User".to_string(), None),
                (2, "Sign in".to_string(), None),
                (3, "Later".to_string(), Some(false)),
                (4, "Welcome".to_string(), None),
            ]
        );
        assert!(!truncated);
        let many: Vec<AxNode> = (0..200).map(|i| node("button", "b", APP, [i, 0, 1, 1])).collect();
        let (table, truncated) = element_table(&many, APP, [400, 300]);
        assert_eq!((table.len(), truncated), (MAX_ELEMENTS, true));
    }

    #[test]
    fn the_upper_window_keeps_its_controls_when_the_table_is_full() {
        // The reply window on top, its body low on the screen; the main
        // window under it with a long mail list higher up.
        let mut reply = node("window", "AW: Test", APP, [0, 100, 400, 200]);
        reply
            .children
            .push(node("field", "Textkörper", APP, [10, 250, 300, 40]));
        let mut main = node("window", "Posteingang", APP, [0, 0, 400, 300]);
        main.children = (0..200).map(|i| node("cell", "Mail", APP, [i, 10, 1, 1])).collect();
        let (table, truncated) = element_table(&[reply, main], APP, [400, 300]);
        assert!(truncated);
        assert_eq!(table[0].title.as_deref(), Some("Textkörper"));
    }

    #[test]
    fn a_folder_names_the_account_it_sits_under() {
        let mut folders = node("tree", "Mail folders", APP, [0, 0, 200, 300]);
        for (i, account) in ["a@example.org", "b@example.org"].into_iter().enumerate() {
            let y = i as i64 * 100;
            let mut acc = node("row", account, APP, [0, y, 200, 20]);
            let mut inbox = node("row", "Inbox: 3 unread", APP, [10, y + 30, 190, 20]);
            inbox.children.push(node("row", "Projects", APP, [20, y + 60, 180, 20]));
            acc.children.push(inbox);
            folders.children.push(acc);
        }
        let (table, _) = element_table(&[folders], APP, [400, 400]);
        let rows: Vec<_> = table
            .iter()
            .map(|e| (e.title.as_deref().unwrap(), e.under.as_deref()))
            .collect();
        assert_eq!(
            rows,
            vec![
                ("a@example.org", None),
                ("Inbox: 3 unread", Some("a@example.org")),
                ("Projects", Some("a@example.org")),
                ("b@example.org", None),
                ("Inbox: 3 unread", Some("b@example.org")),
                ("Projects", Some("b@example.org")),
            ]
        );
    }

    #[test]
    fn a_row_around_a_link_of_the_same_name_is_left_out() {
        let mut nav = node("row", "Gutscheine", APP, [10, 10, 80, 20]);
        nav.children.push(node("link", "Gutscheine", APP, [12, 12, 70, 16]));
        let mut product = node("row", "GesponsertLG OLED77 1.299 €", APP, [10, 100, 300, 200]);
        product
            .children
            .push(node("link", "LG OLED77", APP, [20, 110, 200, 20]));
        let mut other = node("row", "Sortieren nach", APP, [10, 300, 300, 20]);
        other.children.push(node("link", "Preis", APP, [20, 300, 50, 20]));
        let (table, _) = element_table(&[nav, product, other], APP, [400, 400]);
        let names: Vec<_> = table
            .iter()
            .map(|e| (e.role.as_str(), e.title.as_deref().unwrap()))
            .collect();
        assert_eq!(
            names,
            vec![
                ("link", "Gutscheine"),
                ("link", "LG OLED77"),
                ("row", "Sortieren nach"),
                ("link", "Preis")
            ]
        );
    }

    #[test]
    fn over_the_budget_web_rows_give_way_to_buttons() {
        let mut page = node("document", "Shop", APP, [0, 0, 400, 400]);
        page.children = (0..149)
            .map(|i| node("row", &format!("r{i}"), APP, [0, i, 1, 1]))
            .collect();
        page.children
            .push(node("button", "In den Einkaufswagen", APP, [0, 390, 10, 5]));
        let (table, truncated) = element_table(&[page], APP, [400, 400]);
        assert!(!truncated);
        assert!(table.iter().any(|e| e.title.as_deref() == Some("In den Einkaufswagen")));
        // A native table under the budget keeps its rows.
        let rows: Vec<AxNode> = (0..10)
            .map(|i| node("row", &format!("r{i}"), APP, [0, i, 1, 1]))
            .collect();
        assert_eq!(element_table(&rows, APP, [400, 400]).0.len(), 10);
    }

    #[test]
    fn elements_in_a_dialog_carry_its_title_and_text() {
        let mut win = node("window", "Reports", APP, [0, 0, 400, 300]);
        let mut dialog = node("group", "Delete report", APP, [50, 50, 300, 200]);
        dialog.dialog = true;
        let mut pw = node("field", "Password", APP, [60, 100, 100, 20]);
        pw.secure = true;
        pw.children.push(node("text", "hunter2", APP, [60, 100, 10, 10]));
        dialog.children = vec![
            node("text", "Delete  \"Report 12\"?", APP, [60, 60, 200, 20]),
            node("text", "This cannot\nbe undone.", APP, [60, 80, 200, 20]),
            node("text", "Delete report", APP, [60, 90, 200, 5]), // the title again: once
            pw,
            node("text", "Other app", OTHER, [60, 120, 50, 10]),
            node("button", "OK", APP, [60, 150, 50, 20]),
        ];
        win.children = vec![node("button", "New", APP, [10, 10, 50, 20]), dialog];
        let (table, _) = element_table(&[win], APP, [400, 300]);
        let ok = table.iter().find(|e| e.title.as_deref() == Some("OK")).unwrap();
        let text = "Delete report Delete \"Report 12\"? This cannot be undone.";
        assert_eq!(ok.dialog.as_deref(), Some(text));
        let new = table.iter().find(|e| e.title.as_deref() == Some("New")).unwrap();
        assert_eq!(new.dialog, None, "outside the dialog");
        assert!(
            serde_json::to_value(new).unwrap().get("dialog").is_none(),
            "omitted outside"
        );
        assert_eq!(serde_json::to_value(ok).unwrap()["dialog"], text);
    }

    #[test]
    fn dialog_text_is_capped_and_an_empty_inner_dialog_keeps_the_outer_one() {
        let mut outer = node("window", "Erase disk?", APP, [0, 0, 400, 300]);
        outer.dialog = true;
        let mut inner = node("group", "", APP, [0, 0, 400, 300]);
        inner.title = None;
        inner.dialog = true;
        inner.children = vec![node("button", "Erase", APP, [10, 10, 50, 20])];
        outer.children = vec![inner];
        let (table, _) = element_table(&[outer], APP, [400, 300]);
        assert_eq!(table[0].dialog.as_deref(), Some("Erase disk?"));
        let mut long = node("window", &"x".repeat(500), APP, [0, 0, 400, 300]);
        long.dialog = true;
        assert_eq!(dialog_text(&long, APP).chars().count(), DIALOG_LIMIT);
    }

    #[test]
    fn other_apps_names_never_reach_the_wire() {
        assert_eq!(frontmost_for_wire(Some(APP), &private()), Some("FixtureApp".into()));
        assert_eq!(frontmost_for_wire(Some(OTHER), &private()), None);
        assert_eq!(
            frontmost_for_wire(Some(OTHER), &CaptureScope::FullScreen { display: 1 }),
            None
        );
    }
}
