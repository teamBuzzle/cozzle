//! Finds a window that does not answer while the UI thread runs, which the hang watchdog (`crash`) cannot see.
//!
//! A web page gets its clicks from AppKit itself, so it goes on working when nothing else in the window does. Each
//! way to get there leaves a hang report with what is known about the window, never a place or a text:
//! - gpui still counts a mouse button as pressed on a page and gives that page every click. The window lets go of the
//!   button and handles the click after all (`browser::send_event`).
//! - gpui does not see the clicks of the window at all.
//! - A click is handled, and the window is not drawn after it.
//!
//! macOS only: elsewhere no system events come through cozzle.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::time::Instant;

use gpui_kit::{DispatchPhase, IntoElement, MouseDownEvent, Styled as _, canvas, deferred};

/// Presses in a row that gpui may miss. One can go to the edge of the window, which AppKit handles itself.
const MISSED_PRESSES: u32 = 3;
/// Calls of `tick` after a press until the window is asked to draw. It need not draw after every press.
const REDRAW_AFTER: u32 = 4;
/// Calls of `tick` after a press until the window counts as not drawn. Ticks, not time: after the UI thread was busy,
/// the first tick can come before the first frame.
const NOT_DRAWN_AFTER: u32 = REDRAW_AFTER + 20;
/// Mouse button events kept for a report.
const EVENTS: usize = 16;

thread_local! {
    static SEEN: Cell<Seen> = const { Cell::new(Seen { first: false, last: false, bubbled: false }) };
    static WATCH: RefCell<Watch> = RefCell::default();
}

/// How far a press got through the window's listeners. They run from the first one painted to the last, and then back
/// unless the press belongs to a page.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Seen {
    first: bool,
    last: bool,
    bubbled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fate {
    /// Also when a listener on the way took it.
    Answered,
    /// gpui gave it to a page, although the page was not under the pointer.
    KeptByPage,
    Missed,
}

