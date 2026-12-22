//! Opens Files tabs and runs `cozzle ssh ls|get|put` through them, so the user sees and can stop what an
//! agent copies. The tab itself is in `crate::sftp_view`.

use super::approval::{Caller, Decision};
use super::commands::{Answer, Args};
use super::*;
use crate::notify::Target;
use crate::remote::Target as Remote;
use crate::sftp_session::over_ssh;
use crate::sftp_transfer::{Clash, Way, in_git, is_git};
use crate::sftp_view::{FilesEvent, FilesView};
use crate::ssh_auth::{Ask, Route};
use crate::ssh_logins::SshLogin;
use crate::workspace::{SshTab, Tab};
use serde_json::json;

const USAGE: &str = "ssh ls <name> [path] | get <name> <remote path> [folder] [--replace | --keep-both] \
                     | put <name> <file> [remote folder] [--replace | --keep-both]";

/// What an agent asks to do on a server.
#[derive(Clone, Debug, PartialEq)]
enum Task {
    List(String),
    Copy(Way, Clash),
}

/// The server's way to write a path a command gave: what starts in the home folder is relative there.
fn server_path(path: &str) -> String {
    let path = path.strip_prefix("~/").unwrap_or(path).trim_end_matches('/');
    match path {
        "" | "~" => ".".to_owned(),
        path => path.to_owned(),
    }
}

/// `path` from the workspace `root` with every link followed, and whether that is outside the workspace.
/// Never in Git's own folder, whose hooks run, in the workspace or in any other repository.
fn resolve(root: &Path, path: &str) -> Result<(PathBuf, bool), String> {
    let real = dunce::canonicalize(root.join(path)).map_err(|e| format!("{path}: {}", crate::workspace::io_reason(&e)))?;
    let root = dunce::canonicalize(root).map_err(|e| crate::workspace::io_reason(&e))?;
    let is_outside = !real.starts_with(&root);
    let rest = real.strip_prefix(&root).unwrap_or(&real);
    if rest.components().any(|c| is_git(&c.as_os_str().to_string_lossy())) {
        return Err(format!("{path} is in Git's own folder"));
    }
    Ok((real, is_outside))
}

/// `path` from the workspace `root` with every link followed. Never outside the workspace.
fn inside(root: &Path, path: &str) -> Result<PathBuf, String> {
    match resolve(root, path)? {
        (real, false) => Ok(real),
        (_, true) => Err(format!("{path} is outside this workspace")),
    }
}

/// The local folder `ssh get` copies into. It must exist; nothing creates it. A folder outside the workspace
/// must be named by its absolute path, so a `..` or a link in the workspace cannot lead there; the card then
/// says it is outside.
fn download_folder(root: &Path, path: &str) -> Result<PathBuf, String> {
    let wanted = root.join(path);
    match std::fs::metadata(&wanted) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Err(format!("local path {} is not a folder", wanted.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!("local folder {} does not exist; create it first", wanted.display()));
        }
        Err(e) => return Err(format!("local folder {}: {}", wanted.display(), crate::workspace::io_reason(&e))),
    }
    match resolve(root, path)? {
        (_, true) if !Path::new(path).is_absolute() => {
            Err(format!("{path} is outside this workspace; give the folder's absolute path"))
        }
        (real, _) => Ok(real),
    }
}

/// Whether `task` writes outside the workspace `root`. Only `get` can, into a folder the card names.
fn is_outside(root: &Path, task: &Task) -> bool {
    let Task::Copy(Way::Down { to, .. }, _) = task else { return false };
    dunce::canonicalize(root).map_or(true, |root| !to.starts_with(root))
}

/// The user allowed the paths on the card, not where a changed link leads now.
fn check_again(args: &Args, root: &Path, task: &Task) -> Result<(), String> {
    match parse(args, root) {
        Ok(now) if now == *task => Ok(()),
        _ => Err("a folder on the way changed; try again".to_owned()),
    }
}

