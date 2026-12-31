//! `Desktop` on macOS: the accessibility tree of one app. There is no call here that makes a key press, a click or a
//! pointer movement, so nothing in this file can reach another app, a system dialog or cozzle.

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use core_foundation::array::CFArray;
use core_foundation::base::{CFGetTypeID, CFHash, CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication, NSWorkspace};

use super::engine::{Desktop, Entry, Node, NodeId, Rect, Tree, Window};
use super::rules::{App, OnScreen, Process};

type Element = CFTypeRef;
type AXError = i32;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> Element;
    fn AXUIElementGetTypeID() -> usize;
    fn AXUIElementGetPid(element: Element, pid: *mut i32) -> AXError;
    fn AXUIElementCopyAttributeValue(element: Element, name: CFStringRef, value: *mut CFTypeRef) -> AXError;
    fn AXUIElementSetAttributeValue(element: Element, name: CFStringRef, value: CFTypeRef) -> AXError;
    fn AXUIElementIsAttributeSettable(element: Element, name: CFStringRef, settable: *mut u8) -> AXError;
    fn AXUIElementCopyActionNames(element: Element, names: *mut CFTypeRef) -> AXError;
    fn AXUIElementPerformAction(element: Element, action: CFStringRef) -> AXError;
    fn AXUIElementSetMessagingTimeout(element: Element, seconds: f32) -> AXError;
    fn AXValueGetValue(value: CFTypeRef, kind: u32, into: *mut c_void) -> u8;
    fn AXValueGetTypeID() -> usize;
    fn CGWindowListCopyWindowInfo(options: u32, relative: u32) -> CFTypeRef;
    fn CGSessionCopyCurrentDictionary() -> CFDictionaryRef;
    fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
}

const CANNOT_COMPLETE: AXError = -25204;
const UNSUPPORTED: AXError = -25205;
const NO_VALUE: AXError = -25212;
/// How long an app may take for one answer. Longer, and the element counts as gone.
const ANSWER_IN: f32 = 2.0;
/// Deeper than any real window; a broken app can report a circle.
const MAX_DEPTH: usize = 80;

/// An owned element.
#[derive(Clone)]
struct Ax(CFType);

// SAFETY: an accessibility element is an immutable reference (a process and a token). The system allows its use from
// any thread, and the engine's lock lets one thread at a time in.
unsafe impl Send for Ax {}

