//! The order of the workspaces in the sidebar. The drag, the right-click menu and
//! `cozzle workspace move` all go through `move_workspace`.
//!
//! A repository moves together with the worktrees shown under it, and such a worktree moves only
//! among its siblings, so a worktree never ends up under another repository.

use super::*;

use crate::i18n::tr;

/// The workspace being dragged. Its own type, so that a tab never drops into a workspace's place
/// and the other way round.
#[derive(Clone)]
pub(super) struct DraggedWorkspace {
    pub index: usize,
    pub root: PathBuf,
    pub label: SharedString,
}

/// Where the dragged workspace would land.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct WorkspaceDrop {
    from: usize,
    to: usize,
    /// The workspace the line is drawn above; the number of workspaces for the end of the list.
    before: usize,
}

/// How one workspace can move.
#[derive(Debug, PartialEq)]
struct Slots {
    from: usize,
    /// How many workspaces move: a repository takes its worktrees along.
    len: usize,
    /// The positions it may start at afterwards, in order. Always includes `from`.
    stops: Vec<usize>,
}

/// Whether each workspace is a worktree shown right under its repository. `rows` are
/// (folder, the repository it is a worktree of).
fn nested(rows: &[(&Path, Option<&Path>)]) -> Vec<bool> {
    let mut head = None;
    rows.iter()
        .map(|&(root, origin)| {
            let is_nested = origin.is_some() && origin == head;
            if !is_nested {
                head = Some(root);
            }
            is_nested
        })
        .collect()
}

impl Slots {
    fn new(rows: &[(&Path, Option<&Path>)], from: usize) -> Option<Self> {
        let nested = nested(rows);
        let is_nested = *nested.get(from)?;
        let count = nested.len();
        let group_end = (from + 1..count).find(|&i| !nested[i]).unwrap_or(count);
        if is_nested {
            let head = nested[..from].iter().rposition(|n| !n)?;
            return Some(Self {
                from,
                len: 1,
                stops: (head + 1..group_end).collect(),
            });
        }
        let len = group_end - from;
        let mut stops: Vec<usize> = (0..=count)
            .filter(|&i| i == count || !nested[i])
            .map(|i| if i <= from { i } else { i - len })
            .collect();
        stops.dedup();
        Some(Self { from, len, stops })
    }

    fn next(&self) -> Option<usize> {
        self.stops.iter().copied().find(|&s| s > self.from)
    }

    fn previous(&self) -> Option<usize> {
        self.stops.iter().copied().rfind(|&s| s < self.from)
    }

    /// The allowed position for a move to `to`; past the last one means the last one.
    fn snap(&self, to: usize) -> usize {
        let stop = if to > self.from {
            self.stops.iter().find(|&&s| s >= to).or(self.stops.last())
        } else {
            self.stops
                .iter()
                .rfind(|&&s| s <= to)
                .or(self.stops.first())
        };
        stop.copied().unwrap_or(self.from)
    }

    /// The workspace (by its position now) that `stop` puts the moved ones in front of.
    fn before(&self, stop: usize) -> usize {
        if stop <= self.from {
            stop
        } else {
            stop + self.len
        }
    }

    /// Where the workspace at `old` is after the move to `to`.
    fn moved(&self, to: usize, old: usize) -> usize {
        let (from, len) = (self.from, self.len);
        if (from..from + len).contains(&old) {
            old - from + to
        } else if (from + len..to + len).contains(&old) {
            old - len
        } else if (to..from).contains(&old) {
            old + len
        } else {
            old
        }
    }

    /// The place for a pointer at `y`: the nearest allowed gap. `edges` are the top and bottom of
    /// each workspace. Both ends of the moved block mean "stay".
    fn drop_at(&self, edges: &[(f32, f32)], y: f32) -> Option<WorkspaceDrop> {
        let gap = |before: usize| match edges.get(before) {
            Some(&(top, _)) => Some(top),
            None => edges.last().map(|&(_, bottom)| bottom),
        };
        self.stops
            .iter()
            .map(|&to| (to, self.before(to)))
            .chain([(self.from, self.from + self.len)])
            .filter_map(|(to, before)| Some(((gap(before)? - y).abs(), to, before)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, to, before)| WorkspaceDrop {
                from: self.from,
                to,
                before,
            })
    }
}

