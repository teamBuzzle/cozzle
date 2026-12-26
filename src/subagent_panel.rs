//! Opens a running subagent of Claude Code in the terminal of its agent, where the user can type to it.
//!
//! Claude Code has no command for that, only a panel of subagents below its message box: Down goes into it and
//! from row to row, Enter opens the selected one. So cozzle presses these keys, one at a time. It reads the screen
//! before each key and presses it only when the message box is empty, nothing waits for the user and the last key
//! did what it should. Otherwise it stops and says how to open the subagent by hand. It never presses Esc or `x`:
//! they stop a subagent.
//!
//! A permission prompt can come up between the read and the key. Claude Code drops Enter only for the first moment of
//! a prompt (50 to 200 ms), so on a busy computer a late Enter would approve it. That is why cozzle presses Enter
//! only in a session that runs without permission prompts, and otherwise leaves the row selected for the user. A late
//! Down only moves the selected answer. cozzle takes that back when it can, and tells the user to check.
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
/// The oldest screen that Enter may go out on, and how often a newer one is tried.
const FRESH: Duration = Duration::from_millis(if cfg!(test) { 60_000 } else { 30 });
const FRESH_TRIES: usize = 10;

/// A tab where a subagent is being opened.
#[derive(Default)]
pub(super) struct Opening {
    id: String,
    /// The one the user clicked meanwhile.
    next: Option<Subagent>,
}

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
    /// `main` first. Empty: a message box without a panel.
    rows: Vec<Row>,
    /// Rows that do not fit, above and below the ones on the screen.
    above: usize,
    below: usize,
    /// The line about background tasks between the box and the panel has the keyboard.
    is_on_tasks: bool,
    has_draft: bool,
}

impl Panel {
    /// None: no message box, as while a prompt or another view is up.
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
        let below: Vec<&str> = screen[bottom + 1..].iter().map(|row| row.text.trim_end()).collect();
        // The last one: the user's status line comes first and can say `main` too, the name of a branch.
        let main = below.iter().rposition(|line| Row::read(line).is_some_and(|row| row.is_main()));
        let (hints, list) = below.split_at(main.unwrap_or(below.len()));
        let mut panel = Self {
            rows: Vec::new(),
            above: 0,
            below: 0,
            is_on_tasks: hints.iter().any(|line| line.ends_with("enter to view tasks")),
            has_draft: has_draft(message),
        };
        for line in list {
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
        Some(panel)
    }

