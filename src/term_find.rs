//! 터미널 안 찾기. 터미널 위 오른쪽에 찾기 줄을 띄우고 스크롤백까지 찾는다.
//!
//! 터미널 엔진은 화면에 보이는 줄만 내주므로, 찾기를 열 때 맨 위부터 한 화면씩
//! 넘기며 줄을 모으고 원래 자리로 돌아온다. 찾은 곳은 글자 칸 위에 색을 덮어 보인다.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

use gpui_cn::terminal::frame::{TerminalFrame, TerminalRow};
use gpui_cn::terminal::input::ScrollRequest;

use super::*;
use crate::i18n::tr;
use crate::shortcuts::{FindInTerminal, FindNext, FindPrevious, ToggleFindCase};

/// 찾은 곳 하나. 줄 바꿈으로 이어진 줄에 걸치면 줄마다 한 조각.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// (스크롤백 맨 위에서 센 줄, 시작 칸, 끝 칸(제외)).
    pub parts: Vec<(usize, u16, u16)>,
}

impl Hit {
    fn row(&self) -> usize {
        self.parts[0].0
    }
}

pub struct TermFind {
    /// 찾기 줄을 띄운 탭.
    pub tab: usize,
    terminal: Entity<TerminalState>,
    pub input: Entity<InputState>,
    case: bool,
    rows: Vec<Arc<TerminalRow>>,
    hits: Vec<Hit>,
    current: Option<usize>,
    /// 줄을 모으는 중이면 그 일과 모으기 전 자리. 찾기를 닫으면 멈추고 자리로 돌아간다.
    scan: Option<(Task<()>, Origin)>,
    /// 글자 칸 크기와 격자 둘레 여백.
    cell: Size<Pixels>,
    inset: Pixels,
}

/// 줄들에서 `needle`을 찾는다. 줄 바꿈으로 이어진 줄은 한 줄로 본다.
pub fn find_hits(rows: &[Arc<TerminalRow>], needle: &str, case: bool) -> Vec<Hit> {
    let fold = |c: char| {
        if case {
            c
        } else {
            c.to_lowercase().next().unwrap_or(c)
        }
    };
    let needle: Vec<char> = needle.chars().map(fold).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    // (글자, 줄, 칸, 넓이)
    let mut line: Vec<(char, usize, u16, u16)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        for cell in row.cells.iter().filter(|c| !c.spacer) {
            let text = row.text.get(cell.text.clone()).unwrap_or_default();
            for ch in text.chars() {
                line.push((fold(ch), index, cell.column, u16::from(cell.width.max(1))));
            }
        }
        if row.soft_wrapped && index + 1 < rows.len() {
            continue;
        }
        let mut start = 0;
        while start + needle.len() <= line.len() {
            let window = &line[start..start + needle.len()];
            if window.iter().map(|c| c.0).eq(needle.iter().copied()) {
                let mut parts: Vec<(usize, u16, u16)> = Vec::new();
                for &(_, row, column, width) in window {
                    match parts.last_mut() {
                        Some(part) if part.0 == row => part.2 = part.2.max(column + width),
                        _ => parts.push((row, column, column + width)),
                    }
                }
                hits.push(Hit { parts });
                start += needle.len();
            } else {
                start += 1;
            }
        }
        line.clear();
    }
    hits
}

/// The hit nearest above the bottom of the viewed screen, else the last one.
fn nearest_hit(hits: &[Hit], bottom: usize) -> Option<usize> {
    hits.iter()
        .rposition(|h| h.row() < bottom)
        .or_else(|| hits.len().checked_sub(1))
}

/// The hit `step` away from `current`, wrapping around. The first one when none is picked.
fn step_hit(current: Option<usize>, step: isize, count: usize) -> Option<usize> {
    let count = isize::try_from(count).ok().filter(|&c| c > 0)?;
    Some(current.map_or(0, |c| (c as isize + step).rem_euclid(count) as usize))
}

/// Lines to scroll so `row` sits mid-screen, or `None` when it is already on screen.
fn reveal_lines(row: usize, offset: usize, viewport_rows: usize) -> Option<isize> {
    if offset <= row && row < offset + viewport_rows {
        return None;
    }
    Some(row as isize - offset as isize - viewport_rows as isize / 2)
}

