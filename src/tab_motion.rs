//! 탭 끌기와 탭 자리 움직임. 탭 줄과 사이드바 탭 목록이 함께 쓴다.
//!
//! 끄는 탭은 포인터를 따라 목록 위를 미끄러지고, 다른 탭은 비켜서 새 자리로 옮겨 간다.
//! 놓으면 끌던 탭이 제자리로 스르륵 안착한다. 모델 순서는 놓을 때 한 번만 바꾸고,
//! 그 사이에는 보이는 자리만 바꾼다. 가운데 영역 오른쪽·아래 가장자리에 놓으면 나눠 본다.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use super::*;

use crate::motion::{MOVE as SLIDE, ease_out};

/// 끌고 있는 탭.
#[derive(Clone)]
pub(super) struct DraggedTab {
    pub id: usize,
    pub workspace: usize,
    pub index: usize,
    pub place: RenamePlace,
    pub label: SharedString,
}

/// 끄는 동안 포인터를 따라다니는 탭 이름표. 목록 위에서는 탭 자체가 따라오므로 숨긴다.
pub(super) struct DragPreview {
    label: SharedString,
    shown: Rc<Cell<bool>>,
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if !self.shown.get() {
            return div();
        }
        div()
            .px(px(10.))
            .py(px(4.))
            .rounded(px(6.))
            .bg(theme::selection())
            .border_1()
            .border_color(theme::accent())
            .text_color(theme::text())
            .text_size(px(12.))
            .font_family(theme::UI_FONT)
            .child(self.label.clone())
    }
}

/// 목록 위에서 끄는 상태. 자리는 목록 단위(탭 줄은 칸 수, 사이드바는 포인트)다.
struct ListDrag {
    id: usize,
    workspace: usize,
    place: RenamePlace,
    from: usize,
    target: usize,
    /// 끄는 탭의 앞 끝.
    pos: f32,
    /// 탭 안에서 잡은 자리.
    grab: f32,
    /// 포인터가 목록 위에 있는지. 벗어나면 다른 탭은 제자리로 돌아간다.
    inside: bool,
}

#[derive(Clone, Copy)]
struct Slide {
    from: f32,
    to: f32,
    start: Instant,
}

impl Slide {
    fn at(&self, now: Instant) -> f32 {
        let t = (now - self.start).as_secs_f32() / SLIDE.as_secs_f32();
        if t >= 1. {
            self.to
        } else {
            self.from + (self.to - self.from) * ease_out(t)
        }
    }

    fn moving(&self, now: Instant) -> bool {
        self.from != self.to && now - self.start < SLIDE
    }
}

#[derive(Default)]
pub(super) struct Motion {
    drag: Option<ListDrag>,
    /// 가운데 영역에 놓으면 나눌 방향. `Some(true)`면 아래.
    zone: Option<bool>,
    preview: Rc<Cell<bool>>,
    /// (탭 줄인지, 탭 id) → 자리. 탭 줄 폭은 (2, id)로 둔다.
    // ponytail: 닫힌 탭 항목을 지우지 않는다. 탭을 수천 개 여닫으면 정리를 붙인다.
    slides: Rc<RefCell<HashMap<(u8, usize), Slide>>>,
    /// 지난 프레임의 탭 줄 넓이.
    strip_width: Rc<Cell<f32>>,
    /// 시스템의 "동작 줄이기". 켜져 있으면 자리를 바로 옮긴다.
    reduce: Cell<bool>,
    /// 지금까지 본 가장 큰 탭 id. 이보다 큰 탭은 새로 생긴 탭이라 폭을 키우며 들어온다.
    newest: Cell<Option<usize>>,
}

/// 항목 `from`을 `to` 자리로 옮겼을 때 모델 순서 각 항목의 시작 자리.
fn starts(sizes: &[f32], from: usize, to: usize) -> Vec<f32> {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    if from < order.len() {
        let item = order.remove(from);
        order.insert(to.min(order.len()), item);
    }
    let mut out = vec![0.; sizes.len()];
    let mut at = 0.;
    for i in order {
        out[i] = at;
        at += sizes[i];
    }
    out
}

