//! Finds letters that the input method took and the terminal never got.
//!
//! Korean typed into a terminal sometimes vanishes while Latin letters still arrive, and nothing tells why. When
//! letters are lost, or a page had the keyboard, this writes that and the state, never the key or any text, to `input-method.txt` in the
//! log folder. `cozzle tab status` answers with the same state. macOS only.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

use gpui_kit::{App, EntityId, Window};
use serde_json::{Value, json};

const FILE: &str = "input-method.txt";
/// The file starts over at this size.
const MAX_BYTES: u64 = 64 * 1024;
const WRITE_EVERY: Duration = Duration::from_secs(60);
/// The input method can answer after the key is handled, so letters count as lost only when this many brought
/// nothing for this long.
const LOST_LETTERS: u32 = 3;
const LOST_AFTER: Duration = Duration::from_secs(1);

thread_local! {
    /// When each kind of line was last written. One kind must not keep another out.
    static WRITTEN: RefCell<HashMap<&'static str, Instant>> = RefCell::default();
    /// The input source before the next change.
    static SOURCE: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The terminal with the app's focus.
    static TERMINAL: Cell<Option<EntityId>> = const { Cell::new(None) };
    static UNANSWERED: Cell<Option<Unanswered>> = const { Cell::new(None) };
    static ARRIVALS: Cell<Arrivals> = const { Cell::new(Arrivals { at_view: 0, at_terminal: 0 }) };
}

/// Counts what came of the keys.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Arrivals {
    /// Calls of the input method to the app's view.
    at_view: u64,
    /// Text, marks and keys that got to a terminal.
    at_terminal: u64,
}

/// Letters typed one after another since something last got to a terminal.
#[derive(Clone, Copy)]
struct Unanswered {
    letters: u32,
    first: Instant,
    before: Arrivals,
}

/// The letters without an answer, counting one typed now.
fn count_letter(earlier: Option<Unanswered>, now: Instant, arrivals: Arrivals) -> Unanswered {
    match earlier {
        Some(run) if run.before.at_terminal == arrivals.at_terminal => Unanswered { letters: run.letters + 1, ..run },
        _ => Unanswered { letters: 1, first: now, before: arrivals },
    }
}

/// Why the letters did not get to the terminal. None while an answer may still come.
fn loss(run: &Unanswered, now: Instant, arrivals: Arrivals, page_has_keyboard: bool) -> Option<&'static str> {
    if run.letters <= LOST_LETTERS || now.duration_since(run.first) < LOST_AFTER {
        None
    } else if page_has_keyboard {
        Some("letters lost: a page has the keyboard")
    } else if arrivals.at_view == run.before.at_view {
        Some("letters lost: the input method sent nothing")
    } else {
        Some("letters lost: what the input method sent was dropped")
    }
}

/// Whether the user's own key can be behind a change of the input source: the key that switches it is a
/// modifier, or is pressed with one.
fn change_cause(since_modifier: Duration) -> &'static str {
    const BY_KEY: Duration = Duration::from_millis(100);
    if since_modifier <= BY_KEY {
        "input source changed right after a modifier key"
    } else {
        "input source changed without a modifier key"
    }
}

/// What gets the keys of a window.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Holder {
    AppView,
    /// The window itself, nothing, or a view that is in no window any more.
    Nobody,
    Other,
}

/// Whether the app's view has to get the keyboard. AppKit hands it to the window when the view that had it, such
/// as a page, is hidden or removed. Latin keys still get to the app then, but its input session is off, so what
/// the input method composes goes nowhere. A page that the user types in keeps it: no terminal has the focus.
fn must_take_keyboard(holder: Holder, has_focused_terminal: bool) -> bool {
    match holder {
        Holder::AppView => false,
        Holder::Nobody => true,
        Holder::Other => has_focused_terminal,
    }
}

/// Call when a terminal gets text, a mark or a key.
pub fn note_arrival() {
    ARRIVALS.set(Arrivals { at_terminal: ARRIVALS.get().at_terminal + 1, ..ARRIVALS.get() });
}

#[derive(Debug, Default)]
struct State {
    /// Class name of the view that gets the keys.
    first_responder: Option<String>,
    is_view_context_current: bool,
    is_window_key: bool,
    source: Option<String>,
    is_source_ascii_capable: bool,
    is_secure_input_on: bool,
    /// The app is limited to some input sources, as a web engine does for a password field.
    is_limited_to_sources: bool,
}

