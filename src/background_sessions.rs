//! Claude Code's background sessions (`/background`, `claude --bg`) in the sidebar.
//!
//! They run under Claude Code's own supervisor, without a terminal. The supported way to read them is
//! `claude agents --json --all`, which starts a process (measured with 2.1.358: 0.05 s, 0.07 s of processor
//! time, 90 MB for that moment). So cozzle looks only at the times of the files in `<config>/jobs`, whose
//! content is not a stable interface, and asks when they moved. Without such a folder it never asks.

use std::collections::{HashMap, HashSet};
use std::io::Read as _;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::commands::{Answer, Args};
use super::subagent_view::{SUB_ROW_HEIGHT, state_color, state_icon};
use super::*;
use crate::i18n::{tr, tr_args};
use crate::settings::NotifyKind;
use crate::subagents::State;

/// How often the file times are looked at.
const LOOK: Duration = Duration::from_secs(3);
/// The shortest time between two questions while the window is in front, and while it is not.
const ASK_FRONT: Duration = Duration::from_secs(10);
const ASK_BEHIND: Duration = Duration::from_secs(30);
/// When no file moved: a session whose process died writes nothing. Also the wait after a failed question.
const ASK_SLOW: Duration = Duration::from_secs(5 * 60);
/// `claude` is stopped when it takes longer.
const LIMIT: Duration = Duration::from_secs(10);
/// After this many failures in a row the rows go: they would tell of the past for ever.
const MAX_FAILURES: u32 = 3;
const MAX_ANSWER: u64 = 4 * 1024 * 1024;
/// A new tab counts as showing its session for this long, until its shell has started `claude attach`.
const OPENING: Duration = Duration::from_secs(10);
/// A shutdown leaves sessions `failed` without a process. Claude Code itself calls them stopped after 48 hours.
const FAILED_KEPT: Duration = Duration::from_secs(48 * 3600);

/// The least time to read what a program that has ended wrote.
const READ_REST: Duration = Duration::from_millis(200);
const TOO_SLOW: &str = "Claude Code did not answer in time";

/// One `claude` of ours at a time.
static RUNNING: Mutex<()> = Mutex::new(());

/// On Windows cozzle cannot see which program is in front of a terminal, so it could not tell the tab that shows a
/// session and would open second copies.
const IS_SUPPORTED: bool = !cfg!(windows);

#[derive(Default)]
pub(super) struct Background {
    /// None until the first answer, which tells no news.
    list: Option<Vec<BgSession>>,
    asked: Option<Asked>,
    /// Session id → the tab opened for it, and when.
    opened: HashMap<String, (usize, Instant)>,
    /// Tabs with `claude attach` in front, and since when (unix ms). Closing one ends no work.
    attached: HashMap<usize, u64>,
    /// Failed sessions that were stopped or opened. Claude Code keeps calling them failed.
    dismissed: HashSet<String>,
}

#[derive(Clone, Copy)]
struct Asked {
    at: Instant,
    /// The file times (`stamp`) before the question.
    seen: u64,
    /// Failed questions in a row, this one included.
    failures: u32,
}

#[derive(Clone, Debug, PartialEq)]
struct BgSession {
    id: String,
    name: String,
    cwd: PathBuf,
    state: State,
    waiting_for: Option<String>,
    /// Its process, while it has one.
    pid: Option<u32>,
    /// Unix milliseconds.
    started: u64,
}

impl BgSession {
    /// Whether the session is worth a row. Claude Code ends the process of a finished one an hour or more after
    /// its last turn, and the row goes with it.
    fn is_listed(&self, now: SystemTime) -> bool {
        let started = UNIX_EPOCH + Duration::from_millis(self.started);
        match self.state {
            State::Running | State::Waiting => true,
            State::Failed => self.pid.is_some() || now.duration_since(started).is_ok_and(|ago| ago < FAILED_KEPT),
            State::Done | State::Unknown => self.pid.is_some(),
            State::Cancelled => false,
        }
    }

    /// Whether something can still change without a file moving: its process can end.
    fn lives(&self) -> bool {
        self.state.active() || self.pid.is_some()
    }

    /// Whether attaching only shows it, and starts nothing again. The list can be older than the end of the process.
    fn is_running(&self) -> bool {
        let has_ended = matches!(self.state, State::Failed | State::Cancelled);
        !has_ended && self.pid.is_some_and(crate::pty_proto::alive)
    }

    fn attach_command(&self) -> String {
        format!("claude attach {}\n", self.id)
    }
}

/// Text of a session as one line on screen, without characters that hide or turn the text around them.
fn shown(text: &str) -> String {
    super::approval::card_text(&crate::agent_state::clip(text))
}

