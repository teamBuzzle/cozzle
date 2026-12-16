//! `cozzle browser` commands for what the browser keeps: saved logins and site data. A secret comes only on stdin and is never printed.

use serde_json::{Value, json};

use super::approval::Caller;
use super::commands::{Answer, Args};
use super::*;
use crate::logins;

const EDIT: &str = "browser login edit --site <origin> --username <name> [--new-username <name>] [--note <text>] [--password-stdin [--totp-secret-stdin]]";
const DELETE: &str = "browser login delete --site <origin> --username <name>";
const NEVER: &str = "browser login never [--site <origin> [--off]]";

/// The commands this file answers; `browser_command` has the rest.
pub(super) fn handles(args: &Args) -> bool {
    matches!(
        (args.word(1), args.word(2)),
        (Some("login"), Some("edit" | "delete" | "never"))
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
}
