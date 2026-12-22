//! 우측 패널의 소스 제어. 저장소마다 브랜치·동기화 도구, 커밋 칸, 병합 변경·올린 변경·변경 묶음을 보인다.
//! git 동작은 `scm.rs`에 있다. 상태는 몇 초마다 다시 읽고, 동작이 끝나면 바로 다시 읽는다.

use std::collections::{HashMap, HashSet};

use gpui_kit::component::input::{Textarea, TextareaState};

use super::*;
use crate::editor_agent::{self as ea, LineComment};
use crate::git_ops;
use crate::scm;
use crate::workspace::Change;

/// 저장소 안의 변경 묶음.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Group {
    /// 병합 충돌로 손봐야 하는 파일.
    Merge,
    /// 커밋할 목록에 올린 변경.
    Staged,
    /// 아직 올리지 않은 변경(새 파일 포함).
    Changes,
    /// A file of the branch's pull request, against its base (`github_view`).
    Pr,
}

impl Group {
    fn label(self) -> &'static str {
        match self {
            Group::Merge => tr("app.git.merge_changes"),
            Group::Staged => tr("app.git.staged_changes"),
            Group::Changes => tr("app.git.changes"),
            Group::Pr => tr("github.files"),
        }
    }

    fn holds(self, change: &Change) -> bool {
        match self {
            Group::Merge => change.conflict(),
            Group::Staged => change.in_index(),
            Group::Changes => change.in_tree(),
            Group::Pr => false,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Group::Merge => "merge",
            Group::Staged => "staged",
            Group::Changes => "changes",
            Group::Pr => "pr",
        }
    }
}

/// 커밋한 뒤 이어서 할 일.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Then {
    Nothing,
    Push,
    Sync,
}

/// 파일 줄 아래 펼친 비교 보기 하나.
pub(super) struct DiffView {
    pub(super) repo: PathBuf,
    pub(super) path: String,
    pub(super) group: Group,
    /// None while reading.
    pub(super) text: Option<Result<String, String>>,
}

/// A file diff: repository, path and group.
type DiffKey = (PathBuf, String, Group);

#[derive(Default)]
pub(super) struct ScmView {
    pub(super) diff: Option<DiffView>,
    /// Comments waiting to go to the agent, per file diff. In memory only, so they outlive
    /// closing the diff but not the app.
    comments: HashMap<DiffKey, Vec<LineComment>>,
    /// The comment being written: its diff, first and last row, and field.
    draft: Option<(DiffKey, usize, usize, Entity<InputState>)>,
    /// 접은 묶음(저장소, 묶음).
    folded: HashSet<(PathBuf, Group)>,
    /// 새 브랜치 이름을 적는 저장소와 칸, 이름 오류.
    new_branch: Option<(PathBuf, Entity<InputState>, Option<String>)>,
    /// Git looks whether that name can be used.
    is_checking_name: bool,
    /// The repository whose branches are read for its menu. On a server that takes a while.
    reading_branches: Option<PathBuf>,
    /// 커밋 칸에 지금 적힌 안내 글의 브랜치. 브랜치가 바뀌면 안내 글을 다시 쓴다.
    placeholders: HashMap<PathBuf, String>,
}

/// 묶음에 따른 줄의 상태 글자. `status_mark`가 읽는 글자로 바꾼다.
fn mark_code(change: &Change, group: Group) -> char {
    match group {
        Group::Merge => 'C',
        Group::Pr => 'M',
        Group::Staged => match change.staged {
            'A' | 'C' => 'A',
            'D' => 'D',
            'R' => 'R',
            _ => 'M',
        },
        Group::Changes => match change.unstaged {
            _ if change.staged == '?' => 'U',
            'D' => 'D',
            'A' => 'A',
            'R' => 'R',
            _ => 'M',
        },
    }
}

/// (파일 이름, 저장소 안 폴더). 새 폴더(`dir/`)는 끝의 `/`를 이름에 남긴다.
fn split_path(path: &str) -> (String, String) {
    let trimmed = path.trim_end_matches('/');
    let slash = if trimmed.len() < path.len() { "/" } else { "" };
    match trimmed.rsplit_once('/') {
        Some((dir, name)) => (format!("{name}{slash}"), dir.to_owned()),
        None => (path.to_owned(), String::new()),
    }
}

/// 커밋 칸 안내 글. 단축키와 브랜치를 넣는다.
fn placeholder(branch: &str) -> String {
    let keys = shortcuts::hint(tr("shortcuts.commit")).unwrap_or_default();
    tr_args(
        "app.git.message_placeholder",
        &[("keys", &keys), ("branch", &branch)],
    )
}

/// Names one repository's menu control (`open_control_menu`). By path: rows move when the list changes.
fn repo_control(name: &str, repo: &Path) -> SharedString {
    format!("{name}:{}", repo.display()).into()
}

/// 작은 아이콘 단추. 툴팁에 이름을 보인다.
fn tool(id: impl Into<ElementId>, name: &str, label: String) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(22.))
        .min_w(px(22.))
        .px(px(3.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(3.))
        .flex_shrink_0()
        .rounded(px(5.))
        .cursor_pointer()
        .hover(|s| s.bg(theme::selection()))
        .tooltip(move |_, cx| cx.new(|_| Tip(label.clone().into())).into())
        .child(icon(name, 13., theme::text_secondary()))
}

