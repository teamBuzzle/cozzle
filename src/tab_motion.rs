//! 탭 끌기와 탭 자리 움직임. 탭 줄과 사이드바 탭 목록이 함께 쓴다.
//!
//! 끄는 탭은 포인터를 따라 목록 위를 미끄러지고, 다른 탭은 비켜서 새 자리로 옮겨 간다.
//! 놓으면 끌던 탭이 제자리로 스르륵 안착한다. 모델 순서는 놓을 때 한 번만 바꾸고,
//! 그 사이에는 보이는 자리만 바꾼다. 칸 본문 가장자리에 놓으면 그쪽에 나누고, 가운데에 놓으면 그 칸으로 옮긴다.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

use super::*;

use crate::i18n::tr;
use crate::motion::{MOVE as SLIDE, ease_out};
use crate::pane_tree::Edge;

/// 끌고 있는 탭.
#[derive(Clone)]
pub(super) struct DraggedTab {
    pub id: usize,
    pub workspace: usize,
    pub index: usize,
    /// 끌기 시작한 칸 id.
    pub pane: usize,
    pub place: RenamePlace,
    pub label: SharedString,
}

/// 탭 목록 하나. 탭 줄은 칸마다 하나, 사이드바는 워크스페이스마다 하나다.
#[derive(Clone, Copy)]
pub(super) struct List {
    pub place: RenamePlace,
    pub pane: usize,
    pub workspace: usize,
    /// 이 목록 첫 탭의 워크스페이스 안 자리.
    pub start: usize,
    /// 목록을 굴린 만큼(포인트, 앞으로 굴렸으면 음수). 탭 줄이 넘쳐 가로로 굴릴 때만 0이 아니다.
    pub scrolled: f32,
}

/// The shape of one tab in the tab strip. A narrower tab truncates its name; it never gets
/// narrower than `TAB_MIN_WIDTH`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum TabFit {
    /// The name in the middle, with room for the close button on both sides.
    Full,
    /// Icon at the left, the name truncated after it, the close button at the right edge.
    Narrow,
}

/// Wider than this is `Full`.
pub(super) const TAB_FULL_WIDTH: f32 = 128.;
/// Tabs never get narrower than this (icon, a few letters and the close button). When every tab
/// at this width still does not fit, the strip scrolls sideways.
pub(super) const TAB_MIN_WIDTH: f32 = 88.;

/// The width and shape of one slot when `count` tabs share a strip `strip` points wide.
pub(super) fn fit_tabs(strip: f32, count: usize) -> (f32, TabFit) {
    let width = (strip / count.max(1) as f32).max(TAB_MIN_WIDTH);
    let fit = if width >= TAB_FULL_WIDTH {
        TabFit::Full
    } else {
        TabFit::Narrow
    };
    (width, fit)
}

/// Whether `count` tabs at the minimum width overflow a strip `strip` points wide. An unmeasured
/// strip (0 before the first frame) does not overflow.
pub(super) fn strip_overflows(strip: f32, count: usize) -> bool {
    strip > 0. && count as f32 * TAB_MIN_WIDTH > strip
}

/// 탭 목록 밖으로 끌어 나갔을 때 포인터를 따라다니는 반투명한 작은 탭.
/// 목록 위에서는 탭 자체가 따라오므로 숨긴다.
pub(super) struct DragPreview {
    label: SharedString,
    shown: Rc<Cell<bool>>,
    /// 탭 안에서 잡은 자리. 끌기 뷰는 잡은 자리만큼 왼쪽 위에 그려지므로 이만큼 밀어 포인터 가운데에 둔다.
    grab: Point<Pixels>,
}

impl DragPreview {
    /// One that shows during the whole drag, for rows that stay in their place until the drop.
    pub fn shown(label: SharedString, grab: Point<Pixels>, cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self { label, shown: Rc::new(Cell::new(true)), grab })
    }
}

/// 끌어 나간 작은 탭의 크기.
const MINI_TAB: (f32, f32) = (150., 28.);

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if !self.shown.get() {
            return div();
        }
        div()
            .pl((self.grab.x - px(MINI_TAB.0 / 2.)).max(px(0.)))
            .pt((self.grab.y - px(MINI_TAB.1 / 2.)).max(px(0.)))
            .child(
                div()
                    .w(px(MINI_TAB.0))
                    .h(px(MINI_TAB.1))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .bg(theme::background())
                    .border_1()
                    .border_color(theme::border())
                    .opacity(0.85)
                    .text_color(theme::text())
                    .text_size(px(12.))
                    .font_family(theme::UI_FONT)
                    .child(div().min_w(px(0.)).truncate().child(self.label.clone())),
            )
    }
}

