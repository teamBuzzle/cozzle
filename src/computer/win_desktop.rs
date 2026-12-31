//! `Desktop` on Windows: UI Automation for one app. There is no call here that makes a key press, a click or a pointer
//! movement, and none that takes the keyboard from the window the person types in.
//!
//! Windows asks nobody for a permission: any program of the user can do what this file does. So the rules here hold for
//! agents that go through cozzle, and for nobody else (docs/wiki/Computer-Use.md).

use std::collections::HashMap;
use std::ffi::c_void;
use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoIncrementMTAUsage, SAFEARRAY};
use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayUnaccessData};
use windows::Win32::System::RemoteDesktop::{WTS_CURRENT_SESSION, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW, WTSSessionInfoEx};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, IsWindowEnabled, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GW_OWNER, GetClassNameW, GetForegroundWindow, GetLayeredWindowAttributes, GetMenu, GetMenuItemCount,
    GetMenuItemID, GetMenuState, GetMenuStringW, GetSubMenu, GetWindow, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, HMENU,
    IsIconic, IsWindow, IsWindowVisible, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, MF_BYPOSITION, MF_DISABLED, MF_GRAYED,
    PostMessageW, WM_COMMAND,
};
use windows::core::{BOOL, BSTR, Interface as _};

use super::engine::{Desktop, Entry, Node, NodeId, Rect, Tree, Window};
use super::rules::{App, OnScreen};
use super::win_identity;

/// How long an app may take for one answer. Longer, and it counts as gone.
const ANSWER_IN: u32 = 2_000;
/// Deeper than any real window; a broken app can report a circle.
const MAX_DEPTH: usize = 80;
const GONE: &str = "ref not found: the app removed it; take a new snapshot";

/// What a number of the engine stands for.
enum Known {
    Element(IUIAutomationElement),
    /// An entry of a classic menu, which is no element until the menu is open.
    Menu(MenuEntry),
}

/// Where an entry was and what stood there. The app can change the menu at any time.
#[derive(Clone, Debug, PartialEq)]
struct MenuEntry {
    window: HWND,
    menu: HMENU,
    at: u32,
    command: u32,
    name: String,
    is_disabled: bool,
}

impl MenuEntry {
    /// What stands there now. None: nothing, or a line between entries.
    fn read(window: HWND, menu: HMENU, at: u32) -> Option<Self> {
        let mut text = [0u16; 256];
        // SAFETY: reads a menu by its handle, with a buffer of a known size. One that is gone has no such entry.
        let (length, state, command) = unsafe {
            (GetMenuStringW(menu, at, Some(&mut text), MF_BYPOSITION), GetMenuState(menu, at, MF_BYPOSITION), GetMenuItemID(menu, at.cast_signed()))
        };
        let name = menu_name(&String::from_utf16_lossy(&text[..usize::try_from(length).unwrap_or_default()]));
        let is_disabled = state & (MF_DISABLED.0 | MF_GRAYED.0) != 0;
        (state != u32::MAX && !name.is_empty()).then_some(Self { window, menu, at, command, name, is_disabled })
    }

    /// Whether the same entry still stands there, in a menu of a window of `app`.
    fn is_there(&self, app: &App) -> bool {
        pid_of(self.window) == app.pid && Self::read(self.window, self.menu, self.at).as_ref() == Some(self)
    }
}

pub struct WinDesktop {
    automation: IUIAutomation,
    /// Everything below an element in one answer of the app.
    all: IUIAutomationCacheRequest,
    /// One element.
    one: IUIAutomationCacheRequest,
    /// Why no app can be used at all.
    blocked: Option<&'static str>,
    known: Vec<Known>,
    /// `known` elements by the number that UI Automation gives them.
    by_runtime: HashMap<Vec<i32>, NodeId>,
    /// The field the agent clicked. The app is not told: that would take the keyboard from the person.
    cursor: Option<NodeId>,
}

// SAFETY: UI Automation's client objects are free-threaded (they live in the multithreaded apartment, which `new` keeps),
// and the engine's lock lets one thread at a time in. A window handle is a number.
unsafe impl Send for WinDesktop {}

fn failed(error: windows::core::Error) -> String {
    format!("the app refused it ({}); take a new snapshot", error.code())
}

/// Whether a call ended because the app did not answer in time. After an action that opened a dialog it does not: the
/// action ran.
fn is_late(error: &windows::core::Error) -> bool {
    error.code().0 as u32 == UIA_E_TIMEOUT
}