impl CozzleApp {
    fn workspace_slots(&self, workspace: usize) -> Option<Slots> {
        let rows: Vec<(&Path, Option<&Path>)> = self
            .workspaces
            .iter()
            .map(|ws| (ws.root.as_path(), ws.worktree_of.as_deref()))
            .collect();
        Slots::new(&rows, workspace)
    }

    /// Moves a workspace so that it starts at `to`, or at the nearest place that keeps worktrees
    /// with their repository. Returns where it is now.
    pub(super) fn move_workspace(
        &mut self,
        from: usize,
        to: usize,
        cx: &mut Context<Self>,
    ) -> usize {
        let Some(slots) = self.workspace_slots(from) else {
            return from;
        };
        let to = slots.snap(to);
        if to == from {
            return from;
        }
        if to > from {
            self.workspaces[from..to + slots.len].rotate_left(slots.len);
        } else {
            self.workspaces[to..from + slots.len].rotate_right(slots.len);
        }
        // Everything that holds a position in the list follows its workspace.
        self.active_workspace = slots.moved(to, self.active_workspace);
        self.new_tab_menu = self.new_tab_menu.map(|w| slots.moved(to, w));
        self.anim.workspace = self
            .anim
            .workspace
            .map(|(w, fold)| (slots.moved(to, w), fold));
        self.motion.workspace_drop = None;
        // The entries of an open menu hold positions too.
        self.close_menu(cx);
        self.save_session(cx);
        cx.notify();
        to
    }

    /// "Move Up" and "Move Down", each only when there is a place to go.
    pub(super) fn workspace_order_entries(&self, workspace: usize) -> Vec<menu::Entry<Self>> {
        let Some(slots) = self.workspace_slots(workspace) else {
            return Vec::new();
        };
        let moves = [
            (tr("app.workspace.move_up"), slots.previous()),
            (tr("app.workspace.move_down"), slots.next()),
        ];
        let mut entries: Vec<menu::Entry<Self>> = moves
            .into_iter()
            .filter_map(|(label, to)| {
                let to = to?;
                Some(item(label, move |this: &mut Self, _, cx| {
                    this.move_workspace(workspace, to, cx);
                }))
            })
            .collect();
        if !entries.is_empty() {
            entries.insert(0, separator());
        }
        entries
    }

    /// Where the dragged workspace is now: the list may have changed during the drag.
    fn dragged_index(&self, dragged: &DraggedWorkspace) -> Option<usize> {
        let is_same = self
            .workspaces
            .get(dragged.index)
            .is_some_and(|ws| ws.root == dragged.root);
        if is_same {
            Some(dragged.index)
        } else {
            self.ws_index(&dragged.root)
        }
    }

    /// Top and bottom of each workspace on screen, from the last frame.
    pub(super) fn workspace_edges(&self) -> Option<Vec<(f32, f32)>> {
        let list = &self.motion.workspace_list;
        let count = self.workspaces.len();
        // The remote address row can come before the workspaces.
        let first = list.children_count().checked_sub(count)?;
        (first..first + count)
            .map(|i| {
                let b = list.bounds_for_item(i)? + list.offset();
                Some((f32::from(b.top()), f32::from(b.bottom())))
            })
            .collect()
    }

    pub(super) fn drag_workspace(
        &mut self,
        event: &DragMoveEvent<DraggedWorkspace>,
        cx: &mut Context<Self>,
    ) {
        let at = event.event.position;
        let drop = if event.bounds.contains(&at) {
            self.dragged_index(event.drag(cx))
                .and_then(|from| self.workspace_slots(from))
                .and_then(|slots| slots.drop_at(&self.workspace_edges()?, f32::from(at.y)))
        } else {
            None
        };
        if drop != self.motion.workspace_drop {
            self.motion.workspace_drop = drop;
            cx.notify();
        }
    }

