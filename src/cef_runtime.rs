//! The optional Chromium engine (cargo feature `chromium-engine`, macOS on Apple silicon).
//!
//! This file loads the engine from the app bundle, starts it on the app's own run loop, keeps one
//! request context per browser session and stops it again. A tab's page is in `browser_cef.rs`.
//!
//! The framework and its helper apps sit in `Contents/Frameworks` of the running bundle
//! (`cef_store.rs` puts the engine there). The helpers' sandbox only lets them read below
//! the main bundle, so no other place works with the sandbox on.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use cef::*;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{msg_send, sel};
use objc2_foundation::NSString;

/// The engine version this build speaks to. The C interface changes between versions, so another
/// one is refused before anything is loaded. `the_engine_version_matches_the_crate` ties it to
/// the crate in Cargo.lock.
pub const VERSION: &str = "158.0.7";
pub const FRAMEWORK: &str = "Chromium Embedded Framework.framework";
const FRAMEWORK_BINARY: &str = "Chromium Embedded Framework";
const HELPER: &str = "cozzle Helper";
/// The profile subfolder of the default session.
const DEFAULT_STORE: &str = "Default";
/// The list of sites in a store's folder (`note_origin`).
const ORIGINS: &str = "cozzle-origins.txt";

/// Set once the engine is shut down, or about to be. Pumps still queued on the main thread and
/// pages that outlive it must not call into the engine afterwards.
static STOPPED: AtomicBool = AtomicBool::new(false);
/// The result of loading the library, set by `preload`.
static LOADED: OnceLock<Result<(), String>> = OnceLock::new();
/// Whether the slow fallback pump is running (`keep_pumping`).
static TICKING: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The result of the one start attempt; the engine cannot be started twice in a process.
    static STARTED: RefCell<Option<Result<(), String>>> = const { RefCell::new(None) };
    static CONTEXTS: RefCell<HashMap<Option<String>, RequestContext>> = RefCell::new(HashMap::new());
    /// Session folders deleted in this run. The engine may still hold them open, so a session with
    /// the same name gets a new folder.
    static RETIRED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    static HANDLING_EVENT: Cell<bool> = const { Cell::new(false) };
    static PUMPING: Cell<bool> = const { Cell::new(false) };
}

/// Whether new browser tabs use Chromium. Read once: the engine can only be loaded at startup.
pub fn requested() -> bool {
    static REQUESTED: OnceLock<bool> = OnceLock::new();
    *REQUESTED.get_or_init(|| {
        forced().unwrap_or_else(|| crate::settings::Settings::load().browser.engine == "chromium")
    })
}

