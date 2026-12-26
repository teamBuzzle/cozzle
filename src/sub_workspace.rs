//! Sub-workspaces: named groups of tabs inside one workspace, shown under it in the sidebar.
//!
//! A tab names its group (`Tab::sub`); a tab without one is directly in the workspace. The group in view
//! is the one of the tab in view, so no other state can disagree with it. The panes belong to the whole
//! workspace, and the strip of a pane lists the tabs of the group the pane shows. For that, the tabs of a
//! group stay next to each other in every pane (`is_grouped`). Without groups all of this does nothing.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::commands::Args;
use super::*;
use crate::workspace::{Sub, Tab};

/// Longest name, in characters. It has to fit a sidebar row.
const NAME_MAX: usize = 40;

const USAGE: &str =
    "workspace sub list | new <name> | rename <name> <new name> | remove <name> | select <name> | fold|unfold <name>";

impl Workspace {
    fn sub_mut(&mut self, name: &str) -> Option<&mut Sub> {
        self.subs.iter_mut().find(|sub| sub.name == name)
    }

    /// Positions of the tabs of one group, or of those directly in the workspace.
    pub fn section(&self, sub: Option<&str>) -> Vec<usize> {
        let tabs = self.tabs.iter().enumerate();
        tabs.filter(|(_, tab)| tab.sub.as_deref() == sub).map(|(t, _)| t).collect()
    }

    /// The tab whose row `tab` sits under in the sidebar: the lead of its agent team. Pop-ups over a page keep a
    /// row of their own.
    pub fn team_lead(&self, tab: &Tab) -> Option<usize> {
        let lead = tab.team_lead()?;
        self.tabs.iter().any(|other| other.id == lead && other.sub == tab.sub).then_some(lead)
    }

    /// Positions of the teammate tabs under the row of tab `lead`.
    pub fn team(&self, lead: usize) -> impl Iterator<Item = usize> {
        let tabs = self.tabs.iter().enumerate();
        tabs.filter(move |(_, tab)| self.team_lead(tab) == Some(lead)).map(|(t, _)| t)
    }

    /// The `section` tabs that have a row of their own.
    pub fn rows(&self, sub: Option<&str>) -> Vec<usize> {
        self.section(sub).into_iter().filter(|&t| self.team_lead(&self.tabs[t]).is_none()).collect()
    }

    /// The `section` tabs in the order of the sidebar: teammates come right after their lead, whichever pane they
    /// are in.
    pub fn sidebar_order(&self, sub: Option<&str>) -> Vec<usize> {
        self.rows(sub).into_iter().flat_map(|t| std::iter::once(t).chain(self.team(self.tabs[t].id))).collect()
    }

    /// The `section` tabs in the order the user sees them in `place`. The strips follow the tab list.
    pub(super) fn order_in(&self, place: RenamePlace, sub: Option<&str>) -> Vec<usize> {
        if place == RenamePlace::Sidebar { self.sidebar_order(sub) } else { self.section(sub) }
    }

    /// Where the tab's group is in the sidebar. The tabs directly in the workspace come first.
    fn sub_rank(&self, tab: &Tab) -> usize {
        let name = tab.sub.as_deref();
        name.and_then(|name| self.subs.iter().position(|sub| sub.name == name)).map_or(0, |at| at + 1)
    }

    /// The group of every tab, for `Layout::set_groups`.
    pub fn groups(&self) -> HashMap<usize, usize> {
        if self.subs.is_empty() {
            return HashMap::new();
        }
        self.tabs.iter().map(|tab| (tab.id, self.sub_rank(tab))).collect()
    }

    /// Tab ids in their order, but group by group.
    pub fn grouped_tabs(&self) -> Vec<usize> {
        let mut tabs: Vec<&Tab> = self.tabs.iter().collect();
        tabs.sort_by_key(|tab| self.sub_rank(tab));
        tabs.into_iter().map(|tab| tab.id).collect()
    }

    /// Whether every pane has its tabs group by group. The tab list has to follow the panes (`Layout::settled`).
    pub fn is_grouped(&self) -> bool {
        let mut tabs = self.tabs.iter();
        self.subs.is_empty()
            || self.layout.panes().iter().all(|pane| {
                tabs.by_ref().take(pane.tabs.len()).map(|tab| self.sub_rank(tab)).is_sorted()
            })
    }

    /// Puts each new tab into the group of the tab it came from: its agent team's leader, the page or the agent
    /// that opened it, the terminal whose command runs now (`caller`), else the tab in view.
    pub fn place_new_tabs(&mut self, caller: Option<usize>) {
        for t in 0..self.tabs.len() {
            let tab = &self.tabs[t];
            if tab.placed {
                continue;
            }
            let shown = || self.layout.focused_tab();
            let from = tab.leader.or(tab.opener).or(tab.spawned_by).or(caller).or_else(shown);
            let from = self.tabs.iter().find(|tab| Some(tab.id) == from);
            let sub = from.and_then(|tab| tab.sub.clone());
            let tab = &mut self.tabs[t];
            (tab.sub, tab.placed) = (sub, true);
        }
    }

    /// Remembers what the panes show of the group in view, whose tab `tab` has the keyboard.
    pub fn note_shown(&mut self, tab: usize) {
        let sub_of = |id: usize| self.tabs.iter().find(|tab| tab.id == id)?.sub.as_deref();
        let Some(name) = sub_of(tab).map(str::to_owned) else {
            return;
        };
        let beside = self.layout.shown().into_iter().filter(|&id| id != tab && sub_of(id) == Some(name.as_str()));
        let shown = std::iter::once(tab).chain(beside).collect();
        if let Some(sub) = self.sub_mut(&name) {
            sub.shown = shown;
        }
    }

    /// The place in the tab list that makes tab `id` the `nth` row of its group once it is taken out.
    pub fn place_in_section(&self, id: usize, nth: usize) -> usize {
        let sub = self.tabs.iter().find(|tab| tab.id == id).and_then(|tab| tab.sub.as_deref());
        let others = self.tabs.iter().filter(|tab| tab.id != id).enumerate();
        let is_row = |tab: &Tab| tab.sub.as_deref() == sub && self.team_lead(tab).is_none();
        let mates: Vec<usize> = others.filter(|(_, tab)| is_row(tab)).map(|(t, _)| t).collect();
        mates.get(nth).copied().unwrap_or_else(|| mates.last().map_or(0, |last| last + 1))
    }

    /// Whether the sidebar shows the tab while the workspace is unfolded.
    pub fn is_unfolded(&self, tab: &Tab) -> bool {
        tab.sub.is_none() || self.subs.iter().any(|sub| sub.open && Some(&sub.name) == tab.sub.as_ref())
    }

    /// `name` for a new or renamed group, or what is wrong with it.
    pub fn new_sub_name(&self, name: &str) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() || one_line(name, NAME_MAX) != name {
            return Err(format!("a sub-workspace name is one line of 1 to {NAME_MAX} visible characters"));
        }
        if self.subs.iter().any(|sub| sub.name == name) {
            return Err(format!("this workspace already has a sub-workspace {name}"));
        }
        Ok(name.to_owned())
    }

    /// `name` as typed by the user: cut to fit, and with a number when another group has it.
    fn free_sub_name(&self, name: &str) -> Option<String> {
        let name = one_line(name, NAME_MAX - 5);
        if name.is_empty() {
            return None;
        }
        let numbered = (2..).map(|n| format!("{name} {n}"));
        std::iter::once(name.clone()).chain(numbered).find(|name| self.subs.iter().all(|sub| sub.name != *name))
    }
}

