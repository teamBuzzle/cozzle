//! Input-method composition (Korean, Japanese, Chinese, dead keys) on top of the gpui-cn terminal.
//!
//! `ComposingTerminal` is the whole interface: the terminal element with a layer above it. gpui gives typed text
//! to the input handler registered last for the focused element, so the layer's handler wins over
//! the terminal's own. The layer keeps the composed text, draws it over the grid and passes
//! committed text on. It uses only public gpui-cn API.
//!
//! The terminal is still told that a composition is on, with a blank as its marked text
//! (`BLANK`): it then leaves keys to the input method and hides its cursor, and the blank it draws
//! lies under this layer.

use std::collections::VecDeque;
use std::ops::Range;
use std::time::Duration;

use ghostty_vt::unicode::grapheme_width;
use gpui_cn::ActiveTheme as _;
use gpui_cn::terminal::frame::{Rgb, TerminalFrame};
use gpui_cn::terminal::input::ScrollRequest;
use gpui_cn::terminal::{Geometry, Terminal, TerminalState};
use gpui_kit::*;

const BLANK: &str = " ";

/// How long committed text stays drawn when the program prints nothing for it (a password prompt).
/// The program's own output normally replaces it within a few milliseconds.
const ECHO_WAIT: Duration = Duration::from_millis(250);

/// The same for a program that draws its own input line (see `draws_input`). It can be busy for seconds, and
/// the text must not vanish meanwhile.
const EDITOR_WAIT: Duration = Duration::from_secs(5);

/// The terminal with composed text drawn and handled by cozzle. Fills its parent.
#[derive(IntoElement)]
pub struct ComposingTerminal(Entity<TerminalState>);

impl ComposingTerminal {
    pub fn new(terminal: &Entity<TerminalState>) -> Self {
        Self(terminal.clone())
    }
}

impl RenderOnce for ComposingTerminal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let terminal = self.0;
        let id = terminal.entity_id();
        let composition = window.use_keyed_state(("terminal-ime", id), cx, |window, cx| {
            Composition::new(terminal.clone(), window, cx)
        });
        #[cfg(test)]
        tests::remember(id, &composition);
        let keys = composition.clone();
        div()
            .relative()
            .size_full()
            .capture_key_down(move |event, _, cx| {
                crate::input_method::note_arrival();
                let key = &event.keystroke;
                let m = key.modifiers;
                let is_plain_backspace = key.key == "backspace" && !m.modified();
                if is_plain_backspace && keys.read(cx).ended_by_this_key() {
                    cx.stop_propagation();
                } else if is_plain_backspace {
                    keys.update(cx, |c, cx| c.delete_sent(cx));
                } else if m.control
                    || m.alt
                    || m.platform
                    || key.key_char.as_ref().is_none_or(|text| text.chars().any(char::is_control))
                {
                    keys.update(cx, |c, cx| c.forget_sent(cx));
                }
            })
            .child(Terminal::new(("terminal", id), &terminal))
            .child(layer(composition))
    }
}

