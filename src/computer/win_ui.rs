//! What the person sees of the helper on Windows: the confirmation and the sign with its Stop button.
//!
//! Saying yes needs a press on a real device: Windows tells for each input message whether a program made it up
//! (`is_from_device`), from its start to its end. Any program of the user may move the windows, change their texts and
//! put the pointer or the keyboard elsewhere, so the card counts only as it was
//! shown. Saying no or stop needs none of this. Plain windows and controls of the system, so that screen readers read
//! them, and none of them takes the keyboard by itself.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    COLOR_BTNFACE, CreateFontIndirectW, DT_CALCRECT, DT_NOPREFIX, DT_WORDBREAK, DrawTextW, GetDC, GetMonitorInfoW, GetWindowRgnBox, HBRUSH, HFONT,
    MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, ReleaseDC, SelectObject,
};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, VK_ESCAPE, VK_SPACE};
use windows::Win32::UI::Input::{GetCurrentInputMessageSource, IMO_HARDWARE, INPUT_MESSAGE_SOURCE};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

use super::card::card_texts;
use super::engine::{Question, Said};
use super::rules::{InView, Level, OnScreen, POINTER_RESTS, Settled, covering};
use super::serve::Ui;
use super::win_desktop::{TopWindow, top_windows};
use super::win_identity::name_of;
use crate::i18n::{tr, tr_args};

/// A card that just came up takes no yes: a click meant for something else could land on it.
const SETTLES: Duration = Duration::from_millis(1000);
/// How long the confirmation waits, as the request card in cozzle does.
const ASK_FOR: Duration = Duration::from_secs(600);
const CLASS: PCWSTR = w!("CozzleComputer");
/// Asks the window thread to look at `TODO`.
const WAKE: u32 = WM_APP + 1;
const STOP_KEY: i32 = 1;
/// The style of a label that shows `&` as it is.
const SS_NOPREFIX: u32 = 0x80;
/// Windows itself sends the numbers below for Enter, Escape and the like.
const FIRST_BUTTON: u16 = 100;
/// Sizes at 96 dots per inch.
const PAD: i32 = 16;
const GAP: i32 = 8;
const CARD_W: i32 = 420;
const SIGN_W: i32 = 460;
const BUTTON_H: i32 = 30;

/// Who presses a button, from the start of the press to its end.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Press {
    /// A program, or nobody can tell.
    Program,
    /// A mouse, a pen or a finger.
    Click,
    /// The keyboard, which a device gave to that button a while ago.
    Key,
    /// The keyboard too, but it just came to that button: the person may still type for another place.
    EarlyKey,
}

type Action = Rc<dyn Fn(Press)>;
type Job = Box<dyn FnOnce() + Send>;

/// The window that receives `WAKE`. 0: the windows are not set up yet.
static MAIN: AtomicIsize = AtomicIsize::new(0);
static TODO: Mutex<Vec<Job>> = Mutex::new(Vec::new());

#[derive(Default)]
struct Windows {
    /// What each button does, by its number.
    actions: HashMap<u16, Action>,
    last: u16,
    card: Option<HWND>,
    /// Where the card says why a press did not count.
    hint: Option<HWND>,
    refuse: Option<Action>,
    watched: Option<Arc<Watched>>,
    sign: Option<HWND>,
    sign_text: String,
    request: Option<(String, String)>,
    fonts: Option<[HFONT; 3]>,
    stop: Option<Rc<dyn Fn()>>,
}

thread_local! {
    static WINDOWS: RefCell<Windows> = RefCell::default();
    /// The press that ends now: its button, and who made it. None outside of one.
    static PRESS: Cell<Option<(isize, Press)>> = const { Cell::new(None) };
    /// The input of a device that the thread handles now: its window and its message. Asked where the message is taken from
    /// the queue. What Windows sends meanwhile, such as the keyboard moving to a button, says nothing of its own about it.
    static INPUT: Cell<Option<(isize, u32)>> = const { Cell::new(None) };
    /// The button on which a device began a press, and how.
    static BEGUN: Cell<Option<(isize, Press)>> = const { Cell::new(None) };
    /// The button that a device gave the keyboard to, and since when no other key was pressed there. None: a program
    /// did, or no button has it.
    static FOCUS: Cell<Option<(isize, Instant)>> = const { Cell::new(None) };
    /// This file changes a text now.
    static IS_OWN_CHANGE: Cell<bool> = const { Cell::new(false) };
    /// The procedures that all buttons and all labels of the system share.
    static OLD_BUTTON: Cell<WNDPROC> = const { Cell::new(None) };
    static OLD_LABEL: Cell<WNDPROC> = const { Cell::new(None) };
}

