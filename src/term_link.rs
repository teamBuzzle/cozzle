//! 터미널 안 웹 주소. ⌘ 없이 누르면 열 곳을 고르는 메뉴를 띄우고, ⌘클릭이면 바로 기본 브라우저로 연다.
//!
//! 보이는 줄에서 주소를 찾아 그 칸 위에 투명한 판을 덮는다. 판은 손가락 커서·밑줄을 보이고
//! 누름을 먼저 받지만 막지는 않아서, 커서 옮기기·끌어 선택은 터미널이 그대로 한다.
//! 프로그램이 마우스를 쓰는 동안(Claude Code·vim)도 덮고, 주소 위 누름은 막는다. 넘기면 프로그램이
//! 받은 누름으로 링크를 스스로 열어 버려 메뉴가 뜨지 않는다.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_cn::terminal::frame::TerminalRow;

use super::*;
use crate::i18n::tr;

/// 주소로 보는 가장 긴 길이. 이상한 출력이 끝없는 주소를 만들지 않게 한다.
const MAX_URL: usize = 2048;
/// 누른 자리에서 이만큼 안 움직이고 떼야 클릭으로 본다(끌어 선택과 가르기).
const CLICK_SLOP: f32 = 4.;

/// 찾은 주소 하나. 줄 바꿈으로 이어진 줄에 걸치면 줄마다 한 조각.
#[derive(Clone, Debug, PartialEq)]
pub struct UrlLink {
    pub url: String,
    /// (보이는 줄, 시작 칸, 끝 칸(제외)).
    pub parts: Vec<(usize, u16, u16)>,
}

/// 글자 칸 크기와 격자 둘레 여백.
type Measured = (Size<Pixels>, Pixels);
/// 한 글자: (글자, 줄, 칸, 넓이, 하이퍼링크).
pub(super) type Glyph = (char, usize, u16, u16, Option<Arc<str>>);

#[derive(Default)]
pub struct TermLinks {
    /// 터미널마다 지난 그리기에서 잰 글자 칸 크기와 격자 둘레 여백.
    /// ponytail: 닫힌 터미널 값도 남는다(터미널당 몇 바이트), 많아지면 탭 닫을 때 지운다.
    cells: Rc<RefCell<HashMap<EntityId, Measured>>>,
    /// 터미널마다 지난 그리기에서 본 터미널 칸의 창 안 왼쪽 위.
    origins: Rc<RefCell<HashMap<EntityId, Point<Pixels>>>>,
    /// ⌘ 없이 누른 주소와 누른 자리. 떼는 곳이 같으면 메뉴를 띄운다.
    press: Option<(String, Point<Pixels>)>,
    /// 우클릭 처리가 스스로 만든 누름을 터미널에 넘기는 중. 이때는 가로채지 않는다.
    pub(super) forwarding: Rc<Cell<bool>>,
    /// 터미널 프로그램이 `$BROWSER`로 마지막에 연 주소와 그때.
    program_link: Option<(String, Instant)>,
    /// The picture of the image path under the pointer.
    pub(super) images: term_image::TermImages,
}

/// 프로그램이 같은 주소를 이만큼 안에 다시 열면 메뉴를 다시 띄우지 않는다.
const REPEAT_LINK: Duration = Duration::from_millis(1500);

/// 바로 앞에 같은 주소를 열었는지.
fn repeated_link(last: Option<&(String, Instant)>, url: &str, now: Instant) -> bool {
    last.is_some_and(|(last, at)| last == url && now.saturating_duration_since(*at) < REPEAT_LINK)
}

/// 화면 확인용: 기본 브라우저로 열려던 주소. 시험에서는 브라우저를 띄우지 않고 여기 적는다.
#[cfg(debug_assertions)]
pub static OPENED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// 기본 브라우저로 연다. 디버그 빌드의 `COZZLE_TEST_INPUT` 시험 중에는 열지 않고 `OPENED`에 적는다.
pub fn open_external(url: &str, cx: &App) {
    #[cfg(debug_assertions)]
    if std::env::var_os("COZZLE_TEST_INPUT").is_some() {
        OPENED.lock().unwrap().push(url.to_owned());
        return;
    }
    cx.open_url(url);
}