impl CozzleApp {
    /// The sub-workspace of a tab.
    pub(super) fn sub_of(&self, id: usize) -> Option<&str> {
        let (w, t) = self.find_tab(id)?;
        self.workspaces[w].tabs[t].sub.as_deref()
    }

    /// The sub-workspace of the tab that workspace `w` shows, or shows when the user goes there.
    pub(super) fn current_sub(&self, w: usize) -> Option<&str> {
        let ws = self.workspaces.get(w)?;
        if w == self.active_workspace {
            ws.tabs.get(self.active_tab)?.sub.as_deref()
        } else {
            self.sub_of(ws.layout.focused_tab()?)
        }
    }

    /// Positions of the tabs that the number keys and next/previous tab go through.
    pub(super) fn tabs_in_view(&self) -> Vec<usize> {
        self.workspaces[self.active_workspace].sidebar_order(self.current_sub(self.active_workspace))
    }

    /// The number key that goes to tab `t` of the workspace in view, counted from 1. Ten tabs have one.
    pub(super) fn tab_number(&self, t: usize) -> Option<usize> {
        self.tabs_in_view().iter().take(10).position(|&at| at == t).map(|place| place + 1)
    }

    /// The sub-workspace whose tabs the strip of a pane lists, and how many tabs of others the pane has before them.
    pub(super) fn strip_group(&self, pane: usize) -> (usize, Option<String>) {
        let shown = self.layout().pane(pane).and_then(|p| p.active);
        let start: usize = self.layout().panes().iter().take_while(|p| p.id != pane).map(|p| p.tabs.len()).sum();
        let first = self.pane_range(pane).start.saturating_sub(start);
        (first, shown.and_then(|id| self.sub_of(id)).map(str::to_owned))
    }

    /// Puts the new tab `id` into the sub-workspace of tab `from`, which the user may not be looking at.
    pub(super) fn place_with(&mut self, id: usize, from: usize) {
        let Some((w, t)) = self.find_tab(from) else {
            return;
        };
        let sub = self.workspaces[w].tabs[t].sub.clone();
        if let Some(tab) = self.tab_mut(id) {
            (tab.sub, tab.placed) = (sub, true);
        }
    }

    /// Runs what the command of terminal tab `caller` left for later, such as after the user allowed it. A tab
    /// that it opens joins the sub-workspace of `caller`, as during the command.
    pub(super) fn run_for<R>(&mut self, caller: Option<usize>, run: impl FnOnce(&mut Self) -> R) -> R {
        self.calling_tab = caller;
        let out = run(self);
        self.sync_split();
        self.calling_tab = None;
        out
    }

    /// Opens a tab in a sub-workspace, or directly in the workspace.
    pub(super) fn open_tab_in(&mut self, w: usize, sub: Option<String>, kind: TabKind) {
        self.open_tab(w, kind);
        if let Some(tab) = self.workspaces[w].tabs.last_mut() {
            (tab.sub, tab.placed) = (sub, true);
        }
    }

    /// Puts a tab into a sub-workspace, after its tabs, or directly into the workspace. The agent team's tabs and
    /// the pop-ups over a page stay with the tab they belong to.
    pub(super) fn move_to_sub(&mut self, id: usize, sub: Option<&str>) {
        let Some((w, t)) = self.find_tab(id) else {
            return;
        };
        let active = self.active_tab_id();
        let ws = &mut self.workspaces[w];
        if ws.tabs[t].sub.as_deref() == sub {
            return;
        }
        let head = ws.tabs[t].leader.unwrap_or(id);
        let (mut moved, rest): (Vec<Tab>, Vec<Tab>) =
            std::mem::take(&mut ws.tabs).into_iter().partition(|tab| tab.id == head || tab.leader == Some(head));
        for tab in &mut moved {
            (tab.sub, tab.placed) = (sub.map(str::to_owned), true);
        }
        ws.tabs = rest;
        ws.tabs.append(&mut moved);
        if w == self.active_workspace
            && let Some(t) = active.and_then(|id| ws.tabs.iter().position(|tab| tab.id == id))
        {
            self.active_tab = t;
        }
        self.sync_workspace(w);
    }

    /// Shows a sub-workspace as the user left it. False when it has no tabs.
    fn show_sub(&mut self, w: usize, name: &str) -> bool {
        let ws = &mut self.workspaces[w];
        let tabs: Vec<usize> = ws.section(Some(name)).into_iter().map(|t| ws.tabs[t].id).collect();
        let left = ws.subs.iter().find(|sub| sub.name == name).map(|sub| sub.shown.clone()).unwrap_or_default();
        let left: Vec<usize> = left.into_iter().filter(|id| tabs.contains(id)).collect();
        let Some(&view) = left.first().or(tabs.first()) else {
            return false;
        };
        for tab in left {
            ws.layout.show(tab);
        }
        ws.open = true;
        if let Some(sub) = ws.sub_mut(name) {
            sub.open = true;
        }
        if let Some((_, t)) = self.find_tab(view) {
            self.select_tab(w, t);
            self.sync_workspace(w);
        }
        true
    }

    /// Unfolds what hides tab (w, t) in the sidebar.
    pub(super) fn unfold_to(&mut self, w: usize, t: usize) {
        let ws = &mut self.workspaces[w];
        ws.open = true;
        if let Some(name) = ws.tabs[t].sub.clone()
            && let Some(sub) = ws.sub_mut(&name)
        {
            sub.open = true;
        }
    }

    fn fold_sub(&mut self, w: usize, name: &str, open: impl FnOnce(bool) -> bool) {
        if let Some(sub) = self.workspaces[w].sub_mut(name) {
            sub.open = open(sub.open);
        }
    }

