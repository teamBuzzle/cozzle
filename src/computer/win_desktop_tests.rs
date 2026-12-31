//! UI Automation against a small app of our own and against Notepad. They need a desktop and change what is on it, so
//! they run only when asked (.github/workflows/computer-windows.yml).

use std::os::windows::process::CommandExt as _;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::LRESULT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

use super::*;

const TITLE: &str = "cozzle test app";

#[test]
fn menu_names_lose_their_shortcut_and_their_mark() {
    for (text, name) in [("&File", "File"), ("Save &As...\tCtrl+Shift+S", "Save As..."), ("Black && White", "Black & White"), ("", "")] {
        assert_eq!(menu_name(text), name);
    }
}

/// A menu and a window need no desktop that somebody sees.
#[test]
fn an_entry_that_changed_is_another_one() {
    // SAFETY: a window that is never shown, with a menu of this thread.
    unsafe {
        let menu = CreateMenu().unwrap();
        AppendMenuW(menu, MF_STRING, 20, w!("&Save")).unwrap();
        AppendMenuW(menu, MF_SEPARATOR, 0, None).unwrap();
        AppendMenuW(menu, MF_STRING, 21, w!("Delete")).unwrap();
        let window = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WS_OVERLAPPED, 0, 0, 10, 10, None, None, None, None).unwrap();
        let pid = std::process::id().cast_signed();
        let app = App { pid, started: 0, id: String::new(), name: String::new(), traits: super::super::rules::Traits::default() };
        let read = |at| MenuEntry::read(window, menu, at);
        assert!(read(1).is_none() && read(9).is_none(), "a line, and nothing");
        let save = read(0).unwrap();
        assert_eq!((save.name.as_str(), save.command, save.is_disabled), ("Save", 20, false));
        assert!(save.is_there(&app) && !save.is_there(&App { pid: pid + 1, ..app.clone() }));
        type Change = fn(HMENU);
        let changes: [(&str, Change); 4] = [
            ("another name", |m| ModifyMenuW(m, 0, MF_BYPOSITION | MF_STRING, 20, w!("Delete all")).unwrap()),
            ("another command", |m| ModifyMenuW(m, 0, MF_BYPOSITION | MF_STRING, 21, w!("&Save")).unwrap()),
            ("disabled", |m| { _ = EnableMenuItem(m, 0, MF_BYPOSITION | MF_GRAYED) }),
            ("gone", |m| DeleteMenu(m, 0, MF_BYPOSITION).unwrap()),
        ];
        for (what, change) in changes {
            change(menu);
            assert!(!save.is_there(&app), "{what}");
            if what != "gone" {
                _ = EnableMenuItem(menu, 0, MF_BYPOSITION | MF_ENABLED);
                ModifyMenuW(menu, 0, MF_BYPOSITION | MF_STRING, 20, w!("&Save")).unwrap();
                assert!(save.is_there(&app), "as before {what}");
            }
        }
        DestroyMenu(menu).unwrap();
        DestroyWindow(window).unwrap();
    }
}

#[test]
fn an_unknown_kind_is_a_group() {
    assert_eq!(role_of(UIA_ButtonControlTypeId), ("button", true));
    assert_eq!(role_of(UIA_CONTROLTYPE_ID(1)), ("group", false));
}

