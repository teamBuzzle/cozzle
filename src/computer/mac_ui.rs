//! What the person sees of the helper: the confirmation, the sign with its Stop button, and the marks with their
//! controls. All of it is cozzle's own window, titled so, and never takes the keyboard by itself.
//!
//! Saying yes needs a press on a real device (`rules::is_by_person`); saying no or stop does not. The panels of the
//! marks ignore the pointer, but for the small ones with controls, so everything else reaches the app beneath.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass as _, MainThreadMarker, MainThreadOnly, class, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSBezierPath, NSButton, NSColor, NSFont, NSPanel, NSScreen, NSTextField, NSView,
    NSWindow, NSWindowCollectionBehavior, NSWindowOrderingMode, NSWindowStyleMask,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

use super::mac_desktop::{covering_name, is_covered, is_pointer_over, own_windows};
use super::engine::{Placed, Question, Rect, Said};
use super::marks::{Anchor, End, MAX_ANSWER, Mark, Shape, place_label};
use super::rules::{InView, Level, POINTER_RESTS, Press, Settled, is_by_person};
use super::serve::Ui;
use crate::i18n::{tr, tr_args};
use crate::marks_rules::SETTLE;

/// A card that just came up takes no yes: a click meant for something else could land on it.
const SETTLES: Duration = Duration::from_millis(1000);
/// How long the confirmation waits, as the request card in cozzle does.
const ASK_FOR: Duration = Duration::from_secs(600);
/// Above every app, also in full screen.
const TOP: isize = 1000;
const NORMAL: isize = 0;
const PAD: f64 = 16.;
const GAP: f64 = 8.;
const CARD_W: f64 = 420.;
const CLOSE: f64 = 18.;

type Action = Rc<dyn Fn(bool)>;

#[derive(Default)]
struct Windows {
    target: Option<Retained<Target>>,
    /// What each button does, by its tag.
    actions: HashMap<isize, Action>,
    last_tag: isize,
    card: Option<Retained<Panel>>,
    sign: Option<Retained<Panel>>,
    sign_text: String,
    request: Option<(String, String)>,
    marks: usize,
    /// The layer over each window of the app.
    layers: HashMap<u32, Retained<Panel>>,
    /// The close control of each mark, or its question.
    controls: HashMap<u64, Control>,
}

struct Control {
    panel: Retained<Panel>,
    size: NSSize,
    /// The question has its own Cancel.
    has_question: bool,
}

thread_local! {
    static WINDOWS: RefCell<Windows> = RefCell::default();
}

/// Runs `f` on the main thread, later.
pub fn on_main(f: impl FnOnce(MainThreadMarker) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        if let Some(mtm) = MainThreadMarker::new() {
            f(mtm);
        }
    });
}

/// `NSEventTypeLeftMouseUp`
const MOUSE_UP: usize = 2;

/// Whether the control that runs now was clicked, and not pressed from the keyboard.
fn is_click(mtm: MainThreadMarker) -> bool {
    NSApplication::sharedApplication(mtm).currentEvent().is_some_and(|event| event.r#type().0 == MOUSE_UP)
}

/// What a press on a control tells about who made it.
fn press(mtm: MainThreadMarker) -> Option<Press> {
    const KEY_DOWN: usize = 10;
    let event = NSApplication::sharedApplication(mtm).currentEvent()?;
    let kind: usize = event.r#type().0;
    // SAFETY: takes nothing and returns the seconds since the start, the clock of the event.
    let now: f64 = unsafe {
        let info: Retained<AnyObject> = msg_send![class!(NSProcessInfo), processInfo];
        msg_send![&*info, systemUptime]
    };
    Some(Press {
        is_press: kind == MOUSE_UP || kind == KEY_DOWN,
        source_pid: super::mac_input::source_pid(&event),
        age: now - event.timestamp(),
    })
}

/// Whether the control that runs now was pressed on a real device. cozzle's own settings ask it too.
pub fn is_pressed_by_person() -> bool {
    MainThreadMarker::new().is_some_and(|mtm| is_by_person(press(mtm)))
}

/// Why nothing happened: the program whose window lies over this one.
pub fn covered_text(name: &str) -> String {
    tr_args("computer.card.covered", &[("app", &name)])
}

static OWN: Mutex<Option<InView>> = Mutex::new(None);

/// Looks which windows of cozzle are in plain view. Called ten times a second while its settings show computer use.
pub fn look_at_own_windows() {
    let windows = own_windows();
    OWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().look(&windows, SETTLES, Instant::now());
}

/// What was seen so far does not count any more: the settings hid the card, or show it anew.
pub fn forget_own_windows() {
    *OWN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Why the press that runs now does not count yet: the window it landed in is covered, or was a moment ago. The press can
/// have been meant for what lay over it.
pub fn why_window_is_not_ready() -> Option<String> {
    let event = MainThreadMarker::new().and_then(|mtm| NSApplication::sharedApplication(mtm).currentEvent());
    let number = event.and_then(|event| u32::try_from(event.windowNumber()).ok()).unwrap_or_default();
    let covered = covering_name(number, true).map(|name| covered_text(&name));
    // Asked in any case: a press that does not count starts the time again.
    let is_ready = OWN.lock().unwrap_or_else(|e| e.into_inner()).as_mut().is_some_and(|own| own.takes(number, Instant::now()));
    covered.or_else(|| (!is_ready).then(|| tr("computer.set.too_early").to_owned()))
}

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this one has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CozzleComputerTarget"]
    struct Target;

    impl Target {
        #[unsafe(method(pressed:))]
        fn pressed(&self, sender: &AnyObject) {
            // SAFETY: every sender is an NSControl made here, which has a tag.
            let tag: isize = unsafe { msg_send![sender, tag] };
            let action = WINDOWS.with_borrow(|w| w.actions.get(&tag).cloned());
            // Not borrowed any more: the action may change the windows.
            if let Some(action) = action {
                action(is_by_person(press(self.mtm())));
            }
        }
    }
);

define_class!(
    // SAFETY: only answers whether it can take the keyboard, and Escape.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "CozzleComputerPanel"]
    #[ivars = RefCell<Option<Action>>]
    struct Panel;

    impl Panel {
        /// Together with `becomesKeyOnlyIfNeeded`: only a click into a text field gives it the keyboard.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            false
        }

        #[unsafe(method(cancelOperation:))]
        fn cancel(&self, _: Option<&AnyObject>) {
            let action = self.ivars().borrow().clone();
            if let Some(action) = action {
                action(false);
            }
        }
    }
);

