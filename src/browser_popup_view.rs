//! New windows that pages open, in the app: each gets a browser tab, and a pop-up shows over the page that opened
//! it until the user opens it as a tab.
//!
//! A pop-up shown this way has a `leader`: the tab in the strip whose page it lies over. That is its opener, or for
//! a pop-up of a pop-up the opener's own leader. The leader takes it along when it hides, moves or closes.

use super::*;
use crate::browser::{NewWindow, PopupEvent};
use crate::workspace::Tab;

/// Where a new window goes.
#[derive(Debug, PartialEq)]
enum Place {
    /// Over the page that opened it, as a pop-up.
    OverPage,
    Tab { may_take_view: bool },
}

/// A page nobody touched may neither cover anything nor change what the user looks at: its windows only get a place
/// in the strip. What an agent opens never moves the user's view.
fn place(is_linked: bool, is_popup: bool, by_user: bool, by_agent: bool) -> Place {
    let is_asked = by_user || by_agent;
    if is_linked && is_popup && is_asked {
        Place::OverPage
    } else {
        Place::Tab { may_take_view: by_user && !by_agent }
    }
}

impl CozzleApp {
    pub(super) fn popup_event(
        &mut self,
        tab: usize,
        event: &PopupEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            PopupEvent::Opened(popup) => self.open_popup(tab, popup, window, cx),
            PopupEvent::Refused => self.note_popups_refused(tab, cx),
            PopupEvent::Closed => {
                self.end_browser_ask(tab, browser_ask_view::AskEnd::PageClosed, cx);
                self.close_popup(tab, window, cx);
            }
            PopupEvent::CloseClicked => self.close_popup(tab, window, cx),
            PopupEvent::OpenAsTab => {
                if let Some((w, t)) = self.find_tab(tab) {
                    self.select_tab(w, t);
                    self.focus_active(window, cx);
                    cx.notify();
                }
            }
        }
    }

    /// Makes the tab of a window that the page of tab `opener` opened, in the same workspace.
    fn open_popup(&mut self, opener: usize, popup: &NewWindow, window: &mut Window, cx: &mut Context<Self>) {
        let Some((w, t)) = self.find_tab(opener) else {
            return;
        };
        let from = &self.workspaces[w].tabs[t];
        let from_browser = from.browser.clone();
        let by_agent = from_browser.as_ref().is_some_and(|b| b.read(cx).agent_opens_windows());
        let had_keyboard = from_browser.as_ref().is_some_and(|b| b.read(cx).has_keyboard(window, cx));
        let page = popup.page.take();
        let is_linked = page.is_some();
        let place = place(is_linked, popup.size.is_some(), popup.by_user, by_agent);
        let is_panel = place == Place::OverPage;

        let mut tab = Tab::new(TabKind::Browser, from.cwd.clone());
        tab.opener = Some(opener);
        tab.leader = is_panel.then(|| from.leader.unwrap_or(opener));
        tab.is_popup = is_panel;
        // A sign-in popup must see the opener's cookies, so it stays in the opener's session.
        tab.browser_session = from.browser_session.clone();
        if by_agent {
            // Just older than the opener, so commands without `--tab` stay on the page the agent drove.
            let used = &from.used;
            tab.used =
                crate::workspace::Use { made: true, by: used.by, at: used.at.saturating_sub(1), ..Default::default() };
        }
        let id = tab.id;
        let url = (!popup.url.is_empty() && popup.url != "about:blank").then(|| popup.url.clone());
        if !is_linked {
            tab.url = url.clone();
        }
        if is_panel {
            self.insert_popup(w, t, tab);
        } else {
            self.workspaces[w].tabs.push(tab);
        }
        let Some((w, new)) = self.find_tab(id) else {
            return;
        };
        let browser = self.make_browser_from(w, new, page, window, cx);
        if is_linked {
            // What it opens after a restart when it never got to a page of its own.
            self.workspaces[w].tabs[new].url = url;
        }
        let Some((w, t)) = self.find_tab(opener) else {
            return;
        };
        if is_panel {
            // Only from the page the user types in, and never in the middle of an agent's work.
            if let Some(browser) = browser.filter(|_| had_keyboard && !by_agent) {
                browser.update(cx, |b, cx| b.take_keyboard(window, cx));
            }
        } else if place == (Place::Tab { may_take_view: true }) && self.popup_takes_view(w, t, by_agent) {
            self.select_tab(w, new);
        }
        cx.notify();
    }

    /// Puts `tab` after tab (w, t), whose page opened it, and the pop-ups that page opened before. In the same pane.
    fn insert_popup(&mut self, w: usize, t: usize, tab: Tab) {
        let id = tab.id;
        let tabs = &mut self.workspaces[w].tabs;
        let opener = Some(tabs[t].id);
        let older = tabs[t + 1..].iter().take_while(|tab| tab.is_popup && tab.opener == opener).count();
        tabs.insert(t + 1 + older, tab);
        if w == self.active_workspace && t + older < self.active_tab {
            self.active_tab += 1;
        }
        self.adopt_pane(id);
    }

    /// Whether a new window from tab `(w, t)` replaces the user's view: only from the page the user is on, never
    /// from one shown beside it (an agent's split) nor from an agent's click.
    pub(super) fn popup_takes_view(&self, w: usize, t: usize, by_agent: bool) -> bool {
        let is_users_page = w == self.active_workspace && self.leader_place(w, t).unwrap_or(t) == self.active_tab;
        is_users_page && !by_agent
    }

    fn note_popups_refused(&mut self, tab: usize, cx: &mut Context<Self>) {
        let Some((w, t)) = self.find_tab(tab) else {
            return;
        };
        let url = self.workspaces[w].tabs[t].browser.as_ref().map(|b| b.read(cx).url(cx)).unwrap_or_default();
        let site = crate::logins::origin_of(&url).unwrap_or(url);
        let title = tr_args("app.alert.popups_refused", &[("site", &site)]);
        self.push_alert(Some(crate::notify::Target::Tab(tab)), title, String::new(), false);
        cx.notify();
    }

    /// Closes a window that a page opened. The page a pop-up came from gets the keyboard that it had.
    pub(super) fn close_popup(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((w, t)) = self.find_tab(id) else {
            return;
        };
        let tab = &self.workspaces[w].tabs[t];
        let opener = tab.opener.filter(|_| tab.is_popup);
        let (had_focus, had_keyboard) = tab.browser.as_ref().map_or((false, false), |b| {
            let b = b.read(cx);
            (b.has_focus(window, cx), b.has_keyboard(window, cx))
        });
        self.close_tabs(w, |_, tab| tab == id, cx);
        self.sync_split();
        let opener = opener
            .and_then(|opener| self.find_tab(opener))
            .filter(|&(w, t)| self.is_shown(w, t))
            .and_then(|(w, t)| self.workspaces[w].tabs[t].browser.clone());
        match opener {
            Some(opener) if had_keyboard => opener.update(cx, |b, cx| b.take_keyboard(window, cx)),
            _ if had_focus => self.focus_active(window, cx),
            // The user types somewhere else, and a page may close itself at any time.
            _ => {}
        }
        cx.notify();
    }

    /// When the tab in view is a pop-up among the `closing` ones, shows the page that opened it. Otherwise the tab
    /// next to it would come into view.
    pub(super) fn leave_closing_popup(&mut self, w: usize, closing: &[usize]) {
        let tabs = &self.workspaces[w].tabs;
        let active = tabs.get(self.active_tab).filter(|tab| w == self.active_workspace && closing.contains(&tab.id));
        let popup = active.filter(|tab| tab.is_popup);
        let opener = popup.and_then(|tab| tab.opener).filter(|opener| !closing.contains(opener));
        if let Some(t) = opener.and_then(|opener| tabs.iter().position(|tab| tab.id == opener)) {
            self.select_tab(w, t);
            self.sync_split();
        }
    }

    /// The place of the browser tab whose page tab (w, t) shows over.
    fn leader_place(&self, w: usize, t: usize) -> Option<usize> {
        let tabs = &self.workspaces[w].tabs;
        let leader = tabs.get(t).filter(|tab| tab.kind == TabKind::Browser)?.leader?;
        tabs.iter().position(|tab| tab.id == leader)
    }

    /// The pop-ups of workspace `w` that show over a page, with that page's tab and the pane they are in with it.
    pub(super) fn popup_panes(&self, w: usize) -> Vec<(usize, usize, Option<usize>)> {
        let ws = &self.workspaces[w];
        let popups = ws.tabs.iter().filter(|tab| tab.kind == TabKind::Browser);
        let with_leader = popups.filter_map(|tab| Some((tab.id, tab.leader?)));
        with_leader
            .map(|(popup, leader)| (popup, leader, ws.layout.pane_of(popup)))
            .filter(|(_, leader, pane)| ws.layout.pane_of(*leader) == *pane)
            .collect()
    }

    /// The place of the pop-up that shows over the page of tab (w, t): the newest one. The rest are in the strip.
    pub(super) fn panel_over(&self, w: usize, t: usize) -> Option<usize> {
        let tabs = &self.workspaces[w].tabs;
        let leader = Some(tabs.get(t)?.id);
        let popups = tabs.iter().enumerate().filter(|(_, tab)| tab.kind == TabKind::Browser && tab.leader == leader);
        popups.max_by_key(|(_, tab)| tab.id).map(|(p, _)| p)
    }

    /// Whether tab (w, t) is a pop-up that shows over a page in view.
    pub(super) fn is_panel_shown(&self, w: usize, t: usize) -> bool {
        self.leader_place(w, t).is_some_and(|over| self.is_in_pane(w, over) && self.panel_over(w, over) == Some(t))
    }

    /// A pop-up the user chose in the strip, or a command selected, is an ordinary tab from then on. In one place
    /// and before drawing, so that no page is drawn both in a pane and over its opener.
    pub(super) fn release_chosen_popups(&mut self) {
        let w = self.active_workspace;
        for t in 0..self.workspaces[w].tabs.len() {
            if self.leader_place(w, t).is_some() && self.is_in_pane(w, t) {
                self.workspaces[w].tabs[t].leader = None;
            }
        }
    }

    /// The pop-up over the tab in view, while the user is in it. Shortcuts for the page act on it.
    pub(super) fn focused_popup(&self, window: &Window, cx: &App) -> Option<usize> {
        let w = self.active_workspace;
        let tab = &self.workspaces[w].tabs[self.panel_over(w, self.active_tab)?];
        tab.browser.as_ref().is_some_and(|b| b.read(cx).has_focus(window, cx)).then_some(tab.id)
    }

    /// The page that Reload, Back and Forward act on.
    pub(super) fn focused_browser(&self, window: &Window, cx: &App) -> Option<Entity<Browser>> {
        let popup = self.focused_popup(window, cx).and_then(|id| self.find_tab(id));
        popup.map_or_else(|| self.active_browser(), |(w, t)| self.workspaces[w].tabs[t].browser.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::{CozzleApp, PopupEvent, RenamePlace, Tab, TabKind};
    use crate::app::test_ui::{self, AppWindow, Repo};
    use gpui_kit::{Focusable as _, TestAppContext};

    /// Adds a browser tab the way a page opens one. Tests have no web view.
    fn popup(app: &AppWindow, cx: &mut TestAppContext, opener: usize, is_panel: bool) -> usize {
        app.act(cx, move |a, _, _| {
            let (w, t) = a.find_tab(opener).expect("opener");
            let from = &a.workspaces[w].tabs[t];
            let mut tab = Tab::new(TabKind::Browser, from.cwd.clone());
            tab.opener = Some(opener);
            tab.leader = is_panel.then(|| from.leader.unwrap_or(opener));
            tab.is_popup = is_panel;
            tab.used.made = true;
            let id = tab.id;
            a.browser_failed.insert(id, "no web view in tests".into());
            if is_panel { a.insert_popup(w, t, tab) } else { a.workspaces[w].tabs.push(tab) }
            id
        })
    }

    fn page(app: &AppWindow, cx: &mut TestAppContext) -> usize {
        app.act(cx, |a, _, _| {
            let mut tab = Tab::new(TabKind::Browser, a.workspaces[0].root.clone());
            tab.used.made = true;
            let id = tab.id;
            a.browser_failed.insert(id, "no web view in tests".into());
            a.workspaces[0].tabs.push(tab);
            let t = a.workspaces[0].tabs.len() - 1;
            a.select_tab(0, t);
            a.sync_split();
            id
        })
    }

    fn seen(app: &AppWindow, cx: &mut TestAppContext, id: usize) -> &'static str {
        test_ui::settle(cx, app.window);
        app.read(cx, |a, _| a.find_tab(id).map_or("gone", |(w, t)| a.visibility(w, t)))
    }

    fn select(app: &AppWindow, cx: &mut TestAppContext, id: usize) {
        app.act(cx, move |a, _, cx| {
            let (w, t) = a.find_tab(id).expect("tab");
            a.select_tab(w, t);
            cx.notify();
        });
        test_ui::settle(cx, app.window);
    }

    #[test]
    fn only_a_click_of_the_user_moves_the_view() {
        use super::Place::{OverPage, Tab};
        for (is_popup, by_user, by_agent, want) in [
            (true, true, false, OverPage),
            (true, false, true, OverPage),
            (true, false, false, Tab { may_take_view: false }),
            (false, true, false, Tab { may_take_view: true }),
            (false, false, false, Tab { may_take_view: false }),
            (false, true, true, Tab { may_take_view: false }),
        ] {
            assert_eq!(super::place(true, is_popup, by_user, by_agent), want, "{is_popup} {by_user} {by_agent}");
        }
        // An engine that cannot link pages opens tabs only.
        assert_eq!(super::place(false, true, true, false), Tab { may_take_view: true });
    }

    #[gpui_kit::test]
    fn a_popup_shows_over_its_opener_until_it_is_chosen(cx: &mut TestAppContext) {
        let repo = Repo::new("popup-panel");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let first = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let opener = page(&app, cx);
        let older = popup(&app, cx, opener, true);
        let newer = popup(&app, cx, older, true);
        let quiet = popup(&app, cx, opener, false);
        let order = app.read(cx, |a, _| a.workspaces[0].tabs.iter().map(|t| t.id).collect::<Vec<_>>());
        assert_eq!(order, [first, opener, older, newer, quiet], "a pop-up comes after the page that opened it");
        assert_eq!(seen(&app, cx, opener), "main", "the view stays");
        assert_eq!(seen(&app, cx, newer), "split", "a pop-up of a pop-up lies over the same page");
        assert_eq!(seen(&app, cx, older), "hidden", "only the newest shows");
        assert_eq!(seen(&app, cx, quiet), "hidden", "one that nobody asked for covers nothing");

        select(&app, cx, first);
        assert_eq!(seen(&app, cx, newer), "hidden", "hides with its opener");
        select(&app, cx, newer);
        assert_eq!(seen(&app, cx, newer), "main");
        select(&app, cx, opener);
        assert_eq!(seen(&app, cx, newer), "hidden", "a tab of its own now");
        assert_eq!(seen(&app, cx, older), "split");

        // The page takes only what still shows over it along.
        app.act(cx, move |a, _, cx| a.close_tabs_now(0, |_, id| id == opener, cx));
        assert_eq!(seen(&app, cx, older), "gone");
        assert_ne!(seen(&app, cx, newer), "gone");
        assert_ne!(seen(&app, cx, quiet), "gone");
    }

    #[gpui_kit::test]
    fn closing_a_chosen_popup_shows_the_page_that_opened_it(cx: &mut TestAppContext) {
        let repo = Repo::new("popup-close");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let opener = page(&app, cx);
        let (first, second) = (popup(&app, cx, opener, true), popup(&app, cx, opener, true));
        let link = popup(&app, cx, opener, false);
        let last = page(&app, cx);
        let order = app.read(cx, |a, _| a.workspaces[0].tabs.iter().map(|t| t.id).skip(1).collect::<Vec<_>>());
        assert_eq!(order, [opener, first, second, link, last], "in the order they opened");
        // Another tab stands between the two.
        select(&app, cx, second);
        app.act(cx, move |a, window, cx| a.close_popup(second, window, cx));
        assert_eq!(seen(&app, cx, second), "gone");
        assert_eq!(seen(&app, cx, opener), "main");
        // A tab that a link opened closes like any other.
        select(&app, cx, link);
        app.act(cx, move |a, window, cx| a.close_popup(link, window, cx));
        assert_eq!(seen(&app, cx, last), "main");
    }

    #[gpui_kit::test]
    fn a_page_that_closes_itself_leaves_the_keyboard(cx: &mut TestAppContext) {
        let repo = Repo::new("popup-keys");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let opener = page(&app, cx);
        let chosen = popup(&app, cx, opener, true);
        select(&app, cx, chosen);
        app.act(cx, move |a, window, cx| a.start_rename(opener, RenamePlace::Strip, window, cx));
        test_ui::settle(cx, app.window);
        let is_typing = |app: &AppWindow, cx: &mut TestAppContext| {
            app.act(cx, |a, window, cx| a.rename_input.read(cx).focus_handle(cx).is_focused(window))
        };
        assert!(is_typing(&app, cx), "the user names a tab");
        app.act(cx, move |a, window, cx| a.popup_event(chosen, &PopupEvent::Closed, window, cx));
        assert_eq!(seen(&app, cx, chosen), "gone");
        assert!(is_typing(&app, cx), "a page closing itself takes nothing");
    }

    #[gpui_kit::test]
    fn a_popup_moves_to_the_pane_of_its_page(cx: &mut TestAppContext) {
        let repo = Repo::new("popup-pane");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let side = app.command(cx, None, &["tab", "new", "terminal", "--split"]).unwrap();
        let side = side["id"].as_u64().unwrap() as usize;
        let opener = page(&app, cx);
        let shown = popup(&app, cx, opener, true);
        assert_eq!(seen(&app, cx, shown), "split");
        let pane = |a: &CozzleApp, id: usize| a.layout().pane_of(id).expect("pane");
        app.act(cx, move |a, _, cx| {
            let to = pane(a, side);
            assert_ne!(pane(a, opener), to);
            a.move_to_pane(opener, to, None);
            cx.notify();
        });
        assert_eq!(seen(&app, cx, shown), "split", "still over its page");
        app.read(cx, move |a, _| {
            assert_eq!(pane(a, shown), pane(a, opener));
            assert!(a.workspaces[0].tabs.iter().any(|tab| tab.id == shown && tab.leader == Some(opener)));
        });
        // Moved on its own, it is a tab from then on.
        app.act(cx, move |a, _, cx| {
            let first = a.workspaces[0].tabs.iter().map(|tab| tab.id).find(|id| pane(a, *id) != pane(a, shown));
            let to = pane(a, first.expect("another pane"));
            a.move_to_pane(shown, to, None);
            cx.notify();
        });
        seen(&app, cx, shown);
        assert!(app.read(cx, move |a, _| a.workspaces[0].tabs.iter().any(|tab| tab.id == shown && tab.leader.is_none())));
    }

    #[gpui_kit::test]
    fn popups_are_listed_but_neither_saved_nor_reused(cx: &mut TestAppContext) {
        let repo = Repo::new("popup-saved");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let plain = page(&app, cx);
        let opener = page(&app, cx);
        let shown = popup(&app, cx, opener, true);
        let last = (0..100).map(|_| popup(&app, cx, opener, false)).last();
        let tabs = app.command(cx, None, &["browser", "tabs"]).unwrap();
        let opened: Vec<_> = tabs.as_array().unwrap().iter().filter(|tab| tab["opener"] == opener).collect();
        assert_eq!(opened.len(), 101, "none is forgotten");
        assert!(opened.iter().any(|tab| tab["id"] == last.unwrap()));
        app.read(cx, |a, cx| {
            let saved = a.snapshot(cx).0;
            let is_saved = |id: usize| saved.workspaces[0].tabs.iter().any(|tab| tab.id == Some(id));
            assert!(!is_saved(shown), "a pop-up over its page goes with the app");
            assert!(is_saved(last.unwrap()));
            let block = |id: usize| {
                let (w, t) = a.find_tab(id).expect("tab");
                a.reuse_block(usize::MAX, w, t, Default::default(), cx)
            };
            assert_eq!(block(plain), None);
            assert_eq!(block(last.unwrap()), None, "a link opened it");
            assert!(block(shown).is_some());
        });
    }
}
