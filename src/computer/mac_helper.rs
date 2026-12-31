//! The helper app. cozzle starts it through Launch Services for one confirmation, with the path of a socket. macOS then
//! holds the helper responsible for itself: what cozzle and the programs in its terminals may do is not mixed with
//! what the helper may do.

use std::io::BufReader;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use core_foundation::base::TCFType;
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::CFString;
use objc2::{MainThreadMarker, MainThreadOnly as _, sel};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSMenu, NSMenuItem};
use objc2_foundation::NSString;
use serde_json::json;

use super::engine::Engine;
use super::mac_desktop::MacDesktop;
use super::mac_ui::{MacUi, Pressed};
use super::marks::End;
use super::serve::Server;
use super::{Mode, STOP_TAKES_PERMISSION, mac_identity, mac_input, mac_picture};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> u8;
}

/// Whether this program may use other apps. Asks nobody.
pub fn is_trusted() -> bool {
    // SAFETY: takes nothing and only reads.
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Lets macOS ask the person and list the helper in System Settings.
fn ask_for_trust() {
    let prompt = CFString::from_static_string("AXTrustedCheckOptionPrompt");
    let options = CFDictionary::from_CFType_pairs(&[(prompt, CFBoolean::true_value())]);
    // SAFETY: a live dictionary with the one key the call knows.
    unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) };
}

/// The folder of the socket. Pictures go there too, so nobody else may look in.
fn private_folder(socket: &Path) -> Option<PathBuf> {
    let folder = socket.parent()?.canonicalize().ok()?;
    let meta = std::fs::symlink_metadata(&folder).ok()?;
    // SAFETY: takes nothing and cannot fail.
    let me = unsafe { libc::geteuid() };
    (meta.is_dir() && meta.uid() == me && meta.permissions().mode() & 0o077 == 0).then_some(folder)
}

struct Hands(Arc<Server<MacDesktop>>);

impl Pressed for Hands {
    fn stop(&self) {
        self.0.end_by_person("the user pressed Stop; do not ask again, and tell them where you stopped");
    }
    fn remove_mark(&self, number: Option<u64>) {
        self.0.engine(|engine| match number {
            Some(number) => engine.marks.removed_by_person(number),
            None => engine.marks.all_removed_by_person(),
        });
    }
    fn answer_mark(&self, number: u64, end: End) {
        self.0.engine(|engine| engine.marks.answer(number, end));
    }
}

/// The Edit menu is never seen, but without it the keyboard has no paste in the field of a question.
fn edit_menu(mtm: MainThreadMarker) -> objc2::rc::Retained<NSMenu> {
    let (bar, edit) = (NSMenu::new(mtm), NSMenu::new(mtm));
    let entries = [(sel!(cut:), "x"), (sel!(copy:), "c"), (sel!(paste:), "v"), (sel!(selectAll:), "a"), (sel!(undo:), "z")];
    for (action, key) in entries {
        let key = NSString::from_str(key);
        // SAFETY: selectors every text field answers; the title is not shown.
        let item = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &key, Some(action), &key) };
        edit.addItem(&item);
    }
    let holder = NSMenuItem::new(mtm);
    holder.setSubmenu(Some(&edit));
    bar.addItem(&holder);
    bar
}

/// Runs until the confirmation ends. Every way out ends the process, and with it all it could do.
pub fn run() {
    if let Err(why) = serve() {
        eprintln!("cozzle-computer: {why}");
    }
}

