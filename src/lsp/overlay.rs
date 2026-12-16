//! What the editor shows on top of its text for language features: problem underlines,
//! gutter marks and end-of-line messages, the problem count, and one hover card that holds
//! the problems under the pointer and the symbol's info together.
//!
//! The editor's own hover and problem popovers are not used: the hover provider hands its
//! answer here instead, and problems go into text decorations rather than the editor's
//! diagnostic set (which would open its own popover).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::input::{EditorState, RopeExt as _, TextDecoration, TextDecorationCollection};
use gpui_kit::component::text::TextView;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::tr;

/// The pointer rests this long on a word before the card opens (the editor waits 150 ms more).
pub const HOVER_DELAY: Duration = Duration::from_millis(200);
const CARD_MAX_W: f32 = 520.;
const CARD_MAX_H: f32 = 320.;
/// End-of-line problem messages are cut to this many characters.
const INLINE_CHARS: usize = 120;
/// The severity icon in the gutter, small enough to stay left of the line numbers.
const GUTTER_ICON: f32 = 10.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Error,
    Warning,
    Info,
    Hint,
}

impl Severity {
    pub fn color(self) -> Rgba {
        match self {
            Severity::Error => crate::theme::deleted(),
            Severity::Warning => crate::theme::modified(),
            Severity::Info => crate::theme::accent(),
            Severity::Hint => crate::theme::text_muted(),
        }
    }

    /// A shape per severity, so the mark does not rely on color alone (status-dots.md).
    pub fn icon(self) -> &'static str {
        match self {
            Severity::Error => "circle-x",
            Severity::Warning => "triangle-alert",
            Severity::Info | Severity::Hint => "info",
        }
    }

    /// The English name agents read (`cozzle diagnostics`).
    pub fn name(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
            Severity::Hint => "hint",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Severity::Error => tr("lsp.severity.error"),
            Severity::Warning => tr("lsp.severity.warning"),
            Severity::Info => tr("lsp.severity.info"),
            Severity::Hint => tr("lsp.severity.hint"),
        }
    }
}

/// One problem in editor byte offsets.
#[derive(Clone, Debug, PartialEq)]
pub struct Diag {
    pub range: Range<usize>,
    pub severity: Severity,
    pub message: String,
    /// Source and code, such as `rustc E0308`. Empty when the server names neither.
    pub origin: String,
}

