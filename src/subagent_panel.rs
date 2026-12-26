//! Opens a running subagent of Claude Code in the terminal of its agent, where the user can type to it.
//!
//! Claude Code has no command for that, only a panel of subagents below its message box: Down goes into it and
//! from row to row, Enter opens the selected one. So cozzle presses these keys, one at a time. It reads the screen
//! before each key and presses it only when the message box is empty, nothing waits for the user and the last key
//! did what it should. Otherwise it stops and says how to open the subagent by hand. It never presses Esc or `x`:
//! they stop a subagent.
//!
//! A permission prompt can still come up between the read and the key, which go out in the same turn. Claude Code
//! drops Enter for the first 50 ms or more of a prompt, so that answers nothing. Down can move the selected answer,
//! and then the user is told to check it.
//!
//! Measured on Claude Code 2.1.295, 2.1.307, 2.1.339 and 2.1.358 (`tests/fixtures/agents/claude-code/panel`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_cn::terminal::frame::TerminalRow;

use super::*;
use crate::i18n::tr;
use crate::subagents::Subagent;

const DOWN: &str = "\x1b[B";
const UP: &str = "\x1b[A";
const ENTER: &str = "\r";
/// Far more than a long list takes.
const MAX_KEYS: usize = 100;
/// How long the line that says why it was not opened stays.
const HINT_FOR: Duration = Duration::from_secs(6);
/// A finished subagent can keep its row this long (30 s in Claude Code), and cozzle's list is seconds old.
const ROW_STAYS: Duration = Duration::from_secs(60);

/// A row of the panel: `main` or a subagent.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    /// What follows the circle: type, description and figures.
    label: String,
    is_selected: bool,
    /// Its conversation is the one on the screen.
    is_open: bool,
}

impl Row {
    fn read(line: &str) -> Option<Self> {
        let marks = line.trim_start_matches(['❯', ' ', '\u{a0}', '└', '├', '│']);
        let label = marks.strip_prefix(['⏺', '●', '◯', '○'])?.strip_prefix(' ')?;
        Some(Self {
            label: label.trim_end().to_owned(),
            is_selected: line.starts_with('❯'),
            is_open: marks.starts_with(['⏺', '●']),
        })
    }

    fn is_main(&self) -> bool {
        self.label.split(' ').next() == Some("main")
    }

    /// The label without its figures, which change all the time.
    fn without_figures(&self) -> &str {
        let mut ends = self.label.match_indices(' ').map(|(at, _)| at);
        ends.find(|&at| is_figures(&self.label[at..])).map_or(&self.label, |at| &self.label[..at])
    }

    /// Whether this can be the row of `agent`. A narrow terminal cuts the description off with an ellipsis.
    fn may_be(&self, agent: &Subagent) -> bool {
        // "(+1)" counts the subagents it started itself.
        let after_kind = self.label.strip_prefix(agent.kind.as_str()).and_then(|rest| {
            let count = rest.strip_prefix(" (+").and_then(|r| r.split_once(')'));
            count.map_or(rest, |(_, rest)| rest).strip_prefix("  ")
        });
        let Some(text) = after_kind.map(str::trim_start) else {
            return false;
        };
        if text.strip_prefix(agent.name.as_str()).is_some_and(is_figures) {
            return true;
        }
        text.split_once('…').is_some_and(|(start, _)| !start.is_empty() && agent.name.starts_with(start))
    }
}

/// Whether `text` is what the panel shows after a description: nothing, `5s · ↓ 10 tokens` or `failed · 8s`.
fn is_figures(text: &str) -> bool {
    let is_time = |part: &str| {
        let unit = part.trim_start_matches(|c: char| c.is_ascii_digit());
        let end = unit.split(' ').next().unwrap_or_default();
        unit.len() < part.len() && matches!(end, "ms" | "s" | "m" | "h" | "d")
    };
    let figures = text.trim();
    let after_state = figures.split_once(" · ").filter(|(state, _)| state.chars().all(char::is_alphabetic));
    figures.is_empty() || (text.starts_with(' ') && is_time(after_state.map_or(figures, |(_, rest)| rest)))
}

