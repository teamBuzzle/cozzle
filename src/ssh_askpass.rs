//! The `cozzle-cli` side of saved SSH logins (see `ssh_auth` in the app for the rules).
//!
//! Three hidden jobs, told apart by the environment the app set:
//! - askpass: ssh calls it with a prompt. The app's answer goes to ssh through the pipe ssh reads;
//!   every other prompt is asked in the terminal, as ssh itself would;
//! - host key: ssh calls it (`KnownHostsCommand`) with the server's key, which it passes on.
//! - signed in: ssh runs it (`LocalCommand`) once the server let the user in.
//!
//! When the app is gone, prompts are asked in the terminal.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::process::ExitCode;

use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::pty_proto::UnixStream;

// The names `ssh_auth` uses; that module is the app's.
const GRANT: &str = "COZZLE_SSH_GRANT";
const SOCKET: &str = "COZZLE_SSH_SOCKET";
const STEP: &str = "COZZLE_SSH_STEP";
const HIDDEN: &str = "COZZLE_SSH_HIDDEN";
const MAX_ANSWER: u64 = 64 * 1024;

/// Runs one of the hidden jobs, if this call is one.
pub fn dispatch(args: &[String]) -> Option<ExitCode> {
    let step = std::env::var(STEP).unwrap_or_default();
    match (args.first().map(String::as_str), step.as_str()) {
        (Some("ssh-hostkey"), _) => Some(host_key(&args[1..])),
        (Some("ssh-signed-in"), _) => {
            request(json!({ "op": "signed-in" }));
            Some(ExitCode::SUCCESS)
        }
        (prompt, "askpass") => Some(askpass(prompt.unwrap_or_default())),
        _ => None,
    }
}

