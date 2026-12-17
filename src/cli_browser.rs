//! `cozzle browser` commands for what the browser keeps: saved logins, extensions, user scripts and site data.
//! A secret comes only on stdin and is never printed.

use serde_json::{Value, json};

use super::approval::Caller;
use super::commands::{Answer, Args};
use super::*;
use crate::{extensions, logins};

const EDIT: &str = "browser login edit --site <origin> --username <name> [--new-username <name>] [--note <text>] [--password-stdin [--totp-secret-stdin]]";
const DELETE: &str = "browser login delete --site <origin> --username <name>";
const NEVER: &str = "browser login never [--site <origin> [--off]]";
const EXTENSIONS: &str = "browser extensions [install <absolute path> | enable|disable|remove <id>]";

/// The commands this file answers; `browser_command` has the rest.
pub(super) fn handles(args: &Args) -> bool {
    matches!(
        (args.word(1), args.word(2)),
        (Some("login"), Some("edit" | "delete" | "never"))
            | (Some("extensions"), Some(_))
            | (Some("session"), Some("delete"))
            | (Some("clear-data"), _)
    )
}

impl CozzleApp {
    /// `me` is the tab the caller proved to be.
    pub(super) fn browser_manage(
        &mut self,
        args: &Args,
        me: Option<(usize, usize)>,
        secret: Option<logins::Secret>,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let caller = Caller::now(self.caller_id(me));
        let title = tr_args("app.ask.card_action", &[("agent", &self.asker(caller.tab(), cx))]);
        match (args.word(1), args.word(2)) {
            (Some("login"), Some("never")) => Answer::Now(never(args)),
            (Some("login"), _) => self.manage_login(args, caller, title, secret, reply, window, cx),
            (Some("extensions"), _) => self.manage_extension(args, caller, title, reply, window, cx),
            (Some("session"), _) => {
                let (Some(name), 4) = (args.word(3).map(str::to_owned), args.words.len()) else {
                    return Answer::Now(Err("browser session delete <name>".into()));
                };
                if let Err(error) = self.session_unused(&name) {
                    return Answer::Now(Err(error));
                }
                let lines = vec!["browser session delete".to_owned(), name.clone()];
                self.ask_first("browser session delete".into(), title, lines, caller, reply, window, cx, move |this, reply, _, cx| {
                    // A tab may have opened it while the card waited.
                    if let Err(error) = this.session_unused(&name) {
                        return Answer::Now(Err(error));
                    }
                    let reply = reply.clone();
                    let (left, problems) = smol::channel::unbounded();
                    crate::browser_session::delete(&name, left);
                    let name = name.clone();
                    cx.spawn(async move |_, cx| {
                        let timer = cx.background_executor().timer(crate::browser_session::DELETE_TIMEOUT);
                        let forget = || crate::browser_data::forget_session_cookies(Some(&name));
                        let result = crate::browser_session::finish(problems, timer, forget).await;
                        reply.try_send(result.map(|()| json!({ "deleted": name }))).ok();
                    })
                    .detach();
                    Answer::Later
                })
            }
            _ => {
                if args.words.len() > 2 {
                    return Answer::Now(Err("browser clear-data".into()));
                }
                let lines = vec!["browser clear-data".to_owned(), Self::site_data_question()];
                self.ask_first("browser clear-data".into(), title, lines, caller, reply, window, cx, |this, reply, _, cx| {
                    match this.clear_site_data(Some(reply.clone()), cx) {
                        Ok(()) => Answer::Later,
                        Err(error) => Answer::Now(Err(error)),
                    }
                })
            }
        }
    }

