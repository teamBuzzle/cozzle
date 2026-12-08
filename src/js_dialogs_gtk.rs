//! Linux (WebKitGTK) page dialogs: the web view's `script-dialog` signal hands `alert`, `confirm` and
//! `prompt` to `present`. Leave-page questions keep the engine's own dialog.
//!
//! WebKitGTK names neither the frame nor the document that opened a dialog, and the web view's
//! address already names the next site while a navigation is pending. So the card's title follows
//! the committed top-level document from the web view's own load and policy signals, never from the
//! page (`TopPage`).

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

use crate::i18n::tr;

/// Who may be named on a dialog card, per web view.
#[derive(Default)]
struct TopPage {
    /// Title for the committed top-level document (its origin, or "this page" without a host).
    origin: Option<String>,
    /// Address of the committed top-level document, without its fragment.
    url: String,
    /// A top-level navigation started and has not committed: the asking document may be the old
    /// one, while the address already names the next.
    pending: bool,
    /// This document loaded a frame, and the frame may be the one asking.
    frames: bool,
    /// Documents that loaded frames. A page restored from the back/forward cache loads none again.
    framed: VecDeque<String>,
}

/// How many framed documents `TopPage` remembers per tab.
const FRAMED_KEEP: usize = 100;

impl TopPage {
    fn started(&mut self) {
        self.pending = true;
    }

    fn committed(&mut self, uri: &str) {
        self.pending = false;
        self.url = uri.split('#').next().unwrap_or_default().to_owned();
        self.origin = Some(super::uri_origin(uri));
        self.frames = self.framed.contains(&self.url);
    }

    /// The load ended, committed or failed.
    fn finished(&mut self) {
        self.pending = false;
    }

    /// A frame of this document got its response.
    fn frame_loaded(&mut self) {
        self.frames = true;
        if !self.framed.contains(&self.url) {
            self.framed.push_back(self.url.clone());
            if self.framed.len() > FRAMED_KEEP {
                self.framed.pop_front();
            }
        }
    }

    /// The card's first line, or None when the dialog gets the default answer because the asking
    /// document is unknown (a navigation is pending). With frames any of them may ask: "this page".
    fn title(&self) -> Option<String> {
        if self.pending {
            return None;
        }
        Some(match (&self.origin, self.frames) {
            (Some(origin), false) => origin.clone(),
            _ => tr("dialog.this_page").into(),
        })
    }
}

thread_local! {
    static TOP: RefCell<HashMap<usize, TopPage>> = RefCell::new(HashMap::new());
}

/// Drops what `attach` keeps for a closed tab.
pub fn forget(webview: usize) {
    TOP.with_borrow_mut(|t| t.remove(&webview));
}

/// Answers the page's dialogs with the tab's card instead of the engine's own dialog window. The
/// page waits until the dialog is closed.
#[cfg(target_os = "linux")]
pub fn attach(webview: &webkit2gtk::WebView) {
    use webkit2gtk::glib::object::{Cast as _, ObjectType as _};
    use webkit2gtk::glib::prelude::ObjectExt as _;
    use webkit2gtk::{
        LoadEvent, PolicyDecisionType, ResponsePolicyDecision, ResponsePolicyDecisionExt as _,
        ScriptDialogType, WebViewExt as _,
    };
    let top = |webview: &webkit2gtk::WebView, change: &dyn Fn(&mut TopPage)| {
        let key = webview.as_ptr() as usize;
        TOP.with_borrow_mut(|t| change(t.entry(key).or_default()));
    };
    webview.connect_load_changed(move |webview, event| match event {
        LoadEvent::Started => top(webview, &|t| t.started()),
        LoadEvent::Committed => {
            let uri = webview.uri().map(|u| u.to_string()).unwrap_or_default();
            top(webview, &|t| t.committed(&uri));
        }
        LoadEvent::Finished => top(webview, &|t| t.finished()),
        _ => {}
    });
    // Only frame navigations get a response decision; subresources do not.
    webview.connect_decide_policy(move |webview, decision, kind| {
        let frame = kind == PolicyDecisionType::Response
            && decision
                .downcast_ref::<ResponsePolicyDecision>()
                .is_some_and(|r| !r.is_main_frame_main_resource());
        if frame {
            top(webview, &|t| t.frame_loaded());
        }
        // Not handled: the web view library and the engine still decide.
        false
    });
    webview.connect_script_dialog(|webview, dialog| {
        let kind = match dialog.dialog_type() {
            ScriptDialogType::Alert => "alert",
            ScriptDialogType::Confirm => "confirm",
            ScriptDialogType::Prompt => "prompt",
            _ => return false,
        };
        let key = webview.as_ptr() as usize;
        let message = dialog.message().map(|m| m.to_string()).unwrap_or_default();
        let title = TOP.with_borrow(|t| {
            t.get(&key)
                .map_or(Some(tr("dialog.this_page").into()), TopPage::title)
        });
        let Some(origin) = title else {
            // Handled with nothing set: the engine gives the default answer once this returns.
            super::record(key, kind, tr("dialog.this_page"), &message, "dismissed (navigating)");
            return true;
        };
        let default_text = (kind == "prompt").then(|| {
            dialog
                .prompt_get_default_text()
                .map(|t| t.to_string())
                .unwrap_or_default()
        });
        // A hidden tab (`Browser::set_shown`) hides its web view.
        let visible = webview.property::<bool>("visible");
        // A second reference keeps the dialog open after this handler returns. `close` is only for
        // an answer that comes later; an answer given before returning is read on return.
        let dialog = dialog.clone();
        let later = std::rc::Rc::new(std::cell::Cell::new(false));
        let answered_later = later.clone();
        super::present(key, kind, origin, message, default_text, visible, move |ok, text| {
            if kind == "confirm" {
                dialog.confirm_set_confirmed(ok);
            }
            // Without a text a prompt answers null.
            if let Some(text) = text.filter(|_| kind == "prompt") {
                dialog.prompt_set_text(&text);
            }
            if answered_later.get() {
                dialog.close();
            }
        });
        later.set(true);
        true
    });
}

#[cfg(test)]
mod tests {
    use super::TopPage;

    #[test]
    fn cards_name_only_a_known_top_level_sender() {
        let this_page = crate::i18n::tr("dialog.this_page").to_owned();
        let mut top = TopPage::default();
        // Nothing committed yet: no origin to name.
        assert_eq!(top.title(), Some(this_page.clone()));
        top.started();
        top.committed("https://a.test:8443/x#y");
        top.finished();
        assert_eq!(top.title().as_deref(), Some("https://a.test:8443"));
        // A navigation to another site is pending: the old page may still ask, so no card.
        top.started();
        assert_eq!(top.title(), None);
        top.committed("https://b.test/");
        assert_eq!(top.title().as_deref(), Some("https://b.test"));
        // A frame may ask in the page's name.
        top.frame_loaded();
        assert_eq!(top.title(), Some(this_page.clone()));
        top.started();
        top.committed("https://c.test/");
        assert_eq!(top.title().as_deref(), Some("https://c.test"));
        // Back to the framed page from the back/forward cache: no frame loads again.
        top.started();
        top.committed("https://b.test/#again");
        assert_eq!(top.title(), Some(this_page.clone()));
        // A failed navigation that never committed leaves the page as it was.
        top.started();
        top.finished();
        assert_eq!(top.title(), Some(this_page.clone()));
        top.committed("about:blank");
        assert_eq!(top.title(), Some(this_page));
    }
}
