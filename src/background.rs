//! Child processes that run behind the app.

use std::ffi::OsStr;
use std::process::Command;

/// A command for a child the user is not meant to see. On Windows a console program started by a
/// windowed app opens a console window that takes the keyboard focus, so it gets a hidden console
/// instead, which its own children share.
///
/// clippy.toml bans `Command::new` elsewhere. Code that must not hide the console says so with an
/// `allow` and its reason.
#[allow(clippy::disallowed_methods)]
pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[cfg(test)]
    MADE.with_borrow_mut(|made| made.push(program.as_ref().to_owned()));
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
        // Nobody can answer a question ssh asks on a hidden console, so git would wait for ever. This
        // makes ssh ask through the user's SSH_ASKPASS program, or fail with a message without one.
        if std::env::var_os("SSH_ASKPASS_REQUIRE").is_none() {
            command.env("SSH_ASKPASS_REQUIRE", "force");
        }
    }
    command
}

#[cfg(test)]
thread_local! {
    static MADE: std::cell::RefCell<Vec<std::ffi::OsString>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What `work` gives, and the programs it is about to run itself. For what runs on the thread that draws the window:
/// a test runs background work on that thread too, but only once `work` is done.
#[cfg(test)]
#[allow(dead_code)] // the CLI, which shares this module, draws no window
pub fn programs_of<R>(work: impl FnOnce() -> R) -> (R, Vec<std::ffi::OsString>) {
    MADE.take();
    let out = work();
    (out, MADE.take())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt as _;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleWindow() -> *mut std::ffi::c_void;
        fn GetConsoleCP() -> u32;
    }

    const REPORT: &str = "COZZLE_TEST_CONSOLE_REPORT";

    /// Runs this test again in a child, which reports on its own console.
    fn report(mut command: Command) -> String {
        let out = command
            .args(["--exact", "background::tests::a_background_child_has_no_console_window", "--nocapture"])
            .env(REPORT, "1")
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[test]
    fn a_background_child_has_no_console_window() {
        if std::env::var_os(REPORT).is_some() {
            // SAFETY: both only read the state of this process's console.
            let (window, console) = unsafe { (!GetConsoleWindow().is_null(), GetConsoleCP() != 0) };
            println!("window={window} console={console}");
            return;
        }
        let exe = std::env::current_exe().unwrap();
        let hidden = report(super::command(&exe));
        // It does have a console, so a console program it starts does not open a window either.
        assert!(hidden.contains("window=false console=true"), "{hidden}");

        // The check can tell the difference: a child with a console of its own has a window.
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        let mut shown = Command::new(&exe);
        shown.creation_flags(CREATE_NEW_CONSOLE);
        let shown = report(shown);
        assert!(shown.contains("window=true console=true"), "{shown}");
    }
}