/// The message box and the panel below it, as they are on the screen.
#[derive(Clone, Debug, PartialEq)]
struct Panel {
    /// `main` first.
    rows: Vec<Row>,
    /// Rows that do not fit, above and below the ones on the screen.
    above: usize,
    below: usize,
    /// The line about background tasks between the box and the panel has the keyboard.
    is_on_tasks: bool,
    has_draft: bool,
}

impl Panel {
    /// None: no message box with a panel below it, as while a prompt or another view is up.
    fn read(screen: &[Arc<TerminalRow>]) -> Option<Self> {
        let is_rule = |row: &Arc<TerminalRow>| {
            let text = row.text.trim_end();
            text.chars().count() >= 10 && text.chars().all(|c| c == '─')
        };
        let bottom = screen.iter().rposition(is_rule)?;
        // The rule above the box can hold the name of the open subagent.
        let top = screen[..bottom].iter().rposition(|row| row.text.starts_with('─'))?;
        let message = &screen[top + 1..bottom];
        if !message.first()?.text.starts_with('❯') {
            return None;
        }
        let below_box = || screen[bottom + 1..].iter().map(|row| row.text.trim_end());
        let is_main = |line: &str| Row::read(line).is_some_and(|row| row.is_main());
        let mut panel = Self {
            rows: Vec::new(),
            above: 0,
            below: 0,
            is_on_tasks: below_box().take_while(|line| !is_main(line)).any(|line| line.ends_with("enter to view tasks")),
            has_draft: has_draft(message),
        };
        for line in below_box().skip_while(|line| !is_main(line)) {
            if let Some(row) = Row::read(line) {
                if let Some((_, more)) = row.label.split_once('↑').filter(|_| row.is_main()) {
                    panel.above = count(more);
                }
                panel.rows.push(row);
            } else if let Some(more) = line.trim_start().strip_prefix('↓') {
                panel.below = count(more);
            } else {
                break;
            }
        }
        (!panel.rows.is_empty()).then_some(panel)
    }

    fn selected(&self) -> Option<usize> {
        self.rows.iter().position(|row| row.is_selected)
    }

    fn open(&self) -> Option<usize> {
        self.rows.iter().position(|row| row.is_open)
    }

    /// Whether the key `key`, pressed on the screen `before`, has done its work here.
    fn shows_effect(&self, key: &str, before: &Self) -> bool {
        let name = |panel: &Self, row: Option<usize>| row.map(|i| (i, panel.rows[i].without_figures().to_owned()));
        if key == ENTER {
            return name(self, self.open()) != name(before, before.open());
        }
        name(self, self.selected()) != name(before, before.selected()) || self.is_on_tasks != before.is_on_tasks
    }
}

/// The number in `4 more`.
fn count(more: &str) -> usize {
    more.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or_default()
}

/// Whether the message box holds text of the user. Claude Code draws its own (a placeholder, a suggested message)
/// faint, but the letter under the cursor inverted.
fn has_draft(message: &[Arc<TerminalRow>]) -> bool {
    let mut styles = Vec::new();
    for (i, row) in message.iter().enumerate() {
        for run in row.runs.iter() {
            let text = row.text.get(run.text.clone()).unwrap_or_default();
            let written = text.char_indices().filter(|(at, c)| {
                let is_mark = i == 0 && run.text.start + at == 0;
                !is_mark && !c.is_whitespace()
            });
            styles.extend(written.map(|_| (run.style.faint, run.style.inverse)));
        }
    }
    let own = match styles.split_first() {
        Some(((false, true), rest)) if !rest.is_empty() => rest,
        _ => &styles[..],
    };
    own.iter().any(|(is_faint, _)| !is_faint)
}