impl State {
    /// Whether a letter has to go through the input method.
    fn expects_input_method(&self) -> bool {
        self.source.is_some() && !self.is_source_ascii_capable
    }

    fn to_json(&self, is_composing: bool) -> Value {
        json!({
            "first_responder": self.first_responder,
            "context_current": self.is_view_context_current,
            "window_key": self.is_window_key,
            "source": self.source,
            "source_ascii": self.is_source_ascii_capable,
            "secure_input": self.is_secure_input_on,
            "sources_limited": self.is_limited_to_sources,
            "composing": is_composing,
        })
    }
}

/// The state now. None outside macOS.
pub fn state(window: &Window, is_composing: bool) -> Option<Value> {
    read(window).map(|state| state.to_json(is_composing))
}

/// Call on every paint of a terminal: whether it has the app's focus.
pub fn terminal_painted(id: EntityId, is_focused: bool, window: &Window, cx: &mut App) {
    if !is_focused {
        return terminal_gone(id);
    }
    TERMINAL.set(Some(id));
    #[cfg(target_os = "macos")]
    watch::keep_view(window, cx);
    #[cfg(not(target_os = "macos"))]
    let _ = (window, cx);
}

/// Another terminal may have the focus by now; it stays.
pub fn terminal_gone(id: EntityId) {
    if TERMINAL.get() == Some(id) {
        forget_terminal();
    }
}

pub fn forget_terminal() {
    TERMINAL.set(None);
    UNANSWERED.set(None);
}

#[cfg(target_os = "macos")]
pub use watch::{install, source_changed, take_keyboard_for_terminal, watch_key};

#[cfg(target_os = "macos")]
mod watch {
    use std::ffi::c_void;

    use objc2::rc::{Retained, Weak};
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::{class, msg_send, sel};
    use objc2_app_kit::{NSView, NSWindow};
    use objc2_foundation::NSRange;

    use super::*;

    const KEY_DOWN: usize = 10;

    thread_local! {
        /// The view the keys of the focused terminal come through.
        static VIEW: RefCell<Weak<NSView>> = RefCell::default();
        /// The view `terminal_context` was last asked for, and its answer.
        static CONTEXT: RefCell<(Weak<NSView>, Option<Retained<AnyObject>>)> = RefCell::default();
        /// Whether a terminal had the focus at the last event.
        static WAS_IN_TERMINAL: Cell<bool> = const { Cell::new(false) };
    }

    /// A text input context for the terminals in `view`. AppKit tells input methods that the text of every view can
    /// be replaced later, but what a terminal has sent is gone. The Korean input method believes it: it inserts the
    /// first letter as it is, to replace it when the syllable grows, and composes in marked text only after it saw
    /// that fail. So the first syllable came apart. Without the claim it uses marked text from the first letter.
    fn terminal_context(view: &NSView) -> Option<Retained<AnyObject>> {
        // SAFETY: gpui's view implements NSTextInputClient, and the context does not keep it alive.
        let context: Retained<AnyObject> = unsafe {
            let new: *mut AnyObject = msg_send![class!(NSTextInputContext), alloc];
            Retained::from_raw(msg_send![new, initWithClient: view])?
        };
        // The claim must be gone before the context is first active, which is when an input method asks for it. The
        // system tells the document only of an active one.
        let document = context.class().instance_variable(c"_documentID").filter(|v| v.type_encoding() == c"^v")?;
        // SAFETY: the field is a plain pointer, as just checked.
        let document: *mut c_void = unsafe { *document.load_ptr(&context) };
        system::disclaim_replaceable_text(document).then_some(context)
    }

    /// `-[GPUIView inputContext]`: a terminal has a context of its own, everything else in the window shares AppKit's.
    unsafe extern "C-unwind" fn input_context(this: &NSView, _: Sel) -> *mut AnyObject {
        let is_this = |view: &Weak<NSView>| view.load().is_some_and(|view| std::ptr::eq(&*view, this));
        if TERMINAL.get().is_some() && VIEW.with_borrow(is_this) {
            if !CONTEXT.with_borrow(|(view, _)| is_this(view)) {
                let context = terminal_context(this);
                CONTEXT.set((VIEW.with_borrow(Weak::clone), context));
            }
            if let Some(context) = CONTEXT.with_borrow(|(_, context)| context.clone()) {
                return Retained::autorelease_return(context);
            }
        }
        // SAFETY: NSView's own getter.
        unsafe { msg_send![super(this, class!(NSView)), inputContext] }
    }