fn lock<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

/// Runs `job` on the thread of the windows, later.
fn on_main(job: impl FnOnce() + Send + 'static) {
    lock(&TODO).push(Box::new(job));
    let main = HWND(MAIN.load(Ordering::SeqCst) as *mut std::ffi::c_void);
    // SAFETY: posts a number to a window of this process. `run` looks at the list once more when it starts.
    unsafe { PostMessageW(Some(main), WAKE, WPARAM(0), LPARAM(0)) }.ok();
}

/// Whether the input message that is handled now came from a mouse, a touch screen or a keyboard. What a program sends,
/// posts or makes up is told apart by Windows itself.
fn is_from_device() -> bool {
    let mut source = INPUT_MESSAGE_SOURCE::default();
    // SAFETY: room for the answer.
    let is_told = unsafe { GetCurrentInputMessageSource(&raw mut source) }.is_ok();
    #[cfg(test)]
    if tests::counts_as_device(&source) {
        return true;
    }
    is_told && source.originId == IMO_HARDWARE
}

fn covered_text(name: &str) -> String {
    tr_args("computer.card.covered", &[("app", &name)])
}

fn scaled(size: i32) -> i32 {
    // SAFETY: takes nothing and returns a number.
    size * unsafe { GetDpiForSystem() }.cast_signed() / 96
}