/// The developer switch `COZZLE_CHROMIUM` of debug builds, which goes over the setting: 1 is on, 0 off.
fn forced() -> Option<bool> {
    let value = std::env::var("COZZLE_CHROMIUM").ok().filter(|_| cfg!(debug_assertions))?;
    match value.as_str() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// Whether new tabs open in Chromium. When it is on but could not be loaded (not downloaded yet), or
/// got too old, they open in the system web view and the settings say why. Otherwise there is no way
/// back once it is loaded: a tab that cannot start the engine fails instead of changing the engine.
pub fn is_usable() -> bool {
    let is_forced = forced() == Some(true);
    let is_allowed = || crate::policy::current().chromium_engine();
    is_forced || (matches!(loaded(), Some(Ok(()))) && !crate::cef_store::is_refused() && is_allowed())
}

/// Whether the engine was loaded at startup, or why not. None when Chromium tabs were off then.
pub fn loaded() -> Option<Result<(), String>> {
    LOADED.get().cloned()
}

/// Loads the engine's library when Chromium tabs are on. `main` calls it before any other thread
/// exists: while it loads, the library replaces the process's memory allocator, and a thread that
/// frees memory in that moment crashes the app. Nothing of the engine runs until `start`. The
/// organization's policy is checked there and not here, because reading it may start a thread.
pub fn preload() {
    if requested() {
        LOADED.get_or_init(|| {
            // For the reason the settings show when this fails.
            crate::i18n::set(crate::settings::Settings::load().language);
            crate::cef_store::prepare()?;
            let frameworks = frameworks_dir().ok_or("Chromium tabs need cozzle to run from its app bundle")?;
            check_runtime(&frameworks)?;
            load(&frameworks)
        });
    } else if forced().is_none()
        && let Err(error) = crate::cef_store::clear_bundle()
    {
        eprintln!("cozzle: {error}");
    }
}

/// Whether engine objects may still be used.
pub fn running() -> bool {
    !STOPPED.load(Ordering::Relaxed) && STARTED.with_borrow(|s| matches!(s, Some(Ok(()))))
}

/// Starts the engine on first use. A failure stays for the rest of the run.
pub fn start() -> Result<(), String> {
    if STOPPED.load(Ordering::Relaxed) {
        return Err("the Chromium engine is already stopped".into());
    }
    if !crate::policy::current().chromium_engine() {
        return Err(crate::i18n::tr("chromium.error.policy").into());
    }
    if crate::cef_store::is_refused() {
        return Err(crate::i18n::tr("chromium.refused").into());
    }
    if let Some(result) = STARTED.with_borrow(Clone::clone) {
        return result;
    }
    let result = try_start();
    STARTED.with_borrow_mut(|s| *s = Some(result.clone()));
    result
}

fn try_start() -> Result<(), String> {
    let frameworks = frameworks_dir().ok_or("Chromium tabs need cozzle to run from its app bundle")?;
    LOADED.get().cloned().unwrap_or_else(|| Err("the Chromium engine was not loaded at startup".into()))?;
    let profile = profile_dir().ok_or("no home folder for the Chromium profile")?;
    make_private_dir(&profile)?;
    // With a link in the path the engine would silently keep the profile in memory.
    let profile = profile.canonicalize().map_err(|e| format!("no Chromium profile folder: {e}"))?;
    add_engine_app_protocol()?;
    let text = |path: &Path| CefString::from(path.to_string_lossy().as_ref());
    let helper = frameworks.join(format!("{HELPER}.app/Contents/MacOS/{HELPER}"));
    let settings = Settings {
        // Helpers run in the engine's sandbox; there is no switch to turn it off.
        no_sandbox: 0,
        external_message_pump: 1,
        // The app's own arguments and any debugging port among them never reach the engine.
        command_line_args_disabled: 1,
        remote_debugging_port: 0,
        persist_session_cookies: 1,
        framework_dir_path: text(&frameworks.join(FRAMEWORK)),
        browser_subprocess_path: text(&helper),
        root_cache_path: text(&profile),
        cache_path: text(&profile.join(DEFAULT_STORE)),
        log_file: text(&profile.join("engine.log")),
        log_severity: LogSeverity::ERROR,
        // cozzle has its own crash reports (`crash.rs`).
        disable_signal_handlers: 1,
        ..Default::default()
    };
    let args = cef::args::Args::new();
    let mut app = EngineApp::new();
    let started =
        initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), std::ptr::null_mut());
    if started != 1 {
        return Err(crate::i18n::tr("chromium.error.start").into());
    }
    Ok(())
}

/// `Contents/Frameworks` of the running app bundle.
pub fn frameworks_dir() -> Option<PathBuf> {
    frameworks_of(&std::env::current_exe().ok()?.canonicalize().ok()?)
}

fn frameworks_of(exe: &Path) -> Option<PathBuf> {
    let contents = exe.parent()?.parent()?;
    let is_bundle = exe.parent()?.file_name()? == "MacOS" && contents.file_name()? == "Contents";
    is_bundle.then(|| contents.join("Frameworks"))
}

/// Checks that the engine is there, has the version this build was made for, and may be loaded.
fn check_runtime(frameworks: &Path) -> Result<(), String> {
    let framework = frameworks.join(FRAMEWORK);
    let Some(found) = framework_version(&framework) else {
        return Err("the app has no Chromium engine".into());
    };
    if !version_matches(&found) {
        return Err(format!("the Chromium engine in the app is {found}, but this cozzle needs {VERSION}"));
    }
    // macOS refuses to load a quarantined library, with an error that does not say why.
    if is_quarantined(&framework.join(FRAMEWORK_BINARY)) {
        return Err("the Chromium engine is quarantined by macOS".into());
    }
    Ok(())
}

