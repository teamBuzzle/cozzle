//! The helper on Linux: cozzle itself, started once more for one confirmation (`computer_link`). Its standard input is
//! the socket to cozzle. Linux gives a program no permission of its own, so the helper is a process of its own only for
//! the stop: it goes on when cozzle hangs, and nothing is left of it when it ends.
//!
//! It serves only the program it is itself. That is a hurdle and no proof: Linux has no signature to ask for. So nothing
//! that cozzle says raises what is allowed. The person confirms each app here, the administrator's grant is read here,
//! and a stop deletes that grant here.

use std::io::{BufReader, ErrorKind, IsTerminal as _};
use std::os::fd::AsFd as _;
use std::os::unix::fs::MetadataExt as _;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use super::engine::{Engine, Question, Said};
use super::linux_desktop::{LinuxDesktop, turn_on_accessibility};
use super::linux_session::{Unfit, fit, peer_pid};
use super::linux_ui::{self, LinuxUi};
use super::linux_x11::X11;
use super::serve::{Server, Ui as _};
use super::{Mode, STOP_TAKES_PERMISSION, linux_grant};

/// The first argument that makes cozzle this helper. After it come the mode, the language and cozzle's settings folder:
/// the helper is told of no home, so that no library in it reads the user's files (`computer_link`).
pub const ARG: &str = "--computer-helper";

/// Runs until the confirmation ends. Every way out ends the process.
pub fn run() {
    let mut args = std::env::args_os().skip(2);
    let mut text = || args.next().and_then(|arg| arg.into_string().ok()).unwrap_or_default();
    let (mode, language) = (text(), text());
    if let Err(why) = serve(&mode, &language, args.next().map(PathBuf::from)) {
        eprintln!("cozzle: computer use: {why}");
    }
}

fn parent() -> i32 {
    // SAFETY: takes nothing and cannot fail.
    unsafe { libc::getppid() }
}

/// Whether process `pid` runs the same program file as this one. cozzle closes itself to other programs
/// (`login_vault::harden_process`), so Linux may refuse to tell; a program that is open must be the same.
fn may_be_cozzle(pid: i32) -> bool {
    let file = |path: String| std::fs::metadata(path).map(|meta| (meta.dev(), meta.ino()));
    match (file(format!("/proc/{pid}/exe")), file("/proc/self/exe".into())) {
        (Ok(its), Ok(own)) => its == own,
        (Err(error), Ok(_)) => error.kind() == ErrorKind::PermissionDenied,
        _ => false,
    }
}

/// The socket that cozzle left as the standard input. Somebody who starts this by hand has none.
fn socket() -> Option<UnixStream> {
    let input = std::io::stdin();
    if input.is_terminal() {
        return None;
    }
    let stream = UnixStream::from(input.as_fd().try_clone_to_owned().ok()?);
    (peer_pid(&stream) == Some(parent())).then_some(stream)
}

fn serve(mode: &str, language: &str, folder: Option<PathBuf>) -> Result<(), &'static str> {
    let mode = Mode::parse(mode).filter(|mode| *mode != Mode::Off).ok_or("cozzle starts it, with a mode")?;
    crate::i18n::set(language);
    linux_grant::use_folder(folder.filter(|folder| folder.is_absolute()).ok_or("cozzle starts it, with its settings folder")?);
    let stream = socket().ok_or("cozzle starts it, with a socket")?;
    let cozzle = parent();
    if !may_be_cozzle(cozzle) {
        return Err("another program than cozzle started it");
    }
    // SAFETY: a plain call with constants. No other program of the user reads or changes this one from here on.
    unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) };
    // A cozzle that hangs must not hang the helper too.
    stream.set_write_timeout(Some(Duration::from_secs(2))).ok();
    fit().map_err(Unfit::text)?;
    let is_given = linux_grant::has(mode);
    let blocked = if mode > crate::policy::current().computer_use() {
        Some("the organization does not allow this")
    } else if !is_given {
        Some("the user has not turned this on")
    } else {
        None
    };
    linux_ui::init()?;
    let desktop = LinuxDesktop::new(blocked).map_err(|why| {
        eprintln!("cozzle: computer use: {why}");
        "the desktop cannot be used"
    })?;
    let ui = LinuxUi::new(mode == Mode::Bypass);
    let Ok((out, from)) = stream.try_clone().and_then(|out| Ok((out, stream.try_clone()?))) else { return Err("the socket failed") };
    let leave = move |has_stopped: bool| {
        if has_stopped && mode == Mode::Bypass && STOP_TAKES_PERMISSION {
            // Here and not only in cozzle, which can end at the same moment.
            linux_grant::take(mode);
        }
        std::process::exit(0);
    };
    let server = Server::new(Engine::new(desktop, mode == Mode::Bypass), Box::new(ui.clone()), Box::new(out), Box::new(leave));
    { let server = server.clone(); ui.stop.set(Arc::new(move || {
        server.end_by_person("the user pressed Stop; do not ask again, and tell them where you stopped");
    })).ok() };
    { let (server, asker) = (server.clone(), ui.clone()); ui.permit.set(Arc::new(move || permit(&server, &asker, mode))).ok() };
    let on_key = { let ui = ui.clone(); move || ui.press_stop() };
    let has_stop_key = X11::connect().is_some_and(|x11| x11.on_stop_key(on_key));
    ui.has_stop_key.store(has_stop_key, std::sync::atomic::Ordering::Relaxed);
    server.say(&hello(mode, is_given));

    { let server = server.clone(); std::thread::spawn(move || server.listen(BufReader::new(from), || parent() == cozzle)) };
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(1));
        server.tick();
    });
    gtk::main();
    Ok(())
}

