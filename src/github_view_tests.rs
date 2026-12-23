//! The pull request card, the Issues list and `cozzle pr`/`cozzle issue` against a fake `gh`
//! (`tests/fake_cli.rs`). The repository's remote names github.com, but every `gh` call goes to the
//! fake and pushes go to a local bare repository, so nothing reaches the network.

use gpui_kit::TestAppContext;
use serde_json::{Value, json};

use super::super::test_ui::{self, AppWindow, FakeCli, Repo};
use super::*;
// The parent glob brings in `gpui_kit::test`; plain `#[test]` inside that macro must stay the built-in one.
use core::prelude::v1::test;
use crate::shortcuts::ShowSourceControl;

const REMOTE: &str = "git@github.com:acme/widgets.git";
const HEAD: &str = "0123abcd";

/// A work repository on branch `feature` with one commit over `main`, both pushed to the bare
/// remote. Fetches would name github.com; pushes go to the bare repository.
fn repo(name: &str) -> Repo {
    let repo = Repo::new(name);
    repo.commit("a.txt", "one\n", "start");
    repo.git(&["push", "-q", "origin", "main"]);
    let bare = repo.git(&["remote", "get-url", "origin"]);
    repo.git(&["config", "remote.origin.pushurl", &bare]);
    repo.git(&["remote", "set-url", "origin", REMOTE]);
    // Reading from GitHub reaches the local bare remote too.
    repo.git(&["config", "ssh.variant", "simple"]);
    repo.git(&["config", "core.sshCommand", &format!("git upload-pack '{bare}' #")]);
    repo.git(&["update-ref", "refs/remotes/origin/main", "main"]);
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.commit("a.txt", "one\ntwo\n", "Add widgets\n\nThe body.");
    repo
}

/// An open pull request with a failed, a passed and a pending check and one unresolved thread.
fn open_pr() -> Value {
    json!({
        "number": 12, "title": "Add widgets", "url": "https://github.com/acme/widgets/pull/12",
        "state": "OPEN", "isDraft": false, "baseRefName": "main", "headRefOid": HEAD,
        "reviewDecision": "CHANGES_REQUESTED", "headRepositoryOwner": {"login": "acme"},
        "commits": {"nodes": [{"commit": {"statusCheckRollup": {"contexts": {"nodes": [
            {"__typename": "CheckRun", "name": "build", "status": "COMPLETED", "conclusion": "FAILURE",
             "detailsUrl": "https://github.com/acme/widgets/actions/runs/77/job/1"},
            {"__typename": "CheckRun", "name": "lint", "status": "COMPLETED", "conclusion": "SUCCESS",
             "detailsUrl": "https://github.com/acme/widgets/actions/runs/78/job/2"},
            {"__typename": "StatusContext", "context": "deploy", "state": "PENDING"},
        ]}}}}]},
        "reviewThreads": {"nodes": [
            {"isResolved": false, "path": "a.txt", "line": 2, "diffSide": "RIGHT",
             "comments": {"nodes": [{"author": {"login": "rev"}, "body": "say three"}]}},
            {"isResolved": true, "path": "a.txt", "line": 1, "comments": {"nodes": []}},
        ]},
    })
}

/// The GraphQL answer with `prs` for the branch.
fn status(prs: Value) -> String {
    json!({"data": {"repository": {
        "defaultBranchRef": {"name": "main"}, "viewerDefaultMergeMethod": "SQUASH",
        "squashMergeAllowed": true, "mergeCommitAllowed": true, "rebaseMergeAllowed": true,
        "pullRequests": {"nodes": prs},
    }}})
    .to_string()
}

fn rule(has: &[&str], out: impl Into<String>) -> Value {
    json!({"cli": "gh", "has": has, "out": out.into()})
}

fn fail(has: &[&str], err: &str) -> Value {
    json!({"cli": "gh", "has": has, "err": err, "code": 1})
}

fn issues() -> String {
    json!([
        {"number": 5, "title": "Crash on start", "body": "It crashes.", "url": "https://github.com/acme/widgets/issues/5"},
        {"number": 6, "title": "Slow list", "body": "", "url": "https://github.com/acme/widgets/issues/6"},
    ])
    .to_string()
}

/// The app on `repo` with the Git panel open, after the first refresh.
fn open(cx: &mut TestAppContext, repo: &Repo) -> (AppWindow, PathBuf) {
    let app = test_ui::open_app(cx, &[&repo.work]);
    app.dispatch(cx, ShowSourceControl);
    let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
    // The window is not active in a test; the panel still asks once.
    app.act(cx, |a, _, cx| a.github_tick(cx));
    test_ui::settle(cx, app.window);
    (app, root)
}

