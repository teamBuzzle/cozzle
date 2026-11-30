//! 에이전트마다 따로 쓰는 git worktree를 사이드바·CLI에서 다룬다. git 동작은 `crate::worktree`에 있다.
//! worktree는 자기 워크스페이스로 열고, 사이드바에서 원래 저장소 워크스페이스 바로 아래에 둔다.

use serde_json::{Value, json};

use super::*;
use crate::notify::Target;
use crate::worktree::{self, Merged};

impl CozzleApp {
    /// 워크스페이스 우클릭 메뉴에 붙는 worktree 항목. 저장소면 새로 만들기, worktree면 병합·닫기.
    pub(super) fn worktree_entries(&self, workspace: usize) -> Vec<menu::Entry<Self>> {
        let ws = &self.workspaces[workspace];
        if ws.worktree_of.is_some() {
            let root = ws.root.clone();
            let merge_root = root.clone();
            return vec![
                separator(),
                item(tr("worktree.menu.merge"), move |this: &mut Self, window, cx| {
                    if let Err(error) = this.merge_worktree(&merge_root, window, cx) {
                        this.alert(tr("worktree.failed"), error, true);
                    }
                }),
                danger(tr("worktree.menu.close"), move |this: &mut Self, window, cx| {
                    this.ask_close_worktree(root.clone(), window, cx)
                }),
            ];
        }
        if ws_git::head_branch(&ws.root).is_none() {
            return Vec::new();
        }
        let mut entries = vec![separator()];
        for (label, agent) in [
            ("worktree.menu.claude", Some(Agent::Claude)),
            ("worktree.menu.codex", Some(Agent::Codex)),
            ("worktree.menu.shell", None),
        ] {
            let root = ws.root.clone();
            entries.push(item(tr(label), move |this: &mut Self, window, cx| {
                this.ask_worktree_branch(root.clone(), agent, window, cx)
            }));
        }
        entries
    }

    /// 사이드바에 브랜치 이름 칸을 연다. 자동 이름을 채워 두고 고르게 해 둔다.
    fn ask_worktree_branch(
        &mut self,
        root: PathBuf,
        agent: Option<Agent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(origin) = worktree::origin_for(&root) else {
            self.alert(tr("worktree.failed"), tr("worktree.error.no_repo"), true);
            return;
        };
        let name = worktree::suggest(&origin);
        self.worktree_ask = Some((root, origin, agent));
        self.worktree_input.update(cx, |input, cx| {
            input.set_value(name, window, cx);
            input.select_all(window, cx);
        });
        let focus = self.worktree_input.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        cx.notify();
    }

