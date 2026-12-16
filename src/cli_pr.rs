//! `cozzle pr create|merge`.

use serde_json::json;

use super::approval::Caller;
use super::cli_git::{Push, rev};
use super::commands::{Answer, Args};
use super::*;
use crate::github::{self as gh, Pr, PrState};

const PR: &str = "pr create --title <text> [--body <text>] [--base <branch>] [--draft] | merge";

/// What the card shows before a pull request is merged.
fn merge_lines(repo: &str, pr: &Pr, method: gh::Merge) -> Vec<String> {
    let (passed, failed, pending) = pr.counts();
    let head: String = pr.head_oid.chars().take(10).collect();
    vec![
        format!("pr merge {}", method.flag()),
        format!("{repo} #{} {}", pr.number, pr.title),
        format!("{head} → {}", pr.base),
        format!("✓ {passed} · ✗ {failed} · … {pending}"),
        pr.url.clone(),
    ]
}

impl CozzleApp {
    /// `pr create` and `pr merge`: others see both, so the user decides each time. `me` is the tab the
    /// caller proved to be.
    pub(super) fn pr_action(
        &mut self,
        args: &Args,
        me: Option<(usize, usize)>,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        if me.is_none() {
            return Answer::Now(Err(super::cli_access::NO_TAB.into()));
        }
        let create = args.word(1) == Some("create");
        let text = |flag: &str| args.flags.get(flag).map(|t| t.trim().to_owned()).unwrap_or_default();
        let (title, body, base, draft) = (text("--title"), text("--body"), text("--base"), args.has("--draft"));
        if args.words.len() != 2 || (create == title.is_empty()) {
            return Answer::Now(Err(PR.into()));
        }
        let (root, branch) = match self.caller_repo(me, cx) {
            Ok(found) => found,
            Err(error) => return Answer::Now(Err(error)),
        };
        let caller = Caller::now(self.caller_id(me));
        let agent = self.asker(caller.tab(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let (at, on) = (root.clone(), branch.clone());
            let found = cx
                .background_spawn(async move {
                    let (_, slug) = gh::resolve(&at, &on).ok_or_else(|| tr("github.no_repo").to_owned())?;
                    let status = gh::fetch_status(&slug, &on)?;
                    let open = status.pr.filter(|pr| matches!(pr.state, PrState::Open | PrState::Draft));
                    match &open {
                        Some(pr) if create => return Err(format!("already open: {}", pr.url)),
                        None if !create => return Err("no open pull request for this branch".into()),
                        Some(pr) if pr.state == PrState::Draft => return Err("the pull request is a draft".into()),
                        Some(pr) if pr.head_oid.is_empty() => return Err(tr("github.failed").into()),
                        _ => {}
                    }
                    let push = if create { Some(Push::of_branch(&at, false)?) } else { None };
                    // Otherwise the request would open on what its own repository has under that name.
                    let goes_elsewhere = |url: &String| {
                        crate::forge::parse_remote(url).is_none_or(|to| {
                            to.host != slug.host
                                || !to.owner.eq_ignore_ascii_case(&slug.owner)
                                || !to.name.eq_ignore_ascii_case(&slug.name)
                        })
                    };
                    if push.as_ref().is_some_and(|push| push.urls.iter().any(goes_elsewhere)) {
                        let repo = slug.repo_arg();
                        return Err(format!("a push of this branch does not go to {repo}, where the pull request opens"));
                    }
                    let base = Some(base).filter(|b| !b.is_empty()).or(status.default_branch);
                    let base = base.ok_or("pass --base <branch>")?;
                    Ok::<_, String>((slug, open, status.merge, base, rev(&at, "HEAD")?, push))
                })
                .await;
            let (slug, open, method, base, head, push) = match found {
                Ok(found) => found,
                Err(error) => {
                    reply.try_send(Err(error)).ok();
                    return;
                }
            };
            this.update_in(cx, |this, window, cx| {
                let repo = slug.repo_arg();
                let lines = match &open {
                    Some(pr) => merge_lines(&repo, pr, method),
                    None => {
                        let short: String = head.chars().take(10).collect();
                        let verb = if draft { "pr create --draft" } else { "pr create" };
                        let from = format!("{repo} {branch} ({short}) → {base}");
                        let mut lines = vec![verb.to_owned(), from];
                        lines.extend(push.iter().flat_map(Push::lines));
                        lines.extend([title.clone(), body.clone()]);
                        lines
                    }
                };
                let what = format!("pr {}", if create { "create" } else { "merge" });
                let name = tr_args("app.ask.card_action", &[("agent", &agent)]);
                this.ask_first(what.clone(), name, lines, caller.clone(), reply, window, cx, move |this, reply, _, cx| {
                    let number = open.as_ref().map(|pr| pr.number);
                    let event = if create { "github.create" } else { "github.merge" };
                    caller.record(Some(&root), event, json!({ "pr": number, "draft": draft }));
                    let told = tr_args("app.alert.agent_action", &[("agent", &agent)]);
                    this.push_alert(Some(crate::notify::Target::Git(root.clone())), told, what, false);
                    let reply = reply.clone();
                    let at = root.clone();
                    let work = cx.background_spawn(async move {
                        match open {
                            // Merges only while the head is the commit on the card.
                            Some(pr) => {
                                let now = gh::fetch_status(&slug, &branch)?.pr;
                                if !now.is_some_and(|now| now.number == pr.number && now.base == pr.base) {
                                    return Err("the pull request changed while the user was asked; try again".into());
                                }
                                gh::merge_pr(&slug, pr.number, method, &pr.head_oid)
                                    .map(|out| json!({ "merged": pr.number, "output": out }))
                            }
                            None if rev(&at, "HEAD")? != head || ws_git::head_branch(&at) != Some((branch.clone(), false)) => {
                                Err("the branch changed while the user was asked; try again".into())
                            }
                            None => {
                                let push = push.ok_or("nothing to push")?;
                                push.run(&at)?;
                                gh::ensure_pushed(&at, &slug, &branch, Some(&push.hash))?;
                                gh::open_pr(&at, &slug, &branch, &base, &title, &body, draft).map(|url| json!({ "url": url }))
                            }
                        }
                    });
                    cx.spawn(async move |this, cx| {
                        reply.try_send(work.await).ok();
                        this.update(cx, |this, cx| {
                            this.github_stale(Some(&root), true);
                            for ws in &mut this.workspaces {
                                ws.repos_stale = true;
                            }
                            cx.notify();
                        })
                        .ok();
                    })
                    .detach();
                    Answer::Later
                });
            })
            .ok();
        })
        .detach();
        Answer::Later
    }
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;
    use serde_json::json;