    /// A press on the name: shows the sub-workspace, or folds and unfolds the one in view and an empty one.
    fn press_sub(&mut self, w: usize, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let is_in_view = w == self.active_workspace && self.current_sub(w) == Some(name);
        if is_in_view || !self.show_sub(w, name) {
            self.fold_sub(w, name, |open| !open);
        } else {
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    fn add_sub(&mut self, w: usize, name: String, cx: &mut Context<Self>) {
        let ws = &mut self.workspaces[w];
        ws.open = true;
        ws.subs.push(Sub { name, open: true, shown: Vec::new() });
        self.subs_changed(w, cx);
    }

    fn rename_sub(&mut self, w: usize, old: &str, new: &str, cx: &mut Context<Self>) {
        let ws = &mut self.workspaces[w];
        if let Some(sub) = ws.sub_mut(old) {
            sub.name = new.to_owned();
        }
        for tab in ws.tabs.iter_mut().filter(|tab| tab.sub.as_deref() == Some(old)) {
            tab.sub = Some(new.to_owned());
        }
        if self.alert_sub.as_deref() == Some(old) {
            self.alert_sub = Some(new.to_owned());
        }
        self.subs_changed(w, cx);
    }

    /// Removes a sub-workspace. Its tabs stay open, directly in the workspace. Returns how many.
    fn remove_sub(&mut self, w: usize, name: &str, cx: &mut Context<Self>) -> usize {
        let ws = &mut self.workspaces[w];
        let mut moved = 0;
        for tab in ws.tabs.iter_mut().filter(|tab| tab.sub.as_deref() == Some(name)) {
            tab.sub = None;
            moved += 1;
        }
        ws.subs.retain(|sub| sub.name != name);
        self.subs_changed(w, cx);
        moved
    }

    fn subs_changed(&mut self, w: usize, cx: &mut Context<Self>) {
        self.sync_workspace(w);
        self.save_session(cx);
        cx.notify();
    }

    /// Makes an empty sub-workspace and lets the user type its name.
    pub(super) fn start_new_sub(&mut self, w: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(name) = self.workspaces[w].free_sub_name(tr("sub.default_name")) {
            self.add_sub(w, name.clone(), cx);
            self.start_sub_rename(w, name, window, cx);
        }
    }

    fn start_sub_rename(&mut self, w: usize, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.renaming = None;
        self.renaming_sub = Some((w, name.clone()));
        self.type_name(name, tr("sub.default_name"), window, cx);
    }

    /// The user finished typing a name. An empty one keeps the old name.
    pub(super) fn name_sub(&mut self, w: usize, old: &str, typed: &str, cx: &mut Context<Self>) {
        let Some(ws) = self.workspaces.get(w).filter(|ws| ws.subs.iter().any(|sub| sub.name == old)) else {
            return;
        };
        if one_line(typed, NAME_MAX) != old
            && let Some(new) = ws.free_sub_name(typed)
        {
            self.rename_sub(w, old, &new, cx);
        }
    }
}

// ── Sidebar ──

impl CozzleApp {
    fn sub_menu(&self, w: usize, name: &str) -> Vec<menu::Entry<Self>> {
        let mut entries = self.new_tab_entries(w, name);
        let (rename, remove) = (name.to_owned(), name.to_owned());
        entries.extend([
            separator(),
            item(tr("app.tab.rename"), move |this: &mut Self, window, cx| {
                this.start_sub_rename(w, rename.clone(), window, cx)
            }),
            // Nothing is lost, so it needs no question.
            item(tr("sub.menu.remove"), move |this: &mut Self, _, cx| {
                this.remove_sub(w, &remove, cx);
            }),
        ]);
        entries
    }

    fn new_tab_entries(&self, w: usize, name: &str) -> Vec<menu::Entry<Self>> {
        let entry = |kind: TabKind| {
            let sub = name.to_owned();
            item(tr_args("app.menu.new_kind_tab", &[("kind", &kind.label())]), move |this: &mut Self, window, cx| {
                this.open_tab_in(w, Some(sub.clone()), kind);
                this.fold_sub(w, &sub, |_| true);
                this.focus_active(window, cx);
                cx.notify();
            })
        };
        TabKind::ALL.into_iter().map(entry).collect()
    }

    /// The tab menu's ways into the other sub-workspaces and out of this one.
    pub(super) fn move_to_sub_entries(&self, w: usize, t: usize) -> Vec<menu::Entry<Self>> {
        let ws = &self.workspaces[w];
        let (id, own) = (ws.tabs[t].id, ws.tabs[t].sub.as_deref());
        let mut entries = Vec::new();
        if ws.subs.is_empty() {
            return entries;
        }
        entries.push(separator());
        let others = ws.subs.iter().filter(|sub| Some(sub.name.as_str()) != own);
        entries.extend(others.map(|sub| {
            let name = sub.name.clone();
            item(tr_args("sub.menu.move_to", &[("name", &name)]), move |this: &mut Self, _, cx| {
                this.move_to_sub(id, Some(&name));
                cx.notify();
            })
        }));
        if let Some(own) = own {
            let label = tr_args("sub.menu.move_out", &[("name", &own)]);
            entries.push(item(label, move |this: &mut Self, _, cx| {
                this.move_to_sub(id, None);
                cx.notify();
            }));
        }
        entries
    }

    /// Lets a row take a dropped tab into a sub-workspace, or directly into the workspace.
    pub(super) fn takes_tabs(
        &self,
        row: Stateful<Div>,
        w: usize,
        sub: Option<String>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        row.drag_over::<DraggedTab>(move |style, dragged, _, _| {
            if dragged.workspace == w { style.bg(theme::selection()) } else { style }
        })
        .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
            this.drop_on_sub(w, sub.as_deref(), dragged, cx)
        }))
    }

    /// While folded, the header stands for its tabs: the state that needs the user most, in the shape the tab rows
    /// use (an icon, not a dot).
    fn folded_state(&self, tabs: &[&Tab]) -> Option<AnyElement> {
        use crate::agent_state::State;
        let state = |tab: &Tab| self.agent_states.get(&tab.id).map(|t| &t.state);
        let is_done = |tab: &Tab| self.agent_done.contains(&tab.id);
        let mark_of = |is_wanted: &dyn Fn(&Tab) -> bool| {
            let tab = tabs.iter().find(|tab| is_wanted(tab))?;
            agent_state_mark(tab.id, state(tab), self.tasks_of(tab.id), is_done(tab), 12.)
        };
        mark_of(&|tab| matches!(state(tab), Some(State::Waiting { .. })))
            .or_else(|| tabs.iter().find_map(|tab| self.browser_ask_icon(tab.id, 12.)))
            .or_else(|| mark_of(&|tab| matches!(state(tab), Some(State::Busy))))
            .or_else(|| mark_of(&|tab| state(tab).is_some()))
            .or_else(|| mark_of(&is_done))
    }

    /// One sub-workspace: its name, and its tabs when unfolded.
    pub(super) fn render_sub(&self, w: usize, sub: &Sub, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(1.))
            .child(self.render_sub_header(w, sub, cx))
            .when(sub.open, |d| d.child(div().pl(px(12.)).child(self.render_tab_list(w, Some(&sub.name), cx))))
    }

    fn render_sub_header(&self, w: usize, sub: &Sub, cx: &Context<Self>) -> Stateful<Div> {
        let ws = &self.workspaces[w];
        let tabs: Vec<&Tab> = ws.section(Some(&sub.name)).into_iter().map(|t| &ws.tabs[t]).collect();
        let is_in_view = w == self.active_workspace && self.current_sub(w) == Some(sub.name.as_str());
        let is_renamed = self.renaming_sub.as_ref().is_some_and(|(at, old)| *at == w && *old == sub.name);
        let unread: usize = tabs.iter().map(|tab| self.tab_unread(tab.id)).sum();
        let id = SharedString::from(format!("sub-{w}-{}", sub.name));
        let (pressed, listed) = (sub.name.clone(), sub.name.clone());
        let label = if is_renamed {
            div().flex_1().min_w(px(0.)).child(Input::new(&self.rename_input))
        } else {
            div()
                .flex_1()
                .min_w(px(0.))
                .truncate()
                .text_color(if is_in_view { theme::text() } else { theme::text_secondary() })
                .child(sub.name.clone())
        };
        let header = div()
            .id(id.clone())
            .group(id.clone())
            .relative()
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(5.))
            .pl(px(18.))
            .pr(px(6.))
            .rounded(px(6.))
            // Folded, the row of the tab in view is hidden, so the name carries the selection.
            .when(is_in_view && !sub.open, |h| h.bg(theme::selection()))
            .child(crate::motion::hover_fill(rgba(0xFFFFFF0F), 6.))
            .when(!is_renamed, |h| {
                h.on_click(cx.listener(move |this, _, window, cx| this.press_sub(w, &pressed, window, cx)))
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let entries = this.sub_menu(w, &listed);
                    this.open_menu(event.position, entries, cx);
                }),
            )
            .child(self.sub_arrow(w, sub, cx))
            .children((!sub.open).then(|| self.folded_state(&tabs)).flatten())
            .child(label)
            .children((!sub.open && unread > 0).then(|| unread_badge(unread)))
            // An empty one shows the button always: there is nothing else to press.
            .child(self.sub_new_tab(w, sub, cx).when(!tabs.is_empty(), |d| {
                d.invisible().group_hover(id, |s| s.visible())
            }));
        self.takes_tabs(header, w, Some(sub.name.clone()), cx)
    }

    fn sub_arrow(&self, w: usize, sub: &Sub, cx: &Context<Self>) -> Stateful<Div> {
        let name = sub.name.clone();
        div()
            .id(SharedString::from(format!("sub-arrow-{w}-{name}")))
            .flex_none()
            .p(px(2.))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.fold_sub(w, &name, |open| !open);
                cx.notify();
            }))
            .child(icon(if sub.open { "chevron-down" } else { "chevron-right" }, 10., theme::text_muted()))
    }

    /// The + that opens a tab in the sub-workspace, by kind.
    fn sub_new_tab(&self, w: usize, sub: &Sub, cx: &Context<Self>) -> Stateful<Div> {
        let name = sub.name.clone();
        let control = SharedString::from(format!("sub-new-tab-{w}-{name}"));
        let (place, probe) = menu::place_probe();
        div()
            .id(control.clone())
            .relative()
            .flex_none()
            .size(px(18.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(5.))
            .tooltip(tip(tr("app.sidebar.new_tab")))
            .hover(|s| s.bg(theme::selection()))
            .child(probe)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                let entries = this.new_tab_entries(w, &name);
                this.open_control_menu(control.clone(), Menu::below(place.get(), entries), cx);
            }))
            .child(icon("plus", 12., theme::text_muted()))
    }
}

