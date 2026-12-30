//! 가운데 영역 칸 나누기의 앱 쪽. 칸 트리 자체는 `pane_tree`의 순수 함수이고, 여기서는 워크스페이스 탭 목록과
//! 맞추기, 그리기, 손잡이 끌기, 메뉴·단축키·CLI 연결만 한다.
//!
//! 워크스페이스 탭 목록은 늘 칸을 읽는 순서로 맞춘다. 그래서 ⌘1~9·다음/이전 탭·사이드바가 칸 순서를 따른다.
//! 포커스 칸의 보이는 탭이 늘 `active_tab`이라 단축키·포커스·닫기는 나누지 않았을 때와 똑같이 보는 칸에 걸린다.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use super::*;
use crate::i18n::tr;
use crate::pane_tree::{Divider, Layout, Rect};

/// 칸 그리기에 쓰는 지난 프레임 값.
#[derive(Default)]
pub(super) struct PaneUi {
    /// 지난번 그린 칸 영역 전체(창 좌표). 칸 자리를 정수 픽셀로 나누는 기준이다.
    pub bounds: Rc<Cell<Bounds<Pixels>>>,
    /// 디버그 빌드에서 포인터가 손잡이 위에 있는지(맨 위에서 포인터를 받아 끌기 커서를 보이는지). 화면 상태 덤프용.
    #[cfg(debug_assertions)]
    pub hovered: Rc<Cell<bool>>,
}

/// 칸 사이 손잡이를 끄는 중.
pub(super) struct SplitResize(pub Divider);

/// 창 좌표를 정수 픽셀로 맞춘 사각형.
fn area_of(b: Bounds<Pixels>) -> Rect {
    let (x, y) = (f32::from(b.origin.x).round(), f32::from(b.origin.y).round());
    Rect {
        x,
        y,
        w: (f32::from(b.origin.x + b.size.width).round() - x).max(0.),
        h: (f32::from(b.origin.y + b.size.height).round() - y).max(0.),
    }
}

fn position(tabs: &[crate::workspace::Tab], id: usize) -> Option<usize> {
    tabs.iter().position(|tab| tab.id == id)
}

impl CozzleApp {
    /// 보고 있는 워크스페이스의 칸 트리.
    pub(super) fn layout(&self) -> &Layout {
        &self.workspaces[self.active_workspace].layout
    }

    /// 보고 있는 워크스페이스를 둘 이상의 칸으로 나눴는지.
    pub(super) fn is_split(&self) -> bool {
        self.layout().count() > 1
    }

    /// 워크스페이스 탭 목록을 칸 트리 순서로 맞추고, 보는 워크스페이스면 포커스 칸의 보이는 탭을 `active_tab`으로 둔다.
    fn apply_layout(&mut self, w: usize) {
        let ws = &mut self.workspaces[w];
        let rank: HashMap<usize, usize> = ws
            .layout
            .tab_order()
            .into_iter()
            .enumerate()
            .map(|(i, id)| (id, i))
            .collect();
        ws.tabs
            .sort_by_key(|tab| rank.get(&tab.id).copied().unwrap_or(usize::MAX));
        if w == self.active_workspace
            && let Some(t) = ws.layout.focused_tab().and_then(|id| position(&ws.tabs, id))
        {
            self.active_tab = t;
        }
    }

    /// 워크스페이스 하나의 칸 트리를 탭 목록(열고 닫고 옮긴 것)과 보는 탭에 맞춘다.
    pub(super) fn sync_workspace(&mut self, w: usize) {
        self.arrange_workspace(w);
        let shown = (w == self.active_workspace).then(|| self.active_tab_id()).flatten();
        if let Some(tab) = shown {
            self.workspaces[w].note_shown(tab);
        }
    }

    fn arrange_workspace(&mut self, w: usize) {
        let viewing = w == self.active_workspace;
        let ws = &mut self.workspaces[w];
        ws.place_new_tabs(self.calling_tab);
        // This runs for every workspace on every frame. When no tab was opened, closed, moved or chosen
        // since the last pass, the pass below would rebuild the same tree, so it is skipped.
        let order: Vec<usize> = ws.tabs.iter().map(|tab| tab.id).collect();
        let shown = ws.tabs.get(self.active_tab).map(|tab| tab.id);
        if ws.layout.settled(&order) && ws.is_grouped() && (!viewing || ws.layout.focused_tab() == shown) {
            ws.layout.set_groups(ws.groups());
            return;
        }
        let order = ws.grouped_tabs();
        // 포커스 칸에 보이던 탭이 닫혔으면 다음에 볼 탭은 칸 트리가 고른다(그 칸의 다음 탭, 칸이 비면 앞 칸).
        let gone = ws
            .layout
            .focused_tab()
            .is_some_and(|id| !order.contains(&id));
        let active = (viewing && !gone)
            .then(|| ws.tabs.get(self.active_tab).map(|tab| tab.id))
            .flatten();
        ws.layout.reconcile(&order, active);
        ws.layout.set_groups(ws.groups());
        self.apply_layout(w);
    }

