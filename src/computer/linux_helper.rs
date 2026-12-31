//! The helper on Linux: cozzle itself, started once more for one confirmation (`computer_link`). Its standard input is
//! the socket to cozzle. Linux gives a program no permission of its own, so the helper is a process of its own only for
//! the stop: it goes on when cozzle hangs, and nothing is left of it when it ends.

use std::io::{BufReader, IsTerminal as _};
use std::os::fd::AsFd as _;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use super::engine::Engine;
use super::linux_desktop::{LinuxDesktop, turn_on_accessibility};
use super::linux_session::{Unfit, here, peer_pid};
use super::linux_ui::{self, LinuxUi};
use super::linux_x11::X11;
use super::serve::Server;
use super::{Mode, STOP_TAKES_PERMISSION, linux_grant};

/// The first argument that makes cozzle this helper. After it come the mode and the language.
pub const ARG: &str = "--computer-helper";

/// Runs until the confirmation ends. Every way out ends the process.
pub fn run() {
    // SAFETY: a plain call with constants. No other program of the user reads or changes this one.
    unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) };
    if let Err(why) = serve() {
        eprintln!("cozzle: computer use: {why}");
    }
}

fn parent() -> i32 {
    // SAFETY: takes nothing and cannot fail.
    unsafe { libc::getppid() }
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

fn serve() -> Result<(), &'static str> {
    let mut args = std::env::args().skip(2);
    let mode = args.next().and_then(|mode| Mode::parse(&mode)).filter(|mode| *mode != Mode::Off).ok_or("cozzle starts it, with a mode")?;
    if let Some(language) = args.next() {
        crate::i18n::set(&language);
    }
    let stream = socket().ok_or("cozzle starts it, with a socket")?;
    let cozzle = parent();
    // A cozzle that hangs must not hang the helper too.
    stream.set_write_timeout(Some(Duration::from_secs(2))).ok();
    let place = here().map_err(Unfit::text)?;
    let is_given = linux_grant::has(mode);
    let blocked = if mode > crate::policy::current().computer_use() {
        Some("the organization does not allow this")
    } else if !is_given {
        Some("the user has not turned this on")
    } else {
        None
    };
    if !linux_ui::init(place) {
        return Err("no window can be shown here");
    }
    let desktop = LinuxDesktop::new(place, blocked).map_err(|why| {
        eprintln!("cozzle: computer use: {why}");
        "the desktop cannot be used"
    })?;
    let ui = LinuxUi::new(place, mode == Mode::Bypass);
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
    { let server = server.clone(); ui.permit.set(Arc::new(move || permit(&server, mode))).ok() };
    let on_key = { let ui = ui.clone(); move || ui.press_stop() };
    let has_stop_key = X11::connect().filter(|x11| !x11.is_inside_wayland()).is_some_and(|x11| x11.on_stop_key(on_key));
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

/// The person chose this mode in the settings of cozzle.
fn permit(server: &Arc<Server<LinuxDesktop>>, mode: Mode) {
    match linux_grant::give(mode) {
        Ok(()) => {
            turn_on_accessibility();
            server.say(&hello(mode, true));
        }
        // cozzle waits for no answer then.
        Err(why) => server.end(&why),
    }
}
