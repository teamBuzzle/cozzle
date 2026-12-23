//! `cozzle files` and `cozzle notifications`: the file tree's menu and the Notifications panel.

use std::path::{Component, Path};

use serde_json::json;

use super::approval::Caller;
use super::commands::{Answer, Args};
use super::*;
use crate::file_ops;

const FILES: &str = "files new <path> [--folder] | rename <path> <name> | copy|move <path> <folder> | trash|reveal <path> | replace <text> <new>";

/// A path the command gave, from the workspace root. Never outside it, through a link either.
pub(super) fn inside(root: &Path, path: &str) -> Result<PathBuf, String> {
    let path = Path::new(path);
    let full = root.join(path);
    if path.components().any(|c| c == Component::ParentDir) {
        return Err(tr("app.files.outside").into());
    }
    file_ops::check(root, &full)?;
    Ok(full)
}

/// Like `inside`, for a folder that may be the workspace itself.
fn folder(root: &Path, path: &str) -> Result<PathBuf, String> {
    let full = if matches!(path, "" | "." | "./") { root.to_path_buf() } else { inside(root, path)? };
    let real = (dunce::canonicalize(root), dunce::canonicalize(&full));
    match real {
        (Ok(root), Ok(real)) if real.starts_with(&root) && real.is_dir() => Ok(full),
        _ => Err(format!("no folder {path} in this workspace")),
    }
}