impl Ax {
    /// # Safety
    /// `value` is a +1 reference.
    unsafe fn owned(value: CFTypeRef) -> Option<CFType> {
        // SAFETY: checked for null, and the caller hands over its reference.
        (!value.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(value) })
    }

    fn app(pid: i32) -> Self {
        // SAFETY: returns a +1 reference for any pid. The timeout is set on an element that is alive.
        unsafe {
            let element = AXUIElementCreateApplication(pid);
            AXUIElementSetMessagingTimeout(element, ANSWER_IN);
            Self(CFType::wrap_under_create_rule(element))
        }
    }

    fn get(&self, name: &str) -> Option<CFType> {
        self.try_get(name).ok().flatten()
    }

    /// The attribute, None when the element has none of that name. Err: the app did not say.
    fn try_get(&self, name: &str) -> Result<Option<CFType>, AXError> {
        let name = CFString::new(name);
        let mut value: CFTypeRef = std::ptr::null();
        // SAFETY: the element and the name are alive, and `value` has room for one reference, which is ours.
        unsafe {
            match AXUIElementCopyAttributeValue(self.0.as_CFTypeRef(), name.as_concrete_TypeRef(), &raw mut value) {
                0 => Ok(Self::owned(value)),
                NO_VALUE | UNSUPPORTED => Ok(None),
                error => Err(error),
            }
        }
    }

    fn text(&self, name: &str) -> String {
        self.get(name).and_then(|v| v.downcast::<CFString>()).map(|s| s.to_string()).unwrap_or_default()
    }

    fn flag(&self, name: &str) -> Option<bool> {
        self.get(name)?.downcast::<CFBoolean>().map(Into::into)
    }

    fn element(&self, name: &str) -> Option<Self> {
        self.get(name).and_then(Self::from_value)
    }

    fn from_value(value: CFType) -> Option<Self> {
        // SAFETY: reads the type of a live object.
        let is_element = unsafe { CFGetTypeID(value.as_CFTypeRef()) == AXUIElementGetTypeID() };
        is_element.then_some(Self(value))
    }

    fn elements(&self, name: &str) -> Vec<Self> {
        self.try_elements(name).unwrap_or_default()
    }

    fn try_elements(&self, name: &str) -> Result<Vec<Self>, AXError> {
        let Some(list) = self.try_get(name)?.and_then(|v| v.downcast::<CFArray>()) else {
            return Ok(Vec::new());
        };
        // SAFETY: the array keeps its items alive; the get rule retains each for us.
        Ok(list.iter().filter_map(|item| Self::from_value(unsafe { CFType::wrap_under_get_rule(*item) })).collect())
    }

    /// Its role and subrole. None: the app did not say, so it can be anything, also a password field.
    fn kind(&self) -> Option<(String, String)> {
        let text = |v: Option<CFType>| v.and_then(|v| v.downcast::<CFString>()).map(|s| s.to_string()).unwrap_or_default();
        let role = text(self.try_get("AXRole").ok()?);
        (!role.is_empty()).then_some((role, text(self.try_get("AXSubrole").ok()?)))
    }

    fn pid(&self) -> Option<i32> {
        let mut pid = 0;
        // SAFETY: a live element and room for its process.
        (unsafe { AXUIElementGetPid(self.0.as_CFTypeRef(), &raw mut pid) } == 0).then_some(pid)
    }

    fn actions(&self) -> Vec<String> {
        let mut names: CFTypeRef = std::ptr::null();
        // SAFETY: as in `get`.
        let names = unsafe {
            let error = AXUIElementCopyActionNames(self.0.as_CFTypeRef(), &raw mut names);
            if error == 0 { Self::owned(names) } else { None }
        };
        let Some(names) = names.and_then(|v| v.downcast::<CFArray>()) else {
            return Vec::new();
        };
        let name = |item: *const c_void| {
            // SAFETY: as in `elements`.
            unsafe { CFType::wrap_under_get_rule(item) }.downcast::<CFString>().map(|s| s.to_string())
        };
        names.iter().filter_map(|item| name(*item)).collect()
    }

    /// The numbers of an `AXValue`: a point (kind 1) or a size (kind 2), both two doubles.
    fn pair(&self, name: &str, kind: u32) -> Option<(f64, f64)> {
        let value = self.get(name)?;
        let mut pair = [0f64; 2];
        // SAFETY: the type is checked first. CGPoint and CGSize are two doubles, and the call checks the kind.
        let is_read = unsafe {
            CFGetTypeID(value.as_CFTypeRef()) == AXValueGetTypeID()
                && AXValueGetValue(value.as_CFTypeRef(), kind, (&raw mut pair).cast()) != 0
        };
        is_read.then_some((pair[0], pair[1]))
    }

    fn frame(&self) -> Option<Rect> {
        let ((x, y), (w, h)) = (self.pair("AXPosition", 1)?, self.pair("AXSize", 2)?);
        (w > 0. && h > 0.).then_some(Rect { x, y, w, h })
    }

    fn can_set(&self, name: &str) -> bool {
        let (name, mut settable) = (CFString::new(name), 0);
        // SAFETY: a live element and room for one Boolean.
        let error = unsafe {
            AXUIElementIsAttributeSettable(self.0.as_CFTypeRef(), name.as_concrete_TypeRef(), &raw mut settable)
        };
        error == 0 && settable != 0
    }

    fn set(&self, name: &str, value: &CFType) -> Result<(), String> {
        let name = CFString::new(name);
        // SAFETY: all three are alive during the call, which copies what it keeps.
        result(unsafe {
            AXUIElementSetAttributeValue(self.0.as_CFTypeRef(), name.as_concrete_TypeRef(), value.as_CFTypeRef())
        })
    }

    fn perform(&self, action: &str) -> Result<(), String> {
        let action = CFString::new(action);
        // SAFETY: as in `set`.
        match unsafe { AXUIElementPerformAction(self.0.as_CFTypeRef(), action.as_concrete_TypeRef()) } {
            // A dialog that the action opened keeps the app from answering. The action ran.
            CANNOT_COMPLETE => Ok(()),
            error => result(error),
        }
    }
}

fn result(error: AXError) -> Result<(), String> {
    if error == 0 { Ok(()) } else { Err(format!("the app refused it (accessibility error {error}); take a new snapshot")) }
}