    /// Changes or deletes a saved login, always after asking. Its site cannot change: the saved password
    /// would go to another site.
    #[allow(clippy::too_many_arguments)]
    fn manage_login(
        &mut self,
        args: &Args,
        caller: Caller,
        title: String,
        secret: Option<logins::Secret>,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let delete = args.word(2) == Some("delete");
        let usage = if delete { DELETE } else { EDIT };
        let flag = |name: &str| args.flags.get(name).map(|v| v.trim().to_owned());
        let (Some(site), Some(username), 3) = (flag("--site"), flag("--username"), args.words.len()) else {
            return Answer::Now(Err(usage.into()));
        };
        let change = logins::Change { username: flag("--new-username"), note: flag("--note"), secret };
        // The 2FA secret is saved with a password, never alone.
        let is_totp_alone = args.has("--totp-secret-stdin") && !args.has("--password-stdin");
        if args.has("--password-stdin") != change.secret.is_some() || is_totp_alone || (!delete && change.is_empty()) {
            return Answer::Now(Err(usage.into()));
        }
        if !crate::policy::current().saved_logins() {
            return Answer::Now(Err(tr("policy.off").into()));
        }
        if !logins::unlocked() {
            return Answer::Now(Err(tr("logins.vault.locked").into()));
        }
        let Some(origin) = logins::origin_of(&site) else {
            return Answer::Now(Err(tr("logins.error.bad_site").into()));
        };
        if let Err(error) = change.check(&origin, &username) {
            return Answer::Now(Err(error));
        }
        // Names what changes; the values of the secrets stay out.
        let mut lines = vec![args.words.join(" "), origin.clone(), username.clone()];
        if let Some(name) = &change.username {
            lines.push(format!("{username} → {name}"));
        }
        let (saved, changes) = (logins::find(&origin, &username), logins::changes());
        if let (Some(note), Some(saved)) = (&change.note, &saved) {
            lines.push(format!("{}: {} → {note}", tr("logins.field.note"), saved.note));
        }
        if let Some(secret) = &change.secret {
            lines.push(format!("{}: ••••", tr("logins.field.password")));
            if !secret.totp.is_empty() {
                lines.push(format!("{}: ••••", tr("logins.field.totp")));
            }
        }
        let what = args.words.join(" ");
        self.ask_first(what, title, lines, caller, reply, window, cx, move |_, reply, _, cx| {
            if logins::find(&origin, &username) != saved {
                return Answer::Now(Err(logins::CHANGED.into()));
            }
            let reply = reply.clone();
            let done = json!({ "origin": origin, "username": change.username.as_ref().unwrap_or(&username), "deleted": delete });
            cx.spawn(async move |this, cx| {
                let result = if delete {
                    logins::remove_unchanged(origin, username, changes).await
                } else {
                    logins::edit(origin, username, change, changes).await
                };
                reply.try_send(result.map(|()| done)).ok();
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
            Answer::Later
        })
    }

    /// An extension or user script runs code on pages and can read what is filled there. So adding one or
    /// turning it on only raises the view in Settings, where the user sees what it can read and agrees.
    /// Turning one off or removing it asks on the request card, because it may be what protects the user.
    fn manage_extension(
        &mut self,
        args: &Args,
        caller: Caller,
        title: String,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let (Some(verb @ ("install" | "enable" | "disable" | "remove")), Some(key), 4) =
            (args.word(2), args.word(3).map(str::to_owned), args.words.len())
        else {
            return Answer::Now(Err(EXTENSIONS.into()));
        };
        if verb == "install" {
            let path = PathBuf::from(key);
            if !path.is_absolute() {
                return Answer::Now(Err(EXTENSIONS.into()));
            }
            let staged = cx.background_spawn(async move { extensions::stage(&path) });
            cx.spawn(async move |this, cx| {
                let staged = staged.await;
                let asked = this.update(cx, |this, cx| this.raise_extension(staged, cx));
                reply.try_send(asked.unwrap_or_else(|e| Err(e.to_string()))).ok();
            })
            .detach();
            return Answer::Later;
        }
        if verb == "enable" {
            return Answer::Now(self.raise_extension(extensions::stage_installed(&key), cx));
        }
        let Some(seen) = extensions::installed(&key) else {
            return Answer::Now(Err(extensions::UNKNOWN.into()));
        };
        let remove = verb == "remove";
        let lines = vec![args.words[..3].join(" "), seen.0.clone(), key.clone()];
        self.ask_first(args.words[..3].join(" "), title, lines, caller, reply, window, cx, move |_, reply, _, cx| {
            // The user may have put another one in its place while the card waited.
            if extensions::installed(&key).as_ref() != Some(&seen) {
                return Answer::Now(Err("it changed while the user was asked; nothing was done".into()));
            }
            if remove {
                let removed = extensions::remove_now(key.clone(), cx);
                let reply = reply.clone();
                cx.spawn(async move |_, _| {
                    reply.try_send(removed.await.map(|()| extensions::list_json())).ok();
                })
                .detach();
                return Answer::Later;
            }
            extensions::set_enabled(key.clone(), false, cx);
            Answer::Now(extensions::last_error().map(|()| extensions::list_json()))
        })
    }

    /// Shows the view in Settings and a notice that leads there. Answers at once: only the user decides.
    fn raise_extension(&mut self, asking: Result<extensions::Asking, String>, cx: &mut Context<Self>) -> Result<Value, String> {
        let (name, reads) = extensions::ask_for_agent(asking?, cx)?;
        // Never under the pointer of a user who is at another page of Settings.
        if !matches!(self.panel, Panel::Settings) {
            self.settings_tab = SettingsTab::Extensions;
        }
        let root = self.workspaces.get(self.active_workspace).map(|ws| ws.root.clone());
        self.push_alert(
            root.map(crate::notify::Target::Settings),
            tr_args("ext.ask.add", &[("name", &name)]),
            [tr("ext.ask.agent").to_owned()].into_iter().chain(reads).collect::<Vec<_>>().join(" · "),
            false,
        );
        Ok(json!({ "asked": name, "next": "the user decides in Settings > Extensions; `cozzle browser extensions` shows the result" }))
    }
}

/// The sites that are never offered to save a login. Only the offer changes, so it does not ask.
fn never(args: &Args) -> Result<Value, String> {
    match args.flags.get("--site") {
        _ if args.words.len() != 3 => return Err(NEVER.into()),
        None if args.has("--off") => return Err(NEVER.into()),
        None => {}
        Some(site) => {
            let origin = logins::origin_of(site).ok_or(tr("logins.error.bad_site"))?;
            logins::set_never(&origin, !args.has("--off"))?;
        }
    }
    Ok(json!(logins::never_list()))
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;

    use super::super::test_ui::{self, Repo};
    use crate::agent_ask::Choice;

    #[gpui_kit::test]
    fn what_the_browser_keeps_changes_only_after_the_card(cx: &mut TestAppContext) {
        let repo = Repo::new("cli-browser");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        for wrong in [
            &["browser", "login", "edit", "--site", "https://a.test", "--username", "me"][..],
            &["browser", "login", "delete", "--site", "https://a.test"],
            &["browser", "login", "delete", "--site", "https://gone.test", "--username", "me"],
            &["browser", "login", "never", "--off"],
            &["browser", "extensions", "install", "relative.zip"],
            &["browser", "extensions", "remove", "gone"],
            &["browser", "extensions", "enable", "gone"],
            &["browser", "extensions", "explode", "x"],
            &["browser", "session", "delete", "Bad Name"],
            &["browser", "clear-data", "now"],
        ] {
            assert!(app.command(cx, Some(tab), wrong).is_err(), "{wrong:?}");
            assert!(app.read(cx, |a, _| a.asks.is_empty()), "{wrong:?} asks nothing");
        }
        let alone = ["browser", "login", "edit", "--site", "https://a.test", "--username", "me", "--note", "x", "--totp-secret-stdin"];
        assert_eq!(app.command(cx, Some(tab), &alone).unwrap_err(), super::EDIT, "a 2FA secret needs a password");
        for words in [&["browser", "session", "delete", "spare"][..], &["browser", "clear-data"]] {
            let rx = app.command_later(cx, Some(tab), words);
            assert!(rx.try_recv().is_err(), "{words:?} waits");
            let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
            app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Deny, cx));
            test_ui::settle(cx, app.window);
            assert!(rx.try_recv().expect("answered").unwrap_err().contains("declined"));
        }
    }