impl WinDesktop {
    pub fn new(blocked: Option<&'static str>) -> windows::core::Result<Self> {
        const PROPERTIES: [UIA_PROPERTY_ID; 24] = [
            UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_IsPasswordPropertyId, UIA_HelpTextPropertyId,
            UIA_AutomationIdPropertyId, UIA_IsEnabledPropertyId, UIA_HasKeyboardFocusPropertyId, UIA_BoundingRectanglePropertyId,
            UIA_ProcessIdPropertyId, UIA_IsOffscreenPropertyId, UIA_IsDialogPropertyId, UIA_WindowIsModalPropertyId,
            UIA_ClassNamePropertyId, UIA_NativeWindowHandlePropertyId, UIA_ToggleToggleStatePropertyId,
            UIA_SelectionItemIsSelectedPropertyId, UIA_ScrollVerticallyScrollablePropertyId, UIA_IsInvokePatternAvailablePropertyId,
            UIA_IsTogglePatternAvailablePropertyId, UIA_IsSelectionItemPatternAvailablePropertyId,
            UIA_IsExpandCollapsePatternAvailablePropertyId, UIA_IsScrollItemPatternAvailablePropertyId,
            // Only whether there is a value. The value itself is asked for one by one, never for a password field.
            UIA_IsValuePatternAvailablePropertyId, UIA_ValueIsReadOnlyPropertyId,
        ];
        // SAFETY: plain COM calls. The apartment is kept for the life of the process, so every thread of it may call.
        unsafe {
            CoIncrementMTAUsage()?;
            let automation: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            let limits: IUIAutomation2 = automation.cast()?;
            limits.SetConnectionTimeout(ANSWER_IN)?;
            limits.SetTransactionTimeout(ANSWER_IN)?;
            // Else each action would bring the app to the front, with the keyboard.
            limits.SetAutoSetFocus(false)?;
            let request = |scope: TreeScope| -> windows::core::Result<IUIAutomationCacheRequest> {
                let request = automation.CreateCacheRequest()?;
                PROPERTIES.iter().try_for_each(|property| request.AddProperty(*property))?;
                request.SetTreeScope(scope)?;
                request.SetAutomationElementMode(AutomationElementMode_Full)?;
                Ok(request)
            };
            let (all, one) = (request(TreeScope_Subtree)?, request(TreeScope_Element)?);
            Ok(Self { automation, all, one, blocked, known: Vec::new(), by_runtime: HashMap::new(), cursor: None })
        }
    }

    fn id_of(&mut self, element: &IUIAutomationElement) -> NodeId {
        // SAFETY: returns an array that is ours.
        let runtime = unsafe { element.GetRuntimeId() }.map(numbers).unwrap_or_default();
        if let Some(id) = self.by_runtime.get(&runtime).filter(|_| !runtime.is_empty()) {
            return *id;
        }
        let id = self.known.len() as NodeId;
        if !runtime.is_empty() {
            self.by_runtime.insert(runtime, id);
        }
        self.known.push(Known::Element(element.clone()));
        id
    }

    fn known(&self, id: NodeId) -> Result<&Known, String> {
        self.known.get(usize::try_from(id).unwrap_or(usize::MAX)).ok_or_else(|| GONE.into())
    }

    /// The element as it is now, when it still belongs to the app.
    fn element(&self, app: &App, id: NodeId) -> Result<IUIAutomationElement, String> {
        let Known::Element(element) = self.known(id)? else { return Err(GONE.into()) };
        // SAFETY: live COM objects.
        let now = unsafe { element.BuildUpdatedCache(&self.one) }.map_err(|_| GONE)?;
        if is_of(&now, app) { Ok(now) } else { Err(GONE.into()) }
    }