define_class!(
    // SAFETY: only counts from the top and draws.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "CozzleComputerView"]
    #[ivars = RefCell<Vec<Drawn>>]
    struct View;

    impl View {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            self.ivars().borrow().iter().for_each(paint);
        }
    }
);

/// A mark with the place of its label.
#[derive(Clone, PartialEq)]
struct Drawn {
    shape: Shape,
    place: Anchor,
    color: [u8; 3],
    label: String,
    label_at: Option<Rect>,
    /// From the box to a label that is away from it.
    leader: Option<[f64; 4]>,
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

/// A frame counted from the top left of the first screen, as AppKit counts it: from the bottom left.
fn flipped(frame: &Rect, mtm: MainThreadMarker) -> NSRect {
    let height = NSScreen::screens(mtm).firstObject().map_or(0., |s| s.frame().size.height);
    rect(frame.x, height - frame.y - frame.h, frame.w, frame.h)
}

fn new_panel(size: NSSize, level: isize, is_titled: bool, mtm: MainThreadMarker) -> (Retained<Panel>, Retained<View>) {
    let mut style = NSWindowStyleMask::NonactivatingPanel;
    if is_titled {
        style |= NSWindowStyleMask::Titled;
    }
    let empty = Panel::alloc(mtm).set_ivars(RefCell::new(None));
    let content = rect(0., 0., size.width, size.height);
    // SAFETY: the designated initializer of NSWindow, which NSPanel shares.
    let panel: Retained<Panel> = unsafe {
        msg_send![super(empty), initWithContentRect: content, styleMask: style, backing: NSBackingStoreType::Buffered, defer: true]
    };
    // SAFETY: kept in `WINDOWS`, so closing must not free it.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setTitle(&NSString::from_str("cozzle"));
    panel.setLevel(level);
    panel.setHidesOnDeactivate(false);
    panel.setBecomesKeyOnlyIfNeeded(true);
    panel.setCollectionBehavior(if level == TOP {
        NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary
    } else {
        // Stays with the app's window: its space, also a full-screen one.
        NSWindowCollectionBehavior::MoveToActiveSpace | NSWindowCollectionBehavior::FullScreenAuxiliary
    });
    let empty = View::alloc(mtm).set_ivars(RefCell::default());
    // SAFETY: the designated initializer of NSView.
    let view: Retained<View> = unsafe { msg_send![super(empty), initWithFrame: content] };
    panel.setContentView(Some(&view));
    (panel, view)
}

fn label(text: &str, size: f64, is_bold: bool, is_quiet: bool, width: f64, mtm: MainThreadMarker) -> (Retained<NSTextField>, f64) {
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
    let font = if is_bold { NSFont::boldSystemFontOfSize(size) } else { NSFont::systemFontOfSize(size) };
    label.setFont(Some(&font));
    label.setSelectable(false);
    if is_quiet {
        label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    }
    let height = label.sizeThatFits(NSSize::new(width, 10_000.)).height.ceil();
    label.setFrame(rect(0., 0., width, height));
    (label, height)
}

fn button(title: &str, action: Action, mtm: MainThreadMarker) -> Retained<NSButton> {
    let (target, tag) = WINDOWS.with_borrow_mut(|w| {
        let target = w.target.get_or_insert_with(|| {
            let empty = Target::alloc(mtm).set_ivars(());
            // SAFETY: NSObject's plain initializer.
            unsafe { msg_send![super(empty), init] }
        });
        let target = target.clone();
        w.last_tag += 1;
        w.actions.insert(w.last_tag, action);
        (target, w.last_tag)
    });
    // SAFETY: the target answers the selector and lives as long as the program.
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(&NSString::from_str(title), Some(&target), Some(sel!(pressed:)), mtm)
    };
    button.setTag(tag);
    button.sizeToFit();
    button
}

/// Forgets what the controls of a panel did and takes it off the screen.
fn close(panel: &Panel) {
    fn tags(view: &NSView, out: &mut Vec<isize>) {
        for child in view.subviews().iter() {
            out.push(child.tag());
            tags(&child, out);
        }
    }
    let mut old = Vec::new();
    if let Some(view) = panel.contentView() {
        tags(&view, &mut old);
    }
    WINDOWS.with_borrow_mut(|w| old.iter().for_each(|tag| drop(w.actions.remove(tag))));
    panel.ivars().replace(None);
    panel.orderOut(None);
}

/// Puts views under each other. Returns the height.
fn stack(view: &NSView, rows: &[(&NSView, f64)]) -> f64 {
    let mut y = PAD;
    for (row, height) in rows {
        let size = row.frame().size;
        row.setFrame(rect(PAD, y, size.width, *height));
        view.addSubview(row);
        y += height + GAP;
    }
    y - GAP + PAD
}

/// Buttons in one row at the right, the last one outermost.
fn button_row(buttons: &[Retained<NSButton>], width: f64, mtm: MainThreadMarker) -> (Retained<NSView>, f64) {
    let height = buttons.iter().map(|b| b.frame().size.height).fold(0., f64::max);
    let row = NSView::initWithFrame(NSView::alloc(mtm), rect(0., 0., width, height));
    let mut x = width;
    for button in buttons.iter().rev() {
        let size = button.frame().size;
        x -= size.width;
        button.setFrame(rect(x, 0., size.width, size.height));
        row.addSubview(button);
        x -= GAP;
    }
    (row, height)
}