/// The count next to the find field: searching, nothing typed, no match, or `current/total`.
fn count_label(searching: bool, needle_empty: bool, current: Option<usize>, total: usize) -> String {
    if searching {
        tr("term.find.searching").to_owned()
    } else if needle_empty {
        String::new()
    } else if total == 0 {
        tr("term.find.none").to_owned()
    } else {
        format!("{}/{}", current.map_or(0, |c| c + 1), total)
    }
}

/// The turn to read a terminal. `tail` and `screen` move its view and put it back, so they go one at a time:
/// a second reader would take the place the first one is at for the user's and leave the view there, and from
/// then on the tab would read as an old screen.
fn turn(terminal: &Entity<TerminalState>) -> Arc<smol::lock::Mutex<()>> {
    type Turns = HashMap<EntityId, Weak<smol::lock::Mutex<()>>>;
    thread_local! {
        static TURNS: RefCell<Turns> = RefCell::default();
    }
    TURNS.with_borrow_mut(|turns| {
        turns.retain(|_, turn| turn.strong_count() > 0);
        let turn = turns.get(&terminal.entity_id()).and_then(Weak::upgrade).unwrap_or_default();
        turns.insert(terminal.entity_id(), Arc::downgrade(&turn));
        turn
    })
}

/// A terminal keeps an old frame while nothing draws it, as when another window covers cozzle's. This makes it publish
/// a fresh one.
fn refresh(state: &mut TerminalState, cx: &mut Context<TerminalState>) {
    state.set_visible(false, cx);
    state.set_visible(true, cx);
}

