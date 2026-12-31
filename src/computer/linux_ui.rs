//! What the person sees of the helper on Linux: the confirmation, and the sign with its Stop button. Both are plain
//! windows titled "cozzle" that stay above the others.
//!
//! Saying yes needs a press on a real device; saying no or stop does not. A program can press a button through
//! accessibility, but then no event comes with it.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use gtk::gdk;
use gtk::glib::{self, Propagation, translate::ToGlibPtr as _};
use gtk::prelude::*;

use super::card::card_texts;
use super::engine::{Question, Rect, Said};
use super::linux_x11::X11;
use super::rules::{Level, POINTER_RESTS, Settled};
use super::serve::Ui;
use crate::i18n::{tr, tr_args};

/// A card that just came up takes no yes: a click meant for something else could land on it.
const SETTLES: Duration = Duration::from_millis(1000);
/// How long the confirmation waits, as the request card in cozzle does.
const ASK_FOR: Duration = Duration::from_secs(600);
const PAD: u32 = 16;
const GAP: i32 = 8;
/// The one that is a part of GTK itself.
const THEME: &str = "Adwaita";

#[link(name = "gdk-3")]
unsafe extern "C" {
    fn gdk_x11_window_get_xid(window: *mut gdk::ffi::GdkWindow) -> libc::c_ulong;
}

#[derive(Default)]
struct Windows {
    card: Option<gtk::Window>,
    sign: Option<gtk::Window>,
    sign_text: String,
    request: Option<(String, String)>,
}

thread_local! {
    static WINDOWS: RefCell<Windows> = RefCell::default();
}

/// Runs `f` on the thread of the windows, later.
fn on_main(f: impl FnOnce() + Send + 'static) {
    glib::idle_add_once(f);
}

/// Whether an event is a press on a real device: not one that a program sent to the window, nor one from the device
/// that X keeps for programs. Its name always ends so, whatever a program calls it.
fn is_by_person(event: Option<&gdk::Event>) -> bool {
    const FOR_PROGRAMS: &str = "XTEST";
    let Some(event) = event else { return false };
    let is_press = matches!(event.event_type(), gdk::EventType::ButtonRelease | gdk::EventType::KeyPress | gdk::EventType::TouchEnd);
    let device = event.source_device().and_then(|device| device.name());
    is_press && !event.is_send_event() && device.is_some_and(|name| !name.contains(FOR_PROGRAMS))
}

/// The card on the screen, for the thread that looks whether something lies over it.
struct Watched {
    x11: Mutex<X11>,
    /// Its X window. 0 until it is shown.
    number: AtomicU32,
    settled: Mutex<Settled>,
    /// Where the button that says yes is in the card, from the top left, in points of the screen.
    yes: Mutex<Rect>,
    /// Since when the pointer rests on it.
    pointer: Mutex<Settled>,
}

impl Watched {
    fn new() -> Option<Self> {
        Some(Self {
            x11: Mutex::new(X11::connect()?),
            number: AtomicU32::new(0),
            settled: Mutex::new(Settled::new(SETTLES)),
            yes: Mutex::default(),
            pointer: Mutex::new(Settled::new(POINTER_RESTS)),
        })
    }

    /// Whether the card lies in plain view now. Covered, its time starts again.
    fn look(&self) -> bool {
        let number = self.number.load(Ordering::Relaxed);
        let yes = *self.yes.lock().unwrap_or_else(|e| e.into_inner());
        let (is_in_view, is_there) = {
            let x11 = self.x11.lock().unwrap_or_else(|e| e.into_inner());
            (number != 0 && !x11.is_covered(number), number != 0 && x11.is_pointer_over(number, &yes))
        };
        self.pointer.lock().unwrap_or_else(|e| e.into_inner()).look(!is_there, Instant::now());
        self.settled.lock().unwrap_or_else(|e| e.into_inner()).look(!is_in_view, Instant::now());
        is_in_view
    }

    /// A click where the pointer just appeared was meant for another place.
    fn takes_click(&self) -> bool {
        self.pointer.lock().unwrap_or_else(|e| e.into_inner()).takes(Instant::now())
    }