impl TermLinks {
    /// The cell at `at` of the window: (visible row, column, cell size, top left of the grid).
    pub(super) fn spot(&self, id: EntityId, at: Point<Pixels>) -> Option<(usize, u16, Size<Pixels>, Point<Pixels>)> {
        let (cell, inset) = *self.cells.borrow().get(&id)?;
        let grid = *self.origins.borrow().get(&id)? + point(inset, inset);
        let x = f32::from(at.x - grid.x) / f32::from(cell.width);
        let y = f32::from(at.y - grid.y) / f32::from(cell.height);
        (x >= 0. && y >= 0.).then_some((y as usize, x as u16, cell, grid))
    }

    /// 터미널마다 잰 글자 칸 크기. 스크롤을 줄로 바꿀 때도 쓴다.
    pub fn cell_sizes(&self) -> Rc<RefCell<HashMap<EntityId, Measured>>> {
        self.cells.clone()
    }

    /// 화면 확인용: 지난 그리기의 (격자 왼쪽 위 x, y, 칸 넓이, 칸 높이).
    #[cfg(debug_assertions)]
    pub fn grid(&self, id: EntityId) -> Option<[f32; 4]> {
        let (cell, inset) = *self.cells.borrow().get(&id)?;
        let origin = *self.origins.borrow().get(&id)?;
        Some([
            f32::from(origin.x + inset),
            f32::from(origin.y + inset),
            f32::from(cell.width),
            f32::from(cell.height),
        ])
    }
}

/// From the pointer down to a link's menu, so that the menu leaves the link free for a second click.
const LINK_MENU_GAP: f32 = 10.;

fn is_web(url: &str) -> bool {
    ["https://", "http://"]
        .iter()
        .any(|s| url.len() > s.len() && url.starts_with(s))
        && url.len() <= MAX_URL
        && !url.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// 주소에 드는 글자. 한글처럼 아스키가 아닌 글자에서 끊어 "주소에서"처럼 붙여 쓴 글을 빼낸다.
fn is_url_char(c: char) -> bool {
    c.is_ascii_graphic() && !matches!(c, '"' | '\'' | '<' | '>' | '`')
}

/// 주소 끝의 문장부호와 짝 없는 닫는 괄호를 뺀 길이.
fn trim_end(url: &[char]) -> usize {
    let mut end = url.len();
    while let Some(&last) = url[..end].last() {
        let open = match last {
            '.' | ',' | ';' | ':' | '!' | '?' => {
                end -= 1;
                continue;
            }
            ')' => '(',
            ']' => '[',
            '}' => '{',
            _ => break,
        };
        let count = |c: char| url[..end].iter().filter(|&&x| x == c).count();
        if count(open) >= count(last) {
            break;
        }
        end -= 1;
    }
    end
}

/// The characters of visible row `index`.
pub(super) fn glyphs(index: usize, row: &TerminalRow) -> impl Iterator<Item = Glyph> {
    row.cells.iter().filter(|c| !c.spacer).flat_map(move |cell| {
        let text = row.text.get(cell.text.clone()).unwrap_or_default();
        text.chars().map(move |ch| (ch, index, cell.column, u16::from(cell.width.max(1)), cell.hyperlink.clone()))
    })
}

/// The cells of `glyphs`, as one run per row.
pub(super) fn parts(glyphs: &[Glyph]) -> Vec<(usize, u16, u16)> {
    let mut parts: Vec<(usize, u16, u16)> = Vec::new();
    for (_, row, column, width, _) in glyphs {
        match parts.last_mut() {
            Some(part) if part.0 == *row => part.2 = part.2.max(column + width),
            _ => parts.push((*row, *column, column + width)),
        }
    }
    parts
}

/// 보이는 줄들의 웹 주소(http·https). 프로그램이 붙인 하이퍼링크(OSC 8)는 그대로 쓰고,
/// 나머지는 글에서 찾는다. 줄 바꿈으로 이어진 줄은 한 줄로 본다.
pub fn find_urls(rows: &[Arc<TerminalRow>]) -> Vec<UrlLink> {
    let mut links = Vec::new();
    let mut line: Vec<Glyph> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        line.extend(glyphs(index, row));
        if row.soft_wrapped && index + 1 < rows.len() {
            continue;
        }
        let mut i = 0;
        while i < line.len() {
            // 프로그램이 붙인 하이퍼링크: 같은 주소가 이어진 칸 전부.
            if let Some(uri) = line[i].4.clone() {
                let end = i + line[i..]
                    .iter()
                    .take_while(|c| c.4.as_deref() == Some(&*uri))
                    .count();
                if is_web(&uri) {
                    links.push(UrlLink {
                        url: uri.to_string(),
                        parts: parts(&line[i..end]),
                    });
                }
                i = end;
                continue;
            }
            let plain = |c: &Glyph| c.4.is_none() && is_url_char(c.0);
            let starts = ["https://", "http://"].iter().any(|s| {
                let s: Vec<char> = s.chars().collect();
                line[i..].iter().map(|c| c.0).take(s.len()).eq(s)
            });
            // 앞 글자가 영문·숫자면 낱말 중간이다(`xhttps://`). 괄호·따옴표 뒤는 받는다.
            if !starts || (i > 0 && line[i - 1].0.is_ascii_alphanumeric()) {
                i += 1;
                continue;
            }
            let run = line[i..].iter().take_while(|c| plain(c)).count();
            let chars: Vec<char> = line[i..i + run].iter().map(|c| c.0).collect();
            let url: String = chars[..trim_end(&chars)].iter().collect();
            if is_web(&url) {
                let end = i + url.chars().count();
                links.push(UrlLink {
                    url,
                    parts: parts(&line[i..end]),
                });
            }
            i += run;
        }
        line.clear();
    }
    links
}