impl CozzleApp {
    /// 소스 제어 칸들을 그리기 전에: 저장소마다 여러 줄 커밋 칸을 만들고, 브랜치가 바뀌면 안내 글을 고친다.
    pub(super) fn prepare_commit_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let repos: Vec<(PathBuf, String)> = self.workspaces[self.active_workspace]
            .repos
            .iter()
            .map(|r| (r.path.clone(), r.branch.clone()))
            .collect();
        for (path, branch) in repos {
            if !self.commit_inputs.contains_key(&path) {
                let input = cx.new(|cx| {
                    TextareaState::new(window, cx)
                        .auto_grow(1, 8)
                        .placeholder(placeholder(&branch))
                });
                let repo = path.clone();
                // ⌘↩는 단축키 표의 커밋으로 가지만, 칸이 먼저 받으면 여기서 커밋한다.
                cx.subscribe(&input, move |this, _, event, cx| {
                    if let InputEvent::PressEnter {
                        secondary: true, ..
                    } = event
                    {
                        this.commit(repo.clone(), cx);
                    }
                })
                .detach();
                self.commit_inputs.insert(path.clone(), input);
                self.scm.placeholders.insert(path, branch);
            } else if self.scm.placeholders.get(&path) != Some(&branch) {
                if let Some(input) = self.commit_inputs.get(&path) {
                    let text = placeholder(&branch);
                    input.update(cx, |state, cx| state.set_placeholder(text, window, cx));
                }
                self.scm.placeholders.insert(path, branch);
            }
        }
    }

    /// 커밋한다. 메시지가 비면(고쳐 쓰기는 빼고) 알린다. 끝나면 `then`대로 올리거나 동기화한다.
    pub(super) fn commit_then(
        &mut self,
        repo: PathBuf,
        then: Then,
        amend: bool,
        cx: &mut Context<Self>,
    ) {
        self.last_repo = Some(repo.clone());
        let message = self
            .commit_inputs
            .get(&repo)
            .map(|i| i.read(cx).value().trim().to_owned())
            .unwrap_or_default();
        if message.is_empty() && !amend {
            if self.panel != Panel::SourceControl {
                self.alert_at(
                    Some(crate::notify::Target::Git(repo.clone())),
                    tr_args("app.git.not_committed", &[("repo", &repo_name(&repo))]),
                    tr("app.git.need_message"),
                    true,
                );
            }
            self.git_result
                .insert(repo, Err(tr("app.git.need_message").into()));
            cx.notify();
            return;
        }
        self.run_git(
            repo,
            move |root| {
                let out = scm::commit(root, &message, amend)?;
                match then {
                    Then::Nothing => Ok(out),
                    Then::Push => scm::push(root),
                    Then::Sync => scm::sync(root),
                }
            },
            true,
            cx,
        );
    }

    /// 마지막 커밋을 고쳐 쓸지 묻고 고쳐 쓴다.
    fn confirm_amend(&mut self, repo: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let answer = window.prompt(
            PromptLevel::Warning,
            tr("app.git.amend_confirm"),
            Some(tr("app.git.amend_detail")),
            &[tr("app.git.amend"), tr("common.cancel")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update(cx, |this, cx| {
                    this.commit_then(repo, Then::Nothing, true, cx)
                });
            }
        })
        .detach();
    }

    /// 올리지 않은 변경을 버릴지 묻고 버린다. 되돌릴 수 없어 늘 묻는다.
    fn confirm_discard(
        &mut self,
        repo: PathBuf,
        changes: Vec<Change>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changes: Vec<Change> = changes.into_iter().filter(Change::in_tree).collect();
        let Some(first) = changes.first() else {
            return;
        };
        let text = if changes.len() > 1 {
            tr_args("app.git.discard_all_confirm", &[("n", &changes.len())])
        } else if first.staged == '?' {
            tr_args(
                "app.git.delete_confirm",
                &[("name", &split_path(&first.path).0)],
            )
        } else {
            tr_args(
                "app.git.discard_confirm",
                &[("name", &split_path(&first.path).0)],
            )
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &text,
            Some(tr("app.git.discard_detail")),
            &[tr("app.git.discard"), tr("common.cancel")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update(cx, |this, cx| {
                    this.run_git_quiet(repo, move |root| scm::discard(root, &changes), cx)
                });
            }
        })
        .detach();
    }

    fn stage(&mut self, repo: PathBuf, changes: Vec<Change>, cx: &mut Context<Self>) {
        self.run_git_quiet(repo, move |root| scm::stage(root, &changes), cx);
    }

    fn unstage(&mut self, repo: PathBuf, changes: Vec<Change>, cx: &mut Context<Self>) {
        self.run_git_quiet(repo, move |root| scm::unstage(root, &changes), cx);
    }

    /// 파일 줄 아래 비교 보기를 펼치거나 접는다. 내용은 뒤에서 읽는다.
    fn toggle_diff(&mut self, repo: PathBuf, change: Change, group: Group, cx: &mut Context<Self>) {
        if self
            .scm
            .diff
            .as_ref()
            .is_some_and(|d| d.repo == repo && d.path == change.path && d.group == group)
        {
            self.scm.diff = None;
            cx.notify();
            return;
        }
        self.scm.diff = Some(DiffView {
            repo: repo.clone(),
            path: change.path.clone(),
            group,
            text: None,
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (root, path) = (repo.clone(), change.path.clone());
            let text = cx
                .background_spawn(async move { scm::diff(&root, &change, group == Group::Staged) })
                .await;
            this.update(cx, |this, cx| {
                if let Some(d) = &mut this.scm.diff
                    && d.repo == repo
                    && d.path == path
                    && d.group == group
                {
                    d.text = Some(text);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Opens the branch menu below `place`, once the branches are read in the background: switch to an existing
    /// branch or start a new one.
    fn open_branch_menu(&mut self, repo: PathBuf, place: Bounds<Pixels>, cx: &mut Context<Self>) {
        // The press may have ended when the menu opens, so look now whether it closed the menu.
        let is_shut = self.is_shut_by_press(&repo_control("scm-branch", &repo).into());
        if is_shut || self.scm.reading_branches.is_some() {
            return;
        }
        self.scm.reading_branches = Some(repo.clone());
        cx.notify();
        let root = repo.clone();
        let read = cx.background_spawn(async move { scm::branches(&root) });
        cx.spawn(async move |this, cx| {
            let names = read.await;
            this.update(cx, |this, cx| {
                this.scm.reading_branches = None;
                cx.notify();
                let shown = this.workspaces[this.active_workspace].repos.iter().find(|r| r.path == repo);
                let current = shown.map(|r| r.branch.clone());
                // The user may look elsewhere by now.
                let is_in_view = this.panel == Panel::SourceControl && this.menu.is_none();
                if let Some(current) = current.filter(|_| is_in_view) {
                    this.show_branch_menu(repo, names, &current, place, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn show_branch_menu(
        &mut self,
        repo: PathBuf,
        names: Vec<String>,
        current: &str,
        place: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let control = repo_control("scm-branch", &repo);
        let mut entries: Vec<menu::Entry<Self>> = names
            .into_iter()
            .map(|name| {
                let (root, op) = (repo.clone(), git_ops::Op::Checkout(name.clone()));
                let is_current = name == current;
                let entry = item(name, move |this: &mut Self, _, cx| {
                    let op = op.clone();
                    this.run_git_quiet(root.clone(), move |root| git_ops::run(root, &op), cx)
                });
                menu::checked(entry, is_current)
            })
            .collect();
        if !entries.is_empty() {
            entries.push(separator());
        }
        entries.push(item(
            tr("app.git.new_branch"),
            move |this: &mut Self, window, cx| this.start_new_branch(repo.clone(), window, cx),
        ));
        self.open_control_menu(control, Menu::below_left(place, entries), cx);
    }

    fn start_new_branch(&mut self, repo: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("app.git.branch_name")));
        cx.subscribe(&input, |this, _, event, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.submit_new_branch(cx)
            }
        })
        .detach();
        input.read(cx).focus_handle(cx).focus(window, cx);
        self.scm.new_branch = Some((repo, input, None));
        cx.notify();
    }

    fn submit_new_branch(&mut self, cx: &mut Context<Self>) {
        let Some((repo, input, _)) = self.scm.new_branch.clone().filter(|_| !self.scm.is_checking_name) else {
            return;
        };
        let name = input.read(cx).value().trim().to_owned();
        self.scm.is_checking_name = true;
        cx.notify();
        let (root, asked) = (repo.clone(), name.clone());
        let check = cx.background_spawn(async move { git_ops::check_name(&root, &asked, git_ops::NameKind::Branch) });
        cx.spawn(async move |this, cx| {
            let checked = check.await;
            this.update(cx, |this, cx| {
                this.scm.is_checking_name = false;
                cx.notify();
                // The field may be closed by now, or another one open.
                let Some((_, _, error)) = this.scm.new_branch.as_mut().filter(|(_, field, _)| *field == input) else {
                    return;
                };
                if let Err(reason) = checked {
                    *error = Some(reason);
                    return;
                }
                this.scm.new_branch = None;
                this.run_git_quiet(repo, move |root| scm::new_branch(root, &name), cx);
            })
            .ok();
        })
        .detach();
    }

    /// 워크스페이스 안의 저장소마다 묶음 하나. 바뀐 게 있는 저장소가 위, 없는 것은 접혀 아래.
    pub(super) fn render_changes(&self, cx: &Context<Self>) -> impl IntoElement {
        let ws = &self.workspaces[self.active_workspace];
        let many = ws.repos.len() > 1;
        let mut repos: Vec<&ws_git::Repo> = ws.repos.iter().collect();
        repos.sort_by_key(|r| r.changes.is_empty());
        let target = self.shortcut_target.as_ref();
        let loading = ws.repos_stale || ws.repos_busy;
        let root = ws.root.clone();
        let busy = self.git_busy.contains(&root);
        let unreachable = self.remote_repos_status(cx);
        let offline = unreachable.is_some();
        div()
            .flex()
            .flex_col()
            .pb(px(8.))
            .children(unreachable)
            .when(ws.repos.is_empty() && loading && !offline, |d| {
                d.child(note(tr("app.git.loading_repos")))
            })
            // 저장소가 없으면 워크스페이스 폴더를 저장소로 만들 수 있게 한다.
            .when(ws.repos.is_empty() && !loading && !offline, |d| {
                d.child(note(tr("app.git.no_repo"))).child(
                    div().px(px(10.)).child(
                        div()
                            .id("scm-init")
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .bg(theme::accent())
                            .text_color(theme::text())
                            .font_weight(FontWeight::MEDIUM)
                            .cursor_pointer()
                            .when(busy, |b| b.opacity(0.5))
                            .child(tr("app.git.init"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run_git_quiet(root.clone(), scm::init, cx)
                            })),
                    ),
                )
            })
            .children(repos.into_iter().enumerate().map(|(ix, repo)| {
                let is_target = target.is_some_and(|t| *t == repo.path);
                self.render_repo(ix, repo, many, is_target, cx)
            }))
            .children(self.render_issues(cx))
    }

    fn render_repo(
        &self,
        ix: usize,
        repo: &ws_git::Repo,
        many: bool,
        is_target: bool,
        cx: &Context<Self>,
    ) -> Div {
        let path = repo.path.clone();
        let folded = self.repo_folded(repo, many);
        let busy = self.git_busy.contains(&path);
        let toggle_path = path.clone();
        let header = div()
            .id(("repo-head", ix))
            .h(px(30.))
            .mx(px(4.))
            .px(px(6.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(6.))
            .hover(|s| s.bg(rgba(0xFFFFFF0F)))
            .when(many, |d| d.cursor_pointer())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.last_repo = Some(toggle_path.clone());
                if many && !this.repo_toggled.remove(&toggle_path) {
                    this.repo_toggled.insert(toggle_path.clone());
                }
                cx.notify();
            }))
            .when(many, |d| {
                d.child(icon(
                    if folded {
                        "chevron-right"
                    } else {
                        "chevron-down"
                    },
                    12.,
                    theme::text_muted(),
                ))
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(repo.rel.clone()),
            )
            // 접혀 있으면 브랜치를 머리에, 펼치면 아래 도구 줄에 보인다.
            .when(folded, |d| {
                d.child(icon("git-branch", 11., theme::text_muted())).child(
                    div()
                        .min_w(px(0.))
                        .max_w(px(120.))
                        .truncate()
                        .text_size(px(11.))
                        .text_color(theme::text_secondary())
                        .child(repo.branch.clone()),
                )
            })
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.))
                    .text_color(theme::text_muted())
                    .child(if repo.changes.is_empty() {
                        tr("app.git.no_changes").to_owned()
                    } else {
                        repo.changes.len().to_string()
                    }),
            );
        div()
            .flex()
            .flex_col()
            .pt(px(6.))
            .child(header)
            .when(!folded, |d| {
                d.child(self.render_toolbar(ix, repo, busy, cx))
                    .children(self.render_pr(ix, repo, cx))
                    .children(self.render_new_branch(repo, cx))
                    .child(self.render_commit_box(ix, repo, busy, is_target, cx))
                    .children(
                        [Group::Merge, Group::Staged, Group::Changes]
                            .into_iter()
                            .filter_map(|group| self.render_group(ix, repo, group, cx)),
                    )
            })
    }

    /// 브랜치 단추와 동기화·가져오기·당겨오기·올리기, 나머지는 ⋯ 메뉴.
    fn render_toolbar(
        &self,
        ix: usize,
        repo: &ws_git::Repo,
        busy: bool,
        cx: &Context<Self>,
    ) -> Div {
        let path = repo.path.clone();
        let run = |op: fn(&Path) -> Result<String, String>| {
            let path = path.clone();
            cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                this.run_git(path.clone(), op, false, cx)
            })
        };
        let branch_path = path.clone();
        let more_path = path.clone();
        let (branch_place, branch_probe) = menu::place_probe();
        let (more_place, more_probe) = menu::place_probe();
        let sync_label = if repo.ahead > 0 || repo.behind > 0 {
            tr_args(
                "app.git.sync_counts",
                &[("behind", &repo.behind), ("ahead", &repo.ahead)],
            )
        } else {
            tr("app.git.sync").to_owned()
        };
        let mut sync = tool(("scm-sync", ix), "refresh-cw", sync_label).on_click(run(scm::sync));
        if repo.ahead > 0 || repo.behind > 0 {
            sync = sync.child(
                div()
                    .text_size(px(11.))
                    .text_color(theme::text_secondary())
                    .child(format!("{}↓ {}↑", repo.behind, repo.ahead)),
            );
        }
        let push_label = match shortcuts::hint(tr("shortcuts.push")) {
            Some(keys) => format!("{}   {keys}", tr("app.git.push")),
            None => tr("app.git.push").to_owned(),
        };
        div()
            .mx(px(10.))
            .mb(px(4.))
            .flex()
            .items_center()
            .gap(px(2.))
            .when(busy, |d| d.opacity(0.5))
            .child(
                div()
                    .id(("scm-branch", ix))
                    .flex_1()
                    .min_w(px(0.))
                    .h(px(22.))
                    .px(px(4.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::selection()))
                    .tooltip(tip(tr("app.git.switch_branch")))
                    .child(icon("git-branch", 12., theme::text_muted()))
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(12.))
                            .text_color(theme::text_secondary())
                            .child(repo.branch.clone()),
                    )
                    .child(if self.scm.reading_branches.as_ref() == Some(&path) {
                        spinner(("scm-branch-busy", ix), 10., theme::text_muted()).into_any_element()
                    } else {
                        icon("chevron-down", 10., theme::text_muted()).into_any_element()
                    })
                    .child(branch_probe)
                    .drawn_as(|| "scm-branch".into())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.open_branch_menu(branch_path.clone(), branch_place.get(), cx)
                        }),
                    ),
            )
            .child(sync)
            .child(
                tool(
                    ("scm-fetch", ix),
                    "cloud-download",
                    tr("graph.action.fetch").into(),
                )
                .on_click(run(|root| git_ops::run(root, &git_ops::Op::Fetch))),
            )
            .child(
                tool(
                    ("scm-pull", ix),
                    "arrow-down",
                    tr("graph.action.pull").into(),
                )
                .on_click(run(scm::pull)),
            )
            .child(tool(("scm-push", ix), "arrow-up", push_label).on_click(run(scm::push)))
            .child(
                tool(("scm-more", ix), "ellipsis", tr("app.git.more").into()).child(more_probe).drawn_as(|| "scm-more".into()).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        let stash = |op: git_ops::Op| {
                            let root = more_path.clone();
                            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                                let op = op.clone();
                                this.run_git(
                                    root.clone(),
                                    move |root| git_ops::run(root, &op),
                                    false,
                                    cx,
                                )
                            }
                        };
                        let entries = vec![
                            item(tr("graph.action.stash"), stash(git_ops::Op::Stash)),
                            item(tr("graph.action.pop"), stash(git_ops::Op::Pop)),
                        ];
                        let control = repo_control("scm-more", &more_path);
                        this.open_control_menu(control, Menu::below_left(more_place.get(), entries), cx);
                    }),
                ),
            )
    }

    fn render_new_branch(&self, repo: &ws_git::Repo, cx: &Context<Self>) -> Option<Div> {
        let (_, input, error) = self
            .scm
            .new_branch
            .as_ref()
            .filter(|(r, _, _)| *r == repo.path)?;
        Some(
            div()
                .mx(px(10.))
                .mb(px(6.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().flex_1().min_w(px(0.)).child(Input::new(input)))
                        .child(
                            div()
                                .id("scm-branch-cancel")
                                .px(px(8.))
                                .h(px(24.))
                                .flex()
                                .items_center()
                                .rounded(px(6.))
                                .bg(theme::selection())
                                .cursor_pointer()
                                .text_size(px(12.))
                                .child(tr("common.cancel"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.scm.new_branch = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("scm-branch-create")
                                .px(px(8.))
                                .h(px(24.))
                                .flex()
                                .items_center()
                                .rounded(px(6.))
                                .bg(theme::accent())
                                .cursor_pointer()
                                .text_size(px(12.))
                                .child(tr("graph.name.create"))
                                .when(self.scm.is_checking_name, |d| d.opacity(0.5))
                                .on_click(cx.listener(|this, _, _, cx| this.submit_new_branch(cx))),
                        ),
                )
                .children(error.clone().map(|e| status_line(e, true))),
        )
    }

    fn render_commit_box(
        &self,
        ix: usize,
        repo: &ws_git::Repo,
        busy: bool,
        is_target: bool,
        cx: &Context<Self>,
    ) -> Div {
        let path = repo.path.clone();
        let label = tr("shortcuts.commit");
        // 단축키가 이 저장소로 가면 툴팁에 키도 보인다.
        let text = match is_target.then(|| shortcuts::hint(label)).flatten() {
            Some(keys) => format!("{label} · {}   {keys}", repo.name),
            None => format!("{label} · {}", repo.name),
        };
        let (commit_path, menu_path) = (path.clone(), path.clone());
        let (place, probe) = menu::place_probe();
        let primary = |id: &'static str| {
            div()
                .id((id, ix))
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::accent())
                .text_color(theme::text())
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .when(busy, |b| b.opacity(0.5))
        };
        div()
            .px(px(10.))
            .pb(px(4.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(
                self.commit_inputs
                    .get(&path)
                    .map(|input| div().key_context("CommitBox").child(Textarea::new(input))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(1.))
                    .child(
                        primary("repo-commit")
                            .flex_1()
                            .gap(px(6.))
                            .rounded_l(px(6.))
                            .tooltip(move |_, cx| cx.new(|_| Tip(text.clone().into())).into())
                            .child(icon("check", 13., theme::text()))
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.commit(commit_path.clone(), cx)
                            })),
                    )
                    .child(
                        primary("repo-commit-more")
                            .w(px(26.))
                            .rounded_r(px(6.))
                            .tooltip(tip(tr("app.git.commit_options")))
                            .child(icon("chevron-down", 12., theme::text()))
                            .child(probe)
                            .drawn_as(|| "repo-commit-more".into())
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    let then = |then: Then| {
                                        let repo = menu_path.clone();
                                        move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                                            this.commit_then(repo.clone(), then, false, cx)
                                        }
                                    };
                                    let amend = menu_path.clone();
                                    let entries = vec![
                                        item(tr("shortcuts.commit"), then(Then::Nothing)),
                                        item(tr("app.git.commit_push"), then(Then::Push)),
                                        item(tr("app.git.commit_sync"), then(Then::Sync)),
                                        separator(),
                                        item(tr("app.git.amend"), move |this: &mut Self, window, cx| {
                                            this.confirm_amend(amend.clone(), window, cx)
                                        }),
                                    ];
                                    let control = repo_control("repo-commit-more", &menu_path);
                                    this.open_control_menu(control, Menu::below_left(place.get(), entries), cx);
                                }),
                            ),
                    ),
            )
            .when(busy, |d| d.child(status_line(tr("app.git.running").into(), false)))
            .children(self.git_result.get(&path).map(|result| match result {
                Ok(out) => status_line(
                    out.lines().next().unwrap_or(tr("common.done")).to_owned(),
                    false,
                ),
                Err(error) => status_line(error.clone(), true),
            }))
            .when(repo.changes.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::text_muted())
                        .child(tr("app.git.no_changes")),
                )
            })
    }

    /// 묶음 머리(이름·개수·묶음 동작)와 그 안의 파일들. 비었으면 그리지 않는다.
    fn render_group(
        &self,
        ix: usize,
        repo: &ws_git::Repo,
        group: Group,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let changes: Vec<&Change> = repo.changes.iter().filter(|c| group.holds(c)).collect();
        if changes.is_empty() {
            return None;
        }
        let path = repo.path.clone();
        let folded = self.scm.folded.contains(&(path.clone(), group));
        let all: Vec<Change> = changes.iter().map(|c| (*c).clone()).collect();
        let name: SharedString = format!("scm-group-{ix}-{}", group.key()).into();
        let action = |id: &'static str, icon_name: &str, label: &'static str| {
            tool((id, ix), icon_name, label.into())
                .invisible()
                .group_hover(name.clone(), |s| s.visible())
        };
        let mut actions = Vec::new();
        if group == Group::Changes {
            let (repo, all) = (path.clone(), all.clone());
            actions.push(
                action("scm-discard-all", "undo-2", tr("app.git.discard_all")).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.confirm_discard(repo.clone(), all.clone(), window, cx)
                    }),
                ),
            );
        }
        if group == Group::Staged {
            let (repo, all) = (path.clone(), all.clone());
            actions.push(
                action("scm-unstage-all", "minus", tr("app.git.unstage_all")).on_click(
                    cx.listener(move |this, _, _, cx| this.unstage(repo.clone(), all.clone(), cx)),
                ),
            );
        } else {
            let (repo, all) = (path.clone(), all.clone());
            actions.push(
                action("scm-stage-all", "plus", tr("app.git.stage_all")).on_click(
                    cx.listener(move |this, _, _, cx| this.stage(repo.clone(), all.clone(), cx)),
                ),
            );
        }
        let fold_path = path.clone();
        let head = div()
            .id(name.clone())
            .group(name.clone())
            .h(px(24.))
            .mx(px(4.))
            .px(px(6.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|s| s.bg(rgba(0xFFFFFF0F)))
            .on_click(cx.listener(move |this, _, _, cx| {
                let key = (fold_path.clone(), group);
                if !this.scm.folded.remove(&key) {
                    this.scm.folded.insert(key);
                }
                cx.notify();
            }))
            .child(icon(
                if folded {
                    "chevron-right"
                } else {
                    "chevron-down"
                },
                11.,
                theme::text_muted(),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::text_secondary())
                    .child(group.label()),
            )
            .children(actions)
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(6.))
                    .rounded_full()
                    .bg(theme::selection())
                    .text_size(px(10.))
                    .text_color(theme::text_secondary())
                    .child(changes.len().to_string()),
            );
        Some(div().flex().flex_col().child(head).when(!folded, |d| {
            d.children(
                changes
                    .iter()
                    .enumerate()
                    .map(|(row, change)| self.render_change(ix, row, repo, change, group, cx)),
            )
        }))
    }

    /// 파일 한 줄: 이름과 흐린 폴더, 올리면 보이는 동작, 상태 글자. 누르면 아래에 비교 보기를 펼친다.
    fn render_change(
        &self,
        ix: usize,
        row: usize,
        repo: &ws_git::Repo,
        change: &Change,
        group: Group,
        cx: &Context<Self>,
    ) -> Div {
        let (letter, color, tip_key) = status_mark(mark_code(change, group));
        let (name, dir) = split_path(&change.path);
        let file = repo.path.join(&change.path);
        let root = repo.path.clone();
        let id = format!("scm-row-{ix}-{}-{row}", group.key());
        let hover: SharedString = id.clone().into();
        let open_diff = self
            .scm
            .diff
            .as_ref()
            .filter(|d| d.repo == root && d.path == change.path && d.group == group);

        let action = |key: &str, icon_name: &str, label: &'static str| {
            tool(
                SharedString::from(format!("{id}-{key}")),
                icon_name,
                label.into(),
            )
            .invisible()
            .group_hover(hover.clone(), |s| s.visible())
        };
        let mut actions = Vec::new();
        if file.is_file() {
            let open = file.clone();
            actions.push(
                action("open", "file", tr("app.git.open_file")).on_click(cx.listener(
                    move |this, _, window, cx| this.open_file_from_menu(&open, false, window, cx),
                )),
            );
        }
        match group {
            Group::Pr => {}
            Group::Staged => {
                let (r, c) = (root.clone(), change.clone());
                actions.push(action("unstage", "minus", tr("app.git.unstage")).on_click(
                    cx.listener(move |this, _, _, cx| this.unstage(r.clone(), vec![c.clone()], cx)),
                ));
            }
            Group::Changes | Group::Merge => {
                if group == Group::Changes {
                    let (r, c) = (root.clone(), change.clone());
                    actions.push(action("discard", "undo-2", tr("app.git.discard")).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.confirm_discard(r.clone(), vec![c.clone()], window, cx)
                        }),
                    ));
                }
                let (r, c) = (root.clone(), change.clone());
                actions.push(action("stage", "plus", tr("app.git.stage")).on_click(
                    cx.listener(move |this, _, _, cx| this.stage(r.clone(), vec![c.clone()], cx)),
                ));
            }
        }

        let (click_root, click_change) = (root.clone(), change.clone());
        let (menu_root, menu_change) = (root.clone(), change.clone());
        let line = div()
            .id(SharedString::from(id.clone()))
            .group(hover.clone())
            .h(px(24.))
            .mx(px(4.))
            .pl(px(20.))
            .pr(px(6.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(6.))
            .cursor_pointer()
            .when(open_diff.is_some(), |d| d.bg(theme::selection()))
            .hover(|s| s.bg(rgba(0xFFFFFF0F)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_diff(click_root.clone(), click_change.clone(), group, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let entries = this.change_menu(&menu_root, &menu_change, group);
                    this.open_menu(event.position, entries, cx);
                }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .items_baseline()
                    .gap(px(6.))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_shrink_0()
                            .max_w_full()
                            .truncate()
                            .text_size(px(12.))
                            .when(change.staged == 'D' || change.unstaged == 'D', |d| {
                                d.line_through()
                            })
                            .child(name),
                    )
                    .when(!dir.is_empty(), |d| {
                        d.child(
                            div()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(11.))
                                .text_color(theme::text_muted())
                                .child(dir),
                        )
                    }),
            )
            .children(actions)
            .child(
                div()
                    .id(SharedString::from(format!("{id}-mark")))
                    .w(px(12.))
                    .flex_shrink_0()
                    .text_size(px(theme::TEXT_CAPTION))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color)
                    .tooltip(tip(tr(tip_key)))
                    .child(letter),
            );
        div()
            .flex()
            .flex_col()
            .child(line)
            .children(open_diff.map(|d| self.render_diff(d, cx)))
    }

    /// 파일 줄의 우클릭 메뉴.
    fn change_menu(&self, root: &Path, change: &Change, group: Group) -> Vec<menu::Entry<Self>> {
        let file = root.join(&change.path);
        let mut entries = Vec::new();
        if file.is_file() {
            let open = file.clone();
            entries.push(item(
                tr("app.git.open_file"),
                move |this: &mut Self, window, cx| {
                    this.open_file_from_menu(&open, false, window, cx)
                },
            ));
        }
        let (r, c) = (root.to_path_buf(), change.clone());
        entries.push(item(
            tr("app.git.open_changes"),
            move |this: &mut Self, _, cx| this.toggle_diff(r.clone(), c.clone(), group, cx),
        ));
        entries.push(separator());
        let (r, c) = (root.to_path_buf(), change.clone());
        if group == Group::Staged {
            entries.push(item(
                tr("app.git.unstage"),
                move |this: &mut Self, _, cx| this.unstage(r.clone(), vec![c.clone()], cx),
            ));
        } else {
            entries.push(item(tr("app.git.stage"), move |this: &mut Self, _, cx| {
                this.stage(r.clone(), vec![c.clone()], cx)
            }));
        }
        if group == Group::Changes {
            let (r, c) = (root.to_path_buf(), change.clone());
            entries.push(danger(
                tr("app.git.discard"),
                move |this: &mut Self, window, cx| {
                    this.confirm_discard(r.clone(), vec![c.clone()], window, cx)
                },
            ));
        }
        if change.staged == '?' {
            let (r, rel) = (
                root.to_path_buf(),
                change.path.trim_end_matches('/').to_owned(),
            );
            entries.push(item(tr("app.git.ignore"), move |this: &mut Self, _, cx| {
                let rel = rel.clone();
                this.run_git_quiet(r.clone(), move |root| scm::ignore(root, &rel), cx)
            }));
        }
        entries.extend(path_entries(
            file,
            Some(root.to_path_buf()),
            tr("common.copy_path"),
        ));
        entries
    }
}