    fn read(&self, element: &IUIAutomationElement, id: NodeId, in_dialog: bool) -> Node {
        // SAFETY: reads what the cache request asked for; an error stands for "not there".
        unsafe {
            let flag = |property| flag(element, property);
            let text = |value: windows::core::Result<BSTR>| value.map(|t| t.to_string()).unwrap_or_default();
            let kind = element.CachedControlType().unwrap_or_default();
            // One that does not say counts as a password field.
            let is_secret = element.CachedIsPassword().map_or(true, |is| is.as_bool());
            let (role, is_control) = if is_secret { ("password field", true) } else { role_of(kind) };
            let has_value = flag(UIA_IsValuePatternAvailablePropertyId);
            let value = (has_value && !is_secret).then(|| value_of(element)).flatten();
            let is_field = matches!(role, "text field" | "text area" | "combo box");
            let has_toggle = flag(UIA_IsTogglePatternAvailablePropertyId);
            let has_choice = flag(UIA_IsSelectionItemPatternAvailablePropertyId);
            let can_open = flag(UIA_IsExpandCollapsePatternAvailablePropertyId);
            let mut actions = Vec::new();
            if flag(UIA_IsInvokePatternAvailablePropertyId) || has_toggle || has_choice || can_open {
                actions.push("AXPress".to_owned());
            }
            if flag(UIA_ScrollVerticallyScrollablePropertyId) {
                actions.extend(["AXScrollUpByPage".to_owned(), "AXScrollDownByPage".to_owned()]);
            }
            if flag(UIA_IsScrollItemPatternAvailablePropertyId) {
                actions.push("AXScrollToVisible".to_owned());
            }
            let checked = match role {
                "checkbox" | "switch" if has_toggle => Some(is_on(element)),
                "radio button" if has_choice => Some(flag(UIA_SelectionItemIsSelectedPropertyId)),
                _ => None,
            };
            let name = text(element.CachedName());
            let (help, called) = (text(element.CachedHelpText()), text(element.CachedAutomationId()));
            Node {
                id,
                role: role.into(),
                hints: Some(help).into_iter().filter(|t| !t.is_empty() && *t != name).collect(),
                ids: Some(called).into_iter().filter(|t| !t.is_empty()).collect(),
                value: value.filter(|v| *v != name),
                name,
                is_secret,
                is_editable: is_secret || (is_field && has_value && !flag(UIA_ValueIsReadOnlyPropertyId)),
                is_control,
                is_disabled: !flag(UIA_IsEnabledPropertyId),
                is_focused: self.cursor.map_or_else(|| flag(UIA_HasKeyboardFocusPropertyId), |cursor| cursor == id),
                checked,
                in_dialog,
                frame: element.CachedBoundingRectangle().ok().map(|r| rect(&r)).filter(|r| r.w > 0. && r.h > 0.),
                actions,
            }
        }
    }

    fn walk(&mut self, app: &App, element: &IUIAutomationElement, depth: usize, in_dialog: bool, limit: usize, out: &mut Tree) {
        // A part that another process draws, such as web content, says nothing about its password fields here.
        if out.nodes.len() >= limit || depth > MAX_DEPTH || !is_of(element, app) {
            out.is_whole = false;
            return;
        }
        let in_dialog = in_dialog || is_dialog(element);
        let id = self.id_of(element);
        let node = self.read(element, id, in_dialog);
        let is_secret = node.is_secret;
        out.nodes.push(node);
        if is_secret {
            return;
        }
        // SAFETY: the children came with the element.
        unsafe {
            // No list at all stands for no children.
            let Ok(children) = element.GetCachedChildren() else { return };
            for at in 0..children.Length().unwrap_or_default() {
                match children.GetElement(at) {
                    Ok(child) => self.walk(app, &child, depth + 1, in_dialog, limit, out),
                    Err(_) => out.is_whole = false,
                }
            }
        }
    }

    /// Whether an element sits in a dialog, from the element up. When the way up cannot be read to its end, it does.
    fn is_in_dialog(&self, element: &IUIAutomationElement) -> bool {
        // SAFETY: live COM objects.
        unsafe {
            let (Ok(walker), Ok(desktop)) = (self.automation.ControlViewWalker(), self.automation.GetRootElement()) else { return true };
            let mut at = element.clone();
            for _ in 0..MAX_DEPTH {
                if self.automation.CompareElements(&at, &desktop).is_ok_and(|is_same| is_same.as_bool()) {
                    return false;
                }
                if is_dialog(&at) {
                    return true;
                }
                let Ok(parent) = walker.GetParentElementBuildCache(&at, &self.one) else { return true };
                at = parent;
            }
            true
        }
    }

