//! Marks over the confirmed app's window: the counterpart of `cozzle browser draw`, with the same shapes, colours,
//! label places, limits and answers. No system calls: `overlay` draws them.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::engine::{NodeId, Rect};
use super::rules::{asks_for_secret, plain_line};
pub use crate::marks_rules::{End, MAX_ANSWER, MAX_LABEL, MAX_MARKS, Question};

/// For what only the person may enter.
const INSTEAD: &str = "cozzle computer ask";
/// How long a question waits without `--timeout`, and at most.
pub const ASK_FOR: Duration = Duration::from_secs(600);
/// The colour without `--color`, as in the browser.
const COLOR: [u8; 3] = [0xFF, 0x2D, 0x55];
/// How often in a row an element may be missing before its mark goes, as in the browser.
const MAX_MISSES: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Rect,
    Box,
    Highlight,
    Ellipse,
    Line,
    Arrow,
    Text,
}

/// Where a mark is. Places count from the top left corner of the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Anchor {
    Node(NodeId),
    Place(Rect),
    /// From, to.
    Line([f64; 4]),
}

/// A mark as the agent asked for it, before its target is looked up.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub shape: Shape,
    /// A ref or `text:<label>`.
    pub target: Option<String>,
    /// The numbers of a shape without a target.
    pub place: Option<Anchor>,
    pub label: String,
    pub color: [u8; 3],
    pub question: Option<Question>,
    pub ask_for: Duration,
}

impl Spec {
    /// Reads what `draw_spec` in `commands.rs` makes of the command, with `ask`, `choices` and `timeout`.
    pub fn parse(args: &Value) -> Result<Self, String> {
        let text = |key: &str| args[key].as_str();
        let shape = match text("shape").unwrap_or_default() {
            "rect" => Shape::Rect,
            "box" => Shape::Box,
            "highlight" => Shape::Highlight,
            "ellipse" => Shape::Ellipse,
            "line" => Shape::Line,
            "arrow" => Shape::Arrow,
            "text" => Shape::Text,
            other => return Err(format!("unknown shape: {other}")),
        };
        let number = |key: &str| {
            args[key].as_f64().filter(|n| n.is_finite() && n.abs() < 100_000.).ok_or_else(|| format!("{key} is not a number"))
        };
        let target = text("target").map(str::to_owned);
        let place = match shape {
            _ if target.is_some() => None,
            Shape::Line | Shape::Arrow => Some(Anchor::Line([number("x1")?, number("y1")?, number("x2")?, number("y2")?])),
            Shape::Text => Some(Anchor::Place(Rect { x: number("x")?, y: number("y")?, w: 0., h: 0. })),
            _ => {
                let rect = Rect { x: number("x")?, y: number("y")?, w: number("w")?, h: number("h")? };
                if rect.w <= 0. || rect.h <= 0. {
                    return Err("width and height must be above 0".into());
                }
                Some(Anchor::Place(rect))
            }
        };
        let own = if shape == Shape::Text { text("text") } else { text("label") };
        let question = text("ask").map(|ask| Question::parse(ask, text("choices"), INSTEAD)).transpose()?;
        match &question {
            None if text("choices").is_some() => return Err("--choices needs --ask".into()),
            Some(_) if shape == Shape::Text => return Err("draw text takes no --ask; use a box or an arrow".into()),
            Some(_) if own.is_some() => return Err("use --ask without --label: the question is the text of the mark".into()),
            _ => {}
        }
        let label = plain_line(own.unwrap_or_default(), MAX_LABEL);
        if shape == Shape::Text && label.is_empty() {
            return Err("draw text <x> <y> <text>".into());
        }
        // A label can look like a field's own one.
        if asks_for_secret(&label) && label.contains('?') {
            return Err("a mark never asks for a password, code, key or card number".into());
        }
        let color = text("color").map_or(Ok(COLOR), parse_color)?;
        let ask_for = args["timeout"].as_u64().map_or(ASK_FOR, Duration::from_millis).min(ASK_FOR);
        Ok(Self { shape, target, place, label, color, question, ask_for })
    }
}