/// 낱말에 드는 글자. 경로·주소·옵션(`src/app.rs`, `--force`)은 한 낱말로 본다.
fn is_word_char(c: char) -> bool {
    !c.is_whitespace()
        && !matches!(
            c,
            '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '|' | ',' | ';'
        )
}

/// 한 줄에서 `column` 칸이 든 낱말의 (시작 칸, 끝 칸(제외)). 빈칸·구분 글자 위면 None.
pub fn word_at(row: &TerminalRow, column: u16) -> Option<(u16, u16)> {
    let glyphs: Vec<(char, u16, u16)> = row
        .cells
        .iter()
        .filter(|c| !c.spacer)
        .map(|c| {
            let ch = row.text.get(c.text.clone()).and_then(|t| t.chars().next());
            (
                ch.unwrap_or(' '),
                c.column,
                c.column + u16::from(c.width.max(1)),
            )
        })
        .collect();
    let at = glyphs
        .iter()
        .position(|&(_, start, end)| (start..end).contains(&column))?;
    if !is_word_char(glyphs[at].0) {
        return None;
    }
    let joined = |a: usize, b: usize| {
        is_word_char(glyphs[a].0) && is_word_char(glyphs[b].0) && glyphs[a].2 == glyphs[b].1
    };
    let (mut first, mut last) = (at, at);
    while first > 0 && joined(first - 1, first) {
        first -= 1;
    }
    while last + 1 < glyphs.len() && joined(last, last + 1) {
        last += 1;
    }
    Some((glyphs[first].1, glyphs[last].2))
}