    /// 탭이 열리고 닫히고 옮겨지거나 다른 탭을 골랐을 때 칸을 맞춘다. 그리기와 CLI 명령 앞에 부른다.
    pub(super) fn sync_split(&mut self) {
        for w in 0..self.workspaces.len() {
            self.sync_workspace(w);
        }
    }

    /// 칸 트리를 바꾸고 탭 목록·보는 탭을 맞춘다.
    pub(super) fn with_layout<R>(&mut self, w: usize, f: impl FnOnce(&mut Layout) -> R) -> R {
        self.sync_workspace(w);
        let popups = self.popup_panes(w);
        let out = f(&mut self.workspaces[w].layout);
        for (popup, leader, before) in popups {
            let layout = &mut self.workspaces[w].layout;
            let (stays, moved) = (layout.pane_of(popup) == before, layout.pane_of(leader) != before);
            if stays && moved {
                layout.place_at(popup, &[leader, popup]);
            }
        }
        self.apply_layout(w);
        out
    }

    /// 워크스페이스로 간다. 그 워크스페이스의 포커스 칸에 보이던 탭을 본다.
    pub(super) fn show_workspace(&mut self, w: usize) {
        let ws = &self.workspaces[w];
        let t = ws
            .layout
            .focused_tab()
            .and_then(|id| position(&ws.tabs, id))
            .unwrap_or(0);
        self.select_tab(w, t);
    }

    /// Whether the user sees the tab: in a pane, or as a pop-up over a page in one.
    pub(super) fn is_shown(&self, w: usize, t: usize) -> bool {
        self.is_in_pane(w, t) || (w == self.active_workspace && self.is_panel_shown(w, t))
    }

    /// Whether some pane shows the tab.
    pub(super) fn is_in_pane(&self, w: usize, t: usize) -> bool {
        w == self.active_workspace
            && (t == self.active_tab
                || self.workspaces[w]
                    .tabs
                    .get(t)
                    .is_some_and(|tab| self.layout().shows(tab.id)))
    }

    /// 탭이 든 칸의 읽는 순서(0부터). 나누지 않은 워크스페이스면 없다.
    pub(super) fn pane_of(&self, w: usize, t: usize) -> Option<usize> {
        let ws = self.workspaces.get(w)?;
        let id = ws.tabs.get(t)?.id;
        let panes = ws.layout.panes();
        (panes.len() > 1)
            .then(|| panes.iter().position(|p| p.tabs.contains(&id)))
            .flatten()
    }

    /// Where the tabs of a pane's strip are in the tab list of the workspace in view: those of the
    /// sub-workspace that the pane shows. They are next to each other (`Workspace::is_grouped`).
    pub(super) fn pane_range(&self, pane: usize) -> Range<usize> {
        let ws = &self.workspaces[self.active_workspace];
        let mut start = 0;
        for p in ws.layout.panes() {
            if p.id == pane {
                let sub = p.active.and_then(|id| self.sub_of(id));
                let in_strip = |tab: &&crate::workspace::Tab| tab.sub.as_deref() == sub;
                let tabs = || ws.tabs.iter().skip(start).take(p.tabs.len());
                let before = tabs().take_while(|tab| !in_strip(tab)).count();
                let count = tabs().skip(before).take_while(in_strip).count();
                return start + before..start + before + count;
            }
            start += p.tabs.len();
        }
        0..0
    }

    /// Whether its pane shows tab `id` and has no other tab of its sub-workspace. Moving it into a pane of its own
    /// would then bring a tab of another sub-workspace into view where it was.
    pub(super) fn is_alone_in_pane(&self, w: usize, id: usize) -> bool {
        let layout = &self.workspaces[w].layout;
        let pane = layout.pane_of(id).and_then(|pane| layout.pane(pane));
        pane.filter(|p| p.active == Some(id))
            .is_some_and(|p| p.tabs.iter().all(|&tab| tab == id || self.sub_of(tab) != self.sub_of(id)))
    }

