//! 가운데 영역 나눠 보기. 한 워크스페이스의 탭 두 개를 좌우나 상하로 함께 보인다.
//!
//! 보는 칸의 탭이 늘 `active_tab`이다. 그래서 단축키·포커스·닫기는 나누지 않았을 때와
//! 똑같이 보는 칸에 걸리고, 탭을 고르면 보는 칸의 탭이 바뀐다.

use super::*;

/// 나눠 보는 두 칸. 칸마다 탭 id를 둔다.
pub(super) struct Split {
    /// 0은 왼쪽(위), 1은 오른쪽(아래) 칸의 탭 id.
    pub panes: [usize; 2],
    /// 사용자가 보고 있는 칸.
    pub active: usize,
    /// 아래로 나눴는지. 아니면 오른쪽으로 나눈다.
    pub down: bool,
    /// 첫 칸이 차지하는 몫(0~1).
    pub ratio: f32,
}

/// 칸 사이 경계를 끄는 중.
#[derive(Clone)]
struct SplitHandle;

impl Render for SplitHandle {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// 칸이 이보다 작아지지 않게 한다.
const MIN_RATIO: f32 = 0.15;

fn clamp_ratio(ratio: f32) -> f32 {
    ratio.clamp(MIN_RATIO, 1. - MIN_RATIO)
}

impl CozzleApp {
    /// 탭이 닫히거나 다른 탭을 골랐을 때 칸을 맞춘다. 그리기와 CLI 명령 앞에 부른다.
    pub(super) fn sync_split(&mut self) {
        let Some(split) = &self.split else { return };
        if split.panes.iter().any(|&id| self.find_tab(id).is_none()) {
            self.split = None;
            return;
        }
        let Some(active) = self.active_tab_id() else {
            return;
        };
        let split = self.split.as_mut().expect("위에서 확인함");
        if split.panes[1 - split.active] == active {
            split.active = 1 - split.active;
        } else {
            split.panes[split.active] = active;
        }
    }

    /// 지금 함께 보이는 다른 칸의 탭 자리. 나누지 않았거나 다른 워크스페이스면 없다.
    pub(super) fn split_partner(&self) -> Option<(usize, usize)> {
        let split = self.split.as_ref()?;
        if Some(split.panes[split.active]) != self.active_tab_id() {
            return None;
        }
        self.find_tab(split.panes[1 - split.active])
            .filter(|&(w, t)| w == self.active_workspace && t != self.active_tab)
    }

    /// 화면에 보이는 탭인지(보는 칸이나 옆 칸).
    pub(super) fn is_shown(&self, w: usize, t: usize) -> bool {
        (w == self.active_workspace && t == self.active_tab) || self.split_partner() == Some((w, t))
    }

    /// CLI에 알리는 탭 자리: 첫 칸(나누지 않았으면 보는 탭)은 main, 둘째 칸은 split, 그 밖은 hidden.
    pub(super) fn visibility(&self, w: usize, t: usize) -> &'static str {
        match (self.split_partner(), &self.split) {
            (Some(_), Some(split)) if self.is_shown(w, t) => {
                if self.workspaces[w].tabs[t].id == split.panes[0] {
                    "main"
                } else {
                    "split"
                }
            }
            _ if self.is_shown(w, t) => "main",
            _ => "hidden",
        }
    }

    /// 탭 `id`를 옆 칸에 보인다. 보던 탭은 그대로 보는 칸에 남는다.
    /// 보던 탭을 나누면 그 탭을 옆 칸으로 보내고 이웃 탭을 첫 칸에 둔다.
    pub(super) fn split_with(&mut self, id: usize, down: bool) -> Result<(), String> {
        self.sync_split();
        let (w, t) = self
            .find_tab(id)
            .ok_or_else(|| format!("탭을 찾지 못했습니다: {id}"))?;
        if w != self.active_workspace {
            return Err("사용자가 보고 있는 워크스페이스의 탭만 나눠 보일 수 있습니다".into());
        }
        let ratio = self.split.as_ref().map_or(0.5, |s| s.ratio);
        let (panes, active) = if t == self.active_tab {
            let tabs = &self.workspaces[w].tabs;
            let other = self
                .split_partner()
                .map(|(_, t)| t)
                .or_else(|| t.checked_sub(1))
                .or_else(|| (t + 1 < tabs.len()).then_some(t + 1))
                .ok_or("나눠 볼 다른 탭이 없습니다")?;
            ([tabs[other].id, id], 1)
        } else {
            (
                [self.active_tab_id().ok_or("보고 있는 탭이 없습니다")?, id],
                0,
            )
        };
        self.split = Some(Split {
            panes,
            active,
            down,
            ratio,
        });
        Ok(())
    }