/// The first line of a message, cut to `max` characters with an ellipsis.
pub fn first_line(message: &str, max: usize) -> String {
    let line = message.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    if line.chars().count() <= max {
        return line.to_owned();
    }
    let cut: String = line.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// The hover text has something beyond the hovered name itself.
pub fn useful_hover(markdown: &str, word: &str) -> bool {
    let plain: String = markdown
        .lines()
        .filter(|l| !l.trim_start().starts_with("```") && l.trim() != "---")
        .collect::<Vec<_>>()
        .join(" ");
    let plain = plain.trim().trim_matches('`').trim();
    !plain.is_empty() && plain != word
}

/// A hover answer split into code blocks (with their language) and the prose between them.
#[derive(Debug, PartialEq)]
pub enum Part {
    Code { lang: String, code: String },
    Text(String),
}

pub fn split_markdown(markdown: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut code: Option<(String, String)> = None;
    let flush = |text: &mut String, parts: &mut Vec<Part>| {
        // Rules between sections are drawn as dividers, not text.
        let kept: Vec<&str> = text.lines().filter(|l| l.trim() != "---").collect();
        let t = kept.join("\n").trim().to_owned();
        if !t.is_empty() {
            parts.push(Part::Text(t));
        }
        text.clear();
    };
    for line in markdown.lines() {
        let fence = line.trim_start().strip_prefix("```");
        match (&mut code, fence) {
            (None, Some(lang)) => {
                flush(&mut text, &mut parts);
                code = Some((lang.trim().to_owned(), String::new()));
            }
            (Some(_), Some(_)) => {
                let (lang, body) = code.take().unwrap_or_default();
                let body = body.trim_end().to_owned();
                if !body.trim().is_empty() {
                    parts.push(Part::Code { lang, code: body });
                }
            }
            (Some((_, body)), None) => {
                body.push_str(line);
                body.push('\n');
            }
            (None, None) => {
                text.push_str(line);
                text.push('\n');
            }
        }
    }
    if let Some((lang, body)) = code {
        parts.push(Part::Code { lang, code: body.trim_end().to_owned() });
    }
    flush(&mut text, &mut parts);
    parts
}

/// What the card shows: problems under the pointer and the symbol info, for the text at `range`.
struct Shown {
    range: Range<usize>,
    diags: Vec<Diag>,
    parts: Vec<Part>,
    /// Syntax colors of each code part, worked out once when the card opens.
    styles: Vec<Vec<(Range<usize>, HighlightStyle)>>,
}

pub struct Overlay {
    editor: WeakEntity<EditorState>,
    /// Language of the file, for highlighting signatures.
    language: String,
    pub(super) diags: Rc<Vec<Diag>>,
    decorations: Option<TextDecorationCollection>,
    shown: Option<Shown>,
    /// The pointer is over the card.
    in_card: bool,
    /// Quick fixes are offered by the server.
    pub(super) fixes: bool,
    /// From the last paint: overlay origin and, per problem line, (row, end of line, line height).
    origin: Rc<Cell<Point<Pixels>>>,
    marks: Rc<RefCell<Vec<(usize, Point<Pixels>, Pixels)>>>,
    card_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

thread_local! {
    static OVERLAYS: RefCell<HashMap<EntityId, Entity<Overlay>>> = RefCell::new(HashMap::new());
    /// Settings → Editor → show problems at the end of the line.
    pub static INLINE: Cell<bool> = const { Cell::new(true) };
}

pub fn create(editor: &Entity<EditorState>, language: &str, cx: &mut App) -> Entity<Overlay> {
    let key = editor.entity_id();
    let view = cx.new(|cx: &mut Context<Overlay>| {
        cx.observe(editor, |_, _, cx| cx.notify()).detach();
        Overlay {
            editor: editor.downgrade(),
            language: language.to_owned(),
            diags: Rc::new(Vec::new()),
            decorations: None,
            shown: None,
            in_card: false,
            fixes: false,
            origin: Rc::new(Cell::new(Point::default())),
            marks: Rc::new(RefCell::new(Vec::new())),
            card_bounds: Rc::new(Cell::new(None)),
        }
    });
    OVERLAYS.with(|o| o.borrow_mut().insert(key, view.clone()));
    cx.observe_release(editor, move |_, _| {
        OVERLAYS.with(|o| o.borrow_mut().remove(&key));
    })
    .detach();
    view
}

/// Esc in the editor closes the card.
pub fn hide_card(editor: EntityId, cx: &mut App) {
    if let Some(view) = view_of(editor) {
        view.update(cx, |this, cx| this.hide(cx));
    }
}

pub fn view_of(editor: EntityId) -> Option<Entity<Overlay>> {
    OVERLAYS.with(|o| o.borrow().get(&editor).cloned())
}

impl Overlay {
    /// New problems from the server: underline them and redraw.
    pub(super) fn set_diags(&mut self, mut diags: Vec<Diag>, cx: &mut Context<Self>) {
        diags.sort_by_key(|d| (d.range.start, d.severity));
        let Some(editor) = self.editor.upgrade() else {
            return;
        };
        let decorations: Vec<TextDecoration> = diags
            .iter()
            .map(|d| TextDecoration::new(d.range.clone(), underline(d.severity)))
            .collect();
        match &self.decorations {
            Some(collection) => collection.set(decorations, cx),
            None => {
                let collection = editor.update(cx, |state, cx| {
                    state.create_decorations_collection(decorations, cx)
                });
                self.decorations = Some(collection);
            }
        }
        self.diags = Rc::new(diags);
        cx.notify();
    }

    /// The hover provider's answer for the word at `offset` (`None`: no server answer).
    pub(super) fn hovered(
        &mut self,
        offset: usize,
        hover: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.in_card {
            return;
        }
        let Some(editor) = self.editor.upgrade() else {
            return;
        };
        let state = editor.read(cx);
        let word = state.text().word_range(offset);
        let diags = diags_at(&self.diags, offset);
        let word_text = word
            .as_ref()
            .map(|w| state.text().slice(w.clone()).to_string())
            .unwrap_or_default();
        let parts = hover
            .filter(|h| word.is_some() && useful_hover(h, &word_text))
            .map(|h| split_markdown(&h))
            .unwrap_or_default();
        let range = diags
            .first()
            .map(|d| d.range.clone())
            .or(word)
            .unwrap_or(offset..offset);
        let styles = parts
            .iter()
            .map(|p| match p {
                Part::Code { lang, code } => {
                    let lang = if lang.is_empty() { self.language.as_str() } else { lang };
                    highlight(lang, code, cx)
                }
                Part::Text(_) => Vec::new(),
            })
            .collect();
        self.shown = (!diags.is_empty() || !parts.is_empty()).then_some(Shown {
            range,
            diags,
            parts,
            styles,
        });
        cx.notify();
    }

    /// A signature card at `offset`, from signature help markdown.
    pub(super) fn show_signature(&mut self, offset: usize, markdown: &str, cx: &mut Context<Self>) {
        if self.in_card {
            return;
        }
        let parts = split_markdown(markdown);
        let styles = parts
            .iter()
            .map(|p| match p {
                Part::Code { lang, code } => {
                    let lang = if lang.is_empty() { self.language.as_str() } else { lang };
                    highlight(lang, code, cx)
                }
                Part::Text(_) => Vec::new(),
            })
            .collect();
        self.shown = (!parts.is_empty()).then_some(Shown {
            range: offset..offset,
            diags: Vec::new(),
            parts,
            styles,
        });
        cx.notify();
    }

    pub(super) fn hide(&mut self, cx: &mut Context<Self>) {
        if self.shown.take().is_some() {
            self.in_card = false;
            cx.notify();
        }
    }

    pub fn editor_entity(&self) -> Option<Entity<EditorState>> {
        self.editor.upgrade()
    }

    /// Whether the card is open (for tests through the state dump).
    #[cfg_attr(not(debug_assertions), allow(dead_code))] // debug-build test input and state dumps only
    pub fn card_open(&self) -> bool {
        self.shown.is_some()
    }

    pub fn counts(&self) -> (usize, usize) {
        severity_counts(&self.diags)
    }
}

/// Problems touching `offset`. An empty range still counts its one character.
fn diags_at(diags: &[Diag], offset: usize) -> Vec<Diag> {
    diags
        .iter()
        .filter(|d| d.range.start <= offset && offset <= d.range.end.max(d.range.start + 1))
        .cloned()
        .collect()
}

/// (errors, warnings).
fn severity_counts(diags: &[Diag]) -> (usize, usize) {
    diags.iter().fold((0, 0), |(e, w), d| match d.severity {
        Severity::Error => (e + 1, w),
        Severity::Warning => (e, w + 1),
        _ => (e, w),
    })
}

fn underline(severity: Severity) -> HighlightStyle {
    HighlightStyle {
        underline: Some(UnderlineStyle {
            thickness: px(1.),
            color: Some(severity.color().into()),
            wavy: severity != Severity::Hint,
        }),
        ..Default::default()
    }
}

impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(editor) = self.editor.upgrade() else {
            return div();
        };
        // The most severe problem of each line.
        let mut by_row: HashMap<usize, &Diag> = HashMap::new();
        {
            let text = editor.read(cx).text();
            for d in self.diags.iter() {
                let row = text.offset_to_position(d.range.start.min(text.len())).line as usize;
                let best = by_row.entry(row).or_insert(d);
                if d.severity < best.severity {
                    *best = d;
                }
            }
        }
        let rows: Vec<usize> = by_row.keys().copied().collect();
        let (origin, marks, view) = (self.origin.clone(), self.marks.clone(), cx.entity().downgrade());
        let card_bounds = self.card_bounds.clone();
        let probe_editor = editor.clone();
        let probe = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                origin.set(bounds.origin);
                // The editor painted just before this, so its layout is this frame's.
                let state = probe_editor.read(cx);
                let mut fresh = Vec::new();
                if let Some(visible) = state.text_bounds() {
                    let text = state.text();
                    for row in &rows {
                        if *row >= text.lines_len() {
                            continue;
                        }
                        let eol = text.line_end_offset(*row);
                        if let Some(end) = state.range_to_bounds(&(eol..eol))
                            && end.top() >= visible.top()
                            && end.bottom() <= visible.bottom()
                        {
                            fresh.push((*row, end.top_right() - bounds.origin, end.size.height));
                        }
                    }
                }
                fresh.sort_by_key(|m| m.0);
                if *marks.borrow() != fresh {
                    *marks.borrow_mut() = fresh;
                    let _ = view.update(cx, |_, cx| cx.notify());
                }
                // Close the card when the pointer leaves both the editor and the card.
                let leave = view.clone();
                let card = card_bounds.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let in_card = card.get().is_some_and(|b| b.contains(&event.position));
                    if !bounds.contains(&event.position) && !in_card {
                        let _ = leave.update(cx, |this, cx| this.hide(cx));
                    }
                });
            },
        )
        .absolute()
        .size_full();

        let marks = self.marks.borrow().clone();
        let inline = INLINE.with(Cell::get);
        let cursor_row = editor.read(cx).cursor_position().line as usize;
        let mut layer = div().absolute().inset_0().overflow_hidden().child(probe);
        for (row, end, height) in &marks {
            let Some(d) = by_row.get(row) else { continue };
            let color = d.severity.color();
            // A small severity icon in the gutter's left edge.
            layer = layer.child(
                svg()
                    .path(format!("icons/{}.svg", d.severity.icon()))
                    .absolute()
                    .left(px(2.))
                    .top(end.y + (*height - px(GUTTER_ICON)) / 2.)
                    .size(px(GUTTER_ICON))
                    .text_color(color),
            );
            // The message after the line, dim; skipped on hints and when turned off.
            if inline && d.severity != Severity::Hint {
                layer = layer.child(
                    div()
                        .absolute()
                        .left(end.x + px(32.))
                        .top(end.y)
                        .h(*height)
                        .flex()
                        .items_center()
                        .whitespace_nowrap()
                        .font_family(crate::theme::UI_FONT)
                        .text_size(px(crate::theme::TEXT_SMALL))
                        .text_color(color)
                        .opacity(if *row == cursor_row { 0.9 } else { 0.6 })
                        .child(first_line(&split_code_spans(&d.message).0, INLINE_CHARS)),
                );
            }
        }
        layer = layer.child(self.render_count(&editor));
        if let Some(card) = self.render_card(&editor, window, cx) {
            layer = layer.child(card);
        }
        layer
    }
}