/// Waits for a frame that is `ready`, or gives the last one when that takes too long. With `nudge` also a terminal
/// that nothing draws publishes frames meanwhile.
async fn wait_frame(
    terminal: &Entity<TerminalState>,
    nudge: bool,
    cx: &mut AsyncApp,
    ready: impl Fn(&TerminalFrame) -> bool,
) -> Arc<TerminalFrame> {
    for _ in 0..50 {
        let frame = terminal.read_with(cx, |s, _| s.frame().clone());
        if ready(&frame) {
            return frame;
        }
        if nudge {
            terminal.update(cx, refresh);
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    terminal.read_with(cx, |s, _| s.frame().clone())
}

/// Collects the lines from `from` on (the ones before stay empty), one screen after another, and goes back to
/// where the view was. Only the lines there are at the start: a program that keeps printing would never let it
/// end. `nudge` as in `wait_frame`.
async fn scan(
    terminal: &Entity<TerminalState>,
    origin: Origin,
    from: usize,
    nudge: bool,
    cx: &mut AsyncApp,
) -> Vec<Arc<TerminalRow>> {
    let scroll = |request, cx: &mut AsyncApp| terminal.update(cx, |s, cx| s.scroll(request, cx));
    let total = terminal.read_with(cx, |s, _| s.frame().scroll.total_rows);
    let blank = Arc::new(TerminalRow::default());
    let mut rows = vec![blank; total];
    scroll(ScrollRequest::Top, cx);
    let mut frame = wait_frame(terminal, nudge, cx, |f| f.scroll.offset == 0).await;
    if from > 0 {
        scroll(ScrollRequest::Lines(from as isize), cx);
        frame = wait_frame(terminal, nudge, cx, |f| {
            f.scroll.offset > 0 || f.scroll.at_bottom()
        })
        .await;
    }
    // More screens than that are needed only while old lines drop out at the top.
    let screens = total.saturating_sub(from) / frame.scroll.viewport_rows.max(1) + 2;
    for _ in 0..screens {
        for (i, row) in frame.rows.iter().enumerate() {
            if let Some(slot) = rows.get_mut(frame.scroll.offset + i) {
                *slot = row.clone();
            }
        }
        if frame.scroll.at_bottom() || frame.scroll.offset + frame.scroll.viewport_rows >= total {
            break;
        }
        let before = frame.scroll.offset;
        scroll(
            ScrollRequest::Lines(frame.scroll.viewport_rows as isize),
            cx,
        );
        frame = wait_frame(terminal, nudge, cx, |f| f.scroll.offset != before).await;
        if frame.scroll.offset == before {
            break;
        }
    }
    // The find bar picks the hit nearest to that screen.
    put_back(terminal, origin, nudge, cx).await;
    rows
}

/// Puts the view back to `origin` and waits until it is there. That takes two requests, and the engine can show the
/// top between them: a read that starts then would take the top for the place where the user left the tab.
async fn put_back(terminal: &Entity<TerminalState>, origin: Origin, nudge: bool, cx: &mut AsyncApp) {
    terminal.update(cx, |s, cx| origin.restore(s, cx));
    wait_frame(terminal, nudge, cx, |f| match origin {
        Origin::Bottom => f.scroll.at_bottom(),
        Origin::Offset(offset) => f.scroll.offset == offset,
    })
    .await;
}

/// The last `lines` lines of the scrollback, without trailing spaces and the empty rows below the output.
/// Taken before an update restart, too.
pub(super) async fn tail(
    terminal: &Entity<TerminalState>,
    lines: usize,
    cx: &mut AsyncApp,
) -> Vec<String> {
    let turn = turn(terminal);
    let _turn = turn.lock().await;
    // The frame may be an old one, so start from a fresh one.
    let revision = terminal.read_with(cx, |s, _| s.frame().revision);
    wait_frame(terminal, true, cx, |f| f.revision != revision).await;
    let (origin, scroll) = terminal.read_with(cx, |s, _| (Origin::of(s), s.frame().scroll));
    // The empty rows under the output lie on the last screen: read one screen more, then drop them.
    let from = scroll.total_rows.saturating_sub(lines + scroll.viewport_rows);
    let rows = scan(terminal, origin, from, true, cx).await;
    last_lines(&rows[from.min(rows.len())..], lines)
}

/// The text of the screen after `wait`. A tab out of view (`is_hidden`) is read at its end, also when the user
/// left it scrolled up: nobody sees its view move, and new output comes in only there.
pub(super) async fn screen(
    terminal: &Entity<TerminalState>,
    is_hidden: bool,
    wait: Duration,
    cx: &mut AsyncApp,
) -> String {
    let turn = turn(terminal);
    let _turn = turn.lock().await;
    terminal.update(cx, refresh);
    cx.background_executor().timer(wait).await;
    let (origin, text) = terminal.read_with(cx, |s, _| (Origin::of(s), s.frame().text()));
    if !is_hidden || matches!(origin, Origin::Bottom) {
        return text;
    }
    terminal.update(cx, |s, cx| s.scroll(ScrollRequest::Bottom, cx));
    let text = wait_frame(terminal, true, cx, |f| f.scroll.at_bottom()).await.text();
    put_back(terminal, origin, true, cx).await;
    text
}

/// What the end of a terminal says (`end_screen`).
pub(super) enum End {
    Text(String),
    /// The user looks at older lines there, and reading the end would move their view.
    ScrolledUp,
    /// The terminal gave no new frame in time, so nobody knows what is on it now.
    Unknown,
}

/// The last screen of a terminal as it is now. Unlike `screen`, never an old frame or a place the user scrolled to.
pub(super) async fn end_screen(terminal: &Entity<TerminalState>, is_hidden: bool, cx: &mut AsyncApp) -> End {
    let turn = turn(terminal);
    let _turn = turn.lock().await;
    let revision = terminal.read_with(cx, |s, _| s.frame().revision);
    let frame = wait_frame(terminal, true, cx, |f| f.revision != revision).await;
    if frame.revision == revision {
        return End::Unknown;
    }
    if frame.scroll.at_bottom() {
        return End::Text(frame.text());
    }
    if !is_hidden {
        return End::ScrolledUp;
    }
    let origin = Origin::Offset(frame.scroll.offset);
    terminal.update(cx, |s, cx| s.scroll(ScrollRequest::Bottom, cx));
    let frame = wait_frame(terminal, true, cx, |f| f.scroll.at_bottom()).await;
    put_back(terminal, origin, true, cx).await;
    if frame.scroll.at_bottom() { End::Text(frame.text()) } else { End::Unknown }
}

/// The end of a terminal the user looks at, in a frame newer than this call: the first one that is `ready`, or the
/// last one when none is in time. None: no new frame at all.
pub(super) async fn end_frame(
    terminal: &Entity<TerminalState>,
    cx: &mut AsyncApp,
    ready: impl Fn(&TerminalFrame) -> bool,
) -> Option<Arc<TerminalFrame>> {
    let turn = turn(terminal);
    let _turn = turn.lock().await;
    let revision = terminal.read_with(cx, |s, _| s.frame().revision);
    terminal.update(cx, |s, cx| s.scroll(ScrollRequest::Bottom, cx));
    let is_new = |f: &TerminalFrame| f.revision != revision && f.scroll.at_bottom();
    let frame = wait_frame(terminal, true, cx, |f| is_new(f) && ready(f)).await;
    is_new(&frame).then_some(frame)
}

/// The last `lines` of `rows` once trailing spaces and the empty rows at the end are gone.
fn last_lines(rows: &[Arc<TerminalRow>], lines: usize) -> Vec<String> {
    let mut text: Vec<String> = rows.iter().map(|row| row.text.trim_end().to_owned()).collect();
    while text.last().is_some_and(String::is_empty) {
        text.pop();
    }
    text.split_off(text.len().saturating_sub(lines))
}

/// 모으기 전에 보던 자리.
#[derive(Clone, Copy)]
enum Origin {
    Bottom,
    Offset(usize),
}

impl Origin {
    fn of(state: &TerminalState) -> Self {
        let scroll = state.frame().scroll;
        if scroll.at_bottom() {
            Origin::Bottom
        } else {
            Origin::Offset(scroll.offset)
        }
    }

    fn restore(self, state: &mut TerminalState, cx: &mut Context<TerminalState>) {
        match self {
            Origin::Bottom => state.scroll(ScrollRequest::Bottom, cx),
            Origin::Offset(offset) => {
                state.scroll(ScrollRequest::Top, cx);
                state.scroll(ScrollRequest::Lines(offset as isize), cx);
            }
        }
    }
}

impl CozzleApp {
    /// 터미널 칸에 찾기 동작과 찾기 줄·강조를 붙인다.
    pub(super) fn with_find(
        &self,
        body: Div,
        tab: usize,
        terminal: &Entity<TerminalState>,
        cx: &Context<Self>,
    ) -> Div {
        let open = terminal.clone();
        let body = body
            .on_action(cx.listener(move |this, _: &FindInTerminal, window, cx| {
                this.open_find(tab, &open, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FindNext, window, cx| this.step_find(1, window, cx)))
            .on_action(
                cx.listener(|this, _: &FindPrevious, window, cx| this.step_find(-1, window, cx)),
            )
            .on_action(cx.listener(|this, _: &ToggleFindCase, window, cx| {
                this.toggle_find_case(window, cx)
            }));
        let Some(find) = self.find.as_ref().filter(|f| f.tab == tab) else {
            return body;
        };
        body.child(self.find_marks(find, cx))
            .child(self.find_bar(find, cx))
    }

    pub(super) fn open_find(
        &mut self,
        tab: usize,
        terminal: &Entity<TerminalState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.find.as_ref().is_none_or(|f| f.tab != tab) {
            let input =
                cx.new(|cx| InputState::new(window, cx).placeholder(tr("term.find.placeholder")));
            cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
                InputEvent::Change => this.run_find(window, cx),
                InputEvent::PressEnter { shift, .. } => {
                    this.step_find(if *shift { -1 } else { 1 }, window, cx)
                }
                _ => {}
            })
            .detach();
            self.find = Some(TermFind {
                tab,
                terminal: terminal.clone(),
                input,
                case: false,
                rows: Vec::new(),
                hits: Vec::new(),
                current: None,
                scan: None,
                cell: Size::default(),
                inset: px(0.),
            });
        }
        let Some(find) = &self.find else {
            return;
        };
        let input = find.input.clone();
        input.update(cx, |input, cx| input.select_all(window, cx));
        input.read(cx).focus_handle(cx).focus(window, cx);
        self.scan_find(window, cx);
    }

    /// 스크롤백을 다시 모은 뒤 찾는다.
    fn scan_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_mut() else {
            return;
        };
        if find.scan.is_some() {
            return;
        }
        let terminal = find.terminal.clone();
        let origin = Origin::of(terminal.read(cx));
        let task = cx.spawn_in(window, async move |this, cx| {
            let rows = scan(&terminal, origin, 0, false, cx).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(find) = this.find.as_mut() {
                    find.rows = rows;
                    find.scan = None;
                    this.run_find(window, cx);
                }
            });
        });
        find.scan = Some((task, origin));
        cx.notify();
    }

    /// 모아 둔 줄에서 다시 찾고, 보던 화면에서 가장 가까운 곳을 고른다.
    fn run_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_mut() else {
            return;
        };
        let needle = find.input.read(cx).value().to_string();
        find.hits = find_hits(&find.rows, &needle, find.case);
        let state = find.terminal.read(cx);
        let appearance = state
            .appearance()
            .clone()
            .with_font_size(state.font_size(cx));
        let bottom = {
            let scroll = state.frame().scroll;
            scroll.offset + scroll.viewport_rows
        };
        (find.cell, find.inset) = appearance.measure(window, cx);
        find.current = nearest_hit(&find.hits, bottom);
        self.reveal_find(cx);
        cx.notify();
    }

    fn step_find(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_mut() else {
            return;
        };
        // 찾기를 연 뒤 늘어난 출력이 있으면 다시 모은다.
        let total = find.terminal.read(cx).frame().scroll.total_rows;
        if total != find.rows.len() && find.scan.is_none() {
            return self.scan_find(window, cx);
        }
        let Some(next) = step_hit(find.current, step, find.hits.len()) else {
            return;
        };
        find.current = Some(next);
        self.reveal_find(cx);
        cx.notify();
    }

    fn toggle_find_case(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = self.find.as_mut() {
            find.case = !find.case;
            self.run_find(window, cx);
        }
    }

    /// 고른 곳이 화면 밖이면 그 줄이 가운데 오게 스크롤한다.
    fn reveal_find(&mut self, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_ref() else {
            return;
        };
        let Some(hit) = find.current.and_then(|c| find.hits.get(c)) else {
            return;
        };
        let scroll = find.terminal.read(cx).frame().scroll;
        let Some(lines) = reveal_lines(hit.row(), scroll.offset, scroll.viewport_rows) else {
            return;
        };
        find.terminal
            .update(cx, |s, cx| s.scroll(ScrollRequest::Lines(lines), cx));
    }

    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = self.find.take() {
            if let Some((_, origin)) = find.scan {
                find.terminal.update(cx, |s, cx| origin.restore(s, cx));
            }
            find.terminal
                .read(cx)
                .focus_handle()
                .clone()
                .focus(window, cx);
        }
        cx.notify();
    }

    /// 보이는 줄의 찾은 곳에 색을 덮는다. 고른 곳은 더 진하게.
    fn find_marks(&self, find: &TermFind, cx: &Context<Self>) -> Div {
        let scroll = find.terminal.read(cx).frame().scroll;
        let visible = scroll.offset..scroll.offset + scroll.viewport_rows;
        let (cell, inset) = (find.cell, find.inset);
        let marks = find.hits.iter().enumerate().flat_map(|(i, hit)| {
            let current = find.current == Some(i);
            hit.parts
                .iter()
                .filter(|part| visible.contains(&part.0))
                .map(move |&(row, start, end)| {
                    div()
                        .absolute()
                        .left(inset + cell.width * f32::from(start))
                        .top(inset + cell.height * (row - scroll.offset) as f32)
                        .w(cell.width * f32::from(end - start))
                        .h(cell.height)
                        .rounded(px(2.))
                        .bg(if current {
                            rgba(0xFF9F0A99)
                        } else {
                            rgba(0xFFD60A55)
                        })
                })
                .collect::<Vec<_>>()
        });
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .children(marks)
    }

    fn find_bar(&self, find: &TermFind, cx: &Context<Self>) -> impl IntoElement {
        let needle_empty = find.input.read(cx).value().is_empty();
        let count = count_label(find.scan.is_some(), needle_empty, find.current, find.hits.len());
        let button = |id: &'static str, name: &'static str, on: bool| {
            div()
                .id(id)
                .size(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .when(on, |d| d.bg(theme::accent()))
                .hover(|d| d.bg(theme::selection()))
                .child(icon(
                    name,
                    14.,
                    if on {
                        theme::text()
                    } else {
                        theme::text_secondary()
                    },
                ))
        };
        div()
            .id("terminal-find")
            .key_context("TerminalFind")
            // macOS는 메뉴 막대가 ⇧⌘G를 키 바인딩보다 먼저 소스 제어로 보낸다.
            // 찾기 줄에서는 그것을 이전 찾기로 받는다.
            .capture_action(cx.listener(|this, _: &ShowSourceControl, window, cx| {
                cx.stop_propagation();
                this.step_find(-1, window, cx);
            }))
            .absolute()
            .top(px(6.))
            .right(px(14.))
            .w(px(340.))
            .p(px(4.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(8.))
            .bg(theme::sidebar())
            .border_1()
            .border_color(theme::border())
            .shadow_lg()
            .text_size(px(12.))
            // 입력 칸이 Esc를 그냥 넘기므로 여기서 먼저 받아 닫는다.
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.close_find(window, cx);
                }
            }))
            .child(div().flex_1().min_w(px(0.)).child(Input::new(&find.input)))
            .child(
                div()
                    .min_w(px(44.))
                    .flex()
                    .justify_center()
                    .text_color(theme::text_muted())
                    .child(count),
            )
            .child(
                button("find-case", "case-sensitive", find.case)
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_find_case(window, cx))),
            )
            .child(
                button("find-prev", "chevron-up", false)
                    .on_click(cx.listener(|this, _, window, cx| this.step_find(-1, window, cx))),
            )
            .child(
                button("find-next", "chevron-down", false)
                    .on_click(cx.listener(|this, _, window, cx| this.step_find(1, window, cx))),
            )
            .child(
                button("find-close", "x", false)
                    .on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx))),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{Hit, count_label, find_hits, nearest_hit, reveal_lines, step_hit};
    use gpui_cn::terminal::frame::{CellSpan, TerminalRow};

    /// 글자 하나가 칸 하나인 줄. `wide`의 글자는 두 칸을 쓴다.
    fn row(text: &str, wrapped: bool) -> Arc<TerminalRow> {
        let mut row = TerminalRow::default();
        let mut cells = Vec::new();
        let mut column = 0;
        for (at, ch) in text.char_indices() {
            let width = if ch.is_ascii() { 1 } else { 2 };
            let mut cell = CellSpan::default();
            cell.text = at..at + ch.len_utf8();
            cell.column = column;
            cell.width = width;
            cells.push(cell);
            if width == 2 {
                let mut spacer = CellSpan::default();
                spacer.column = column + 1;
                spacer.spacer = true;
                cells.push(spacer);
            }
            column += u16::from(width);
        }
        row.text = text.into();
        row.cells = cells.into();
        row.soft_wrapped = wrapped;
        Arc::new(row)
    }

    fn hits(rows: &[usize]) -> Vec<Hit> {
        rows.iter().map(|&r| Hit { parts: vec![(r, 0, 1)] }).collect()
    }

    #[test]
    fn picks_the_hit_nearest_above_the_screen_bottom() {
        let hits = hits(&[2, 10, 30]);
        assert_eq!(nearest_hit(&hits, 20), Some(1));
        assert_eq!(nearest_hit(&hits, 11), Some(1));
        assert_eq!(nearest_hit(&hits, 10), Some(0));
        // Every hit is below the screen: the last one.
        assert_eq!(nearest_hit(&hits, 1), Some(2));
        assert_eq!(nearest_hit(&[], 5), None);
    }

    #[test]
    fn stepping_wraps_both_ways() {
        assert_eq!(step_hit(Some(2), 1, 3), Some(0));
        assert_eq!(step_hit(Some(0), -1, 3), Some(2));
        assert_eq!(step_hit(Some(1), 1, 3), Some(2));
        assert_eq!(step_hit(None, -1, 3), Some(0));
        assert_eq!(step_hit(Some(0), 1, 0), None);
    }

    #[test]
    fn reveals_only_rows_off_screen_and_centers_them() {
        // Screen shows rows 100..124.
        assert_eq!(reveal_lines(100, 100, 24), None);
        assert_eq!(reveal_lines(123, 100, 24), None);
        assert_eq!(reveal_lines(124, 100, 24), Some(12));
        assert_eq!(reveal_lines(40, 100, 24), Some(-72));
    }

    #[test]
    fn count_shows_search_state() {
        use crate::i18n::tr;
        assert_eq!(count_label(true, false, Some(0), 3), tr("term.find.searching"));
        assert_eq!(count_label(false, true, None, 0), "");
        assert_eq!(count_label(false, false, None, 0), tr("term.find.none"));
        assert_eq!(count_label(false, false, Some(1), 3), "2/3");
        assert_eq!(count_label(false, false, None, 3), "0/3");
    }

    #[test]
    fn finds_across_rows_cases_and_wide_characters() {
        let rows = [
            row("Error: one", false),
            row("an err", true),
            row("or here 오류 err", false),
        ];
        let hits = find_hits(&rows, "error", false);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].parts, vec![(0, 0, 5)]);
        // 줄 바꿈으로 이어진 줄에 걸친 곳은 두 조각.
        assert_eq!(hits[1].parts, vec![(1, 3, 6), (2, 0, 2)]);
        assert_eq!(find_hits(&rows, "error", true).len(), 1);
        // 넓은 글자 뒤의 칸 번호.
        assert_eq!(find_hits(&rows, "류 e", false)[0].parts, vec![(2, 10, 14)]);
        assert!(find_hits(&rows, "", false).is_empty());
    }
}

