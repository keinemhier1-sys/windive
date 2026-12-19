//! UI Automation on the bound target only: ElementFromHandleBuildCache on each
//! of the target's top-level windows with one cache request (control view,
//! subtree), then `uia::to_ax`. Field values are read afterwards for plain
//! text fields only; a password field, and anything under one, is never read.
//!
//! A Store app is read from its CoreWindow (winlist::owner), never from the
//! frame host that draws every Store app.
//!
//! Acting never touches the pointer: InvokePattern, TogglePattern,
//! SelectionItemPattern, ExpandCollapsePattern, ValuePattern.SetValue and
//! SetFocus on the element the session picked from the table, and as the last
//! press choice LegacyIAccessible DoDefaultAction (classic Win32 controls with
//! none of those patterns). One action is chosen in `uia::plan_act`; never a
//! password field.

use freefall_client_core::backend::{Accessibility, AxAction};
use freefall_client_core::privacy::{AxNode, TargetBinding};
use freefall_client_core::protocol::AxElement;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationCacheRequest, IUIAutomationElement, IUIAutomationExpandCollapsePattern,
    IUIAutomationInvokePattern, IUIAutomationLegacyIAccessiblePattern, IUIAutomationSelectionItemPattern,
    IUIAutomationSelectionPattern, IUIAutomationTogglePattern, IUIAutomationValuePattern, TreeScope_Subtree,
    UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_ClassNamePropertyId, UIA_ControlTypePropertyId,
    UIA_ExpandCollapsePatternId, UIA_HelpTextPropertyId, UIA_InvokePatternId, UIA_IsDialogPropertyId,
    UIA_IsEnabledPropertyId, UIA_IsPasswordPropertyId, UIA_LegacyIAccessiblePatternId, UIA_NamePropertyId,
    UIA_PROPERTY_ID, UIA_ProcessIdPropertyId, UIA_SelectionItemPatternId, UIA_SelectionPatternId, UIA_TogglePatternId,
    UIA_ValuePatternId, UIA_WindowIsModalPropertyId,
};
use windows::core::BSTR;

use super::probe;
use crate::uia::{self, Patterns, UiaAct, UiaElement, property};
use crate::winlist;

// The pure module's ids are the SDK's: checked when this compiles for Windows.
const _: () = {
    assert!(UIA_BoundingRectanglePropertyId.0 == property::BOUNDING_RECTANGLE);
    assert!(UIA_ProcessIdPropertyId.0 == property::PROCESS_ID);
    assert!(UIA_ControlTypePropertyId.0 == property::CONTROL_TYPE);
    assert!(UIA_NamePropertyId.0 == property::NAME);
    assert!(UIA_IsEnabledPropertyId.0 == property::IS_ENABLED);
    assert!(UIA_AutomationIdPropertyId.0 == property::AUTOMATION_ID);
    assert!(UIA_HelpTextPropertyId.0 == property::HELP_TEXT);
    assert!(UIA_IsPasswordPropertyId.0 == property::IS_PASSWORD);
    assert!(UIA_ClassNamePropertyId.0 == property::CLASS_NAME);
    assert!(UIA_WindowIsModalPropertyId.0 == property::WINDOW_IS_MODAL);
    assert!(UIA_IsDialogPropertyId.0 == property::IS_DIALOG);
};

/// Bounds of one read, so a huge app cannot stall the session.
const MAX_NODES: usize = 3000;
const MAX_DEPTH: usize = 40;

fn err(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("uia: {what}: {e}")
}

/// A cached boolean property; false when it is not cached, not supported or
/// not a boolean.
unsafe fn cached_bool(e: &IUIAutomationElement, id: i32) -> bool {
    // SAFETY: a cached read on an element from this thread's UIA client.
    unsafe { e.GetCachedPropertyValue(UIA_PROPERTY_ID(id)) }
        .ok()
        .and_then(|v| bool::try_from(&v).ok())
        .unwrap_or(false)
}