/// Near the top of the screen the person looks at.
fn place_on_top(panel: &NSWindow, from_top: f64, mtm: MainThreadMarker) {
    let Some(screen) = NSScreen::mainScreen(mtm) else { return };
    let (area, size) = (screen.visibleFrame(), panel.frame().size);
    let x = area.origin.x + (area.size.width - size.width) / 2.;
    panel.setFrameOrigin(NSPoint::new(x, area.origin.y + area.size.height - size.height - from_top));
}

/// The texts of the confirmation: its title, its lines and what "yes" is called.
pub fn card_texts(question: &Question) -> (String, Vec<String>, &'static str) {
    match question {
        Question::Use { agent, app, id, level, reason, for_all } => {
            let uses = *level == Level::Control;
            let title = tr_args(
                if uses { "computer.card.control" } else { "computer.card.see" },
                &[("agent", agent), ("app", app)],
            );
            let lines = vec![
                tr_args("computer.card.reason", &[("reason", reason)]),
                tr(if uses { "computer.card.control_detail" } else { "computer.card.see_detail" }).to_owned(),
                tr(if *for_all { "computer.card.end_all" } else { "computer.card.end" }).to_owned(),
                id.clone(),
            ];
            (title, lines, tr("computer.card.allow"))
        }
        Question::Step { agent, app, what } => {
            let title = tr_args("computer.card.step", &[("agent", agent), ("app", app), ("what", what)]);
            (title, vec![tr("computer.card.step_detail").to_owned()], tr("computer.card.allow_once"))
        }
    }
}

/// The card on the screen, for the thread that looks whether something lies over it.
struct Watched {
    /// 0 until it is shown.
    number: AtomicU32,
    settled: Mutex<Settled>,
    /// Where the button that says yes is in the card, from the top left.
    yes: OnceLock<Rect>,
    /// Since when the pointer rests on it.
    pointer: Mutex<Settled>,
}

impl Watched {
    fn new() -> Self {
        Self {
            number: AtomicU32::new(0),
            settled: Mutex::new(Settled::new(SETTLES)),
            yes: OnceLock::new(),
            pointer: Mutex::new(Settled::new(POINTER_RESTS)),
        }
    }

    /// Whether the card lies in plain view now. Covered, its time starts again.
    fn look(&self) -> bool {
        let number = self.number.load(Ordering::Relaxed);
        let is_covered = is_covered(number);
        let is_there = self.yes.get().is_some_and(|yes| is_pointer_over(number, yes));
        self.pointer.lock().unwrap_or_else(|e| e.into_inner()).look(!is_there, Instant::now());
        self.settled.lock().unwrap_or_else(|e| e.into_inner()).look(is_covered, Instant::now());
        !is_covered
    }

    /// A click where the pointer just appeared was meant for another place.
    fn takes_click(&self) -> bool {
        self.pointer.lock().unwrap_or_else(|e| e.into_inner()).takes(Instant::now())
    }

    fn takes_yes(&self) -> bool {
        self.settled.lock().unwrap_or_else(|e| e.into_inner()).takes(Instant::now())
    }
}

fn show_card(question: &Question, said: mpsc::Sender<Said>, watched: &Arc<Watched>, mtm: MainThreadMarker) {
    let panel = new_card(question, said, watched, mtm);
    place_on_top(&panel, 80., mtm);
    panel.orderFrontRegardless();
    watched.number.store(u32::try_from(panel.windowNumber()).unwrap_or_default(), Ordering::Relaxed);
    if let Some(old) = WINDOWS.with_borrow_mut(|w| w.card.replace(panel)) {
        close(&old);
    }
}

fn new_card(question: &Question, said: mpsc::Sender<Said>, watched: &Arc<Watched>, mtm: MainThreadMarker) -> Retained<Panel> {
    let (title, lines, yes) = card_texts(question);
    let width = CARD_W - 2. * PAD;
    let (title, title_h) = label(&title, 14., true, false, width, mtm);
    let lines: Vec<_> = lines.iter().map(|line| label(line, 12., false, true, width, mtm)).collect();
    // Room for the longest of the hints. The person learns from them why nothing happened.
    let real_device = tr("computer.card.real_device");
    let hints = [real_device.to_owned(), tr("computer.card.pointer").to_owned(), covered_text(&"m".repeat(40))];
    let hint_h = hints.iter().map(|hint| label(hint, 11., false, true, width, mtm).1).fold(0., f64::max);
    let (hint, _) = label("", 11., false, true, width, mtm);
    let shown = watched.clone();
    let watched = watched.clone();
    let refuse = said.clone();
    let no = button(tr("computer.card.deny"), Rc::new(move |_| {
        refuse.send(Said::No).ok();
    }), mtm);
    let note = hint.clone();
    let yes = button(
        yes,
        Rc::new(move |is_person| {
            let is_in_view = watched.look();
            // Asked in any case: a press that does not count starts the time again.
            let is_settled = watched.takes_yes();
            let is_meant = !is_click(mtm) || watched.takes_click();
            if !is_person {
                note.setStringValue(&NSString::from_str(real_device));
            } else if !is_in_view {
                let name = covering_name(watched.number.load(Ordering::Relaxed), false);
                note.setStringValue(&NSString::from_str(&covered_text(name.as_deref().unwrap_or("macOS"))));
            } else if !is_meant {
                note.setStringValue(&NSString::from_str(tr("computer.card.pointer")));
            } else if is_settled {
                said.send(Said::Yes).ok();
            }
        }),
        mtm,
    );
    let (buttons, buttons_h) = button_row(&[no, yes.clone()], width, mtm);
    let (panel, view) = new_panel(NSSize::new(CARD_W, 10.), TOP, true, mtm);
    let mut rows: Vec<(&NSView, f64)> = vec![(&title, title_h)];
    rows.extend(lines.iter().map(|(line, h)| (&***line as &NSView, *h)));
    rows.extend([(&*hint as &NSView, hint_h), (&*buttons, buttons_h)]);
    let height = stack(&view, &rows);
    panel.setContentSize(NSSize::new(CARD_W, height));
    // AppKit counts from the bottom.
    let at = yes.convertRect_toView(yes.bounds(), None);
    let top = panel.frame().size.height - at.origin.y - at.size.height;
    shown.yes.set(Rect { x: at.origin.x, y: top, w: at.size.width, h: at.size.height }).ok();
    panel
}