/// Plain words for a role of the system.
fn role_of(role: &str, subrole: &str) -> (&'static str, bool) {
    // The name, and whether it is something to use.
    match (role, subrole) {
        (_, "AXSecureTextField") => ("password field", true),
        (_, "AXSearchField") => ("search field", true),
        (_, "AXSwitch") => ("switch", true),
        (_, "AXTabButton") => ("tab", true),
        ("AXButton", _) => ("button", true),
        ("AXTextField", _) => ("text field", true),
        ("AXTextArea", _) => ("text area", true),
        ("AXComboBox", _) => ("combo box", true),
        ("AXCheckBox", _) => ("checkbox", true),
        ("AXRadioButton", _) => ("radio button", true),
        ("AXPopUpButton", _) => ("popup", true),
        ("AXMenuButton", _) => ("menu button", true),
        ("AXMenuItem", _) => ("menu item", true),
        ("AXLink", _) => ("link", true),
        ("AXSlider", _) => ("slider", true),
        ("AXIncrementor", _) => ("stepper", true),
        ("AXDisclosureTriangle", _) => ("disclosure", true),
        ("AXColorWell", _) => ("color", true),
        ("AXRow", _) => ("row", true),
        ("AXCell", _) => ("cell", false),
        ("AXImage", _) => ("image", false),
        ("AXHeading", _) => ("heading", false),
        ("AXStaticText", _) => ("text", false),
        ("AXScrollArea", _) => ("scroll area", false),
        ("AXWindow" | "AXSheet", _) => ("window", false),
        _ => ("group", false),
    }
}

pub struct MacDesktop {
    /// Where pictures go: the private folder of this confirmation.
    folder: PathBuf,
    /// Why no app can be used at all.
    blocked: Option<&'static str>,
    elements: Vec<Ax>,
    /// `elements` by their hash.
    known: HashMap<usize, Vec<NodeId>>,
    has_woken: bool,
    pictures: u32,
    /// `Instant` stands still while the Mac sleeps, and a confirmation must not outlast its time that way.
    start: (Instant, Duration),
}

/// Time since the start of the Mac, asleep or not. Nobody can set it.
fn awake_or_not() -> Duration {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: a known clock and room for its answer.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &raw mut time) };
    Duration::new(u64::try_from(time.tv_sec).unwrap_or_default(), u32::try_from(time.tv_nsec).unwrap_or_default())
}

impl MacDesktop {
    pub fn new(folder: PathBuf, blocked: Option<&'static str>) -> Self {
        Self { folder, blocked, elements: Vec::new(), known: HashMap::new(), has_woken: false, pictures: 0, start: (Instant::now(), awake_or_not()) }
    }

    fn id_of(&mut self, element: &Ax) -> NodeId {
        // SAFETY: hashes a live object.
        let hash = unsafe { CFHash(element.0.as_CFTypeRef()) };
        let same = self.known.entry(hash).or_default();
        if let Some(id) = same.iter().find(|id| self.elements[**id as usize].0 == element.0) {
            return *id;
        }
        let id = self.elements.len() as NodeId;
        same.push(id);
        self.elements.push(element.clone());
        id
    }

    /// The element, when it still belongs to the app. The system draws open and save panels, sign-in sheets and
    /// permission questions from processes of its own; those never pass.
    fn element(&self, app: &App, id: NodeId) -> Result<&Ax, String> {
        let element = self.elements.get(usize::try_from(id).unwrap_or(usize::MAX));
        element.filter(|e| e.pid() == Some(app.pid)).ok_or_else(|| "ref not found: the app removed it; take a new snapshot".into())
    }

    fn read(element: &Ax, id: NodeId, in_dialog: bool) -> Node {
        let (role, is_control) =
            element.kind().map_or(("password field", false), |(role, subrole)| role_of(&role, &subrole));
        let is_secret = role == "password field";
        let [title, description, help, identifier] =
            ["AXTitle", "AXDescription", "AXHelp", "AXIdentifier"].map(|name| element.text(name));
        // Never read for a password field, not even to throw it away.
        let value = if is_secret { None } else { element.get("AXValue") };
        let number = value.as_ref().and_then(|v| v.downcast::<CFNumber>()).and_then(|n| n.to_i64());
        let on = value.as_ref().and_then(|v| v.downcast::<CFBoolean>()).map(bool::from);
        let written = value.as_ref().and_then(|v| v.downcast::<CFString>()).map(|s| s.to_string());
        let is_box = matches!(role, "checkbox" | "radio button" | "switch");
        let is_label = role == "text" || role == "heading";
        let name = [&title, &description].into_iter().find(|t| !t.trim().is_empty()).cloned();
        let name = name.or_else(|| element.element("AXTitleUIElement").map(|label| label.text("AXValue")));
        let name = name.or_else(|| written.clone().filter(|_| is_label)).unwrap_or_default();
        let is_field = matches!(role, "text field" | "text area" | "search field" | "combo box");
        Node {
            id,
            role: role.into(),
            ids: Some(identifier).into_iter().filter(|id| !id.is_empty()).collect(),
            hints: [title, description, help].into_iter().filter(|t| !t.is_empty() && *t != name).collect(),
            value: written.or_else(|| number.map(|n| n.to_string())).filter(|v| !is_box && *v != name),
            name,
            is_secret,
            is_editable: is_secret || (is_field && element.can_set("AXValue")),
            is_control,
            is_disabled: element.flag("AXEnabled") == Some(false),
            is_focused: element.flag("AXFocused") == Some(true),
            checked: is_box.then(|| on.unwrap_or(number == Some(1))),
            in_dialog,
            frame: element.frame(),
            actions: element.actions(),
        }
    }