impl Overlay {
    /// Error and warning count at the bottom right. Clicking goes to the next problem.
    fn render_count(&self, editor: &Entity<EditorState>) -> AnyElement {
        let (errors, warnings) = self.counts();
        if errors + warnings == 0 {
            return div().into_any_element();
        }
        let count = |mark: &'static str, n: usize, color: Rgba| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(div().text_color(color).child(mark))
                .child(n.to_string())
        };
        let editor = editor.clone();
        div()
            .absolute()
            .right(px(16.))
            .bottom(px(8.))
            .child(
                div()
                    .id("editor-problems")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .h(px(crate::theme::CONTROL_H))
                    .rounded(px(crate::theme::RADIUS_CONTROL))
                    .bg(crate::theme::popover())
                    .border_1()
                    .border_color(crate::theme::border())
                    .text_size(px(crate::theme::TEXT_SMALL))
                    .text_color(crate::theme::text_secondary())
                    .cursor_pointer()
                    .hover(|d| d.bg(crate::theme::control_hover()))
                    .when(errors > 0, |d| {
                        d.child(count("✕", errors, Severity::Error.color()))
                    })
                    .when(warnings > 0, |d| {
                        d.child(count("⚠", warnings, Severity::Warning.color()))
                    })
                    .tooltip(crate::app::tip(tr("editor.key.next_problem")))
                    .on_click(move |_, window, cx| {
                        editor.update(cx, |state, cx| {
                            crate::code_editor::go_to_problem(state, true, window, cx)
                        })
                    }),
            )
            .into_any_element()
    }

    fn render_card(
        &self,
        editor: &Entity<EditorState>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shown = self.shown.as_ref()?;
        let word = editor.read(cx).range_to_bounds(&shown.range)?;
        let viewport = window.viewport_size();
        // Below the word when it fits, otherwise above; never over the word itself.
        let below = viewport.height - word.bottom() >= px(CARD_MAX_H + 16.)
            || viewport.height - word.bottom() >= word.top();
        let (anchor, at) = if below {
            (Anchor::TopLeft, point(word.left(), word.bottom() + px(4.)))
        } else {
            (Anchor::BottomLeft, point(word.left(), word.top() - px(4.)))
        };
        let mut body = div()
            .id("hover-card-body")
            .max_h(px(CARD_MAX_H))
            .overflow_y_scroll()
            .flex()
            .flex_col();
        let mut first = true;
        let mut divider = |body: Stateful<Div>| {
            let d = if first { body } else { body.child(div().h(px(1.)).bg(crate::theme::border())) };
            first = false;
            d
        };
        for (ix, d) in shown.diags.iter().enumerate() {
            body = divider(body).child(self.diag_section(ix, d, editor, cx));
        }
        for (ix, part) in shown.parts.iter().enumerate() {
            body = divider(body).child(match part {
                Part::Code { code, .. } => code_section(code, shown.styles[ix].clone()),
                Part::Text(text) => div()
                    .px(px(12.))
                    .py(px(8.))
                    .text_size(px(crate::theme::TEXT))
                    .text_color(crate::theme::text_secondary())
                    .child(TextView::markdown(("hover-doc", ix), text.clone()).selectable(true))
                    .into_any_element(),
            });
        }
        let bounds = self.card_bounds.clone();
        let card = div()
            .id("hover-card")
            .occlude()
            .min_w(px(160.))
            .max_w(px(CARD_MAX_W))
            .rounded(px(crate::theme::RADIUS_MENU))
            .bg(crate::theme::popover())
            .border_1()
            .border_color(crate::theme::border())
            .shadow_lg()
            .font_family(crate::theme::UI_FONT)
            .overflow_hidden()
            .on_hover(cx.listener(|this, inside: &bool, _, cx| {
                this.in_card = *inside;
                if !*inside {
                    this.hide(cx);
                }
            }))
            .child(body)
            .child(
                canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            );
        Some(
            deferred(
                anchored()
                    .position(at)
                    .anchor(anchor)
                    .snap_to_window_with_margin(px(8.))
                    .child(card),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    fn diag_section(
        &self,
        ix: usize,
        d: &Diag,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let message = d.message.clone();
        let start = d.range.start;
        let fix_editor = editor.clone();
        div()
            .px(px(12.))
            .py(px(10.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        svg()
                            .path(format!("icons/{}.svg", d.severity.icon()))
                            .flex_shrink_0()
                            .mt(px(2.))
                            .size(px(12.))
                            .text_color(d.severity.color()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .text_size(px(crate::theme::TEXT))
                            .text_color(crate::theme::text())
                            .children(d.message.trim_end().lines().map(|l| match l.trim() {
                                "" => div().h(px(6.)),
                                _ => div().child(code_spans(l)),
                            })),
                    ),
            )
            .child(
                div()
                    .pl(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(crate::theme::TEXT_CAPTION))
                    .text_color(crate::theme::text_muted())
                    .child(div().flex_1().child(if d.origin.is_empty() {
                        d.severity.label().to_owned()
                    } else {
                        format!("{} · {}", d.severity.label(), d.origin)
                    }))
                    .when(self.fixes, |row| {
                        row.child(
                            card_button(("hover-fix", ix), tr("lsp.card.quick_fix")).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                    this.hide(cx);
                                    quick_fix_at(&fix_editor, start, window, cx);
                                }),
                            ),
                        )
                    })
                    .child(
                        card_button(("hover-agent", ix), tr("editor.agent.fix")).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                this.hide(cx);
                                window.dispatch_action(
                                    Box::new(crate::code_editor::FixWithAgent(start)),
                                    cx,
                                );
                            }),
                        ),
                    )
                    .child(card_button(("hover-copy", ix), tr("common.copy")).on_mouse_down(
                        MouseButton::Left,
                        move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(message.clone())),
                    )),
            )
            .into_any_element()
    }

}

