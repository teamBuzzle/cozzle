//! `cozzle language` (Settings > Language servers) and `cozzle update` (the update card).

use serde_json::json;

use super::approval::Caller;
use super::commands::{Answer, Args};
use super::*;

const LANGUAGE: &str = "language list | install|retry <id> | trust|untrust [folder] | local on|off";
const UPDATE: &str = "update status | install | restart";

impl CozzleApp {
    /// A language server runs programs and the code of a trusted folder, so what starts more of that asks.
    /// `me` is the tab the caller proved to be.
    pub(super) fn language_command(
        &mut self,
        args: &Args,
        me: Option<(usize, usize)>,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let (verb, target) = (args.word(1).unwrap_or_default().to_owned(), args.word(2).map(str::to_owned));
        if args.words.len() > 3 {
            return Answer::Now(Err(LANGUAGE.into()));
        }
        let caller = Caller::now(self.caller_id(me));
        let title = tr_args("app.ask.card_action", &[("agent", &self.asker(caller.tab(), cx))]);
        let what = format!("language {verb}");
        let folder = || match (&target, me) {
            (Some(folder), _) if Path::new(folder).is_absolute() => {
                dunce::canonicalize(folder).map_err(|_| format!("no folder {folder}"))
            }
            (None, Some((w, _))) => Ok(self.workspaces[w].root.clone()),
            _ => Err("pass the folder as an absolute path".to_owned()),
        };
        match (verb.as_str(), target.as_deref()) {
            ("list", None) => Answer::Now(Ok(crate::lsp::list_json())),
            ("install", Some(id)) => {
                // The command comes from cozzle's own table, never from the workspace.
                let Some((id, label, line)) = crate::lsp::install_line(id) else {
                    return Answer::Now(Err("cannot install that; see `cozzle language list`".into()));
                };
                let lines = vec![what.clone(), label.to_owned(), line];
                let shown = lines[2].clone();
                self.ask_first(what, title, lines, caller, reply, window, cx, move |this, _, window, cx| {
                    if crate::lsp::install_line(id).is_none_or(|(.., line)| line != shown) {
                        return Answer::Now(Err("the install command changed while the user was asked; try again".into()));
                    }
                    this.install_language_server(id, window, cx);
                    Answer::Now(Ok(json!({ "installing": id })))
                })
            }
            ("retry", Some(id)) => {
                if !crate::lsp::known(id) {
                    return Answer::Now(Err("no such server; see `cozzle language list`".into()));
                }
                let id = id.to_owned();
                let lines = vec![what.clone(), id.clone()];
                self.ask_first(what, title, lines, caller, reply, window, cx, move |_, _, _, cx| {
                    let done = crate::lsp::retry(&id);
                    cx.notify();
                    Answer::Now(done.map(|()| crate::lsp::list_json()))
                })
            }
            ("local", Some("off")) => Answer::Now(crate::lsp::set_local(false).map(|()| crate::lsp::list_json())),
            ("local", Some("on")) => {
                let lines = vec![format!("{what} on"), tr("lsp.settings.local_detail").to_owned()];
                self.ask_first(what, title, lines, caller, reply, window, cx, |_, _, _, cx| {
                    cx.notify();
                    Answer::Now(crate::lsp::set_local(true).map(|()| crate::lsp::list_json()))
                })
            }
            ("untrust", _) => Answer::Now(folder().map(|folder| {
                crate::lsp::untrust(&folder);
                cx.notify();
                crate::lsp::list_json()
            })),
            ("trust", _) => {
                let folder = match folder() {
                    Ok(folder) if crate::lsp::trustable(&folder) => folder,
                    Ok(_) => return Answer::Now(Err("this folder cannot be trusted".into())),
                    Err(error) => return Answer::Now(Err(error)),
                };
                let lines = vec![what.clone(), folder.display().to_string()];
                self.ask_first(what, title, lines, caller, reply, window, cx, move |_, _, _, cx| {
                    crate::lsp::trust(&folder);
                    cx.notify();
                    Answer::Now(Ok(crate::lsp::list_json()))
                })
            }
            _ => Answer::Now(Err(LANGUAGE.into())),
        }
    }

    /// Replacing the app and restarting it stop the user's work, so both ask.
    pub(super) fn update_command(
        &mut self,
        args: &Args,
        me: Option<(usize, usize)>,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        use crate::update::Step;
        let step = match (args.word(1), args.words.len()) {
            (Some("status"), 2) => return Answer::Now(Ok(self.updater.read(cx).status_json())),
            (Some("install"), 2) => Step::Install,
            (Some("restart"), 2) => Step::Restart,
            _ => return Answer::Now(Err(UPDATE.into())),
        };
        if let Err(error) = self.updater.read(cx).may(step) {
            return Answer::Now(Err(error));
        }
        let caller = Caller::now(self.caller_id(me));
        let title = tr_args("app.ask.card_action", &[("agent", &self.asker(caller.tab(), cx))]);
        let what = args.words.join(" ");
        let Some(version) = self.updater.read(cx).status_json()["version"].as_str().map(str::to_owned) else {
            return Answer::Now(Err("the version is not known; check for updates first".into()));
        };
        let lines = vec![what.clone(), version.clone()];
        self.ask_first(what, title, lines, caller, reply, window, cx, move |this, _, _, cx| {
            Answer::Now(this.updater.update(cx, |u, cx| {
                u.may(step)?;
                if u.status_json()["version"].as_str() != Some(&version) {
                    return Err("another version is ready now; try again".into());
                }
                u.take(step, cx);
                Ok(u.status_json())
            }))
        })
    }
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;

    use super::super::test_ui::{self, Repo};
    use crate::agent_ask::Choice;

    #[gpui_kit::test]
    fn what_starts_more_programs_waits_for_the_user(cx: &mut TestAppContext) {
        let repo = Repo::new("cli-language");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let list = app.command(cx, Some(tab), &["language", "list"]).expect("lists");
        assert!(list["servers"].as_array().is_some_and(|s| !s.is_empty()));
        for wrong in [
            &["language", "install", "nothing"][..],
            &["language", "retry", "nothing"],
            &["language", "trust", "relative"],
            &["language", "local", "maybe"],
            &["update", "install"],
            &["update", "restart"],
            &["update", "status", "x"],
        ] {
            assert!(app.command(cx, Some(tab), wrong).is_err(), "{wrong:?}");
        }
        assert_eq!(app.command(cx, Some(tab), &["update", "status"]).expect("reads")["state"], "none");
        for words in [&["language", "trust"][..], &["language", "local", "on"]] {
            let rx = app.command_later(cx, Some(tab), words);
            assert!(rx.try_recv().is_err(), "{words:?} waits");
            let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
            app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Deny, cx));
            test_ui::settle(cx, app.window);
            assert!(rx.try_recv().expect("answered").is_err());
        }
    }
}