// ── Notifications ──

impl CozzleApp {
    /// The sub-workspace Notifications is limited to: the picked one while the workspace in view has it.
    fn alert_filter(&self) -> Option<&str> {
        let ws = self.workspaces.get(self.active_workspace)?;
        self.alert_sub.as_deref().filter(|name| ws.subs.iter().any(|sub| sub.name == *name))
    }

    /// Whether Notifications lists what is about tab `tab`. What is about no tab is in no sub-workspace.
    pub(super) fn is_listed(&self, tab: Option<usize>) -> bool {
        let Some(sub) = self.alert_filter() else {
            return true;
        };
        let place = tab.and_then(|id| self.find_tab(id));
        place.is_some_and(|(w, t)| {
            w == self.active_workspace && self.workspaces[w].tabs[t].sub.as_deref() == Some(sub)
        })
    }

    pub(super) fn shown_alerts(&self) -> impl Iterator<Item = &Alert> {
        self.alerts.iter().filter(|alert| self.is_listed(alert_tab(alert)))
    }

    /// Clears the notifications the list shows, not those a filter leaves out.
    pub(super) fn clear_alerts(&mut self) {
        let shown: Vec<u64> = self.shown_alerts().map(|alert| alert.id).collect();
        self.alerts.retain(|alert| !shown.contains(&alert.id));
    }

    /// The pop-up button that limits Notifications to a sub-workspace. Only a workspace that has some shows it.
    pub(super) fn render_alert_filter(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let ws = self.workspaces.get(self.active_workspace).filter(|ws| !ws.subs.is_empty())?;
        let picked = self.alert_filter().map(str::to_owned);
        let names: Vec<Option<String>> = std::iter::once(None).chain(ws.subs.iter().map(|sub| Some(sub.name.clone()))).collect();
        let label = |name: &Option<String>| name.clone().unwrap_or_else(|| tr("sub.filter.all").to_owned());
        let value = settings_view::popup_value(label(&picked));
        let (place, probe) = menu::place_probe();
        Some(
            value
                .id("alert-filter")
                .relative()
                .mt(px(4.))
                .cursor_pointer()
                .tooltip(tip(tr("sub.filter.tip")))
                .child(probe)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let entries = names.iter().map(|name| {
                        let pick = name.clone();
                        let entry = item(label(name), move |this: &mut Self, _, cx| {
                            this.alert_sub = pick.clone();
                            cx.notify();
                        });
                        menu::checked(entry, *name == picked)
                    });
                    let menu = Menu::below(place.get(), entries.collect());
                    this.open_control_menu("alert-filter", menu, cx);
                })),
        )
    }
}

fn alert_tab(alert: &Alert) -> Option<usize> {
    match alert.target {
        Some(crate::notify::Target::Tab(id)) => Some(id),
        _ => None,
    }
}

// ── CLI ──

impl CozzleApp {
    /// The sub-workspace of workspace `w` that an agent named.
    fn sub_named(&self, w: usize, name: &str) -> Result<String, String> {
        let subs = &self.workspaces[w].subs;
        if subs.iter().any(|sub| sub.name == name) {
            return Ok(name.to_owned());
        }
        let known = subs.iter().map(|sub| sub.name.as_str()).collect::<Vec<_>>().join(", ");
        let known = if known.is_empty() { "none" } else { known.as_str() };
        Err(format!("no sub-workspace {name} in this workspace (it has: {known}); make it with `cozzle workspace sub new <name>`"))
    }

    /// `--sub <name>`: `Some(Some(name))`, `--no-sub`: `Some(None)`, neither: `None`.
    pub(super) fn sub_option(&self, args: &Args, w: usize) -> Result<Option<Option<String>>, String> {
        match args.flags.get("--sub") {
            Some(_) if args.has("--no-sub") => Err("use --sub <name> or --no-sub, not both".into()),
            Some(name) => self.sub_named(w, name).map(|name| Some(Some(name))),
            None => Ok(args.has("--no-sub").then_some(None)),
        }
    }

    /// Whether tab listings name the sub-workspace of each tab. Without any, the column would only cost tokens.
    pub(super) fn has_subs(&self) -> bool {
        self.workspaces.iter().any(|ws| !ws.subs.is_empty())
    }