unsafe extern "system" fn handle(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: calls of a window procedure with the window it was called for.
    unsafe {
        match message {
            WM_COMMAND => {
                let what = match wparam.0 & 0xffff {
                    1 => "pressed",
                    23 => {
                        // The question holds this window up until it is answered.
                        MessageBoxW(Some(hwnd), w!("Really?"), w!("cozzle question"), MB_OKCANCEL);
                        return LRESULT(0);
                    }
                    20 => "chose Save",
                    21 => "chose Send",
                    _ => return LRESULT(0),
                };
                _ = SetWindowTextW(hwnd, &HSTRING::from(format!("{TITLE}: {what}")));
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
}

/// Not a test of its own: the app the others look at, in a process of its own.
#[test]
#[ignore = "started by the tests below"]
fn the_app() {
    if std::env::var_os("COZZLE_TEST_APP").is_none() {
        return;
    }
    // SAFETY: makes one window with plain controls and runs its messages until the process is ended.
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(handle), lpszClassName: w!("CozzleTestApp"), ..Default::default() };
        assert_ne!(RegisterClassW(&raw const class), 0);
        let (bar, file, more) = (CreateMenu().unwrap(), CreatePopupMenu().unwrap(), CreatePopupMenu().unwrap());
        AppendMenuW(file, MF_STRING, 20, w!("&Save\tCtrl+S")).unwrap();
        AppendMenuW(file, MF_STRING | MF_GRAYED, 22, w!("Print")).unwrap();
        AppendMenuW(file, MF_STRING, 23, w!("Ask")).unwrap();
        AppendMenuW(more, MF_STRING, 21, w!("Everyone")).unwrap();
        AppendMenuW(file, MF_POPUP, more.0 as usize, w!("Send to")).unwrap();
        AppendMenuW(bar, MF_POPUP, file.0 as usize, w!("&File")).unwrap();
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("CozzleTestApp"), &HSTRING::from(TITLE), WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            100, 100, 500, 400, None, Some(bar), None, None,
        )
        .unwrap();
        let control = |class: &str, text: &str, style: u32, id: usize, y: i32| {
            let style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(style);
            CreateWindowExW(WINDOW_EX_STYLE(0), &HSTRING::from(class), &HSTRING::from(text), style, 20, y, 300, 30, Some(window), Some(HMENU(id as *mut c_void)), None, None).unwrap()
        };
        control("BUTTON", "Press me", 0, 1, 20);
        control("EDIT", "first", ES_AUTOHSCROLL as u32, 2, 60);
        control("EDIT", "not-for-agents", ES_PASSWORD as u32, 3, 100);
        control("BUTTON", "Bold", BS_AUTOCHECKBOX as u32, 4, 140);
        control("BUTTON", "", 0, 5, 180);
        let mut message = MSG::default();
        while GetMessageW(&raw mut message, None, 0, 0).as_bool() {
            _ = TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
}

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

fn until<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < end, "{what}; windows: {:?}", top_windows());
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn app_of(child: &Child) -> App {
    let pid = child.id().cast_signed();
    until("the app shows no window", || top_windows().iter().any(|w| w.shown.pid == pid && !w.title.is_empty()).then_some(()));
    win_identity::identify(pid).expect("runs")
}

/// Every key press, click and movement on the desktop, made up or not.
static INPUTS: AtomicU32 = AtomicU32::new(0);

/// Counts them from now on.
fn watch_input() {
    unsafe extern "system" fn count(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        INPUTS.fetch_add(1, Ordering::SeqCst);
        // SAFETY: passes on what the hook was given.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }
    let (ready, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY: a hook of this thread, which runs its messages for as long as the test lives.
        unsafe {
            SetWindowsHookExW(WH_MOUSE_LL, Some(count), None, 0).unwrap();
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(count), None, 0).unwrap();
            ready.send(()).unwrap();
            let mut message = MSG::default();
            while GetMessageW(&raw mut message, None, 0, 0).as_bool() {}
        }
    });
    wait.recv().unwrap();
}

fn node_named(desktop: &mut WinDesktop, app: &App, name: &str, role: &str) -> Node {
    let tree = desktop.tree(app, 3_000);
    let found = tree.nodes.iter().find(|n| n.name == name && n.role == role).cloned();
    found.unwrap_or_else(|| panic!("no {role} {name:?} in {:#?}", tree.nodes))
}

