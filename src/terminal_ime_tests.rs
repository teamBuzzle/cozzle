use std::cell::RefCell;
use std::collections::HashMap;

use gpui_kit::{Entity, EntityId, EntityInputHandler as _, TestAppContext, WeakEntity, Window};

use super::{Composition, ECHO_WAIT, Placed, graphemes, place, same_key_event};
use crate::app::CozzleApp;
use crate::app::test_ui::{self, AppWindow, Repo};

thread_local! {
    static SHOWN: RefCell<HashMap<EntityId, WeakEntity<Composition>>> = RefCell::default();
}

pub(super) fn remember(terminal: EntityId, composition: &Entity<Composition>) {
    SHOWN.with(|s| s.borrow_mut().insert(terminal, composition.downgrade()));
}

/// The app with one terminal whose program has printed `screen`.
struct Typing {
    app: AppWindow,
    tab: usize,
    _repo: Repo,
}

impl Typing {
    fn new(cx: &mut TestAppContext, name: &str, screen: &str) -> Self {
        let repo = Repo::new(name);
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.started(cx, tab);
        let this = Self { app, tab, _repo: repo };
        this.with(cx, |c, window, cx| {
            let focus = c.terminal.read(cx).focus_handle().clone();
            window.focus(&focus, cx);
        });
        this.says(cx, screen);
        this
    }

    fn with<R>(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut Composition, &mut Window, &mut gpui_kit::Context<Composition>) -> R,
    ) -> R {
        let tab = self.tab;
        self.app.act(cx, |a: &mut CozzleApp, window, cx| {
            let (w, t) = a.find_tab(tab).expect("the tab is open");
            let id = a.workspaces[w].tabs[t].terminal.as_ref().expect("started").entity_id();
            let shown = SHOWN.with(|s| s.borrow()[&id].upgrade()).expect("the terminal is drawn");
            shown.update(cx, |c, cx| f(c, window, cx))
        })
    }

    /// Prints `text` and waits until the window has it.
    fn says(&self, cx: &mut TestAppContext, text: &str) {
        let before = self.with(cx, |c, _, cx| c.terminal.read(cx).frame().revision);
        test_ui::shell_says(self.tab, text);
        test_ui::wait_until(cx, self.app.window, |cx| {
            self.with(cx, |c, _, cx| c.terminal.read(cx).frame().revision) > before
        });
    }

    fn mark(&self, cx: &mut TestAppContext, text: &str) {
        self.with(cx, |c, w, cx| c.replace_and_mark_text_in_range(None, text, None, w, cx));
    }

    fn commit(&self, cx: &mut TestAppContext, text: &str) {
        self.with(cx, |c, w, cx| c.replace_text_in_range(None, text, w, cx));
    }

    /// What the layer draws: the text and its first cell.
    fn drawn(&self, cx: &mut TestAppContext) -> Option<(String, u16, u16)> {
        self.with(cx, |c, _, cx| {
            let g = c.geometry.expect("drawn once");
            let frame = c.terminal.read(cx).frame().clone();
            let (cells, _) = c.cells(&frame, g.columns, g.rows);
            let first = cells.first()?;
            let text = cells.iter().map(|p| p.text.as_str()).collect();
            Some((text, first.column, first.row))
        })
    }

    fn typed(&self, cx: &mut TestAppContext) -> String {
        test_ui::settle(cx, self.app.window);
        std::thread::sleep(std::time::Duration::from_millis(30));
        test_ui::typed(self.tab)
    }
}

fn at(text: &str, column: u16, row: u16) -> Option<(String, u16, u16)> {
    Some((text.to_owned(), column, row))
}

