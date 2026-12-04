//! The Relay tab of the Agent panel: ties a Codex session and a Claude Code session the user picked to
//! one job and shows its step, round and state. `crate::relay` decides what happens; this file only
//! reads the sessions (the same state the sidebar shows, the `Stop` hook record, the Codex session
//! record) and types the messages it returns into the sessions.

use std::path::{Path, PathBuf};
use std::time::Duration;
use serde_json::{Value, json};

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{CozzleApp, tab_label};
use crate::agent_cli::{CLAUDE, CODEX};
use crate::agent_state::State;
use crate::i18n::{tr, tr_args};
use crate::sessions::Agent;
use crate::relay::{self, Candidate, Done, Job, Pick, Role, Seen, Session, Status, note};
use crate::workspace::{Tab, TabKind};
use crate::theme;

const TICK: Duration = Duration::from_secs(2);

pub(super) struct RelayUi {
    jobs: Vec<Job>,
    /// The job shown; None shows the new-job form.
    picked: Option<(PathBuf, String)>,
    /// "Return the result to agent 1 and repeat"; off saves a rework limit of 0 (one review, no rework).
    loop_on: bool,
    /// SHARED.md's shared material, one `path | purpose` per line.
    resources: Entity<TextareaState>,
    prompts: [Entity<InputState>; 4],
    max: Entity<InputState>,
    request: Entity<TextareaState>,
    /// Sessions picked in the agent cards; None picks one automatically.
    codex_tab: Option<usize>,
    claude_tab: Option<usize>,
    shared_root: Option<PathBuf>,
    shared_text: String,
    shared_setup: Value,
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
        let prompts = ["analyze", "implement", "review", "rework"].map(|name| {
            let field = input("relay.prompt", window, cx);
            field.update(cx, |s, cx| s.set_value(format!(".ade/prompts/{name}.md"), window, cx));
            field
        });
        // Reads the sessions only while a job runs; a stopped job costs nothing.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let Ok(probes) = this.update(cx, |this, cx| this.relay_probes(cx)) else {
                    break;
                };
                let read = cx
                    .background_spawn(async move { probes.into_iter().map(read_probe).collect::<Vec<_>>() })
                    .await;
                if this.update_in(cx, |this, window, cx| this.relay_apply(read, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        RelayUi {
            jobs: Vec::new(),
            picked: None,
            loop_on: true,
            resources: area("relay.resources", window, cx),
            prompts,
            max,
            request: area("relay.request", window, cx),
            codex_tab: None,
            claude_tab: None,
            shared_root: None,
            shared_text: String::new(),
            shared_setup: relay::default_shared(),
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
        probe.seen.cwd = crate::subagents::process_cwds(&[pid]).pop().map(|(_, cwd)| cwd);
        match probe.role {
            Role::Claude => {
                let report = crate::agent_state::read(pid);
                probe.seen.starting = !report.hooked;
                probe.seen.done = report.finished.map(|f| Done {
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

fn cli_label(role: Role) -> &'static str {
    match role {
        Role::Codex => Agent::Codex.label(),
        Role::Claude => Agent::Claude.label(),
    }
}

fn cli_of(role: Role) -> &'static str {
    match role {
        Role::Codex => CODEX,
        Role::Claude => CLAUDE,
    }
}

fn status_key(status: Status) -> &'static str {
    match status {
        Status::Queued => "relay.status.queued",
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

/// The saved rework limit: 0 when the loop is off, else the field (default when unreadable), at most 20.
fn rework_limit(loop_on: bool, field: &str) -> u32 {
    if !loop_on {
        return 0;
    }
    field.trim().parse::<u32>().unwrap_or(relay::MAX_REWORK).min(20)
}

fn caption(text: impl Into<SharedString>) -> Div {
    div().text_size(px(11.)).text_color(theme::text_muted()).child(text.into())
}

impl CozzleApp {
    /// Loads the jobs saved under the active workspace. A job already in memory keeps its live state.
    pub(super) fn reload_relay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.workspaces.get(self.active_workspace).map(|ws| ws.root.clone()) else {
            return;
        };
        for job in relay::load_all(&root) {
            if !self.relay.jobs.iter().any(|j| j.root == job.root && j.id == job.id) {
                self.relay.jobs.push(job);
            }
        }
        if self.relay.shared_root.as_ref() != Some(&root) {
            self.relay_load_shared(&root, window, cx);
        }
    }

    fn relay_load_shared(&mut self, root: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let (raw, config) = match relay::read_shared(root) {
            Ok(config) => config,
            Err(error) => {
                self.relay.notice = Some(note("relay.err.write", error));
                return;
            }
        };
        let set = |input: &Entity<InputState>, value: String, window: &mut Window, cx: &mut Context<Self>| {
            input.update(cx, |state, cx| state.set_value(value, window, cx));
        };
        let resources = config["resources"].as_array().map(|items| {
            items.iter().map(|item| format!("{} | {}", item["path"].as_str().unwrap_or_default(), item["purpose"].as_str().unwrap_or_default()))
                .collect::<Vec<_>>().join("\n")
        }).unwrap_or_default();
        self.relay.resources.update(cx, |state, cx| state.set_value(resources, window, cx));
        for (name, input) in ["analyze", "implement", "review", "rework"].into_iter().zip(&self.relay.prompts) {
            set(input, config["prompts"][name].as_str().unwrap_or_default().to_owned(), window, cx);
        }
        let max = config["max_rework"].as_u64().unwrap_or(relay::MAX_REWORK as u64);
        self.relay.loop_on = max > 0;
        set(&self.relay.max, if max > 0 { max } else { relay::MAX_REWORK as u64 }.to_string(), window, cx);
        let saved = |name: &str| config["sessions"][name].as_u64().map(|p| p as u32);
        self.relay.codex_tab = self.relay_agent_tabs(CODEX, cx).into_iter()
            .find(|(_, pid, _)| Some(*pid) == saved("codex_pid")).map(|(tab, _, _)| tab);
        self.relay.claude_tab = self.relay_agent_tabs(CLAUDE, cx).into_iter()
            .find(|(_, pid, _)| Some(*pid) == saved("claude_pid")).map(|(tab, _, _)| tab);
        self.relay.shared_root = Some(root.to_path_buf());
        self.relay.shared_text = raw;
        self.relay.shared_setup = config;
        self.relay.notice = None;
    }

    fn relay_save_shared(&mut self, root: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        let (raw, mut config) = relay::read_shared(root)?;
        if self.relay.shared_root.as_deref() != Some(root) || (raw != self.relay.shared_text &&
            ["resources", "prompts", "sessions", "max_rework"].into_iter()
                .any(|key| config[key] != self.relay.shared_setup[key])) {
            return Err(format!("{} changed outside cozzle; refresh the connection settings", root.join(relay::SHARED).display()));
        }
        let mut resources = Vec::new();
        for line in self.relay.resources.read(cx).value().lines().map(str::trim).filter(|line| !line.is_empty()) {
            let (path, purpose) = line.split_once('|').ok_or_else(|| format!("shared resource needs path | purpose: {line}"))?;
            let (path, purpose) = (path.trim(), purpose.trim());
            if path.is_empty() || purpose.is_empty() { return Err(format!("shared resource needs path | purpose: {line}")); }
            relay::resource_path(root, path)?;
            resources.push(json!({"path": path, "purpose": purpose}));
        }
        config["resources"] = json!(resources);
        for (name, input) in ["analyze", "implement", "review", "rework"].into_iter().zip(&self.relay.prompts) {
            config["prompts"][name] = json!(value(input, cx));
        }
        config["max_rework"] = json!(self.relay_max(cx));
        for (name, tab, cli) in [("codex_pid", self.relay.codex_tab, CODEX), ("claude_pid", self.relay.claude_tab, CLAUDE)] {
            if let Some(tab) = tab {
                let pid = self.relay_pid(tab, cli, cx).ok_or_else(|| format!("saved {cli} session is unavailable"))?;
                config["sessions"][name] = json!(pid);
            }
        }
        relay::ensure_prompt_files(root, &config)?;
        self.relay.shared_text = relay::write_shared(root, &raw, &config)?;
        self.relay.shared_setup = config;
        Ok(())
    }

    fn relay_refresh_shared_cache(&mut self, job: &Job) {
        if self.relay.shared_root.as_deref() != Some(&job.root) { return; }
        let Ok((raw, config)) = relay::read_shared(&job.root) else { return; };
        if ["resources", "prompts", "max_rework"].into_iter()
            .any(|key| config[key] != self.relay.shared_setup[key]) {
            return;
        }
        let sessions = &config["sessions"];
        let old = &self.relay.shared_setup["sessions"];
        let expected = json!({"codex_pid": job.codex.pid, "claude_pid": job.claude.pid});
        if sessions != old && sessions != &expected { return; }
        self.relay.shared_text = raw;
        self.relay.shared_setup = config;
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
                let (tab, pid) = match session.pid {
                    // A session cozzle started: its tab, and the agent once it runs there.
                    None => {
                        let tab = session.tab.filter(|t| self.find_tab(*t).is_some());
                        (tab, tab.and_then(|t| self.relay_pid(t, cli_of(role), cx)))
                    }
                    // After a restart the process lives on in a tab with a new id.
                    Some(_) => {
                        let tab = session
                            .tab
                            .filter(|t| self.relay_pid(*t, cli_of(role), cx) == session.pid)
                            .or_else(|| {
                                self.relay_agent_tabs(cli_of(role), cx)
                                    .into_iter()
                                    .find(|(_, pid, _)| Some(*pid) == session.pid)
                                    .map(|(tab, _, _)| tab)
                            });
                        (tab, tab.and(session.pid))
                    }
                };
                self.relay.jobs[i].session_mut(role).tab = tab;
                let (busy, asking) = tab.map(|t| self.relay_activity(t)).unwrap_or_default();
                let seen = Seen {
                    pid,
                    busy,
                    asking,
                    ..Seen::default()
                };
                probes.push(Probe { job: i, role, seen });
            }
        }
        probes
    }

    fn relay_apply(&mut self, read: Vec<Probe>, window: &mut Window, cx: &mut Context<Self>) {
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
                if let Err(error) = relay::update_shared_job(job) {
                    self.relay.jobs[i].pause(Status::Paused, "relay.note.shared_conflict", error);
                } else {
                    let snapshot = self.relay.jobs[i].clone();
                    self.relay_refresh_shared_cache(&snapshot);
                }
                let job = &self.relay.jobs[i];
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
        for i in 0..self.relay.jobs.len() {
            if self.relay.jobs[i].status != Status::Queued { continue; }
            let root = self.relay.jobs[i].root.clone();
            if let Some(n) = (0..self.relay.jobs.len())
                .find(|&n| n != i && same_dir(&self.relay.jobs[n].root, &root) && self.relay.jobs[n].holds_worktree())
            {
                let other = self.relay.jobs[n].clone();
                if self.relay.jobs[i].wait_behind(&other, &tr(status_key(other.status))) {
                    if let Err(error) = self.relay.jobs[i].save() {
                        eprintln!("cozzle: relay: {error}");
                    }
                    cx.notify();
                }
                continue;
            }
            self.relay_activate(i, window, cx);
        }
    }

    /// Starts a queued job: sessions picked on it, else the last job's here, else the worktree's saved ones,
    /// else an automatic pick or new tabs, as Start does. A choice the user must make pauses it with the reason.
    fn relay_activate(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !crate::policy::current().agent_tab_input() {
            return self.relay_hold(i, "relay.note.policy", String::new(), cx);
        }
        let job = &self.relay.jobs[i];
        let root = job.root.clone();
        let source = self.relay.jobs.iter().take(i).rev().find(|j| same_dir(&j.root, &root));
        let shared = self.relay.shared_root.as_ref().is_some_and(|r| same_dir(r, &root));
        let saved = |name: &str| shared.then(|| self.relay.shared_setup["sessions"][name].as_u64().map(|p| p as u32)).flatten();
        let manual = [(Role::Codex, "codex_pid"), (Role::Claude, "claude_pid")].map(|(role, name)| {
            let tabs = self.relay_agent_tabs(cli_of(role), cx);
            [job.session(role).pid, source.and_then(|j| j.session(role).pid), saved(name)]
                .into_iter()
                .flatten()
                .find_map(|pid| tabs.iter().find(|(_, p, _)| *p == pid).map(|(tab, _, _)| *tab))
        });
        let id = job.id.clone();
        let Some(w) = self.workspaces.iter().position(|ws| same_dir(&ws.root, &root)) else {
            return self.relay_hold(i, "relay.note.gone", String::new(), cx);
        };
        match self.relay_pick(&id, &root, w, manual, cx) {
            Ok((codex, claude, launch, shell)) => {
                let mut job = self.relay.jobs[i].clone();
                if let Err(error) = job.activate(codex, claude) {
                    return self.relay_hold(i, "relay.err.write", error, cx);
                }
                self.relay_launch(w, &mut job, launch, &shell, window, cx);
                if let Err(error) = job.save().and_then(|()| relay::update_shared_job(&job)) {
                    eprintln!("cozzle: relay: {error}");
                }
                self.relay_refresh_shared_cache(&job);
                if shared {
                    (self.relay.codex_tab, self.relay.claude_tab) = (job.codex.tab, job.claude.tab);
                }
                self.relay.jobs[i] = job;
                cx.notify();
            }
            // The picked session is working: wait for it, as a running job does.
            Err(n) if n.key == "relay.err.busy" => {
                if self.relay.jobs[i].note.as_ref() != Some(&n) {
                    self.relay.jobs[i].note = Some(n);
                    cx.notify();
                }
            }
            Err(n) if n.key == "relay.err.choose" => self.relay_hold(i, "relay.note.pick", n.detail, cx),
            Err(n) => self.relay_hold(i, n.key, n.detail, cx),
        }
    }

    /// Pauses a queued job that cannot start until the user acts; Resume starts it then.
    fn relay_hold(&mut self, i: usize, key: &'static str, detail: String, cx: &mut Context<Self>) {
        let job = &mut self.relay.jobs[i];
        job.pause(Status::Paused, key, detail);
        if let Err(error) = job.save().and_then(|()| relay::update_shared_job(job)) {
            eprintln!("cozzle: relay: {error}");
        }
        cx.notify();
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

    /// Checks a session the user picked in an agent card.
    fn relay_check(&self, tab: usize, role: Role, root: &Path, cx: &App) -> Result<Session, relay::Note> {
        let pid = self.relay_pid(tab, cli_of(role), cx).ok_or_else(|| note("relay.err.sessions", ""))?;
        let label = self
            .find_tab(tab)
            .map(|(w, t)| tab_label(&self.workspaces[w].tabs[t], cx).to_string())
            .unwrap_or_default();
        let key = if !self.relay_cwd(tab, cx).is_some_and(|c| same_dir(&c, root)) {
            Some("relay.err.cwd")
        } else if self.relay_activity(tab) != (false, None) {
            Some("relay.err.busy")
        } else if self.relay_in_use(pid, None) {
            Some("relay.err.in_use")
        } else {
            None
        };
        match key {
            Some(key) => Err(note(key, label)),
            None => Ok(Session { tab: Some(tab), pid: Some(pid), title: label }),
        }
    }

    /// The agent sessions of `role` in `root`, for `relay::auto_pick`. Reads hook records and, for Codex,
    /// the processes' open files: a few dozen ms, once per Start.
    fn relay_candidates(&self, role: Role, root: &Path, cx: &App) -> Vec<Candidate> {
        self.relay_agent_tabs(cli_of(role), cx)
            .into_iter()
            .filter(|(tab, _, _)| self.relay_cwd(*tab, cx).is_some_and(|c| same_dir(&c, root)))
            .map(|(tab, pid, _)| {
                let argv: Vec<String> = self
                    .find_tab(tab)
                    .and_then(|(w, t)| self.workspaces[w].tabs[t].terminal.as_ref())
                    .and_then(|term| term.read(cx).foreground().map(|p| p.argv().to_vec()))
                    .unwrap_or_default();
                let (ready, took_turns, resumed) = match role {
                    Role::Claude => {
                        let report = crate::agent_state::read(pid);
                        let resumed = argv.iter().any(|a| {
                            matches!(a.as_str(), "--resume" | "-r" | "--continue" | "-c") || a.starts_with("--resume=")
                        });
                        (report.hooked, report.finished.is_some(), resumed)
                    }
                    Role::Codex => (
                        true,
                        crate::sessions::codex_pid_session(pid).is_some(),
                        argv.iter().any(|a| a == "resume" || a == "fork"),
                    ),
                };
                Candidate {
                    tab,
                    pid,
                    free: ready && self.relay_activity(tab) == (false, None) && !self.relay_in_use(pid, None),
                    fresh: !took_turns && !resumed,
                }
            })
            .collect()
    }

    /// Sessions for job `id` in `root`: `manual` tabs (checked), else an automatic pick; a role with no
    /// free session gets a new tab in workspace `w`, returned to `relay_launch` with the shell to use.
    #[allow(clippy::type_complexity)]
    fn relay_pick(
        &mut self,
        id: &str,
        root: &Path,
        w: usize,
        manual: [Option<usize>; 2],
        cx: &App,
    ) -> Result<(Session, Session, Vec<(Role, Tab, String)>, String), relay::Note> {
        let relay_pids: Vec<u32> =
            self.relay.jobs.iter().flat_map(|j| [j.codex.pid, j.claude.pid]).flatten().collect();
        let mut sessions = Vec::new();
        let mut launch = Vec::new();
        for (role, manual) in [Role::Codex, Role::Claude].into_iter().zip(manual) {
            let pick = match manual {
                Some(tab) => self.relay_check(tab, role, root, cx).map(Some),
                None => match relay::auto_pick(&self.relay_candidates(role, root, cx), &relay_pids) {
                    Pick::One(tab, _) => self.relay_check(tab, role, root, cx).map(Some),
                    Pick::Launch => Ok(None),
                    Pick::Choose => Err(note("relay.err.choose", cli_label(role))),
                },
            };
            match pick? {
                Some(session) => sessions.push(session),
                None => {
                    // The tab exists before the job starts so the job is bound to it from the first save.
                    let tab = Tab::new(TabKind::Shell, root.to_path_buf());
                    let title = format!("{id} {}", cli_label(role));
                    sessions.push(Session { tab: Some(tab.id), pid: None, title: title.clone() });
                    launch.push((role, tab, title));
                }
            }
        }
        let shell = self.settings_for(w).shell.or_else(|| std::env::var("SHELL").ok()).unwrap_or_default();
        if !launch.is_empty() && crate::worktree::prompt_line(CODEX, &shell).is_none() {
            return Err(note("relay.err.launch", tr("worktree.error.shell")));
        }
        let claude = sessions.pop().unwrap_or_default();
        let codex = sessions.pop().unwrap_or_default();
        Ok((codex, claude, launch, shell))
    }

    /// Opens the new session tabs `relay_pick` made; a new Codex session gets the current run as its prompt.
    fn relay_launch(
        &mut self,
        w: usize,
        job: &mut Job,
        launch: Vec<(Role, Tab, String)>,
        shell: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for (role, mut tab, title) in launch {
            let cli = cli_of(role);
            tab.title = Some(title);
            let line = match role {
                Role::Codex => {
                    let text = job.launch(relay::now_ms());
                    // The prompt reaches the agent through the environment, never typed as shell text.
                    tab.env = vec![("COZZLE_PROMPT".to_owned(), text)];
                    crate::worktree::prompt_line(cli, shell).unwrap_or_else(|| cli.to_owned())
                }
                Role::Claude => cli.to_owned(),
            };
            tab.startup = Some(format!("{line}\n"));
            tab.run = Some(line);
            let tab_id = tab.id;
            self.workspaces[w].tabs.push(tab);
            let t = self.workspaces[w].tabs.len() - 1;
            self.make_terminal(w, t, window, cx);
            if role == Role::Codex {
                crate::audit::event(
                    Some(&job.root),
                    "relay.send",
                    serde_json::json!({ "job": job.id, "run": job.run.as_ref().map(|r| r.id.clone()), "target": tab_id }),
                );
            }
        }
        self.sync_split();
    }

    /// Starts or queues a request with the worktree's saved connection.
    fn relay_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let request = self.relay.request.read(cx).value().trim().to_owned();
        if request.is_empty() {
            self.relay.notice = Some(note("relay.err.request", ""));
            return cx.notify();
        }
        let root = self.workspaces.get(self.active_workspace).and_then(|ws| dunce::canonicalize(&ws.root).ok());
        let Some(root) = root.filter(|f| f.is_dir()) else {
            self.relay.notice = Some(note("relay.err.folder", ""));
            return cx.notify();
        };
        if self.relay.shared_root.as_ref() != Some(&root) {
            self.relay_load_shared(&root, window, cx);
        }
        if let Err(error) = self.relay_save_shared(&root, cx) {
            self.relay.notice = Some(note("relay.err.write", error));
            return cx.notify();
        }
        if !crate::policy::current().agent_tab_input() {
            self.relay.notice = Some(note("relay.note.policy", ""));
            return cx.notify();
        }
        let id = relay::next_id(&root);
        let name = relay::task_name(&id);
        if let Some(previous) = self.relay.jobs.iter().rev().find(|j| same_dir(&j.root, &root)
            && matches!(j.status, Status::Running | Status::Paused | Status::Blocked | Status::Queued)) {
            let mut job = Job::new(&id, &name, &request, "", root, previous.codex.clone(), previous.claude.clone(), ["", "", ""],
                self.relay_max(cx));
            job.shared = true;
            if let Err(error) = job.queue_request().and_then(|()| relay::update_shared_job(&job).map_err(|e| note("relay.err.write", e))) {
                self.relay.notice = Some(error);
                return cx.notify();
            }
            self.relay_refresh_shared_cache(&job);
            self.relay.picked = Some((job.root.clone(), job.id.clone()));
            self.relay.jobs.push(job);
            self.relay.request.update(cx, |f, cx| f.set_value(String::new(), window, cx));
            return cx.notify();
        }
        let w = self.active_workspace;
        let (codex, claude, launch, shell) =
            match self.relay_pick(&id, &root, w, [self.relay.codex_tab, self.relay.claude_tab], cx) {
                Ok(picked) => picked,
                Err(n) => {
                    self.relay.notice = Some(n);
                    return cx.notify();
                }
            };
        let max = self.relay_max(cx);
        let mut job = Job::new(
            &id,
            &name,
            &request,
            "",
            root,
            codex,
            claude,
            ["", "", ""],
            max,
        );
        job.shared = true;
        if let Err(n) = job.start() {
            self.relay.notice = Some(n);
            return cx.notify();
        }
        if let Err(error) = relay::update_shared_job(&job) {
            self.relay.notice = Some(note("relay.err.write", error));
            return cx.notify();
        }
        self.relay_refresh_shared_cache(&job);
        self.relay_launch(w, &mut job, launch, &shell, window, cx);
        if let Err(error) = job.save() {
            eprintln!("cozzle: relay: {error}");
        }
        crate::audit::event(
            Some(&job.root),
            "relay.start",
            serde_json::json!({ "job": job.id, "codex": job.codex.tab, "claude": job.claude.tab }),
        );
        self.relay.picked = Some((job.root.clone(), job.id.clone()));
        let (codex_tab, claude_tab) = (job.codex.tab, job.claude.tab);
        self.relay.jobs.push(job);
        self.relay.notice = None;
        self.relay.codex_tab = codex_tab;
        self.relay.claude_tab = claude_tab;
        self.relay.request.update(cx, |f, cx| f.set_value(String::new(), window, cx));
        cx.notify();
    }

    /// Debug builds' `COZZLE_TEST_INPUT` `relay-start`: picks those tabs in the agent cards (none: automatic),
    /// fills the request and presses Start.
    #[cfg(debug_assertions)]
    pub(crate) fn debug_relay_start(
        &mut self,
        codex: Option<usize>,
        claude: Option<usize>,
        request: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(root) = self.workspaces.get(self.active_workspace).map(|ws| ws.root.clone())
            && self.relay.shared_root.as_ref() != Some(&root) {
            self.relay_load_shared(&root, window, cx);
        }
        self.relay.codex_tab = codex;
        self.relay.claude_tab = claude;
        let field = self.relay.request.clone();
        field.update(cx, |f, cx| f.set_value(request.to_owned(), window, cx));
        self.relay_start(window, cx);
        eprintln!("relay-start: {:?} {:?}", self.relay.picked, self.relay.notice);
    }

    /// Debug builds' `COZZLE_TEST_INPUT` `relay-stop`: presses Stop on job `id` of the active workspace.
    #[cfg(debug_assertions)]
    pub(crate) fn debug_relay_stop(&mut self, id: &str, cx: &mut Context<Self>) {
        let root = self.workspaces.get(self.active_workspace).map(|ws| ws.root.clone());
        let i = self.relay.jobs.iter().position(|j| j.id == id && root.as_ref().is_some_and(|r| same_dir(r, &j.root)));
        if let Some(i) = i {
            self.relay_stop(i, cx);
        }
        eprintln!("relay-stop: {id} {:?}", i.map(|i| self.relay.jobs[i].status));
    }

    /// Stops a running, paused or blocked job, which lets a request queued behind it start.
    fn relay_stop(&mut self, i: usize, cx: &mut Context<Self>) {
        self.relay.jobs[i].stop();
        let job = &self.relay.jobs[i];
        if let Err(error) = job.save().and_then(|()| relay::update_shared_job(job)) {
            eprintln!("cozzle: relay: {error}");
        }
        cx.notify();
    }

    fn relay_max(&self, cx: &App) -> u32 {
        rework_limit(self.relay.loop_on, &value(&self.relay.max, cx))
    }

    fn relay_picked(&self) -> Option<usize> {
        let (root, id) = self.relay.picked.as_ref()?;
        self.relay.jobs.iter().position(|j| &j.root == root && &j.id == id)
    }

    /// Deletes a job that is not running: its SHARED.md entry, then its `.ade/<job>` folder to the Trash.
    fn relay_delete(&mut self, i: usize, cx: &mut Context<Self>) {
        let job = self.relay.jobs[i].clone();
        if job.status == Status::Running {
            return;
        }
        let dir = job.dir();
        let result = relay::remove_shared_job(&job.root, &job.id)
            .and_then(|()| if dir.exists() { crate::file_ops::trash(&job.root, &dir) } else { Ok(()) });
        if let Err(error) = result {
            self.relay.notice = Some(note("relay.err.write", error));
            return cx.notify();
        }
        // Keep the cached SHARED.md text current so the next Save is not refused as an outside change.
        if self.relay.shared_root.as_ref().is_some_and(|r| same_dir(r, &job.root))
            && let Ok((raw, config)) = relay::read_shared(&job.root)
            && ["resources", "prompts", "sessions", "max_rework"].into_iter()
                .all(|key| config[key] == self.relay.shared_setup[key])
        {
            self.relay.shared_text = raw;
            self.relay.shared_setup = config;
        }
        crate::audit::event(Some(&job.root), "relay.delete", serde_json::json!({ "job": job.id }));
        self.relay.jobs.remove(i);
        if self.relay.picked.as_ref() == Some(&(job.root.clone(), job.id.clone())) {
            self.relay.picked = None;
        }
        self.relay.notice = None;
        cx.notify();
    }

    /// Resume checks that both sessions are still the same agent processes in the job's folder.
    fn relay_resume(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.relay.jobs[i].requeue() {
            let job = &self.relay.jobs[i];
            if let Err(error) = job.save().and_then(|()| relay::update_shared_job(job)) {
                eprintln!("cozzle: relay: {error}");
            }
            return cx.notify();
        }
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
        let job = job.clone();
        if let Err(error) = job.save().and_then(|()| relay::update_shared_job(&job)) {
            eprintln!("cozzle: relay: {error}");
        }
        self.relay_refresh_shared_cache(&job);
        if job.shared && self.relay.shared_root.as_ref().is_some_and(|r| same_dir(r, &job.root)) {
            match role {
                Role::Codex => self.relay.codex_tab = Some(tab),
                Role::Claude => self.relay.claude_tab = Some(tab),
            }
        }
        cx.notify();
    }

    fn relay_open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = self.open_file(&path, None, false, window, cx) {
            self.relay.notice = Some(note("relay.err.open", error));
        }
        cx.notify();
    }

    /// Shows a session's tab, for example to trust the folder in a session cozzle started.
    fn relay_show(&mut self, tab: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((w, t)) = self.find_tab(tab) {
            self.select_tab(w, t);
            self.focus_active(window, cx);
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
                        let menu_key = key.clone();
                        let running = j.status == Status::Running;
                        chip(SharedString::from(format!("relay-job-{}", j.id)), j.id.clone(), on)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.relay.picked = Some(key.clone());
                                this.relay.notice = None;
                                cx.notify();
                            }))
                            // A running job is stopped first; deleting it mid-turn would orphan the sessions' work.
                            .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                let key = menu_key.clone();
                                let delete = crate::menu::danger(tr("app.files.delete"), move |this: &mut Self, _, cx| {
                                    if let Some(i) = this.relay.jobs.iter().position(|j| (&j.root, &j.id) == (&key.0, &key.1)) {
                                        this.relay_delete(i, cx);
                                    }
                                });
                                this.open_menu(event.position, vec![crate::menu::disabled_if(delete, running)], cx);
                            }))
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

    /// One agent card: its session menu and the fixed prompts of its steps. Agent 1 is the Codex session
    /// (analyze, review), agent 2 the Claude Code session (implement, rework).
    fn relay_agent_card(&self, n: u8, role: Role, steps: [usize; 2], cx: &Context<Self>) -> Div {
        let ui = &self.relay;
        let cli = cli_of(role);
        let picked = match role {
            Role::Codex => ui.codex_tab,
            Role::Claude => ui.claude_tab,
        };
        let tabs = self.relay_agent_tabs(cli, cx);
        let current = picked
            .and_then(|p| tabs.iter().find(|(tab, _, _)| *tab == p))
            .map_or_else(|| tr("relay.auto").to_owned(), |(tab, _, label)| format!("{label} · {tab}"));
        let session = div()
            .id(SharedString::from(format!("relay-session-pick-{cli}")))
            .flex_1()
            .min_w(px(0.))
            .h(px(theme::CONTROL_H))
            .pl(px(8.))
            .pr(px(4.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(theme::RADIUS_CONTROL))
            .bg(theme::control())
            .hover(|b| b.bg(theme::control_hover()))
            .cursor_pointer()
            .text_size(px(theme::TEXT_SMALL))
            .child(div().flex_1().min_w(px(0.)).truncate().child(format!("{} · {current}", cli_label(role))))
            .child(super::icon("chevrons-up-down", 12., theme::text_secondary()))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                // Picking automatic, or a tab, saves with the connection on Save or Start.
                let set = move |this: &mut Self, tab: Option<usize>| match role {
                    Role::Codex => this.relay.codex_tab = tab,
                    Role::Claude => this.relay.claude_tab = tab,
                };
                let mark = |on: bool| if on { "✓" } else { "  " };
                let mut entries = vec![crate::menu::item(
                    format!("{}  {}", mark(picked.is_none()), tr("relay.auto")),
                    move |this: &mut Self, _, cx| { set(this, None); cx.notify(); },
                )];
                entries.extend(this.relay_agent_tabs(cli, cx).into_iter().map(|(tab, _, label)| {
                    crate::menu::item(
                        format!("{}  {label} · {tab}", mark(picked == Some(tab))),
                        move |this: &mut Self, _, cx| { set(this, Some(tab)); cx.notify(); },
                    )
                }));
                this.open_menu(event.position(), entries, cx);
            }));
        let names = ["analyze", "implement", "review", "rework"];
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(10.))
            .rounded(px(theme::RADIUS_CONTROL))
            .border_1()
            .border_color(theme::border())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().flex_shrink_0().child(caption(tr_args("relay.agent", &[("n", &n)]))))
                    .child(session),
            )
            .child(caption(tr("relay.prompts")))
            .children(steps.map(|s| {
                div().flex().flex_col().gap(px(2.)).child(caption(names[s])).child(Input::new(&ui.prompts[s]))
            }))
    }

    fn render_relay_form(&self, cx: &Context<Self>) -> Div {
        let ui = &self.relay;
        // Side by side when the panel has room, as in a wide layout; stacked otherwise.
        let wide = self.inspector_width >= 490.;
        let agents = div()
            .flex()
            .gap(px(6.))
            .items_center()
            .when(!wide, |d| d.flex_col().items_stretch())
            .child(self.relay_agent_card(1, Role::Codex, [0, 2], cx))
            .child(
                div()
                    .flex_shrink_0()
                    .text_center()
                    .text_color(theme::accent())
                    .child(if wide { "→" } else { "↓" }),
            )
            .child(self.relay_agent_card(2, Role::Claude, [1, 3], cx));
        let app = cx.entity().downgrade();
        let repeat = div().flex().justify_center().child(
            Checkbox::new("relay-loop")
                .checked(ui.loop_on)
                .label(format!("↶ {}", tr("relay.loop")))
                .text_size(px(theme::TEXT_SMALL))
                .on_click(move |on, _, cx| {
                    _ = app.update(cx, |this, cx| {
                        this.relay.loop_on = *on;
                        cx.notify();
                    });
                }),
        );
        let shared = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .gap(px(8.))
                    .child(div().text_size(px(theme::TEXT_SMALL)).child(relay::SHARED))
                    .child(
                        chip("relay-refresh-shared", tr("relay.refresh_shared"), false)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(root) = this.workspaces.get(this.active_workspace).map(|ws| ws.root.clone()) {
                                    this.relay_load_shared(&root, window, cx);
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(caption(tr("relay.resources")))
            .child(Textarea::new(&ui.resources));
        let controls = div()
            .flex()
            .flex_wrap()
            .justify_between()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .when(!ui.loop_on, |d| d.opacity(0.5))
                    .child(caption(tr("relay.max")))
                    .child(div().w(px(52.)).child(Input::new(&ui.max).disabled(!ui.loop_on))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(chip("relay-save-shared", tr("relay.save_shared"), false).on_click(cx.listener(
                        |this, _, _, cx| {
                            if let Some(root) = this.workspaces.get(this.active_workspace).map(|ws| ws.root.clone()) {
                                this.relay.notice =
                                    this.relay_save_shared(&root, cx).err().map(|error| note("relay.err.write", error));
                            }
                            cx.notify();
                        },
                    )))
                    .child(
                        chip("relay-start", tr("relay.start"), true)
                            .on_click(cx.listener(|this, _, window, cx| this.relay_start(window, cx))),
                    ),
            );
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(caption(tr("relay.request")))
                    .child(Textarea::new(&ui.request)),
            )
            .child(agents)
            .child(repeat)
            .child(shared)
            .child(controls)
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
        let stoppable = job.holds_worktree();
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
            let line = caption(format!(
                "{}: {} · {}",
                cli_label(role),
                s.title,
                s.tab.map_or("—".to_owned(), |t| t.to_string())
            ));
            match s.tab {
                Some(tab) => div()
                    .id(SharedString::from(format!("relay-session-{}", cli_of(role))))
                    .cursor_pointer()
                    .child(line)
                    .on_click(cx.listener(move |this, _, window, cx| this.relay_show(tab, window, cx)))
                    .into_any_element(),
                None => line.into_any_element(),
            }
        };
        // Who hands to whom now, and the round against the limit.
        let route = job.run.as_ref().map(|run| {
            let (from, to) = match run.step.role() {
                Role::Codex => (Role::Codex, Role::Claude),
                Role::Claude => (Role::Claude, Role::Codex),
            };
            div()
                .flex()
                .justify_between()
                .gap(px(8.))
                .text_size(px(theme::TEXT_SMALL))
                .text_color(theme::accent())
                .child(format!("{} → {}", cli_label(from), cli_label(to)))
                .child(format!("{} / {}", run.round, job.max_rework))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(format!("{} {}", job.id, job.name)))
            .children(route)
            .child(div().text_size(px(12.)).text_color(color).child(state))
            .children(job.run.as_ref().map(|r| caption(r.id.clone())))
            .children(job.note.as_ref().map(|n| {
                div().text_size(px(12.)).text_color(theme::text_secondary()).child(note_text(n))
            }))
            .child(session(Role::Codex))
            .child(session(Role::Claude))
            .when(!job.criteria.is_empty(), |d| {
                d.child(caption(tr("relay.criteria")))
                    .children(job.criteria.lines().map(|c| div().text_size(px(12.)).child(format!("• {c}"))))
            })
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
                    .when(stoppable, |d| {
                        d.child(chip("relay-stop", tr("relay.stop"), false)
                            .on_click(cx.listener(move |this, _, _, cx| this.relay_stop(i, cx))))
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
                d.child(caption(tr("relay.history"))).child(div().flex().flex_wrap().gap(px(4.)).children(
                    job.history.iter().map(|h| {
                        caption(format!(
                            "{} · r{} · {}",
                            h["step"].as_str().unwrap_or_default(),
                            h["round"],
                            h["outcome"].as_str().unwrap_or_default()
                        ))
                        .px(px(6.))
                        .py(px(1.))
                        .rounded(px(3.))
                        .bg(theme::control())
                    }),
                ))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::rework_limit;

    #[test]
    fn loop_off_saves_no_rework() {
        assert_eq!(rework_limit(false, "5"), 0);
        assert_eq!(rework_limit(true, " 5 "), 5);
        assert_eq!(rework_limit(true, "x"), crate::relay::MAX_REWORK);
        assert_eq!(rework_limit(true, "99"), 20);
    }
}