    fn walk(&mut self, app: &App, element: &Ax, depth: usize, in_dialog: bool, limit: usize, out: &mut Tree) {
        if out.nodes.len() >= limit || depth > MAX_DEPTH || element.pid() != Some(app.pid) || element.kind().is_none() {
            out.is_whole = false;
            return;
        }
        let is_dialog = || {
            let (role, subrole) = (element.text("AXRole"), element.text("AXSubrole"));
            role == "AXSheet" || matches!(subrole.as_str(), "AXDialog" | "AXSystemDialog")
        };
        let in_dialog = in_dialog || is_dialog();
        let id = self.id_of(element);
        let node = Self::read(element, id, in_dialog);
        let is_secret = node.is_secret;
        out.nodes.push(node);
        // Nothing inside a password field either.
        if is_secret {
            return;
        }
        match element.try_elements("AXChildren") {
            Ok(children) => children.iter().for_each(|child| self.walk(app, child, depth + 1, in_dialog, limit, out)),
            Err(_) => out.is_whole = false,
        }
    }

    /// Whether an element sits in a dialog, from the element up.
    fn is_in_dialog(element: &Ax) -> bool {
        let up = |e: &Ax| e.element("AXParent");
        std::iter::successors(Some(element.clone()), up).take(MAX_DEPTH).any(|e| {
            e.text("AXRole") == "AXSheet" || matches!(e.text("AXSubrole").as_str(), "AXDialog" | "AXSystemDialog")
        })
    }

    fn entries(&mut self, app: &App, menu: &Ax, depth: usize) -> Vec<Entry> {
        const MOST_LEVELS: usize = 4;
        if depth > MOST_LEVELS || menu.pid() != Some(app.pid) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for item in menu.elements("AXChildren") {
            let name = item.text("AXTitle");
            // A line between entries.
            if name.is_empty() {
                continue;
            }
            let id = self.id_of(&item);
            // One that cannot be read may open a menu too.
            let menus = item.try_elements("AXChildren");
            let has_menu = menus.as_ref().map_or(true, |menus| !menus.is_empty());
            let items = menus.unwrap_or_default().iter().flat_map(|sub| self.entries(app, sub, depth + 1)).collect();
            out.push(Entry { id, name, is_disabled: item.flag("AXEnabled") == Some(false), has_menu, items });
        }
        out
    }
}