    /// AppKit changes the active context when it is asked for it, and gpui never asks.
    fn follow_focus() {
        let is_in_terminal = TERMINAL.get().is_some();
        if WAS_IN_TERMINAL.replace(is_in_terminal) != is_in_terminal {
            // SAFETY: a getter, on the main thread.
            let _: *mut AnyObject = unsafe { msg_send![class!(NSTextInputContext), currentInputContext] };
        }
    }

    pub fn keep_view(window: &Window, cx: &mut App) {
        let Some(view) = crate::browser::app_view(window) else {
            return;
        };
        if view.window().is_some_and(|window| must_take_keyboard(holder(&window, &view), true)) {
            // In a task of its own, while nothing borrows the app: AppKit asks the view about its text at once, and
            // may tell gpui of a changed input source, which borrows it.
            let view = Weak::from_retained(&view);
            cx.spawn(async move |_| {
                if let Some(view) = view.load().filter(|_| TERMINAL.get().is_some()) {
                    take_keyboard(&view, true);
                }
            })
            .detach();
        }
        VIEW.set(Weak::from_retained(&view));
    }

    fn holder(window: &NSWindow, view: &NSView) -> Holder {
        let Some(responder) = window.firstResponder() else {
            return Holder::Nobody;
        };
        match responder.downcast_ref::<NSView>() {
            Some(held) if std::ptr::eq(held, view) => Holder::AppView,
            Some(held) if held.window().is_some() => Holder::Other,
            Some(_) => Holder::Nobody,
            None if responder.downcast_ref::<NSWindow>().is_some() => Holder::Nobody,
            None => Holder::Other,
        }
    }

    fn take_keyboard(view: &NSView, has_focused_terminal: bool) {
        let Some(window) = view.window() else {
            return;
        };
        let holder = holder(&window, view);
        if must_take_keyboard(holder, has_focused_terminal) {
            let what = if holder == Holder::Nobody {
                "took a keyboard that nobody had"
            } else {
                "took the keyboard back from a page"
            };
            write(view, what);
            window.makeFirstResponder(Some(view));
        }
    }

    /// gpui's view in the window of `event`: a view in the content view.
    fn event_view(event: &AnyObject) -> Option<Retained<NSView>> {
        let class = AnyClass::get(c"GPUIView")?;
        // SAFETY: AppKit's own event; its window can be nil.
        let window: Option<Retained<NSWindow>> = unsafe { msg_send![event, window] };
        let content = window?.contentView()?;
        content.subviews().iter().find(|view| view.class() == class)
    }

    fn terminal_view() -> Option<Retained<NSView>> {
        TERMINAL.get()?;
        VIEW.with_borrow(Weak::load)
    }

    /// Call before the window handles `event`, so that the first key already goes the right way.
    pub fn take_keyboard_for_terminal(event: &AnyObject) {
        // SAFETY: AppKit's own event.
        let kind: usize = unsafe { msg_send![event, type] };
        if kind == KEY_DOWN
            && let Some(view) = event_view(event)
        {
            take_keyboard(&view, TERMINAL.get().is_some());
        }
        follow_focus();
    }

    /// Call before the window handles `event`: notes when the letters before it were lost.
    pub fn watch_key(event: &AnyObject) {
        // SAFETY: AppKit's own event; the key code is read only for a key event.
        let is_letter = unsafe {
            let kind: usize = msg_send![event, type];
            kind == KEY_DOWN && is_plain_letter(msg_send![event, modifierFlags], msg_send![event, keyCode])
        };
        let Some(view) = terminal_view().filter(|_| is_letter) else {
            return;
        };
        let (now, arrivals) = (Instant::now(), ARRIVALS.get());
        let run = count_letter(UNANSWERED.get(), now, arrivals);
        UNANSWERED.set(Some(run));
        if let Some(reason) = loss(&run, now, arrivals, crate::browser::page_has_keyboard(&view)) {
            write(&view, reason);
        }
    }