fn parse_color(text: &str) -> Result<[u8; 3], String> {
    let hex = text.trim_start_matches('#');
    let wide: String = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.to_owned() };
    let is_hex = wide.len() == 6 && wide.bytes().all(|b| b.is_ascii_hexdigit());
    let value = u32::from_str_radix(&wide, 16).ok().filter(|_| is_hex);
    let value = value.ok_or_else(|| format!("--color takes a colour such as #FF2D55, not {text}"))?;
    Ok([(value >> 16) as u8, (value >> 8) as u8, value as u8])
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub number: u64,
    /// The app's window it belongs to.
    pub window: u32,
    pub shape: Shape,
    pub anchor: Anchor,
    pub label: String,
    pub color: [u8; 3],
    pub question: Option<Question>,
    misses: u8,
}

/// The marks of one confirmation.
#[derive(Default)]
pub struct Marks {
    last: u64,
    all: Vec<Mark>,
    /// Those the person removed, until the agent was told.
    removed: Vec<Value>,
    /// The mark with a question, and when that ends.
    asking: Option<(u64, Instant)>,
    ended: Vec<(u64, Value)>,
}

impl Marks {
    pub fn all(&self) -> &[Mark] {
        &self.all
    }

    /// Adds a mark whose target was looked up. Returns its number.
    pub fn add(&mut self, spec: &Spec, anchor: Anchor, window: u32, now: Instant) -> Result<u64, String> {
        if self.all.len() >= MAX_MARKS {
            return Err(format!("{MAX_MARKS} marks are the most; `cozzle computer draw clear` first"));
        }
        if spec.question.is_some()
            && let Some(first) = self.question()
        {
            return Err(format!("a question already waits for the user: \"{}\". Wait for that answer first", first.text));
        }
        self.last += 1;
        let number = self.last;
        self.all.push(Mark {
            number,
            window,
            shape: spec.shape,
            anchor,
            label: spec.label.clone(),
            color: spec.color,
            question: spec.question.clone(),
            misses: 0,
        });
        if spec.question.is_some() {
            self.asking = Some((number, now + spec.ask_for));
        }
        Ok(number)
    }

    fn question(&self) -> Option<&Question> {
        let (number, _) = self.asking?;
        self.all.iter().find(|m| m.number == number)?.question.as_ref()
    }

    /// Takes a mark away. Its question ends as `end` says.
    fn drop(&mut self, number: u64, end: End) -> Option<Mark> {
        let at = self.all.iter().position(|m| m.number == number)?;
        let mark = self.all.remove(at);
        if let Some(question) = &mark.question {
            self.asking = None;
            self.ended.push((number, end.json(number, &question.text)));
        }
        Some(mark)
    }

    /// `draw clear`, of one mark or all.
    pub fn clear(&mut self, number: Option<u64>) -> Result<usize, String> {
        let numbers: Vec<u64> = self.all.iter().map(|m| m.number).filter(|n| number.is_none_or(|one| one == *n)).collect();
        if let (Some(number), true) = (number, numbers.is_empty()) {
            return Err(format!("there is no mark {number}"));
        }
        for number in &numbers {
            self.drop(*number, End::Cleared);
        }
        Ok(numbers.len())
    }

    /// The person removed a mark. The agent hears of it once.
    pub fn removed_by_person(&mut self, number: u64) {
        if let Some(mark) = self.drop(number, End::Removed) {
            let label = mark.question.map_or(mark.label, |q| q.text);
            self.removed.push(json!({ "mark": number, "label": label }));
        }
    }

    pub fn all_removed_by_person(&mut self) {
        let numbers: Vec<u64> = self.all.iter().map(|m| m.number).collect();
        numbers.into_iter().for_each(|number| self.removed_by_person(number));
    }