/// The font of the system's own messages: plain, bold and small.
fn fonts() -> [HFONT; 3] {
    WINDOWS.with_borrow_mut(|w| *w.fonts.get_or_insert_with(|| {
        let mut metrics = NONCLIENTMETRICSW { cbSize: std::mem::size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
        // SAFETY: a structure that says its size. The fonts live as long as the process.
        unsafe {
            let into = (&raw mut metrics).cast();
            SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, metrics.cbSize, Some(into), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok();
            let plain = metrics.lfMessageFont;
            let (mut bold, mut small) = (plain, plain);
            bold.lfWeight = 600;
            small.lfHeight = plain.lfHeight * 9 / 10;
            [plain, bold, small].map(|font| CreateFontIndirectW(&raw const font))
        }
    }))
}

/// How high `text` is in lines of `width`.
fn text_height(text: &str, font: HFONT, width: i32) -> i32 {
    let mut units: Vec<u16> = text.encode_utf16().collect();
    let mut area = RECT { left: 0, top: 0, right: width, bottom: 0 };
    // SAFETY: a device context of the screen that is given back, and a text with its length.
    unsafe {
        let screen = GetDC(None);
        let before = SelectObject(screen, font.into());
        DrawTextW(screen, &mut units, &raw mut area, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
        SelectObject(screen, before);
        ReleaseDC(None, screen);
    }
    area.bottom.max(1)
}

fn text_width(text: &str, font: HFONT) -> i32 {
    let mut units: Vec<u16> = text.encode_utf16().collect();
    let mut area = RECT::default();
    // SAFETY: as in `text_height`.
    unsafe {
        let screen = GetDC(None);
        let before = SelectObject(screen, font.into());
        DrawTextW(screen, &mut units, &raw mut area, DT_CALCRECT | DT_NOPREFIX);
        SelectObject(screen, before);
        ReleaseDC(None, screen);
    }
    area.right
}

/// One part of a window, from the top down.
enum Row {
    Text(String, usize),
    /// Empty until something has to be said, with room for the longest of these.
    Hint(Vec<String>),
    /// In a row at the right, the last one outermost.
    Buttons(Vec<(String, Action)>),
}

const PLAIN: usize = 0;
const BOLD: usize = 1;
const SMALL: usize = 2;

/// Makes a window above all others with these rows and shows it without taking the keyboard. Returns the hint too.
fn show(rows: Vec<Row>, width: i32, from_top: i32, has_title: bool, at: Option<POINT>) -> Option<(HWND, Option<HWND>)> {
    let fonts = fonts();
    let (pad, gap, inner) = (scaled(PAD), scaled(GAP), scaled(width - 2 * PAD));
    let style = if has_title { WS_POPUP | WS_CAPTION } else { WS_POPUP | WS_BORDER };
    // Nobody has to answer the sign. The card can be reached with the keyboard, like any window.
    let more = WS_EX_TOPMOST | if has_title { WS_EX_APPWINDOW } else { WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE };
    // SAFETY: windows of this thread, made of the class registered in `run` and classes of the system.
    unsafe {
        let window = CreateWindowExW(more, CLASS, w!("cozzle Computer Use"), style, 0, 0, 10, 10, None, None, None, None).ok()?;
        let child = |class: PCWSTR, text: &str, style: WINDOW_STYLE, number: u16, place: [i32; 4], font: usize| -> Option<HWND> {
            let menu = HMENU(usize::from(number) as *mut std::ffi::c_void);
            let [x, y, w, h] = place;
            let control = CreateWindowExW(WINDOW_EX_STYLE(0), class, &HSTRING::from(text), WS_CHILD | WS_VISIBLE | style, x, y, w, h, Some(window), Some(menu), None, None).ok()?;
            SendMessageW(control, WM_SETFONT, Some(WPARAM(fonts[font].0 as usize)), Some(LPARAM(1)));
            Some(control)
        };
        // `&` underlines the next letter otherwise.
        let label = WINDOW_STYLE(SS_NOPREFIX);
        let (mut y, mut hint) = (pad, None);
        for row in rows {
            match row {
                Row::Text(text, font) => {
                    let height = text_height(&text, fonts[font], inner);
                    if let Some(label) = child(w!("STATIC"), &text, label, 0, [pad, y, inner, height], font) {
                        watch(label, &OLD_LABEL, label_proc);
                    }
                    y += height + gap;
                }
                Row::Hint(longest) => {
                    let height = longest.iter().map(|text| text_height(text, fonts[SMALL], inner)).max().unwrap_or_default();
                    hint = child(w!("STATIC"), "", label, 0, [pad, y, inner, height], SMALL);
                    if let Some(label) = hint {
                        watch(label, &OLD_LABEL, label_proc);
                    }
                    y += height + gap;
                }
                Row::Buttons(buttons) => {
                    let mut x = pad + inner;
                    let height = scaled(BUTTON_H);
                    let mut placed = Vec::new();
                    for (title, action) in buttons.into_iter().rev() {
                        let width = text_width(&title, fonts[PLAIN]) + 2 * pad;
                        x -= width;
                        placed.push((title, action, x, width));
                        x -= gap;
                    }
                    // Made from the left, which is the way that Tab goes: the one that says no comes first.
                    for (title, action, x, width) in placed.into_iter().rev() {
                        let number = WINDOWS.with_borrow_mut(|w| {
                            w.last = w.last.wrapping_add(1).max(FIRST_BUTTON);
                            w.actions.insert(w.last, action);
                            w.last
                        });
                        let title = title.replace('&', "&&");
                        if let Some(button) = child(w!("BUTTON"), &title, WS_TABSTOP, number, [x, y, width, height], PLAIN) {
                            watch(button, &OLD_BUTTON, button_proc);
                        }
                    }
                    y += height + gap;
                }
            }
        }
        let mut frame = RECT { left: 0, top: 0, right: inner + 2 * pad, bottom: y - gap + pad };
        AdjustWindowRectEx(&raw mut frame, style, false, more).ok();
        let (w, h) = (frame.right - frame.left, frame.bottom - frame.top);
        let place = at.unwrap_or_else(|| {
            let mut screen = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            _ = GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &raw mut screen);
            let area = screen.rcWork;
            POINT { x: area.left + (area.right - area.left - w) / 2, y: area.top + scaled(from_top) }
        });
        SetWindowPos(window, Some(HWND_TOPMOST), place.x, place.y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW).ok();
        Some((window, hint))
    }
}

type Procedure = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// Puts a procedure of this file in front of the one that the system has for this kind of control.
fn watch(control: HWND, before: &'static std::thread::LocalKey<Cell<WNDPROC>>, now: Procedure) {
    // SAFETY: a control of this thread. The old procedure is the one its whole kind shares, and it still handles everything
    // else.
    unsafe {
        let old = SetWindowLongPtrW(control, GWLP_WNDPROC, now as *const () as isize);
        before.set(std::mem::transmute::<isize, WNDPROC>(old));
    }
}

/// Whether a program changes what the control says: any program of the user may send it this.
fn is_change(message: u32) -> bool {
    [WM_SETTEXT, WM_SETFONT, STM_SETIMAGE, STM_SETICON, BM_SETIMAGE].contains(&message) && !IS_OWN_CHANGE.get()
}

unsafe extern "system" fn label_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if is_change(message) {
        return LRESULT(0);
    }
    // SAFETY: passes the message on to the procedure that was there before.
    unsafe { CallWindowProcW(OLD_LABEL.get(), hwnd, message, wparam, lparam) }
}