/// 끄는 항목의 앞 끝이 `pos`일 때 들어갈 자리. 앞 끝이 다른 항목의 가운데를 넘으면 자리를 바꾼다.
fn target(sizes: &[f32], from: usize, pos: f32) -> usize {
    let mut at = 0.;
    let mut count = 0;
    for (i, &size) in sizes.iter().enumerate() {
        if i == from {
            continue;
        }
        if at + size / 2. < pos {
            count += 1;
        }
        at += size;
    }
    count
}

fn key(place: RenamePlace, id: usize) -> (u8, usize) {
    (u8::from(place == RenamePlace::Strip), id)
}

/// 끄기를 시작할 때 이름표를 만든다. `on_drag`에 넘기려고 따로 둔다.
#[derive(Clone)]
pub(super) struct PreviewSource(Rc<Cell<bool>>);

impl PreviewSource {
    /// 포인터를 따르는 이름표는 목록을 벗어날 때까지 숨긴다.
    pub fn preview(&self, label: SharedString, cx: &mut App) -> Entity<DragPreview> {
        self.0.set(false);
        let shown = self.0.clone();
        cx.new(|_| DragPreview { label, shown })
    }
}

impl Motion {
    pub fn preview_source(&self) -> PreviewSource {
        PreviewSource(self.preview.clone())
    }

