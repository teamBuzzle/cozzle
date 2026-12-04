//! The Relay tab of the Agent panel: ties a Codex session and a Claude Code session the user picked to
//! one job and shows its step, round and state. `crate::relay` decides what happens; this file only
//! reads the sessions (the same state the sidebar shows, the `Stop` hook record, the Codex session
//! record) and types the messages it returns into the sessions.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{CozzleApp, tab_label};
use crate::agent_cli::{CLAUDE, CODEX};
use crate::agent_state::State;
use crate::i18n::{tr, tr_args};
use crate::sessions::Agent;
use crate::relay::{self, Done, Job, Role, Seen, Session, Status, note};
use crate::theme;

const TICK: Duration = Duration::from_secs(2);

pub(super) struct RelayUi {
    jobs: Vec<Job>,
    /// The job shown; None shows the new-job form.
    picked: Option<(PathBuf, String)>,
    name: Entity<InputState>,
    id: Entity<InputState>,
    folder: Entity<InputState>,
    analysis: Entity<InputState>,
    design: Entity<InputState>,
    flow: Entity<InputState>,
    max: Entity<InputState>,
    request: Entity<TextareaState>,
    criteria: Entity<TextareaState>,
    codex_tab: Option<usize>,
    claude_tab: Option<usize>,
    notice: Option<relay::Note>,
}

impl RelayUi {
    pub(super) fn new(window: &mut Window, cx: &mut Context<CozzleApp>) -> Self {
        let input = |key: &'static str, window: &mut Window, cx: &mut Context<CozzleApp>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(tr(key)))
        };
        let area = |key: &'static str, window: &mut Window, cx: &mut Context<CozzleApp>| {
            cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6).placeholder(tr(key)))
        };
        let max = input("relay.max", window, cx);
        max.update(cx, |s, cx| s.set_value(relay::MAX_REWORK.to_string(), window, cx));
        // Reads the sessions only while a job runs; a stopped job costs nothing.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let Ok(probes) = this.update(cx, |this, cx| this.relay_probes(cx)) else {
                    break;
                };
                if probes.is_empty() {
                    continue;
                }
                let read = cx
                    .background_spawn(async move { probes.into_iter().map(read_probe).collect::<Vec<_>>() })
                    .await;
                if this.update(cx, |this, cx| this.relay_apply(read, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        RelayUi {
            jobs: Vec::new(),
            picked: None,
            name: input("relay.name", window, cx),
            id: input("relay.id", window, cx),
            folder: input("relay.folder", window, cx),
            analysis: input("relay.analysis", window, cx),
            design: input("relay.design", window, cx),
            flow: input("relay.flow", window, cx),
            max,
            request: area("relay.request", window, cx),
            criteria: area("relay.criteria", window, cx),
            codex_tab: None,
            claude_tab: None,
            notice: None,
        }
    }
}

/// What one tick reads off the main thread for one session.
struct Probe {
    job: usize,
    role: Role,
    seen: Seen,
}

fn read_probe(mut probe: Probe) -> Probe {
    if let Some(pid) = probe.seen.pid {
        match probe.role {
            Role::Claude => {
                probe.seen.done = crate::agent_state::read(pid).finished.map(|f| Done {
                    at: f.at,
                    prompt: f.prompt,
                    waits: f.waits,
                });
            }
            Role::Codex => probe.seen.log = crate::sessions::codex_pid_session(pid),
        }
    }
    probe
}

fn cli_of(role: Role) -> &'static str {
    match role {
        Role::Codex => CODEX,
        Role::Claude => CLAUDE,
    }
}

fn status_key(status: Status) -> &'static str {
    match status {
        Status::Running => "relay.status.running",
        Status::Paused => "relay.status.paused",
        Status::Stopped => "relay.status.stopped",
        Status::Blocked => "relay.status.blocked",
        Status::Passed => "relay.status.passed",
    }
}

fn step_key(step: relay::Step) -> &'static str {
    match step {
        relay::Step::Analyze => "relay.step.analyze",
        relay::Step::Implement => "relay.step.implement",
        relay::Step::Review => "relay.step.review",
    }
}