fn entry<R>(app: &AppWindow, cx: &mut TestAppContext, root: &Path, f: impl FnOnce(&Entry) -> R) -> R {
    app.read(cx, |a, _| f(a.github.prs.get(root).expect("the repository has an entry")))
}

fn pr_of(app: &AppWindow, cx: &mut TestAppContext, root: &Path) -> gh::Pr {
    entry(app, cx, root, |e| e.pr().cloned()).expect("a pull request")
}

#[gpui_kit::test]
fn the_card_reads_the_branch_pull_request_from_gh(cx: &mut TestAppContext) {
    let repo = repo("gh-card");
    let fake = FakeCli::new("gh-card", json!({"rules": [rule(&["graphql"], status(json!([open_pr()])))]}));
    let (app, root) = open(cx, &repo);
    let pr = pr_of(&app, cx, &root);
    assert_eq!((pr.number, pr.title.as_str(), pr.state), (12, "Add widgets", PrState::Open));
    assert_eq!(pr.counts(), (1, 1, 1));
    assert_eq!(pr.failed_runs(3), [77]);
    assert_eq!(pr.threads.len(), 1, "resolved threads are left out");
    let target = entry(&app, cx, &root, |e| e.target.clone()).expect("a GitHub remote");
    assert_eq!((target.0.as_str(), target.1.owner.as_str(), target.1.name.as_str()), ("origin", "acme", "widgets"));
    let asked = fake.calls_with("gh", &["graphql"]);
    assert_eq!(asked.len(), 1);
    assert!(asked[0].contains(&"branch=feature".to_owned()), "{asked:?}");
    assert!(asked[0].contains(&"owner=acme".to_owned()), "{asked:?}");
}

#[gpui_kit::test]
fn a_gh_error_shows_on_the_card_and_retry_asks_again(cx: &mut TestAppContext) {
    let repo = repo("gh-error");
    let fake = FakeCli::new("gh-error", json!({"rules": [fail(&["graphql"], "HTTP 401: Bad credentials")]}));
    let (app, root) = open(cx, &repo);
    let status = entry(&app, cx, &root, |e| e.status.clone());
    assert_eq!(status, Some(Err("HTTP 401: Bad credentials".to_owned())));
    fake.script(json!({"rules": [rule(&["graphql"], status_text_none())]}));
    app.act(cx, |a, _, cx| {
        a.github_stale(Some(&root), true);
        // A forced refresh waits out the action gap; the retry button asks at once.
        a.github.prs.get_mut(&root).unwrap().last = None;
        a.github_tick(cx);
    });
    let status = entry(&app, cx, &root, |e| e.status.clone());
    assert!(matches!(status, Some(Ok(gh::Status { pr: None, .. }))), "{status:?}");
    assert_eq!(fake.calls_with("gh", &["graphql"]).len(), 2);
}

fn status_text_none() -> String {
    status(json!([]))
}

#[gpui_kit::test]
fn a_branch_without_a_pull_request_offers_create(cx: &mut TestAppContext) {
    let repo = repo("gh-none");
    let _fake = FakeCli::new("gh-none", json!({"rules": [rule(&["graphql"], status_text_none())]}));
    let (app, root) = open(cx, &repo);
    let status = entry(&app, cx, &root, |e| e.status.clone()).expect("asked").expect("answered");
    assert_eq!((status.pr, status.default_branch.as_deref()), (None, Some("main")));
    // "Create PR" fills the form from the branch's commit.
    app.act(cx, |a, window, cx| {
        a.open_pr_form(root.clone(), None, window, cx);
        assert!(a.github.form.is_none() && a.github.opening.as_ref() == Some(&root), "read in the background");
        a.open_pr_form(root.clone(), Some((9, "A second click".into())), window, cx);
        // The user goes on typing elsewhere.
        a.focus.focus(window, cx);
    });
    let has_keys = cx.update_window(app.window, |_, window, cx| {
        let form = app.app.read(cx).github.form.as_ref().expect("the form is open");
        form.title.read(cx).focus_handle(cx).is_focused(window)
    });
    assert!(!has_keys.expect("window is open"), "the form does not take the keyboard then");
    let (title, body, base, bases) = app.read(cx, |a, cx| {
        let f = a.github.form.as_ref().expect("the form is open");
        (f.title.read(cx).value().to_string(), f.body.read(cx).value().to_string(), f.base.clone(), f.bases.clone())
    });
    assert_eq!((title.as_str(), body.as_str(), base.as_str()), ("Add widgets", "The body.", "main"));
    assert_eq!(bases, ["main"]);
}

