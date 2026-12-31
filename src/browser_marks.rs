//! What the user can do with the marks an agent draws on a page: remove them and answer the one that asks.
//!
//! The shapes are drawn in the page (`browser_runtime.js`), where page scripts can reach them, so they carry
//! nothing cozzle relies on. Everything the user presses is cozzle's own view: above the page where the system
//! allows it, else in the bars. The page only says where a mark is, and that is checked like any page data.

use super::*;
use crate::app::{OVERLAYS_ABOVE_PAGE, one_line};
use crate::i18n::tr_args;
use crate::marks::{self, Card, End, Question};
use serde_json::{Value, json};

/// How often the remove controls look where their marks are. They hide while a mark moves.
const FOLLOW: Duration = Duration::from_millis(200);
const READ_TIMEOUT: Duration = Duration::from_secs(2);
/// Longest list of places the page may hand over, in bytes.
const MAX_PLACES: usize = 32 * 1024;
/// Longest label shown in the list, in characters.
const LIST_LABEL: usize = 40;
const REMOVE_SIZE: f32 = 20.;
const CARD_GAP: f32 = 8.;
/// Below a mark the card needs at least this much room, else it goes above when there is more.
const CARD_ROOM: f32 = 190.;

/// A rectangle in CSS pixels of the page's visible part.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Area {
    fn from_json(value: &Value) -> Option<Self> {
        let n = |k: &str| value[k].as_f64().map(|n| n as f32).filter(|n| n.is_finite());
        Some(Self { x: n("x")?, y: n("y")?, w: n("w")?, h: n("h")? })
    }

    fn scaled(self, by: f32) -> Self {
        Self { x: self.x * by, y: self.y * by, w: self.w * by, h: self.h * by }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    mark: u64,
    area: Area,
    /// Where it was at the last look too.
    is_still: bool,
}

struct Asked {
    card: Entity<Card>,
    /// Where the mark was when it asked. The card stays there: a page that moves the mark must not be able
    /// to move a button under the pointer.
    near: Area,
    url: String,
    has_focus: bool,
    _ended: Subscription,
}

/// A mark that the user removed, for the agent that drew it.
struct Removed {
    by: Option<usize>,
    mark: u64,
    label: String,
}

#[derive(Default)]
pub(super) struct PageMarks {
    last: u64,
    asked: Option<Asked>,
    removed: Vec<Removed>,
    places: Vec<Place>,
    is_following: bool,
    is_list_open: bool,
    /// The card had the keyboard when it closed.
    gives_focus_back: bool,
}

impl PageMarks {
    /// Numbers the drawings of a restored tab that have none, and goes on after the highest.
    pub(super) fn number(&mut self, drawings: &mut [Value]) {
        self.last = drawings.iter().filter_map(|d| d["mark"].as_u64()).max().unwrap_or(0).max(self.last);
        for drawing in drawings.iter_mut().filter(|d| !d["mark"].is_u64()) {
            self.last += 1;
            if let Some(drawing) = drawing.as_object_mut() {
                drawing.insert("mark".into(), json!(self.last));
            }
        }
    }
}

/// The saved drawings as the page gets them.
pub(super) fn for_page(drawings: &[Value]) -> Value {
    let mut specs = drawings.to_vec();
    for spec in specs.iter_mut().filter_map(Value::as_object_mut) {
        spec.remove("by");
    }
    Value::Array(specs)
}

fn clear_script(mark: Option<u64>) -> String {
    format!("window.__cozzle ? window.__cozzle.draw({}) : {{ok:true,cleared:true}}", json!({ "shape": "clear", "mark": mark }))
}

/// The page's answer about where its marks are (`marks()`), compared with the last one.
fn places(answer: &str, before: &[Place]) -> Vec<Place> {
    if answer.len() > MAX_PLACES {
        return Vec::new();
    }
    let listed: Vec<Value> = serde_json::from_str(answer).unwrap_or_default();
    let place = |value: &Value| {
        let (mark, area) = (value["mark"].as_u64()?, Area::from_json(value)?);
        let is_still = before.iter().any(|b| b.mark == mark && b.area == area);
        Some(Place { mark, area, is_still })
    };
    listed.iter().take(marks::MAX_MARKS).filter_map(place).collect()
}

