//! 터미널 안 웹 주소. ⌘ 없이 누르면 열 곳을 고르는 메뉴를 띄우고, ⌘클릭이면 바로 기본 브라우저로 연다.
//!
//! 보이는 줄에서 주소를 찾아 그 칸 위에 투명한 판을 덮는다. 판은 손가락 커서·밑줄을 보이고
//! 누름을 먼저 받지만 막지는 않아서, 커서 옮기기·끌어 선택은 터미널이 그대로 한다.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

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
type Glyph = (char, usize, u16, u16, Option<Arc<str>>);

#[derive(Default)]
pub struct TermLinks {
    /// 터미널마다 지난 그리기에서 잰 글자 칸 크기와 격자 둘레 여백.
    /// ponytail: 닫힌 터미널 값도 남는다(터미널당 몇 바이트), 많아지면 탭 닫을 때 지운다.
    cells: Rc<RefCell<HashMap<EntityId, Measured>>>,
    /// ⌘ 없이 누른 주소와 누른 자리. 떼는 곳이 같으면 메뉴를 띄운다.
    press: Option<(String, Point<Pixels>)>,
}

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

/// 보이는 줄들의 웹 주소(http·https). 프로그램이 붙인 하이퍼링크(OSC 8)는 그대로 쓰고,
/// 나머지는 글에서 찾는다. 줄 바꿈으로 이어진 줄은 한 줄로 본다.
pub fn find_urls(rows: &[Arc<TerminalRow>]) -> Vec<UrlLink> {
    let mut links = Vec::new();
    let mut line: Vec<Glyph> = Vec::new();
    let parts = |cells: &[Glyph]| {
        let mut parts: Vec<(usize, u16, u16)> = Vec::new();
        for (_, row, column, width, _) in cells {
            match parts.last_mut() {
                Some(part) if part.0 == *row => part.2 = part.2.max(column + width),
                _ => parts.push((*row, *column, column + width)),
            }
        }
        parts
    };
    for (index, row) in rows.iter().enumerate() {
        for cell in row.cells.iter().filter(|c| !c.spacer) {
            let text = row.text.get(cell.text.clone()).unwrap_or_default();
            for ch in text.chars() {
                let width = u16::from(cell.width.max(1));
                line.push((ch, index, cell.column, width, cell.hyperlink.clone()));
            }
        }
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

impl CozzleApp {
    /// 터미널 칸의 웹 주소 위에 손가락 커서·밑줄과 누름 처리를 덮는다.
    /// 프로그램이 마우스를 쓰는 동안(vim·tmux 등)은 덮지 않아 누름이 그대로 프로그램에 간다.
    pub(super) fn with_links(
        &self,
        body: Div,
        terminal: &Entity<TerminalState>,
        cx: &Context<Self>,
    ) -> Div {
        let id = terminal.entity_id();
        let (cells, state) = (self.term_links.cells.clone(), terminal.clone());
        // 칸 크기는 창이 있어야 재므로 그리기 때 재 두고 다음 그리기에 쓴다. 바뀌면 한 번 더 그린다.
        let body = body
            .capture_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, _, _| {
                this.term_links.press = None;
            }))
            .child(
                canvas(
                    move |_, window, cx| {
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
                .absolute()
                .size_full(),
            );
        let Some(&(cell, inset)) = self.term_links.cells.borrow().get(&id) else {
            return body;
        };
        let frame = terminal.read(cx).frame();
        if frame.modes.mouse_reporting {
            return body;
        }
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
                                if event.modifiers.platform {
                                    // ⌘클릭은 메뉴 없이 기본 브라우저로. 터미널에는 넘기지 않는다.
                                    cx.stop_propagation();
                                    cx.open_url(&down);
                                } else {
                                    this.term_links.press = Some((down.clone(), event.position));
                                }
                            }),
                        )
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseUpEvent, _, cx| {
                                let Some((url, at)) = this.term_links.press.take() else {
                                    return;
                                };
                                let moved = event.position - at;
                                if url == up
                                    && f32::from(moved.x).abs() < CLICK_SLOP
                                    && f32::from(moved.y).abs() < CLICK_SLOP
                                {
                                    let entries = Self::link_menu(url);
                                    this.open_menu(event.position, entries, cx);
                                }
                            }),
                        )
                })
                .collect::<Vec<_>>()
        });
        body.children(marks)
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
                move |_: &mut Self, _, cx| cx.open_url(&open),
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
        let pane = self.active_split().map(|split| split.active);
        match pane {
            Some(pane) if self.pane_of(w, t) != Some(pane) => {
                let id = self.workspaces[w].tabs[t].id;
                self.move_to_pane(id, pane, None);
            }
            _ => self.select_tab(w, t),
        }
        self.focus_active(window, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{UrlLink, find_urls};
    use gpui_cn::terminal::frame::{CellSpan, TerminalRow};

    /// 글자 하나가 칸 하나인 줄. 아스키가 아닌 글자는 두 칸을 쓴다.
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
}