pub struct WinAx {
    /// Background mode (#747): focus-stealing UIA actions are refused.
    background: bool,
    uia: IUIAutomation,
    cache: IUIAutomationCacheRequest,
    /// Live elements of the last read, indexed by `UiaElement::handle`.
    store: Vec<IUIAutomationElement>,
    last: Vec<UiaElement>,
}

/// What is selected in the list or tree with keyboard focus, for a question
/// before Delete: None in a text field (Delete takes a character there), an
/// empty list when it cannot be told. Reads on a thread of its own and gives
/// up after a second: an app that does not answer must not hold the question.
pub fn selected() -> Option<Vec<String>> {
    const EDIT: i32 = 50004;
    const DOCUMENT: i32 = 50030;
    const ITEMS: [i32; 3] = [50007, 50024, 50029]; // list, tree and data item
    // SAFETY: plain current-value reads on this thread's own UIA client.
    let read = || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let e = uia.GetFocusedElement().ok()?;
        if e.CurrentProcessId().ok()? as u32 == std::process::id() {
            return Some(Vec::new());
        }
        let kind = e.CurrentControlType().ok()?.0;
        if kind == EDIT || kind == DOCUMENT {
            return None;
        }
        if !ITEMS.contains(&kind) {
            return Some(Vec::new());
        }
        let item = e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId);
        let all = item
            .as_ref()
            .ok()
            .and_then(|p| p.CurrentSelectionContainer().ok())
            .and_then(|c| {
                c.GetCurrentPatternAs::<IUIAutomationSelectionPattern>(UIA_SelectionPatternId)
                    .ok()
            })
            .and_then(|p| p.GetCurrentSelection().ok());
        let mut names = Vec::new();
        if let Some(all) = all {
            for i in 0..all.Length().unwrap_or(0) {
                names.extend(all.GetElement(i).and_then(|e| e.CurrentName()).map(|n| n.to_string()));
            }
        } else if item.is_ok_and(|p| p.CurrentIsSelected().is_ok_and(|b| b.as_bool())) {
            names.extend(e.CurrentName().map(|n| n.to_string()));
        }
        Some(names)
    };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(read()));
    rx.recv_timeout(std::time::Duration::from_secs(1))
        .unwrap_or_else(|_| Some(Vec::new()))
}

impl WinAx {
    pub fn new(background: bool) -> Result<WinAx, String> {
        // SAFETY: COM is initialized (MTA) by win::init.
        unsafe {
            let uia: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(err("CUIAutomation"))?;
            let cache = uia.CreateCacheRequest().map_err(err("cache request"))?;
            for id in property::CACHED {
                cache.AddProperty(UIA_PROPERTY_ID(id)).map_err(err("cache property"))?;
            }
            for id in property::DIALOG {
                // An older system refuses IsDialog: the others still tell a dialog.
                let _ = cache.AddProperty(UIA_PROPERTY_ID(id));
            }
            cache.SetTreeScope(TreeScope_Subtree).map_err(err("tree scope"))?;
            cache
                .SetTreeFilter(&uia.ControlViewCondition().map_err(err("control view"))?)
                .map_err(err("tree filter"))?;
            Ok(WinAx {
                background,
                uia,
                cache,
                store: Vec::new(),
                last: Vec::new(),
            })
        }
    }