#[cfg(test)]
mod ui_tests {
    use std::time::{Duration, Instant};

    use gpui_cn::terminal::input::ScrollRequest;
    use gpui_cn::terminal::{Engine, EngineOptions, TerminalConfig, TerminalState};
    use gpui_kit::{AppContext as _, Entity, TestAppContext};

    use super::super::test_ui::{self, AppWindow, shell_says, wait_until};
    use crate::shortcuts::{FindInTerminal, FindNext, ToggleFindCase};

    /// A terminal that printed `text`, with the find bar open on `needle`.
    fn find(cx: &mut TestAppContext, repo: &test_ui::Repo, text: &str, needle: &str) -> AppWindow {
        let app = test_ui::open_app(cx, &[&repo.work]);
        let id = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.started(cx, id);
        shell_says(id, text);
        let first = text.split("\r\n").next().unwrap_or_default().to_owned();
        wait_until(cx, app.window, |cx| {
            app.read(cx, |a, cx| {
                let terminal = a.workspaces[0].tabs[0].terminal.as_ref().expect("started");
                terminal.read(cx).frame().rows.iter().any(|r| r.text.contains(first.as_str()))
            })
        });
        app.act(cx, |a, window, cx| a.focus_active(window, cx));
        app.dispatch(cx, FindInTerminal);
        let needle = needle.to_owned();
        app.act(cx, move |a, window, cx| {
            let input = a.find.as_ref().expect("the find bar is open").input.clone();
            input.update(cx, |s, cx| s.set_value(needle, window, cx));
            a.run_find(window, cx);
        });
        wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.find.as_ref().is_some_and(|f| f.scan.is_none())));
        app
    }

    fn hits(app: &AppWindow, cx: &mut TestAppContext) -> (usize, Option<usize>) {
        app.read(cx, |a, _| {
            let f = a.find.as_ref().expect("open");
            (f.hits.len(), f.current)
        })
    }

    #[gpui_kit::test]
    fn finds_every_hit_in_the_output(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("tfind-hits");
        let app = find(cx, &repo, "alpha one\r\nbeta\r\nAlpha two\r\n", "alpha");
        assert_eq!(hits(&app, cx).0, 2, "case is ignored by default");
    }

    #[gpui_kit::test]
    fn the_case_switch_narrows_the_hits(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("tfind-case");
        let app = find(cx, &repo, "alpha one\r\nAlpha two\r\n", "Alpha");
        app.dispatch(cx, ToggleFindCase);
        assert_eq!(hits(&app, cx).0, 1);
    }

    #[gpui_kit::test]
    fn find_next_moves_to_the_next_hit_and_wraps(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("tfind-next");
        let app = find(cx, &repo, "x\r\nx\r\n", "x");
        let (_, start) = hits(&app, cx);
        let start = start.expect("a hit is picked");
        app.dispatch(cx, FindNext);
        assert_eq!(hits(&app, cx).1, Some((start + 1) % 2));
        app.dispatch(cx, FindNext);
        assert_eq!(hits(&app, cx).1, Some(start));
    }

    #[gpui_kit::test]
    fn closing_the_find_bar_gives_the_keys_back(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("tfind-close");
        let app = find(cx, &repo, "x\r\n", "x");
        app.act(cx, |a, window, cx| a.close_find(window, cx));
        assert!(app.read(cx, |a, _| a.find.is_none()));
        let focused = app.act(cx, |a, window, cx| {
            let terminal = a.workspaces[0].tabs[0].terminal.clone().expect("started");
            terminal.read(cx).focus_handle().is_focused(window)
        });
        assert!(focused);
    }

    const LINES: usize = 300;
    /// Where the user left the terminals below.
    const PLACE: usize = 50;

    fn all_lines() -> Vec<String> {
        (0..LINES).map(|n| format!("line {n}")).collect()
    }

    /// A terminal that nothing draws, as while another window covers cozzle's. `id` is no tab.
    fn undrawn(app: &AppWindow, cx: &mut TestAppContext, id: usize) -> Entity<TerminalState> {
        let engine = Engine::new(test_ui::FakePty(id), EngineOptions::default());
        let terminal = app.act(cx, |_, window, cx| {
            cx.new(|cx| TerminalState::new(engine, TerminalConfig::default(), window, cx))
        });
        shell_says(id, &(all_lines().join("\r\n") + "\r\n"));
        for request in [ScrollRequest::Top, ScrollRequest::Lines(PLACE as isize)] {
            terminal.update(cx, |s, cx| s.scroll(request, cx));
        }
        wait_until(cx, app.window, |cx| {
            terminal.update(cx, super::refresh);
            terminal.read_with(cx, |s, _| s.frame().scroll.offset) == PLACE
        });
        terminal
    }

    /// The screen and then every line, as `tab read --scrollback` reads a tab out of view.
    fn read(
        app: &AppWindow,
        cx: &mut TestAppContext,
        terminal: &Entity<TerminalState>,
    ) -> smol::channel::Receiver<(String, Vec<String>)> {
        let (tx, rx) = smol::channel::unbounded();
        let terminal = terminal.clone();
        app.act(cx, |_, _, cx| {
            cx.spawn(async move |_, cx| {
                let screen = super::screen(&terminal, true, Duration::from_millis(50), cx).await;
                let lines = super::tail(&terminal, LINES, cx).await;
                tx.try_send((screen, lines)).ok();
            })
            .detach();
        });
        rx
    }

    /// Waits for a `read` while the engine is busy: it takes one request a step, and gets those of two reads at once.
    fn answer(
        cx: &mut TestAppContext,
        id: usize,
        read: &smol::channel::Receiver<(String, Vec<String>)>,
    ) -> (String, Vec<String>) {
        let start = Instant::now();
        loop {
            test_ui::while_busy(id, || cx.executor().advance_clock(Duration::from_millis(50)));
            cx.run_until_parked();
            if let Ok(answer) = read.try_recv() {
                return answer;
            }
            assert!(start.elapsed() < test_ui::LIMIT, "the read ends");
        }
    }

    #[gpui_kit::test]
    fn a_read_gets_the_end_and_goes_back_to_where_the_user_was(cx: &mut TestAppContext) {
        const ID: usize = 1_000_001;
        let repo = test_ui::Repo::new("tfind-place");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let terminal = undrawn(&app, cx, ID);
        let read = read(&app, cx, &terminal);
        let (screen, lines) = answer(cx, ID, &read);
        assert!(screen.trim_end().ends_with("line 299"), "{screen}");
        assert_eq!(lines, all_lines());
        assert_eq!(terminal.read_with(cx, |s, _| s.frame().scroll.offset), PLACE);
    }

    #[gpui_kit::test]
    fn reads_at_the_same_time_do_not_move_the_view_under_each_other(cx: &mut TestAppContext) {
        const ID: usize = 1_000_002;
        let repo = test_ui::Repo::new("tfind-twice");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let terminal = undrawn(&app, cx, ID);
        let reads = [read(&app, cx, &terminal), read(&app, cx, &terminal)];
        for read in &reads {
            assert_eq!(answer(cx, ID, read).1, all_lines());
        }
    }
}