    /// 이름 칸에서 Enter: worktree를 만들고 그 폴더에서 고른 에이전트를 띄운다.
    pub(super) fn commit_worktree_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, origin, agent)) = self.worktree_ask.take() else {
            return;
        };
        let branch = self.worktree_input.read(cx).value().trim().to_owned();
        let run = agent.map(|a| match a {
            Agent::Claude => "claude".to_owned(),
            Agent::Codex => "codex".to_owned(),
        });
        if let Err(error) = self.start_worktree(&origin, Some(&branch), run, true, window, cx) {
            self.alert(tr("worktree.failed"), error, true);
        }
        cx.notify();
    }

    /// worktree를 만들어 워크스페이스로 열고, 첫 터미널에서 `run`을 돌린다.
    /// 새 워크스페이스는 원래 저장소와 그 worktree들 바로 뒤에 넣는다.
    // ponytail: `git worktree add`를 화면 스레드에서 기다린다. 큰 저장소에서 멈칫하면 뒤로 돌린다.
    fn start_worktree(
        &mut self,
        origin: &Path,
        branch: Option<&str>,
        run: Option<String>,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let (dir, branch) = worktree::add(origin, branch)?;
        let mut ws = Workspace::open(dir.clone());
        ws.tabs[0].startup = run.map(|c| format!("{c}\n"));
        let at = self
            .workspaces
            .iter()
            .rposition(|w| w.root == origin || w.worktree_of.as_deref() == Some(origin))
            .map_or(self.workspaces.len(), |w| w + 1);
        self.workspaces.insert(at, ws);
        if self.active_workspace >= at {
            self.active_workspace += 1;
        }
        self.anim.workspace = None;
        self.new_tab_menu = None;
        if focus {
            self.select_tab(at, 0);
            self.focus_active(window, cx);
        } else {
            // 보지 않는 탭이어도 에이전트가 바로 돌게 한다.
            self.make_terminal(at, 0, window, cx);
        }
        self.reload_sessions(cx);
        Ok(json!({
            "branch": branch,
            "path": dir.display().to_string(),
            "workspace": at + 1,
            "tab": self.workspaces[at].tabs[0].id,
        }))
    }

    /// worktree 워크스페이스를 닫는다. 하나 남은 워크스페이스면 원래 저장소를 먼저 연다.
    fn close_worktree_workspace(&mut self, root: &Path, origin: &Path, cx: &mut Context<Self>) {
        let Some(w) = self.workspaces.iter().position(|ws| ws.root == root) else {
            return;
        };
        if self.workspaces.len() == 1 {
            self.workspaces.push(Workspace::open(origin.to_path_buf()));
        }
        self.remove_workspace_now(w, cx);
    }

    /// 병합하고 닫기. 충돌하면 원래 저장소의 Git 그래프 탭(충돌 처리 화면)으로 간다.
    fn merge_worktree(
        &mut self,
        root: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let origin = worktree::origin_of(root).ok_or_else(|| tr("worktree.error.not_worktree"))?;
        match worktree::merge(root)? {
            Merged::Done { branch, deleted } => {
                self.close_worktree_workspace(root, &origin, cx);
                self.alert_at(
                    Some(Target::Git(origin.clone())),
                    tr_args("worktree.merged", &[("branch", &branch)]),
                    origin.display().to_string(),
                    false,
                );
                Ok(json!({ "merged": branch, "branch_deleted": deleted }))
            }
            Merged::Conflict { origin } => {
                self.show_merge_conflicts(&origin, window, cx);
                self.alert_at(
                    Some(Target::Git(origin.clone())),
                    tr("worktree.conflict"),
                    origin.display().to_string(),
                    true,
                );
                Err(tr("worktree.conflict").into())
            }
        }
    }

    /// 원래 저장소 워크스페이스에 Git 그래프 탭을 열어 고른다. 그래프가 멈춘 병합을 읽어 충돌 화면을 보인다.
    fn show_merge_conflicts(&mut self, origin: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let w = match self.workspaces.iter().position(|ws| ws.root == origin) {
            Some(w) => w,
            None => {
                self.workspaces.push(Workspace::open(origin.to_path_buf()));
                self.workspaces.len() - 1
            }
        };
        let ws = &mut self.workspaces[w];
        let t = match ws.tabs.iter().position(|t| t.kind == TabKind::Graph) {
            Some(t) => {
                // 이미 읽은 그래프는 다시 읽게 비운다.
                ws.tabs[t].graph = None;
                t
            }
            None => {
                ws.tabs
                    .push(crate::workspace::Tab::new(TabKind::Graph, origin.to_path_buf()));
                ws.tabs.len() - 1
            }
        };
        ws.open = true;
        self.select_tab(w, t);
        self.focus_active(window, cx);
    }

    /// 닫기만: 커밋 안 한 변경이 있으면 묻고 폴더째 휴지통으로 보낸다. 브랜치는 남긴다.
    fn ask_close_worktree(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let n = worktree::changes(&root);
        if n == 0 {
            if let Err(error) = self.drop_worktree(&root, false, cx) {
                self.alert(tr("worktree.failed"), error, true);
            }
            return;
        }
        let name = root
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let message = tr_args("worktree.close_confirm", &[("name", &name)]);
        let detail = tr_args("worktree.close_dirty", &[("n", &n)]);
        let answers = [
            PromptButton::ok(tr("worktree.menu.close")),
            PromptButton::cancel(tr("common.cancel")),
        ];
        let answer = window.prompt(PromptLevel::Warning, &message, Some(&detail), &answers, cx);
        cx.spawn_in(window, async move |this, cx| {
            if !matches!(answer.await, Ok(0)) {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = this.drop_worktree(&root, true, cx) {
                    this.alert(tr("worktree.failed"), error, true);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn drop_worktree(
        &mut self,
        root: &Path,
        discard: bool,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let origin = worktree::origin_of(root).ok_or_else(|| tr("worktree.error.not_worktree"))?;
        worktree::remove(root, discard)?;
        self.close_worktree_workspace(root, &origin, cx);
        Ok(Value::Null)
    }

    /// worktree 워크스페이스의 브랜치와 커밋 안 한 변경 수를 3초마다 뒤에서 읽는다.
    pub(super) fn watch_worktrees(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(roots) = this.update(cx, |this, _| {
                    this.workspaces
                        .iter()
                        .filter(|ws| ws.worktree_of.is_some())
                        .map(|ws| ws.root.clone())
                        .collect::<Vec<_>>()
                }) else {
                    break;
                };
                let read: Vec<(PathBuf, Option<(String, usize)>)> = cx
                    .background_spawn(async move {
                        roots
                            .into_iter()
                            .map(|root| {
                                let info = ws_git::head_branch(&root)
                                    .map(|(branch, _)| (branch, worktree::changes(&root)));
                                (root, info)
                            })
                            .collect()
                    })
                    .await;
                let alive = this
                    .update(cx, |this, cx| {
                        for (root, info) in read {
                            if let Some(ws) = this.workspaces.iter_mut().find(|w| w.root == root)
                                && ws.worktree != info
                            {
                                ws.worktree = info;
                                cx.notify();
                            }
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(3))
                    .await;
            }
        })
        .detach();
    }

    /// 사이드바 워크스페이스 머리의 worktree 표시: 브랜치와 커밋 안 한 변경 수.
    pub(super) fn worktree_badge(&self, index: usize, ws: &Workspace) -> Option<AnyElement> {
        let (branch, n) = ws.worktree.as_ref()?;
        let tip = tr_args("worktree.changes_tip", &[("branch", branch), ("n", n)]);
        Some(
            div()
                .id(("worktree-badge", index))
                .flex_shrink_1()
                .min_w(px(0.))
                .max_w(px(120.))
                .flex()
                .items_center()
                .gap(px(3.))
                .text_size(px(10.))
                .text_color(theme::text_muted())
                .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone().into())).into())
                .child(icon("git-branch", 10., theme::text_muted()))
                .child(div().min_w(px(0.)).truncate().child(branch.clone()))
                .when(*n > 0, |d| {
                    d.child(div().text_color(theme::modified()).child(format!("{n}")))
                })
                .into_any_element(),
        )
    }

    /// 사이드바의 브랜치 이름 칸. 이 워크스페이스에서 열었을 때만.
    pub(super) fn worktree_input_row(&self, ws: &Workspace) -> Option<AnyElement> {
        let (root, _, _) = self.worktree_ask.as_ref()?;
        (root == &ws.root).then(|| {
            div()
                .h(px(ROW_HEIGHT))
                .flex()
                .items_center()
                .gap(px(7.))
                .pl(px(20.))
                .pr(px(6.))
                .child(icon("git-branch", 14., theme::text_muted()))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(Input::new(&self.worktree_input)),
                )
                .into_any_element()
        })
    }

    /// `cozzle worktree new|list|merge|remove`.
    pub(super) fn worktree_command(
        &mut self,
        args: &commands::Args,
        caller: Option<(usize, usize)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let w = caller.map_or(self.active_workspace, |(w, _)| w);
        let here = self.workspaces[w].root.clone();
        let origin = worktree::origin_for(&here).ok_or_else(|| tr("worktree.error.no_repo"))?;
        // 이름을 주면 원래 저장소의 worktree에서 그 브랜치를, 안 주면 부른 워크스페이스(worktree)를 고른다.
        let pick = |word: Option<&str>| -> Result<PathBuf, String> {
            match word {
                Some(branch) => worktree::list(&origin)
                    .into_iter()
                    .find(|e| e.branch.as_deref() == Some(branch))
                    .map(|e| e.path)
                    .ok_or_else(|| format!("worktree를 찾지 못했습니다: {branch}")),
                None if worktree::origin_of(&here).is_some() => Ok(here.clone()),
                None => Err("worktree merge|remove <브랜치>".into()),
            }
        };
        match args.word(1) {
            Some("new") => {
                let run = args.flags.get("--run").cloned();
                self.start_worktree(&origin, args.word(2), run, args.has("--focus"), window, cx)
            }
            Some("list") | None => Ok(Value::Array(
                worktree::list(&origin)
                    .into_iter()
                    .map(|e| {
                        let open = self.workspaces.iter().position(|ws| ws.root == e.path);
                        json!({
                            "branch": e.branch,
                            "path": e.path.display().to_string(),
                            "changes": worktree::changes(&e.path),
                            "workspace": open.map(|w| w + 1),
                        })
                    })
                    .collect(),
            )),
            Some("merge") => {
                let path = pick(args.word(2))?;
                self.merge_worktree(&path, window, cx)
            }
            Some("remove") => {
                let path = pick(args.word(2))?;
                self.drop_worktree(&path, args.has("--yes"), cx)
            }
            Some(other) => Err(format!("모르는 worktree 명령입니다: {other}")),
        }
    }
}