    /// One cached element to the pure struct; its value read only when allowed.
    fn read(&mut self, e: &IUIAutomationElement, under_password: bool, depth: usize) -> Result<UiaElement, String> {
        // SAFETY: cached reads on an element from this thread's UIA client.
        unsafe {
            let control_type = e.CachedControlType().map(|c| c.0).unwrap_or(0); // unknown: "group", never listed as a control
            let is_password = e.CachedIsPassword().map(|b| b.as_bool()).unwrap_or(true); // unknown: treat as secret
            let r = e.CachedBoundingRectangle().unwrap_or_default();
            let mut out = UiaElement {
                handle: self.store.len(),
                control_type,
                name: e.CachedName().map(|s| s.to_string()).unwrap_or_default(),
                automation_id: e.CachedAutomationId().map(|s| s.to_string()).unwrap_or_default(),
                help_text: e.CachedHelpText().map(|s| s.to_string()).unwrap_or_default(),
                is_enabled: e.CachedIsEnabled().map(|b| b.as_bool()).unwrap_or(false),
                is_password,
                process_id: e.CachedProcessId().unwrap_or(0) as u32,
                class_name: e.CachedClassName().map(|s| s.to_string()).unwrap_or_default(),
                is_dialog: cached_bool(e, property::IS_DIALOG),
                is_modal: cached_bool(e, property::WINDOW_IS_MODAL),
                // Screen rect for now; mapped to frame pixels by `tree`.
                rect: [
                    r.left as i64,
                    r.top as i64,
                    (r.right - r.left) as i64,
                    (r.bottom - r.top) as i64,
                ],
                ..Default::default()
            };
            self.store.push(e.clone());
            if uia::reads_value(control_type, is_password, under_password)
                && let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                && let Ok(v) = p.CurrentValue()
            {
                out.value = Some(uia::clip_value(&v.to_string()));
            }
            if depth < MAX_DEPTH
                && self.store.len() < MAX_NODES
                && let Ok(children) = e.GetCachedChildren()
            {
                let n = children.Length().unwrap_or(0);
                for i in 0..n {
                    if self.store.len() >= MAX_NODES {
                        break;
                    }
                    if let Ok(c) = children.GetElement(i) {
                        let child = self.read(&c, under_password || is_password, depth + 1)?;
                        out.children.push(child);
                    }
                }
            }
            Ok(out)
        }
    }

    fn patterns(e: &IUIAutomationElement) -> Patterns {
        // SAFETY: pattern queries on a live element; failures mean "not supported".
        unsafe {
            Patterns {
                invoke: e
                    .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    .is_ok(),
                toggle: e
                    .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                    .is_ok(),
                selection_item: e
                    .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
                    .is_ok(),
                expand_collapse: e
                    .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
                    .is_ok(),
                value: e
                    .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                    .is_ok(),
                default_action: e
                    .GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId)
                    .and_then(|p| p.CurrentDefaultAction())
                    .is_ok_and(|a| !a.is_empty()),
            }
        }
    }
}

fn map_rects(e: &mut UiaElement, region: [f64; 4], frame: [u32; 2]) {
    let r = e.rect;
    e.rect = uia::frame_rect([r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64], region, frame);
    for c in &mut e.children {
        map_rects(c, region, frame);
    }
}

impl Accessibility for WinAx {
    fn focused(&mut self) -> Option<freefall_client_core::backend::Focus> {
        // SAFETY: plain current-value reads on this thread's UIA client.
        unsafe {
            let e = self.uia.GetFocusedElement().ok()?;
            let control_type = e.CurrentControlType().ok()?.0;
            let class = e.CurrentClassName().map(|s| s.to_string()).unwrap_or_default();
            let role = uia::role_of(control_type, &class);
            // A container or unknown control says nothing about what a space
            // presses: no report, and the gate keeps asking.
            if role == "group" {
                return None;
            }
            let pid = e.CurrentProcessId().ok()? as u32;
            let secret = e.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(true);
            let name = e.CurrentName().map(|s| s.to_string()).unwrap_or_default();
            let title = (!secret && !name.trim().is_empty()).then(|| name.chars().take(120).collect());
            let owner = probe::start_time(pid).map(|start_time| TargetBinding { pid, start_time });
            Some((role.to_string(), title, owner))
        }
    }

    fn front(&mut self) -> Option<TargetBinding> {
        super::apps::front_pid()
            .and_then(|pid| probe::start_time(pid).map(|start_time| TargetBinding { pid, start_time }))
    }

    fn tree(&mut self, target: TargetBinding, region: [f64; 4], frame: [u32; 2]) -> Result<Vec<AxNode>, String> {
        let nodes = self.tree_once(target, region, frame)?;
        // Chromium builds a page's accessibility tree only once a client
        // asks for it: the first read after a page load holds the browser's
        // own bar and no page, and the model clicked by eye into the void
        // (X opened the user's profile instead of the post box, Edge,
        // 17.12.2026). The first read wakes it; read again a little later.
        if is_chromium(target.pid) && !self.last.iter().any(has_page) {
            for wait in [250, 500] {
                std::thread::sleep(std::time::Duration::from_millis(wait));
                let again = self.tree_once(target, region, frame)?;
                if self.last.iter().any(has_page) {
                    return Ok(again);
                }
            }
        }
        Ok(nodes)
    }