fn hide_card() {
    if let Some(card) = WINDOWS.with_borrow_mut(|w| w.card.take()) {
        close(&card);
    }
}

/// What the helper does for a press on the sign or a mark.
pub trait Pressed: Send + Sync {
    fn stop(&self);
    fn remove_mark(&self, number: Option<u64>);
    fn answer_mark(&self, number: u64, end: End);
}

/// The person's side of `serve`.
#[derive(Clone)]
pub struct MacUi {
    pub pressed: Arc<std::sync::OnceLock<Arc<dyn Pressed>>>,
    pub request: Arc<Mutex<Option<bool>>>,
    /// The sign says that agents need not ask.
    is_bypass: bool,
    /// The system gave the helper ⌃⌥Esc. Another program can have it.
    pub has_stop_key: Arc<AtomicBool>,
}

impl MacUi {
    pub fn new(is_bypass: bool) -> Self {
        Self { pressed: Arc::default(), request: Arc::default(), is_bypass, has_stop_key: Arc::new(AtomicBool::new(true)) }
    }

    fn act(&self, f: impl FnOnce(&dyn Pressed) + Send + 'static) {
        if let Some(pressed) = self.pressed.get().cloned() {
            // The engine may be busy; the window never waits for it.
            std::thread::spawn(move || f(&*pressed));
        }
    }

    fn draw_sign(&self, mtm: MainThreadMarker) {
        let (text, request, marks) = WINDOWS.with_borrow(|w| (w.sign_text.clone(), w.request.clone(), w.marks));
        if text.is_empty() {
            return;
        }
        let panel = self.new_sign(&text, request, marks, mtm);
        place_on_top(&panel, 8., mtm);
        panel.orderFrontRegardless();
        if let Some(old) = WINDOWS.with_borrow_mut(|w| w.sign.replace(panel)) {
            // Where the person moved it to.
            let (corner, height) = (old.frame().origin, old.frame().size.height);
            if let Some(new) = WINDOWS.with_borrow(|w| w.sign.clone()) {
                new.setFrameOrigin(NSPoint::new(corner.x, corner.y + height - new.frame().size.height));
            }
            close(&old);
        }
    }

    fn new_sign(&self, text: &str, request: Option<(String, String)>, marks: usize, mtm: MainThreadMarker) -> Retained<Panel> {
        const WIDTH: f64 = 460.;
        let width = WIDTH - 2. * PAD;
        let (title, title_h) = label(&format!("cozzle · {text}"), 12., true, false, width, mtm);
        // Never names a key that does nothing.
        let stop_name = tr(if self.has_stop_key.load(Ordering::Relaxed) { "computer.sign.stop" } else { "computer.sign.stop_only" });
        let stop = { let me = self.clone(); button(stop_name, Rc::new(move |_| me.act(|p| p.stop())), mtm) };
        let mut buttons = Vec::new();
        if marks > 0 {
            let me = self.clone();
            let clear = Rc::new(move |_| me.act(|p| p.remove_mark(None)));
            buttons.push(button(&tr_args("computer.sign.clear_marks", &[("count", &marks)]), clear, mtm));
        }
        buttons.push(stop);
        let (row, row_h) = button_row(&buttons, width, mtm);
        let (panel, view) = new_panel(NSSize::new(WIDTH, 10.), TOP, false, mtm);
        let mut extra: Vec<(Retained<NSView>, f64)> = Vec::new();
        if let Some((agent, what)) = request {
            let (who, who_h) = label(&tr_args("computer.request.title", &[("agent", &agent)]), 11., false, true, width, mtm);
            let (what, what_h) = label(&what, 13., true, false, width, mtm);
            let answer = |is_done: bool| -> Action {
                let request = self.request.clone();
                Rc::new(move |_| *request.lock().unwrap_or_else(|e| e.into_inner()) = Some(is_done))
            };
            let answers = [button(tr("browser.ask.skip"), answer(false), mtm), button(tr("browser.ask.done"), answer(true), mtm)];
            let (row, h) = button_row(&answers, width, mtm);
            extra.extend([(Retained::into_super(Retained::into_super(who)), who_h), (Retained::into_super(Retained::into_super(what)), what_h), (row, h)]);
        }
        let mut rows: Vec<(&NSView, f64)> = vec![(&title, title_h), (&row, row_h)];
        rows.extend(extra.iter().map(|(v, h)| (&**v, *h)));
        let height = stack(&view, &rows);
        panel.setContentSize(NSSize::new(WIDTH, height));
        panel.setBackgroundColor(Some(&NSColor::windowBackgroundColor()));
        panel.setMovableByWindowBackground(true);
        panel
    }

    /// Draws the marks where they are now and hides the rest.
    pub fn show_marks(&self, agent: String, placed: Vec<Placed>) {
        let me = self.clone();
        on_main(move |mtm| me.draw_marks(&agent, &placed, mtm));
    }