impl CozzleApp {
    /// A click on a diff row's line number starts a comment there; with Shift it stretches the
    /// comment being written over the rows in between.
    fn comment_row(
        &mut self,
        key: DiffKey,
        row: usize,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if shift
            && let Some((k, first, last, _)) = &mut self.scm.draft
            && *k == key
        {
            (*first, *last) = ((*first).min(row), (*last).max(row));
            // The click on the line number took focus from the field.
            let input = self.scm.draft.as_ref().map(|d| d.3.clone());
            if let Some(input) = input {
                input.read(cx).focus_handle(cx).focus(window, cx);
            }
            cx.notify();
            return;
        }
        // Keep what was typed in the open field instead of dropping it.
        self.add_comment(cx);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("app.git.comment")));
        cx.subscribe(&input, |this, _, event, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.add_comment(cx);
            }
        })
        .detach();
        input.read(cx).focus_handle(cx).focus(window, cx);
        self.scm.draft = Some((key, row, row, input));
        cx.notify();
    }

    fn add_comment(&mut self, cx: &mut Context<Self>) {
        let Some((key, first, last, input)) = self.scm.draft.take() else {
            return;
        };
        let text = input.read(cx).value().trim().to_owned();
        let diff = self
            .scm
            .diff
            .as_ref()
            .filter(|d| d.repo == key.0 && d.path == key.1 && d.group == key.2)
            .and_then(|d| d.text.as_ref()?.as_ref().ok());
        match diff {
            Some(diff) if !text.is_empty() => {
                let comment = ea::comment_at(diff, first, last, &text);
                self.scm.comments.entry(key).or_default().push(comment);
            }
            // Nothing typed yet: keep the field open.
            _ => self.scm.draft = Some((key, first, last, input)),
        }
        cx.notify();
    }

    fn remove_comment(&mut self, key: &DiffKey, index: usize, cx: &mut Context<Self>) {
        if let Some(list) = self.scm.comments.get_mut(key) {
            if index < list.len() {
                list.remove(index);
            }
            if list.is_empty() {
                self.scm.comments.remove(key);
            }
        }
        cx.notify();
    }

    fn send_comments(&mut self, key: &DiffKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some(comments) = self.scm.comments.get(key).cloned() else {
            return;
        };
        if self.send_diff_comments(&key.0.join(&key.1), &comments, window, cx) {
            self.scm.comments.remove(key);
        }
    }

    /// The open diff. Added lines green, removed red, hunk headers dim; line numbers to comment
    /// on, and the comments under their rows.
    pub(super) fn render_diff(&self, view: &DiffView, cx: &Context<Self>) -> Div {
        let body = div()
            .mx(px(8.))
            .mb(px(4.))
            .px(px(8.))
            .py(px(6.))
            .rounded(px(6.))
            .bg(theme::group())
            .flex()
            .flex_col()
            .overflow_hidden()
            .text_size(px(11.))
            .font_family(theme::mono_font());
        let text = match &view.text {
            None => return body.child(status_line(tr("app.git.running").into(), false)),
            Some(Err(error)) => return body.child(status_line(error.clone(), true)),
            Some(Ok(text)) if text.trim().is_empty() => {
                return body.child(status_line(tr("app.git.no_diff").into(), false));
            }
            Some(Ok(text)) => text,
        };
        let key: DiffKey = (view.repo.clone(), view.path.clone(), view.group);
        let comments: &[LineComment] = self.scm.comments.get(&key).map_or(&[], Vec::as_slice);
        let draft = self.scm.draft.as_ref().filter(|d| d.0 == key);
        let numbers = ea::diff_numbers(text);
        let total = numbers.len();
        let shown = total.min(scm::MAX_DIFF_LINES);
        // A comment on a row past the cut, or on a diff that got shorter, shows under the last row.
        let under = |row: usize| row.min(shown.saturating_sub(1));
        let mut rows = Vec::new();
        for (row, (line, number)) in text.lines().zip(&numbers).take(shown).enumerate() {
            let color = match line.chars().next() {
                Some('+') => theme::added(),
                Some('-') => theme::deleted(),
                Some('@') | Some('\\') => theme::text_muted(),
                _ => theme::text_secondary(),
            };
            let picked = draft.is_some_and(|d| (d.1..=d.2).contains(&row));
            let pair = *number;
            let number = number.and_then(|(old, new)| new.or(old));
            let gutter = div()
                .id(SharedString::from(format!("scm-diff-line-{row}")))
                .w(px(32.))
                .flex_shrink_0()
                .pr(px(6.))
                .flex()
                .justify_end()
                .rounded(px(4.))
                .relative()
                .text_color(theme::text_muted())
                .when_some(number, |d, n| {
                    let key = key.clone();
                    d.child(crate::motion::hover_fill(theme::row_hover(), 4.))
                        .cursor_pointer()
                        .tooltip(tip(tr("app.git.comment")))
                        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                            let shift = event.modifiers().shift;
                            this.comment_row(key.clone(), row, shift, window, cx)
                        }))
                        .child(n.to_string())
                });
            rows.push(
                div()
                    .flex()
                    .when(picked, |d| d.bg(theme::selection()))
                    .child(gutter)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .whitespace_nowrap()
                            .truncate()
                            .text_color(color)
                            .child(if line.is_empty() {
                                " ".to_owned()
                            } else {
                                line.to_owned()
                            }),
                    )
                    .into_any_element(),
            );
            rows.extend(self.review_notes(&view.repo, &view.path, view.group, pair));
            for (i, comment) in comments.iter().enumerate() {
                if under(comment.last) == row {
                    rows.push(self.render_comment(&key, i, comment, cx));
                }
            }
            if let Some((_, _, last, input)) = draft
                && under(*last) == row
            {
                rows.push(render_draft(input, cx));
            }
        }
        body.children(rows)
            .when(total > scm::MAX_DIFF_LINES, |d| {
                d.child(status_line(
                    tr_args("app.git.diff_cut", &[("n", &(total - scm::MAX_DIFF_LINES))]),
                    false,
                ))
            })
            .when(!comments.is_empty(), |d| {
                d.child(
                    div()
                        .mt(px(6.))
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(px(8.))
                        .font_family(theme::UI_FONT)
                        .text_color(theme::text_secondary())
                        .child(tr_args("app.git.comments", &[("n", &comments.len())]))
                        .child(
                            comment_button("scm-comments-send", tr("editor.agent.send"), true)
                                .tooltip(tip(tr("app.git.comments_send")))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.send_comments(&key, window, cx)
                                })),
                        ),
                )
            })
    }

    /// A pending comment under its rows: the lines it covers, the text, and a remove button.
    fn render_comment(
        &self,
        key: &DiffKey,
        index: usize,
        comment: &LineComment,
        cx: &Context<Self>,
    ) -> AnyElement {
        let key = key.clone();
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
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(theme::text_muted())
                    .child(comment.lines.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .whitespace_normal()
                    .text_color(theme::text())
                    .child(comment.text.clone()),
            )
            .child(
                div()
                    .id(SharedString::from(format!("scm-comment-remove-{index}")))
                    .flex_shrink_0()
                    .p(px(2.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::control_hover()))
                    .tooltip(tip(tr("app.git.comment_remove")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.remove_comment(&key, index, cx)
                    }))
                    .child(icon("x", 12., theme::text_muted())),
            )
            .into_any_element()
    }
}

