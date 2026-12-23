//! The pull request card in the Git panel, the Issues list, and agents started from issues.
//! GitHub calls are in `crate::github`; the Git panel (`scm_view.rs`) only calls the hooks here.

use std::collections::HashMap;
use std::time::Instant;

use gpui_kit::component::input::{Textarea, TextareaState};
use serde_json::{Value, json};

use super::approval::{Caller, record_for};
use super::commands::Answer;
use super::scm_view::{DiffView, Group};
use super::*;
use crate::github::{self as gh, CheckState, PrState, Refresh};
use crate::worktree;

#[derive(Default)]
pub(super) struct GithubView {
    prs: HashMap<PathBuf, Entry>,
    form: Option<Form>,
    /// The repository whose form is being filled in.
    opening: Option<PathBuf>,
    issues: Issues,
    queue: gh::Queue,
    /// The command that asked for a waiting issue, by number. Issues the user started have none.
    asked_by: HashMap<u64, Caller>,
    /// Closes when the issue that starts is running, or could not start.
    launches: HashMap<u64, smol::channel::Receiver<()>>,
}

/// One repository's pull request, for the branch it is on.
struct Entry {
    branch: String,
    /// The remote and GitHub repository. None before the first look or when the remote is not GitHub.
    target: Option<(String, gh::Slug)>,
    /// The repository it belongs to, or itself when it is no worktree. Known together with `target`.
    origin: Option<PathBuf>,
    status: Option<Result<gh::Status, String>>,
    last: Option<Instant>,
    busy: bool,
    stale: bool,
    forced: bool,
    etag: Option<String>,
    /// What the open merge question named: number, head commit, base branch and method.
    confirm_merge: Option<(u64, String, String, gh::Merge)>,
    files: Option<Result<Vec<String>, String>>,
    /// The last action's result.
    note: Option<Result<String, String>>,
    working: bool,
}

impl Entry {
    fn new(branch: String) -> Self {
        Self {
            branch,
            target: None,
            origin: None,
            status: None,
            last: None,
            busy: false,
            stale: false,
            forced: false,
            etag: None,
            confirm_merge: None,
            files: None,
            note: None,
            working: false,
        }
    }

    fn pr(&self) -> Option<&gh::Pr> {
        self.status.as_ref()?.as_ref().ok()?.pr.as_ref()
    }
}

/// What the "Create PR" form starts with.
struct Draft {
    base: String,
    bases: Vec<String>,
    commits: Vec<(String, String)>,
}

/// None without a remote cozzle has a CLI for. `default` is the host's default branch. Runs git.
fn read_draft(repo: &Path, branch: &str, default: Option<String>) -> Option<Draft> {
    let (remote, _) = gh::resolve(repo, branch)?;
    let bases = gh::remote_branches(repo, &remote);
    let recorded = worktree::origin_of(repo).and_then(|o| worktree::base_of(&o, branch));
    let base = recorded
        .filter(|b| bases.contains(b))
        .or(default)
        .or_else(|| bases.iter().find(|b| *b == "main" || *b == "master").cloned())
        .unwrap_or_else(|| "main".to_owned());
    let commits = gh::branch_commits(repo, &remote, &base);
    Some(Draft { base, bases, commits })
}

/// The "Create PR" form.
struct Form {
    repo: PathBuf,
    /// The branch the title, body and base were written for.
    branch: String,
    title: Entity<InputState>,
    body: Entity<TextareaState>,
    base: String,
    bases: Vec<String>,
    draft: bool,
    issue: Option<u64>,
    error: Option<String>,
    busy: bool,
}

#[derive(Default)]
struct Issues {
    open: bool,
    mine: bool,
    search: Option<Entity<InputState>>,
    /// The repository the list is for.
    repo: Option<PathBuf>,
    list: Option<Result<Vec<gh::Issue>, String>>,
    busy: bool,
}

fn chip(id: impl Into<ElementId>, label: impl Into<SharedString>, primary: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .px(px(8.))
        .h(px(theme::CONTROL_H))
        .flex()
        .items_center()
        .gap(px(4.))
        .rounded(px(theme::RADIUS_CONTROL))
        .text_size(px(theme::TEXT_SMALL))
        .cursor_pointer()
        .when(primary, |b| b.bg(theme::accent()).text_color(gpui_kit::white()))
        .when(!primary, |b| b.bg(theme::control()).hover(|b| b.bg(theme::control_hover())))
        .child(label.into())
}

fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(11.))
        .text_color(theme::text_muted())
        .child(text.into())
}

fn state_look(state: PrState) -> (&'static str, Rgba, &'static str) {
    match state {
        PrState::Draft => ("git-pull-request-draft", theme::text_muted(), "github.state.draft"),
        PrState::Open => ("git-pull-request", theme::added(), "github.state.open"),
        PrState::Merged => ("git-merge", theme::text_secondary(), "github.state.merged"),
        PrState::Closed => ("git-pull-request-closed", theme::deleted(), "github.state.closed"),
    }
}

/// GitLab says merge request and writes `!12`.
fn merge_requests(target: Option<&(String, gh::Slug)>) -> bool {
    target.is_some_and(|(_, s)| s.kind.merge_requests())
}

fn create_label(mr: bool) -> &'static str {
    tr(if mr { "github.create_mr" } else { "github.create" })
}

fn review_label(review: Option<&str>) -> Option<&'static str> {
    match review? {
        "APPROVED" => Some(tr("github.review.approved")),
        "CHANGES_REQUESTED" => Some(tr("github.review.changes")),
        "REVIEW_REQUIRED" => Some(tr("github.review.required")),
        _ => None,
    }
}

impl CozzleApp {
    // ---------- refresh ----------

    /// Asks for a refresh: on window focus (`forced` false, at most every `FOCUS_GAP`), or after a
    /// push or another action on `repo` (`forced`).
    pub(super) fn github_stale(&mut self, repo: Option<&Path>, forced: bool) {
        for (path, e) in &mut self.github.prs {
            if repo.is_none_or(|r| r == path) {
                e.stale = true;
                e.forced |= forced;
            }
        }
    }

    fn github_watching(&self) -> bool {
        self.panel == Panel::SourceControl
            && !self.inspector_hidden
            && self.workspaces[self.active_workspace].remote.is_none()
    }