    fn act(&mut self, target: TargetBinding, element: &AxElement, action: &AxAction) -> Result<&'static str, String> {
        self.act_once(target, element, action)
    }
}

/// How much of `r` (`[x, y, w, h]`) lies under `by`, 0..1.
fn covered(r: [f64; 4], by: [f64; 4]) -> f64 {
    let w = (r[0] + r[2]).min(by[0] + by[2]) - r[0].max(by[0]);
    let h = (r[1] + r[3]).min(by[1] + by[3]) - r[1].max(by[1]);
    let area = r[2] * r[3];
    if w <= 0.0 || h <= 0.0 || area <= 0.0 {
        0.0
    } else {
        w * h / area
    }
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    #[test]
    fn a_window_under_another_of_the_same_size_is_covered() {
        assert!(super::covered([8.0, 8.0, 1900.0, 1000.0], [0.0, 0.0, 1900.0, 1000.0]) > 0.98);
        assert_eq!(
            super::covered([0.0, 0.0, 100.0, 100.0], [200.0, 0.0, 100.0, 100.0]),
            0.0
        );
        // A small dialog on top does not hide the big window under it.
        assert!(super::covered([0.0, 0.0, 1900.0, 1000.0], [800.0, 400.0, 300.0, 200.0]) < 0.1);
    }
}

/// A Chromium-based browser, whose page tree starts out empty.
fn is_chromium(pid: u32) -> bool {
    probe::image_path(pid).is_some_and(|p| {
        matches!(
            super::apps::stem(&p).to_lowercase().as_str(),
            "chrome" | "msedge" | "brave" | "opera" | "vivaldi" | "chromium"
        )
    })
}

/// A web document with something in it.
fn has_page(e: &UiaElement) -> bool {
    (uia::role(e.control_type) == "document" && !e.children.is_empty()) || e.children.iter().any(has_page)
}

impl WinAx {
    fn tree_once(&mut self, target: TargetBinding, region: [f64; 4], frame: [u32; 2]) -> Result<Vec<AxNode>, String> {
        self.store.clear();
        self.last.clear();
        if probe::start_time(target.pid) != Some(target.start_time) {
            return Err("uia: the target app exited".into());
        }
        // Only the target's own top-level windows: no other process is read.
        // File Explorer's desktop and taskbars are left out (winlist::ax_windows).
        let windows = probe::windows();
        // Upper windows first. A window that lies almost wholly under one
        // already read is hidden: its elements doubled every control (two
        // Edge windows with X, 8 px apart, 151 elements and a click on the
        // profile, 17.12.2026). Dialogs and popups on top are smaller and
        // still read. Freefall's ax_windows drops the shell's own windows
        // over a folder first.
        let order: Vec<(isize, [f64; 4])> = winlist::paint_order(&windows, target).into_iter().rev().collect();
        let classes: Vec<(isize, String)> = order
            .iter()
            .map(|(hwnd, _)| (*hwnd, probe::class_name(probe::hwnd(*hwnd))))
            .collect();
        let classes: Vec<(isize, &str)> = classes.iter().map(|(h, c)| (*h, c.as_str())).collect();
        let mut above: Vec<[f64; 4]> = Vec::new();
        for hwnd in winlist::ax_windows(&classes) {
            let Some(rect) = order.iter().find(|(h, _)| *h == hwnd).map(|(_, r)| *r) else {
                continue;
            };
            if above.iter().any(|a| covered(rect, *a) >= 0.85) {
                continue;
            }
            above.push(rect);
            // A Store app is read from its CoreWindow: the frame around it
            // belongs to the frame host, and to_ax drops other processes' nodes.
            let (pid, root) = probe::owner_of(probe::hwnd(hwnd));
            if pid != target.pid {
                continue; // changed owner between the list and the read
            }
            // SAFETY: a window of the target, checked just above.
            let root = match unsafe { self.uia.ElementFromHandleBuildCache(probe::hwnd(root), &self.cache) } {
                Ok(r) => r,
                Err(_) => continue, // closed between the list and the read
            };
            let mut e = self.read(&root, false, 0)?;
            map_rects(&mut e, region, frame);
            self.last.push(e);
        }
        let start = probe::memo_start_time();
        Ok(self.last.iter().map(|e| uia::to_ax(e, &start)).collect())
    }