/// 칸 본문 안 포인터 자리(0~1)에서 가장 가까운 가장자리. 그쪽 길이의 30% 안쪽까지만 친다.
/// 탭 줄은 본문 밖이라 가장자리로 치지 않는다(탭 줄 위에 놓으면 그 칸에 합류한다).
fn zone_at(x: f32, y: f32) -> Option<Edge> {
    let side = |down, first| Edge { down, first };
    [
        (x, side(false, true)),
        (1. - x, side(false, false)),
        (y, side(true, true)),
        (1. - y, side(true, false)),
    ]
    .into_iter()
    .filter(|(distance, _)| *distance < 0.3)
    .min_by(|a, b| a.0.total_cmp(&b.0))
    .map(|(_, zone)| zone)
}

/// 놓을 자리를 보이는 반투명 강조.
fn drop_fill() -> Div {
    drop_look(div().absolute())
}

/// How a place that takes a drop is marked while something is dragged over it.
pub(super) fn drop_look<S: Styled>(place: S) -> S {
    place
        .rounded(px(6.))
        .bg(Rgba {
            a: 0.16,
            ..theme::accent()
        })
        .border_2()
        .border_color(theme::accent())
}

/// 목록 위에서 끄는 상태. 자리는 목록 단위(탭 줄은 칸 수, 사이드바는 포인트)다.
struct ListDrag {
    id: usize,
    workspace: usize,
    place: RenamePlace,
    /// 목록 첫 탭의 워크스페이스 안 자리. `from`·`target`은 목록 안 자리다.
    start: usize,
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
    /// 칸 본문 위로 끄는 중이면 (칸 id, 가장자리). 가장자리가 없으면 그 칸으로 옮긴다.
    target: Option<(usize, Option<Edge>)>,
    /// 놓을 자리(`target`) 위로 끄는 탭.
    over: Option<DraggedTab>,
    preview: Rc<Cell<bool>>,
    /// 다른 칸의 탭을 이 칸 탭 줄 위로 끄는 중이면 (칸, 놓을 자리).
    foreign: Option<(usize, usize)>,
    /// (whether it is the tab strip, tab id) → position. The strip width of a tab is under (2, id).
    /// Entries of closed tabs go away in `prune`.
    slides: Rc<RefCell<HashMap<(u8, usize), Slide>>>,
    /// 지난 프레임의 칸(id)별 탭 줄 넓이.
    strip_width: RefCell<HashMap<usize, Rc<Cell<f32>>>>,
    /// 칸별 탭 줄의 가로 스크롤. 탭이 아이콘만으로도 넘칠 때 굴린다.
    strip_scroll: RefCell<HashMap<usize, ScrollHandle>>,
    /// Per pane, what the strip keeps in view (see `StripFollow`).
    strip_shown: RefCell<HashMap<usize, StripFollow>>,
    /// 시스템의 "동작 줄이기". 켜져 있으면 자리를 바로 옮긴다.
    reduce: Cell<bool>,
    /// 다른 칸 탭을 끌어올 때 그 칸 탭 줄의 탭 수. 놓을 자리 표시의 위치를 잡는다.
    foreign_count: Cell<usize>,
    /// 지금까지 본 가장 큰 탭 id. 이보다 큰 탭은 새로 생긴 탭이라 폭을 키우며 들어온다.
    newest: Cell<Option<usize>>,
    /// The scroll of the sidebar's workspace list, which also knows where each workspace is.
    pub workspace_list: ScrollHandle,
    /// Where the dragged workspace would land, while it is over the list.
    pub workspace_drop: Option<super::workspace_order::WorkspaceDrop>,
}

/// The tab a pane's strip keeps scrolled into view: the shown tab, or a tab that just opened.
#[derive(Clone, Copy, PartialEq)]
struct StripFollow {
    /// The tab kept in view.
    tab: usize,
    /// The pane's shown tab at that time; when it changes, the strip follows it instead.
    shown: Option<usize>,
    /// Whether `tab` had finished growing in, so no more scrolling is needed.
    settled: bool,
    /// The strip's visible width then. When it changes (the window resizes, the scroll buttons
    /// appear), the strip scrolls `tab` into view again.
    view: f32,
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
    pub fn preview(
        &self,
        label: SharedString,
        grab: Point<Pixels>,
        cx: &mut App,
    ) -> Entity<DragPreview> {
        self.0.set(false);
        let shown = self.0.clone();
        cx.new(|_| DragPreview { label, shown, grab })
    }
}

impl Motion {
    /// Forgets tabs and panes that are gone, so the maps do not grow with every tab ever opened.
    pub fn prune(&self, tabs: &HashSet<usize>, panes: &HashSet<usize>) {
        self.slides.borrow_mut().retain(|(_, tab), _| tabs.contains(tab));
        self.strip_width.borrow_mut().retain(|pane, _| panes.contains(pane));
        self.strip_scroll.borrow_mut().retain(|pane, _| panes.contains(pane));
        self.strip_shown.borrow_mut().retain(|pane, _| panes.contains(pane));
    }