fn layer(composition: Entity<Composition>) -> impl IntoElement {
    let painted = composition.clone();
    canvas(
        move |bounds, window, cx| composition.update(cx, |c, cx| c.prepare(bounds, window, cx)),
        move |bounds, painting, window, cx| {
            let focus = painted.read(cx).terminal.read(cx).focus_handle().clone();
            crate::input_method::terminal_painted(painted.entity_id(), focus.is_focused(window), window, cx);
            window.handle_input(&focus, ElementInputHandler::new(bounds, painted), cx);
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                for (bounds, color) in painting.quads {
                    window.paint_quad(fill(bounds, color));
                }
                for (origin, line) in painting.glyphs {
                    let _ = line.paint(origin, painting.line_height, TextAlign::Left, None, window, cx);
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[derive(Default)]
struct Painting {
    quads: Vec<(Bounds<Pixels>, Hsla)>,
    glyphs: Vec<(Point<Pixels>, ShapedLine)>,
    line_height: Pixels,
}

/// Where the program's output stood when text was committed. The text is drawn until this changes.
#[derive(Clone, PartialEq)]
struct Spot {
    column: u16,
    /// What is on the line before the cursor. Not the row: output above moves the whole line.
    head: String,
    /// A program that hides the cursor and points it at nothing may print the text on any row, so any
    /// change counts.
    content: Option<u64>,
}

impl Spot {
    fn of(frame: &TerminalFrame) -> Self {
        let cursor = frame.cursor;
        let head = frame.rows.get(usize::from(cursor.row)).map_or_else(String::new, |row| {
            let before = row.cells.iter().filter(|c| c.column < cursor.column);
            before.filter_map(|c| row.text.get(c.text.clone())).collect()
        });
        Self {
            column: cursor.column,
            head: head.trim_end().to_owned(),
            content: (!cursor.visible && !points_at_own_cursor(frame)).then_some(frame.content_revision),
        }
    }
}

/// Whether the hidden cursor is on an inverse cell: the program draws its own cursor there, as Claude Code does.
fn points_at_own_cursor(frame: &TerminalFrame) -> bool {
    let cursor = frame.cursor;
    !cursor.visible
        && frame.rows.get(usize::from(cursor.row)).is_some_and(|row| {
            row.runs.iter().any(|run| run.style.inverse && run.columns.contains(&cursor.column))
        })
}

/// Whether the program edits a line of text itself, so it will print what is typed, however late. A password
/// prompt does not.
// ponytail: an editor on the full screen with the normal cursor counts as no line editor, because typed text is
// often a refused command there (vim). Its text goes away after `ECHO_WAIT` also when it is only slow.
fn draws_input(frame: &TerminalFrame) -> bool {
    points_at_own_cursor(frame)
        || (frame.cursor.visible && frame.modes.bracketed_paste && !frame.modes.alternate_screen)
}

struct Composition {
    terminal: Entity<TerminalState>,
    marked: String,
    /// Committed text the program has not printed yet, oldest first, with a number to expire it by.
    sent: VecDeque<(u64, String)>,
    sent_count: u64,
    /// Set while `sent` holds text.
    spot: Option<Spot>,
    /// The key event that ended the last composition without committing it.
    ended_by: Option<u64>,
    geometry: Option<Geometry>,
    _subscriptions: Vec<Subscription>,
}

impl Composition {
    fn new(terminal: Entity<TerminalState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = terminal.read(cx).focus_handle().clone();
        let blur = cx.on_blur(&focus, window, move |this, window, cx| {
            // Not when only the window lost focus: the input method goes on when it comes back.
            if !this.terminal.read(cx).focus_handle().is_focused(window) {
                this.set_marked("", window, cx);
            }
        });
        let id = cx.entity_id();
        // A hidden tab is not painted, so it cannot tell that it lost the focus.
        let gone = cx.on_release(move |_, _| crate::input_method::terminal_gone(id));
        let this = Self {
            terminal,
            marked: String::new(),
            sent: VecDeque::new(),
            sent_count: 0,
            spot: None,
            ended_by: None,
            geometry: None,
            _subscriptions: vec![blur, gone],
        };
        // A tab hidden in the middle of a composition leaves the terminal's mark behind.
        this.mark_terminal(window, cx);
        this
    }

    /// Whether the key being handled emptied the composition. The input method then sends a delete
    /// command for the same key, which would take one more character from the program.
    fn ended_by_this_key(&self) -> bool {
        same_key_event(self.ended_by, crate::key_route::key_seq())
    }

    fn set_marked(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked == text {
            return;
        }
        if text.is_empty() {
            self.ended_by = Some(crate::key_route::key_seq());
        }
        self.marked = text.to_owned();
        self.mark_terminal(window, cx);
        cx.notify();
    }

    /// Tells the terminal whether a composition is on.
    fn mark_terminal(&self, window: &mut Window, cx: &mut Context<Self>) {
        let composing = !self.marked.is_empty();
        self.terminal.update(cx, |t, cx| {
            if composing && t.marked_text().is_none() {
                t.replace_and_mark_text_in_range(None, BLANK, None, window, cx);
                // As for any other typed key.
                if t.is_scrolled() {
                    t.scroll(ScrollRequest::Bottom, cx);
                }
            } else if !composing && t.marked_text().is_some() {
                t.unmark_text(window, cx);
            }
        });
    }

    fn commit(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if text.is_empty() {
            return self.set_marked("", window, cx);
        }
        let was_drawn = !std::mem::take(&mut self.marked).is_empty();
        // Text after some that is not printed yet, such as a space, keeps its place between the two.
        if (was_drawn || !self.sent.is_empty()) && !text.chars().any(char::is_control) {
            let frame = self.terminal.read(cx).frame().clone();
            self.drop_printed(&frame);
            self.spot.get_or_insert_with(|| Spot::of(&frame));
            self.sent_count += 1;
            let number = self.sent_count;
            self.sent.push_back((number, text.to_owned()));
            let wait = if draws_input(&frame) { EDITOR_WAIT } else { ECHO_WAIT };
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| {
                    this.sent.retain(|(n, _)| *n > number);
                    cx.notify();
                });
            })
            .detach();
        }
        self.terminal.update(cx, |t, cx| t.replace_text_in_range(None, text, window, cx));
        cx.notify();
    }

    /// Stops drawing committed text the program has printed: the part the cursor has moved past,
    /// or all of it when the line changed in any other way.
    fn drop_printed(&mut self, frame: &TerminalFrame) {
        if self.sent.is_empty() {
            self.spot = None;
            return;
        }
        let mut now = Spot::of(frame);
        // A program may blink the cursor it draws.
        if self.spot.as_ref().is_some_and(|before| before.content.is_none()) {
            now.content = None;
        }
        let Some(before) = self.spot.take_if(|before| *before != now) else {
            return;
        };
        let gained = now.head.strip_prefix(&before.head).filter(|_| now.content.is_none());
        if let (Some(gained), Some(mut columns)) = (gained, now.column.checked_sub(before.column)) {
            let mut gained = gained.trim_start();
            while let Some((_, text)) = self.sent.front() {
                let width = graphemes(text).iter().map(|(_, w)| w).sum::<u16>();
                let Some(rest) = gained.strip_prefix(text.trim()).filter(|_| width <= columns) else {
                    break;
                };
                columns -= width;
                gained = rest.trim_start();
                self.sent.pop_front();
            }
            // Something else, such as the stars of a password prompt.
            if !gained.is_empty() {
                self.sent.clear();
            }
        } else {
            self.sent.clear();
        }
        self.spot = (!self.sent.is_empty()).then_some(now);
    }

    /// A key after which the place of the text is not known, or that ends the line.
    fn forget_sent(&mut self, cx: &mut Context<Self>) {
        if !self.sent.is_empty() {
            self.sent.clear();
            cx.notify();
        }
    }

    /// Backspace: the program will never show the last character, or only for a moment.
    fn delete_sent(&mut self, cx: &mut Context<Self>) {
        if let Some((_, last)) = self.sent.back_mut() {
            last.pop();
            if last.is_empty() {
                self.sent.pop_back();
            }
            cx.notify();
        }
    }

    /// The cells the committed and the composed text take now. The second part starts at the
    /// returned index.
    fn cells(&self, frame: &TerminalFrame, columns: u16, rows: u16) -> (Vec<Placed>, usize) {
        let cursor = frame.cursor;
        if !frame.scroll.at_bottom() || cursor.column >= columns || cursor.row >= rows {
            return (Vec::new(), 0);
        }
        let sent: String = self.sent.iter().map(|(_, text)| text.as_str()).collect();
        let mut text = graphemes(&sent);
        let composed_from = text.len();
        text.extend(graphemes(&self.marked));
        // ponytail: the frame does not say whether the next character wraps. A character under a
        // cursor in the last column means it does, except when the user moved the cursor back there.
        let wraps = cursor.column + 1 == columns
            && frame.rows.get(usize::from(cursor.row)).is_some_and(|row| {
                row.cells
                    .get(usize::from(cursor.column))
                    .is_some_and(|c| c.spacer || row.text.get(c.text.clone()).is_some_and(|t| !t.trim().is_empty()))
            });
        let start = if wraps { columns } else { cursor.column };
        place(text, composed_from, (start, cursor.row), columns, rows)
    }

    fn prepare(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> Painting {
        let terminal = self.terminal.read(cx);
        let appearance = terminal.appearance().clone().with_font_size(terminal.font_size(cx));
        let frame = terminal.frame().clone();
        let (cell, inset) = appearance.measure(window, cx);
        let geometry = Geometry::new(bounds, cell, inset, appearance.padding_balance());
        self.geometry = Some(geometry);
        self.drop_printed(&frame);
        let (cells, composed_from) = self.cells(&frame, geometry.columns, geometry.rows);
        let mut painting = Painting { line_height: cell.height, ..Painting::default() };
        if cells.is_empty() {
            return painting;
        }

        let family = appearance.font_family().unwrap_or_else(|| cx.theme().mono_font_family());
        let mut font = font(family.clone());
        if !appearance.font_fallbacks().is_empty() {
            font.fallbacks = Some(FontFallbacks::from_fonts(appearance.font_fallbacks().to_vec()));
        }
        font.weight = appearance.font_weight();
        let size = appearance.font_size().unwrap_or_default();
        let (foreground, background) = (color(frame.colors.foreground()), color(frame.colors.background()));
        for placed in &cells {
            let end = covered_end(&frame, placed, geometry.columns);
            painting.quads.push((geometry.span_bounds(placed.column..end, placed.row), background));
        }
        for (index, placed) in cells.into_iter().enumerate() {
            let span = geometry.span_bounds(placed.column..placed.column + placed.width, placed.row);
            if index >= composed_from {
                let line = Bounds::new(
                    span.origin + point(px(0.), span.size.height - px(2.)),
                    gpui_kit::size(span.size.width, px(1.)),
                );
                painting.quads.push((line, foreground));
            }
            let run = TextRun {
                len: placed.text.len(),
                font: font.clone(),
                color: foreground,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window.text_system().shape_line(placed.text.into(), size, &[run], None);
            painting.glyphs.push((span.origin, line));
        }
        painting
    }
}

impl EntityInputHandler for Composition {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let text: Vec<u16> = self.marked.encode_utf16().collect();
        let end = range.end.min(text.len());
        let start = range.start.min(end);
        if (start..end) != range {
            *adjusted = Some(start..end);
        }
        Some(String::from_utf16_lossy(&text[start..end]))
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let end = self.marked.encode_utf16().count();
        Some(UTF16Selection { range: end..end, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.marked.is_empty()).then(|| 0..self.marked.encode_utf16().count())
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::input_method::note_arrival();
        self.set_marked("", window, cx);
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::input_method::note_arrival();
        self.commit(text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::input_method::note_arrival();
        self.set_marked(text, window, cx);
    }

    /// Where the candidate window goes: the cell of the character at the start of the range.
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let geometry = self.geometry?;
        let frame = self.terminal.read(cx).frame().clone();
        let (cells, composed_from) = self.cells(&frame, geometry.columns, geometry.rows);
        let mut offset = 0;
        for placed in cells.iter().skip(composed_from) {
            offset += placed.text.encode_utf16().count();
            if range.start < offset {
                return Some(geometry.span_bounds(placed.column..placed.column + placed.width, placed.row));
            }
        }
        let (column, row) = match cells.last() {
            Some(last) => (last.column + last.width, last.row),
            None => (frame.cursor.column, frame.cursor.row),
        };
        let last_column = geometry.columns.saturating_sub(1);
        Some(geometry.cell_bounds(column.min(last_column), row))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

/// One character and its cells.
#[derive(Clone, Debug, PartialEq)]
struct Placed {
    text: String,
    column: u16,
    row: u16,
    width: u16,
}

/// `text` as the grid splits it, with the cells each character takes there.
fn graphemes(text: &str) -> Vec<(String, u16)> {
    let chars: Vec<char> = text.chars().collect();
    let mut rest = chars.as_slice();
    let mut out = Vec::new();
    while !rest.is_empty() {
        let (count, width) = grapheme_width(rest);
        let (head, tail) = rest.split_at(count.clamp(1, rest.len()));
        // A lone combining mark still needs a cell to be seen in.
        out.push((head.iter().collect(), u16::from(width.max(1))));
        rest = tail;
    }
    out
}

/// Lays `text` out from `start`, wrapping at the right edge as the grid does. Text that would pass
/// the last row, where the grid would scroll, stays on it: its end, up to the right edge.
/// `composed_from` is an index into `text`; the returned one is for the cells that are left.
fn place(
    text: Vec<(String, u16)>,
    composed_from: usize,
    start: (u16, u16),
    columns: u16,
    rows: u16,
) -> (Vec<Placed>, usize) {
    let (mut column, mut row) = start;
    let mut cells = Vec::with_capacity(text.len());
    for (text, width) in text {
        if column + width > columns {
            (column, row) = (0, row + 1);
        }
        cells.push(Placed { text, column, row, width });
        column += width;
    }
    if row < rows {
        return (cells, composed_from);
    }
    let mut end = columns;
    let mut first = cells.len();
    while first > 0 && cells[first - 1].width <= end {
        first -= 1;
        end -= cells[first].width;
        (cells[first].column, cells[first].row) = (end, rows - 1);
    }
    cells.drain(..first);
    (cells, composed_from.saturating_sub(first))
}

/// The column after `placed`, one more when it would leave half of a wide character showing.
fn covered_end(frame: &TerminalFrame, placed: &Placed, columns: u16) -> u16 {
    let end = placed.column + placed.width;
    let cuts_wide = frame
        .rows
        .get(usize::from(placed.row))
        .and_then(|row| row.cells.get(usize::from(end)))
        .is_some_and(|cell| cell.spacer);
    if cuts_wide { (end + 1).min(columns) } else { end }
}

fn color(Rgb(r, g, b): Rgb) -> Hsla {
    rgb((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)).into()
}

/// 0 means no system key was seen yet (outside macOS), so it never counts as the same event.
fn same_key_event(ended: Option<u64>, seq: u64) -> bool {
    seq != 0 && ended == Some(seq)
}

#[cfg(test)]
#[path = "terminal_ime_tests.rs"]
mod tests;