    use super::super::test_ui::{self, Repo};
    use crate::agent_ask::Choice;

    #[gpui_kit::test]
    fn pull_request_commands_need_their_own_tab_and_a_title(cx: &mut TestAppContext) {
        let repo = Repo::new("cli-pr");
        repo.commit("a.txt", "one\n", "first");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        assert!(app.command(cx, Some(tab), &["pr", "create"]).unwrap_err().contains("--title"));
        assert!(app.command(cx, Some(tab), &["pr", "merge", "7"]).is_err());
        assert!(app.read(cx, |a, _| a.asks.is_empty()));
    }

    #[gpui_kit::test]
    fn a_pull_request_opens_only_on_the_commit_and_place_of_the_card(cx: &mut TestAppContext) {
        let repo = Repo::new("cli-pr-place");
        let git = |args: &[&str]| repo.git_ok(args).unwrap_or_else(|| panic!("{args:?}"));
        repo.commit("a.txt", "one\n", "first");
        let bare = git(&["remote", "get-url", "origin"]);
        git(&["remote", "set-url", "origin", "git@github.com:acme/widgets.git"]);
        git(&["remote", "add", "fork", "git@github.com:me/widgets.git"]);
        // Both reach the local bare remote.
        let ssh = format!("case \"$2\" in *receive-pack*) git receive-pack '{bare}';; *) git upload-pack '{bare}';; esac #");
        git(&["config", "ssh.variant", "simple"]);
        git(&["config", "core.sshCommand", &ssh]);
        git(&["switch", "-q", "-c", "feature"]);
        let status = json!({"data": {"repository": {
            "defaultBranchRef": {"name": "main"}, "viewerDefaultMergeMethod": "SQUASH",
            "squashMergeAllowed": true, "mergeCommitAllowed": true, "rebaseMergeAllowed": true,
            "pullRequests": {"nodes": []},
        }}});
        let url = "https://github.com/acme/widgets/pull/13";
        let fake = test_ui::FakeCli::new(
            "cli-pr-place",
            json!({"rules": [
                {"cli": "gh", "has": ["graphql"], "out": status.to_string()},
                {"cli": "gh", "has": ["pr", "create"], "out": format!("{url}\n")},
            ]}),
        );
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let create = ["pr", "create", "--title", "Add widgets"];
        git(&["config", "remote.pushDefault", "fork"]);
        let refused = app.command(cx, Some(tab), &create).unwrap_err();
        assert!(refused.contains("acme/widgets"), "{refused}");
        assert!(app.read(cx, |a, _| a.asks.is_empty()));
        git(&["config", "--unset", "remote.pushDefault"]);
        app.front(cx, tab, "claude");
        let rx = app.command_later(cx, Some(tab), &create);
        test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| !a.asks.is_empty()));
        let (seq, card) = app.read(cx, |a, _| a.asks.last().map(|a| (a.seq, format!("{:?}", a.ask)))).expect("a card");
        assert!(card.contains("github.com:acme/widgets.git") && card.contains("Add widgets"), "{card}");
        app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
        let mut out = None;
        test_ui::wait_until(cx, app.window, |_| {
            out = rx.try_recv().ok();
            out.is_some()
        });
        assert_eq!(out.expect("answered").expect("opens")["url"], url);
        assert!(git(&["ls-remote", &bare, "refs/heads/feature"]).starts_with(&git(&["rev-parse", "HEAD"])));
        assert_eq!(fake.calls_with("gh", &["create"]).len(), 1);
        let agent = (json!({ "kind": "agent", "agent": "claude" }), json!(tab));
        for event in ["cli.approval", "github.create"] {
            assert_eq!(test_ui::audited(event), std::slice::from_ref(&agent), "{event}");
        }
    }
}