impl CozzleApp {
    /// The file tree's menu. `me` is the tab the caller proved to be; only its workspace changes.
    pub(super) fn files_command(
        &mut self,
        args: &Args,
        me: Option<(usize, usize)>,
        reply: &crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let Some((w, t)) = me else {
            return Answer::Now(Err(super::cli_access::NO_TAB.into()));
        };
        let root = self.workspaces[w].root.clone();
        if self.workspaces[w].remote.is_some() {
            return Answer::Now(Err("not for a folder on a server".into()));
        }
        if args.word(1) == Some("replace") {
            return self.replace_command(args, (w, t), reply.clone(), window, cx);
        }
        let path = match args.word(2).map(|p| inside(&root, p)) {
            Some(Ok(path)) => path,
            Some(Err(error)) => return Answer::Now(Err(error)),
            None => return Answer::Now(Err(FILES.into())),
        };
        let verb = args.word(1).unwrap_or_default();
        let last = match verb {
            "new" | "trash" | "reveal" => 2,
            _ => 3,
        };
        if args.words.len() != last + 1 || args.flags.keys().any(|f| f != "--folder" || verb != "new") {
            return Answer::Now(Err(FILES.into()));
        }
        let name = args.word(3).map(str::to_owned);
        let dir = match (verb, &name) {
            ("new" | "trash" | "reveal", None) => None,
            ("rename", Some(name)) => match file_ops::validate_name(name) {
                Ok(_) => None,
                Err(error) => return Answer::Now(Err(error)),
            },
            ("copy" | "move", Some(dir)) => match folder(&root, dir) {
                Ok(dir) => Some(dir),
                Err(error) => return Answer::Now(Err(error)),
            },
            _ => return Answer::Now(Err(FILES.into())),
        };
        // The file itself and where it ends up, for the card.
        let places = {
            let (root, path, dir, name) = (root.clone(), path.clone(), dir.clone(), name.clone());
            move || -> Result<(PathBuf, Option<PathBuf>), String> {
                let to = match (&dir, &name) {
                    // Through the folder, which may itself be a link.
                    (Some(dir), _) => Some(dir.join(path.file_name().unwrap_or_default())),
                    (None, Some(name)) => Some(path.with_file_name(name.trim())),
                    _ => None,
                };
                Ok((file_ops::real_place(&root, &path)?, to.map(|to| file_ops::real_place(&root, &to)).transpose()?))
            }
        };
        // Followed once: the card shows these two, and the action gets them.
        let (from, to) = match places() {
            Ok(found) => found,
            Err(error) => return Answer::Now(Err(error)),
        };
        let are_same = {
            let shown = Ok((from.clone(), to.clone()));
            move || if places() == shown { Ok(()) } else { Err("a folder on the way changed; try again".to_owned()) }
        };
        let is_new = verb == "new";
        // A link counts itself, also one that leads nowhere.
        let fits = {
            let path = path.clone();
            // `paste` would take another name than the card shows. A move to where it is does nothing.
            let target = to.clone().filter(|to| verb == "copy" || verb == "move" && *to != from);
            move || match std::fs::symlink_metadata(&path) {
                _ if target.as_ref().is_some_and(|to| std::fs::symlink_metadata(to).is_ok()) => {
                    Err(format!("already there: {}", target.as_deref().unwrap_or(&path).display()))
                }
                Ok(_) if is_new => Err(format!("already there: {}", path.display())),
                Err(e) if !is_new || e.kind() != std::io::ErrorKind::NotFound => {
                    Err(format!("no file {}: {e}", path.display()))
                }
                _ => Ok(()),
            }
        };
        if let Err(error) = fits() {
            return Answer::Now(Err(error));
        }
        if verb == "reveal" {
            cx.reveal_path(&path);
            return Answer::Now(Ok(json!({ "path": path })));
        }
        let caller = Caller::now(self.caller_id(me));
        let title = tr_args("app.ask.card_action", &[("agent", &self.asker(caller.tab(), cx))]);
        let what = format!("files {verb}");
        let is_folder = args.has("--folder");
        let shown = if is_folder { format!("{what} --folder") } else { what.clone() };
        // The same file or folder, with the same content, by the time the user answers.
        let look = {
            let (from, are_same) = (from.clone(), are_same.clone());
            let to = to.as_ref().map(|to| format!("→ {}", to.display()));
            let lines: Vec<String> = [shown, from.display().to_string()].into_iter().chain(to).collect();
            move || {
                fits()?;
                are_same()?;
                Ok((lines.clone(), if is_new { Vec::new() } else { file_ops::digest(&from, None)? }))
            }
        };
        let verb = verb.to_owned();
        self.ask_about(what, title, caller, reply.clone(), window, cx, look, move |this, seen, reply, window, cx| {
            if verb == "trash" {
                let (what, seen, reply) = (from.clone(), seen.to_vec(), reply.clone());
                let is_what_was_shown = move || {
                    are_same()?;
                    let is_same = file_ops::digest(&what, None)? == seen;
                    is_same.then_some(()).ok_or_else(|| file_ops::CHANGED.to_owned())
                };
                let done = this.trash_file(&root, &from, is_what_was_shown, cx);
                cx.spawn(async move |_, _| {
                    reply.try_send(done.await.map(|()| json!({ "trashed": from }))).ok();
                })
                .detach();
                return Answer::Later;
            }
            if let Some(gone) = to.iter().chain([&from]).find(|path| this.is_trashing(path)) {
                return Answer::Now(Err(already_trashing(gone)));
            }
            if let Err(error) = are_same() {
                return Answer::Now(Err(error));
            }
            if verb == "copy"
                && let Some(to) = to
            {
                let (at, seen, reply) = (to.clone(), seen.to_vec(), reply.clone());
                let copied = cx.background_spawn(async move { file_ops::copy_only(&from, &at, &seen) });
                cx.spawn(async move |this, cx| {
                    let done = copied.await;
                    this.update(cx, |this, cx| this.after_file_change(&root, Ok(()), cx)).ok();
                    reply.try_send(done.map(|()| json!({ "path": to }))).ok();
                })
                .detach();
                return Answer::Later;
            }
            let real = dunce::canonicalize(&from).ok();
            let done = match to {
                Some(to) => file_ops::move_only(&from, &to).map(|()| {
                    this.follow_move(&from, real, &to, window, cx);
                    to
                }),
                None => {
                    let (dir, name) = (from.parent().unwrap_or(&root), from.file_name().unwrap_or_default());
                    file_ops::create(&root, dir, &name.to_string_lossy(), is_folder)
                }
            };
            this.after_file_change(&root, Ok(()), cx);
            Answer::Now(done.map(|to| json!({ "path": to })))
        })
    }