#[gpui_kit::test]
fn composed_text_is_drawn_at_the_cursor_and_sent_once(cx: &mut TestAppContext) {
    let t = Typing::new(cx, "ime-end", "$ ab");
    for step in ["ㅎ", "하", "한"] {
        t.mark(cx, step);
        assert_eq!(t.drawn(cx), at(step, 4, 0));
    }
    assert_eq!(t.typed(cx), "", "nothing is sent while composing");
    t.commit(cx, "한");
    assert_eq!(t.drawn(cx), at("한", 4, 0), "no gap before the program prints it");
    t.says(cx, "한");
    assert_eq!(t.drawn(cx), None, "never drawn over the printed text");
    assert_eq!(t.typed(cx), "한");
}

#[gpui_kit::test]
fn the_next_syllable_follows_one_that_is_not_printed_yet(cx: &mut TestAppContext) {
    let t = Typing::new(cx, "ime-fast", "$ ");
    for (done, next) in [("한", "ㄱ"), ("글", "ㅇ")] {
        t.mark(cx, done);
        t.commit(cx, done);
        t.mark(cx, next);
    }
    assert_eq!(t.drawn(cx), at("한글ㅇ", 2, 0));
    // The program is one syllable behind.
    t.says(cx, "한");
    assert_eq!(t.drawn(cx), at("글ㅇ", 4, 0));
    t.says(cx, "글");
    assert_eq!(t.drawn(cx), at("ㅇ", 6, 0));
    assert_eq!(t.typed(cx), "한글");
}

#[gpui_kit::test]
fn text_the_program_does_not_print_goes_away(cx: &mut TestAppContext) {
    let t = Typing::new(cx, "ime-quiet", "Password: ");
    t.mark(cx, "한");
    t.commit(cx, "한");
    assert!(t.drawn(cx).is_some());
    cx.executor().advance_clock(ECHO_WAIT * 2);
    assert_eq!(t.drawn(cx), None);
    // A redraw of the line also takes it away at once.
    t.mark(cx, "글");
    t.commit(cx, "글");
    t.says(cx, "\r\x1b[K> ");
    assert_eq!(t.drawn(cx), None);
}

#[gpui_kit::test]
fn a_program_with_its_own_cursor_still_shows_the_composition(cx: &mut TestAppContext) {
    // Alternate screen, hidden cursor, an inverse cell as the cursor, and the real one moved there.
    let t = Typing::new(cx, "ime-tui", "\x1b[?1049h\x1b[?25l\x1b[3;1H> a\x1b[7m \x1b[27m\x1b[3;4H");
    t.mark(cx, "하");
    assert_eq!(t.drawn(cx), at("하", 3, 2));
    t.commit(cx, "하");
    assert_eq!(t.drawn(cx), at("하", 3, 2));
    // It prints on another row and leaves the cursor: the text must not show twice.
    t.says(cx, "\x1b[5;1Hdone\x1b[3;4H");
    assert_eq!(t.drawn(cx), None);
}

#[gpui_kit::test]
fn deleting_the_last_jamo_takes_nothing_from_the_program(cx: &mut TestAppContext) {
    let t = Typing::new(cx, "ime-delete", "$ ab");
    for step in ["한", "하", "ㅎ"] {
        crate::key_route::simulate_key_down();
        t.mark(cx, step);
    }
    // One key: the input method empties the composition, then sends the delete command.
    crate::key_route::simulate_key_down();
    t.mark(cx, "");
    t.app.keys(cx, "backspace");
    assert_eq!(t.typed(cx), "");
    assert_eq!(t.drawn(cx), None);
    // The next one is the program's.
    crate::key_route::simulate_key_down();
    t.app.keys(cx, "backspace");
    assert_eq!(t.typed(cx), "\x7f");
    // A key that commits and then deletes does both.
    t.mark(cx, "가");
    crate::key_route::simulate_key_down();
    t.commit(cx, "가");
    t.app.keys(cx, "backspace");
    assert_eq!(t.typed(cx), "\x7f가\x7f");
}