/// The framework's version is `<VERSION>.<build>`.
pub fn version_matches(found: &str) -> bool {
    found.strip_prefix(VERSION).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

pub fn framework_version(framework: &Path) -> Option<String> {
    let plist = framework.join("Resources/Info.plist");
    // SAFETY: Foundation public API; a missing or broken file gives nil.
    unsafe {
        let path = NSString::from_str(plist.to_str()?);
        let info: Option<objc2::rc::Retained<AnyObject>> =
            msg_send![objc2::class!(NSDictionary), dictionaryWithContentsOfFile: &*path];
        let version: Option<objc2::rc::Retained<AnyObject>> =
            msg_send![&*info?, objectForKey: &*NSString::from_str("CFBundleShortVersionString")];
        Some(version?.downcast::<NSString>().ok()?.to_string())
    }
}

fn is_quarantined(path: &Path) -> bool {
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return true;
    };
    // SAFETY: asks only for the attribute's size; both strings are NUL terminated.
    unsafe {
        libc::getxattr(path.as_ptr(), c"com.apple.quarantine".as_ptr(), std::ptr::null_mut(), 0, 0, 0) >= 0
    }
}

fn load(frameworks: &Path) -> Result<(), String> {
    let binary = frameworks.join(FRAMEWORK).join(FRAMEWORK_BINARY);
    let path = CString::new(binary.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    // SAFETY: a NUL-terminated path to the library inside our own bundle, checked above.
    let loaded = unsafe { load_library(Some(&*path.as_ptr().cast())) };
    if loaded != 1 {
        return Err(crate::i18n::tr("chromium.error.damaged").into());
    }
    // Picks the interface version for every later call.
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    Ok(())
}

/// The profile folder, apart from the system web view's data. Nothing is copied between them.
fn profile_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|home| !home.is_empty())?;
    Some(PathBuf::from(home).join("Library/Application Support/cozzle/chromium"))
}

/// Cookies and site data are private: nobody else may read the folder.
pub fn make_private_dir(dir: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;
    const OWNER_ONLY: u32 = 0o700;
    let failed = |e: std::io::Error| format!("could not make {}: {e}", dir.display());
    std::fs::create_dir_all(dir).map_err(failed)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(OWNER_ONLY)).map_err(failed)
}

/// The store of the default session (None) or of a named one. Tabs of a session share it.
pub fn context(session: Option<&str>) -> Result<RequestContext, String> {
    let key = session.map(str::to_owned);
    if let Some(context) = CONTEXTS.with_borrow(|c| c.get(&key).cloned()) {
        return Ok(context);
    }
    let context = match session {
        None => request_context_get_global_context(),
        Some(name) => {
            crate::browser_session::check_name(name)?;
            let profile = profile_dir().ok_or("no home folder for the Chromium profile")?;
            let dir = RETIRED.with_borrow(|retired| session_dir(&profile, name, retired));
            make_private_dir(&dir)?;
            let dir = dir.canonicalize().map_err(|e| format!("no folder for this session: {e}"))?;
            let settings = RequestContextSettings {
                cache_path: CefString::from(dir.to_string_lossy().as_ref()),
                persist_session_cookies: 1,
                ..Default::default()
            };
            let ready = Rc::new(Cell::new(false));
            let mut handler = SessionHandler::new(ready.clone());
            let context = request_context_create_context(Some(&settings), Some(&mut handler));
            // The engine opens the store in steps of its own, and refuses a page in it before that.
            const OPEN_TIMEOUT: Duration = Duration::from_secs(5);
            let deadline = Instant::now() + OPEN_TIMEOUT;
            while !ready.get() {
                if Instant::now() > deadline {
                    return Err("the Chromium engine did not open the store of this session in time".into());
                }
                pump();
                std::thread::sleep(Duration::from_millis(5));
            }
            context
        }
    };
    let context = context.ok_or("the Chromium engine made no store for this session")?;
    forbid_certificate_overrides(&context)?;
    CONTEXTS.with_borrow_mut(|c| c.insert(key, context.clone()));
    Ok(context)
}

/// Makes certificate errors final, as in the system web view. By default the engine's warning page
/// lets its reader go on to the site, and typing a certain word there is enough, also for an agent.
fn forbid_certificate_overrides(context: &RequestContext) -> Result<(), String> {
    const OPEN_TIMEOUT: Duration = Duration::from_secs(5);
    let name = CefString::from("ssl.error_override_allowed");
    // The default store opens in steps too, and takes no setting before that.
    if !pump_until(OPEN_TIMEOUT, || context.can_set_preference(Some(&name)) == 1) {
        return Err("the Chromium engine does not let cozzle refuse bad certificates".into());
    }
    let mut no = value_create().ok_or("the Chromium engine made no value")?;
    no.set_bool(0);
    // Not the default, which is a null pointer and makes the engine refuse the call.
    let mut error = CefString::from("");
    if context.set_preference(Some(&name), Some(&mut no), Some(&mut error)) != 1 {
        return Err(format!("the Chromium engine does not refuse bad certificates: {error}"));
    }
    Ok(())
}

