//! Named browser sessions: tabs opened with `--session <name>` keep cookies, localStorage and
//! IndexedDB apart from the default store, so an agent can sign in with a test account without
//! signing the user out. A session survives restarts like the default store.
//!
//! macOS 14+ gives each name its own `WKWebsiteDataStore` (identified by a UUID derived from the
//! name); Windows and Linux give each name its own web view data folder.

use std::path::PathBuf;

/// The longest session name. Names are shown on the tab, so they stay short.
const MAX_NAME: usize = 32;

/// A session name is a short word: lowercase letters, digits, `-` and `_`. It becomes part of a
/// folder and a file name, so nothing else is allowed. Capital letters are refused because `QA`
/// and `qa` would be one folder and one cookie file on a file system that ignores letter case,
/// and the two sessions would share their sign-ins.
pub fn check_name(name: &str) -> Result<(), String> {
    let is_word = name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if name.is_empty() || name.len() > MAX_NAME || !is_word {
        return Err(format!(
            "invalid session name {name:?}: use 1-{MAX_NAME} lowercase letters, digits, - or _"
        ));
    }
    Ok(())
}

/// The data store identifier of a session. Derived from the name so it is the same on every
/// launch without a mapping file; prefixed so it never meets another app's identifiers.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn store_id(name: &str) -> [u8; 16] {
    use sha2::Digest as _;
    let digest = sha2::Sha256::digest(format!("cozzle-browser-session:{name}"));
    let mut id = [0u8; 16];
    id.copy_from_slice(&digest[..16]);
    // RFC 4122 version 4 / variant bits, so the bytes form a well-formed UUID.
    id[6] = (id[6] & 0x0f) | 0x40;
    id[8] = (id[8] & 0x3f) | 0x80;
    id
}

/// The web view data folder of a session on Windows and Linux: next to the default one.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn data_dir(name: &str) -> Option<PathBuf> {
    Some(sessions_dir()?.join(name))
}

/// The folder that holds one data folder per session, next to the default one.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn sessions_dir() -> Option<PathBuf> {
    let default = crate::browser_data::data_dir()?;
    Some(default.parent()?.join("browser-sessions"))
}

/// The sessions with a data folder in `dir` and no tab open. Their folders can be deleted; an
/// open session is cleared through its tab instead.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn closed_sessions(dir: &std::path::Path, open: &[String]) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| !open.contains(name))
        .collect()
}

/// Drops the web context kept for `session`. A context holds the session's cookies in memory, so
/// a tab opened after the session was deleted would still be signed in until the app restarts.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn drop_context<T>(contexts: &mut Vec<(Option<String>, T)>, session: &str) {
    contexts.retain(|(name, _)| name.as_deref() != Some(session));
}

/// Whether this system can keep a separate store per session.
pub fn supported() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use objc2::runtime::AnyClass;
        let available = AnyClass::get(c"WKWebsiteDataStore")
            .is_some_and(|class| class.class_method(objc2::sel!(dataStoreForIdentifier:)).is_some());
        if !available {
            return Err("separate browser sessions need macOS 14 or later".into());
        }
    }
    Ok(())
}

/// How long the web view may take to delete site data.
pub const DELETE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// The result of `delete` or `clear_all`: every problem they told, once they are done or `timeout` ended.
/// `forget` deletes the session cookie files again (`browser_data::forget_session_cookies`).
pub async fn finish(
    problems: smol::channel::Receiver<String>,
    timeout: impl Future<Output = ()>,
    forget: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let mut left = Vec::new();
    let all = async {
        while let Ok(problem) = problems.recv().await {
            left.push(problem);
        }
        true
    };
    let late = async {
        timeout.await;
        false
    };
    if !smol::future::or(all, late).await {
        left.push("the web view did not say in time that its site data is gone, so some may be left".to_owned());
    }
    left.extend(forget().err());
    left.dedup();
    if left.is_empty() { Ok(()) } else { Err(left.join("; ")) }
}

/// Deletes the stored data of a session. Its tabs must be closed first: a store in use cannot be
/// removed. `left` gets each problem, and is dropped once everything is done.
pub fn delete(name: &str, left: smol::channel::Sender<String>) {
    // Each problem is told, and keeps nothing else from being deleted.
    if let Err(error) = crate::browser_data::forget_session_cookies(Some(name)) {
        left.try_send(error).ok();
    }
    #[cfg(chromium)]
    if let Err(error) = crate::cef_runtime::delete_stores(|session| session == Some(name)) {
        left.try_send(error).ok();
    }
    #[cfg(target_os = "macos")]
    {
        use wry::WebViewExtDarwin as _;
        // Before macOS 14 the web view has no separate stores, and asking for one ends the app.
        if supported().is_err() {
            return;
        }
        let id = store_id(name);
        // Clearing is what signs the session out. Removing the emptied store also frees its folder,
        // but WebKit refuses while it still holds the store from this run ("currently opened"); the
        // empty store is then removed on a later delete, so that refusal is not an error.
        crate::browser_data::clear_store(Some(name), move |cleared| {
            wry::WebView::remove_data_store(&id, |_| {});
            if let Err(error) = cleared {
                left.try_send(error).ok();
            }
        });
    }
    #[cfg(not(target_os = "macos"))]
    if let Err(error) = delete_folder(name) {
        left.try_send(error).ok();
    }
}

