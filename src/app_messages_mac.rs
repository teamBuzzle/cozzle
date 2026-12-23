//! Holds back what AppKit tells gpui's window while the app is borrowed.
//!
//! gpui holds the lock of its window while it changes the views in it. A message that AppKit sends from inside such a
//! change would wait for the same lock, and cozzle would stop for good.

use std::sync::OnceLock;
use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime, MainThreadBound};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{MainThreadMarker, msg_send, sel};

/// Not at once: a loop that runs while the app is borrowed would come back here and spin.
const RETRY: Duration = Duration::from_millis(10);

type Message = unsafe extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject);

/// The messages that can come from inside a change. gpui does not read their notification but asks the window how it is
/// now, so they can come later.
fn messages() -> [Sel; 3] {
    [sel!(windowDidBecomeKey:), sel!(windowDidResignKey:), sel!(windowDidChangeOcclusionState:)]
}

/// gpui's methods for `messages`.
static GPUI: [OnceLock<Imp>; 3] = [const { OnceLock::new() }; 3];

/// Call once on the main thread, before the first window opens.
pub fn install() {
    for (name, gpui) in messages().into_iter().zip(&GPUI) {
        let Some(method) = AnyClass::get(c"GPUIWindow").and_then(|class| class.instance_method(name)) else {
            // Only after a gpui update that renamed it; the test below fails then.
            eprintln!("cozzle: gpui's window has no {name:?}; closing a page may stop the app");
            continue;
        };
        gpui.get_or_init(|| {
            let ours: Message = hold;
            // SAFETY: AppKit's signature for each of them.
            unsafe { method.set_implementation(std::mem::transmute::<Message, Imp>(ours)) }
        });
    }
}

unsafe extern "C-unwind" fn hold(window: &AnyObject, name: Sel, notification: *mut AnyObject) {
    let Some(mtm) = MainThreadMarker::new().filter(|_| crate::app_borrow::is_borrowed()) else {
        let at = messages().iter().position(|message| *message == name);
        let Some(gpui) = at.and_then(|at| GPUI[at].get()) else { return };
        // SAFETY: the method this window had before `install`, with the arguments of a call to it.
        return unsafe { std::mem::transmute::<Imp, Message>(*gpui)(window, name, notification) };
    };
    // SAFETY: a live window, on the main thread.
    let window: Retained<AnyObject> = unsafe { msg_send![window, self] };
    let window = MainThreadBound::new(window, mtm);
    let again = move || {
        let Some(mtm) = MainThreadMarker::new() else { return };
        // SAFETY: as above. The notification is gone by now.
        unsafe { hold(window.get(mtm), name, std::ptr::null_mut()) };
    };
    let when = DispatchTime::try_from(RETRY).unwrap_or(DispatchTime::NOW);
    DispatchQueue::main().after(when, again).ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpui_takes_these_messages() {
        let class = AnyClass::get(c"GPUIWindow").expect("gpui's window class");
        for name in messages() {
            assert!(class.instance_method(name).is_some(), "{name:?}");
        }
    }
}