    /// The entries of a classic menu, read without opening it.
    fn entries(&mut self, window: HWND, menu: HMENU, depth: usize) -> Vec<Entry> {
        const MOST_LEVELS: usize = 4;
        let mut out = Vec::new();
        // SAFETY: reads a menu by its handle; one that is gone has no entries.
        let count = unsafe { GetMenuItemCount(Some(menu)) }.max(0);
        for at in 0..count.cast_unsigned() {
            let Some(entry) = MenuEntry::read(window, menu, at) else { continue };
            // SAFETY: as above.
            let sub = unsafe { GetSubMenu(menu, at.cast_signed()) };
            let has_menu = !sub.is_invalid();
            let items = if has_menu && depth < MOST_LEVELS { self.entries(window, sub, depth + 1) } else { Vec::new() };
            let id = self.known.len() as NodeId;
            out.push(Entry { id, name: entry.name.clone(), is_disabled: entry.is_disabled, has_menu, items });
            self.known.push(Known::Menu(entry));
        }
        out
    }
}

/// A menu text without its shortcut and its underlined letter.
fn menu_name(text: &str) -> String {
    let text = text.split('\t').next().unwrap_or_default();
    // "&&" stands for one "&".
    text.replace("&&", "\u{0}").replace('&', "").replace('\u{0}', "&").trim().to_owned()
}

fn rect(r: &RECT) -> Rect {
    Rect { x: r.left.into(), y: r.top.into(), w: (r.right - r.left).into(), h: (r.bottom - r.top).into() }
}

fn numbers(array: *mut SAFEARRAY) -> Vec<i32> {
    if array.is_null() {
        return Vec::new();
    }
    // SAFETY: an array of 32-bit numbers with one dimension, which UI Automation documents, freed here once.
    unsafe {
        let length = match (SafeArrayGetLBound(array, 1), SafeArrayGetUBound(array, 1)) {
            (Ok(low), Ok(high)) => usize::try_from(high - low + 1).unwrap_or_default(),
            _ => 0,
        };
        let mut data: *mut c_void = std::ptr::null_mut();
        let mut out = Vec::new();
        if SafeArrayAccessData(array, &raw mut data).is_ok() {
            out = std::slice::from_raw_parts(data.cast::<i32>(), length).to_vec();
            SafeArrayUnaccessData(array).ok();
        }
        SafeArrayDestroy(array).ok();
        out
    }
}

fn is_of(element: &IUIAutomationElement, app: &App) -> bool {
    // SAFETY: reads a cached property.
    unsafe { element.CachedProcessId() }.is_ok_and(|pid| pid == app.pid)
}

/// The class of the system's own dialogs.
const DIALOG: &str = "#32770";

/// Whether this element is a dialog. What does not say counts as one, because then even "OK" is asked about.
fn is_dialog(element: &IUIAutomationElement) -> bool {
    let says = |property| {
        // SAFETY: reads a cached property.
        let value = unsafe { element.GetCachedPropertyValue(property) };
        value.is_ok_and(|value| bool::try_from(&value).is_ok_and(|is| !is))
    };
    // SAFETY: reads cached properties, and asks about a window by its handle.
    unsafe {
        let is_plain = says(UIA_IsDialogPropertyId) && says(UIA_WindowIsModalPropertyId);
        let is_other_class = element.CachedClassName().is_ok_and(|class| class != DIALOG);
        // Not every element is a window of its own. One whose owner takes no input stands in front of it, as a question.
        let holds_owner_up = |window: HWND| GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid() && !IsWindowEnabled(owner).as_bool());
        let window = element.CachedNativeWindowHandle();
        !is_plain || !is_other_class || window.is_err() || window.is_ok_and(|window| !window.is_invalid() && holds_owner_up(window))
    }
}