    /// Runs every few seconds and before the Git panel draws: refreshes the shown repositories'
    /// pull requests when `gh::decide` says so, and keeps the issue queue going.
    pub(super) fn github_tick(&mut self, cx: &mut Context<Self>) {
        self.issue_upkeep(cx);
        if !self.github_watching() {
            return;
        }
        let now = Instant::now();
        let repos: Vec<(PathBuf, String)> = self.workspaces[self.active_workspace]
            .repos
            .iter()
            .filter(|r| !r.branch.is_empty())
            .map(|r| (r.path.clone(), r.branch.clone()))
            .collect();
        for (path, branch) in repos {
            let e = self
                .github
                .prs
                .entry(path.clone())
                .or_insert_with(|| Entry::new(branch.clone()));
            if e.branch != branch {
                *e = Entry::new(branch);
            }
            // Not a GitHub remote: ask again only when something changed.
            if e.target.is_none() && e.last.is_some() && !e.forced {
                continue;
            }
            let pending = e.pr().is_some_and(gh::Pr::pending);
            match gh::decide(e.last, e.busy, e.stale, e.forced, pending, self.window_active, now) {
                Refresh::Full => self.github_fetch(path, cx),
                Refresh::Poll => self.github_poll(path, cx),
                Refresh::None => {}
            }
        }
    }

