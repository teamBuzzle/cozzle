//! Opens a running subagent of Claude Code in the terminal of its agent, where the user can type to it.
//!
//! Claude Code 2.1.333 and later do it themselves: a module of cozzle's plugin (`open_subagent.js`) answers a key with
//! the view of the subagent that cozzle names in a file. The key is Ctrl+^, or Ctrl+] while another subagent is open
//! or the panel below the message box has the keyboard. The module gets neither while a prompt is up, and in a prompt
//! neither does anything. A late key is lost, no more. cozzle sends no other key: an arrow key or Enter that is late
//! would move or answer a prompt.
//!
//! Ctrl+] is Claude Code's own key for the last artifact of the session, and for the link under the cursor in the
//! conversation. cozzle does not press it where one of them could open.
//!
//! When the subagent does not open, as in an older Claude Code, its log opens beside the terminal, and a line says why
//! and how to get into the terminal. A click never ends without something to see.
//!
//! Measured on Claude Code 2.1.295, 2.1.307, 2.1.339 and 2.1.358 (`tests/fixtures/agents/claude-code/panel`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_cn::terminal::frame::TerminalRow;

use super::*;
use crate::i18n::tr;
use crate::subagents::Subagent;

/// Ctrl+^, a single byte: nothing can come between its parts. Claude Code binds nothing to it.
const OPEN: &str = "\x1e";
/// Ctrl+], a single byte too, for where Claude Code gives the module no Ctrl+^.
const OPEN_WITH_BUTTON: &str = "\x1d";
/// Claude Code gives up on a module that takes longer than 50 ms for Ctrl+^, as on a busy computer.
const TRIES: usize = 3;
/// How long the line that says why it was not opened stays.
const HINT_FOR: Duration = Duration::from_secs(10);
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
    /// The line about background tasks between the box and the panel has the keyboard.
    is_on_tasks: bool,
    /// The rule above the box holds a name.
    has_title: bool,
    /// The user moves a cursor through the conversation, where it can be on a link (Shift+Left, fullscreen).
    is_in_text: bool,
    has_draft: bool,
    /// A prompt is up that takes keys in a moment, or once the message is gone.
    is_held: bool,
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
            is_on_tasks: hints.iter().any(|line| line.ends_with("enter to view tasks")),
            has_title: !is_rule(&screen[top]),
            // The message box draws its own cursor inverted, unless it has moved.
            is_in_text: has_inverse(&screen[..top]) && !has_inverse(message),
            has_draft: has_draft(message),
            is_held: is_held(&screen[..top]),
        };
        panel.rows.extend(list.iter().map_while(|line| Row::read(line)));
        Some(panel)
    }

    /// Whether Claude Code gives the module Ctrl+^ here: in the main conversation, with the keyboard in the message box.
    fn takes_open_key(&self) -> bool {
        let is_main = self.rows.first().filter(|row| row.is_main()).map_or(!self.has_title, |main| main.is_open);
        is_main && !self.is_on_tasks && !self.rows.iter().any(|row| row.is_selected)
    }

    /// Whether `agent` is the open one. Two of the same name in `agents` look alike.
    fn shows(&self, agent: &Subagent, agents: &[Subagent]) -> bool {
        let open = self.rows.iter().find(|row| row.is_open && row.may_be(agent));
        open.is_some_and(|row| agents.iter().all(|other| other.id == agent.id || !row.may_be(other)))
    }
}

fn has_inverse(rows: &[Arc<TerminalRow>]) -> bool {
    rows.iter().any(|row| row.runs.iter().any(|run| run.style.inverse && !run.text.is_empty()))
}

/// The number of the selected answer of a prompt that is up.
fn selected_answer(screen: &[Arc<TerminalRow>]) -> Option<u32> {
    let number = |row: &Arc<TerminalRow>| row.text.trim_start().strip_prefix("❯ ")?.split_once(". ")?.0.parse().ok();
    // With a message box the line belongs to an earlier message.
    Panel::read(screen).is_none().then(|| screen.iter().rev().find_map(number))?
}