    pub(super) fn drop_workspace(&mut self, dragged: &DraggedWorkspace, cx: &mut Context<Self>) {
        let Some(drop) = self.motion.workspace_drop.take() else {
            return;
        };
        if self.dragged_index(dragged) == Some(drop.from) {
            self.move_workspace(drop.from, drop.to, cx);
        }
        cx.notify();
    }

    pub(super) fn is_dragged_workspace(&self, workspace: usize) -> bool {
        self.motion
            .workspace_drop
            .is_some_and(|d| d.from == workspace)
    }

    /// The line that shows where the dragged workspace lands, for the workspace next to it.
    pub(super) fn workspace_drop_line(&self, workspace: usize) -> Option<Div> {
        let drop = self.motion.workspace_drop.filter(|d| d.to != d.from)?;
        let line = div()
            .absolute()
            .left_0()
            .right_0()
            .h(px(2.))
            .bg(theme::accent());
        // In the middle of the 4pt gap; the first workspace has none above it.
        if drop.before == workspace {
            Some(line.top(px(if workspace == 0 { 0. } else { -3. })))
        } else if drop.before == workspace + 1 && drop.before == self.workspaces.len() {
            Some(line.bottom(px(-3.)))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Slots, WorkspaceDrop};

    /// `a` and `b` are repositories, `a1` and `a2` worktrees of `a`, and so on.
    fn slots(names: &[&str], from: usize) -> Slots {
        let rows: Vec<(&Path, Option<&Path>)> = names
            .iter()
            .map(|n| (Path::new(*n), (n.len() > 1).then(|| Path::new(&n[..1]))))
            .collect();
        Slots::new(&rows, from).expect("in the list")
    }

    #[test]
    fn a_repository_moves_past_whole_groups_with_its_worktrees() {
        let s = slots(&["a", "a1", "b", "b1", "b2", "c"], 0);
        assert_eq!((s.len, s.stops.as_slice()), (2, [0, 3, 4].as_slice()));
        assert_eq!((s.previous(), s.next()), (None, Some(3)));
        // Inside b's group is not a place; the move goes past it.
        assert_eq!((s.snap(1), s.snap(99), s.snap(0)), (3, 4, 0));
        let s = slots(&["a", "a1", "b", "b1", "b2", "c"], 5);
        assert_eq!((s.len, s.stops.as_slice()), (1, [0, 2, 5].as_slice()));
        assert_eq!((s.previous(), s.next()), (Some(2), None));
        assert_eq!(s.snap(4), 2);
    }

    #[test]
    fn a_worktree_moves_only_among_its_siblings() {
        let s = slots(&["a", "b", "b1", "b2", "c"], 2);
        assert_eq!((s.len, s.stops.as_slice()), (1, [2, 3].as_slice()));
        assert_eq!((s.snap(0), s.snap(99)), (2, 3));
        // Without its repository above it, a worktree moves like any other workspace.
        let s = slots(&["b", "a1", "c"], 1);
        assert_eq!(s.stops, [0, 1, 2]);
    }

    #[test]
    fn every_position_follows_its_workspace() {
        let names = ["a", "a1", "b", "c", "c1", "d"];
        for from in 0..names.len() {
            let s = slots(&names, from);
            for &to in &s.stops {
                let mut order = names.to_vec();
                let block: Vec<&str> = order.drain(from..from + s.len).collect();
                order.splice(to..to, block);
                for (old, name) in names.iter().enumerate() {
                    assert_eq!(order[s.moved(to, old)], *name, "{from} to {to}, {old}");
                }
            }
        }
    }

    #[test]
    fn the_pointer_picks_the_nearest_allowed_gap() {
        let s = slots(&["a", "a1", "b", "c"], 2);
        let edges = [(0., 100.), (104., 200.), (204., 300.), (304., 400.)];
        let at = |y| s.drop_at(&edges, y).expect("a place");
        assert_eq!(
            at(10.),
            WorkspaceDrop {
                from: 2,
                to: 0,
                before: 0
            }
        );
        assert_eq!(
            at(390.),
            WorkspaceDrop {
                from: 2,
                to: 3,
                before: 4
            }
        );
        // Over itself, and over the gap inside a's group, it stays.
        assert_eq!((at(210.).to, at(290.).to, at(150.).to), (2, 2, 2));
    }
}

#[cfg(test)]
mod ui_tests {
    use std::path::PathBuf;