/// Every process of the user that the system tells about.
fn processes() -> Vec<Process> {
    // The app that macOS names in its own questions about a process. Not in the headers; without it the parents have to do.
    // SAFETY: looks a name up among the loaded libraries. The function takes and returns a process number.
    let responsible = unsafe {
        let found = libc::dlsym(libc::RTLD_DEFAULT, c"responsibility_get_pid_responsible_for_pid".as_ptr());
        (!found.is_null()).then(|| std::mem::transmute::<*mut c_void, extern "C" fn(i32) -> i32>(found))
    };
    let mut pids = vec![0i32; 16 * 1024];
    let size = i32::try_from(std::mem::size_of_val(pids.as_slice())).unwrap_or(i32::MAX);
    // SAFETY: a buffer of the size the call is told. It answers with the number of processes.
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size) };
    pids.truncate(usize::try_from(count).unwrap_or_default());
    let responsible = |pid: i32| responsible.map_or(pid, |ask| ask(pid));
    let text = |name: &[libc::c_char]| {
        let name: Vec<u8> = name.iter().map(|c| c.cast_unsigned()).take_while(|c| *c != 0).collect();
        String::from_utf8_lossy(&name).into_owned()
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let read = |pid: i32| -> Process {
        /// No terminal.
        const NONE: u32 = u32::MAX;
        let number = |n: u32| i32::try_from(n).unwrap_or_default();
        if let Some(info) = info_of(pid) {
            let started = Duration::from_secs(info.pbi_start_tvsec) + Duration::from_micros(info.pbi_start_tvusec);
            let terminal = if info.e_tdev == NONE { 0 } else { info.e_tdev };
            // A clock that was set back makes it young, so then its age is not known.
            let age = now.checked_sub(started);
            return Process { pid, parent: number(info.pbi_ppid), responsible: responsible(pid), terminal, age, name: Some(text(&info.pbi_comm)) };
        }
        // Of another user, such as the `login` of a terminal.
        let short = short_info_of(pid);
        let name = short.as_ref().map(|info| text(&info.pbsi_comm));
        Process { pid, parent: short.map_or(0, |info| number(info.pbsi_ppid)), responsible: responsible(pid), terminal: 0, age: None, name }
    };
    pids.into_iter().filter(|pid| *pid > 0).map(read).collect()
}

/// `struct proc_bsdshortinfo` of `sys/proc_info.h`, which the system also gives for processes of other users.
#[repr(C)]
struct ShortInfo {
    pbsi_pid: u32,
    pbsi_ppid: u32,
    pbsi_pgid: u32,
    pbsi_status: u32,
    pbsi_comm: [libc::c_char; 16],
    pbsi_flags: u32,
    pbsi_ids: [u32; 6],
    pbsi_rfu: u32,
}

fn short_info_of(pid: i32) -> Option<ShortInfo> {
    const PROC_PIDT_SHORTBSDINFO: i32 = 13;
    // SAFETY: a plain struct of numbers, for which all zeroes is valid.
    let mut info: ShortInfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<ShortInfo>() as i32;
    // SAFETY: the buffer has the size the call is told.
    let got = unsafe { libc::proc_pidinfo(pid, PROC_PIDT_SHORTBSDINFO, 0, (&raw mut info).cast(), size) };
    (got == size).then_some(info)
}

/// When the process started, in microseconds.
pub fn started(pid: i32) -> Option<u64> {
    info_of(pid).map(|info| info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec)
}

fn info_of(pid: i32) -> Option<libc::proc_bsdinfo> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: a plain struct of numbers, for which all zeroes is valid, with its own size.
    let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    (got == size).then_some(info)
}

fn session_flag(name: &str) -> Option<bool> {
    // SAFETY: a +1 dictionary, or null without a session.
    let session = unsafe { CGSessionCopyCurrentDictionary() };
    if session.is_null() {
        return None;
    }
    // SAFETY: checked for null; its keys are strings and its values objects.
    let session: CFDictionary<CFString, CFType> = unsafe { CFDictionary::wrap_under_create_rule(session) };
    let value = session.find(CFString::new(name))?;
    // The system uses both kinds for its flags.
    let number = value.downcast::<CFNumber>().and_then(|n| n.to_i64()).map(|n| n != 0);
    value.downcast::<CFBoolean>().map(Into::into).or(number)
}

/// The plain windows of a process, front first: number and frame. `in_view`: only those on the screen.
pub fn windows_of(pid: i32, in_view: bool) -> Vec<(u32, Rect)> {
    let all = list_windows(in_view);
    all.into_iter().filter(|(w, layer)| w.pid == pid && *layer == 0. && !w.is_clear).map(|(w, _)| (w.number, w.frame)).collect()
}

/// Whether the pointer is over `part` of window `number`, counted from the top left of the window.
pub fn is_pointer_over(number: u32, part: &Rect) -> bool {
    let window = list_windows(true).into_iter().map(|(w, _)| w).find(|w| w.number == number);
    window.zip(super::mac_input::pointer()).is_some_and(|(window, (x, y))| super::rules::is_over(&window.frame, part, x, y))
}

/// Whether something lies over window `number` of this program, or it is not on the screen.
pub fn is_covered(number: u32) -> bool {
    covering(number, is_window_server).is_some()
}

/// The plain windows of this program on the screen, and whether something covers each.
pub fn own_windows() -> Vec<(u32, bool)> {
    let own = i32::try_from(std::process::id()).unwrap_or_default();
    windows_of(own, true).into_iter().map(|(number, _)| (number, covering(number, is_around_windows).is_some())).collect()
}