    /// Whether the panel shows one of `path`, or can among the rows that do not fit.
    fn has_row(&self, path: &[&Subagent]) -> bool {
        self.above + self.below > 0 || path.iter().any(|agent| self.rows.iter().any(|row| row.may_be(agent)))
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

/// The number of the selected answer of a prompt that is up.
fn selected_answer(screen: &[Arc<TerminalRow>]) -> Option<u32> {
    let number = |row: &Arc<TerminalRow>| row.text.trim_start().strip_prefix("❯ ")?.split_once(". ")?.0.parse().ok();
    // With a message box the line belongs to an earlier message.
    Panel::read(screen).is_none().then(|| screen.iter().rev().find_map(number))?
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
    /// Its row is selected. The user opens it: only they may press Enter where a prompt can come up.
    Selected,
    /// Text in the message box. It would go to the subagent with the next Enter.
    Draft,
    /// Something waits for the user's answer.
    Asked,
    /// A prompt came up as an arrow key went out and may have got it.
    Moved,
    /// Enter did not open it, so something else may have got it.
    Entered,
    /// The last arrow key did not do what it should.
    Lost,
    /// The message box is there, but no row of this subagent. No key was pressed.
    NoRow,
    /// The user clicked another one.
    Replaced,
    Unsure,
}

impl Stop {
    fn text(self) -> &'static str {
        match self {
            Stop::Selected => tr("agent.subagent.open_press_enter"),
            Stop::Draft => tr("agent.subagent.open_draft"),
            Stop::Asked => tr("agent.subagent.open_asked"),
            Stop::Moved => tr("agent.subagent.open_check_answer"),
            Stop::Entered => tr("agent.subagent.open_check_enter"),
            Stop::Lost | Stop::NoRow | Stop::Replaced | Stop::Unsure => tr("agent.subagent.open_by_hand"),
        }
    }

    /// With what cozzle knows apart from the screen: whether something waits for the user (`awaits`).
    fn with(self, awaits: bool) -> Self {
        match self {
            Stop::Lost if awaits => Stop::Moved,
            Stop::Selected | Stop::Draft | Stop::Unsure if awaits => Stop::Asked,
            stop => stop,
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
    if last.is_none() && !panel.has_row(path) {
        return Step::Stop(Stop::NoRow);
    }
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
    /// with the subagent still at work. The panel has no rows for the subagents of a workflow.
    pub(super) fn terminal_for(&self, agent: &Subagent, cx: &App) -> Option<usize> {
        let is_of_workflow = agent.path.components().any(|part| part.as_os_str() == "workflows");
        if !agent.state.active() || agent.pane.is_some() || is_of_workflow {
            return None;
        }
        let (&lead, _) = self.sub.lists.iter().find(|(_, (_, agents))| agents.iter().any(|a| a.path == agent.path))?;
        self.runs_claude(lead, cx).then_some(lead)
    }

    fn runs_claude(&self, tab: usize, cx: &App) -> bool {
        let terminal = self.tab_ref(tab).and_then(|t| t.terminal.as_ref());
        terminal.and_then(|t| Self::terminal_cli(t, cx)).is_some_and(|cli| cli.id == crate::agent_cli::CLAUDE)
    }

    /// Shows tab `lead` and opens `agent` there. When that is not sure to work, says what the user can do.
    pub(super) fn open_in_terminal(&mut self, lead: usize, agent: &Subagent, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to(&crate::notify::Target::Tab(lead), window, cx);
        // Keys of two walks at once would mix.
        if let Some(opening) = self.sub.opening.get_mut(&lead) {
            opening.next = (opening.id != agent.id).then(|| agent.clone());
            return;
        }
        let Some(terminal) = self.tab_ref(lead).and_then(|t| t.terminal.clone()) else {
            return;
        };
        self.sub.opening.insert(lead, Opening { id: agent.id.clone(), next: None });
        let agents = self.sub.lists.get(&lead).map(|(_, agents)| agents.clone()).unwrap_or_default();
        let agent = agent.clone();
        cx.spawn_in(window, async move |this, cx| {
            let stop = Walk { this: this.clone(), lead, terminal, start: Instant::now() }.to(&agent, agents, cx).await.err();
            this.update_in(cx, |this, window, cx| this.opening_ended(lead, &agent, stop, window, cx)).ok();
        })
        .detach();
    }

    fn opening_ended(&mut self, lead: usize, agent: &Subagent, stop: Option<Stop>, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.sub.opening.remove(&lead).and_then(|opening| opening.next);
        let Some((workspace, _)) = self.find_tab(lead) else {
            return;
        };
        let stop = stop.map(|stop| stop.with(self.awaits_user(lead, cx)));
        // After a key that may have gone elsewhere the user has to look first.
        let may_go_on = !matches!(stop, Some(Stop::Lost | Stop::Moved | Stop::Entered));
        match (stop, next) {
            (_, Some(next)) if may_go_on => self.open_in_terminal(lead, &next, window, cx),
            (Some(Stop::NoRow), _) => {
                self.open_agent_tab(workspace, agent, window, cx);
                cx.notify();
            }
            (Some(stop), _) if self.runs_claude(lead, cx) => self.show_toast(stop.text().to_owned(), HINT_FOR, cx),
            _ => {}
        }
    }

    /// Whether the user pressed a key in tab `lead` since `start`. It may not be on the screen yet.
    fn is_user_typing(lead: usize, start: Instant) -> bool {
        crate::term_activity::times(lead).pressed.is_some_and(|at| at >= start)
    }

    /// Types `key` into tab `lead`, unless since `start` something came up that it could answer or disturb.
    fn press_in_panel(&self, lead: usize, key: &str, start: Instant, cx: &mut Context<Self>) -> Result<(), Stop> {
        if self.awaits_user(lead, cx) {
            return Err(Stop::Asked);
        }
        if self.sub.opening.get(&lead).is_some_and(|opening| opening.next.is_some()) {
            return Err(Stop::Replaced);
        }
        let terminal = self.tab_ref(lead).and_then(|t| t.terminal.clone());
        let may_press = !Self::is_user_typing(lead, start) && self.runs_claude(lead, cx);
        let terminal = terminal.filter(|_| may_press).ok_or(Stop::Unsure)?;
        terminal.update(cx, |state, cx| crate::term_activity::send_text(state, key, cx));
        Ok(())
    }
}

/// The way to a subagent in the panel of tab `lead`.
struct Walk {
    this: WeakEntity<CozzleApp>,
    lead: usize,
    terminal: Entity<TerminalState>,
    start: Instant,
}

impl Walk {
    async fn to(&self, agent: &Subagent, mut agents: Vec<Subagent>, cx: &mut AsyncApp) -> Result<(), Stop> {
        let mut last: Option<(&'static str, Panel)> = None;
        // How many screens were read for an Enter that may go out.
        let mut tries = None;
        for _ in 0..MAX_KEYS {
            let asked = Instant::now();
            let path = path_to(agent, &agents);
            let panel = match self.look(&path, last.as_ref(), cx).await {
                Err(stop @ (Stop::Moved | Stop::Lost)) if last.as_ref().is_some_and(|(key, _)| *key == DOWN) => {
                    self.take_back_down(cx).await;
                    return Err(stop);
                }
                panel => panel?,
            };
            let now = std::time::SystemTime::now();
            let may_have_row = |a: &&Subagent| {
                a.state.active() || now.duration_since(a.started + a.elapsed).is_ok_and(|ago| ago <= ROW_STAYS)
            };
            let with_rows: Vec<&Subagent> = agents.iter().filter(may_have_row).collect();
            let key = match next_step(&panel, &path, &with_rows, last.as_ref().map(|(key, _)| *key)) {
                Step::Press(key) => key,
                Step::Opened => return Ok(()),
                Step::Stop(stop) => return Err(stop),
            };
            if key == ENTER {
                match tries {
                    // What is known by now is seconds old.
                    None => {
                        agents = self.may_enter(agent, cx).await.ok_or(Stop::Selected)?;
                        tries = Some(0);
                        continue;
                    }
                    Some(FRESH_TRIES) => return Err(Stop::Selected),
                    Some(n) if asked.elapsed() > FRESH => {
                        tries = Some(n + 1);
                        continue;
                    }
                    Some(_) => tries = None,
                }
            }
            // No await between the read and the key.
            let press = |this: &mut CozzleApp, cx: &mut Context<CozzleApp>| this.press_in_panel(self.lead, key, self.start, cx);
            self.this.update(cx, press).map_err(|_| Stop::Unsure)??;
            last = Some((key, panel));
        }
        Err(Stop::Unsure)
    }

    /// The panel once the last key did its work, or at the start once it has a row of `path`.
    async fn look(&self, path: &[&Subagent], last: Option<&(&'static str, Panel)>, cx: &mut AsyncApp) -> Result<Panel, Stop> {
        let is_settled = |panel: &Panel| match last {
            Some((key, before)) => panel.shows_effect(key, before),
            None => panel.has_row(path),
        };
        let screen = super::term_find::end_frame(&self.terminal, cx, |f| {
            Panel::read(&f.rows).as_ref().is_some_and(is_settled) || selected_answer(&f.rows).is_some()
        });
        let rows = screen.await.map(|f| f.rows.clone()).unwrap_or_default();
        let is_prompt = selected_answer(&rows).is_some();
        match (Panel::read(&rows), last.map(|(key, _)| *key)) {
            (Some(panel), _) if is_settled(&panel) => Ok(panel),
            (_, Some(ENTER)) => Err(Stop::Entered),
            (None, None) if is_prompt => Err(Stop::Asked),
            (None, Some(_)) if is_prompt => Err(Stop::Moved),
            (_, Some(_)) => Err(Stop::Lost),
            (panel, None) => panel.ok_or(Stop::Unsure),
        }
    }

    /// The subagents as they are now, when the session of the tab runs without permission prompts and `agent` still
    /// works. cozzle may press Enter only then.
    async fn may_enter(&self, agent: &Subagent, cx: &mut AsyncApp) -> Option<Vec<Subagent>> {
        let lead = self.lead;
        let (front, session, leader) = self
            .this
            .update(cx, |this, cx| {
                let session = this.sub.lists.get(&lead).map(|(session, _)| session.clone());
                Some((this.agent_to_check(lead, cx)?, session?, this.leader_of(&agent.path)))
            })
            .ok()??;
        let check = move || crate::agent_mode::never_asks(front.0, front.1).then(|| crate::subagents::list(&session, leader));
        let agents = cx.background_spawn(async move { check() }).await?;
        let is_same = self.this.update(cx, |this, cx| this.is_still_there(lead, front, cx)).ok()?;
        let still_works = agents.iter().any(|a| a.id == agent.id && a.state.active());
        (is_same && still_works).then_some(agents)
    }

    /// Moves the answer back that a Down moved in a prompt, from the second one to the first, unless the user
    /// pressed something.
    async fn take_back_down(&self, cx: &mut AsyncApp) {
        let is_moved = |rows: &[Arc<TerminalRow>]| selected_answer(rows) == Some(2);
        if super::term_find::end_frame(&self.terminal, cx, |f| is_moved(&f.rows)).await.is_none_or(|f| !is_moved(&f.rows)) {
            return;
        }
        let press_up = |this: &mut CozzleApp, cx: &mut Context<CozzleApp>| {
            if this.runs_claude(self.lead, cx) && !CozzleApp::is_user_typing(self.lead, self.start) {
                self.terminal.update(cx, |state, cx| crate::term_activity::send_text(state, UP, cx));
            }
        };
        self.this.update(cx, press_up).ok();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use gpui_cn::terminal::frame::{CellSpan, RowId, Style, StyleRun, TerminalRow};

    // Not `super::*`: that brings a `test` macro of the UI toolkit.
    use super::{DOWN, ENTER, Panel, Row, Step, Stop, UP, next_step, path_to, selected_answer};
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

    /// The permission prompt after one Down.
    pub(super) fn moved_answer() -> String {
        fixture("permission").replacen(" ❯ 1.", "   1.", 1).replacen("   2.", " ❯ 2.", 1)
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
        let with_gone = [&alpha, &beta, &gone];
        assert_eq!(step("closed", &[&gone], &with_gone, None), Step::Stop(Stop::NoRow));
        assert_eq!(step("on-main", &[&gone], &with_gone, Some(DOWN)), Step::Stop(Stop::Unsure), "a key went out already");
    }

    #[test]
    fn contract_a_message_box_without_the_panel_and_a_status_line_like_it() {
        let alpha = agent("a", "Alpha task", None);
        let text = fixture("closed");
        let bare = &text[..text.find("  ⏺ main").expect("a panel")];
        let bare = Panel::read(&rows(bare)).expect("the message box");
        assert_eq!(next_step(&bare, &[&alpha], &[&alpha], None), Step::Stop(Stop::NoRow));
        // The user's status line shows the branch with the same circle.
        assert_eq!(panel("status-line-main").rows.len(), 3);
        assert_eq!(step("status-line-main", &[&alpha], &[&alpha], None), Step::Press(DOWN));
    }

    #[test]
    fn contract_the_selected_answer_of_a_prompt() {
        let answer = |text: &str| selected_answer(&rows(text));
        assert_eq!(answer(&fixture("permission")), Some(1));
        assert_eq!(answer(&moved_answer()), Some(2));
        let numbered = fixture("closed").replacen("❯ Hand the work out", "❯ 2. Hand the work out", 1);
        assert_eq!(answer(&numbered), None, "a message sent earlier");
        assert_eq!(answer("one\ntwo"), None);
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
        assert_eq!(on(&long, None), Step::Stop(Stop::NoRow), "nothing says there are more");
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
    use super::tests::{agent, fixture, moved_answer};
    use super::{Stop, Subagent};
    use crate::pty_client::set_test_status;

    const TO_BETA: [&str; 3] = ["on-main", "on-first", "on-second"];

    /// A window whose first tab runs Claude Code with the subagents Alpha and Beta. Another tab is in view.
    fn open(cx: &mut TestAppContext, repo: &test_ui::Repo) -> (AppWindow, usize) {
        let app = test_ui::open_app(cx, &[&repo.work]);
        let lead = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.front(cx, lead, "claude");
        list(&app, cx, lead, vec![agent("a", "Alpha task", None), agent("b", "Beta task", None)]);
        app.dispatch(cx, crate::shortcuts::NewTerminal);
        assert_ne!(app.read(cx, |a, _| a.active_tab_id()), Some(lead));
        (app, lead)
    }

    fn list(app: &AppWindow, cx: &mut TestAppContext, lead: usize, agents: Vec<Subagent>) {
        app.act(cx, move |a, _, _| {
            a.sub.lists.insert(lead, (Default::default(), agents));
        });
    }

    fn says(tab: usize, screen: &str) {
        let text = match screen {
            "moved" => moved_answer(),
            "no panel" => fixture("closed").split("  ⏺ main").next().unwrap_or_default().to_owned(),
            screen => fixture(screen),
        };
        test_ui::shell_says(tab, &format!("\x1b[H\x1b[2J{}", text.trim_end().replace('\n', "\r\n")));
    }

    fn click(app: &AppWindow, cx: &mut TestAppContext, lead: usize, id: &'static str) {
        app.act(cx, move |a, window, cx| {
            let agent = a.sub.lists[&lead].1.iter().find(|a| a.id == id).expect("listed").clone();
            a.open_subagent(0, &agent, window, cx);
        });
        assert_eq!(app.read(cx, |a, _| a.active_tab_id()), Some(lead), "the agent's terminal is in view");
    }

    /// Waits for the end of the walk. The terminal shows the next of `screens` after each key, `blocked` being a
    /// permission prompt that Claude Code also reports. Gives the keys of this walk and the line it ended with.
    fn walk(app: &AppWindow, cx: &mut TestAppContext, lead: usize, screens: &[&str]) -> (String, Option<String>) {
        app.act(cx, |a, _, _| a.toast = None);
        let before = typed(lead).len();
        let mut shown = 0;
        test_ui::wait_until(cx, app.window, |cx| {
            let keys = typed(lead)[before..].matches(['\x1b', '\r']).count();
            if shown < keys.min(screens.len()) {
                if screens[shown] == "blocked" {
                    set_test_status(lead, "blocked");
                }
                says(lead, if screens[shown] == "blocked" { "permission" } else { screens[shown] });
                shown += 1;
            }
            cx.executor().advance_clock(Duration::from_millis(10));
            app.read(cx, move |a, _| !a.sub.opening.contains_key(&lead))
        });
        (typed(lead)[before..].to_owned(), app.read(cx, |a, _| a.toast.as_ref().map(|(text, _)| text.clone())))
    }

    fn ended(keys: &str, stop: Option<Stop>) -> (String, Option<String>) {
        let keys = keys.replace('v', "\x1b[B").replace('^', "\x1b[A").replace('>', "\r");
        (keys, stop.map(|stop| stop.text().to_owned()))
    }

    /// A late Enter would approve a permission prompt, so the user presses it.
    #[gpui_kit::test]
    fn a_click_selects_the_row_and_leaves_enter_to_the_user(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-select");
        let (app, lead) = open(cx, &repo);
        says(lead, "closed");
        click(&app, cx, lead, "b");
        assert_eq!(walk(&app, cx, lead, &TO_BETA), ended("vvv", Some(Stop::Selected)));
        // The user pressed it. Another click finds it open.
        says(lead, "open");
        click(&app, cx, lead, "b");
        assert_eq!(walk(&app, cx, lead, &[]), ended("", None));
        assert!(app.read(cx, |a, _| a.workspaces[0].tabs.iter().all(|t| t.kind != TabKind::Subagent)));
        // A nested one: its parent has to be opened first.
        list(&app, cx, lead, vec![agent("p", "Parent task", None), agent("c", "Child task", Some("p"))]);
        says(lead, "nested");
        click(&app, cx, lead, "c");
        assert_eq!(walk(&app, cx, lead, &["nested-on-parent"]), ended("v", Some(Stop::Selected)));
    }

    /// Without permission prompts nothing can come up that a late Enter would approve.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn enter_goes_out_only_in_a_session_without_permission_prompts(cx: &mut TestAppContext) {
        use super::super::asks::ui_tests::by_mode::Claude;
        let test = concat!(module_path!(), "::enter_goes_out_only_in_a_session_without_permission_prompts");
        let Some(home) = crate::test_home::isolated(test) else { return };
        let repo = test_ui::Repo::new("panel-enter");
        let (app, lead) = open(cx, &repo);
        let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
        let session = crate::sessions::claude_project_dir(&home.join(".claude"), &root).join("s.jsonl");
        let subs = session.with_extension("").join("subagents");
        std::fs::create_dir_all(&subs).expect("the test home is writable");
        let describe = |id: &str, name: &str, end: &str| {
            let meta = format!(r#"{{"agentType":"general-purpose","description":"{name}","requestShape":"background"{end}}}"#);
            std::fs::write(subs.join(format!("agent-{id}.meta.json")), meta).expect("writes");
            std::fs::write(subs.join(format!("agent-{id}.jsonl")), "{\"type\":\"user\"}\n").expect("writes");
        };
        let relist = |app: &AppWindow, cx: &mut TestAppContext| {
            let leader = Some(crate::subagents::Leader { start: std::time::SystemTime::UNIX_EPOCH, turn: true });
            let (session, agents) = (session.clone(), crate::subagents::list(&session, leader));
            assert!(agents.len() == 2 && agents.iter().all(|a| a.state.active()), "{agents:?}");
            app.act(cx, move |a, _, cx| a.show_list(lead, session, agents, std::time::SystemTime::UNIX_EPOCH, cx));
        };
        describe("a", "Alpha task", "");
        describe("b", "Beta task", "");
        let (skips, bypass) = ("--dangerously-skip-permissions", "bypassPermissions");
        let opened = [&TO_BETA[..], &["open"]].concat();
        for (flag, mode, settings, end) in [
            (skips, bypass, "{}", ended("vvv>", None)),
            (skips, "default", "{}", ended("vvv", Some(Stop::Selected))),
            ("--allow-dangerously-skip-permissions", bypass, "{}", ended("vvv", Some(Stop::Selected))),
            (skips, bypass, r#"{"permissions": {"ask": ["Bash"]}}"#, ended("vvv", Some(Stop::Selected))),
        ] {
            let _claude = Claude::start(&app, cx, lead, &home, flag, mode);
            std::fs::write(home.join(".claude/settings.json"), settings).expect("writes");
            relist(&app, cx);
            says(lead, "closed");
            click(&app, cx, lead, "b");
            assert_eq!(walk(&app, cx, lead, &opened), end, "{flag} {mode} {settings}");
        }
        std::fs::write(home.join(".claude/settings.json"), "{}").expect("writes");
        let _claude = Claude::start(&app, cx, lead, &home, skips, bypass);
        // Something else may have got the Enter.
        relist(&app, cx);
        says(lead, "on-second");
        click(&app, cx, lead, "b");
        assert_eq!(walk(&app, cx, lead, &["permission"]), ended(">", Some(Stop::Entered)));
        // It ended since the list was read: its row can be another one's by now.
        says(lead, "on-second");
        describe("b", "Beta task", r#","finished":true"#);
        click(&app, cx, lead, "b");
        assert_eq!(walk(&app, cx, lead, &[]).0, "");
    }

    #[gpui_kit::test]
    fn nothing_is_typed_into_a_message_or_a_prompt(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-held");
        let (app, lead) = open(cx, &repo);
        for (screen, stop) in [("draft", Stop::Draft), ("permission", Stop::Asked)] {
            says(lead, screen);
            click(&app, cx, lead, "b");
            assert_eq!(walk(&app, cx, lead, &[]), ended("", Some(stop)), "{screen}");
        }
        // Claude Code reports the prompt before it is on the screen.
        says(lead, "closed");
        set_test_status(lead, "blocked");
        click(&app, cx, lead, "b");
        assert_eq!(walk(&app, cx, lead, &[]), ended("", Some(Stop::Asked)));
    }

    #[gpui_kit::test]
    fn a_prompt_that_comes_up_on_the_way_gets_no_key(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-race");
        let (app, lead) = open(cx, &repo);
        says(lead, "closed");
        click(&app, cx, lead, "b");
        let end = ended("vv", Some(Stop::Moved));
        assert_eq!(walk(&app, cx, lead, &["on-main", "blocked"]), end, "the last key may have moved the answer");
    }

    /// The Down reached the prompt. One Up puts the first answer back, but not under the user's hands.
    #[gpui_kit::test]
    fn an_answer_that_a_down_moved_is_moved_back(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-back");
        let (app, lead) = open(cx, &repo);
        says(lead, "closed");
        click(&app, cx, lead, "b");
        assert_eq!(walk(&app, cx, lead, &["moved", "permission"]), ended("v^", Some(Stop::Moved)));
        says(lead, "closed");
        click(&app, cx, lead, "b");
        test_ui::wait_until(cx, app.window, |cx| {
            cx.executor().advance_clock(Duration::from_millis(10));
            typed(lead).ends_with("\x1b[B")
        });
        app.keys(cx, "left");
        says(lead, "moved");
        let (keys, line) = walk(&app, cx, lead, &[]);
        assert!(!keys.contains("\x1b[A"), "{keys:?}");
        assert_eq!(line.as_deref(), Some(Stop::Moved.text()));
    }

    /// Their keys may not be on the screen yet when cozzle reads it. Also an arrow key: it selects another row.
    #[gpui_kit::test]
    fn no_key_goes_out_once_the_user_types(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-typing");
        let (app, lead) = open(cx, &repo);
        for key in ["h", "up"] {
            says(lead, "closed");
            click(&app, cx, lead, "b");
            app.keys(cx, key);
            let (keys, line) = walk(&app, cx, lead, &TO_BETA);
            assert_eq!((keys.as_str(), line.as_deref()), ("", Some(Stop::Unsure.text())), "{key}");
        }
    }

    /// As with a Claude Code whose panel leaves it out.
    #[gpui_kit::test]
    fn a_subagent_without_a_row_shows_its_log(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-none");
        for screen in ["no panel", "same-name"] {
            // A window of its own: the log takes half of the terminal's.
            let (app, lead) = open(cx, &repo);
            says(lead, screen);
            click(&app, cx, lead, "b");
            assert_eq!(walk(&app, cx, lead, &[]), ended("", None), "{screen}");
            let has_log = app.read(cx, |a, _| a.workspaces[0].tabs.iter().any(|t| t.kind == TabKind::Subagent));
            assert!(has_log, "{screen}");
        }
        let (app, lead) = open(cx, &repo);
        let mut worker = agent("w", "Worker", None);
        worker.path = "/s1/subagents/workflows/run/agent-w.jsonl".into();
        list(&app, cx, lead, vec![worker]);
        assert_eq!(app.read(cx, |a, cx| a.terminal_for(&a.sub.lists[&lead].1[0], cx)), None, "never in the panel");
    }

    #[gpui_kit::test]
    fn nothing_else_types_meanwhile(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-alone");
        let (app, lead) = open(cx, &repo);
        app.front(cx, lead, "zsh");
        let send = |cx: &mut TestAppContext| app.command(cx, Some(lead), &["tab", "send", "self", "ls"]);
        app.act(cx, move |a, _, _| {
            a.sub.opening.insert(lead, super::Opening { id: "b".into(), next: None });
        });
        assert!(send(cx).expect_err("held").contains("opening a subagent"));
        app.front(cx, lead, "claude");
        let ask = serde_json::json!({"tool_name": "Bash", "tool_input": {"command": "ls"}, "session_id": "s"});
        let ask = crate::agent_ask::summarize(&ask, false).expect("a tool").to_json().to_string();
        let rx = app.command_later(cx, Some(lead), &["ask", &ask]);
        let deny = |cx: &mut TestAppContext| {
            app.act(cx, |a, _, cx| {
                let seq = a.asks[0].seq;
                a.answer_ask(seq, crate::agent_ask::Choice::Deny, cx);
            });
            test_ui::settle(cx, app.window);
            app.read(cx, |a, _| a.asks.len())
        };
        assert_eq!((deny(cx), rx.is_empty(), typed(lead).as_str()), (1, true, ""), "the request still waits");
        app.act(cx, |a, _, _| a.sub.opening.clear());
        // The answer also needs a read of the terminal (`read_drafts`).
        test_ui::wait_until(cx, app.window, |cx| {
            app.act(cx, |a, _, cx| a.tick_asks(cx));
            cx.executor().advance_clock(Duration::from_millis(10));
            deny(cx) == 0
        });
    }

    #[gpui_kit::test]
    fn a_second_click_takes_over(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-second");
        let (app, lead) = open(cx, &repo);
        says(lead, "closed");
        click(&app, cx, lead, "b");
        click(&app, cx, lead, "a");
        assert_eq!(walk(&app, cx, lead, &["on-main", "on-first"]), ended("vv", Some(Stop::Selected)), "Alpha's row");
        // The tab went meanwhile: nothing to say.
        says(lead, "closed");
        click(&app, cx, lead, "b");
        app.act(cx, move |a, _, cx| a.close_tabs_now(0, |_, id| id == lead, cx));
        test_ui::wait_until(cx, app.window, |cx| {
            cx.executor().advance_clock(Duration::from_millis(10));
            app.read(cx, move |a, _| !a.sub.opening.contains_key(&lead))
        });
        assert!(app.read(cx, |a, _| a.toast.as_ref().is_none_or(|(text, _)| text == Stop::Selected.text())));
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