/// Why a subagent is not opened.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stop {
    /// Text in the message box. It would go to the subagent with the next Enter.
    Draft,
    /// Something waits for the user's answer.
    Asked,
    /// The last key did not do what it should.
    Lost,
    Unsure,
}

impl Stop {
    fn text(self) -> &'static str {
        match self {
            Stop::Draft => tr("agent.subagent.open_draft"),
            Stop::Asked => tr("agent.subagent.open_asked"),
            Stop::Lost | Stop::Unsure => tr("agent.subagent.open_by_hand"),
        }
    }
}

#[derive(Debug, PartialEq)]
enum Step {
    Press(&'static str),
    Opened,
    Stop(Stop),
}

/// What to do on this screen. `path` is the subagent and then the ones above it: the panel shows a nested one only
/// while its parent is open. `agents` are all that can have a row, and `last` is the key pressed before.
fn next_step(panel: &Panel, path: &[&Subagent], agents: &[&Subagent], last: Option<&str>) -> Step {
    let is_open = |agent: &&Subagent| panel.open().is_some_and(|i| panel.rows[i].may_be(agent));
    // Text in the open subagent itself is for that one already.
    if panel.has_draft && !path.first().is_some_and(is_open) {
        return Step::Stop(Stop::Draft);
    }
    if last == Some(ENTER) && !path.iter().any(is_open) {
        return Step::Stop(Stop::Unsure);
    }
    let mut goal = None;
    for agent in path {
        let rows: Vec<usize> = (0..panel.rows.len()).filter(|&i| panel.rows[i].may_be(agent)).collect();
        let is_alone = |i: usize| agents.iter().all(|other| other.id == agent.id || !panel.rows[i].may_be(other));
        match rows[..] {
            [] => {}
            [i] if is_alone(i) => {
                goal = Some((i, agent.id == path[0].id));
                break;
            }
            // Two of the same name: nothing on the screen tells them apart.
            _ => return Step::Stop(Stop::Unsure),
        }
    }
    let selected = panel.selected();
    match goal {
        Some((i, true)) if panel.rows[i].is_open => Step::Opened,
        Some((i, is_target)) if is_target || !panel.rows[i].is_open => match selected {
            Some(at) if at == i => Step::Press(ENTER),
            Some(at) if at > i => Step::Press(UP),
            _ => Step::Press(DOWN),
        },
        // It can be among the rows that do not fit. Down to the end first, then up.
        _ if panel.below > 0 && last != Some(UP) => Step::Press(DOWN),
        _ if panel.above > 0 && selected.is_some() => Step::Press(UP),
        _ => Step::Stop(Stop::Unsure),
    }
}

/// `agent` and the subagents above it, nearest first.
fn path_to<'a>(agent: &'a Subagent, agents: &'a [Subagent]) -> Vec<&'a Subagent> {
    let mut path = vec![agent];
    while let Some(parent) = path.last().and_then(|a| a.parent.as_deref()).and_then(|id| agents.iter().find(|a| a.id == id))
        && path.iter().all(|a| a.id != parent.id)
    {
        path.push(parent);
    }
    path
}

impl CozzleApp {
    /// The tab whose agent started `agent`, when that agent can open it in its terminal: a Claude Code that runs,
    /// with the subagent still at work.
    pub(super) fn terminal_for(&self, agent: &Subagent, cx: &App) -> Option<usize> {
        if !agent.state.active() || agent.pane.is_some() {
            return None;
        }
        let (&lead, _) = self.sub.lists.iter().find(|(_, (_, agents))| agents.iter().any(|a| a.path == agent.path))?;
        self.runs_claude(lead, cx).then_some(lead)
    }

    fn runs_claude(&self, tab: usize, cx: &App) -> bool {
        let terminal = self.tab_ref(tab).and_then(|t| t.terminal.as_ref());
        terminal.and_then(|t| Self::terminal_cli(t, cx)).is_some_and(|cli| cli.id == "claude")
    }