/// The name of the program that lies over window `number` of this program. For a card above everything, and with
/// `is_app_window` for a plain window, over which the Dock and the menu bar may lie.
pub fn covering_name(number: u32, is_app_window: bool) -> Option<String> {
    let pid = covering(number, if is_app_window { is_around_windows } else { is_window_server })?;
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid).and_then(|app| app.localizedName());
    let file = || path_of(pid).and_then(|path| path.rsplit('/').next().map(str::to_owned)).unwrap_or_else(|| "macOS".into());
    Some(super::rules::plain_line(&app.map_or_else(file, |name| name.to_string()), 40))
}

fn covering(number: u32, is_system: fn(i32) -> bool) -> Option<i32> {
    let windows: Vec<OnScreen> = list_windows(true).into_iter().map(|(w, _)| w).collect();
    let own = i32::try_from(std::process::id()).unwrap_or_default();
    super::rules::covering(&windows, number, own, is_system)
}

/// The process that draws the pointer and the system's own marks on the screen, by where its program is: a place that
/// nobody can write to.
fn is_window_server(pid: i32) -> bool {
    path_of(pid).is_some_and(|path| path.starts_with("/System/Library/PrivateFrameworks/SkyLight.framework/"))
}

/// The parts of macOS that lie around or over plain windows all the time: the Dock, the menu bar and its menus, and the
/// frames of the window manager. No other app of macOS, because some of them show what a program gives them.
fn is_around_windows(pid: i32) -> bool {
    const PARTS: [&str; 5] = ["Dock", "WindowManager", "ControlCenter", "SystemUIServer", "TextInputMenuAgent"];
    let rest = path_of(pid).and_then(|path| path.strip_prefix("/System/Library/CoreServices/").map(str::to_owned));
    let is_part = rest.is_some_and(|rest| PARTS.iter().any(|part| rest.starts_with(&format!("{part}.app/"))));
    is_part || is_window_server(pid)
}

/// Where the program of a process is.
fn path_of(pid: i32) -> Option<String> {
    let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: a buffer of the size the call is told.
    let length = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), libc::PROC_PIDPATHINFO_MAXSIZE as u32) };
    let length = usize::try_from(length).unwrap_or_default();
    std::str::from_utf8(&path[..length]).ok().filter(|path| !path.is_empty()).map(str::to_owned)
}

/// Every window with its layer, front first. Needs no permission.
fn list_windows(in_view: bool) -> Vec<(OnScreen, f64)> {
    /// `kCGWindowListExcludeDesktopElements`
    const NO_DESKTOP: u32 = 1 << 4;
    const ON_SCREEN: u32 = 1;
    // SAFETY: returns a +1 array or null.
    let list = unsafe { Ax::owned(CGWindowListCopyWindowInfo(if in_view { NO_DESKTOP | ON_SCREEN } else { NO_DESKTOP }, 0)) };
    let Some(list) = list.and_then(|v| v.downcast::<CFArray>()) else {
        return Vec::new();
    };
    let read = |item: *const c_void| -> Option<(OnScreen, f64)> {
        // SAFETY: each item is a dictionary with string keys that the array keeps alive.
        let info: CFDictionary<CFString, CFType> = unsafe { CFDictionary::wrap_under_get_rule(item.cast()) };
        let number = |d: &CFDictionary<CFString, CFType>, key: &str| {
            d.find(CFString::new(key)).and_then(|v| v.downcast::<CFNumber>()).and_then(|n| n.to_f64())
        };
        let bounds = info.find(CFString::new("kCGWindowBounds"))?.downcast::<CFDictionary>()?;
        // SAFETY: the same object with the types it has: string keys and numbers.
        let bounds: CFDictionary<CFString, CFType> = unsafe { CFDictionary::wrap_under_get_rule(bounds.as_concrete_TypeRef()) };
        let side = |key: &str| number(&bounds, key);
        let frame = Rect { x: side("X")?, y: side("Y")?, w: side("Width")?, h: side("Height")? };
        let window = OnScreen {
            pid: number(&info, "kCGWindowOwnerPID")? as i32,
            number: number(&info, "kCGWindowNumber")? as u32,
            frame,
            is_clear: number(&info, "kCGWindowAlpha") == Some(0.),
        };
        Some((window, number(&info, "kCGWindowLayer").unwrap_or_default()))
    };
    list.iter().filter_map(|item| read(*item)).collect()
}