    fn takes_yes(&self) -> bool {
        self.settled.lock().unwrap_or_else(|e| e.into_inner()).takes(Instant::now())
    }

    fn covering_name(&self) -> Option<String> {
        self.x11.lock().unwrap_or_else(|e| e.into_inner()).covering_name(self.number.load(Ordering::Relaxed))
    }
}

fn new_window() -> gtk::Window {
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title("cozzle");
    window.set_resizable(false);
    window.set_keep_above(true);
    window.stick();
    // Never takes the keyboard by itself.
    window.set_focus_on_map(false);
    window
}

fn label(text: &str, is_bold: bool, is_quiet: bool) -> gtk::Label {
    /// About as wide as the card of the other systems.
    const WIDTH: i32 = 56;
    let label = gtk::Label::new(Some(text));
    label.set_line_wrap(true);
    label.set_line_wrap_mode(gtk::pango::WrapMode::WordChar);
    label.set_max_width_chars(WIDTH);
    label.set_xalign(0.);
    if is_bold {
        let bold = gtk::pango::AttrList::new();
        bold.insert(gtk::pango::AttrInt::new_weight(gtk::pango::Weight::Bold));
        label.set_attributes(Some(&bold));
    }
    if is_quiet {
        label.style_context().add_class("dim-label");
    }
    label
}

fn button(title: &str, pressed: impl Fn() + 'static) -> gtk::Button {
    let button = gtk::Button::with_label(title);
    button.connect_clicked(move |_| pressed());
    button
}

/// Buttons in one row at the right, the last one outermost.
fn button_row(buttons: &[gtk::Button]) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
    for button in buttons.iter().rev() {
        row.pack_end(button, false, false, 0);
    }
    row
}

fn stack() -> gtk::Box {
    let rows = gtk::Box::new(gtk::Orientation::Vertical, GAP);
    rows.set_border_width(PAD);
    rows
}

fn show_card(question: &Question, said: mpsc::Sender<Said>, watched: &Arc<Watched>) {
    let window = new_card(question, said, watched);
    window.set_position(gtk::WindowPosition::Center);
    window.show_all();
    // Else a key that is on its way could press the first button.
    window.set_focus(None::<&gtk::Widget>);
    if let Some(own) = window.window() {
        // SAFETY: a live window, of the X11 backend that `init` allows alone.
        let number = unsafe { gdk_x11_window_get_xid(own.to_glib_none().0) };
        watched.number.store(u32::try_from(number).unwrap_or_default(), Ordering::Relaxed);
    }
    if let Some(old) = WINDOWS.with_borrow_mut(|w| w.card.replace(window)) {
        // SAFETY: nothing uses it any more.
        unsafe { old.destroy() };
    }
}

fn new_card(question: &Question, said: mpsc::Sender<Said>, watched: &Arc<Watched>) -> gtk::Window {
    let (title, lines, yes) = card_texts(question);
    let (window, rows) = (new_window(), stack());
    rows.add(&label(&title, true, false));
    lines.iter().for_each(|line| rows.add(&label(line, false, true)));
    // The person learns here why nothing happened.
    let hint = label("", false, false);
    let refuse = said.clone();
    let no = button(tr("computer.card.deny"), move || _ = refuse.send(Said::No));
    let (note, shown, watched) = (hint.clone(), watched.clone(), watched.clone());
    let confirm = Rc::new(move |event: Option<&gdk::Event>| {
        let is_in_view = watched.look();
        // Asked in any case: a press that does not count starts the time again.
        let is_settled = watched.takes_yes();
        let is_key = event.is_some_and(|event| event.event_type() == gdk::EventType::KeyPress);
        let is_meant = is_key || watched.takes_click();
        if !is_by_person(event) {
            note.set_text(tr("computer.card.real_device"));
        } else if !is_in_view {
            note.set_text(&tr_args("computer.card.covered", &[("app", &watched.covering_name().unwrap_or_else(|| "?".into()))]));
        } else if !is_meant {
            note.set_text(tr("computer.card.pointer"));
        } else if is_settled {
            said.send(Said::Yes).ok();
        }
    });
    let by_pointer = confirm.clone();
    let yes = button(yes, move || by_pointer(gtk::current_event().as_ref()));
    // GTK presses a button for a key only after a moment, when the event is gone.
    yes.connect_key_press_event(move |_, key| {
        use gdk::keys::constants::{KP_Enter, Return, space};
        if ![Return, KP_Enter, space].contains(&key.keyval()) {
            return Propagation::Proceed;
        }
        let event: &gdk::Event = key;
        confirm(Some(event));
        Propagation::Stop
    });
    let card = window.downgrade();
    yes.connect_size_allocate(move |yes, size| {
        let Some((x, y)) = card.upgrade().and_then(|card| yes.translate_coordinates(&card, 0, 0)) else { return };
        // GTK counts in larger points on a dense screen.
        let points = |n: i32| f64::from(n * yes.scale_factor());
        let place = Rect { x: points(x), y: points(y), w: points(size.width()), h: points(size.height()) };
        *shown.yes.lock().unwrap_or_else(|e| e.into_inner()) = place;
    });
    rows.add(&hint);
    rows.add(&button_row(&[no, yes]));
    window.add(&rows);
    window
}