/// A yes-or-no property that came with the element. Anything else is no.
fn flag(element: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> bool {
    // SAFETY: reads a cached property.
    unsafe { element.GetCachedPropertyValue(property) }.ok().and_then(|value| bool::try_from(&value).ok()).unwrap_or_default()
}

fn is_on(element: &IUIAutomationElement) -> bool {
    // SAFETY: as above. A toggle state is a number: 0 off, 1 on, 2 mixed.
    let state = unsafe { element.GetCachedPropertyValue(UIA_ToggleToggleStatePropertyId) };
    state.ok().and_then(|value| i32::try_from(&value).ok()) == Some(1)
}

fn value_of(element: &IUIAutomationElement) -> Option<String> {
    // SAFETY: live COM objects.
    unsafe {
        let pattern: IUIAutomationValuePattern = element.GetCurrentPatternAs(UIA_ValuePatternId).ok()?;
        pattern.CurrentValue().ok().map(|value| value.to_string())
    }
}

/// Plain words for a control type, and whether it is something to use.
fn role_of(kind: UIA_CONTROLTYPE_ID) -> (&'static str, bool) {
    #[allow(non_upper_case_globals)]
    match kind {
        UIA_ButtonControlTypeId => ("button", true),
        UIA_SplitButtonControlTypeId => ("menu button", true),
        UIA_EditControlTypeId => ("text field", true),
        UIA_DocumentControlTypeId => ("text area", true),
        UIA_ComboBoxControlTypeId => ("combo box", true),
        UIA_CheckBoxControlTypeId => ("checkbox", true),
        UIA_RadioButtonControlTypeId => ("radio button", true),
        UIA_MenuItemControlTypeId => ("menu item", true),
        UIA_HyperlinkControlTypeId => ("link", true),
        UIA_SliderControlTypeId => ("slider", true),
        UIA_SpinnerControlTypeId => ("stepper", true),
        UIA_TabItemControlTypeId => ("tab", true),
        UIA_ListItemControlTypeId | UIA_TreeItemControlTypeId | UIA_DataItemControlTypeId => ("row", true),
        UIA_HeaderItemControlTypeId => ("cell", false),
        UIA_ImageControlTypeId => ("image", false),
        UIA_TextControlTypeId => ("text", false),
        UIA_WindowControlTypeId => ("window", false),
        _ => ("group", false),
    }
}

/// A window on the screen with its process.
#[derive(Clone, Debug)]
pub struct TopWindow {
    pub hwnd: HWND,
    pub shown: OnScreen,
    pub title: String,
    pub class: String,
}

fn text_of(read: impl Fn(&mut [u16]) -> i32) -> String {
    let mut text = [0u16; 512];
    let length = usize::try_from(read(&mut text)).unwrap_or_default();
    String::from_utf16_lossy(&text[..length.min(text.len())])
}

fn class_of(hwnd: HWND) -> String {
    // SAFETY: a buffer of a known size; a window that is gone has no name.
    text_of(|text| unsafe { GetClassNameW(hwnd, text) })
}

fn pid_of(hwnd: HWND) -> i32 {
    let mut pid = 0u32;
    // SAFETY: room for one number.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    pid.cast_signed()
}

fn collect(from: Option<HWND>) -> Vec<HWND> {
    unsafe extern "system" fn add(hwnd: HWND, into: LPARAM) -> BOOL {
        // SAFETY: the list that `collect` passes, alive during the call.
        unsafe { (*(into.0 as *mut Vec<HWND>)).push(hwnd) };
        true.into()
    }
    let mut found: Vec<HWND> = Vec::new();
    let into = LPARAM((&raw mut found) as isize);
    // SAFETY: the callback only adds to `found`, which outlives the call. An error leaves what was found so far.
    unsafe {
        match from {
            Some(parent) => _ = EnumChildWindows(Some(parent), Some(add), into),
            None => _ = EnumWindows(Some(add), into),
        }
    }
    found
}

/// The windows on the screen, front first. A Store app shows in a frame of the system; its own window lies inside, and
/// the app counts as its owner.
pub fn top_windows() -> Vec<TopWindow> {
    const FRAME: &str = "ApplicationFrameWindow";
    const CONTENT: &str = "Windows.UI.Core.CoreWindow";
    let read = |hwnd: HWND| -> Option<TopWindow> {
        // SAFETY: each call takes a window by its handle, with room for its answer, and fails for one that is gone.
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return None;
            }
            let (mut cloaked, mut frame) = (0u32, RECT::default());
            // Windows of other desktops and suspended apps are there but not drawn.
            let is_cloaked = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4).is_ok() && cloaked != 0;
            let size = std::mem::size_of::<RECT>() as u32;
            // Without the invisible border that `GetWindowRect` counts in.
            if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut frame).cast(), size).is_err() {
                GetWindowRect(hwnd, &raw mut frame).ok()?;
            }
            let frame = rect(&frame);
            if is_cloaked || frame.w <= 0. || frame.h <= 0. {
                return None;
            }
            let (mut alpha, mut flags) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
            let is_layered = GetLayeredWindowAttributes(hwnd, None, Some(&raw mut alpha), Some(&raw mut flags)).is_ok();
            let is_clear = is_layered && flags.contains(LWA_ALPHA) && alpha == 0;
            let class = class_of(hwnd);
            let content = (class == FRAME).then(|| collect(Some(hwnd)).into_iter().find(|child| class_of(*child) == CONTENT)).flatten();
            let pid = pid_of(content.unwrap_or(hwnd));
            let title = text_of(|text| GetWindowTextW(hwnd, text));
            let shown = OnScreen { pid, number: hwnd.0 as usize as u32, frame, is_clear };
            Some(TopWindow { hwnd: content.unwrap_or(hwnd), shown, title, class })
        }
    };
    collect(None).into_iter().filter_map(read).collect()
}