    fn act_once(
        &mut self,
        target: TargetBinding,
        element: &AxElement,
        action: &AxAction,
    ) -> Result<&'static str, String> {
        let start = probe::memo_start_time();
        let found = uia::locate(&self.last, element, &start, target)
            .ok_or("stale_target")?
            .clone();
        let live = self.store.get(found.handle).ok_or("stale_target")?.clone();
        let mut e = found;
        e.patterns = Self::patterns(&live);
        // The current text, to append to (never read for a password field:
        // plan_act refuses those before anything is read or written).
        let current = if matches!(action, AxAction::Insert(_)) && !e.is_password {
            // SAFETY: ValuePattern on a live, non-password element of the target.
            unsafe {
                let p = live
                    .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                    .ok();
                if let Some(p) = &p
                    && p.CurrentIsReadOnly().map(|b| b.as_bool()).unwrap_or(true)
                {
                    return Err("field_read_only: the field is read-only".into());
                }
                p.and_then(|p| p.CurrentValue().ok()).map(|v| v.to_string())
            }
        } else {
            None
        };
        // Windive lets Background mode bring the app to the front for a
        // field it must type into ("press #N" on Outlook's subject was
        // refused, 17.12.2026); plain Freefall keeps refusing.
        let front_ok = super::input::SHORTCUTS_TO_FRONT.load(std::sync::atomic::Ordering::Relaxed);
        let act = uia::plan_act(&e, action, current.as_deref(), self.background && !front_ok)?;
        if self.background && front_ok && act == UiaAct::Focus {
            super::apps::bring_forward(target.pid);
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        // The element's centre on screen, for a companion that shows where
        // the agent acts (win/activity.rs).
        // SAFETY: a plain property read on a live element of the target.
        if let Ok(r) = unsafe { live.CurrentBoundingRectangle() }
            && r.right > r.left
        {
            super::activity::emit(super::activity::Activity::Point {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
            });
        }
        // SAFETY: pattern calls on a live element of the bound target.
        let done = unsafe {
            match &act {
                UiaAct::Invoke => live
                    .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    .and_then(|p| p.Invoke()),
                UiaAct::Toggle => live
                    .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                    .and_then(|p| p.Toggle()),
                UiaAct::Select => live
                    .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
                    .and_then(|p| p.Select()),
                UiaAct::Expand => live
                    .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
                    .and_then(|p| p.Expand()),
                UiaAct::DefaultAction => live
                    .GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId)
                    .and_then(|p| p.DoDefaultAction()),
                UiaAct::Focus => live.SetFocus(),
                UiaAct::SetValue(v) => live
                    .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                    .and_then(|p| p.SetValue(&BSTR::from(v.as_str()))),
            }
        };
        // "Not in this state" (an account menu that is open already): nothing
        // was done. The page's own click may still work; if not, the agent
        // looks again instead of the task ending there (19.12.2026, "Öffne
        // mein Profil").
        const INVALID_OPERATION: i32 = 0x8013_1509_u32 as i32;
        if let Err(e) = &done
            && e.code().0 == INVALID_OPERATION
            && matches!(act, UiaAct::Invoke | UiaAct::Expand | UiaAct::Toggle | UiaAct::Select)
        {
            // SAFETY: the same live element.
            unsafe {
                live.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId)
                    .and_then(|p| p.DoDefaultAction())
            }
            .map_err(|_| "stale_target")?;
            return Ok(UiaAct::DefaultAction.via());
        }
        done.map_err(err("act"))?;
        Ok(act.via())
    }
}
