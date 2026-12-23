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
/// What the name of a deleted store's folder starts with until its files are gone (`delete_store`).
const DELETED: &str = "deleted.";

/// Set once the engine is shut down, or about to be. Pumps still queued on the main thread and
/// pages that outlive it must not call into the engine afterwards.
static STOPPED: AtomicBool = AtomicBool::new(false);
/// The result of loading the library, set by `preload`.
static LOADED: OnceLock<Result<(), String>> = OnceLock::new();
/// Held from the engine's start to the end of the process (`lock`).
static LOCK: OnceLock<std::fs::File> = OnceLock::new();
/// Whether the slow fallback pump is running (`keep_pumping`).
static TICKING: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The result of the one start attempt; the engine cannot be started twice in a process.
    static STARTED: RefCell<Option<Result<(), String>>> = const { RefCell::new(None) };
    static CONTEXTS: RefCell<HashMap<Option<String>, RequestContext>> = RefCell::new(HashMap::new());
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
    // The engine does this when it starts, which may never happen again.
    if !requested()
        && let Some(profile) = profile_dir().filter(|profile| profile.is_dir())
        && let Ok(_lock) = lock(&profile)
    {
        clean_up(&profile);
    }
    // Not earlier: it starts a thread, and none may exist while the library loads.
    crate::cef_clones::sweep();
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
    let lock = lock(&profile).map_err(|_| crate::i18n::tr("chromium.error.start"))?;
    clean_up(&profile);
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
    LOCK.set(lock).ok();
    Ok(())
}

/// Keeps every other cozzle with the same home folder away from the stores while the result lives. The
/// engine refuses a second app too, but only after it opened files, and it does not guard a deletion.
fn lock(profile: &Path) -> Result<std::fs::File, String> {
    let file = std::fs::File::options().create(true).append(true).open(profile.join("cozzle.lock"));
    let file = file.map_err(|e| format!("could not lock {}: {e}", profile.display()))?;
    file.try_lock().map_err(|_| {
        format!("another cozzle uses Chromium tabs, so the site data in {} is still there", profile.display())
    })?;
    Ok(file)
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
    // Also the default store has a context of its own, since the engine's global one can never be replaced.
    if let Some(name) = session {
        crate::browser_session::check_name(name)?;
    }
    let profile = profile_dir().ok_or("no home folder for the Chromium profile")?;
    let dir = store_dir(&profile, session);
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
    let context = context.ok_or("the Chromium engine made no store for this session")?;
    // Makes certificate errors final, as in the system web view. By default the engine's warning page lets
    // its reader go on to the site, and typing a certain word there is enough, also for an agent.
    set_preference(&context, "ssl.error_override_allowed", false)?;
    // cozzle shows no history, and clearing the site data would leave the visited addresses behind.
    set_preference(&context, "history.saving_disabled", true)?;
    CONTEXTS.with_borrow_mut(|c| c.insert(key, context.clone()));
    Ok(context)
}

fn set_preference(context: &RequestContext, preference: &str, is_on: bool) -> Result<(), String> {
    const OPEN_TIMEOUT: Duration = Duration::from_secs(5);
    let name = CefString::from(preference);
    // The default store opens in steps too, and takes no setting before that.
    if !pump_until(OPEN_TIMEOUT, || context.can_set_preference(Some(&name)) == 1) {
        return Err(format!("the Chromium engine does not let cozzle set {preference}"));
    }
    let mut value = value_create().ok_or("the Chromium engine made no value")?;
    value.set_bool(is_on.into());
    // Not the default, which is a null pointer and makes the engine refuse the call.
    let mut error = CefString::from("");
    if context.set_preference(Some(&name), Some(&mut value), Some(&mut error)) != 1 {
        return Err(format!("the Chromium engine did not set {preference}: {error}"));
    }
    Ok(())
}