fn windows_of(app: &App) -> Vec<TopWindow> {
    let all = top_windows().into_iter();
    all.filter(|w| w.shown.pid == app.pid && !w.shown.is_clear).collect()
}

/// The session is locked, or its user is not at the screen.
fn is_locked() -> bool {
    /// `WTS_SESSIONSTATE_LOCK`
    const LOCKED: i32 = 0;
    let (mut buffer, mut size) = (windows::core::PWSTR::null(), 0u32);
    // SAFETY: the call makes a buffer that is read once its size is known, and freed here.
    unsafe {
        if WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &raw mut buffer, &raw mut size).is_err() {
            return true;
        }
        let is_locked = if size as usize >= std::mem::size_of::<WTSINFOEXW>() {
            let info = &*buffer.0.cast::<WTSINFOEXW>();
            // Active: somebody sees this session.
            info.Level != 1 || info.Data.WTSInfoExLevel1.SessionFlags == LOCKED || info.Data.WTSInfoExLevel1.SessionState.0 != 0
        } else {
            true
        };
        WTSFreeMemory(buffer.0.cast());
        is_locked
    }
}

impl Desktop for WinDesktop {
    /// `Instant` counts on while the computer sleeps here.
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn find(&self, name: &str) -> Result<App, String> {
        if let Some(why) = self.blocked {
            return Err(why.to_owned());
        }
        let wanted = name.trim().to_lowercase();
        let mut pids: Vec<i32> = top_windows().iter().filter(|w| !w.title.is_empty()).map(|w| w.shown.pid).collect();
        pids.sort_unstable();
        pids.dedup();
        let mut found: Vec<App> = pids.into_iter().filter_map(win_identity::identify).collect();
        found.retain(|app| {
            let id = app.id.to_lowercase();
            [app.name.to_lowercase().as_str(), &id, id.trim_end_matches(".exe")].contains(&wanted.as_str())
        });
        match found.as_slice() {
            [app] => Ok(app.clone()),
            [] => Err(format!("{name} is not running; ask the user to open it, or check the name")),
            _ => Err(format!("{name} runs more than once; ask the user to close the others")),
        }
    }

    /// `find` checked the program's signature, and its file cannot be changed while it runs, so the same start is the
    /// same app.
    fn is_same(&self, app: &App) -> bool {
        win_identity::started(app.pid) == Some(app.started)
    }

    fn runs_terminal(&self, app: &App) -> bool {
        super::rules::runs_terminal(app.pid, &win_identity::processes())
    }

    fn is_away(&self) -> bool {
        is_locked()
    }

    fn is_in_use(&self, app: &App) -> bool {
        const JUST_NOW: u32 = 2_000;
        let mut last = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        // SAFETY: room for the answer, which says its size.
        unsafe {
            let front = pid_of(GetForegroundWindow());
            let is_front = front == app.pid || windows_of(app).first().is_some_and(|w| pid_of(w.hwnd) == app.pid && w.shown.number == GetForegroundWindow().0 as usize as u32);
            is_front && GetLastInputInfo(&raw mut last).as_bool() && GetTickCount().wrapping_sub(last.dwTime) < JUST_NOW
        }
    }

    fn windows(&self, app: &App) -> Vec<Window> {
        windows_of(app).into_iter().map(|w| Window { id: w.shown.number, title: w.title, frame: w.shown.frame }).collect()
    }

    fn has_window(&self, _: &App, window: u32) -> bool {
        // SAFETY: only asks whether the handle names a window.
        unsafe { IsWindow(Some(HWND(window as usize as *mut c_void))) }.as_bool()
    }