    /// `install` and `enable` never do it themselves, whatever the answer says.
    #[gpui_kit::test]
    fn an_extension_command_only_asks(cx: &mut TestAppContext) {
        let test = concat!(module_path!(), "::an_extension_command_only_asks");
        let Some(home) = crate::test_home::isolated(test) else { return };
        let repo = Repo::new("cli-extension");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let script = home.join("x.user.js");
        std::fs::write(&script, "// ==UserScript==\n// @name Offered\n// @match https://a.test/*\n// ==/UserScript==\n")
            .expect("writes");
        let path = script.to_string_lossy().into_owned();
        let rx = app.command_later(cx, Some(tab), &["browser", "extensions", "install", &path]);
        test_ui::settle(cx, app.window);
        let asked = rx.try_recv().expect("answered at once").expect("asked");
        assert_eq!(asked["asked"], "Offered");
        assert!(app.read(cx, |a, _| a.asks.is_empty()), "no card that could allow it");
        assert_eq!(crate::extensions::list_json()["userScripts"], serde_json::json!([]), "nothing is installed");
        // One the user's other programs put there is off, and stays off until the user agrees.
        let scripts = home.join(".config/cozzle/userscripts");
        assert!(!scripts.join("offered.user.js").exists());
        assert!(app.command(cx, Some(tab), &["browser", "extensions", "enable", "offered.user.js"]).is_err());
    }
}