/// What the helper does for a press on Stop.
type Stop = Arc<dyn Fn() + Send + Sync>;

/// The person's side of `serve`.
#[derive(Clone)]
pub struct LinuxUi {
    pub stop: Arc<OnceLock<Stop>>,
    request: Arc<Mutex<Option<bool>>>,
    /// The sign says that agents need not ask.
    is_bypass: bool,
    /// Ctrl+Alt+Esc is the helper's. Another program can have it.
    pub has_stop_key: Arc<AtomicBool>,
    /// What a press in the settings asked for.
    pub permit: Arc<OnceLock<Stop>>,
}

/// Prepares the windows on this thread, which has to run `gtk::main` then. `computer_link` starts the helper without a
/// home, so GTK finds no settings, theme or library of the user; the settings of the desktop are the other way in.
pub fn init() -> Result<(), &'static str> {
    if X11::connect().is_none_or(|x11| x11.names_a_library_by_path()) {
        return Err("the desktop tells apps to load a library that is not the system's, so no confirmation is shown");
    }
    gdk::set_allowed_backends("x11");
    gtk::init().map_err(|_| "no window can be shown here")?;
    let settings = gtk::Settings::default().ok_or("no window can be shown here")?;
    // What the program says counts over the desktop, also when that changes its settings later.
    settings.set_gtk_modules(Some(""));
    settings.set_gtk_theme_name(Some(THEME));
    Ok(())
}

impl LinuxUi {
    pub fn new(is_bypass: bool) -> Self {
        Self { stop: Arc::default(), request: Arc::default(), is_bypass, has_stop_key: Arc::default(), permit: Arc::default() }
    }

    /// The engine may be busy; no window waits for it.
    pub fn press_stop(&self) {
        if let Some(stop) = self.stop.get().cloned() {
            std::thread::spawn(move || stop());
        }
    }

    fn draw_sign(&self) {
        let (text, request, old) = WINDOWS.with_borrow(|w| (w.sign_text.clone(), w.request.clone(), w.sign.clone()));
        if text.is_empty() {
            return;
        }
        let window = old.clone().unwrap_or_else(|| self.new_sign_window());
        if let Some(content) = window.child() {
            window.remove(&content);
        }
        window.add(&self.sign_content(&text, request));
        window.show_all();
        window.set_focus(None::<&gtk::Widget>);
        if old.is_none() {
            place_on_top(&window);
            WINDOWS.with_borrow_mut(|w| w.sign = Some(window));
        }
    }

    fn new_sign_window(&self) -> gtk::Window {
        let window = new_window();
        window.set_skip_taskbar_hint(true);
        // Pressing Stop leaves the keyboard where it is.
        window.set_accept_focus(false);
        let me = self.clone();
        // Nothing goes on that nobody can see.
        window.connect_delete_event(move |_, _| {
            me.press_stop();
            Propagation::Stop
        });
        window
    }