impl Seen {
    fn fate(self) -> Fate {
        match self {
            Self { first: false, .. } => Fate::Missed,
            Self { last: true, bubbled: false, .. } => Fate::KeptByPage,
            _ => Fate::Answered,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Trouble {
    LetGo,
    NoAnswer,
    NotDrawn,
}

impl Trouble {
    fn text(self) -> &'static str {
        match self {
            Self::LetGo => {
                "A click did nothing at first: a mouse button still counted as pressed on a web page. The window let go of it."
            }
            Self::NoAnswer => "The window did not answer several clicks in a row, while the UI thread ran.",
            Self::NotDrawn => "The window was not drawn after a click, while the UI thread ran.",
        }
    }
}

#[derive(Debug, PartialEq)]
enum Tick {
    Idle,
    Redraw,
    NotDrawn,
}

struct ButtonEvent {
    at: Instant,
    what: &'static str,
    /// AppKit's number: 0 left, 1 right, 2 middle.
    button: u32,
}

#[derive(Default)]
struct Watch {
    missed: u32,
    /// Ticks since a press was answered and nothing was drawn.
    undrawn: Option<u32>,
    last_drawn: Option<Instant>,
    /// Each kind is reported once a run, so that one fault does not push older reports out.
    reported: Vec<Trouble>,
    events: VecDeque<ButtonEvent>,
}

impl Watch {
    fn note(&mut self, event: ButtonEvent) {
        self.events.truncate(EVENTS - 1);
        self.events.push_front(event);
    }

    /// `let_go` when the press was answered only after a button was let go.
    fn pressed(&mut self, fate: Fate, let_go: bool) -> Option<Trouble> {
        if fate == Fate::Answered {
            self.missed = 0;
            self.undrawn = Some(0);
            return let_go.then_some(Trouble::LetGo);
        }
        self.missed += 1;
        (self.missed == MISSED_PRESSES).then_some(Trouble::NoAnswer)
    }

    fn drawn(&mut self, now: Instant) {
        self.undrawn = None;
        self.last_drawn = Some(now);
    }

    fn tick(&mut self, is_visible: impl FnOnce() -> bool) -> Tick {
        let Some(ticks) = self.undrawn else { return Tick::Idle };
        // Nothing draws a covered window.
        if !is_visible() {
            self.undrawn = None;
            return Tick::Idle;
        }
        self.undrawn = Some(ticks + 1);
        match ticks + 1 {
            REDRAW_AFTER => Tick::Redraw,
            NOT_DRAWN_AFTER => {
                self.undrawn = None;
                Tick::NotDrawn
            }
            _ => Tick::Idle,
        }
    }

    fn is_new(&mut self, trouble: Trouble) -> bool {
        let is_new = !self.reported.contains(&trouble);
        if is_new {
            self.reported.push(trouble);
        }
        is_new
    }

    /// The button events, newest first.
    fn events_text(&self, now: Instant) -> String {
        let line = |event: &ButtonEvent| {
            let ago = now.saturating_duration_since(event.at).as_secs_f32();
            format!("  button {} {}, {ago:.1} s ago\n", event.button, event.what)
        };
        self.events.iter().map(line).collect()
    }
}

fn note(change: impl FnOnce(&mut Seen)) {
    let mut seen = SEEN.get();
    change(&mut seen);
    SEEN.set(seen);
}

/// The first child of the window's root.
pub fn first_listener() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |_, _, window, _| {
            window.on_mouse_event(|_: &MouseDownEvent, phase, _, _| {
                if phase == DispatchPhase::Capture {
                    note(|seen| seen.first = true);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// A child of the window's root. Painted after everything else, so nothing can stop a press between its two calls.
pub fn last_listener() -> impl IntoElement {
    let listener = canvas(
        |_, _, _| {},
        |_, _, window, _| {
            window.on_mouse_event(|_: &MouseDownEvent, phase, _, _| {
                note(|seen| match phase {
                    DispatchPhase::Capture => seen.last = true,
                    DispatchPhase::Bubble => seen.bubbled = true,
                });
            });
        },
    );
    deferred(listener.absolute().size_0()).with_priority(usize::MAX)
}

/// How far the last press got: to the first listener, to the last one, and back. Starts over.
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn take_seen() -> [bool; 3] {
    let seen = SEEN.take();
    [seen.first, seen.last, seen.bubbled]
}

/// Call when the root of the window is drawn.
pub fn drawn() {
    WATCH.with_borrow_mut(|watch| watch.drawn(Instant::now()));
}

#[cfg(target_os = "macos")]
pub use mac::{after_press, before_press, note_button, tick};

#[cfg(target_os = "macos")]
mod mac {
    use objc2::rc::{Retained, Weak};
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::{Message as _, class, msg_send};
    use objc2_app_kit::{NSView, NSWindow};
    use objc2_foundation::NSPoint;

    use super::*;

    thread_local! {
        /// The window of the last press.
        static WINDOW: RefCell<Weak<AnyObject>> = RefCell::default();
    }

    /// Call for each press and release that the window gets. `button` is AppKit's number.
    pub fn note_button(what: &'static str, button: u32) {
        WATCH.with_borrow_mut(|watch| watch.note(ButtonEvent { at: Instant::now(), what, button }));
    }

    /// Where AppKit sends a press.
    pub struct Target {
        /// gpui's own view is on top at that place of the window's content.
        is_app_view: bool,
        /// gpui has to see the press. AppKit keeps those on the window's buttons and edges, and gives none to a window
        /// below a dialog.
        must_see: bool,
    }

    /// Call before the window handles a press.
    pub fn before_press(window: &AnyObject, press: &AnyObject) -> Target {
        SEEN.set(Seen::default());
        WINDOW.set(Weak::from_retained(&window.retain()));
        let none: Option<&AnyObject> = None;
        // SAFETY: main thread; AppKit's own window and event, and only reads the view tree.
        unsafe {
            let content: Option<Retained<NSView>> = msg_send![window, contentView];
            let frame = content.as_ref().and_then(|content| content.superview());
            let (Some(content), Some(frame)) = (content, frame) else {
                return Target { is_app_view: false, must_see: false };
            };
            let at: NSPoint = msg_send![press, locationInWindow];
            let in_frame: NSPoint = msg_send![&frame, convertPoint: at, fromView: none];
            let is_app_view = is_app_view(msg_send![&content, hitTest: in_frame]);
            // The frame holds the window's buttons and edges too.
            let is_for_content = is_app_view && self::is_app_view(msg_send![&frame, hitTest: at]);
            let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
            let dialog: Option<Retained<AnyObject>> = msg_send![&app, modalWindow];
            let sheet: Option<Retained<AnyObject>> = msg_send![window, attachedSheet];
            Target { is_app_view, must_see: is_for_content && dialog.is_none() && sheet.is_none() }
        }
    }

    fn is_app_view(view: Option<Retained<AnyObject>>) -> bool {
        let classes = [c"GPUIView", c"GPUIOverlayView"].map(AnyClass::get);
        view.is_some_and(|view| {
            classes.into_iter().flatten().any(|class| {
                // SAFETY: every object answers this.
                let is: Bool = unsafe { msg_send![&view, isKindOfClass: class] };
                is.as_bool()
            })
        })
    }

    /// Call after the window handled the press of `before_press`. `again` ends every press that gpui still counts and
    /// gives it this one once more.
    pub fn after_press(target: &Target, again: impl FnOnce()) {
        // Such a place, as in the frame of a page, can belong to the page for gpui too.
        if !target.is_app_view {
            return;
        }
        let mut fate = SEEN.get().fate();
        let is_kept = fate == Fate::KeptByPage;
        if is_kept {
            SEEN.set(Seen::default());
            again();
            fate = SEEN.get().fate();
        }
        if fate == Fate::Missed && !target.must_see {
            return;
        }
        if let Some(trouble) = WATCH.with_borrow_mut(|watch| watch.pressed(fate, is_kept)) {
            report(trouble);
        }
    }

    /// Call from a frequent timer on the UI thread. True when the window has to draw once to show that it can.
    pub fn tick() -> bool {
        let is_visible = || window().is_some_and(|window| is_visible(&window));
        match WATCH.with_borrow_mut(|watch| watch.tick(is_visible)) {
            Tick::Idle => false,
            Tick::Redraw => true,
            Tick::NotDrawn => {
                report(Trouble::NotDrawn);
                false
            }
        }
    }

    fn window() -> Option<Retained<NSWindow>> {
        WINDOW.with_borrow(Weak::load)?.downcast().ok()
    }

    fn is_visible(window: &NSWindow) -> bool {
        const VISIBLE: usize = 1 << 1;
        // SAFETY: NSWindowOcclusionState is an NSUInteger.
        let state: usize = unsafe { msg_send![window, occlusionState] };
        state & VISIBLE != 0
    }

    fn report(trouble: Trouble) {
        if !WATCH.with_borrow_mut(|watch| watch.is_new(trouble)) {
            return;
        }
        let gpui = crate::app_borrow::window_error().unwrap_or_else(|| "ok".into());
        // SAFETY: takes nothing and only reads which buttons are down.
        let held: usize = unsafe { msg_send![class!(NSEvent), pressedMouseButtons] };
        let of_window = window().map_or_else(String::new, |window| {
            let keyboard = window.firstResponder().map(|r| r.class().name().to_string_lossy().into_owned());
            format!(
                "key window: {}\nvisible: {}\nkeyboard: {}\n",
                window.isKeyWindow(),
                is_visible(&window),
                keyboard.unwrap_or_default()
            )
        });
        let now = Instant::now();
        let (drawn, events) = WATCH.with_borrow(|watch| {
            let drawn = watch.last_drawn.map(|at| now.saturating_duration_since(at).as_secs_f32());
            (drawn.map_or_else(|| "never".into(), |ago| format!("{ago:.1} s ago")), watch.events_text(now))
        });
        let body = format!(
            "{}\n\ngpui: {gpui}\nlast drawn: {drawn}\nbuttons down: {held:#b}\n{of_window}mouse buttons, newest first:\n{events}",
            trouble.text()
        );
        let _ = crate::crash::write_report_in_background("hang", body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DONE: Seen = Seen { first: true, last: true, bubbled: true };

    #[test]
    fn a_press_that_stops_at_the_last_listener_was_given_to_a_page() {
        assert_eq!(DONE.fate(), Fate::Answered);
        assert_eq!(Seen { bubbled: false, ..DONE }.fate(), Fate::KeptByPage);
        // A listener on the way took it, as a terminal does with a right press.
        assert_eq!(Seen { first: true, ..Seen::default() }.fate(), Fate::Answered);
        assert_eq!(Seen::default().fate(), Fate::Missed);
    }

    #[test]
    fn only_several_missed_presses_in_a_row_are_trouble() {
        let mut watch = Watch::default();
        for _ in 1..MISSED_PRESSES {
            assert_eq!(watch.pressed(Fate::Missed, false), None);
        }
        assert_eq!(watch.pressed(Fate::Answered, false), None);
        for _ in 1..MISSED_PRESSES {
            assert_eq!(watch.pressed(Fate::Missed, false), None);
        }
        // Letting go of the button did not help either.
        assert_eq!(watch.pressed(Fate::KeptByPage, true), Some(Trouble::NoAnswer));
        assert_eq!(watch.pressed(Fate::Answered, true), Some(Trouble::LetGo));
        assert!(watch.is_new(Trouble::LetGo) && !watch.is_new(Trouble::LetGo));
    }

    #[test]
    fn a_window_that_is_not_drawn_after_a_press_is_asked_once_and_then_reported() {
        let mut watch = Watch::default();
        let ticks = |watch: &mut Watch, count: u32| (0..count).map(|_| watch.tick(|| true)).collect::<Vec<_>>();
        assert!(ticks(&mut watch, 2 * NOT_DRAWN_AFTER).iter().all(|t| *t == Tick::Idle), "nobody pressed");

        watch.pressed(Fate::Answered, false);
        let asked = ticks(&mut watch, REDRAW_AFTER);
        assert_eq!(asked.last(), Some(&Tick::Redraw));
        watch.drawn(Instant::now());
        assert!(ticks(&mut watch, 2 * NOT_DRAWN_AFTER).iter().all(|t| *t == Tick::Idle), "it was drawn");

        watch.pressed(Fate::Answered, false);
        let all = ticks(&mut watch, 2 * NOT_DRAWN_AFTER);
        let found = |what: Tick| all.iter().filter(|t| **t == what).count();
        assert_eq!((found(Tick::Redraw), found(Tick::NotDrawn)), (1, 1));

        watch.pressed(Fate::Answered, false);
        assert_eq!(watch.tick(|| false), Tick::Idle);
        assert!(ticks(&mut watch, 2 * NOT_DRAWN_AFTER).iter().all(|t| *t == Tick::Idle), "it was covered");
    }

    #[test]
    fn the_report_lists_the_last_button_events_without_their_place() {
        let mut watch = Watch::default();
        let now = Instant::now();
        for button in 0..EVENTS as u32 + 4 {
            watch.note(ButtonEvent { at: now, what: "down on a page", button });
        }
        let text = watch.events_text(now);
        assert_eq!(text.lines().count(), EVENTS);
        assert_eq!(text.lines().next(), Some("  button 19 down on a page, 0.0 s ago"));
    }
}
