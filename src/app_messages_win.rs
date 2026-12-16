//! Holds gpui's own window messages back while the app is borrowed.
//!
//! Some Windows calls run a message loop until they finish. Making a WebView2 page is one, and it
//! happens while gpui draws, with the app borrowed. That loop also delivers gpui's message "a
//! foreground task is due", the task updates the app, and the second borrow ends the process
//! (`RefCell already borrowed`, 0xC0000409). Any task can be the one that is due.
//!
//! gpui takes these messages in one hidden window, so this sits in front of that window's
//! procedure: a message that would call into a borrowed app waits here and is handled, in order,
//! once the app is free. gpui-fast 0.1.19 does the same; remove this module with that update.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use gpui_kit::{App, AppContext as _, AsyncApp, Empty, WindowHandle, WindowId};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, FindWindowExW, GWLP_WNDPROC, GetWindowThreadProcessId, KillTimer, SetTimer,
    SetWindowLongPtrW, WM_POWERBROADCAST, WM_TIMER, WM_USER, WNDPROC,
};

/// gpui-fast-windows 0.1.12, `fast/class_names.rs`.
const PLATFORM_WINDOW: windows_sys::core::PCWSTR = windows_sys::core::w!("GpuiFast::PlatformWindow");

/// gpui-fast-windows 0.1.12, `events.rs`: a foreground task is due, a jump list action, the keyboard
/// layout changed, the displays changed.
const CALLS_INTO_APP: [u32; 4] = [WM_USER + 3, WM_USER + 4, WM_USER + 6, WM_USER + 10];

/// A timer, not a new post: the loop that runs while the app is borrowed would take the post at once
/// and spin. gpui sets no timer on this window.
const RETRY_TIMER: usize = 0x00C0_221E;
const RETRY_MS: u32 = 10;

thread_local! {
    static APP: RefCell<Option<AsyncApp>> = const { RefCell::new(None) };
    static GPUI_PROCEDURE: Cell<WNDPROC> = const { Cell::new(None) };
    static HELD: RefCell<VecDeque<(u32, WPARAM, LPARAM)>> = const { RefCell::new(VecDeque::new()) };
}

/// Call once on the main thread, before the first window opens.
pub fn install(cx: &App) {
    let Some(window) = platform_window() else {
        // Only after a gpui update that renamed the window; the test below fails then.
        eprintln!("cozzle: gpui's message window was not found; opening a page may end the app");
        return;
    };
    APP.set(Some(cx.to_async()));
    // SAFETY: a live window of this thread, and `procedure` has the signature of a window procedure.
    // No message arrives between the two lines: this thread would have to take it.
    unsafe {
        let gpui = SetWindowLongPtrW(window, GWLP_WNDPROC, procedure as *const () as isize);
        GPUI_PROCEDURE.set(std::mem::transmute::<isize, WNDPROC>(gpui));
    }
}

/// gpui's hidden window of this thread.
fn platform_window() -> Option<HWND> {
    let mut window = std::ptr::null_mut();
    loop {
        // SAFETY: reads window handles only; a window that is gone ends the search.
        unsafe {
            window = FindWindowExW(std::ptr::null_mut(), window, PLATFORM_WINDOW, std::ptr::null());
            if window.is_null() {
                return None;
            }
            if GetWindowThreadProcessId(window, std::ptr::null_mut()) == GetCurrentThreadId() {
                return Some(window);
            }
        }
    }
}

fn app_is_borrowed() -> bool {
    APP.with_borrow_mut(|app| {
        let Some(app) = app else { return false };
        // gpui has no question for this. Updating a window reports a borrowed app as an error, and no
        // window has this id, so nothing is updated.
        let no_window = WindowHandle::<Empty>::new(WindowId::from(u64::MAX)).into();
        app.update_window(no_window, |_, _, _| ())
            .is_err_and(|error| error.is::<std::cell::BorrowMutError>())
    })
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // With `l` set, a power message points to data that is gone later. gpui does not read those.
    let calls_into_app = CALLS_INTO_APP.contains(&message) || (message == WM_POWERBROADCAST && l == 0);
    if calls_into_app {
        if app_is_borrowed() {
            HELD.with_borrow_mut(|held| held.push_back((message, w, l)));
            // SAFETY: a live window of this thread. Setting the same timer again restarts it.
            unsafe { SetTimer(window, RETRY_TIMER, RETRY_MS, None) };
            return 0;
        }
        release(window);
    } else if message == WM_TIMER && w == RETRY_TIMER {
        release(window);
        return 0;
    }
    to_gpui(window, message, w, l)
}

/// Handles the held messages, oldest first, until the app is borrowed again.
fn release(window: HWND) {
    while !app_is_borrowed() {
        let Some((message, w, l)) = HELD.with_borrow_mut(VecDeque::pop_front) else {
            // SAFETY: a live window of this thread; without a timer this does nothing.
            unsafe { KillTimer(window, RETRY_TIMER) };
            return;
        };
        to_gpui(window, message, w, l);
    }
}

fn to_gpui(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the procedure this window had before `install`, with the arguments of a message to it.
    unsafe { CallWindowProcW(GPUI_PROCEDURE.get(), window, message, w, l) }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW};

    use super::*;

    /// What making a WebView2 page does: deliver this thread's messages until it is ready.
    fn message_loop(time: Duration) {
        let start = Instant::now();
        while start.elapsed() < time {
            // SAFETY: takes and delivers messages of this thread.
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&message);
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Real gpui with its real message loop. Without `install` the task's update ends the process.
    #[test]
    fn a_task_due_while_a_page_is_made_waits_for_the_app() {
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(60));
            eprintln!("the held task never ran");
            std::process::exit(1);
        });
        let ran = Rc::new(Cell::new(false));
        let seen = ran.clone();
        gpui_kit::application().run(move |cx| {
            install(cx);
            cx.spawn(async move |cx| {
                cx.update(|cx| {
                    ran.set(true);
                    cx.quit();
                });
            })
            .detach();
            // This callback borrows the app, as drawing does.
            message_loop(Duration::from_millis(200));
            assert!(!seen.get(), "a task ran while the app was borrowed");
        });
    }
}