/// One request to the app. None when it is gone or refuses to talk.
fn request(mut body: Value) -> Option<Value> {
    body["grant"] = json!(std::env::var(GRANT).ok()?);
    let mut stream = UnixStream::connect(std::env::var_os(SOCKET)?).ok()?;
    stream.write_all(format!("{body}\n").as_bytes()).ok()?;
    let mut line = Zeroizing::new(String::new());
    BufReader::new(stream).take(MAX_ANSWER).read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

/// `ssh-hostkey <reason> <type> <key> <fingerprint>`. A failure ends the connection, so only a key the
/// app refuses fails; ssh still checks the key itself either way.
fn host_key(args: &[String]) -> ExitCode {
    let word = |i: usize| args.get(i).map_or("", String::as_str);
    let answer = request(json!({
        "op": "hostkey",
        "reason": word(0),
        "type": word(1),
        "key": word(2),
        "fingerprint": word(3),
    }))
    .unwrap_or_default();
    if answer["deny"] != true {
        return ExitCode::SUCCESS;
    }
    if let Some(note) = answer["note"].as_str()
        && !terminal::say(&format!("cozzle: {note}\r\n"))
    {
        eprintln!("cozzle: {note}");
    }
    ExitCode::FAILURE
}

fn askpass(prompt: &str) -> ExitCode {
    // ssh only tells something, such as "touch your security key"; there is nothing to answer.
    if std::env::var("SSH_ASKPASS_PROMPT").is_ok_and(|h| h == "none") {
        terminal::say(&format!("{prompt}\r\n"));
        return ExitCode::SUCCESS;
    }
    // ssh reads the answer from a pipe. On a terminal it would show, so nothing is asked then.
    let mut answer = if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        Value::Null
    } else {
        request(json!({ "op": "prompt", "text": prompt })).unwrap_or_default()
    };
    if let Some(Value::String(text)) = answer.get_mut("answer") {
        let mut text = Zeroizing::new(std::mem::take(text));
        text.push('\n');
        return match write_out(text.as_bytes()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    // Nobody sees the terminal of a background connection, and a question there would wait for ever.
    if std::env::var_os(HIDDEN).is_some_and(|v| !v.is_empty()) {
        return ExitCode::FAILURE;
    }
    match ask_in_terminal(prompt, answer["note"].as_str()) {
        Some(line) if write_out(line.as_bytes()).is_ok() => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

/// Straight to the pipe: `std::io::stdout` would keep a copy in its buffer.
fn write_out(bytes: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    // SAFETY: stdout stays open; ManuallyDrop keeps it from being closed here.
    let out = unsafe { std::os::fd::FromRawFd::from_raw_fd(libc::STDOUT_FILENO) };
    #[cfg(windows)]
    let out = {
        use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _};
        // SAFETY: as above.
        unsafe { std::fs::File::from_raw_handle(std::io::stdout().as_raw_handle()) }
    };
    let mut out: std::mem::ManuallyDrop<std::fs::File> = std::mem::ManuallyDrop::new(out);
    out.write_all(bytes)
}

/// Asks in the terminal, hiding what is typed unless ssh asks a yes/no question.
fn ask_in_terminal(prompt: &str, note: Option<&str>) -> Option<Zeroizing<String>> {
    if let Some(note) = note {
        terminal::say(&format!("cozzle: {note}\r\n"));
    }
    let echo = prompt.contains("yes/no") || prompt.starts_with("Please type 'yes'");
    terminal::ask(prompt, echo)
}

#[cfg(windows)]
mod terminal {
    use std::io::{IsTerminal as _, Write as _};
    use std::os::windows::io::AsRawHandle as _;

    use windows_sys::Win32::System::Console::{ENABLE_ECHO_INPUT, GetConsoleMode, ReadConsoleW, SetConsoleMode};
    use zeroize::Zeroizing;

    /// ssh leaves its console to the helper as standard error, and only its output is a pipe. Says
    /// whether there is one.
    pub fn say(text: &str) -> bool {
        let mut err = std::io::stderr();
        err.is_terminal() && err.write_all(text.as_bytes()).and_then(|()| err.flush()).is_ok()
    }

    pub fn ask(prompt: &str, echo: bool) -> Option<Zeroizing<String>> {
        let input = std::io::stdin();
        if !input.is_terminal() || !say(prompt) {
            return None;
        }
        let console = input.as_raw_handle();
        let mut mode = 0;
        // UTF-16, with the line end.
        let mut typed = Zeroizing::new(vec![0u16; 1024]);
        let mut len = 0;
        // SAFETY: an open console, room for its mode, and a buffer as long as the call is told. The line
        // is read by the console itself, so no copy stays in a buffer of the standard library.
        let read = unsafe {
            if GetConsoleMode(console, &raw mut mode) == 0 {
                return None;
            }
            if !echo {
                SetConsoleMode(console, mode & !ENABLE_ECHO_INPUT);
            }
            let room = typed.len() as u32;
            let read = ReadConsoleW(console, typed.as_mut_ptr().cast(), room, &raw mut len, std::ptr::null());
            SetConsoleMode(console, mode);
            read
        };
        if !echo {
            say("\r\n");
        }
        let mut text = Zeroizing::new(String::from_utf16(typed.get(..len as usize)?).ok()?);
        // Closed input is no answer.
        if read == 0 || !text.ends_with('\n') {
            return None;
        }
        let end = text.trim_end_matches(['\r', '\n']).len();
        text.truncate(end);
        text.push('\n');
        Some(text)
    }
}

#[cfg(unix)]
mod terminal {
    use std::io::{Read as _, Write as _};
    use std::os::fd::AsRawFd as _;

    use zeroize::{Zeroize as _, Zeroizing};

    fn tty() -> Option<std::fs::File> {
        std::fs::OpenOptions::new().read(true).write(true).open("/dev/tty").ok()
    }

    /// Says whether there is a terminal.
    pub fn say(text: &str) -> bool {
        tty().is_some_and(|mut tty| tty.write_all(text.as_bytes()).is_ok())
    }

    /// The terminal's settings to put back if the user interrupts a prompt.
    static SAVED: std::sync::OnceLock<(i32, libc::termios)> = std::sync::OnceLock::new();

    extern "C" fn restore_and_quit(_: libc::c_int) {
        if let Some((fd, saved)) = SAVED.get() {
            // SAFETY: both calls are async-signal-safe, and `saved` is never changed.
            unsafe {
                libc::tcsetattr(*fd, libc::TCSAFLUSH, saved);
                libc::_exit(1);
            }
        }
    }

    pub fn ask(prompt: &str, echo: bool) -> Option<Zeroizing<String>> {
        let mut tty = tty()?;
        write!(tty, "{prompt}").ok()?;
        let fd = tty.as_raw_fd();
        // SAFETY: an open terminal and a termios of its own; the handler only restores and exits.
        let saved = unsafe {
            let mut saved: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(fd, &mut saved) != 0 {
                return None;
            }
            let _ = SAVED.set((fd, saved));
            for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
                libc::signal(signal, restore_and_quit as *const () as libc::sighandler_t);
            }
            if !echo {
                let mut hidden = saved;
                hidden.c_lflag &= !libc::ECHO;
                libc::tcsetattr(fd, libc::TCSAFLUSH, &hidden);
            }
            saved
        };
        let mut line = Zeroizing::new(Vec::with_capacity(1024));
        let mut byte = [0u8; 1];
        let mut ended = false;
        while line.len() < 1023 {
            match tty.read(&mut byte) {
                Ok(1) if byte[0] == b'\n' => {
                    ended = true;
                    break;
                }
                Ok(1) => line.push(byte[0]),
                _ => break,
            }
        }
        byte.zeroize();
        // SAFETY: as above.
        unsafe { libc::tcsetattr(fd, libc::TCSAFLUSH, &saved) };
        if !echo {
            let _ = write!(tty, "\r\n");
        }
        // Closed input is no answer.
        if !ended {
            return None;
        }
        line.push(b'\n');
        let text = std::str::from_utf8(&line).ok()?;
        Some(Zeroizing::new(text.to_owned()))
    }
}