impl CozzleApp {
    /// 터미널 우클릭. 프로그램이 마우스를 써도 늘 메뉴를 연다. ⇧우클릭은 마우스를 쓰는 프로그램에 넘긴다.
    /// 고른 글이 없으면 누른 낱말을 먼저 고른다. 주소 위면 주소 항목을 앞에 붙인다.
    pub(super) fn terminal_right_click(
        &mut self,
        tab: usize,
        terminal: &Entity<TerminalState>,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = terminal.entity_id();
        let at = event.position;
        let forwarding = self.term_links.forwarding.clone();
        let state = terminal.read(cx);
        if event.modifiers.shift && state.frame().modes.mouse_reporting {
            // 프로그램은 ⇧ 없는 우클릭으로 받는다. 누름과 뗌을 함께 보낸다(진짜 뗌은 가로챈다).
            window.defer(cx, move |window, cx| {
                forwarding.set(true);
                for event in synthetic_click(MouseButton::Right, at, at, Modifiers::default()) {
                    window.dispatch_event(event, cx);
                }
                forwarding.set(false);
            });
            return;
        }
        let spot = self.term_links.spot(id, at);
        let frame = state.frame().clone();
        let link = spot.and_then(|(row, column, ..)| {
            find_urls(&frame.rows).into_iter().find_map(|link| {
                link.parts
                    .iter()
                    .any(|&(r, start, end)| r == row && (start..end).contains(&column))
                    .then_some(link.url)
            })
        });
        let word = spot
            .filter(|_| link.is_none() && !state.has_selection())
            .and_then(|(row, column, cell, grid)| {
                let (start, end) = word_at(frame.rows.get(row)?, column)?;
                // 터미널은 누른 자리에서 가까운 칸 경계를 잡는다. 경계에서 4분의 1칸 앞을 누른다.
                let x = |c: u16| grid.x + cell.width * (f32::from(c) - 0.25);
                let y = grid.y + cell.height * (row as f32 + 0.5);
                Some((point(x(start), y), point(x(end), y)))
            });
        let cwd = state
            .cwd()
            .map(Path::to_path_buf)
            .or_else(|| {
                self.find_tab(tab)
                    .map(|(w, t)| self.workspaces[w].tabs[t].cwd.clone())
            })
            .unwrap_or_default();
        let (terminal, app) = (terminal.clone(), cx.entity().downgrade());
        // 지금은 앱을 빌려 쓰는 중이라 입력을 넣을 수 없다. 이 이벤트가 끝난 뒤 넣는다.
        window.defer(cx, move |window, cx| {
            if let Some((from, to)) = word {
                // ⇧를 누른 채 끌어 프로그램이 마우스를 써도 터미널이 고르게 한다. 끝나면 포인터 자리를 되돌린다.
                forwarding.set(true);
                for event in synthetic_click(MouseButton::Left, from, to, Modifiers::shift()) {
                    window.dispatch_event(event, cx);
                }
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: at,
                        pressed_button: None,
                        modifiers: Modifiers::default(),
                    }),
                    cx,
                );
                forwarding.set(false);
            }
            let _ = app.update(cx, |this, cx| {
                let entries = this.terminal_menu(tab, terminal, cwd, link, cx);
                this.open_menu(at, entries, cx);
            });
        });
    }

    /// 터미널 칸의 웹 주소 위에 손가락 커서·밑줄과 누름 처리를 덮는다.
    /// 프로그램이 마우스를 쓰는 동안은 주소 위 누름·뗌을 프로그램에 넘기지 않는다.
    pub(super) fn with_links(
        &self,
        body: Div,
        terminal: &Entity<TerminalState>,
        cx: &Context<Self>,
    ) -> Div {
        let id = terminal.entity_id();
        let (cells, state) = (self.term_links.cells.clone(), terminal.clone());
        let origins = self.term_links.origins.clone();
        // 칸 크기는 창이 있어야 재므로 그리기 때 재 두고 다음 그리기에 쓴다. 바뀌면 한 번 더 그린다.
        let body = body
            .capture_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, _, _| {
                this.term_links.press = None;
            }))
            .map(|body| Self::with_images(body, terminal, cx))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        origins.borrow_mut().insert(id, bounds.origin);
                        let state = state.read(cx);
                        let measured = state
                            .appearance()
                            .clone()
                            .with_font_size(state.font_size(cx))
                            .measure(window, cx);
                        if cells.borrow_mut().insert(id, measured) != Some(measured) {
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                // 자리를 정하지 않으면 터미널 아래(흐름 자리)에 놓여 왼쪽 위가 어긋난다.
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        let Some(&(cell, inset)) = self.term_links.cells.borrow().get(&id) else {
            return body;
        };
        let frame = terminal.read(cx).frame();
        let mouse = frame.modes.mouse_reporting;
        let marks = find_urls(&frame.rows).into_iter().flat_map(|link| {
            link.parts
                .into_iter()
                .map(|(row, start, end)| {
                    let (down, up) = (link.url.clone(), link.url.clone());
                    div()
                        .absolute()
                        .left(inset + cell.width * f32::from(start))
                        .top(inset + cell.height * row as f32)
                        .w(cell.width * f32::from(end - start))
                        .h(cell.height)
                        .cursor_pointer()
                        .hover(|s| s.border_b_1().border_color(theme::accent()))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                // The program never hears a click on an address, so none is taken from it.
                                if opens_directly(event.modifiers, false, cfg!(target_os = "macos")) {
                                    // ⌘클릭은 메뉴 없이 기본 브라우저로. 터미널에는 넘기지 않는다.
                                    cx.stop_propagation();
                                    open_external(&down, cx);
                                } else {
                                    if mouse {
                                        cx.stop_propagation();
                                    }
                                    this.term_links.press = Some((down.clone(), event.position));
                                }
                            }),
                        )
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseUpEvent, _, cx| {
                                if mouse {
                                    cx.stop_propagation();
                                }
                                let Some((url, at)) = this.term_links.press.take() else {
                                    return;
                                };
                                let moved = event.position - at;
                                if url == up
                                    && f32::from(moved.x).abs() < CLICK_SLOP
                                    && f32::from(moved.y).abs() < CLICK_SLOP
                                {
                                    this.open_link_menu(url, event.position, cx);
                                }
                            }),
                        )
                })
                .collect::<Vec<_>>()
        });
        body.children(marks)
    }

    /// 터미널 프로그램(Claude Code 등)이 `$BROWSER <주소>`로 연 링크. 누른 링크처럼 열 곳을 묻는다.
    pub(super) fn open_program_link(
        &mut self,
        url: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<serde_json::Value, String> {
        let url = url
            .filter(|url| is_web(url))
            .ok_or("open-url <http(s) 주소>")?;
        let now = Instant::now();
        if repeated_link(self.term_links.program_link.as_ref(), url, now) {
            return Ok(serde_json::json!({ "url": url, "repeated": true }));
        }
        self.term_links.program_link = Some((url.to_owned(), now));
        self.open_menu(window.mouse_position(), Self::link_menu(url.to_owned()), cx);
        Ok(serde_json::json!({ "url": url }))
    }

    /// The menu of a link clicked at `pointer`. A second click there closes it.
    pub(super) fn open_link_menu(&mut self, url: String, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let control = SharedString::from(format!("link:{url}"));
        let menu = Menu::new(pointer + point(px(0.), px(LINK_MENU_GAP)), Self::link_menu(url));
        self.open_control_menu(control, menu, cx);
    }

    /// 웹 주소를 열 곳을 고르는 메뉴. 터미널과 마크다운 문서 링크가 같이 쓴다.
    pub(super) fn link_menu(url: String) -> Vec<menu::Entry<Self>> {
        let (open, copy) = (url.clone(), url.clone());
        vec![
            item(
                tr("term.link.open_in_cozzle"),
                move |this: &mut Self, window, cx| {
                    this.open_in_browser_tab(url.clone(), window, cx)
                },
            ),
            item(
                tr("term.link.open_in_default"),
                move |_: &mut Self, _, cx| open_external(&open, cx),
            ),
            item(tr("term.link.copy_url"), move |_: &mut Self, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()))
            }),
        ]
    }

    /// 지금 워크스페이스의 브라우저 탭으로 연다. 이미 그 주소를 연 탭이 있으면 그 탭으로 간다.
    /// 나눠 보는 중이면 보고 있는 칸에 둔다.
    pub(super) fn open_in_browser_tab(
        &mut self,
        url: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_split();
        let w = self.active_workspace;
        let same = |a: &str| a.trim_end_matches('/') == url.trim_end_matches('/');
        let open = self.workspaces[w].tabs.iter().position(|tab| {
            tab.kind == TabKind::Browser
                && (tab.url.as_deref().is_some_and(same)
                    || tab
                        .browser
                        .as_ref()
                        .is_some_and(|b| same(&b.read(cx).url(cx))))
        });
        let Some(t) = open else {
            let cwd = self.workspaces[w].root.clone();
            self.open_tab_at(TabKind::Browser, cwd, None, window, cx);
            let (w, t) = (self.active_workspace, self.active_tab);
            self.workspaces[w].tabs[t].url = Some(url);
            return;
        };
        let id = self.workspaces[w].tabs[t].id;
        let pane = self.layout().focused;
        if self.is_split() && self.layout().pane_of(id) != Some(pane) {
            self.move_to_pane(id, pane, None);
        } else {
            self.select_tab(w, t);
        }
        self.focus_active(window, cx);
        cx.notify();
    }
}

