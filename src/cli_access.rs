//! What each `cozzle` command may do, and the request card of the ones the user decides.
//!
//! Agents read pages and files anyone can write, so a command can come from injected text. Every
//! command therefore has a class in `COMMANDS`, and `handle_command` refuses one that is not listed.
//! Nothing here can answer a card: only the card's buttons and the notification's do
//! (`CozzleApp::answer_ask`), and requests from outside may not use cozzle's own keys
//! (`receive_outside_ask`).

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::commands::Answer;
use super::*;

/// How much a command may do without the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Access {
    /// Only reads.
    Read,
    /// Ordinary or reversible; runs directly.
    Act,
    /// Its handler asks on a card for the cases that weaken a safeguard, lose work or are visible to others.
    Asks,
    /// Sent by cozzle's own hooks and shims, not by agents. Left out of the guide.
    Internal,
}

/// Every command the app takes. The longest entry that starts the command decides.
pub(super) const COMMANDS: &[(&str, Access)] = {
    use Access::*;
    &[
        ("status", Read),
        ("agents", Read),
        ("search", Read),
        ("diagnostics", Read),
        ("agent config", Read),
        ("git", Read),
        ("git status", Read),
        ("git log", Read),
        ("open", Act),
        ("panel", Act),
        ("notify", Act),
        // `settings list|get` read the files in the CLI itself.
        ("settings describe", Read),
        ("settings set", Asks),
        ("settings unset", Asks),
        ("tab", Read),
        ("tab list", Read),
        ("tab read", Read),
        ("tab status", Read),
        ("tab cwd", Read),
        ("tab new", Act),
        ("tab split", Act),
        ("tab unsplit", Act),
        ("tab run", Asks),
        ("tab send", Asks),
        ("tab clear", Asks),
        ("tab save", Act),
        ("tab reload", Act),
        ("tab move", Act),
        ("tab select", Act),
        ("tab focus", Act),
        ("tab close", Act),
        ("tab rename", Act),
        ("workspace", Read),
        ("workspace list", Read),
        ("workspace open", Act),
        ("workspace select", Act),
        ("workspace close", Act),
        ("worktree", Read),
        ("worktree list", Read),
        ("worktree diff", Read),
        ("worktree compare", Act),
        ("worktree new", Act),
        ("worktree take", Act),
        ("worktree merge", Act),
        ("worktree remove", Act),
        ("checkpoint list", Read),
        ("checkpoint diff", Read),
        ("checkpoint restore", Asks),
        ("pr", Read),
        ("pr status", Read),
        ("pr checks", Read),
        ("pr comments", Read),
        ("issue list", Read),
        ("issue queue", Read),
        ("issue start", Act),
        ("debug", Read),
        ("debug status", Read),
        ("debug stack", Read),
        ("debug vars", Read),
        ("debug eval", Asks),
        ("browser", Read),
        ("browser info", Read),
        ("browser tabs", Read),
        ("browser snapshot", Read),
        ("browser screenshot", Read),
        ("browser text", Read),
        ("browser html", Read),
        ("browser wait", Read),
        ("browser downloads", Read),
        ("browser logins", Read),
        ("browser console", Read),
        ("browser network", Read),
        ("browser tools", Read),
        ("browser storage", Read),
        ("browser cookies", Read),
        ("browser perf", Read),
        ("browser extensions", Read),
        ("browser open", Act),
        ("browser goto", Act),
        ("browser back", Act),
        ("browser forward", Act),
        ("browser reload", Act),
        ("browser session", Act),
        ("browser device", Act),
        ("browser click", Act),
        ("browser hover", Act),
        ("browser fill", Act),
        ("browser type", Act),
        ("browser press", Act),
        ("browser select", Act),
        ("browser check", Act),
        ("browser uncheck", Act),
        ("browser drag", Act),
        ("browser upload", Act),
        ("browser scroll", Act),
        ("browser ask", Act),
        ("browser dialog", Act),
        ("browser draw", Act),
        ("browser call", Act),
        ("browser eval", Act),
        ("browser devtools", Act),
        ("browser design", Act),
        ("browser otp", Asks),
        ("browser login", Asks),
        ("browser login save", Asks),
        ("team", Internal),
        ("open-url", Internal),
        ("ask", Internal),
        ("ask-done", Internal),
        ("hook", Internal),
        ("checkpoint take", Internal),
        #[cfg(windows)]
        (crate::notify::FORWARD_COMMAND, Internal),
    ]
};