fn code_section(code: &str, styles: Vec<(Range<usize>, HighlightStyle)>) -> AnyElement {
    div()
        .id("hover-code")
        .px(px(12.))
        .py(px(8.))
        .overflow_x_scroll()
        .font_family(crate::theme::mono_font())
        .text_size(px(crate::theme::TEXT_SMALL))
        .text_color(crate::theme::text())
        .child(StyledText::new(code.to_owned()).with_highlights(styles))
        .into_any_element()
}

/// `text` with its `code` spans shown as code: backticks dropped, a tinted background.
pub fn split_code_spans(text: &str) -> (String, Vec<Range<usize>>) {
    let mut out = String::new();
    let mut spans = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('`') {
        let Some(close) = rest[open + 1..].find('`') else { break };
        out.push_str(&rest[..open]);
        let start = out.len();
        out.push_str(&rest[open + 1..open + 1 + close]);
        if out.len() > start {
            spans.push(start..out.len());
        }
        rest = &rest[open + close + 2..];
    }
    out.push_str(rest);
    (out, spans)
}

fn code_spans(text: &str) -> StyledText {
    let (plain, spans) = split_code_spans(text);
    let style = HighlightStyle {
        background_color: Some(crate::theme::control().into()),
        color: Some(crate::theme::text().into()),
        ..Default::default()
    };
    StyledText::new(plain).with_highlights(spans.into_iter().map(|r| (r, style)))
}