    fn draw_marks(&self, agent: &str, placed: &[Placed], mtm: MainThreadMarker) {
        let mut by_window: HashMap<u32, Vec<&Placed>> = HashMap::new();
        for p in placed {
            by_window.entry(p.mark.window).or_default().push(p);
        }
        let gone: Vec<Retained<Panel>> = WINDOWS.with_borrow_mut(|w| {
            let layers = w.layers.extract_if(|id, _| !by_window.contains_key(id)).map(|(_, panel)| panel);
            let controls = w.controls.extract_if(|n, _| !placed.iter().any(|p| p.mark.number == *n)).map(|(_, c)| c.panel);
            layers.chain(controls).collect()
        });
        gone.iter().for_each(|panel| close(panel));
        for (window, marks) in by_window {
            let frame = marks[0].frame;
            let panel = WINDOWS.with_borrow_mut(|w| {
                w.layers.entry(window).or_insert_with(|| {
                    let (panel, _) = new_panel(NSSize::new(frame.w, frame.h), NORMAL, false, mtm);
                    panel.setOpaque(false);
                    panel.setBackgroundColor(Some(&NSColor::clearColor()));
                    panel.setHasShadow(false);
                    // Everything passes through to the app.
                    panel.setIgnoresMouseEvents(true);
                    panel
                }).clone()
            });
            panel.setFrame_display(flipped(&frame, mtm), false);
            let drawn = lay_out(&marks, (frame.w, frame.h));
            if let Some(view) = panel.contentView().and_then(|v| v.downcast::<View>().ok()) {
                let is_new = *view.ivars().borrow() != drawn;
                if is_new {
                    view.ivars().replace(drawn.clone());
                    view.setNeedsDisplay(true);
                }
            }
            // Right above the app's window: what covers that window covers the marks.
            panel.orderWindow_relativeTo(NSWindowOrderingMode::Above, window as isize);
            for (p, drawn) in marks.iter().zip(&drawn) {
                self.draw_control(agent, &p.mark, drawn, &frame, &panel, mtm);
            }
        }
        let count = placed.len();
        if WINDOWS.with_borrow_mut(|w| std::mem::replace(&mut w.marks, count)) != count {
            self.draw_sign(mtm);
        }
    }

    fn draw_control(&self, agent: &str, mark: &Mark, drawn: &Drawn, window: &Rect, layer: &NSWindow, mtm: MainThreadMarker) {
        let known = WINDOWS.with_borrow(|w| w.controls.get(&mark.number).map(|c| (c.panel.clone(), c.size, c.has_question)));
        let (panel, size, has_question) = known.unwrap_or_else(|| {
            let (panel, size) = match &mark.question {
                Some(_) => self.question_panel(agent, mark, mtm),
                None => self.close_panel(mark.number, mtm),
            };
            let control = Control { panel: panel.clone(), size, has_question: mark.question.is_some() };
            WINDOWS.with_borrow_mut(|w| w.controls.insert(mark.number, control));
            (panel, size, mark.question.is_some())
        });
        let own = match (&drawn.label_at, &drawn.place) {
            (Some(label), _) if !has_question => *label,
            (_, Anchor::Place(r)) => *r,
            (_, Anchor::Line([_, _, x, y])) => Rect { x: *x, y: *y, w: 0., h: 0. },
            _ => return,
        };
        // Inside the window, so that a control never lies over another app.
        let at = if has_question {
            place_label((size.width, size.height), &own, (window.w, window.h), &[]).0
        } else {
            let (x, y) = (own.x + own.w - CLOSE / 2., own.y - CLOSE / 2.);
            Rect { x: x.min(window.w - CLOSE).max(0.), y: y.min(window.h - CLOSE).max(0.), w: CLOSE, h: CLOSE }
        };
        let on_screen = Rect { x: window.x + at.x, y: window.y + at.y, w: size.width, h: size.height };
        panel.setFrameOrigin(flipped(&on_screen, mtm).origin);
        // Not while the person types in it: that would not take the keyboard, but could flicker.
        if !panel.isKeyWindow() || !panel.isVisible() {
            panel.orderWindow_relativeTo(NSWindowOrderingMode::Above, layer.windowNumber());
        }
    }

    fn close_panel(&self, number: u64, mtm: MainThreadMarker) -> (Retained<Panel>, NSSize) {
        let size = NSSize::new(CLOSE, CLOSE);
        let (panel, view) = new_panel(size, NORMAL, false, mtm);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        let me = self.clone();
        let close = button("×", Rc::new(move |_| me.act(move |p| p.remove_mark(Some(number)))), mtm);
        close.setToolTip(Some(&NSString::from_str(tr("marks.remove"))));
        // SAFETY: a setter every view has; screen readers read it.
        let () = unsafe { msg_send![&*close, setAccessibilityLabel: &*NSString::from_str(tr("marks.remove"))] };
        close.setFrame(rect(0., 0., CLOSE, CLOSE));
        view.addSubview(&close);
        (panel, size)
    }

    fn question_panel(&self, agent: &str, mark: &Mark, mtm: MainThreadMarker) -> (Retained<Panel>, NSSize) {
        const WIDTH: f64 = 300.;
        let (number, width) = (mark.number, WIDTH - 2. * PAD);
        let Some(question) = &mark.question else { return self.close_panel(number, mtm) };
        // Seen from now on. It lies in the app's window, where a press may just have been on its way.
        let settled = Rc::new(RefCell::new(Settled::new(SETTLE)));
        settled.borrow_mut().look(false, Instant::now());
        let send = move |me: &Self, end: End| me.act(move |p| p.answer_mark(number, end));
        let (who, who_h) = label(&tr_args("marks.asks", &[("name", &agent)]), 11., false, true, width, mtm);
        let (text, text_h) = label(&question.text, 13., true, false, width, mtm);
        let cancel: Action = { let me = self.clone(); Rc::new(move |_| send(&me, End::Cancelled)) };
        let mut rows: Vec<(Retained<NSView>, f64)> =
            vec![(Retained::into_super(Retained::into_super(who)), who_h), (Retained::into_super(Retained::into_super(text)), text_h)];
        let no = button(tr("common.cancel"), cancel.clone(), mtm);
        if question.choices.is_empty() {
            let field = NSTextField::textFieldWithString(&NSString::from_str(""), mtm);
            field.setFrame(rect(0., 0., width, 24.));
            field.setPlaceholderString(Some(&NSString::from_str(tr("marks.placeholder"))));
            let (me, from) = (self.clone(), field.clone());
            let settled = settled.clone();
            let answer: Action = Rc::new(move |is_person| {
                let text: String = from.stringValue().to_string().chars().take(MAX_ANSWER).collect();
                if settled.borrow_mut().takes(Instant::now()) && is_person && !text.trim().is_empty() {
                    send(&me, End::Answered { answer: text, choice: None });
                }
            });
            let go = button(tr("browser.design.send"), answer.clone(), mtm);
            // Return in the field sends, once the input method is done with it.
            field.setTag(go.tag());
            // SAFETY: the same target and selector as the button beside it.
            unsafe {
                let target = go.target();
                field.setTarget(target.as_deref());
                field.setAction(Some(sel!(pressed:)));
            }
            let (note, note_h) = label(tr("marks.note"), 11., false, true, width, mtm);
            rows.push((Retained::into_super(Retained::into_super(field)), 24.));
            rows.push((Retained::into_super(Retained::into_super(note)), note_h));
            rows.push(button_row(&[no, go], width, mtm));
        } else {
            for (at, choice) in question.choices.iter().enumerate() {
                let (me, text, settled) = (self.clone(), choice.clone(), settled.clone());
                let answer: Action = Rc::new(move |is_person| {
                    if settled.borrow_mut().takes(Instant::now()) && is_person {
                        send(&me, End::Answered { answer: text.clone(), choice: Some(at + 1) });
                    }
                });
                let choice = button(choice, answer, mtm);
                let height = choice.frame().size.height;
                choice.setFrame(rect(0., 0., width, height));
                rows.push((Retained::into_super(Retained::into_super(choice)), height));
            }
            rows.push(button_row(&[no], width, mtm));
        }
        let (panel, view) = new_panel(NSSize::new(WIDTH, 10.), NORMAL, false, mtm);
        let views: Vec<(&NSView, f64)> = rows.iter().map(|(v, h)| (&**v, *h)).collect();
        let size = NSSize::new(WIDTH, stack(&view, &views));
        panel.setContentSize(size);
        panel.setBackgroundColor(Some(&NSColor::windowBackgroundColor()));
        panel.ivars().replace(Some(cancel));
        (panel, size)
    }
}