/// The class of a command, or why it is refused.
pub(super) fn access(words: &[&str]) -> Result<Access, String> {
    let found = (1..=words.len().min(3)).rev().find_map(|n| {
        let name = words[..n].join(" ");
        COMMANDS.iter().find(|(c, _)| *c == name).map(|(_, a)| (n, *a))
    });
    let group = words.first().copied().unwrap_or_default();
    let subs: Vec<&str> = COMMANDS
        .iter()
        .filter(|(_, a)| *a != Access::Internal)
        .filter_map(|(c, _)| c.strip_prefix(group)?.strip_prefix(' '))
        .filter(|s| !s.contains(' '))
        .collect();
    match found {
        // A bare group (`tab`) does not cover a word the table does not know (`tab explode`).
        Some((1, _)) if words.len() > 1 && !subs.is_empty() => {
            Err(format!("unknown command: {group} {}. {group} takes: {}", words[1], subs.join(", ")))
        }
        Some((_, access)) => Ok(access),
        None if !subs.is_empty() => Err(format!("{group} <{}>", subs.join("|"))),
        None => Err(format!("unknown command: {group}. See `cozzle guide`")),
    }
}

/// Keys of requests cozzle raises itself. Hooks may not use them: a hook that took a card's key first
/// could show its own text above cozzle's action.
pub(super) const OWN_KEYS: &str = "cozzle-";
/// Key prefix of `ask_first`.
pub(super) const APPROVE_KEY: &str = "cozzle-approve:";
/// How long a command waits for the user before it gives up.
const APPROVE_FOR: Duration = if cfg!(test) { Duration::ZERO } else { Duration::from_secs(600) };