    /// Where the tab is, for the CLI: main in the pane with the keyboard, split in another pane or as a pop-up over
    /// a page, else hidden.
    pub(super) fn visibility(&self, w: usize, t: usize) -> &'static str {
        if !self.is_shown(w, t) {
            "hidden"
        } else if t == self.active_tab {
            "main"
        } else {
            "split"
        }
    }

    /// 칸으로 포커스를 옮긴다. 그 칸에 보이는 탭이 보는 탭이 된다.
    pub(super) fn focus_pane(&mut self, pane: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.layout().pane(pane).and_then(|p| p.active) else {
            return;
        };
        if let Some((w, t)) = self.find_tab(id) {
            self.select_tab(w, t);
            self.sync_workspace(w);
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    /// 읽는 순서로 다음(`1`)·이전(`-1`) 칸으로 간다. 끝에서는 돌아간다.
    pub(super) fn step_pane(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_split();
        if let Some(pane) = self.layout().step_pane(step) {
            self.focus_pane(pane, window, cx);
        }
    }

    /// 다른 칸의 페이지(웹뷰)를 눌렀다. 그 칸 탭을 보는 탭으로 하되, 키 입력은 누른 페이지가 받으므로
    /// `focus_pane`처럼 주소 줄로 옮기지 않는다(옮기면 웹뷰가 키 입력 자리를 내놓고 주소가 골라졌다).
    fn press_page_pane(&mut self, pane: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.layout().pane(pane).and_then(|p| p.active) else {
            return;
        };
        if let Some((w, t)) = self.find_tab(id) {
            self.select_tab(w, t);
            self.sync_workspace(w);
            if let Some(browser) = self.workspaces[w].tabs[t].browser.clone() {
                browser.update(cx, |b, cx| b.focus_page(window, cx));
            }
            cx.notify();
        }
    }

    /// 탭을 다른 칸으로 옮겨 그 칸에 보인다. `at`은 그 칸 탭 줄에서 놓을 자리, 없으면 끝.
    pub(super) fn move_to_pane(&mut self, id: usize, pane: usize, at: Option<usize>) {
        if let Some((w, _)) = self.find_tab(id)
            && w == self.active_workspace
        {
            self.with_layout(w, |l| l.move_tab(id, pane, at));
        }
    }

    /// 사이드바에서 순서를 바꾼 탭을 놓은 자리 이웃 탭과 같은 칸에 둔다.
    pub(super) fn adopt_pane(&mut self, id: usize) {
        let Some((w, _)) = self.find_tab(id) else {
            return;
        };
        // A teammate has no row of its own to land next to, and its pane is not the one of its lead.
        let ws = &self.workspaces[w];
        let rows = ws.tabs.iter().filter(|tab| tab.id == id || ws.team_lead(tab).is_none());
        let order: Vec<usize> = rows.map(|t| t.id).collect();
        self.workspaces[w].layout.place_at(id, &order);
        self.sync_workspace(w);
    }

    /// 보는 칸의 옆 칸(읽는 순서로 다음 칸). 나누지 않았으면 없다.
    pub(super) fn other_pane(&self) -> Option<usize> {
        self.is_split()
            .then(|| self.layout().step_pane(1))
            .flatten()
    }

    /// 새 터미널 탭을 목록에만 만든다. 칸을 나누는 쪽이 자리를 정한다.
    pub(super) fn push_terminal(&mut self, w: usize, cwd: PathBuf) -> usize {
        let tab = crate::workspace::Tab::new(TabKind::Shell, cwd);
        let id = tab.id;
        self.workspaces[w].tabs.push(tab);
        self.workspaces[w].open = true;
        id
    }

    /// 탭의 작업 폴더. 터미널이면 셸이 지금 있는 폴더.
    fn tab_dir(&self, w: usize, t: usize, cx: &App) -> PathBuf {
        let tab = &self.workspaces[w].tabs[t];
        tab.terminal
            .as_ref()
            .and_then(|term| term.read(cx).cwd().map(Path::to_path_buf))
            .unwrap_or_else(|| tab.cwd.clone())
    }

    /// A split from the tab menu: the tab goes into a new pane, or when it is alone in its pane, a new terminal in
    /// the same folder comes beside it.
    pub(super) fn split_tab(&mut self, id: usize, down: bool, cx: &App) {
        self.sync_split();
        let Some((w, t)) = self.find_tab(id) else {
            return;
        };
        if w != self.active_workspace {
            return;
        }
        let layout = &self.workspaces[w].layout;
        let Some(pane) = layout.pane_of(id) else {
            return;
        };
        let tab = if self.is_alone_in_pane(w, id) {
            let cwd = self.tab_dir(w, t, cx);
            let new = self.push_terminal(w, cwd);
            self.place_with(new, id);
            crate::ssh_auth::clicked(new, None);
            new
        } else {
            id
        };
        self.with_layout(w, |l| l.split_pane(pane, down, tab, false));
    }

    /// ⌘D·⌘⇧D: 보는 칸 옆(아래)에 보는 터미널의 폴더에서 새 터미널을 연다.
    pub(super) fn split_new_terminal(
        &mut self,
        down: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let w = self.active_workspace;
        self.sync_workspace(w);
        let cwd = if self.workspaces[w].tabs.get(self.active_tab).is_some() {
            self.tab_dir(w, self.active_tab, cx)
        } else {
            self.workspaces[w].root.clone()
        };
        let new = self.push_terminal(w, cwd);
        crate::ssh_auth::clicked(new, None);
        let pane = self.layout().focused;
        self.with_layout(w, |l| l.split_pane(pane, down, new, false));
        self.focus_active(window, cx);
        cx.notify();
    }

    /// ⌘\: 나눠 보고 있으면 합치고(분할 닫기), 아니면 다음 탭을 오른쪽 칸에 보인다. 포커스는 보던 칸에 남는다.
    pub(super) fn toggle_split(&mut self, cx: &App) {
        let w = self.active_workspace;
        self.sync_workspace(w);
        if self.is_split() {
            self.with_layout(w, Layout::merge_all);
            return;
        }
        let tabs = &self.workspaces[w].tabs;
        let t = self.active_tab;
        let mates = self.tabs_in_view();
        let next = mates.iter().copied().find(|&i| i > t);
        let neighbor = next.or_else(|| mates.iter().copied().rfind(|&i| i < t));
        let id = match neighbor {
            Some(n) => tabs[n].id,
            None if tabs.is_empty() => return,
            None => {
                let cwd = self.tab_dir(w, t, cx);
                let new = self.push_terminal(w, cwd);
                crate::ssh_auth::clicked(new, None);
                new
            }
        };
        let focused = self.layout().focused;
        self.with_layout(w, |l| {
            l.split_pane(focused, false, id, false);
            l.focused = focused;
        });
    }

    /// 분할 닫기: 모든 칸의 탭을 한 칸에 모은다. 탭은 닫지 않는다.
    pub(super) fn merge_panes(&mut self, w: usize) {
        self.with_layout(w, Layout::merge_all);
    }

    /// 에이전트가 여는 탭의 자리를 정한다(`pane_tree::Layout::arrange`). 사용자가 보는 워크스페이스·탭은 바꾸지 않는다.
    /// `caller`는 명령을 부른 터미널 탭 id. 화면에 보이게 놓았으면 true, 목록에만 넣었으면 false.
    pub(super) fn arrange_for_agent(&mut self, id: usize, caller: Option<usize>, quiet: bool) -> bool {
        let Some((w, _)) = self.find_tab(id) else {
            return false;
        };
        self.sync_workspace(w);
        // A tab of a sub-workspace out of view waits in the list instead of showing among the tabs of another.
        let quiet = quiet || (w == self.active_workspace && self.sub_of(id) != self.current_sub(w));
        let layout = &self.workspaces[w].layout;
        let mut main: Vec<usize> = caller.and_then(|c| layout.pane_of(c)).into_iter().collect();
        main.push(layout.focused);
        let area = self.pane_area();
        self.with_layout(w, |l| l.arrange(id, quiet, &main, area))
    }

    /// 칸 영역 전체(창 좌표, 정수 픽셀). 아직 그리지 않았으면 흔한 창 크기로 어림한다.
    pub(super) fn pane_area(&self) -> Rect {
        let area = area_of(self.split_ui.bounds.get());
        if area.w > 0. && area.h > 0. {
            area
        } else {
            Rect {
                x: 0.,
                y: 0.,
                w: 1200.,
                h: 760.,
            }
        }
    }

    /// 서브에이전트 기록·팀원 탭을 리더 옆 칸에 보인다(`pane_tree::Layout::show_beside`).
    pub(super) fn show_beside(&mut self, id: usize, leader: Option<usize>, mates: &[usize]) {
        let Some((w, _)) = self.find_tab(id) else {
            return;
        };
        if w != self.active_workspace {
            self.show_workspace(w);
        }
        self.with_layout(w, |l| l.show_beside(id, leader, mates));
    }

    /// 디버그 빌드의 `COZZLE_TEST_INPUT` `split-tab <탭id> right|down`: 탭 메뉴의 나눠 보기를 누른 것과 같다.
    #[cfg(debug_assertions)]
    pub(crate) fn debug_split_tab(
        &mut self,
        id: usize,
        down: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.split_tab(id, down, cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    /// 세션 파일에 적을 칸 트리. 탭 id는 다시 켜면 바뀌므로 워크스페이스 안의 순서로 적는다.
    pub(super) fn saved_layout(&self, w: usize) -> serde_json::Value {
        let ws = &self.workspaces[w];
        // Tabs that are not saved are left out, and the others get their place among the saved ones.
        ws.layout.to_json(|id| {
            let t = position(&ws.tabs, id)?;
            ws.tabs[t].is_saved().then(|| self.saved_index(w, t))
        })
    }

    /// 탭 우클릭 메뉴의 나누기 항목.
    pub(super) fn split_entries(&self, workspace: usize, id: usize) -> Vec<menu::Entry<Self>> {
        let mut entries = Vec::new();
        if workspace != self.active_workspace {
            return entries;
        }
        entries.push(separator());
        for (label, down) in [
            (tr("split.menu.split_right"), false),
            (tr("split.menu.split_down"), true),
        ] {
            entries.push(item(label, move |this: &mut Self, window, cx| {
                this.split_tab(id, down, cx);
                this.focus_active(window, cx);
            }));
        }
        if self.is_split() {
            entries.push(item(
                tr("split.menu.close"),
                move |this: &mut Self, window, cx| {
                    this.merge_panes(workspace);
                    this.focus_active(window, cx);
                },
            ));
        }
        entries
    }

    /// 다른 칸에 보이는 탭도 터미널·브라우저·그래프·편집기를 만들어 둔다. 포커스는 옮기지 않는다.
    pub(super) fn ensure_partner(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let w = self.active_workspace;
        let active = self.active_tab_id();
        for id in self.layout().shown() {
            if Some(id) == active {
                continue;
            }
            let Some(t) = position(&self.workspaces[w].tabs, id) else {
                continue;
            };
            self.make_terminal(w, t, window, cx);
            self.make_browser(w, t, window, cx);
            // 그래프·편집기는 보는 탭 기준으로 만드는 함수라 잠깐 그 탭을 보는 탭으로 둔다.
            self.active_tab = t;
            self.ensure_graph(cx);
            self.ensure_editor(window, cx);
        }
        let tabs = &self.workspaces[w].tabs;
        self.active_tab = active
            .and_then(|id| position(tabs, id))
            .unwrap_or(0);
    }

    /// 디버그 덤프의 나누기 상태(화면을 찍지 않고 칸 자리·몫을 본다). 나누지 않았으면 없다.
    #[cfg(debug_assertions)]
    pub(super) fn split_dump(&self) -> Option<serde_json::Value> {
        let layout = self.layout();
        let crate::pane_tree::Node::Split { down, sizes, .. } = &layout.root else {
            return None;
        };
        let area = self.pane_area();
        let (rects, dividers) = layout.geometry(area);
        let rect = |r: Rect| [r.x, r.y, r.w, r.h];
        let panes = layout.panes();
        let hovered = self.split_ui.hovered.get();
        Some(serde_json::json!({
            "shown": panes.iter().map(|p| p.active).collect::<Vec<_>>(),
            "active": panes.iter().position(|p| p.id == layout.focused),
            "ratio": sizes[0],
            "down": down,
            "handle_hovered": hovered,
            "bounds": rect(area),
            "handle": dividers.first().map(|d| rect(d.rect)),
            "panes": rects.iter().zip(&panes).map(|((_, r), p)| serde_json::json!({
                "id": p.id,
                "rect": rect(*r),
                "tabs": p.tabs,
                "active": p.active,
            })).collect::<Vec<_>>(),
        }))
    }

    /// 가운데 본문. 칸마다 자기 탭 줄과 본문을 그리고, 칸 사이에 손잡이를 둔다.
    pub(super) fn render_body(&self, cx: &Context<Self>) -> AnyElement {
        div()
            .id("body")
            // 본문 뒤에 투명하게 그려 둔 보지 않는 터미널(hidden_terminals)을 가린다. 안 가리면 그 터미널이
            // 누름·휠을 가져가 편집기를 눌러도 입력이 터미널로 가고 스크롤도 되지 않는다.
            .occlude()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .relative()
            // 탭을 칸 본문·가장자리에 놓기. 히트박스로 받는 놓기(on_drop)는 브라우저 웹뷰가 gpui 뒤쪽을 막아
            // (BlockMouse) 웹뷰 위에 놓으면 돌지 않았다. 끄는 동안 자리로 고른 놓을 곳에 히트박스 없이 놓는다.
            // 맨 앞에 두어 놓기 처리 중 가장 나중에 돈다: 탭 줄처럼 앞에 있는 곳이 먼저 받으면 그대로 둔다.
            .child(drop_catcher(cx.listener(|this, _: &MouseUpEvent, window, cx| {
                this.drop_on_target(window, cx)
            })))
            .child(self.render_panes(cx))
            .into_any_element()
    }

    /// 칸들. 칸 자리는 지난 프레임에 잰 영역을 정수 픽셀로 나눈다. 터미널·웹뷰는 칸을 옮겨도 다시 만들지 않고
    /// 그리는 자리만 바뀐다.
    fn render_panes(&self, cx: &Context<Self>) -> AnyElement {
        let layout = self.layout();
        let bounds = self.split_ui.bounds.clone();
        let probe = canvas(
            move |b, window, _| {
                if bounds.get() != b {
                    bounds.set(b);
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        let container = div()
            .id("panes")
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .relative()
            .child(probe);
        if layout.count() < 2 {
            let pane = layout.panes()[0];
            return container
                .child(self.render_pane(pane.id, pane.active, None, [true, true], cx))
                .into_any_element();
        }
        let b = self.split_ui.bounds.get();
        let origin = (f32::from(b.origin.x), f32::from(b.origin.y));
        let area = self.pane_area();
        let (rects, dividers) = layout.geometry(area);
        let panes = layout.panes();
        // 창 크롬은 창 모서리 칸에: 맨 위 왼쪽 칸 탭 줄이 사이드바 펴기, 맨 위 오른쪽 칸이 우측 패널 펴기.
        let ends = |r: Rect| {
            [
                r.x <= area.x && r.y <= area.y,
                r.right() >= area.right() && r.y <= area.y,
            ]
        };
        container
            .children(rects.iter().zip(&panes).map(|(&(id, r), p)| {
                self.render_pane(id, p.active, Some((r, origin)), ends(r), cx)
            }))
            .children(dividers.into_iter().map(|d| self.render_divider(d, origin, cx)))
            .into_any_element()
    }

    /// 칸 하나: 탭 줄과 보이는 탭 본문. `place`가 없으면 칸 영역 전체를 채운다.
    fn render_pane(
        &self,
        pane: usize,
        shown: Option<usize>,
        place: Option<(Rect, (f32, f32))>,
        ends: [bool; 2],
        cx: &Context<Self>,
    ) -> AnyElement {
        let tabs = &self.workspaces[self.active_workspace].tabs;
        let t = shown
            .and_then(|id| position(tabs, id))
            .unwrap_or(usize::MAX);
        div()
            .id(("pane", pane))
            .min_w(px(0.))
            .min_h(px(0.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .map(|d| match place {
                Some((r, (ox, oy))) => d
                    .absolute()
                    .left(px(r.x - ox))
                    .top(px(r.y - oy))
                    .w(px(r.w))
                    .h(px(r.h)),
                None => d.flex_1().relative(),
            })
            // 터미널이 누름을 먼저 가져가도 칸이 바뀌게 잡는 단계에서 받는다.
            .capture_any_mouse_down(cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                if this.layout().focused != pane {
                    this.focus_pane(pane, window, cx);
                }
            }))
            .child(self.render_strip(pane, self.pane_range(pane), ends, cx))
            .child(
                div()
                    .id(("pane-body", pane))
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .relative()
                    .overflow_hidden()
                    .capture_any_mouse_down(cx.listener(move |this, _: &MouseDownEvent, _, _| {
                        if let Some(id) = shown {
                            this.mark_user(id);
                        }
                    }))
                    // 탭을 이 칸 본문에 끌어오면 가운데는 이 칸으로 옮기고 가장자리는 그쪽에 나눈다.
                    .on_drag_move(cx.listener(
                        move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                            this.drag_over_pane(pane, event, cx)
                        },
                    ))
                    .child(self.render_tab_body(t, cx))
                    // 놓을 자리 미리보기는 웹뷰 위에 그린다(deferred). 본문에 그리면 웹뷰에 가려졌다.
                    .children(self.motion.pane_overlay(pane).map(deferred)),
            )
            // 페이지(웹뷰) 누름은 웹뷰가 칸의 히트박스를 막아 위 처리가 돌지 않는다. 히트박스 없이 칸 자리로 받는다.
            .child(page_press(cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                if this.layout().focused != pane {
                    this.press_page_pane(pane, window, cx);
                }
            })))
            .into_any_element()
    }

    /// 칸 사이 손잡이. 칸과 겹치지 않게 따로 자리를 잡는다. 칸 위에 겹쳐 그리면 그 칸의 운영체제 뷰(브라우저 웹뷰)가
    /// gpui보다 위에 있어 누름을 먼저 가져가고, gpui의 가림(occlude)으로는 막지 못한다. 가운데에 얇은 구분선을 긋고,
    /// 올리면 강조선, 두 번 누르면 양옆 두 칸이 반반으로 돌아간다.
    fn render_divider(&self, d: Divider, (ox, oy): (f32, f32), cx: &Context<Self>) -> AnyElement {
        let group = SharedString::from(format!("split-handle-{}-{}", d.split, d.index));
        let r = d.rect;
        div()
            .id(group.clone())
            .group(group.clone())
            .absolute()
            .left(px(r.x - ox))
            .top(px(r.y - oy))
            .w(px(r.w))
            .h(px(r.h))
            .flex()
            .justify_center()
            .items_center()
            .map(|h| {
                if d.down {
                    h.flex_col().cursor_row_resize()
                } else {
                    h.cursor_col_resize()
                }
            })
            .child(
                div()
                    .bg(theme::border())
                    .group_hover(group, |s| s.bg(theme::accent()))
                    .map(|l| {
                        if d.down {
                            l.h(px(1.)).w_full()
                        } else {
                            l.w(px(1.)).h_full()
                        }
                    }),
            )
            .on_drag(SplitResize(d), |_, _, _, cx| cx.new(|_| NoPreview))
            .map(|h| {
                #[cfg(debug_assertions)]
                {
                    let hovered = self.split_ui.hovered.clone();
                    h.on_hover(move |on, _, _| hovered.set(*on))
                }
                #[cfg(not(debug_assertions))]
                h
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    let w = this.active_workspace;
                    this.workspaces[w].layout.even_divider(&d);
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    /// 손잡이를 끄는 동안 양옆 두 칸의 몫을 포인터에 맞춘다. 창 전체에 걸려 있어 포인터가 어디 있든 받는다.
    pub(super) fn drag_split(
        &mut self,
        event: &DragMoveEvent<SplitResize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let d = event.drag(cx).0;
        let p = event.event.position;
        let pointer = f32::from(if d.down { p.y } else { p.x });
        let w = self.active_workspace;
        self.workspaces[w].layout.drag_divider(&d, pointer);
        cx.notify();
    }
}

/// 칸 자리에서 웹뷰(페이지)를 누르면 `listener`를 부르는 투명한 조각. 히트박스를 두지 않아 다른 누름을 막지 않는다.
fn page_press(listener: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture
                    && bounds.contains(&event.position)
                    && crate::browser::pressing_page()
                {
                    listener(event, window, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// 끝난 끌기의 뗌(MouseUp)을 히트박스 없이 받는 투명한 조각.
fn drop_catcher(listener: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && cx.has_active_drag() {
                    listener(event, window, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::area_of;
    use gpui_kit::{Bounds, point, px, size};

    #[test]
    fn area_snaps_to_whole_pixels() {
        let a = area_of(Bounds::new(point(px(10.4), px(20.6)), size(px(300.3), px(100.))));
        assert_eq!((a.x, a.y, a.w, a.h), (10., 21., 301., 100.));
    }
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;
    use serde_json::json;

    use super::super::test_ui::{self, AppWindow};
    use crate::shortcuts::{FocusLeftPane, FocusRightPane, NewTerminal, SplitDown, SplitRight, ToggleSplit};

    fn tab_ids(app: &AppWindow, cx: &mut TestAppContext) -> Vec<usize> {
        app.read(cx, |a, _| a.workspaces[0].tabs.iter().map(|t| t.id).collect())
    }

    fn active_id(app: &AppWindow, cx: &mut TestAppContext) -> Option<usize> {
        app.read(cx, |a, _| a.active_tab_id())
    }

    #[gpui_kit::test]
    fn split_right_opens_a_terminal_beside_and_shows_it(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("split-right");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let first = tab_ids(&app, cx)[0];
        app.dispatch(cx, SplitRight);
        let ids = tab_ids(&app, cx);
        assert_eq!(ids.len(), 2);
        assert!(app.read(cx, |a, _| a.is_split()));
        assert_eq!(active_id(&app, cx), Some(ids[1]));
        assert_eq!(app.read(cx, |a, _| a.visibility(0, 0)), "split");
        assert_ne!(ids[1], first);
    }

    #[gpui_kit::test]
    fn split_down_saves_a_vertical_layout(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("split-down");
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.dispatch(cx, SplitDown);
        let saved = app.read(cx, |a, _| a.saved_layout(0));
        assert_eq!(saved["root"]["down"], true, "{saved}");
        assert_eq!(saved["root"]["children"].as_array().map(Vec::len), Some(2));
        assert_eq!(saved["focused"], 1, "the new pane has the keyboard");
    }

    #[gpui_kit::test]
    fn toggle_split_without_a_second_tab_opens_one_then_merges(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("split-toggle");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let first = tab_ids(&app, cx)[0];
        app.dispatch(cx, ToggleSplit);
        assert!(app.read(cx, |a, _| a.is_split()));
        assert_eq!(tab_ids(&app, cx).len(), 2);
        // Focus stays on the pane the user was in.
        assert_eq!(active_id(&app, cx), Some(first));
        app.dispatch(cx, ToggleSplit);
        assert!(!app.read(cx, |a, _| a.is_split()));
        assert_eq!(tab_ids(&app, cx).len(), 2, "merging keeps every tab");
    }

    /// `action run` calls the same handler as the key, but after its command returned.
    #[gpui_kit::test]
    fn a_split_by_an_agent_is_not_the_users_click(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("split-agent");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let first = tab_ids(&app, cx)[0];
        app.command(cx, Some(first), &["action", "run", "toggle-split"]).unwrap();
        test_ui::settle(cx, app.window);
        let ids = tab_ids(&app, cx);
        assert_eq!(ids.len(), 2);
        assert!(!crate::ssh_auth::is_granted(ids[1]), "a saved SSH login would open without a question");
        // Nothing of the command is left behind: the user's own key counts.
        app.dispatch(cx, SplitRight);
        let new = tab_ids(&app, cx).into_iter().find(|id| !ids.contains(id)).unwrap();
        assert!(crate::ssh_auth::is_granted(new));
    }

    #[gpui_kit::test]
    fn focus_pane_keys_step_and_wrap(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("split-focus");
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.dispatch(cx, SplitRight);
        let ids = tab_ids(&app, cx);
        app.dispatch(cx, FocusLeftPane);
        assert_eq!(active_id(&app, cx), Some(ids[0]));
        app.dispatch(cx, FocusLeftPane);
        assert_eq!(active_id(&app, cx), Some(ids[1]), "wraps to the last pane");
        app.dispatch(cx, FocusRightPane);
        assert_eq!(active_id(&app, cx), Some(ids[0]));
    }

    #[gpui_kit::test]
    fn cli_split_shows_a_listed_tab_and_unsplit_merges(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("split-cli");
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.dispatch(cx, NewTerminal);
        let ids = tab_ids(&app, cx);
        let first = ids[0].to_string();
        let shown = app.command(cx, None, &["tab", "split", &first]).expect("split");
        assert_eq!(shown["id"], json!(ids[0]));
        assert!(app.read(cx, |a, _| a.is_split()));
        app.command(cx, None, &["tab", "unsplit"]).expect("unsplit");
        assert!(!app.read(cx, |a, _| a.is_split()));
    }

    #[gpui_kit::test]
    fn cli_split_rejects_a_missing_id_and_bad_direction(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("split-cli-bad");
        let app = test_ui::open_app(cx, &[&repo.work]);
        assert!(app.command(cx, None, &["tab", "split"]).is_err());
        assert!(app.command(cx, None, &["tab", "split", "999999"]).is_err());
    }

    #[gpui_kit::test]
    fn closing_the_split_tab_leaves_one_pane(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("split-close");
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.dispatch(cx, SplitRight);
        let ids = tab_ids(&app, cx);
        app.at_prompt(cx, ids[1]);
        app.command(cx, None, &["tab", "close", &ids[1].to_string()]).expect("close");
        assert_eq!(tab_ids(&app, cx), [ids[0]]);
        assert!(!app.read(cx, |a, _| a.is_split()));
        assert_eq!(active_id(&app, cx), Some(ids[0]));
    }
}