/// The folder of a named session, `session-<name>.<number>`: the newest one that was not deleted in
/// this run, or else the next number.
fn session_dir(profile: &Path, name: &str, retired: &[PathBuf]) -> PathBuf {
    let numbers = |files: &mut dyn Iterator<Item = PathBuf>| -> Vec<u32> {
        let number = |path: PathBuf| {
            let (session, number) = session_of_dir(path.file_name()?.to_str()?)?;
            (session == name).then_some(number)
        };
        files.filter_map(number).collect()
    };
    let gone = numbers(&mut retired.iter().cloned());
    let entries = std::fs::read_dir(profile).into_iter().flatten().flatten();
    let kept = numbers(&mut entries.map(|entry| entry.path()));
    let newest = kept.into_iter().filter(|n| !gone.contains(n)).max();
    let number = newest.unwrap_or_else(|| gone.iter().max().map_or(0, |n| n + 1));
    profile.join(format!("session-{name}.{number}"))
}

/// Deletes the data of the named sessions `is_deleted` picks. Their tabs must be closed. One folder
/// that cannot be deleted does not keep the others.
pub fn delete_sessions(is_deleted: impl Fn(&str) -> bool) -> Result<(), String> {
    let Some(entries) = profile_dir().and_then(|profile| std::fs::read_dir(profile).ok()) else {
        return Ok(()); // No profile yet, so no sessions.
    };
    CONTEXTS.with_borrow_mut(|c| c.retain(|key, _| !key.as_deref().is_some_and(&is_deleted)));
    let mut result = Ok(());
    for dir in entries.flatten().map(|entry| entry.path()) {
        let session = dir.file_name().and_then(|name| session_of_dir(name.to_str()?));
        if !session.is_some_and(|(session, _)| is_deleted(session)) {
            continue;
        }
        RETIRED.with_borrow_mut(|retired| retired.push(dir.clone()));
        if let Err(e) = std::fs::remove_dir_all(&dir) {
            result = Err(format!("could not delete {}: {e}", dir.display()));
        }
    }
    result
}

/// Deletes the default store, left by runs with Chromium tabs. While the engine runs, a tab clears
/// it instead (`browser_cef::CefPage::clear_site_data`).
pub fn delete_default_store() -> Result<(), String> {
    let Some(dir) = profile_dir().map(|profile| profile.join(DEFAULT_STORE)).filter(|d| !running() && d.exists())
    else {
        return Ok(());
    };
    std::fs::remove_dir_all(&dir).map_err(|e| format!("could not delete {}: {e}", dir.display()))
}

/// The folder of the default or a named session's store.
fn store_dir(session: Option<&str>) -> Option<PathBuf> {
    let profile = profile_dir()?;
    Some(match session {
        None => profile.join(DEFAULT_STORE),
        Some(name) => RETIRED.with_borrow(|retired| session_dir(&profile, name, retired)),
    })
}

/// Every origin that had a document in this store, as far as `note_origin` was told.
pub fn known_origins(session: Option<&str>) -> Vec<String> {
    let text = store_dir(session).and_then(|dir| std::fs::read_to_string(dir.join(ORIGINS)).ok());
    text.unwrap_or_default().lines().map(str::to_owned).collect()
}

/// Remembers that a site had a document in this store, so clearing the store reaches its data.
pub fn note_origin(session: Option<&str>, origin: &str) {
    use std::io::Write as _;
    // ponytail: reads the short list on each document; keep it in memory if it ever grows long.
    if origin.contains('\n') || known_origins(session).iter().any(|known| known == origin) {
        return;
    }
    let Some(file) = store_dir(session).map(|dir| dir.join(ORIGINS)) else { return };
    let added = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .and_then(|mut file| writeln!(file, "{origin}"));
    if let Err(error) = added {
        eprintln!("cozzle: could not note a site for clearing its data: {error}");
    }
}