    /// `workspace sub ...`, in the workspace of the calling tab.
    pub(super) fn sub_command(
        &mut self,
        args: &Args,
        caller: Option<(usize, usize)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let w = self.caller_workspace(caller);
        let words: Vec<&str> = args.words[2..].iter().map(String::as_str).collect();
        match words[..] {
            [] | ["list"] => Ok(self.sub_list(w, cx)),
            ["new", name] => {
                let name = self.workspaces[w].new_sub_name(name)?;
                self.add_sub(w, name.clone(), cx);
                Ok(json!({ "sub": name }))
            }
            ["rename", old, new] => {
                let old = self.sub_named(w, old)?;
                let new = self.workspaces[w].new_sub_name(new)?;
                self.rename_sub(w, &old, &new, cx);
                Ok(json!({ "sub": new }))
            }
            ["remove", name] => {
                let name = self.sub_named(w, name)?;
                Ok(json!({ "tabs_moved_out": self.remove_sub(w, &name, cx) }))
            }
            ["select", name] => {
                let name = self.sub_named(w, name)?;
                if !self.show_sub(w, &name) {
                    return Err(format!("sub-workspace {name} has no tabs; open one with `cozzle tab new --sub {name}`"));
                }
                self.focus_active(window, cx);
                Ok(Value::Null)
            }
            [verb @ ("fold" | "unfold"), name] => {
                let name = self.sub_named(w, name)?;
                self.fold_sub(w, &name, |_| verb == "unfold");
                Ok(Value::Null)
            }
            ["new" | "rename" | "remove" | "select" | "fold" | "unfold", _, _, ..] => {
                Err(format!("put a name with spaces in quotes: {USAGE}"))
            }
            _ => Err(USAGE.into()),
        }
    }

    fn sub_list(&self, w: usize, cx: &App) -> Value {
        let ws = &self.workspaces[w];
        let current = self.current_sub(w).filter(|_| w == self.active_workspace);
        let row = |sub: &Sub| {
            json!({
                "sub": sub.name,
                "tabs": ws.section(Some(&sub.name)).len(),
                "agents": self.agents_in(w, &sub.name, cx).len(),
                "active": current == Some(sub.name.as_str()),
                "folded": !sub.open,
            })
        };
        ws.subs.iter().map(row).collect()
    }

    /// The tabs of a sub-workspace that run an agent, with the agent's id.
    fn agents_in(&self, w: usize, sub: &str, cx: &App) -> Vec<(usize, &'static str)> {
        let tabs = self.workspaces[w].section(Some(sub)).into_iter();
        let agent = |t: usize| Self::terminal_cli(self.workspaces[w].tabs[t].terminal.as_ref()?, cx);
        tabs.filter_map(|t| Some((t, agent(t)?.id))).collect()
    }