/// The field for the comment being written, with Cancel and Add.
fn render_draft(input: &Entity<InputState>, cx: &Context<CozzleApp>) -> AnyElement {
    div()
        .ml(px(32.))
        .my(px(4.))
        .flex()
        .items_center()
        .gap(px(6.))
        .font_family(theme::UI_FONT)
        .child(div().flex_1().w_full().min_w(px(0.)).child(Input::new(input)))
        .child(
            comment_button("scm-comment-cancel", tr("common.cancel"), false).on_click(
                cx.listener(|this, _, _, cx| {
                    this.scm.draft = None;
                    cx.notify();
                }),
            ),
        )
        .child(
            comment_button("scm-comment-add", tr("app.git.comment_add"), true)
                .on_click(cx.listener(|this, _, _, cx| this.add_comment(cx))),
        )
        .into_any_element()
}

fn comment_button(id: &'static str, label: &'static str, primary: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .px(px(10.))
        .h(px(theme::CONTROL_H))
        .flex()
        .items_center()
        .rounded(px(theme::RADIUS_CONTROL))
        .text_size(px(theme::TEXT_SMALL))
        .cursor_pointer()
        .when(primary, |b| b.bg(theme::accent()).text_color(gpui_kit::white()))
        .when(!primary, |b| {
            b.bg(theme::control()).hover(|b| b.bg(theme::control_hover()))
        })
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::{Change, Group, mark_code, split_path};

    fn change(staged: char, unstaged: char, path: &str) -> Change {
        Change {
            path: path.into(),
            code: staged,
            staged,
            unstaged,
            orig: None,
        }
    }

    #[test]
    fn letters_follow_the_group() {
        let rm = change('R', 'M', "a.rs");
        assert_eq!(mark_code(&rm, Group::Staged), 'R');
        assert_eq!(mark_code(&rm, Group::Changes), 'M');
        assert_eq!(mark_code(&change('?', '?', "n/"), Group::Changes), 'U');
        assert_eq!(mark_code(&change(' ', 'D', "d"), Group::Changes), 'D');
        assert_eq!(mark_code(&change('U', 'U', "c"), Group::Merge), 'C');
    }

    #[test]
    fn a_change_sits_in_every_group_it_belongs_to() {
        let groups = |c: &Change| {
            [Group::Merge, Group::Staged, Group::Changes, Group::Pr]
                .into_iter()
                .filter(|g| g.holds(c))
                .map(Group::key)
                .collect::<Vec<_>>()
        };
        // Staged and edited again: both lists, so each half can be committed or reverted.
        assert_eq!(groups(&change('M', 'M', "a")), ["staged", "changes"]);
        assert_eq!(groups(&change('?', '?', "new")), ["changes"]);
        // A conflict only shows under merge, whatever its letters.
        assert_eq!(groups(&change('A', 'A', "both")), ["merge"]);
        assert_eq!(groups(&change('U', 'D', "gone")), ["merge"]);
    }

    #[test]
    fn splits_name_and_folder() {
        assert_eq!(split_path("src/app.rs"), ("app.rs".into(), "src".into()));
        assert_eq!(split_path("a.rs"), ("a.rs".into(), String::new()));
        assert_eq!(split_path("new/dir/"), ("dir/".into(), "new".into()));
    }
}