fn serve() -> Result<(), &'static str> {
    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    // Whoever starts it another way gets nothing: no socket, no window, no answer.
    let (mode, app_id) = mac_identity::own_mode().ok_or("not signed as a helper of cozzle")?;
    let socket = std::env::args_os().nth(1).map(PathBuf::from).ok_or("cozzle starts it, with a socket")?;
    let folder = private_folder(&socket).ok_or("others can look into the folder of the socket")?;
    let stream = UnixStream::connect(&socket).map_err(|_| "nobody listens")?;
    let cozzle = mac_identity::own_cozzle(&stream, &app_id).ok_or("the other end is not the cozzle it is a part of")?;
    // A cozzle that hangs must not hang the helper too.
    stream.set_write_timeout(Some(Duration::from_secs(2))).ok();
    let is_void = mode == Mode::Bypass && !mac_identity::has_certificate();
    let limit = crate::policy::current().computer_use();
    let blocked = if mode > limit {
        Some("the organization does not allow this")
    } else if is_void {
        Some("this build of cozzle has no certificate, so it only works with the setting that asks every time")
    } else if !is_trusted() {
        Some("the user has not allowed Accessibility for cozzle Computer Use; ask them to choose it in cozzle's Settings > Permissions")
    } else {
        None
    };
    let desktop = MacDesktop::new(folder.clone(), blocked);
    let ui = MacUi::new(mode == Mode::Bypass);
    let Ok((out, from)) = stream.try_clone().and_then(|out| Ok((out, stream.try_clone()?))) else { return Err("the socket failed") };
    let own_id = mac_identity::helper_id(&app_id, mode);
    let leave = move |has_stopped: bool| {
        if has_stopped && mode == Mode::Bypass && STOP_TAKES_PERMISSION {
            // Here and not only in cozzle, which can end at the same moment. Not waited for: cozzle looks whether it
            // worked, and nothing may keep this process.
            own_id.iter().for_each(|id| drop(mac_identity::reset(id, mac_identity::ACCESSIBILITY).spawn()));
        }
        // Pictures of the app do not outlive the confirmation.
        std::fs::remove_dir_all(&folder).ok();
        std::process::exit(0);
    };
    let server = Server::new(Engine::new(desktop, mode == Mode::Bypass), Box::new(ui.clone()), Box::new(out), Box::new(leave));
    ui.pressed.set(Arc::new(Hands(server.clone()))).ok();

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    app.setMainMenu(Some(&edit_menu(mtm)));
    let has_stop_key = { let ui = ui.clone(); mac_input::on_stop_key(move || {
        if let Some(pressed) = ui.pressed.get().cloned() {
            std::thread::spawn(move || pressed.stop());
        }
    }) };
    ui.has_stop_key.store(has_stop_key, std::sync::atomic::Ordering::Relaxed);
    server.say(&json!({ "hello": { "mode": mode.name(), "allowed": is_trusted() && !is_void, "pictures": mac_picture::is_allowed(), "stopKey": has_stop_key } }));

    { let server = server.clone(); std::thread::spawn(move || server.listen(BufReader::new(from), || mac_identity::peer_token(&stream) == Some(cozzle))) };
    { let server = server.clone(); std::thread::spawn(move || {
        let mut was_trusted = is_trusted();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            server.tick();
            // The person turned the switch on while cozzle's settings wait for it.
            if !std::mem::replace(&mut was_trusted, is_trusted()) && was_trusted && !is_void {
                server.say(&json!({ "hello": { "mode": mode.name(), "allowed": true, "pictures": mac_picture::is_allowed() } }));
            }
        }
    }) };
    std::thread::spawn(move || follow(&server, &ui));
    app.run();
    Ok(())
}

/// Keeps the marks on their window.
// ponytail: reads every marked element ten times a second; with dozens of marks on elements, read them in turns.
fn follow(server: &Arc<Server<MacDesktop>>, ui: &MacUi) {
    const EVERY: Duration = Duration::from_millis(100);
    let mut had_marks = false;
    loop {
        std::thread::sleep(EVERY);
        // None while a command runs: the marks stay where they are for that long.
        let seen = server.try_engine(|engine| {
            (engine.in_use().map(|(_, _, agent)| agent.to_owned()), engine.placed())
        });
        let Some((Some(agent), placed)) = seen else { continue };
        let has_marks = !placed.is_empty();
        if has_marks || had_marks {
            ui.show_marks(agent, placed);
        }
        had_marks = has_marks;
    }
}

/// Answers `{"op": "permit"}`: the person pressed the button in cozzle's settings.
pub fn permit(what: &str) {
    match what {
        "pictures" => mac_picture::request(),
        _ => ask_for_trust(),
    }
}
