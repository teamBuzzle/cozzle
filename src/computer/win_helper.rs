//! The helper on Windows: cozzle itself, started once more for one confirmation (`computer_link`). Windows gives a program
//! no permission of its own for this, so the helper is a process of its own only for the stop: it goes on when cozzle
//! hangs, and nothing is left of it when it ends.

use std::io::BufReader;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use uds_windows::UnixStream;

use super::engine::Engine;
use super::serve::Server;
use super::win_desktop::WinDesktop;
use super::win_ui::WinUi;
use super::{Mode, STOP_TAKES_PERMISSION, win_grant};

/// Runs until the confirmation ends. Every way out ends the process. `is_cozzle`: whether the process at the other end is
/// still the one that started this.
pub fn run(mode: Mode, stream: &UnixStream, is_cozzle: impl Fn() -> bool + Send + 'static) -> Result<(), &'static str> {
    // A cozzle that hangs must not hang the helper too.
    stream.set_write_timeout(Some(Duration::from_secs(2))).ok();
    let is_given = win_grant::has(mode);
    let blocked = if mode > crate::policy::current().computer_use() {
        Some("the organization does not allow this")
    } else if !is_given {
        Some("the user has not turned this on")
    } else {
        None
    };
    let desktop = WinDesktop::new(blocked).map_err(|_| "UI Automation cannot be used")?;
    let ui = WinUi::new(mode == Mode::Bypass);
    let Ok((out, from)) = stream.try_clone().and_then(|out| Ok((out, stream.try_clone()?))) else { return Err("the socket failed") };
    let leave = move |has_stopped: bool| {
        if has_stopped && mode == Mode::Bypass && STOP_TAKES_PERMISSION {
            // Here and not only in cozzle, which can end at the same moment.
            win_grant::take(mode);
        }
        std::process::exit(0);
    };
    let server = Server::new(Engine::new(desktop, mode == Mode::Bypass), Box::new(ui.clone()), Box::new(out), Box::new(leave));
    { let server = server.clone(); ui.stop.set(Arc::new(move || {
        server.end_by_person("the user pressed Stop; do not ask again, and tell them where you stopped");
    })).ok() };
    { let server = server.clone(); ui.permit.set(Arc::new(move || permit(&server, mode))).ok() };
    ui.run(|has_stop_key| {
        server.say(&hello(mode, is_given, has_stop_key));
        { let server = server.clone(); std::thread::spawn(move || server.listen(BufReader::new(from), is_cozzle)) };
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(1));
            server.tick();
        });
    })
}

fn hello(mode: Mode, is_allowed: bool, has_stop_key: bool) -> serde_json::Value {
    json!({ "hello": { "mode": mode.name(), "allowed": is_allowed, "pictures": false, "stopKey": has_stop_key } })
}

/// The person chose this mode in the settings of cozzle.
fn permit(server: &Arc<Server<WinDesktop>>, mode: Mode) {
    match win_grant::give(mode) {
        Ok(()) => server.say(&hello(mode, true, true)),
        // cozzle waits for no answer then.
        Err(why) => server.end(&why),
    }
}