/// Deletes a session's data folder. Its tabs are closed by now, so nothing else uses its web
/// context; dropping that first is what forgets the cookies held in memory.
#[cfg(not(target_os = "macos"))]
fn delete_folder(name: &str) -> Result<(), String> {
    crate::browser::forget_web_context(name);
    match data_dir(name) {
        Some(dir) if dir.exists() => std::fs::remove_dir_all(&dir)
            .map_err(|e| format!("could not delete {}: {e}", dir.display())),
        _ => Ok(()),
    }
}

/// Clears every separate session, for clearing all site data; on macOS also the default store. `open` lists
/// the sessions that have a tab; on Windows and Linux the caller clears those and the default store through
/// the tab, because a data folder in use cannot be deleted. `left` gets each problem, and is dropped once
/// everything is done.
pub fn clear_all(open: &[String], left: smol::channel::Sender<String>) {
    if let Err(error) = crate::browser_data::forget_all_session_cookies() {
        left.try_send(error).ok();
    }
    #[cfg(target_os = "macos")]
    {
        use wry::WebViewExtDarwin as _;
        let _ = open;
        let clearing = left.clone();
        crate::browser_data::clear_store(None, move |cleared| {
            if let Err(error) = cleared {
                clearing.try_send(error).ok();
            }
        });
        // Before macOS 14 there are no separate stores to clear.
        if supported().is_err() {
            return;
        }
        // WebKit lists the stores itself, so one whose name is no longer known is cleared too.
        let problems = left.clone();
        let listed = wry::WebView::fetch_data_store_identifiers(move |ids| {
            for id in ids {
                let clearing = left.clone();
                crate::browser_data::clear_store_id(Some(id), move |cleared| {
                    // Fails while a tab holds the store; the emptied store then stays for reuse.
                    wry::WebView::remove_data_store(&id, |_| {});
                    if let Err(error) = cleared {
                        clearing.try_send(error).ok();
                    }
                });
            }
        });
        if let Err(error) = listed {
            problems.try_send(format!("could not clear the separate sessions: {error}")).ok();
        }
    }
    #[cfg(not(target_os = "macos"))]
    for name in sessions_dir().map(|dir| closed_sessions(&dir, open)).unwrap_or_default() {
        // One folder that cannot be deleted does not keep the others.
        if let Err(error) = delete_folder(&name) {
            left.try_send(error).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{check_name, closed_sessions, drop_context, finish, store_id};

    #[test]
    fn data_counts_as_deleted_only_when_every_part_said_so() {
        use smol::future::{pending, ready};
        let told = |problems: &[&str], is_done: bool, forgotten: Result<(), String>| {
            let (left, receiver) = smol::channel::unbounded();
            for problem in problems {
                left.try_send((*problem).to_owned()).expect("the receiver lives");
            }
            let _open = (!is_done).then_some(left);
            if is_done {
                smol::block_on(finish(receiver, pending(), || forgotten))
            } else {
                smol::block_on(finish(receiver, ready(()), || forgotten))
            }
        };
        assert_eq!(told(&[], true, Ok(())), Ok(()));
        assert_eq!(told(&["a", "b"], true, Err("c".into())), Err("a; b; c".into()));
        // A part that never answers keeps no other problem from being told.
        let late = told(&["a"], false, Ok(())).expect_err("one part never answered");
        assert!(late.starts_with("a; ") && late.contains("in time"), "{late}");
    }

    #[test]
    fn session_names_are_short_plain_words() {
        assert!(check_name("qa").is_ok());
        assert!(check_name("qa-editor_2").is_ok());
        for bad in ["", "../x", "a b", "a/b", "한글", &"x".repeat(33)] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn names_that_differ_only_in_letter_case_cannot_both_exist() {
        // `QA` and `qa` are one folder on a file system that ignores letter case.
        assert!(check_name("qa").is_ok());
        for mixed in ["QA", "Qa", "qa-Editor"] {
            assert!(check_name(mixed).is_err(), "{mixed:?}");
        }
    }

    #[test]
    fn a_deleted_session_loses_its_web_context() {
        let mut contexts = vec![(None, 0), (Some("qa".to_owned()), 1), (Some("admin".to_owned()), 2)];
        drop_context(&mut contexts, "qa");
        let left: Vec<Option<&str>> = contexts.iter().map(|(name, _)| name.as_deref()).collect();
        assert_eq!(left, [None, Some("admin")]);
    }

    #[test]
    fn clearing_everything_finds_each_session_without_a_tab() {
        let dir = std::env::temp_dir().join(format!("cozzle-sessions-{}", std::process::id()));
        for name in ["qa", "admin", "open"] {
            std::fs::create_dir_all(dir.join(name)).expect("temp dir is writable");
        }
        std::fs::write(dir.join("stray-file"), b"").expect("temp dir is writable");
        let mut closed = closed_sessions(&dir, &["open".to_owned()]);
        closed.sort();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(closed, ["admin", "qa"]);
    }

    #[test]
    fn each_name_has_its_own_stable_store() {
        assert_eq!(store_id("qa"), store_id("qa"));
        assert_ne!(store_id("qa"), store_id("admin"));
        assert_eq!(store_id("qa")[6] >> 4, 4, "UUID version 4");
    }
}
