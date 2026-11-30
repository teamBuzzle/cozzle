//! 가운데 영역 나눠 보기. 한 워크스페이스의 탭을 두 칸으로 나눠 칸마다 자기 탭 줄을 둔다.
//!
//! 탭 순서는 워크스페이스 탭 목록 하나로 두고, 첫 칸(왼쪽·위) 탭들 뒤에 둘째 칸(오른쪽·아래)
//! 탭들이 오게 늘 맞춘다. 그래서 ⌘1~9·다음/이전 탭은 첫 칸에서 둘째 칸으로 이어진다.
//! 보는 칸의 탭이 늘 `active_tab`이라 단축키·포커스·닫기는 나누지 않았을 때와 똑같이 보는 칸에 걸린다.

use std::collections::BTreeSet;
use std::ops::Range;

use super::*;
use crate::i18n::{tr, tr_args};

/// 나눠 보는 두 칸.
pub(super) struct Split {
    /// 둘째 칸(오른쪽·아래)에 든 탭 id. 나머지는 첫 칸이다.
    pub second: BTreeSet<usize>,
    /// 칸마다 보이는 탭 id. 0은 왼쪽(위), 1은 오른쪽(아래).
    pub shown: [usize; 2],
    /// 사용자가 보고 있는 칸.
    pub active: usize,
    /// 아래로 나눴는지. 아니면 오른쪽으로 나눈다.
    pub down: bool,
    /// 첫 칸이 차지하는 몫(0~1).
    pub ratio: f32,
    /// 지금까지 본 가장 큰 탭 id. 이보다 큰 새 탭은 보고 있는 칸에 넣는다.
    seen: usize,
    /// 지난번 맞출 때 칸마다 보이던 탭의 자리. 보이던 탭이 닫히면 그 앞 탭을 보인다.
    at: [usize; 2],
    /// 지난번 그린 두 칸 전체 자리. 경계를 끌 때 포인터를 몫으로 바꾸는 기준이다.
    pub bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    /// 디버그 빌드에서 포인터가 손잡이 위에 있는지(맨 위에서 포인터를 받아 끌기 커서를 보이는지). 화면 상태 덤프용.
    #[cfg(debug_assertions)]
    pub hovered: std::rc::Rc<std::cell::Cell<bool>>,
}

impl Split {
    pub fn new(
        shown: [usize; 2],
        second: BTreeSet<usize>,
        active: usize,
        down: bool,
        ratio: f32,
    ) -> Self {
        Self {
            second,
            shown,
            active: active.min(1),
            down,
            ratio: clamp_ratio(ratio),
            seen: newest_tab_id(),
            at: [0, 0],
            bounds: Default::default(),
            #[cfg(debug_assertions)]
            hovered: Default::default(),
        }
    }
}

/// 지금까지 만든 가장 큰 탭 id. 새 탭 id는 늘 이보다 크다.
fn newest_tab_id() -> usize {
    crate::workspace::Tab::next_id().saturating_sub(1)
}

/// 칸 사이 경계를 끄는 중.
pub(super) struct SplitResize;

/// 칸 사이 손잡이의 두께. 두 칸 사이에 따로 자리를 잡아 어느 칸과도 겹치지 않는다.
const HANDLE: f32 = 6.;

/// 칸이 이보다 작아지지 않게 한다.
const MIN_RATIO: f32 = 0.15;

fn clamp_ratio(ratio: f32) -> f32 {
    ratio.clamp(MIN_RATIO, 1. - MIN_RATIO)
}

/// 끄는 포인터 자리를 첫 칸 몫으로 바꾼다. 칸이 움직여도 늘 두 칸 전체(`bounds`)를 기준으로 잰다.
/// 포인터가 손잡이 가운데에 오게 손잡이 두께의 반을 뺀다.
fn ratio_at(down: bool, position: Point<Pixels>, bounds: Bounds<Pixels>) -> f32 {
    let half = px(HANDLE / 2.);
    let ratio = if down {
        (position.y - bounds.origin.y - half) / bounds.size.height
    } else {
        (position.x - bounds.origin.x - half) / bounds.size.width
    };
    clamp_ratio(ratio)
}

