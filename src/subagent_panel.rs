//! Opens a running subagent of Claude Code in the terminal of its agent, where the user can type to it.
//!
//! Claude Code 2.1.333 and later do it themselves: a module of cozzle's plugin (`open_subagent.js`) answers Ctrl+^
//! with the view of the subagent that cozzle names in a file. Claude Code raises that event only while its message
//! box has the keyboard, and Ctrl+^ does nothing in a prompt. A key late for the message box is lost, no more.
//!
//! That event does not come while another subagent is open or a row of the panel is selected, nor in an older Claude
//! Code. There cozzle goes through the panel of subagents below the message box: Down goes into it and from row to
//! row, Enter opens the selected one. It presses the arrow keys, one at a time. It reads the screen before each key
//! and presses it only when the message box is empty, nothing waits for the user and the last key did what it should.
//! Otherwise it stops and says how to open the subagent by hand.
//!
//! cozzle never presses Enter. A prompt can come up between the read and the key, and Claude Code drops Enter only for
//! the first moment of a prompt (50 to 200 ms): a late one would answer it. Questions, plans and some removals ask
//! also in a session without permission prompts. A late Down only moves the selected answer. cozzle takes that back
//! when it can, and tells the user to check. It never presses Esc or `x` either: they stop a subagent.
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
/// Ctrl+^, a single byte: nothing can come between its parts. Claude Code binds nothing to it.
const OPEN: &str = "\x1e";
/// Far more than a long list takes.
const MAX_KEYS: usize = 100;
/// How long the line that says why it was not opened stays.
const HINT_FOR: Duration = Duration::from_secs(6);
/// A finished subagent can keep its row this long (30 s in Claude Code), and cozzle's list is seconds old.
const ROW_STAYS: Duration = Duration::from_secs(60);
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

    /// Whether the conversation of a subagent is on the screen, not the main one. None: the panel does not say.
    fn is_in_subagent(&self) -> Option<bool> {
        self.rows.first().filter(|row| row.is_main()).map(|main| !main.is_open)
    }

    /// Whether the panel shows one of `path`, or can among the rows that do not fit.
    fn has_row(&self, path: &[&Subagent]) -> bool {
        self.above + self.below > 0 || path.iter().any(|agent| self.rows.iter().any(|row| row.may_be(agent)))
    }

    fn selected(&self) -> Option<usize> {
        self.rows.iter().position(|row| row.is_selected)
    }

    /// Whether an arrow key, pressed on the screen `before`, has done its work here.
    fn has_moved(&self, before: &Self) -> bool {
        let name = |panel: &Self, row: Option<usize>| row.map(|i| (i, panel.rows[i].without_figures().to_owned()));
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

/// The file that names a subagent for `open_subagent.js`. It goes with this value: a key that Claude Code reads later
/// opens nothing.
struct Request(std::path::PathBuf);

impl Request {
    fn new(id: &str) -> Option<Self> {
        let is_plain = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
        let dir = crate::agent_skill::open_requests_dir().filter(|_| is_plain)?;
        crate::agent_state::write_private(&dir, id, b"");
        let request = Self(dir.join(id));
        request.0.exists().then_some(request)
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Whether the user's own key bindings leave Ctrl+^ alone. Bound for prompts, it could answer one.
fn is_open_key_free(claude_dir: &std::path::Path) -> bool {
    match std::fs::read_to_string(claude_dir.join("keybindings.json")) {
        Ok(text) => !text.contains('^') && !text.to_ascii_lowercase().contains("\\u005e"),
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Why the walk to a subagent ends, unless it is open already.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stop {
    /// Its row, or that of its parent, is selected. The user opens it.
    Selected,
    /// Text in the message box. It would go to the subagent with the next Enter.
    Draft,
    /// Something waits for the user's answer.
    Asked,
    /// A prompt came up as a key went out and may have got it.
    Moved,
    /// The last key did not do what it should.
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
    if last.is_none() && !panel.has_row(path) {
        return Step::Stop(Stop::NoRow);
    }
    // Text in the open subagent itself is for that one already.
    let is_open = path.first().is_some_and(|agent| panel.rows.iter().any(|row| row.is_open && row.may_be(agent)));
    if panel.has_draft && !is_open {
        return Step::Stop(Stop::Draft);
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
            Some(at) if at == i => Step::Stop(Stop::Selected),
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
    /// The tab whose agent started `agent`, when the user can open it in that terminal: a Claude Code that runs,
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

    /// Shows tab `lead` with the keyboard in it, selects `agent` there and says what the user can do.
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
        let start = Instant::now();
        cx.spawn_in(window, async move |this, cx| {
            let stop = Walk { this: this.clone(), lead, terminal, start }.to(&agent, &agents, cx).await.err();
            this.update_in(cx, |this, window, cx| {
                let next = this.sub.opening.remove(&lead).and_then(|opening| opening.next);
                // The user is elsewhere by now: a line about this terminal says nothing there.
                if this.active_tab_id() == Some(lead) {
                    let stop = stop.map(|stop| stop.with(this.awaits_user(lead, cx)));
                    this.opening_ended(lead, &agent, stop, next, start, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Goes on to `next`, shows the log of `agent` when it has no row, or says what the user can do.
    #[allow(clippy::too_many_arguments)]
    fn opening_ended(
        &mut self,
        lead: usize,
        agent: &Subagent,
        stop: Option<Stop>,
        next: Option<Subagent>,
        start: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // After a key that may have gone elsewhere the user has to look first.
        let may_go_on = !matches!(stop, Some(Stop::Lost | Stop::Moved));
        match (stop, next) {
            (_, Some(next)) if may_go_on => self.open_in_terminal(lead, &next, window, cx),
            (Some(Stop::NoRow), _) => {
                // The log takes the keyboard.
                if !Self::is_user_typing(lead, start) {
                    self.open_agent_tab(self.active_workspace, agent, window, cx);
                    cx.notify();
                }
            }
            (Some(stop), _) if self.runs_claude(lead, cx) => self.show_toast(stop.text().to_owned(), HINT_FOR, cx),
            _ => {}
        }
    }

    /// Whether the user pressed a key in tab `lead` since `start`. It may not be on the screen yet.
    fn is_user_typing(lead: usize, start: Instant) -> bool {
        crate::term_activity::times(lead).pressed.is_some_and(|at| at >= start)
    }

    /// Whether a key now reaches the Claude Code in tab `lead` as its screen shows it: the user pressed none since
    /// `start`, and no input still waits to get there.
    fn is_input_quiet(&self, lead: usize, start: Instant, cx: &App) -> bool {
        let terminal = self.tab_ref(lead).and_then(|t| t.terminal.as_ref());
        !Self::is_user_typing(lead, start) && terminal.is_some_and(|t| t.read(cx).input_backlog() == 0) && self.runs_claude(lead, cx)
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
        let terminal = terminal.filter(|_| self.is_input_quiet(lead, start, cx)).ok_or(Stop::Unsure)?;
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
    async fn to(&self, agent: &Subagent, agents: &[Subagent], cx: &mut AsyncApp) -> Result<(), Stop> {
        let path = path_to(agent, agents);
        let now = std::time::SystemTime::now();
        let may_have_row = |a: &&Subagent| {
            a.state.active() || now.duration_since(a.started + a.elapsed).is_ok_and(|ago| ago <= ROW_STAYS)
        };
        let with_rows: Vec<&Subagent> = agents.iter().filter(may_have_row).collect();
        let mut last: Option<(&'static str, Panel)> = None;
        for _ in 0..MAX_KEYS {
            let panel = match self.look(&path, last.as_ref().map(|(_, before)| before), cx).await {
                Err(stop @ (Stop::Moved | Stop::Lost)) if last.as_ref().is_some_and(|(key, _)| *key == DOWN) => {
                    self.take_back_down(cx).await;
                    return Err(stop);
                }
                panel => panel?,
            };
            let step = next_step(&panel, &path, &with_rows, last.as_ref().map(|(key, _)| *key));
            let is_open_here = matches!(step, Step::Opened | Step::Stop(Stop::Draft | Stop::NoRow));
            if last.is_none() && !is_open_here && self.open_at_once(&panel, agent, cx).await? {
                return Ok(());
            }
            let key = match step {
                Step::Press(key) => key,
                Step::Opened => return Ok(()),
                Step::Stop(stop) => return Err(stop),
            };
            // No await between the read and the key.
            let press = |this: &mut CozzleApp, cx: &mut Context<CozzleApp>| this.press_in_panel(self.lead, key, self.start, cx);
            self.this.update(cx, press).map_err(|_| Stop::Unsure)??;
            last = Some((key, panel));
        }
        Err(Stop::Unsure)
    }

    /// Has Claude Code open `agent` itself (`open_subagent.js`). False: it did not, and the key does nothing any more.
    async fn open_at_once(&self, panel: &Panel, agent: &Subagent, cx: &mut AsyncApp) -> Result<bool, Stop> {
        let is_at_message_box = panel.is_in_subagent() == Some(false) && panel.selected().is_none() && !panel.is_on_tasks;
        // Tests don't depend on the user's key bindings.
        let is_key_free = || {
            cfg!(test) || crate::sessions::home_dir().is_some_and(|home| is_open_key_free(&crate::sessions::claude_dir(&home)))
        };
        if !is_at_message_box || !is_key_free() {
            return Ok(false);
        }
        let Some(_request) = Request::new(&agent.id) else {
            return Ok(false);
        };
        let press = |this: &mut CozzleApp, cx: &mut Context<CozzleApp>| this.press_in_panel(self.lead, OPEN, self.start, cx);
        self.this.update(cx, press).map_err(|_| Stop::Unsure)??;
        let is_open = |rows: &[Arc<TerminalRow>]| Panel::read(rows).and_then(|panel| panel.is_in_subagent()) == Some(true);
        let screen =
            super::term_find::end_frame(&self.terminal, cx, |f| is_open(&f.rows) || selected_answer(&f.rows).is_some());
        let rows = screen.await.map(|f| f.rows.clone()).unwrap_or_default();
        // Only the arrow keys can have moved an answer.
        if selected_answer(&rows).is_some() { Err(Stop::Asked) } else { Ok(is_open(&rows)) }
    }

    /// The panel once the last key did its work, or at the start once it has a row of `path`.
    async fn look(&self, path: &[&Subagent], before: Option<&Panel>, cx: &mut AsyncApp) -> Result<Panel, Stop> {
        let is_settled = |panel: &Panel| match before {
            Some(before) => panel.has_moved(before),
            None => panel.has_row(path),
        };
        let screen = super::term_find::end_frame(&self.terminal, cx, |f| {
            Panel::read(&f.rows).as_ref().is_some_and(is_settled) || selected_answer(&f.rows).is_some()
        });
        let rows = screen.await.map(|f| f.rows.clone()).unwrap_or_default();
        let is_prompt = selected_answer(&rows).is_some();
        match (Panel::read(&rows), before) {
            (Some(panel), _) if is_settled(&panel) => Ok(panel),
            (None, None) if is_prompt => Err(Stop::Asked),
            (None, Some(_)) if is_prompt => Err(Stop::Moved),
            (_, Some(_)) => Err(Stop::Lost),
            (panel, None) => panel.ok_or(Stop::Unsure),
        }
    }

    /// Moves the answer back that a Down moved in a prompt, from the second one to the first, unless the user
    /// pressed something.
    async fn take_back_down(&self, cx: &mut AsyncApp) {
        let is_moved = |rows: &[Arc<TerminalRow>]| selected_answer(rows) == Some(2);
        if super::term_find::end_frame(&self.terminal, cx, |f| is_moved(&f.rows)).await.is_none_or(|f| !is_moved(&f.rows)) {
            return;
        }
        let press_up = |this: &mut CozzleApp, cx: &mut Context<CozzleApp>| {
            if this.is_input_quiet(self.lead, self.start, cx) {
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
    use super::{DOWN, Panel, Request, Row, Step, Stop, UP, is_open_key_free, next_step, path_to, selected_answer};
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

    const SELECTED: Step = Step::Stop(Stop::Selected);

    fn step(screen: &str, path: &[&Subagent], agents: &[&Subagent], last: Option<&str>) -> Step {
        next_step(&panel(screen), path, agents, last)
    }

    #[test]
    fn contract_the_panel_leads_to_a_subagent() {
        let (alpha, beta) = (agent("a", "Alpha task", None), agent("b", "Beta task", None));
        let all = [&alpha, &beta];
        for (screen, to_alpha, to_beta) in [
            ("closed", Step::Press(DOWN), Step::Press(DOWN)),
            ("on-main", Step::Press(DOWN), Step::Press(DOWN)),
            ("on-first", SELECTED, Step::Press(DOWN)),
            ("on-second", Step::Press(UP), SELECTED),
            ("closed-2.1.295", Step::Press(DOWN), Step::Press(DOWN)),
            ("on-first-2.1.295", SELECTED, Step::Press(DOWN)),
        ] {
            assert_eq!(step(screen, &[&alpha], &all, None), to_alpha, "{screen}");
            assert_eq!(step(screen, &[&beta], &all, None), to_beta, "{screen}");
        }
        assert_eq!(step("open", &[&beta], &all, None), Step::Opened);
        // Another one is open.
        assert_eq!(step("open", &[&alpha], &all, None), Step::Press(UP));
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
        assert_eq!(step("nested-on-parent", &path, &all, None), SELECTED);
        assert_eq!(step("nested-open", &path, &all, None), Step::Press(DOWN), "the child is right below");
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
    fn contract_whether_a_subagent_is_on_the_screen() {
        for (screen, is_in) in [("closed", false), ("on-second", false), ("open", true), ("nested-open", true), ("closed-2.1.295", false)] {
            assert_eq!(panel(screen).is_in_subagent(), Some(is_in), "{screen}");
        }
        assert_eq!(Panel { rows: Vec::new(), ..panel("open") }.is_in_subagent(), None);
    }

    #[test]
    fn a_request_goes_with_its_walk_and_names_only_an_id() {
        let request = Request::new("a5edba39bca26e801").expect("written");
        let file = request.0.clone();
        assert_eq!(file.parent(), crate::agent_skill::open_requests_dir().as_deref());
        assert!(file.exists());
        drop(request);
        assert!(!file.exists());
        for id in ["", "..", "a/b", "a\\b", "a b"] {
            assert!(Request::new(id).is_none(), "{id}");
        }
    }

    #[test]
    fn a_key_the_user_bound_is_not_pressed() {
        let dir = std::env::temp_dir().join(format!("cozzle-open-key-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir is writable");
        let file = dir.join("keybindings.json");
        assert!(is_open_key_free(&dir), "no file");
        let bound = |key: &str| format!(r#"{{"bindings":[{{"context":"Select","bindings":{{"{key}":"select:accept"}}}}]}}"#);
        for (key, is_free) in [("ctrl+y", true), ("ctrl+^", false), ("Control+^", false), (r"ctrl+\u005E", false)] {
            std::fs::write(&file, bound(key)).expect("temp dir is writable");
            assert_eq!(is_open_key_free(&dir), is_free, "{key}");
        }
        std::fs::remove_dir_all(&dir).expect("temp dir is writable");
    }

    #[test]
    fn a_key_has_worked_once_the_selection_moved() {
        let (closed, main, first) = (panel("closed"), panel("on-main"), panel("on-first"));
        assert!(!closed.has_moved(&closed));
        assert!(main.has_moved(&closed) && first.has_moved(&main));
        // Only the time went on. A shortened description has a single space before it.
        for screen in ["on-first", "narrow-on-first"] {
            let text = fixture(screen);
            let later = Panel::read(&rows(&text.replace("s · ↓ 10 tokens", "9s · ↓ 99 tokens"))).expect("a panel");
            assert!(later != panel(screen) && !later.has_moved(&panel(screen)), "{screen}");
        }
        // The line about background tasks comes before the panel.
        let hints = "? for shortcuts · ← for agents · ↓ to manage";
        let tasks = fixture("closed").replace(hints, "2 background tasks · enter to view tasks");
        assert!(Panel::read(&rows(&tasks)).expect("a panel").has_moved(&closed));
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

    /// With a Claude Code that does not open it itself.
    const TO_BETA: [&str; 4] = ["", "on-main", "on-first", "on-second"];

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

    /// Waits for the end of the walk. The terminal shows the next of `screens` after each key, `` being no change and
    /// `blocked` a permission prompt that Claude Code also reports. Gives the keys of this walk and the line it ended with.
    fn walk(app: &AppWindow, cx: &mut TestAppContext, lead: usize, screens: &[&str]) -> (String, Option<String>) {
        app.act(cx, |a, _, _| a.toast = None);
        let before = typed(lead).len();
        let mut shown = 0;
        test_ui::wait_until(cx, app.window, |cx| {
            let keys = typed(lead)[before..].matches(['\x1b', '\r', '\x1e']).count();
            if shown < keys.min(screens.len()) {
                if screens[shown] == "blocked" {
                    set_test_status(lead, "blocked");
                }
                match screens[shown] {
                    "" => {}
                    "blocked" => says(lead, "permission"),
                    screen => says(lead, screen),
                }
                shown += 1;
            }
            cx.executor().advance_clock(Duration::from_millis(10));
            app.read(cx, move |a, _| !a.sub.opening.contains_key(&lead))
        });
        (typed(lead)[before..].to_owned(), app.read(cx, |a, _| a.toast.as_ref().map(|(text, _)| text.clone())))
    }

    /// `!` is Ctrl+^, `v` and `^` are the arrow keys and `>` is Enter.
    fn ended(keys: &str, stop: Option<Stop>) -> (String, Option<String>) {
        let keys = keys.replace('v', "\x1b[B").replace('^', "\x1b[A").replace('>', "\r").replace('!', super::OPEN);
        (keys, stop.map(|stop| stop.text().to_owned()))
    }

    #[gpui_kit::test]
    fn claude_code_opens_the_subagent_itself(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-direct");
        let (app, lead) = open(cx, &repo);
        says(lead, "closed");
        click(&app, cx, lead, "b");
        assert_eq!(walk(&app, cx, lead, &["open"]), ended("!", None));
        let requests = crate::agent_skill::open_requests_dir().expect("a home");
        assert_eq!(requests.read_dir().expect("made for the request").count(), 0, "a late key opens nothing");
        // One that another subagent started has no row yet, and two of the same name look alike.
        list(&app, cx, lead, vec![agent("p", "Parent task", None), agent("c", "Child task", Some("p"))]);
        says(lead, "nested");
        click(&app, cx, lead, "c");
        assert_eq!(walk(&app, cx, lead, &["nested-open"]), ended("!", None));
        list(&app, cx, lead, vec![agent("1", "Same name", None), agent("2", "Same name", None)]);
        says(lead, "same-name");
        click(&app, cx, lead, "2");
        assert_eq!(walk(&app, cx, lead, &["open"]), ended("!", None));
    }

    /// Ctrl+^ does nothing in a prompt. No key follows it there, whenever the prompt comes up.
    #[gpui_kit::test]
    fn no_key_follows_a_prompt(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-no-key");
        for (before, keys, stop) in [(0, "!", Stop::Asked), (1, "!v", Stop::Moved), (2, "!vv", Stop::Moved), (3, "!vvv", Stop::Moved)] {
            let (app, lead) = open(cx, &repo);
            says(lead, "closed");
            click(&app, cx, lead, "b");
            let screens = [&TO_BETA[..before], &["blocked"]].concat();
            assert_eq!(walk(&app, cx, lead, &screens), ended(keys, Some(stop)), "{before}");
        }
    }

    /// Another subagent is open, or the user went into the panel: Claude Code would not answer Ctrl+^ there.
    #[gpui_kit::test]
    fn the_panel_is_the_way_where_claude_code_does_not_open_it(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-other");
        let (app, lead) = open(cx, &repo);
        says(lead, "open");
        click(&app, cx, lead, "a");
        assert!(walk(&app, cx, lead, &[]).0.starts_with(super::UP));
        says(lead, "on-first");
        click(&app, cx, lead, "b");
        assert_eq!(walk(&app, cx, lead, &["on-second"]), ended("v", Some(Stop::Selected)));
    }

    /// A late Enter would answer a prompt, so the user presses it, and the keyboard is where it works at once.
    #[gpui_kit::test]
    fn a_click_selects_the_row_and_leaves_enter_to_the_user(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-select");
        let (app, lead) = open(cx, &repo);
        says(lead, "closed");
        click(&app, cx, lead, "b");
        assert_eq!(walk(&app, cx, lead, &TO_BETA), ended("!vvv", Some(Stop::Selected)));
        app.keys(cx, "enter");
        test_ui::wait_until(cx, app.window, |_| typed(lead).ends_with('\r'));
        // Another click finds it open.
        says(lead, "open");
        click(&app, cx, lead, "b");
        assert_eq!(walk(&app, cx, lead, &[]), ended("", None));
        assert!(app.read(cx, |a, _| a.workspaces[0].tabs.iter().all(|t| t.kind != TabKind::Subagent)));
        // A nested one: its parent has to be opened first.
        list(&app, cx, lead, vec![agent("p", "Parent task", None), agent("c", "Child task", Some("p"))]);
        says(lead, "nested");
        click(&app, cx, lead, "c");
        assert_eq!(walk(&app, cx, lead, &["", "nested-on-parent"]), ended("!v", Some(Stop::Selected)));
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
        let end = ended("!vv", Some(Stop::Moved));
        assert_eq!(walk(&app, cx, lead, &["", "on-main", "blocked"]), end, "the last key may have moved the answer");
    }

    /// The Down reached the prompt. One Up puts the first answer back, but not under the user's hands.
    #[gpui_kit::test]
    fn an_answer_that_a_down_moved_is_moved_back(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-back");
        let (app, lead) = open(cx, &repo);
        says(lead, "closed");
        click(&app, cx, lead, "b");
        assert_eq!(walk(&app, cx, lead, &["", "moved", "permission"]), ended("!v^", Some(Stop::Moved)));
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

    /// Keys that wait to reach the program change its screen after cozzle read it.
    #[gpui_kit::test]
    fn no_key_goes_out_behind_input_that_waits(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-backlog");
        let (app, lead) = open(cx, &repo);
        let press = |cx: &mut TestAppContext| {
            app.act(cx, move |a, _, cx| a.press_in_panel(lead, super::DOWN, std::time::Instant::now(), cx))
        };
        test_ui::while_busy(lead, || {
            let terminal = app.read(cx, |a, _| a.workspaces[0].tabs[0].terminal.clone().expect("started"));
            app.act(cx, move |_, _, cx| terminal.update(cx, |s, cx| crate::term_activity::send_text(s, "ls", cx)));
            assert_eq!(press(cx), Err(Stop::Unsure));
        });
        test_ui::wait_until(cx, app.window, |cx| press(cx).is_ok());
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
        assert_eq!(walk(&app, cx, lead, &["", "on-main", "on-first"]), ended("!vv", Some(Stop::Selected)), "Alpha's row");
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

    /// Nothing pulls the user back, and no line about the terminal shows in another tab.
    #[gpui_kit::test]
    fn a_user_who_moved_on_is_left_alone(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-moved-on");
        let (app, lead) = open(cx, &repo);
        let state = |app: &AppWindow, cx: &mut TestAppContext| app.read(cx, |a, _| (a.active_tab_id(), a.workspaces[0].tabs.len()));
        let other = app.read(cx, |a, _| a.workspaces[0].tabs[1].id);
        for (screen, clicks, then) in [("closed", &["b"][..], &TO_BETA[..]), ("no panel", &["b"], &[]), ("closed", &["b", "a"], &[])] {
            says(lead, screen);
            for id in clicks {
                click(&app, cx, lead, id);
            }
            app.act(cx, move |a, window, cx| a.go_to(&crate::notify::Target::Tab(other), window, cx));
            assert_eq!(walk(&app, cx, lead, then).1, None, "{screen} {clicks:?}");
            assert_eq!(state(&app, cx), (Some(other), 2), "{screen} {clicks:?}");
        }
        // Nor does a log take the keyboard from someone who types.
        says(lead, "no panel");
        click(&app, cx, lead, "b");
        app.keys(cx, "h");
        assert_eq!(walk(&app, cx, lead, &[]).1, None);
        assert_eq!(state(&app, cx), (Some(lead), 2));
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