    /// The person's answer. What they write is one line, cut at the limit.
    pub fn answer(&mut self, number: u64, end: End) {
        let end = match end {
            End::Answered { answer, choice } => End::Answered { answer: answer_line(&answer), choice },
            end => end,
        };
        self.drop(number, end);
    }

    /// Ends what cannot wait any longer: a question past its time, and the marks of windows that are gone.
    pub fn sweep(&mut self, now: Instant, has_window: impl Fn(u32) -> bool) {
        if let Some((number, _)) = self.asking.filter(|(_, until)| now >= *until) {
            self.drop(number, End::Timeout);
        }
        let gone: Vec<u64> = self.all.iter().filter(|m| !has_window(m.window)).map(|m| m.number).collect();
        gone.into_iter().for_each(|number| drop(self.drop(number, End::Left)));
    }

    /// Notes whether the element of a mark was there. A mark whose element stays away goes.
    pub fn saw(&mut self, number: u64, is_there: bool) {
        let Some(mark) = self.all.iter_mut().find(|m| m.number == number) else { return };
        mark.misses = if is_there { 0 } else { mark.misses + 1 };
        if mark.misses >= MAX_MISSES {
            self.drop(number, End::Left);
        }
    }

    /// How the question of a mark ended, once.
    pub fn take_end(&mut self, number: u64) -> Option<Value> {
        let at = self.ended.iter().position(|(n, _)| *n == number)?;
        Some(self.ended.remove(at).1)
    }

    /// Adds what the person removed to an answer that is an object.
    pub fn tell_removed(&mut self, answer: &mut Value) {
        if !self.removed.is_empty() && answer.is_object() {
            answer["removedMarks"] = Value::Array(std::mem::take(&mut self.removed));
        }
    }
}

/// One line, cut at the limit.
fn answer_line(text: &str) -> String {
    plain_line(text, usize::MAX).chars().take(MAX_ANSWER).collect()
}

const LABEL_MARGIN: f64 = 4.;
const LABEL_GAP: f64 = 6.;
const LABEL_STACK_OFFSET: f64 = 10.;