/// Left edge of a control `width` wide that wants to start at `x`, inside a page `room` wide.
fn within(x: f32, width: f32, room: f32) -> f32 {
    x.min(room - width).max(0.)
}

/// Where the card opens: its left edge, and the distance from the top (`Ok`) or from the bottom (`Err`) of a
/// page of `size`, with the height it may take. All of it stays inside the page's own area.
fn card_place(near: Area, size: (f32, f32)) -> (f32, Result<f32, f32>, f32) {
    let left = within(near.x, marks::CARD_WIDTH + CARD_GAP, size.0).max(CARD_GAP);
    let top = (near.y + near.h + CARD_GAP).clamp(CARD_GAP, size.1.max(CARD_GAP));
    let bottom = (size.1 - near.y + CARD_GAP).clamp(CARD_GAP, size.1.max(CARD_GAP));
    let (below, above) = (size.1 - top - CARD_GAP, size.1 - bottom - CARD_GAP);
    if CARD_ROOM <= below {
        (left, Ok(top), below)
    } else if CARD_ROOM <= above {
        (left, Err(bottom), above)
    } else {
        // The mark fills the page, or is out of view: the card lies over its end.
        (left, Err(CARD_GAP), (size.1 - 2. * CARD_GAP).max(0.))
    }
}

impl Browser {
    /// The number for a new mark, or why there cannot be one now.
    pub fn next_mark(&mut self, asks: bool, cx: &App) -> Result<u64, String> {
        if let Some(asked) = self.page_marks.asked.as_ref().filter(|_| asks) {
            let question = &asked.card.read(cx).question().text;
            return Err(format!("this tab already asks the user: \"{question}\". Wait for that answer first"));
        }
        if self.drawings.len() >= marks::MAX_MARKS {
            return Err(format!("the page has {} marks; run `cozzle browser draw clear` first", marks::MAX_MARKS));
        }
        self.page_marks.last += 1;
        Ok(self.page_marks.last)
    }

    /// Opens the card of `mark`, which the page has drawn and answered with `drawn`.
    #[allow(clippy::too_many_arguments)]
    pub fn ask_on_mark(
        &mut self,
        mark: u64,
        question: Question,
        who: String,
        asker: (Value, Option<usize>),
        drawn: &Value,
        reply: crate::ipc::Reply,
        cx: &mut Context<Self>,
    ) {
        // Two commands can pass `next_mark` before either gets here.
        if self.page_marks.asked.is_some() {
            drop(self.eval(&clear_script(Some(mark)), cx));
            reply.try_send(Err("this tab already asks the user. Wait for that answer first".into())).ok();
            return;
        }
        let card = cx.new(|cx| Card::new(mark, question, who, asker, reply, cx));
        let ended = cx.subscribe(&card, move |this: &mut Self, _, _: &End, cx| this.question_ended(mark, cx));
        self.page_marks.asked = Some(Asked {
            card,
            near: Area::from_json(&drawn["at"]).unwrap_or_default(),
            url: self.url(cx),
            has_focus: false,
            _ended: ended,
        });
        cx.notify();
    }

    fn question_ended(&mut self, mark: u64, cx: &mut Context<Self>) {
        if let Some(asked) = self.page_marks.asked.take() {
            self.page_marks.gives_focus_back = asked.has_focus;
        }
        drop(self.eval(&clear_script(Some(mark)), cx));
        cx.notify();
    }

    fn end_question(&self, end: End, cx: &mut Context<Self>) {
        if let Some(asked) = &self.page_marks.asked {
            asked.card.update(cx, |card, cx| card.end(end, cx));
        }
    }