    fn sign_content(&self, text: &str, request: Option<(String, String)>) -> gtk::Box {
        let rows = stack();
        rows.add(&label(&format!("cozzle · {text}"), true, false));
        // Never names a key that does nothing.
        let name = tr(if self.has_stop_key.load(Ordering::Relaxed) { "computer.sign.stop_ctrl" } else { "computer.sign.stop_only" });
        let me = self.clone();
        rows.add(&button_row(&[button(name, move || me.press_stop())]));
        if let Some((agent, what)) = request {
            rows.add(&label(&tr_args("computer.request.title", &[("agent", &agent)]), false, true));
            rows.add(&label(&what, true, false));
            let answer = |is_done: bool| {
                let request = self.request.clone();
                move || *request.lock().unwrap_or_else(|e| e.into_inner()) = Some(is_done)
            };
            rows.add(&button_row(&[button(tr("browser.ask.skip"), answer(false)), button(tr("browser.ask.done"), answer(true))]));
        }
        rows
    }
}

/// In the middle of the top of the first screen.
fn place_on_top(window: &gtk::Window) {
    let Some(screen) = gdk::Display::default().and_then(|display| display.primary_monitor().or_else(|| display.monitor(0))) else { return };
    let (area, (width, _)) = (screen.workarea(), window.size());
    window.move_(area.x() + (area.width() - width) / 2, area.y() + GAP);
}

impl Ui for LinuxUi {
    fn ask(&self, question: &Question, is_gone: &dyn Fn() -> bool) -> Said {
        let Some(watched) = Watched::new().map(Arc::new) else { return Said::Nothing };
        let (send, wait) = mpsc::channel();
        let (shown, card) = (question.clone(), watched.clone());
        on_main(move || show_card(&shown, send, &card));
        let until = Instant::now() + ASK_FOR;
        let said = loop {
            match wait.recv_timeout(Duration::from_millis(100)) {
                Ok(said) => break said,
                // The desktop closed the card.
                Err(mpsc::RecvTimeoutError::Disconnected) => break Said::Nothing,
                Err(mpsc::RecvTimeoutError::Timeout) if is_gone() || Instant::now() >= until => break Said::Nothing,
                Err(mpsc::RecvTimeoutError::Timeout) => drop(watched.look()),
            }
        };
        on_main(|| {
            if let Some(card) = WINDOWS.with_borrow_mut(|w| w.card.take()) {
                // SAFETY: nothing uses it any more.
                unsafe { card.destroy() };
            }
        });
        said
    }

    fn show_request(&self, agent: &str, text: &str) {
        *self.request.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let (me, request) = (self.clone(), (agent.to_owned(), text.to_owned()));
        on_main(move || {
            WINDOWS.with_borrow_mut(|w| w.request = Some(request));
            me.draw_sign();
        });
    }

    fn request_answer(&self) -> Option<bool> {
        *self.request.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn hide_request(&self) {
        let me = self.clone();
        on_main(move || {
            WINDOWS.with_borrow_mut(|w| w.request = None);
            me.draw_sign();
        });
    }

    /// It stays until the process ends.
    fn show_sign(&self, agent: &str, app: &str, level: Level) {
        let key = if level == Level::Control { "computer.sign.control" } else { "computer.sign.see" };
        let mut text = tr_args(key, &[("agent", &agent), ("app", &app)]);
        if self.is_bypass {
            text = format!("{text} · {}", tr("computer.sign.bypass"));
        }
        let (me, (shown, wait)) = (self.clone(), mpsc::channel());
        on_main(move || {
            WINDOWS.with_borrow_mut(|w| w.sign_text = text);
            me.draw_sign();
            shown.send(()).ok();
        });
        // The agent hears of the confirmation only once the sign is up.
        wait.recv_timeout(Duration::from_secs(5)).ok();
    }

    fn permit(&self, _: &str) {
        if let Some(permit) = self.permit.get().cloned() {
            std::thread::spawn(move || permit());
        }
    }
}

#[cfg(test)]
#[path = "linux_ui_tests.rs"]
mod tests;