unsafe extern "system" fn button_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if is_change(message) {
        return LRESULT(0);
    }
    let own = hwnd.0 as isize;
    let is_space = wparam.0 == usize::from(VK_SPACE.0);
    let is_device = INPUT.get() == Some((own, message));
    let begins = |press: Press| BEGUN.set(is_device.then_some((own, press)));
    let has_focus = || FOCUS.get().is_some_and(|(button, _)| button == own);
    let ends = match message {
        WM_LBUTTONUP => Some(Press::Click),
        WM_KEYUP if is_space && has_focus() => Some(Press::Key),
        _ => None,
    };
    match message {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => begins(Press::Click),
        WM_KEYDOWN if is_space => begins(Press::Key),
        // The person types, and not for this button.
        WM_KEYDOWN if has_focus() => FOCUS.set(Some((own, Instant::now()))),
        WM_SETFOCUS => FOCUS.set(INPUT.get().filter(|(_, by)| *by != WM_LBUTTONUP && *by != WM_KEYUP).map(|_| (own, Instant::now()))),
        WM_KILLFOCUS => FOCUS.set(None),
        _ => {}
    }
    // The button tells its window about the press before this returns. Told at another time, no device was behind it.
    // While it handles one message it sends itself others, which say nothing about the press.
    let Some(end) = ends else {
        // SAFETY: passes the message on to the procedure that was there before.
        return unsafe { CallWindowProcW(OLD_BUTTON.get(), hwnd, message, wparam, lparam) };
    };
    let is_whole = |press: &Press| BEGUN.take() == Some((own, *press)) && is_device;
    let mut press = Some(end).filter(is_whole).unwrap_or(Press::Program);
    if press == Press::Key && FOCUS.get().is_none_or(|(_, since)| since.elapsed() < SETTLES) {
        press = Press::EarlyKey;
        FOCUS.set(Some((own, Instant::now())));
    }
    #[cfg(test)]
    tests::trace(|| format!("button {own:x} pressed by {message:#x}: device {is_device}, focus {:x?}, {press:?}", FOCUS.get().map(|(button, _)| button)));
    PRESS.set(Some((own, press)));
    // SAFETY: as above.
    let result = unsafe { CallWindowProcW(OLD_BUTTON.get(), hwnd, message, wparam, lparam) };
    PRESS.set(None);
    result
}