    fn tree(&mut self, app: &App, limit: usize) -> Tree {
        let mut out = Tree { nodes: Vec::new(), is_whole: true };
        for window in windows_of(app) {
            // SAFETY: live COM objects and a window handle, which can be gone.
            match unsafe { self.automation.ElementFromHandleBuildCache(window.hwnd, &self.all) } {
                Ok(root) => self.walk(app, &root, 0, false, limit, &mut out),
                Err(_) => out.is_whole = false,
            }
        }
        out
    }

    fn node(&self, app: &App, id: NodeId) -> Option<Node> {
        if let Known::Menu(entry) = self.known(id).ok()? {
            let (name, is_disabled) = (entry.name.clone(), entry.is_disabled);
            return entry.is_there(app).then(|| Node { id, role: "menu item".into(), name, is_disabled, is_control: true, ..Node::default() });
        }
        let element = self.element(app, id).ok()?;
        Some(self.read(&element, id, self.is_in_dialog(&element)))
    }

    /// Classic menus only. The entries of newer ones are elements, which show once their menu is open.
    fn menus(&mut self, app: &App) -> Vec<Entry> {
        let mut out = Vec::new();
        for window in windows_of(app) {
            // SAFETY: a window without a menu has a null one.
            let bar = unsafe { GetMenu(window.hwnd) };
            if !bar.is_invalid() {
                out.extend(self.entries(window.hwnd, bar, 0));
            }
        }
        out
    }

    fn perform(&mut self, app: &App, id: NodeId, action: &str) -> Result<(), String> {
        if let Known::Menu(entry) = self.known(id)? {
            if !entry.is_there(app) {
                return Err(GONE.into());
            }
            // What the app gets when somebody chooses the entry. It is no input: it reaches this window alone.
            // SAFETY: posts a number to a window.
            return unsafe { PostMessageW(Some(entry.window), WM_COMMAND, WPARAM(entry.command as usize), LPARAM(0)) }.map_err(failed);
        }
        let element = self.element(app, id)?;
        // SAFETY: live COM objects. A pattern the element does not have is an error.
        let done = unsafe {
            match action {
                "AXPress" => press(&element),
                "AXScrollUpByPage" | "AXScrollDownByPage" => element
                    .GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
                    .and_then(|p| p.Scroll(ScrollAmount_NoAmount, if action.contains("Up") { ScrollAmount_LargeDecrement } else { ScrollAmount_LargeIncrement })),
                "AXScrollToVisible" => element
                    .GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId)
                    .and_then(|p| p.ScrollIntoView()),
                _ => return Err(format!("the app does not offer {action}")),
            }
        };
        match done {
            Err(error) if !is_late(&error) => Err(failed(error)),
            _ => Ok(()),
        }
    }

    fn focus(&mut self, app: &App, id: NodeId) -> Result<(), String> {
        self.element(app, id)?;
        self.cursor = Some(id);
        Ok(())
    }

    fn set_text(&mut self, app: &App, id: NodeId, text: &str) -> Result<(), String> {
        let element = self.element(app, id)?;
        // SAFETY: live COM objects.
        unsafe {
            let pattern: IUIAutomationValuePattern = element.GetCurrentPatternAs(UIA_ValuePatternId).map_err(failed)?;
            pattern.SetValue(&BSTR::from(text)).map_err(failed)
        }
    }

    /// At the end of the field: UI Automation does not say where the cursor is without giving the field the keyboard.
    fn insert_text(&mut self, app: &App, id: NodeId, text: &str) -> Result<(), String> {
        let before = value_of(&self.element(app, id)?).ok_or("the field does not say what is in it, so nothing was added; use `cozzle computer fill`")?;
        self.set_text(app, id, &format!("{before}{text}"))
    }

    fn picture(&mut self, _: &App, _: u32) -> Result<String, String> {
        Err("pictures are not available on Windows yet; use `cozzle computer snapshot`".into())
    }
}

/// Uses the first way the element offers to be pressed. The default action of old controls is not one of them: Windows
/// may carry it out with made-up clicks.
unsafe fn press(element: &IUIAutomationElement) -> windows::core::Result<()> {
    // SAFETY: live COM objects.
    unsafe {
        if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
            return pattern.Invoke();
        }
        if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
            return pattern.Toggle();
        }
        if let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
            return pattern.Select();
        }
        let pattern = element.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)?;
        if pattern.CurrentExpandCollapseState()? == ExpandCollapseState_Collapsed { pattern.Expand() } else { pattern.Collapse() }
    }
}

#[cfg(test)]
#[path = "win_desktop_tests.rs"]
mod tests;