    /// `agents --sub <name>`: the agents that run in the tabs of a sub-workspace.
    pub(super) fn sub_agents(
        &self,
        args: &Args,
        caller: Option<(usize, usize)>,
        cx: &App,
    ) -> Result<Value, String> {
        use crate::agent_state::State;
        if args.word(1).is_some() {
            return Err("agents <id|self> lists the subagents of one tab; agents --sub <name> the agents of a sub-workspace".into());
        }
        let w = self.caller_workspace(caller);
        let name = self.sub_named(w, args.flags.get("--sub").map_or("", String::as_str))?;
        let row = |(t, agent): (usize, &str)| {
            let tab = &self.workspaces[w].tabs[t];
            let state = match self.agent_states.get(&tab.id).map(|t| &t.state) {
                Some(State::Waiting { .. }) => "waiting",
                Some(State::Busy) => "working",
                Some(State::Background) => "background",
                None => "idle",
            };
            json!({ "tab": tab.id, "title": tab_label(tab, cx).to_string(), "agent": agent, "state": state })
        };
        Ok(self.agents_in(w, &name, cx).into_iter().map(row).collect())
    }
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};
    use serde_json::{Value, json};

    use super::super::test_ui::{self, AppWindow, Repo};
    use super::{DraggedTab, RenamePlace, Sub, TabKind, tr, tr_args};
    use crate::menu::Entry;
    use crate::shortcuts::{CloseTab, NewTerminal, NextTab, SelectTab, SplitRight, ToggleSplit};

    fn ids(app: &AppWindow, cx: &mut TestAppContext) -> Vec<usize> {
        app.read(cx, |a, _| a.workspaces[0].tabs.iter().map(|t| t.id).collect())
    }

    fn in_sub(app: &AppWindow, cx: &mut TestAppContext, sub: Option<&str>) -> Vec<usize> {
        app.read(cx, |a, _| {
            let ws = &a.workspaces[0];
            ws.section(sub).into_iter().map(|t| ws.tabs[t].id).collect()
        })
    }

    fn active(app: &AppWindow, cx: &mut TestAppContext) -> usize {
        app.read(cx, |a, _| a.active_tab_id()).expect("a tab in view")
    }

    /// The tabs in the strip of the pane with the keyboard.
    fn strip(app: &AppWindow, cx: &mut TestAppContext) -> Vec<usize> {
        app.read(cx, |a, _| {
            let range = a.pane_range(a.layout().focused);
            a.workspaces[0].tabs[range].iter().map(|t| t.id).collect()
        })
    }

    fn run(app: &AppWindow, cx: &mut TestAppContext, from: usize, args: &[&str]) -> Value {
        let out = app.command(cx, Some(from), args).unwrap_or_else(|e| panic!("{args:?}: {e}"));
        test_ui::settle(cx, app.window);
        out
    }

    fn id_of(made: &Value) -> usize {
        made["id"].as_u64().expect("an id") as usize
    }

    fn dragged(id: usize) -> DraggedTab {
        DraggedTab { id, workspace: 0, index: 0, pane: 0, place: RenamePlace::Sidebar, label: Default::default() }
    }

    fn pick(app: &AppWindow, cx: &mut TestAppContext, entries: Vec<Entry<super::CozzleApp>>, wanted: &str) {
        let run = entries.into_iter().find_map(|e| match e {
            Entry::Item { label, run, .. } if label == wanted => Some(run),
            _ => None,
        });
        let run = run.unwrap_or_else(|| panic!("no entry {wanted}"));
        app.act(cx, move |a, window, cx| run(a, window, cx));
    }

    /// A workspace with the tabs `[top]`, `api: [a1, a2]` and `web: [w1]`, looking at `a2`.
    fn grouped(cx: &mut TestAppContext, repo: &Repo) -> (AppWindow, [usize; 4]) {
        let app = test_ui::open_app(cx, &[&repo.work]);
        let top = active(&app, cx);
        for name in ["api", "web"] {
            run(&app, cx, top, &["workspace", "sub", "new", name]);
        }
        let made = |cx: &mut TestAppContext, sub: &str| {
            id_of(&run(&app, cx, top, &["tab", "new", "terminal", "--new", "--sub", sub]))
        };
        let tabs = [top, made(cx, "api"), made(cx, "api"), made(cx, "web")];
        run(&app, cx, top, &["tab", "select", &tabs[2].to_string()]);
        (app, tabs)
    }

    #[gpui_kit::test]
    fn a_strip_and_the_tab_keys_stay_in_the_sub_workspace_in_view(cx: &mut TestAppContext) {
        let repo = Repo::new("sub-strip");
        let (app, [top, a1, a2, w1]) = grouped(cx, &repo);
        assert_eq!(strip(&app, cx), [a1, a2]);
        app.dispatch(cx, NextTab);
        assert_eq!(active(&app, cx), a1, "wraps inside the group");
        app.dispatch(cx, SelectTab(1));
        assert_eq!(active(&app, cx), a2);
        app.dispatch(cx, SelectTab(2));
        assert_eq!(active(&app, cx), a2, "the group has two tabs");
        // The user's new tab opens where they are.
        app.dispatch(cx, NewTerminal);
        let new = active(&app, cx);
        assert_eq!(in_sub(&app, cx, Some("api")), [a1, a2, new]);
        assert_eq!((in_sub(&app, cx, None), in_sub(&app, cx, Some("web"))), (vec![top], vec![w1]));
        // Closing the last one goes to its neighbour, not to the next group.
        app.at_prompt(cx, new);
        app.dispatch(cx, CloseTab);
        assert_eq!(active(&app, cx), a2);
        let has_keyboard = app.act(cx, |a, window, cx| {
            let terminal = a.workspaces[0].tabs[a.active_tab].terminal.clone().expect("started");
            terminal.read(cx).focus_handle().is_focused(window)
        });
        assert!(has_keyboard, "typing goes to the tab that came into view");
    }

    #[gpui_kit::test]
    fn the_number_on_a_tab_is_the_key_that_goes_to_it(cx: &mut TestAppContext) {
        let repo = Repo::new("sub-numbers");
        let (app, [top, a1, a2, w1]) = grouped(cx, &repo);
        let number = |cx: &mut TestAppContext, id: usize| {
            app.read(cx, |a, _| a.tab_number(a.find_tab(id).expect("open").1))
        };
        assert_eq!([top, a1, a2, w1].map(|id| number(cx, id)), [None, Some(1), Some(2), None]);
        for id in [a1, a2] {
            let key = number(cx, id).expect("numbered");
            app.dispatch(cx, SelectTab(key - 1));
            assert_eq!(active(&app, cx), id);
        }
    }

    #[gpui_kit::test]
    fn a_previewed_file_opens_in_the_group_in_view(cx: &mut TestAppContext) {
        let repo = Repo::new("sub-preview");
        repo.commit("one.txt", "one\n", "first");
        repo.commit("two.txt", "two\n", "second");
        let (app, [_, a1, a2, w1]) = grouped(cx, &repo);
        let preview = |cx: &mut TestAppContext, name: &str| {
            let file = repo.work.join(name);
            app.act(cx, move |a, window, cx| a.open_file(&file, None, true, window, cx)).expect("opens")
        };
        let tab = preview(cx, "one.txt");
        assert_eq!(in_sub(&app, cx, Some("api")), [a1, a2, tab]);
        run(&app, cx, w1, &["workspace", "sub", "select", "web"]);
        assert_eq!(preview(cx, "two.txt"), tab, "a workspace has one preview tab");
        assert_eq!((active(&app, cx), strip(&app, cx)), (tab, vec![w1, tab]));
        assert_eq!(in_sub(&app, cx, Some("api")), [a1, a2]);
    }

    #[gpui_kit::test]
    fn close_other_tabs_leaves_the_other_groups_alone(cx: &mut TestAppContext) {
        let repo = Repo::new("sub-close");
        let (app, [top, a1, a2, w1]) = grouped(cx, &repo);
        app.at_prompt(cx, a1);
        let menu = app.read(cx, |a, cx| {
            let (w, t) = a.find_tab(a2).expect("open");
            a.tab_menu(w, t, RenamePlace::Strip, cx)
        });
        pick(&app, cx, menu, tr("app.tab.close_others"));
        assert_eq!(ids(&app, cx), [top, a2, w1]);
    }

    #[gpui_kit::test]
    fn a_tab_an_agent_opens_joins_the_group_of_its_terminal(cx: &mut TestAppContext) {
        let repo = Repo::new("sub-agent");
        repo.commit("notes.txt", "one\n", "first");
        let (app, [top, a1, a2, w1]) = grouped(cx, &repo);
        // The user looks at `api`; the command comes from the terminal in `web`.
        let made = run(&app, cx, w1, &["tab", "new", "terminal", "--split"]);
        assert_eq!(in_sub(&app, cx, Some("web")), [w1, id_of(&made)]);
        assert_eq!((active(&app, cx), made["listed"].clone()), (a2, json!(true)), "the view stays");
        assert!(!app.read(cx, |a, _| a.is_split()));
        let file = repo.work.join("notes.txt");
        let opened = run(&app, cx, w1, &["open", file.to_str().expect("utf-8")]);
        assert_eq!(in_sub(&app, cx, Some("web")), [w1, id_of(&made), id_of(&opened)]);
        assert_eq!(active(&app, cx), a2);
        let out = run(&app, cx, w1, &["tab", "new", "terminal", "--new", "--no-sub"]);
        assert_eq!(in_sub(&app, cx, None), [top, id_of(&out)]);
        assert_eq!(in_sub(&app, cx, Some("api")), [a1, a2]);
    }

    #[gpui_kit::test]
    fn an_idle_tab_is_reused_only_in_its_own_group(cx: &mut TestAppContext) {
        let repo = Repo::new("sub-reuse");
        let (app, [top, a1, _, w1]) = grouped(cx, &repo);
        app.at_prompt(cx, a1);
        app.act(cx, |a, _, _| {
            let (w, t) = a.find_tab(a1).expect("open");
            a.workspaces[w].tabs[t].used.at = 1;
        });
        // `a1` is free, but in `api`.
        let made = run(&app, cx, top, &["tab", "new", "terminal", "--sub", "web"]);
        assert_eq!(made["reused"], json!(false));
        assert_eq!(in_sub(&app, cx, Some("web")), [w1, id_of(&made)]);
        let taken = run(&app, cx, top, &["tab", "new", "terminal", "--sub", "api"]);
        assert_eq!((id_of(&taken), taken["reused"].clone()), (a1, json!("idle")));
    }

    #[gpui_kit::test]
    fn commands_make_rename_list_and_remove(cx: &mut TestAppContext) {
        let repo = Repo::new("sub-cli");
        let (app, [top, a1, a2, w1]) = grouped(cx, &repo);
        app.front(cx, a1, "claude");
        let list = run(&app, cx, top, &["workspace", "sub"]);
        assert_eq!(list[0], json!({ "sub": "api", "tabs": 2, "agents": 1, "active": true, "folded": false }));
        assert_eq!(list[1]["sub"], "web");
        let agents = run(&app, cx, w1, &["agents", "--sub", "api"]);
        assert_eq!((agents[0]["tab"].clone(), agents[0]["agent"].clone()), (json!(a1), json!("claude")));
        assert_eq!((agents[0]["state"].clone(), agents.as_array().map(Vec::len)), (json!("idle"), Some(1)));
        let rows = run(&app, cx, top, &["tab", "list", "--sub", "web"]);
        assert_eq!((rows[0]["id"].clone(), rows[0]["sub"].clone()), (json!(w1), json!("web")));
        assert_eq!(rows.as_array().map(Vec::len), Some(1));

        run(&app, cx, top, &["tab", "move", &a2.to_string(), "--sub", "web"]);
        assert_eq!(in_sub(&app, cx, Some("web")), [w1, a2]);
        assert_eq!(active(&app, cx), a2, "the tab in view stays in view");
        run(&app, cx, top, &["workspace", "sub", "rename", "web", "web app"]);
        assert_eq!(in_sub(&app, cx, Some("web app")), [w1, a2]);
        run(&app, cx, top, &["workspace", "sub", "fold", "web app"]);
        run(&app, cx, top, &["workspace", "sub", "select", "api"]);
        assert_eq!(active(&app, cx), a1);
        let removed = run(&app, cx, top, &["workspace", "sub", "remove", "web app"]);
        assert_eq!(removed["tabs_moved_out"], 2);
        assert_eq!(in_sub(&app, cx, None), [top, w1, a2], "no tab closed");

        let (long, a1) = ("x".repeat(41), a1.to_string());
        for wrong in [
            &["workspace", "sub", "new", "api"][..],
            &["workspace", "sub", "new", " "],
            &["workspace", "sub", "new", "two", "words"],
            &["workspace", "sub", "new", &long],
            &["workspace", "sub", "rename", "api"],
            &["workspace", "sub", "explode"],
            &["tab", "new", "terminal", "--sub", "nowhere"],
            &["tab", "move", &a1, "--sub", "api", "--no-sub"],
            &["agents", "self", "--sub", "api"],
        ] {
            assert!(app.command(cx, Some(top), wrong).is_err(), "{wrong:?}");
        }
        assert_eq!(ids(&app, cx).len(), 4, "a refused command opens nothing");
    }

    #[gpui_kit::test]
    fn panes_keep_a_group_together_and_come_back_with_it(cx: &mut TestAppContext) {
        let repo = Repo::new("sub-panes");
        let (app, [_, a1, a2, w1]) = grouped(cx, &repo);
        let shown = |cx: &mut TestAppContext| {
            let mut shown = app.read(cx, |a, _| a.layout().shown());
            shown.sort_unstable();
            shown
        };
        // `api` shows two panes, then the user goes to `web` and back.
        app.dispatch(cx, ToggleSplit);
        assert_eq!(shown(cx), [a1, a2], "the second pane shows a tab of the same group");
        run(&app, cx, w1, &["workspace", "sub", "select", "web"]);
        assert_eq!((active(&app, cx), strip(&app, cx)), (w1, vec![w1]));
        run(&app, cx, w1, &["workspace", "sub", "select", "api"]);
        assert_eq!((active(&app, cx), shown(cx)), (a2, vec![a1, a2]));
        // The only tab of its group in the pane: a new terminal comes beside it, and no other group shows up.
        app.act(cx, |a, _, cx| a.split_tab(a2, false, cx));
        let subs = app.read(cx, |a, _| {
            a.layout().shown().into_iter().map(|id| a.sub_of(id).map(str::to_owned)).collect::<Vec<_>>()
        });
        assert_eq!(subs, vec![Some("api".to_owned()); 3]);
    }

    #[gpui_kit::test]
    fn the_only_tab_of_a_group_shows_beside_another_group(cx: &mut TestAppContext) {
        let repo = Repo::new("sub-split-one");
        let (app, [_, a1, a2, w1]) = grouped(cx, &repo);
        app.act(cx, |a, _, cx| a.split_tab(w1, false, cx));
        let mut shown = app.read(cx, |a, _| a.layout().shown());
        shown.sort_unstable();
        assert_eq!((shown, ids(&app, cx).len()), (vec![a2, w1], 4), "no new tab");
        // Now `w1` is alone in its pane. What opens beside it is in its group, wherever the keyboard is.
        let api_tab = a2.to_string();
        let look_at_api = ["tab", "select", &api_tab];
        run(&app, cx, w1, &look_at_api);
        app.act(cx, |a, _, cx| a.split_tab(w1, false, cx));
        run(&app, cx, w1, &look_at_api);
        let folder = repo.work.clone();
        app.act(cx, move |a, window, cx| a.split_terminal(w1, folder, true, window, cx));
        assert_eq!((in_sub(&app, cx, Some("web")).len(), in_sub(&app, cx, Some("api"))), (3, vec![a1, a2]));
    }

    #[gpui_kit::test]
    fn a_dropped_tab_goes_into_the_group_and_out_again(cx: &mut TestAppContext) {
        let repo = Repo::new("sub-drop");
        let (app, [top, a1, a2, w1]) = grouped(cx, &repo);
        app.act(cx, |a, _, cx| a.drop_on_sub(0, Some("web"), &dragged(a1), cx));
        assert_eq!((in_sub(&app, cx, Some("api")), in_sub(&app, cx, Some("web"))), (vec![a2], vec![w1, a1]));
        app.act(cx, |a, _, cx| a.drop_on_sub(0, None, &dragged(a1), cx));
        assert_eq!(in_sub(&app, cx, None), [top, a1]);
        // A new place among its own is counted within the group, not in the whole list.
        app.act(cx, |a, _, cx| {
            let place = a.workspaces[0].place_in_section(top, 1);
            a.move_tab(&dragged(top), 0, place, cx)
        });
        assert_eq!(in_sub(&app, cx, None), [a1, top]);
    }

    /// Drags with the mouse from the `from`th row of the sidebar to the `to`th. The workspace name is row 0.
    fn drag_row(app: &AppWindow, cx: &mut TestAppContext, from: usize, to: usize) {
        let (top, _) = app.read(cx, |a, _| a.workspace_edges().expect("laid out")[0]);
        let middle = |row: usize| top + super::ROW_HEIGHT / 2. + row as f32 * (super::ROW_HEIGHT + 1.);
        let (start, end) = (middle(from), middle(to));
        let at = |y: f32| point(px(90.), px(y));
        let (left, none) = (MouseButton::Left, Modifiers::default());
        VisualTestContext::from_window(app.window, cx).simulate_mouse_down(at(start), left, none);
        // Small steps, as a hand makes them: the row follows the pointer from the second one on.
        for step in 1..=10 {
            let y = start + (end - start) * step as f32 / 10.;
            VisualTestContext::from_window(app.window, cx).simulate_mouse_move(at(y), left, none);
            test_ui::settle(cx, app.window);
        }
        VisualTestContext::from_window(app.window, cx).simulate_mouse_up(at(end), left, none);
        test_ui::settle(cx, app.window);
    }

    #[gpui_kit::test]
    fn the_mouse_drags_a_tab_onto_a_name_and_back_to_the_top(cx: &mut TestAppContext) {
        let repo = Repo::new("sub-mouse");
        let (app, [top, a1, a2, w1]) = grouped(cx, &repo);
        // Without the slides: the test takes the next row before the last one is back in its place.
        cx.update(|cx| cx.set_reduce_motion(true));
        // Rows: the workspace, top, New Tab, api, a1, a2, web, w1.
        drag_row(&app, cx, 4, 6);
        assert_eq!((in_sub(&app, cx, Some("api")), in_sub(&app, cx, Some("web"))), (vec![a2], vec![w1, a1]));
        // The workspace, top, New Tab, api, a2, web, w1, a1.
        drag_row(&app, cx, 7, 1);
        assert_eq!((in_sub(&app, cx, None), in_sub(&app, cx, Some("web"))), (vec![top, a1], vec![w1]));
        // The workspace, top, a1, New Tab, ...: within its own list it only changes place.
        drag_row(&app, cx, 1, 2);
        assert_eq!(in_sub(&app, cx, None), [a1, top]);
    }

    #[gpui_kit::test]
    fn the_user_makes_names_and_removes_one_in_the_sidebar(cx: &mut TestAppContext) {
        let repo = Repo::new("sub-ui");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let names = |cx: &mut TestAppContext| -> Vec<String> {
            app.read(cx, |a, _| a.workspaces[0].subs.iter().map(|s| s.name.clone()).collect())
        };
        let type_name = |cx: &mut TestAppContext, name: &'static str| {
            app.act(cx, move |a, window, cx| a.rename_input.update(cx, |s, cx| s.set_value(name, window, cx)));
            app.keys(cx, "enter");
        };
        let menu = app.read(cx, |a, _| a.workspace_menu(0));
        pick(&app, cx, menu, tr("sub.menu.new"));
        assert_eq!(names(cx), [tr("sub.default_name")]);
        type_name(cx, " api ");
        assert_eq!(names(cx), ["api"]);
        // An empty name keeps the old one; a name that is taken gets a number.
        app.act(cx, |a, window, cx| a.start_sub_rename(0, "api".into(), window, cx));
        type_name(cx, "");
        assert_eq!(names(cx), ["api"]);
        app.act(cx, |a, _, cx| {
            a.add_sub(0, "web".into(), cx);
            a.name_sub(0, "web", "api", cx);
        });
        assert_eq!(names(cx), ["api", "api 2"]);

        let menu = app.read(cx, |a, _| a.new_tab_entries(0, "api"));
        pick(&app, cx, menu, &tr_args("app.menu.new_kind_tab", &[("kind", &TabKind::Shell.label())]));
        let tab = active(&app, cx);
        assert_eq!(in_sub(&app, cx, Some("api")), [tab]);
        // The name of the group in view folds it; another one's name goes there.
        let press = |cx: &mut TestAppContext, name: &'static str| {
            app.act(cx, move |a, window, cx| a.press_sub(0, name, window, cx));
            app.read(cx, |a, _| a.workspaces[0].subs.iter().map(|s| s.open).collect::<Vec<_>>())
        };
        assert_eq!(press(cx, "api"), [false, true]);
        app.act(cx, |a, _, _| a.select_tab(0, 0));
        assert_eq!(press(cx, "api"), [true, true]);
        assert_eq!(active(&app, cx), tab);
        assert_eq!(press(cx, "api 2"), [true, false], "an empty one only folds");

        let menu = app.read(cx, |a, _| a.sub_menu(0, "api"));
        pick(&app, cx, menu, tr("sub.menu.remove"));
        assert_eq!((names(cx), ids(&app, cx).len()), (vec!["api 2".to_owned()], 2));
        assert_eq!(active(&app, cx), tab);
    }

    #[gpui_kit::test]
    fn notifications_limited_to_a_group_show_and_clear_only_its_own(cx: &mut TestAppContext) {
        let repo = Repo::new("sub-alerts");
        let (app, [top, a1, _, w1]) = grouped(cx, &repo);
        app.act(cx, |a, _, _| {
            for id in [top, a1, w1] {
                a.push_alert(Some(crate::notify::Target::Tab(id)), format!("from {id}"), String::new(), false);
            }
            a.push_alert(None, "from nobody".into(), String::new(), false);
        });
        let shown = |cx: &mut TestAppContext| -> Vec<String> {
            app.read(cx, |a, _| a.shown_alerts().map(|alert| alert.title.clone()).collect())
        };
        assert_eq!(shown(cx).len(), 4);
        let listed = run(&app, cx, top, &["notifications", "list", "--sub", "web"]);
        assert_eq!((listed[0]["title"].clone(), listed.as_array().map(Vec::len)), (json!(format!("from {w1}")), Some(1)));
        app.act(cx, |a, _, _| {
            a.alert_sub = Some("api".into());
            a.mark_alerts_read();
        });
        assert_eq!(shown(cx), [format!("from {a1}")]);
        assert_eq!(app.read(cx, |a, _| a.unread_count()), 3, "what is not listed stays unread");
        app.dispatch(cx, crate::shortcuts::ClearNotifications);
        assert!(shown(cx).is_empty());
        // Without the group the filter is gone, and the rest is still there.
        run(&app, cx, top, &["workspace", "sub", "remove", "api"]);
        assert_eq!(shown(cx).len(), 3);
    }

    #[gpui_kit::test]
    fn groups_come_back_after_a_restart_and_older_files_open_as_before(cx: &mut TestAppContext) {
        let repo = Repo::new("sub-restore");
        let (app, [top, ..]) = grouped(cx, &repo);
        run(&app, cx, top, &["workspace", "sub", "fold", "web"]);
        let restore = |cx: &mut TestAppContext, saved: crate::session::Saved| {
            app.act(cx, move |a, _, _| {
                a.workspaces.clear();
                a.restore_session(&saved);
            });
            app.read(cx, |a, _| {
                let ws = &a.workspaces[0];
                let tabs: Vec<Option<String>> = ws.tabs.iter().map(|t| t.sub.clone()).collect();
                (ws.subs.clone(), tabs)
            })
        };
        let saved = app.read(cx, |a, cx| a.saved_state(cx));
        let (subs, tabs) = restore(cx, saved);
        let sub = |name: &str| Some(name.to_owned());
        assert_eq!(tabs, [None, sub("api"), sub("api"), sub("web")]);
        let kept: Vec<(&str, bool)> = subs.iter().map(|s| (s.name.as_str(), s.open)).collect();
        assert_eq!(kept, [("api", true), ("web", false)]);
        assert_eq!(app.read(cx, |a, _| a.current_sub(0).map(str::to_owned)), sub("api"));

        // What a version without sub-workspaces writes back: the same tabs and no groups.
        let mut saved = app.read(cx, |a, cx| a.saved_state(cx));
        saved.workspaces[0].subs.clear();
        saved.workspaces[0].tabs[1].sub = None;
        let (subs, tabs) = restore(cx, saved);
        assert_eq!((subs, tabs), (Vec::<Sub>::new(), vec![None; 4]), "a name without its group is dropped, not the tab");
    }

    #[gpui_kit::test]
    fn a_workspace_without_groups_shows_nothing_new(cx: &mut TestAppContext) {
        let repo = Repo::new("sub-none");
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.dispatch(cx, NewTerminal);
        app.dispatch(cx, SplitRight);
        let tabs = ids(&app, cx);
        assert_eq!(app.read(cx, |a, _| a.tabs_in_view()), [0, 1, 2]);
        let list = run(&app, cx, tabs[0], &["tab", "list"]);
        assert!(list[0].get("sub").is_none(), "no column for what nobody uses: {list}");
        app.act(cx, |a, _, cx| {
            assert!(a.move_to_sub_entries(0, 0).is_empty());
            assert!(a.render_alert_filter(cx).is_none());
        });
    }
}
