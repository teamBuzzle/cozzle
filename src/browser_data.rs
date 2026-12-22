//! 브라우저 탭의 웹사이트 데이터(쿠키·localStorage·IndexedDB)를 껐다 켜도 남게 한다.
//!
//! macOS(WKWebView)는 기본 저장소가 이미 디스크에 남는다. 위치는 앱 번들 ID(개발 실행이면
//! 실행 파일 이름)를 따라 `~/Library/WebKit/<이름>`과 `~/Library/HTTPStorages/<이름>`이다.
//! 다만 만료 시각이 없는 세션 쿠키는 앱이 끝나면 WebKit이 버린다. 로그인을 세션 쿠키로만
//! 들고 있는 사이트가 많아서, 세션 쿠키는 따로 적어 두었다가 다음 실행의 첫 브라우저 탭 전에 되돌린다.
//! Windows(WebView2)와 Linux(WebKitGTK)는 데이터 폴더를 주지 않으면 실행 파일 옆에 두거나
//! 쿠키를 아예 남기지 않아서, 사용자 데이터 폴더 아래 cozzle 폴더를 준다.
//! There `session_cookies` keeps the session cookies, sealed.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Windows·Linux 웹뷰 데이터 폴더. 모든 브라우저 탭이 같은 폴더를 쓴다.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn data_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        let base = std::env::var_os("LOCALAPPDATA")?;
        Some(PathBuf::from(base).join("Cozzle").join("WebView2"))
    } else {
        let base = std::env::var_os("XDG_DATA_HOME")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
        Some(base.join("cozzle").join("webview"))
    }
}

/// macOS keeps the list of the web view as it is, the others a sealed one (`session_cookies`).
const COOKIE_FILE: &str = if cfg!(target_os = "macos") { "plist" } else { "sealed" };

/// The file that keeps session cookies, next to the other settings. A named browser session
/// (`browser_session`) has its own file.
pub(crate) fn session_cookies_path(session: Option<&str>) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    let config = PathBuf::from(home).join(".config/cozzle");
    Some(match session {
        None => config.join(format!("browser-session-cookies.{COOKIE_FILE}")),
        Some(name) => config.join("browser-sessions").join(format!("{name}.{COOKIE_FILE}")),
    })
}

/// Why session cookies are not saved.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub enum NotKept {
    NoKeyring,
    Locked,
    Failed,
}

impl NotKept {
    /// The line in Settings.
    pub fn text(self) -> &'static str {
        crate::i18n::tr(match self {
            Self::NoKeyring => "app.site_data.not_kept.no_keyring",
            Self::Locked => "app.site_data.not_kept.locked",
            Self::Failed => "app.site_data.not_kept.failed",
        })
    }

    /// The reason for `cozzle browser info`.
    pub fn reason(self) -> &'static str {
        match self {
            Self::NoKeyring => "no keyring",
            Self::Locked => "keyring locked",
            Self::Failed => "could not be saved",
        }
    }
}

static NOT_KEPT: Mutex<Option<NotKept>> = Mutex::new(None);

/// Why the last session cookies were not saved, or None when they were or there were none.
pub fn not_kept() -> Option<NotKept> {
    *NOT_KEPT.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn set_not_kept(reason: Option<NotKept>) {
    *NOT_KEPT.lock().unwrap_or_else(|e| e.into_inner()) = reason;
}

/// Named sessions with a tab in this run, so their session cookies are saved too.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Records that a tab of `session` opened. Returns true the first time in this run.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn first_open(session: &str) -> bool {
    let mut opened = OPENED.lock().unwrap_or_else(|e| e.into_inner());
    if opened.iter().any(|s| s == session) {
        return false;
    }
    opened.push(session.to_owned());
    true
}

/// Bumped when site data is cleared. A cookie read that started before that must not write its
/// (old) cookies back afterwards.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The number a cookie read starts with, for `claim_write`.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn generation() -> u64 {
    GENERATION.load(Ordering::SeqCst)
}

/// Hash of the last list written per file, so an unchanged cookie list is not written again.
static LAST_WRITTEN: Mutex<Vec<(PathBuf, u64)>> = Mutex::new(Vec::new());
/// A save is already scheduled (`save_soon`).
static SAVE_PENDING: AtomicBool = AtomicBool::new(false);

/// Deletes the session cookie file of a store. Called when its site data is cleared, and again when that is
/// done, because a page that was still open may have had its cookies saved in between.
pub fn forget_session_cookies(session: Option<&str>) -> Result<(), String> {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    let Some(path) = session_cookies_path(session) else {
        return Ok(());
    };
    delete_cookie_file(&path)
}