/// What `ssh ls|get|put` asks for, with the local path as it really is now.
fn parse(args: &Args, root: &Path) -> Result<Task, String> {
    let clash = match (args.has("--replace"), args.has("--keep-both")) {
        (true, true) => return Err("use --replace or --keep-both, not both".into()),
        (true, false) => Clash::Replace,
        (false, true) => Clash::KeepBoth,
        (false, false) => Clash::Fail,
    };
    if args.words.len() > 5 {
        return Err(USAGE.into());
    }
    match (args.word(1), args.word(3), args.word(4)) {
        (Some("ls"), path, None) => Ok(Task::List(server_path(path.unwrap_or_default()))),
        (Some("get"), Some(from), folder) => {
            let from = server_path(from);
            let (dir, name) = match from.rsplit_once('/') {
                Some(("", name)) => ("/", name),
                Some((dir, name)) => (dir, name),
                None => (".", from.as_str()),
            };
            if matches!(name, "" | "." | "..") || in_git(&from) {
                return Err(format!("cannot download {name:?}; name one file or folder"));
            }
            let to = download_folder(root, folder.unwrap_or("."))?;
            let task = Task::Copy(Way::Down { dir: dir.into(), name: name.into(), to }, clash);
            // The user's own files are out there, so a copy from a server only adds to them.
            if clash == Clash::Replace && is_outside(root, &task) {
                return Err("--replace works only inside the workspace; use --keep-both".to_owned());
            }
            Ok(task)
        }
        (Some("put"), Some(from), folder) => {
            let (from, to) = (inside(root, from)?, server_path(folder.unwrap_or_default()));
            if in_git(&to) {
                return Err(format!("{to} is in Git's own folder"));
            }
            Ok(Task::Copy(Way::Up { from, to }, clash))
        }
        _ => Err(USAGE.into()),
    }
}

/// The lines of the card: the server, the way to it, what is copied where, whether that is outside the
/// workspace and what happens to files that are there.
fn card_lines(route: &Route, task: &Task, is_outside: bool) -> Vec<String> {
    let mut lines = vec![route.login.dest()];
    lines.extend(route.through());
    let (way, clash) = match task {
        Task::List(path) => {
            lines.push(path.clone());
            return lines;
        }
        Task::Copy(way, clash) => (way, clash),
    };
    lines.push(match way {
        Way::Down { dir, name, to } => format!("{} → {}", crate::sftp_transfer::join(dir, name), to.display()),
        Way::Up { from, to } => format!("{} → {to}", from.display()),
    });
    if is_outside {
        lines.push(tr("files.ask.outside").to_owned());
    }
    lines.push(
        tr(match clash {
            Clash::Replace => "files.ask.replaces",
            Clash::KeepBoth => "files.ask.keeps_both",
            _ => "files.ask.fails",
        })
        .to_owned(),
    );
    lines
}

fn card_title(task: &Task) -> &'static str {
    match task {
        Task::List(_) => "files.ask.ls",
        Task::Copy(Way::Down { .. }, _) => "files.ask.get",
        Task::Copy(Way::Up { .. }, _) => "files.ask.put",
    }
}

impl CozzleApp {
    /// The user opens the files of a saved login.
    pub(super) fn open_login_files(&mut self, login: &SshLogin, window: &mut Window, cx: &mut Context<Self>) {
        let w = self.active_workspace;
        let id = self.add_files_tab(w, Some(login));
        self.show_files(id, Some(login), window, cx);
    }

    /// The user opens the files of remote workspace `w`.
    fn open_workspace_files(&mut self, w: usize, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.add_files_tab(w, None);
        self.show_files(id, None, window, cx);
    }