    /// 탭 줄 넓이를 재는 보이지 않는 요소. 그린 뒤에도 움직이는 탭이 있으면 다음 프레임을 부른다.
    pub fn strip_meter(&self) -> impl IntoElement {
        let width = self.strip_width.clone();
        let slides = self.slides.clone();
        canvas(
            move |bounds, window, _| {
                width.set(f32::from(bounds.size.width));
                let now = Instant::now();
                if slides.borrow().values().any(|s| s.moving(now)) {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// 탭 줄 한 칸의 넓이.
    pub fn slot_width(&self, count: usize) -> f32 {
        (self.strip_width.get() / count.max(1) as f32).max(TAB_MIN_WIDTH)
    }

    fn slide(&self, key: (u8, usize), to: f32, now: Instant) -> f32 {
        let mut slides = self.slides.borrow_mut();
        if self.reduce.get() {
            slides.remove(&key);
            return to;
        }
        let slide = slides.entry(key).or_insert(Slide {
            from: to,
            to,
            start: now,
        });
        if slide.to != to {
            *slide = Slide {
                from: slide.at(now),
                to,
                start: now,
            };
        }
        slide.at(now)
    }

    /// 각 항목이 본래 자리에서 얼마나 비켜 있는지(목록 단위). 모델 순서대로.
    pub fn offsets(
        &self,
        place: RenamePlace,
        workspace: usize,
        ids: &[usize],
        sizes: &[f32],
    ) -> Vec<f32> {
        let now = Instant::now();
        let natural = starts(sizes, 0, 0);
        let drag = self.drag.as_ref().filter(|d| {
            d.place == place && d.workspace == workspace && ids.get(d.from) == Some(&d.id)
        });
        let (from, to) = drag.map_or((0, 0), |d| (d.from, d.target));
        let shown = starts(sizes, from, to);
        ids.iter()
            .enumerate()
            .map(|(i, &id)| {
                let at = match drag {
                    Some(d) if d.inside && i == d.from => {
                        self.slides.borrow_mut().insert(
                            key(place, id),
                            Slide {
                                from: d.pos,
                                to: d.pos,
                                start: now,
                            },
                        );
                        d.pos
                    }
                    _ => self.slide(key(place, id), shown[i], now),
                };
                at - natural[i]
            })
            .collect()
    }

    /// 목록 위에서 포인터를 따라가는 탭인지. 이 탭은 다른 탭 위에 그린다.
    pub fn lifted(&self, place: RenamePlace, id: usize) -> bool {
        self.drag
            .as_ref()
            .is_some_and(|d| d.inside && d.place == place && d.id == id)
    }

    /// 새로 생긴 탭이 폭을 키우며 들어오는 정도(0~1).
    pub fn grow(&self, id: usize) -> f32 {
        let now = Instant::now();
        match self.newest.get() {
            Some(newest) if id > newest => {
                self.newest.set(Some(id));
                if self.reduce.get() {
                    return 1.;
                }
                self.slides.borrow_mut().insert(
                    (2, id),
                    Slide {
                        from: 0.,
                        to: 1.,
                        start: now,
                    },
                );
                0.
            }
            _ => self
                .slides
                .borrow()
                .get(&(2, id))
                .map_or(1., |slide| slide.at(now)),
        }
    }

    /// 탭 줄을 다 그린 뒤 부른다. 처음 그린 탭들은 새 탭으로 치지 않는다.
    pub fn saw_tabs(&self, ids: impl Iterator<Item = usize>) {
        let max = ids.max();
        if max > self.newest.get() {
            self.newest.set(max);
        }
    }

    /// 가운데 영역 위 놓을 자리 미리보기.
    pub fn zone_overlay(&self) -> Option<Div> {
        let down = self.zone?;
        let fill = Rgba {
            a: 0.16,
            ..theme::accent()
        };
        let pane = div()
            .absolute()
            .rounded(px(6.))
            .bg(fill)
            .border_2()
            .border_color(theme::accent());
        Some(if down {
            pane.left_0().right_0().bottom_0().h(relative(0.5))
        } else {
            pane.top_0().bottom_0().right_0().w(relative(0.5))
        })
    }
}

impl CozzleApp {
    /// 사이드바 탭 목록에서 탭마다 차지하는 높이(아래 서브에이전트 줄과 사이 간격까지).
    pub(super) fn sidebar_sizes(&self, workspace: usize, cx: &Context<Self>) -> Vec<f32> {
        self.workspaces[workspace]
            .tabs
            .iter()
            .map(|tab| {
                let rows = self.subagent_rows(workspace, tab.id, cx).len() as f32;
                ROW_HEIGHT + rows * (subagent_view::SUB_ROW_HEIGHT + 1.) + 1.
            })
            .collect()
    }

    /// 탭 목록 위에서 끄는 포인터를 따라간다. `sizes`는 탭마다 차지하는 길이, `scale`은 그 한 단위의 포인트.
    pub(super) fn drag_list(
        &mut self,
        place: RenamePlace,
        workspace: usize,
        sizes: &[f32],
        scale: f32,
        event: &DragMoveEvent<DraggedTab>,
        cx: &mut Context<Self>,
    ) {
        let dragged = event.drag(cx).clone();
        if dragged.place != place || dragged.workspace != workspace || dragged.index >= sizes.len()
        {
            return;
        }
        let (b, p) = (event.bounds, event.event.position);
        let (along, start, inside) = if place == RenamePlace::Strip {
            let inside = p.y >= b.top() - px(8.) && p.y <= b.bottom() + px(16.);
            (p.x, b.left(), inside)
        } else {
            let inside = p.x >= b.left() - px(8.)
                && p.x <= b.right() + px(8.)
                && p.y >= b.top() - px(ROW_HEIGHT)
                && p.y <= b.bottom() + px(ROW_HEIGHT);
            (p.y, b.top(), inside)
        };
        let rel = f32::from(along - start) / scale;
        let from = dragged.index;
        let first = starts(sizes, 0, 0)[from];
        let drag = match &mut self.motion.drag {
            Some(d) if d.id == dragged.id && d.place == place => d,
            other => other.insert(ListDrag {
                id: dragged.id,
                workspace: dragged.workspace,
                place,
                from,
                target: from,
                pos: first,
                grab: rel - first,
                inside,
            }),
        };
        let total: f32 = sizes.iter().sum();
        drag.pos = (rel - drag.grab).clamp(0., (total - sizes[from]).max(0.));
        drag.inside = inside;
        drag.target = if inside {
            target(sizes, from, drag.pos)
        } else {
            from
        };
        self.motion.preview.set(!inside);
        cx.notify();
    }

    /// 탭 목록에 놓았다. 보이던 자리로 탭을 옮긴다.
    pub(super) fn drop_on_list(&mut self, place: RenamePlace, cx: &mut Context<Self>) {
        if let Some(d) = self
            .motion
            .drag
            .take()
            .filter(|d| d.place == place && d.inside)
        {
            let tab = DraggedTab {
                id: d.id,
                workspace: d.workspace,
                index: d.from,
                place,
                label: SharedString::default(),
            };
            self.move_tab(&tab, d.workspace, d.target, cx);
        }
        self.motion.zone = None;
        cx.notify();
    }

    /// 가운데 영역 위에서 끄는 포인터. 오른쪽·아래 가장자리 쪽이면 나눌 자리를 보인다.
    pub(super) fn drag_over_body(
        &mut self,
        event: &DragMoveEvent<DraggedTab>,
        cx: &mut Context<Self>,
    ) {
        let workspace = event.drag(cx).workspace;
        let (b, p) = (event.bounds, event.event.position);
        let zone = (workspace == self.active_workspace && b.contains(&p))
            .then(|| {
                let x = f32::from(p.x - b.left()) / f32::from(b.size.width);
                let y = f32::from(p.y - b.top()) / f32::from(b.size.height);
                const EDGE: f32 = 2. / 3.;
                match (x > EDGE, y > EDGE) {
                    (true, true) => Some(y > x),
                    (true, false) => Some(false),
                    (false, true) => Some(true),
                    (false, false) => None,
                }
            })
            .flatten();
        if zone != self.motion.zone {
            self.motion.zone = zone;
            cx.notify();
        }
    }

    /// 가운데 영역에 놓았다. 가장자리면 끈 탭을 그쪽 칸에 보인다.
    pub(super) fn drop_on_body(
        &mut self,
        dragged: &DraggedTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.motion.drag = None;
        if let Some(down) = self.motion.zone.take() {
            self.split_or_open(dragged.id, down);
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    /// 그리기 앞에 부른다. 어디에도 놓지 않고 끝난 끌기를 치운다.
    pub(super) fn settle_drag(&mut self, cx: &App) {
        self.motion.reduce.set(cx.reduce_motion());
        if !cx.has_active_drag() {
            self.motion.drag = None;
            self.motion.zone = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{starts, target};

    #[test]
    fn moves_item_to_target() {
        let sizes = [1., 1., 1., 1.];
        assert_eq!(starts(&sizes, 0, 0), vec![0., 1., 2., 3.]);
        // 첫 탭을 셋째 자리로 끌면 둘째·셋째가 한 칸씩 당겨진다.
        assert_eq!(starts(&sizes, 0, 2), vec![2., 0., 1., 3.]);
        assert_eq!(starts(&sizes, 3, 1), vec![0., 2., 3., 1.]);
        let rows = [26., 50., 26.];
        assert_eq!(starts(&rows, 2, 0), vec![26., 52., 0.]);
    }

    #[test]
    fn crosses_half_way() {
        let sizes = [1., 1., 1.];
        assert_eq!(target(&sizes, 0, 0.), 0);
        assert_eq!(target(&sizes, 0, 0.4), 0);
        assert_eq!(target(&sizes, 0, 0.6), 1);
        assert_eq!(target(&sizes, 0, 2.), 2);
        assert_eq!(target(&sizes, 2, 0.), 0);
        assert_eq!(target(&sizes, 2, 1.4), 1);
        let rows = [26., 80., 26.];
        // 긴 항목은 가운데를 넘어야 비켜 준다.
        assert_eq!(target(&rows, 0, 10.), 0);
        assert_eq!(target(&rows, 0, 50.), 1);
    }
}