    use gpui_kit::{
        AppContext as _, InputEvent as _, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
        MouseUpEvent, Pixels, Point, TestAppContext, point, px,
    };

    use super::super::test_ui::{self, AppWindow, Repo};
    use crate::i18n::tr;
    use crate::menu::Entry;
    use crate::shortcuts::SelectWorkspace;

    fn roots(app: &AppWindow, cx: &mut TestAppContext) -> Vec<PathBuf> {
        app.read(cx, |a, _| {
            a.workspaces.iter().map(|w| w.root.clone()).collect()
        })
    }

    /// The folder and tab the user sees.
    fn shown(app: &AppWindow, cx: &mut TestAppContext) -> (PathBuf, Option<usize>) {
        app.read(cx, |a, _| {
            (
                a.workspaces[a.active_workspace].root.clone(),
                a.active_tab_id(),
            )
        })
    }

    fn labels(app: &AppWindow, cx: &mut TestAppContext, w: usize) -> Vec<String> {
        let entries = app.read(cx, |a, _| a.workspace_menu(w));
        let label = |e| match e {
            Entry::Item { label, .. } => Some(label.to_string()),
            Entry::Separator => None,
        };
        entries.into_iter().filter_map(label).collect()
    }

    fn mouse(app: &AppWindow, cx: &mut TestAppContext, event: gpui_kit::PlatformInput) {
        cx.update_window(app.window, |_, window, cx| {
            window.dispatch_event(event, cx);
        })
        .expect("the window is open");
        test_ui::settle(cx, app.window);
    }

    fn press(at: Point<Pixels>) -> gpui_kit::PlatformInput {
        MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }
        .to_platform_input()
    }

    fn drag_to(at: Point<Pixels>) -> gpui_kit::PlatformInput {
        MouseMoveEvent {
            position: at,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        }
        .to_platform_input()
    }

    fn release(at: Point<Pixels>) -> gpui_kit::PlatformInput {
        MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .to_platform_input()
    }

    /// The middle of a workspace's header row.
    fn header(app: &AppWindow, cx: &mut TestAppContext, w: usize) -> Point<Pixels> {
        let (top, _) = app.read(cx, move |a, _| a.workspace_edges().expect("laid out")[w]);
        point(px(60.), px(top + super::ROW_HEIGHT / 2.))
    }

    #[gpui_kit::test]
    fn the_shown_tab_stays_shown_wherever_workspaces_move(cx: &mut TestAppContext) {
        let repos = ["order-a", "order-b", "order-c"].map(Repo::new);
        let [a, b, c] = repos.each_ref().map(|r| r.work.clone());
        let app = test_ui::open_app(cx, &[&a, &b, &c]);
        app.dispatch(cx, SelectWorkspace(1));
        let before = shown(&app, cx);
        assert_eq!(before.0, b);
        let mut steps = Vec::new();
        // Others move over it both ways, then it moves itself, down and up.
        for (from, to) in [(0, 2), (2, 0), (1, 2), (2, 0)] {
            app.act(cx, move |a, _, cx| {
                a.new_tab_menu = Some(a.active_workspace);
                a.move_workspace(from, to, cx);
            });
            assert_eq!(shown(&app, cx), before, "{from} to {to}");
            assert!(app.read(cx, |a, _| a.new_tab_menu == Some(a.active_workspace)));
            steps.push(roots(&app, cx));
        }
        let wanted: [[&PathBuf; 3]; 4] = [[&b, &c, &a], [&a, &b, &c], [&a, &c, &b], [&b, &a, &c]];
        for (step, wanted) in steps.iter().zip(wanted) {
            assert!(step.iter().eq(wanted), "{step:?}");
        }
        // The number shortcuts follow the order on screen.
        app.dispatch(cx, SelectWorkspace(2));
        assert_eq!(shown(&app, cx).0, c);
    }