/// The folder of a store: the newest one that is not deleted, or else one with a number no deleted folder
/// had (`delete_store`).
fn store_dir(profile: &Path, session: Option<&str>) -> PathBuf {
    let (mut newest, mut next) = (None, 0);
    let files = files_in(profile).unwrap_or_default();
    for file in &files {
        let store = file.strip_prefix(DELETED).unwrap_or(file);
        let Some((_, number)) = store_of_dir(store).filter(|(found, _)| *found == session) else {
            continue;
        };
        // A link is no folder here, so the engine never opens what is behind one.
        let path = profile.join(store);
        if path.is_dir() && !path.is_symlink() && !files.contains(&format!("{DELETED}{store}")) {
            newest = newest.max(Some(number));
        }
        next = next.max(number + 1);
    }
    let name = session.map_or_else(|| "default".to_owned(), |name| format!("session-{name}"));
    profile.join(format!("{name}.{}", newest.unwrap_or(next)))
}

/// The store a profile subfolder belongs to and its number: `default.<number>` or
/// `session-<name>.<number>`.
fn store_of_dir(file: &str) -> Option<(Option<&str>, u32)> {
    let (name, number) = file.rsplit_once('.')?;
    let session = if name == "default" { None } else { Some(name.strip_prefix("session-")?) };
    Some((session, number.parse().ok()?))
}

/// Closes the pages of the stores `is_deleted` picks (None is the default one) and deletes those stores.
/// The engine itself can clear a store only one site at a time, and then leaves what a site keeps apart
/// for each page that embeds it. One store that cannot be deleted does not keep the others; the error
/// names each one that is left.
// ponytail: deletes on the main thread, as the engine's pages can only close there; a thread for the files
// if a large store ever makes the window wait.
pub fn delete_stores(is_deleted: impl Fn(Option<&str>) -> bool) -> Result<(), String> {
    let Some(profile) = profile_dir().filter(|profile| profile.symlink_metadata().is_ok()) else {
        return Ok(()); // No profile yet, so no stores.
    };
    if profile.is_symlink() {
        return Err(format!("{} is a link, so its site data is still there", profile.display()));
    }
    let _lock = if running() { None } else { Some(lock(&profile)?) };
    let is_closed = !running() || close_pages(&is_deleted);
    CONTEXTS.with_borrow_mut(|c| c.retain(|key, _| !is_deleted(key.as_deref())));
    let mut left = Vec::new();
    for file in files_in(&profile)? {
        let path = profile.join(&file);
        let store = file.strip_prefix(DELETED).unwrap_or(&file);
        if !store_of_dir(store).is_some_and(|(session, _)| is_deleted(session)) {
            continue;
        }
        let deleted = if path.is_symlink() {
            Err(format!("{} is a link, so it was not deleted", path.display()))
        } else if !path.is_dir() {
            Ok(()) // It marks a deleted store.
        } else if !is_closed {
            delete_later(&profile, store)
        } else if store == file {
            delete_store(&profile, store)
        } else {
            remove_deleted(&path)
        };
        left.extend(deleted.err());
    }
    if left.is_empty() { Ok(()) } else { Err(left.join("; ")) }
}

/// The engine closes a store in its own time and does not tell when. So the folder moves away first, and a
/// file takes its place, which keeps the engine from making the folder again. The next store of the same
/// session gets the next number, and the files go when the engine is next started (`clean_up`).
fn delete_store(profile: &Path, store: &str) -> Result<(), String> {
    let dir = profile.join(store);
    let deleted = profile.join(format!("{DELETED}{store}"));
    let failed = |e: std::io::Error| format!("could not delete {}: {e}", dir.display());
    if deleted.is_file() {
        std::fs::remove_file(&deleted).map_err(failed)?; // From `delete_later`.
    }
    std::fs::rename(&dir, &deleted).map_err(failed)?;
    let marked = std::fs::File::create_new(&dir).map(drop).map_err(failed);
    remove_deleted(&deleted).and(marked)
}

/// For a store with a page that does not close: the engine still writes there, so the folder stays until the
/// next start. The mark also keeps new tabs out of it (`store_dir`).
fn delete_later(profile: &Path, store: &str) -> Result<(), String> {
    let (dir, mark) = (profile.join(store), profile.join(format!("{DELETED}{store}")));
    if !mark.exists() {
        std::fs::write(&mark, "").map_err(|e| format!("could not delete {}: {e}", dir.display()))?;
    }
    Err(format!(
        "a Chromium page did not close, so {} is still there; cozzle deletes it when it next starts",
        dir.display()
    ))
}