    /// 세션 파일에 적을 두 칸. 탭 id는 다시 켜면 바뀌므로 워크스페이스 안의 순서로 적는다.
    pub(super) fn saved_split(&self) -> Option<crate::session::SavedSplit> {
        let split = self.split.as_ref()?;
        let (w, first) = self.find_tab(split.panes[0])?;
        let (w2, second) = self.find_tab(split.panes[1])?;
        (w == w2).then_some(crate::session::SavedSplit {
            workspace: w,
            panes: [first, second],
            active: split.active,
            down: split.down,
            ratio: split.ratio,
        })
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
            self.alert("나눠 보지 못했습니다", error, true);
        }
    }

    /// ⌘\: 나눠 보고 있으면 합치고, 아니면 다음 탭을 오른쪽 칸에 보인다.
    pub(super) fn toggle_split(&mut self) {
        if self.split_partner().is_some() {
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
        if workspace == self.active_workspace {
            entries.push(separator());
            for (label, down) in [("오른쪽에 나눠 보기", false), ("아래에 나눠 보기", true)]
            {
                entries.push(item(label, move |this: &mut Self, window, cx| {
                    this.split_or_open(id, down);
                    this.focus_active(window, cx);
                }));
            }
        }
        if self.split_partner().is_some() {
            entries.push(item("나누기 닫기", |this: &mut Self, window, cx| {
                this.split = None;
                this.focus_active(window, cx);
            }));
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

    /// 가운데 본문. 탭을 오른쪽·아래 가장자리로 끌어 놓으면 나눠 본다.
    pub(super) fn render_body(&self, cx: &Context<Self>) -> AnyElement {
        div()
            .id("body")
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
            .on_drop(cx.listener(|this, dragged: &DraggedTab, window, cx| {
                this.drop_on_body(dragged, window, cx)
            }))
            .child(self.render_panes(cx))
            .children(self.motion.zone_overlay())
            .into_any_element()
    }

    /// 보는 탭 본문. 나눠 보면 두 칸을 경계와 함께 그린다.
    fn render_panes(&self, cx: &Context<Self>) -> AnyElement {
        let (Some((w, partner)), Some(split)) = (self.split_partner(), &self.split) else {
            return self.render_tab_body(self.active_tab, cx);
        };
        let down = split.down;
        let pane = |t: usize, first: bool| {
            let active = t == self.active_tab;
            div()
                .id(("split-pane", t))
                .min_w(px(0.))
                .min_h(px(0.))
                .flex()
                .flex_col()
                .overflow_hidden()
                .border_1()
                .border_color(if active {
                    theme::accent()
                } else {
                    theme::background()
                })
                .when(first, |p| {
                    let share = relative(split.ratio);
                    if down {
                        p.h(share).flex_shrink_0()
                    } else {
                        p.w(share).flex_shrink_0()
                    }
                })
                .when(!first, |p| p.flex_1())
                // 터미널이 누름을 먼저 가져가도 칸이 바뀌게 잡는 단계에서 받는다.
                .capture_any_mouse_down(cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    if this.active_tab != t {
                        this.select_tab(w, t);
                        this.focus_active(window, cx);
                        cx.notify();
                    }
                }))
                .child(self.render_tab_body(t, cx))
        };
        let first_is_active = split.active == 0;
        let (first, second) = if first_is_active {
            (self.active_tab, partner)
        } else {
            (partner, self.active_tab)
        };
        let handle = div()
            .id("split-handle")
            .flex_shrink_0()
            .bg(theme::border())
            .hover(|s| s.bg(theme::accent()))
            .map(|h| {
                if down {
                    h.h(px(4.)).w_full().cursor_row_resize()
                } else {
                    h.w(px(4.)).h_full().cursor_col_resize()
                }
            })
            .on_drag(SplitHandle, |handle, _, _, cx| cx.new(|_| handle.clone()));
        div()
            .id("split")
            .flex_1()
            .min_h(px(0.))
            .flex()
            .when(down, |d| d.flex_col())
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<SplitHandle>, _, cx| {
                    let b = event.bounds;
                    let ratio = if down {
                        (event.event.position.y - b.origin.y) / b.size.height
                    } else {
                        (event.event.position.x - b.origin.x) / b.size.width
                    };
                    if let Some(split) = &mut this.split {
                        split.ratio = clamp_ratio(ratio);
                        cx.notify();
                    }
                }),
            )
            .child(pane(first, true))
            .child(handle)
            .child(pane(second, false))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::clamp_ratio;

    #[test]
    fn keeps_panes_visible() {
        assert_eq!(clamp_ratio(0.5), 0.5);
        assert_eq!(clamp_ratio(0.), 0.15);
        assert_eq!(clamp_ratio(2.), 0.85);
    }
}
