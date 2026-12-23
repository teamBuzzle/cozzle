//! Whether gpui is at work with the app. The system can call into it even then: from a message loop that a system call
//! runs, or from the middle of a call that changes the window. Such a call has to wait.

use std::cell::RefCell;

use gpui_kit::{App, AppContext as _, AsyncApp, Empty, WindowHandle, WindowId};

thread_local! {
    static APP: RefCell<Option<AsyncApp>> = const { RefCell::new(None) };
}

/// Call once on the main thread, before the first window opens.
pub fn install(cx: &App) {
    APP.set(Some(cx.to_async()));
}

/// Why gpui cannot change a window of the app now. None when it can.
#[cfg(target_os = "macos")]
pub fn window_error() -> Option<String> {
    if is_borrowed() {
        return Some("at work with the app".into());
    }
    let mut app = APP.with_borrow(Clone::clone)?;
    let windows = app.update(|cx| cx.windows());
    windows.into_iter().find_map(|window| app.update_window(window, |_, _, _| ()).err()).map(|error| error.to_string())
}

pub fn is_borrowed() -> bool {
    // A copy, because the update below also finishes the app's waiting work, and the system may call in here from that.
    let Some(mut app) = APP.with_borrow(Clone::clone) else { return false };
    // gpui has no question for this. Updating a window reports a borrowed app as an error, and no
    // window has this id, so nothing is updated.
    let no_window = WindowHandle::<Empty>::new(WindowId::from(u64::MAX)).into();
    app.update_window(no_window, |_, _, _| ()).is_err_and(|error| error.is::<std::cell::BorrowMutError>())
}