    fn show_files(&mut self, id: usize, login: Option<&SshLogin>, window: &mut Window, cx: &mut Context<Self>) {
        crate::ssh_auth::clicked(id, login);
        if let Some((w, t)) = self.find_tab(id) {
            self.select_tab(w, t);
        }
        if let Some(view) = self.files_view(id, window, cx) {
            view.update(cx, |view, cx| view.connect(cx));
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Adds a Files tab for `login`, or for the server of remote workspace `w`, without showing it.
    fn add_files_tab(&mut self, w: usize, login: Option<&SshLogin>) -> usize {
        let ws = &mut self.workspaces[w];
        let mut tab = Tab::new(TabKind::Files, ws.root.clone());
        let name = login.map(|l| l.name.clone()).or(ws.remote.as_ref().map(|r| r.host.clone()));
        tab.title = Some(format!("SFTP {}", name.unwrap_or_default()));
        tab.ssh = login.map(|login| SshTab { sftp: Some(login.clone()), ..Default::default() });
        let id = tab.id;
        ws.tabs.push(tab);
        ws.open = true;
        id
    }

    /// The menu entry for the files of remote workspace `w`.
    pub(super) fn files_entry(&self, w: usize) -> Option<menu::Entry<Self>> {
        let root = self.workspaces.get(w).filter(|ws| ws.remote.is_some())?.root.clone();
        crate::policy::current().remote_workspaces().then(|| {
            menu::item(tr("files.menu"), move |this: &mut Self, window, cx| {
                if let Some(w) = this.ws_index(&root) {
                    this.open_workspace_files(w, window, cx);
                }
            })
        })
    }

    /// Makes the view of the tab in view, such as after a restart. It connects when the user says so.
    pub(super) fn ensure_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.workspaces.get(self.active_workspace).and_then(|ws| ws.tabs.get(self.active_tab)) {
            self.files_view(tab.id, window, cx);
        }
    }

    /// The view of Files tab `id`, made when it is needed first.
    fn files_view(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<FilesView>> {
        let (w, t) = self.find_tab(id)?;
        let tab = &self.workspaces[w].tabs[t];
        if tab.kind != TabKind::Files || tab.files.is_some() {
            return tab.files.clone();
        }
        let login = tab.ssh.as_ref().and_then(|s| s.sftp.clone());
        let target: Remote = login.as_ref().map(SshLogin::target).or(self.workspaces[w].remote.clone())?;
        let first = match target.path.as_str() {
            "~" => String::new(),
            path => server_path(path),
        };
        let dial = Box::new(move || over_ssh(id, target.clone(), login.clone()));
        let view = cx.new(|cx| FilesView::new(id, dial, first, window, cx));
        cx.subscribe(&view, move |this, view, event: &FilesEvent, cx| this.files_event(id, &view, event, cx)).detach();
        self.workspaces[w].tabs[t].files = Some(view.clone());
        Some(view)
    }

    fn files_event(&mut self, id: usize, view: &Entity<FilesView>, event: &FilesEvent, cx: &mut Context<Self>) {
        match event {
            FilesEvent::NeedsCard(route, clicked) => {
                let ask = Ask::Start { route: route.clone(), agent: false, clicked: *clicked, runs: None };
                let decision = self.ask_ssh(&ask, Some(id), || true, cx);
                let (view, route) = (view.downgrade(), route.clone());
                cx.spawn(async move |_, cx| {
                    let is_allowed = decision.await == Decision::Allowed;
                    view.update(cx, |view, cx| {
                        match (view.waits_for_card(), is_allowed) {
                            (true, true) => {
                                crate::ssh_auth::allowed(id, route);
                                view.connect(cx);
                            }
                            (true, false) => view.declined(cx),
                            // Another start went ahead while the card was open.
                            (false, _) => {}
                        }
                    })
                    .ok();
                })
                .detach();
            }
            FilesEvent::Busy(is_busy) => {
                if let Some(tab) = self.tab_mut(id) {
                    tab.busy = *is_busy;
                }
            }
            FilesEvent::NeedsUser(text) => {
                let title = self.alert_source(id, cx);
                self.alert_at(Some(Target::Tab(id)), title, text.clone(), false);
            }
        }
        cx.notify();
    }

    /// Shows in Files tab `id` what its server asks.
    pub(super) fn files_question(
        &mut self,
        id: usize,
        text: &str,
        reply: smol::channel::Sender<zeroize::Zeroizing<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((w, t)) = self.find_tab(id) else { return };
        let Some(view) = self.workspaces[w].tabs[t].files.clone() else { return };
        view.update(cx, |view, cx| view.ask(text, reply, window, cx));
        if (w, t) == (self.active_workspace, self.active_tab) {
            self.focus_active(window, cx);
        }
    }

    /// `cozzle ssh ls|get|put`. Each command asks on a card that shows the login and both paths, then runs
    /// in the login's Files tab.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn files_for_agent(
        &mut self,
        login: SshLogin,
        args: &Args,
        me: Option<(usize, usize)>,
        reply: &crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let Some(at @ (w, _)) = me else {
            return Answer::Now(Err("only from a cozzle terminal tab".into()));
        };
        if !crate::policy::current().remote_workspaces() {
            return Answer::Now(Err(tr("policy.off").into()));
        }
        let root = self.workspaces[w].root.clone();
        if self.workspaces[w].remote.is_some() && args.word(1) != Some("ls") {
            return Answer::Now(Err("not from a folder on a server".into()));
        }
        let task = match parse(args, &root) {
            Ok(task) => task,
            Err(error) => return Answer::Now(Err(error)),
        };
        let (caller, args) = (Caller::now(self.caller_id(Some(at))), args.clone());
        let title = tr_args(card_title(&task), &[
            ("agent", &super::approval::card_text(&self.asker(caller.tab(), cx))),
            ("name", &super::approval::card_text(&login.name)),
        ]);
        let (reply, waits) = (reply.clone(), reply.clone());
        let target = login.target();
        cx.spawn_in(window, async move |this, cx| {
            let route = cx.background_spawn(async move { crate::ssh_auth::find(&target) }).await;
            let Some(route) = route.filter(|r| r.login == login) else {
                reply.try_send(Err(tr("ssh.note.unavailable").into())).ok();
                return;
            };
            let lines = card_lines(&route, &task, is_outside(&root, &task));
            let asked = this.update(cx, |this, cx| {
                // It uses the user's saved SSH login.
                let approval = super::approval::Approval { kind: super::ssh_view::KIND, title, lines, shell: false };
                this.ask_user(approval, caller.tab(), move || !waits.is_closed(), cx)
            });
            let Ok(decision) = asked else { return };
            let decision = decision.await;
            audit(&root, &caller, &login, &task, decision);
            if decision != Decision::Allowed {
                reply.try_send(Err(super::ssh_view::refused(decision))).ok();
                return;
            }
            let failed = this.update_in(cx, |this, window, cx| {
                check_again(&args, &root, &task)?;
                this.start_files_task(route, task, caller.tab(), reply.clone(), window, cx)
            });
            if let Ok(Err(error)) = failed {
                reply.try_send(Err(error)).ok();
            }
        })
        .detach();
        Answer::Later
    }

    /// Runs what the user allowed in the Files tab of the login, which is made if there is none.
    fn start_files_task(
        &mut self,
        route: Route,
        task: Task,
        caller: Option<usize>,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let gone = || tr("ssh.note.unavailable").to_owned();
        if !crate::ssh_logins::load().contains(&route.login) {
            return Err(gone());
        }
        // Not a tab that is connected in another way than the card said.
        let is_for = |tab: &Tab| {
            tab.kind == TabKind::Files
                && tab.ssh.as_ref().is_some_and(|s| s.sftp.as_ref() == Some(&route.login))
                && tab.files.as_ref().is_none_or(|view| view.read(cx).goes(&route))
        };
        let open = self.workspaces.iter().flat_map(|ws| &ws.tabs).find(|t| is_for(t)).map(|t| t.id);
        let at = caller.and_then(|id| self.find_tab(id));
        let id = open.unwrap_or_else(|| {
            let id = self.add_files_tab(at.map_or(self.active_workspace, |(w, _)| w), Some(&route.login));
            if let Some(tab) = self.tab_mut(id) {
                tab.spawned_by = caller;
            }
            self.note_agent(id, at, cx);
            id
        });
        let view = self.files_view(id, window, cx).ok_or_else(gone)?;
        view.update(cx, |view, cx| {
            if view.needs_sign_in() {
                crate::ssh_auth::allowed(id, route.clone());
            }
            match task {
                Task::List(path) => view.list_for(path, reply, Some(route), cx),
                Task::Copy(way, clash) => view.copy_for(way, clash, reply, Some(route), cx),
            }
            view.connect(cx);
        });
        cx.notify();
        Ok(())
    }
}

/// Who asked for what on which server, and what the user said. A path is no secret, and no password ever
/// gets here.
fn audit(root: &Path, caller: &Caller, login: &SshLogin, task: &Task, decision: Decision) {
    let (what, remote, local) = match task {
        Task::List(path) => ("ls", path.clone(), None),
        Task::Copy(Way::Down { dir, name, to }, _) => ("get", crate::sftp_transfer::join(dir, name), Some(to)),
        Task::Copy(Way::Up { from, to }, _) => ("put", to.clone(), Some(from)),
    };
    let clash = match task {
        Task::Copy(_, Clash::Replace) => "replace",
        Task::Copy(_, Clash::KeepBoth) => "keep-both",
        _ => "none",
    };
    let detail = json!({
        "what": what,
        "login": login.name,
        "destination": login.dest(),
        "remote": remote,
        "local": local.map(|p| p.display().to_string()),
        "existing": clash,
        "decision": match decision {
            Decision::Allowed | Decision::AllowedForTab | Decision::AllowedByMode => "allowed_once",
            Decision::Denied => "denied",
            Decision::Unanswered => "unanswered",
        },
    });
    caller.record(Some(root), "ssh.files", detail);
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cozzle-files-tab-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("work/out")).unwrap();
        std::fs::create_dir_all(dir.join("work/.git/hooks")).unwrap();
        std::fs::write(dir.join("work/a.txt"), "a").unwrap();
        std::fs::write(dir.join("secret"), "s").unwrap();
        dunce::canonicalize(dir).unwrap()
    }

    fn task(root: &Path, line: &str) -> Result<Task, String> {
        let words: Vec<String> = line.split(' ').map(str::to_owned).collect();
        parse(&Args::parse(&words), root)
    }

    #[test]
    fn commands_name_one_thing_and_stay_in_the_workspace() {
        let dir = folder("parse");
        let root = dir.join("work");
        let down = |d: &str, name: &str, to: PathBuf| Way::Down { dir: d.into(), name: name.into(), to };
        assert_eq!(task(&root, "ssh ls prod"), Ok(Task::List(".".into())));
        assert_eq!(task(&root, "ssh ls prod ~/logs/"), Ok(Task::List("logs".into())));
        assert_eq!(task(&root, "ssh get prod /etc/motd"), Ok(Task::Copy(down("/etc", "motd", root.clone()), Clash::Fail)));
        let home = Task::Copy(down(".", "a.log", root.join("out")), Clash::Replace);
        assert_eq!(task(&root, "ssh get prod ~/a.log out --replace"), Ok(home));
        let up = Way::Up { from: root.join("a.txt"), to: "/srv".into() };
        assert_eq!(task(&root, "ssh put prod a.txt /srv --keep-both"), Ok(Task::Copy(up, Clash::KeepBoth)));
        for wrong in [
            "ssh get prod",
            "ssh put prod",
            "ssh get prod /",
            "ssh get prod /srv/..",
            "ssh get prod /srv/.git",
            "ssh get prod /srv/.GIT/hooks/x",
            "ssh put prod a.txt /srv/git~1",
            "ssh get prod x ..",
            "ssh get prod x .git/hooks",
            "ssh get prod x none",
            "ssh get prod x a.txt",
            "ssh put prod ../secret",
            "ssh put prod .git/hooks",
            "ssh put prod a.txt --replace --keep-both",
            "ssh ls prod a b",
            "ssh put prod a.txt b c",
        ] {
            assert!(task(&root, wrong).is_err(), "{wrong}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_followed_before_the_card_shows_it() {
        let dir = folder("links");
        let root = dir.join("work");
        std::os::unix::fs::symlink("../secret", root.join("innocent.txt")).unwrap();
        std::os::unix::fs::symlink(".git/hooks", root.join("docs")).unwrap();
        assert!(task(&root, "ssh put prod innocent.txt").is_err());
        assert!(task(&root, "ssh get prod x docs").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_folder_outside_the_workspace_is_named_by_its_absolute_path_and_on_the_card() {
        let dir = folder("outside");
        let root = dir.join("work");
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::create_dir_all(dir.join("other/.git/hooks")).unwrap();
        let down = Way::Down { dir: "/etc".into(), name: "motd".into(), to: elsewhere.clone() };
        let found = task(&root, &format!("ssh get prod /etc/motd {}", elsewhere.display()));
        assert_eq!(found, Ok(Task::Copy(down, Clash::Fail)));
        let found = found.unwrap();
        assert!(is_outside(&root, &found));
        assert!(!is_outside(&root, &task(&root, "ssh get prod x out").unwrap()));
        let login = SshLogin { name: "prod".into(), host: "h".into(), port: 22, user: "me".into(), ..Default::default() };
        let route = crate::ssh_auth::test_route(login, "");
        let to = format!("/etc/motd → {}", elsewhere.display());
        assert_eq!(card_lines(&route, &found, true), ["me@h:22", to.as_str(), tr("files.ask.outside"), tr("files.ask.fails")]);
        for wrong in [
            "ssh get prod x ../elsewhere".to_owned(),
            format!("ssh get prod x {}", dir.join("other/.git/hooks").display()),
            format!("ssh get prod x {} --replace", elsewhere.display()),
            format!("ssh put prod {}", dir.join("secret").display()),
        ] {
            assert!(task(&root, &wrong).is_err(), "{wrong}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_changed_after_the_card_is_refused() {
        let dir = folder("changed");
        let root = dir.join("work");
        let (drop, other) = (dir.join("drop"), dir.join("other"));
        std::fs::create_dir_all(&drop).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let words: Vec<String> = ["ssh", "get", "prod", "x", &drop.display().to_string()].map(str::to_owned).into();
        let args = Args::parse(&words);
        let allowed = parse(&args, &root).unwrap();
        assert_eq!(check_again(&args, &root, &allowed), Ok(()));
        std::fs::remove_dir(&drop).unwrap();
        std::os::unix::fs::symlink(&other, &drop).unwrap();
        assert!(check_again(&args, &root, &allowed).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_missing_local_folder_is_named_as_local() {
        let dir = folder("missing");
        let root = dir.join("work");
        let error = task(&root, "ssh get prod x none").unwrap_err();
        assert!(error.starts_with("local folder ") && error.contains(&root.join("none").display().to_string()), "{error}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_card_says_what_happens_to_existing_files() {
        let login = SshLogin { name: "prod".into(), host: "h".into(), port: 22, user: "me".into(), ..Default::default() };
        let route = crate::ssh_auth::test_route(login, "proxyjump hop\n");
        let way = Way::Up { from: "/w/a".into(), to: "/srv".into() };
        for (clash, key) in [
            (Clash::Replace, "files.ask.replaces"),
            (Clash::KeepBoth, "files.ask.keeps_both"),
            (Clash::Fail, "files.ask.fails"),
        ] {
            let lines = card_lines(&route, &Task::Copy(way.clone(), clash), false);
            assert_eq!(lines, ["me@h:22", "ProxyJump hop", "/w/a → /srv", tr(key)]);
        }
        assert_eq!(card_lines(&route, &Task::List(".".into()), false), ["me@h:22", "ProxyJump hop", "."]);
    }
}

#[cfg(all(test, unix))]
mod ui_tests {
    use gpui_kit::TestAppContext;
    // `gpui_kit::test` is in scope here too; plain `#[test]` inside that macro must stay the built-in one.
    use core::prelude::v1::test;

    use crate::agent_ask::Choice;
    use super::super::test_ui::{self, AppWindow};
    use super::*;

    fn files_tabs(app: &AppWindow, cx: &mut TestAppContext) -> usize {
        app.read(cx, |a, _| a.workspaces[0].tabs.iter().filter(|t| t.kind == TabKind::Files).count())
    }

    /// Nothing listens on the port, so the sign-in fails without a server.
    #[gpui_kit::test]
    fn each_command_needs_its_card_and_runs_in_a_files_tab(cx: &mut TestAppContext) {
        let name = concat!(module_path!(), "::each_command_needs_its_card_and_runs_in_a_files_tab");
        let Some(home) = crate::test_home::isolated(name) else { return };
        let config = home.join("ssh_config");
        std::fs::write(&config, "").unwrap();
        // SAFETY: this child process runs only this test, and no other thread has started yet.
        unsafe { std::env::set_var("COZZLE_SSH_CONFIG", &config) };
        std::fs::create_dir_all(home.join(".config/cozzle")).unwrap();
        let login = json!([{ "name": "prod", "host": "127.0.0.1", "port": 1, "user": "me", "method": "agent" }]);
        std::fs::write(home.join(".config/cozzle/ssh-logins.json"), login.to_string()).unwrap();
        let work = home.join("work");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join("a.txt"), "a").unwrap();
        let app = test_ui::open_app(cx, &[&work]);
        let me = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        assert!(app.command(cx, Some(me), &["ssh", "ls", "other"]).is_err());
        assert!(app.command(cx, Some(me), &["ssh", "put", "prod", "../ssh_config"]).is_err());

        let answer_card = |cx: &mut TestAppContext, args: &[&str], choice: Choice| {
            let answer = app.command_later(cx, Some(me), args);
            test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| !a.asks.is_empty()));
            let detail = app.act(cx, |a, _, cx| {
                let (seq, detail) = (a.asks[0].seq, a.asks[0].ask.detail.clone());
                a.answer_ask(seq, choice, cx);
                detail
            });
            let mut out = None;
            test_ui::wait_until(cx, app.window, |_| {
                out = answer.try_recv().ok();
                out.is_some()
            });
            (detail, out.unwrap())
        };
        let (detail, out) = answer_card(cx, &["ssh", "put", "prod", "a.txt", "/srv", "--replace"], Choice::Deny);
        assert!(out.is_err() && files_tabs(&app, cx) == 0);
        for line in ["me@127.0.0.1:1", "a.txt → /srv", tr("files.ask.replaces")] {
            assert!(detail.contains(line), "{detail}");
        }
        // Allowed: the Files tab of the login opens behind the terminal, and is used again.
        for _ in 0..2 {
            let (_, out) = answer_card(cx, &["ssh", "ls", "prod", "/srv"], Choice::Allow);
            assert!(out.is_err(), "no server");
            assert_eq!(files_tabs(&app, cx), 1);
            assert_eq!(app.read(cx, |a, _| a.active_tab), 0);
        }

        // The user's click needs no card. A question for a tab that does not sign in is dropped.
        app.act(cx, |a, window, cx| {
            let login = crate::ssh_logins::load().remove(0);
            a.open_login_files(&login, window, cx);
        });
        assert_eq!(files_tabs(&app, cx), 2);
        test_ui::wait_until(cx, app.window, |cx| {
            app.read(cx, |a, cx| {
                let tab = &a.workspaces[0].tabs[a.active_tab];
                a.asks.is_empty() && tab.files.as_ref().is_some_and(|f| f.read(cx).needs_sign_in())
            })
        });
        let (reply, answer) = smol::channel::bounded(1);
        app.act(cx, |a, window, cx| {
            let id = a.workspaces[0].tabs[a.active_tab].id;
            a.files_question(id, "Code:", reply, window, cx);
            assert!(a.files_entry(0).is_none(), "only for a folder on a server");
        });
        assert!(answer.is_closed());
    }
}