/// Something happened to the card that the person may not have seen yet: its time in plain view starts again.
fn disturbed() {
    if let Some(watched) = WINDOWS.with_borrow(|w| w.watched.clone()) {
        lock(&watched.settled).look(true, Instant::now());
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let is_card = || WINDOWS.with_borrow(|w| w.card == Some(hwnd));
    match message {
        WM_SETTEXT => {}
        // Only this file places the card, before it is known as the card. Moved under the pointer, it would take a click
        // meant for something else.
        WM_WINDOWPOSCHANGING if is_card() => {
            // SAFETY: Windows hands over this structure with the message, also when another program asks for the change.
            let place = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
            if !(place.flags.contains(SWP_NOMOVE) && place.flags.contains(SWP_NOSIZE)) {
                place.flags |= SWP_NOMOVE | SWP_NOSIZE;
                disturbed();
            }
        }
        // The keyboard came without a click into the card. What the person types may be meant for the window before.
        WM_ACTIVATE if wparam.0 & 0xffff == WA_ACTIVE as usize && is_card() => {
            disturbed();
            // SAFETY: the default for the rest.
            return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
        }
        WAKE => {
            let jobs = std::mem::take(&mut *lock(&TODO));
            jobs.into_iter().for_each(|job| job());
        }
        // Escape.
        WM_COMMAND if wparam.0 == IDCANCEL.0 as usize => refuse(hwnd),
        WM_COMMAND => {
            let number = (wparam.0 & 0xffff) as u16;
            let action = WINDOWS.with_borrow(|w| w.actions.get(&number).cloned());
            // The press counts once, and only for the button it was made on.
            // SAFETY: asks a window for its number; 0 for one that is none.
            let is_own = |button: isize| unsafe { GetDlgCtrlID(HWND(button as *mut std::ffi::c_void)) } == i32::from(number);
            let press = PRESS.take().filter(|(button, _)| is_own(*button)).map_or(Press::Program, |(_, press)| press);
            // Not borrowed any more: the action may change the windows.
            if let Some(action) = action {
                action(press);
            }
        }
        // The person closes the card from the keyboard or the task manager.
        WM_CLOSE => refuse(hwnd),
        // The sign can be moved by its text and its ground.
        WM_NCHITTEST if WINDOWS.with_borrow(|w| w.sign == Some(hwnd)) => {
            // SAFETY: the default first: the buttons are windows of their own.
            let place = unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
            return if place.0 == HTCLIENT as isize { LRESULT(HTCAPTION as isize) } else { place };
        }
        // The card stays where it is, so its title is nothing to drag it by.
        WM_NCHITTEST if is_card() => return LRESULT(HTCLIENT as isize),
        WM_HOTKEY if wparam.0 == STOP_KEY as usize => {
            if let Some(stop) = WINDOWS.with_borrow(|w| w.stop.clone()) {
                stop();
            }
        }
        // SAFETY: the default for everything else.
        _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
    LRESULT(0)
}

/// A no, when `window` is the card.
fn refuse(window: HWND) {
    if let Some(refuse) = WINDOWS.with_borrow(|w| w.refuse.clone().filter(|_| w.card == Some(window))) {
        refuse(Press::Program);
    }
}

/// Takes a window off the screen and forgets what its buttons did.
fn close(window: HWND) {
    // SAFETY: windows of this thread.
    unsafe {
        let mut control = GetWindow(window, GW_CHILD).ok();
        while let Some(at) = control {
            let number = GetDlgCtrlID(at) as u16;
            WINDOWS.with_borrow_mut(|w| w.actions.remove(&number));
            control = GetWindow(at, GW_HWNDNEXT).ok();
        }
        DestroyWindow(window).ok();
    }
}

/// What a window or one of its controls looks like, as far as any program can change it.
#[derive(Clone, Debug, PartialEq)]
struct Part {
    number: isize,
    /// From the left, the top, the right and the bottom of the screen.
    frame: [i32; 4],
    style: isize,
    /// Also whether the system draws it through a mask or clear: then it can be there and not be seen.
    more_style: isize,
    /// What of the window is left when a program cuts parts away.
    region: [i32; 5],
    text: String,
}

/// The window and its controls as they are now, `hint` without its text.
fn parts(window: HWND, hint: isize) -> Vec<Part> {
    /// The kind of a button changes with the keyboard: the one that has it gets a darker border.
    const BUTTON_KIND: isize = 0xf;
    let read = |at: HWND| {
        let (mut text, mut frame) = ([0u16; 1024], RECT::default());
        let mut left = RECT::default();
        // SAFETY: looks at a window of this process, with room for the answers.
        let (length, style, more_style, kind) = unsafe {
            GetWindowRect(at, &raw mut frame).ok();
            let kind = GetWindowRgnBox(at, &raw mut left).0;
            (GetWindowTextW(at, &mut text) as usize, GetWindowLongPtrW(at, GWL_STYLE) & !BUTTON_KIND, GetWindowLongPtrW(at, GWL_EXSTYLE), kind)
        };
        let number = at.0 as isize;
        let text = if number == hint { String::new() } else { String::from_utf16_lossy(&text[..length]) };
        Part { number, frame: [frame.left, frame.top, frame.right, frame.bottom], style, more_style, region: [kind, left.left, left.top, left.right, left.bottom], text }
    };
    let mut out = vec![read(window)];
    // SAFETY: walks the controls of a window; one that is gone has no next.
    unsafe {
        let mut next = GetWindow(window, GW_CHILD).ok();
        while let Some(at) = next {
            out.push(read(at));
            next = GetWindow(at, GW_HWNDNEXT).ok();
        }
    }
    out
}

/// The card as it was shown.
struct Shown {
    window: isize,
    hint: isize,
    parts: Vec<Part>,
    /// Where the button that says yes is on the screen.
    yes: [i32; 4],
}

/// The card on the screen, for the thread that looks whether something lies over it.
struct Watched {
    /// Empty until it is shown.
    shown: OnceLock<Shown>,
    settled: Mutex<Settled>,
    /// Since when the pointer rests on the button that says yes.
    pointer: Mutex<Settled>,
}

impl Watched {
    fn new() -> Self {
        Self { shown: OnceLock::new(), settled: Mutex::new(Settled::new(SETTLES)), pointer: Mutex::new(Settled::new(POINTER_RESTS)) }
    }

    /// What lies over the card now; 0 when it is not there as it was shown. Then its time starts again.
    fn covered_by(&self) -> Option<i32> {
        let Some(shown) = self.shown.get() else { return Some(0) };
        let windows: Vec<_> = top_windows().into_iter().map(|w| w.shown).collect();
        let own = std::process::id().cast_signed();
        let over = covering(&windows, shown.window as usize as u32, own, |_| false);
        let is_as_shown = || parts(HWND(shown.window as *mut std::ffi::c_void), shown.hint) == shown.parts;
        let over = over.or_else(|| (!is_as_shown()).then_some(0));
        let now = Instant::now();
        lock(&self.settled).look(over.is_some(), now);
        let mut at = POINT::default();
        // SAFETY: room for the place.
        let is_known = unsafe { GetCursorPos(&raw mut at) }.is_ok();
        let [left, top, right, bottom] = shown.yes;
        let is_there = is_known && (left..right).contains(&at.x) && (top..bottom).contains(&at.y);
        lock(&self.pointer).look(!is_there, now);
        over
    }
}

fn show_card(question: &Question, said: mpsc::Sender<Said>, watched: &Arc<Watched>) {
    let (title, lines, yes) = card_texts(question);
    let mut rows = vec![Row::Text(title, BOLD)];
    rows.extend(lines.into_iter().map(|line| Row::Text(line, PLAIN)));
    // The person learns from it why nothing happened.
    rows.push(Row::Hint(vec![tr("computer.card.real_device").to_owned(), tr("computer.card.pointer").to_owned(), tr("computer.set.too_early").to_owned(), covered_text(&"m".repeat(40))]));
    let refuse: Action = { let said = said.clone(); Rc::new(move |_| _ = said.send(Said::No)) };
    let card = watched.clone();
    let allow: Action = Rc::new(move |press| {
        let over = card.covered_by();
        // Asked in any case: a press that does not count starts the time again.
        let is_settled = lock(&card.settled).takes(Instant::now());
        let is_meant = press != Press::Click || lock(&card.pointer).takes(Instant::now());
        let hint = match over {
            _ if press == Press::Program => tr("computer.card.real_device").to_owned(),
            Some(pid) => covered_text(&name_of(pid)),
            None if press == Press::EarlyKey => tr("computer.set.too_early").to_owned(),
            None if !is_meant => tr("computer.card.pointer").to_owned(),
            None if is_settled => {
                said.send(Said::Yes).ok();
                return;
            }
            None => tr("computer.set.too_early").to_owned(),
        };
        #[cfg(test)]
        tests::trace(|| format!("{press:?} on Allow: over {over:?}, settled {is_settled}, meant {is_meant}, {hint:?}"));
        if let Some(label) = WINDOWS.with_borrow(|w| w.hint) {
            set_text(label, &hint);
        }
    });
    rows.push(Row::Buttons(vec![(tr("computer.card.deny").to_owned(), refuse.clone()), (yes.to_owned(), allow)]));
    let Some((window, hint)) = show(rows, CARD_W, 80, true, None) else { return };
    let hint_number = hint.map_or(0, |hint| hint.0 as isize);
    let parts = parts(window, hint_number);
    let title = yes.replace('&', "&&");
    let Some(yes) = parts.iter().find(|part| part.text == title && part.number != window.0 as isize).map(|part| part.frame) else { return close(window) };
    watched.shown.set(Shown { window: window.0 as isize, hint: hint_number, parts, yes }).ok();
    let old = WINDOWS.with_borrow_mut(|w| {
        (w.hint, w.refuse, w.watched) = (hint, Some(refuse), Some(watched.clone()));
        w.card.replace(window)
    });
    old.into_iter().for_each(close);
}

fn set_text(label: HWND, text: &str) {
    IS_OWN_CHANGE.set(true);
    // SAFETY: a label of this thread.
    unsafe { SetWindowTextW(label, &HSTRING::from(text)) }.ok();
    IS_OWN_CHANGE.set(false);
}

fn hide_card() {
    let card = WINDOWS.with_borrow_mut(|w| {
        (w.hint, w.refuse, w.watched) = (None, None, None);
        w.card.take()
    });
    card.into_iter().for_each(close);
}

/// The windows on the screen without the task bar, which lies over plain windows all the time.
fn windows_without_task_bar() -> Vec<OnScreen> {
    let mut desktop = 0u32;
    // SAFETY: the window of the desktop, and room for its process. Without one it stays 0.
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&raw mut desktop)) };
    let is_task_bar = |w: &TopWindow| w.shown.pid == desktop.cast_signed() && ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&w.class.as_str());
    top_windows().into_iter().filter(|w| !is_task_bar(w)).map(|w| w.shown).collect()
}