#[cfg(test)]
mod ui_tests {
    use std::path::PathBuf;

    use gpui_kit::TestAppContext;

    use super::super::test_ui::{self, AppWindow};
    use super::super::{CozzleApp, menu};
    use super::Group;
    use crate::i18n::tr;
    use crate::shortcuts::{Commit, ShowSourceControl};
    use crate::workspace::Change;

    /// A repository with one commit, open on the Source Control panel; returns the window and the
    /// repository path as the panel names it.
    fn open(cx: &mut TestAppContext, repo: &test_ui::Repo) -> (AppWindow, PathBuf) {
        repo.commit("a.txt", "one\n", "first");
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.dispatch(cx, ShowSourceControl);
        let path = app
            .read(cx, |a, _| a.workspaces[0].repos.first().map(|r| r.path.clone()))
            .expect("the panel read the repository");
        (app, path)
    }

    fn changes(app: &AppWindow, cx: &mut TestAppContext) -> Vec<Change> {
        app.read(cx, |a, _| a.workspaces[0].repos[0].changes.clone())
    }

    /// Lets the panel read the repository again, as its timer would.
    fn reread(app: &AppWindow, cx: &mut TestAppContext) {
        app.act(cx, |a, _, cx| {
            a.workspaces[0].repos_stale = true;
            cx.notify();
        });
    }