    pub fn preview_source(&self) -> PreviewSource {
        PreviewSource(self.preview.clone())
    }

    /// 탭 줄 넓이를 재는 보이지 않는 요소. 그린 뒤에도 움직이는 탭이 있으면 다음 프레임을 부른다.
    fn width(&self, pane: usize) -> Rc<Cell<f32>> {
        self.strip_width.borrow_mut().entry(pane).or_default().clone()
    }

    fn scroll(&self, pane: usize) -> ScrollHandle {
        self.strip_scroll.borrow_mut().entry(pane).or_default().clone()
    }

    pub fn strip_meter(&self, pane: usize) -> impl IntoElement {
        let width = self.width(pane);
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

    /// 탭 줄 한 칸의 넓이와 모양.
    pub fn slot(&self, pane: usize, count: usize) -> (f32, TabFit) {
        fit_tabs(self.width(pane).get(), count)
    }

    /// The strip's sideways scroll. `ids` are the pane's tabs in order and `shown` the one it
    /// shows. When the shown tab changes or a tab opens (even in the background), the strip scrolls
    /// it into view; it does not change which tab is shown or focused. A new tab grows in, so the
    /// strip scrolls until it is fully grown.
    /// Call it before `grow`, which marks new tabs as seen.
    pub fn strip_scroll(&self, pane: usize, ids: &[usize], shown: Option<usize>) -> ScrollHandle {
        let handle = self.scroll(pane);
        let newest = self.newest.get();
        let opened = ids
            .iter()
            .copied()
            .filter(|&id| newest.is_some_and(|newest| id > newest))
            .max();
        let before = self.strip_shown.borrow().get(&pane).copied();
        let tab = match (opened, before) {
            (Some(id), _) => Some(id),
            (None, Some(b)) if b.shown == shown && ids.contains(&b.tab) => Some(b.tab),
            _ => shown,
        };
        let Some(tab) = tab else {
            return handle;
        };
        let growing = opened == Some(tab)
            || self
                .slides
                .borrow()
                .get(&(2, tab))
                .is_some_and(|s| s.moving(Instant::now()));
        let view = f32::from(handle.bounds().size.width);
        let follow = StripFollow {
            tab,
            shown,
            settled: !growing,
            view,
        };
        self.strip_shown.borrow_mut().insert(pane, follow);
        let already_in_view = before.is_some_and(|b| b.tab == tab && b.settled && b.view == view);
        if let (false, Some(local)) = (already_in_view, ids.iter().position(|&id| id == tab)) {
            handle.scroll_to_item(local);
        }
        handle
    }

    /// Whether this pane's tabs overflow its strip at the minimum width (the scroll buttons show).
    pub fn strip_overflows(&self, pane: usize, count: usize) -> bool {
        strip_overflows(self.width(pane).get(), count)
    }

    /// Scrolls the strip about one view toward the end (`forward`) or the start, from a scroll button.
    pub fn scroll_strip_page(&self, pane: usize, forward: bool) {
        let handle = self.scroll(pane);
        let view = f32::from(handle.bounds().size.width);
        let page = (view - TAB_MIN_WIDTH).max(TAB_MIN_WIDTH);
        let max = f32::from(handle.max_offset().x);
        let offset = handle.offset();
        let x = f32::from(offset.x) + if forward { -page } else { page };
        handle.set_offset(point(px(x.clamp(-max, 0.)), offset.y));
    }

    /// Whether the strip is scrolled to its start and to its end, for dimming the scroll buttons.
    pub fn strip_at_ends(&self, pane: usize) -> (bool, bool) {
        let handle = self.scroll(pane);
        let x = f32::from(handle.offset().x);
        let max = f32::from(handle.max_offset().x);
        (x >= 0., x <= -max)
    }

    /// 탭 줄을 굴린 만큼(포인트, 앞으로 굴렸으면 음수).
    pub fn strip_scrolled(&self, pane: usize) -> f32 {
        f32::from(self.scroll(pane).offset().x)
    }

    /// 다른 칸에서 끌어온 탭을 놓을 자리 표시.
    pub fn insert_marker(&self, pane: usize) -> Option<Div> {
        let (_, at) = self.foreign.filter(|&(p, _)| p == pane)?;
        let (slot, _) = self.slot(pane, self.foreign_count.get());
        Some(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(px(2.))
                .left(px(at as f32 * slot + self.strip_scrolled(pane)))
                .bg(theme::accent()),
        )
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

    /// 칸 본문 위 놓을 자리 미리보기: 놓일 자리 테두리와 무엇이 될지 한마디.
    pub fn pane_overlay(&self, pane: usize) -> Option<Div> {
        let (over, edge) = self.target?;
        if over != pane {
            return None;
        }
        let d = drop_fill();
        let (d, label) = match edge.map(|e| (e.down, e.first)) {
            None => (d.inset_0(), tr("split.drop.move")),
            Some((false, true)) => (
                d.top_0().bottom_0().left_0().w(relative(0.5)),
                tr("split.drop.left"),
            ),
            Some((false, false)) => (
                d.top_0().bottom_0().right_0().w(relative(0.5)),
                tr("split.drop.right"),
            ),
            Some((true, true)) => (
                d.left_0().right_0().top_0().h(relative(0.5)),
                tr("split.drop.top"),
            ),
            Some((true, false)) => (
                d.left_0().right_0().bottom_0().h(relative(0.5)),
                tr("split.drop.bottom"),
            ),
        };
        Some(
            d.flex().items_center().justify_center().child(
                div()
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .bg(theme::background())
                    .text_color(theme::text())
                    .text_size(px(12.))
                    .font_family(theme::UI_FONT)
                    .child(label),
            ),
        )
    }
}

impl CozzleApp {
    /// How high each tab is in one list of the sidebar, with its subagent rows and the gap after it.
    /// `sub` picks the list: a sub-workspace, or the tabs directly in the workspace.
    pub(super) fn sidebar_sizes(&self, workspace: usize, sub: Option<&str>) -> Vec<f32> {
        self.workspaces[workspace]
            .tabs
            .iter()
            .filter(|tab| tab.sub.as_deref() == sub)
            .map(|tab| {
                let rows = self.subagent_row_count(tab.id) as f32;
                ROW_HEIGHT + rows * (subagent_view::SUB_ROW_HEIGHT + 1.) + 1.
            })
            .collect()
    }

    /// 탭 목록 위에서 끄는 포인터를 따라간다. `sizes`는 목록의 탭마다 차지하는 길이,
    /// `scale`은 그 한 단위의 포인트. 다른 칸 탭이 탭 줄 위에 오면 놓을 자리만 기억한다.
    pub(super) fn drag_list(
        &mut self,
        list: List,
        sizes: &[f32],
        scale: f32,
        event: &DragMoveEvent<DraggedTab>,
        cx: &mut Context<Self>,
    ) {
        let dragged = event.drag(cx).clone();
        if dragged.workspace != list.workspace {
            return;
        }
        let place = list.place;
        let (b, p) = (event.bounds, event.event.position);
        let (along, start, inside) = if place == RenamePlace::Strip {
            let inside = p.y >= b.top() - px(8.)
                && p.y <= b.bottom() + px(16.)
                && p.x >= b.left()
                && p.x <= b.right();
            (p.x, b.left() + px(list.scrolled), inside)
        } else {
            let inside = p.x >= b.left() - px(8.)
                && p.x <= b.right() + px(8.)
                && p.y >= b.top() - px(ROW_HEIGHT)
                && p.y <= b.bottom() + px(ROW_HEIGHT);
            (p.y, b.top(), inside)
        };
        let rel = f32::from(along - start) / scale;
        let own =
            dragged.place == place && (place == RenamePlace::Sidebar || dragged.pane == list.pane);
        if !own {
            // 다른 칸(또는 사이드바)에서 온 탭: 이 칸 탭 줄 위면 놓을 자리를 보인다.
            if place != RenamePlace::Strip {
                return;
            }
            let foreign =
                inside.then(|| (list.pane, (rel.round().max(0.) as usize).min(sizes.len())));
            let mine = foreign.is_some()
                || self
                    .motion
                    .foreign
                    .is_some_and(|(pane, _)| pane == list.pane);
            if mine && foreign != self.motion.foreign {
                self.motion.foreign = foreign;
                self.motion.foreign_count.set(sizes.len());
                cx.notify();
            }
            return;
        }
        let Some(from) = dragged
            .index
            .checked_sub(list.start)
            .filter(|&i| i < sizes.len())
        else {
            return;
        };
        let first = starts(sizes, 0, 0)[from];
        let drag = match &mut self.motion.drag {
            Some(d) if d.id == dragged.id && d.place == place => d,
            other => other.insert(ListDrag {
                id: dragged.id,
                workspace: dragged.workspace,
                place,
                start: list.start,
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

    /// 탭 목록에 놓았다. 같은 목록이면 보이던 자리로, 다른 칸 탭이면 이 칸으로 옮긴다.
    pub(super) fn drop_on_list(
        &mut self,
        place: RenamePlace,
        pane: usize,
        dragged: &DraggedTab,
        cx: &mut Context<Self>,
    ) {
        // 끌어 옮긴 탭은 계속 둘 탭이다(미리보기 탭이면 고정한다).
        self.pin_tab(dragged.id);
        let foreign = self.motion.foreign.take();
        let drag = self.motion.drag.take();
        if let Some((over, at)) =
            foreign.filter(|&(over, _)| place == RenamePlace::Strip && over == pane)
        {
            // It lands among the tabs of that strip, so it joins their sub-workspace.
            let (first, sub) = self.strip_group(over);
            self.move_to_sub(dragged.id, sub.as_deref());
            self.move_to_pane(dragged.id, over, Some(first + at));
        } else if let Some(d) = drag.filter(|d| d.place == place && d.inside) {
            let tab = DraggedTab {
                id: d.id,
                workspace: d.workspace,
                index: d.start + d.from,
                pane,
                place,
                label: SharedString::default(),
            };
            let to = match place {
                RenamePlace::Sidebar => self.workspaces[d.workspace].place_in_section(d.id, d.target),
                RenamePlace::Strip => d.start + d.target,
            };
            self.move_tab(&tab, d.workspace, to, cx);
            if place == RenamePlace::Sidebar {
                self.adopt_pane(d.id);
            }
        }
        self.motion.target = None;
        cx.notify();
    }

    /// A tab dropped on a sub-workspace of the sidebar, or on the tabs directly in the workspace, goes there. Within
    /// its own list it only changes place.
    pub(super) fn drop_on_sub(&mut self, w: usize, sub: Option<&str>, dragged: &DraggedTab, cx: &mut Context<Self>) {
        if dragged.workspace != w || self.sub_of(dragged.id) == sub {
            return self.drop_on_list(RenamePlace::Sidebar, 0, dragged, cx);
        }
        self.pin_tab(dragged.id);
        self.motion.drag = None;
        self.motion.foreign = None;
        self.motion.target = None;
        self.move_to_sub(dragged.id, sub);
        cx.notify();
    }

    /// 칸 본문에 놓았다. 가운데면 그 칸으로 옮기고, 가장자리면 그쪽에 나눠 끈 탭을 새 칸에 보인다.
    pub(super) fn drop_on_pane(
        &mut self,
        dragged: &DraggedTab,
        pane: usize,
        edge: Option<Edge>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 끌어 옮긴 탭은 계속 둘 탭이다(미리보기 탭이면 고정한다).
        self.pin_tab(dragged.id);
        self.motion.drag = None;
        self.motion.foreign = None;
        self.motion.target = None;
        let w = self.active_workspace;
        if self.find_tab(dragged.id).is_some_and(|(tw, _)| tw == w) {
            self.with_layout(w, |l| l.drop_tab(dragged.id, pane, edge));
            self.focus_active(window, cx);
        }
        cx.notify();
    }

    /// 끌기를 놓은 뗌을 아무도 받지 않았으면, 끄는 동안 고른 놓을 자리(칸 본문)에 놓는다.
    pub(super) fn drop_on_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dragged) = self.motion.over.take() else {
            return;
        };
        let Some((pane, edge)) = self.motion.target else {
            return;
        };
        self.drop_on_pane(&dragged, pane, edge, window, cx);
        cx.stop_active_drag(window);
    }

    /// 그리기 앞에 부른다. 어디에도 놓지 않고 끝난 끌기를 치운다.
    pub(super) fn settle_drag(&mut self, cx: &App) {
        self.motion.reduce.set(cx.reduce_motion());
        if !cx.has_active_drag() {
            self.motion.drag = None;
            self.motion.foreign = None;
            self.motion.target = None;
            self.motion.over = None;
            self.motion.workspace_drop = None;
        }
    }

    /// 칸 본문 위에서 끄는 포인터. 가장자리 30% 안이면 그쪽에 나눌 자리, 아니면(다른 칸 탭일 때) 칸 전체를 보인다.
    pub(super) fn drag_over_pane(
        &mut self,
        pane: usize,
        event: &DragMoveEvent<DraggedTab>,
        cx: &mut Context<Self>,
    ) {
        let dragged = event.drag(cx).clone();
        let (b, p) = (event.bounds, event.event.position);
        let target = if dragged.workspace == self.active_workspace && b.contains(&p) {
            let x = f32::from(p.x - b.left()) / f32::from(b.size.width);
            let y = f32::from(p.y - b.top()) / f32::from(b.size.height);
            let layout = self.layout();
            let from = layout.pane_of(dragged.id);
            // Alone in this pane, it has nothing to be split from and nowhere to move.
            let alone = from == Some(pane) && self.is_alone_in_pane(self.active_workspace, dragged.id);
            match zone_at(x, y) {
                Some(edge) if !alone => Some((pane, Some(edge))),
                None if from != Some(pane) => Some((pane, None)),
                _ => None,
            }
        } else if self.motion.target.is_some_and(|(over, _)| over == pane) {
            None
        } else {
            return;
        };
        if target != self.motion.target {
            self.motion.target = target;
            cx.notify();
        }
        if target.is_some() {
            self.motion.over = Some(dragged);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{starts, target};

    #[test]
    fn prune_forgets_closed_tabs_and_panes() {
        let motion = super::Motion::default();
        let now = std::time::Instant::now();
        motion.slide((0, 1), 0., now);
        motion.slide((2, 7), 0., now);
        motion.width(3);
        motion.width(9);
        motion.prune(&[1].into(), &[3].into());
        assert_eq!(motion.slides.borrow().keys().collect::<Vec<_>>(), [&(0, 1)]);
        assert_eq!(motion.strip_width.borrow().keys().collect::<Vec<_>>(), [&3]);
    }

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
    fn tabs_shrink_to_the_minimum_then_scroll() {
        use super::{TAB_MIN_WIDTH, TabFit, fit_tabs, strip_overflows};
        // Wide: split evenly with the whole name.
        assert_eq!(fit_tabs(800., 4), (200., TabFit::Full));
        assert_eq!(fit_tabs(800., 6).1, TabFit::Full);
        // Narrower: the name truncates.
        assert_eq!(fit_tabs(800., 8), (100., TabFit::Narrow));
        // Never narrower than the minimum; the strip scrolls instead.
        assert_eq!(fit_tabs(800., 16), (TAB_MIN_WIDTH, TabFit::Narrow));
        assert_eq!(fit_tabs(800., 40), (TAB_MIN_WIDTH, TabFit::Narrow));
        assert!(!strip_overflows(800., 9));
        assert!(strip_overflows(800., 10));
        // An unmeasured strip neither collapses tabs nor shows scroll buttons.
        assert_eq!(fit_tabs(0., 0).0, TAB_MIN_WIDTH);
        assert!(!strip_overflows(0., 40));
    }

    #[test]
    fn picks_nearest_edge() {
        use super::{Edge, zone_at};
        let zone = |down, first| Some(Edge { down, first });
        assert_eq!(zone_at(0.9, 0.5), zone(false, false));
        assert_eq!(zone_at(0.1, 0.5), zone(false, true));
        assert_eq!(zone_at(0.5, 0.05), zone(true, true));
        assert_eq!(zone_at(0.6, 0.95), zone(true, false));
        // 가장자리에서 30% 넘게 안쪽이면 가운데(그 칸으로 옮기기)다.
        assert_eq!(zone_at(0.5, 0.5), None);
        assert_eq!(zone_at(0.32, 0.5), None);
        assert_eq!(zone_at(0.28, 0.5), zone(false, true));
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

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;

    use super::super::test_ui::{self, AppWindow};
    use super::{DraggedTab, ListDrag, RenamePlace};
    use crate::pane_tree::Edge;
    use crate::shortcuts::NewTerminal;

    fn three_tabs(cx: &mut TestAppContext, repo: &test_ui::Repo) -> (AppWindow, Vec<usize>) {
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.dispatch(cx, NewTerminal);
        app.dispatch(cx, NewTerminal);
        let ids = app.read(cx, |a, _| a.workspaces[0].tabs.iter().map(|t| t.id).collect());
        (app, ids)
    }

    fn dragged(app: &AppWindow, cx: &mut TestAppContext, id: usize, place: RenamePlace) -> DraggedTab {
        let (index, pane) = app.read(cx, move |a, _| {
            let (w, t) = a.find_tab(id).expect("open");
            (t, a.pane_of(w, t).unwrap_or(0))
        });
        DraggedTab { id, workspace: 0, index, pane, place, label: Default::default() }
    }

    fn order(app: &AppWindow, cx: &mut TestAppContext) -> Vec<usize> {
        app.read(cx, |a, _| a.workspaces[0].tabs.iter().map(|t| t.id).collect())
    }

    #[gpui_kit::test]
    fn dropping_on_a_pane_edge_splits_it(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("motion-edge");
        let (app, ids) = three_tabs(cx, &repo);
        let tab = dragged(&app, cx, ids[0], RenamePlace::Strip);
        let pane = tab.pane;
        app.act(cx, move |a, window, cx| {
            a.drop_on_pane(&tab, pane, Some(Edge { down: false, first: false }), window, cx)
        });
        assert!(app.read(cx, |a, _| a.is_split()));
        let panes = app.read(cx, move |a, _| a.layout().pane_of(ids[0]) != a.layout().pane_of(ids[1]));
        assert!(panes, "the dropped tab has its own pane");
    }

    #[gpui_kit::test]
    fn dropping_in_another_pane_moves_the_tab_there(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("motion-center");
        let (app, ids) = three_tabs(cx, &repo);
        app.dispatch(cx, crate::shortcuts::SplitRight);
        let (moved, target) = app.read(cx, move |a, _| {
            let l = a.layout();
            let other = l.panes().iter().map(|p| p.id).find(|&p| Some(p) != l.pane_of(ids[0]));
            (ids[0], other.expect("two panes"))
        });
        let tab = dragged(&app, cx, moved, RenamePlace::Strip);
        app.act(cx, move |a, window, cx| a.drop_on_pane(&tab, target, None, window, cx));
        assert_eq!(app.read(cx, move |a, _| a.layout().pane_of(moved)), Some(target));
    }

    #[gpui_kit::test]
    fn dropping_in_the_sidebar_list_reorders_where_it_was_shown(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("motion-list");
        let (app, ids) = three_tabs(cx, &repo);
        let tab = dragged(&app, cx, ids[0], RenamePlace::Sidebar);
        let first = ids[0];
        app.act(cx, move |a, _, cx| {
            a.motion.drag = Some(ListDrag {
                id: first,
                workspace: 0,
                place: RenamePlace::Sidebar,
                start: 0,
                from: 0,
                target: 2,
                pos: 0.,
                grab: 0.,
                inside: true,
            });
            a.drop_on_list(RenamePlace::Sidebar, 0, &tab, cx)
        });
        assert_eq!(order(&app, cx), [ids[1], ids[2], ids[0]]);
        assert!(app.read(cx, |a, _| a.motion.drag.is_none()));
    }

    #[gpui_kit::test]
    fn a_drop_outside_the_list_keeps_the_order(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("motion-outside");
        let (app, ids) = three_tabs(cx, &repo);
        let tab = dragged(&app, cx, ids[0], RenamePlace::Sidebar);
        let first = ids[0];
        app.act(cx, move |a, _, cx| {
            a.motion.drag = Some(ListDrag {
                id: first,
                workspace: 0,
                place: RenamePlace::Sidebar,
                start: 0,
                from: 0,
                target: 2,
                pos: 0.,
                grab: 0.,
                inside: false,
            });
            a.drop_on_list(RenamePlace::Sidebar, 0, &tab, cx)
        });
        assert_eq!(order(&app, cx), ids);
    }

    #[gpui_kit::test]
    fn the_remembered_target_takes_an_unclaimed_drop(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("motion-target");
        let (app, ids) = three_tabs(cx, &repo);
        let tab = dragged(&app, cx, ids[2], RenamePlace::Strip);
        let pane = tab.pane;
        app.act(cx, move |a, window, cx| {
            a.motion.over = Some(tab);
            a.motion.target = Some((pane, Some(Edge { down: true, first: true })));
            a.drop_on_target(window, cx);
        });
        assert!(app.read(cx, |a, _| a.is_split()));
        assert!(app.read(cx, |a, _| a.motion.over.is_none() && a.motion.target.is_none()));
    }

    #[gpui_kit::test]
    fn sidebar_rows_grow_with_subagent_rows(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("motion-sizes");
        let (app, _) = three_tabs(cx, &repo);
        let sizes = app.read(cx, |a, _| a.sidebar_sizes(0, None));
        assert_eq!(sizes.len(), 3);
        assert!(sizes.iter().all(|s| *s == sizes[0]), "no subagents: equal rows {sizes:?}");
    }

    const MANY_TABS: usize = 20;

    /// The app with more tabs than fit the strip, once every tab has grown in and the strip has
    /// stopped following the newest one.
    fn many_tabs(cx: &mut TestAppContext, repo: &test_ui::Repo) -> (AppWindow, usize) {
        let app = test_ui::open_app(cx, &[&repo.work]);
        for _ in 1..MANY_TABS {
            app.dispatch(cx, NewTerminal);
        }
        let pane = app.read(cx, |a, _| a.layout().focused);
        test_ui::wait_until(cx, app.window, |cx| {
            app.read(cx, move |a, _| {
                let handle = a.motion.scroll(pane);
                let settled = a.motion.strip_shown.borrow().get(&pane).is_some_and(|f| f.settled);
                settled
                    && (0..MANY_TABS).all(|i| {
                        handle
                            .bounds_for_item(i)
                            .is_some_and(|b| f32::from(b.size.width) >= super::TAB_MIN_WIDTH - 0.5)
                    })
            })
        });
        (app, pane)
    }

    /// The strip's viewport and where tab `local` is on screen (its laid-out bounds moved by the scroll).
    fn tab_bounds(
        app: &AppWindow,
        cx: &mut TestAppContext,
        pane: usize,
        local: usize,
    ) -> (gpui_kit::Bounds<gpui_kit::Pixels>, gpui_kit::Bounds<gpui_kit::Pixels>) {
        app.read(cx, move |a, _| {
            let handle = a.motion.scroll(pane);
            let tab = handle.bounds_for_item(local).expect("tab laid out");
            (handle.bounds(), tab + handle.offset())
        })
    }

    fn is_in_view(app: &AppWindow, cx: &mut TestAppContext, pane: usize, local: usize) -> bool {
        let (view, tab) = tab_bounds(app, cx, pane, local);
        view.left() <= tab.left() + gpui_kit::px(0.5) && tab.right() <= view.right() + gpui_kit::px(0.5)
    }

    fn click(app: &AppWindow, cx: &mut TestAppContext, at: gpui_kit::Point<gpui_kit::Pixels>) {
        use gpui_kit::{AppContext as _, InputEvent as _, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent};
        cx.update_window(app.window, |_, window, cx| {
            let down = MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            };
            window.dispatch_event(down.to_platform_input(), cx);
            let up = MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
            };
            window.dispatch_event(up.to_platform_input(), cx);
        })
        .expect("window is open");
        test_ui::settle(cx, app.window);
    }

    #[gpui_kit::test]
    fn many_tabs_hold_the_minimum_width_and_scroll_with_buttons(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("strip-overflow");
        let (app, pane) = many_tabs(cx, &repo);
        let (overflows, strip) = app.read(cx, move |a, _| {
            (a.motion.strip_overflows(pane, MANY_TABS), a.motion.width(pane).get())
        });
        assert!(overflows, "{MANY_TABS} tabs overflow a {strip}pt strip");
        // The scroll buttons take their room at both ends of the strip.
        let (view, _) = tab_bounds(&app, cx, pane, 0);
        let buttons = strip - f32::from(view.size.width);
        assert!((buttons - 2. * super::super::STRIP_SCROLL_BUTTON).abs() < 1., "{buttons}");
        // The newest tab is shown and scrolled into view; the first is scrolled out.
        assert!(is_in_view(&app, cx, pane, MANY_TABS - 1));
        assert!(!is_in_view(&app, cx, pane, 0));
        // The left button scrolls back toward the start.
        let before = app.read(cx, move |a, _| a.motion.strip_scrolled(pane));
        app.act(cx, move |a, _, _| a.motion.scroll_strip_page(pane, false));
        let after = app.read(cx, move |a, _| a.motion.strip_scrolled(pane));
        assert!(after > before, "{before} -> {after}");
        // Switching to a tab scrolled out of view scrolls it back in.
        app.act(cx, |a, _, _| a.select_tab(0, 0));
        test_ui::settle(cx, app.window);
        assert!(is_in_view(&app, cx, pane, 0));
    }

    #[gpui_kit::test]
    fn a_tab_opened_in_the_background_is_scrolled_into_view_without_being_shown(
        cx: &mut TestAppContext,
    ) {
        let repo = test_ui::Repo::new("strip-background");
        let (app, pane) = many_tabs(cx, &repo);
        app.act(cx, |a, _, _| a.select_tab(0, 0));
        test_ui::settle(cx, app.window);
        assert!(!is_in_view(&app, cx, pane, MANY_TABS - 1));
        app.command(cx, None, &["tab", "new"]).expect("tab new answers");
        test_ui::wait_until(cx, app.window, |cx| {
            app.read(cx, move |a, _| {
                a.motion.strip_shown.borrow().get(&pane).is_some_and(|f| f.settled)
            })
        });
        assert!(is_in_view(&app, cx, pane, MANY_TABS));
        assert_eq!(app.read(cx, |a, _| a.active_tab), 0, "the shown tab stays");
    }

    #[gpui_kit::test]
    fn a_few_tabs_show_no_scroll_buttons(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("strip-fits");
        let (app, _) = three_tabs(cx, &repo);
        let pane = app.read(cx, |a, _| a.layout().focused);
        let (overflows, strip) =
            app.read(cx, move |a, _| (a.motion.strip_overflows(pane, 3), a.motion.width(pane).get()));
        assert!(!overflows);
        let (view, _) = tab_bounds(&app, cx, pane, 0);
        assert!((strip - f32::from(view.size.width)).abs() < 1., "no buttons take room");
    }

    #[gpui_kit::test]
    fn a_narrow_tab_has_its_close_button_at_the_right_edge(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("strip-close");
        let (app, pane) = many_tabs(cx, &repo);
        let last = MANY_TABS - 1;
        let (_, tab) = tab_bounds(&app, cx, pane, last);
        let middle_y = tab.center().y;
        // The middle of a narrow tab is not the close button: clicking it keeps the tab.
        click(&app, cx, gpui_kit::point(tab.center().x, middle_y));
        assert_eq!(app.read(cx, |a, _| a.workspaces[0].tabs.len()), MANY_TABS);
        // The shown tab's close button sits 6pt in from its right edge (20pt wide).
        click(&app, cx, gpui_kit::point(tab.right() - gpui_kit::px(16.), middle_y));
        assert_eq!(app.read(cx, |a, _| a.workspaces[0].tabs.len()), MANY_TABS - 1);
    }
}