    /// Call when the selected input source changed. Notes it while the user is in a terminal.
    pub fn source_changed() {
        let now = system::source().0;
        let before = SOURCE.replace(now.clone());
        let Some(view) = terminal_view().filter(|_| before != now) else {
            return;
        };
        // Changed in another app.
        if !view.window().is_some_and(|window| window.isKeyWindow()) {
            return;
        }
        let cause = change_cause(system::since_modifier());
        if let Some(state) = read_view(&view) {
            let mut state = state.to_json(false);
            state["source_before"] = json!(before);
            write_line(cause, &state);
        }
    }

    /// Writes `what` and the state when a composing input source is selected.
    fn write(view: &NSView, what: &'static str) {
        let Some(state) = read_view(view).filter(State::expects_input_method) else {
            return;
        };
        // SAFETY: gpui's view implements NSTextInputClient.
        let is_composing: bool = unsafe { msg_send![view, hasMarkedText] };
        write_line(what, &state.to_json(is_composing));
    }

    type Insert = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, NSRange);
    type Mark = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, NSRange, NSRange);
    type Command = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, Sel);

    static INSERT: std::sync::OnceLock<Insert> = std::sync::OnceLock::new();
    static MARK: std::sync::OnceLock<Mark> = std::sync::OnceLock::new();
    static COMMAND: std::sync::OnceLock<Command> = std::sync::OnceLock::new();

    fn note_call() {
        ARRIVALS.set(Arrivals { at_view: ARRIVALS.get().at_view + 1, ..ARRIVALS.get() });
    }

    // SAFETY of the three: AppKit's own arguments go on to the method that was there before.
    unsafe extern "C-unwind" fn insert(this: *mut AnyObject, cmd: Sel, text: *mut AnyObject, range: NSRange) {
        note_call();
        if let Some(original) = INSERT.get() {
            unsafe { original(this, cmd, text, range) }
        }
    }

    unsafe extern "C-unwind" fn mark(
        this: *mut AnyObject,
        cmd: Sel,
        text: *mut AnyObject,
        selected: NSRange,
        range: NSRange,
    ) {
        note_call();
        if let Some(original) = MARK.get() {
            unsafe { original(this, cmd, text, selected, range) }
        }
    }

    unsafe extern "C-unwind" fn command(this: *mut AnyObject, cmd: Sel, selector: Sel) {
        note_call();
        if let Some(original) = COMMAND.get() {
            unsafe { original(this, cmd, selector) }
        }
    }

    /// Counts the calls of the input method to gpui's view, and gives terminals their own context. Call once at
    /// startup.
    pub fn install() {
        let Some(view) = AnyClass::get(c"GPUIView") else {
            return;
        };
        // SAFETY: each replacement has the shape of the NSTextInputClient method it stands in for, and the
        // method before it is kept first.
        unsafe {
            if let Some(method) = view.instance_method(sel!(insertText:replacementRange:)) {
                INSERT.get_or_init(|| std::mem::transmute::<Imp, Insert>(method.implementation()));
                method.set_implementation(std::mem::transmute::<Insert, Imp>(insert));
            }
            if let Some(method) = view.instance_method(sel!(setMarkedText:selectedRange:replacementRange:)) {
                MARK.get_or_init(|| std::mem::transmute::<Imp, Mark>(method.implementation()));
                method.set_implementation(std::mem::transmute::<Mark, Imp>(mark));
            }
            if let Some(method) = view.instance_method(sel!(doCommandBySelector:)) {
                COMMAND.get_or_init(|| std::mem::transmute::<Imp, Command>(method.implementation()));
                method.set_implementation(std::mem::transmute::<Command, Imp>(command));
            }
            type Context = unsafe extern "C-unwind" fn(&NSView, Sel) -> *mut AnyObject;
            let ours = std::mem::transmute::<Context, Imp>(input_context);
            let view = std::ptr::from_ref(view).cast_mut();
            objc2::ffi::class_addMethod(view, sel!(inputContext), ours, c"@@:".as_ptr());
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn context_of(view: &NSView) -> Retained<AnyObject> {
            // SAFETY: NSView's getter, which `install` replaced for gpui's view.
            unsafe { msg_send![view, inputContext] }
        }

        /// What an input method is told before it composes.
        fn claims_replaceable_text(context: &AnyObject) -> bool {
            let document = context.class().instance_variable(c"_documentID").expect("AppKit's field");
            // SAFETY: as in `terminal_context`.
            system::claims_replaceable_text(unsafe { *document.load_ptr(context) })
        }

        #[test]
        fn only_a_terminal_says_that_its_text_cannot_be_replaced() {
            install();
            let class = AnyClass::get(c"GPUIView").expect("gpui registers it at launch");
            // SAFETY: a view in no window. Never freed: gpui would free a window that is not there.
            let view: std::mem::ManuallyDrop<Retained<NSView>> =
                std::mem::ManuallyDrop::new(unsafe { msg_send![class, new] });
            VIEW.set(Weak::from_retained(&view));
            let others = context_of(&view);
            assert!(claims_replaceable_text(&others), "an editor in the same view stays a full document");

            TERMINAL.set(Some(EntityId::from(1)));
            let terminals = context_of(&view);
            assert!(!std::ptr::eq(&*terminals, &*others) && !claims_replaceable_text(&terminals));
            assert!(std::ptr::eq(&*context_of(&view), &*terminals), "one for all terminals in the view");

            forget_terminal();
            assert!(std::ptr::eq(&*context_of(&view), &*others) && claims_replaceable_text(&others));
        }
    }
}