    /// One beat of the command that waits. Returns whether `mark` still asks.
    pub fn still_asks(&self, mark: u64, is_tab_open: bool, timed_out: bool, cx: &mut Context<Self>) -> bool {
        let Some(asked) = self.page_marks.asked.as_ref().filter(|a| a.card.read(cx).mark() == mark) else {
            return false;
        };
        let card = &asked.card;
        // A page that only changes its address (`history.pushState`) sends no notice.
        let has_moved = !same_page(&self.url(cx), &asked.url);
        let end = if !is_tab_open || has_moved {
            End::Left
        } else if card.read(cx).is_abandoned() {
            End::Cleared
        } else if timed_out {
            End::Timeout
        } else {
            return true;
        };
        self.end_question(end, cx);
        false
    }

    /// The page moved: a question belongs to the document it was asked on.
    pub(super) fn leave_question(&self, new_document: bool, cx: &mut Context<Self>) {
        let is_same = |asked: &Asked| !new_document && same_page(&self.url(cx), &asked.url);
        if self.page_marks.asked.as_ref().is_some_and(|asked| !is_same(asked)) {
            self.end_question(End::Left, cx);
        }
    }

    /// Shown, hidden or covered: the card must have been in view for a moment before it takes an answer.
    pub(super) fn unsettle_question(&self, cx: &mut Context<Self>) {
        if let Some(asked) = &self.page_marks.asked {
            asked.card.update(cx, |card, _| card.unsettle());
        }
    }

    /// `draw clear [<mark>]`. The receiver gets the page's answer.
    pub fn clear_marks(&mut self, mark: Option<u64>, cx: &mut Context<Self>) -> Result<smol::channel::Receiver<String>, String> {
        let asked = self.page_marks.asked.as_ref().map(|a| a.card.read(cx).mark());
        let is_known = |mark: u64| asked == Some(mark) || self.drawings.iter().any(|d| d["mark"] == mark);
        if let Some(mark) = mark.filter(|&mark| !is_known(mark)) {
            return Err(format!("no mark {mark} on this tab"));
        }
        if asked.is_some() && (mark.is_none() || mark == asked) {
            self.end_question(End::Cleared, cx);
        }
        Ok(self.forget_marks(mark, cx))
    }

    fn forget_marks(&mut self, mark: Option<u64>, cx: &mut Context<Self>) -> smol::channel::Receiver<String> {
        self.drawings.retain(|d| mark.is_some_and(|mark| d["mark"] != mark));
        self.page_marks.is_list_open &= !self.drawings.is_empty();
        cx.notify();
        self.eval(&clear_script(mark), cx)
    }

    /// The user removes one mark, or all of them, and the agents that drew them hear of it.
    fn remove_marks(&mut self, mark: Option<u64>, cx: &mut Context<Self>) {
        let gone = self.drawings.iter().filter(|d| mark.is_none_or(|mark| d["mark"] == mark));
        let gone = gone.map(|d| Removed {
            by: d["by"].as_u64().map(|id| id as usize),
            mark: d["mark"].as_u64().unwrap_or_default(),
            label: drawing_text(d).to_owned(),
        });
        let gone = gone.collect::<Vec<_>>();
        self.page_marks.removed.extend(gone);
        // Nobody may ever ask for them, as after a restart of the agent.
        let extra = self.page_marks.removed.len().saturating_sub(marks::MAX_MARKS);
        self.page_marks.removed.drain(..extra);
        if mark.is_none() {
            self.end_question(End::Removed, cx);
        }
        drop(self.forget_marks(mark, cx));
    }

    /// Whether agent `by` has marks here, or had some that the user removed.
    pub fn has_marks_of(&self, by: Option<usize>) -> bool {
        self.page_marks.removed.iter().any(|r| r.by == by)
            || self.drawings.iter().any(|d| d["by"].as_u64().map(|id| id as usize) == by)
    }

    /// The marks of agent `by` that the user removed. Told once.
    pub fn take_removed_marks(&mut self, by: Option<usize>) -> Vec<Value> {
        let told = take_told(&mut self.page_marks.removed, by);
        told.into_iter().map(|r| json!({ "mark": r.mark, "label": r.label })).collect()
    }

