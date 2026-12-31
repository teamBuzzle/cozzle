//! The confirmation and the sign on the desktop of a runner (.github/workflows/computer-windows.yml), with presses that
//! programs make. A press on a real mouse cannot be tried there.

use std::process::Command;

use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoIncrementMTAUsage};
use windows::Win32::UI::Accessibility::{CUIAutomation8, IUIAutomation, IUIAutomationInvokePattern, UIA_InvokePatternId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
    GetFocus, SendInput, VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_TAB,
};

use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
use windows::Win32::UI::Input::IMO_INJECTED;

use super::*;

const LIMIT: Duration = Duration::from_secs(60);

fn wait_for(what: &str, mut is_so: impl FnMut() -> bool) {
    let until = Instant::now() + LIMIT;
    while !is_so() {
        assert!(Instant::now() < until, "never: {what}\n{}", state());
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// What happened to the windows, one line each, to tell a wrong test from a wrong product without another run.
static TRACE: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn trace(line: impl FnOnce() -> String) {
    lock(&TRACE).push(line());
}

/// Where Windows says the input comes from that this thread handles now.
pub fn source() -> String {
    let mut source = INPUT_MESSAGE_SOURCE::default();
    // SAFETY: room for the answer.
    let told = unsafe { GetCurrentInputMessageSource(&raw mut source) };
    format!("device {}, origin {}, {told:?}", source.deviceType.0, source.originId.0)
}

/// Everything about the card and the sign that decides about a press.
fn state() -> String {
    let own = std::process::id().cast_signed();
    // SAFETY: takes nothing.
    let front = unsafe { GetForegroundWindow() }.0 as isize;
    let (send, wait) = mpsc::channel();
    on_main(move || {
        let text = WINDOWS.with_borrow(|w| {
            let about = |name: &str, window: Option<HWND>| {
                let Some(window) = window else { return format!("{name}: none") };
                let number = window.0 as usize as u32;
                let shown: Vec<_> = top_windows().into_iter().map(|w| w.shown).collect();
                // SAFETY: looks at a window of this thread.
                let is_visible = unsafe { IsWindowVisible(window) }.as_bool();
                format!("{name}: {number:x}, visible {is_visible}, in front {}, over it {:?}, {:?}", front == window.0 as isize, covering(&shown, number, own, |_| false), controls(window))
            };
            let mut at = POINT::default();
            // SAFETY: room for the place, and a call without arguments.
            let focus = unsafe { _ = GetCursorPos(&raw mut at); GetFocus() }.0 as isize;
            let watched = w.watched.as_ref().and_then(|w| w.shown.get()).map(|s| (s.yes, parts(HWND(s.window as *mut std::ffi::c_void), s.hint) == s.parts));
            format!("{}\n{}\npointer {at:?}, focus {focus:x}, button and as shown {watched:?}", about("card", w.card), about("sign", w.sign))
        });
        send.send(text).ok();
    });
    let own_windows = wait.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| "the windows do not answer".into());
    format!("front {front:x}\n{own_windows}\nall windows: {:?}\ntrace:\n{}", top_windows(), lock(&TRACE).join("\n"))
}

/// Runs `f` on the thread of the windows and waits for its answer.
fn on_windows<R: Send + 'static>(f: impl FnOnce(&Windows) -> R + Send + 'static) -> R {
    let (send, wait) = mpsc::channel();
    on_main(move || drop(send.send(WINDOWS.with_borrow(f))));
    wait.recv_timeout(LIMIT).expect("the windows answer")
}

/// The text of each control, its number and its middle on the screen.
fn controls(window: HWND) -> Vec<(String, isize, (i32, i32))> {
    let mut out = Vec::new();
    // SAFETY: looks at the controls of a window of this thread.
    unsafe {
        let mut next = GetWindow(window, GW_CHILD).ok();
        while let Some(at) = next {
            let (mut text, mut frame) = ([0u16; 512], RECT::default());
            let length = GetWindowTextW(at, &mut text) as usize;
            GetWindowRect(at, &raw mut frame).unwrap();
            out.push((String::from_utf16_lossy(&text[..length]), at.0 as isize, ((frame.left + frame.right) / 2, (frame.top + frame.bottom) / 2)));
            next = GetWindow(at, GW_HWNDNEXT).ok();
        }
    }
    out
}

