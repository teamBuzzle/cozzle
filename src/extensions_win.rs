//! Browser extensions on Windows: unpacked extension folders added to the WebView2 profile
//! (`ICoreWebView2Profile7`), which every tab shares. The environment must allow them
//! (`with_browser_extensions_enabled`), the same for every tab, or WebView2 refuses the next one.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2_13, ICoreWebView2BrowserExtension, ICoreWebView2Profile7,
};
use webview2_com::{
    BrowserExtensionRemoveCompletedHandler, ProfileAddBrowserExtensionCompletedHandler,
    ProfileGetBrowserExtensionsCompletedHandler,
};
use windows::core::{HSTRING, Interface as _};

/// The profile of `webview`, where extensions are added. Fails on a WebView2 runtime without
/// extension support.
pub fn profile(webview: &ICoreWebView2) -> windows::core::Result<ICoreWebView2Profile7> {
    // SAFETY: WebView2 public API on the UI thread.
    unsafe { webview.cast::<ICoreWebView2_13>()?.Profile()?.cast() }
}

/// Removes every extension of the profile, also ones a past run left, then calls `then` once all
/// removals have answered, with whether every one of them worked.
pub fn clear(
    profile: &ICoreWebView2Profile7,
    then: impl FnOnce(bool) + 'static,
) -> windows::core::Result<()> {
    let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |listed, list| {
        let Some(list) = list.filter(|_| listed.is_ok()) else {
            then(false);
            return Ok(());
        };
        let mut count = 0u32;
        // SAFETY: the list WebView2 handed over, read on the UI thread.
        let extensions = unsafe { list.Count(&mut count) }.and_then(|()| {
            // SAFETY: as above; `i` is below the count.
            (0..count).map(|i| unsafe { list.GetValueAtIndex(i) }).collect::<Result<Vec<_>, _>>()
        });
        match extensions {
            Ok(extensions) => remove_each(extensions, then),
            Err(_) => then(false),
        }
        Ok(())
    }));
    // SAFETY: WebView2 public API on the UI thread. WebView2 keeps the handler until it answers.
    unsafe { profile.GetBrowserExtensions(&handler) }
}

/// Removes `extensions`, then calls `then` after the last answer (at once when there are none)
/// with whether all of them were removed.
fn remove_each(extensions: Vec<ICoreWebView2BrowserExtension>, then: impl FnOnce(bool) + 'static) {
    if extensions.is_empty() {
        then(true);
        return;
    }
    let left = Rc::new(Cell::new(extensions.len()));
    let all_ok = Rc::new(Cell::new(true));
    let then = Rc::new(Cell::new(Some(then)));
    for extension in extensions {
        let (left, all_ok, then) = (left.clone(), all_ok.clone(), then.clone());
        remove(&extension, move |ok| {
            all_ok.set(all_ok.get() && ok);
            left.set(left.get() - 1);
            if left.get() == 0
                && let Some(then) = then.take()
            {
                then(all_ok.get());
            }
        });
    }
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

/// Removes one extension. `done` gets whether WebView2 removed it.
pub fn remove(extension: &ICoreWebView2BrowserExtension, done: impl FnOnce(bool) + 'static) {
    let done = Rc::new(Cell::new(Some(done)));
    let answer = done.clone();
    let handler = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |result| {
        if let Some(done) = answer.take() {
            done(result.is_ok());
        }
        Ok(())
    }));
    // SAFETY: WebView2 public API on the UI thread.
    let started = unsafe { extension.Remove(&handler) };
    if let (Err(_), Some(done)) = (started, done.take()) {
        done(false);
    }
}