impl Desktop for MacDesktop {
    fn now(&self) -> Instant {
        self.start.0 + awake_or_not().saturating_sub(self.start.1)
    }

    fn find(&self, name: &str) -> Result<App, String> {
        if let Some(why) = self.blocked {
            return Err(why.to_owned());
        }
        autoreleasepool(|_| {
            let running = NSWorkspace::sharedWorkspace().runningApplications();
            let wanted = name.trim().to_lowercase();
            let is_it = |app: &NSRunningApplication| {
                let id = app.bundleIdentifier().map(|id| id.to_string().to_lowercase());
                let title = app.localizedName().map(|n| n.to_string().to_lowercase());
                let file = app.bundleURL().and_then(|url| url.lastPathComponent()).map(|f| f.to_string().to_lowercase());
                let file = file.as_deref().and_then(|f| f.strip_suffix(".app"));
                id.as_deref() == Some(&*wanted) || title.as_deref() == Some(&*wanted) || file == Some(&*wanted)
            };
            let mut found: Vec<_> = running.iter().filter(|app| is_it(app)).collect();
            // Parts of an app without a window can carry its name.
            if found.len() > 1 {
                found.retain(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular);
            }
            match found.as_slice() {
                [app] => super::mac_identity::identify(app).ok_or_else(|| format!("{name} is not running any more")),
                [] => Err(format!("{name} is not running; ask the user to open it, or check the name")),
                _ => Err(format!("{name} runs more than once; ask the user to close the others")),
            }
        })
    }

    /// The system checks the code of a running process itself and `find` checked its signature, so the same start is
    /// the same app.
    fn is_same(&self, app: &App) -> bool {
        started(app.pid) == Some(app.started)
    }

    fn runs_terminal(&self, app: &App) -> bool {
        super::rules::runs_terminal(app.pid, &processes())
    }

    fn is_away(&self) -> bool {
        session_flag("CGSSessionScreenIsLocked") == Some(true) || session_flag("kCGSSessionOnConsoleKey") != Some(true)
    }