/// A button in the hover card. Card buttons act on press: the card is a transient popup that
/// may close or rebuild before the release.
fn card_button(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .px(px(8.))
        .h(px(crate::theme::CONTROL_H))
        .flex()
        .items_center()
        .rounded(px(crate::theme::RADIUS_CONTROL))
        .bg(crate::theme::control())
        .hover(|d| d.bg(crate::theme::control_hover()))
        .text_size(px(crate::theme::TEXT_SMALL))
        .text_color(crate::theme::text())
        .cursor_pointer()
        .child(label)
}

/// Puts the cursor on the problem and opens the editor's fix list there.
fn quick_fix_at(editor: &Entity<EditorState>, offset: usize, window: &mut Window, cx: &mut App) {
    editor.update(cx, |state, cx| {
        let position = state.text().offset_to_position(offset);
        state.set_cursor_position(position, window, cx);
        state.focus_handle(cx).focus(window, cx);
    });
    window.dispatch_action(Box::new(gpui_kit::component::input::ToggleCodeActions), cx);
}

/// Syntax colors for a signature, from the editor's highlight theme.
fn highlight(lang: &str, code: &str, cx: &App) -> Vec<(Range<usize>, HighlightStyle)> {
    use gpui_kit::component::highlighter::SyntaxHighlighter;
    let theme = gpui_kit::component::Theme::global(cx).highlight_theme.clone();
    thread_local! {
        // Building a grammar's queries is slow; keep one highlighter per language.
        static CACHE: RefCell<HashMap<String, SyntaxHighlighter>> = RefCell::new(HashMap::new());
    }
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let highlighter = cache
            .entry(lang.to_owned())
            .or_insert_with(|| SyntaxHighlighter::new(lang));
        let rope = gpui_kit::component::input::Rope::from_str(code);
        highlighter.update(None, &rope, None);
        highlighter.styles(&(0..code.len()), theme.as_ref())
    })
}