    /// Keeps the remove controls on their marks for as long as there are marks.
    pub(super) fn follow_marks(&mut self, cx: &mut Context<Self>) {
        if !OVERLAYS_ABOVE_PAGE || self.page_marks.is_following {
            return;
        }
        self.page_marks.is_following = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(FOLLOW).await;
                let looked = this.update(cx, |this, cx| {
                    if this.drawings.is_empty() {
                        this.page_marks.is_following = false;
                        this.page_marks.places.clear();
                        return None;
                    }
                    Some(this.shown.then(|| this.eval("window.__cozzle ? window.__cozzle.marks() : []", cx)))
                });
                let Ok(Some(answer)) = looked else { return };
                let Some(answer) = answer else { continue };
                let timeout = cx.background_executor().timer(READ_TIMEOUT);
                let answer = smol::future::or(async { answer.recv().await.ok() }, async {
                    timeout.await;
                    None
                });
                let answer = answer.await.unwrap_or_default();
                let updated = this.update(cx, |this, cx| {
                    let now = places(&answer, &this.page_marks.places);
                    if now != this.page_marks.places {
                        this.page_marks.places = now;
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// With each frame: notes whether the card has the keyboard, and takes it over when the card is gone.
    pub(super) fn sync_question_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(asked) = &mut self.page_marks.asked {
            asked.has_focus = asked.card.read(cx).has_focus(window, cx);
        }
        if std::mem::take(&mut self.page_marks.gives_focus_back) {
            self.focus.focus(window, cx);
        }
    }

    /// Opens the list of marks. Only there while the page has some.
    pub(super) fn marks_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if self.drawings.is_empty() {
            return None;
        }
        let is_open = self.page_marks.is_list_open;
        Some(
            toolbar_button("browser-marks", "highlighter", tr("marks.tip"), None)
                .role(Role::Button)
                .aria_label(tr("marks.tip"))
                .aria_expanded(is_open)
                .tab_index(0)
                .when(is_open, |b| b.bg(theme::selection()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.page_marks.is_list_open = !this.page_marks.is_list_open;
                    cx.notify();
                })),
        )
    }

    /// The marks with a control to remove each, and all of them. Works from the keyboard, on every system.
    pub(super) fn marks_list(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.page_marks.is_list_open || self.drawings.is_empty() {
            return None;
        }
        let rows = self.drawings.iter().filter_map(|drawing| {
            let mark = drawing["mark"].as_u64()?;
            let name = mark_name(mark, drawing);
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .pl(px(8.))
                    .pr(px(3.))
                    .min_h(px(26.))
                    .rounded(px(theme::RADIUS_CONTROL))
                    .border_1()
                    .border_color(theme::border())
                    .text_size(px(theme::TEXT_SMALL))
                    .child(name.clone())
                    .child(
                        marks::remove_button(("mark-list-remove", mark), remove_label(&name))
                            .on_click(cx.listener(move |this, _, _, cx| this.remove_marks(Some(mark), cx))),
                    ),
            )
        });
        let rows = rows.collect::<Vec<_>>();
        Some(
            div()
                .id("mark-list")
                .flex_shrink_0()
                .max_h(px(140.))
                .overflow_y_scroll()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .px(px(12.))
                .py(px(8.))
                .border_b_1()
                .border_color(theme::border())
                .bg(theme::inspector())
                .children(rows)
                .child(
                    marks::button("mark-remove-all", tr("marks.remove_all"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.remove_marks(None, cx))),
                )
                .into_any_element(),
        )
    }

    /// The card in the bars, for a system whose web view covers everything drawn over it.
    pub(super) fn question_bar(&self) -> Option<AnyElement> {
        let asked = self.page_marks.asked.as_ref().filter(|_| !OVERLAYS_ABOVE_PAGE)?;
        let bar = div().flex_shrink_0().border_b_1().border_color(theme::border()).child(asked.card.clone());
        Some(bar.into_any_element())
    }