    #[gpui_kit::test]
    fn a_move_is_saved_at_once(cx: &mut TestAppContext) {
        let (one, two) = (Repo::new("order-save-a"), Repo::new("order-save-b"));
        let app = test_ui::open_app(cx, &[&one.work, &two.work]);
        app.act(cx, |a, _, cx| {
            a.move_workspace(0, 1, cx);
        });
        let file = crate::settings::test_dir().join("session.json");
        let wanted = [two.work.clone(), one.work.clone()];
        test_ui::wait_until(cx, app.window, |_| {
            std::fs::read(&file)
                .ok()
                .and_then(|text| serde_json::from_slice::<serde_json::Value>(&text).ok())
                .and_then(|saved| saved["workspaces"].as_array().cloned())
                .is_some_and(|list| {
                    list.iter()
                        .map(|w| w["root"].as_str())
                        .eq(wanted.iter().map(|r| r.to_str()))
                })
        });
    }

    /// Its entries hold positions, which shift when a workspace opens above or closes.
    #[gpui_kit::test]
    fn an_open_menu_closes_when_the_list_changes(cx: &mut TestAppContext) {
        let (one, two) = (Repo::new("order-stale-a"), Repo::new("order-stale-b"));
        for repo in [&one, &two] {
            repo.commit("a.txt", "one\n", "first");
        }
        let app = test_ui::open_app(cx, &[&one.work, &two.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let open = |cx: &mut TestAppContext| {
            app.act(cx, |a, _, cx| {
                let entries = a.workspace_menu(1);
                a.open_menu(Default::default(), entries, cx);
                assert!(a.menu.is_some());
            });
        };
        open(cx);
        app.command(cx, Some(tab), &["worktree", "new", "above"]).expect("makes it");
        assert!(app.read(cx, |a, _| a.menu.is_none()), "a worktree opened above");
        open(cx);
        app.act(cx, |a, _, cx| a.remove_workspace_now(1, cx));
        assert!(app.read(cx, |a, _| a.menu.is_none()), "a workspace closed");
    }

    #[gpui_kit::test]
    fn the_menu_offers_only_moves_that_have_a_place(cx: &mut TestAppContext) {
        let (one, two) = (Repo::new("order-menu-a"), Repo::new("order-menu-b"));
        let app = test_ui::open_app(cx, &[&one.work, &two.work]);
        let (up, down) = (tr("app.workspace.move_up"), tr("app.workspace.move_down"));
        let has = |labels: &[String], l: &str| labels.iter().any(|x| x == l);
        let (first, last) = (labels(&app, cx, 0), labels(&app, cx, 1));
        assert!(!has(&first, up) && has(&first, down));
        assert!(has(&last, up) && !has(&last, down));
        let run = app
            .read(cx, |a, _| a.workspace_menu(1))
            .into_iter()
            .find_map(|e| match e {
                Entry::Item { label, run, .. } if label == up => Some(run),
                _ => None,
            });
        app.act(cx, move |a, window, cx| {
            run.expect("Move Up")(a, window, cx)
        });
        assert_eq!(roots(&app, cx), [two.work.clone(), one.work.clone()]);
    }

    #[gpui_kit::test]
    fn the_cli_moves_and_checks_its_numbers(cx: &mut TestAppContext) {
        let repos = ["order-cli-a", "order-cli-b", "order-cli-c"].map(Repo::new);
        let [a, b, c] = repos.each_ref().map(|r| r.work.clone());
        let app = test_ui::open_app(cx, &[&a, &b, &c]);
        for bad in [
            &["workspace", "move"][..],
            &["workspace", "move", "1"],
            &["workspace", "move", "0", "--index", "2"],
            &["workspace", "move", "4", "--index", "1"],
            &["workspace", "move", "1", "--index", "0"],
            &["workspace", "move", "1", "--index", "x"],
        ] {
            assert!(app.command(cx, None, bad).is_err(), "{bad:?}");
        }
        assert_eq!(roots(&app, cx), [a.clone(), b.clone(), c.clone()]);
        let moved = app
            .command(cx, None, &["workspace", "move", "3", "--index", "1"])
            .expect("moved");
        assert_eq!(moved["number"], 1);
        // Past the end is the end, as for tabs.
        let moved = app
            .command(cx, None, &["workspace", "move", "1", "--index", "99"])
            .expect("moved");
        assert_eq!(moved["number"], 3);
        assert_eq!(roots(&app, cx), [a, b, c]);
    }

    #[gpui_kit::test]
    fn a_header_drag_moves_the_workspace_and_a_click_folds_it(cx: &mut TestAppContext) {
        let repos = ["order-drag-a", "order-drag-b", "order-drag-c"].map(Repo::new);
        let [a, b, c] = repos.each_ref().map(|r| r.work.clone());
        let app = test_ui::open_app(cx, &[&a, &b, &c]);
        test_ui::settle(cx, app.window);
        let first = header(&app, cx, 0);
        let end = app.read(cx, |a, _| a.workspace_edges().expect("laid out")[2].1);
        let end = point(first.x, px(end - 2.));

        mouse(&app, cx, press(first));
        mouse(&app, cx, drag_to(point(first.x, first.y + px(6.))));
        mouse(&app, cx, drag_to(end));
        assert!(
            app.read(cx, |a, _| a.workspace_drop_line(2).is_some()),
            "the line is under the last"
        );
        mouse(&app, cx, release(end));
        assert_eq!(roots(&app, cx), [b.clone(), c.clone(), a.clone()]);
        assert!(app.read(cx, |a, _| a.motion.workspace_drop.is_none()));
        assert!(
            app.read(cx, |a, _| a.workspaces.iter().all(|w| w.open)),
            "a drag does not fold"
        );

        // Let go outside the sidebar, and on its own place: nothing moves.
        let outside = point(px(700.), px(300.));
        let first = header(&app, cx, 0);
        for at in [outside, point(first.x, first.y + px(2.))] {
            mouse(&app, cx, press(first));
            mouse(&app, cx, drag_to(end));
            mouse(&app, cx, drag_to(at));
            mouse(&app, cx, release(at));
            assert_eq!(roots(&app, cx), [b.clone(), c.clone(), a.clone()]);
        }

        mouse(&app, cx, press(first));
        mouse(&app, cx, release(first));
        assert!(
            app.read(cx, |a, _| !a.workspaces[0].open),
            "a click still folds"
        );
    }

    /// The user allowed the command for what its card named; the list can change while the card waits.
    #[gpui_kit::test]
    fn an_allowed_command_hits_its_own_tab_after_a_move(cx: &mut TestAppContext) {
        use crate::agent_ask::Choice;
        let (one, two) = (Repo::new("order-card-a"), Repo::new("order-card-b"));
        for repo in [&one, &two] {
            repo.commit("a.txt", "one\n", "first");
            std::fs::write(repo.work.join("a.txt"), "two\n").expect("writes");
        }
        let app = test_ui::open_app(cx, &[&one.work, &two.work]);
        let [asking, target] = app.read(cx, |a, _| [0, 1].map(|w| a.workspaces[w].tabs[0].id));
        app.started(cx, asking);
        // A terminal starts when its workspace is first shown.
        app.dispatch(cx, SelectWorkspace(1));
        app.started(cx, target);
        let target_word = target.to_string();
        for args in [&["tab", "run", &target_word, "echo approved"][..], &["git", "stage", "--all"]] {
            let before = roots(&app, cx);
            let answer = app.command_later(cx, Some(asking), args);
            test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| !a.asks.is_empty()));
            let seq = app.read(cx, |a, _| a.asks[0].seq);
            app.act(cx, |a, _, cx| {
                a.move_workspace(0, 1, cx);
            });
            assert_ne!(roots(&app, cx), before, "moved while the card waits");
            app.act(cx, move |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
            test_ui::wait_until(cx, app.window, |_| !answer.is_empty());
            answer.try_recv().expect("answered").expect("ran");
        }
        assert!(test_ui::typed(target).contains("echo approved"));
        assert!(!test_ui::typed(asking).contains("echo approved"));
        let staged = ["diff", "--cached", "--name-only"];
        assert_eq!((one.git(&staged), two.git(&staged)), ("a.txt".to_owned(), String::new()));
    }
}