fn hello(mode: Mode, is_allowed: bool) -> serde_json::Value {
    json!({ "hello": { "mode": mode.name(), "allowed": is_allowed, "pictures": false } })
}

/// Somebody pressed this mode in the settings of cozzle. A program can press there too, so the person says it once more
/// where that shows: on the card of the helper, or to the system, which asks for an administrator.
fn permit(server: &Arc<Server<LinuxDesktop>>, ui: &LinuxUi, mode: Mode) {
    let is_confirmed = mode == Mode::Bypass || ui.ask(&Question::Setting, &|| false) == Said::Yes;
    let given = if is_confirmed { linux_grant::give(mode) } else { Err("the user did not turn it on".into()) };
    match given {
        Ok(()) => {
            turn_on_accessibility();
            server.say(&hello(mode, true));
        }
        // cozzle waits for no answer then.
        Err(why) => server.end(&why),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, Write as _};
    use std::process::{Child, Command, Stdio};
    use std::time::Instant;

    use serde_json::Value;

    use super::*;

    const LIMIT: Duration = Duration::from_secs(60);
    const FOLDER: &str = "COZZLE_TEST_HELPER";

    #[test]
    fn it_serves_no_other_program() {
        assert!(may_be_cozzle(i32::try_from(std::process::id()).unwrap()));
        assert!(!may_be_cozzle(-1), "one that is gone");
        let mut other = Command::new("/usr/bin/tee").stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        // Until it runs its own program it is a copy of this one.
        let until = Instant::now() + LIMIT;
        while may_be_cozzle(other.id().cast_signed()) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        let is_taken = may_be_cozzle(other.id().cast_signed());
        other.kill().unwrap();
        other.wait().unwrap();
        assert!(!is_taken);
    }

    /// Not a test: the helper that the test below starts, so that its parent is the same program.
    #[test]
    #[ignore = "started by the test below"]
    fn as_the_helper() {
        if let Some(folder) = std::env::var_os(FOLDER) {
            serve("ask", "en", Some(folder.into())).unwrap();
        }
    }

    fn start(folder: &std::path::Path) -> (Child, UnixStream, BufReader<UnixStream>) {
        let (own, its) = UnixStream::pair().unwrap();
        own.set_read_timeout(Some(LIMIT)).unwrap();
        let name = concat!(module_path!(), "::as_the_helper").split_once("::").unwrap().1;
        let helper = Command::new("/proc/self/exe")
            .args(["--exact", name, "--ignored", "--nocapture"])
            .env(FOLDER, folder)
            .stdin(Stdio::from(std::os::fd::OwnedFd::from(its)))
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let from = BufReader::new(own.try_clone().unwrap());
        (helper, own, from)
    }

    fn read(from: &mut BufReader<UnixStream>) -> Value {
        let mut line = String::new();
        from.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or_else(|_| panic!("{line:?}"))
    }

    fn has_card() -> bool {
        let found = Command::new("xdotool").args(["search", "--onlyvisible", "--name", "^cozzle$"]).output().unwrap();
        !found.stdout.is_empty()
    }

    #[test]
    #[ignore = "needs the desktop of scripts/check-computer-linux.sh"]
    fn it_gives_nothing_that_the_person_did_not_turn_on() {
        let folder = std::env::temp_dir().join(format!("cozzle-helper-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (mut helper, mut to, mut from) = start(&folder);
        assert_eq!(read(&mut from), hello(Mode::Ask, false));
        writeln!(to, "{}", json!({ "id": 1, "op": "open", "session": "s", "agent": "A", "app": "Calculator", "level": "see", "reason": "Try" })).unwrap();
        let end = read(&mut from);
        assert!(end["event"] == "ended" && end["why"].as_str().unwrap().contains("not turned this on"), "{end}");
        helper.wait().unwrap();

        // A press in the settings only brings up the card.
        let (mut helper, mut to, mut from) = start(&folder);
        read(&mut from);
        writeln!(to, "{}", json!({ "id": 1, "op": "permit", "what": "accessibility" })).unwrap();
        let until = Instant::now() + LIMIT;
        while !has_card() {
            assert!(Instant::now() < until, "no card");
            writeln!(to, "{}", json!({ "op": "ping" })).unwrap();
            std::thread::sleep(Duration::from_millis(100));
        }
        to.shutdown(std::net::Shutdown::Both).unwrap();
        helper.wait().unwrap();
        assert!(std::fs::read_dir(&folder).unwrap().next().is_none(), "nothing was turned on");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