    /// The remove controls and the card above a page of `size`.
    pub(super) fn marks_above(&self, size: (f32, f32), cx: &mut Context<Self>) -> Vec<AnyElement> {
        // A pop-up over this page is what the user looks at.
        if !OVERLAYS_ABOVE_PAGE || self.panel.is_some() {
            return Vec::new();
        }
        let zoom = self.zoom as f32;
        let still = self.page_marks.places.iter().filter(|place| place.is_still);
        let mut out: Vec<AnyElement> = still
            .filter_map(|place| {
                let drawing = self.drawings.iter().find(|d| d["mark"] == place.mark)?;
                let area = place.area.scaled(zoom);
                let (x, y) = (area.x + area.w, area.y);
                let is_in_view = 0. <= x && area.x <= size.0 && 0. <= y + area.h && y <= size.1;
                is_in_view.then(|| self.remove_control(place.mark, drawing, (x, y), size, cx))
            })
            .collect();
        out.extend(self.page_marks.asked.as_ref().map(|asked| question_card(asked, zoom, size)));
        out
    }

    #[cfg(debug_assertions)]
    pub(super) fn marks_dump(&self, cx: &App) -> Value {
        let places = self.page_marks.places.iter().filter(|p| p.is_still);
        let asked = self.page_marks.asked.as_ref();
        json!({
            "places": places.map(|p| json!([p.mark, p.area.x, p.area.y, p.area.w, p.area.h])).collect::<Vec<_>>(),
            "drawn": self.drawings.iter().map(|d| d["mark"].clone()).collect::<Vec<_>>(),
            "asked": asked.map(|a| a.card.read(cx).mark()),
            "typing": asked.is_some_and(|a| a.has_focus),
        })
    }

    fn remove_control(
        &self,
        mark: u64,
        drawing: &Value,
        corner: (f32, f32),
        size: (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let control = marks::remove_button(("mark-remove", mark), remove_label(&mark_name(mark, drawing)))
            .rounded_full()
            .bg(theme::popover())
            .border_color(theme::border())
            .on_click(cx.listener(move |this, _, _, cx| this.remove_marks(Some(mark), cx)));
        let half = REMOVE_SIZE / 2.;
        deferred(
            div()
                .absolute()
                .left(px(within(corner.0 - half, REMOVE_SIZE, size.0)))
                .top(px(within(corner.1 - half, REMOVE_SIZE, size.1)))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(control),
        )
        .into_any_element()
    }
}

fn question_card(asked: &Asked, zoom: f32, size: (f32, f32)) -> AnyElement {
    let (left, edge, height) = card_place(asked.near.scaled(zoom), size);
    let width = marks::CARD_WIDTH.min((size.0 - 2. * CARD_GAP).max(0.));
    let card = div()
        .id("mark-question")
        .absolute()
        .left(px(left))
        .w(px(width))
        .max_h(px(height))
        .overflow_y_scroll()
        .rounded(px(theme::RADIUS_MENU))
        .border_1()
        .border_color(theme::border())
        .shadow_lg()
        .child(asked.card.clone());
    let card = match edge {
        Ok(top) => card.top(px(top)),
        Err(bottom) => card.bottom(px(bottom)),
    };
    deferred(card).into_any_element()
}

/// The words on a drawing.
fn drawing_text(drawing: &Value) -> &str {
    drawing["label"].as_str().or(drawing["text"].as_str()).unwrap_or_default()
}

fn mark_name(mark: u64, drawing: &Value) -> String {
    match one_line(drawing_text(drawing), LIST_LABEL) {
        name if name.is_empty() => tr_args("marks.unnamed", &[("n", &mark)]),
        name => name,
    }
}

fn remove_label(name: &str) -> String {
    format!("{}: {name}", tr("marks.remove"))
}

/// Takes out what tab `by` drew. A command that did not prove its tab has none and is told nothing, also not about
/// marks whose tab is not known any more.
fn take_told(removed: &mut Vec<Removed>, by: Option<usize>) -> Vec<Removed> {
    let (told, kept) = std::mem::take(removed).into_iter().partition(|r| by.is_some() && r.by == by);
    *removed = kept;
    told
}

#[cfg(test)]
mod tests {
    #[test]
    fn removed_marks_are_told_once_and_only_to_the_tab_that_drew_them() {
        use super::{Removed, take_told};
        let mark = |by, mark| Removed { by, mark, label: "here".into() };
        let mut removed = vec![mark(Some(1), 1), mark(Some(2), 2), mark(None, 3), mark(Some(1), 4)];
        let mut told = |by| take_told(&mut removed, by).iter().map(|r| r.mark).collect::<Vec<_>>();
        assert_eq!(told(None), [0; 0], "no proven tab");
        assert_eq!(told(Some(3)), [0; 0], "another tab");
        assert_eq!(told(Some(1)), [1, 4]);
        assert_eq!(told(Some(1)), [0; 0], "once");
        assert_eq!(removed.iter().map(|r| r.mark).collect::<Vec<_>>(), [2, 3], "the others wait for their tab");
    }