fn on_card(text: &'static str) -> Option<(isize, (i32, i32))> {
    on_windows(move |w| w.card.and_then(|card| controls(card).into_iter().find(|(own, ..)| own == text)).map(|(_, number, at)| (number, at)))
}

fn on_sign(text: &'static str) -> Option<(String, (i32, i32))> {
    on_windows(move |w| w.sign.and_then(|sign| controls(sign).into_iter().find(|(own, ..)| own.contains(text))).map(|(text, _, at)| (text, at)))
}

fn send(inputs: &[INPUT]) {
    // SAFETY: plain events, with their size.
    assert_eq!(unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) } as usize, inputs.len());
}

/// A click that a program makes up.
fn click((x, y): (i32, i32)) {
    let button = |flags: MOUSE_EVENT_FLAGS| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } } };
    // SAFETY: plain numbers.
    unsafe { SetCursorPos(x, y) }.unwrap();
    send(&[button(MOUSEEVENTF_LEFTDOWN), button(MOUSEEVENTF_LEFTUP)]);
}

/// Presses keys together, as a program does.
fn press_keys(keys: &[VIRTUAL_KEY]) {
    let key = |key: VIRTUAL_KEY, is_up: bool| {
        let flags = if is_up { KEYEVENTF_KEYUP } else { Default::default() };
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() } } }
    };
    let inputs: Vec<INPUT> = keys.iter().map(|k| key(*k, false)).chain(keys.iter().rev().map(|k| key(*k, true))).collect();
    send(&inputs);
}

/// The presses of this test stand for those of a person. Windows tells what the test made up from what a device did, so
/// all but that last difference is tried.
static IS_PERSON: AtomicBool = AtomicBool::new(false);

pub fn counts_as_device(source: &INPUT_MESSAGE_SOURCE) -> bool {
    IS_PERSON.load(Ordering::SeqCst) && source.originId == IMO_INJECTED
}

/// Whether Windows tells a made-up press from a real one in a plain window too, as cozzle's own settings ask it
/// (`is_pressed_by_person`): both where the message leaves the queue and in the procedure of the window.
#[test]
#[ignore = "needs a desktop"]
fn a_plain_window_hears_where_its_input_comes_from() {
    unsafe extern "system" fn hear(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_KEYDOWN, WM_KEYUP].contains(&message) {
            trace(|| format!("plain procedure got {message:#x} from {}", source()));
        }
        // SAFETY: the default for everything.
        unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
    }
    // SAFETY: a window of this thread and its messages, until the last of the input came.
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(hear), lpszClassName: w!("CozzlePlain"), ..Default::default() };
        assert_ne!(RegisterClassW(&raw const class), 0);
        let window = CreateWindowExW(WS_EX_TOPMOST, w!("CozzlePlain"), w!("plain"), WS_POPUP | WS_VISIBLE, 600, 500, 80, 80, None, None, None, None).unwrap();
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(500));
            click((640, 540));
            std::thread::sleep(Duration::from_millis(500));
            press_keys(&[VK_SPACE]);
        });
        let until = Instant::now() + LIMIT;
        let mut message = MSG::default();
        while message.message != WM_KEYUP {
            assert!(Instant::now() < until, "the input never came:\n{}", lock(&TRACE).join("\n"));
            if !PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE).as_bool() {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            if [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_KEYDOWN, WM_KEYUP].contains(&message.message) {
                trace(|| format!("plain queue gave {:#x} from {}", message.message, source()));
            }
            _ = TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
        DestroyWindow(window).unwrap();
    }
    let trace = lock(&TRACE).join("\n");
    eprintln!("{trace}");
    let is_told = |line: &str| line.contains(&format!("origin {}", IMO_INJECTED.0));
    assert!(trace.lines().filter(|line| line.contains("plain")).all(is_told), "{trace}");
}