/// 칸 이름. 사이드바 표시와 메뉴에 쓴다.
pub(super) fn pane_name(down: bool, pane: usize) -> &'static str {
    match (down, pane) {
        (false, 0) => tr("split.pane.left"),
        (false, _) => tr("split.pane.right"),
        (true, 0) => tr("split.pane.top"),
        (true, _) => tr("split.pane.bottom"),
    }
}

/// 첫 칸 탭들 뒤에 둘째 칸 탭들이 오게 순서를 맞춘다. 같은 칸 안의 순서는 그대로다.
fn partition(tabs: &mut [crate::workspace::Tab], second: &BTreeSet<usize>) {
    tabs.sort_by_key(|tab| second.contains(&tab.id));
}

fn position(tabs: &[crate::workspace::Tab], id: usize) -> Option<usize> {
    tabs.iter().position(|tab| tab.id == id)
}

impl CozzleApp {
    /// 나눈 워크스페이스.
    fn split_workspace(&self) -> Option<usize> {
        let split = self.split.as_ref()?;
        split
            .shown
            .iter()
            .find_map(|&id| self.find_tab(id))
            .map(|(w, _)| w)
    }

    /// 탭이 열리고 닫히고 옮겨지거나 다른 탭을 골랐을 때 칸을 맞춘다. 그리기와 CLI 명령 앞에 부른다.
    pub(super) fn sync_split(&mut self) {
        let Some(w) = self.split_workspace() else {
            self.split = None;
            return;
        };
        let Some(mut split) = self.split.take() else {
            return;
        };
        let viewing = w == self.active_workspace;
        let mut active_id = viewing.then(|| self.active_tab_id()).flatten();
        let tabs = &mut self.workspaces[w].tabs;
        // 새로 생긴 탭은 보고 있는 칸에 둔다.
        if viewing && split.active == 1 {
            for tab in tabs.iter().filter(|tab| tab.id > split.seen) {
                split.second.insert(tab.id);
            }
        }
        split.seen = split.seen.max(newest_tab_id());
        split.second.retain(|&id| position(tabs, id).is_some());
        partition(tabs, &split.second);
        let first = tabs.len() - split.second.len();
        if first == 0 || first == tabs.len() {
            // 한 칸이 비면 나누기를 푼다.
            if let Some(i) = active_id.and_then(|id| position(tabs, id)) {
                self.active_tab = i;
            }
            return;
        }
        let ranges = [0..first, first..tabs.len()];
        // 보는 칸에서 보이던 탭이 닫혔으면 다른 칸으로 건너가지 않고 그 칸의 앞 탭을 본다.
        if position(tabs, split.shown[split.active]).is_none() {
            active_id = None;
        }
        for (pane, range) in ranges.iter().enumerate() {
            if !position(tabs, split.shown[pane]).is_some_and(|i| range.contains(&i)) {
                let i = split.at[pane]
                    .saturating_sub(1)
                    .clamp(range.start, range.end - 1);
                split.shown[pane] = tabs[i].id;
            }
        }
        let active_id = active_id.unwrap_or(split.shown[split.active]);
        if let Some(i) = position(tabs, active_id) {
            let pane = usize::from(i >= first);
            split.active = pane;
            split.shown[pane] = active_id;
        }
        split.at = split.shown.map(|id| position(tabs, id).unwrap_or(0));
        if viewing {
            self.active_tab = split.at[split.active];
        }
        self.split = Some(split);
    }

    /// 보고 있는 워크스페이스를 나눠 보고 있으면 그 나누기.
    pub(super) fn active_split(&self) -> Option<&Split> {
        (self.split_workspace() == Some(self.active_workspace))
            .then_some(self.split.as_ref())
            .flatten()
    }

    /// 지금 함께 보이는 다른 칸의 탭 자리. 나누지 않았거나 다른 워크스페이스면 없다.
    pub(super) fn split_partner(&self) -> Option<(usize, usize)> {
        let split = self.active_split()?;
        if Some(split.shown[split.active]) != self.active_tab_id() {
            return None;
        }
        self.find_tab(split.shown[1 - split.active])
            .filter(|&(_, t)| t != self.active_tab)
    }