/// Deletes one session cookie file. The next list is written again, also when it is the same.
pub(crate) fn delete_cookie_file(path: &std::path::Path) -> Result<(), String> {
    LAST_WRITTEN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(p, _)| p != path);
    gone(std::fs::remove_file(path), path)
}

/// The result of deleting `path`; that it was not there is fine too.
fn gone(result: std::io::Result<()>, path: &std::path::Path) -> Result<(), String> {
    match result {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("could not delete {}: {error}", path.display()))
        }
        _ => Ok(()),
    }
}

/// Deletes the session cookie files of the default store and of every named session, as
/// `forget_session_cookies` does for one.
pub fn forget_all_session_cookies() -> Result<(), String> {
    let default = forget_session_cookies(None);
    GENERATION.fetch_add(1, Ordering::SeqCst);
    let Some(dir) = session_cookies_path(Some("x")).and_then(|p| p.parent().map(PathBuf::from)) else {
        return default;
    };
    LAST_WRITTEN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(p, _)| !p.starts_with(&dir));
    let named = gone(std::fs::remove_dir_all(&dir), &dir);
    default.and(named)
}

/// Whether a cookie list read in `generation` should be written: site data was not cleared since,
/// and it differs from what is already on disk. Records it as written when true.
pub(crate) fn claim_write(generation: u64, path: &std::path::Path, bytes: &[u8]) -> bool {
    use std::hash::{Hash, Hasher};
    if GENERATION.load(Ordering::SeqCst) != generation {
        return false;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    let hash = hasher.finish();
    let mut last = LAST_WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    match last.iter_mut().find(|(p, _)| p == path) {
        Some((_, old)) if *old == hash => false,
        Some((_, old)) => {
            *old = hash;
            true
        }
        None => {
            last.push((path.to_owned(), hash));
            true
        }
    }
}

/// Saves session cookies once, `SAVE_DELAY` after the first request. Every page commit in every
/// tab asks, and reading all cookies plus writing the file each time is wasted work.
pub fn save_soon(cx: &mut gpui_kit::App) {
    const SAVE_DELAY: std::time::Duration = std::time::Duration::from_millis(1500);
    if SAVE_PENDING.swap(true, Ordering::SeqCst) {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SAVE_DELAY).await;
        SAVE_PENDING.store(false, Ordering::SeqCst);
        cx.update(|cx| save_session_cookies(cx));
    })
    .detach();
}

/// The file holds cookies, so only its owner may read it.
pub(crate) fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&temp)?.write_all(bytes)?;
    std::fs::rename(temp, path)
}

#[cfg(target_os = "macos")]
pub use mac::{clear_store, clear_store_id, data_store, restore_session_cookies};

/// Writes the session cookies of the default store and of every named session opened in this run to their
/// files, when the web view answers.
pub fn save_session_cookies(cx: &gpui_kit::App) {
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        mac::save_session_cookies();
    }
    #[cfg(not(target_os = "macos"))]
    crate::session_cookies::save(cx);
}