impl Ui for MacUi {
    fn ask(&self, question: &Question, is_gone: &dyn Fn() -> bool) -> Said {
        let (send, wait) = mpsc::channel();
        let (shown, watched) = (question.clone(), Arc::new(Watched::new()));
        let card = watched.clone();
        on_main(move |mtm| show_card(&shown, send, &card, mtm));
        let until = Instant::now() + ASK_FOR;
        let said = loop {
            match wait.recv_timeout(Duration::from_millis(100)) {
                Ok(said) => break said,
                Err(mpsc::RecvTimeoutError::Disconnected) => break Said::Nothing,
                Err(mpsc::RecvTimeoutError::Timeout) if is_gone() || Instant::now() >= until => break Said::Nothing,
                Err(mpsc::RecvTimeoutError::Timeout) => drop(watched.look()),
            }
        };
        on_main(|_| hide_card());
        said
    }

    fn show_request(&self, agent: &str, text: &str) {
        *self.request.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let (me, request) = (self.clone(), (agent.to_owned(), text.to_owned()));
        on_main(move |mtm| {
            WINDOWS.with_borrow_mut(|w| w.request = Some(request));
            me.draw_sign(mtm);
        });
    }

    fn request_answer(&self) -> Option<bool> {
        *self.request.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// It stays until the process ends.
    fn show_sign(&self, agent: &str, app: &str, level: Level) {
        let key = if level == Level::Control { "computer.sign.control" } else { "computer.sign.see" };
        let mut text = tr_args(key, &[("agent", &agent), ("app", &app)]);
        if self.is_bypass {
            text = format!("{text} · {}", tr("computer.sign.bypass"));
        }
        let (me, (shown, wait)) = (self.clone(), mpsc::channel());
        on_main(move |mtm| {
            WINDOWS.with_borrow_mut(|w| w.sign_text = text);
            me.draw_sign(mtm);
            shown.send(()).ok();
        });
        // The agent hears of the confirmation only once the sign is up.
        wait.recv_timeout(Duration::from_secs(5)).ok();
    }

    fn permit(&self, what: &str) {
        let what = what.to_owned();
        on_main(move |_| super::mac_helper::permit(&what));
    }

    fn hide_request(&self) {
        let me = self.clone();
        on_main(move |mtm| {
            WINDOWS.with_borrow_mut(|w| w.request = None);
            me.draw_sign(mtm);
        });
    }
}

const LABEL_SIZE: f64 = 15.;
const LABEL_MAX_W: f64 = 280.;
const LABEL_PAD: (f64, f64) = (8., 4.);

fn label_font() -> Retained<NSDictionary<NSString, AnyObject>> {
    let font = NSFont::boldSystemFontOfSize(LABEL_SIZE);
    let keys = [&*NSString::from_str("NSFont"), &*NSString::from_str("NSColor")];
    let white = NSColor::whiteColor();
    let values: [&AnyObject; 2] = [&font, &white];
    NSDictionary::from_slices(&keys, &values)
}

/// Breaks at words, and between characters where a script has no spaces.
const BY_LINES: usize = 1;

fn text_size(text: &str, max: f64) -> NSSize {
    let text = NSString::from_str(text);
    // SAFETY: the measuring method AppKit adds to strings, with a dictionary of text attributes and no context.
    let bounds: NSRect = unsafe {
        msg_send![&*text, boundingRectWithSize: NSSize::new(max, 10_000.), options: BY_LINES, attributes: &*label_font(), context: std::ptr::null::<AnyObject>()]
    };
    NSSize::new(bounds.size.width.ceil(), bounds.size.height.ceil())
}

/// Gives each label its place, clear of the boxes and of the labels before it.
fn lay_out(marks: &[&Placed], view: (f64, f64)) -> Vec<Drawn> {
    let boxes = |p: &&Placed| match &p.place {
        Anchor::Place(r) if r.w > 0. => Some(*r),
        _ => None,
    };
    let mut taken: Vec<Rect> = marks.iter().filter_map(boxes).collect();
    marks.iter().map(|p| {
        let mark = &p.mark;
        let mut drawn = Drawn { shape: mark.shape, place: p.place.clone(), color: mark.color, label: mark.label.clone(), label_at: None, leader: None };
        if mark.label.is_empty() {
            return drawn;
        }
        let own = match &p.place {
            Anchor::Place(r) => *r,
            Anchor::Line([x, y, ..]) => Rect { x: *x, y: *y, w: 0., h: 0. },
            Anchor::Node(_) => return drawn,
        };
        let room = (view.0 - 2. * LABEL_PAD.0 - 8.).max(20.);
        let size = text_size(&mark.label, own.w.max(LABEL_MAX_W).min(room));
        let (w, h) = (size.width + 2. * LABEL_PAD.0, size.height + 2. * LABEL_PAD.1);
        let (at, is_away) = if mark.shape == Shape::Text {
            // Exactly there, but inside the window.
            (Rect { x: own.x.min(view.0 - w).max(0.), y: own.y.min(view.1 - h).max(0.), w, h }, false)
        } else {
            let others: Vec<Rect> = taken.iter().filter(|r| **r != own).copied().collect();
            place_label((w, h), &own, view, &others)
        };
        taken.push(at);
        if is_away {
            let (x, y) = ((at.x + w / 2.).min(own.x + own.w).max(own.x), (at.y + h / 2.).min(own.y + own.h).max(own.y));
            drawn.leader = Some([x, y, x.min(at.x + w).max(at.x), y.min(at.y + h).max(at.y)]);
        }
        drawn.label_at = Some(at);
        drawn
    }).collect()
}

fn paint(mark: &Drawn) {
    const LINE: f64 = 4.;
    const HEAD: f64 = 18.;
    let part = |c: u8| f64::from(c) / 255.;
    let color = |alpha: f64| {
        let [r, g, b] = mark.color;
        NSColor::colorWithSRGBRed_green_blue_alpha(part(r), part(g), part(b), alpha)
    };
    color(1.).set();
    let stroke = |path: &NSBezierPath, width: f64| {
        path.setLineWidth(width);
        path.stroke();
    };
    let round = |r: &Rect, radius: f64| NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect(r.x, r.y, r.w, r.h), radius, radius);
    let line = |[x1, y1, x2, y2]: [f64; 4]| {
        let path = NSBezierPath::bezierPath();
        path.moveToPoint(NSPoint::new(x1, y1));
        path.lineToPoint(NSPoint::new(x2, y2));
        path
    };
    match (&mark.place, mark.shape) {
        (Anchor::Place(r), Shape::Rect | Shape::Box) => stroke(&round(r, 8.), LINE),
        (Anchor::Place(r), Shape::Highlight) => {
            color(0.28).set();
            round(r, 6.).fill();
            color(1.).set();
            stroke(&round(r, 6.), LINE);
        }
        (Anchor::Place(r), Shape::Ellipse) => stroke(&NSBezierPath::bezierPathWithOvalInRect(rect(r.x, r.y, r.w, r.h)), LINE),
        (Anchor::Line(ends), shape) => {
            stroke(&line(*ends), LINE);
            if shape == Shape::Arrow {
                let [x1, y1, x2, y2] = *ends;
                let angle = (y2 - y1).atan2(x2 - x1);
                let head = NSBezierPath::bezierPath();
                head.moveToPoint(NSPoint::new(x2, y2));
                for side in [0.5, -0.5] {
                    head.lineToPoint(NSPoint::new(x2 - HEAD * (angle - side).cos(), y2 - HEAD * (angle - side).sin()));
                }
                head.closePath();
                head.fill();
            }
        }
        _ => {}
    }
    if let Some(leader) = mark.leader {
        stroke(&line(leader), 1.5);
    }
    if let Some(at) = &mark.label_at {
        round(at, 6.).fill();
        let inside = rect(at.x + LABEL_PAD.0, at.y + LABEL_PAD.1, at.w - 2. * LABEL_PAD.0, at.h - 2. * LABEL_PAD.1);
        let text = NSString::from_str(&mark.label);
        // SAFETY: the drawing method AppKit adds to strings, called while a view draws.
        let () = unsafe { msg_send![&*text, drawWithRect: inside, options: BY_LINES, attributes: &*label_font(), context: std::ptr::null::<AnyObject>()] };
    }
}