static OWN: Mutex<Option<InView>> = Mutex::new(None);

/// Whether the control that runs now was pressed on a real device. cozzle's own settings ask it.
pub fn is_pressed_by_person() -> bool {
    is_from_device()
}

/// Looks which windows of cozzle are in plain view. Called ten times a second while its settings show computer use.
pub fn look_at_own_windows() {
    let (windows, own) = (windows_without_task_bar(), std::process::id().cast_signed());
    let own_windows: Vec<_> = windows.iter().filter(|w| w.pid == own).map(|w| (w.number, covering(&windows, w.number, own, |_| false).is_some())).collect();
    lock(&OWN).get_or_insert_default().look(&own_windows, SETTLES, Instant::now());
}

/// What was seen so far does not count any more: the settings hid the card, or show it anew.
pub fn forget_own_windows() {
    *lock(&OWN) = None;
}

/// Why the press that runs now does not count yet: the window it landed in is covered, or was a moment ago. The press can
/// have been meant for what lay over it.
pub fn why_window_is_not_ready() -> Option<String> {
    // SAFETY: takes nothing. The window of this thread that has the keyboard, as after a click into it.
    let number = unsafe { GetActiveWindow() }.0 as usize as u32;
    let covered = covering(&windows_without_task_bar(), number, std::process::id().cast_signed(), |_| false);
    // Asked in any case: a press that does not count starts the time again.
    let is_ready = lock(&OWN).as_mut().is_some_and(|own| own.takes(number, Instant::now()));
    covered.map(|pid| covered_text(&name_of(pid))).or_else(|| (!is_ready).then(|| tr("computer.set.too_early").to_owned()))
}