    /// Shows tab `lead` and opens `agent` there. When that is not sure to work, says what the user can do.
    pub(super) fn open_in_terminal(&mut self, lead: usize, agent: &Subagent, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to(&crate::notify::Target::Tab(lead), window, cx);
        let Some(terminal) = self.tab_ref(lead).and_then(|t| t.terminal.clone()) else {
            return;
        };
        // Keys of two walks at once would mix.
        if !self.sub.opening.insert(lead) {
            return;
        }
        let agents = self.sub.lists.get(&lead).map(|(_, agents)| agents.clone()).unwrap_or_default();
        let agent = agent.clone();
        cx.spawn(async move |this, cx| {
            let stop = walk(&this, lead, &terminal, &agent, &agents, cx).await.err();
            this.update(cx, |this, cx| {
                this.sub.opening.remove(&lead);
                if let Some(stop) = stop {
                    let text = match (this.awaits_user(lead, cx), stop) {
                        // The prompt came up at that moment and may have got the key.
                        (true, Stop::Lost) => tr("agent.subagent.open_check_answer"),
                        (true, _) => Stop::Asked.text(),
                        (false, stop) => stop.text(),
                    };
                    this.show_toast(text.to_owned(), HINT_FOR, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Types `key` into tab `lead`, unless since `start` something came up that it could answer or disturb.
    fn press_in_panel(&self, lead: usize, key: &str, start: Instant, cx: &mut Context<Self>) -> Result<(), Stop> {
        if self.awaits_user(lead, cx) {
            return Err(Stop::Asked);
        }
        // Their letters may not be on the screen yet.
        let is_typing = crate::term_activity::times(lead).answered.is_some_and(|at| at >= start);
        let terminal = self.tab_ref(lead).and_then(|t| t.terminal.clone());
        let Some(terminal) = terminal.filter(|_| !is_typing && self.runs_claude(lead, cx)) else {
            return Err(Stop::Unsure);
        };
        terminal.update(cx, |state, cx| crate::term_activity::send_text(state, key, cx));
        Ok(())
    }
}

async fn walk(
    this: &WeakEntity<CozzleApp>,
    lead: usize,
    terminal: &Entity<TerminalState>,
    agent: &Subagent,
    agents: &[Subagent],
    cx: &mut AsyncApp,
) -> Result<(), Stop> {
    let start = Instant::now();
    let path = path_to(agent, agents);
    let now = std::time::SystemTime::now();
    let may_have_row = |a: &&Subagent| {
        a.state.active() || now.duration_since(a.started + a.elapsed).is_ok_and(|ago| ago <= ROW_STAYS)
    };
    let with_rows: Vec<&Subagent> = agents.iter().filter(may_have_row).collect();
    let mut last: Option<(&'static str, Panel)> = None;
    for _ in 0..MAX_KEYS {
        let settled = |panel: &Panel| last.as_ref().is_none_or(|(key, before)| panel.shows_effect(key, before));
        let screen = super::term_find::end_frame(terminal, cx, |f| Panel::read(&f.rows).as_ref().is_some_and(settled));
        let stop = if last.is_some() { Stop::Lost } else { Stop::Unsure };
        let panel = screen.await.and_then(|f| Panel::read(&f.rows)).ok_or(stop)?;
        let key = match next_step(&panel, &path, &with_rows, last.as_ref().map(|(key, _)| *key)) {
            Step::Press(key) => key,
            Step::Opened => return Ok(()),
            Step::Stop(stop) => return Err(stop),
        };
        // No await between the read and the key.
        this.update(cx, |this, cx| this.press_in_panel(lead, key, start, cx)).map_err(|_| Stop::Unsure)??;
        last = Some((key, panel));
    }
    Err(Stop::Unsure)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use gpui_cn::terminal::frame::{CellSpan, RowId, Style, StyleRun, TerminalRow};

    // Not `super::*`: that brings a `test` macro of the UI toolkit.
    use super::{DOWN, ENTER, Panel, Row, Step, Stop, UP, next_step, path_to};
    use crate::subagents::{State, Subagent};

    pub(super) fn agent(id: &str, name: &str, parent: Option<&str>) -> Subagent {
        Subagent {
            id: id.into(),
            name: name.into(),
            kind: "general-purpose".into(),
            state: State::Running,
            started: SystemTime::now(),
            elapsed: Duration::ZERO,
            path: format!("/agents/{id}.jsonl").into(),
            pane: None,
            parent: parent.map(str::to_owned),
            depth: 1,
        }
    }

    pub(super) fn fixture(name: &str) -> String {
        crate::sessions::fixtures::text(&format!("claude-code/panel/{name}.txt"))
    }

    /// The rows of a screen whose only styles are faint (`ESC[2m`) and inverse (`ESC[7m`) text.
    fn rows(screen: &str) -> Vec<Arc<TerminalRow>> {
        let row = |line: &str| {
            let (mut text, mut runs, mut style) = (String::new(), Vec::new(), Style::new());
            for part in line.split_inclusive('m').flat_map(|part| part.split('\u{1b}')) {
                let (next, part) = match part {
                    "[2m" => (style.with_faint(true), ""),
                    "[7m" => (style.with_inverse(true), ""),
                    "[22m" | "[27m" => (Style::new(), ""),
                    part => (style.clone(), part),
                };
                style = next;
                let start = text.len();
                text.push_str(part);
                if start < text.len() {
                    runs.push(StyleRun::new(start..text.len(), 0..0, style.clone()));
                }
            }
            Arc::new(TerminalRow::new(RowId::default(), text, Vec::<CellSpan>::new(), runs))
        };
        screen.lines().map(row).collect()
    }

    fn panel(name: &str) -> Panel {
        Panel::read(&rows(&fixture(name))).unwrap_or_else(|| panic!("{name}: a panel"))
    }

    fn step(screen: &str, path: &[&Subagent], agents: &[&Subagent], last: Option<&str>) -> Step {
        next_step(&panel(screen), path, agents, last)
    }

    #[test]
    fn contract_the_panel_leads_to_a_subagent() {
        let (alpha, beta) = (agent("a", "Alpha task", None), agent("b", "Beta task", None));
        let all = [&alpha, &beta];
        for (screen, to_alpha, to_beta) in [
            ("closed", DOWN, DOWN),
            ("on-main", DOWN, DOWN),
            ("on-first", ENTER, DOWN),
            ("on-second", UP, ENTER),
            ("closed-2.1.295", DOWN, DOWN),
            ("on-first-2.1.295", ENTER, DOWN),
        ] {
            assert_eq!(step(screen, &[&alpha], &all, None), Step::Press(to_alpha), "{screen}");
            assert_eq!(step(screen, &[&beta], &all, None), Step::Press(to_beta), "{screen}");
        }
        assert_eq!(step("open", &[&beta], &all, Some(ENTER)), Step::Opened);
        // Another one is open: go on from there with the arrows, but not when Enter was meant for this one.
        assert_eq!(step("open", &[&alpha], &all, None), Step::Press(UP));
        assert_eq!(step("open", &[&alpha], &all, Some(ENTER)), Step::Stop(Stop::Unsure));
        let gone = agent("c", "Gamma task", None);
        assert_eq!(step("closed", &[&gone], &[&alpha, &beta, &gone], None), Step::Stop(Stop::Unsure));
    }

    #[test]
    fn contract_a_nested_subagent_opens_through_its_parent() {
        let (parent, beta) = (agent("p", "Parent task", None), agent("b", "Beta task", None));
        let agents = [parent, agent("c", "Child task", Some("p")), beta];
        let path = path_to(&agents[1], &agents);
        assert_eq!(path.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["c", "p"]);
        let all: Vec<&Subagent> = agents.iter().collect();
        assert_eq!(step("nested", &path, &all, None), Step::Press(DOWN));
        assert_eq!(step("nested-on-parent", &path, &all, None), Step::Press(ENTER));
        assert_eq!(step("nested-open", &path, &all, Some(ENTER)), Step::Press(DOWN), "the child is right below");
        let child = panel("nested-open").rows.into_iter().find(|row| row.may_be(&agents[1]));
        assert!(child.is_some_and(|row| !row.is_open && !row.is_selected));
    }

    #[test]
    fn contract_names_that_do_not_tell_subagents_apart_stop() {
        let (one, two) = (agent("1", "Same name", None), agent("2", "Same name", None));
        let other = agent("3", "Other one", None);
        let all = [&one, &two, &other];
        assert_eq!(step("same-name", &[&one], &all, None), Step::Stop(Stop::Unsure));
        assert_eq!(step("same-name", &[&other], &all, None), Step::Press(DOWN));
        // The other row is not on the screen, but cozzle knows the subagent.
        let twin = agent("9", "Alpha task", None);
        let alpha = agent("a", "Alpha task", None);
        assert_eq!(step("closed", &[&alpha], &[&alpha, &twin], None), Step::Stop(Stop::Unsure));
        // Cut off in a narrow terminal: enough while no other name starts like it.
        let long = agent("l", "A very long description of a subagent that will not fit", None);
        let korean = agent("k", "한글 이름의 서브에이전트", None);
        let like = agent("m", "A very lonely one", None);
        assert_eq!(step("narrow", &[&long], &[&long, &korean], None), Step::Press(DOWN));
        assert!(panel("narrow-on-main").rows[2].may_be(&korean));
        assert_eq!(step("narrow", &[&long], &[&long, &like], None), Step::Stop(Stop::Unsure));
        // A name that another one starts with.
        let row = |label: &str| Row { label: label.into(), is_selected: false, is_open: false };
        let fix = agent("f", "Fix", None);
        assert!(row("general-purpose  Fix   5s · ↓ 10 tokens").may_be(&fix));
        assert!(row("general-purpose  Fix  failed · 1m 8s").may_be(&fix));
        assert!(!row("general-purpose  Fix tests   5s · ↓ 10 tokens").may_be(&fix));
    }

    #[test]
    fn contract_text_of_the_user_and_prompts_stop() {
        let alpha = agent("a", "Alpha task", None);
        assert_eq!(step("draft", &[&alpha], &[&alpha], None), Step::Stop(Stop::Draft));
        let own = Panel { has_draft: true, ..panel("open") };
        let beta = agent("b", "Beta task", None);
        assert_eq!(next_step(&own, &[&beta], &[&alpha, &beta], None), Step::Opened, "a reply to it, half typed");
        assert_eq!(next_step(&own, &[&alpha], &[&alpha, &beta], None), Step::Stop(Stop::Draft));
        assert_eq!(Panel::read(&rows(&fixture("permission"))), None);
        // A message Claude Code suggests is faint, with the letter under the cursor inverted.
        let box_with = |text: &str| fixture("closed").replacen("\n❯\n", &format!("\n❯ {text}\n"), 1);
        let draft = |text: &str| Panel::read(&rows(&box_with(text))).expect("a panel").has_draft;
        assert!(!draft("\u{1b}[7mr\u{1b}[27m\u{1b}[2mun the tests\u{1b}[22m"));
        assert!(!draft("\u{1b}[2mrun the tests\u{1b}[22m"));
        assert!(draft("\u{1b}[7mr\u{1b}[27mun the tests"), "the cursor moved to the start of a typed message");
        assert!(draft("\u{1b}[7mr\u{1b}[27m"));
        assert!(draft("/ta\u{1b}[2msks\u{1b}[22m"));
        assert!(draft("❯"));
    }

    #[test]
    fn contract_rows_that_do_not_fit_are_looked_for() {
        let far = agent("9", "Task number 09", None);
        let mut long = panel("many");
        let on = |panel: &Panel, last| next_step(panel, &[&far], &[&far], last);
        assert_eq!(on(&long, None), Step::Stop(Stop::Unsure), "nothing says there are more");
        let more = |screen: &str| Panel::read(&rows(screen)).expect("a panel");
        long = more(&format!("{}  ↓ 7 more\n", fixture("many")));
        assert_eq!((long.above, long.below), (0, 7));
        assert_eq!(on(&long, None), Step::Press(DOWN));
        // At the end of the list, with rows above.
        let end = fixture("many")
            .replace("  ⏺ main", "  ⏺ main  ↑ 4 more")
            .replace("  ◯ general-purpose  Task number 05", "❯ ◯ general-purpose  Task number 05");
        assert_eq!(more(&end).above, 4);
        assert_eq!(on(&more(&end), Some(DOWN)), Step::Press(UP));
    }

    #[test]
    fn a_key_has_worked_once_the_selection_moved() {
        let (closed, main, first, open) = (panel("closed"), panel("on-main"), panel("on-first"), panel("open"));
        assert!(!closed.shows_effect(DOWN, &closed));
        assert!(main.shows_effect(DOWN, &closed) && first.shows_effect(DOWN, &main));
        assert!(!first.shows_effect(ENTER, &main) && open.shows_effect(ENTER, &panel("on-second")));
        // Only the time went on. A shortened description has a single space before it.
        for screen in ["on-first", "narrow-on-first"] {
            let text = fixture(screen);
            let later = Panel::read(&rows(&text.replace("s · ↓ 10 tokens", "9s · ↓ 99 tokens"))).expect("a panel");
            assert!(later != panel(screen) && !later.shows_effect(DOWN, &panel(screen)), "{screen}");
        }
        // The line about background tasks comes before the panel.
        let hints = "? for shortcuts · ← for agents · ↓ to manage";
        let tasks = fixture("closed").replace(hints, "2 background tasks · enter to view tasks");
        assert!(Panel::read(&rows(&tasks)).expect("a panel").shows_effect(DOWN, &closed));
    }
}

#[cfg(test)]
mod ui_tests {
    use std::time::Duration;

    use gpui_kit::TestAppContext;

    use super::super::TabKind;
    use super::super::test_ui::{self, AppWindow, typed};
    use super::Stop;
    use super::tests::{agent, fixture};

    /// A window whose first tab runs Claude Code with the subagents Alpha and Beta. Another tab is in view.
    fn open(cx: &mut TestAppContext, repo: &test_ui::Repo) -> (AppWindow, usize) {
        let app = test_ui::open_app(cx, &[&repo.work]);
        let lead = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.front(cx, lead, "claude");
        app.act(cx, move |a, _, _| {
            let agents = vec![agent("a", "Alpha task", None), agent("b", "Beta task", None)];
            a.sub.lists.insert(lead, (Default::default(), agents));
        });
        app.dispatch(cx, crate::shortcuts::NewTerminal);
        assert_ne!(app.read(cx, |a, _| a.active_tab_id()), Some(lead));
        (app, lead)
    }

    fn says(tab: usize, screen: &str) {
        test_ui::shell_says(tab, &format!("\x1b[H\x1b[2J{}", fixture(screen).trim_end().replace('\n', "\r\n")));
    }

    fn click_beta(app: &AppWindow, cx: &mut TestAppContext, lead: usize) {
        app.act(cx, move |a, window, cx| {
            let beta = a.sub.lists[&lead].1[1].clone();
            a.open_subagent(0, &beta, window, cx);
        });
        assert_eq!(app.read(cx, |a, _| a.active_tab_id()), Some(lead), "the agent's terminal is in view");
    }

    /// Waits for the end of the walk. The terminal shows the next of `screens` after each key, `blocked` being a
    /// permission prompt that Claude Code also reports.
    fn walk(app: &AppWindow, cx: &mut TestAppContext, lead: usize, screens: &[&str]) -> (String, Option<String>) {
        let mut shown = 0;
        test_ui::wait_until(cx, app.window, |cx| {
            let keys = typed(lead).matches(['\x1b', '\r']).count();
            if shown < keys.min(screens.len()) {
                match screens[shown] {
                    "blocked" => {
                        says(lead, "permission");
                        crate::pty_client::set_test_status(lead, "blocked");
                    }
                    screen => says(lead, screen),
                }
                shown += 1;
            }
            cx.executor().advance_clock(Duration::from_millis(10));
            app.read(cx, move |a, _| !a.sub.opening.contains(&lead))
        });
        (typed(lead), app.read(cx, |a, _| a.toast.as_ref().map(|(text, _)| text.clone())))
    }

    #[gpui_kit::test]
    fn a_click_opens_a_running_subagent_in_its_agents_terminal(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-open");
        let (app, lead) = open(cx, &repo);
        says(lead, "closed");
        click_beta(&app, cx, lead);
        let (keys, toast) = walk(&app, cx, lead, &["on-main", "on-first", "on-second", "open"]);
        assert_eq!((keys.as_str(), toast), ("\x1b[B\x1b[B\x1b[B\r", None));
        // It is open already.
        click_beta(&app, cx, lead);
        assert_eq!(walk(&app, cx, lead, &[]).0, keys);
        assert!(app.read(cx, |a, _| a.workspaces[0].tabs.iter().all(|t| t.kind != TabKind::Subagent)));
    }

    #[gpui_kit::test]
    fn nothing_is_typed_into_a_message_or_a_prompt(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-held");
        let (app, lead) = open(cx, &repo);
        for (screen, stop) in [("draft", Stop::Draft), ("permission", Stop::Unsure)] {
            says(lead, screen);
            click_beta(&app, cx, lead);
            assert_eq!(walk(&app, cx, lead, &[]), (String::new(), Some(stop.text().to_owned())), "{screen}");
        }
        // Claude Code reports the prompt before it is on the screen.
        says(lead, "closed");
        crate::pty_client::set_test_status(lead, "blocked");
        click_beta(&app, cx, lead);
        assert_eq!(walk(&app, cx, lead, &[]), (String::new(), Some(Stop::Asked.text().to_owned())));
    }

    #[gpui_kit::test]
    fn a_prompt_that_comes_up_on_the_way_gets_no_key(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-race");
        let (app, lead) = open(cx, &repo);
        says(lead, "closed");
        click_beta(&app, cx, lead);
        let (keys, toast) = walk(&app, cx, lead, &["on-main", "blocked"]);
        let check = crate::i18n::tr("agent.subagent.open_check_answer").to_owned();
        assert_eq!((keys.as_str(), toast), ("\x1b[B\x1b[B", Some(check)), "the last key may have moved the answer");
    }

    /// The letters may not be on the screen yet when cozzle reads it.
    #[gpui_kit::test]
    fn no_key_goes_out_once_the_user_types(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-typing");
        let (app, lead) = open(cx, &repo);
        says(lead, "closed");
        click_beta(&app, cx, lead);
        app.keys(cx, "h");
        let (keys, toast) = walk(&app, cx, lead, &[]);
        assert!(keys.ends_with('h') && !keys.contains('\r'), "{keys:?}");
        assert!(toast.is_some());
    }

    #[gpui_kit::test]
    fn a_finished_subagent_and_other_agents_show_their_log(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-log");
        let (app, lead) = open(cx, &repo);
        let opens_in = |app: &AppWindow, cx: &mut TestAppContext| {
            app.read(cx, move |a, cx| a.terminal_for(&a.sub.lists[&lead].1[1], cx))
        };
        assert_eq!(opens_in(&app, cx), Some(lead));
        app.front(cx, lead, "codex");
        assert_eq!(opens_in(&app, cx), None);
        app.front(cx, lead, "claude");
        app.act(cx, move |a, window, cx| {
            let agents = &mut a.sub.lists.get_mut(&lead).expect("listed").1;
            agents[1].state = crate::subagents::State::Done;
            let beta = agents[1].clone();
            a.open_subagent(0, &beta, window, cx);
        });
        assert!(app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].kind == TabKind::Subagent));
        assert_eq!(typed(lead), "");
    }
}