    fn github_fetch(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(e) = self.github.prs.get_mut(&path) else {
            return;
        };
        (e.busy, e.stale, e.forced, e.last) = (true, false, false, Some(Instant::now()));
        let branch = e.branch.clone();
        cx.spawn(async move |this, cx| {
            let (root, b) = (path.clone(), branch.clone());
            let found = cx
                .background_spawn(async move {
                    let (remote, slug) = gh::resolve(&root, &b)?;
                    let status = gh::fetch_status(&slug, &b);
                    let origin = worktree::origin_for(&root).unwrap_or(root);
                    Some((remote, slug, origin, status))
                })
                .await;
            this.update(cx, |this, cx| {
                let Some(e) = this.github.prs.get_mut(&path).filter(|e| e.branch == branch) else {
                    return;
                };
                e.busy = false;
                match found {
                    Some((remote, slug, origin, status)) => {
                        e.target = Some((remote, slug));
                        e.origin = Some(origin);
                        e.etag = None;
                        e.status = Some(status);
                    }
                    None => (e.target, e.origin, e.status) = (None, None, None),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The conditional checks request while checks are pending.
    fn github_poll(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(e) = self.github.prs.get_mut(&path) else {
            return;
        };
        let (Some((_, slug)), Some(pr)) = (e.target.clone(), e.pr()) else {
            return;
        };
        let (sha, etag) = (pr.head_oid.clone(), e.etag.clone());
        (e.busy, e.last) = (true, Some(Instant::now()));
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_spawn(async move { gh::poll_checks(&slug, &sha, etag.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                let Some(e) = this.github.prs.get_mut(&path) else {
                    return;
                };
                e.busy = false;
                if let Ok((gh::Conditional::Fresh { etag, .. }, runs)) = answer
                    && let Some(Ok(status)) = &mut e.status
                    && let Some(pr) = &mut status.pr
                {
                    e.etag = etag;
                    pr.checks = gh::merge_checks(&pr.checks, runs);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    // ---------- pull request card ----------

    /// The card under a repository's toolbar. None when the remote is not GitHub or nothing is known yet.
    pub(super) fn render_pr(&self, ix: usize, repo: &ws_git::Repo, cx: &Context<Self>) -> Option<AnyElement> {
        let e = self.github.prs.get(&repo.path).filter(|e| e.branch == repo.branch)?;
        let card = div()
            .mx(px(10.))
            .mb(px(6.))
            .px(px(8.))
            .py(px(6.))
            .rounded(px(theme::RADIUS_CONTROL))
            .bg(theme::group())
            .flex()
            .flex_col()
            .gap(px(4.))
            .text_size(px(theme::TEXT_SMALL));
        let path = repo.path.clone();
        let card = match &e.status {
            None if e.busy => card.child(caption(tr("github.loading"))),
            None => return None,
            Some(Err(error)) => {
                let retry = path.clone();
                card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().flex_1().min_w(px(0.)).child(status_line(error.clone(), true)))
                        .child(chip(("pr-retry", ix), tr("github.retry"), false).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.github_stale(Some(&retry), true);
                                this.github_tick(cx);
                            },
                        ))),
                )
            }
            Some(Ok(status)) => match &status.pr {
                Some(pr) => card.child(self.render_pr_body(ix, &path, e, status, pr, cx)),
                None => {
                    let default = status.default_branch.as_deref() == Some(repo.branch.as_str());
                    let open = path.clone();
                    card.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(icon("git-pull-request", 13., theme::text_muted()))
                            .child(
                                div()
                                    .flex_1()
                                    .text_color(theme::text_muted())
                                    .child(tr(if merge_requests(e.target.as_ref()) { "github.no_mr" } else { "github.no_pr" })),
                            )
                            .when(!default && self.github.form.is_none(), |d| {
                                let is_opening = self.github.opening.as_ref() == Some(&path);
                                let label = create_label(merge_requests(e.target.as_ref()));
                                d.child(chip(("pr-create", ix), label, true).when(is_opening, |b| b.opacity(0.5)).on_click(cx.listener(
                                    move |this, _, window, cx| this.open_pr_form(open.clone(), None, window, cx),
                                )))
                            }),
                    )
                }
            },
        };
        let card = card
            .children(self.render_pr_form(&path, cx))
            .children(e.note.as_ref().map(|n| match n {
                Ok(text) => status_line(text.clone(), false),
                Err(error) => status_line(error.clone(), true),
            }))
            .when(e.working, |d| d.child(caption(tr("app.git.running"))));
        Some(card.into_any_element())
    }

    fn render_pr_body(
        &self,
        ix: usize,
        path: &Path,
        e: &Entry,
        status: &gh::Status,
        pr: &gh::Pr,
        cx: &Context<Self>,
    ) -> Div {
        let (state_icon, color, state_key) = state_look(pr.state);
        let url = pr.url.clone();
        let live = matches!(pr.state, PrState::Open | PrState::Draft);
        let (pass, fail, pending) = pr.counts();
        let head = div()
            .id(("pr-title", ix))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(4.))
            .cursor_pointer()
            .hover(|s| s.bg(theme::row_hover()))
            .tooltip(tip(tr("github.open_browser")))
            .on_click(cx.listener(move |this, _, window, cx| this.open_in_browser_tab(url.clone(), window, cx)))
            .child(icon(state_icon, 13., color))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .child(format!("{}{} {}", if merge_requests(e.target.as_ref()) { "!" } else { "#" }, pr.number, pr.title)),
            )
            .child(div().flex_shrink_0().text_color(theme::text_muted()).child(tr(state_key)));
        let count = |name: &'static str, n: usize, c: Rgba| {
            div()
                .flex()
                .items_center()
                .gap(px(3.))
                .child(icon(name, 12., c))
                .child(n.to_string())
        };
        let facts = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .text_size(px(11.))
            .text_color(theme::text_secondary())
            .when(!pr.checks.is_empty(), |d| {
                d.child(count("circle-check", pass, theme::added()))
                    .when(fail > 0, |d| d.child(count("circle-x", fail, theme::deleted())))
                    .when(pending > 0, |d| d.child(count("clock", pending, theme::text_muted())))
            })
            .children(review_label(pr.review.as_deref()))
            .when(!pr.threads.is_empty(), |d| {
                d.child(count("message-square", pr.threads.len(), theme::text_muted()))
            });
        let p = path.to_path_buf();
        let actions = div()
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .child({
                let p = p.clone();
                chip(("pr-files", ix), tr("github.files"), false)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_pr_files(&p, cx)))
            })
            .when(fail > 0, |d| {
                let p = p.clone();
                d.child(
                    chip(("pr-send-checks", ix), tr("github.send_checks"), false)
                        .on_click(cx.listener(move |this, _, window, cx| this.send_failing_checks(&p, window, cx))),
                )
            })
            .when(!pr.threads.is_empty(), |d| {
                let p = p.clone();
                d.child(
                    chip(("pr-send-review", ix), tr("github.send_review"), false)
                        .on_click(cx.listener(move |this, _, window, cx| this.send_review(&p, window, cx))),
                )
            });
        // Merge is destructive and outward-visible: a second, red button confirms it.
        let merge_label = match status.merge {
            gh::Merge::Squash => tr("github.merge.squash"),
            gh::Merge::Merge => tr("github.merge.merge"),
            gh::Merge::Rebase => tr("github.merge.rebase"),
        };
        let merge = (pr.state == PrState::Open).then(|| {
            let (a, b) = (p.clone(), p.clone());
            let asked = (pr.number, pr.head_oid.clone(), pr.base.clone(), status.merge);
            if e.confirm_merge.as_ref() == Some(&asked) {
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(div().flex_1().min_w(px(0.)).truncate().child(tr_args(
                        "github.merge.confirm",
                        &[("n", &pr.number), ("base", &pr.base)],
                    )))
                    .child(
                        chip(("pr-merge-yes", ix), merge_label, false)
                            .bg(theme::deleted())
                            .text_color(gpui_kit::white())
                            .on_click(cx.listener(move |this, _, _, cx| this.merge_pr(&a, cx))),
                    )
                    .child(chip(("pr-merge-no", ix), tr("common.cancel"), false).on_click(cx.listener(
                        move |this, _, _, cx| {
                            if let Some(e) = this.github.prs.get_mut(&b) {
                                e.confirm_merge = None;
                            }
                            cx.notify();
                        },
                    )))
            } else {
                div().flex().child(
                    chip(("pr-merge", ix), tr("github.merge"), false).on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(e) = this.github.prs.get_mut(&a) {
                            e.confirm_merge = Some(asked.clone());
                        }
                        cx.notify();
                    })),
                )
            }
        });
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(head)
            .when(live, |d| d.child(facts).child(actions))
            .children(merge.filter(|_| !e.working))
            .children(self.render_pr_files(ix, path, e, cx))
    }

    /// The pull request's files; one opens in the Git panel's diff view with the review comments.
    fn render_pr_files(&self, ix: usize, path: &Path, e: &Entry, cx: &Context<Self>) -> Option<Div> {
        let files = e.files.as_ref()?;
        let list = div().flex().flex_col().pt(px(2.));
        let files = match files {
            Err(error) => return Some(list.child(status_line(error.clone(), true))),
            Ok(files) if files.is_empty() => return Some(list.child(caption(tr("app.git.no_diff")))),
            Ok(files) => files,
        };
        let open = self.scm.diff.as_ref().filter(|d| d.repo == path && d.group == Group::Pr);
        Some(list.children(files.iter().enumerate().map(|(i, file)| {
            let (repo, f) = (path.to_path_buf(), file.clone());
            let shown = open.filter(|d| d.path == *file);
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id(SharedString::from(format!("pr-file-{ix}-{i}")))
                        .h(px(22.))
                        .px(px(4.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::row_hover()))
                        .when(shown.is_some(), |d| d.bg(theme::selection()))
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_pr_diff(&repo, &f, cx)))
                        .child(icon(crate::icons::file(file).0, 12., theme::text_muted()))
                        .child(div().min_w(px(0.)).truncate().child(file.clone())),
                )
                .children(shown.map(|view| self.render_diff(view, cx).mx(px(0.))))
        })))
    }

    fn toggle_pr_files(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(e) = self.github.prs.get_mut(path) else {
            return;
        };
        if e.files.take().is_some() {
            cx.notify();
            return;
        }
        let (Some((remote, _)), Some(pr)) = (e.target.clone(), e.pr()) else {
            return;
        };
        let (root, base, key) = (path.to_path_buf(), pr.base.clone(), path.to_path_buf());
        cx.spawn(async move |this, cx| {
            let files = cx
                .background_spawn(async move { gh::pr_files(&root, &remote, &base) })
                .await;
            this.update(cx, |this, cx| {
                if let Some(e) = this.github.prs.get_mut(&key) {
                    e.files = Some(files);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn toggle_pr_diff(&mut self, repo: &Path, file: &str, cx: &mut Context<Self>) {
        if self
            .scm
            .diff
            .as_ref()
            .is_some_and(|d| d.repo == repo && d.path == file && d.group == Group::Pr)
        {
            self.scm.diff = None;
            cx.notify();
            return;
        }
        let Some(e) = self.github.prs.get(repo) else {
            return;
        };
        let (Some((remote, _)), Some(pr)) = (e.target.clone(), e.pr()) else {
            return;
        };
        self.scm.diff = Some(DiffView {
            repo: repo.to_path_buf(),
            path: file.to_owned(),
            group: Group::Pr,
            text: None,
        });
        cx.notify();
        let (root, base, path) = (repo.to_path_buf(), pr.base.clone(), file.to_owned());
        cx.spawn(async move |this, cx| {
            let (r, p) = (root.clone(), path.clone());
            let text = cx
                .background_spawn(async move { gh::pr_file_diff(&r, &remote, &base, &p) })
                .await;
            this.update(cx, |this, cx| {
                if let Some(d) = &mut this.scm.diff
                    && d.repo == root
                    && d.path == path
                    && d.group == Group::Pr
                {
                    d.text = Some(text);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Review threads on a row of a pull request file diff, read-only, under that row.
    pub(super) fn review_notes(
        &self,
        repo: &Path,
        file: &str,
        group: Group,
        numbers: Option<(Option<usize>, Option<usize>)>,
    ) -> Vec<AnyElement> {
        let Some((old, new)) = numbers.filter(|_| group == Group::Pr) else {
            return Vec::new();
        };
        let Some(pr) = self.github.prs.get(repo).and_then(Entry::pr) else {
            return Vec::new();
        };
        pr.threads
            .iter()
            .filter(|t| t.path == file && t.line.is_some() && t.line == (if t.left { old } else { new }))
            .flat_map(|t| &t.comments)
            .map(|(who, body)| {
                div()
                    .ml(px(32.))
                    .my(px(3.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(theme::RADIUS_CONTROL))
                    .bg(theme::control())
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .font_family(theme::UI_FONT)
                    .child(div().flex_shrink_0().text_color(theme::text_muted()).child(format!("@{who}")))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .whitespace_normal()
                            .text_color(theme::text())
                            .child(body.clone()),
                    )
                    .into_any_element()
            })
            .collect()
    }

    // ---------- actions ----------

    fn merge_pr(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(e) = self.github.prs.get_mut(path) else {
            return;
        };
        let (Some((_, slug)), Some(Ok(status))) = (e.target.clone(), e.status.as_ref()) else {
            return;
        };
        let Some(pr) = &status.pr else {
            return;
        };
        let (number, method, head) = (pr.number, status.merge, pr.head_oid.clone());
        // A refresh can bring a new head between the question and this click.
        let asked = (number, head.clone(), pr.base.clone(), method);
        if e.confirm_merge.take() != Some(asked) {
            return cx.notify();
        }
        (e.working, e.note) = (true, None);
        crate::audit::event(Some(path), "github.merge", json!({ "pr": number }));
        let key = path.to_path_buf();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { gh::merge_pr(&slug, number, method, &head) })
                .await
                .map(|out| if out.is_empty() { tr("github.merged").to_owned() } else { out });
            this.update(cx, |this, cx| {
                if let Some(e) = this.github.prs.get_mut(&key) {
                    (e.working, e.note) = (false, Some(result));
                }
                this.github_stale(Some(&key), true);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The innermost workspace that holds `repo`, or else one whose panel lists it (a workspace on a folder
    /// inside the repository). Never just the active one: that can be another project by now.
    fn workspace_of(&self, repo: &Path) -> Option<usize> {
        let all = || self.workspaces.iter().enumerate();
        let lists = |w: usize| self.workspaces.get(w).is_some_and(|ws| ws.repos.iter().any(|r| r.path == repo));
        all()
            .filter(|(_, ws)| repo.starts_with(&ws.root))
            .max_by_key(|(_, ws)| ws.root.components().count())
            .map(|(w, _)| w)
            .or_else(|| Some(self.active_workspace).filter(|w| lists(*w)))
            .or_else(|| all().map(|(w, _)| w).find(|w| lists(*w)))
    }

    /// Types `prompt` into the agent working in `repo` (its worktree workspace), or else the
    /// workspace's focused agent, the same way diff line comments go. False when no agent took it.
    fn send_to_repo_agent(
        &mut self,
        repo: &Path,
        what: &str,
        prompt: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !crate::policy::current().editor_agent_actions() {
            self.alert(tr("policy.off"), String::new(), false);
            return false;
        }
        let Some(tab) = self
            .workspace_of(repo)
            .and_then(|w| self.agent_sessions(w, cx).first().map(|(tab, _)| *tab))
        else {
            self.alert(tr("app.git.no_agent"), String::new(), false);
            return false;
        };
        if self.user_first(tab, cx) {
            return false;
        }
        // What was sent where, not the logs or comments.
        crate::audit::event(Some(repo), "github.send", json!({ "what": what, "route": "session" }));
        self.type_into_session(tab, prompt, cx);
        if let Some((w, t)) = self.find_tab(tab) {
            self.select_tab(w, t);
            self.focus_active(window, cx);
        }
        cx.notify();
        true
    }

    fn send_review(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.github.prs.get(path).and_then(Entry::pr).map(gh::review_prompt) else {
            return;
        };
        self.send_to_repo_agent(path, "review", prompt, window, cx);
    }

    /// Fetches the failed jobs' log tails, then sends them like `send_review`.
    fn send_failing_checks(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.github.prs.get_mut(path) else {
            return;
        };
        let (Some((_, slug)), Some(pr)) = (e.target.clone(), e.pr().cloned()) else {
            return;
        };
        (e.working, e.note) = (true, None);
        let key = path.to_path_buf();
        cx.spawn_in(window, async move |this, cx| {
            let runs = pr.failed_runs(3);
            let s = slug.clone();
            let logs = cx
                .background_spawn(async move { gh::failed_logs(&s, &runs) })
                .await;
            this.update_in(cx, |this, window, cx| {
                if let Some(e) = this.github.prs.get_mut(&key) {
                    e.working = false;
                }
                let prompt = gh::checks_prompt(&slug, &pr, &logs);
                this.send_to_repo_agent(&key, "checks", prompt, window, cx);
            })
            .ok();
        })
        .detach();
    }

    // ---------- create ----------

    /// Opens the form with a title and body from the branch's commits (and the issue, if any), once they are read
    /// in the background.
    pub(super) fn open_pr_form(
        &mut self,
        repo: PathBuf,
        issue: Option<(u64, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((branch, false)) = ws_git::head_branch(&repo) else {
            return;
        };
        if self.github.opening.is_some() {
            return;
        }
        self.github.opening = Some(repo.clone());
        cx.notify();
        let default = self
            .github
            .prs
            .get(&repo)
            .and_then(|e| e.status.as_ref()?.as_ref().ok()?.default_branch.clone());
        let (at, on) = (repo.clone(), branch.clone());
        let keys = window.focused(cx);
        let read = cx.background_spawn(async move { read_draft(&at, &on, default) });
        cx.spawn_in(window, async move |this, cx| {
            let draft = read.await;
            this.update_in(cx, |this, window, cx| {
                this.github.opening = None;
                cx.notify();
                if this.workspace_of(&repo).is_none() {
                    return;
                }
                // The user may type elsewhere by now.
                let takes_keys = window.focused(cx) == keys;
                match draft {
                    Some(draft) => this.show_pr_form(repo, branch, draft, issue, takes_keys, window, cx),
                    None => this.alert(tr("github.failed"), tr("github.no_repo"), true),
                }
            })
            .ok();
        })
        .detach();
    }

    fn show_pr_form(
        &mut self,
        repo: PathBuf,
        branch: String,
        draft: Draft,
        issue: Option<(u64, String)>,
        takes_keys: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Draft { base, bases, commits } = draft;
        let (title, body) = gh::pr_draft(&commits, issue.as_ref().map(|(n, t)| (*n, t.as_str())));
        let title_input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("github.create.title")));
        title_input.update(cx, |s, cx| s.set_value(title, window, cx));
        let body_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 10)
                .placeholder(tr("github.create.body"))
        });
        body_input.update(cx, |s, cx| s.set_value(body, window, cx));
        if takes_keys {
            title_input.read(cx).focus_handle(cx).focus(window, cx);
        }
        self.github.form = Some(Form {
            repo,
            branch,
            title: title_input,
            body: body_input,
            base,
            bases,
            draft: false,
            issue: issue.map(|(n, _)| n),
            error: None,
            busy: false,
        });
        cx.notify();
    }

    fn render_pr_form(&self, path: &Path, cx: &Context<Self>) -> Option<Div> {
        let form = self.github.form.as_ref().filter(|f| f.repo == path)?;
        let draft = form.draft;
        let (place, probe) = menu::place_probe();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .pt(px(4.))
                .child(Input::new(&form.title))
                .child(Textarea::new(&form.body))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(caption(tr("github.create.base")))
                        .child(
                            chip("pr-form-base", form.base.clone(), false)
                                .child(icon("chevrons-up-down", 11., theme::text_muted()))
                                .child(probe)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        let Some(form) = &this.github.form else { return };
                                        let entries = form
                                            .bases
                                            .iter()
                                            .map(|b| {
                                                let pick = b.clone();
                                                let entry = item(b.clone(), move |this: &mut Self, _, cx| {
                                                    if let Some(f) = &mut this.github.form {
                                                        f.base = pick.clone();
                                                    }
                                                    cx.notify();
                                                });
                                                menu::checked(entry, *b == form.base)
                                            })
                                            .collect();
                                        let menu = Menu::below_left(place.get(), entries);
                                        this.open_control_menu("pr-form-base", menu, cx);
                                    }),
                                ),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .id("pr-form-draft")
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(f) = &mut this.github.form {
                                        f.draft = !f.draft;
                                    }
                                    cx.notify();
                                }))
                                .child(caption(tr("github.create.draft")))
                                .child(crate::motion::switch(draft)),
                        ),
                )
                .children(form.error.clone().map(|e| status_line(e, true)))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(4.))
                        .child(chip("pr-form-cancel", tr("common.cancel"), false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.github.form = None;
                                cx.notify();
                            },
                        )))
                        .child(
                            chip("pr-form-create", create_label(merge_requests(self.github.prs.get(path).and_then(|e| e.target.as_ref()))), true)
                                .when(form.busy, |d| d.opacity(0.5))
                                .on_click(cx.listener(|this, _, _, cx| this.submit_pr_form(cx))),
                        ),
                ),
        )
    }

    fn submit_pr_form(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &mut self.github.form else {
            return;
        };
        if form.busy {
            return;
        }
        let title = form.title.read(cx).value().trim().to_owned();
        let body = form.body.read(cx).value().to_string();
        let (repo, base, draft, issue) = (form.repo.clone(), form.base.clone(), form.draft, form.issue);
        let branch = form.branch.clone();
        (form.busy, form.error) = (true, None);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (root, on) = (repo.clone(), branch.clone());
            let checked = cx
                .background_spawn(async move {
                    crate::as_shown::still_on(&root, Some(&on))?;
                    gh::resolve(&root, &on).map(|(_, slug)| slug).ok_or_else(|| tr("github.no_repo").to_owned())
                })
                .await;
            let root = repo.clone();
            let result = match checked {
                Ok(slug) => {
                    crate::audit::event(Some(&repo), "github.create", json!({ "draft": draft, "issue": issue }));
                    // Checks the branch again right before the push.
                    let create = async move { gh::create_pr(&root, &slug, &branch, &base, &title, &body, draft) };
                    cx.background_spawn(create).await
                }
                Err(error) => Err(error),
            };
            this.update(cx, |this, cx| {
                // The user may have closed the form, or opened another one.
                let form = this.github.form.as_mut().filter(|f| f.busy && f.repo == repo);
                match result {
                    Ok(url) => {
                        if form.is_some() {
                            this.github.form = None;
                        }
                        if let Some(n) = issue {
                            this.github.queue.done.retain(|(i, _)| i.number != n);
                        }
                        if let Some(e) = this.github.prs.get_mut(&repo) {
                            e.note = Some(Ok(url));
                        }
                    }
                    Err(error) => {
                        if let Some(f) = form {
                            (f.busy, f.error) = (false, Some(error));
                        }
                    }
                }
                this.github_stale(Some(&repo), true);
                if let Some(ws) = this.workspaces.iter_mut().find(|ws| ws.root == repo) {
                    ws.repos_stale = true;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---------- issues ----------

    /// Before the Git panel draws: the search field needs a window to be made.
    pub(super) fn prepare_github(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.github.issues.search.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("github.issues.search")));
            cx.subscribe(&input, |this, _, event, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.fetch_issues(cx);
                }
            })
            .detach();
            self.github.issues.search = Some(input);
        }
        self.github_tick(cx);
    }

    /// The repository the Issues list is for: the shortcut target or the workspace's first repository. Drawing asks
    /// for it, so it is what the last refresh found (`github_fetch`).
    fn issues_repo(&self) -> Option<(PathBuf, gh::Slug)> {
        let ws = &self.workspaces[self.active_workspace];
        let path = self
            .shortcut_target
            .clone()
            .or_else(|| ws.repos.first().map(|r| r.path.clone()))?;
        let entry = self.github.prs.get(&path)?;
        let (_, slug) = entry.target.clone()?;
        Some((entry.origin.clone()?, slug))
    }

    fn fetch_issues(&mut self, cx: &mut Context<Self>) {
        let Some((origin, slug)) = self.issues_repo() else {
            return;
        };
        let search = self
            .github
            .issues
            .search
            .as_ref()
            .map(|i| i.read(cx).value().to_string())
            .unwrap_or_default();
        let mine = self.github.issues.mine;
        self.github.issues.busy = true;
        self.github.issues.repo = Some(origin.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let list = cx
                .background_spawn(async move { gh::list_issues(&slug, mine, &search) })
                .await
                .map(|list| {
                    list.into_iter()
                        .map(|i| gh::Issue { origin: origin.clone(), ..i })
                        .collect()
                });
            this.update(cx, |this, cx| {
                (this.github.issues.busy, this.github.issues.list) = (false, Some(list));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The Issues section at the end of the Git panel, with the agent queue.
    pub(super) fn render_issues(&self, cx: &Context<Self>) -> Option<Div> {
        let (origin, _) = self.issues_repo()?;
        let issues = &self.github.issues;
        let q = &self.github.queue;
        let header = div()
            .id("issues-head")
            .h(px(26.))
            .mx(px(4.))
            .px(px(6.))
            .mt(px(6.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|s| s.bg(theme::row_hover()))
            .on_click(cx.listener(|this, _, _, cx| {
                this.github.issues.open = !this.github.issues.open;
                if this.github.issues.open && this.github.issues.list.is_none() {
                    this.fetch_issues(cx);
                }
                cx.notify();
            }))
            .child(icon(if issues.open { "chevron-down" } else { "chevron-right" }, 12., theme::text_muted()))
            .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(tr("github.issues")))
            .when(!q.waiting.is_empty() || q.taken() > 0, |d| {
                d.child(caption(tr_args(
                    "github.queue.count",
                    &[("running", &q.taken()), ("waiting", &q.waiting.len())],
                )))
            });
        let body = issues.open.then(|| {
            let segment = |label: &'static str, mine: bool| {
                let on = issues.mine == mine;
                div()
                    .id(label)
                    .h(px(theme::CONTROL_H))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(5.))
                    .text_size(px(theme::TEXT_SMALL))
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::segment_on()).font_weight(FontWeight::MEDIUM))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.github.issues.mine = mine;
                        this.fetch_issues(cx);
                    }))
                    .child(label)
            };
            let list = match &issues.list {
                None => vec![caption(tr("github.loading")).into_any_element()],
                Some(Err(error)) => vec![status_line(error.clone(), true).into_any_element()],
                Some(Ok(list)) if list.is_empty() => vec![caption(tr("github.issues.none")).into_any_element()],
                Some(Ok(list)) => list
                    .iter()
                    .map(|issue| {
                        let (open, start) = (issue.url.clone(), issue.clone());
                        let n = issue.number;
                        let state = if q.has_started(n) {
                            Some(tr("github.queue.running"))
                        } else if q.waiting.iter().any(|i| i.number == n) {
                            Some(tr("github.queue.waiting"))
                        } else {
                            None
                        };
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .id(SharedString::from(format!("issue-{n}")))
                                    .flex_1()
                                    .min_w(px(0.))
                                    .h(px(24.))
                                    .px(px(4.))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme::row_hover()))
                                    .tooltip(tip(tr("github.open_browser")))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_in_browser_tab(open.clone(), window, cx)
                                    }))
                                    .child(div().flex_shrink_0().text_color(theme::text_muted()).child(format!("#{n}")))
                                    .child(div().min_w(px(0.)).truncate().child(issue.title.clone())),
                            )
                            .child(match state {
                                Some(label) => caption(label).into_any_element(),
                                None => chip(SharedString::from(format!("issue-start-{n}")), tr("github.issues.start"), false)
                                    .tooltip(tip(tr("github.issues.start_tip")))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.start_issue(start.clone(), None, window, cx).ok();
                                    }))
                                    .into_any_element(),
                            })
                            .into_any_element()
                    })
                    .collect(),
            };
            div()
                .px(px(10.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .gap(px(2.))
                        .p(px(2.))
                        .rounded(px(7.))
                        .bg(theme::segment_track())
                        .child(segment(tr("github.issues.mine"), true))
                        .child(segment(tr("github.issues.all"), false)),
                )
                .children(issues.search.as_ref().map(Input::new))
                .when(issues.busy, |d| d.opacity(0.6))
                .children(list)
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(header)
                .children(body)
                .children(self.render_queue(&origin, cx)),
        )
    }

    /// Waiting issues (cancellable) and finished ones with "Create PR".
    fn render_queue(&self, origin: &Path, cx: &Context<Self>) -> Option<Div> {
        let q = &self.github.queue;
        let waiting: Vec<&gh::Issue> = q.waiting.iter().filter(|i| i.origin == origin).collect();
        let done: Vec<&(gh::Issue, PathBuf)> = q.done.iter().filter(|(i, _)| i.origin == origin).collect();
        if waiting.is_empty() && done.is_empty() {
            return None;
        }
        let mr = self.issues_repo().is_some_and(|(_, s)| s.kind.merge_requests());
        let row = |n: u64, title: &str| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().flex_shrink_0().text_color(theme::text_muted()).child(format!("#{n}")))
                .child(div().flex_1().min_w(px(0.)).truncate().child(title.to_owned()))
        };
        Some(
            div()
                .px(px(10.))
                .pt(px(4.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .text_size(px(theme::TEXT_SMALL))
                .when(!waiting.is_empty(), |d| d.child(caption(tr("github.queue.waiting"))))
                .children(waiting.into_iter().map(|i| {
                    let n = i.number;
                    row(n, &i.title).child(
                        chip(SharedString::from(format!("queue-cancel-{n}")), tr("common.cancel"), false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.github.queue.cancel(n);
                                cx.notify();
                            }),
                        ),
                    )
                }))
                .when(!done.is_empty(), |d| d.child(caption(tr("github.queue.done"))))
                .children(done.into_iter().map(|(i, dir)| {
                    let (n, title, dir) = (i.number, i.title.clone(), dir.clone());
                    row(n, &i.title).child(
                        chip(SharedString::from(format!("queue-pr-{n}")), create_label(mr), true)
                            .when(self.github.opening.as_ref() == Some(&dir), |b| b.opacity(0.5))
                            .on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.create_pr_for_issue(dir.clone(), n, title.clone(), window, cx)
                            }),
                        ),
                    )
                })),
        )
    }

    /// Goes to the issue's worktree and opens "Create PR" there with `Refs #n`.
    fn create_pr_for_issue(&mut self, dir: PathBuf, n: u64, title: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(w) = self.workspaces.iter().position(|ws| ws.root == dir) {
            self.select_tab(w, 0);
        }
        self.jump_panel(Panel::SourceControl, cx);
        self.open_pr_form(dir, Some((n, title)), window, cx);
    }

    /// "Start" on an issue: queue it and start it now if a slot is free. `by` is the command that asked; without
    /// it, the user did.
    pub(super) fn start_issue(
        &mut self,
        issue: gh::Issue,
        by: Option<Caller>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if worktree::max_agents() == 0 {
            self.alert(tr("policy.off"), String::new(), false);
            return Err(tr("policy.off").into());
        }
        let n = issue.number;
        if !self.github.queue.push(issue) {
            return Err(tr_args("github.queue.already", &[("n", &n)]));
        }
        // Also forgets who asked for an issue that was cancelled.
        match by {
            Some(by) => self.github.asked_by.insert(n, by),
            None => self.github.asked_by.remove(&n),
        };
        self.run_issue_queue(window, cx);
        cx.notify();
        Ok(())
    }

    /// Starts waiting issues while fewer agents than the concurrency limit run. Called on every
    /// frame, because starting a terminal needs the window, and on a timer, because a hidden window draws none.
    pub(super) fn run_issue_queue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while let Some(issue) = self.github.queue.next(worktree::max_agents()) {
            let n = issue.number;
            // It may start long after the command that asked for it.
            let by = self.github.asked_by.remove(&n);
            if let Err(error) = self.launch_issue(issue, by, window, cx) {
                self.issue_failed(n, error);
            }
        }
    }

    fn issue_failed(&mut self, n: u64, error: String) {
        self.github.queue.failed(n);
        self.alert(tr_args("github.issue.failed", &[("n", &n)]), error, true);
    }

    /// The default agent setting, if the policy allows it and it is installed.
    fn issue_agent(&self) -> Result<&'static str, String> {
        let agent = match self.settings.editor_agent {
            "codex" => "codex",
            "claude" => "claude",
            _ if crate::agent_bin::find("claude").is_none() && crate::agent_bin::find("codex").is_some() => "codex",
            _ => "claude",
        };
        if !crate::policy::current().agent_allowed(agent) {
            return Err(tr("policy.off").into());
        }
        let found = crate::agent_bin::find(agent);
        #[cfg(test)]
        let found = test_ui::fake_program(agent).or(found);
        found.ok_or_else(|| tr("github.issue.no_agent").to_owned())?;
        Ok(agent)
    }

    /// A worktree and branch for the issue, a terminal tab there named `#n`, and the agent in it
    /// with the issue as its prompt. The issue runs, or failed, once the worktree is made in the background.
    fn launch_issue(
        &mut self,
        issue: gh::Issue,
        by: Option<Caller>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let agent = self.issue_agent()?;
        let origin = issue.origin.clone();
        let w = self
            .workspaces
            .iter()
            .position(|ws| ws.root == origin)
            .unwrap_or(self.active_workspace);
        let shell = self
            .settings_for(w)
            .shell
            .or_else(|| std::env::var("SHELL").ok())
            .unwrap_or_default();
        let line = worktree::prompt_line(agent, &shell).ok_or_else(|| tr("worktree.error.shell"))?;
        let prompt = gh::issue_prompt(&issue);
        worktree::check_prompt(&prompt)?;
        let (n, title, at) = (issue.number, issue.title.clone(), origin.clone());
        let add = move || {
            let branch = gh::free_branch(n, &title, |b| {
                worktree::dir_for(&at, b).exists()
                    || ws_git::quiet_git(&at)
                        .args(["rev-parse", "--verify", "-q", &format!("refs/heads/{b}")])
                        .output()
                        .is_ok_and(|o| o.status.success())
            });
            worktree::add_in(&at, Some(&branch), None)
        };
        let (starting, settled) = smol::channel::bounded(1);
        self.github.launches.insert(n, settled);
        let repo = origin.clone();
        let opened = move |this: &mut Self, made: Result<(PathBuf, String), String>, window: &mut Window, cx: &mut Context<Self>| {
            this.github.launches.remove(&n);
            match made {
                Ok((dir, branch)) => {
                    let value = this.open_worktree(&repo, dir, &branch, Some(line), Some(&prompt), false, window, cx);
                    let tab = value["tab"].as_u64().unwrap_or_default() as usize;
                    if let Some(t) = this.tab_mut(tab) {
                        t.title = Some(format!("#{n}"));
                    }
                    // The issue text is someone else's and stays out of the audit log.
                    let detail = json!({ "issue": n, "agent": agent });
                    record_for(by.as_ref(), Some(&repo), "issue.start", detail);
                    this.github.queue.started(issue, tab, Instant::now());
                }
                Err(error) => this.issue_failed(n, error),
            }
            drop(starting);
        };
        self.worktree_job(&origin, vec![origin.clone()], add, opened, window, cx).detach();
        Ok(())
    }

    /// Frees the slots of issue agents that ended: tab closed, agent exited, or never started.
    fn issue_upkeep(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let looks: Vec<(usize, Option<bool>)> = self
            .github
            .queue
            .running
            .iter()
            .map(|r| {
                let here = self.find_tab(r.tab).map(|(w, t)| &self.workspaces[w].tabs[t]).map(|t| {
                    t.terminal
                        .as_ref()
                        .is_some_and(|term| Self::terminal_cli(term, cx).is_some())
                });
                (r.tab, here)
            })
            .collect();
        let mut ended = Vec::new();
        for (tab, here) in looks {
            let Some(run) = self.github.queue.running.iter_mut().find(|r| r.tab == tab) else {
                continue;
            };
            match here {
                None => ended.push(tab),
                Some(true) => run.seen = true,
                Some(false) if run.seen || now.duration_since(run.started) > gh::START_GRACE => ended.push(tab),
                Some(false) => {}
            }
        }
        for tab in ended {
            self.issue_turn_done(tab);
            cx.notify();
        }
    }

    /// An issue agent finished its turn (or ended): its slot frees and its worktree is offered
    /// "Create PR".
    pub(super) fn issue_turn_done(&mut self, tab: usize) {
        let dir = self.find_tab(tab).map(|(w, _)| self.workspaces[w].root.clone());
        self.github.queue.finish(tab, dir);
    }

    // ---------- `cozzle pr` and `cozzle issue` ----------

    /// The folder a command is about: where the terminal that called is, or the workspace in view.
    pub(super) fn caller_dir(&self, caller: Option<(usize, usize)>, cx: &App) -> PathBuf {
        let ws = &self.workspaces[self.caller_workspace(caller)];
        let tab = caller.and_then(|(_, t)| ws.tabs.get(t));
        let cwd = tab.map(|tab| {
            let shell = tab.terminal.as_ref().and_then(|term| term.read(cx).cwd().map(Path::to_path_buf));
            shell.unwrap_or_else(|| tab.cwd.clone())
        });
        cwd.unwrap_or_else(|| ws.root.clone())
    }

    /// `cozzle pr status|checks|comments`. Git and `gh` run in the background.
    pub(super) fn pr_command(
        &mut self,
        args: &commands::Args,
        caller: Option<(usize, usize)>,
        reply: crate::ipc::Reply,
        cx: &mut Context<Self>,
    ) -> Answer {
        let dir = self.caller_dir(caller, cx);
        // A status the panel read within the poll gap is answered without a request.
        let is_fresh = |e: &Entry| !e.stale && e.last.is_some_and(|t| t.elapsed() < gh::POLL_GAP);
        let fresh = self.github.prs.iter().filter(|(_, e)| is_fresh(e));
        let mut known: HashMap<PathBuf, (String, gh::Status)> = fresh
            .filter_map(|(root, e)| Some((root.clone(), (e.branch.clone(), e.status.clone()?.ok()?))))
            .collect();
        let what = args.word(1).unwrap_or("status").to_owned();
        cx.background_spawn(async move {
            let answer: Result<Value, String> = (|| {
                let (root, branch) = repo_at(&dir)?;
                if !matches!(what.as_str(), "status" | "checks" | "comments") {
                    return Err("pr status|checks|comments|create|merge".into());
                }
                let (_, slug) = gh::resolve(&root, &branch).ok_or_else(|| tr("github.no_repo").to_owned())?;
                let status = match known.remove(&root) {
                    Some((on, status)) if on == branch => status,
                    _ => gh::fetch_status(&slug, &branch)?,
                };
                let Some(pr) = status.pr else {
                    return Ok(json!({ "branch": branch, "pr": null }));
                };
                Ok(match what.as_str() {
                    "checks" => {
                        let logs = gh::failed_logs(&slug, &pr.failed_runs(3));
                        json!({ "pr": pr.number, "failed": pr_json(&pr)["checks"]["failed_names"], "logs": logs.iter().map(|(run, log)| json!({ "run": run, "log": log })).collect::<Vec<_>>() })
                    }
                    "comments" => json!({
                        "pr": pr.number,
                        "unresolved": pr.threads.iter().map(|t| json!({
                            "path": t.path,
                            "line": t.line,
                            "comments": t.comments.iter().map(|(a, b)| json!({ "author": a, "body": b })).collect::<Vec<_>>(),
                        })).collect::<Vec<_>>(),
                    }),
                    _ => json!({ "branch": branch, "pr": pr_json(&pr) }),
                })
            })();
            reply.try_send(answer).ok();
        })
        .detach();
        Answer::Later
    }

    /// `cozzle issue list|start|queue`. Git and `gh` run in the background.
    pub(super) fn issue_command(
        &mut self,
        args: &commands::Args,
        caller: Option<(usize, usize)>,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let (args, dir) = (args.clone(), self.caller_dir(caller, cx));
        let by = Caller::now(self.caller_id(caller));
        let found = cx.background_spawn(async move { read_issues(&args, &dir) });
        cx.spawn_in(window, async move |this, cx| {
            let failed = |_| tr("github.failed").to_owned();
            let answer = match found.await {
                Err(error) => Err(error),
                Ok(Found::List(list)) => Ok(list),
                Ok(Found::Queue) => this.update(cx, |this, _| this.queue_json()).map_err(failed),
                Ok(Found::Start(n, issue)) => {
                    let asked: Result<_, String> = this
                        .update_in(cx, |this, window, cx| {
                            this.start_issue(issue, Some(by), window, cx)?;
                            Ok(this.github.launches.get(&n).cloned())
                        })
                        .unwrap_or_else(|_| Err(tr("github.failed").into()));
                    match asked {
                        Err(error) => Err(error),
                        Ok(launch) => {
                            // Without one, it waits for a free slot.
                            if let Some(launch) = launch {
                                launch.recv().await.ok();
                            }
                            this.update(cx, |this, _| {
                                let tab = this.github.queue.running.iter().find(|r| r.issue.number == n).map(|r| r.tab);
                                json!({ "issue": n, "started": tab.is_some(), "tab": tab })
                            })
                            .map_err(failed)
                        }
                    }
                }
            };
            reply.try_send(answer).ok();
        })
        .detach();
        Answer::Later
    }

    fn queue_json(&self) -> Value {
        let queue = &self.github.queue;
        json!({
            "starting": queue.starting.iter().map(|i| i.number).collect::<Vec<_>>(),
            "running": queue.running.iter().map(|r| json!({ "issue": r.issue.number, "tab": r.tab })).collect::<Vec<_>>(),
            "waiting": queue.waiting.iter().map(|i| i.number).collect::<Vec<_>>(),
            "done": queue.done.iter().map(|(i, _)| i.number).collect::<Vec<_>>(),
        })
    }
}