    /// `notifications list|read|clear`. The last two ask: the user learns from the list what agents did.
    pub(super) fn notifications_command(
        &mut self,
        args: &Args,
        me: Option<(usize, usize)>,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        match (args.word(1), args.word(2)) {
            (Some("list"), None) => {
                let home = me.map_or(self.active_workspace, |(w, _)| w);
                let sub = match self.sub_option(args, home) {
                    Ok(sub) => sub,
                    Err(error) => return Answer::Now(Err(error)),
                };
                let is_asked = |a: &&Alert| {
                    let Some(sub) = &sub else { return true };
                    let Some(crate::notify::Target::Tab(id)) = a.target else { return false };
                    self.find_tab(id).is_some_and(|(w, t)| w == home && self.workspaces[w].tabs[t].sub == *sub)
                };
                let row = |a: &Alert| {
                    let at = a.at.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
                    json!({ "id": a.id, "title": a.title, "body": a.body, "failed": a.failed, "read": a.read, "at_ms": at })
                };
                Answer::Now(Ok(self.alerts.iter().filter(is_asked).map(row).collect()))
            }
            (Some(verb @ ("read" | "clear")), id)
                if if verb == "read" { id.is_some() != args.has("--all") } else { id.is_none() && args.flags.is_empty() } =>
            {
                let is_clear = verb == "clear";
                let one = id.map(|id| self.alerts.iter().find(|a| a.id.to_string() == id).map(|a| (a.id, a.title.clone())));
                let one = match one {
                    Some(None) => {
                        return Answer::Now(Err("no such notification; see `cozzle notifications list`".into()));
                    }
                    one => one.flatten(),
                };
                let caller = Caller::now(self.caller_id(me));
                let title = tr_args("app.ask.card_action", &[("agent", &self.asker(caller.tab(), cx))]);
                let what = format!("notifications {verb}");
                let named = one.as_ref().map_or_else(|| format!("--all ({})", self.alerts.len()), |(_, title)| title.clone());
                let lines = vec![what.clone(), named];
                // Only those there now: a later one is not what the user answers about.
                let ids: Vec<_> = match &one {
                    Some((id, _)) => vec![*id],
                    None => self.alerts.iter().map(|a| a.id).collect(),
                };
                self.ask_first(what, title, lines, caller, reply, window, cx, move |this, _, _, cx| {
                    if is_clear {
                        this.alerts.retain(|a| !ids.contains(&a.id));
                    } else {
                        ids.into_iter().for_each(|id| this.mark_alert_read(id));
                    }
                    cx.notify();
                    Answer::Now(Ok(json!({ "unread": this.unread_count() })))
                })
            }
            _ => Answer::Now(Err("notifications list | read <id>|--all | clear".into())),
        }
    }
}