/// Whether the key types a letter: its place on the keyboard, because its text depends on the input source.
fn is_plain_letter(flags: usize, key_code: u16) -> bool {
    const CONTROL_OPTION_COMMAND: usize = 0b111 << 18;
    const LETTERS: [u16; 26] =
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 14, 15, 16, 17, 31, 32, 34, 35, 37, 38, 40, 45, 46];
    flags & CONTROL_OPTION_COMMAND == 0 && LETTERS.contains(&key_code)
}

/// At most one line of a kind in `WRITE_EVERY`.
fn write_line(what: &'static str, state: &Value) {
    if !is_due(what, Instant::now()) {
        return;
    }
    if let Some(dir) = crate::crash::dir() {
        // Nothing to tell the user when the log folder cannot be written.
        let _ = append(&dir.join(FILE), what, state);
    }
}

fn is_due(what: &'static str, now: Instant) -> bool {
    WRITTEN.with_borrow_mut(|written| {
        let is_due = written.get(what).is_none_or(|at| now.saturating_duration_since(*at) >= WRITE_EVERY);
        if is_due {
            written.insert(what, now);
        }
        is_due
    })
}

fn append(path: &Path, what: &str, state: &Value) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let is_full = std::fs::metadata(path).is_ok_and(|m| m.len() >= MAX_BYTES);
    if is_full {
        std::fs::remove_file(path)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    writeln!(options.open(path)?, "{secs} {what} {state}")
}

#[cfg(not(target_os = "macos"))]
fn read(_: &Window) -> Option<State> {
    None
}

#[cfg(target_os = "macos")]
fn read(window: &Window) -> Option<State> {
    read_view(&*crate::browser::app_view(window)?)
}

#[cfg(target_os = "macos")]
fn read_view(view: &objc2_app_kit::NSView) -> Option<State> {
    use objc2::runtime::AnyObject;
    // The calls below are for the main thread only.
    objc2::MainThreadMarker::new()?;
    let ns_window = view.window()?;
    // SAFETY: main thread; the view and the class answer these, and the results are only compared.
    let (context, current): (*mut AnyObject, *mut AnyObject) = unsafe {
        (
            objc2::msg_send![view, inputContext],
            objc2::msg_send![objc2::class!(NSTextInputContext), currentInputContext],
        )
    };
    let (source, is_source_ascii_capable) = system::source();
    Some(State {
        first_responder: ns_window.firstResponder().map(|r| r.class().name().to_string_lossy().into_owned()),
        is_view_context_current: !context.is_null() && context == current,
        is_window_key: ns_window.isKeyWindow(),
        source,
        is_source_ascii_capable,
        is_secure_input_on: system::is_secure_input_on(),
        is_limited_to_sources: system::is_limited_to_sources(),
    })
}