/// Whether a click with `modifiers` opens what it is on at once: ⌘-click, outside macOS Ctrl-click too.
/// There a program that reads the mouse gets Ctrl-click itself, and the Windows or Super key still opens.
pub(super) fn opens_directly(modifiers: Modifiers, is_mouse_read: bool, is_macos: bool) -> bool {
    modifiers.platform || (modifiers.control && !is_macos && !is_mouse_read)
}

/// `from`에서 누르고 `to`로 끌어 떼는 마우스 입력.
fn synthetic_click(
    button: MouseButton,
    from: Point<Pixels>,
    to: Point<Pixels>,
    modifiers: Modifiers,
) -> [PlatformInput; 4] {
    [
        PlatformInput::MouseMove(MouseMoveEvent {
            position: from,
            pressed_button: None,
            modifiers,
        }),
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: from,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        PlatformInput::MouseMove(MouseMoveEvent {
            position: to,
            pressed_button: Some(button),
            modifiers,
        }),
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: to,
            modifiers,
            click_count: 1,
        }),
    ]
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::Arc;

    use super::{UrlLink, find_urls, word_at};
    use gpui_cn::terminal::frame::{CellSpan, TerminalRow};

    #[test]
    fn ctrl_click_opens_outside_macos_unless_a_program_reads_the_mouse() {
        use gpui_kit::Modifiers;
        let (ctrl, command) = (Modifiers::control(), Modifiers::command());
        assert!(super::opens_directly(ctrl, false, false));
        assert!(!super::opens_directly(ctrl, true, false), "the program gets it");
        assert!(!super::opens_directly(ctrl, false, true), "a right-click on macOS");
        for is_macos in [true, false] {
            assert!(super::opens_directly(command, true, is_macos));
            assert!(!super::opens_directly(Modifiers::default(), false, is_macos));
        }
    }

    #[test]
    fn a_program_link_opened_again_at_once_asks_once() {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let last = ("https://a.test/x".to_owned(), now);
        assert!(!super::repeated_link(None, "https://a.test/x", now));
        assert!(super::repeated_link(Some(&last), "https://a.test/x", now + Duration::from_millis(1400)));
        assert!(!super::repeated_link(Some(&last), "https://a.test/x", now + Duration::from_millis(1600)));
        assert!(!super::repeated_link(Some(&last), "https://a.test/y", now));
    }

    /// 글자 하나가 칸 하나인 줄. 아스키가 아닌 글자는 두 칸을 쓴다.
    pub fn row(text: &str, wrapped: bool) -> Arc<TerminalRow> {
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

    fn urls(rows: &[Arc<TerminalRow>]) -> Vec<String> {
        find_urls(rows).into_iter().map(|l| l.url).collect()
    }

    #[test]
    fn trims_punctuation_and_unmatched_brackets() {
        let rows = [
            row("see https://a.com/x. and http://b.org/p?q=1, ok", false),
            row("(https://c.io/wiki/Foo_(bar)) [d](https://d.dev/y)", false),
            row("https://e.kr에서 확인 <https://f.net/z>! ftp://no", false),
            row("xhttps://no.com 'https://g.com/a'", false),
        ];
        assert_eq!(
            urls(&rows),
            [
                "https://a.com/x",
                "http://b.org/p?q=1",
                "https://c.io/wiki/Foo_(bar)",
                "https://d.dev/y",
                "https://e.kr",
                "https://f.net/z",
                "https://g.com/a",
            ]
        );
        assert!(urls(&[row("https://", false)]).is_empty());
    }

    #[test]
    fn joins_wrapped_rows() {
        let rows = [
            row("가 https://exam", true),
            row("ple.com/long/pa", true),
            row("th done", false),
            row("https://next.com", false),
        ];
        assert_eq!(
            find_urls(&rows),
            [
                UrlLink {
                    url: "https://example.com/long/path".into(),
                    parts: vec![(0, 3, 15), (1, 0, 15), (2, 0, 2)],
                },
                UrlLink {
                    url: "https://next.com".into(),
                    parts: vec![(3, 0, 16)],
                },
            ]
        );
    }

    #[test]
    fn uses_program_hyperlinks() {
        let mut r = (*row("click here or https://x.com", false)).clone();
        let mut cells = r.cells.to_vec();
        for cell in &mut cells[6..10] {
            cell.hyperlink = Some("https://target.com/a".into());
        }
        for cell in &mut cells[0..5] {
            cell.hyperlink = Some("file:///etc/passwd".into());
        }
        r.cells = cells.into();
        let links = find_urls(&[Arc::new(r)]);
        assert_eq!(
            links.iter().map(|l| l.url.as_str()).collect::<Vec<_>>(),
            ["https://target.com/a", "https://x.com"]
        );
        assert_eq!(links[0].parts, [(0, 6, 10)]);
    }

    #[test]
    fn finds_the_word_under_a_column() {
        let r = row("ls src/app.rs \"가나\" (x)", false);
        assert_eq!(word_at(&r, 0), Some((0, 2)));
        assert_eq!(word_at(&r, 2), None);
        assert_eq!(word_at(&r, 5), Some((3, 13)));
        // 넓은 글자는 두 칸이고 따옴표는 낱말에 들지 않는다.
        assert_eq!(word_at(&r, 17), Some((15, 19)));
        assert_eq!(word_at(&r, 14), None);
        assert_eq!(word_at(&r, 21), None);
        assert_eq!(word_at(&r, 22), Some((22, 23)));
        assert_eq!(word_at(&r, 40), None);
    }
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::{
        Modifiers, MouseButton, MouseDownEvent, Pixels, Point, TestAppContext, VisualTestContext, point,
    };

    use super::super::test_ui::{self, AppWindow, shell_says, wait_until};
    use super::CozzleApp;
    use crate::i18n::tr;
    use crate::menu::Entry;
    use crate::workspace::TabKind;

    fn labels(app: &AppWindow, cx: &mut TestAppContext) -> Vec<String> {
        app.read(cx, |a, _| {
            a.menu.as_ref().map_or_else(Vec::new, |m| {
                m.entries
                    .iter()
                    .filter_map(|e| match e {
                        Entry::Item { label, .. } => Some(label.to_string()),
                        _ => None,
                    })
                    .collect()
            })
        })
    }

    /// Runs the entry labelled `label` of `entries`.
    fn pick(app: &AppWindow, cx: &mut TestAppContext, entries: Vec<Entry<CozzleApp>>, label: &str) {
        let run = entries
            .into_iter()
            .find_map(|e| match e {
                Entry::Item { label: l, run, .. } if l == label => Some(run),
                _ => None,
            })
            .expect("the entry is listed");
        app.act(cx, move |a, window, cx| run(a, window, cx));
    }

    #[gpui_kit::test]
    fn a_program_link_asks_where_to_open_it_once(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("tlink-program");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let first = app.command(cx, None, &["open-url", "https://example.com/a"]).expect("a web link");
        assert_eq!(first["url"], "https://example.com/a");
        assert!(labels(&app, cx).contains(&tr("term.link.copy_url").to_string()));
        let again = app.command(cx, None, &["open-url", "https://example.com/a"]).expect("a web link");
        assert_eq!(again["repeated"], true);
        assert!(app.command(cx, None, &["open-url", "file:///etc/hosts"]).is_err());
    }

    #[gpui_kit::test]
    fn copy_url_puts_the_link_on_the_clipboard(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("tlink-copy");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let url = "https://example.com/copied";
        pick(&app, cx, CozzleApp::link_menu(url.into()), tr("term.link.copy_url"));
        assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some(url));
    }

    #[gpui_kit::test]
    fn open_in_app_goes_to_the_tab_already_on_that_page(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("tlink-same");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let id = app.act(cx, |a, _, _| {
            let mut tab = crate::workspace::Tab::new(TabKind::Browser, a.workspaces[0].root.clone());
            tab.url = Some("https://example.com/page/".into());
            // No web view in tests: the page counts as failed to open.
            a.browser_failed.insert(tab.id, "no webview".into());
            let id = tab.id;
            a.workspaces[0].tabs.push(tab);
            id
        });
        pick(&app, cx, CozzleApp::link_menu("https://example.com/page".into()), tr("term.link.open_in_cozzle"));
        let shown = app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].id);
        assert_eq!(shown, id);
        assert_eq!(app.read(cx, |a, _| a.workspaces[0].tabs.len()), 2, "no second tab");
    }

    /// Prints a link in the first tab and returns a point on it.
    fn show_link(app: &AppWindow, cx: &mut TestAppContext) -> Point<Pixels> {
        let id = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.started(cx, id);
        shell_says(id, "docs at https://example.com/docs now\r\n");
        let terminal = app.read(cx, |a, _| a.workspaces[0].tabs[0].terminal.clone().expect("started"));
        // The link is marked once a frame has the text and the cell size is measured.
        wait_until(cx, app.window, |cx| {
            let key = terminal.entity_id();
            app.read(cx, |a, _| a.term_links.cells.borrow().contains_key(&key))
                && cx.update(|cx| terminal.read(cx).frame().rows[0].text.contains("https://"))
        });
        app.read(cx, |a, _| {
            let key = terminal.entity_id();
            let (cell, inset) = *a.term_links.cells.borrow().get(&key).expect("measured");
            let origin = *a.term_links.origins.borrow().get(&key).expect("drawn");
            // Column 12 is inside the link, row 0.
            point(origin.x + inset + cell.width * 12.5, origin.y + inset + cell.height * 0.5)
        })
    }

    #[gpui_kit::test]
    fn a_second_click_on_a_link_closes_its_menu(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("tlink-again");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let at = show_link(&app, cx);
        for is_open in [true, false, true, false] {
            VisualTestContext::from_window(app.window, cx).simulate_click(at, Modifiers::default());
            test_ui::settle(cx, app.window);
            assert_eq!(!labels(&app, cx).is_empty(), is_open);
        }
    }

    #[gpui_kit::test]
    fn right_click_on_a_link_offers_it_first(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("tlink-right");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let at = show_link(&app, cx);
        let (id, terminal) = app.read(cx, |a, _| {
            let tab = &a.workspaces[0].tabs[0];
            (tab.id, tab.terminal.clone().expect("started"))
        });
        let event = MouseDownEvent {
            button: MouseButton::Right,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        };
        app.act(cx, move |a, window, cx| a.terminal_right_click(id, &terminal, &event, window, cx));
        test_ui::settle(cx, app.window);
        let labels = labels(&app, cx);
        assert_eq!(labels.first(), Some(&tr("term.link.open_in_cozzle").to_string()), "{labels:?}");
    }
}