fn remove_deleted(dir: &Path) -> Result<(), String> {
    std::fs::remove_dir_all(dir).map_err(|e| {
        format!("could not delete {}: {e}; cozzle tries again when it next starts", dir.display())
    })
}

/// Deletes what earlier runs could not, and their marks. Only under `lock` and before the engine starts.
fn clean_up(profile: &Path) {
    if profile.is_symlink() {
        return; // As in `delete_stores`.
    }
    for file in files_in(profile).unwrap_or_default() {
        let path = profile.join(&file);
        let store = file.strip_prefix(DELETED).unwrap_or(&file);
        if store_of_dir(store).is_none() || path.is_symlink() {
            continue;
        }
        let remove_mark =
            || std::fs::remove_file(&path).map_err(|e| format!("could not delete {}: {e}", path.display()));
        let result = match (path.is_dir(), store == file) {
            (true, true) => continue, // A store in use.
            (true, false) => remove_deleted(&path),
            (false, true) => remove_mark(),
            // From `delete_later`.
            (false, false) => {
                let dir = profile.join(store);
                let is_left = dir.is_dir() && !dir.is_symlink();
                if is_left { remove_deleted(&dir).and_then(|()| remove_mark()) } else { remove_mark() }
            }
        };
        if let Err(error) = result {
            eprintln!("cozzle: {error}");
        }
    }
}

fn files_in(dir: &Path) -> Result<Vec<String>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("could not read {}: {e}", dir.display()))?;
    Ok(entries.flatten().filter_map(|entry| entry.file_name().into_string().ok()).collect())
}

/// Closes the pages of the stores `is_closed` picks and waits until the engine let go of them; false when
/// that took too long.
fn close_pages(is_closed: impl Fn(Option<&str>) -> bool) -> bool {
    const CLOSE_TIMEOUT: Duration = Duration::from_secs(3);
    // A page ends when its view is freed. Without pools of their own, references AppKit made on the
    // way would live until the current event is over, so never while this waits.
    objc2::rc::autoreleasepool(|_| crate::browser::close_chromium_pages(&is_closed));
    pump_until(CLOSE_TIMEOUT, || crate::browser::chromium_pages(&is_closed) == 0)
}