#[gpui_kit::test]
fn the_window_gives_typed_text_to_this_layer(cx: &mut TestAppContext) {
    let t = Typing::new(cx, "ime-handler", "$ ");
    // As a dead key: the next key reaches the window while text is composed, the terminal leaves it
    // alone, and its character goes to the installed input handler.
    t.mark(cx, "´");
    t.app.keys(cx, "x");
    assert_eq!(t.typed(cx), "x");
    assert_eq!(t.drawn(cx), at("x", 2, 0), "the layer committed it");
    assert!(t.with(cx, |c, _, cx| c.terminal.read(cx).marked_text().is_none()));
}

#[gpui_kit::test]
fn focus_moving_away_ends_the_composition(cx: &mut TestAppContext) {
    let t = Typing::new(cx, "ime-blur", "$ ");
    t.mark(cx, "한");
    t.app.act(cx, |_, window, cx| window.blur(cx));
    assert_eq!(t.drawn(cx), None);
    assert!(t.with(cx, |c, _, cx| c.terminal.read(cx).marked_text().is_none()));
}

#[gpui_kit::test]
fn the_candidate_window_follows_the_composed_characters(cx: &mut TestAppContext) {
    let t = Typing::new(cx, "ime-bounds", "$ ab");
    t.mark(cx, "日本");
    t.with(cx, |c, window, cx| {
        let g = c.geometry.expect("drawn once");
        let mut of = |range| c.bounds_for_range(range, g.bounds, window, cx).expect("drawn");
        assert_eq!(of(0..1), g.span_bounds(4..6, 0));
        assert_eq!(of(1..2), g.span_bounds(6..8, 0));
        assert_eq!(of(2..2), g.cell_bounds(8, 0));
    });
}

/// The layer and the grid must agree on every width, or composed text jumps when it is printed.
#[gpui_kit::test]
fn widths_match_the_grid(cx: &mut TestAppContext) {
    let t = Typing::new(cx, "ime-width", "$ ");
    for text in ["a", "한", "ㅎ", "한글a", "\u{1112}\u{1161}\u{11ab}", "日本", "か\u{3099}", "e\u{301}", "ﾊ", "😀"] {
        t.says(cx, &format!("\r\x1b[K{text}"));
        let column = t.with(cx, |c, _, cx| c.terminal.read(cx).frame().cursor.column);
        assert_eq!(graphemes(text).iter().map(|(_, w)| w).sum::<u16>(), column, "{text}");
    }
}

#[test]
fn text_wraps_at_the_right_edge_and_stays_on_the_last_row() {
    let cells = |text: &str, start, rows| -> Vec<(String, u16, u16)> {
        let placed = place(graphemes(text), 0, start, 10, rows).0;
        placed.into_iter().map(|Placed { text, column, row, .. }| (text, column, row)).collect()
    };
    let cell = |text: &str, column, row| (text.to_owned(), column, row);
    assert_eq!(cells("한", (8, 0), 5), [cell("한", 8, 0)]);
    // One cell left: a wide character goes to the next row whole.
    assert_eq!(cells("한", (9, 0), 5), [cell("한", 0, 1)]);
    assert_eq!(cells("가나", (7, 0), 5), [cell("가", 7, 0), cell("나", 0, 1)]);
    // The last row has no next one.
    assert_eq!(cells("한", (9, 4), 5), [cell("한", 8, 4)]);
    assert_eq!(cells("가나", (7, 4), 5), [cell("가", 6, 4), cell("나", 8, 4)]);
    // Longer than a row: its end shows.
    let long = cells("가나다라마바", (0, 0), 1);
    assert_eq!((long.len(), long.last().cloned()), (5, Some(cell("바", 8, 0))));
}

#[test]
fn backspace_cancels_only_in_the_same_key_event() {
    assert!(same_key_event(Some(7), 7));
    assert!(!same_key_event(Some(7), 8));
    assert!(!same_key_event(None, 7));
    // No system key numbers (outside macOS): never dropped.
    assert!(!same_key_event(Some(0), 0));
}
