//! New windows of the system web view on Linux.
//!
//! WebKitGTK links a page to the one that opened it only when the new web view is made inside the `create` signal, as
//! a relative of the web view that asked. `browser::open_window` makes it there. The signal does not say all that the
//! page asked for; the rest is known right after it (`when_told`).

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use webkit2gtk::glib::object::{Cast as _, ObjectExt as _, ObjectType as _};
use webkit2gtk::glib::translate::IntoGlib as _;
use webkit2gtk::glib::types::StaticType as _;
use webkit2gtk::glib::{self, gobject_ffi};
use webkit2gtk::{
    ContextMenuAction, ContextMenuExt as _, ContextMenuItemExt as _, NavigationType, URIRequestExt as _, WebView,
    WebViewExt as _, WindowPropertiesExt as _, gio,
};

use super::Registered;
use crate::linked_pages::Page;

/// The entries of a page's menu that open a new window.
const OPENS_WINDOW: &[ContextMenuAction] = &[
    ContextMenuAction::OpenLinkInNewWindow,
    ContextMenuAction::OpenImageInNewWindow,
    ContextMenuAction::OpenVideoInNewWindow,
    ContextMenuAction::OpenAudioInNewWindow,
    ContextMenuAction::OpenFrameInNewWindow,
];
/// The new window comes this soon after the choice in the menu.
const MENU_WAIT: Duration = Duration::from_secs(2);

pub struct Callbacks {
    /// Makes the web view of a window this page opens, or returns None to refuse it.
    pub open: Box<dyn Fn(NewPage) -> Option<WebView>>,
    /// The page closed itself. None for an ordinary tab: WebKit lets one with a short history do it too, and that one
    /// stays open.
    pub closed: Option<Box<dyn Fn()>>,
}

/// How the page asked for the new window.
pub struct NewPage {
    /// The web view that asked. The new one must be made as its relative.
    pub opener: WebView,
    pub url: String,
    /// A script asked, so it can be a pop-up. A link or a form opens a plain new tab.
    pub by_script: bool,
    /// Right after a click or key press in the page. An agent's script counts too.
    pub by_user: bool,
}

/// What the engine says about a new window only once it has the web view.
pub struct Told {
    /// The size a pop-up asked for, each side only when the page named it. None for a plain new tab.
    pub size: Option<(Option<f32>, Option<f32>)>,
    pub keeps_opener: bool,
}

pub fn register(webview: &WebView, page: Rc<Page>, callbacks: Callbacks) -> Registered {
    let key = webview.as_ptr() as usize;
    let Callbacks { open, closed } = callbacks;
    let picked = watch_menu(webview);
    webview.connect_create(move |webview, action| {
        let by_menu = picked.take().is_some_and(|at| at.elapsed() < MENU_WAIT);
        let url = action.request().and_then(|request| request.uri()).map(String::from);
        let asked = NewPage {
            opener: webview.clone(),
            url: url.unwrap_or_default(),
            by_script: !by_menu && action.navigation_type() == NavigationType::Other,
            by_user: by_menu || action.is_user_gesture(),
        };
        open(asked).map(|made| made.upcast())
    });
    drop_close_handlers(webview);
    if let Some(closed) = closed {
        webview.connect_close(move |_| {
            super::note_closed(key);
            closed();
        });
    }
    let webview = webview.downgrade();
    Registered::new(key, page, move |is_linked| {
        let Some(webview) = webview.upgrade() else { return true };
        if is_linked {
            close_page(&webview);
        }
        is_linked
    })
}

/// When the user last chose one of `OPENS_WINDOW` in the menu of the page. WebKit does not say that the window is their
/// doing.
fn watch_menu(webview: &WebView) -> Rc<Cell<Option<Instant>>> {
    let picked = Rc::new(Cell::new(None));
    let last = picked.clone();
    webview.connect_context_menu(move |_, menu, _, _| {
        let opens_window = menu.items().into_iter().filter(|item| OPENS_WINDOW.contains(&item.stock_action()));
        for action in opens_window.filter_map(|item| item.gaction()?.downcast::<gio::SimpleAction>().ok()) {
            let last = last.clone();
            action.connect_activate(move |_, _| last.set(Some(Instant::now())));
        }
        // WebKitGTK shows the menu.
        false
    });
    picked
}

/// Ends the page of `webview` now. Who still holds the web view gets no more answers from it.
pub fn close_page(webview: &WebView) {
    use ::gtk::prelude::WidgetExtManual as _;
    // SAFETY: the binding calls it unsafe because the widget has no state left to ask for. The web view library does
    // the same when it frees a web view, and doing it twice is fine.
    unsafe { webview.destroy() };
}

/// Takes away the web view library's answer to `window.close()`, which destroys the web view of an ordinary tab too.
/// Call before anyone else listens.
fn drop_close_handlers(webview: &WebView) {
    let object = webview.as_ptr().cast::<gobject_ffi::GObject>();
    let (closure, function, data) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: GObject's own calls, on a live object and a signal of its class.
    unsafe {
        let close = gobject_ffi::g_signal_lookup(c"close".as_ptr(), WebView::static_type().into_glib());
        loop {
            let only_signal = gobject_ffi::G_SIGNAL_MATCH_ID;
            let handler = gobject_ffi::g_signal_handler_find(object, only_signal, close, 0, closure, function, data);
            if handler == 0 {
                break;
            }
            gobject_ffi::g_signal_handler_disconnect(object, handler);
        }
    }
}

/// Calls `then` once WebKitGTK has taken the new web view from the signal, and before anything happens in its page.
pub fn when_told(webview: &WebView, then: impl FnOnce(Told) + 'static) {
    let webview = webview.clone();
    let mut then = Some(then);
    // What the pages send comes in with a lower priority.
    glib::idle_add_local_full(glib::Priority::HIGH, move || {
        if let Some(then) = then.take() {
            then(told(&webview));
        }
        glib::ControlFlow::Break
    });
}

fn told(webview: &WebView) -> Told {
    let size = webview.window_properties().and_then(|asked| {
        let area = asked.geometry();
        popup_shape([area.x(), area.y(), area.width(), area.height()], asked.is_toolbar_visible())
    });
    // From 2.48 on WebKitGTK loads the page of a window without an opener itself, in a process of its own, so that
    // window has its address at once. In every other one the page that opened it starts the load. An older WebKitGTK
    // makes no difference, and all its windows count as linked.
    let keeps_opener = webview.uri().is_none_or(|uri| uri.is_empty());
    Told { size, keeps_opener }
}

/// The size a pop-up asked for, or None for a plain new tab. A page that says only `popup` gets a tab, because
/// WebKitGTK does not pass that word on.
fn popup_shape([x, y, width, height]: [i32; 4], has_toolbar: bool) -> Option<(Option<f32>, Option<f32>)> {
    let is_popup = !has_toolbar || [x, y, width, height] != [0; 4];
    let side = |side: i32| (side > 0).then_some(side as f32);
    is_popup.then(|| (side(width), side(height)))
}

#[cfg(test)]
mod tests {
    use super::popup_shape;

    #[test]
    fn a_window_with_a_place_or_size_is_a_popup() {
        assert_eq!(popup_shape([0; 4], true), None, "a plain new tab, also with `noopener`");
        assert_eq!(popup_shape([0, 0, 420, 360], true), Some((Some(420.), Some(360.))));
        assert_eq!(popup_shape([0, 0, 0, 360], true), Some((None, Some(360.))));
        assert_eq!(popup_shape([0, 40, 0, 0], true), Some((None, None)));
        assert_eq!(popup_shape([0; 4], false), Some((None, None)), "toolbar=no");
    }
}