/// The SHA-256 of a file, for what an approval was about. Not of a link, which could lead to a device
/// that never ends.
pub(super) fn content_id(path: &Path) -> Result<String, String> {
    const MAX: u64 = 16 << 20;
    if !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
        return Err(format!("{} is not a regular file", path.display()));
    }
    file_ops::digest(path, Some(MAX)).map(|hash| file_ops::hex(&hash))
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;

    use super::super::test_ui::{self, Repo};
    use crate::agent_ask::Choice;

    #[gpui_kit::test]
    fn file_commands_stay_inside_the_workspace(cx: &mut TestAppContext) {
        let repo = Repo::new("cli-files");
        repo.commit("a.txt", "one\n", "first");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let mut run = |words: &[&str]| {
            let args: Vec<&str> = ["files"].iter().chain(words).copied().collect();
            let rx = app.command_later(cx, Some(tab), &args);
            if let Some(seq) = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)) {
                assert!(rx.try_recv().is_err(), "{args:?} waits");
                app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
                test_ui::settle(cx, app.window);
            } else {
                assert!(words[0] == "reveal" || rx.len() == 1, "{args:?} is refused at once");
            }
            rx.try_recv().expect("answered")
        };
        run(&["new", "dir", "--folder"]).expect("makes a folder");
        run(&["new", "dir/b.txt"]).expect("makes a file");
        run(&["rename", "a.txt", "c.txt"]).expect("renames");
        run(&["copy", "c.txt", "dir"]).expect("copies");
        for verb in ["copy", "move"] {
            assert!(run(&[verb, "c.txt", "dir"]).unwrap_err().contains("already there"), "not under another name");
        }
        std::fs::remove_file(repo.work.join("dir/c.txt")).expect("removes");
        run(&["move", "c.txt", "dir"]).expect("moves");
        assert!(!repo.work.join("c.txt").exists() && repo.work.join("dir/c.txt").is_file());
        run(&["copy", "dir/b.txt", "."]).expect("into the root");
        for wrong in [
            &["new", "../x"][..],
            &["new", "b.txt"],
            &["new", "/tmp/cozzle-outside"],
            &["rename", "b.txt", "../x"],
            &["copy", "b.txt", ".."],
            &["move", "/etc/hosts", "."],
            &["trash", "."],
            &["trash", "missing"],
            &["trash", "b.txt", "--yes"],
            &["reveal", "missing"],
        ] {
            assert!(run(wrong).is_err(), "{wrong:?}");
        }
    }

    /// A tracked link can lead into Git's folder, whose hooks run.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_linked_folder_hides_nothing(cx: &mut TestAppContext) {
        use std::os::unix::fs::symlink;
        let repo = Repo::new("cli-links");
        repo.commit("hook", "run\n", "first");
        std::fs::create_dir(repo.work.join("real")).expect("makes");
        symlink(".git/hooks", repo.work.join("out")).expect("links");
        symlink("real", repo.work.join("dir")).expect("links");
        symlink("/dev/zero", repo.work.join("endless")).expect("links");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        for wrong in [&["copy", "hook", "out"][..], &["new", "out/x"], &["new", ".git/x"], &["rename", "hook", ".git"]] {
            let args: Vec<&str> = ["files"].iter().chain(wrong).copied().collect();
            assert!(app.command(cx, Some(tab), &args).is_err(), "{wrong:?}");
        }
        let rx = app.command_later(cx, Some(tab), &["files", "copy", "hook", "dir"]);
        let (seq, shown) = app.read(cx, |a, _| a.asks.last().map(|a| (a.seq, format!("{:?}", a.ask)))).expect("a card");
        assert!(shown.contains("real/hook"), "{shown}");
        // The folder leads somewhere else by the time the user answers.
        std::fs::remove_file(repo.work.join("dir")).expect("removes");
        symlink(".git/hooks", repo.work.join("dir")).expect("links");
        app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
        test_ui::settle(cx, app.window);
        assert!(rx.try_recv().expect("answered").is_err());
        assert!(!repo.work.join(".git/hooks/hook").exists());
        assert!(super::content_id(&repo.work.join("endless")).is_err());
    }

    #[gpui_kit::test]
    fn trash_waits_for_the_user_and_keeps_a_changed_file(cx: &mut TestAppContext) {
        let repo = Repo::new("cli-trash");
        repo.commit("a.txt", "one\n", "first");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let file = repo.work.join("a.txt");
        for choice in [Choice::Deny, Choice::Allow] {
            let rx = app.command_later(cx, Some(tab), &["files", "trash", "a.txt"]);
            assert!(rx.try_recv().is_err(), "the command waits");
            if choice == Choice::Allow {
                std::fs::write(&file, "the user wrote more\n").expect("writes");
            }
            let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
            app.act(cx, |a, _, cx| a.answer_ask(seq, choice, cx));
            test_ui::settle(cx, app.window);
            assert!(rx.try_recv().expect("answered").is_err());
            assert!(file.is_file());
        }
    }

    #[gpui_kit::test]
    fn notifications_are_listed_and_marked_read(cx: &mut TestAppContext) {
        let repo = Repo::new("cli-alerts");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        // From a tab that is not in view: a notification of the one in view counts as read at once.
        let other = app.command(cx, Some(tab), &["tab", "new", "--new"]).expect("opens")["id"].as_u64().expect("an id");
        app.command(cx, Some(other as usize), &["notify", "built"]).expect("sent");
        let list = app.command(cx, Some(tab), &["notifications", "list"]).expect("reads");
        assert_eq!((&list[0]["title"], &list[0]["read"]), (&"built".into(), &false.into()));
        let list_id = list[0]["id"].clone();
        let id = list_id.to_string();
        assert!(app.command(cx, Some(tab), &["notifications", "read"]).is_err());
        assert!(app.command(cx, Some(tab), &["notifications", "read", "999"]).is_err());
        for (choice, unread) in [(Choice::Deny, 1), (Choice::Allow, 0)] {
            let rx = app.command_later(cx, Some(tab), &["notifications", "read", &id]);
            let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
            app.act(cx, |a, _, cx| a.answer_ask(seq, choice, cx));
            test_ui::settle(cx, app.window);
            assert_eq!(rx.try_recv().expect("answered").is_ok(), unread == 0);
            let list = app.command(cx, Some(tab), &["notifications", "list"]).expect("reads");
            let left = list.as_array().expect("a list").iter().filter(|a| a["id"] == list_id && a["read"] == false);
            assert_eq!(left.count(), unread);
        }
    }
}