#[gpui_kit::test]
fn creating_a_pull_request_pushes_and_sends_the_form_to_gh(cx: &mut TestAppContext) {
    let repo = repo("gh-create");
    let url = "https://github.com/acme/widgets/pull/13";
    let fake = FakeCli::new(
        "gh-create",
        json!({"rules": [rule(&["graphql"], status_text_none()), rule(&["pr", "create"], format!("Creating\n{url}\n"))]}),
    );
    let (app, root) = open(cx, &repo);
    app.act(cx, |a, window, cx| a.open_pr_form(root.clone(), Some((5, "Crash on start".into())), window, cx));
    app.act(cx, |a, _, _| a.github.form.as_mut().unwrap().draft = true);
    app.act(cx, |a, _, cx| a.submit_pr_form(cx));
    assert!(app.read(cx, |a, _| a.github.form.is_none()), "the form closes after success");
    assert_eq!(entry(&app, cx, &root, |e| e.note.clone()), Some(Ok(url.to_owned())));
    let created = fake.calls().into_iter().find(|c| c["args"][1] == "create").expect("gh pr create ran");
    let args: Vec<&str> = created["args"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    for want in ["--head=feature", "--base=main", "--title=Crash on start", "--draft", "acme/widgets"] {
        assert!(args.contains(&want), "{want} in {args:?}");
    }
    assert_eq!(created["stdin"], "The body.\n\nRefs #5");
    // The branch reached the local bare remote, not github.com.
    let bare = repo.git(&["config", "remote.origin.pushurl"]);
    assert!(repo.git(&["ls-remote", "--heads", &bare, "feature"]).ends_with("refs/heads/feature"));
}

#[gpui_kit::test]
fn a_push_to_another_repository_opens_no_pull_request(cx: &mut TestAppContext) {
    let repo = repo("gh-create-fork");
    let bare = repo.git(&["config", "remote.origin.pushurl"]);
    let rules = [rule(&["graphql"], status_text_none()), rule(&["pr", "create"], "https://github.com/acme/widgets/pull/13\n")];
    let fake = FakeCli::new("gh-create-fork", json!({"rules": rules}));
    // The pull request's repository has an older branch of the same name.
    repo.git(&["push", "-q", "origin", "main:refs/heads/feature"]);
    let fork = format!("{bare}-fork");
    repo.git(&["init", "-q", "--bare", &fork]);
    repo.git(&["config", "remote.origin.pushurl", &fork]);
    let (app, root) = open(cx, &repo);
    app.act(cx, |a, window, cx| a.open_pr_form(root.clone(), None, window, cx));
    app.act(cx, |a, _, cx| a.submit_pr_form(cx));
    let error = app.read(cx, |a, _| a.github.form.as_ref().expect("the form stays").error.clone());
    assert!(error.expect("says why").contains("acme/widgets"));
    assert!(fake.calls_with("gh", &["create"]).is_empty());
}

#[gpui_kit::test]
fn a_refused_create_keeps_the_form_with_the_reason(cx: &mut TestAppContext) {
    let repo = repo("gh-create-fail");
    let _fake = FakeCli::new(
        "gh-create-fail",
        json!({"rules": [rule(&["graphql"], status_text_none()), fail(&["pr", "create"], "a pull request already exists")]}),
    );
    let (app, root) = open(cx, &repo);
    app.act(cx, |a, window, cx| a.open_pr_form(root.clone(), None, window, cx));
    app.act(cx, |a, _, cx| a.submit_pr_form(cx));
    let (busy, error) = app.read(cx, |a, _| {
        let f = a.github.form.as_ref().expect("the form stays");
        (f.busy, f.error.clone())
    });
    assert_eq!((busy, error.as_deref()), (false, Some("a pull request already exists")));
}

#[gpui_kit::test]
fn merge_asks_first_then_merges_the_seen_head(cx: &mut TestAppContext) {
    let repo = repo("gh-merge");
    let fake = FakeCli::new(
        "gh-merge",
        json!({"rules": [rule(&["graphql"], status(json!([open_pr()]))), rule(&["pr", "merge"], "Merged #12\n")]}),
    );
    let (app, root) = open(cx, &repo);
    app.act(cx, |a, _, cx| {
        a.github.prs.get_mut(&root).unwrap().confirm_merge = Some((12, HEAD.into(), "main".into(), gh::Merge::Squash));
        cx.notify();
    });
    app.act(cx, |a, _, cx| a.merge_pr(&root, cx));
    let (note, confirm, working) = entry(&app, cx, &root, |e| (e.note.clone(), e.confirm_merge.is_some(), e.working));
    assert_eq!((note, confirm, working), (Some(Ok("Merged #12".to_owned())), false, false));
    let merged = fake.calls_with("gh", &["merge", "--squash"]);
    assert_eq!(merged.len(), 1);
    assert!(merged[0].windows(2).any(|w| w == ["--match-head-commit", HEAD]), "{merged:?}");
}

#[gpui_kit::test]
fn a_merge_question_ends_when_the_pull_request_moves(cx: &mut TestAppContext) {
    let repo = repo("gh-merge-moved");
    let fake = FakeCli::new(
        "gh-merge-moved",
        json!({"rules": [rule(&["graphql"], status(json!([open_pr()]))), rule(&["pr", "merge"], "Merged #12\n")]}),
    );
    let (app, root) = open(cx, &repo);
    app.act(cx, |a, _, cx| {
        let e = a.github.prs.get_mut(&root).unwrap();
        e.confirm_merge = Some((12, HEAD.into(), "main".into(), gh::Merge::Squash));
        // Somebody pushes, and a refresh brings the new head.
        e.status.as_mut().unwrap().as_mut().unwrap().pr.as_mut().unwrap().head_oid = "beef".into();
        a.merge_pr(&root, cx);
    });
    assert!(fake.calls_with("gh", &["merge"]).is_empty());
    assert!(!entry(&app, cx, &root, |e| e.working || e.confirm_merge.is_some()));
}

#[gpui_kit::test]
fn a_form_opened_on_one_branch_does_not_push_another(cx: &mut TestAppContext) {
    let repo = repo("gh-create-moved");
    let rules = [rule(&["graphql"], status_text_none()), rule(&["pr", "create"], "https://github.com/acme/widgets/pull/13\n")];
    let fake = FakeCli::new("gh-create-moved", json!({"rules": rules}));
    let (app, root) = open(cx, &repo);
    app.act(cx, |a, window, cx| a.open_pr_form(root.clone(), None, window, cx));
    repo.git(&["checkout", "-q", "-b", "other"]);
    app.act(cx, |a, _, cx| a.submit_pr_form(cx));
    let error = app.read(cx, |a, _| a.github.form.as_ref().expect("the form stays").error.clone());
    assert_eq!(error, Some(tr_args("graph.error.branch_changed", &[("was", &"feature"), ("now", &"other")])));
    assert!(fake.calls_with("gh", &["create"]).is_empty());
    let bare = repo.git(&["config", "remote.origin.pushurl"]);
    assert_eq!(repo.git(&["ls-remote", "--heads", &bare, "feature", "other"]), "");
    // Back on its branch, which was pushed once before: the new commit goes out by name. A tag of the
    // same name is no other branch.
    repo.git(&["tag", "feature"]);
    repo.git(&["checkout", "-q", "feature"]);
    repo.git(&["push", "-q", "-u", "origin", "refs/heads/feature"]);
    repo.commit("a.txt", "one\ntwo\nthree\n", "More");
    app.act(cx, |a, _, cx| a.submit_pr_form(cx));
    assert!(app.read(cx, |a, _| a.github.form.is_none()));
    assert!(repo.git(&["ls-remote", "--heads", &bare, "feature"]).starts_with(&repo.git(&["rev-parse", "refs/heads/feature"])));
}

#[gpui_kit::test]
fn a_push_setup_with_another_name_is_left_to_git(cx: &mut TestAppContext) {
    let repo = repo("gh-create-name");
    let rules = [rule(&["graphql"], status_text_none()), rule(&["pr", "create"], "https://github.com/acme/widgets/pull/13\n")];
    let fake = FakeCli::new("gh-create-name", json!({"rules": rules}));
    repo.git(&["branch", "-q", "--set-upstream-to=origin/main"]);
    let (app, root) = open(cx, &repo);
    app.act(cx, |a, window, cx| a.open_pr_form(root.clone(), None, window, cx));
    app.act(cx, |a, _, cx| a.submit_pr_form(cx));
    assert!(app.read(cx, |a, _| a.github.form.as_ref().expect("the form stays").error.is_some()));
    assert!(fake.calls_with("gh", &["create"]).is_empty());
    let bare = repo.git(&["config", "remote.origin.pushurl"]);
    assert_eq!(repo.git(&["ls-remote", "--heads", &bare, "feature"]), "");
}

#[gpui_kit::test]
fn failing_checks_go_to_no_other_project(cx: &mut TestAppContext) {
    let (one, two) = (repo("gh-route-one"), Repo::new("gh-route-two"));
    let inner = one.work.join("inner");
    std::fs::create_dir(&inner).unwrap();
    let app = test_ui::open_app(cx, &[&one.work, &two.work, &inner]);
    app.act(cx, |a, window, cx| {
        let root = a.workspaces[0].root.clone();
        let deep = a.workspaces[2].root.clone();
        assert_eq!((a.workspace_of(&root), a.workspace_of(&deep.join("lib"))), (Some(0), Some(2)));
        // The workspace closes while the logs load, and another project is in front.
        a.workspaces.remove(0);
        a.active_workspace = 0;
        a.workspaces.iter_mut().for_each(|ws| ws.repos.clear());
        assert_eq!(a.workspace_of(&root), None);
        assert!(!a.send_to_repo_agent(&root, "checks", "logs".into(), window, cx));
    });
}

#[gpui_kit::test]
fn the_files_list_and_a_file_diff_come_from_the_branch(cx: &mut TestAppContext) {
    let repo = repo("gh-files");
    let _fake = FakeCli::new("gh-files", json!({"rules": [rule(&["graphql"], status(json!([open_pr()])))]}));
    let (app, root) = open(cx, &repo);
    app.act(cx, |a, _, cx| a.toggle_pr_files(&root, cx));
    assert_eq!(entry(&app, cx, &root, |e| e.files.clone()), Some(Ok(vec!["a.txt".to_owned()])));
    app.act(cx, |a, _, cx| a.toggle_pr_diff(&root, "a.txt", cx));
    let text = app.read(cx, |a, _| a.scm.diff.as_ref().and_then(|d| d.text.clone()));
    let text = text.expect("read").expect("a diff");
    assert!(text.starts_with("@@") && text.contains("+two"), "{text}");
    // The review thread on new line 2 shows under that row only.
    let mut notes = |old, new| app.read(cx, |a, _| a.review_notes(&root, "a.txt", Group::Pr, Some((old, new))).len());
    assert_eq!((notes(None, Some(2)), notes(Some(1), Some(1))), (1, 0));
    app.act(cx, |a, _, cx| a.toggle_pr_diff(&root, "a.txt", cx));
    assert!(app.read(cx, |a, _| a.scm.diff.is_none()), "a second click closes the diff");
    app.act(cx, |a, _, cx| a.toggle_pr_files(&root, cx));
    assert_eq!(entry(&app, cx, &root, |e| e.files.clone()), None);
}

#[gpui_kit::test]
fn a_pending_check_poll_replaces_the_check_runs(cx: &mut TestAppContext) {
    let repo = repo("gh-poll");
    let runs = json!({"check_runs": [
        {"name": "build", "status": "completed", "conclusion": "success", "details_url": ""},
        {"name": "lint", "status": "completed", "conclusion": "success", "details_url": ""},
    ]});
    let fake = FakeCli::new(
        "gh-poll",
        json!({"rules": [
            rule(&["graphql"], status(json!([open_pr()]))),
            rule(&["-i"], format!("HTTP/2.0 200 OK\nEtag: \"v2\"\n\n{runs}")),
        ]}),
    );
    let (app, root) = open(cx, &repo);
    app.act(cx, |a, _, cx| a.github_poll(root.clone(), cx));
    let pr = pr_of(&app, cx, &root);
    assert_eq!(pr.counts(), (2, 0, 1), "the commit status stays pending");
    assert_eq!(entry(&app, cx, &root, |e| e.etag.clone()).as_deref(), Some("\"v2\""));
    let polled = fake.calls_with("gh", &["-i"]);
    assert!(polled[0].iter().any(|a| a.contains(&format!("commits/{HEAD}/check-runs"))), "{polled:?}");
}

#[gpui_kit::test]
fn sending_review_or_checks_needs_an_agent(cx: &mut TestAppContext) {
    let repo = repo("gh-send");
    let fake = FakeCli::new(
        "gh-send",
        json!({"rules": [rule(&["graphql"], status(json!([open_pr()]))), rule(&["--log-failed"], "error: build broke\n")]}),
    );
    let (app, root) = open(cx, &repo);
    let before = app.read(cx, |a, _| a.alerts.len());
    app.act(cx, |a, window, cx| a.send_review(&root, window, cx));
    app.act(cx, |a, window, cx| a.send_failing_checks(&root, window, cx));
    let titles: Vec<String> = app.read(cx, |a, _| a.alerts[before..].iter().map(|x| x.title.clone()).collect());
    assert_eq!(titles, [tr("app.git.no_agent"), tr("app.git.no_agent")]);
    assert_eq!(fake.calls_with("gh", &["run", "view", "77", "--log-failed"]).len(), 1);
    assert!(!entry(&app, cx, &root, |e| e.working));
}

#[gpui_kit::test]
fn the_issues_list_reads_open_issues_and_filters_mine(cx: &mut TestAppContext) {
    let repo = repo("gh-issues");
    let fake = FakeCli::new(
        "gh-issues",
        json!({"rules": [rule(&["graphql"], status_text_none()), rule(&["issue", "list"], issues())]}),
    );
    let (app, _) = open(cx, &repo);
    app.act(cx, |a, _, cx| {
        a.github.issues.open = true;
        a.fetch_issues(cx);
    });
    let list = app.read(cx, |a, _| a.github.issues.list.clone()).expect("asked").expect("answered");
    assert_eq!(list.iter().map(|i| (i.number, i.title.as_str())).collect::<Vec<_>>(), [(5, "Crash on start"), (6, "Slow list")]);
    assert!(list.iter().all(|i| i.origin == repo.work), "issues start from the repository");
    app.act(cx, |a, window, cx| {
        a.github.issues.mine = true;
        let search = a.github.issues.search.clone().expect("made with the panel");
        search.update(cx, |s, cx| s.set_value("crash", window, cx));
        a.fetch_issues(cx);
    });
    let asked = fake.calls_with("gh", &["issue", "list"]);
    assert_eq!(asked.len(), 2);
    assert!(!asked[0].contains(&"@me".to_owned()));
    assert!(asked[1].contains(&"@me".to_owned()) && asked[1].contains(&"--search=crash".to_owned()), "{asked:?}");
}

/// The panel is drawn often, so drawing goes by what the last refresh found, here for a worktree.
#[gpui_kit::test]
fn drawing_the_issues_asks_git_for_nothing(cx: &mut TestAppContext) {
    let repo = repo("gh-draw");
    let side = repo.work.with_file_name("side");
    repo.git(&["worktree", "add", "-q", "-b", "side", side.to_str().expect("utf-8")]);
    let _fake = FakeCli::new("gh-draw", json!({"rules": [rule(&["graphql"], status_text_none())]}));
    let app = test_ui::open_app(cx, &[&side]);
    app.dispatch(cx, ShowSourceControl);
    app.act(cx, |a, _, cx| a.github_tick(cx));
    // Git finds no repository there any more.
    std::fs::rename(side.join(".git"), side.join("gone")).expect("renames");
    app.act(cx, |a, _, cx| {
        assert_eq!(a.issues_repo().map(|(origin, _)| origin), Some(repo.work.clone()));
        let (section, programs) = crate::background::programs_of(|| a.render_issues(cx));
        assert!(section.is_some() && programs.is_empty(), "{programs:?}");
    });
}

#[gpui_kit::test]
fn an_issue_list_error_is_kept_for_the_panel(cx: &mut TestAppContext) {
    let repo = repo("gh-issues-err");
    let _fake = FakeCli::new(
        "gh-issues-err",
        json!({"rules": [rule(&["graphql"], status_text_none()), fail(&["issue", "list"], "issues are disabled")]}),
    );
    let (app, _) = open(cx, &repo);
    app.act(cx, |a, _, cx| {
        a.github.issues.open = true;
        a.fetch_issues(cx);
    });
    assert_eq!(app.read(cx, |a, _| a.github.issues.list.clone()), Some(Err("issues are disabled".to_owned())));
}

#[gpui_kit::test]
fn queued_issues_wait_and_can_be_cancelled(cx: &mut TestAppContext) {
    let repo = repo("gh-queue");
    let _fake = FakeCli::new("gh-queue", json!({"rules": [rule(&["graphql"], status_text_none())]}));
    let (app, root) = open(cx, &repo);
    let issue = |n: u64| gh::Issue {
        number: n,
        title: format!("Issue {n}"),
        body: String::new(),
        url: String::new(),
        origin: root.clone(),
    };
    // Every agent slot is taken by a run that just started, so new issues wait.
    let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    let busy = issue(1);
    app.act(cx, move |a, _, _| {
        for _ in 0..worktree::max_agents() {
            a.github.queue.started(busy.clone(), tab, Instant::now());
        }
    });
    app.act(cx, |a, _, _| {
        assert!(a.github.queue.push(issue(5)));
        assert!(a.github.queue.push(issue(6)));
        a.github.queue.done.push((issue(7), root.clone()));
    });
    let queue = app.command(cx, None, &["issue", "queue"]).expect("answered");
    assert_eq!((&queue["waiting"], &queue["done"]), (&json!([5, 6]), &json!([7])));
    app.act(cx, |a, _, _| assert!(a.github.queue.cancel(5)));
    let queue = app.command(cx, None, &["issue", "queue"]).expect("answered");
    assert_eq!(queue["waiting"], json!([6]));
    // A second start of a queued issue is refused.
    let again = app.act(cx, |a, window, cx| a.start_issue(issue(6), None, window, cx));
    assert_eq!(again, Err(tr_args("github.queue.already", &[("n", &6)])));
    // "Create PR" on a finished issue opens the form with `Refs #7`.
    app.act(cx, |a, window, cx| a.create_pr_for_issue(root.clone(), 7, "Issue 7".into(), window, cx));
    let body = app.read(cx, |a, cx| a.github.form.as_ref().map(|f| f.body.read(cx).value().to_string()));
    assert!(body.is_some_and(|b| b.ends_with("Refs #7")));
}

#[gpui_kit::test]
fn cozzle_pr_answers_status_checks_and_comments(cx: &mut TestAppContext) {
    let repo = repo("gh-cli-pr");
    let fake = FakeCli::new(
        "gh-cli-pr",
        json!({"rules": [rule(&["graphql"], status(json!([open_pr()]))), rule(&["--log-failed"], "error: build broke\n")]}),
    );
    let (app, _) = open(cx, &repo);
    let answer = |cx: &mut TestAppContext, args: &[&str]| {
        let rx = app.command_later(cx, None, args);
        test_ui::settle(cx, app.window);
        rx.try_recv().expect("answered").expect("succeeded")
    };
    let status = answer(cx, &["pr"]);
    assert_eq!(status["branch"], "feature");
    assert_eq!(status["pr"]["state"], "open");
    assert_eq!(status["pr"]["checks"], json!({"passed": 1, "failed": 1, "pending": 1, "failed_names": ["build"]}));
    let checks = answer(cx, &["pr", "checks"]);
    assert_eq!(checks["failed"], json!(["build"]));
    assert_eq!(checks["logs"][0]["run"], 77);
    assert!(checks["logs"][0]["log"].as_str().unwrap().contains("build broke"));
    let comments = answer(cx, &["pr", "comments"]);
    assert_eq!(comments["unresolved"][0]["comments"][0], json!({"author": "rev", "body": "say three"}));
    let refused = app.command(cx, None, &["pr", "nope"]).expect_err("not a pr command");
    assert!(refused.ends_with("pr takes: status, checks, comments, create, merge"), "{refused}");
    // The panel's fresh status answered the reads; only the log needed gh.
    assert_eq!(fake.calls_with("gh", &["graphql"]).len(), 1);
}

#[gpui_kit::test]
fn cozzle_issue_lists_and_starts_from_gh(cx: &mut TestAppContext) {
    let repo = repo("gh-cli-issue");
    let one = json!({"number": 5, "title": "Crash on start", "body": "It crashes.", "url": "u"});
    let _fake = FakeCli::new(
        "gh-cli-issue",
        json!({"rules": [
            rule(&["graphql"], status_text_none()),
            rule(&["issue", "list"], issues()),
            rule(&["issue", "view", "5"], one.to_string()),
            fail(&["issue", "view", "9"], "issue 9 not found"),
        ]}),
    );
    let (app, _) = open(cx, &repo);
    let later = |cx: &mut TestAppContext, args: &[&str]| {
        let rx = app.command_later(cx, None, args);
        test_ui::settle(cx, app.window);
        rx.try_recv().expect("answered")
    };
    let list = later(cx, &["issue", "list", "--mine"]).expect("listed");
    assert_eq!(list[1], json!({"number": 6, "title": "Slow list", "url": "https://github.com/acme/widgets/issues/6"}));
    assert_eq!(later(cx, &["issue", "start", "#9"]), Err("issue 9 not found".to_owned()));
    // Issue 5 is found and taken; whether its agent starts depends on what is installed here.
    let started = later(cx, &["issue", "start", "5"]).expect("issue 5 exists");
    assert_eq!(started["issue"], 5);
    assert_eq!(app.command(cx, None, &["issue", "start"]), Err("issue start <number>".to_owned()));
    assert!(app.command(cx, None, &["issue", "bogus"]).is_err());
}

/// Git looks for the repository and its remote first, which can take long on a slow disk.
#[gpui_kit::test]
fn the_window_does_not_wait_for_pr_and_issue_commands(cx: &mut TestAppContext) {
    let repo = repo("gh-cli-wait");
    let _fake = FakeCli::new("gh-cli-wait", json!({"rules": [rule(&["graphql"], status_text_none())]}));
    let app = test_ui::open_app(cx, &[&repo.work]);
    let queue = app.command_in_background(cx, None, &["issue", "queue"]);
    assert_eq!(queue, Ok(json!({ "starting": [], "running": [], "waiting": [], "done": [] })));
    repo.git(&["checkout", "-q", "--detach"]);
    for args in [["pr", "status"], ["pr", "merge"], ["issue", "list"]] {
        let refused = app.command_in_background(cx, None, &args);
        assert_eq!(refused, Err(tr("github.no_branch").to_owned()), "{args:?}");
    }
}

/// The agent starts after the command: once `gh` answered, or once a slot is free.
#[gpui_kit::test]
fn the_audit_log_names_who_asked_for_an_issue(cx: &mut TestAppContext) {
    let repo = repo("gh-issue-audit");
    let one = |n: u64| json!({"number": n, "title": "Crash", "body": "It crashes.", "url": "u"}).to_string();
    let fake = FakeCli::new(
        "gh-issue-audit",
        json!({"rules": [
            rule(&["graphql"], status_text_none()),
            rule(&["issue", "view", "5"], one(5)),
            rule(&["issue", "view", "6"], one(6)),
        ]}),
    );
    fake.agent("claude");
    let app = test_ui::open_app_with(
        cx,
        &[&repo.work],
        r#"{ "systemNotifications": false, "keepAwake": false, "terminalShell": "/bin/zsh", "editorAgent": "claude" }"#,
    );
    let (root, tab) = app.read(cx, |a, _| (a.workspaces[0].root.clone(), a.workspaces[0].tabs[0].id));
    let issue = |n: u64| gh::Issue {
        number: n,
        title: format!("Issue {n}"),
        body: String::new(),
        url: String::new(),
        origin: root.clone(),
    };
    app.front(cx, tab, "claude");
    let ask = |cx: &mut TestAppContext, n: &str| {
        let rx = app.command_later(cx, Some(tab), &["issue", "start", n]);
        test_ui::wait_until(cx, app.window, |_| !rx.is_empty());
        rx.try_recv().expect("answered").expect("taken")["started"].clone()
    };
    let agent = (json!({"kind": "agent", "agent": "claude"}), json!(tab));
    assert_eq!(ask(cx, "5"), true);
    assert_eq!(test_ui::audited("issue.start"), std::slice::from_ref(&agent));
    // The next one waits until the running ones end, and one of the user's waits with it.
    let busy = issue(1);
    app.act(cx, move |a, _, _| {
        while a.github.queue.running.len() < worktree::max_agents() {
            a.github.queue.started(busy.clone(), tab, Instant::now());
        }
    });
    assert_eq!(ask(cx, "6"), false);
    app.act(cx, |a, window, cx| a.start_issue(issue(7), None, window, cx)).expect("waits");
    app.act(cx, |a, window, cx| {
        a.github.queue.running.clear();
        a.run_issue_queue(window, cx);
    });
    let user = (json!({"kind": "user"}), Value::Null);
    assert_eq!(test_ui::audited("issue.start"), [agent.clone(), agent, user]);
}

/// The queue is looked at on every frame, also while a worktree is made.
#[gpui_kit::test]
fn a_starting_issue_starts_once(cx: &mut TestAppContext) {
    let repo = repo("gh-issue-once");
    let fake = FakeCli::new("gh-issue-once", json!({"rules": [rule(&["graphql"], status_text_none())]}));
    fake.agent("claude");
    let app = test_ui::open_app_with(
        cx,
        &[&repo.work],
        r#"{ "systemNotifications": false, "keepAwake": false, "terminalShell": "/bin/zsh", "editorAgent": "claude" }"#,
    );
    let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
    let issue = |n: u64, origin: &Path| gh::Issue {
        number: n,
        title: format!("Issue {n}"),
        body: String::new(),
        url: String::new(),
        origin: origin.to_path_buf(),
    };
    let state = |a: &CozzleApp| (a.github.queue.starting.len(), a.github.queue.running.len(), a.workspaces.len());
    app.act(cx, |a, window, cx| {
        a.start_issue(issue(5, &root), None, window, cx).expect("a slot is free");
        a.run_issue_queue(window, cx);
        assert!(a.start_issue(issue(5, &root), None, window, cx).is_err(), "a second click");
        assert_eq!(state(a), (1, 0, 1), "the worktree is made in the background");
    });
    assert_eq!(app.read(cx, |a, _| state(a)), (0, 1, 2));
    // One that cannot start frees its slot and says why.
    let nowhere = repo.work.join("missing");
    app.act(cx, |a, window, cx| a.start_issue(issue(6, &nowhere), None, window, cx)).expect("taken");
    assert_eq!(app.read(cx, |a, _| state(a)), (0, 1, 2));
    assert_eq!(app.read(cx, |a, _| a.alerts[0].title.clone()), tr_args("github.issue.failed", &[("n", &6)]));
}

#[gpui_kit::test]
fn a_plain_git_remote_gets_no_card(cx: &mut TestAppContext) {
    let repo = Repo::new("gh-plain");
    repo.commit("a.txt", "one\n", "start");
    let fake = FakeCli::new("gh-plain", json!({"rules": []}));
    let (app, root) = open(cx, &repo);
    assert_eq!(entry(&app, cx, &root, |e| (e.target.is_none(), e.status.is_none())), (true, true));
    assert!(fake.calls().is_empty(), "gh is not asked about a remote it does not serve");
    let no_repo = Err(tr("github.no_repo").to_owned());
    assert_eq!(app.command(cx, None, &["pr"]), no_repo);
    assert_eq!(app.command(cx, None, &["issue", "list"]), no_repo);
}