    use super::{Area, PageMarks, card_place, for_page, json, marks, places};

    #[test]
    fn a_place_shows_its_control_only_once_it_is_still() {
        let first = places(r#"[{"mark":1,"x":1,"y":2,"w":3,"h":4}]"#, &[]);
        assert!(!first[0].is_still);
        assert!(places(r#"[{"mark":1,"x":1,"y":2,"w":3,"h":4}]"#, &first)[0].is_still);
        assert!(!places(r#"[{"mark":1,"x":1,"y":9,"w":3,"h":4}]"#, &first)[0].is_still, "it moved");
    }

    /// The page can answer anything.
    #[test]
    fn a_page_cannot_flood_or_break_the_places() {
        for bad in ["", "null", "{}", r#"[{"mark":-1,"x":1,"y":1,"w":1,"h":1}]"#, r#"[{"mark":1,"x":"1"}]"#, "[1,null]"] {
            assert!(places(bad, &[]).is_empty(), "{bad}");
        }
        let one = r#"{"mark":1,"x":1,"y":1,"w":1,"h":1}"#;
        assert_eq!(places(&format!("[{}]", vec![one; 500].join(",")), &[]).len(), marks::MAX_MARKS);
        assert!(places(&format!("[{}]", vec![one; 5000].join(",")), &[]).is_empty());
    }

    /// A card outside the page's own area could cover the address, or the app.
    #[test]
    fn the_card_stays_inside_the_page() {
        let size = (800., 600.);
        let at = |x, y, w, h| card_place(Area { x, y, w, h }, size);
        assert_eq!(at(100., 100., 50., 20.), (100., Ok(128.), 464.));
        assert_eq!(at(100., 500., 50., 20.), (100., Err(108.), 484.), "above when there is no room below");
        for (x, y, w, h) in [(-1e9, -1e9, 1., 1.), (1e9, 1e9, 1., 1.), (0., 0., 800., 600.), (790., 0., 1e9, 1e9)] {
            let (left, edge, height) = at(x, y, w, h);
            assert!(0. <= left && left + marks::CARD_WIDTH <= size.0, "{left}");
            let from = edge.unwrap_or_else(|bottom| bottom);
            assert!(0. <= from && from + height <= size.1, "{from} {height}");
        }
        let (left, _, height) = card_place(Area::default(), (0., 0.));
        assert!(0. <= left && 0. <= height, "a pane that is not drawn yet");
    }

    #[test]
    fn restored_marks_keep_their_numbers_and_new_ones_go_on() {
        let mut marks = PageMarks::default();
        let mut drawings = [json!({ "shape": "box", "mark": 7, "by": 3 }), json!({ "shape": "line" })];
        marks.number(&mut drawings);
        assert_eq!((&drawings[0]["mark"], &drawings[1]["mark"], marks.last), (&json!(7), &json!(8), 8));
        assert_eq!(for_page(&drawings)[0], json!({ "shape": "box", "mark": 7 }), "the page does not get the agent");
    }
}