fn note_text(n: &relay::Note) -> String {
    tr_args(n.key, &[("detail", &n.detail)])
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (dunce::canonicalize(a), dunce::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn chip(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .px(px(8.))
        .h(px(theme::CONTROL_H))
        .flex()
        .items_center()
        .rounded(px(theme::RADIUS_CONTROL))
        .text_size(px(theme::TEXT_SMALL))
        .cursor_pointer()
        .when(on, |b| b.bg(theme::accent()).text_color(gpui_kit::white()))
        .when(!on, |b| b.bg(theme::control()).hover(|b| b.bg(theme::control_hover())))
        .child(label.into())
}

fn value(e: &Entity<InputState>, cx: &App) -> String {
    e.read(cx).value().trim().to_owned()
}

fn caption(text: impl Into<SharedString>) -> Div {
    div().text_size(px(11.)).text_color(theme::text_muted()).child(text.into())
}

impl CozzleApp {
    /// Loads the jobs saved under the active workspace. A job already in memory keeps its live state.
    pub(super) fn reload_relay(&mut self) {
        let Some(root) = self.workspaces.get(self.active_workspace).map(|ws| ws.root.clone()) else {
            return;
        };
        for job in relay::load_all(&root) {
            if !self.relay.jobs.iter().any(|j| j.root == job.root && j.id == job.id) {
                self.relay.jobs.push(job);
            }
        }
    }

    /// Terminal tabs with `cli` in front: (tab id, agent pid, label).
    fn relay_agent_tabs(&self, cli: &str, cx: &App) -> Vec<(usize, u32, SharedString)> {
        self.workspaces
            .iter()
            .flat_map(|ws| &ws.tabs)
            .filter_map(|tab| {
                let terminal = tab.terminal.as_ref()?;
                (Self::terminal_cli(terminal, cx)?.id == cli).then_some(())?;
                let pid = terminal.read(cx).foreground()?.pid();
                Some((tab.id, pid, tab_label(tab, cx)))
            })
            .collect()
    }

    /// The agent pid in front of tab `id` when it runs `cli`.
    fn relay_pid(&self, id: usize, cli: &str, cx: &App) -> Option<u32> {
        let (w, t) = self.find_tab(id)?;
        let terminal = self.workspaces[w].tabs[t].terminal.as_ref()?;
        (Self::terminal_cli(terminal, cx)?.id == cli).then_some(())?;
        Some(terminal.read(cx).foreground()?.pid())
    }

    /// The shell's folder of tab `id`, else the folder it opened in.
    fn relay_cwd(&self, id: usize, cx: &App) -> Option<PathBuf> {
        let (w, t) = self.find_tab(id)?;
        let tab = &self.workspaces[w].tabs[t];
        Some(
            tab.terminal
                .as_ref()
                .and_then(|term| term.read(cx).cwd().map(Path::to_path_buf))
                .unwrap_or_else(|| tab.cwd.clone()),
        )
    }

    /// Busy, or the question it waits on. A tab with any reported state is not free to type into.
    fn relay_activity(&self, tab: usize) -> (bool, Option<String>) {
        let asking = self.attention.get(&tab).map(|(_, what)| what.clone().unwrap_or_default());
        match self.agent_states.get(&tab).map(|t| &t.state) {
            Some(State::Busy) => (true, asking),
            Some(State::Waiting { what, .. }) => (false, Some(what.clone().unwrap_or_default())),
            None => (false, asking),
        }
    }

    /// Whether a session of a running job other than `except` uses this agent process.
    fn relay_in_use(&self, pid: u32, except: Option<usize>) -> bool {
        self.relay.jobs.iter().enumerate().any(|(i, j)| {
            Some(i) != except
                && j.status == Status::Running
                && (j.codex.pid == Some(pid) || j.claude.pid == Some(pid))
        })
    }

    fn relay_probes(&mut self, cx: &App) -> Vec<Probe> {
        let mut probes = Vec::new();
        for i in 0..self.relay.jobs.len() {
            if self.relay.jobs[i].status != Status::Running {
                continue;
            }
            for role in [Role::Codex, Role::Claude] {
                let session = self.relay.jobs[i].session(role).clone();
                // After a restart the process lives on in a tab with a new id.
                let tab = session
                    .tab
                    .filter(|t| self.relay_pid(*t, cli_of(role), cx) == session.pid)
                    .or_else(|| {
                        self.relay_agent_tabs(cli_of(role), cx)
                            .into_iter()
                            .find(|(_, pid, _)| Some(*pid) == session.pid)
                            .map(|(tab, _, _)| tab)
                    });
                self.relay.jobs[i].session_mut(role).tab = tab;
                let (busy, asking) = tab.map(|t| self.relay_activity(t)).unwrap_or_default();
                let seen = Seen {
                    pid: tab.and(session.pid),
                    busy,
                    asking,
                    ..Seen::default()
                };
                probes.push(Probe { job: i, role, seen });
            }
        }
        probes
    }

    fn relay_apply(&mut self, read: Vec<Probe>, cx: &mut Context<Self>) {
        let now = relay::now_ms();
        for i in 0..self.relay.jobs.len() {
            let seen = |role: Role| {
                read.iter()
                    .find(|p| p.job == i && p.role == role)
                    .map(|p| p.seen.clone())
                    .unwrap_or_default()
            };
            if self.relay.jobs[i].status != Status::Running {
                continue;
            }
            let (codex, claude) = (seen(Role::Codex), seen(Role::Claude));
            let before = self.relay.jobs[i].to_json();
            let send = self.relay.jobs[i].tick(&codex, &claude, now);
            if let Some(send) = send {
                self.relay_send(i, send, cx);
            }
            let job = &self.relay.jobs[i];
            if job.to_json() != before {
                if let Err(error) = job.save() {
                    eprintln!("cozzle: relay: {error}");
                }
                let after = job.status;
                if after != Status::Running && before["status"] == "running" {
                    let title = tr_args("relay.alert", &[("job", &job.id), ("status", &tr(status_key(after)))]);
                    let body = job.note.as_ref().map(note_text).unwrap_or_default();
                    self.alert(title, body, after != Status::Passed);
                }
                cx.notify();
            }
        }
    }

    /// Types one message into the session of `role`. The user started the job, which is the approval
    /// for these two tabs; the organization's `agentTabInput` policy still applies.
    fn relay_send(&mut self, i: usize, send: relay::Send, cx: &mut Context<Self>) {
        if !crate::policy::current().agent_tab_input() {
            self.relay.jobs[i].pause(Status::Paused, "relay.note.policy", "");
            return;
        }
        let job = &self.relay.jobs[i];
        let Some(tab) = job.session(send.role).tab else { return };
        let run = job.run.as_ref().map(|r| r.id.clone()).unwrap_or_default();
        // Like the other typing events: where and what step, never the text.
        crate::audit::event(
            Some(&job.root),
            "relay.send",
            serde_json::json!({ "job": job.id, "run": run, "target": tab }),
        );
        self.type_into_session(tab, send.text, cx);
    }

    fn relay_start(&mut self, cx: &mut Context<Self>) {
        let ui = &self.relay;
        let workspace = self.workspaces.get(self.active_workspace).map(|ws| ws.root.clone());
        let folder = Some(value(&ui.folder, cx))
            .filter(|f| !f.is_empty())
            .map(PathBuf::from)
            .or(workspace)
            .and_then(|f| dunce::canonicalize(f).ok());
        let Some(root) = folder.filter(|f| f.is_dir()) else {
            self.relay.notice = Some(note("relay.err.folder", ""));
            return cx.notify();
        };
        let mut sessions = Vec::new();
        for (role, tab) in [(Role::Codex, ui.codex_tab), (Role::Claude, ui.claude_tab)] {
            let Some(tab) = tab else {
                self.relay.notice = Some(note("relay.err.sessions", ""));
                return cx.notify();
            };
            let Some(pid) = self.relay_pid(tab, cli_of(role), cx) else {
                self.relay.notice = Some(note("relay.err.sessions", ""));
                return cx.notify();
            };
            let check = if !self.relay_cwd(tab, cx).is_some_and(|c| same_dir(&c, &root)) {
                Some("relay.err.cwd")
            } else if self.relay_activity(tab) != (false, None) {
                Some("relay.err.busy")
            } else if self.relay_in_use(pid, None) {
                Some("relay.err.in_use")
            } else {
                None
            };
            if let Some(key) = check {
                let label = self.find_tab(tab).map(|(w, t)| tab_label(&self.workspaces[w].tabs[t], cx));
                self.relay.notice = Some(note(key, label.unwrap_or_default().to_string()));
                return cx.notify();
            }
            let title = self
                .find_tab(tab)
                .map(|(w, t)| tab_label(&self.workspaces[w].tabs[t], cx).to_string())
                .unwrap_or_default();
            sessions.push(Session { tab: Some(tab), pid: Some(pid), title });
        }
        if !crate::policy::current().agent_tab_input() {
            self.relay.notice = Some(note("relay.note.policy", ""));
            return cx.notify();
        }
        let ui = &self.relay;
        let area = |e: &Entity<TextareaState>| e.read(cx).value().to_string();
        let max = value(&ui.max, cx).parse::<u32>().unwrap_or(relay::MAX_REWORK).clamp(0, 20);
        let claude = sessions.pop().unwrap_or_default();
        let codex = sessions.pop().unwrap_or_default();
        let mut job = Job::new(
            &value(&ui.id, cx),
            &value(&ui.name, cx),
            &area(&ui.request),
            &area(&ui.criteria),
            root,
            codex,
            claude,
            [&value(&ui.analysis, cx), &value(&ui.design, cx), &value(&ui.flow, cx)],
            max,
        );
        match job.start() {
            Ok(()) => {
                crate::audit::event(
                    Some(&job.root),
                    "relay.start",
                    serde_json::json!({ "job": job.id, "codex": job.codex.tab, "claude": job.claude.tab }),
                );
                self.relay.picked = Some((job.root.clone(), job.id.clone()));
                self.relay.jobs.push(job);
                self.relay.notice = None;
            }
            Err(n) => self.relay.notice = Some(n),
        }
        cx.notify();
    }

    /// Debug builds' `COZZLE_TEST_INPUT` `relay-start`: fills the form and presses Start.
    #[cfg(debug_assertions)]
    pub(crate) fn debug_relay_start(
        &mut self,
        codex: Option<usize>,
        claude: Option<usize>,
        id: &str,
        request: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.relay.codex_tab = codex;
        self.relay.claude_tab = claude;
        let (id_field, request_field) = (self.relay.id.clone(), self.relay.request.clone());
        id_field.update(cx, |f, cx| f.set_value(id.to_owned(), window, cx));
        request_field.update(cx, |f, cx| f.set_value(request.to_owned(), window, cx));
        self.relay_start(cx);
        eprintln!("relay-start {id}: {:?}", self.relay.notice);
    }

    fn relay_picked(&self) -> Option<usize> {
        let (root, id) = self.relay.picked.as_ref()?;
        self.relay.jobs.iter().position(|j| &j.root == root && &j.id == id)
    }

    /// Resume checks that both sessions are still the same agent processes in the job's folder.
    fn relay_resume(&mut self, i: usize, cx: &mut Context<Self>) {
        let tabs: Vec<(usize, Option<u32>)> = [CODEX, CLAUDE]
            .into_iter()
            .flat_map(|cli| self.relay_agent_tabs(cli, cx))
            .map(|(tab, pid, _)| (tab, Some(pid)))
            .collect();
        let job = &mut self.relay.jobs[i];
        let found = job.rebind(&tabs);
        let job = &self.relay.jobs[i];
        let problem = if !found {
            Some("relay.note.gone")
        } else if [job.codex.tab, job.claude.tab]
            .into_iter()
            .flatten()
            .any(|t| !self.relay_cwd(t, cx).is_some_and(|c| same_dir(&c, &job.root)))
        {
            Some("relay.err.cwd")
        } else if [job.codex.pid, job.claude.pid].into_iter().flatten().any(|p| self.relay_in_use(p, Some(i))) {
            Some("relay.err.in_use")
        } else {
            None
        };
        let job = &mut self.relay.jobs[i];
        match problem {
            Some(key) => job.note = Some(note(key, "")),
            // False only for a passed job or one stopped at the rework limit; the button is hidden then.
            None => _ = job.resume(),
        }
        if let Err(error) = job.save() {
            eprintln!("cozzle: relay: {error}");
        }
        cx.notify();
    }

    /// Ties a session of a job that is not running to another tab (after a restart or a new session).
    fn relay_repick(&mut self, i: usize, role: Role, tab: usize, cx: &mut Context<Self>) {
        let Some(pid) = self.relay_pid(tab, cli_of(role), cx) else { return };
        let title = self
            .find_tab(tab)
            .map(|(w, t)| tab_label(&self.workspaces[w].tabs[t], cx).to_string())
            .unwrap_or_default();
        let job = &mut self.relay.jobs[i];
        *job.session_mut(role) = Session { tab: Some(tab), pid: Some(pid), title };
        if let Err(error) = job.save() {
            eprintln!("cozzle: relay: {error}");
        }
        cx.notify();
    }

    fn relay_open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = self.open_file(&path, None, false, window, cx) {
            self.relay.notice = Some(note("relay.err.open", error));
        }
        cx.notify();
    }

    fn relay_suggest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ui = &self.relay;
        let id = ui.id.read(cx).value().trim().to_owned();
        let folder = ui.folder.read(cx).value().trim().to_owned();
        let root = if folder.is_empty() {
            self.workspaces.get(self.active_workspace).map(|ws| ws.root.clone())
        } else {
            Some(PathBuf::from(folder))
        };
        let Some(root) = root else { return };
        let found = relay::suggest(&root, &id);
        let fields = [ui.analysis.clone(), ui.design.clone(), ui.flow.clone()];
        for (field, value) in fields.iter().zip(found) {
            if let Some(value) = value {
                field.update(cx, |f, cx| f.set_value(value, window, cx));
            }
        }
        cx.notify();
    }

    /// A row of session chips for `cli`; `picked` is on.
    fn relay_session_chips(
        &self,
        cli: &'static str,
        picked: Option<usize>,
        on_pick: impl Fn(&mut Self, usize, &mut Context<Self>) + Clone + 'static,
        cx: &Context<Self>,
    ) -> Div {
        let tabs = self.relay_agent_tabs(cli, cx);
        div()
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .when(tabs.is_empty(), |d| d.child(caption(tr("relay.no_sessions"))))
            .children(tabs.into_iter().map(|(tab, _, label)| {
                let on_pick = on_pick.clone();
                chip(
                    SharedString::from(format!("relay-{cli}-{tab}")),
                    format!("{label} · {tab}"),
                    picked == Some(tab),
                )
                .on_click(cx.listener(move |this, _, _, cx| on_pick(this, tab, cx)))
            }))
    }

    pub(super) fn render_relay(&self, cx: &Context<Self>) -> Div {
        let root = self.workspaces.get(self.active_workspace).map(|ws| ws.root.clone());
        let picked = self.relay_picked();
        let list = div()
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .child(chip("relay-new", tr("relay.new"), picked.is_none()).on_click(cx.listener(|this, _, _, cx| {
                this.relay.picked = None;
                cx.notify();
            })))
            .children(
                self.relay
                    .jobs
                    .iter()
                    .filter(|j| root.as_ref().is_none_or(|r| same_dir(r, &j.root)))
                    .map(|j| {
                        let key = (j.root.clone(), j.id.clone());
                        let on = self.relay.picked.as_ref() == Some(&key);
                        chip(SharedString::from(format!("relay-job-{}", j.id)), j.id.clone(), on).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.relay.picked = Some(key.clone());
                                this.relay.notice = None;
                                cx.notify();
                            }),
                        )
                    }),
            );
        let body = match picked {
            Some(i) => self.render_relay_job(i, cx),
            None => self.render_relay_form(cx),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(10.))
            .child(list)
            .children(self.relay.notice.as_ref().map(|n| {
                div().text_size(px(12.)).text_color(theme::deleted()).child(note_text(n))
            }))
            .child(body)
    }

    fn render_relay_form(&self, cx: &Context<Self>) -> Div {
        let ui = &self.relay;
        let field = |label: &'static str, input: &Entity<InputState>| {
            div().flex().flex_col().gap(px(2.)).child(caption(tr(label))).child(Input::new(input))
        };
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(field("relay.id", &ui.id))
            .child(field("relay.name", &ui.name))
            .child(caption(tr("relay.request")))
            .child(Textarea::new(&ui.request))
            .child(caption(tr("relay.criteria")))
            .child(Textarea::new(&ui.criteria))
            .child(field("relay.folder", &ui.folder))
            .child(caption(Agent::Codex.label()))
            .child(self.relay_session_chips(CODEX, ui.codex_tab, |this, tab, cx| {
                this.relay.codex_tab = Some(tab);
                cx.notify();
            }, cx))
            .child(caption(Agent::Claude.label()))
            .child(self.relay_session_chips(CLAUDE, ui.claude_tab, |this, tab, cx| {
                this.relay.claude_tab = Some(tab);
                cx.notify();
            }, cx))
            .child(field("relay.analysis", &ui.analysis))
            .child(field("relay.design", &ui.design))
            .child(field("relay.flow", &ui.flow))
            .child(field("relay.max", &ui.max))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(4.))
                    .child(chip("relay-suggest", tr("relay.suggest"), false).on_click(
                        cx.listener(|this, _, window, cx| this.relay_suggest(window, cx)),
                    ))
                    .child(
                        chip("relay-start", tr("relay.start"), true)
                            .on_click(cx.listener(|this, _, _, cx| this.relay_start(cx))),
                    ),
            )
    }

    fn render_relay_job(&self, i: usize, cx: &Context<Self>) -> Div {
        let job = &self.relay.jobs[i];
        let state = match &job.run {
            Some(run) => format!(
                "{} · {} · {}",
                tr(status_key(job.status)),
                tr(step_key(run.step)),
                tr_args("relay.round", &[("round", &run.round)]),
            ),
            None => tr(status_key(job.status)).to_owned(),
        };
        let color = match job.status {
            Status::Passed => theme::added(),
            Status::Running => theme::text_secondary(),
            _ => theme::deleted(),
        };
        let running = job.status == Status::Running;
        let resumable = matches!(job.status, Status::Paused | Status::Stopped | Status::Blocked) && !(job.status == Status::Stopped && job.run.is_none());
        let paths: Vec<(&'static str, String)> = [
            ("relay.analysis", job.analysis.clone()),
            ("relay.design", job.design.clone()),
            ("relay.flow", job.flow.clone()),
            ("relay.instruction", job.instruction.clone()),
            ("relay.result", job.last_implement.clone().unwrap_or_default()),
            ("relay.review", job.last_review.clone().unwrap_or_default()),
        ]
        .into_iter()
        .filter(|(_, p)| !p.is_empty())
        .collect();
        let session = |role: Role| {
            let s = job.session(role);
            format!("{} · {}", s.title, s.tab.map_or("—".to_owned(), |t| t.to_string()))
        };
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(format!("{} {}", job.id, job.name)))
            .child(div().text_size(px(12.)).text_color(color).child(state))
            .children(job.run.as_ref().map(|r| caption(r.id.clone())))
            .children(job.note.as_ref().map(|n| {
                div().text_size(px(12.)).text_color(theme::text_secondary()).child(note_text(n))
            }))
            .child(caption(format!("{}: {}", Agent::Codex.label(), session(Role::Codex))))
            .child(caption(format!("{}: {}", Agent::Claude.label(), session(Role::Claude))))
            .when(!running && job.status != Status::Passed, |d| {
                d.child(caption(tr("relay.repick")))
                    .child(self.relay_session_chips(CODEX, job.codex.tab, move |this, tab, cx| {
                        this.relay_repick(i, Role::Codex, tab, cx)
                    }, cx))
                    .child(self.relay_session_chips(CLAUDE, job.claude.tab, move |this, tab, cx| {
                        this.relay_repick(i, Role::Claude, tab, cx)
                    }, cx))
            })
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .when(running, |d| {
                        d.child(chip("relay-stop", tr("relay.stop"), false).on_click(cx.listener(move |this, _, _, cx| {
                            this.relay.jobs[i].stop();
                            if let Err(error) = this.relay.jobs[i].save() {
                                eprintln!("cozzle: relay: {error}");
                            }
                            cx.notify();
                        })))
                    })
                    .when(resumable, |d| {
                        d.child(
                            chip("relay-resume", tr("relay.resume"), true)
                                .on_click(cx.listener(move |this, _, _, cx| this.relay_resume(i, cx))),
                        )
                    }),
            )
            .when(!paths.is_empty(), |d| {
                d.child(caption(tr("relay.open"))).child(div().flex().flex_wrap().gap(px(4.)).children(
                    paths.into_iter().map(|(label, path)| {
                        let abs = job.abs(&path);
                        chip(SharedString::from(format!("relay-open-{label}")), tr(label), false)
                            .on_click(cx.listener(move |this, _, window, cx| this.relay_open(abs.clone(), window, cx)))
                    }),
                ))
            })
            .when(!job.open_items.is_empty(), |d| {
                d.child(caption(tr("relay.open_items"))).children(
                    job.open_items.iter().map(|item| div().text_size(px(12.)).child(format!("• {item}"))),
                )
            })
            .when(!job.history.is_empty(), |d| {
                d.child(caption(tr("relay.history"))).children(job.history.iter().map(|h| {
                    caption(format!(
                        "{} · r{} · {}",
                        h["step"].as_str().unwrap_or_default(),
                        h["round"],
                        h["outcome"].as_str().unwrap_or_default()
                    ))
                }))
            })
    }
}