/// Ends the engine's work: closes every page, waits until the engine let go of them, then saves the
/// cookies. Runs while the app quits, on the main thread, right before the process ends.
///
/// The engine's own `shutdown()` is not called. With this version it waits ten seconds for its
/// network process, which does not end, and then its watchdog kills the app. The helpers end with
/// the app either way. The clone of the app that the engine would delete there goes at a later start
/// (`cef_clones.rs`).
pub fn shut_down() {
    if !running() {
        return;
    }
    if !close_pages(|_| true) {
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

/// Makes the engine refuse every passkey request itself, at once and before it looks for a key
/// (`device/fido/filter.cc` in its source). `%3A` and `%2C` are `:` and `,`, which mean something else in this switch.
///
/// The engine ignores a filter it cannot read, and pages do not show it, because cozzle's script refuses first. So
/// `scripts/check-chromium.sh` asks again without the script.
const REFUSE_PASSKEYS: &str = r#"WebAuthenticationFilter:json/{"filters"%3A[{"rp_id"%3A"*"%2C"action"%3A"block"}]}"#;

/// Switches for the engine's main process (name, value). A name that comes twice loses its first value.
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
    // The second one keeps visited addresses in a file of its own, for advice no one sees here.
    ("disable-features", "MacWebContentsOcclusion,SegmentationPlatform"),
    // cozzle decides about every new window (`browser::admit_window`). An agent's click is no user gesture to
    // the engine, so its blocker would drop those windows without a word.
    ("disable-popup-blocking", ""),
    // A page that comes back from this cache may have lost its script worlds, and with them the mark
    // that a saved login was filled, which is what refuses `browser eval` there.
    ("disable-back-forward-cache", ""),
    // Passkeys are refused in the page first (`browser_passkeys.js`), which also shows the notice.
    ("disable-blink-features", "WebAuth"),
    ("enable-features", REFUSE_PASSKEYS),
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
    if STOPPED.load(Ordering::Relaxed) || crate::browser::chromium_pages(|_| true) == 0 {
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
    fn the_engine_itself_refuses_every_passkey() {
        let count = |wanted: &str| SWITCHES.iter().filter(|(name, _)| *name == wanted).count();
        assert!(SWITCHES.iter().all(|(name, _)| count(name) == 1), "the last of two would win");
        assert!(SWITCHES.contains(&("enable-features", REFUSE_PASSKEYS)));
        // As the engine reads it: it splits at these signs first and decodes what is left.
        let filter = REFUSE_PASSKEYS.strip_prefix("WebAuthenticationFilter:json/").unwrap();
        assert!(!filter.contains([',', ':', '/']), "{filter}");
        let filter: serde_json::Value =
            serde_json::from_str(&filter.replace("%3A", ":").replace("%2C", ",")).unwrap();
        assert_eq!(filter, serde_json::json!({ "filters": [{ "rp_id": "*", "action": "block" }] }));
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
    fn a_deleted_store_gets_a_new_folder_and_cannot_come_back() {
        let profile = crate::cef_runtime::TestFolder::new("cef-sessions");
        let profile = profile.0.as_path();
        assert_eq!(store_dir(profile, None), profile.join("default.0"));
        let first = store_dir(profile, Some("qa"));
        assert_eq!(first, profile.join("session-qa.0"));
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(profile.join("session-qa-2.7")).unwrap();
        assert_eq!(store_dir(profile, Some("qa")), first);
        delete_store(profile, "session-qa.0").unwrap();
        assert!(std::fs::create_dir_all(first.join("Local Storage")).is_err(), "a late write finds no folder");
        let second = store_dir(profile, Some("qa"));
        assert_eq!(second, profile.join("session-qa.1"));
        std::fs::create_dir(&second).unwrap();
        // The next run deletes the mark, and what could not be deleted.
        std::fs::create_dir(profile.join("deleted.default.4")).unwrap();
        clean_up(profile);
        let mut left = files_in(profile).unwrap();
        left.sort();
        assert_eq!(left, ["session-qa-2.7", "session-qa.1"]);
        assert_eq!(store_dir(profile, Some("qa")), second);
    }

    #[test]
    fn a_store_whose_page_stays_open_is_deleted_at_the_next_start() {
        let profile = TestFolder::new("cef-late");
        let profile = profile.0.as_path();
        let store = store_dir(profile, None);
        std::fs::create_dir(&store).unwrap();
        for _ in 0..2 {
            assert!(delete_later(profile, "default.0").unwrap_err().contains("when it next starts"));
        }
        assert!(store.exists(), "the engine still uses it");
        assert_eq!(store_dir(profile, None), profile.join("default.1"), "new tabs stay out of it");
        // The page closed after all, and the user clears again.
        delete_store(profile, "default.0").unwrap();
        assert!(store.is_file());
        clean_up(profile);
        std::fs::create_dir(&store).unwrap();
        delete_later(profile, "default.0").unwrap_err();
        clean_up(profile);
        assert_eq!(files_in(profile).unwrap(), [""; 0]);
    }

    #[test]
    fn a_folder_that_could_not_be_deleted_does_not_block_the_next_deletion() {
        let profile = TestFolder::new("cef-stuck");
        let profile = profile.0.as_path();
        std::fs::create_dir(profile.join("deleted.default.0")).unwrap();
        assert_eq!(store_dir(profile, None), profile.join("default.1"));
        // Not cozzle's: neither the name of a store nor a folder of its own.
        std::fs::create_dir(profile.join("deleted.mine")).unwrap();
        std::os::unix::fs::symlink(profile.join("deleted.mine"), profile.join("deleted.default.2")).unwrap();
        clean_up(profile);
        let mut left = files_in(profile).unwrap();
        left.sort();
        assert_eq!(left, ["deleted.default.2", "deleted.mine"]);
    }

    #[test]
    fn stores_another_cozzle_uses_are_not_deleted() {
        let name = concat!(module_path!(), "::stores_another_cozzle_uses_are_not_deleted");
        if crate::test_home::isolated(name).is_none() {
            return;
        }
        let profile = profile_dir().unwrap();
        let (store, old) = (profile.join("default.0"), profile.join("deleted.default.1"));
        std::fs::create_dir_all(&store).unwrap();
        std::fs::create_dir_all(&old).unwrap();
        let other = lock(&profile).unwrap();
        assert!(delete_stores(|_| true).unwrap_err().contains("another cozzle"));
        preload();
        assert!(store.exists() && old.exists());
        drop(other);
        // Also with Chromium tabs off, a start deletes what is left.
        preload();
        assert!(store.exists() && !old.exists());
        delete_stores(|_| true).unwrap();
        assert!(!store.is_dir());
    }

    #[test]
    fn a_link_is_neither_opened_nor_followed() {
        let name = concat!(module_path!(), "::a_link_is_neither_opened_nor_followed");
        if crate::test_home::isolated(name).is_none() {
            return;
        }
        let profile = profile_dir().unwrap();
        let elsewhere = profile.with_file_name("elsewhere");
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("mine"), "mine").unwrap();
        std::os::unix::fs::symlink(&elsewhere, profile.join("default.0")).unwrap();
        assert_eq!(store_dir(&profile, None), profile.join("default.1"));
        assert!(delete_stores(|_| true).unwrap_err().contains("default.0 is a link"));
        std::fs::remove_file(profile.join("default.0")).unwrap();
        std::fs::remove_dir_all(&profile).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &profile).unwrap();
        assert!(delete_stores(|_| true).unwrap_err().contains("is a link"));
        assert!(elsewhere.join("mine").exists());
    }

    #[test]
    fn store_folders_are_told_apart() {
        assert_eq!(store_of_dir("session-qa.0"), Some((Some("qa"), 0)));
        assert_eq!(store_of_dir("session-qa-2.12"), Some((Some("qa-2"), 12)));
        assert_eq!(store_of_dir("session-default.1"), Some((Some("default"), 1)));
        assert_eq!(store_of_dir("default.3"), Some((None, 3)));
        assert_eq!(store_of_dir("session-qa"), None);
        assert_eq!(store_of_dir("engine.log"), None);
    }

    #[test]
    fn only_the_picked_stores_are_deleted_and_what_is_left_is_named() {
        use std::os::unix::fs::PermissionsExt as _;
        let name = concat!(module_path!(), "::only_the_picked_stores_are_deleted_and_what_is_left_is_named");
        if crate::test_home::isolated(name).is_none() {
            return;
        }
        assert!(delete_stores(|_| true).is_ok(), "nothing to delete");
        let profile = profile_dir().unwrap();
        let dirs = ["default.0", "session-a.0", "session-b.2"].map(|dir| profile.join(dir));
        for dir in &dirs {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("Cookies"), "cookie").unwrap();
        }
        let kept = || dirs.each_ref().map(|dir| dir.join("Cookies").exists());
        delete_stores(|session| session == Some("a")).unwrap();
        assert_eq!(kept(), [true, false, true]);
        // A folder that cannot be emptied is told, again until it is gone, and keeps no other.
        let may_write = |dir: &Path, mode| std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
        let stuck = profile.join("deleted.default.0");
        may_write(&dirs[0], 0o500);
        for _ in 0..2 {
            assert!(delete_stores(|_| true).unwrap_err().contains("deleted.default.0"));
        }
        assert_eq!(kept(), [false; 3]);
        assert!(stuck.join("Cookies").exists());
        may_write(&stuck, 0o700);
        delete_stores(|_| true).unwrap();
        assert!(!stuck.exists());
    }

    #[test]
    fn no_switch_weakens_the_sandbox_or_opens_a_port() {
        for (name, _) in SWITCHES {
            assert!(!name.contains("sandbox") && !name.contains("remote-debugging"), "{name}");
        }
    }
}
