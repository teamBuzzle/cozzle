//! Opening saved SSH logins: the remote workspace, the sftp tab, and the cards that ask to trust a host
//! key or to let an agent use a login. What may sign in is decided in `crate::ssh_auth`.

use super::approval::{Approval, Decision, card_text};
use super::commands::{Answer, Args};
use super::*;
use crate::ssh_auth::{Ask, Event, Launch, Route, Start};
use crate::ssh_kind::{self, Kind};
use crate::ssh_logins::{self, Method, SshLogin};
use crate::ssh_logins_view::SshAction;
use crate::workspace::SshTab;
use serde_json::json;

/// Key prefix of these cards.
pub(super) const KIND: &str = "cozzle-ssh:";

type Typed = Option<zeroize::Zeroizing<String>>;

/// What an agent asks to do to the list.
enum Change {
    Add(SshLogin, Typed),
    Edit(SshLogin, SshLogin, Typed),
    Remove(SshLogin),
}

/// `login` with the options of `ssh add` or `ssh edit` applied.
fn from_args(mut login: SshLogin, args: &Args) -> Result<SshLogin, String> {
    let flag = |name: &str| args.flags.get(name).cloned();
    if let Some(port) = flag("--port") {
        login.port = port.parse().map_err(|_| tr("ssh.error.port").to_owned())?;
    }
    if let Some(key) = flag("--key") {
        (login.method, login.key) = (Method::Key, key);
    } else if args.has("--agent-key") {
        login.method = Method::Agent;
    } else if args.has("--password-stdin") && login.method == Method::Agent {
        login.method = Method::Password;
    }
    for (name, field) in [
        ("--name", &mut login.name),
        ("--host", &mut login.host),
        ("--user", &mut login.user),
        ("--jump", &mut login.jump),
    ] {
        if let Some(value) = flag(name) {
            *field = value;
        }
    }
    login.checked()
}

/// A command that gets typed on the server, for the card. Every line is marked, so none can pass for
/// cozzle's own words.
fn typed_lines(command: &str) -> impl Iterator<Item = String> + '_ {
    command.strip_suffix('\n').unwrap_or(command).split('\n').map(|line| format!("$ {line}"))
}

/// Title and lines of a card about a sign-in. `ask_user` escapes the lines.
fn ask_text(ask: &Ask) -> (String, Vec<String>) {
    match ask {
        Ask::HostKey { login, fingerprint } => {
            let body = tr_args("ssh.ask.host_key_body", &[("fingerprint", fingerprint)]);
            let title = tr_args("ssh.ask.host_key", &[("host", &card_text(&login.dest()))]);
            (title, body.lines().map(str::to_owned).collect())
        }
        Ask::Start { route, agent, clicked, runs } => {
            let login = &route.login;
            let mut lines = vec![login.dest()];
            lines.extend(route.through());
            lines.extend(route.changed.then(|| tr("ssh.ask.changed").to_owned()));
            let whys = [
                (route.asked.is_some(), "ssh.ask.alias_body"),
                (!agent && !clicked, "ssh.ask.start_body"),
                (*agent, "ssh.ask.agent_body"),
            ];
            lines.extend(whys.into_iter().filter(|(on, _)| *on).map(|(_, why)| tr(why).to_owned()));
            lines.extend(runs.iter().flat_map(|c| typed_lines(c)));
            let title = if *agent { "ssh.ask.agent" } else { "ssh.ask.start" };
            (tr_args(title, &[("name", &card_text(&login.name))]), lines)
        }
    }
}

/// What an agent's command answers when the card did not allow it.
pub(super) fn refused(decision: Decision) -> String {
    match decision {
        Decision::Unanswered => "the user did not answer",
        _ => "the user declined",
    }
    .to_owned()
}