/// The background sessions in the output of `claude agents --json`. None: not such an output.
fn parse(output: &[u8]) -> Option<Vec<BgSession>> {
    let Value::Array(all) = serde_json::from_slice(output).ok()? else {
        return None;
    };
    let session = |v: &Value| {
        // The id goes into a shell command.
        let id = v["id"].as_str().filter(|id| sessions::safe_id(id) && !id.starts_with('-'))?;
        let name = v["name"].as_str().map(shown).filter(|name| !name.trim().is_empty());
        Some(BgSession {
            id: id.to_owned(),
            name: name.unwrap_or_else(|| id.to_owned()),
            cwd: v["cwd"].as_str()?.into(),
            state: match v["state"].as_str().unwrap_or_default() {
                "working" => State::Running,
                "blocked" => State::Waiting,
                "done" => State::Done,
                "failed" => State::Failed,
                "stopped" => State::Cancelled,
                _ => State::Unknown,
            },
            waiting_for: v["waitingFor"].as_str().map(shown),
            pid: v["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok()),
            started: v["startedAt"].as_u64().unwrap_or(0),
        })
    };
    Some(all.iter().filter(|v| v["kind"] == "background").filter_map(session).collect())
}

/// A number that changes when a background session starts, goes or changes its state. None: there is none.
fn stamp(claude: &Path) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let mut jobs: Vec<_> = std::fs::read_dir(claude.join("jobs"))
        .ok()?
        .flatten()
        .filter(|job| job.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|job| {
            let state = std::fs::metadata(job.path().join("state.json")).and_then(|m| m.modified());
            (job.file_name(), state.ok())
        })
        .collect();
    if jobs.is_empty() {
        return None;
    }
    jobs.sort();
    let mut hash = std::hash::DefaultHasher::new();
    jobs.hash(&mut hash);
    Some(hash.finish())
}

/// Whether to ask Claude Code now. `lives`: a session is known that waits, works or has a process.
fn is_due(last: Option<Asked>, seen: u64, now: Instant, in_front: bool, lives: bool) -> bool {
    let Some(last) = last else {
        return true;
    };
    let since = now.duration_since(last.at);
    if last.failures > 0 {
        return since >= ASK_SLOW;
    }
    if last.seen != seen {
        return since >= if in_front { ASK_FRONT } else { ASK_BEHIND };
    }
    in_front && lives && since >= ASK_SLOW
}

/// Runs `claude` with `args` in the home folder, where no project's settings count. The error is its first line.
fn claude(args: &[&str]) -> Result<Vec<u8>, String> {
    let _one = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    let program = crate::agent_bin::find("claude").ok_or("Claude Code was not found")?;
    let mut command = crate::background::command(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(home) = sessions::home_dir() {
        command.current_dir(home);
    }
    output_within(command, LIMIT)
}

/// The output of `command`, whose pipes are set. Neither a slow program nor one that leaves a child behind with
/// its pipes open holds this up for longer than `limit`.
fn output_within(mut command: std::process::Command, limit: Duration) -> Result<Vec<u8>, String> {
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    // Read on threads, so an answer larger than the pipe does not hold the program up.
    let read = |pipe: Option<Box<dyn std::io::Read + Send>>| {
        let (send, all) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut out = Vec::new();
            if let Some(pipe) = pipe {
                let _ = pipe.take(MAX_ANSWER).read_to_end(&mut out);
            }
            let _ = send.send(out);
        });
        all
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as _));
    let err = read(child.stderr.take().map(|p| Box::new(p) as _));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < limit => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(TOO_SLOW.into());
            }
        }
    };
    let rest = limit.saturating_sub(started.elapsed()).max(READ_REST);
    if status.success() {
        return out.recv_timeout(rest).map_err(|_| TOO_SLOW.into());
    }
    let error = String::from_utf8_lossy(&err.recv_timeout(rest).unwrap_or_default()).into_owned();
    Err(error.lines().next().map_or_else(|| "Claude Code refused".to_owned(), crate::agent_state::clip))
}

fn ask_claude() -> Result<Vec<BgSession>, String> {
    parse(&claude(&["agents", "--json", "--all"])?).ok_or_else(|| "this Claude Code does not list its sessions".into())
}

/// The session in `all` that a program with `argv`, a `claude attach`, shows. It takes the id, or a part of the
/// name while the session has a process. A part that fits several tells nothing.
fn attached_to<'a>(argv: &[String], all: &'a [BgSession]) -> Option<&'a BgSession> {
    let which = argv.get(2).filter(|which| !which.is_empty())?;
    all.iter().find(|s| s.id == *which).or_else(|| {
        let mut named = all.iter().filter(|s| s.pid.is_some() && s.name.contains(which.as_str()));
        named.next().filter(|_| named.next().is_none())
    })
}

/// Whether `argv` is a `claude attach`: closing its terminal leaves the session running.
pub(super) fn is_attach(argv: &[String]) -> bool {
    let is_claude = crate::agent_cli::detect("", argv).is_some_and(|cli| cli.id == "claude");
    is_claude && argv.get(1).is_some_and(|word| word == "attach")
}

/// What a request card says of a session: its name, its folder and the command that runs.
fn card_lines(session: &BgSession, verb: &str) -> Vec<String> {
    let folder = super::approval::card_text(&session.cwd.to_string_lossy());
    vec![session.name.clone(), folder, format!("claude {verb} {}", session.id)]
}

/// What is news in `new` for someone who does not look: sessions that began to wait, finished or failed.
fn news<'a>(old: &[BgSession], new: &'a [BgSession]) -> Vec<&'a BgSession> {
    let before = |id: &str| old.iter().find(|s| s.id == id).map(|s| s.state);
    new.iter()
        .filter(|s| matches!(s.state, State::Waiting | State::Done | State::Failed) && before(&s.id) != Some(s.state))
        .collect()
}