    fn type_message(app: &AppWindow, cx: &mut TestAppContext, repo: &std::path::Path, text: &str) {
        let text = text.to_owned();
        let repo = repo.to_path_buf();
        app.act(cx, move |a, window, cx| {
            let input = a.commit_inputs.get(&repo).expect("commit field").clone();
            input.update(cx, |s, cx| s.set_value(text, window, cx));
        });
    }

    #[gpui_kit::test]
    fn panel_lists_new_and_changed_files(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-list");
        let (app, _) = open(cx, &repo);
        assert!(changes(&app, cx).is_empty());
        std::fs::write(repo.work.join("a.txt"), "two\n").unwrap();
        std::fs::write(repo.work.join("b.txt"), "new\n").unwrap();
        reread(&app, cx);
        let mut paths: Vec<String> = changes(&app, cx).into_iter().map(|c| c.path).collect();
        paths.sort();
        assert_eq!(paths, ["a.txt", "b.txt"]);
    }

    #[gpui_kit::test]
    fn stage_then_commit_with_the_shortcut(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-commit");
        let (app, path) = open(cx, &repo);
        std::fs::write(repo.work.join("a.txt"), "two\n").unwrap();
        reread(&app, cx);
        let all = changes(&app, cx);
        app.act(cx, |a, _, cx| a.stage(path.clone(), all, cx));
        assert!(changes(&app, cx).iter().all(|c| Group::Staged.holds(c)));
        type_message(&app, cx, &path, "second");
        app.dispatch(cx, Commit);
        assert_eq!(repo.git(&["log", "-1", "--format=%s"]), "second");
        assert!(changes(&app, cx).is_empty());
        let message = app.read(cx, |a, cx| a.commit_inputs[&path].read(cx).value().to_string());
        assert_eq!(message, "", "a commit clears the field");
    }