/// What a change does, for the card: each value of `login`, after the value it replaces.
fn change_lines(old: Option<&SshLogin>, login: &SshLogin) -> Vec<String> {
    let values = |l: &SshLogin| {
        let method = tr(crate::ssh_logins_view::method_label(l.method)).to_owned();
        [
            ("ssh.field.name", l.name.clone()),
            ("ssh.field.host", l.dest()),
            ("ssh.field.method", method),
            ("ssh.field.key", l.key.clone()),
            ("ssh.field.jump_host", l.jump.clone()),
        ]
    };
    let before = old.map(values);
    let shown = |v: &str| if v.is_empty() { "-".to_owned() } else { v.to_owned() };
    let line = |(i, (label, new)): (usize, (&'static str, String))| {
        let was = before.as_ref().map(|b| &b[i].1).filter(|was| **was != new);
        let value = match was {
            Some(was) => format!("{} → {}", shown(was), shown(&new)),
            None if new.is_empty() => return None,
            None => new,
        };
        Some(format!("{}: {value}", tr(label)))
    };
    values(login).into_iter().enumerate().filter_map(line).collect()
}

impl CozzleApp {
    /// Connects the settings panel and the sign-in events to the window.
    pub(super) fn start_ssh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let panel = self.ssh_panel.clone();
        cx.subscribe_in(&panel, window, |this, _, action: &SshAction, window, cx| {
            let login = match action {
                SshAction::Connect(login) => login,
                SshAction::Files(login) => return this.open_login_files(login, window, cx),
            };
            match this.add_ssh_tab(login, false, this.active_workspace) {
                Ok((w, t)) => {
                    crate::ssh_auth::clicked(this.workspaces[w].tabs[t].id, Some(login));
                    this.select_tab(w, t);
                    this.ensure_terminal(window, cx);
                    this.focus_active(window, cx);
                    cx.notify();
                }
                Err(error) => this.alert(&error, String::new(), false),
            }
        })
        .detach();
        let events = crate::ssh_auth::events();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this.update_in(cx, |this, window, cx| this.ssh_event(event, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn ssh_event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Ask { ask, tab, reply } => {
                let waits = reply.clone();
                let decision = self.ask_ssh(&ask, tab, move || !waits.is_closed(), cx);
                cx.spawn(async move |_, _| reply.try_send(decision.await == Decision::Allowed).ok()).detach();
            }
            Event::SignedIn { login, tab, agent } => {
                let root = tab
                    .and_then(|id| self.find_tab(id))
                    .map(|(w, _)| self.workspaces[w].root.clone());
                let detail = json!({ "login": login.name, "destination": login.dest(), "agent": agent });
                crate::audit::event(root.as_deref(), "ssh.sign_in", detail);
            }
            Event::Question { tab, text, reply } => self.files_question(tab, &text, reply, window, cx),
            Event::Warn { login, reason } => {
                self.alert(&reason, format!("{} · {}", login.name, login.dest()), false);
                cx.notify();
            }
        }
    }

    /// A card about a login. The task gives the user's decision; only `Allowed` is a yes.
    pub(super) fn ask_ssh(
        &mut self,
        ask: &Ask,
        tab: Option<usize>,
        wanted: impl Fn() -> bool + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Decision> {
        let (title, lines) = ask_text(ask);
        // Saved SSH logins stay the user's.
        self.ask_user(Approval { kind: KIND, title, lines, shell: false }, tab, wanted, cx)
    }

    /// Adds a tab on the login to workspace `w` without showing it: a terminal, or an `sftp` prompt.
    /// The terminal stays in the workspace the user works in; only in that server's own remote workspace
    /// is it a plain tab of the workspace. Gives the tab's place.
    fn add_ssh_tab(
        &mut self,
        login: &SshLogin,
        sftp: bool,
        w: usize,
    ) -> Result<(usize, usize), String> {
        let ws = self.workspaces.get(w).ok_or_else(|| tr("remote.error.invalid").to_owned())?;
        let is_its_workspace = !sftp && ws.remote.is_some() && login.target().root().is_some_and(|root| root == ws.root);
        let cwd = self.new_tab_dir(w, TabKind::Shell);
        let ws = &mut self.workspaces[w];
        // A remote workspace that was just opened comes with a terminal that has not started.
        let is_unused = |t: &crate::workspace::Tab| {
            t.ssh.is_none() && t.terminal.is_none() && t.pty.is_none() && t.startup.is_none() && t.kind == TabKind::Shell
        };
        let unused = ws.tabs.iter().position(is_unused).filter(|_| is_its_workspace);
        let t = unused.unwrap_or_else(|| {
            ws.tabs.push(crate::workspace::Tab::new(TabKind::Shell, cwd));
            ws.tabs.len() - 1
        });
        ws.open = true;
        if is_its_workspace {
            ws.remote_error = None;
        }
        let tab = &mut ws.tabs[t];
        if sftp {
            tab.title = Some(format!("sftp {}", login.name));
        }
        let (sftp, login) = match (sftp, is_its_workspace) {
            (true, _) => (Some(login.clone()), None),
            (false, false) => (None, Some(login.clone())),
            (false, true) => (None, None),
        };
        tab.ssh = Some(SshTab { sftp, login, ..Default::default() });
        Ok((w, t))
    }

    /// The server's remote workspace for the login (file list, search, Git), opened if needed.
    fn ssh_workspace(&mut self, login: &SshLogin) -> Result<usize, String> {
        let invalid = || tr("remote.error.invalid").to_owned();
        let target = login.target();
        let root = target.root().ok_or_else(invalid)?;
        if let Some(w) = self.ws_index(&root) {
            return Ok(w);
        }
        self.workspaces.push(Workspace::open_remote(target).ok_or_else(invalid)?);
        Ok(self.workspaces.len() - 1)
    }

    /// `cozzle ssh list | open | test | add | edit | remove`. Nothing here answers with a secret. An agent's
    /// changes and starts always ask.
    pub(super) fn ssh_command(
        &mut self,
        args: &Args,
        caller: Option<(usize, usize)>,
        me: Option<(usize, usize)>,
        secret: Option<crate::logins::Secret>,
        reply: &crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let secret = secret.map(|mut s| zeroize::Zeroizing::new(std::mem::take(&mut s.password)));
        let usage = "ssh list | open <name> [--sftp | --remote-workspace] [--focus] | test <name> | add --name N --host H --user U \
                     [--port P] [--jump J] (--password-stdin | --key FILE [--password-stdin] | --agent-key) \
                     | edit <name> [same options] | remove <name> | ls | get | put <name> ...";
        if !crate::policy::current().saved_logins() {
            return Answer::Now(Err(tr("policy.off").into()));
        }
        // The other commands take no words after the name, so it needs no quotes there.
        let has_paths = matches!(args.word(1), Some("ls" | "get" | "put"));
        let name = if has_paths { args.word(2).unwrap_or_default().to_owned() } else { args.rest(2) };
        let find = || {
            let login = ssh_logins::load().into_iter().find(|l| l.name == name);
            login.ok_or_else(|| tr("ssh.error.gone").to_owned())
        };
        // Only the user can unlock the vault, so a sign-in that needs it says so now, not after a card.
        let find_usable = || {
            find().and_then(|login| match login.has_secret() && !crate::logins::unlocked() {
                true => Err(tr("logins.vault.locked").to_owned()),
                false => Ok(login),
            })
        };
        let change = match args.word(1) {
            Some("list") | None => return Answer::Now(Ok(ssh_logins::list_json())),
            Some("open") => match find_usable() {
                Ok(login) => return self.open_ssh_for_agent(login, args, caller, me, reply, window, cx),
                Err(error) => return Answer::Now(Err(error)),
            },
            Some("test") => match find_usable() {
                Ok(login) => return self.test_ssh_for_agent(login, me, reply, cx),
                Err(error) => return Answer::Now(Err(error)),
            },
            Some("ls" | "get" | "put") => match find_usable() {
                Ok(login) => return self.files_for_agent(login, args, me, reply, window, cx),
                Err(error) => return Answer::Now(Err(error)),
            },
            Some("add") if args.word(2).is_none() => from_args(SshLogin { port: 22, ..Default::default() }, args)
                .map(|login| Change::Add(login, secret)),
            Some("edit") => find()
                .and_then(|old| Ok(Change::Edit(old.clone(), from_args(old, args)?, secret))),
            Some("remove") => find().map(Change::Remove),
            _ => Err(usage.to_owned()),
        };
        match change {
            Ok(change) => {
                self.ask_change(change, me, reply.clone(), cx);
                Answer::Later
            }
            Err(error) => Answer::Now(Err(error)),
        }
    }

    fn ask_change(
        &mut self,
        change: Change,
        me: Option<(usize, usize)>,
        reply: crate::ipc::Reply,
        cx: &mut Context<Self>,
    ) {
        let (key, old, login, secret) = match &change {
            Change::Add(login, secret) => ("ssh.ask.add", None, login, secret.is_some()),
            Change::Edit(old, login, secret) => ("ssh.ask.edit", Some(old), login, secret.is_some()),
            Change::Remove(login) => ("ssh.ask.remove", None, login, false),
        };
        let name = old.unwrap_or(login).name.clone();
        let mut lines = change_lines(old, login);
        lines.extend(secret.then(|| tr("ssh.ask.secret").to_owned()));
        let title = tr_args(key, &[("name", &card_text(&name))]);
        let waits = reply.clone();
        let tab = self.caller_id(me);
        let decision = self.ask_user(Approval { kind: KIND, title, lines, shell: false }, tab, move || !waits.is_closed(), cx);
        cx.spawn(async move |this, cx| {
            let decision = decision.await;
            let done = match change {
                _ if decision != Decision::Allowed => Err(refused(decision)),
                Change::Add(login, secret) => {
                    ssh_logins::upsert(None, login, secret).await
                }
                Change::Edit(old, login, secret) => {
                    ssh_logins::upsert(Some(old), login, secret).await
                }
                Change::Remove(login) => ssh_logins::remove(login).await,
            };
            reply.try_send(done.map(|()| json!({ "ok": true }))).ok();
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn open_ssh_for_agent(
        &mut self,
        login: SshLogin,
        args: &Args,
        caller: Option<(usize, usize)>,
        me: Option<(usize, usize)>,
        reply: &crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let (sftp, focus, remote) = (args.has("--sftp"), args.has("--focus"), args.has("--remote-workspace"));
        let (caller, me) = (self.caller_id(caller), self.caller_id(me));
        let allowed = self.route_for_agent(login.clone(), me, reply.clone(), cx);
        let reply = reply.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Some(route) = allowed.await else { return };
            let opened = this.update_in(cx, |this, window, cx| {
                let at = caller.and_then(|id| this.find_tab(id));
                let home = match remote && !sftp {
                    true => this.ssh_workspace(&login)?,
                    false => at.map_or(this.active_workspace, |(w, _)| w),
                };
                let (w, t) = this.add_ssh_tab(&login, sftp, home)?;
                let tab = &mut this.workspaces[w].tabs[t];
                tab.spawned_by = me;
                let id = tab.id;
                crate::ssh_auth::allowed(id, route);
                this.make_terminal(w, t, window, cx);
                this.note_agent(id, at, cx);
                if focus {
                    this.select_tab(w, t);
                    this.focus_active(window, cx);
                }
                cx.notify();
                let mut answer = json!({ "id": id, "kind": "terminal" });
                if !sftp && ssh_kind::known(&login) == Some(Kind::SftpOnly) {
                    answer["note"] = json!(format!(
                        "this server allows only SFTP, so the terminal ends at once; use `cozzle ssh ls|get|put {}`",
                        login.name
                    ));
                }
                Ok(answer)
            });
            reply.try_send(opened.unwrap_or_else(|e| Err(e.to_string()))).ok();
        })
        .detach();
        Answer::Later
    }

    /// Asks whether an agent may use `login`. Gives the way to the server that the card showed, and only that
    /// one is allowed. None: the user did not allow it, and `reply` has the reason.
    fn route_for_agent(
        &mut self,
        login: SshLogin,
        me: Option<usize>,
        reply: crate::ipc::Reply,
        cx: &mut Context<Self>,
    ) -> Task<Option<Route>> {
        let (target, waits) = (login.target(), reply.clone());
        cx.spawn(async move |this, cx| {
            let route = cx.background_spawn(async move { crate::ssh_auth::find(&target) }).await;
            let Some(route) = route.filter(|r| r.login == login) else {
                reply.try_send(Err(tr("ssh.note.unavailable").into())).ok();
                return None;
            };
            let ask = Ask::Start { route: route.clone(), agent: true, clicked: false, runs: None };
            let decision = this.update(cx, |this, cx| this.ask_ssh(&ask, me, move || !waits.is_closed(), cx)).ok()?;
            match decision.await {
                Decision::Allowed => Some(route),
                decision => {
                    reply.try_send(Err(refused(decision))).ok();
                    None
                }
            }
        })
    }

    /// `cozzle ssh test`: signs in once the user allowed it, as Test in Settings does.
    fn test_ssh_for_agent(
        &mut self,
        login: SshLogin,
        me: Option<(usize, usize)>,
        reply: &crate::ipc::Reply,
        cx: &mut Context<Self>,
    ) -> Answer {
        let allowed = self.route_for_agent(login, self.caller_id(me), reply.clone(), cx);
        let reply = reply.clone();
        cx.spawn(async move |this, cx| {
            let Some(route) = allowed.await else { return };
            let found = cx.background_spawn(async move { crate::ssh_auth::test_allowed(&route, true) }).await;
            let answer = found.map(|tested| {
                let mut answer = json!({ "ok": true, "access": tested.kind.map(Kind::id) });
                if let Some(warning) = tested.warning {
                    answer["warning"] = json!(warning);
                }
                answer
            });
            let why = |error: String| if error.is_empty() { tr("remote.error.connect").to_owned() } else { error };
            reply.try_send(answer.map_err(why)).ok();
            this.update(cx, |this, cx| this.ssh_panel.update(cx, |_, cx| cx.notify())).ok();
        })
        .detach();
        Answer::Later
    }

    /// The terminal that the user opened on `route` ended at once. If the server allows only SFTP, says so and
    /// offers its files. Signs in to find out, as the user's click on Connect just did.
    pub(super) fn look_into_closed_ssh(&mut self, route: Route, cx: &mut Context<Self>) {
        let login = route.login.clone();
        let known = ssh_kind::known(&login).filter(|kind| *kind == Kind::SftpOnly);
        cx.spawn(async move |this, cx| {
            let kind = match known {
                Some(kind) => Some(kind),
                None => {
                    let found = cx.background_spawn(async move { crate::ssh_auth::test_allowed(&route, false) });
                    found.await.ok().and_then(|tested| tested.kind)
                }
            };
            this.update(cx, |this, cx| {
                if kind == Some(Kind::SftpOnly) {
                    this.offer_server_files(&login);
                }
                this.ssh_panel.update(cx, |_, cx| cx.notify());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn offer_server_files(&mut self, login: &SshLogin) {
        let title = tr_args("ssh.sftp_only", &[("name", &login.name)]);
        let files = crate::notify::Target::ServerFiles(login.dest());
        self.alert_at(Some(files), title, tr("ssh.sftp_only_open"), false);
    }

    /// The user clicked the notice of `offer_server_files`.
    pub(super) fn open_server_files(&mut self, dest: &str, window: &mut Window, cx: &mut Context<Self>) {
        match ssh_logins::load().into_iter().find(|login| login.dest() == dest) {
            Some(login) => self.open_login_files(&login, window, cx),
            None => self.alert(tr("ssh.error.gone"), String::new(), false),
        }
    }

    /// The program of tab `t` if it signs in over SSH; `Some(None)` for a local shell. None when the tab
    /// must not start yet: the policy forbids it, `ssh_auth::start` still decides in the background (then
    /// `ssh_started` starts it), a card asks, or the user said no.
    pub(super) fn ssh_launch(
        &mut self,
        w: usize,
        t: usize,
        persistent: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Option<Launch>> {
        let remote = self.workspaces[w].remote.clone();
        let tab = &mut self.workspaces[w].tabs[t];
        let sftp = tab.ssh.as_ref().and_then(|s| s.sftp.clone());
        let own = tab.ssh.as_ref().and_then(|s| s.own_login()).map(SshLogin::target);
        let is_plain_remote = own.is_none();
        let Some(target) = own.or(remote) else {
            return Some(None);
        };
        if let Some(launch) = tab.ssh.as_mut().and_then(|s| s.ready.take()) {
            return Some(Some(launch));
        }
        if tab.ssh.as_ref().is_some_and(|s| s.starting || s.asking || s.declined) {
            return None;
        }
        if !crate::policy::current().remote_workspaces() {
            // A tab on its own login may be in a local workspace; it shows the reason itself.
            if is_plain_remote {
                self.workspaces[w].remote_error = Some(tr("policy.off").to_owned());
            }
            return None;
        }
        tab.ssh.get_or_insert_default().starting = true;
        let (id, pty, runs) = (tab.id, tab.pty.filter(|_| persistent), tab.startup.clone());
        cx.spawn_in(window, async move |this, cx| {
            let focus = this.update_in(cx, |_, window, cx| window.focused(cx)).ok().flatten();
            let started = cx.background_spawn(async move {
                // A terminal that outlived an app restart is joined. If it is gone, this is a new start.
                let joined = pty.is_some_and(crate::pty_client::alive);
                (joined, crate::ssh_auth::start(id, &target, sftp.as_ref(), joined))
            });
            let (joined, start) = started.await;
            this.update_in(cx, |this, window, cx| {
                // The user may have gone on to type elsewhere.
                let focus = window.focused(cx) == focus;
                this.ssh_started(id, runs, joined, start, focus, window, cx);
            })
            .ok();
        })
        .detach();
        None
    }

    /// `ssh_auth::start` decided about tab `id`, whose waiting command was `runs` then.
    #[allow(clippy::too_many_arguments)]
    fn ssh_started(
        &mut self,
        id: usize,
        runs: Option<String>,
        joined: bool,
        start: Start,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((w, t)) = self.find_tab(id) else {
            return;
        };
        cx.notify();
        let shown = (w, t) == (self.active_workspace, self.active_tab);
        let tab = &mut self.workspaces[w].tabs[t];
        if !joined {
            tab.pty = None;
        }
        let same = tab.startup == runs;
        let state = tab.ssh.get_or_insert_default();
        state.starting = false;
        match start {
            // The next frame says so.
            Start::Off => return,
            Start::Ask(route, clicked) => {
                state.asking = true;
                let ask = Ask::Start { route, agent: false, clicked, runs: tab.startup.clone() };
                return self.ask_start(id, ask, window, cx);
            }
            // With another command waiting than the one it was decided for, it is decided again.
            Start::Go(launch) => state.ready = same.then_some(launch),
        }
        if shown && focus {
            self.ensure_terminal(window, cx);
        } else {
            self.make_terminal(w, t, window, cx);
        }
        // A plain remote terminal keeps no state of its own.
        let tab = &mut self.workspaces[w].tabs[t];
        if tab.terminal.is_some() && tab.ssh.as_ref().is_some_and(|s| s.own_login().is_none()) {
            tab.ssh = None;
        }
    }

    /// In place of the terminal of an SSH tab that did not start: why, and Retry.
    pub(super) fn render_ssh_waiting(&self, tab: &crate::workspace::Tab, cx: &Context<Self>) -> Option<AnyElement> {
        let state = tab.ssh.as_ref()?;
        let text = match state {
            SshTab { starting: true, .. } => "debug.state.starting",
            SshTab { asking: true, .. } => "ssh.note.asking",
            SshTab { declined: true, .. } => "ssh.note.declined",
            _ if !crate::policy::current().remote_workspaces() => "policy.off",
            _ => return None,
        };
        let id = tab.id;
        let retry = crate::logins_view::chip("ssh-retry", tr("remote.retry"))
            .text_color(theme::text())
            .on_click(cx.listener(move |this, _, window, cx| this.retry_ssh(id, window, cx)));
        Some(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .text_color(theme::text_muted())
                .child(tr(text))
                .children(state.declined.then_some(retry))
                .into_any_element(),
        )
    }

    /// Retry in a tab whose start the user declined.
    fn retry_ssh(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((w, t)) = self.find_tab(id) else {
            return;
        };
        let tab = &mut self.workspaces[w].tabs[t];
        let Some(state) = tab.ssh.as_mut().filter(|s| s.declined) else {
            return;
        };
        state.declined = false;
        // An agent may type into a tab it made, and a waiting command may be an agent's: ask again.
        if tab.startup.is_none() && tab.spawned_by.is_none() {
            crate::ssh_auth::clicked(id, state.own_login());
        }
        self.make_terminal(w, t, window, cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Asks whether tab `id` may sign in this once.
    fn ask_start(&mut self, id: usize, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let Ask::Start { route, runs, .. } = ask.clone() else { return };
        let decision = self.ask_ssh(&ask, Some(id), || true, cx);
        cx.spawn_in(window, async move |this, cx| {
            let shown = (decision.await == Decision::Allowed).then_some((route, runs));
            this.update_in(cx, |this, window, cx| {
                if this.ssh_answered(id, shown, cx)
                    && let Some((w, t)) = this.find_tab(id)
                {
                    this.make_terminal(w, t, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The card of a tab that waits to start ended. `shown`: the route and command on it, if the user
    /// allowed them. Says whether to start the tab now.
    fn ssh_answered(&mut self, id: usize, shown: Option<(Route, Option<String>)>, cx: &mut Context<Self>) -> bool {
        let Some((w, t)) = self.find_tab(id) else {
            return false;
        };
        // A click on the tab while the card was open does not count for a later start.
        crate::ssh_auth::revoke(id);
        let tab = &mut self.workspaces[w].tabs[t];
        if let Some(state) = &mut tab.ssh {
            (state.asking, state.declined) = (false, shown.is_none());
        }
        cx.notify();
        let Some((route, runs)) = shown else {
            return false;
        };
        // Only what the card showed may start. With another command waiting, or another route by now, the start
        // asks again.
        match tab.startup == runs {
            true => crate::ssh_auth::allowed(id, route),
            false => crate::ssh_auth::outdated(id, route),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{SshLogin, card_text, change_lines, tr, typed_lines};

    #[test]
    fn the_card_gets_the_exact_command() {
        for run in ["ls", "a\n\nb \u{1b}[8m\r\u{202e}x", " x \n", ""] {
            // As `tab new --run` stores it.
            let lines: Vec<String> = typed_lines(&format!("{run}\n")).collect();
            let shown: Vec<&str> = lines.iter().map(|l| l.strip_prefix("$ ").unwrap()).collect();
            assert_eq!(shown.join("\n").as_bytes(), run.as_bytes());
        }
    }

    /// What `ask_user` draws: each typed line is one marked card line, and what cannot be seen is spelled out.
    #[test]
    fn the_card_hides_nothing_of_the_command() {
        let card = |run: &str| typed_lines(run).map(|l| card_text(&l)).collect::<Vec<_>>();
        assert_eq!(card("cd /srv && ls -la 'a b'\n"), ["$ cd /srv && ls -la 'a b'"]);
        assert_eq!(card("ls\n\nrm -rf x\n"), ["$ ls", "$ ", "$ rm -rf x"]);
        assert_eq!(card("ls\r\u{202e}x\u{200b}\u{2028}y"), [r"$ ls\u{d}\u{202e}x\u{200b}\u{2028}y"]);
        assert!(card("ls\u{1b}[8m rm")[0].starts_with(r"$ ls\u{1b}[8m"));
    }

    #[test]
    fn the_card_shows_what_an_edit_replaces() {
        let login = |name: &str, host: &str, jump: &str| SshLogin {
            name: name.into(), host: host.into(), port: 22, user: "me".into(), jump: jump.into(), ..Default::default()
        };
        let (old, new) = (login("junk", "prod", "hop"), login("junk", "other", ""));
        let lines = |values: [&str; 4]| -> Vec<String> {
            let labels = ["ssh.field.name", "ssh.field.host", "ssh.field.method", "ssh.field.jump_host"];
            labels.iter().zip(values).map(|(l, v)| format!("{}: {v}", tr(l))).collect()
        };
        let password = tr("logins.field.password");
        assert_eq!(change_lines(Some(&old), &new), lines(["junk", "me@prod:22 → me@other:22", password, "hop → -"]));
        assert_eq!(change_lines(None, &old), lines(["junk", "me@prod:22", password, "hop"]));
    }
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;

    use super::super::test_ui;
    use super::{Ask, SshLogin, card_text, tr};
    use crate::ssh_auth::{granted, test_route};

    /// Nobody can unlock the vault for an agent: a command whose sign-in needs it fails before any card,
    /// instead of waiting for one and then signing in without the saved secret.
    #[gpui_kit::test]
    fn a_locked_vault_fails_at_once(cx: &mut TestAppContext) {
        let name = concat!(module_path!(), "::a_locked_vault_fails_at_once");
        let Some(home) = crate::test_home::isolated(name) else { return };
        std::fs::create_dir_all(home.join(".config/cozzle")).unwrap();
        let login = serde_json::json!([{ "name": "prod", "host": "127.0.0.1", "port": 2222, "user": "me", "method": "password" }]);
        std::fs::write(home.join(".config/cozzle/ssh-logins.json"), login.to_string()).unwrap();
        let work = home.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let app = test_ui::open_app(cx, &[&work]);
        let me = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        crate::logins::fake_store::LOCKED.set(true);
        for args in [&["ssh", "open", "prod"][..], &["ssh", "open", "prod", "--sftp"], &["ssh", "ls", "prod"], &["ssh", "get", "prod", "a"]] {
            assert_eq!(app.command(cx, Some(me), args), Err(tr("logins.vault.locked").to_owned()), "{args:?}");
        }
        assert!(app.read(cx, |a, _| a.asks.is_empty()), "no card");
    }

    #[gpui_kit::test]
    fn allow_counts_only_for_the_route_and_command_on_the_card(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("ssh-card");
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.act(cx, |a, _, cx| {
            let login = SshLogin { name: "n\nAllow".into(), host: "h".into(), port: 22, user: "me".into(), ..Default::default() };
            let route = test_route(login, "proxycommand nc\u{202e} x\n");
            let runs = Some("ls\nrm -rf 'a\u{200b}'\n".to_owned());
            let id = a.workspaces[0].tabs[0].id;
            let ask = Ask::Start { route: route.clone(), agent: true, clicked: false, runs: runs.clone() };
            let task = a.ask_ssh(&ask, Some(id), || true, cx);
            let shown = &a.asks[0].ask;
            assert!(shown.tool.contains(r"n\u{a}Allow") && !shown.tool.contains('\n'));
            let why = card_text(tr("ssh.ask.agent_body"));
            let lines = ["me@h:22", r"ProxyCommand nc\u{202e} x", &why, "$ ls", r"$ rm -rf 'a\u{200b}'"];
            assert_eq!(shown.detail, lines.join("\n"));
            drop(task);

            a.workspaces[0].tabs[0].startup = runs.clone();
            assert!(a.ssh_answered(id, Some((route.clone(), runs.clone())), cx));
            assert!(granted(id, &route) && !granted(id, &route), "one start");
            a.workspaces[0].tabs[0].startup = Some("rm -rf b\n".into());
            assert!(a.ssh_answered(id, Some((route.clone(), runs)), cx), "starts, and so asks again");
            assert!(!granted(id, &route), "the card showed another command");
            assert!(!a.ssh_answered(id, None, cx));
            assert!(!granted(id, &route));
        });
    }
}

#[cfg(test)]
mod connect_tests {
    use gpui_kit::TestAppContext;

    use super::super::test_ui;
    use super::SshLogin;

    #[gpui_kit::test]
    fn connect_opens_the_terminal_in_the_current_workspace(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("ssh-connect-here");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let login = SshLogin { name: "box".into(), host: "box.test".into(), user: "me".into(), port: 22, ..Default::default() };
        let (before, w, tabs) = app.read(cx, |a, _| (a.workspaces.len(), a.active_workspace, a.workspaces[a.active_workspace].tabs.len()));
        let opened = app.act(cx, {
            let login = login.clone();
            move |a, _, _| a.add_ssh_tab(&login, false, w)
        });
        assert_eq!(opened, Ok((w, tabs)), "a new tab at the end of the current workspace");
        app.read(cx, |a, _| {
            assert_eq!(a.workspaces.len(), before, "no workspace was added");
            let tab = &a.workspaces[w].tabs[tabs];
            let ssh = tab.ssh.as_ref().expect("an SSH tab");
            assert_eq!((ssh.login.as_ref(), ssh.sftp.as_ref()), (Some(&login), None));
            // The server's folder reports (OSC 7) must not become the tab's local folder.
            assert!(tab.shows_server(false), "a login tab in a local workspace shows the server");
            assert!(!a.workspaces[w].tabs[0].shows_server(false), "a local shell does not");
        });
    }
}

#[cfg(all(test, unix))]
mod access_tests {
    use gpui_kit::TestAppContext;

    use super::super::test_ui::{self, AppWindow};
    use super::{Kind, SshLogin, TabKind, ssh_kind, ssh_logins, tr};
    use crate::agent_ask::Choice;
    use crate::notify::Target;

    /// An app with one saved login. Nothing listens on its port, so no sign-in works.
    fn app_with_login(cx: &mut TestAppContext, test: &str) -> Option<(AppWindow, SshLogin)> {
        let home = crate::test_home::isolated(test)?;
        let config = home.join("ssh_config");
        std::fs::write(&config, "").unwrap();
        // SAFETY: this child process runs only this test, and no other thread has started yet.
        unsafe { std::env::set_var("COZZLE_SSH_CONFIG", &config) };
        std::fs::create_dir_all(home.join(".config/cozzle")).unwrap();
        let login = serde_json::json!([{ "name": "prod", "host": "127.0.0.1", "port": 1, "user": "me", "method": "agent" }]);
        std::fs::write(home.join(".config/cozzle/ssh-logins.json"), login.to_string()).unwrap();
        let work = home.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let app = test_ui::open_app(cx, &[&work]);
        Some((app, ssh_logins::load().remove(0)))
    }

    fn answered(app: &AppWindow, cx: &mut TestAppContext, args: &[&str], choice: Choice) -> Result<serde_json::Value, String> {
        let me = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let answer = app.command_later(cx, Some(me), args);
        test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| !a.asks.is_empty()));
        app.act(cx, |a, _, cx| {
            let seq = a.asks[0].seq;
            a.answer_ask(seq, choice, cx);
        });
        let mut out = None;
        test_ui::wait_until(cx, app.window, |_| {
            out = answer.try_recv().ok();
            out.is_some()
        });
        out.unwrap()
    }

    #[gpui_kit::test]
    fn an_agent_hears_what_a_server_allows_and_signs_in_only_when_allowed(cx: &mut TestAppContext) {
        let name = concat!(module_path!(), "::an_agent_hears_what_a_server_allows_and_signs_in_only_when_allowed");
        let Some((app, login)) = app_with_login(cx, name) else { return };
        let declined = answered(&app, cx, &["ssh", "test", "prod"], Choice::Deny);
        assert_eq!(declined, Err("the user declined".to_owned()));
        let tested = answered(&app, cx, &["ssh", "test", "prod"], Choice::Allow);
        assert!(tested.as_ref().is_err_and(|why| why.contains("127.0.0.1")), "ssh's own reason: {tested:?}");
        assert!(app.command(cx, None, &["ssh", "test", "other"]).is_err());

        let access = |cx: &mut TestAppContext| app.command(cx, None, &["ssh", "list"]).unwrap()[0]["access"].clone();
        assert!(access(cx).is_null(), "nothing is known yet");
        ssh_kind::note(&login, Some(Kind::SftpOnly));
        assert_eq!(access(cx), "sftp-only");
        // It opens all the same.
        let opened = answered(&app, cx, &["ssh", "open", "prod"], Choice::Allow).unwrap();
        assert!(opened["id"].is_u64() && opened["note"].as_str().is_some_and(|n| n.contains("cozzle ssh ls|get|put prod")));
    }

    #[gpui_kit::test]
    fn a_server_that_allows_only_sftp_offers_its_files(cx: &mut TestAppContext) {
        let name = concat!(module_path!(), "::a_server_that_allows_only_sftp_offers_its_files");
        let Some((app, login)) = app_with_login(cx, name) else { return };
        let files = |cx: &mut TestAppContext| {
            app.read(cx, |a, _| a.workspaces[0].tabs.iter().filter(|t| t.kind == TabKind::Files).count())
        };
        ssh_kind::note(&login, Some(Kind::SftpOnly));
        let route = crate::ssh_auth::test_route(login.clone(), "");
        app.act(cx, |a, _, cx| a.look_into_closed_ssh(route, cx));
        let target = Target::ServerFiles(login.dest());
        test_ui::wait_until(cx, app.window, |cx| {
            app.read(cx, |a, _| a.alerts.iter().any(|al| al.target.as_ref() == Some(&target) && al.title.contains("prod")))
        });
        assert_eq!(files(cx), 0, "only offered");
        app.act(cx, |a, window, cx| a.go_to(&target, window, cx));
        assert_eq!(files(cx), 1);
        assert!(app.read(cx, |a, _| a.asks.is_empty()), "the user's click needs no card");
        // The login went meanwhile.
        app.act(cx, |a, window, cx| a.go_to(&Target::ServerFiles("me@gone.test:22".into()), window, cx));
        assert_eq!(files(cx), 1);
        assert!(app.read(cx, |a, _| a.alerts.iter().any(|al| al.title == tr("ssh.error.gone"))));
    }
}
