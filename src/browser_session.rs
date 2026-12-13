//! Named browser sessions: tabs opened with `--session <name>` keep cookies, localStorage and
//! IndexedDB apart from the default store, so an agent can sign in with a test account without
//! signing the user out. A session survives restarts like the default store.
//!
//! macOS 14+ gives each name its own `WKWebsiteDataStore` (identified by a UUID derived from the
//! name); Windows and Linux give each name its own web view data folder.

use std::path::PathBuf;

/// The longest session name. Names are shown on the tab, so they stay short.
const MAX_NAME: usize = 32;

/// A session name is a short word: letters, digits, `-` and `_`. It becomes part of a folder and a
/// file name, so nothing else is allowed.
pub fn check_name(name: &str) -> Result<(), String> {
    let is_word = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if name.is_empty() || name.len() > MAX_NAME || !is_word {
        return Err(format!(
            "invalid session name {name:?}: use 1-{MAX_NAME} letters, digits, - or _"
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
    let default = crate::browser_data::data_dir()?;
    Some(default.parent()?.join("browser-sessions").join(name))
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

/// Deletes the stored data of a session. Its tabs must be closed first: a store in use cannot be
/// removed. `done` gets the result on the main thread (macOS) or right away.
pub fn delete(name: &str, done: impl FnOnce(Result<(), String>) + Send + 'static) {
    crate::browser_data::forget_session_cookies(Some(name));
    #[cfg(target_os = "macos")]
    {
        use wry::WebViewExtDarwin as _;
        let id = store_id(name);
        // Clearing is what signs the session out. Removing the emptied store also frees its folder,
        // but WebKit refuses while it still holds the store from this run ("currently opened"); the
        // empty store is then removed on a later delete, so that refusal is not an error.
        crate::browser_data::clear_store(Some(name), move || {
            wry::WebView::remove_data_store(&id, |_| {});
            done(Ok(()));
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        let result = match data_dir(name) {
            Some(dir) if dir.exists() => std::fs::remove_dir_all(&dir)
                .map_err(|e| format!("could not delete {}: {e}", dir.display())),
            _ => Ok(()),
        };
        done(result);
    }
}

#[cfg(test)]
mod tests {
    use super::{check_name, store_id};

    #[test]
    fn session_names_are_short_plain_words() {
        assert!(check_name("qa").is_ok());
        assert!(check_name("qa-editor_2").is_ok());
        for bad in ["", "../x", "a b", "a/b", "한글", &"x".repeat(33)] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn each_name_has_its_own_stable_store() {
        assert_eq!(store_id("qa"), store_id("qa"));
        assert_ne!(store_id("qa"), store_id("admin"));
        assert_eq!(store_id("qa")[6] >> 4, 4, "UUID version 4");
    }
}