    fn is_in_use(&self, app: &App) -> bool {
        /// Events of real devices only.
        const HID_STATE: i32 = 1;
        const ANY_EVENT: u32 = u32::MAX;
        const JUST_NOW: f64 = 2.0;
        let front = autoreleasepool(|_| NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| a.processIdentifier()));
        // SAFETY: takes two numbers and returns one.
        front == Some(app.pid) && unsafe { CGEventSourceSecondsSinceLastEventType(HID_STATE, ANY_EVENT) } < JUST_NOW
    }

    fn windows(&self, app: &App) -> Vec<Window> {
        let titled: Vec<(String, Option<Rect>)> =
            Ax::app(app.pid).elements("AXWindows").iter().map(|w| (w.text("AXTitle"), w.frame())).collect();
        let title = |frame: &Rect| titled.iter().find(|(_, f)| f.as_ref() == Some(frame)).map(|(t, _)| t.clone());
        windows_of(app.pid, true).into_iter().map(|(id, frame)| Window { id, title: title(&frame).unwrap_or_default(), frame }).collect()
    }

    fn has_window(&self, app: &App, window: u32) -> bool {
        windows_of(app.pid, false).iter().any(|(id, _)| *id == window)
    }

    fn tree(&mut self, app: &App, limit: usize) -> Tree {
        let root = Ax::app(app.pid);
        if !std::mem::replace(&mut self.has_woken, true) {
            // Apps built on a web view tell nothing about themselves before they are asked to. Others refuse it.
            root.set("AXManualAccessibility", &CFBoolean::true_value().as_CFType()).ok();
        }
        let windows = root.try_elements("AXWindows");
        let mut out = Tree { nodes: Vec::new(), is_whole: windows.is_ok() };
        for window in windows.unwrap_or_default() {
            self.walk(app, &window, 0, false, limit, &mut out);
        }
        out
    }

    fn node(&self, app: &App, id: NodeId) -> Option<Node> {
        let element = self.element(app, id).ok()?;
        // An element that is gone has no role.
        if element.text("AXRole").is_empty() {
            return None;
        }
        let node = Self::read(element, id, Self::is_in_dialog(element));
        // Menu entries are named by their title alone, as `entries` reads them.
        Some(if node.role == "menu item" { Node { name: element.text("AXTitle"), ..node } } else { node })
    }

    fn menus(&mut self, app: &App) -> Vec<Entry> {
        let Some(bar) = Ax::app(app.pid).element("AXMenuBar") else {
            return Vec::new();
        };
        // The first menu is the system's: it opens System Settings, ends apps and shuts down.
        let menus: Vec<Ax> = bar.elements("AXChildren").into_iter().skip(1).collect();
        let mut out = Vec::new();
        for menu in menus {
            let id = self.id_of(&menu);
            let items = menu.elements("AXChildren").iter().flat_map(|sub| self.entries(app, sub, 1)).collect();
            out.push(Entry { id, name: menu.text("AXTitle"), is_disabled: false, has_menu: true, items });
        }
        out
    }

    fn perform(&mut self, app: &App, id: NodeId, action: &str) -> Result<(), String> {
        self.element(app, id)?.perform(action)
    }

    fn focus(&mut self, app: &App, id: NodeId) -> Result<(), String> {
        self.element(app, id)?.set("AXFocused", &CFBoolean::true_value().as_CFType())
    }

    fn set_text(&mut self, app: &App, id: NodeId, text: &str) -> Result<(), String> {
        self.element(app, id)?.set("AXValue", &CFString::new(text).as_CFType())
    }

    fn insert_text(&mut self, app: &App, id: NodeId, text: &str) -> Result<(), String> {
        self.element(app, id)?.set("AXSelectedText", &CFString::new(text).as_CFType())
    }

    fn picture(&mut self, app: &App, window: u32) -> Result<String, String> {
        // The number comes from the list of this app's windows; it can be another's by now.
        if !windows_of(app.pid, true).iter().any(|(id, _)| *id == window) {
            return Err("the window is gone; list them with `cozzle computer windows`".into());
        }
        self.pictures += 1;
        let path = self.folder.join(format!("window-{}.png", self.pictures));
        super::mac_picture::save(app.pid, window, &path)?;
        Ok(path.display().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_say_what_they_are_and_a_password_field_wins() {
        assert_eq!(role_of("AXTextField", "AXSecureTextField"), ("password field", true));
        assert_eq!(role_of("AXButton", ""), ("button", true));
        assert_eq!(role_of("AXCheckBox", "AXSwitch"), ("switch", true));
        assert_eq!(role_of("AXSomething", "AXNew"), ("group", false));
    }

    #[test]
    fn a_process_is_told_by_its_start() {
        let me = i32::try_from(std::process::id()).unwrap();
        assert!(started(me).is_some_and(|at| at > 0) && started(me) == started(me));
        assert_eq!(started(-1), None);
    }

    /// The test as the app: it starts a shell, which waits for input that never comes.
    #[test]
    fn a_shell_that_opens_later_is_seen() {
        use super::super::rules::runs_terminal;
        let me = i32::try_from(std::process::id()).unwrap();
        assert!(processes().iter().any(|p| p.pid == me) && !runs_terminal(me, &processes()));
        let mut shell = std::process::Command::new("/bin/sh").stdin(std::process::Stdio::piped()).spawn().unwrap();
        let until = Instant::now() + Duration::from_secs(60);
        while !runs_terminal(me, &processes()) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let has_shell = runs_terminal(me, &processes());
        shell.kill().unwrap();
        shell.wait().unwrap();
        assert!(has_shell && !runs_terminal(me, &processes()));
        // The first process belongs to another user and still tells its name.
        let first = processes().into_iter().find(|p| p.pid == 1).expect("runs");
        assert_eq!((first.name.as_deref(), first.parent), (Some("launchd"), 0));
        assert!(runs_terminal(-1, &processes()), "an app that is not there");
    }

    /// Reads only the windows of the test itself, which has none.
    #[test]
    fn a_process_without_windows_has_none() {
        assert!(windows_of(i32::try_from(std::process::id()).unwrap(), false).is_empty());
    }

    #[test]
    fn only_the_systems_own_program_draws_the_pointer() {
        assert!(!is_window_server(i32::try_from(std::process::id()).unwrap()) && !is_window_server(-1));
        assert!(is_covered(u32::MAX), "a window that is not there");
        assert_eq!(covering_name(u32::MAX, true).as_deref(), Some("macOS"));
    }

    #[test]
    fn the_clock_goes_on() {
        let desktop = MacDesktop::new(PathBuf::new(), None);
        let first = desktop.now();
        assert!(desktop.now() >= first && first >= desktop.start.0);
    }

    /// A system flag this wrong could never stop: without the key the person counts as away.
    #[test]
    fn an_unknown_session_flag_is_not_true() {
        assert_eq!(session_flag("cozzle has no such flag"), None);
    }
}