type Stop = Arc<dyn Fn() + Send + Sync>;

/// The person's side of `serve`.
#[derive(Clone)]
pub struct WinUi {
    /// What Stop does.
    pub stop: Arc<OnceLock<Stop>>,
    /// What a press in the settings asked for.
    pub permit: Arc<OnceLock<Stop>>,
    request: Arc<Mutex<Option<bool>>>,
    /// The sign says that agents need not ask.
    is_bypass: bool,
    /// Windows gave the helper Ctrl+Alt+Esc. Another program can have it.
    has_stop_key: Arc<AtomicBool>,
}

impl WinUi {
    pub fn new(is_bypass: bool) -> Self {
        Self { stop: Arc::default(), permit: Arc::default(), request: Arc::default(), is_bypass, has_stop_key: Arc::default() }
    }

    fn press_stop(&self) {
        if let Some(stop) = self.stop.get().cloned() {
            // The engine may be busy; the window never waits for it.
            std::thread::spawn(move || stop());
        }
    }

    fn draw_sign(&self) {
        let (text, request, old) = WINDOWS.with_borrow_mut(|w| (w.sign_text.clone(), w.request.clone(), w.sign.take()));
        if text.is_empty() {
            return;
        }
        // Where the person moved it to.
        let at = old.and_then(|old| {
            let mut frame = RECT::default();
            // SAFETY: a window of this thread and room for its frame.
            unsafe { GetWindowRect(old, &raw mut frame) }.ok().map(|()| POINT { x: frame.left, y: frame.top })
        });
        // Never names a key that does nothing.
        let stop_name = if self.has_stop_key.load(Ordering::Relaxed) { tr("computer.sign.stop_ctrl").to_owned() } else { tr("computer.sign.stop_only").to_owned() };
        let stop: Action = { let me = self.clone(); Rc::new(move |_| me.press_stop()) };
        let mut rows = vec![Row::Text(format!("cozzle · {text}"), BOLD), Row::Buttons(vec![(stop_name, stop)])];
        if let Some((agent, what)) = request {
            let answer = |is_done: bool| -> Action {
                let request = self.request.clone();
                Rc::new(move |_| *lock(&request) = Some(is_done))
            };
            rows.push(Row::Text(tr_args("computer.request.title", &[("agent", &agent)]), SMALL));
            rows.push(Row::Text(what, BOLD));
            rows.push(Row::Buttons(vec![(tr("browser.ask.skip").to_owned(), answer(false)), (tr("browser.ask.done").to_owned(), answer(true))]));
        }
        let shown = show(rows, SIGN_W, 8, false, at);
        WINDOWS.with_borrow_mut(|w| w.sign = shown.map(|(window, _)| window));
        old.into_iter().for_each(close);
    }

