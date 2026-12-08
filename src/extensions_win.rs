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
/// removals have answered.
pub fn clear(
    profile: &ICoreWebView2Profile7,
    then: impl FnOnce() + 'static,
) -> windows::core::Result<()> {
    let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |_, list| {
        let mut extensions = Vec::new();
        if let Some(list) = list {
            let mut count = 0u32;
            // SAFETY: the list WebView2 handed over, read on the UI thread.
            unsafe { list.Count(&mut count)? };
            for i in 0..count {
                // SAFETY: as above; `i` is below the count.
                extensions.push(unsafe { list.GetValueAtIndex(i)? });
            }
        }
        remove_each(extensions, then);
        Ok(())
    }));
    // SAFETY: WebView2 public API on the UI thread. WebView2 keeps the handler until it answers.
    unsafe { profile.GetBrowserExtensions(&handler) }
}

/// Removes `extensions`, then calls `then` after the last answer (at once when there are none).
fn remove_each(extensions: Vec<ICoreWebView2BrowserExtension>, then: impl FnOnce() + 'static) {
    let left = Rc::new(Cell::new(extensions.len()));
    let then = Rc::new(Cell::new(Some(then)));
    let finish = move || {
        if let Some(then) = then.take() {
            then();
        }
    };
    if extensions.is_empty() {
        finish();
        return;
    }
    let finish = Rc::new(finish);
    for extension in extensions {
        let (left, finish) = (left.clone(), finish.clone());
        let done = move || {
            left.set(left.get() - 1);
            if left.get() == 0 {
                finish();
            }
        };
        let handler = BrowserExtensionRemoveCompletedHandler::create(Box::new({
            let done = done.clone();
            move |_| {
                done();
                Ok(())
            }
        }));
        // SAFETY: WebView2 public API on the UI thread.
        if unsafe { extension.Remove(&handler) }.is_err() {
            done();
        }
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

/// Removes one extension that `add` gave back.
pub fn remove(extension: &ICoreWebView2BrowserExtension) {
    let handler = BrowserExtensionRemoveCompletedHandler::create(Box::new(|_| Ok(())));
    // SAFETY: WebView2 public API on the UI thread.
    unsafe { extension.Remove(&handler) }.ok();
}