    #[gpui_kit::test]
    fn commit_without_a_message_is_refused(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-empty");
        let (app, path) = open(cx, &repo);
        std::fs::write(repo.work.join("a.txt"), "two\n").unwrap();
        app.act(cx, |a, _, cx| a.commit(path.clone(), cx));
        assert!(app.read(cx, |a, _| a.git_result.get(&path).is_some_and(Result::is_err)));
        assert_eq!(repo.git(&["rev-list", "--count", "HEAD"]), "1");
    }

    #[gpui_kit::test]
    fn unstage_moves_a_file_back_to_changes(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-unstage");
        let (app, path) = open(cx, &repo);
        std::fs::write(repo.work.join("a.txt"), "two\n").unwrap();
        repo.git(&["add", "a.txt"]);
        reread(&app, cx);
        let staged = changes(&app, cx);
        assert!(Group::Staged.holds(&staged[0]));
        app.act(cx, |a, _, cx| a.unstage(path.clone(), staged, cx));
        let now = changes(&app, cx);
        assert!(!Group::Staged.holds(&now[0]) && Group::Changes.holds(&now[0]));
    }

    #[gpui_kit::test]
    fn discard_asks_first_and_restores_the_file(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-discard");
        let (app, path) = open(cx, &repo);
        std::fs::write(repo.work.join("a.txt"), "oops\n").unwrap();
        reread(&app, cx);
        let all = changes(&app, cx);
        app.act(cx, |a, window, cx| a.confirm_discard(path.clone(), all, window, cx));
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "oops\n");
        cx.simulate_prompt_answer(tr("app.git.discard"));
        test_ui::settle(cx, app.window);
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "one\n");
    }

    #[gpui_kit::test]
    fn cancelled_discard_keeps_the_change(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-discard-no");
        let (app, path) = open(cx, &repo);
        std::fs::write(repo.work.join("a.txt"), "keep\n").unwrap();
        reread(&app, cx);
        let all = changes(&app, cx);
        app.act(cx, |a, window, cx| a.confirm_discard(path.clone(), all, window, cx));
        cx.simulate_prompt_answer(tr("common.cancel"));
        test_ui::settle(cx, app.window);
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "keep\n");
    }

    #[gpui_kit::test]
    fn diff_opens_under_the_file_and_closes_on_a_second_toggle(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-diff");
        let (app, path) = open(cx, &repo);
        std::fs::write(repo.work.join("a.txt"), "two\n").unwrap();
        reread(&app, cx);
        let change = changes(&app, cx).remove(0);
        app.act(cx, |a, _, cx| a.toggle_diff(path.clone(), change.clone(), Group::Changes, cx));
        let text = app.read(cx, |a, _| a.scm.diff.as_ref().and_then(|d| d.text.clone()));
        let text = text.expect("read").expect("a diff");
        assert!(text.contains("+two"), "{text}");
        app.act(cx, |a, _, cx| a.toggle_diff(path.clone(), change, Group::Changes, cx));
        assert!(app.read(cx, |a, _| a.scm.diff.is_none()));
    }

    #[gpui_kit::test]
    fn new_branch_checks_the_name_then_switches(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-branch");
        let (app, path) = open(cx, &repo);
        app.act(cx, |a, window, cx| a.start_new_branch(path.clone(), window, cx));
        let name = |app: &AppWindow, cx: &mut TestAppContext, text: &str| {
            let text = text.to_owned();
            app.act(cx, move |a, window, cx| {
                let (_, input, _) = a.scm.new_branch.as_ref().expect("field open");
                input.clone().update(cx, |s, cx| s.set_value(text, window, cx));
                a.submit_new_branch(cx);
                assert!(a.scm.is_checking_name && a.scm.new_branch.is_some(), "checked in the background");
                a.submit_new_branch(cx);
            });
        };
        name(&app, cx, "bad..name");
        assert!(app.read(cx, |a, _| a.scm.new_branch.as_ref().is_some_and(|(_, _, e)| e.is_some())));
        name(&app, cx, "topic");
        assert!(app.read(cx, |a, _| a.scm.new_branch.is_none()));
        assert_eq!(repo.git(&["branch", "--show-current"]), "topic");
    }

    #[gpui_kit::test]
    fn amend_rewrites_the_last_commit_after_confirming(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-amend");
        let (app, path) = open(cx, &repo);
        type_message(&app, cx, &path, "first, reworded");
        app.act(cx, |a, window, cx| a.confirm_amend(path.clone(), window, cx));
        cx.simulate_prompt_answer(tr("app.git.amend"));
        test_ui::settle(cx, app.window);
        assert_eq!(repo.git(&["log", "-1", "--format=%s"]), "first, reworded");
        assert_eq!(repo.git(&["rev-list", "--count", "HEAD"]), "1");
    }

    /// Opens the right-click menu of the first change in `group` and picks `key`'s item.
    fn pick(app: &AppWindow, cx: &mut TestAppContext, path: &std::path::Path, group: Group, key: &'static str) -> bool {
        let root = path.to_path_buf();
        let picked = app.act(cx, move |a, window, cx| {
            let change = a.workspaces[0].repos[0].changes.iter().find(|c| group.holds(c)).cloned();
            let Some(change) = change else { return false };
            let entries = a.change_menu(&root, &change, group);
            a.open_menu(Default::default(), entries, cx);
            a.pick_menu(tr(key), window, cx)
        });
        test_ui::settle(cx, app.window);
        picked
    }

    #[gpui_kit::test]
    fn a_new_file_menu_stages_and_unstages_it(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-menu-stage");
        let (app, path) = open(cx, &repo);
        std::fs::write(repo.work.join("b.txt"), "new\n").unwrap();
        reread(&app, cx);
        assert!(pick(&app, cx, &path, Group::Changes, "app.git.stage"));
        assert!(changes(&app, cx).iter().all(|c| Group::Staged.holds(c)));
        assert!(pick(&app, cx, &path, Group::Staged, "app.git.unstage"));
        assert!(changes(&app, cx).iter().all(|c| !Group::Staged.holds(c)));
    }

    #[gpui_kit::test]
    fn ignore_in_the_menu_adds_the_file_to_gitignore(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-menu-ignore");
        let (app, path) = open(cx, &repo);
        std::fs::write(repo.work.join("build.log"), "x\n").unwrap();
        reread(&app, cx);
        assert!(pick(&app, cx, &path, Group::Changes, "app.git.ignore"));
        let ignore = std::fs::read_to_string(repo.work.join(".gitignore")).unwrap_or_default();
        assert!(ignore.lines().any(|l| l.contains("build.log")), "{ignore:?}");
    }

    #[gpui_kit::test]
    fn open_file_in_the_menu_opens_an_editor_tab(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-menu-open");
        let (app, path) = open(cx, &repo);
        std::fs::write(repo.work.join("a.txt"), "two\n").unwrap();
        reread(&app, cx);
        assert!(pick(&app, cx, &path, Group::Changes, "app.git.open_file"));
        let opened = app.read(cx, |a, _| a.workspaces[0].tabs.iter().any(|t| t.file.as_ref().is_some_and(|p| p.ends_with("a.txt"))));
        assert!(opened);
    }

    /// Opens the diff of the changed `a.txt` and waits for its text.
    fn diff_of_a(app: &AppWindow, cx: &mut TestAppContext, repo: &test_ui::Repo, path: &std::path::Path) -> super::DiffKey {
        std::fs::write(repo.work.join("a.txt"), "two\nthree\n").unwrap();
        reread(app, cx);
        assert!(pick(app, cx, path, Group::Changes, "app.git.open_changes"));
        test_ui::wait_until(cx, app.window, |cx| {
            app.read(cx, |a, _| a.scm.diff.as_ref().is_some_and(|d| matches!(d.text, Some(Ok(_)))))
        });
        (path.to_path_buf(), "a.txt".into(), Group::Changes)
    }

    /// The diff row of the first added line.
    fn added_row(app: &AppWindow, cx: &mut TestAppContext) -> usize {
        app.read(cx, |a, _| {
            let d = a.scm.diff.as_ref().expect("a diff");
            let text = d.text.as_ref().expect("read").as_ref().expect("ok");
            text.lines().position(|l| l.starts_with('+') && !l.starts_with("+++")).expect("an added line")
        })
    }

    #[gpui_kit::test]
    fn a_comment_on_diff_lines_is_kept_until_removed(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-comment");
        let (app, path) = open(cx, &repo);
        let key = diff_of_a(&app, cx, &repo, &path);
        let row = added_row(&app, cx);
        let k = key.clone();
        app.act(cx, move |a, window, cx| a.comment_row(k, row, false, window, cx));
        let k = key.clone();
        app.act(cx, move |a, window, cx| a.comment_row(k, row + 1, true, window, cx));
        test_ui::settle(cx, app.window);
        let span = app.read(cx, |a, _| a.scm.draft.as_ref().map(|d| (d.1, d.2)));
        assert_eq!(span, Some((row, row + 1)), "shift stretches the comment");
        // Empty text keeps the field open.
        app.act(cx, |a, _, cx| a.add_comment(cx));
        assert!(app.read(cx, |a, _| a.scm.draft.is_some()));
        app.act(cx, |a, window, cx| {
            let input = a.scm.draft.as_ref().expect("draft").3.clone();
            input.update(cx, |s, cx| s.set_value("rename this", window, cx));
            a.add_comment(cx);
        });
        test_ui::settle(cx, app.window);
        let k = key.clone();
        let comments = app.read(cx, move |a, _| a.scm.comments.get(&k).map(|c| (c.len(), c[0].text.clone(), c[0].lines.clone())));
        assert_eq!(comments.as_ref().map(|c| (c.0, c.1.as_str())), Some((1, "rename this")));
        let k = key.clone();
        app.act(cx, move |a, _, cx| a.remove_comment(&k, 0, cx));
        assert!(app.read(cx, move |a, _| !a.scm.comments.contains_key(&key)));
    }

    #[gpui_kit::test]
    fn open_changes_twice_closes_the_diff(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-diff-toggle");
        let (app, path) = open(cx, &repo);
        diff_of_a(&app, cx, &repo, &path);
        assert!(pick(&app, cx, &path, Group::Changes, "app.git.open_changes"));
        assert!(app.read(cx, |a, _| a.scm.diff.is_none()));
    }
    #[test]
    fn groups_and_marks_read_from_the_status_letters() {
        use super::{Group, mark_code};
        let labels: std::collections::HashSet<&str> =
            [Group::Merge, Group::Staged, Group::Changes, Group::Pr].map(Group::label).into_iter().collect();
        assert_eq!(labels.len(), 4);
        let change = |staged, unstaged| Change { path: "a".into(), code: staged, staged, unstaged, orig: None };
        assert!(!Group::Pr.holds(&change('M', ' ')));
        assert_eq!(mark_code(&change('U', 'U'), Group::Merge), 'C');
        assert_eq!(mark_code(&change('M', ' '), Group::Pr), 'M');
        let staged: String = ['A', 'C', 'D', 'R', 'M'].map(|c| mark_code(&change(c, ' '), Group::Staged)).into_iter().collect();
        assert_eq!(staged, "AADRM");
        let tree: String = ['D', 'A', 'R', 'M'].map(|c| mark_code(&change(' ', c), Group::Changes)).into_iter().collect();
        assert_eq!(tree, "DARM");
        assert_eq!(mark_code(&change('?', '?'), Group::Changes), 'U');
    }

    #[gpui_kit::test]
    fn an_empty_commit_from_another_panel_is_reported(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-empty-away");
        let (app, path) = open(cx, &repo);
        app.dispatch(cx, crate::shortcuts::ShowSearch);
        app.act(cx, |a, _, cx| a.commit(path.clone(), cx));
        let bodies = app.read(cx, |a, _| a.alerts.iter().map(|al| al.body.clone()).collect::<Vec<_>>());
        assert!(bodies.iter().any(|b| b == tr("app.git.need_message")), "{bodies:?}");
    }

    /// Commit and push or sync: the commit is made even when the remote step fails.
    #[gpui_kit::test]
    fn commit_then_push_or_sync_commits_first(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-commit-push");
        let (app, path) = open(cx, &repo);
        for (n, then) in [super::Then::Push, super::Then::Sync].into_iter().enumerate() {
            std::fs::write(repo.work.join("a.txt"), format!("change {n}\n")).unwrap();
            repo.git(&["add", "a.txt"]);
            type_message(&app, cx, &path, &format!("change {n}"));
            app.act(cx, |a, _, cx| a.commit_then(path.clone(), then, false, cx));
            test_ui::settle(cx, app.window);
            assert_eq!(repo.git(&["log", "-1", "--format=%s"]), format!("change {n}"));
            assert!(app.read(cx, |a, _| a.git_result.contains_key(&path)));
        }
    }

    #[gpui_kit::test]
    fn the_commit_hint_follows_the_branch(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-hint");
        let (app, path) = open(cx, &repo);
        repo.git(&["switch", "-q", "-c", "topic"]);
        reread(&app, cx);
        test_ui::settle(cx, app.window);
        assert_eq!(app.read(cx, |a, _| a.scm.placeholders.get(&path).cloned()), Some("topic".to_owned()));
    }

    #[gpui_kit::test]
    fn the_branch_menu_switches_or_starts_a_new_branch(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-branch-menu");
        let (app, path) = open(cx, &repo);
        repo.git(&["branch", "other"]);
        let pick = |app: &AppWindow, cx: &mut TestAppContext, label: String| {
            let path = path.clone();
            app.act(cx, move |a, _, cx| {
                a.menu = None;
                a.open_branch_menu(path.clone(), Default::default(), cx);
                assert!(a.menu.is_none() && a.scm.reading_branches.as_ref() == Some(&path), "read in the background");
                // A second press starts nothing.
                a.open_branch_menu(path, Default::default(), cx);
            });
            let picked = app.act(cx, move |a, window, cx| {
                a.pick_menu(&label, window, cx)
            });
            test_ui::settle(cx, app.window);
            picked
        };
        assert!(pick(&app, cx, "other".into()));
        assert_eq!(repo.git(&["branch", "--show-current"]), "other");
        reread(&app, cx);
        test_ui::settle(cx, app.window);
        let path = path.clone();
        app.act(cx, move |a, _, cx| a.open_branch_menu(path, Default::default(), cx));
        let is_marked = |a: &CozzleApp, name: &str| {
            let entries = &a.menu.as_ref().expect("the menu is open").entries;
            entries.iter().any(|e| matches!(e, menu::Entry::Item { label, checked: Some(true), .. } if label == name))
        };
        assert!(app.read(cx, |a, _| is_marked(a, "other")), "the current branch is marked");
        assert!(pick(&app, cx, tr("app.git.new_branch").into()));
        assert!(app.read(cx, |a, _| a.scm.new_branch.is_some()));
    }

    #[gpui_kit::test]
    fn discarding_several_files_asks_once(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-discard-many");
        repo.commit("b.txt", "bee\n", "b");
        let (app, path) = open(cx, &repo);
        std::fs::write(repo.work.join("a.txt"), "x\n").unwrap();
        std::fs::write(repo.work.join("b.txt"), "y\n").unwrap();
        reread(&app, cx);
        let all = changes(&app, cx);
        assert_eq!(all.len(), 2);
        app.act(cx, |a, window, cx| a.confirm_discard(path.clone(), all, window, cx));
        cx.simulate_prompt_answer(tr("app.git.discard"));
        test_ui::settle(cx, app.window);
        assert_eq!(std::fs::read_to_string(repo.work.join("b.txt")).unwrap(), "bee\n");
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "one\n");
        // Only staged changes: nothing to discard, nothing asked.
        std::fs::write(repo.work.join("a.txt"), "z\n").unwrap();
        repo.git(&["add", "a.txt"]);
        reread(&app, cx);
        let staged = changes(&app, cx);
        app.act(cx, |a, window, cx| a.confirm_discard(path.clone(), staged, window, cx));
        assert!(!cx.has_pending_prompt());
    }

    /// A commit not yet pushed shows its count on the sync button.
    #[gpui_kit::test]
    fn a_commit_not_pushed_is_counted(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("scm-ahead");
        repo.commit("a.txt", "one\n", "first");
        repo.git(&["push", "-q", "-u", "origin", "HEAD"]);
        repo.commit("a.txt", "two\n", "second");
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.dispatch(cx, ShowSourceControl);
        let ahead = app.read(cx, |a, _| a.workspaces[0].repos.first().map(|r| (r.ahead, r.behind)));
        assert_eq!(ahead, Some((1, 0)));
    }
}