#[test]
#[ignore = "needs a desktop"]
fn an_app_is_read_and_used_without_any_input() {
    let me = std::env::current_exe().unwrap();
    let app = Command::new(me).args(["computer::win_desktop::tests::the_app", "--exact", "--ignored"]).env("COZZLE_TEST_APP", "1").spawn();
    let app = Running(app.unwrap());
    let app = app_of(&app.0);
    assert!(!app.traits.is_identified, "nobody signed it");
    let mut desktop = WinDesktop::new(None).unwrap();
    let front = unsafe { GetForegroundWindow() };
    watch_input();

    let tree = desktop.tree(&app, 3_000);
    assert!(tree.is_whole, "{:#?}", tree.nodes);
    let secret: Vec<&Node> = tree.nodes.iter().filter(|n| n.is_secret).collect();
    assert_eq!(secret.len(), 1, "{:#?}", tree.nodes);
    assert!(secret[0].value.is_none() && !format!("{:?}", tree.nodes).contains("not-for-agents"));
    let title = |desktop: &WinDesktop| desktop.windows(&app).first().map(|w| w.title.clone()).unwrap_or_default();

    let button = node_named(&mut desktop, &app, "Press me", "button");
    assert!(button.actions.contains(&"AXPress".to_owned()) && !button.is_disabled && button.frame.is_some());
    desktop.perform(&app, button.id, "AXPress").unwrap();
    until("the button did nothing", || (title(&desktop) == format!("{TITLE}: pressed")).then_some(()));
    assert_eq!(desktop.node(&app, button.id).map(|n| (n.id, n.name)), Some((button.id, "Press me".into())), "keeps its number");

    let field = tree.nodes.iter().find(|n| n.is_editable && !n.is_secret).cloned().expect("a field");
    assert_eq!(field.value.as_deref(), Some("first"));
    desktop.set_text(&app, field.id, "한글 text").unwrap();
    desktop.insert_text(&app, field.id, " more").unwrap();
    assert_eq!(desktop.node(&app, field.id).and_then(|n| n.value).as_deref(), Some("한글 text more"));
    desktop.focus(&app, field.id).unwrap();
    assert!(desktop.node(&app, field.id).is_some_and(|n| n.is_focused));

    let bold = node_named(&mut desktop, &app, "Bold", "checkbox");
    assert_eq!(bold.checked, Some(false));
    desktop.perform(&app, bold.id, "AXPress").unwrap();
    assert_eq!(desktop.node(&app, bold.id).and_then(|n| n.checked), Some(true));

    let menus = desktop.menus(&app);
    assert_eq!(menus.len(), 1);
    let file = &menus[0];
    assert_eq!((file.name.as_str(), file.has_menu), ("File", true));
    let names: Vec<(&str, bool, bool)> = file.items.iter().map(|e| (e.name.as_str(), e.is_disabled, e.has_menu)).collect();
    assert_eq!(names, [("Save", false, false), ("Print", true, false), ("Ask", false, false), ("Send to", false, true)]);
    assert_eq!(file.items[3].items[0].name, "Everyone");
    desktop.perform(&app, file.items[0].id, "AXPress").unwrap();
    until("the menu did nothing", || (title(&desktop) == format!("{TITLE}: chose Save")).then_some(()));

    let nameless = tree.nodes.iter().find(|n| n.role == "button" && n.name.is_empty()).expect("the button without a name");
    assert!(nameless.hints.is_empty() && nameless.ids == ["5"], "its number is no name: {nameless:?}");
    assert!(!button.in_dialog && desktop.node(&app, button.id).is_some_and(|n| !n.in_dialog));
    desktop.perform(&app, file.items[2].id, "AXPress").unwrap();
    let ok = until("no question came up", || desktop.tree(&app, 3_000).nodes.into_iter().find(|n| n.role == "button" && n.name == "OK"));
    assert!(ok.in_dialog && desktop.node(&app, ok.id).is_some_and(|n| n.in_dialog));
    desktop.perform(&app, ok.id, "AXPress").unwrap();
    until("the question stays", || desktop.node(&app, ok.id).is_none().then_some(()));

    // Long enough for an input that Windows would have made up to arrive.
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(INPUTS.load(Ordering::SeqCst), 0, "Windows made up input for one of the actions");
    assert_eq!(unsafe { GetForegroundWindow() }, front, "the person keeps their window and keyboard");

    // The counter works.
    let mouse = MOUSEINPUT { dx: 1, dy: 1, dwFlags: MOUSEEVENTF_MOVE, ..Default::default() };
    let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: mouse } };
    unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
    until("the hook sees no input", || (INPUTS.load(Ordering::SeqCst) > 0).then_some(()));
}

#[test]
#[ignore = "needs a desktop"]
fn an_app_of_windows_is_identified_and_passes_the_rules() {
    use super::super::rules::{Level, Refusal, check};
    let child = Running(Command::new("notepad.exe").spawn().unwrap());
    let app = app_of(&child.0);
    assert!(app.traits.is_identified && !app.traits.is_browser && !app.traits.runs_scripts, "{app:?}");
    assert_eq!(check(&app, Level::Control), Ok(()), "{app:?}");
    let mut desktop = WinDesktop::new(None).unwrap();
    assert!(!desktop.is_away(), "the session of the runner is in use");
    assert!(desktop.is_same(&app));
    let found = desktop.find("notepad").unwrap_or_else(|why| panic!("{why}; {app:?}"));
    assert_eq!(found.pid, app.pid);
    let tree = desktop.tree(&app, 3_000);
    let field = tree.nodes.iter().find(|n| n.is_editable).cloned().unwrap_or_else(|| panic!("{:#?}", tree.nodes));
    desktop.set_text(&app, field.id, "from cozzle").unwrap();
    assert_eq!(desktop.node(&app, field.id).and_then(|n| n.value).as_deref(), Some("from cozzle"));
    assert!(desktop.menus(&app).iter().any(|e| !e.items.is_empty()), "a classic menu");
    drop(child);
    until("it still counts as running", || (!desktop.is_same(&app)).then_some(()));
    assert!(desktop.node(&app, field.id).is_none());

    // A console, which can run anything.
    // Started by the classic console itself, because another terminal can be the one that shows consoles here.
    let _running = Running(Command::new("conhost.exe").args(["cmd.exe", "/c", "title cozzle-console & pause"]).creation_flags(0x10).spawn().unwrap());
    let is_console = |w: &TopWindow| w.title.contains("cozzle-console") && w.class == "ConsoleWindowClass";
    let pid = until("no console came up", || top_windows().iter().find(|w| is_console(w)).map(|w| w.shown.pid));
    let console = win_identity::identify(pid).expect("runs");
    assert_eq!(check(&console, Level::See), Err(Refusal::Never), "{console:?}");
}