#[cfg(test)]
mod tests {
    use super::{Diag, Part, Severity, diags_at, first_line, severity_counts, split_markdown, useful_hover};

    fn diag(range: std::ops::Range<usize>, severity: Severity) -> Diag {
        Diag { range, severity, message: String::new(), origin: String::new() }
    }

    #[test]
    fn hover_finds_problems_touching_the_pointer() {
        let diags = [diag(4..8, Severity::Error), diag(10..10, Severity::Hint)];
        let at = |offset| diags_at(&diags, offset).len();
        assert_eq!((at(3), at(4), at(8), at(9)), (0, 1, 1, 0));
        // An empty range is hovered on its one character.
        assert_eq!((at(10), at(11), at(12)), (1, 1, 0));
    }

    #[test]
    fn counts_only_errors_and_warnings() {
        let diags = [
            diag(0..1, Severity::Error),
            diag(0..1, Severity::Warning),
            diag(0..1, Severity::Warning),
            diag(0..1, Severity::Info),
            diag(0..1, Severity::Hint),
        ];
        assert_eq!(severity_counts(&diags), (1, 2));
        assert_eq!(severity_counts(&[]), (0, 0));
    }

    #[test]
    fn hints_get_a_straight_underline_and_labels_differ() {
        let wavy = |s| super::underline(s).underline.is_some_and(|u| u.wavy);
        assert!(wavy(Severity::Error) && wavy(Severity::Warning) && wavy(Severity::Info));
        assert!(!wavy(Severity::Hint));
        let labels = [Severity::Error, Severity::Warning, Severity::Info, Severity::Hint].map(Severity::label);
        let mut unique = labels.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), 4);
    }

    #[test]
    fn splits_signature_from_docs() {
        let md = "```rust\ncore_demo\n```\n\n```rust\nfn add(a: i32) -> i32\n```\n\n---\n\nAdds two numbers.";
        assert_eq!(
            split_markdown(md),
            vec![
                Part::Code { lang: "rust".into(), code: "core_demo".into() },
                Part::Code { lang: "rust".into(), code: "fn add(a: i32) -> i32".into() },
                Part::Text("Adds two numbers.".into()),
            ]
        );
        // An unclosed fence still yields its code.
        assert_eq!(
            split_markdown("```ts\nlet a\n"),
            vec![Part::Code { lang: "ts".into(), code: "let a".into() }]
        );
    }

    #[test]
    fn empty_or_name_only_hovers_are_useless() {
        assert!(!useful_hover("", "add"));
        assert!(!useful_hover("```rust\n\n```", "add"));
        assert!(!useful_hover("`add`", "add"));
        assert!(useful_hover("```rust\nfn add()\n```", "add"));
    }

    #[test]
    fn code_spans_lose_their_backticks() {
        let (text, spans) = super::split_code_spans("expected `i32`, found `&str`");
        assert_eq!(text, "expected i32, found &str");
        assert_eq!(spans, vec![9..12, 20..24]);
        assert_eq!(super::split_code_spans("a ` b").0, "a ` b");
    }

    #[test]
    fn inline_message_is_one_cut_line() {
        assert_eq!(first_line("\n  mismatched types\nexpected", 80), "mismatched types");
        assert_eq!(first_line("abcdefghij", 5), "abcd…");
    }
}

#[cfg(test)]
mod prop_tests {
    use super::{split_code_spans, split_markdown};
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn markdown_splits_never_panic(text in "[a가`*_#\\-\\[\\]()\n ]{0,40}") {
            split_markdown(&text);
            let (out, spans) = split_code_spans(&text);
            for span in spans {
                prop_assert!(out.get(span).is_some());
            }
        }
    }
}