impl CozzleApp {
    pub(super) fn watch_background_sessions(cx: &mut Context<Self>) {
        if !IS_SUPPORTED {
            return;
        }
        let Some(dir) = sessions::home_dir().map(|home| sessions::claude_dir(&home)) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            loop {
                let Ok((asked, in_front, lives)) = this.update(cx, |this, _| {
                    let list = this.background.list.as_deref().unwrap_or_default();
                    (this.background.asked, this.window_active, list.iter().any(BgSession::lives))
                }) else {
                    break;
                };
                let dir = dir.clone();
                let answer = cx
                    .background_spawn(async move {
                        let Some(seen) = stamp(&dir) else {
                            return Some((None, Ok(Vec::new())));
                        };
                        let at = Instant::now();
                        is_due(asked, seen, at, in_front, lives).then(|| {
                            let answer = ask_claude();
                            let failures = asked.map_or(0, |last| last.failures) + 1;
                            (Some(Asked { at, seen, failures: if answer.is_ok() { 0 } else { failures } }), answer)
                        })
                    })
                    .await;
                if let Some((asked, answer)) = answer {
                    let applied = this.update(cx, |this, cx| this.background_answered(asked, answer.ok(), cx));
                    if applied.is_err() {
                        break;
                    }
                }
                cx.background_executor().timer(LOOK).await;
            }
        })
        .detach();
    }

    /// Takes the answer to a question. None: it failed.
    fn background_answered(&mut self, asked: Option<Asked>, list: Option<Vec<BgSession>>, cx: &mut Context<Self>) {
        self.background.asked = asked;
        if let Some(list) = list {
            self.apply_background(list, cx);
        } else if asked.is_some_and(|last| last.failures >= MAX_FAILURES) && self.background.list.take().is_some() {
            cx.notify();
        }
    }

    /// The program in front of tab `tab` changed. `argv`: the new one.
    pub(super) fn note_attached(&mut self, tab: usize, argv: Option<&[String]>) {
        if argv.is_some_and(is_attach) {
            self.background.attached.entry(tab).or_insert_with(crate::agent_state::now_ms);
        } else {
            self.background.attached.remove(&tab);
        }
    }

    /// Whether tab `tab` shows a background session, which goes on without the tab.
    pub(super) fn shows_background(&self, tab: usize) -> bool {
        self.background.attached.contains_key(&tab)
    }

    /// Since when (unix ms) tab `tab` shows a background session. What ended before, the session's row told.
    pub(super) fn attached_since(&self, tab: usize) -> Option<u64> {
        self.background.attached.get(&tab).copied()
    }

    /// The session that the `claude attach` in front of `terminal` shows.
    fn session_in(&self, terminal: &Entity<TerminalState>, cx: &App) -> Option<&BgSession> {
        let argv = terminal.read(cx).foreground().map(|p| p.argv()).filter(|argv| is_attach(argv))?;
        attached_to(argv, self.background.list.as_deref().unwrap_or_default())
    }

    /// The process whose hooks and session file tell about the agent in front of `terminal`. A `claude attach` has
    /// neither and only passes the terminal output of its session on (measured with 2.1.358), so it is the
    /// session's process then, or None while cozzle does not know it. Not for the question who sent a command.
    pub(super) fn recording_pid(&self, terminal: &Entity<TerminalState>, cx: &App) -> Option<u32> {
        let front = terminal.read(cx).foreground()?;
        if is_attach(front.argv()) { self.session_in(terminal, cx)?.pid } else { Some(front.pid()) }
    }

    /// Refuses to remove the folders `roots` while a background session works or waits in one.
    pub(super) fn check_no_session_in(&self, roots: &[PathBuf]) -> Result<(), String> {
        let is_there = |s: &&BgSession| s.state.active() && roots.iter().any(|root| s.cwd.starts_with(root));
        match self.background.list.iter().flatten().find(is_there) {
            Some(s) => Err(format!("background session {} works in {}; ask the user to stop it first", s.id, s.cwd.display())),
            None => Ok(()),
        }
    }

    fn apply_background(&mut self, list: Vec<BgSession>, cx: &mut Context<Self>) {
        if self.background.list.as_ref() == Some(&list) {
            return;
        }
        let old = self.background.list.replace(list.clone());
        self.background.dismissed.retain(|id| list.iter().any(|s| s.id == *id && s.state == State::Failed));
        self.background.opened.retain(|id, _| list.iter().any(|s| s.id == *id));
        for session in old.iter().flat_map(|old| news(old, &list)) {
            // The tab that shows it tells the same.
            if self.tab_of_session(session, cx).is_some() {
                continue;
            }
            let kind = match session.state {
                State::Waiting => NotifyKind::NeedsInput,
                State::Failed => NotifyKind::Failed,
                _ => NotifyKind::TurnDone,
            };
            let title = format!("{} · {}", session.state.title(), session.name);
            let target = crate::notify::Target::Workspace(session.cwd.clone());
            let place = shown(&sessions::workspace_name(&session.cwd));
            self.alert_full(Some(target), title, place, session.state == State::Failed, None, kind);
        }
        cx.notify();
    }

    /// The tab that shows this session (`claude attach`), also one where the user typed that.
    fn tab_of_session(&self, session: &BgSession, cx: &App) -> Option<usize> {
        let opening = self.background.opened.get(&session.id);
        let opening = opening.filter(|(tab, at)| at.elapsed() < OPENING && self.find_tab(*tab).is_some());
        opening.map(|(tab, _)| *tab).or_else(|| {
            let tabs = self.workspaces.iter().flat_map(|ws| &ws.tabs);
            let shows = |tab: &&crate::workspace::Tab| {
                let shown = tab.terminal.as_ref().and_then(|terminal| self.session_in(terminal, cx));
                shown.is_some_and(|s| s.id == session.id)
            };
            tabs.into_iter().find(shows).map(|tab| tab.id)
        })
    }

    /// The local workspace a session belongs to, by its folder.
    fn workspace_of_session(&self, session: &BgSession) -> Option<usize> {
        alerts::workspace_of(&session.cwd, &self.workspaces).filter(|w| self.workspaces[*w].remote.is_none())
    }

    /// The sessions with a row in workspace `w`: those that no tab shows, the ones that need the user first.
    fn background_in(&self, w: usize, cx: &App) -> Vec<&BgSession> {
        let now = SystemTime::now();
        let mut rows: Vec<_> = self
            .background
            .list
            .iter()
            .flatten()
            .filter(|s| s.is_listed(now) && !self.background.dismissed.contains(&s.id))
            .filter(|s| self.workspace_of_session(s) == Some(w) && self.tab_of_session(s, cx).is_none())
            .collect();
        rows.sort_by_key(|s| (s.state != State::Waiting, s.started));
        rows
    }

    pub(super) fn background_row_count(&self, w: usize, cx: &App) -> usize {
        self.background_in(w, cx).len()
    }

    /// The rows under the tabs of workspace `w`, drawn like those of subagents.
    pub(super) fn background_rows(&self, w: usize, cx: &Context<Self>) -> Vec<AnyElement> {
        let row = |session: &BgSession| {
            let (state, color) = (session.state, state_color(session.state));
            let mark = match state_icon(state) {
                SPINNER => spinner(SharedString::from(format!("background-busy-{}", session.id)), 12., color).into_any_element(),
                name => icon(name, 12., color).into_any_element(),
            };
            let tip = tr_args("agent.background.tip", &[("state", &state.title())]);
            let (open, menu) = (session.id.clone(), session.clone());
            let row = div()
                .id(SharedString::from(format!("background-{}", session.id)))
                .h(px(SUB_ROW_HEIGHT))
                .flex()
                .items_center()
                .gap(px(8.))
                .pl(px(21.))
                .pr(px(6.))
                .rounded(px(6.))
                .text_size(px(12.))
                .relative()
                .child(crate::motion::hover_fill(rgba(0xFFFFFF0F), 6.))
                .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone().into())).into())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    if let Some((w, t)) = this.open_background(&open, None, window, cx) {
                        this.select_tab(w, t);
                        this.focus_active(window, cx);
                    }
                    cx.notify();
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        let session = menu.clone();
                        let stop = crate::menu::item(tr("agent.background.menu.stop"), move |this: &mut Self, window, cx| {
                            this.confirm_stop_background(&session, window, cx);
                        });
                        this.open_menu(event.position, vec![stop], cx);
                    }),
                )
                .child(mark)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_color(if state.active() { theme::text() } else { theme::text_secondary() })
                        .child(session.name.clone()),
                );
            crate::motion::drop_in(row, SharedString::from(format!("background-in-{}", session.id))).into_any_element()
        };
        self.background_in(w, cx).into_iter().map(row).collect()
    }

    /// The tab that shows session `id`, a new one attached to it when there is none. `by`: the tab whose command
    /// asked. None: no such session is known, or no workspace of this computer is open.
    fn open_background(
        &mut self,
        id: &str,
        by: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(usize, usize)> {
        let session = self.background.list.iter().flatten().find(|s| s.id == id)?.clone();
        if let Some(place) = self.tab_of_session(&session, cx).and_then(|tab| self.find_tab(tab)) {
            return Some(place);
        }
        let asked_in = by.and_then(|tab| self.find_tab(tab)).map(|(w, _)| w);
        // A shell of a remote workspace runs on the server, where the session is not.
        let is_local = |w: &usize| self.workspaces.get(*w).is_some_and(|ws| ws.remote.is_none());
        let places = asked_in.into_iter().chain([self.active_workspace]).chain(0..self.workspaces.len());
        let w = self.workspace_of_session(&session).or_else(|| places.into_iter().find(is_local))?;
        let ws = &mut self.workspaces[w];
        // The folder of the session may be gone, and `claude attach` works from anywhere.
        let mut tab = crate::workspace::Tab::new(TabKind::Shell, ws.root.clone());
        tab.title = Some(session.name.clone());
        // Not `spawned_by`: that would let the agent type into the user's session without a card.
        tab.startup = Some(session.attach_command());
        ws.open = true;
        ws.tabs.push(tab);
        let place = (w, ws.tabs.len() - 1);
        let tab = self.workspaces[w].tabs[place.1].id;
        self.background.opened.insert(session.id.clone(), (tab, Instant::now()));
        if session.state == State::Failed {
            self.background.dismissed.insert(session.id);
        }
        self.make_terminal(place.0, place.1, window, cx);
        Some(place)
    }

    fn confirm_stop_background(&mut self, session: &BgSession, window: &mut Window, cx: &mut Context<Self>) {
        let answer = window.prompt(
            PromptLevel::Warning,
            &tr_args("agent.background.stop_ask", &[("name", &session.name)]),
            Some(tr("agent.background.stop_detail")),
            &[tr("agent.background.menu.stop"), tr("common.cancel")],
            cx,
        );
        let id = session.id.clone();
        cx.spawn(async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            let Ok(stopping) = this.update(cx, |this, cx| this.stop_background(id, cx)) else {
                return;
            };
            if let Err(error) = stopping.await {
                let _ = this.update(cx, |this, cx| {
                    this.alert(tr("agent.background.stop_failed"), error, true);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Stops session `id` (its conversation stays) and reads the list again.
    fn stop_background(&mut self, id: String, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        cx.spawn(async move |this, cx| {
            let which = id.clone();
            let (stopped, list) = cx
                .background_spawn(async move { (claude(&["stop", &which]).map(drop), ask_claude()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if stopped.is_ok() {
                    this.background.dismissed.insert(id);
                }
                if let Ok(list) = list {
                    this.apply_background(list, cx);
                }
                cx.notify();
            });
            stopped
        })
    }

    /// `background [list|open|stop]`.
    pub(super) fn background_command(
        &mut self,
        args: &Args,
        me: Option<(usize, usize)>,
        reply: &crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        if !IS_SUPPORTED {
            return Answer::Now(Err("background sessions are supported on macOS and Linux only".into()));
        }
        let op = args.word(1).unwrap_or("list");
        if op == "list" {
            return self.list_background(reply.clone(), cx);
        }
        let known = |id: &str| self.background.list.iter().flatten().find(|s| s.id == id).cloned();
        let Some(session) = args.word(2).and_then(known) else {
            return Answer::Now(Err("no such background session; `cozzle background list` gives the ids".into()));
        };
        if op == "open" {
            return self.open_background_for(session, me, reply, window, cx);
        }
        if op != "stop" {
            return Answer::Now(Err("background list|open <id>|stop <id>".into()));
        }
        // Nothing proves which tab started a session: its environment is that of whatever started Claude Code's
        // supervisor. So the user decides, for every one.
        let caller = super::approval::Caller::now(self.caller_id(me));
        let title = tr_args("app.ask.card_background", &[("agent", &self.asker(caller.tab(), cx))]);
        let lines = card_lines(&session, "stop");
        self.ask_first("background stop".into(), title, lines, caller, reply.clone(), window, cx, move |this, reply, _, cx| {
            let now = this.background.list.iter().flatten().find(|s| s.id == session.id);
            if now.is_none_or(|s| s.name != session.name || s.cwd != session.cwd) {
                return Answer::Now(Err("the session changed meanwhile; it was not stopped".into()));
            }
            let (id, reply) = (session.id.clone(), reply.clone());
            let stopping = this.stop_background(id.clone(), cx);
            cx.spawn(async move |_, _| {
                reply.try_send(stopping.await.map(|()| json!({ "id": id, "stopped": true }))).ok();
            })
            .detach();
            Answer::Later
        })
    }

    /// `background open`. Attaching starts a session again that has no process, so the user decides that.
    fn open_background_for(
        &mut self,
        session: BgSession,
        me: Option<(usize, usize)>,
        reply: &crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let by = self.caller_id(me);
        let is_open = self.tab_of_session(&session, cx).is_some();
        if is_open || session.is_running() {
            return Answer::Now(self.show_background(&session.id, by, window, cx));
        }
        let caller = super::approval::Caller::now(by);
        let title = tr_args("app.ask.card_background_open", &[("agent", &self.asker(by, cx))]);
        let lines = card_lines(&session, "attach");
        self.ask_first("background open".into(), title, lines, caller, reply.clone(), window, cx, move |this, _, window, cx| {
            let now = this.background.list.iter().flatten().find(|s| s.id == session.id);
            if now.is_none_or(|s| s.name != session.name || s.cwd != session.cwd) {
                return Answer::Now(Err("the session changed meanwhile; it was not opened".into()));
            }
            Answer::Now(this.show_background(&session.id, by, window, cx))
        })
    }

    /// Opens session `id` beside what the user looks at, for a command from tab `by`.
    fn show_background(
        &mut self,
        id: &str,
        by: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let Some((w, t)) = self.open_background(id, by, window, cx) else {
            return Err("the session is gone, or no workspace on this computer is open".into());
        };
        let tab = self.workspaces[w].tabs[t].id;
        let shown = self.active_tab_id() == Some(tab) || self.arrange_for_agent(tab, by, false);
        cx.notify();
        Ok(json!({ "id": id, "tab": tab, "shown": shown }))
    }

    fn list_background(&mut self, reply: crate::ipc::Reply, cx: &mut Context<Self>) -> Answer {
        let dir = sessions::home_dir().map(|home| sessions::claude_dir(&home));
        cx.spawn(async move |this, cx| {
            let list = cx
                .background_spawn(async move {
                    match dir.and_then(|dir| stamp(&dir)) {
                        Some(_) => ask_claude(),
                        None => Ok(Vec::new()),
                    }
                })
                .await;
            let answer = match list {
                Ok(list) => this
                    .update(cx, |this, cx| {
                        this.apply_background(list, cx);
                        this.background_json(cx)
                    })
                    .map_err(|e| e.to_string()),
                Err(error) => Err(error),
            };
            reply.try_send(answer).ok();
        })
        .detach();
        Answer::Later
    }

    fn background_json(&self, cx: &App) -> Value {
        let session = |s: &BgSession| {
            json!({
                "id": s.id,
                "name": s.name,
                "folder": s.cwd,
                "state": s.state.label(),
                "waiting_for": s.waiting_for,
                "tab": self.tab_of_session(s, cx),
            })
        };
        self.background.list.iter().flatten().map(session).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use serde_json::json;

    use super::super::test_ui;
    use super::{Asked, BgSession, State, attached_to, is_attach, is_due, parse, stamp, tr};
    use gpui_kit::TestAppContext;

    /// The output of Claude Code 2.1.358, with made-up names.
    fn output(cwd: &Path, state: &str) -> Vec<u8> {
        json!([
            {"pid": 7, "cwd": cwd, "kind": "interactive", "startedAt": 1, "sessionId": "x", "name": "mine", "status": "busy"},
            {"pid": 8, "id": "6dec9e14", "cwd": cwd, "kind": "background", "startedAt": 2, "sessionId": "y",
             "name": "job-q", "status": "waiting", "waitingFor": "input needed", "state": state},
            {"id": "5bbd58d2", "cwd": cwd, "kind": "background", "startedAt": 3, "name": "old", "state": "stopped"},
            {"id": "a; rm b", "cwd": cwd, "kind": "background", "startedAt": 3, "name": "bad", "state": "working"},
        ])
        .to_string()
        .into_bytes()
    }

    #[test]
    fn reads_only_background_sessions_with_a_safe_id() {
        let list = parse(&output(Path::new("/w"), "blocked")).expect("a list");
        let seen: Vec<_> = list.iter().map(|s| (s.id.as_str(), s.state, s.pid.is_some())).collect();
        assert_eq!(seen, [("6dec9e14", State::Waiting, true), ("5bbd58d2", State::Cancelled, false)]);
        assert_eq!(list[0].waiting_for.as_deref(), Some("input needed"));
        assert!(parse(b"3 agents configured").is_none(), "an older Claude Code");
    }

    #[test]
    fn rows_stay_while_they_matter() {
        let now = UNIX_EPOCH + Duration::from_secs(100 * 3600);
        let session = |state, has_process: bool, hours: u64| BgSession {
            state,
            pid: has_process.then_some(8),
            started: hours * 3_600_000,
            ..parse(&output(Path::new("/w"), "done")).expect("a list").remove(0)
        };
        assert!(session(State::Waiting, false, 1).is_listed(now), "waits since long ago");
        assert!(session(State::Done, true, 1).is_listed(now));
        assert!(!session(State::Done, false, 99).is_listed(now));
        assert!(session(State::Failed, false, 99).is_listed(now), "the computer was off");
        assert!(!session(State::Failed, false, 1).is_listed(now));
        assert!(!session(State::Cancelled, true, 99).is_listed(now));
    }

    #[test]
    fn asks_only_with_a_reason_and_not_too_often() {
        let start = Instant::now();
        let after = |secs| start + Duration::from_secs(secs);
        let asked = Some(Asked { at: start, seen: 1, failures: 0 });
        assert!(is_due(None, 1, start, false, false), "the first time");
        assert!(!is_due(asked, 2, after(9), true, true));
        assert!(is_due(asked, 2, after(10), true, true));
        assert!(!is_due(asked, 2, after(29), false, true));
        assert!(is_due(asked, 2, after(30), false, true), "it may need the user");
        assert!(!is_due(asked, 1, after(299), true, true));
        assert!(is_due(asked, 1, after(300), true, true));
        let finished = |pid| BgSession { pid, ..parse(&output(Path::new("/w"), "done")).expect("a list").remove(0) };
        assert!(finished(Some(8)).lives(), "its row goes with its process, which moves no file");
        assert!(!finished(None).lives());
        assert!(!is_due(asked, 1, after(9000), false, true), "nobody looks and nothing changed");
        assert!(!is_due(asked, 1, after(9000), true, false), "all are finished");
        let failed = Some(Asked { at: start, seen: 1, failures: 1 });
        assert!(!is_due(failed, 2, after(299), true, true), "an older Claude Code");
    }

    #[test]
    fn the_file_times_tell_of_changes() {
        let dir = std::env::temp_dir().join(format!("cozzle-bg-stamp-{}", std::process::id()));
        let job = dir.join("jobs/6dec9e14");
        std::fs::create_dir_all(dir.join("jobs")).expect("temp dir is writable");
        std::fs::write(dir.join("jobs/pins.json"), "[]").expect("temp dir is writable");
        assert_eq!(stamp(&dir), None, "no session, so no question");
        std::fs::create_dir_all(&job).expect("temp dir is writable");
        std::fs::write(job.join("state.json"), "{}").expect("temp dir is writable");
        let first = stamp(&dir);
        assert!(first.is_some());
        assert_eq!(stamp(&dir), first);
        let file = std::fs::File::options().write(true).open(job.join("state.json")).expect("just written");
        file.set_modified(SystemTime::now() + Duration::from_secs(5)).expect("own file");
        assert_ne!(stamp(&dir), first);
        std::fs::remove_dir_all(&dir).expect("own folder");
    }

    #[test]
    fn knows_the_terminal_that_shows_a_session() {
        let session = parse(&output(Path::new("/w"), "working")).expect("a list").remove(0);
        let argv = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        let versioned = "/Users/a/.local/share/claude/versions/2.1.358";
        assert!(is_attach(&argv(&["claude", "attach", "6dec9e14"])));
        assert!(is_attach(&argv(&[versioned, "attach", "6dec9e14"])));
        assert!(!is_attach(&argv(&["claude", "please", "attach", "6dec9e14"])));
        assert!(!is_attach(&argv(&["tmux", "attach"])));
        let other = BgSession { id: "0a".into(), name: "job-r".into(), ..session.clone() };
        let all = [session, other];
        let shows = |which: &str| attached_to(&argv(&["claude", "attach", which]), &all).map(|s| s.id.as_str());
        assert_eq!(shows("6dec9e14"), Some("6dec9e14"));
        assert_eq!(shows("b-r"), Some("0a"));
        assert_eq!(shows("job"), None, "a part of two names");
        assert_eq!(shows("other"), None);
    }

    #[gpui_kit::test]
    fn a_session_has_one_row_or_one_tab(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("background-rows");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let root = app.read(cx, |a, _| a.workspaces[0].root.join("src"));
        let apply = |cx: &mut TestAppContext, state: &str| {
            let list = parse(&output(&root, state)).expect("a list");
            app.act(cx, move |a, _, cx| a.apply_background(list, cx));
        };
        apply(cx, "working");
        assert_eq!(app.read(cx, |a, cx| a.background_row_count(0, cx)), 1, "the stopped one has none");
        assert!(app.read(cx, |a, _| a.alerts.is_empty()), "the first list is no news");

        apply(cx, "blocked");
        apply(cx, "blocked");
        let alerts = app.read(cx, |a, _| a.alerts.iter().map(|alert| alert.title.clone()).collect::<Vec<_>>());
        assert_eq!(alerts, [format!("{} · job-q", tr("agent.state.waiting"))], "told once");

        let tabs = app.read(cx, |a, _| a.workspaces[0].tabs.len());
        let open = |cx: &mut TestAppContext| app.act(cx, |a, window, cx| a.open_background("6dec9e14", None, window, cx));
        let place = open(cx);
        assert_eq!(place, Some((0, tabs)));
        assert_eq!(open(cx), place, "no second copy");
        assert_eq!(app.read(cx, |a, cx| a.background_row_count(0, cx)), 0, "its tab is the row");
        apply(cx, "done");
        assert_eq!(app.read(cx, |a, _| a.alerts.len()), 1, "its tab tells the rest");

        let id = app.read(cx, |a, _| a.workspaces[0].tabs[tabs].id);
        app.act(cx, move |a, _, cx| a.close_tabs_now(0, |_, tab| tab == id, cx));
        assert_eq!(app.read(cx, |a, cx| a.background_row_count(0, cx)), 1, "it still runs");
    }

    #[cfg(not(windows))] // the command refuses there
    #[gpui_kit::test]
    fn an_agent_stops_a_session_only_after_the_user_allows_it(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("background-stop");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let list = parse(&output(&repo.work, "working")).expect("a list");
        app.act(cx, move |a, _, cx| a.apply_background(list, cx));
        assert!(app.command(cx, None, &["background", "stop", "nope"]).is_err());
        let asks = app.read(cx, |a, _| a.asks.len());
        let answer = app.command_later(cx, None, &["background", "stop", "6dec9e14"]);
        assert!(answer.try_recv().is_err(), "it waits for the user");
        assert_eq!(app.read(cx, |a, _| a.asks.len()), asks + 1);
    }

    #[cfg(not(windows))] // the command refuses there
    #[gpui_kit::test]
    fn an_agent_opens_a_running_session_but_may_not_type_into_it(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("background-open");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let me = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let give = |cx: &mut TestAppContext, state: State, pid: Option<u32>| {
            let sample = parse(&output(&repo.work, "working")).expect("a list").remove(0);
            app.act(cx, move |a, _, cx| a.apply_background(vec![BgSession { state, pid, ..sample }], cx));
        };
        let open = |cx: &mut TestAppContext| app.command_later(cx, Some(me), &["background", "open", "6dec9e14"]);
        let running = Some(std::process::id());
        for (state, pid) in [(State::Failed, running), (State::Cancelled, None), (State::Done, None)] {
            give(cx, state, pid);
            let asks = app.read(cx, |a, _| a.asks.len());
            let answer = open(cx);
            assert!(answer.try_recv().is_err(), "{state:?} waits for the user");
            assert_eq!(app.read(cx, |a, _| (a.asks.len(), a.workspaces[0].tabs.len())), (asks + 1, 1), "{state:?}");
        }
        give(cx, State::Running, running);
        let answer = open(cx).try_recv().expect("no card").expect("opened");
        let tab = answer["tab"].as_u64().expect("a tab") as usize;
        assert_eq!(app.read(cx, |a, _| a.tab_ref(tab).expect("open").spawned_by), None);
        assert!(!app.read(cx, |a, cx| a.may_type(Some((0, 0)), 0, 1, cx)), "typing needs the user");
    }

    #[gpui_kit::test]
    fn rows_go_when_claude_code_keeps_failing(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("background-fails");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let list = parse(&output(&repo.work, "working")).expect("a list");
        app.act(cx, move |a, _, cx| a.apply_background(list, cx));
        let fail = |cx: &mut TestAppContext, failures| {
            let asked = Some(Asked { at: Instant::now(), seen: 1, failures });
            app.act(cx, move |a, _, cx| a.background_answered(asked, None, cx));
            app.read(cx, |a, cx| a.background_row_count(0, cx))
        };
        assert_eq!(fail(cx, 2), 1, "one bad moment changes nothing");
        assert_eq!(fail(cx, 3), 0);
    }

    #[gpui_kit::test]
    fn a_session_never_opens_in_a_remote_workspace(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("background-remote");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let list = parse(&output(Path::new("/elsewhere"), "working")).expect("a list");
        app.act(cx, move |a, window, cx| {
            a.apply_background(list, cx);
            a.workspaces[0].remote = Some(crate::remote::Target::parse("me@example.com").expect("a destination"));
            assert_eq!(a.open_background("6dec9e14", None, window, cx), None);
            a.workspaces[0].remote = None;
            assert!(a.open_background("6dec9e14", None, window, cx).is_some());
        });
    }

    #[gpui_kit::test]
    fn an_attached_tab_is_busy_but_closes_without_a_question(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("background-close");
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.act(cx, |a, _, _| {
            let id = a.workspaces[0].tabs[0].id;
            let close = super::CloseThen::Tabs { root: a.workspaces[0].root.clone(), ids: vec![id] };
            a.settings.confirm_close = true;
            a.workspaces[0].tabs[0].busy = true;
            assert!(a.needs_confirm(&close));
            a.note_attached(id, Some(&["claude", "attach", "6dec9e14"].map(str::to_owned)));
            assert!(!a.needs_confirm(&close));
            assert!(!a.needs_confirm(&super::CloseThen::Quit), "nor does quitting end it");
            a.note_attached(id, None);
            assert!(a.needs_confirm(&close));
        });
    }

    /// `claude attach` passes on `working` for as long as a command is left, and has no session file of its own
    /// (measured with 2.1.358), so the tab goes by the process of the session.
    #[cfg(not(windows))]
    #[gpui_kit::test]
    fn an_attached_tab_goes_by_the_process_of_its_session(cx: &mut TestAppContext) {
        use crate::agent_state::{self, Finished, Report, State as Turn, Task};
        let name = concat!(module_path!(), "::an_attached_tab_goes_by_the_process_of_its_session");
        let Some(_home) = crate::test_home::isolated(name) else {
            return;
        };
        let repo = test_ui::Repo::new("background-attached");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        app.started(cx, tab);
        test_ui::shell_runs_words(tab, 9, &["claude", "attach", "6dec9e14"]);
        let pid = |cx: &mut TestAppContext| app.read(cx, |a, cx| a.agent_tabs(cx).first().map(|t| t.1));
        test_ui::wait_until(cx, app.window, |cx| pid(cx) == Some(None));
        let list = parse(&output(&repo.work, "working")).expect("a list");
        app.act(cx, move |a, _, cx| a.apply_background(list, cx));
        assert_eq!(pid(cx), Some(Some(8)));

        let sessions = crate::sessions::claude_dir(&crate::sessions::home_dir().expect("a home")).join("sessions");
        agent_state::write_private(&sessions, "8.json", json!({"pid": 8, "status": "shell"}).to_string().as_bytes());
        let left = [Task { id: "bmw4jnpy8".into(), ..Task::default() }];
        let state = |pid| agent_state::read(pid).settle(Some(("working", None)), Some(&left)).state;
        assert_eq!((state(9), state(8)), (Some(Some(Turn::Busy)), Some(Some(Turn::Background))));

        // Its row told of the turn that ended before the tab showed it.
        let since = app.read(cx, |a, _| a.attached_since(tab)).expect("attached");
        let ends = |cx: &mut TestAppContext, at| {
            let done = Finished { at, message: None, background: 0, waits: false, prompt: 1 };
            let report = Report { state: Some(None), hooked: true, finished: Some(done), ..Report::default() };
            app.act(cx, move |a, _, cx| {
                a.started_ms = 0;
                a.apply_agent_states(vec![(tab, report, false, true, false)], cx);
            });
            app.read(cx, |a, _| a.alerts.len())
        };
        assert_eq!((ends(cx, since - 1), ends(cx, since + 1)), (0, 1));

        // Quitting ends nothing, but removing the folder would.
        app.act(cx, move |a, _, cx| {
            let (tracked, _) = agent_state::step(None, Some(Turn::Busy), None, Instant::now());
            a.agent_states.insert(tab, tracked.expect("a state"));
            assert!(a.exit_work(cx).is_empty());
            let root = [a.workspaces[0].root.clone()];
            assert!(a.check_no_session_in(&root).is_err());
            assert!(a.check_no_session_in(&["/elsewhere".into()]).is_ok());
        });
    }

    #[test]
    fn names_cannot_turn_the_text_around() {
        let raw = json!([{"id": "0a", "cwd": "/w", "kind": "background", "name": "a\u{202e}b", "state": "working"}]);
        let list = parse(raw.to_string().as_bytes()).expect("a list");
        assert!(!list[0].name.contains('\u{202e}'), "{}", list[0].name);
    }

    #[cfg(unix)]
    #[test]
    fn a_child_left_behind_does_not_hold_the_answer_up() {
        let mut command = crate::background::command("/bin/sh");
        // The shell ends at once, `sleep` keeps its output open.
        command.args(["-c", "sleep 20 & exit 0"]);
        command.stdin(super::Stdio::null()).stdout(super::Stdio::piped()).stderr(super::Stdio::piped());
        assert!(super::output_within(command, Duration::from_millis(300)).is_err());
    }
}
