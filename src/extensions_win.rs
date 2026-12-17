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

use crate::extensions::{is_built_in, once};

/// The profile of `webview`, where extensions are added. Fails on a WebView2 runtime without
/// extension support.
pub fn profile(webview: &ICoreWebView2) -> windows::core::Result<ICoreWebView2Profile7> {
    // SAFETY: WebView2 public API on the UI thread.
    unsafe { webview.cast::<ICoreWebView2_13>()?.Profile()?.cast() }
}

/// Removes every extension of the profile, also ones a past run left, then calls `then` with the ids that
/// stayed, WebView2's own left out. One unknown id when WebView2 gives no list.
pub fn clear(profile: &ICoreWebView2Profile7, then: impl FnOnce(Vec<String>) + 'static) {
    let then = once(then);
    let answer = then.clone();
    let unknown = || vec!["?".to_owned()];
    let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |listed, list| {
        let mut count = 0u32;
        let extensions = list.filter(|_| listed.is_ok()).and_then(|list| {
            // SAFETY: WebView2 public API on the UI thread; every index is below the count.
            unsafe { list.Count(&mut count) }.ok()?;
            (0..count).map(|i| unsafe { list.GetValueAtIndex(i) }.ok()).collect::<Option<Vec<_>>>()
        });
        match extensions {
            Some(extensions) => remove_each(extensions, answer.clone()),
            None => answer(unknown()),
        }
        Ok(())
    }));
    // SAFETY: WebView2 public API on the UI thread. WebView2 keeps the handler until it answers.
    if unsafe { profile.GetBrowserExtensions(&handler) }.is_err() {
        then(unknown());
    }
}

/// Removes `extensions`, then calls `then` after the last answer (at once when there are none) with the
/// ids that stayed.
fn remove_each(extensions: Vec<ICoreWebView2BrowserExtension>, then: impl Fn(Vec<String>) + Clone + 'static) {
    if extensions.is_empty() {
        then(Vec::new());
        return;
    }
    let open = Rc::new(Cell::new(extensions.len()));
    let stayed = Rc::new(RefCell::new(Vec::new()));
    for extension in extensions {
        let (open, stayed, then) = (open.clone(), stayed.clone(), then.clone());
        let id = id(&extension);
        remove(&extension, move |removed| {
            if removed.is_err_and(|error| !is_built_in(&id, error.code().0)) {
                stayed.borrow_mut().push(id);
            }
            open.set(open.get() - 1);
            if open.get() == 0 {
                then(stayed.take());
            }
        });
    }
}

/// The id WebView2 gives the extension, empty when it gives none.
fn id(extension: &ICoreWebView2BrowserExtension) -> String {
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
    let done = once(done);
    let answer = done.clone();
    let handler =
        ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |result, extension| {
            let added = result
                .map_err(|e| e.message())
                .and_then(|()| extension.ok_or_else(|| "WebView2 added nothing".to_owned()));
            answer(added);
            Ok(())
        }));
    // SAFETY: WebView2 public API on the UI thread.
    let started = unsafe { profile.AddBrowserExtension(&HSTRING::from(folder), &handler) };
    if let Err(error) = started {
        done(Err(error.message()));
    }
}

/// Removes one extension. `done` gets whether WebView2 removed it, or its reason.
pub fn remove(extension: &ICoreWebView2BrowserExtension, done: impl FnOnce(windows::core::Result<()>) + 'static) {
    let done = once(done);
    let answer = done.clone();
    let handler = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |result| {
        answer(result);
        Ok(())
    }));
    // SAFETY: WebView2 public API on the UI thread.
    let started = unsafe { extension.Remove(&handler) };
    if let Err(error) = started {
        done(Err(error));
    }
}