/// Draws each kind of window into a PNG in `folder`, for looking at a change. None of them comes on the screen.
#[cfg(debug_assertions)]
pub fn draw_samples(folder: &std::path::Path) {
    use super::marks::{Marks, Spec};
    use serde_json::json;
    let Some(mtm) = MainThreadMarker::new() else { return };
    let save = |name: &str, view: &NSView| {
        let bounds = view.bounds();
        view.layoutSubtreeIfNeeded();
        // SAFETY: AppKit's way to draw a view into a bitmap, with a rectangle inside the view.
        let png: Option<Retained<objc2_foundation::NSData>> = unsafe {
            let bitmap: Option<Retained<AnyObject>> = msg_send![view, bitmapImageRepForCachingDisplayInRect: bounds];
            let Some(bitmap) = bitmap else { return };
            let () = msg_send![view, cacheDisplayInRect: bounds, toBitmapImageRep: &*bitmap];
            let options = NSDictionary::<AnyObject, AnyObject>::new();
            msg_send![&*bitmap, representationUsingType: 4usize, properties: &*options]
        };
        if let Some(png) = png {
            std::fs::write(folder.join(format!("{name}.png")), png.to_vec()).ok();
        }
    };
    let save_panel = |name: &str, panel: &Panel| {
        // The background of a window is not a part of its view.
        if let Some(view) = panel.contentView() {
            let behind = NSColor::windowBackgroundColor();
            view.setWantsLayer(true);
            // SAFETY: a layer-backed view has a layer, which takes a `CGColor`.
            unsafe {
                let layer: Option<Retained<AnyObject>> = msg_send![&*view, layer];
                if let Some(layer) = layer {
                    let color: *const std::ffi::c_void = std::ptr::from_ref(&*behind.CGColor()).cast();
                    let () = msg_send![&*layer, setValue: &*color.cast::<AnyObject>(), forKey: &*NSString::from_str("backgroundColor")];
                }
            }
            save(name, &view);
        }
    };
    let (agent, app) = ("Claude Code".to_owned(), "Notes".to_owned());
    let reason = "To copy the shopping list you asked for into the project's README".to_owned();
    let (send, _) = mpsc::channel();
    for (name, question) in [
        ("card-control", Question::Use { agent: agent.clone(), app: app.clone(), id: "com.example.notes".into(), level: Level::Control, reason: reason.clone(), for_all: false }),
        ("card-see", Question::Use { agent: agent.clone(), app: app.clone(), id: "com.example.notes".into(), level: Level::See, reason, for_all: true }),
        ("card-step", Question::Step { agent: agent.clone(), app: app.clone(), what: "File › Send to Everyone".into() }),
    ] {
        let watched = Arc::new(Watched::new());
        let card = new_card(&question, send.clone(), &watched, mtm);
        // Were the place wrong, no click would ever say yes.
        let (yes, size) = (watched.yes.get().expect("placed"), card.frame().size);
        assert!((yes.x + yes.w + PAD - size.width).abs() < 1. && (yes.y + yes.h + PAD - size.height).abs() < 12., "{yes:?} in {size:?}");
        save_panel(name, &card);
    }
    let ui = MacUi::new(true);
    let text = tr_args("computer.sign.control", &[("agent", &agent), ("app", &app)]);
    save_panel("sign", &ui.new_sign(&text, None, 0, mtm));
    save_panel("sign-request", &ui.new_sign(&text, Some((agent.clone(), "Pick the folder for the export.".into())), 3, mtm));
    let frame = Rect { x: 0., y: 0., w: 640., h: 400. };
    let mut marks = Marks::default();
    let mut placed = Vec::new();
    for args in [
        json!({ "shape": "box", "x": 40.0, "y": 60.0, "w": 120.0, "h": 40.0, "label": "Click here first" }),
        json!({ "shape": "highlight", "x": 40.0, "y": 180.0, "w": 200.0, "h": 30.0, "label": "이 줄이 창 밖으로 잘려 있어요. 너비를 줄이면 보여요." }),
        json!({ "shape": "arrow", "x1": 420.0, "y1": 260.0, "x2": 300.0, "y2": 200.0, "label": "New", "color": "#0A84FF" }),
        json!({ "shape": "ellipse", "x": 460.0, "y": 60.0, "w": 120.0, "h": 60.0 }),
        json!({ "shape": "text", "x": 420.0, "y": 340.0, "text": "A note" }),
        json!({ "shape": "box", "x": 1.0, "y": 1.0, "w": 9.0, "h": 9.0, "ask": "Which folder should I use for the export?", "choices": "Desktop|Documents|Another one" }),
        json!({ "shape": "box", "x": 1.0, "y": 1.0, "w": 9.0, "h": 9.0, "ask": "What should the file be called?" }),
    ] {
        let Ok(spec) = Spec::parse(&args) else { continue };
        let (Some(place), name) = (spec.place.clone(), format!("question-{}", placed.len())) else { continue };
        marks.clear(None).ok();
        if marks.add(&spec, place.clone(), 1, Instant::now()).is_err() {
            continue;
        }
        let mark = marks.all()[0].clone();
        if mark.question.is_some() {
            save_panel(&name, &ui.question_panel(&agent, &mark, mtm).0);
        }
        placed.push(Placed { mark, place, frame });
    }
    let shapes: Vec<&Placed> = placed.iter().filter(|p| p.mark.question.is_none()).collect();
    let (_, view) = new_panel(NSSize::new(frame.w, frame.h), NORMAL, false, mtm);
    view.ivars().replace(lay_out(&shapes, (frame.w, frame.h)));
    save("marks", &view);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The confirmation says who, what and why in every language, and what "yes" is.
    #[test]
    fn the_card_names_the_agent_the_app_and_the_reason() {
        for language in ["en", "ko", "ja", "zh-CN", "es", "pt-BR", "de", "fr"] {
            crate::i18n::set(language);
            for level in [Level::See, Level::Control] {
                let question = Question::Use { agent: "Claude Code".into(), app: "Notes".into(), id: "com.example.notes".into(), level, reason: "To fix the title".into(), for_all: false };
                let (title, lines, yes) = card_texts(&question);
                assert!(title.contains("Claude Code") && title.contains("Notes"), "{language}: {title}");
                assert!(lines[0].contains("To fix the title") && lines.contains(&"com.example.notes".to_owned()), "{language}");
                assert!(!yes.is_empty());
            }
            let step = Question::Step { agent: "Claude Code".into(), app: "Notes".into(), what: "File › Send".into() };
            let (title, ..) = card_texts(&step);
            for part in ["Claude Code", "Notes", "File › Send"] {
                assert!(title.contains(part), "{language}: {title}");
            }
        }
        crate::i18n::set("en");
    }

    /// Measures and places labels without any window.
    #[test]
    fn labels_get_a_place_in_the_window() {
        let mut marks = super::super::marks::Marks::default();
        let args = serde_json::json!({ "shape": "box", "x": 5.0, "y": 5.0, "w": 30.0, "h": 20.0, "label": "여기를 누르세요. ".repeat(12) });
        let spec = super::super::marks::Spec::parse(&args).unwrap();
        marks.add(&spec, spec.place.clone().unwrap(), 1, Instant::now()).unwrap();
        let frame = Rect { x: 0., y: 0., w: 400., h: 300. };
        let placed = Placed { mark: marks.all()[0].clone(), place: spec.place.unwrap(), frame };
        let drawn = lay_out(&[&placed], (frame.w, frame.h));
        let at = drawn[0].label_at.unwrap();
        assert!(at.x >= 0. && at.y >= 0. && at.x + at.w <= 400. && at.y + at.h <= 300., "{at:?}");
        assert!(at.w <= LABEL_MAX_W + 2. * LABEL_PAD.0 && at.h > 2. * LABEL_SIZE, "wrapped: {at:?}");
    }
}