/// Where a label of this size goes next to its box or point `own`, inside a window of size `view` and clear of
/// `taken`. True: it is away from its box and a thin line ties them. The places and their order are those of
/// `placeLabel` in `browser_runtime.js`.
pub fn place_label((w, h): (f64, f64), own: &Rect, (view_w, view_h): (f64, f64), taken: &[Rect]) -> (Rect, bool) {
    let put = |x: f64, y: f64| Rect {
        x: x.min(view_w - LABEL_MARGIN - w).max(LABEL_MARGIN),
        y: y.min(view_h - LABEL_MARGIN - h).max(LABEL_MARGIN),
        w,
        h,
    };
    let is_free = |r: &Rect| !taken.iter().any(|t| r.touches(t));
    let has_box = own.w > 0. && own.h > 0.;
    let above = put(own.x, own.y - LABEL_GAP - h);
    let beside = [above, put(own.x, own.y + own.h + LABEL_GAP)];
    let inside = has_box.then(|| put(own.x + LABEL_GAP, own.y + LABEL_GAP));
    let sides = [put(own.x + own.w + LABEL_GAP, own.y), put(own.x - LABEL_GAP - w, own.y)];
    let clear = |r: &&Rect| is_free(r) && !r.touches(own);
    if let Some(place) = beside.iter().find(clear).or(inside.as_ref().filter(|r| is_free(r))).or_else(|| sides.iter().find(clear)) {
        return (*place, false);
    }
    let step = h + LABEL_GAP;
    let rows = (1..).map(|k| f64::from(k) * step).take_while(|dy| *dy < view_h);
    let free_row = rows.flat_map(|dy| [dy, -dy]).map(|dy| put(above.x, above.y + dy)).find(|r| is_free(r) && !r.touches(own));
    if let Some(row) = free_row {
        return (row, true);
    }
    let stacked = taken.iter().filter(|t| above.touches(t)).count() as f64 * LABEL_STACK_OFFSET;
    (put(above.x + stacked, above.y + stacked), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(args: Value) -> Result<Spec, String> {
        Spec::parse(&args)
    }

    fn rect(more: &[(&str, Value)]) -> Value {
        let mut out = json!({ "shape": "rect", "x": 1.0, "y": 2.0, "w": 3.0, "h": 4.0 });
        for (key, value) in more {
            out[*key] = value.clone();
        }
        out
    }

    fn add(marks: &mut Marks, args: Value, now: Instant) -> Result<u64, String> {
        let spec = spec(args)?;
        let anchor = spec.place.clone().expect("a place");
        marks.add(&spec, anchor, 7, now)
    }

    #[test]
    fn reads_shapes_and_refuses_what_makes_no_mark() {
        let boxed = spec(json!({ "shape": "box", "target": "e3", "label": "here\n now", "color": "#0f8" })).unwrap();
        assert_eq!((boxed.target.as_deref(), boxed.label.as_str(), boxed.color), (Some("e3"), "here now", [0, 0xFF, 0x88]));
        let arrow = spec(json!({ "shape": "arrow", "x1": 0.0, "y1": 1.0, "x2": 2.0, "y2": 3.0 })).unwrap();
        assert_eq!(arrow.place, Some(Anchor::Line([0., 1., 2., 3.])));
        assert_eq!(spec(rect(&[])).unwrap().color, COLOR);
        for wrong in [
            json!({ "shape": "star" }),
            json!({ "shape": "rect", "x": 1.0 }),
            rect(&[("w", json!(0.0))]),
            rect(&[("color", json!("red"))]),
            rect(&[("color", json!("#+12345"))]),
            json!({ "shape": "text", "x": 1.0, "y": 1.0, "text": " " }),
            rect(&[("choices", json!("a|b"))]),
            rect(&[("ask", json!("Which?")), ("label", json!("x"))]),
            json!({ "shape": "text", "x": 1.0, "y": 1.0, "text": "a", "ask": "b" }),
        ] {
            assert!(spec(wrong.clone()).is_err(), "{wrong}");
        }
        assert_eq!(spec(rect(&[("label", json!("x".repeat(500)))])).unwrap().label.chars().count(), MAX_LABEL);
    }

    #[test]
    fn numbers_are_never_used_again_and_a_removed_mark_is_told_once() {
        let (mut marks, now) = (Marks::default(), Instant::now());
        let first = add(&mut marks, rect(&[("label", json!("one"))]), now).unwrap();
        let second = add(&mut marks, rect(&[("label", json!("two"))]), now).unwrap();
        marks.removed_by_person(first);
        marks.removed_by_person(first);
        assert_eq!(marks.clear(Some(second)), Ok(1));
        assert!(marks.clear(Some(second)).is_err());
        assert_eq!(add(&mut marks, rect(&[]), now), Ok(3));
        let mut text = json!("a value");
        marks.tell_removed(&mut text);
        assert_eq!(text, json!("a value"), "not an object, so it waits");
        let mut answer = json!({});
        marks.tell_removed(&mut answer);
        assert_eq!(answer["removedMarks"], json!([{ "mark": 1, "label": "one" }]), "not what the agent cleared itself");
        let mut next = json!({});
        marks.tell_removed(&mut next);
        assert_eq!(next, json!({}));
    }

    #[test]
    fn a_question_ends_in_one_way_and_takes_its_mark_along() {
        let start = Instant::now();
        let ask = |choices: Option<&str>| rect(&[("ask", json!("Which?")), ("choices", json!(choices)), ("timeout", json!(1000))]);
        type Ends = fn(&mut Marks, u64, Instant);
        let ways: [(&str, Ends); 6] = [
            ("answered", |m, n, _| m.answer(n, End::Answered { answer: "B\nC".into(), choice: Some(2) })),
            ("cancelled", |m, n, _| m.answer(n, End::Cancelled)),
            ("removed", |m, n, _| m.removed_by_person(n)),
            ("left", |m, _, now| m.sweep(now, |_| false)),
            ("cleared", |m, _, _| drop(m.clear(None))),
            ("timeout", |m, _, now| m.sweep(now + Duration::from_secs(1), |_| true)),
        ];
        for (result, end) in ways {
            let mut marks = Marks::default();
            let number = add(&mut marks, ask(Some("A|B")), start).unwrap();
            assert!(add(&mut marks, ask(None), start).unwrap_err().contains("Which?"), "one question at a time");
            marks.sweep(start, |_| true);
            assert_eq!(marks.take_end(number), None, "still waits");
            end(&mut marks, number, start);
            let said = marks.take_end(number).expect("ended");
            assert_eq!((&said["result"], &said["mark"], &said["request"]), (&json!(result), &json!(number), &json!("Which?")));
            assert_eq!(said["answer"], if result == "answered" { json!("B C") } else { Value::Null });
            assert_eq!(said["choice"], if result == "answered" { json!(2) } else { Value::Null });
            assert_eq!(said["note"].is_string(), result == "answered");
            assert!(marks.all().is_empty() && marks.take_end(number).is_none());
            marks.answer(number, End::Cancelled);
            assert!(marks.take_end(number).is_none(), "ends once");
            assert!(add(&mut marks, ask(None), start).is_ok(), "room for the next");
        }
    }

    #[test]
    fn a_long_answer_is_cut_and_an_element_that_stays_away_loses_its_mark() {
        let (mut marks, now) = (Marks::default(), Instant::now());
        let number = add(&mut marks, rect(&[("ask", json!("What?"))]), now).unwrap();
        marks.answer(number, End::Answered { answer: "가".repeat(900), choice: None });
        assert_eq!(marks.take_end(number).unwrap()["answer"].as_str().unwrap().chars().count(), MAX_ANSWER);
        let number = add(&mut marks, rect(&[]), now).unwrap();
        for _ in 1..MAX_MISSES {
            marks.saw(number, false);
        }
        marks.saw(number, true);
        assert_eq!(marks.all().len(), 1, "it came back");
        for _ in 0..MAX_MISSES {
            marks.saw(number, false);
        }
        assert!(marks.all().is_empty());
    }

    #[test]
    fn there_is_an_end_to_marks() {
        let (mut marks, now) = (Marks::default(), Instant::now());
        for _ in 0..MAX_MARKS {
            add(&mut marks, rect(&[]), now).unwrap();
        }
        assert!(add(&mut marks, rect(&[]), now).is_err());
    }

    #[test]
    fn labels_stay_in_the_window_and_off_each_other() {
        let view = (400., 300.);
        let own = Rect { x: 100., y: 100., w: 80., h: 40. };
        let (above, _) = place_label((60., 20.), &own, view, &[]);
        assert_eq!((above.x, above.y), (100., 74.));
        let mut taken = vec![own];
        // As many as have room in this window.
        for _ in 0..8 {
            let (at, _) = place_label((60., 20.), &own, view, &taken);
            assert!(at.x >= 0. && at.y >= 0. && at.x + at.w <= view.0 && at.y + at.h <= view.1, "{at:?}");
            assert!(!taken.iter().any(|t| at.touches(t)), "{at:?}");
            taken.push(at);
        }
        // Against the edges of the window.
        for (x, y) in [(0., 0.), (390., 0.), (0., 290.), (390., 290.)] {
            let (at, _) = place_label((60., 20.), &Rect { x, y, w: 10., h: 10. }, view, &[]);
            assert!(at.x >= 0. && at.y >= 0. && at.x + at.w <= view.0 && at.y + at.h <= view.1, "{at:?}");
        }
        // A window smaller than the label: no panic, and the start of the text shows.
        assert_eq!(place_label((60., 20.), &own, (30., 10.), &[]).0.x, LABEL_MARGIN);
    }
}
