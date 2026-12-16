//! Browser extensions on Windows: unpacked extension folders added to the WebView2 profile
//! (`ICoreWebView2Profile7`), which every tab shares. The environment must allow them
//! (`with_browser_extensions_enabled`), the same for every tab, or WebView2 refuses the next one.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2_13, ICoreWebView2BrowserExtension, ICoreWebView2Profile7,
};
use webview2_com::{
    BrowserExtensionRemoveCompletedHandler, ProfileAddBrowserExtensionCompletedHandler,
    ProfileGetBrowserExtensionsCompletedHandler, take_pwstr,
};
use windows::core::{HSTRING, Interface as _, PWSTR};

/// The profile of `webview`, where extensions are added. Fails on a WebView2 runtime without
/// extension support.
pub fn profile(webview: &ICoreWebView2) -> windows::core::Result<ICoreWebView2Profile7> {
    // SAFETY: WebView2 public API on the UI thread.
    unsafe { webview.cast::<ICoreWebView2_13>()?.Profile()?.cast() }
}

/// Removes every extension of the profile, also ones a past run left, then calls `then`: Ok when only
/// WebView2's own are left, else the ids of the others (none when WebView2 gave no list). Its own refuse
/// to go (`super::is_built_in`), so a second, fresh list must say the same.
pub fn clear(
    profile: &ICoreWebView2Profile7,
    then: impl FnOnce(Result<(), Vec<String>>) + 'static,
) -> windows::core::Result<()> {
    clear_pass(profile, false, Box::new(then))
}

type Cleared = Box<dyn FnOnce(Result<(), Vec<String>>)>;

fn clear_pass(profile: &ICoreWebView2Profile7, is_second: bool, then: Cleared) -> windows::core::Result<()> {
    let again = profile.clone();
    let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |listed, list| {
        let Some(list) = list.filter(|_| listed.is_ok()) else {
            then(Err(Vec::new()));
            return Ok(());
        };
        let mut count = 0u32;
        // SAFETY: the list WebView2 handed over, read on the UI thread.
        let extensions = unsafe { list.Count(&mut count) }.and_then(|()| {
            // SAFETY: as above; `i` is below the count.
            (0..count).map(|i| unsafe { list.GetValueAtIndex(i) }).collect::<Result<Vec<_>, _>>()
        });
        let Ok(extensions) = extensions else {
            then(Err(Vec::new()));
            return Ok(());
        };
        remove_each(extensions, move |left| {
            if !left.others.is_empty() {
                then(Err(left.others));
            } else if is_second || !left.built_in {
                then(Ok(()));
            } else {
                // Shared, so that `then` also hears when the second list cannot be asked for.
                let then = Rc::new(Cell::new(Some(then)));
                let answer = then.clone();
                let done = Box::new(move |left| {
                    if let Some(then) = answer.take() {
                        then(left);
                    }
                });
                if clear_pass(&again, true, done).is_err()
                    && let Some(then) = then.take()
                {
                    then(Err(Vec::new()));
                }
            }
        });
        Ok(())
    }));
    // SAFETY: WebView2 public API on the UI thread. WebView2 keeps the handler until it answers.
    unsafe { profile.GetBrowserExtensions(&handler) }
}

/// What removing a list of extensions left in the profile.
#[derive(Default)]
struct Left {
    /// WebView2's own, which it refuses to remove.
    built_in: bool,
    /// Ids of all others.
    others: Vec<String>,
}

/// Removes `extensions`, then calls `then` after the last answer (at once when there are none).
fn remove_each(extensions: Vec<ICoreWebView2BrowserExtension>, then: impl FnOnce(Left) + 'static) {
    if extensions.is_empty() {
        then(Left::default());
        return;
    }
    let open = Rc::new(Cell::new(extensions.len()));
    let left = Rc::new(RefCell::new(Left::default()));
    let then = Rc::new(Cell::new(Some(then)));
    for extension in extensions {
        let (open, left, then) = (open.clone(), left.clone(), then.clone());
        let id = id(&extension);
        remove(&extension, move |removed| {
            if let Err(error) = removed {
                if crate::extensions::is_built_in(&id, error.code().0) {
                    left.borrow_mut().built_in = true;
                } else {
                    eprintln!("cozzle: WebView2 did not remove the extension {id:?}: {error}");
                    left.borrow_mut().others.push(id);
                }
            }
            open.set(open.get() - 1);
            if open.get() == 0
                && let Some(then) = then.take()
            {
                then(left.take());
            }
        });
    }
}

/// The id WebView2 gives the extension, empty when it gives none.
pub fn id(extension: &ICoreWebView2BrowserExtension) -> String {
    let mut value = PWSTR::null();
    // SAFETY: WebView2 public API on the UI thread. `take_pwstr` frees the string once.
    unsafe { extension.Id(&mut value) }.map(|()| take_pwstr(value)).unwrap_or_default()
}

/// Adds the unpacked extension in `folder` to the profile. `done` gets it, or why WebView2 refused.
pub fn add(
    profile: &ICoreWebView2Profile7,
    folder: &Path,
    done: impl FnOnce(Result<ICoreWebView2BrowserExtension, String>) + 'static,
) {
    let done = Rc::new(Cell::new(Some(done)));
    let answer = done.clone();
    let handler =
        ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |result, extension| {
            let added = result
                .map_err(|e| e.message())
                .and_then(|()| extension.ok_or_else(|| "WebView2 added nothing".to_owned()));
            if let Some(done) = answer.take() {
                done(added);
            }
            Ok(())
        }));
    // SAFETY: WebView2 public API on the UI thread.
    let started = unsafe { profile.AddBrowserExtension(&HSTRING::from(folder), &handler) };
    if let (Err(error), Some(done)) = (started, done.take()) {
        done(Err(error.message()));
    }
}

/// Removes one extension. `done` gets whether WebView2 removed it, or its reason.
pub fn remove(extension: &ICoreWebView2BrowserExtension, done: impl FnOnce(windows::core::Result<()>) + 'static) {
    let done = Rc::new(Cell::new(Some(done)));
    let answer = done.clone();
    let handler = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |result| {
        if let Some(done) = answer.take() {
            done(result);
        }
        Ok(())
    }));
    // SAFETY: WebView2 public API on the UI thread.
    let started = unsafe { extension.Remove(&handler) };
    if let (Err(error), Some(done)) = (started, done.take()) {
        done(Err(error));
    }
}