/// Text input calls of the system. Main thread only.
#[cfg(target_os = "macos")]
pub(crate) mod system {
    use std::ffi::c_void;

    /// kTSMDocumentEnabledInputSourcesPropertyTag
    const ENABLED_SOURCES: u32 = u32::from_be_bytes(*b"enis");
    /// kTSMDocumentSupportDocumentAccessPropertyTag. There or not, whatever its value.
    const REPLACEABLE_TEXT: u32 = u32::from_be_bytes(*b"dapy");
    /// The limit for the whole app, kept apart from that of each document.
    const WHOLE_APP: *mut c_void = std::ptr::null_mut();

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        static kTISPropertyInputSourceID: *const c_void;
        static kTISPropertyInputSourceIsASCIICapable: *const c_void;
        fn TISCopyCurrentKeyboardInputSource() -> *const c_void;
        fn TISGetInputSourceProperty(source: *const c_void, key: *const c_void) -> *const c_void;
        fn IsSecureEventInputEnabled() -> u8;
        fn TSMGetDocumentProperty(doc: *mut c_void, tag: u32, size: u32, actual: *mut u32, buffer: *mut c_void) -> i32;
        fn TSMRemoveDocumentProperty(doc: *mut c_void, tag: u32) -> i32;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(object: *const c_void);
        fn CFBooleanGetValue(value: *const c_void) -> u8;
    }

    /// The id of the selected input source, and whether it types ASCII.
    pub fn source() -> (Option<String>, bool) {
        // SAFETY: both properties have the documented types (CFString, which is an NSString, and CFBoolean),
        // belong to the source and are read before it is released.
        unsafe {
            let source = TISCopyCurrentKeyboardInputSource();
            if source.is_null() {
                return (None, false);
            }
            let id = TISGetInputSourceProperty(source, kTISPropertyInputSourceID);
            let id = id.cast::<objc2_foundation::NSString>().as_ref().map(ToString::to_string);
            let ascii = TISGetInputSourceProperty(source, kTISPropertyInputSourceIsASCIICapable);
            let is_ascii_capable = !ascii.is_null() && CFBooleanGetValue(ascii) != 0;
            CFRelease(source);
            (id, is_ascii_capable)
        }
    }

    /// How long ago a modifier key last went down or up, in any app. Asked of the system, because the change of
    /// the source can be told before the key event gets to the window.
    pub fn since_modifier() -> std::time::Duration {
        const HID_STATE: i32 = 1;
        const FLAGS_CHANGED: u32 = 12;
        // SAFETY: takes two plain numbers and only reads a clock.
        let seconds = unsafe { CGEventSourceSecondsSinceLastEventType(HID_STATE, FLAGS_CHANGED) };
        std::time::Duration::try_from_secs_f64(seconds).unwrap_or(std::time::Duration::MAX)
    }

    pub fn is_secure_input_on() -> bool {
        // SAFETY: takes nothing and only reads a flag.
        unsafe { IsSecureEventInputEnabled() != 0 }
    }

    pub fn is_limited_to_sources() -> bool {
        let mut sources: *const c_void = std::ptr::null();
        let mut size = 0;
        // SAFETY: the value is one CFArray pointer. The buffer must be there although only the result counts:
        // with a null one the call crashes when a limit is set.
        let result = unsafe {
            let buffer = (&raw mut sources).cast();
            TSMGetDocumentProperty(WHOLE_APP, ENABLED_SOURCES, size_of::<*const c_void>() as u32, &mut size, buffer)
        };
        result == 0
    }

    /// Takes back that the text of `document` can be read and replaced. False when that failed.
    pub fn disclaim_replaceable_text(document: *mut c_void) -> bool {
        // SAFETY: a document of this process. Null would mean the whole app.
        document != WHOLE_APP && unsafe { TSMRemoveDocumentProperty(document, REPLACEABLE_TEXT) } == 0
    }

    #[cfg(test)]
    pub fn claims_replaceable_text(document: *mut c_void) -> bool {
        let (mut value, mut size) = (0u32, 0);
        // SAFETY: a document of this process, and a buffer of the size given.
        unsafe { TSMGetDocumentProperty(document, REPLACEABLE_TEXT, 4, &mut size, (&raw mut value).cast()) == 0 }
    }

    /// For `COZZLE_TEST_INPUT`: sets the limit as a web engine does for a password field, or lifts it.
    #[cfg(debug_assertions)]
    pub fn limit_to_ascii(is_on: bool) {
        #[link(name = "Carbon", kind = "framework")]
        unsafe extern "C" {
            fn TISCreateASCIICapableInputSourceList() -> *const c_void;
            fn TSMSetDocumentProperty(doc: *mut c_void, tag: u32, size: u32, value: *const c_void) -> i32;
        }
        // SAFETY: the value is one CFArray pointer. The list is not released: a test app sets it once or twice.
        unsafe {
            if is_on {
                let sources = TISCreateASCIICapableInputSourceList();
                let size = size_of::<*const c_void>() as u32;
                TSMSetDocumentProperty(WHOLE_APP, ENABLED_SOURCES, size, (&raw const sources).cast());
            } else {
                TSMRemoveDocumentProperty(WHOLE_APP, ENABLED_SOURCES);
            }
        }
    }
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn focused_terminal() -> Option<EntityId> {
    TERMINAL.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_that_bring_nothing_are_lost_and_the_reason_says_where() {
        let start = Instant::now();
        let none = Arrivals::default();
        let after = |letters: u32, arrivals| {
            (0..letters).fold(None, |run, _| Some(count_letter(run, start, arrivals))).expect("a letter")
        };
        let late = start + LOST_AFTER;
        let run = after(LOST_LETTERS + 1, none);
        assert_eq!(loss(&run, late, none, false), Some("letters lost: the input method sent nothing"));
        assert_eq!(loss(&run, late, none, true), Some("letters lost: a page has the keyboard"));
        let at_view = Arrivals { at_view: 1, ..none };
        assert_eq!(loss(&run, late, at_view, false), Some("letters lost: what the input method sent was dropped"));
        // The answer to the last letters may still come.
        assert_eq!(loss(&run, start, none, false), None);
        assert_eq!(loss(&after(LOST_LETTERS, none), late, none, false), None);
        // One answer starts the count again.
        let answered = count_letter(Some(run), late, Arrivals { at_view: 1, at_terminal: 1 });
        assert_eq!(answered.letters, 1);
    }

    #[test]
    fn the_app_takes_a_keyboard_that_nobody_has() {
        // A page was hidden or closed while it had the keyboard.
        assert!(must_take_keyboard(Holder::Nobody, true) && must_take_keyboard(Holder::Nobody, false));
        assert!(must_take_keyboard(Holder::Other, true), "a page behind the focused terminal");
        assert!(!must_take_keyboard(Holder::Other, false), "the user types in the page");
        assert!(!must_take_keyboard(Holder::AppView, true));
    }

    #[test]
    fn a_change_of_the_source_tells_whether_a_key_came_before_it() {
        assert!(change_cause(Duration::from_millis(6)).contains("right after"));
        assert!(change_cause(Duration::from_millis(500)).contains("without"));
    }

    #[test]
    fn one_kind_of_line_does_not_keep_another_out() {
        let start = Instant::now();
        assert!(is_due("a", start) && is_due("b", start));
        assert!(!is_due("a", start) && is_due("a", start + WRITE_EVERY));
    }

    #[test]
    fn only_letters_are_watched() {
        let (shift, command, g, space, one): (usize, usize, u16, u16, u16) = (1 << 17, 1 << 20, 5, 49, 18);
        assert!(is_plain_letter(0, g) && is_plain_letter(shift, g));
        assert!(!is_plain_letter(command, g) && !is_plain_letter(0, space) && !is_plain_letter(0, one));
    }

    #[test]
    fn the_file_grows_by_a_line_and_starts_over_when_full() {
        let dir = std::env::temp_dir().join(format!("cozzle-input-method-{}", std::process::id()));
        let path = dir.join(FILE);
        let state = State::default().to_json(false);
        append(&path, "why", &state).expect("written");
        append(&path, "why", &state).expect("written");
        let lines = || std::fs::read_to_string(&path).expect("the file").lines().count();
        assert_eq!(lines(), 2);
        std::fs::write(&path, vec![b'x'; MAX_BYTES as usize]).expect("filled");
        append(&path, "why", &state).expect("written");
        assert_eq!(lines(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