/// Not a test of its own: a window of another program over a place, above all others.
#[test]
#[ignore = "started by the test below"]
fn the_cover() {
    let Ok(place) = std::env::var("COZZLE_TEST_COVER") else { return };
    let (x, y) = place.split_once(' ').unwrap();
    let (x, y): (i32, i32) = (x.parse().unwrap(), y.parse().unwrap());
    // SAFETY: one window of the system's own class and its messages, until the process is ended.
    unsafe {
        CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE, w!("STATIC"), w!("cover"), WS_POPUP | WS_VISIBLE, x - 20, y - 20, 40, 40, None, None, None, None).unwrap();
        let mut message = MSG::default();
        while GetMessageW(&raw mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&raw const message);
        }
    }
}

/// One test: the windows belong to one thread of the process.
#[test]
#[ignore = "needs a desktop"]
fn no_program_says_yes_for_the_person_and_anybody_may_stop() {
    crate::i18n::set("en");
    let ui = WinUi::new(true);
    let (stops, stopped) = mpsc::channel();
    let stops = Mutex::new(stops);
    assert!(ui.stop.set(Arc::new(move || _ = stops.lock().unwrap().send(()))).is_ok());
    let (ready, is_ready) = mpsc::channel();
    { let ui = ui.clone(); std::thread::spawn(move || ui.run(move |has_key| ready.send(has_key).unwrap())) };
    assert!(is_ready.recv_timeout(LIMIT).unwrap(), "Ctrl+Alt+Esc is free");
    let question = Question::Use { agent: "Claude Code".into(), app: "Notes".into(), id: "notes".into(), level: Level::Control, reason: "To try".into(), for_all: true };
    let is_gone = Arc::new(AtomicBool::new(false));
    let ask = || {
        let (ui, question, is_gone) = (ui.clone(), question.clone(), is_gone.clone());
        std::thread::spawn(move || ui.ask(&question, &|| is_gone.load(Ordering::SeqCst)))
    };
    // SAFETY: takes nothing.
    let in_front = || unsafe { GetForegroundWindow() }.0 as usize;

    let before = in_front();
    let asked = ask();
    wait_for("the card", || on_card("Allow").is_some());
    let is_covered = || {
        let number = on_windows(|w| w.card.unwrap().0 as usize as u32);
        let windows: Vec<_> = top_windows().into_iter().map(|w| w.shown).collect();
        covering(&windows, number, std::process::id().cast_signed(), |_| false)
    };
    wait_for("a card in plain view", || is_covered().is_none());
    assert_eq!(in_front(), before, "it does not take the keyboard");
    // Long after the second in plain view, so only the kind of the press counts.
    std::thread::sleep(SETTLES * 2);

    // Each kind of press on its own card text: the hint is taken away before the next one.
    let real_device = tr("computer.card.real_device");
    let refused = |what: &str, press: &dyn Fn(isize, (i32, i32))| {
        on_windows(|w| set_text(w.hint.unwrap(), ""));
        let (number, at) = on_card("Allow").expect("the card is still there");
        press(number, at);
        wait_for(what, || on_card(real_device).is_some());
        assert!(!asked.is_finished(), "{what} said yes\n{}", state());
    };
    let window = |number: isize| HWND(number as *mut std::ffi::c_void);
    refused("a click of a program", &|_, at| click(at));
    refused("the message of a click", &|number, _| {
        // SAFETY: messages with plain numbers to a window of this process.
        unsafe {
            PostMessageW(Some(window(number)), WM_LBUTTONDOWN, WPARAM(1), LPARAM(0x0005_0005)).unwrap();
            PostMessageW(Some(window(number)), WM_LBUTTONUP, WPARAM(0), LPARAM(0x0005_0005)).unwrap();
        }
    });
    refused("the message of a press", &|number, _| {
        // SAFETY: as above.
        unsafe { SendMessageW(window(number), BM_CLICK, None, None) };
    });
    refused("the word of a press", &|number, _| {
        // SAFETY: as above.
        unsafe { SendMessageW(GetParent(window(number)).unwrap(), WM_COMMAND, Some(WPARAM(GetDlgCtrlID(window(number)) as usize)), Some(LPARAM(number))) };
    });
    refused("a press by accessibility", &|number, _| {
        // SAFETY: plain COM calls in the apartment this process keeps.
        unsafe {
            CoIncrementMTAUsage().unwrap();
            let automation: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).unwrap();
            let button = automation.ElementFromHandle(window(number)).unwrap();
            let press: IUIAutomationInvokePattern = button.GetCurrentPatternAs(UIA_InvokePatternId).unwrap();
            press.Invoke().unwrap();
        }
    });

    // Another program changes the card.
    let watched = on_windows(|w| w.watched.clone().unwrap());
    let card = watched.shown.get().unwrap();
    let as_shown = || parts(window(card.window), card.hint) == card.parts;
    assert!(as_shown() && watched.covered_by().is_none());
    // SAFETY: windows of this process, asked from another thread as another program would.
    unsafe {
        for part in &card.parts {
            _ = SetWindowTextW(window(part.number), w!("Nothing to see"));
        }
        assert!(as_shown(), "no text changes");
        _ = SetWindowPos(window(card.window), None, 5, 5, 50, 50, SWP_NOACTIVATE | SWP_NOZORDER);
        assert!(as_shown(), "it stays where it is");
        // Around the message that asks for the place.
        SetWindowPos(window(card.window), None, 5, 5, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE | SWP_NOSENDCHANGING).unwrap();
        assert_eq!(watched.covered_by(), Some(0), "elsewhere it does not count");
        let [left, top, ..] = card.parts[0].frame;
        SetWindowPos(window(card.window), None, left, top, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE | SWP_NOSENDCHANGING).unwrap();
        assert!(as_shown() && watched.covered_by().is_none());
        // Almost clear: there, in front, and not to be seen.
        let style = GetWindowLongPtrW(window(card.window), GWL_EXSTYLE);
        SetWindowLongPtrW(window(card.window), GWL_EXSTYLE, style | WS_EX_LAYERED.0 as isize);
        SetLayeredWindowAttributes(window(card.window), COLORREF(0), 1, LWA_ALPHA).unwrap();
        assert_eq!(watched.covered_by(), Some(0), "a clear card does not count");
        SetWindowLongPtrW(window(card.window), GWL_EXSTYLE, style);
        assert!(as_shown() && watched.covered_by().is_none());
        // Cut away.
        SetWindowRgn(window(card.window), Some(CreateRectRgn(0, 0, 9, 9)), true);
        assert_eq!(watched.covered_by(), Some(0), "a cut card does not count");
        SetWindowRgn(window(card.window), None, true);
        assert!(as_shown() && watched.covered_by().is_none());
        assert!(!lock(&watched.settled).takes(Instant::now()), "and its time starts again");
    }

    // A window of another program over the card.
    let (_, (x, y)) = on_card("Allow").unwrap();
    let mut over = Command::new(std::env::current_exe().unwrap())
        .args(["computer::win_ui::tests::the_cover", "--exact", "--ignored"])
        .env("COZZLE_TEST_COVER", format!("{x} {y}"))
        .spawn()
        .unwrap();
    wait_for("a covered card", || is_covered() == Some(over.id().cast_signed()));
    over.kill().unwrap();
    over.wait().unwrap();
    wait_for("a card in plain view again", || is_covered().is_none());

    // Saying no needs no real device.
    click(on_card("Don't Allow").unwrap().1);
    assert_eq!(asked.join().unwrap(), Said::No);
    wait_for("no card", || on_windows(|w| w.card.is_none()));

    // What the person does says yes. First the click, which counts only after the pointer rested there.
    IS_PERSON.store(true, Ordering::SeqCst);
    let point = |(x, y): (i32, i32)| {
        // SAFETY: plain numbers.
        unsafe { SetCursorPos(x, y) }.unwrap();
    };
    let asked = ask();
    wait_for("the card to click", || on_card("Allow").is_some() && is_covered().is_none());
    point((1, 1));
    std::thread::sleep(SETTLES * 2);
    click(on_card("Allow").unwrap().1);
    wait_for("the word about the pointer", || on_card(tr("computer.card.pointer")).is_some());
    assert!(!asked.is_finished(), "the pointer just came");
    std::thread::sleep(SETTLES * 2);
    click(on_card("Allow").unwrap().1);
    wait_for("a yes by a click", || asked.is_finished());
    assert_eq!(asked.join().unwrap(), Said::Yes, "a click");
    wait_for("no card after the click", || on_windows(|w| w.card.is_none()));

    // Then the keyboard: a click into the card, Tab to the button, a while there, and the space bar.
    let asked = ask();
    wait_for("the card to type in", || on_card("Allow").is_some() && is_covered().is_none());
    let (_, title) = on_windows(|w| controls(w.card.unwrap()).into_iter().next().map(|(text, _, at)| (text, at))).unwrap();
    click(title);
    let has_keyboard = || on_windows(|w| {
        // SAFETY: takes nothing.
        let focus = unsafe { GetFocus() }.0 as isize;
        w.card.and_then(|card| controls(card).into_iter().find(|(_, number, _)| *number == focus)).map(|(text, ..)| text)
    });
    press_keys(&[VK_TAB]);
    wait_for("the keyboard on the button that says no", || has_keyboard().as_deref() == Some("Don't Allow"));
    press_keys(&[VK_TAB]);
    wait_for("the keyboard on the button that says yes", || has_keyboard().as_deref() == Some("Allow"));
    press_keys(&[VK_SPACE]);
    wait_for("the word about the time", || on_card(tr("computer.set.too_early")).is_some());
    assert!(!asked.is_finished(), "the keyboard just came");
    std::thread::sleep(SETTLES * 2);
    press_keys(&[VK_SPACE]);
    wait_for("a yes by a key", || asked.is_finished());
    assert_eq!(asked.join().unwrap(), Said::Yes, "a key");
    wait_for("no card after the key", || on_windows(|w| w.card.is_none()));
    IS_PERSON.store(false, Ordering::SeqCst);

    let asked = ask();
    wait_for("the next card", || on_card("Allow").is_some());
    is_gone.store(true, Ordering::SeqCst);
    assert_eq!(asked.join().unwrap(), Said::Nothing);

    ui.show_sign("Claude Code", "Notes", Level::Control);
    assert!(on_sign("Claude Code is using Notes").unwrap().0.contains("without asking"));
    let stop = on_sign("Stop").unwrap();
    assert!(stop.0.contains("Ctrl+Alt+Esc"));
    let front = in_front();
    click(stop.1);
    stopped.recv_timeout(LIMIT).unwrap_or_else(|_| panic!("the button stops\n{}", state()));
    press_keys(&[VK_CONTROL, VK_MENU, VK_ESCAPE]);
    stopped.recv_timeout(LIMIT).unwrap_or_else(|_| panic!("the key stops\n{}", state()));
    let is_own = |window: usize| top_windows().iter().any(|w| w.hwnd.0 as usize == window && w.shown.pid == std::process::id().cast_signed());
    assert!(in_front() == front || !is_own(in_front()), "a press on the sign takes nothing either\n{}", state());

    ui.show_request("Claude Code", "Pick a file");
    wait_for("the request", || on_sign("Pick a file").is_some());
    click(on_sign("Done").unwrap().1);
    wait_for("the answer", || ui.request_answer() == Some(true));
    ui.hide_request();
    wait_for("no request", || on_sign("Pick a file").is_none());
    assert_eq!(on_windows(|w| w.actions.len()), 1, "only Stop is left");
}