/// The session a profile subfolder belongs to and its number (`session-<name>.<number>`).
fn session_of_dir(file: &str) -> Option<(&str, u32)> {
    let (session, number) = file.strip_prefix("session-")?.rsplit_once('.')?;
    Some((session, number.parse().ok()?))
}

/// Ends the engine's work: closes every page, waits until the engine let go of them, then saves the
/// cookies. Runs while the app quits, on the main thread, right before the process ends.
///
/// The engine's own `shutdown()` is not called. With this version it waits ten seconds for its
/// network process, which does not end, and then its watchdog kills the app. The helpers end with
/// the app either way.
pub fn shut_down() {
    if !running() {
        return;
    }
    const CLOSE_TIMEOUT: Duration = Duration::from_secs(3);
    // A page ends when its view is freed. Without pools of their own, references AppKit made on the
    // way would live until the event that quits the app is over, so never.
    objc2::rc::autoreleasepool(|_| crate::browser::close_chromium_pages());
    if !pump_until(CLOSE_TIMEOUT, || crate::browser::chromium_pages() == 0) {
        eprintln!("cozzle: a Chromium page did not close in time");
    }
    // Other site data is written by the helpers when its page closes; cookies wait up to 30 seconds.
    const SAVE_TIMEOUT: Duration = Duration::from_secs(1);
    let unsaved = Rc::new(Cell::new(0));
    for context in CONTEXTS.take().into_values() {
        let mut saved = CookiesSaved::new(unsaved.clone());
        if context.cookie_manager(None).is_some_and(|cookies| cookies.flush_store(Some(&mut saved)) == 1) {
            unsaved.set(unsaved.get() + 1);
        }
    }
    if !pump_until(SAVE_TIMEOUT, || unsaved.get() == 0) {
        eprintln!("cozzle: Chromium did not save its cookies in time");
    }
    STOPPED.store(true, Ordering::Relaxed);
}

