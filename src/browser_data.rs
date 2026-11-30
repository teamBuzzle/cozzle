//! 브라우저 탭의 웹사이트 데이터(쿠키·localStorage·IndexedDB)를 껐다 켜도 남게 한다.
//!
//! macOS(WKWebView)는 기본 저장소가 이미 디스크에 남는다. 위치는 앱 번들 ID(개발 실행이면
//! 실행 파일 이름)를 따라 `~/Library/WebKit/<이름>`과 `~/Library/HTTPStorages/<이름>`이다.
//! 다만 만료 시각이 없는 세션 쿠키는 앱이 끝나면 WebKit이 버린다. 로그인을 세션 쿠키로만
//! 들고 있는 사이트가 많아서, 세션 쿠키는 따로 적어 두었다가 다음 실행의 첫 브라우저 탭 전에 되돌린다.
//! Windows(WebView2)와 Linux(WebKitGTK)는 데이터 폴더를 주지 않으면 실행 파일 옆에 두거나
//! 쿠키를 아예 남기지 않아서, 사용자 데이터 폴더 아래 cozzle 폴더를 준다.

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

/// 세션 쿠키를 적어 두는 파일. 다른 설정과 같은 폴더다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn session_cookies_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".config/cozzle/browser-session-cookies.plist"))
}

/// Bumped when site data is cleared. A cookie read that started before that must not write its
/// (old) cookies back afterwards.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// Hash of the last file written, so an unchanged cookie list is not written again.
static LAST_WRITTEN: Mutex<Option<u64>> = Mutex::new(None);
/// A save is already scheduled (`save_soon`).
static SAVE_PENDING: AtomicBool = AtomicBool::new(false);

/// 세션 쿠키 파일을 지운다. 사이트 데이터를 지울 때 함께 부른다.
pub fn forget_session_cookies() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    *LAST_WRITTEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if let Some(path) = session_cookies_path() {
        let _ = std::fs::remove_file(path);
    }
}

/// Whether a cookie list read in `generation` should be written: site data was not cleared since,
/// and it differs from what is already on disk. Records it as written when true.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn claim_write(generation: u64, bytes: &[u8]) -> bool {
    use std::hash::{Hash, Hasher};
    if GENERATION.load(Ordering::SeqCst) != generation {
        return false;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    let hash = hasher.finish();
    let mut last = LAST_WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    if *last == Some(hash) {
        return false;
    }
    *last = Some(hash);
    true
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
        save_session_cookies();
    })
    .detach();
}

/// 쿠키를 지니는 파일이라 본인만 읽게 쓴다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("plist.tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&temp)?.write_all(bytes)?;
    std::fs::rename(temp, path)
}

#[cfg(target_os = "macos")]
pub use mac::{restore_session_cookies, save_session_cookies};

#[cfg(not(target_os = "macos"))]
pub fn save_session_cookies() {}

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

    /// wry가 쓰는 기본 저장소(`WKWebsiteDataStore.defaultDataStore`)의 쿠키 저장소.
    fn cookie_store() -> Option<Retained<AnyObject>> {
        let class = AnyClass::get(c"WKWebsiteDataStore")?;
        // SAFETY: WebKit은 wry가 링크한다. 메인 스레드에서만 부른다.
        unsafe {
            let store: Option<Retained<AnyObject>> = msg_send![class, defaultDataStore];
            msg_send![&store?, httpCookieStore]
        }
    }

    fn class(name: &std::ffi::CStr) -> Option<&'static AnyClass> {
        AnyClass::get(name)
    }

    /// 지금 있는 세션 쿠키를 파일에 적는다. 쿠키 저장소가 답을 주면 그때 쓴다.
    pub fn save_session_cookies() {
        let Some(store) = cookie_store() else { return };
        let generation = super::GENERATION.load(Ordering::SeqCst);
        let block = RcBlock::new(move |cookies: NonNull<AnyObject>| {
            // SAFETY: WebKit이 NSArray<NSHTTPCookie>를 넘긴다.
            unsafe { write_session_cookies(cookies.as_ref(), generation) };
        });
        let block: &Block<dyn Fn(NonNull<AnyObject>)> = &block;
        // SAFETY: getAllCookies:는 (NSArray *) -> void 블록을 받는다.
        unsafe {
            let _: () = msg_send![&store, getAllCookies: block];
        }
    }

    unsafe fn write_session_cookies(cookies: &AnyObject, generation: u64) {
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
            if let Some(path) = super::session_cookies_path()
                && super::claim_write(generation, bytes)
            {
                let _ = super::write_private(&path, bytes);
            }
        }
    }

    /// 지난 실행에서 적어 둔 세션 쿠키를 되돌린다. 실행마다 한 번만 한다.
    pub fn restore_session_cookies() {
        static DONE: AtomicBool = AtomicBool::new(false);
        if DONE.swap(true, Ordering::Relaxed) {
            return;
        }
        let Some(bytes) = super::session_cookies_path().and_then(|p| std::fs::read(p).ok()) else {
            return;
        };
        let (Some(store), Some(data_class), Some(serializer), Some(cookie_class)) = (
            cookie_store(),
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
    use super::{GENERATION, claim_write};
    use std::sync::atomic::Ordering;

    #[test]
    fn a_cookie_read_from_before_clearing_is_not_written() {
        let now = GENERATION.load(Ordering::SeqCst);
        assert!(claim_write(now, b"a"));
        // The same list again is skipped.
        assert!(!claim_write(now, b"a"));
        assert!(claim_write(now, b"b"));
        // Site data was cleared while the read was in flight (forget_session_cookies bumps this;
        // calling it here would delete the real file).
        GENERATION.fetch_add(1, Ordering::SeqCst);
        assert!(!claim_write(now, b"c"));
    }
}
