//! New windows of the system web view on Windows.
//!
//! WebView2 links a page to the one that opened it only when the app hands it a web view for the window. The page
//! that asked waits until then (`Request`). Nothing is made inside the event, because gpui and the web contexts of
//! `browser` may be in use further up the stack: the app makes the tab on the normal path (`Browser::adopt`).

use std::cell::Cell;
use std::rc::Rc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Controller, ICoreWebView2Deferral, ICoreWebView2Environment,
    ICoreWebView2NewWindowRequestedEventArgs, ICoreWebView2WindowFeatures,
};
use webview2_com::{
    FocusChangedEventHandler, NewWindowRequestedEventHandler, WindowCloseRequestedEventHandler, take_pwstr,
};
use windows::core::{BOOL, PWSTR, Result};

pub struct Callbacks {
    /// Takes a new window to the app. One that is dropped is refused.
    pub open: Box<dyn Fn(NewPage)>,
    /// The page closed itself. None for an ordinary tab.
    pub closed: Option<Box<dyn Fn()>>,
    /// The page no longer gets the keys.
    pub lost_keyboard: Rc<dyn Fn()>,
}

/// How the page asked for the new window.
pub struct NewPage {
    pub url: String,
    /// Asked for with pop-up features (`width`, `popup` and so on), not as a new tab.
    pub is_popup: bool,
    /// CSS pixels, each only when the page named it.
    pub size: (Option<f32>, Option<f32>),
    /// Right after a click or key press in the page. An agent's script counts too.
    pub by_user: bool,
    pub request: Request,
}

/// A page that waits for its new window. It goes on when this is dropped. When no window was handed over, its
/// `window.open` answers null.
pub struct Request {
    pub environment: ICoreWebView2Environment,
    args: ICoreWebView2NewWindowRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
}

impl Request {
    /// Makes `webview` the window, which starts to load now. It needs the environment and the profile of the page that
    /// asked, its scripts have to be in place, and it must not have opened anything yet.
    pub fn hand_over(self, webview: &ICoreWebView2) -> Result<()> {
        // SAFETY: WebView2 public API on the UI thread, while the deferral holds the event args.
        unsafe { self.args.SetNewWindow(webview) }
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        // SAFETY: as above. Called once.
        let _ = unsafe { self.deferral.Complete() };
    }
}

/// Whether the page of a web view gets the keys. Its window belongs to another process, so WebView2 tells.
#[derive(Default)]
pub struct Keyboard {
    is_held: Cell<bool>,
    /// The page closed itself. Its window is gone then, and the keys went with it.
    is_closing: Cell<bool>,
}

impl Keyboard {
    /// For a page that closed itself: whether it got the keys until then.
    pub fn is_held(&self) -> bool {
        self.is_held.get()
    }

    fn set(&self, is_held: bool) {
        if !self.is_closing.get() {
            self.is_held.set(is_held);
        }
    }
}

/// Watches the keyboard of the page of `webview` and the windows it opens.
pub fn attach(
    webview: &ICoreWebView2,
    controller: &ICoreWebView2Controller,
    environment: &ICoreWebView2Environment,
    callbacks: Callbacks,
) -> Result<Rc<Keyboard>> {
    let Callbacks { open, closed, lost_keyboard: lost } = callbacks;
    let mut token = 0;

    let environment = environment.clone();
    let asked = NewWindowRequestedEventHandler::create(Box::new(
        move |_, args: Option<ICoreWebView2NewWindowRequestedEventArgs>| {
            let Some(args) = args else { return Ok(()) };
            let (mut url, mut by_user) = (PWSTR::null(), BOOL::default());
            // SAFETY: WebView2 event args on the UI thread; the string is taken and freed once.
            let (url, features, deferral) = unsafe {
                // Else WebView2 opens a window of its own for one that is refused.
                args.SetHandled(true)?;
                args.Uri(&mut url)?;
                args.IsUserInitiated(&mut by_user)?;
                (take_pwstr(url), args.WindowFeatures()?, args.GetDeferral()?)
            };
            let request = Request { environment: environment.clone(), args, deferral };
            let (is_popup, size) = shape(&features)?;
            open(NewPage { url, is_popup, size, by_user: by_user.as_bool(), request });
            Ok(())
        },
    ));
    // SAFETY: WebView2 public API on the UI thread. The web view keeps the handler alive.
    unsafe { webview.add_NewWindowRequested(&asked, &mut token)? };

    let keyboard = Rc::new(Keyboard::default());
    let changed = |is_held: bool| {
        let (keyboard, lost) = (keyboard.clone(), lost.clone());
        FocusChangedEventHandler::create(Box::new(move |_, _| {
            keyboard.set(is_held);
            if !is_held {
                lost();
            }
            Ok(())
        }))
    };
    // SAFETY: as above.
    unsafe {
        controller.add_GotFocus(&changed(true), &mut token)?;
        controller.add_LostFocus(&changed(false), &mut token)?;
    }

    if let Some(closed) = closed {
        let keyboard = keyboard.clone();
        let close = WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
            keyboard.is_closing.set(true);
            closed();
            Ok(())
        }));
        // SAFETY: as above.
        unsafe { webview.add_WindowCloseRequested(&close, &mut token)? };
    }
    Ok(keyboard)
}

/// Whether the window is a pop-up, and its size.
fn shape(features: &ICoreWebView2WindowFeatures) -> Result<(bool, (Option<f32>, Option<f32>))> {
    /// WebView2 raises each side to it, also one that the page did not name.
    const LEAST: u32 = 100;
    let (mut has_toolbar, mut has_size) = (BOOL::default(), BOOL::default());
    let (mut width, mut height) = (0, 0);
    // SAFETY: WebView2 public API on the UI thread.
    unsafe {
        // The toolbar and the other bars are off in pop-ups only.
        features.ShouldDisplayToolbar(&mut has_toolbar)?;
        features.HasSize(&mut has_size)?;
        features.Width(&mut width)?;
        features.Height(&mut height)?;
    }
    let side = |side: u32| (has_size.as_bool() && side > LEAST).then_some(side as f32);
    Ok((!has_toolbar.as_bool(), (side(width), side(height))))
}

#[cfg(test)]
mod tests {
    use super::Keyboard;

    #[test]
    fn a_page_that_closed_itself_had_the_keys_until_then() {
        let keyboard = Keyboard::default();
        assert!(!keyboard.is_held());
        keyboard.set(true);
        keyboard.set(false);
        assert!(!keyboard.is_held(), "the user clicked somewhere else");
        keyboard.set(true);
        keyboard.is_closing.set(true);
        // Its window is destroyed before its tab goes.
        keyboard.set(false);
        assert!(keyboard.is_held());
    }
}