/// Whether the lines right above the message box say that a prompt waits. Not the whole screen: the conversation can
/// hold the same words.
fn is_held(above: &[Arc<TerminalRow>]) -> bool {
    let lines = above.iter().rev().map(|row| row.text.trim()).filter(|line| !line.is_empty());
    let mut last: Vec<&str> = lines.take(4).collect();
    last.reverse();
    crate::agent_ask::held_by_draft(&last.join(" "))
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

/// The file that names a subagent for `open_subagent.js`, which removes it once that subagent is open. Otherwise it
/// goes with this value: a key that Claude Code reads later opens nothing.
struct Request(std::path::PathBuf);

/// A file older than this is left over from a cozzle that ended early. A try takes half a second.
const LEFT_OVER: Duration = Duration::from_secs(5);

impl Request {
    fn new(id: &str) -> Option<Self> {
        let is_plain = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
        let dir = crate::agent_skill::open_requests_dir().filter(|_| is_plain)?;
        for file in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let age = file.metadata().and_then(|meta| meta.modified()).map(|at| at.elapsed().unwrap_or_default());
            if age.is_ok_and(|age| age > LEFT_OVER) {
                let _ = std::fs::remove_file(file.path());
            }
        }
        crate::agent_state::write_private(&dir, id, b"");
        let request = Self(dir.join(id));
        (!request.is_done()).then_some(request)
    }

    fn is_done(&self) -> bool {
        !self.0.exists()
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The configuration folder of the session that `agent` belongs to: `<folder>/projects/<project>/<session>/subagents/`.
fn config_dir(agent: &Subagent) -> Option<&std::path::Path> {
    agent.path.ancestors().find(|dir| dir.file_name().is_some_and(|name| name == "projects"))?.parent()
}

/// Whether the user's own key bindings leave both keys alone. Bound for prompts, they could answer one.
fn are_open_keys_free(claude_dir: &std::path::Path) -> bool {
    match std::fs::read_to_string(claude_dir.join("keybindings.json")) {
        Ok(text) => {
            let text = text.to_ascii_lowercase();
            !["+^", "+]", "\\u005e", "\\u005d", "app:openartifact"].iter().any(|used| text.contains(used))
        }
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Whether the records of the session say that it has an artifact, or cannot be read. `agent` is any of its subagents.
fn may_have_artifact(agent: &std::path::Path) -> bool {
    let Some(subagents) = agent.parent() else {
        return true;
    };
    let main = subagents.parent().map(|session| session.with_extension("jsonl"));
    let others = std::fs::read_dir(subagents).into_iter().flatten().flatten().map(|file| file.path());
    let others = others.filter(|path| path.extension().is_some_and(|end| end == "jsonl"));
    // A call of the tool, or the address of a page.
    let marks = [r#""name":"Artifact""#, r#""name":"mcp__claude-artifacts__"#, "claude.ai/code/artifact/", "claude.ai/artifact/"];
    let has_mark = |path: std::path::PathBuf| {
        let Ok(file) = std::fs::File::open(path) else {
            return true;
        };
        std::io::BufRead::split(std::io::BufReader::new(file), b'\n').any(|line| {
            line.map_or(true, |line| {
                let line = String::from_utf8_lossy(&line);
                marks.iter().any(|mark| line.contains(mark))
            })
        })
    };
    main.into_iter().chain(others).any(has_mark)
}
/// Why a subagent did not open in the terminal.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stop {
    /// Text in the message box. It would go to the subagent with the next Enter.
    Draft,
    /// Something waits for the user's answer.
    Asked,
    /// The user clicked another one.
    Replaced,
    /// Claude Code did not open it, or cozzle can't be sure that the key does nothing else.
    NotOpened,
}

impl Stop {
    fn text(self) -> &'static str {
        match self {
            Stop::Draft => tr("agent.subagent.open_draft"),
            Stop::Asked => tr("agent.subagent.open_asked"),
            Stop::Replaced | Stop::NotOpened => tr("agent.subagent.open_by_hand"),
        }
    }
}

impl CozzleApp {
    /// The tab whose agent started `agent`, when the user can open it in that terminal: a Claude Code that runs,
    /// with the subagent still at work. Claude Code opens none of a workflow.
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

    /// Shows tab `lead` with the keyboard in it and has Claude Code open `agent` there, or else shows its log.
    pub(super) fn open_in_terminal(&mut self, lead: usize, agent: &Subagent, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to(&crate::notify::Target::Tab(lead), window, cx);
        // One at a time: the last click counts.
        if let Some(opening) = self.sub.opening.get_mut(&lead) {
            opening.next = (opening.id != agent.id).then(|| agent.clone());
            return;
        }
        let Some(terminal) = self.tab_ref(lead).and_then(|t| t.terminal.clone()) else {
            return self.open_agent_tab(self.active_workspace, agent, window, cx);
        };
        self.sub.opening.insert(lead, Opening { id: agent.id.clone(), next: None });
        let agents = self.sub.lists.get(&lead).map(|(_, agents)| agents.clone()).unwrap_or_default();
        let agent = agent.clone();
        let start = Instant::now();
        cx.spawn_in(window, async move |this, cx| {
            let stop = Walk { this: this.clone(), lead, terminal, start }.to(&agent, &agents, cx).await.err();
            this.update_in(cx, |this, window, cx| {
                let next = this.sub.opening.remove(&lead).and_then(|opening| opening.next);
                // The user is elsewhere by now.
                if this.active_tab_id() != Some(lead) {
                    return;
                }
                match (next, stop) {
                    (Some(next), _) => this.open_in_terminal(lead, &next, window, cx),
                    (None, Some(stop)) => this.show_log_instead(lead, &agent, stop, start, window, cx),
                    (None, None) => {}
                }
            })
            .ok();
        })
        .detach();
    }

    /// Shows the log of `agent` beside tab `lead`, and a line that says why and how to get into the terminal.
    fn show_log_instead(
        &mut self,
        lead: usize,
        agent: &Subagent,
        stop: Stop,
        start: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_typing = Self::is_user_typing(lead, start);
        self.open_agent_tab(self.active_workspace, agent, window, cx);
        // The next step is in the terminal, so the keyboard stays there. Without room for both, the log is in view.
        let is_beside = self.workspaces[self.active_workspace].layout.shown().contains(&lead);
        if is_beside || is_typing {
            self.go_to(&crate::notify::Target::Tab(lead), window, cx);
        }
        if self.runs_claude(lead, cx) {
            let stop = if self.awaits_user(lead, cx) { Stop::Asked } else { stop };
            self.show_toast(stop.text().to_owned(), HINT_FOR, cx);
        }
        cx.notify();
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

    /// Types `key` into tab `lead`, unless since `start` something came up that it could disturb.
    fn press_in_panel(&self, lead: usize, key: &str, start: Instant, cx: &mut Context<Self>) -> Result<(), Stop> {
        if self.awaits_user(lead, cx) {
            return Err(Stop::Asked);
        }
        if self.sub.opening.get(&lead).is_some_and(|opening| opening.next.is_some()) {
            return Err(Stop::Replaced);
        }
        let terminal = self.tab_ref(lead).and_then(|t| t.terminal.clone());
        let terminal = terminal.filter(|_| self.is_input_quiet(lead, start, cx)).ok_or(Stop::NotOpened)?;
        terminal.update(cx, |state, cx| crate::term_activity::send_text(state, key, cx));
        Ok(())
    }
}

/// The way to a subagent in the terminal of tab `lead`.
struct Walk {
    this: WeakEntity<CozzleApp>,
    lead: usize,
    terminal: Entity<TerminalState>,
    start: Instant,
}

impl Walk {
    async fn to(&self, agent: &Subagent, agents: &[Subagent], cx: &mut AsyncApp) -> Result<(), Stop> {
        let is_free = config_dir(agent).is_some_and(are_open_keys_free);
        let mut has_artifact = None;
        let mut tries = 0;
        loop {
            // No await between this look and the key.
            let panel = self.look(cx).await?;
            if panel.shows(agent, agents) {
                return Ok(());
            }
            if panel.has_draft {
                return Err(Stop::Draft);
            }
            if tries == TRIES || !is_free {
                return Err(Stop::NotOpened);
            }
            // A button has no time limit, so it is the second try where it can be.
            let is_button_free = has_artifact == Some(false) && !panel.is_in_text;
            let key = match has_artifact {
                _ if panel.takes_open_key() && (tries == 0 || has_artifact.is_some() && !is_button_free) => OPEN,
                Some(false) if !panel.is_in_text => OPEN_WITH_BUTTON,
                Some(_) => return Err(Stop::NotOpened),
                None => {
                    // It can take a while, so look again after it.
                    let path = agent.path.clone();
                    has_artifact = Some(cx.background_spawn(async move { may_have_artifact(&path) }).await);
                    continue;
                }
            };
            let request = Request::new(&agent.id).ok_or(Stop::NotOpened)?;
            let press = |this: &mut CozzleApp, cx: &mut Context<CozzleApp>| this.press_in_panel(self.lead, key, self.start, cx);
            self.this.update(cx, press).map_err(|_| Stop::NotOpened)??;
            for _ in 0..40 {
                cx.background_executor().timer(Duration::from_millis(10)).await;
                if request.is_done() {
                    return Ok(());
                }
            }
            tries += 1;
        }
    }

    /// The message box and the panel as they are now.
    async fn look(&self, cx: &mut AsyncApp) -> Result<Panel, Stop> {
        let is_ready = |rows: &[Arc<TerminalRow>]| Panel::read(rows).is_some() || selected_answer(rows).is_some();
        let screen = super::term_find::end_frame(&self.terminal, cx, |f| is_ready(&f.rows)).await;
        let rows = screen.map(|f| f.rows.clone()).unwrap_or_default();
        match Panel::read(&rows) {
            Some(panel) if panel.is_held && !panel.has_draft => Err(Stop::Asked),
            Some(panel) => Ok(panel),
            None if selected_answer(&rows).is_some() => Err(Stop::Asked),
            None => Err(Stop::NotOpened),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    use gpui_cn::terminal::frame::{CellSpan, RowId, Style, StyleRun, TerminalRow};

    // Not `super::*`: that brings a `test` macro of the UI toolkit.
    use super::{Panel, Request, Row, are_open_keys_free, config_dir, may_have_artifact, selected_answer};
    use crate::subagents::{State, Subagent};

    pub(super) fn agent(id: &str, name: &str, parent: Option<&str>) -> Subagent {
        Subagent {
            id: id.into(),
            name: name.into(),
            kind: "general-purpose".into(),
            state: State::Running,
            started: SystemTime::now(),
            elapsed: Duration::ZERO,
            path: format!("/config/projects/p/s1/subagents/agent-{id}.jsonl").into(),
            pane: None,
            parent: parent.map(str::to_owned),
            depth: 1,
        }
    }

    pub(super) fn fixture(name: &str) -> String {
        crate::sessions::fixtures::text(&format!("claude-code/panel/{name}.txt"))
    }

    /// A permission prompt that does not take keys yet, with the message box and the panel below it.
    pub(super) fn moment() -> String {
        let closed = fixture("closed");
        let panel = &closed[closed.find("  ⏺ main").expect("a panel")..];
        format!("{}\n\n{panel}", crate::sessions::fixtures::text("claude-code/prompts/permission-moment.txt").trim_end())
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

    #[test]
    fn contract_where_the_module_gets_its_key() {
        for (screen, takes) in [
            ("closed", true),
            ("closed-2.1.295", true),
            ("many", true),
            ("nested", true),
            ("status-line-main", true),
            ("on-main", false),
            ("on-second", false),
            ("open", false),
            ("nested-open", false),
        ] {
            assert_eq!(panel(screen).takes_open_key(), takes, "{screen}");
        }
        // Without the panel, the name above the message box tells.
        let without = |screen: &str| Panel { rows: Vec::new(), ..panel(screen) }.takes_open_key();
        assert!(without("closed") && !without("open"));
        let tasks = fixture("closed").replace("? for shortcuts · ← for agents · ↓ to manage", "2 background tasks · enter to view tasks");
        assert!(!Panel::read(&rows(&tasks)).expect("a panel").takes_open_key());
    }

    #[test]
    fn contract_a_cursor_in_the_conversation() {
        let with = |talk: &str, own: &str| {
            let text = fixture("closed").replacen("❯ Hand the work out", talk, 1).replacen("\n❯\n", &format!("\n❯ {own}\n"), 1);
            Panel::read(&rows(&text)).expect("a panel").is_in_text
        };
        let cursor = "❯ \u{1b}[7mh\u{1b}[27mttps://example.com";
        assert!(with(cursor, ""));
        assert!(!with("❯ https://example.com", ""));
        assert!(!with(cursor, "\u{1b}[7mM\u{1b}[27m"), "inverted text, and the cursor is in the message box");
    }

    #[test]
    fn contract_the_selected_answer_of_a_prompt() {
        let answer = |text: &str| selected_answer(&rows(text));
        assert_eq!(answer(&fixture("permission")), Some(1));
        let numbered = fixture("closed").replacen("❯ Hand the work out", "❯ 2. Hand the work out", 1);
        assert_eq!(answer(&numbered), None, "a message sent earlier");
        assert_eq!(answer("one\ntwo"), None);
    }

    #[test]
    fn contract_the_open_subagent() {
        let (alpha, beta, twin) = (agent("a", "Alpha task", None), agent("b", "Beta task", None), agent("9", "Beta task", None));
        let both = [alpha.clone(), beta.clone()];
        assert!(panel("open").shows(&beta, &both) && !panel("open").shows(&alpha, &both));
        assert!(!panel("closed").shows(&beta, &both));
        assert!(!panel("open").shows(&beta, &[beta.clone(), twin]), "two of the same name look alike");
    }

    #[test]
    fn contract_the_row_of_a_subagent() {
        // Cut off in a narrow terminal.
        let long = agent("l", "A very long description of a subagent that will not fit", None);
        let korean = agent("k", "한글 이름의 서브에이전트", None);
        assert!(panel("narrow-on-main").rows[1].may_be(&long));
        assert!(panel("narrow-on-main").rows[2].may_be(&korean) && !panel("narrow-on-main").rows[2].may_be(&long));
        // A name that another one starts with.
        let row = |label: &str| Row { label: label.into(), is_selected: false, is_open: false };
        let fix = agent("f", "Fix", None);
        assert!(row("general-purpose  Fix   5s · ↓ 10 tokens").may_be(&fix));
        assert!(row("general-purpose  Fix  failed · 1m 8s").may_be(&fix));
        assert!(!row("general-purpose  Fix tests   5s · ↓ 10 tokens").may_be(&fix));
    }

    #[test]
    fn contract_text_of_the_user_and_prompts_stop() {
        assert!(panel("draft").has_draft && !panel("closed").has_draft);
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
    fn a_request_clears_what_an_earlier_cozzle_left() {
        let other = Request::new("other").expect("written");
        let left = Request::new("left").expect("written");
        let file = std::fs::File::options().write(true).open(&left.0).expect("written");
        file.set_modified(SystemTime::now() - Duration::from_secs(60)).expect("its own file");
        let request = Request::new("a").expect("written");
        assert!(left.is_done(), "left over");
        assert!(!other.is_done(), "a walk in another tab goes on");
        assert!(!request.is_done());
    }

    #[test]
    fn contract_a_session_with_an_artifact() {
        let dir = std::env::temp_dir().join(format!("cozzle-open-artifact-{}", std::process::id()));
        let agent = dir.join("s1/subagents/agent-a.jsonl");
        std::fs::create_dir_all(agent.parent().expect("a folder")).expect("temp dir is writable");
        let write = |path: &std::path::Path, text: &str| std::fs::write(path, text).expect("temp dir is writable");
        let main = dir.join("s1.jsonl");
        write(&agent, "{}\n");
        assert!(may_have_artifact(&agent), "no record of the session");
        write(&main, "{\"text\":\"an Artifact is a page\"}\n");
        assert!(!may_have_artifact(&agent));
        let call = r#"{"type":"tool_use","name":"Artifact","input":{}}"#;
        write(&main, &format!("{{}}\n{call}\n"));
        assert!(may_have_artifact(&agent));
        write(&main, "{}\n");
        write(&agent.with_file_name("agent-b.jsonl"), call);
        assert!(may_have_artifact(&agent), "of another subagent");
        std::fs::remove_dir_all(&dir).expect("temp dir is writable");
    }

    #[test]
    fn the_key_bindings_are_those_of_the_session() {
        assert_eq!(config_dir(&agent("a", "Alpha task", None)), Some(std::path::Path::new("/config")));
        let elsewhere = Subagent { path: "/logs/agent-a.jsonl".into(), ..agent("a", "Alpha task", None) };
        assert_eq!(config_dir(&elsewhere), None);
    }

    #[test]
    fn contract_a_prompt_that_takes_keys_in_a_moment() {
        assert!(Panel::read(&rows(&moment())).expect("a message box").is_held);
        for screen in ["closed", "on-first", "open", "nested-open", "draft"] {
            assert!(!panel(screen).is_held, "{screen}");
        }
        let quoted = fixture("closed").replacen("❯ Hand the work out", "❯ It says: You can answer in a moment", 1);
        assert!(!Panel::read(&rows(&quoted)).expect("a panel").is_held, "words of the conversation");
    }

    #[test]
    fn a_key_the_user_bound_is_not_pressed() {
        let dir = std::env::temp_dir().join(format!("cozzle-open-key-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir is writable");
        let file = dir.join("keybindings.json");
        assert!(are_open_keys_free(&dir), "no file");
        let bound = |key: &str| format!(r#"{{"bindings":[{{"context":"Select","bindings":{{"{key}":"select:accept"}}}}]}}"#);
        for (key, is_free) in [("ctrl+y", true), ("ctrl+^", false), ("Control+^", false), (r"ctrl+\u005E", false), ("ctrl+]", false)] {
            std::fs::write(&file, bound(key)).expect("temp dir is writable");
            assert_eq!(are_open_keys_free(&dir), is_free, "{key}");
        }
        std::fs::remove_dir_all(&dir).expect("temp dir is writable");
    }
}

#[cfg(test)]
mod ui_tests {
    use std::time::Duration;

    use gpui_kit::TestAppContext;

    use super::super::TabKind;
    use super::super::test_ui::{self, AppWindow, typed};
    use super::tests::{agent, fixture, moment};
    use super::{Stop, Subagent};
    use crate::pty_client::set_test_status;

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
            "moment" => moment(),
            "child open" => child_open(),
            "second open" => second_open(),
            "first open" => fixture("open").replacen("◯ general", "⏺ general", 1).replacen("❯ ⏺", "❯ ◯", 1),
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
    /// `blocked` a permission prompt that Claude Code also reports. `>open` is `open` from cozzle's module. Gives the
    /// keys of this walk and the line it ended with.
    fn walk(app: &AppWindow, cx: &mut TestAppContext, lead: usize, screens: &[&str]) -> (String, Option<String>) {
        app.act(cx, |a, _, _| a.toast = None);
        let before = typed(lead).len();
        let mut shown = 0;
        test_ui::wait_until(cx, app.window, |cx| {
            let keys = typed(lead)[before..].matches(['\x1b', '\r', '\x1e', '\x1d']).count();
            if shown < keys.min(screens.len()) {
                if screens[shown] == "blocked" {
                    set_test_status(lead, "blocked");
                }
                match screens[shown] {
                    "" => {}
                    "blocked" => says(lead, "permission"),
                    screen => {
                        if screen.starts_with('>') {
                            for file in requests() {
                                std::fs::remove_file(file).expect("the request");
                            }
                        }
                        says(lead, screen.trim_start_matches('>'));
                    }
                }
                shown += 1;
            }
            cx.executor().advance_clock(Duration::from_millis(10));
            app.read(cx, move |a, _| !a.sub.opening.contains_key(&lead))
        });
        (typed(lead)[before..].to_owned(), app.read(cx, |a, _| a.toast.as_ref().map(|(text, _)| text.clone())))
    }

    /// `nested-open` with the child open instead of its parent, and `same-name` with the second one open.
    fn child_open() -> String {
        let text = fixture("nested-open").replacen("❯ ⏺", "❯ ◯", 1);
        text.replacen("└ ◯", "└ ⏺", 1)
    }

    fn second_open() -> String {
        let row = "◯ general-purpose  Same name";
        let text = fixture("same-name").replacen("⏺ main", "◯ main", 1);
        let at = text.rfind(row).expect("the second row");
        format!("{}⏺{}", &text[..at], &text[at + '◯'.len_utf8()..])
    }

    fn requests() -> Vec<std::path::PathBuf> {
        let dir = crate::agent_skill::open_requests_dir().expect("a home");
        dir.read_dir().into_iter().flatten().map(|file| file.expect("listed").path()).collect()
    }

    /// `!` is Ctrl+^ and `]` is Ctrl+]. `log` is whether the log came into view, with the keyboard in the terminal.
    #[track_caller]
    fn ends(app: &AppWindow, cx: &mut TestAppContext, lead: usize, screens: &[&str], keys: &str, stop: Option<Stop>) {
        let (typed, line) = walk(app, cx, lead, screens);
        assert_eq!(typed, keys.replace('!', super::OPEN).replace(']', super::OPEN_WITH_BUTTON), "{screens:?}");
        assert_eq!(line.as_deref(), stop.map(Stop::text), "{screens:?}");
        assert_eq!(has_log(app, cx), stop.is_some(), "{screens:?}");
        assert_eq!(app.read(cx, |a, _| a.active_tab_id()), Some(lead), "{screens:?}");
        assert!(requests().is_empty(), "a late key opens nothing");
        app.act(cx, |a, _, cx| {
            let logs: Vec<usize> = a.workspaces[0].tabs.iter().filter(|t| t.kind == TabKind::Subagent).map(|t| t.id).collect();
            a.close_tabs_now(0, |_, id| logs.contains(&id), cx);
        });
    }

    /// Whether the log of a subagent is in view.
    fn has_log(app: &AppWindow, cx: &mut TestAppContext) -> bool {
        app.read(cx, |a, _| {
            let shown = a.workspaces[0].layout.shown();
            a.workspaces[0].tabs.iter().any(|t| t.kind == TabKind::Subagent && shown.contains(&t.id))
        })
    }

    #[gpui_kit::test]
    fn claude_code_opens_the_subagent_itself(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-direct");
        let (app, lead) = open(cx, &repo);
        says(lead, "closed");
        click(&app, cx, lead, "b");
        ends(&app, cx, lead, &[">open"], "!", None);
        // It is open already.
        click(&app, cx, lead, "b");
        ends(&app, cx, lead, &[], "", None);
        // One that another subagent started, or that the list has no room for, has no row.
        list(&app, cx, lead, vec![agent("p", "Parent task", None), agent("c", "Child task", Some("p"))]);
        for screen in ["nested", "many", "no panel"] {
            says(lead, screen);
            click(&app, cx, lead, "c");
            ends(&app, cx, lead, &[">child open"], "!", None);
        }
        list(&app, cx, lead, vec![agent("1", "Same name", None), agent("2", "Same name", None)]);
        says(lead, "same-name");
        click(&app, cx, lead, "2");
        ends(&app, cx, lead, &[">second open"], "!", None);
        // A busy Claude Code drops the first keys.
        says(lead, "same-name");
        click(&app, cx, lead, "1");
        ends(&app, cx, lead, &["", "", ">second open"], "!!!", None);
    }

    /// An older Claude Code, a session without the module, or another subagent on the screen: its log, and a line.
    #[gpui_kit::test]
    fn a_click_that_opens_nothing_shows_the_log(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-log-instead");
        let (app, lead) = open(cx, &repo);
        for screens in [&[][..], &["", "", "same-name"]] {
            says(lead, "closed");
            click(&app, cx, lead, "b");
            ends(&app, cx, lead, screens, "!!!", Some(Stop::NotOpened));
        }
        // Neither a message box nor a prompt.
        test_ui::shell_says(lead, "\x1b[H\x1b[2JSome other view");
        click(&app, cx, lead, "b");
        ends(&app, cx, lead, &[], "", Some(Stop::NotOpened));
        // The key that opens from here would open an artifact, for all cozzle knows.
        says(lead, "open");
        click(&app, cx, lead, "a");
        ends(&app, cx, lead, &[], "", Some(Stop::NotOpened));
    }

    /// Never a key that a prompt takes, and none at all once one is on the screen, whenever it comes up.
    #[gpui_kit::test]
    fn no_key_follows_a_prompt(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-no-key");
        for prompt in ["blocked", "moment"] {
            for before in 0..3 {
                let (app, lead) = open(cx, &repo);
                says(lead, "closed");
                click(&app, cx, lead, "b");
                let screens = [&["", ""][..before], &[prompt]].concat();
                ends(&app, cx, lead, &screens, &"!".repeat(before + 1), Some(Stop::Asked));
            }
        }
    }

    /// Nothing says what the next key would do.
    #[gpui_kit::test]
    fn no_key_goes_out_without_a_new_screen(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-old-screen");
        let (app, lead) = open(cx, &repo);
        says(lead, "closed");
        click(&app, cx, lead, "b");
        let before = typed(lead).len();
        test_ui::wait_until(cx, app.window, |cx| {
            cx.executor().advance_clock(Duration::from_millis(10));
            typed(lead).len() > before
        });
        test_ui::while_busy(lead, || {
            test_ui::wait_until(cx, app.window, |cx| {
                cx.executor().advance_clock(Duration::from_millis(10));
                app.read(cx, move |a, _| !a.sub.opening.contains_key(&lead))
            });
        });
        let keys = typed(lead)[before..].replace("\x1b[?62;22c", "");
        assert_eq!(keys, super::OPEN, "apart from the answer to `while_busy`");
        assert!(has_log(&app, cx));
    }

    /// From one subagent to another, or with the keyboard in the panel, with the other key.
    #[gpui_kit::test]
    fn from_an_open_subagent_to_another(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-other");
        let (app, lead) = open(cx, &repo);
        let session = repo.work.join("config/projects/p/s1");
        std::fs::create_dir_all(session.join("subagents")).expect("temp dir is writable");
        std::fs::write(session.with_extension("jsonl"), "{}\n").expect("temp dir is writable");
        let (mut alpha, beta) = (agent("a", "Alpha task", None), agent("b", "Beta task", None));
        alpha.path = session.join("subagents/agent-a.jsonl");
        list(&app, cx, lead, vec![alpha, beta]);
        for screen in ["open", "on-second"] {
            says(lead, screen);
            click(&app, cx, lead, "a");
            ends(&app, cx, lead, &[">first open"], "]", None);
        }
        // Also when Ctrl+^ took too long.
        says(lead, "closed");
        click(&app, cx, lead, "a");
        ends(&app, cx, lead, &["", ">first open"], "!]", None);
        says(lead, "open");
        click(&app, cx, lead, "a");
        ends(&app, cx, lead, &["blocked"], "]", Some(Stop::Asked));
    }

    #[gpui_kit::test]
    fn nothing_is_typed_into_a_message_or_a_prompt(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-held");
        let (app, lead) = open(cx, &repo);
        for (screen, stop) in [("draft", Stop::Draft), ("permission", Stop::Asked), ("moment", Stop::Asked)] {
            says(lead, screen);
            click(&app, cx, lead, "b");
            ends(&app, cx, lead, &[], "", Some(stop));
        }
        // Claude Code reports the prompt before it is on the screen.
        says(lead, "closed");
        set_test_status(lead, "blocked");
        click(&app, cx, lead, "b");
        ends(&app, cx, lead, &[], "", Some(Stop::Asked));
    }

    /// Their keys may not be on the screen yet when cozzle reads it. The keyboard stays with them.
    #[gpui_kit::test]
    fn no_key_goes_out_once_the_user_types(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-typing");
        let (app, lead) = open(cx, &repo);
        for key in ["h", "up"] {
            says(lead, "closed");
            click(&app, cx, lead, "b");
            app.keys(cx, key);
            ends(&app, cx, lead, &[], "", Some(Stop::NotOpened));
        }
    }

    /// Keys that wait to reach the program change its screen after cozzle read it.
    #[gpui_kit::test]
    fn no_key_goes_out_behind_input_that_waits(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-backlog");
        let (app, lead) = open(cx, &repo);
        let press = |cx: &mut TestAppContext| {
            app.act(cx, move |a, _, cx| a.press_in_panel(lead, super::OPEN, std::time::Instant::now(), cx))
        };
        test_ui::while_busy(lead, || {
            let terminal = app.read(cx, |a, _| a.workspaces[0].tabs[0].terminal.clone().expect("started"));
            app.act(cx, move |_, _, cx| terminal.update(cx, |s, cx| crate::term_activity::send_text(s, "ls", cx)));
            assert_eq!(press(cx), Err(Stop::NotOpened));
        });
        test_ui::wait_until(cx, app.window, |cx| press(cx).is_ok());
    }

    #[gpui_kit::test]
    fn a_subagent_of_a_workflow_shows_its_log(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-workflow");
        let (app, lead) = open(cx, &repo);
        let mut worker = agent("w", "Worker", None);
        worker.path = "/s1/subagents/workflows/run/agent-w.jsonl".into();
        list(&app, cx, lead, vec![worker]);
        assert_eq!(app.read(cx, |a, cx| a.terminal_for(&a.sub.lists[&lead].1[0], cx)), None);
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
        ends(&app, cx, lead, &[">first open"], "!", None);
        // The tab went meanwhile: nothing to say.
        says(lead, "closed");
        click(&app, cx, lead, "b");
        app.act(cx, move |a, _, cx| a.close_tabs_now(0, |_, id| id == lead, cx));
        test_ui::wait_until(cx, app.window, |cx| {
            cx.executor().advance_clock(Duration::from_millis(10));
            app.read(cx, move |a, _| !a.sub.opening.contains_key(&lead))
        });
        assert!(app.read(cx, |a, _| a.toast.is_none()));
    }

    /// Nothing pulls the user back, and no line about the terminal shows in another tab.
    #[gpui_kit::test]
    fn a_user_who_moved_on_is_left_alone(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("panel-moved-on");
        let (app, lead) = open(cx, &repo);
        let state = |app: &AppWindow, cx: &mut TestAppContext| app.read(cx, |a, _| (a.active_tab_id(), a.workspaces[0].tabs.len()));
        let other = app.read(cx, |a, _| a.workspaces[0].tabs[1].id);
        for (screen, clicks, then) in [("closed", &["b"][..], &[">open"][..]), ("closed", &["b"], &[]), ("closed", &["b", "a"], &[])] {
            says(lead, screen);
            for id in clicks {
                click(&app, cx, lead, id);
            }
            app.act(cx, move |a, window, cx| a.go_to(&crate::notify::Target::Tab(other), window, cx));
            assert_eq!(walk(&app, cx, lead, then).1, None, "{screen} {clicks:?}");
            assert_eq!(state(&app, cx), (Some(other), 2), "{screen} {clicks:?}");
        }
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