/// `save_session_cookies` when the app ends. Windows and Linux wait for the answer, because nothing reads it
/// later.
pub fn save_session_cookies_at_quit() {
    #[cfg(target_os = "macos")]
    mac::save_session_cookies();
    #[cfg(not(target_os = "macos"))]
    crate::session_cookies::save_at_quit();
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ptr::{NonNull, null_mut};
    use std::sync::atomic::{AtomicBool, Ordering};

    use block2::{Block, RcBlock};
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};

    /// NSPropertyListBinaryFormat_v1_0
    const BINARY_PLIST: usize = 200;

    /// The default `WKWebsiteDataStore`, or a named session's store (the same one wry opens for
    /// `with_data_store_identifier`).
    pub fn data_store(session: Option<&str>) -> Option<Retained<AnyObject>> {
        store_by_id(session.map(crate::browser_session::store_id))
    }

    /// The default store, or the store with this identifier.
    fn store_by_id(id: Option<[u8; 16]>) -> Option<Retained<AnyObject>> {
        // WebKit ends the process when it starts on another thread, as in UI tests.
        objc2::MainThreadMarker::new()?;
        let class = AnyClass::get(c"WKWebsiteDataStore")?;
        // SAFETY: WebKit is linked by wry. This is the main thread; a named store is asked
        // for only where `browser_session::supported` passed (macOS 14+).
        unsafe {
            match id {
                None => msg_send![class, defaultDataStore],
                Some(id) => {
                    let uuid_class = AnyClass::get(c"NSUUID")?;
                    let uuid: objc2::rc::Allocated<AnyObject> = msg_send![uuid_class, alloc];
                    let uuid: Option<Retained<AnyObject>> = msg_send![uuid, initWithUUIDBytes: id.as_ptr()];
                    msg_send![class, dataStoreForIdentifier: &*uuid?]
                }
            }
        }
    }

    /// Removes every kind of website data from a store, then calls `done`. Removing a store alone
    /// left its session cookies alive in the running network process.
    pub fn clear_store(session: Option<&str>, done: impl FnOnce(Result<(), String>) + 'static) {
        clear_store_id(session.map(crate::browser_session::store_id), done);
    }

    /// `clear_store` for a store known only by its identifier.
    pub fn clear_store_id(id: Option<[u8; 16]>, done: impl FnOnce(Result<(), String>) + 'static) {
        let (Some(store), Some(store_class), Some(date_class)) =
            (store_by_id(id), class(c"WKWebsiteDataStore"), class(c"NSDate"))
        else {
            done(Err("could not open the web view's site data, so it is still there".into()));
            return;
        };
        let done = std::cell::Cell::new(Some(done));
        let block = RcBlock::new(move || {
            if let Some(done) = done.take() {
                done(Ok(()));
            }
        });
        let block: &Block<dyn Fn()> = &block;
        // SAFETY: WebKit and Foundation classes on the main thread; the handler is `void (^)(void)`.
        unsafe {
            let types: Retained<AnyObject> = msg_send![store_class, allWebsiteDataTypes];
            let since: Retained<AnyObject> = msg_send![date_class, distantPast];
            let _: () = msg_send![&store, removeDataOfTypes: &*types, modifiedSince: &*since, completionHandler: block];
        }
    }

    fn cookie_store(session: Option<&str>) -> Option<Retained<AnyObject>> {
        let store = data_store(session)?;
        // SAFETY: a WKWebsiteDataStore, on the main thread.
        unsafe { msg_send![&store, httpCookieStore] }
    }

    fn class(name: &std::ffi::CStr) -> Option<&'static AnyClass> {
        AnyClass::get(name)
    }

    pub fn save_session_cookies() {
        let opened = super::OPENED.lock().unwrap_or_else(|e| e.into_inner()).clone();
        save_store_cookies(None);
        for session in &opened {
            save_store_cookies(Some(session));
        }
    }

    fn save_store_cookies(session: Option<&str>) {
        let (Some(store), Some(path)) = (cookie_store(session), super::session_cookies_path(session))
        else {
            return;
        };
        let generation = super::GENERATION.load(Ordering::SeqCst);
        let block = RcBlock::new(move |cookies: NonNull<AnyObject>| {
            // SAFETY: WebKit passes an NSArray<NSHTTPCookie>.
            unsafe { write_session_cookies(cookies.as_ref(), generation, &path) };
        });
        let block: &Block<dyn Fn(NonNull<AnyObject>)> = &block;
        // SAFETY: getAllCookies:는 (NSArray *) -> void 블록을 받는다.
        unsafe {
            let _: () = msg_send![&store, getAllCookies: block];
        }
    }

    unsafe fn write_session_cookies(cookies: &AnyObject, generation: u64, path: &std::path::Path) {
        let (Some(array), Some(serializer)) = (
            class(c"NSMutableArray"),
            class(c"NSPropertyListSerialization"),
        ) else {
            return;
        };
        // SAFETY: 모두 Foundation 객체이고 메인 스레드다.
        unsafe {
            let list: Retained<AnyObject> = msg_send![array, array];
            let count: usize = msg_send![cookies, count];
            for i in 0..count {
                let cookie: *mut AnyObject = msg_send![cookies, objectAtIndex: i];
                let session: Bool = msg_send![cookie, isSessionOnly];
                if session.as_bool() {
                    let properties: *mut AnyObject = msg_send![cookie, properties];
                    if !properties.is_null() {
                        let _: () = msg_send![&list, addObject: properties];
                    }
                }
            }
            let data: Option<Retained<AnyObject>> = msg_send![
                serializer,
                dataWithPropertyList: &*list,
                format: BINARY_PLIST,
                options: 0usize,
                error: null_mut::<*mut AnyObject>()
            ];
            let Some(data) = data else { return };
            let length: usize = msg_send![&data, length];
            let bytes: *const u8 = msg_send![&data, bytes];
            let bytes = if length == 0 || bytes.is_null() {
                &[][..]
            } else {
                std::slice::from_raw_parts(bytes, length)
            };
            if super::claim_write(generation, path, bytes) {
                let _ = super::write_private(path, bytes);
            }
        }
    }

    /// Puts back the session cookies written in the last run, once per store and run.
    pub fn restore_session_cookies(session: Option<&str>) {
        static DONE: AtomicBool = AtomicBool::new(false);
        let first = match session {
            None => !DONE.swap(true, Ordering::Relaxed),
            Some(name) => super::first_open(name),
        };
        if !first {
            return;
        }
        let Some(bytes) = super::session_cookies_path(session).and_then(|p| std::fs::read(p).ok())
        else {
            return;
        };
        let (Some(store), Some(data_class), Some(serializer), Some(cookie_class)) = (
            cookie_store(session),
            class(c"NSData"),
            class(c"NSPropertyListSerialization"),
            class(c"NSHTTPCookie"),
        ) else {
            return;
        };
        let (Some(array_class), Some(dict_class)) = (class(c"NSArray"), class(c"NSDictionary"))
        else {
            return;
        };
        // SAFETY: 파일은 cozzle이 쓴 plist지만 고쳐졌을 수 있어 종류를 확인하고 쓴다.
        unsafe {
            let data: Retained<AnyObject> = msg_send![
                data_class,
                dataWithBytes: bytes.as_ptr().cast::<std::ffi::c_void>(),
                length: bytes.len()
            ];
            let list: Option<Retained<AnyObject>> = msg_send![
                serializer,
                propertyListWithData: &*data,
                options: 0usize,
                format: null_mut::<usize>(),
                error: null_mut::<*mut AnyObject>()
            ];
            let Some(list) = list else { return };
            let is_array: Bool = msg_send![&list, isKindOfClass: array_class];
            if !is_array.as_bool() {
                return;
            }
            let count: usize = msg_send![&list, count];
            for i in 0..count {
                let properties: *mut AnyObject = msg_send![&list, objectAtIndex: i];
                let is_dict: Bool = msg_send![properties, isKindOfClass: dict_class];
                if !is_dict.as_bool() {
                    continue;
                }
                let cookie: Option<Retained<AnyObject>> =
                    msg_send![cookie_class, cookieWithProperties: properties];
                if let Some(cookie) = cookie {
                    let done: Option<&Block<dyn Fn()>> = None;
                    let _: () = msg_send![&store, setCookie: &*cookie, completionHandler: done];
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{COOKIE_FILE, GENERATION, claim_write, forget_all_session_cookies, forget_session_cookies, session_cookies_path};
    use std::path::Path;
    use std::sync::atomic::Ordering;

    #[test]
    fn a_cookie_read_from_before_clearing_is_not_written() {
        let (default, qa) = (Path::new("/t/default.plist"), Path::new("/t/qa.plist"));
        let now = GENERATION.load(Ordering::SeqCst);
        assert!(claim_write(now, default, b"a"));
        // The same list again is skipped, but another store's file is its own.
        assert!(!claim_write(now, default, b"a"));
        assert!(claim_write(now, qa, b"a"));
        assert!(claim_write(now, default, b"b"));
        // Site data was cleared while the read was in flight (forget_session_cookies bumps this;
        // calling it here would delete the real file).
        GENERATION.fetch_add(1, Ordering::SeqCst);
        assert!(!claim_write(now, default, b"c"));
    }

    #[test]
    fn clearing_everything_deletes_every_sessions_cookie_file() {
        let Some(_home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::clearing_everything_deletes_every_sessions_cookie_file"
        )) else {
            return;
        };
        let default = session_cookies_path(None).expect("home");
        let qa = session_cookies_path(Some("qa")).expect("home");
        std::fs::create_dir_all(qa.parent().expect("has a folder")).expect("temp home is writable");
        std::fs::write(&default, b"d").expect("temp home is writable");
        std::fs::write(&qa, b"q").expect("temp home is writable");
        assert_eq!(forget_all_session_cookies(), Ok(()));
        assert!(!qa.exists() && !default.exists());
        assert_eq!(forget_session_cookies(Some("qa")), Ok(()), "nothing left to delete");
        // A sign-in that stays on disk is told.
        std::fs::create_dir_all(&qa).expect("temp home is writable");
        let error = forget_session_cookies(Some("qa")).expect_err("a folder is no file");
        assert!(error.contains(&format!("qa.{COOKIE_FILE}")), "{error}");
    }

    #[test]
    fn each_session_keeps_its_cookies_in_its_own_file() {
        let default = session_cookies_path(None).expect("home");
        let qa = session_cookies_path(Some("qa")).expect("home");
        assert_ne!(default, qa);
        assert!(qa.ends_with(format!("browser-sessions/qa.{COOKIE_FILE}")));
    }
}