/// The repository that holds `dir`, and the branch it is on. Runs git.
pub(super) fn repo_at(dir: &Path) -> Result<(PathBuf, String), String> {
    let root = ws_git::repo_top(dir).ok_or_else(|| tr("worktree.error.no_repo").to_owned())?;
    match ws_git::head_branch(&root) {
        Some((branch, false)) => Ok((root, branch)),
        _ => Err(tr("github.no_branch").into()),
    }
}

/// What git and `gh` told an `issue` command.
enum Found {
    List(Value),
    /// The window knows the queue.
    Queue,
    /// The number that was asked for, and the issue to start.
    Start(u64, gh::Issue),
}

/// Runs git and `gh` for `issue_command`, called in `dir`.
fn read_issues(args: &commands::Args, dir: &Path) -> Result<Found, String> {
    let (root, branch) = repo_at(dir)?;
    let (_, slug) = gh::resolve(&root, &branch).ok_or_else(|| tr("github.no_repo").to_owned())?;
    match args.word(1) {
        Some("list") => {
            let search = args.flags.get("--search").map_or("", String::as_str);
            let list = gh::list_issues(&slug, args.has("--mine"), search)?;
            let entry = |i: &gh::Issue| json!({ "number": i.number, "title": i.title, "url": i.url });
            Ok(Found::List(list.iter().map(entry).collect()))
        }
        Some("queue") => Ok(Found::Queue),
        Some("start") => {
            let number = args.word(2).and_then(|w| w.trim_start_matches('#').parse::<u64>().ok());
            let n = number.ok_or("issue start <number>")?;
            let issue = gh::view_issue(&slug, n)?;
            let origin = worktree::origin_for(&root).unwrap_or(root);
            Ok(Found::Start(n, gh::Issue { origin, ..issue }))
        }
        _ => Err("issue list [--mine] [--search <text>] | start <number> | queue".into()),
    }
}

fn pr_json(pr: &gh::Pr) -> Value {
    let (passed, failed, pending) = pr.counts();
    json!({
        "number": pr.number,
        "title": pr.title,
        "url": pr.url,
        "state": match pr.state {
            PrState::Draft => "draft",
            PrState::Open => "open",
            PrState::Merged => "merged",
            PrState::Closed => "closed",
        },
        "base": pr.base,
        "review": pr.review,
        "unresolved": pr.threads.len(),
        "checks": {
            "passed": passed,
            "failed": failed,
            "pending": pending,
            "failed_names": pr.checks.iter().filter(|c| c.state == CheckState::Fail).map(|c| c.name.clone()).collect::<Vec<_>>(),
        },
    })
}

#[cfg(test)]
#[path = "github_view_tests.rs"]
mod tests;