    /// 탭이 든 칸. 나누지 않은 워크스페이스면 없다.
    pub(super) fn pane_of(&self, w: usize, t: usize) -> Option<usize> {
        let split = self.split.as_ref()?;
        let tab = self.workspaces.get(w)?.tabs.get(t)?;
        (self.split_workspace() == Some(w)).then(|| usize::from(split.second.contains(&tab.id)))
    }

    /// 보고 있는 워크스페이스에서 칸 하나의 탭 자리. 나누지 않았으면 모든 탭이다.
    pub(super) fn pane_range(&self, pane: usize) -> Range<usize> {
        let count = self.workspaces[self.active_workspace].tabs.len();
        match self.active_split() {
            Some(split) => {
                let first = count.saturating_sub(split.second.len());
                if pane == 0 { 0..first } else { first..count }
            }
            None => 0..count,
        }
    }

    /// 화면에 보이는 탭인지(보는 칸이나 옆 칸).
    pub(super) fn is_shown(&self, w: usize, t: usize) -> bool {
        (w == self.active_workspace && t == self.active_tab) || self.split_partner() == Some((w, t))
    }

    /// CLI에 알리는 탭 자리: 첫 칸(나누지 않았으면 보는 탭)에 보이면 main, 둘째 칸에 보이면 split, 그 밖은 hidden.
    pub(super) fn visibility(&self, w: usize, t: usize) -> &'static str {
        match self.pane_of(w, t) {
            _ if !self.is_shown(w, t) => "hidden",
            Some(1) => "split",
            _ => "main",
        }
    }

    /// 탭 `id`를 옆 칸에 보인다. 보던 탭은 그대로 보는 칸에 남는다.
    /// 나누지 않았으면 그 탭 하나로 둘째 칸을 만든다. 보던 탭을 나누면 그 탭이 둘째 칸으로 가고
    /// 첫 칸에는 이웃 탭이 보인다.
    pub(super) fn split_with(&mut self, id: usize, down: bool) -> Result<(), String> {
        self.sync_split();
        let (w, t) = self
            .find_tab(id)
            .ok_or_else(|| format!("탭을 찾지 못했습니다: {id}"))?;
        if w != self.active_workspace {
            return Err("사용자가 보고 있는 워크스페이스의 탭만 나눠 보일 수 있습니다".into());
        }
        let already = self.pane_of(w, t).is_some();
        match self.split.as_mut().filter(|_| already) {
            Some(split) => {
                split.down = down;
                if split.shown[split.active] != id {
                    let other = 1 - split.active;
                    if other == 1 {
                        split.second.insert(id);
                    } else {
                        split.second.remove(&id);
                    }
                    split.shown[other] = id;
                }
            }
            None => {
                let tabs = &self.workspaces[w].tabs;
                let active = self.active_tab_id().ok_or("보고 있는 탭이 없습니다")?;
                let (shown, active) = if id == active {
                    let other = t
                        .checked_sub(1)
                        .or_else(|| (t + 1 < tabs.len()).then_some(t + 1))
                        .ok_or("나눠 볼 다른 탭이 없습니다")?;
                    ([tabs[other].id, id], 1)
                } else {
                    ([active, id], 0)
                };
                let ratio = self.split.as_ref().map_or(0.5, |s| s.ratio);
                self.split = Some(Split::new(shown, BTreeSet::from([id]), active, down, ratio));
            }
        }
        self.sync_split();
        Ok(())
    }

    /// 탭을 다른 칸으로 옮겨 그 칸에 보인다. `at`은 그 칸 탭 줄에서 놓을 자리, 없으면 끝.
    /// 옮겨서 칸이 비면 나누기가 풀린다.
    pub(super) fn move_to_pane(&mut self, id: usize, pane: usize, at: Option<usize>) {
        self.sync_split();
        let Some((w, t)) = self.find_tab(id) else {
            return;
        };
        if w != self.active_workspace || self.active_split().is_none() {
            return;
        }
        let range = self.pane_range(pane);
        let before = at
            .map(|at| range.start + at)
            .filter(|i| range.contains(i))
            .map(|i| self.workspaces[w].tabs[i].id);
        let Some(split) = self.split.as_mut() else {
            return;
        };
        if pane == 1 {
            split.second.insert(id);
        } else {
            split.second.remove(&id);
        }
        let tabs = &mut self.workspaces[w].tabs;
        let tab = tabs.remove(t);
        let end = if pane == 1 {
            tabs.len()
        } else {
            tabs.len().saturating_sub(split.second.len())
        };
        let to = before.and_then(|b| position(tabs, b)).unwrap_or(end);
        tabs.insert(to, tab);
        self.select_tab(w, to);
        self.sync_split();
    }

    /// 사이드바에서 순서를 바꾼 탭을 앞 탭(맨 앞이면 뒤 탭)과 같은 칸에 둔다.
    pub(super) fn adopt_pane(&mut self, id: usize) {
        let Some((w, t)) = self.find_tab(id) else {
            return;
        };
        let neighbor = t.checked_sub(1).unwrap_or(t + 1);
        let Some(pane) = self.pane_of(w, neighbor) else {
            return;
        };
        if let Some(split) = &mut self.split {
            if pane == 1 {
                split.second.insert(id);
            } else {
                split.second.remove(&id);
            }
        }
        self.sync_split();
    }

    /// 다른 칸으로 포커스를 옮긴다(⌥⌘←·⌥⌘→). `pane`은 가려는 칸.
    pub(super) fn focus_pane(&mut self, pane: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_split();
        let Some(id) = self.active_split().map(|s| s.shown[pane]) else {
            return;
        };
        if let Some((w, t)) = self.find_tab(id) {
            self.select_tab(w, t);
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    /// 다른 칸의 페이지(웹뷰)를 눌렀다. 그 칸 탭을 보는 탭으로 하되, 키 입력은 누른 페이지가 받으므로
    /// `focus_pane`처럼 주소 줄로 옮기지 않는다(옮기면 웹뷰가 키 입력 자리를 내놓고 주소가 골라졌다).
    fn press_page_pane(&mut self, pane: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_split();
        let Some(id) = self.active_split().map(|s| s.shown[pane]) else {
            return;
        };
        if let Some((w, t)) = self.find_tab(id) {
            self.select_tab(w, t);
            if let Some(browser) = self.workspaces[w].tabs[t].browser.clone() {
                browser.update(cx, |b, cx| b.focus_page(window, cx));
            }
            cx.notify();
        }
    }

    /// 세션 파일에 적을 나누기. 탭 id는 다시 켜면 바뀌므로 워크스페이스 안의 순서로 적는다.
    pub(super) fn saved_split(&self) -> Option<crate::session::SavedSplit> {
        let split = self.split.as_ref()?;
        let w = self.split_workspace()?;
        // 저장하지 않는 에이전트 팀 팀원 탭을 뺀 자리로 적는다.
        let index = |id: usize| self.find_tab(id).map(|(w, t)| self.saved_index(w, t));
        Some(crate::session::SavedSplit {
            workspace: w,
            panes: [index(split.shown[0])?, index(split.shown[1])?],
            second: split.second.iter().filter_map(|&id| index(id)).collect(),
            active: split.active,
            down: split.down,
            ratio: split.ratio,
        })
    }

    /// 나누지 않은 본문 가장자리에 탭을 놓았다. 그 방향으로 나누고 끈 탭을 그쪽 칸에 둔다.
    pub(super) fn split_dropped(&mut self, id: usize, zone: tab_motion::Zone) {
        self.split_or_open(id, zone.down);
        let want = usize::from(!zone.first);
        let Some((w, t)) = self.find_tab(id) else {
            return;
        };
        if self.pane_of(w, t).is_some_and(|pane| pane != want) {
            // 끈 탭이 반대쪽 칸에 들었으면 두 칸을 맞바꾼다.
            let all: BTreeSet<usize> = self.workspaces[w].tabs.iter().map(|t| t.id).collect();
            if let Some(split) = &mut self.split {
                split.second = all.difference(&split.second).copied().collect();
                split.shown.swap(0, 1);
                split.active = 1 - split.active;
                split.at.swap(0, 1);
            }
            self.sync_split();
        }
        if let Some((w, t)) = self.find_tab(id) {
            self.select_tab(w, t);
        }
        self.sync_split();
    }

    /// 화면에서 나눌 때(메뉴·⌘\·끌어 놓기). 탭이 하나뿐이면 새 터미널 탭을 만들어 옆 칸에 둔다.
    pub(super) fn split_or_open(&mut self, id: usize, down: bool) {
        let w = self.active_workspace;
        let id = if self.workspaces[w].tabs.len() < 2 {
            let keep = self.active_tab;
            self.open_tab(w, TabKind::Shell);
            let new = self.active_tab_id();
            self.select_tab(w, keep);
            new.unwrap_or(id)
        } else {
            id
        };
        if let Err(error) = self.split_with(id, down) {
            self.alert(tr("split.alert.failed"), error, true);
        }
    }

    /// ⌘\: 나눠 보고 있으면 합치고, 아니면 다음 탭을 오른쪽 칸에 보인다.
    pub(super) fn toggle_split(&mut self) {
        if self.active_split().is_some() {
            self.split = None;
            return;
        }
        let tabs = &self.workspaces[self.active_workspace].tabs;
        let t = self.active_tab;
        let neighbor = (t + 1 < tabs.len())
            .then_some(t + 1)
            .or_else(|| t.checked_sub(1))
            .unwrap_or(t);
        let Some(id) = tabs.get(neighbor).map(|tab| tab.id) else {
            return;
        };
        self.split_or_open(id, false);
    }

    /// 탭 우클릭 메뉴의 나눠 보기 항목.
    pub(super) fn split_entries(&self, workspace: usize, id: usize) -> Vec<menu::Entry<Self>> {
        let mut entries = Vec::new();
        if workspace != self.active_workspace {
            return entries;
        }
        entries.push(separator());
        let pane = self.find_tab(id).and_then(|(w, t)| self.pane_of(w, t));
        match (pane, self.active_split()) {
            (Some(pane), Some(split)) => {
                let other = 1 - pane;
                let label = tr_args(
                    "split.menu.move_to_pane",
                    &[("pane", &pane_name(split.down, other))],
                );
                entries.push(item(label, move |this: &mut Self, window, cx| {
                    this.move_to_pane(id, other, None);
                    this.focus_active(window, cx);
                }));
                entries.push(item(
                    tr("split.menu.close"),
                    |this: &mut Self, window, cx| {
                        this.split = None;
                        this.focus_active(window, cx);
                    },
                ));
            }
            _ => {
                for (label, down) in [
                    (tr("split.menu.split_right"), false),
                    (tr("split.menu.split_down"), true),
                ] {
                    entries.push(item(label, move |this: &mut Self, window, cx| {
                        this.split_or_open(id, down);
                        this.focus_active(window, cx);
                    }));
                }
            }
        }
        entries
    }

    /// 옆 칸 탭도 터미널·브라우저·그래프·편집기를 만들어 둔다. 포커스는 옮기지 않는다.
    pub(super) fn ensure_partner(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((w, t)) = self.split_partner() else {
            return;
        };
        self.make_terminal(w, t, window, cx);
        self.make_browser(w, t, window, cx);
        // 그래프·편집기는 보는 탭 기준으로 만드는 함수라 잠깐 옆 칸을 보는 탭으로 둔다.
        let active = self.active_tab_id();
        self.active_tab = t;
        self.ensure_graph(cx);
        self.ensure_editor(window, cx);
        let tabs = &self.workspaces[self.active_workspace].tabs;
        self.active_tab = active
            .and_then(|id| tabs.iter().position(|tab| tab.id == id))
            .unwrap_or(0);
    }

    /// 가운데 본문. 나누지 않았을 때 탭을 오른쪽·아래 가장자리로 끌어 놓으면 나눠 본다.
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
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                    this.drag_over_body(event, cx)
                }),
            )
            // 탭을 칸 본문·가장자리에 놓기. 히트박스로 받는 놓기(on_drop)는 브라우저 웹뷰가 gpui 뒤쪽을 막아
            // (BlockMouse) 웹뷰 위에 놓으면 돌지 않았다. 끄는 동안 자리로 고른 놓을 곳에 히트박스 없이 놓는다.
            // 맨 앞에 두어 놓기 처리 중 가장 나중에 돈다: 탭 줄처럼 앞에 있는 곳이 먼저 받으면 그대로 둔다.
            .child(drop_catcher(cx.listener(|this, _: &MouseUpEvent, window, cx| {
                this.drop_on_target(window, cx)
            })))
            .child(self.render_panes(cx))
            // 놓을 자리 미리보기는 웹뷰 위에 그린다(deferred). 본문에 그리면 웹뷰에 가려졌다.
            .children(self.motion.zone_overlay().map(deferred))
            .into_any_element()
    }

    /// 보는 탭 본문. 나눠 보면 칸마다 자기 탭 줄과 본문을 경계와 함께 그린다.
    fn render_panes(&self, cx: &Context<Self>) -> AnyElement {
        let Some(split) = self.active_split() else {
            return self.render_tab_body(self.active_tab, cx);
        };
        let down = split.down;
        let tabs = &self.workspaces[self.active_workspace].tabs;
        let pane = |pane: usize| {
            let t = position(tabs, split.shown[pane]).unwrap_or(0);
            // 탭 줄 양끝 단추: 사이드바 펴기는 왼쪽 위 칸, 우측 패널 펴기는 오른쪽 위 칸에 둔다.
            let ends = if down {
                [pane == 0, pane == 0]
            } else {
                [pane == 0, pane == 1]
            };
            div()
                .id(("split-pane", pane))
                .min_w(px(0.))
                .min_h(px(0.))
                .flex()
                .flex_col()
                .overflow_hidden()
                .when(pane == 0, |p| {
                    let share = relative(split.ratio);
                    if down {
                        p.h(share).flex_shrink_0()
                    } else {
                        p.w(share).flex_shrink_0()
                    }
                })
                .when(pane == 1, |p| p.flex_1())
                .relative()
                // 터미널이 누름을 먼저 가져가도 칸이 바뀌게 잡는 단계에서 받는다.
                .capture_any_mouse_down(cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    if let Some(split) = this.active_split()
                        && split.active != pane
                    {
                        this.focus_pane(pane, window, cx);
                    }
                }))
                .child(self.render_strip(pane, self.pane_range(pane), ends, cx))
                .child(
                    div()
                        .id(("split-pane-body", pane))
                        .flex_1()
                        .min_h(px(0.))
                        .flex()
                        .flex_col()
                        .relative()
                        .overflow_hidden()
                        // 다른 칸의 탭을 이 칸 본문에 놓으면 이 칸으로 옮긴다.
                        .on_drag_move(cx.listener(
                            move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                                this.drag_over_pane(pane, event, cx)
                            },
                        ))
                        .child(self.render_tab_body(t, cx))
                        .children(self.motion.pane_overlay(pane).map(deferred)),
                )
                // 페이지(웹뷰) 누름은 웹뷰가 칸의 히트박스를 막아 위 처리가 돌지 않는다. 히트박스 없이 칸 자리로 받는다.
                .child(page_press(cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    if this.active_split().is_some_and(|split| split.active != pane) {
                        this.press_page_pane(pane, window, cx);
                    }
                })))
        };
        // 칸 사이 손잡이. 두 칸 사이에 따로 자리를 잡아 어느 칸과도 겹치지 않는다. 칸 위에 겹쳐 그리면
        // 그 칸의 운영체제 뷰(브라우저 웹뷰)가 gpui보다 위에 있어 누름을 먼저 가져가고, gpui의 가림(occlude)으로는
        // 막지 못한다. 가운데에 얇은 구분선을 긋고, 올리면 강조선, 두 번 누르면 반반으로 돌아간다.
        let handle = div()
            .id("split-handle")
            .group("split-handle")
            .flex_shrink_0()
            .flex()
            .justify_center()
            .items_center()
            .map(|h| {
                if down {
                    h.h(px(HANDLE)).w_full().flex_col().cursor_row_resize()
                } else {
                    h.w(px(HANDLE)).h_full().cursor_col_resize()
                }
            })
            .child(
                div()
                    .bg(theme::border())
                    .group_hover("split-handle", |s| s.bg(theme::accent()))
                    .map(|l| {
                        if down {
                            l.h(px(1.)).w_full()
                        } else {
                            l.w(px(1.)).h_full()
                        }
                    }),
            )
            .on_drag(SplitResize, |_, _, _, cx| cx.new(|_| NoPreview))
            .map(|h| {
                #[cfg(debug_assertions)]
                {
                    let hovered = split.hovered.clone();
                    h.on_hover(move |on, _, _| hovered.set(*on))
                }
                #[cfg(not(debug_assertions))]
                h
            })
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                if event.click_count() == 2
                    && let Some(split) = &mut this.split
                {
                    split.ratio = 0.5;
                    cx.notify();
                }
            }));
        div()
            .id("split")
            .flex_1()
            .min_h(px(0.))
            .flex()
            .relative()
            .when(down, |d| d.flex_col())
            .child(pane(0))
            .child(handle)
            .child(pane(1))
            .child(self.split_probe(split))
            .into_any_element()
    }

    /// 경계를 끄는 동안 몫을 포인터에 맞춘다. 창 전체에 걸려 있어 포인터가 어디 있든 받는다.
    pub(super) fn drag_split(
        &mut self,
        event: &DragMoveEvent<SplitResize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(split) = &mut self.split else {
            return;
        };
        split.ratio = ratio_at(split.down, event.event.position, split.bounds.get());
        cx.notify();
    }

    /// 두 칸 전체 자리를 적는 조각. 경계를 끌 때 포인터를 몫으로 바꾸는 기준이다.
    fn split_probe(&self, split: &Split) -> AnyElement {
        let bounds = split.bounds.clone();
        canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
            .absolute()
            .inset_0()
            .into_any_element()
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
    use super::{BTreeSet, clamp_ratio, partition, ratio_at};
    use crate::workspace::TabKind;
    use gpui_kit::{Bounds, point, px, size};

    #[test]
    fn keeps_panes_visible() {
        assert_eq!(clamp_ratio(0.5), 0.5);
        assert_eq!(clamp_ratio(0.), 0.15);
        assert_eq!(clamp_ratio(2.), 0.85);
    }

    #[test]
    fn drag_ratio_follows_pointer_both_ways() {
        // 두 칸 전체가 x 100, 넓이 400이다. 포인터는 손잡이(6) 가운데를 잡는다.
        let b = Bounds::new(point(px(100.), px(50.)), size(px(400.), px(200.)));
        let at = |x: f32, y: f32| point(px(x), px(y));
        assert_eq!(ratio_at(false, at(303., 0.), b), 0.5);
        // 오른쪽으로 끌면 커지고 왼쪽으로 끌면 작아진다. 끝은 15%에서 멈춘다.
        assert_eq!(ratio_at(false, at(403., 0.), b), 0.75);
        assert_eq!(ratio_at(false, at(203., 0.), b), 0.25);
        assert_eq!(ratio_at(false, at(900., 0.), b), 0.85);
        assert_eq!(ratio_at(false, at(0., 0.), b), 0.15);
        // 아래로 나누면 높이로 잰다.
        assert_eq!(ratio_at(true, at(0., 203.), b), 0.75);
        assert_eq!(ratio_at(true, at(0., 103.), b), 0.25);
    }

    #[test]
    fn first_pane_tabs_come_first() {
        let mut tabs: Vec<crate::workspace::Tab> = (0..4)
            .map(|_| crate::workspace::Tab::new(TabKind::Shell, "/tmp".into()))
            .collect();
        let ids: Vec<usize> = tabs.iter().map(|t| t.id).collect();
        // 둘째 탭과 넷째 탭이 둘째 칸이면 1·3·2·4 순서가 된다.
        partition(&mut tabs, &BTreeSet::from([ids[1], ids[3]]));
        let order: Vec<usize> = tabs.iter().map(|t| t.id).collect();
        assert_eq!(order, vec![ids[0], ids[2], ids[1], ids[3]]);
    }
}