    /// Sets the windows up and runs `ready` once they can be used, then their messages until the process ends.
    pub fn run(&self, ready: impl FnOnce(bool)) -> Result<(), &'static str> {
        // SAFETY: a class with a procedure of this file, and a window that is never shown and only gets messages.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                lpszClassName: CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as usize as *mut std::ffi::c_void),
                ..Default::default()
            };
            if RegisterClassW(&raw const class) == 0 {
                return Err("no window class");
            }
            let main = CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None);
            let main = main.map_err(|_| "no window")?;
            MAIN.store(main.0 as isize, Ordering::SeqCst);
            let has_key = RegisterHotKey(Some(main), STOP_KEY, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_ESCAPE.0.into()).is_ok();
            self.has_stop_key.store(has_key, Ordering::Relaxed);
            let me = self.clone();
            WINDOWS.with_borrow_mut(|w| w.stop = Some(Rc::new(move || me.press_stop())));
            ready(has_key);
            // What came before the window was there.
            on_main(|| {});
            let mut message = MSG::default();
            while GetMessageW(&raw mut message, None, 0, 0).as_bool() {
                let is_input = [WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONUP].contains(&message.message);
                INPUT.set((is_input && is_from_device()).then_some((message.hwnd.0 as isize, message.message)));
                #[cfg(test)]
                if is_input {
                    tests::trace(|| format!("queue gave {:#x} for {:x}, from {}", message.message, message.hwnd.0 as isize, tests::source()));
                }
                // Tab and the space bar work in the card once the person clicked into it.
                let root = GetAncestor(message.hwnd, GA_ROOT);
                if root.is_invalid() || !IsDialogMessageW(root, &raw const message).as_bool() {
                    _ = TranslateMessage(&raw const message);
                    DispatchMessageW(&raw const message);
                }
                INPUT.set(None);
            }
        }
        Ok(())
    }
}

impl Ui for WinUi {
    fn ask(&self, question: &Question, is_gone: &dyn Fn() -> bool) -> Said {
        let (send, wait) = mpsc::channel();
        let watched = Arc::new(Watched::new());
        let (shown, card) = (question.clone(), watched.clone());
        on_main(move || show_card(&shown, send, &card));
        let until = Instant::now() + ASK_FOR;
        let said = loop {
            match wait.recv_timeout(Duration::from_millis(100)) {
                Ok(said) => break said,
                Err(mpsc::RecvTimeoutError::Disconnected) => break Said::Nothing,
                Err(mpsc::RecvTimeoutError::Timeout) if is_gone() || Instant::now() >= until => break Said::Nothing,
                Err(mpsc::RecvTimeoutError::Timeout) => _ = watched.covered_by(),
            }
        };
        on_main(hide_card);
        said
    }

    fn show_request(&self, agent: &str, text: &str) {
        *lock(&self.request) = None;
        let (me, request) = (self.clone(), (agent.to_owned(), text.to_owned()));
        on_main(move || {
            WINDOWS.with_borrow_mut(|w| w.request = Some(request));
            me.draw_sign();
        });
    }

    fn request_answer(&self) -> Option<bool> {
        *lock(&self.request)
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
#[path = "win_ui_tests.rs"]
mod tests;