/// Untrusted text as one line of a request card: hidden characters and line breaks are written out, and
/// a long run of spaces is visible, so a value can neither imitate cozzle's own lines nor push its end
/// out of sight.
pub(super) fn card_text(text: &str) -> String {
    /// Spaces in a row that still read as a gap between words.
    const PLAIN_SPACES: usize = 2;
    /// Letters and symbols that draw nothing.
    const BLANKS: [char; 5] = ['\u{115F}', '\u{1160}', '\u{2800}', '\u{3164}', '\u{FFA0}'];
    let mut out = String::new();
    let mut spaces = 0;
    let end = |out: &mut String, spaces: usize| {
        out.extend(std::iter::repeat_n(if spaces > PLAIN_SPACES { '\u{2423}' } else { ' ' }, spaces));
    };
    for c in crate::dap::config::shown(text).chars() {
        if c == ' ' {
            spaces += 1;
            continue;
        }
        end(&mut out, std::mem::take(&mut spaces));
        if c.is_whitespace() || BLANKS.contains(&c) {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    end(&mut out, spaces);
    out
}

/// Who the audit log names for a request from proved tab `caller`. A command that did not prove its tab
/// is nobody's, not the user's and not the tab's it names.
pub(super) fn proved_actor(caller: Option<usize>) -> Value {
    match caller {
        Some(_) => crate::audit::caller().0,
        None => json!({ "kind": "unknown" }),
    }
}

/// What the card says: `title` is the whole sentence, `lines` the exact effect. `what` names the action
/// in the audit log, so it holds no user text.
pub(super) struct Approval {
    pub what: String,
    pub title: String,
    /// One card line each; `ask_first` escapes them.
    pub lines: Vec<String>,
}

impl CozzleApp {
    /// `receive_ask` for a request from a hook. A request answered by typing needs the tab it came from.
    pub(super) fn receive_outside_ask(
        &mut self,
        text: Option<&str>,
        tab: Option<usize>,
        reply: crate::ipc::Reply,
        cx: &App,
    ) -> bool {
        let refused = text.and_then(|t| serde_json::from_str::<Value>(t).ok()).is_none_or(|v| {
            v["key"].as_str().is_some_and(|k| k.starts_with(OWN_KEYS)) || (tab.is_none() && v["background"] != true)
        });
        !refused && self.receive_ask(text, tab, reply, cx)
    }

    /// A key no other request has, so a later command never takes over a card that shows an earlier one.
    pub(super) fn own_ask_key(&mut self, prefix: &str) -> String {
        self.own_asks += 1;
        format!("{prefix}{}:{}", self.own_asks, &crate::ipc::token()[..8])
    }

    /// Shows the request card and runs `run` only after the user allows it. Nothing runs when the user
    /// declines, does not answer in time, or the command that asked is gone. `run` must check its
    /// subject again, because it can change while the card waits. `caller` is the tab the command proved
    /// to come from (`proves_tab`), never the one it only names.
    pub(super) fn ask_first(
        &mut self,
        approval: Approval,
        caller: Option<usize>,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, &crate::ipc::Reply, &mut Window, &mut Context<Self>) -> Answer + 'static,
    ) -> Answer {
        let key = self.own_ask_key(APPROVE_KEY);
        let detail: Vec<String> = approval.lines.iter().map(|l| card_text(l)).collect();
        let ask = json!({
            "key": key,
            "tool": approval.title,
            "detail": detail.join("\n"),
            "questions": [],
            "rule": false,
            // Answered through the reply channel, not by typing into a terminal.
            "background": true,
            "truncated": false,
        })
        .to_string();
        let actor = proved_actor(caller);
        let root = caller.and_then(|id| self.find_tab(id)).map(|(w, _)| self.workspaces[w].root.clone());
        let audit = move |decision: &str| {
            let detail = json!({ "what": approval.what, "decision": decision });
            crate::audit::record(root.as_deref(), caller, actor.clone(), "cli.approval", detail);
        };
        let (tx, rx) = smol::channel::unbounded();
        self.receive_ask(Some(&ask), caller, tx.clone(), cx);
        let asked = Instant::now();
        cx.spawn_in(window, async move |this, cx| {
            let mut run = Some(run);
            loop {
                let answer = rx.recv().await.ok().and_then(Result::ok);
                let answer = answer.as_ref().and_then(|v| v["answer"].as_str());
                let waiting = this.update_in(cx, |this, window, cx| match answer {
                    // The command was stopped: run nothing.
                    _ if reply.is_closed() => false,
                    Some("allow") => {
                        audit("allowed_once");
                        if let Some(run) = run.take()
                            && let Answer::Now(result) = run(this, &reply, window, cx)
                        {
                            reply.try_send(result).ok();
                        }
                        false
                    }
                    // The card's hold ended: hold it again while the command still waits.
                    Some("wait") if asked.elapsed() < APPROVE_FOR => {
                        this.receive_ask(Some(&ask), caller, tx.clone(), cx);
                        true
                    }
                    Some("deny") => {
                        audit("denied");
                        reply.try_send(Err("the user declined; nothing changed".into())).ok();
                        false
                    }
                    _ => {
                        audit("unanswered");
                        reply.try_send(Err("the user did not answer; nothing changed".into())).ok();
                        false
                    }
                });
                if !waiting.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        Answer::Later
    }
}

#[cfg(test)]
mod tests {
    // Not a glob: it would bring in the UI library's own `test`.
    use super::{Access, COMMANDS, access, card_text};

    #[test]
    fn a_value_cannot_add_hide_or_reorder_card_text() {
        assert_eq!(card_text("-l\n\n-c /tmp/x"), r"-l\u{a}\u{a}-c /tmp/x");
        assert_eq!(card_text("a\u{2028}b\u{202e}c\u{a0}d\u{3164}"), r"a\u{2028}b\u{202e}c\u{a0}d\u{3164}");
        assert_eq!(card_text("a b  c    d"), "a b  c␣␣␣␣d");
        assert_eq!(card_text("/usr/bin/한글 'x'"), "/usr/bin/한글 'x'");
    }

    #[test]
    fn every_command_has_one_class_and_unknown_ones_are_refused() {
        for (i, (name, _)) in COMMANDS.iter().enumerate() {
            assert!(COMMANDS[i + 1..].iter().all(|(n, _)| n != name), "{name} is listed twice");
        }
        assert_eq!(access(&["tab"]), Ok(Access::Read));
        assert_eq!(access(&["tab", "send", "3", "ls"]), Ok(Access::Asks));
        assert_eq!(access(&["browser", "login", "save"]), Ok(Access::Asks));
        assert_eq!(access(&["search", "any words"]), Ok(Access::Read));
        assert!(access(&["tab", "explode"]).unwrap_err().contains("tab takes: list"));
        assert!(access(&["settings"]).is_err());
        assert!(access(&["explode"]).is_err());
    }

    /// Commands the guide shows must exist, so a new one cannot skip the table.
    #[test]
    fn every_command_in_the_guide_is_classified() {
        let guide = include_str!("agent_guide.md");
        let reference = guide.split("<command_reference>").nth(1).expect("the reference section");
        let mut checked = 0;
        for line in reference.lines().filter_map(|l| l.split("cozzle ").nth(1)) {
            let words: Vec<&str> = line
                .split_whitespace()
                .take_while(|w| w.chars().all(|c| c.is_ascii_lowercase() || c == '-' || c == '|'))
                .filter(|w| *w != "|")
                .collect();
            // `cozzle guide` and `cozzle settings list|get` are answered by the CLI itself.
            let Some(first) = words.first().filter(|w| !matches!(**w, "guide" | "settings")) else {
                continue;
            };
            for sub in words.get(1).map_or(vec![""], |w| w.split('|').collect()) {
                let words: Vec<&str> = [*first, sub].into_iter().filter(|w| !w.is_empty()).collect();
                assert!(access(&words).is_ok(), "`cozzle {}` has no class", words.join(" "));
                checked += 1;
            }
        }
        assert!(checked > 50, "the reference was read");
    }
}