/// Lets the engine work until `is_done`, or until the time is up (false).
fn pump_until(timeout: Duration, is_done: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while !is_done() {
        if Instant::now() > deadline {
            return false;
        }
        objc2::rc::autoreleasepool(|_| do_message_loop_work());
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

wrap_completion_callback! {
    struct CookiesSaved {
        unsaved: Rc<Cell<usize>>,
    }

    impl CompletionCallback {
        fn on_complete(&self) {
            self.unsaved.set(self.unsaved.get().saturating_sub(1));
        }
    }
}

/// Switches for the engine's main process (name, value).
const SWITCHES: &[(&str, &str)] = &[
    // No Keychain item: an ad-hoc signed build would ask for it again after every update. Cookies
    // on disk are then protected by folder permissions, as the system web view's are.
    ("use-mock-keychain", ""),
    ("no-first-run", ""),
    ("disable-background-networking", ""),
    ("disable-component-update", ""),
    ("disable-domain-reliability", ""),
    ("disable-sync", ""),
    // Agents work in tabs the user does not see, so covered and parked pages keep running
    // (the system web view does the same, see `keep_visible_when_covered` in browser.rs).
    ("disable-backgrounding-occluded-windows", ""),
    ("disable-renderer-backgrounding", ""),
    ("disable-background-timer-throttling", ""),
    ("disable-features", "MacWebContentsOcclusion"),
    // Every new window becomes a tab or is dropped (`browser_cef::new_window`). An agent's click is no
    // user gesture to the engine, so its blocker would drop those windows without a word.
    ("disable-popup-blocking", ""),
    // A page that comes back from this cache may have lost its script worlds, and with them the mark
    // that a saved login was filled, which is what refuses `browser eval` there.
    ("disable-back-forward-cache", ""),
    // Passkeys are refused in the page too (`browser_passkeys.js`).
    ("disable-blink-features", "WebAuth"),
];

wrap_app! {
    struct EngineApp;

    impl App {
        fn on_before_command_line_processing(
            &self,
            process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            let is_browser_process = process_type.is_none_or(|kind| kind.to_string().is_empty());
            let Some(line) = command_line.filter(|_| is_browser_process) else { return };
            for (name, value) in SWITCHES {
                let name = CefString::from(*name);
                if value.is_empty() {
                    line.append_switch(Some(&name));
                } else {
                    line.append_switch_with_value(Some(&name), Some(&CefString::from(*value)));
                }
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(PumpHandler::new())
        }
    }
}

wrap_browser_process_handler! {
    struct PumpHandler;

    impl BrowserProcessHandler {
        fn on_schedule_message_pump_work(&self, delay_ms: i64) {
            // May arrive on any thread; the work itself must run on the main thread.
            on_main_after(Duration::from_millis(delay_ms.max(0) as u64), pump);
        }

        fn on_already_running_app_relaunch(
            &self,
            _command_line: Option<&mut CommandLine>,
            _current_directory: Option<&CefString>,
        ) -> ::std::os::raw::c_int {
            // Another cozzle tried to use this profile. The default would open a window of its own.
            1
        }
    }
}

wrap_request_context_handler! {
    struct SessionHandler {
        ready: Rc<Cell<bool>>,
    }

    impl RequestContextHandler {
        fn on_request_context_initialized(&self, _request_context: Option<&mut RequestContext>) {
            self.ready.set(true);
        }
    }
}

/// Runs `work` on the main thread after the current event.
pub fn on_main(work: impl FnOnce() + Send + 'static) {
    dispatch2::DispatchQueue::main().exec_async(work);
}

fn on_main_after(delay: Duration, work: impl FnOnce() + Send + 'static) {
    let when = dispatch2::DispatchTime::try_from(delay).unwrap_or(dispatch2::DispatchTime::NOW);
    dispatch2::DispatchQueue::main().after(when, work).ok();
}

/// The engine's work can run the app's run loop (a menu, a drag), which must not start a second round
/// inside the first; the slow tick picks up what that skips.
fn pump() {
    if STOPPED.load(Ordering::Relaxed) || PUMPING.replace(true) {
        return;
    }
    do_message_loop_work();
    PUMPING.set(false);
}

/// The engine does not always ask for the next pump (answers stalled without this), so it is also
/// pumped on a slow fixed tick while any page is open, as its own sample apps do.
pub fn keep_pumping() {
    if !TICKING.swap(true, Ordering::Relaxed) {
        tick();
    }
}

fn tick() {
    const INTERVAL: Duration = Duration::from_millis(30);
    if STOPPED.load(Ordering::Relaxed) || crate::browser::chromium_pages() == 0 {
        TICKING.store(false, Ordering::Relaxed);
        return;
    }
    on_main_after(INTERVAL, || {
        pump();
        tick();
    });
}

extern "C-unwind" fn is_handling_send_event(_: *mut AnyObject, _: Sel) -> Bool {
    Bool::new(HANDLING_EVENT.get())
}

extern "C-unwind" fn set_handling_send_event(_: *mut AnyObject, _: Sel, value: Bool) {
    HANDLING_EVENT.set(value.as_bool());
}

extern "C-unwind" fn send_event(this: *mut AnyObject, _: Sel, event: *mut AnyObject) {
    let was_handling = HANDLING_EVENT.replace(true);
    // SAFETY: AppKit calls this on the live application object; the superclass has the method.
    unsafe {
        let _: () = msg_send![super(&*this, objc2::class!(NSApplication)), sendEvent: event];
    }
    HANDLING_EVENT.set(was_handling);
}

/// The engine asks the application object whether it is handling an event. gpui registers its own
/// application class without those methods, so they are added to it.
fn add_engine_app_protocol() -> Result<(), String> {
    type Asks = extern "C-unwind" fn(*mut AnyObject, Sel) -> Bool;
    type Sets = extern "C-unwind" fn(*mut AnyObject, Sel, Bool);
    type Sends = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);
    let class = AnyClass::get(c"GPUIApplication").ok_or("the application object is not gpui's")?;
    let class = class as *const AnyClass as *mut AnyClass;
    // SAFETY: main thread; each function has the shape its type string says.
    unsafe {
        let add = |name: Sel, imp: Imp, types: &std::ffi::CStr| {
            objc2::ffi::class_addMethod(class, name, imp, types.as_ptr()).as_bool()
        };
        let asks = std::mem::transmute::<Asks, Imp>(is_handling_send_event);
        let sets = std::mem::transmute::<Sets, Imp>(set_handling_send_event);
        let sends = std::mem::transmute::<Sends, Imp>(send_event);
        let added = add(sel!(isHandlingSendEvent), asks, c"B@:")
            && add(sel!(setHandlingSendEvent:), sets, c"v@:B")
            && add(sel!(sendEvent:), sends, c"v@:@");
        if !added {
            return Err("gpui's application class already handles events its own way".into());
        }
        for name in [c"CrAppProtocol", c"CrAppControlProtocol", c"CefAppProtocol"] {
            let protocol = objc2::ffi::objc_getProtocol(name.as_ptr());
            if !protocol.is_null() {
                objc2::ffi::class_addProtocol(class, protocol);
            }
        }
    }
    Ok(())
}

/// A temp folder for a test of the engine modules, removed on drop.
#[cfg(test)]
pub struct TestFolder(pub PathBuf);

#[cfg(test)]
impl TestFolder {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("cozzle-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir is writable");
        Self(dir.canonicalize().expect("just made"))
    }
}

#[cfg(test)]
impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_stays_out_while_the_setting_is_off() {
        let name = concat!(module_path!(), "::the_engine_stays_out_while_the_setting_is_off");
        if crate::test_home::isolated(name).is_none() {
            return;
        }
        preload();
        assert_eq!(loaded(), None);
        assert!(!is_usable() && !running());
        assert!(start().is_err(), "nothing was loaded");
        assert!(start().is_err(), "a failure stays");
        crate::cef_store::TEST_DAYS.store(60, Ordering::Relaxed);
        assert_eq!(start().unwrap_err(), crate::i18n::tr("chromium.refused"));
    }

    #[test]
    fn tabs_use_the_system_engine_when_chromium_cannot_be_loaded() {
        let name = concat!(module_path!(), "::tabs_use_the_system_engine_when_chromium_cannot_be_loaded");
        let Some(home) = crate::test_home::isolated(name) else { return };
        let config = home.join(".config/cozzle");
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(config.join("settings.json"), r#"{"browser": {"engine": "chromium"}}"#).unwrap();
        preload();
        assert!(matches!(loaded(), Some(Err(_))), "no engine was downloaded");
        assert!(!is_usable());
    }

    #[test]
    fn the_engine_version_matches_the_crate() {
        let lock = include_str!("../Cargo.lock");
        let entry = lock.split("[[package]]").find(|p| p.contains("name = \"cef\"\n")).unwrap();
        assert!(entry.contains(&format!("+{VERSION}\"")), "{entry}");
    }

    #[test]
    fn only_the_wanted_engine_version_is_loaded() {
        assert!(version_matches("158.0.7"));
        assert!(version_matches("158.0.7.0"));
        assert!(!version_matches("158.0.70"));
        assert!(!version_matches("157.0.7"));
        assert!(!version_matches(""));
    }

    #[test]
    fn the_engine_is_looked_for_only_inside_the_bundle() {
        let bundled = Path::new("/A/cozzle.app/Contents/MacOS/cozzle");
        assert_eq!(frameworks_of(bundled).as_deref(), Some(Path::new("/A/cozzle.app/Contents/Frameworks")));
        assert_eq!(frameworks_of(Path::new("/A/target/debug/cozzle")), None);
    }

    #[test]
    fn a_missing_engine_is_a_clear_error() {
        let error = check_runtime(Path::new("/nonexistent")).unwrap_err();
        assert!(error.contains("no Chromium engine"), "{error}");
    }

    #[test]
    fn a_deleted_session_gets_a_new_folder() {
        let profile = crate::cef_runtime::TestFolder::new("cef-sessions");
        let profile = profile.0.as_path();
        let first = session_dir(profile, "qa", &[]);
        assert_eq!(first, profile.join("session-qa.0"));
        let second = session_dir(profile, "qa", &[first]);
        assert_eq!(second, profile.join("session-qa.1"));
        // The next run knows nothing of the deleted one and still finds the newest.
        std::fs::create_dir(&second).unwrap();
        std::fs::create_dir(profile.join("session-qa-2.7")).unwrap();
        assert_eq!(session_dir(profile, "qa", &[]), second);
    }

    #[test]
    fn session_folders_are_told_apart() {
        assert_eq!(session_of_dir("session-qa.0"), Some(("qa", 0)));
        assert_eq!(session_of_dir("session-qa-2.12"), Some(("qa-2", 12)));
        assert_eq!(session_of_dir("session-qa"), None);
        assert_eq!(session_of_dir("Default"), None);
    }

    #[test]
    fn no_switch_weakens_the_sandbox_or_opens_a_port() {
        for (name, _) in SWITCHES {
            assert!(!name.contains("sandbox") && !name.contains("remote-debugging"), "{name}");
        }
    }
}
