//! 에이전트마다 따로 쓰는 git worktree를 사이드바·CLI에서 다룬다. git 동작은 `crate::worktree`에 있다.
//! worktree는 자기 워크스페이스로 열고, 사이드바에서 원래 저장소 워크스페이스 바로 아래에 둔다.

use serde_json::{Value, json};

use super::approval::{Caller, record_for};
use super::commands::Answer;
use super::*;
use crate::notify::Target;
use crate::worktree::{self, CHANGED, Merged};

/// What Git does to worktrees, in the background and one job at a time for each repository: two at once could
/// take the same free name or lose a line of its config.
#[derive(Default)]
pub(super) struct Jobs {
    turns: std::collections::HashMap<PathBuf, std::sync::Arc<smol::lock::Mutex<()>>>,
    /// The folders that jobs are about, once for each job. Their workspaces show it.
    busy: Vec<PathBuf>,
    /// Compare Side by Side while git reads the worktrees. A second click takes the place of the first.
    comparing: Option<Task<()>>,
    /// The form of a workspace, by its folder, that opens once git has read the repository. A later click takes its
    /// place.
    opening: Option<(PathBuf, Task<()>)>,
}

impl Jobs {
    fn turn(&mut self, repo: &Path) -> std::sync::Arc<smol::lock::Mutex<()>> {
        self.turns.entry(repo.to_path_buf()).or_default().clone()
    }
}

/// Who closes worktrees. It decides which programs end with them.
#[derive(Clone)]
enum Closer {
    /// A command ends only what `check_end` lets it end.
    Command(Caller),
    /// The user ends only the programs in these tabs: what ran at the click, or what the question named.
    User(Vec<usize>),
}

impl Closer {
    fn caller(&self) -> Option<&Caller> {
        match self {
            Self::Command(by) => Some(by),
            Self::User(_) => None,
        }
    }
}

/// Why a worktree is still open.
enum Stays {
    /// It holds text that is not saved, or a program that a command may not end.
    Kept(String),
    /// A program that the user's click or answer was not about. The user is asked.
    Began(String),
    /// Git or the Trash did not take it, or it holds changes.
    Failed(String),
}

impl Stays {
    fn why(self) -> String {
        let (Self::Kept(why) | Self::Began(why) | Self::Failed(why)) = self;
        why
    }
}

/// What became of one folder in `close_job`.
type Outcome<C> = (PathBuf, Result<C, Stays>);

/// What the user said about closing a worktree.
enum Said {
    /// Close Worktree: a clean one goes at once.
    Close,
    /// Nothing yet: something kept the worktree open, so a clean one is asked about too.
    Nothing,
    /// Yes to the question about what was `seen` and the programs in the tabs `ends`. `keeps_commits`: on a new
    /// branch.
    Yes { seen: Seen, ends: Vec<usize>, keeps_commits: bool },
}

/// What `merge_worktree` found before it closes anything.
struct MergeStep {
    /// The merged branch. None: it stopped on conflicts.
    branch: Option<String>,
    /// The other worktrees of the fan-out, with the commit each was on before the merge.
    others: Vec<(PathBuf, Option<String>)>,
    /// Those of them that stay in any case.
    left: Vec<PathBuf>,
}

impl CozzleApp {
    /// Runs `work` in the background once the earlier jobs of `origin` are done, then `done` in the window with
    /// what came out. The workspaces on `shown` show progress until then. None when the window is gone.
    pub(super) fn worktree_job<T: Send + 'static, R: 'static>(
        &mut self,
        origin: &Path,
        shown: Vec<PathBuf>,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) -> R + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Option<R>> {
        let steps = async move |_: WeakEntity<Self>, cx: &mut AsyncWindowContext| {
            Some(cx.background_spawn(async move { work() }).await)
        };
        self.worktree_turn(origin, shown, steps, done, window, cx)
    }

    /// `worktree_job` for work with steps in the window too. The repository's turn is held during all of them.
    fn worktree_turn<T: 'static, R: 'static>(
        &mut self,
        origin: &Path,
        shown: Vec<PathBuf>,
        steps: impl AsyncFnOnce(WeakEntity<Self>, &mut AsyncWindowContext) -> Option<T> + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) -> R + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Option<R>> {
        let (repo, turn) = (origin.to_path_buf(), self.worktree_jobs.turn(origin));
        self.worktree_jobs.busy.extend(shown.iter().cloned());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let turn = turn.lock().await;
            // A repository opened through a link shares the turn of the real folder. The turn above keeps the order.
            let real = cx.background_spawn(async move { dunce::canonicalize(&repo).ok().filter(|real| *real != repo) });
            let shared = match real.await {
                Some(real) => Some(this.update(cx, |this, _| this.worktree_jobs.turn(&real)).ok()?),
                None => None,
            };
            let shared_turn = match &shared {
                Some(shared) => Some(shared.lock().await),
                None => None,
            };
            let out = steps(this.clone(), cx).await?;
            drop((shared_turn, turn));
            this.update_in(cx, |this, window, cx| {
                let busy = &mut this.worktree_jobs.busy;
                for root in &shown {
                    if let Some(at) = busy.iter().position(|b| b == root) {
                        busy.swap_remove(at);
                    }
                }
                cx.notify();
                done(this, out, window, cx)
            })
            .ok()
        })
    }

    /// A job that closes worktrees of `origin`. `first` runs in the background and names the folders that are to
    /// go. It can take long (comparing, merge hooks), and so can removing a folder. So the window looks at each
    /// folder right before `close` removes it in the background (`may_close`): what somebody began in it
    /// meanwhile keeps it.
    #[allow(clippy::too_many_arguments)]
    fn close_job<T: Send + 'static, C: Send + 'static>(
        &mut self,
        origin: &Path,
        shown: Vec<PathBuf>,
        by: Closer,
        first: impl FnOnce() -> Result<(T, Vec<PathBuf>), String> + Send + 'static,
        close: impl Fn(&T, &Path) -> Result<C, String> + Send + 'static,
        done: impl FnOnce(&mut Self, Result<(T, Vec<Outcome<C>>), String>, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let steps = async move |this: WeakEntity<Self>, cx: &mut AsyncWindowContext| {
            let (mut found, folders) = match cx.background_spawn(async move { first() }).await {
                Ok(named) => named,
                Err(error) => return Some(Err(error)),
            };
            let (mut close, mut outcomes) = (close, Vec::new());
            for path in folders {
                let out = match this.update(cx, |this, cx| this.may_close(&path, &by, cx)).ok()? {
                    Err(stays) => Err(stays),
                    Ok(()) => {
                        let at = path.clone();
                        let out;
                        (found, close, out) = cx
                            .background_spawn(async move {
                                let out = close(&found, &at).map_err(Stays::Failed);
                                (found, close, out)
                            })
                            .await;
                        out
                    }
                };
                outcomes.push((path, out));
            }
            Some(Ok((found, outcomes)))
        };
        self.worktree_turn(origin, shown, steps, done, window, cx).detach();
    }

    /// Whether the worktree `root` may close now.
    fn may_close(&self, root: &Path, by: &Closer, cx: &App) -> Result<(), Stays> {
        match by {
            Closer::Command(by) => {
                let me = by.tab().and_then(|id| self.find_tab(id));
                self.check_end_all(me, &[root.to_path_buf()], cx).map_err(Stays::Kept)
            }
            Closer::User(ran) => {
                self.check_text(root).map_err(Stays::Kept)?;
                let began: Vec<_> = self.busy_tabs(root).into_iter().filter(|(id, _)| !ran.contains(id)).collect();
                if began.is_empty() { Ok(()) } else { Err(Stays::Began(running_detail(&began))) }
            }
        }
    }

    /// Refuses to close the worktree `root` while an editor tab in it has text that is not saved.
    fn check_text(&self, root: &Path) -> Result<(), String> {
        let mut tabs = self.workspaces.iter().filter(|ws| ws.root == root).flat_map(|ws| &ws.tabs);
        match tabs.find(|tab| tab.dirty) {
            Some(tab) => Err(unsaved(tab)),
            None => Ok(()),
        }
    }

    /// Refuses to write `file` while an editor tab of any workspace has text of it that is not saved.
    fn check_file(&self, file: &Path) -> Result<(), String> {
        let file = real_file(file);
        let is_open_on = |tab: &&crate::workspace::Tab| tab.file.as_deref().is_some_and(|open| real_file(open) == file);
        let mut tabs = self.workspaces.iter().flat_map(|ws| &ws.tabs).filter(|tab| tab.dirty);
        match tabs.find(is_open_on) {
            Some(tab) => Err(unsaved(tab)),
            None => Ok(()),
        }
    }

    /// The tabs with a running program in the workspaces on `root`, with their names.
    fn busy_tabs(&self, root: &Path) -> Vec<(usize, String)> {
        let tabs = self.workspaces.iter().filter(|ws| ws.root == root).flat_map(|ws| &ws.tabs);
        tabs.filter(|tab| tab.busy).map(|tab| (tab.id, shown_name(tab))).collect()
    }

    /// The names of the open worktrees that a job merges or closes.
    pub(super) fn closing_worktrees(&self) -> Vec<String> {
        let is_closing = |ws: &&Workspace| ws.worktree_of.is_some() && self.worktree_jobs.busy.contains(&ws.root);
        self.workspaces.iter().filter(is_closing).map(|ws| ws.name.clone()).collect()
    }

    /// The mark in a workspace's row while a job is about its folder or its form opens.
    pub(super) fn worktree_progress(&self, index: usize, ws: &Workspace) -> Option<AnyElement> {
        let is_opening = self.worktree_jobs.opening.as_ref().is_some_and(|(root, _)| *root == ws.root);
        let is_busy = is_opening || self.worktree_jobs.busy.contains(&ws.root);
        is_busy.then(|| {
            div()
                .id(("worktree-busy", index))
                .flex_none()
                .tooltip(tip(tr("app.git.running")))
                .child(spinner(("worktree-spinner", index), 12., theme::text_secondary()))
                .into_any_element()
        })
    }

    /// The worktree entries of a workspace's context menu: making one in a repository, merging or closing it in a
    /// worktree. The menu opens at once, so nothing here asks git.
    pub(super) fn worktree_entries(&self, workspace: usize) -> Vec<menu::Entry<Self>> {
        let ws = &self.workspaces[workspace];
        if ws.worktree_of.is_some() {
            let root = ws.root.clone();
            let merge_root = root.clone();
            // Picked worktrees first; otherwise this one and the rest of its fan-out.
            let is_picked = self.compare_pick.len() > 1 && self.compare_pick.contains(&root);
            let mut entries = vec![separator()];
            // What was last seen only decides which entries are here. The click looks for the other worktrees itself.
            if is_picked || ws.has_siblings {
                let (me, picked) = (root.clone(), is_picked.then(|| self.compare_pick.clone()));
                entries.push(item(tr("worktree.menu.compare"), move |this: &mut Self, window, cx| {
                    this.compare_from_menu(me.clone(), picked.clone(), window, cx)
                }));
            }
            entries.push(item(tr("worktree.menu.merge"), move |this: &mut Self, window, cx| {
                this.merge_from_menu(&merge_root, None, window, cx)
            }));
            if ws.has_siblings {
                let root = root.clone();
                entries.push(item(tr("worktree.menu.merge_others"), move |this: &mut Self, window, cx| {
                    this.merge_from_menu(&root, Some(false), window, cx)
                }));
            }
            entries.push(danger(tr("worktree.menu.close"), move |this: &mut Self, window, cx| {
                this.ask_close_worktree(root.clone(), window, cx)
            }));
            return entries;
        }
        if ws_git::head_branch(&ws.root).is_none() {
            return Vec::new();
        }
        let mut entries = vec![separator()];
        let agents = worktree_agents();
        let labels = agents
            .iter()
            .map(|c| (tr_args("worktree.menu.agent", &[("agent", &c.label)]), Some(c.id)))
            .chain([(tr("worktree.menu.shell").to_owned(), None)]);
        for (label, agent) in labels {
            let root = ws.root.clone();
            entries.push(item(label, move |this: &mut Self, window, cx| {
                this.ask_worktree_branch(root.clone(), agent, window, cx)
            }));
        }
        if agents.iter().any(|c| c.prompt.is_some()) {
            let root = ws.root.clone();
            entries.push(item(tr("worktree.menu.fanout"), move |this: &mut Self, window, cx| {
                this.ask_fanout(root.clone(), window, cx)
            }));
        }
        entries
    }

    /// Opens the branch name field in the sidebar, with a free name filled in and selected.
    fn ask_worktree_branch(
        &mut self,
        root: PathBuf,
        agent: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let read = |root: &Path| {
            let origin = worktree::origin_for(root)?;
            let name = worktree::suggest(&origin);
            Some((origin, name))
        };
        let open = move |this: &mut Self,
                         root: PathBuf,
                         (origin, name): (PathBuf, String),
                         window: &mut Window,
                         cx: &mut Context<Self>| {
            this.worktree_ask = Some((root, origin, agent));
            this.worktree_input.update(cx, |input, cx| {
                input.set_value(name, window, cx);
                input.select_all(window, cx);
            });
            this.worktree_input.read(cx).focus_handle(cx)
        };
        self.open_form(root, read, open, window, cx);
    }

    /// Opens a form under the row of the workspace on `root`, once `read` has asked git in the background. None from
    /// it: there is no repository. `open` fills the form and gives its field, which gets the keyboard unless the user
    /// went elsewhere meanwhile.
    fn open_form<T: Send + 'static>(
        &mut self,
        root: PathBuf,
        read: impl FnOnce(&Path) -> Option<T> + Send + 'static,
        open: impl FnOnce(&mut Self, PathBuf, T, &mut Window, &mut Context<Self>) -> FocusHandle + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (at, shown) = (root.clone(), root.clone());
        let keys = window.focused(cx);
        let found = cx.background_spawn(async move { read(&at) });
        let task = cx.spawn_in(window, async move |this, cx| {
            let found = found.await;
            this.update_in(cx, |this, window, cx| {
                this.worktree_jobs.opening = None;
                cx.notify();
                let is_closed = this.workspaces.iter().all(|ws| ws.root != root);
                if is_closed {
                    return;
                }
                let Some(found) = found else {
                    return this.alert(tr("worktree.failed"), tr("worktree.error.no_repo"), true);
                };
                let takes_keys = window.focused(cx) == keys;
                let field = open(this, root, found, window, cx);
                if takes_keys {
                    field.focus(window, cx);
                }
            })
            .ok();
        });
        self.worktree_jobs.opening = Some((shown, task));
        cx.notify();
    }

    /// Enter in the name field: makes the worktree and starts the picked agent there.
    pub(super) fn commit_worktree_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, origin, id)) = self.worktree_ask.take() else {
            return;
        };
        let branch = self.worktree_input.read(cx).value().trim().to_owned();
        // When the organization requires containers, the worktree's agent starts in one.
        let contained = crate::policy::current().containers_required();
        let run = id.filter(|_| !contained).map(str::to_owned);
        let done = move |this: &mut Self, made: Result<Value, String>, window: &mut Window, cx: &mut Context<Self>| {
            match made {
                Ok(started) => {
                    if let (Some(id), true, Some(w)) = (id, contained, started["workspace"].as_u64()) {
                        this.open_container_agent(w as usize - 1, id, window, cx);
                    }
                }
                Err(error) => this.alert(tr("worktree.failed"), error, true),
            }
        };
        self.start_worktree(&origin, Some(branch), run, true, done, window, cx);
    }

    /// Creates a worktree, opens it (`open_worktree`) and runs `run` in its first terminal. `done` gets what it
    /// is, or why there is none. `focus` shows it, unless the user went to another tab meanwhile.
    fn start_worktree(
        &mut self,
        origin: &Path,
        branch: Option<String>,
        run: Option<String>,
        focus: bool,
        done: impl FnOnce(&mut Self, Result<Value, String>, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (at, repo) = (origin.to_path_buf(), origin.to_path_buf());
        let viewing = self.active_tab_id();
        let opened = move |this: &mut Self, made: Result<_, String>, window: &mut Window, cx: &mut Context<Self>| {
            let made = made.map(|(dir, branch): (PathBuf, String)| {
                let focus = focus && this.active_tab_id() == viewing;
                this.open_worktree(&repo, dir, &branch, run, None, focus, window, cx)
            });
            done(this, made, window, cx);
        };
        let add = move || worktree::add_in(&at, branch.as_deref(), None);
        self.worktree_job(origin, vec![origin.to_path_buf()], add, opened, window, cx).detach();
    }

    /// Opens the worktree `dir` as a workspace right after the repository and its worktrees, and runs `run` in
    /// its first terminal. `prompt` goes to that shell as `COZZLE_PROMPT` only, never into the typed command.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn open_worktree(
        &mut self,
        origin: &Path,
        dir: PathBuf,
        branch: &str,
        run: Option<String>,
        prompt: Option<&str>,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Value {
        let mut ws = Workspace::open(dir.clone());
        ws.tabs[0].startup = run.map(|c| format!("{c}\n"));
        if let Some(prompt) = prompt {
            ws.tabs[0].env = vec![("COZZLE_PROMPT".to_owned(), prompt.to_owned())];
        }
        let at = self
            .workspaces
            .iter()
            .rposition(|w| w.root == origin || w.worktree_of.as_deref() == Some(origin))
            .map_or(self.workspaces.len(), |w| w + 1);
        self.workspaces.insert(at, ws);
        if self.active_workspace >= at {
            self.active_workspace += 1;
        }
        // These hold a position in the list, which has just shifted.
        self.anim.workspace = None;
        self.new_tab_menu = None;
        self.close_menu(cx);
        if focus {
            self.select_tab(at, 0);
            self.focus_active(window, cx);
        } else {
            // 보지 않는 탭이어도 에이전트가 바로 돌게 한다.
            self.make_terminal(at, 0, window, cx);
        }
        self.reload_sessions(cx);
        json!({
            "branch": branch,
            "path": dir.display().to_string(),
            "workspace": at + 1,
            "tab": self.workspaces[at].tabs[0].id,
        })
    }

    /// Closes the workspace of a worktree that is gone. The last workspace gives way to the repository. Text that
    /// was typed and programs that began while Git removed the folder are asked about, or stay when a command
    /// closed it.
    fn close_worktree_workspace(&mut self, root: &Path, origin: &Path, by: &Closer, cx: &mut Context<Self>) {
        let stays = self.may_close(root, by, cx).err();
        if by.caller().is_some()
            && let Some(stays) = stays
        {
            return self.alert(tr("worktree.failed"), stays.why(), true);
        }
        let Some(w) = self.workspaces.iter().position(|ws| ws.root == root) else {
            return;
        };
        if self.workspaces.len() == 1 {
            self.workspaces.push(Workspace::open(origin.to_path_buf()));
        }
        if stays.is_some() {
            self.remove_workspace(w, cx);
        } else {
            self.remove_workspace_now(w, cx);
        }
    }

    /// Merge and Close Worktree, or with `others` Merge This and Close the Others.
    fn merge_from_menu(&mut self, root: &Path, others: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        if self.worktree_jobs.busy.iter().any(|b| b == root) {
            return;
        }
        if let Err(error) = self.check_text(root) {
            return self.alert(tr("worktree.failed"), error, true);
        }
        // The click is about the branches the user sees. The job can wait for its turn.
        let at = root.to_path_buf();
        let branches = move || [Some(at.clone()), worktree::origin_of(&at)].map(|dir| ws_git::head_branch(&dir?));
        let seen = branches();
        let check = move || (branches() == seen).then_some(None).ok_or_else(|| tr("worktree.error.changed").to_owned());
        let worktrees = self.workspaces.iter().filter(|ws| ws.worktree_of.is_some());
        let ran = worktrees.flat_map(|ws| &ws.tabs).filter(|tab| tab.busy).map(|tab| tab.id).collect();
        let done = |this: &mut Self, merged: Result<Value, String>, _: &mut Window, _: &mut Context<Self>| {
            if let Err(error) = merged {
                this.alert(tr("worktree.failed"), error, true);
            }
        };
        self.merge_worktree(root, others, None, check, Closer::User(ran), done, window, cx);
    }

    /// Merges the worktree `root` into its repository and closes it, in the background, right after `check` passed
    /// there. It gives the commit that was allowed, or None for the one that is there. `others`: also closes the
    /// other worktrees of its fan-out, with changes only when it holds true, and none but `only` when that is given.
    #[allow(clippy::too_many_arguments)]
    fn merge_worktree(
        &mut self,
        root: &Path,
        others: Option<bool>,
        only: Option<Vec<PathBuf>>,
        check: impl FnOnce() -> Result<Option<String>, String> + Send + 'static,
        by: Closer,
        done: impl FnOnce(&mut Self, Result<Value, String>, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(origin) = worktree::origin_of(root) else {
            return done(self, Err(tr("worktree.error.not_worktree").into()), window, cx);
        };
        let at = root.to_path_buf();
        let merge = move || {
            // Before the merge: deleting the branch drops its fan-out record. And before `check`, which then also
            // covers a commit made in between.
            let siblings = if others.is_some() { worktree::siblings(&at) } else { Vec::new() };
            let with_head = |e: worktree::Entry| {
                let head = worktree::head(&e.path);
                (e.path, head)
            };
            let others: Vec<_> = siblings.into_iter().map(with_head).collect();
            let commit = check()?.or_else(|| worktree::head(&at)).ok_or_else(|| tr("worktree.error.no_repo"))?;
            let Merged::Done { branch } = worktree::merge(&at, &commit)? else {
                return Ok((MergeStep { branch: None, others, left: Vec::new() }, Vec::new()));
            };
            let is_meant = |path: &PathBuf| only.as_ref().is_none_or(|only| only.contains(path));
            let (closing, left): (Vec<_>, Vec<_>) = others.iter().map(|(path, _)| path.clone()).partition(is_meant);
            let step = MergeStep { branch: Some(branch), others, left };
            Ok((step, std::iter::once(at).chain(closing).collect()))
        };
        let at = root.to_path_buf();
        // True when the merged branch was deleted.
        let close = move |step: &MergeStep, path: &Path| match &step.branch {
            Some(branch) if path == at => worktree::close_merged(path, branch),
            _ => {
                let seen = step.others.iter().find(|(other, _)| other == path).and_then(|(_, head)| head.as_deref());
                worktree::close_other(path, seen, others == Some(true)).map(|()| false)
            }
        };
        let (at, repo, closer) = (root.to_path_buf(), origin.clone(), by.clone());
        let merged = move |this: &mut Self, out: Result<_, String>, window: &mut Window, cx: &mut Context<Self>| {
            let answer = out.and_then(|(MergeStep { branch, left, .. }, outcomes): (_, Vec<Outcome<bool>>)| {
                let Some(branch) = branch else {
                    this.show_merge_conflicts(&repo, window, cx);
                    let body = repo.display().to_string();
                    this.alert_at(Some(Target::Git(repo.clone())), tr("worktree.conflict"), body, true);
                    return Err(tr("worktree.conflict").into());
                };
                let (mut gone, mut open, mut is_deleted) = (Vec::new(), Vec::new(), false);
                for (path, out) in outcomes {
                    match out {
                        Ok(deleted) => {
                            is_deleted |= deleted;
                            gone.push(path);
                        }
                        Err(stays) => open.push((path, stays)),
                    }
                }
                let closed: Vec<_> = gone.iter().filter(|path| **path != at).map(|p| p.display().to_string()).collect();
                let left_open = open.iter().map(|(path, _)| path).chain(&left);
                let left_open: Vec<_> = left_open.map(|p| p.display().to_string()).collect();
                let (detail, note, answer) = match others {
                    Some(_) => (
                        json!({ "branch": branch, "closedOthers": closed.len() }),
                        tr_args("worktree.closed_others", &[("n", &closed.len())]),
                        json!({ "merged": branch, "closed": closed, "left_open": left_open }),
                    ),
                    None => (
                        json!({ "branch": branch }),
                        repo.display().to_string(),
                        json!({ "merged": branch, "branch_deleted": is_deleted }),
                    ),
                };
                record_for(closer.caller(), Some(&repo), "worktree.merge", detail);
                for path in &gone {
                    this.close_worktree_workspace(path, &repo, &closer, cx);
                }
                let title = tr_args("worktree.merged", &[("branch", &branch)]);
                this.alert_at(Some(Target::Git(repo.clone())), title, note, false);
                let error = this.tell_left_open(&at, others, open, left, &closer, window, cx);
                // With the others, a command reads it in `left_open`.
                match error {
                    Some(error) if others.is_none() || closer.caller().is_none() => Err(error),
                    _ => Ok(answer),
                }
            });
            done(this, answer, window, cx);
        };
        let shown = vec![root.to_path_buf(), origin.clone()];
        self.close_job(&origin, shown, by, merge, close, merged, window, cx);
    }

    /// Asks about or tells the worktrees that a merge of `root` left open: `open` with the reason, and `left`,
    /// which it was not to close. Gives the reason for `root` itself, unless the user is asked about it.
    #[allow(clippy::too_many_arguments)]
    fn tell_left_open(
        &mut self,
        root: &Path,
        others: Option<bool>,
        open: Vec<(PathBuf, Stays)>,
        left: Vec<PathBuf>,
        by: &Closer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let mut error = None;
        // Those with changes are asked about one by one, like Close Worktree.
        let mut asks = if others == Some(false) { left } else { Vec::new() };
        for (path, stays) in open {
            match stays {
                Stays::Began(_) => asks.push(path),
                Stays::Kept(why) | Stays::Failed(why) if path == root => {
                    error = Some(tr_args("worktree.error.kept", &[("error", &why)]));
                }
                Stays::Failed(_) if others == Some(false) => asks.push(path),
                Stays::Kept(why) if by.caller().is_none() => self.alert(tr("worktree.failed"), why, true),
                // The command's answer names it.
                Stays::Kept(_) | Stays::Failed(_) => {}
            }
        }
        for path in asks {
            self.close_as_said(path, Said::Nothing, window, cx);
        }
        error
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

    /// Close Worktree: a clean one goes at once, else the user is asked and the folder goes to the Trash. The
    /// branch stays. Commits of a detached HEAD that nothing else holds are asked about too.
    fn ask_close_worktree(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !self.worktree_jobs.busy.contains(&root) {
            self.close_as_said(root, Said::Close, window, cx);
        }
    }

    /// Closes the worktree `root` or asks about it, as `said` tells.
    fn close_as_said(&mut self, root: PathBuf, said: Said, window: &mut Window, cx: &mut Context<Self>) {
        let Some(origin) = worktree::origin_of(&root) else {
            return self.alert(tr("worktree.failed"), tr("worktree.error.not_worktree"), true);
        };
        if let Err(error) = self.check_text(&root) {
            return self.alert(tr("worktree.failed"), error, true);
        }
        // The answer is only about the programs that the question named.
        let ends = match &said {
            Said::Yes { ends, .. } => ends.clone(),
            Said::Close | Said::Nothing => self.busy_tabs(&root).into_iter().map(|(id, _)| id).collect(),
        };
        let by = Closer::User(ends);
        let at = root.clone();
        let look = move || {
            let (seen, keeps_commits, goes) = match said {
                Said::Yes { seen, keeps_commits, .. } => (seen, keeps_commits, true),
                Said::Close => {
                    let seen = look_to_close(&at)?;
                    let is_clean = seen.changes == 0 && seen.unsaved == Some(0);
                    (seen, false, is_clean)
                }
                Said::Nothing => (look_to_close(&at)?, false, false),
            };
            Ok(((seen, keeps_commits), if goes { vec![at] } else { Vec::new() }))
        };
        let close = |(seen, keeps_commits): &(Seen, bool), at: &Path| close_seen(at, seen, *keeps_commits);
        let (repo, shown, closer) = (origin.clone(), vec![root.clone()], by.clone());
        let closed = move |this: &mut Self, out: Result<_, String>, window: &mut Window, cx: &mut Context<Self>| {
            let ((seen, _), mut outcomes): ((Seen, bool), Vec<Outcome<Option<Gone>>>) = match out {
                Ok(out) => out,
                Err(error) => return this.alert(tr("worktree.failed"), error, true),
            };
            match outcomes.pop().map(|(_, out)| out) {
                None => this.confirm_close_worktree(root, seen, window, cx),
                Some(Ok(Some(Gone { in_trash, branch }))) => {
                    this.worktree_removed(&root, &repo, in_trash, &closer, cx);
                    if let Some(branch) = branch {
                        this.alert(tr("worktree.commits_kept"), branch, false);
                    }
                }
                // An agent or a program went on meanwhile. The user decides about what is there now.
                Some(Ok(None) | Err(Stays::Began(_))) => this.close_as_said(root, Said::Nothing, window, cx),
                Some(Err(stays)) => this.alert(tr("worktree.failed"), stays.why(), true),
            }
        };
        self.close_job(&origin, shown, by, look, close, closed, window, cx);
    }

    fn confirm_close_worktree(&mut self, root: PathBuf, seen: Seen, window: &mut Window, cx: &mut Context<Self>) {
        let (changes, unsaved) = (seen.changes, seen.unsaved);
        let name = root
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let message = tr_args("worktree.close_confirm", &[("name", &name)]);
        let mut detail = Vec::new();
        match unsaved {
            Some(0) => {}
            Some(commits) => detail.push(tr_args("worktree.close_unsaved", &[("n", &commits)])),
            None => detail.push(tr("worktree.close_unknown").to_owned()),
        }
        let has_unsaved = unsaved != Some(0);
        if changes > 0 {
            let key = if has_unsaved { "worktree.close_dirty_detached" } else { "worktree.close_dirty" };
            detail.push(tr_args(key, &[("n", &changes)]));
        }
        let running = self.busy_tabs(&root);
        if !running.is_empty() {
            detail.push(running_detail(&running));
        }
        let mut answers = if has_unsaved {
            vec![
                PromptButton::ok(tr("worktree.close_branch")),
                PromptButton::new(tr("worktree.close_anyway")),
            ]
        } else {
            vec![PromptButton::ok(tr("worktree.menu.close"))]
        };
        answers.push(PromptButton::cancel(tr("common.cancel")));
        let ends = running.into_iter().map(|(id, _)| id).collect();
        let answer = window.prompt(PromptLevel::Warning, &message, Some(&detail.join("\n")), &answers, cx);
        cx.spawn_in(window, async move |this, cx| {
            let keeps_commits = match answer.await {
                Ok(0) => has_unsaved,
                Ok(1) if has_unsaved => false,
                _ => return,
            };
            let said = Said::Yes { seen, ends, keeps_commits };
            this.update_in(cx, |this, window, cx| this.close_as_said(root, said, window, cx)).ok();
        })
        .detach();
    }

    /// Closes the workspace of a worktree that was removed.
    fn worktree_removed(
        &mut self,
        root: &Path,
        origin: &Path,
        in_trash: bool,
        by: &Closer,
        cx: &mut Context<Self>,
    ) {
        if in_trash {
            let name = root.file_name().unwrap_or_default().to_string_lossy().into_owned();
            self.alert(tr("worktree.in_trash"), name, false);
        }
        self.close_worktree_workspace(root, origin, by, cx);
    }

    /// Reads the branch of each open worktree, how many changes are not committed and whether its fan-out has others,
    /// every 3 seconds in the background, or less often when that takes long.
    pub(super) fn watch_worktrees(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let started = std::time::Instant::now();
                let Ok(roots) = this.update(cx, |this, _| {
                    this.workspaces
                        .iter()
                        .filter(|ws| ws.worktree_of.is_some())
                        .map(|ws| ws.root.clone())
                        .collect::<Vec<_>>()
                }) else {
                    break;
                };
                let read: Vec<(PathBuf, Option<(String, usize)>, bool)> = cx
                    .background_spawn(async move {
                        let mut fanouts = std::collections::HashMap::new();
                        roots
                            .into_iter()
                            .map(|root| {
                                let info = ws_git::head_branch(&root)
                                    .map(|(branch, _)| (branch, worktree::changes(&root).unwrap_or(0)));
                                let has_siblings = worktree::origin_of(&root).is_some_and(|origin| {
                                    let all = fanouts
                                        .entry(origin)
                                        .or_insert_with_key(|origin: &PathBuf| worktree::fanout_list(origin));
                                    !worktree::siblings_in(all, &root).is_empty()
                                });
                                (root, info, has_siblings)
                            })
                            .collect()
                    })
                    .await;
                let alive = this
                    .update(cx, |this, cx| {
                        for (root, info, has_siblings) in read {
                            for ws in this.workspaces.iter_mut().filter(|ws| ws.root == root) {
                                ws.has_siblings = has_siblings;
                                if ws.worktree != info {
                                    ws.worktree = info.clone();
                                    cx.notify();
                                }
                            }
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
                cx.background_executor()
                    .timer(crate::git_watch::rest(started.elapsed()))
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

    /// `worktree merge` and `take`, and a `remove` that throws changes away: the user decides. The card names the
    /// commits and changes it is about, and nothing runs when those moved meanwhile.
    pub(super) fn worktree_guarded(
        &mut self,
        args: &commands::Args,
        caller: Option<(usize, usize)>,
        me: Option<(usize, usize)>,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        if !matches!(args.word(1), Some("take" | "merge" | "remove")) {
            return self.worktree_command(args, caller, me, &reply, window, cx);
        }
        // Tabs move meanwhile, so they are kept by id.
        let ids = [caller, me].map(|at| self.caller_id(at));
        let by = Caller::now(ids[1]);
        let (args, here) = (args.clone(), self.workspaces[self.caller_workspace(caller)].root.clone());
        // As for every merge (`conflicts::check_place`).
        if args.word(1) == Some("merge") && crate::remote::locate(&here).is_some() {
            return Answer::Now(Err(tr("remote.unsupported").into()));
        }
        let (asked, at) = (args.clone(), here.clone());
        let card = cx.background_spawn(async move { worktree_card(&asked, &at) });
        cx.spawn_in(window, async move |this, cx| {
            let card = card.await;
            let answer = reply.clone();
            let ran = this.update_in(cx, |this, window, cx| {
                let acting = by.clone();
                acting.acts(|| this.worktree_carded(args, here, ids, card, by, reply, window, cx))
            });
            if let Ok(Answer::Now(result)) = ran {
                answer.try_send(result).ok();
            }
        })
        .detach();
        Answer::Later
    }

    /// Asks with the card of `take`, `merge` or `remove`, or runs it when it needs no approval.
    #[allow(clippy::too_many_arguments)]
    fn worktree_carded(
        &mut self,
        mut args: commands::Args,
        here: PathBuf,
        ids: [Option<usize>; 2],
        card: Result<Option<Card>, String>,
        by: Caller,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let (card, [caller, me]) = match card.and_then(|card| Ok((card, self.tabs_at(ids)?))) {
            Ok(found) => found,
            Err(error) => return Answer::Now(Err(error)),
        };
        let Some(card) = card else {
            return self.worktree_command(&args, caller, me, &reply, window, cx);
        };
        let may_write = card.writes.as_ref().map_or(Ok(()), |(file, _)| self.check_file(file));
        if let Err(error) = may_write.and_then(|()| self.check_end_all(me, &card.closing, cx)) {
            return Answer::Now(Err(error));
        }
        if !card.asks {
            // Nobody was asked, so a worktree that holds something by now stays.
            let (asked, path, closing) = (args.clone(), card.path.clone(), card.closing.clone());
            let check = move || {
                let is_same = worktree_card(&asked, &here)?.as_ref() == Some(&card);
                is_same.then_some(card.head).ok_or_else(|| CHANGED.to_owned())
            };
            args.flags.remove("--yes");
            return self.close_worktree_by(&args, &path, closing, by, check, &reply, window, cx);
        }
        let title = tr_args("app.ask.card_action", &[("agent", &self.asker(ids[1], cx))]);
        let what = format!("worktree {}", args.word(1).unwrap_or_default());
        let look = {
            let (lines, dirty) = (card.lines.clone(), card.dirty.clone());
            move || Ok((lines.clone(), uncommitted_in(&dirty)?))
        };
        let again = by.clone();
        self.ask_about(what, title, by, reply, window, cx, look, move |this, seen, reply, window, cx| {
            let ready = this.tabs_at(ids).and_then(|[_, me]| this.check_end_all(me, &card.closing, cx));
            if let Err(error) = ready {
                return Answer::Now(Err(error));
            }
            let (asked, path, closing, seen) = (args.clone(), card.path.clone(), card.closing.clone(), seen.to_vec());
            let (origin, into) = (card.origin.clone(), here.clone());
            // No content has an empty id, so without one nothing is taken.
            let allowed = card.writes.clone().map(|(_, content)| content).unwrap_or_default();
            let check = move || {
                let is_same = worktree_card(&asked, &here)?.as_ref() == Some(&card) && uncommitted_in(&card.dirty)? == seen;
                is_same.then_some(card.head).ok_or_else(|| CHANGED.to_owned())
            };
            if args.word(1) == Some("take") {
                return this.take_by(&args, &origin, into, allowed, check, reply, window, cx);
            }
            this.close_worktree_by(&args, &path, closing, again, check, reply, window, cx)
        })
    }

    /// `worktree take` into the checkout that holds `into`, of the content that was `allowed`. `check` runs in the job
    /// too.
    #[allow(clippy::too_many_arguments)]
    fn take_by(
        &mut self,
        args: &commands::Args,
        origin: &Path,
        into: PathBuf,
        allowed: String,
        check: impl FnOnce() -> Result<Option<String>, String> + Send + 'static,
        reply: &crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let word = |i: usize| args.word(i).unwrap_or_default().to_owned();
        let (branch, rel, reply) = (word(2), word(3), reply.clone());
        let (repo, at) = (origin.to_path_buf(), into.clone());
        let file = rel.clone();
        let look = move || {
            check()?;
            let to = ws_git::repo_top(&at).ok_or_else(|| tr("worktree.error.no_repo"))?;
            Ok(worktree::look_to_take(&worktree_on(&repo, &branch)?, &to, &file)?.only(allowed))
        };
        let done = move |this: &mut Self, taken: Result<PathBuf, String>, _: &mut Window, _: &mut Context<Self>| {
            if taken.is_ok() {
                this.files_taken(&into);
            }
            let answer = taken.map(|to| json!({ "taken": rel, "into": to.display().to_string() }));
            reply.try_send(answer).ok();
        };
        self.take_job(origin, look, done, window, cx);
        Answer::Later
    }

    /// Copies the file that `look` allows, as a job of `origin`. `look` runs git in the background, and the user can
    /// type meanwhile, so the window looks for unsaved text right before the copy. `done` gets the checkout it went
    /// into.
    fn take_job(
        &mut self,
        origin: &Path,
        look: impl FnOnce() -> Result<worktree::Taking, String> + Send + 'static,
        done: impl FnOnce(&mut Self, Result<PathBuf, String>, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let steps = async move |this: WeakEntity<Self>, cx: &mut AsyncWindowContext| {
            let taking = match cx.background_spawn(async move { look() }).await {
                Ok(taking) => taking,
                Err(error) => return Some(Err(error)),
            };
            if let Err(error) = this.update(cx, |this, _| this.check_file(&taking.target())).ok()? {
                return Some(Err(error));
            }
            Some(cx.background_spawn(async move { taking.copy() }).await)
        };
        self.worktree_turn(origin, vec![origin.to_path_buf()], steps, done, window, cx).detach();
    }

    /// Reads the changes of the workspace on `root` again: a file was copied into it.
    fn files_taken(&mut self, root: &Path) {
        if let Some(ws) = self.workspaces.iter_mut().find(|ws| ws.root == root) {
            ws.repos_stale = true;
        }
    }

    /// Where the tabs `ids` are now. A command whose tab is gone must not act on the workspace in view instead.
    fn tabs_at(&self, ids: [Option<usize>; 2]) -> Result<[Option<(usize, usize)>; 2], String> {
        let at = ids.map(|id| id.and_then(|id| self.find_tab(id)));
        let is_gone = ids.iter().zip(&at).any(|(id, at)| id.is_some() && at.is_none());
        if is_gone { Err("the tab that asked is closed".into()) } else { Ok(at) }
    }

    /// `worktree merge` or `remove` of `path`, which closes no worktrees but `closing`. `check` runs first in the
    /// job, once it has its turn, and gives the commit that was allowed when there was a card.
    #[allow(clippy::too_many_arguments)]
    fn close_worktree_by(
        &mut self,
        args: &commands::Args,
        path: &Path,
        closing: Vec<PathBuf>,
        by: Caller,
        check: impl FnOnce() -> Result<Option<String>, String> + Send + 'static,
        reply: &crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let (discard, reply, by) = (args.has("--yes"), reply.clone(), Closer::Command(by));
        if args.word(1) == Some("merge") {
            let done = move |_: &mut Self, merged, _: &mut Window, _: &mut Context<Self>| {
                reply.try_send(merged).ok();
            };
            let others = args.has("--close-others").then_some(discard);
            self.merge_worktree(path, others, Some(closing), check, by, done, window, cx);
            return Answer::Later;
        }
        let Some(origin) = worktree::origin_of(path) else {
            return Answer::Now(Err(tr("worktree.error.not_worktree").into()));
        };
        let at = path.to_path_buf();
        let compare = move || {
            // Before `check`, which then also covers a commit made in between.
            let head = worktree::head(&at);
            check().map(|allowed| (allowed.or(head), vec![at]))
        };
        let remove = move |head: &Option<String>, at: &Path| {
            // A commit made since the comparison can be on no branch.
            if worktree::head(at) != *head {
                return Err(CHANGED.to_owned());
            }
            worktree::remove(at, discard)
        };
        let (repo, closer) = (origin.clone(), by.clone());
        let removed = move |this: &mut Self, out: Result<_, String>, _: &mut Window, cx: &mut Context<Self>| {
            let answer = out.and_then(|(_, outcomes): (Option<String>, Vec<Outcome<bool>>)| {
                for (root, out) in outcomes {
                    this.worktree_removed(&root, &repo, out.map_err(Stays::why)?, &closer, cx);
                }
                Ok(Value::Null)
            });
            reply.try_send(answer).ok();
        };
        self.close_job(&origin, vec![path.to_path_buf()], by, compare, remove, removed, window, cx);
        Answer::Later
    }

    /// `cozzle worktree new|list|diff|compare|take|merge|remove`. `me` is the calling tab once proven.
    pub(super) fn worktree_command(
        &mut self,
        args: &commands::Args,
        caller: Option<(usize, usize)>,
        me: Option<(usize, usize)>,
        reply: &crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        match args.word(1) {
            Some("new") => self.worktree_new(args, caller, me, reply, window, cx),
            _ => self.worktree_read(args, caller, me, reply, window, cx),
        }
        Answer::Later
    }

    /// `cozzle worktree new`. Answers through `reply` once the worktree is open.
    fn worktree_new(
        &mut self,
        args: &commands::Args,
        caller: Option<(usize, usize)>,
        me: Option<(usize, usize)>,
        reply: &crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (args, reply) = (args.clone(), reply.clone());
        let here = self.workspaces[self.caller_workspace(caller)].root.clone();
        // Tabs move meanwhile, so the caller is kept by id.
        let (opener, viewer) = (self.caller_id(me), self.caller_id(caller));
        let (by, viewing) = (Caller::now(opener), self.active_tab_id());
        let origin = cx.background_spawn(async move { worktree::origin_for(&here) });
        cx.spawn_in(window, async move |this, cx| {
            let origin = origin.await;
            let refused = reply.clone();
            let started = this.update_in(cx, |this, window, cx| -> Result<(), String> {
                let origin = origin.ok_or_else(|| tr("worktree.error.no_repo"))?;
                // It takes no one away who went to another tab meanwhile.
                let focus = args.has("--focus") && this.active_tab_id() == viewing;
                let done = move |this: &mut Self, made: Result<Value, String>, _: &mut Window, cx: &mut Context<Self>| {
                    this.note_opened(&made, opener, viewer, cx);
                    reply.try_send(made).ok();
                };
                by.acts(|| this.start_new(&args, &origin, focus, by.clone(), done, window, cx))
            });
            if let Ok(Err(error)) = started {
                refused.try_send(Err(error)).ok();
            }
        })
        .detach();
    }

    /// Marks the tabs of the worktrees that `worktree new` `made`: `opener` may close what it opened (`check_end`),
    /// and the agent of `viewer` works in them.
    fn note_opened(
        &mut self,
        made: &Result<Value, String>,
        opener: Option<usize>,
        viewer: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let caller = viewer.and_then(|id| self.find_tab(id));
        for one in made.iter().flat_map(|made| made.as_array().map_or(std::slice::from_ref(made), Vec::as_slice)) {
            let Some(id) = one["tab"].as_u64().map(|id| id as usize) else { continue };
            if let Some(tab) = self.tab_mut(id) {
                tab.spawned_by = opener;
            }
            self.note_worker(id, caller, cx);
        }
    }

    /// Checks the options of `worktree new` and starts it for the repository `origin`.
    #[allow(clippy::too_many_arguments)]
    fn start_new(
        &mut self,
        args: &commands::Args,
        origin: &Path,
        focus: bool,
        by: Caller,
        done: impl FnOnce(&mut Self, Result<Value, String>, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let agent = args.flags.get("--agent").cloned();
        let prompt = args.flags.get("--prompt");
        let count = match args.flags.get("--count") {
            Some(n) => n.parse().unwrap_or(0),
            None => 1,
        };
        // Check before anything sizes a list by `count`, so a huge value cannot exhaust memory.
        // A plain worktree is not a fan-out, so a policy that turns fan-out off leaves it alone.
        if agent.is_some() || args.has("--count") {
            worktree::fanout_room(0, count)?;
        }
        // An agent is a table row; with a task, one that documents how to start with it.
        let usable = |c: &crate::agent_cli::Cli| prompt.is_none() || c.prompt.is_some();
        if agent.as_deref().is_some_and(|a| !crate::agent_cli::by_id(a).is_some_and(usable)) {
            let with = if prompt.is_some() { " --prompt <text>" } else { "" };
            return Err(format!("worktree new --agent {}{with}", crate::agent_cli::ids(usable)));
        }
        // Only agents the menu could offer, installed or not: a wrapper that keeps the policy is
        // not there for every agent.
        let policy = crate::policy::current();
        if agent.as_deref().is_some_and(|a| !agent_permitted(&policy, a)) {
            return Err(tr("policy.off").into());
        }
        let branch = args.word(2).map(str::to_owned);
        match (agent, prompt) {
            (None, None) if !args.has("--count") => {
                let run = args.flags.get("--run").cloned();
                self.start_worktree(origin, branch, run, focus, done, window, cx);
                Ok(())
            }
            (Some(agent), None) if count == 1 && !args.has("--run") => {
                self.start_worktree(origin, branch, Some(agent), focus, done, window, cx);
                Ok(())
            }
            (Some(agent), Some(prompt)) if !args.has("--run") => {
                // A branch name fits only one agent; several get agent-N names.
                if branch.is_some() && count != 1 {
                    return Err("worktree new [branch] (--count 1) | --count N without branch".into());
                }
                self.fan_out(origin, branch, vec![agent; count], prompt, Some(by), done, window, cx)
            }
            _ => Err("worktree new [branch] [--run <cmd> | --agent <id> [--prompt <text>] [--count N]]".into()),
        }
    }

    /// `cozzle worktree list|diff|compare`, and the others when a word is missing. Git reads in the background.
    fn worktree_read(
        &mut self,
        args: &commands::Args,
        caller: Option<(usize, usize)>,
        me: Option<(usize, usize)>,
        reply: &crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (args, reply) = (args.clone(), reply.clone());
        let here = self.workspaces[self.caller_workspace(caller)].root.clone();
        // Tabs move meanwhile, so the caller is kept by id.
        let (viewer, viewing) = (self.caller_id(caller), self.active_tab_id());
        let by = Caller::now(self.caller_id(me));
        let found = cx.background_spawn(async move { read_worktrees(&args, &here) });
        cx.spawn_in(window, async move |this, cx| {
            let found = found.await;
            let answer = this.update_in(cx, |this, window, cx| -> Result<Value, String> {
                Ok(match found? {
                    Found::Diff(text) => Value::String(text),
                    Found::List(list) => list.into_iter().map(|(path, entry)| this.with_workspace(&path, entry)).collect(),
                    Found::Compare(compared) => {
                        let first_new = crate::workspace::Tab::next_id();
                        let shown = by.acts(|| this.show_compared(compared, viewing, window, cx));
                        let caller = viewer.and_then(|id| this.find_tab(id));
                        this.note_agent_on_new_tabs(first_new, caller, cx);
                        shown
                    }
                })
            });
            if let Ok(answer) = answer {
                reply.try_send(answer).ok();
            }
        })
        .detach();
    }

    /// The `entry` of `worktree list` with the number of the workspace that is open on `path` now.
    fn with_workspace(&self, path: &Path, mut entry: Value) -> Value {
        entry["workspace"] = json!(self.workspaces.iter().position(|ws| ws.root == path).map(|w| w + 1));
        entry
    }
}

/// What git told `worktree_read`. The window makes the answer of it.
enum Found {
    /// Each worktree with its entry, which still lacks the workspace.
    List(Vec<(PathBuf, Value)>),
    Diff(String),
    Compare(Compared),
}

/// Runs git for `worktree_read`. `here` is the folder of the workspace that asked.
fn read_worktrees(args: &commands::Args, here: &Path) -> Result<Found, String> {
    let origin = worktree::origin_for(here).ok_or_else(|| tr("worktree.error.no_repo"))?;
    let pick = |word: Option<&str>| pick_worktree(here, &origin, word);
    // These close a worktree, so an unset variable in a script must not mean this one.
    if let Some(op @ ("merge" | "remove")) = args.word(1)
        && args.word(2).is_none_or(str::is_empty)
    {
        return Err(format!("missing branch: worktree {op} <branch|self> (self: this worktree)"));
    }
    match args.word(1) {
        Some("list") | None => {
            let entry = |e: worktree::Entry| {
                let base = e.branch.as_deref().and_then(|b| worktree::base_of(&origin, b));
                let group = e.branch.as_deref().and_then(|b| worktree::group_of(&origin, b));
                let entry = json!({
                    "branch": e.branch,
                    "path": e.path.display().to_string(),
                    "changes": worktree::changes(&e.path),
                    "workspace": null,
                    "base": base,
                    "fanout": group,
                });
                (e.path, entry)
            };
            Ok(Found::List(worktree::list(&origin).into_iter().map(entry).collect()))
        }
        Some("diff") => worktree::diff(&pick(args.word(2))?, args.has("--stat")).map(Found::Diff),
        Some("compare") => {
            let branches: Vec<&str> = (2..).map_while(|i| args.word(i)).collect();
            let paths = match branches.is_empty() {
                false => branches.into_iter().map(|b| worktree_on(&origin, b)).collect::<Result<Vec<_>, _>>()?,
                true => fanout_of(pick(None)?),
            };
            read_compared(paths).map(Found::Compare)
        }
        // With both words it has a card (`worktree_card`) and does not get here.
        Some("take") => Err("worktree take <branch> <path>".into()),
        Some(other) => Err(format!("unknown worktree command: {other}")),
    }
}

/// The worktrees of one Compare Side by Side.
struct Compared {
    origin: PathBuf,
    columns: Vec<Column>,
}

struct Column {
    path: PathBuf,
    branch: String,
    /// The commit where it left its base.
    from: Option<String>,
}

/// The worktree `root` and the others of its fan-out. Runs git.
fn fanout_of(root: PathBuf) -> Vec<PathBuf> {
    let others = worktree::siblings(&root).into_iter().map(|e| e.path);
    std::iter::once(root).chain(others).collect()
}

/// Runs git for `show_compared`.
fn read_compared(paths: Vec<PathBuf>) -> Result<Compared, String> {
    if paths.len() < 2 {
        return Err(tr("worktree.error.compare").into());
    }
    let origin = worktree::origin_of(&paths[0]).ok_or_else(|| tr("worktree.error.not_worktree"))?;
    let column = |path: PathBuf| Column {
        branch: ws_git::head_branch(&path).map(|(b, _)| b).unwrap_or_default(),
        from: worktree::fork_point(&path),
        path,
    };
    Ok(Compared { origin, columns: paths.into_iter().map(column).collect() })
}

/// What a request card of `worktree take|merge|remove` is about.
#[derive(Clone, PartialEq)]
struct Card {
    /// The repository the worktrees belong to.
    origin: PathBuf,
    /// The worktree that is merged or removed; the file for `take`.
    path: PathBuf,
    /// The file that `take` writes, and the `content_id` of what goes there.
    writes: Option<(PathBuf, String)>,
    /// The worktrees that close.
    closing: Vec<PathBuf>,
    lines: Vec<String>,
    /// The commit of the worktree that is merged or removed, when the card names one.
    head: Option<String>,
    /// The worktrees with changes that would be thrown away.
    dirty: Vec<PathBuf>,
    /// The user has to decide.
    asks: bool,
}

/// The card of a command in the workspace `here`. None when the command is not complete. Fails like the command
/// would, and when it cannot tell. Runs git.
fn worktree_card(args: &commands::Args, here: &Path) -> Result<Option<Card>, String> {
    let (op, branch) = match (args.word(1), args.word(2)) {
        (Some("take"), Some(branch)) if args.word(3).is_some() => ("take", branch),
        (Some(op @ ("merge" | "remove")), Some(branch)) if !branch.is_empty() => (op, branch),
        _ => return Ok(None),
    };
    let origin = worktree::origin_for(here).ok_or_else(|| tr("worktree.error.no_repo"))?;
    if let ("take", Some(rel)) = (op, args.word(3)) {
        let from = worktree_on(&origin, branch)?;
        let to = ws_git::repo_top(here).ok_or_else(|| tr("worktree.error.no_repo"))?;
        if to == from {
            return Err("worktree take: that is this worktree".into());
        }
        let file = super::cli_files::inside(&from, rel)?;
        let content = super::cli_files::content_id(&file)?;
        let target = to.join(rel);
        let to = format!("→ {}", target.display());
        let lines = vec![format!("worktree take {branch}"), file.display().to_string(), to, format!("sha256 {content}")];
        let writes = Some((target, content));
        let (closing, dirty) = (Vec::new(), Vec::new());
        return Ok(Some(Card { origin, path: file, writes, closing, lines, head: None, dirty, asks: true }));
    }
    let path = pick_worktree(here, &origin, Some(branch))?;
    let closing = if op == "merge" { closed_by_merge(&path, args) } else { vec![path.clone()] };
    let changes = |path: &Path| worktree::changes(path).ok_or_else(|| tr("worktree.error.no_repo").to_owned());
    let ignored = |path: &Path| worktree::ignored(path).ok_or_else(|| tr("worktree.error.no_repo").to_owned());
    // Commits of a detached HEAD may have no other name, and the worktree's own history goes with it.
    let on_branch = ws_git::quiet_git(&path).args(["symbolic-ref", "-q", "HEAD"]).output();
    let is_detached = !on_branch.is_ok_and(|o| o.status.success());
    // With ignored files it goes to the Trash even when nothing else changed.
    if op == "remove"
        && if changes(&path)? == 0 { ignored(&path)?.is_empty() && !is_detached } else { !args.has("--yes") }
    {
        let (lines, dirty) = (Vec::new(), Vec::new());
        return Ok(Some(Card { origin, path, writes: None, closing, lines, head: None, dirty, asks: false }));
    }
    let mut flags: Vec<&str> = args.flags.keys().map(String::as_str).collect();
    flags.sort_unstable();
    let mut lines = vec![[args.words.join(" "), flags.join(" ")].join(" ").trim().to_owned()];
    // The branch too: a merge goes into it, and it can be switched while the card waits.
    let head = |path: &Path, commit: &str| {
        let (branch, _) = ws_git::head_branch(path).ok_or_else(|| tr("worktree.error.no_repo").to_owned())?;
        Ok::<_, String>(format!("{branch} {commit}"))
    };
    let commit = |path: &Path| super::cli_git::rev(path, "HEAD");
    if op == "merge" {
        lines.push(format!("→ {} ({})", origin.display(), head(&origin, &commit(&origin)?)?));
    }
    if op == "remove" && is_detached {
        lines.push("detached HEAD: commits without a branch may be lost".to_owned());
    }
    let (mut dirty, mut allowed) = (Vec::new(), None);
    for at in &closing {
        let (changes, commit) = (changes(at)?, commit(at)?);
        lines.push(format!("{} ({}) · {changes}", at.display(), head(at, &commit)?));
        if *at == path {
            allowed = Some(commit);
        }
        lines.extend(ignored(at)?.into_iter().map(|file| format!("ignored by Git, to the Trash: {file}")));
        if changes > 0 {
            dirty.push(at.clone());
        }
    }
    Ok(Some(Card { origin, path, writes: None, closing, lines, head: allowed, dirty, asks: true }))
}

/// A hash over the changes in `worktrees`.
fn uncommitted_in(worktrees: &[PathBuf]) -> Result<Vec<u8>, String> {
    let held: Result<Vec<_>, _> = worktrees.iter().map(|path| super::cli_git::uncommitted(path)).collect();
    Ok(held?.concat())
}

/// What closing a worktree could lose.
struct Seen {
    /// Uncommitted ones.
    changes: usize,
    /// The commit HEAD is on.
    head: Option<String>,
    /// Commits that nothing else holds. None: Git cannot tell.
    unsaved: Option<usize>,
}

/// A worktree that Close Worktree removed.
struct Gone {
    in_trash: bool,
    /// The new branch with the commits that nothing else held.
    branch: Option<String>,
}

/// What the worktree `root` holds. Fails when it cannot be closed.
fn look_to_close(root: &Path) -> Result<Seen, String> {
    let changes = worktree::changes(root).ok_or_else(|| tr("worktree.error.no_repo"))?;
    worktree::check_closable(root)?;
    Ok(Seen { changes, head: worktree::head(root), unsaved: worktree::unsaved(root) })
}

/// Removes the worktree `root` that held what was `seen`. None when its commits moved since then: an agent may
/// have gone on.
fn close_seen(root: &Path, seen: &Seen, keeps_commits: bool) -> Result<Option<Gone>, String> {
    let is_same = worktree::head(root) == seen.head && worktree::unsaved(root) == seen.unsaved;
    if !keeps_commits && !is_same {
        return Ok(None);
    }
    let branch = if keeps_commits { Some(worktree::keep_commits(root)?) } else { None };
    let in_trash = worktree::remove(root, seen.changes > 0)?;
    Ok(Some(Gone { in_trash, branch }))
}

/// Why nothing may touch what the editor `tab` shows.
fn unsaved(tab: &crate::workspace::Tab) -> String {
    tr_args("worktree.error.unsaved", &[("name", &shown_name(tab))])
}

/// `path` without links, and as it is written on a disk that ignores case, so that one file has one path. A file that
/// is not there goes by its folder.
fn real_file(path: &Path) -> PathBuf {
    let in_folder = || Some(dunce::canonicalize(path.parent()?).ok()?.join(path.file_name()?));
    dunce::canonicalize(path).ok().or_else(in_folder).unwrap_or_else(|| path.to_path_buf())
}

/// The name of `tab` in a question.
fn shown_name(tab: &crate::workspace::Tab) -> String {
    tab_name(tab).unwrap_or_else(|| tab.kind.label().into())
}

/// Tells that the programs in `tabs` end.
fn running_detail(tabs: &[(usize, String)]) -> String {
    let names: Vec<&str> = tabs.iter().map(|(_, name)| name.as_str()).collect();
    tr_args("app.close.running_detail", &[("names", &names.join(", "))])
}

/// The worktree of `origin` on `branch`.
fn worktree_on(origin: &Path, branch: &str) -> Result<PathBuf, String> {
    worktree::list(origin)
        .into_iter()
        .find(|e| e.branch.as_deref() == Some(branch))
        .map(|e| e.path)
        .ok_or_else(|| tr_args("worktree.error.not_found", &[("branch", &branch)]))
}

/// The worktree a command names: a branch, or the calling worktree for `self` and no name.
fn pick_worktree(here: &Path, origin: &Path, word: Option<&str>) -> Result<PathBuf, String> {
    match word {
        None | Some("self") if worktree::origin_of(here).is_some() => Ok(here.to_path_buf()),
        None | Some("self") => Err("worktree merge|remove|diff <branch>".into()),
        Some(branch) => worktree_on(origin, branch),
    }
}

/// The worktrees `worktree merge` closes. Others with uncommitted changes stay open unless `--yes`.
fn closed_by_merge(path: &Path, args: &commands::Args) -> Vec<PathBuf> {
    let mut closing = vec![path.to_path_buf()];
    if args.has("--close-others") {
        let others = worktree::siblings(path).into_iter().map(|e| e.path);
        closing.extend(others.filter(|p| args.has("--yes") || worktree::changes(p) == Some(0)));
    }
    closing
}

/// The "Try with Several Agents" form: where it is open and how many of each agent to start.
pub(super) struct FanOut {
    root: PathBuf,
    origin: PathBuf,
    counts: Vec<(&'static crate::agent_cli::Cli, usize)>,
    /// Start was pressed and the worktrees are being made.
    busy: bool,
}

/// The agents a new worktree can start: installed here and allowed by the policy. Tests see every
/// agent, whatever the machine has.
fn worktree_agents() -> Vec<&'static crate::agent_cli::Cli> {
    let policy = crate::policy::current();
    crate::agent_cli::ALL
        .iter()
        .filter(|c| agent_permitted(&policy, c.id))
        .filter(|c| cfg!(test) || installed(c.id))
        .collect()
}

/// The worktrees of one fan-out, and why there are not as many as asked for. The ones made before an error stay.
fn add_fanout(origin: &Path, branch: Option<&str>, count: usize) -> Result<(Vec<(PathBuf, String)>, Option<String>), String> {
    worktree::fanout_room(worktree::fanout_list(origin).len(), count)?;
    let group = worktree::new_group();
    let mut made = Vec::new();
    for _ in 0..count {
        match worktree::add_in(origin, branch, Some(&group)) {
            Ok(one) => made.push(one),
            Err(error) if made.is_empty() => return Err(error),
            Err(error) => return Ok((made, Some(error))),
        }
    }
    Ok((made, None))
}

/// Whether the policy lets cozzle start the agent. A container runs only the two with deep support.
fn agent_permitted(policy: &crate::policy::Policy, id: &str) -> bool {
    let deep = crate::agent_cli::by_id(id).is_some_and(|c| c.deep.is_some());
    policy.agent_allowed(id) && (deep || !policy.containers_required())
}

/// Whether the terminal's shell can find the agent. An app started from the Dock has a short PATH, so
/// this also looks in the login shell's and in the usual install folders.
fn installed(id: &str) -> bool {
    use crate::lsp::servers;
    let windows = || [".exe", ".cmd"].iter().any(|ext| servers::find_tool(&format!("{id}{ext}")).is_some());
    crate::agent_bin::find(id).is_some() || servers::find_tool(id).is_some() || (cfg!(windows) && windows())
}

impl CozzleApp {
    /// Opens the fan-out form under a repository workspace with two of the first agent (Claude Code, if it is here).
    fn ask_fanout(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let open = |this: &mut Self, root: PathBuf, origin: PathBuf, window: &mut Window, cx: &mut Context<Self>| {
            this.worktree_ask = None;
            this.fanout_ask = Some(FanOut {
                root,
                origin,
                counts: worktree_agents()
                    .into_iter()
                    .filter(|c| c.prompt.is_some())
                    .enumerate()
                    .map(|(i, c)| (c, if i == 0 { 2 } else { 0 }))
                    .collect(),
                busy: false,
            });
            this.fanout_input
                .update(cx, |input, cx| input.set_value("", window, cx));
            this.fanout_input.read(cx).focus_handle(cx)
        };
        self.open_form(root, worktree::origin_for, open, window, cx);
    }

    /// Enter or Start in the fan-out form. It stays open until the agents start.
    pub(super) fn commit_fanout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.fanout_ask.as_ref().filter(|f| !f.busy) else {
            return;
        };
        let agents: Vec<String> = form
            .counts
            .iter()
            .flat_map(|(c, n)| std::iter::repeat_n(c.id.to_owned(), *n))
            .collect();
        let (root, origin) = (form.root.clone(), form.origin.clone());
        let prompt = self.fanout_input.read(cx).value().to_string();
        let done = move |this: &mut Self, made: Result<Value, String>, window: &mut Window, cx: &mut Context<Self>| {
            // The user may have closed it, or opened another one.
            let form = this.fanout_ask.as_mut().filter(|f| f.busy && f.root == root);
            match made {
                Ok(_) if form.is_some() => {
                    this.fanout_ask = None;
                    this.focus_active(window, cx);
                }
                Ok(_) => {}
                Err(error) => {
                    if let Some(form) = form {
                        form.busy = false;
                    }
                    this.alert(tr("worktree.failed"), error, true);
                }
            }
        };
        match self.fan_out(&origin, None, agents, &prompt, None, done, window, cx) {
            Ok(()) => {
                if let Some(form) = &mut self.fanout_ask {
                    form.busy = true;
                }
            }
            Err(error) => self.alert(tr("worktree.failed"), error, true),
        }
        cx.notify();
    }

    /// Starts one worktree per agent from the repository's current branch, each agent with `prompt`. `branch`
    /// names the worktree when there is one agent. `by`: the command that asked, possibly from an agent, so the
    /// user is told. `done` gets what started, or why nothing did.
    #[allow(clippy::too_many_arguments)]
    fn fan_out(
        &mut self,
        origin: &Path,
        branch: Option<String>,
        agents: Vec<String>,
        prompt: &str,
        by: Option<Caller>,
        done: impl FnOnce(&mut Self, Result<Value, String>, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        worktree::check_prompt(prompt)?;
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
        let lines = agents
            .iter()
            .map(|agent| worktree::prompt_line(agent, &shell).ok_or_else(|| tr("worktree.error.shell")))
            .collect::<Result<Vec<_>, _>>()?;
        let (at, repo, count, prompt) = (origin.to_path_buf(), origin.to_path_buf(), agents.len(), prompt.to_owned());
        let add = move || add_fanout(&at, branch.as_deref(), count);
        let opened = move |this: &mut Self, made: Result<_, String>, window: &mut Window, cx: &mut Context<Self>| {
            let made = made.map(|(made, stopped): (Vec<(PathBuf, String)>, Option<String>)| {
                let dirs: Vec<PathBuf> = made.iter().map(|(dir, _)| dir.clone()).collect();
                let open = made.into_iter().zip(lines).map(|((dir, branch), line)| {
                    this.open_worktree(&repo, dir, &branch, Some(line), Some(&prompt), false, window, cx)
                });
                let started: Vec<Value> = open.collect();
                // Known before `watch_worktrees` looks.
                for ws in this.workspaces.iter_mut().filter(|ws| dirs.contains(&ws.root)) {
                    ws.has_siblings = dirs.len() > 1;
                }
                if let Some(error) = stopped {
                    this.alert(tr("worktree.failed"), error, true);
                }
                if by.is_some() {
                    let head: String = prompt.chars().take(80).collect();
                    let title = tr_args("worktree.fanout.started", &[("n", &started.len())]);
                    this.alert_at(Some(Target::Workspace(repo.clone())), title, head, false);
                }
                // The prompt is free text and stays out of the audit log.
                let detail = json!({ "agents": agents, "started": started.len() });
                record_for(by.as_ref(), Some(&repo), "fanout.start", detail);
                Value::Array(started)
            });
            done(this, made, window, cx);
        };
        self.worktree_job(origin, vec![origin.to_path_buf()], add, opened, window, cx).detach();
        Ok(())
    }

    /// The fan-out form under the repository row: task field, agent counts and Start.
    pub(super) fn fanout_row(&self, ws: &Workspace, cx: &Context<Self>) -> Option<AnyElement> {
        let form = self.fanout_ask.as_ref().filter(|f| f.root == ws.root)?;
        let total: usize = form.counts.iter().map(|(_, n)| n).sum();
        let stepper = |i: usize, label: &str| {
            let n = form.counts[i].1;
            let button = |id: (&'static str, usize), name: &str, on: bool, step: isize| {
                div()
                    .id(id)
                    .size(px(theme::CONTROL_H))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(theme::RADIUS_CONTROL))
                    .bg(theme::control())
                    .when(on, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(theme::control_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(f) = &mut this.fanout_ask {
                                    f.counts[i].1 = f.counts[i].1.saturating_add_signed(step);
                                }
                                cx.notify();
                            }))
                    })
                    .when(!on, |d| d.opacity(0.4))
                    .child(icon(name, 12., theme::text_secondary()))
            };
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(div().flex_1().min_w(px(0.)).truncate().child(label.to_owned()))
                .child(button(("fanout-less", i), "minus", n > 0, -1))
                .child(
                    div()
                        .w(px(16.))
                        .flex()
                        .justify_center()
                        .text_color(theme::text_secondary())
                        .child(format!("{n}")),
                )
                .child(button(("fanout-more", i), "plus", total < worktree::max_agents(), 1))
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .pl(px(20.))
                .pr(px(6.))
                .py(px(4.))
                .text_size(px(theme::TEXT_SMALL))
                .child(Input::new(&self.fanout_input))
                .children(
                    form.counts
                        .iter()
                        .enumerate()
                        .map(|(i, (c, _))| stepper(i, c.label)),
                )
                .child(
                    div()
                        .id("fanout-start")
                        .h(px(theme::CONTROL_H))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(theme::RADIUS_CONTROL))
                        .bg(theme::accent())
                        .text_color(gpui_kit::white())
                        .when(total > 0 && !form.busy, |d| {
                            d.cursor_pointer()
                                .on_click(cx.listener(|this, _, window, cx| this.commit_fanout(window, cx)))
                        })
                        .when(total == 0 || form.busy, |d| d.opacity(0.4))
                        .gap(px(6.))
                        .when(form.busy, |d| d.child(spinner("fanout-busy", 12., gpui_kit::white().into())))
                        .child(tr("worktree.fanout.start")),
                )
                .into_any_element(),
        )
    }

    /// ⌘-click on a worktree workspace: add it to or drop it from the compare picks. False for others.
    pub(super) fn pick_for_compare(&mut self, index: usize) -> bool {
        let ws = &self.workspaces[index];
        if ws.worktree_of.is_none() {
            return false;
        }
        let root = ws.root.clone();
        if let Some(at) = self.compare_pick.iter().position(|p| *p == root) {
            self.compare_pick.remove(at);
        } else {
            self.compare_pick.push(root);
        }
        true
    }

    /// Compare Side by Side in the menu of the worktree `root`: the `picked` worktrees, or its fan-out.
    fn compare_from_menu(
        &mut self,
        root: PathBuf,
        picked: Option<Vec<PathBuf>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let viewing = self.active_tab_id();
        let read = cx.background_spawn(async move { read_compared(picked.unwrap_or_else(|| fanout_of(root))) });
        self.worktree_jobs.comparing = Some(cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            this.update_in(cx, |this, window, cx| match read {
                Ok(compared) => {
                    this.show_compared(compared, viewing, window, cx);
                }
                Err(error) => {
                    this.alert(tr("worktree.failed"), error, true);
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Compare Side by Side: in the repository workspace, one column per worktree with a Git graph tab
    /// listing its changes since it left its base, and under it a browser tab on the page that
    /// worktree's workspace shows (its dev server), if any. The repository workspace's panes are
    /// merged first; its own tabs stay in the first column. It comes into view unless the user left the tab
    /// `viewing` while git read. Gives the answer of the command.
    fn show_compared(
        &mut self,
        Compared { origin, columns: compared }: Compared,
        viewing: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Value {
        // Before the panes change, which can select another tab.
        let is_still_there = self.active_tab_id() == viewing;
        let w = match self.workspaces.iter().position(|ws| ws.root == origin) {
            Some(w) => w,
            None => {
                self.workspaces.push(Workspace::open(origin));
                self.workspaces.len() - 1
            }
        };
        let mut columns = Vec::new();
        for Column { path, branch, from } in compared {
            let mut graph = crate::workspace::Tab::new(TabKind::Graph, path.clone());
            graph.title = Some(branch.clone());
            graph.repo = Some(path.clone());
            if let Some(hash) = from {
                self.pending_compare.insert(graph.id, hash);
            }
            let preview = self
                .workspaces
                .iter()
                .find(|ws| ws.root == path)
                .and_then(|ws| ws.tabs.iter().rev().find(|t| t.kind == TabKind::Browser))
                .and_then(|shown| {
                    let url = match &shown.browser {
                        Some(b) => Some(b.read(cx).url(cx)),
                        None => shown.url.clone(),
                    };
                    preview_tab(shown, url?, &branch, &path)
                });
            columns.push((graph.id, preview.as_ref().map(|t| t.id)));
            self.workspaces[w].tabs.push(graph);
            self.workspaces[w].tabs.extend(preview);
        }
        self.workspaces[w].open = true;
        self.with_layout(w, |l| {
            l.merge_all();
            let first = l.focused;
            // One column per worktree, left to right; a preview goes under its graph.
            let mut panes: Vec<Option<usize>> = Vec::new();
            for (graph, _) in &columns {
                let pane = match panes.iter().rev().flatten().next() {
                    None => {
                        l.add_tab(first, *graph, false);
                        Some(first)
                    }
                    Some(&prev) => l.split_pane(prev, false, *graph, false),
                };
                panes.push(pane);
            }
            for (pane, (_, preview)) in panes.iter().zip(&columns) {
                if let (Some(pane), Some(preview)) = (pane, preview) {
                    l.split_pane(*pane, true, *preview, false);
                }
            }
            if let Some(Some(first)) = panes.first() {
                l.focused = *first;
            }
        });
        self.compare_pick.clear();
        if is_still_there {
            self.show_workspace(w);
            self.focus_active(window, cx);
        }
        cx.notify();
        json!({
            "workspace": w + 1,
            "panes": self.workspaces[w].layout.count(),
        })
    }

    /// Take This File: copies a file from a worktree into its repository (`worktree::look_to_take`).
    pub(super) fn take_file(&mut self, from: &Path, rel: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(origin) = worktree::origin_of(from) else {
            self.alert(tr("worktree.failed"), tr("worktree.error.not_worktree"), true);
            return cx.notify();
        };
        if let Err(error) = self.check_file(&origin.join(rel)) {
            self.alert(tr("worktree.failed"), error, true);
            return cx.notify();
        }
        let (from, to, file) = (from.to_path_buf(), origin.clone(), rel.to_owned());
        let look = move || worktree::look_to_take(&from, &to, &file);
        let rel = rel.to_owned();
        let done = move |this: &mut Self, taken: Result<PathBuf, String>, _: &mut Window, _: &mut Context<Self>| match taken {
            Ok(to) => {
                let title = tr_args("worktree.taken", &[("path", &rel)]);
                this.alert_at(Some(Target::File(to.join(&rel))), title, to.display().to_string(), false);
                this.files_taken(&to);
            }
            Err(error) => this.alert(tr("worktree.failed"), error, true),
        };
        self.take_job(&origin, look, done, window, cx);
    }
}

/// The compare preview of a worktree's browser tab: the same page in the same browser session, so
/// a page behind a test sign-in opens with that account and never with the user's own.
fn preview_tab(
    shown: &crate::workspace::Tab,
    url: String,
    branch: &str,
    worktree: &std::path::Path,
) -> Option<crate::workspace::Tab> {
    if url.is_empty() || url == "about:blank" {
        return None;
    }
    let mut tab = crate::workspace::Tab::new(TabKind::Browser, worktree.to_owned());
    tab.title = Some(branch.to_owned());
    tab.url = Some(url);
    tab.browser_session = shown.browser_session.clone();
    Some(tab)
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;
    use super::super::test_ui::{self, AppWindow};
    use crate::workspace::TabKind;

    fn repo(name: &str) -> test_ui::Repo {
        let repo = test_ui::Repo::new(name);
        repo.commit("a.txt", "base\n", "first");
        repo
    }

    #[test]
    fn a_compare_preview_stays_in_the_browser_session_of_the_tab_it_shows() {
        let worktree = std::path::Path::new("/work/feature");
        let mut shown = crate::workspace::Tab::new(TabKind::Browser, worktree.to_owned());
        shown.browser_session = Some("qa".to_owned());
        let preview = super::preview_tab(&shown, "http://localhost:3000/".into(), "feature", worktree)
            .expect("a page to preview");
        assert_eq!(preview.browser_session.as_deref(), Some("qa"));
        assert_eq!(preview.url.as_deref(), Some("http://localhost:3000/"));
        assert!(super::preview_tab(&shown, "about:blank".into(), "feature", worktree).is_none());
    }

    fn roots(app: &AppWindow, cx: &mut TestAppContext) -> Vec<std::path::PathBuf> {
        app.read(cx, |a, _| a.workspaces.iter().map(|w| w.root.clone()).collect())
    }

    /// Commits `text` to `file` inside the worktree at `dir`.
    fn commit_in(dir: &std::path::Path, file: &str, text: &str) {
        std::fs::write(dir.join(file), text).unwrap();
        for args in [vec!["add", file], vec!["commit", "-q", "-m", "work"]] {
            let ok = std::process::Command::new("git").arg("-C").arg(dir).args(&args).status().unwrap();
            assert!(ok.success());
        }
    }

    #[gpui_kit::test]
    fn new_opens_the_worktree_right_after_its_repository(cx: &mut TestAppContext) {
        let other = repo("wt-new-other");
        let repo = repo("wt-new");
        let app = test_ui::open_app(cx, &[&repo.work, &other.work]);
        let made = app.command(cx, None, &["worktree", "new", "feature"]).expect("created");
        assert_eq!(made["branch"], "feature");
        assert_eq!(made["workspace"], 2);
        let roots = roots(&app, cx);
        assert_eq!(roots.len(), 3);
        assert_eq!(roots[1].to_str(), made["path"].as_str());
        assert_eq!(roots[2], other.work);
        assert_eq!(app.read(cx, |a, _| a.active_workspace), 0, "no --focus: the user's view stays");
        assert_eq!(app.read(cx, |a, _| a.workspaces[1].worktree_of.clone()), Some(repo.work.clone()));
        assert_eq!(repo.git(&["branch", "--list", "--format=%(refname:short)", "feature"]), "feature");
    }

    #[gpui_kit::test]
    fn new_with_focus_switches_to_it(cx: &mut TestAppContext) {
        let repo = repo("wt-focus");
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.command(cx, None, &["worktree", "new", "focused", "--focus"]).expect("created");
        assert_eq!(app.read(cx, |a, _| (a.active_workspace, a.active_tab)), (1, 0));
    }

    /// Git looks for the repository first, and the user can go elsewhere meanwhile.
    #[gpui_kit::test]
    fn new_with_focus_takes_no_one_away_from_another_tab(cx: &mut TestAppContext) {
        let (repo, other) = (repo("wt-focus-left"), test_ui::Repo::new("wt-focus-other"));
        let app = test_ui::open_app(cx, &[&repo.work, &other.work]);
        let args = ["worktree", "new", "late", "--focus"].map(str::to_owned);
        app.act(cx, |a, window, cx| {
            let (reply, _answer) = smol::channel::unbounded();
            a.worktree_new(&super::commands::Args::parse(&args), Some((0, 0)), None, &reply, window, cx);
            a.select_tab(1, 0);
        });
        assert_eq!(roots(&app, cx).len(), 3);
        assert_eq!(app.read(cx, |a, _| a.workspaces[a.active_workspace].root.clone()), other.work);
    }

    #[gpui_kit::test]
    fn new_refuses_a_bad_branch_name(cx: &mut TestAppContext) {
        let repo = repo("wt-bad");
        let app = test_ui::open_app(cx, &[&repo.work]);
        assert!(app.command(cx, None, &["worktree", "new", "bad..name"]).is_err());
        assert_eq!(roots(&app, cx).len(), 1);
    }

    #[gpui_kit::test]
    fn outside_a_repository_every_worktree_command_fails(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("cozzle-ui-wt-plain-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = test_ui::open_app(cx, &[&dir]);
        assert!(app.command(cx, None, &["worktree", "list"]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn list_reports_branch_changes_and_open_workspace(cx: &mut TestAppContext) {
        let repo = repo("wt-list");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let made = app.command(cx, None, &["worktree", "new", "listed"]).unwrap();
        std::fs::write(std::path::Path::new(made["path"].as_str().unwrap()).join("new.txt"), "x").unwrap();
        let list = app.command(cx, None, &["worktree", "list"]).unwrap();
        let entry = list.as_array().unwrap().iter().find(|e| e["branch"] == "listed").expect("listed");
        assert_eq!(entry["workspace"], 2);
        assert_eq!(entry["changes"], 1);
        assert_eq!(entry["base"], "main");
    }

    fn first_tab(app: &AppWindow, cx: &mut TestAppContext) -> usize {
        app.read(cx, |a, _| a.workspaces[0].tabs[0].id)
    }

    /// Runs a command the user decides and allows it.
    fn allowed(
        app: &AppWindow,
        cx: &mut TestAppContext,
        tab: impl Into<Option<usize>>,
        args: &[&str],
    ) -> Result<serde_json::Value, String> {
        let rx = app.command_later(cx, tab.into(), args);
        assert!(rx.try_recv().is_err(), "{args:?} waits");
        let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
        app.act(cx, |a, _, cx| a.answer_ask(seq, crate::agent_ask::Choice::Allow, cx));
        test_ui::settle(cx, app.window);
        rx.try_recv().expect("answered")
    }

    /// Opens a tab of the user with vim in it, in the workspace on `root`.
    fn vim_in(app: &AppWindow, cx: &mut TestAppContext, root: &std::path::Path) -> usize {
        let id = app.act(cx, |a, window, cx| {
            let w = a.workspaces.iter().position(|ws| ws.root == root).expect("open");
            a.workspaces[w].tabs.push(crate::workspace::Tab::new(TabKind::Shell, root.to_path_buf()));
            let t = a.workspaces[w].tabs.len() - 1;
            a.make_terminal(w, t, window, cx);
            a.workspaces[w].tabs[t].id
        });
        app.front(cx, id, "vim");
        test_ui::wait_until(cx, app.window, |cx| app.read(cx, |a, _| a.tab_ref(id).is_some_and(|t| t.busy)));
        id
    }

    /// Two worktrees of one fan-out that `me` started, and the branch of the first, which has a commit of `b.txt`.
    fn two_tries(app: &AppWindow, cx: &mut TestAppContext, me: usize) -> (String, [std::path::PathBuf; 2]) {
        let new = ["worktree", "new", "--agent", "claude", "--prompt", "try", "--count", "2"];
        let made = app.command(cx, Some(me), &new).expect("created");
        let dirs = [0, 1].map(|i| std::path::PathBuf::from(made[i]["path"].as_str().expect("a path")));
        commit_in(&dirs[0], "b.txt", "kept\n");
        (made[0]["branch"].as_str().expect("a branch").to_owned(), dirs)
    }

    /// The paths in one list of an answer. Compared as paths, because git writes them with `/` on Windows.
    fn paths(list: &serde_json::Value) -> Vec<std::path::PathBuf> {
        list.as_array().expect("a list").iter().map(|p| p.as_str().expect("a path").into()).collect()
    }

    /// Commands that close worktrees end programs only in tabs the caller opened, and check all of them
    /// before they change anything.
    #[gpui_kit::test]
    fn closing_worktrees_spares_programs_the_caller_did_not_start(cx: &mut TestAppContext) {
        let repo = repo("wt-spare");
        let app = fanout_app(cx, &repo);
        let me = first_tab(&app, cx);
        let made = app
            .command(cx, Some(me), &["worktree", "new", "--agent", "claude", "--prompt", "try", "--count", "2"])
            .unwrap();
        let of = |i: usize| {
            let dir = std::path::PathBuf::from(made[i]["path"].as_str().unwrap());
            (made[i]["branch"].as_str().unwrap().to_owned(), dir, made[i]["tab"].as_u64().unwrap() as usize)
        };
        let ((branch, dir, agent), (other, other_dir, other_agent)) = (of(0), of(1));
        app.front(cx, agent, "claude");
        app.front(cx, other_agent, "claude");
        // The agent's own dev server: opened by a tab the caller opened.
        let server = app.command(cx, Some(other_agent), &["tab", "new"]).unwrap();
        app.front(cx, server["id"].as_u64().unwrap() as usize, "node");
        commit_in(&dir, "b.txt", "kept\n");
        // The user's editor in the other worktree.
        let user = vim_in(&app, cx, &other_dir);
        for args in [&["worktree", "merge", &branch, "--close-others"][..], &["worktree", "remove", &other]] {
            let error = app.command(cx, Some(me), args).unwrap_err();
            assert!(error.contains("vim") && error.contains(&format!("tab {user}")), "{args:?}: {error}");
        }
        // An unknown caller may not end the agents either, nor may an agent end its own session.
        let unproved = app.command_with_key(cx, None, None, &["worktree", "merge", &branch]);
        assert_eq!(unproved.try_recv().expect("answered"), Err(super::super::cli_access::NO_TAB.to_owned()));
        assert!(app.command(cx, Some(agent), &["worktree", "remove", "self"]).unwrap_err().contains("claude"));
        assert!(!repo.work.join("b.txt").exists(), "nothing was merged");
        assert!(dir.exists() && other_dir.exists());
        assert_eq!(roots(&app, cx).len(), 3);

        app.at_prompt(cx, user);
        app.front(cx, me, "claude");
        allowed(&app, cx, me, &["worktree", "merge", &branch, "--close-others"]).expect("merged");
        // The event comes from code the user's own click runs too. Here it was the agent.
        let agent = (serde_json::json!({ "kind": "agent", "agent": "claude" }), serde_json::json!(me));
        assert_eq!(test_ui::audited("worktree.merge"), [agent]);
        assert_eq!(roots(&app, cx), std::slice::from_ref(&repo.work));
        assert!(repo.work.join("b.txt").exists());
    }

    /// Unsaved edits live only in the editor, so `--yes` (which sends files on disk to the Trash) does
    /// not cover them.
    #[gpui_kit::test]
    fn closing_worktrees_refuses_unsaved_edits_before_anything_changes(cx: &mut TestAppContext) {
        let repo = repo("wt-unsaved");
        let app = fanout_app(cx, &repo);
        let me = first_tab(&app, cx);
        let made = app
            .command(cx, Some(me), &["worktree", "new", "--agent", "claude", "--prompt", "try", "--count", "2"])
            .unwrap();
        let dirs = [0, 1].map(|i| std::path::PathBuf::from(made[i]["path"].as_str().unwrap()));
        let branches = [0, 1].map(|i| made[i]["branch"].as_str().unwrap());
        commit_in(&dirs[0], "b.txt", "kept\n");
        let edit = |cx: &mut TestAppContext, dir: &std::path::Path, dirty: bool| {
            let dir = dir.to_path_buf();
            app.act(cx, move |a, _, _| {
                let ws = a.workspaces.iter_mut().find(|ws| ws.root == dir).expect("open");
                ws.tabs.retain(|t| t.kind != TabKind::Editor);
                let mut tab = crate::workspace::Tab::new(TabKind::Editor, dir.clone());
                tab.file = Some(dir.join("a.txt"));
                tab.dirty = dirty;
                ws.tabs.push(tab);
            });
        };
        let refused = |cx: &mut TestAppContext, args: &[&str]| {
            let error = app.command(cx, Some(me), args).unwrap_err();
            assert!(error.contains("a.txt") && error.contains("unsaved"), "{args:?}: {error}");
            assert!(!repo.work.join("b.txt").exists(), "{args:?} merged");
            assert!(dirs.iter().all(|d| d.exists()), "{args:?} removed a worktree");
            assert_eq!(roots(&app, cx).len(), 3, "{args:?}");
        };
        edit(cx, &dirs[0], true);
        for op in ["merge", "remove"] {
            refused(cx, &["worktree", op, branches[0]]);
            refused(cx, &["worktree", op, branches[0], "--yes"]);
        }
        edit(cx, &dirs[0], false);
        edit(cx, &dirs[1], true);
        refused(cx, &["worktree", "merge", branches[0], "--close-others"]);
        refused(cx, &["worktree", "merge", branches[0], "--close-others", "--yes"]);
        edit(cx, &dirs[1], false);
        allowed(&app, cx, me, &["worktree", "merge", branches[0], "--close-others"]).expect("merged");
        assert!(repo.work.join("b.txt").exists());
    }

    #[gpui_kit::test]
    fn merge_brings_the_work_home_and_closes_the_workspace(cx: &mut TestAppContext) {
        let repo = repo("wt-merge");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let me = first_tab(&app, cx);
        let made = app.command(cx, Some(me), &["worktree", "new", "done"]).unwrap();
        let dir = std::path::PathBuf::from(made["path"].as_str().unwrap());
        commit_in(&dir, "b.txt", "from the worktree\n");
        let merged = allowed(&app, cx, me, &["worktree", "merge", "done"]).expect("merged");
        assert_eq!(merged["merged"], "done");
        assert_eq!(std::fs::read_to_string(repo.work.join("b.txt")).unwrap(), "from the worktree\n");
        assert_eq!(roots(&app, cx).len(), 1);
        assert!(!dir.exists());
        assert_eq!(app.read(cx, |a, _| a.alerts.len()), 1);
    }

    /// A merge goes into the branch on the card, not into one that took its place at the same commit.
    #[gpui_kit::test]
    fn merge_refuses_a_branch_that_changed_while_the_card_waited(cx: &mut TestAppContext) {
        let repo = repo("wt-switch");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let me = first_tab(&app, cx);
        let made = app.command(cx, Some(me), &["worktree", "new", "done"]).unwrap();
        commit_in(std::path::Path::new(made["path"].as_str().unwrap()), "b.txt", "new\n");
        let rx = app.command_later(cx, Some(me), &["worktree", "merge", "done"]);
        repo.git(&["switch", "-q", "-c", "other"]);
        let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
        app.act(cx, |a, _, cx| a.answer_ask(seq, crate::agent_ask::Choice::Allow, cx));
        test_ui::settle(cx, app.window);
        assert!(rx.try_recv().expect("answered").is_err());
        assert!(!repo.work.join("b.txt").exists());
    }

    /// The commits of a detached HEAD may have no other name.
    #[gpui_kit::test]
    fn removing_a_detached_worktree_asks(cx: &mut TestAppContext) {
        let repo = repo("wt-detached");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let me = first_tab(&app, cx);
        let made = app.command(cx, Some(me), &["worktree", "new", "loose"]).unwrap();
        let dir = std::path::PathBuf::from(made["path"].as_str().unwrap());
        repo.git(&["-C", dir.to_str().unwrap(), "switch", "-q", "--detach"]);
        // Without a branch only `self` names it.
        let there = app.read(cx, |a, _| a.workspaces[1].tabs[0].id);
        app.dispatch(cx, crate::shortcuts::SelectWorkspace(1));
        app.at_prompt(cx, there);
        let rx = app.command_later(cx, Some(there), &["worktree", "remove", "self"]);
        if let Ok(early) = rx.try_recv() {
            panic!("did not wait: {early:?}");
        }
        let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
        app.act(cx, |a, _, cx| a.answer_ask(seq, crate::agent_ask::Choice::Deny, cx));
        test_ui::settle(cx, app.window);
        assert!(rx.try_recv().expect("answered").is_err() && dir.exists());
    }

    #[gpui_kit::test]
    fn merge_conflict_opens_the_graph_in_the_repository(cx: &mut TestAppContext) {
        let repo = repo("wt-conflict");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let me = first_tab(&app, cx);
        let made = app.command(cx, Some(me), &["worktree", "new", "clash"]).unwrap();
        let dir = std::path::PathBuf::from(made["path"].as_str().unwrap());
        commit_in(&dir, "a.txt", "theirs\n");
        repo.commit("a.txt", "ours\n", "ours");
        assert!(allowed(&app, cx, me, &["worktree", "merge", "clash"]).is_err());
        let (w, kind) = app.read(cx, |a, _| {
            (a.active_workspace, a.workspaces[a.active_workspace].tabs[a.active_tab].kind)
        });
        assert_eq!(w, 0);
        assert!(kind == TabKind::Graph, "the graph tab is shown");
        assert_eq!(roots(&app, cx).len(), 2, "the worktree stays open");
        repo.git_may_fail(&["merge", "--abort"]);
    }

    #[gpui_kit::test]
    fn remove_drops_a_clean_worktree_and_refuses_a_dirty_one(cx: &mut TestAppContext) {
        let repo = repo("wt-remove");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let me = first_tab(&app, cx);
        let clean = app.command(cx, Some(me), &["worktree", "new", "clean"]).unwrap();
        let dirty = app.command(cx, Some(me), &["worktree", "new", "dirty"]).unwrap();
        let dirty_dir = std::path::PathBuf::from(dirty["path"].as_str().unwrap());
        std::fs::write(dirty_dir.join("a.txt"), "changed\n").unwrap();
        // Without --yes a dirty worktree is kept (with it, it would go to the Trash).
        assert!(app.command(cx, Some(me), &["worktree", "remove", "dirty"]).is_err());
        // With it the user decides.
        for choice in [crate::agent_ask::Choice::Deny, crate::agent_ask::Choice::Allow] {
            let rx = app.command_later(cx, Some(me), &["worktree", "remove", "dirty", "--yes"]);
            assert!(rx.try_recv().is_err(), "waits");
            // As many changes as before, but not the same.
            std::fs::write(dirty_dir.join("a.txt"), format!("{choice:?}\n")).unwrap();
            let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
            app.act(cx, |a, _, cx| a.answer_ask(seq, choice, cx));
            test_ui::settle(cx, app.window);
            assert!(rx.try_recv().expect("answered").is_err());
            assert!(dirty_dir.exists());
        }
        // A file that Git ignores asks too, by name.
        std::fs::write(repo.work.join(".git/info/exclude"), ".env\n").unwrap();
        let clean_dir = std::path::PathBuf::from(clean["path"].as_str().unwrap());
        std::fs::write(clean_dir.join(".env"), "mine\n").unwrap();
        let rx = app.command_later(cx, Some(me), &["worktree", "remove", "clean"]);
        let (seq, card) = app.read(cx, |a, _| a.asks.last().map(|a| (a.seq, format!("{:?}", a.ask)))).expect("a card");
        assert!(card.contains(".env"), "{card}");
        app.act(cx, |a, _, cx| a.answer_ask(seq, crate::agent_ask::Choice::Deny, cx));
        test_ui::settle(cx, app.window);
        assert!(rx.try_recv().expect("answered").is_err() && clean_dir.join(".env").is_file());
        std::fs::remove_file(clean_dir.join(".env")).unwrap();
        // What cannot be read does not count as clean.
        let index = repo.work.join(".git/worktrees/dirty/index");
        std::fs::write(&index, "broken").unwrap();
        assert!(app.command(cx, Some(me), &["worktree", "remove", "dirty", "--yes"]).is_err());
        assert!(dirty_dir.exists());
        app.command(cx, Some(me), &["worktree", "remove", "clean"]).expect("removed");
        assert!(!std::path::Path::new(clean["path"].as_str().unwrap()).exists());
        assert_eq!(roots(&app, cx).len(), 2);
    }

    #[gpui_kit::test]
    fn take_copies_one_file_from_a_worktree(cx: &mut TestAppContext) {
        let repo = repo("wt-take");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let made = app.command(cx, None, &["worktree", "new", "giver"]).unwrap();
        let dir = std::path::PathBuf::from(made["path"].as_str().unwrap());
        std::fs::write(dir.join("a.txt"), "better\n").unwrap();
        let taken = allowed(&app, cx, None, &["worktree", "take", "giver", "a.txt"]).expect("taken");
        assert_eq!(taken["taken"], "a.txt");
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "better\n");
        assert!(app.command(cx, None, &["worktree", "take", "giver"]).is_err());
        assert!(app.command(cx, None, &["worktree", "take", "nobody", "a.txt"]).is_err());
    }

    /// Opens `file` in an editor tab and types `typed` there without saving. Gives the tab.
    fn type_in(app: &AppWindow, cx: &mut TestAppContext, file: &std::path::Path) -> usize {
        app.act(cx, |a, window, cx| {
            a.open_file(file, None, false, window, cx).expect("opens");
            a.active_editor().expect("an editor").update(cx, |s, cx| s.set_value("typed\n", window, cx));
            let id = a.active_tab_id().expect("a tab");
            a.tab_mut(id).expect("open").dirty = true;
            id
        })
    }

    /// Git sees no change, because the text is only in the editor. The file counts under every name it has.
    #[gpui_kit::test]
    fn take_refuses_a_file_with_unsaved_text(cx: &mut TestAppContext) {
        let repo = repo("wt-take-typed");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let me = first_tab(&app, cx);
        let made = app.command(cx, Some(me), &["worktree", "new", "giver"]).expect("created");
        let dir = std::path::PathBuf::from(made["path"].as_str().expect("a path"));
        std::fs::write(dir.join("a.txt"), "theirs\n").unwrap();
        let file = repo.work.join("a.txt");
        let take = ["worktree", "take", "giver", "a.txt"];
        let tab = type_in(&app, cx, &file);
        let mut names = vec![file.clone(), repo.work.join("A.TXT")];
        // Where the file system tells the two apart, the second is another file.
        names.retain(|name| name.exists());
        #[cfg(unix)]
        {
            let link = repo.work.with_file_name("link");
            std::os::unix::fs::symlink(&repo.work, &link).unwrap();
            names.push(link.join("a.txt"));
        }
        for name in names {
            app.act(cx, |a, _, _| a.tab_mut(tab).expect("open").file = Some(name.clone()));
            let shown = name.file_name().expect("a name").display().to_string();
            let told = crate::i18n::tr_args("worktree.error.unsaved", &[("name", &shown)]);
            assert_eq!(app.command(cx, Some(me), &take), Err(told.clone()), "{name:?}");
            assert!(app.read(cx, |a, _| a.asks.is_empty()), "{name:?}: nobody is asked");
            app.act(cx, |a, window, cx| {
                a.take_file(&dir, "a.txt", window, cx);
                assert!(a.worktree_jobs.busy.is_empty(), "{name:?}: no job starts");
            });
            assert_eq!(app.read(cx, |a, _| a.alerts[0].body.clone()), told, "{name:?}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "base\n", "{name:?}");
        }
        let text = app.read(cx, |a, cx| a.tab_ref(tab).and_then(|t| t.editor.as_ref()).map(|e| e.read(cx).value().to_string()));
        assert_eq!(text.as_deref(), Some("typed\n"));
        // An open file without such text is taken.
        app.act(cx, |a, _, _| a.tab_mut(tab).expect("open").dirty = false);
        allowed(&app, cx, me, &take).expect("taken");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "theirs\n");
    }

    /// A take waits while Git works on the repository. What the user wrote until then stays, and what the card did
    /// not show is not taken.
    #[gpui_kit::test]
    fn a_waiting_take_overwrites_nothing_new(cx: &mut TestAppContext) {
        let repo = repo("wt-take-turn");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let me = first_tab(&app, cx);
        let made = app.command(cx, Some(me), &["worktree", "new", "giver"]).expect("created");
        let theirs = std::path::Path::new(made["path"].as_str().expect("a path")).join("a.txt");
        let ours = repo.work.join("a.txt");
        let dirty = crate::i18n::tr_args("worktree.error.take_dirty", &[("path", &"a.txt")]);
        let unsaved = crate::i18n::tr_args("worktree.error.unsaved", &[("name", &"a.txt")]);
        for (case, refused, left) in [
            ("nothing", None, "better\n"),
            ("ours", Some(dirty), "mine\n"),
            ("theirs", Some(super::CHANGED.to_owned()), "base\n"),
            // The last one, because the text stays in the editor.
            ("typed", Some(unsaved), "base\n"),
        ] {
            std::fs::write(&theirs, "better\n").unwrap();
            let turn = app.act(cx, |a, _, _| a.worktree_jobs.turn(&repo.work));
            let held = turn.try_lock().expect("no job runs");
            let rx = app.command_later(cx, Some(me), &["worktree", "take", "giver", "a.txt"]);
            let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
            app.act(cx, |a, _, cx| a.answer_ask(seq, crate::agent_ask::Choice::Allow, cx));
            test_ui::settle(cx, app.window);
            assert!(rx.is_empty(), "{case}: it waits, and the window does not");
            assert_eq!(std::fs::read_to_string(&ours).unwrap(), "base\n", "{case}");
            match case {
                "ours" => std::fs::write(&ours, "mine\n").unwrap(),
                "theirs" => std::fs::write(&theirs, "another\n").unwrap(),
                "typed" => {
                    type_in(&app, cx, &ours);
                }
                _ => {}
            }
            drop(held);
            test_ui::settle(cx, app.window);
            assert_eq!(rx.try_recv().expect("answered").err(), refused, "{case}");
            assert_eq!(std::fs::read_to_string(&ours).unwrap(), left, "{case}");
            repo.git(&["checkout", "-q", "--", "a.txt"]);
        }
    }

    /// Git reads them, which can take long in a large repository or on a slow disk.
    #[gpui_kit::test]
    fn the_window_does_not_wait_for_list_diff_and_compare(cx: &mut TestAppContext) {
        let repo = repo("wt-read-wait");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let me = first_tab(&app, cx);
        for name in ["one", "two"] {
            app.command(cx, Some(me), &["worktree", "new", name]).expect("created");
        }
        app.front(cx, me, "claude");
        let list = app.command_in_background(cx, Some(me), &["worktree", "list"]).expect("listed");
        let open = |name: &str| {
            let entry = list.as_array().expect("a list").iter().find(|e| e["branch"] == name);
            entry.expect("listed")["workspace"].clone()
        };
        assert_eq!([open("one"), open("two")], [2, 3]);
        let diff = app.command_in_background(cx, Some(me), &["worktree", "diff", "one"]);
        assert_eq!(diff, Ok("".into()));
        let shown = app.command_in_background(cx, Some(me), &["worktree", "compare", "one", "two"]).expect("shown");
        assert_eq!(shown["workspace"], 1);
        let owners = app.read(cx, |a, _| {
            let graphs = a.workspaces[0].tabs.iter().filter(|t| t.kind == TabKind::Graph);
            graphs.map(|t| t.agents.clone()).collect::<Vec<_>>()
        });
        assert_eq!(owners, [[(me, "claude")], [(me, "claude")]], "the tabs name the agent that opened them");
    }

    #[gpui_kit::test]
    fn compare_opens_once_and_takes_no_one_away_from_another_tab(cx: &mut TestAppContext) {
        let (repo, other) = (repo("wt-compare-once"), test_ui::Repo::new("wt-compare-other"));
        let app = test_ui::open_app(cx, &[&repo.work, &other.work]);
        for name in ["one", "two"] {
            app.command(cx, None, &["worktree", "new", name]).expect("created");
        }
        let graphs = |a: &super::CozzleApp| a.workspaces[0].tabs.iter().filter(|t| t.kind == TabKind::Graph).count();
        app.act(cx, |a, window, cx| {
            assert!(a.pick_for_compare(1) && a.pick_for_compare(2));
            let entries = a.worktree_entries(1);
            let run = entries.into_iter().find_map(|e| match e {
                crate::menu::Entry::Item { label, run, .. } if label == crate::i18n::tr("worktree.menu.compare") => Some(run),
                _ => None,
            });
            let run = run.expect("in the menu");
            let ((), programs) = crate::background::programs_of(|| {
                run(a, window, cx);
                run(a, window, cx);
            });
            assert!(programs.is_empty(), "{programs:?}");
            assert_eq!(graphs(a), 0, "git reads in the background");
            a.select_tab(3, 0);
        });
        assert_eq!(app.read(cx, |a, _| (graphs(a), a.active_workspace)), (2, 3));
    }

    #[gpui_kit::test]
    fn diff_stat_lists_changed_files(cx: &mut TestAppContext) {
        let repo = repo("wt-diff");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let made = app.command(cx, None, &["worktree", "new", "differ"]).unwrap();
        let dir = std::path::PathBuf::from(made["path"].as_str().unwrap());
        commit_in(&dir, "c.txt", "new\n");
        let diff = app.command(cx, None, &["worktree", "diff", "differ", "--stat"]).unwrap();
        assert!(diff.as_str().unwrap().contains("c.txt"), "{diff}");
        assert!(app.command(cx, None, &["worktree", "nope"]).is_err());
    }

    /// Runs the menu entry labelled `label` of workspace `w`'s worktree menu.
    fn pick(app: &AppWindow, cx: &mut TestAppContext, w: usize, label: &str) {
        let label = label.to_owned();
        app.act(cx, move |a, window, cx| {
            let run = a
                .worktree_entries(w)
                .into_iter()
                .find_map(|e| match e {
                    crate::menu::Entry::Item { label: l, run, .. } if l == label.as_str() => Some(run),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("no menu entry {label}"));
            run(a, window, cx);
        });
    }

    #[gpui_kit::test]
    fn the_menu_starts_an_agent_in_a_named_worktree(cx: &mut TestAppContext) {
        let repo = repo("wt-menu-agent");
        let app = test_ui::open_app(cx, &[&repo.work]);
        pick(&app, cx, 0, &crate::i18n::tr_args("worktree.menu.agent", &[("agent", &"Gemini CLI")]));
        let suggested = app.read(cx, |a, cx| a.worktree_input.read(cx).value().to_string());
        assert!(!suggested.is_empty(), "a free name is filled in");
        app.act(cx, |a, window, cx| {
            a.worktree_input.update(cx, |s, cx| s.set_value("agent-work", window, cx));
            a.commit_worktree_branch(window, cx);
        });
        let (count, tab) = app.read(cx, |a, _| (a.workspaces.len(), a.workspaces[1].tabs[0].id));
        assert_eq!(count, 2);
        assert_eq!(app.read(cx, |a, _| a.active_workspace), 1, "the new worktree is shown");
        app.started(cx, tab);
        test_ui::wait_until(cx, app.window, |_| test_ui::typed(tab).trim_end().ends_with("gemini"));
    }

    /// Git looks for the repository and a free name, which can take long on a slow disk.
    #[gpui_kit::test]
    fn the_window_does_not_wait_for_the_forms(cx: &mut TestAppContext) {
        use gpui_kit::Focusable as _;
        let (repo, other) = (repo("wt-form-wait"), repo("wt-form-other"));
        let app = test_ui::open_app(cx, &[&repo.work, &other.work]);
        let terminal = first_tab(&app, cx);
        app.started(cx, terminal);
        for (form, user_leaves) in [("branch", false), ("branch", true), ("agents", false), ("agents", true)] {
            // Also ends the form of the last round, which had the keyboard.
            app.act(cx, |a, window, cx| {
                a.focus_active(window, cx);
                a.fanout_ask = None;
            });
            app.act(cx, |a, window, cx| {
                a.worktree_ask = None;
                let ((), programs) = crate::background::programs_of(|| {
                    for root in [&repo.work, &other.work] {
                        match form {
                            "branch" => a.ask_worktree_branch(root.clone(), None, window, cx),
                            _ => a.ask_fanout(root.clone(), window, cx),
                        }
                    }
                });
                assert!(programs.is_empty(), "{form}: {programs:?}");
                assert!(a.worktree_ask.is_none() && a.fanout_ask.is_none(), "{form}: git reads in the background");
                let marks = [0, 1].map(|w| a.worktree_progress(w, &a.workspaces[w]).is_some());
                assert_eq!(marks, [false, true], "{form}: the row of the last click shows it");
                if user_leaves {
                    a.focus.focus(window, cx);
                }
            });
            let (root, has_keys) = app.act(cx, |a, window, cx| {
                let (root, field) = match form {
                    "branch" => (a.worktree_ask.as_ref().map(|(root, ..)| root.clone()), &a.worktree_input),
                    _ => (a.fanout_ask.as_ref().map(|f| f.root.clone()), &a.fanout_input),
                };
                (root, field.read(cx).focus_handle(cx).is_focused(window))
            });
            assert_eq!(root.as_ref(), Some(&other.work), "{form}: one form, for the last click");
            assert_eq!(has_keys, !user_leaves, "{form}: it takes the keyboard only from where the click was");
            assert!(app.read(cx, |a, _| a.worktree_progress(1, &a.workspaces[1]).is_none()), "{form}");
        }
        app.act(cx, |a, window, cx| {
            (a.worktree_ask, a.fanout_ask) = (None, None);
            a.ask_fanout(other.work.clone(), window, cx);
            a.workspaces.remove(1);
        });
        assert!(app.read(cx, |a, _| a.fanout_ask.is_none() && a.alerts.is_empty()), "its workspace is closed");
    }

    /// The menu shows what was last seen. What the click is about, git is asked again.
    #[gpui_kit::test]
    fn the_menu_of_a_worktree_asks_git_for_nothing(cx: &mut TestAppContext) {
        let repo = repo("wt-menu-kept");
        let app = fanout_app(cx, &repo);
        let me = first_tab(&app, cx);
        let (_, dirs) = two_tries(&app, cx, me);
        let others = crate::i18n::tr("worktree.menu.merge_others");
        let names_others = |cx: &mut TestAppContext| {
            let (entries, programs) = app.act(cx, |a, _, _| crate::background::programs_of(|| a.worktree_entries(1)));
            assert!(programs.is_empty(), "{programs:?}");
            entries.iter().any(|e| matches!(e, crate::menu::Entry::Item { label, .. } if *label == others))
        };
        let look = |cx: &mut TestAppContext| app.act(cx, |_, _, cx| super::CozzleApp::watch_worktrees(cx));
        assert!(names_others(cx), "known as soon as they are open");
        app.act(cx, |a, _, _| a.workspaces[1].has_siblings = false);
        look(cx);
        assert!(names_others(cx), "the background found it");
        // The second one is no longer part of it, and nobody looked since.
        let branch = repo.git(&["-C", dirs[1].to_str().expect("utf-8"), "branch", "--show-current"]);
        repo.git(&["config", "--unset", &format!("branch.{branch}.cozzlefanout")]);
        assert!(names_others(cx), "the menu does not ask git");
        pick(&app, cx, 1, others);
        assert!(repo.work.join("b.txt").is_file() && !dirs[0].exists(), "the first one was merged");
        assert!(dirs[1].join("a.txt").is_file(), "the job looked again and closed no other");
        assert_eq!(roots(&app, cx), [repo.work.clone(), dirs[1].clone()]);
        look(cx);
        assert!(!names_others(cx));
    }

    /// `git worktree add` runs hooks and filters, which can take long or never end.
    #[gpui_kit::test]
    fn the_window_does_not_wait_for_a_new_worktree(cx: &mut TestAppContext) {
        let (repo, other) = (repo("wt-menu-wait"), test_ui::Repo::new("wt-menu-wait-other"));
        let app = test_ui::open_app(cx, &[&repo.work, &other.work]);
        for (name, user_leaves) in [("first", false), ("second", true)] {
            app.act(cx, |a, _, _| a.select_tab(0, 0));
            pick(&app, cx, 0, crate::i18n::tr("worktree.menu.shell"));
            app.act(cx, |a, window, cx| {
                let before = a.workspaces.len();
                a.worktree_input.update(cx, |s, cx| s.set_value(name, window, cx));
                a.commit_worktree_branch(window, cx);
                a.commit_worktree_branch(window, cx);
                let is_made = repo.git_ok(&["rev-parse", "-q", "--verify", &format!("refs/heads/{name}")]).is_some();
                assert!(!is_made && a.workspaces.len() == before, "it is made in the background");
                assert!(a.worktree_progress(0, &a.workspaces[0]).is_some(), "the repository's row shows it");
                if user_leaves {
                    a.select_tab(before - 1, 0);
                }
            });
            let shown = app.read(cx, |a, _| a.workspaces[a.active_workspace].root.clone());
            assert_eq!(shown == other.work, user_leaves, "it takes no one away from another tab");
            assert!(app.read(cx, |a, _| a.worktree_progress(0, &a.workspaces[0]).is_none()));
        }
        assert_eq!(roots(&app, cx).len(), 4, "one worktree for each name");
        assert_eq!(app.read(cx, |a, _| a.alerts.len()), 0);
    }

    #[gpui_kit::test]
    fn a_name_git_refuses_is_an_alert(cx: &mut TestAppContext) {
        let repo = repo("wt-menu-bad");
        let app = test_ui::open_app(cx, &[&repo.work]);
        pick(&app, cx, 0, crate::i18n::tr("worktree.menu.shell"));
        app.act(cx, |a, window, cx| {
            a.worktree_input.update(cx, |s, cx| s.set_value("bad..name", window, cx));
            a.commit_worktree_branch(window, cx);
        });
        assert_eq!(app.read(cx, |a, _| a.workspaces.len()), 1);
        assert_eq!(app.read(cx, |a, _| a.alerts[0].title.clone()), crate::i18n::tr("worktree.failed"));
    }

    /// Fan-out types its line for a POSIX shell, so name one even where the machine has none (Windows).
    fn fanout_app(cx: &mut TestAppContext, repo: &test_ui::Repo) -> test_ui::AppWindow {
        test_ui::open_app_with(
            cx,
            &[&repo.work],
            r#"{ "systemNotifications": false, "keepAwake": false, "terminalShell": "/bin/zsh" }"#,
        )
    }

    #[gpui_kit::test]
    fn fan_out_starts_one_worktree_per_agent(cx: &mut TestAppContext) {
        let repo = repo("wt-fanout");
        let app = fanout_app(cx, &repo);
        pick(&app, cx, 0, crate::i18n::tr("worktree.menu.fanout"));
        let counts = app.act(cx, |a, _, _| {
            let form = a.fanout_ask.as_mut().expect("the form is open");
            let counts: Vec<_> = form.counts.iter().map(|(c, n)| (c.id, *n)).collect();
            // One of the two goes to another agent.
            form.counts[0].1 = 1;
            form.counts.iter_mut().find(|(c, _)| c.id == "qwen").expect("offered").1 = 1;
            counts
        });
        assert_eq!(counts[..2], [("claude", 2), ("codex", 0)]);
        assert!(counts.iter().all(|(id, _)| *id != "aider"), "Aider cannot start with a task");
        app.act(cx, |a, window, cx| {
            a.fanout_input.update(cx, |s, cx| s.set_value("add a test", window, cx));
            a.commit_fanout(window, cx);
            assert!(a.fanout_ask.as_ref().is_some_and(|f| f.busy) && a.workspaces.len() == 1, "in the background");
            // A second press starts nothing.
            a.commit_fanout(window, cx);
        });
        assert!(app.read(cx, |a, _| a.fanout_ask.is_none()));
        let worktrees = app.read(cx, |a, _| a.workspaces.iter().filter(|w| w.worktree_of.is_some()).count());
        assert_eq!(worktrees, 2);
        let tabs = app.read(cx, |a, _| [a.workspaces[1].tabs[0].id, a.workspaces[2].tabs[0].id]);
        // The wrappers name every agent, so look for the started line.
        for (tab, line) in tabs.into_iter().zip(["claude -- \"$C", "qwen --prompt-interactive=\"$C"]) {
            app.started(cx, tab);
            test_ui::wait_until(cx, app.window, |_| test_ui::typed(tab).contains(line));
            assert!(!test_ui::typed(tab).contains("add a test"), "the task goes in the environment, not the typed line");
        }
    }

    /// Git fails at the second worktree, and the app quits during the third start: what is there stays, and the
    /// repository's own changes are not touched.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_fan_out_that_stops_half_way_loses_nothing(cx: &mut TestAppContext) {
        use gpui_kit::AppContext as _;
        use std::os::unix::fs::PermissionsExt as _;
        let repo = repo("wt-fanout-half");
        let hooks = repo.work.join(".git/test-hooks");
        std::fs::create_dir(&hooks).unwrap();
        let (hook, ran) = (hooks.join("post-checkout"), hooks.join("ran"));
        std::fs::write(&hook, format!("#!/bin/sh\n[ ! -e '{0}' ] && touch '{0}'\n", ran.display())).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        repo.git(&["config", "core.hooksPath", hooks.to_str().expect("utf-8")]);
        std::fs::write(repo.work.join("a.txt"), "not committed\n").unwrap();
        let app = fanout_app(cx, &repo);
        pick(&app, cx, 0, crate::i18n::tr("worktree.menu.fanout"));
        app.act(cx, |a, window, cx| {
            a.fanout_input.update(cx, |s, cx| s.set_value("try both", window, cx));
            a.commit_fanout(window, cx);
        });
        let open = roots(&app, cx);
        assert_eq!(open.len(), 2, "the one that was made is open");
        assert!(open[1].join("a.txt").is_file());
        assert!(app.read(cx, |a, _| a.alerts.iter().any(|al| al.failed)), "the user is told that one is missing");
        assert_eq!(app.read(cx, |a, _| a.worktree_jobs.busy.len()), 0);

        cx.update_window(app.window, |_, window, cx| {
            app.app.update(cx, |a, cx| a.start_worktree(&repo.work, None, None, true, |_, _, _, _| (), window, cx));
        })
        .expect("window is open");
        cx.quit();
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "not committed\n");
        assert!(open[1].join("a.txt").is_file());
        assert_eq!(repo.git(&["branch", "--show-current"]), "main");
    }

    #[gpui_kit::test]
    fn compare_puts_each_worktree_in_its_own_column(cx: &mut TestAppContext) {
        let repo = repo("wt-compare");
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.command(cx, None, &["worktree", "new", "one"]).expect("created");
        app.command(cx, None, &["worktree", "new", "two"]).expect("created");
        assert!(!app.act(cx, |a, _, _| a.pick_for_compare(0)), "the repository is not a worktree");
        assert!(app.act(cx, |a, _, _| a.pick_for_compare(1) && a.pick_for_compare(2)));
        pick(&app, cx, 1, crate::i18n::tr("worktree.menu.compare"));
        let (shown, panes, graphs) = app.read(cx, |a, _| {
            let ws = &a.workspaces[0];
            (a.active_workspace, ws.layout.count(), ws.tabs.iter().filter(|t| t.kind == TabKind::Graph).count())
        });
        assert_eq!((shown, graphs), (0, 2));
        assert!(panes >= 2, "{panes} panes");
        assert!(app.read(cx, |a, _| a.compare_pick.is_empty()));
    }

    #[gpui_kit::test]
    fn close_drops_a_clean_worktree_from_the_menu(cx: &mut TestAppContext) {
        let repo = repo("wt-menu-close");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let made = app.command(cx, None, &["worktree", "new", "gone"]).expect("created");
        let dir = std::path::PathBuf::from(made["path"].as_str().expect("a path"));
        pick(&app, cx, 1, crate::i18n::tr("worktree.menu.close"));
        assert_eq!(roots(&app, cx), std::slice::from_ref(&repo.work));
        assert!(!dir.exists());
    }

    /// Merge hooks, a signing program that asks and large folders can hold Git for long or for ever.
    #[gpui_kit::test]
    fn the_window_does_not_wait_for_a_merge_or_a_close(cx: &mut TestAppContext) {
        let repo = repo("wt-menu-wait-close");
        let app = test_ui::open_app(cx, &[&repo.work]);
        for (label, file) in [("worktree.menu.merge", "b.txt"), ("worktree.menu.close", "c.txt")] {
            let made = app.command(cx, None, &["worktree", "new", "work"]).expect("created");
            let dir = std::path::PathBuf::from(made["path"].as_str().expect("a path"));
            commit_in(&dir, file, "x\n");
            app.act(cx, |a, window, cx| {
                for _ in 0..2 {
                    let entries = a.worktree_entries(1);
                    let run = entries.into_iter().find_map(|e| match e {
                        crate::menu::Entry::Item { label: l, run, .. } if l == crate::i18n::tr(label) => Some(run),
                        _ => None,
                    });
                    run.expect("in the menu")(a, window, cx);
                }
                assert!(dir.exists() && a.workspaces.len() == 2, "{label} runs in the background");
                assert!(a.worktree_progress(1, &a.workspaces[1]).is_some(), "its row shows it");
            });
            assert!(!dir.exists(), "{label}");
            assert_eq!(roots(&app, cx), std::slice::from_ref(&repo.work));
            assert_eq!(repo.work.join(file).exists(), label == "worktree.menu.merge");
            assert!(app.read(cx, |a, _| a.alerts.iter().all(|al| !al.failed)), "a second click does nothing");
            repo.git_may_fail(&["branch", "-D", "work"]);
        }
    }

    /// A worktree `work` with a commit of `b.txt`, and a repository that moved on, so that Git has to make a merge
    /// commit. The repository has a change of its own that is not committed.
    fn ready_to_merge(name: &str, cx: &mut TestAppContext) -> (test_ui::Repo, AppWindow, std::path::PathBuf) {
        let repo = repo(name);
        let app = test_ui::open_app(cx, &[&repo.work]);
        let made = app.command(cx, None, &["worktree", "new", "work"]).expect("created");
        let dir = std::path::PathBuf::from(made["path"].as_str().expect("a path"));
        commit_in(&dir, "b.txt", "work\n");
        repo.commit("c.txt", "ours\n", "ours");
        std::fs::write(repo.work.join("a.txt"), "not committed\n").unwrap();
        (repo, app, dir)
    }

    /// Everything that was not merged is still there: the folder, its branch and what nobody committed.
    fn nothing_was_lost(repo: &test_ui::Repo, dir: &std::path::Path, case: &str) {
        assert_eq!(std::fs::read_to_string(dir.join("b.txt")).ok().as_deref(), Some("work\n"), "{case}");
        assert!(repo.git_ok(&["cat-file", "-e", "refs/heads/work:b.txt"]).is_some(), "{case}");
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "not committed\n", "{case}");
    }

    /// Makes git run `script` as its hook `name`, in the repository and its worktrees.
    #[cfg(unix)]
    fn hook(repo: &test_ui::Repo, name: &str, script: &str) {
        use std::os::unix::fs::PermissionsExt as _;
        let hooks = repo.work.join(".git/test-hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        std::fs::write(hooks.join(name), format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(hooks.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
        repo.git(&["config", "core.hooksPath", hooks.to_str().expect("utf-8")]);
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_merge_that_fails_or_is_killed_loses_nothing(cx: &mut TestAppContext) {
        // The parent of a hook is git itself.
        for (case, script) in [("refused", "exit 1"), ("killed", "kill -9 $PPID")] {
            let (repo, app, dir) = ready_to_merge(&format!("wt-merge-{case}"), cx);
            hook(&repo, "pre-merge-commit", script);
            pick(&app, cx, 1, crate::i18n::tr("worktree.menu.merge"));
            nothing_was_lost(&repo, &dir, case);
            assert_eq!(roots(&app, cx).len(), 2, "{case}: it stays open");
            assert!(app.read(cx, |a, _| a.alerts.iter().any(|al| al.failed)), "{case}: the user is told");
            assert!(app.read(cx, |a, _| a.worktree_jobs.busy.is_empty()), "{case}");
        }
    }

    /// `--squash` in the config: git ends well, but the commits are only on the branch.
    #[gpui_kit::test]
    fn a_worktree_stays_until_its_branch_is_merged(cx: &mut TestAppContext) {
        let (repo, app, dir) = ready_to_merge("wt-merge-squash", cx);
        repo.git(&["config", "branch.main.mergeOptions", "--squash"]);
        pick(&app, cx, 1, crate::i18n::tr("worktree.menu.merge"));
        nothing_was_lost(&repo, &dir, "squash");
        assert_eq!(app.read(cx, |a, _| a.alerts[0].body.clone()), crate::i18n::tr("worktree.error.unfinished"));
    }

    /// Between the merge and the removal the worktree is whole, so the app may end there. What an agent writes in
    /// that moment keeps the folder.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_file_written_between_merge_and_removal_keeps_the_worktree(cx: &mut TestAppContext) {
        let (repo, app, dir) = ready_to_merge("wt-merge-late", cx);
        let (late, whole) = (dir.join("late.txt"), repo.work.join(".git/whole"));
        let is_whole = format!("[ -f '{}' ] && git rev-parse -q --verify refs/heads/work && touch '{}'", dir.join("b.txt").display(), whole.display());
        hook(&repo, "post-merge", &format!("{is_whole}\necho late > '{}'", late.display()));
        pick(&app, cx, 1, crate::i18n::tr("worktree.menu.merge"));
        assert!(whole.is_file(), "the folder and the branch are there after the merge");
        assert_eq!(std::fs::read_to_string(&late).unwrap(), "late\n");
        nothing_was_lost(&repo, &dir, "late");
        assert_eq!(std::fs::read_to_string(repo.work.join("b.txt")).unwrap(), "work\n", "it was merged");
        assert_eq!(roots(&app, cx).len(), 2);
    }

    /// The job looks at the folder itself, not at what was there when the user clicked.
    #[gpui_kit::test]
    fn changes_made_right_after_the_click_are_kept(cx: &mut TestAppContext) {
        for label in ["worktree.menu.merge", "worktree.menu.close"] {
            let (repo, app, dir) = ready_to_merge("wt-late-change", cx);
            app.act(cx, |a, window, cx| {
                match label {
                    "worktree.menu.merge" => a.merge_from_menu(&dir, None, window, cx),
                    _ => a.ask_close_worktree(dir.clone(), window, cx),
                }
                std::fs::write(dir.join("new.txt"), "mine\n").unwrap();
            });
            assert_eq!(std::fs::read_to_string(dir.join("new.txt")).unwrap(), "mine\n", "{label}");
            nothing_was_lost(&repo, &dir, label);
            if cx.has_pending_prompt() {
                cx.simulate_prompt_answer(crate::i18n::tr("common.cancel"));
                test_ui::settle(cx, app.window);
                nothing_was_lost(&repo, &dir, label);
            }
        }
    }

    #[gpui_kit::test]
    fn a_second_action_on_a_worktree_does_not_run_into_the_first(cx: &mut TestAppContext) {
        let (repo, app, dir) = ready_to_merge("wt-two-actions", cx);
        let me = first_tab(&app, cx);
        // Asked before the merge, answered after it.
        let rx = app.command_later(cx, Some(me), &["worktree", "merge", "work"]);
        let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
        app.act(cx, |a, window, cx| {
            a.merge_from_menu(&dir, None, window, cx);
            a.ask_close_worktree(dir.clone(), window, cx);
            a.answer_ask(seq, crate::agent_ask::Choice::Allow, cx);
        });
        test_ui::wait_until(cx, app.window, |_| !rx.is_empty());
        assert!(rx.try_recv().expect("answered").is_err(), "the worktree is gone by then");
        assert!(!cx.has_pending_prompt() && !dir.exists());
        assert_eq!(std::fs::read_to_string(repo.work.join("b.txt")).unwrap(), "work\n");
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "not committed\n");
        assert_eq!(roots(&app, cx), std::slice::from_ref(&repo.work));
    }

    #[gpui_kit::test]
    fn quitting_asks_while_a_worktree_is_merged_and_loses_nothing(cx: &mut TestAppContext) {
        use gpui_kit::AppContext as _;
        let (repo, app, dir) = ready_to_merge("wt-quit", cx);
        cx.update_window(app.window, |_, window, cx| {
            app.app.update(cx, |a, cx| {
                a.settings.confirm_close = true;
                assert!(a.exit_worktrees().is_empty());
                a.merge_from_menu(&dir, None, window, cx);
                assert_eq!(a.exit_worktrees(), ["work"]);
                assert!(!a.confirm_exit(cx), "the user is asked first");
            });
        })
        .expect("window is open");
        // They quit anyway.
        cx.quit();
        nothing_was_lost(&repo, &dir, "quit");
    }

    /// A command waits for its turn while Git works on the repository. What changes until then counts.
    #[gpui_kit::test]
    fn a_waiting_remove_takes_no_new_commits_and_ends_no_new_program(cx: &mut TestAppContext) {
        let repo = repo("wt-turn");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let me = first_tab(&app, cx);
        for case in ["commits", "program"] {
            let made = app.command(cx, Some(me), &["worktree", "new", case]).expect("created");
            let dir = std::path::PathBuf::from(made["path"].as_str().expect("a path"));
            let turn = app.act(cx, |a, _, _| a.worktree_jobs.turn(&repo.work));
            let held = turn.try_lock().expect("no job runs");
            let rx = app.command_later(cx, Some(me), &["worktree", "remove", case]);
            assert!(rx.try_recv().is_err() && dir.exists(), "{case}: it waits");
            if case == "commits" {
                repo.git(&["-C", dir.to_str().expect("utf-8"), "switch", "-q", "--detach"]);
                commit_in(&dir, "b.txt", "only here\n");
                drop(held);
                test_ui::settle(cx, app.window);
                assert!(rx.try_recv().expect("answered").is_err());
                assert_eq!(std::fs::read_to_string(dir.join("b.txt")).unwrap(), "only here\n");
                continue;
            }
            let user = vim_in(&app, cx, &dir);
            drop(held);
            test_ui::settle(cx, app.window);
            let error = rx.try_recv().expect("answered").expect_err("the user's program keeps it");
            assert!(error.contains("vim"), "{error}");
            assert!(dir.join("a.txt").is_file(), "the folder stays too");
            assert!(roots(&app, cx).contains(&dir) && !test_ui::shell_closed(user), "the user's program goes on");
        }
    }

    /// The job compares the worktree in one step and removes it in a later one. A commit on no branch is only in
    /// the folder, so it has to stay whenever it comes: this tries every point until the folder is gone.
    #[gpui_kit::test]
    fn a_commit_made_at_any_step_of_a_remove_keeps_the_worktree(cx: &mut TestAppContext) {
        /// Far more than a remove takes, so that a job that hangs fails the test.
        const MOST_STEPS: usize = 200;
        let repo = repo("wt-remove-steps");
        let bin = repo.work.with_file_name("bin");
        std::fs::create_dir(&bin).unwrap();
        crate::file_ops::FAKE_TRASH.set(Some(bin));
        let app = test_ui::open_app(cx, &[&repo.work]);
        let me = first_tab(&app, cx);
        for discards in [false, true] {
            let (mut came_after_the_comparison, mut is_removed) = (false, false);
            for steps in 0..MOST_STEPS {
                let name = format!("{}-{steps}", if discards { "changed" } else { "clean" });
                // Not opened, so that no new terminal takes steps of its own.
                let (dir, _) = crate::worktree::add_in(&repo.work, Some(&name), None).expect("created");
                let turn = app.act(cx, |a, _, _| a.worktree_jobs.turn(&repo.work));
                let held = turn.try_lock().expect("no job runs");
                let rx = if discards {
                    std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
                    let rx = app.command_later(cx, Some(me), &["worktree", "remove", &name, "--yes"]);
                    let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
                    app.act(cx, |a, _, cx| a.answer_ask(seq, crate::agent_ask::Choice::Allow, cx));
                    rx
                } else {
                    app.command_later(cx, Some(me), &["worktree", "remove", &name])
                };
                assert!(rx.try_recv().is_err() && dir.exists(), "{name}: it waits for its turn");
                drop(held);
                for _ in 0..steps {
                    cx.executor().tick();
                }
                if !dir.exists() {
                    test_ui::settle(cx, app.window);
                    rx.try_recv().expect("answered").expect("removed");
                    is_removed = true;
                    break;
                }
                let git = |args: &[&str]| repo.git(&[&["-C", dir.to_str().expect("utf-8")][..], args].concat());
                git(&["switch", "-q", "--detach"]);
                git(&["commit", "-q", "--allow-empty", "-m", "only here"]);
                test_ui::settle(cx, app.window);
                let error = rx.try_recv().expect("answered").expect_err("the commit is on no branch");
                assert!(dir.join("a.txt").is_file(), "{name}: the folder stays");
                assert_eq!(git(&["log", "-1", "--format=%s"]), "only here", "{name}");
                // The comparison itself no longer finds the branch and says so.
                came_after_the_comparison |= error == super::CHANGED;
            }
            assert!(is_removed, "a remove takes fewer than {MOST_STEPS} steps");
            assert!(came_after_the_comparison, "a commit came between the comparison and the removal");
        }
    }

    /// Lets the app run until `file` is there, which a hook makes. The window has not seen the end of that step yet.
    #[cfg(unix)]
    fn until_made(cx: &mut TestAppContext, file: &std::path::Path) {
        let start = std::time::Instant::now();
        while !file.exists() {
            cx.executor().tick();
            assert!(start.elapsed() < test_ui::LIMIT, "the hook ran");
        }
    }

    /// Hooks of a merge can take long. A program that the user starts meanwhile keeps its folder, in the merged
    /// worktree as well as in another one that is to close.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_program_that_starts_during_the_merge_keeps_its_folder(cx: &mut TestAppContext) {
        use gpui_kit::AppContext as _;
        for (case, closes_others) in [("another", true), ("merged", true), ("merged", false)] {
            let repo = repo("wt-late-program");
            let app = fanout_app(cx, &repo);
            let me = first_tab(&app, cx);
            let (branch, dirs) = two_tries(&app, cx, me);
            let ran = repo.work.join(".git/ran");
            hook(&repo, "post-merge", &format!("touch '{}'", ran.display()));
            let user = vim_in(&app, cx, &repo.work);
            let mut args = vec!["worktree", "merge", &branch];
            args.extend(closes_others.then_some("--close-others"));
            let rx = app.command_later(cx, Some(me), &args);
            let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
            let (kept, other) = if case == "merged" { (&dirs[0], &dirs[1]) } else { (&dirs[1], &dirs[0]) };
            cx.update_window(app.window, |_, _, cx| {
                app.app.update(cx, |a, cx| a.answer_ask(seq, crate::agent_ask::Choice::Allow, cx))
            })
            .expect("window is open");
            until_made(cx, &ran);
            // Nothing else runs until the program is there.
            cx.update_window(app.window, |_, _, cx| {
                app.app.update(cx, |a, _| {
                    let (w, t) = a.find_tab(user).expect("open");
                    let tab = a.workspaces[w].tabs.remove(t);
                    a.workspaces.iter_mut().find(|ws| ws.root == *kept).expect("open").tabs.push(tab);
                })
            })
            .expect("window is open");
            test_ui::settle(cx, app.window);
            let answer = rx.try_recv().expect("answered");
            assert_eq!(std::fs::read_to_string(repo.work.join("b.txt")).unwrap(), "kept\n", "{case}: it was merged");
            assert!(kept.join("a.txt").is_file(), "{case}: the folder stays");
            assert!(roots(&app, cx).contains(kept) && !test_ui::shell_closed(user), "{case}: the program goes on");
            if closes_others {
                assert_eq!(paths(&answer.expect("merged")["left_open"]), std::slice::from_ref(kept), "{case}");
                assert!(!other.exists() && !roots(&app, cx).contains(other), "{case}: nothing keeps the other one");
            } else {
                let error = answer.expect_err("the worktree is still there");
                assert!(error.contains("vim"), "{error}");
            }
            assert!(!cx.has_pending_prompt(), "{case}: the command's answer names it");
        }
    }

    /// The card did not say that a worktree with changes closes. Clean by the end of the merge, it still stays.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_worktree_that_a_merge_hook_cleans_stays_open(cx: &mut TestAppContext) {
        let repo = repo("wt-hook-cleans");
        let app = fanout_app(cx, &repo);
        let me = first_tab(&app, cx);
        let (branch, dirs) = two_tries(&app, cx, me);
        let file = dirs[1].join("a.txt");
        std::fs::write(&file, "changed\n").unwrap();
        hook(&repo, "post-merge", &format!("echo base > '{}'", file.display()));
        let answer = allowed(&app, cx, me, &["worktree", "merge", &branch, "--close-others"]).expect("merged");
        assert_eq!(crate::worktree::changes(&dirs[1]), Some(0), "the hook ran");
        assert!(paths(&answer["closed"]).is_empty());
        assert_eq!(paths(&answer["left_open"]), &dirs[1..]);
        assert!(roots(&app, cx).contains(&dirs[1]) && !dirs[0].exists());
        assert!(cx.has_pending_prompt(), "the user is asked about it");
    }

    #[gpui_kit::test]
    fn a_worktree_that_could_not_be_closed_is_reported(cx: &mut TestAppContext) {
        let repo = repo("wt-left-locked");
        let app = fanout_app(cx, &repo);
        let me = first_tab(&app, cx);
        let (branch, dirs) = two_tries(&app, cx, me);
        repo.git(&["worktree", "lock", dirs[1].to_str().expect("utf-8")]);
        let answer = allowed(&app, cx, me, &["worktree", "merge", &branch, "--close-others"]).expect("merged");
        assert!(paths(&answer["closed"]).is_empty());
        assert_eq!(paths(&answer["left_open"]), &dirs[1..]);
        assert!(dirs[1].exists() && roots(&app, cx).contains(&dirs[1]));
    }

    /// Makes the merge leave the branch of the worktree `dir` and commit there, as an agent could while the hooks
    /// run: nothing but the worktree names that commit.
    #[cfg(unix)]
    fn commit_during_the_merge(repo: &test_ui::Repo, dir: &std::path::Path) {
        let git = format!("git -C '{}'", dir.display());
        let detach = format!("{git} switch -q --detach && {git} commit -q --allow-empty -m late");
        hook(repo, "post-merge", &format!("unset $(git rev-parse --local-env-vars)\n{detach}"));
    }

    /// `--yes` gives up what the card showed, not a commit that is made later.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_commit_made_during_the_merge_keeps_another_worktree(cx: &mut TestAppContext) {
        let repo = repo("wt-other-detach");
        let app = fanout_app(cx, &repo);
        let me = first_tab(&app, cx);
        let (branch, dirs) = two_tries(&app, cx, me);
        commit_during_the_merge(&repo, &dirs[1]);
        let args = ["worktree", "merge", &branch, "--close-others", "--yes"];
        let answer = allowed(&app, cx, me, &args).expect("merged");
        assert_eq!(paths(&answer["left_open"]), &dirs[1..]);
        assert_eq!(repo.git(&["-C", dirs[1].to_str().expect("utf-8"), "log", "-1", "--format=%s"]), "late");
        assert!(roots(&app, cx).contains(&dirs[1]) && !dirs[0].exists());
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_commit_made_during_the_merge_keeps_the_worktree(cx: &mut TestAppContext) {
        let (repo, app, dir) = ready_to_merge("wt-merge-detach", cx);
        commit_during_the_merge(&repo, &dir);
        pick(&app, cx, 1, crate::i18n::tr("worktree.menu.merge"));
        assert_eq!(repo.git(&["-C", dir.to_str().expect("utf-8"), "log", "-1", "--format=%s"]), "late");
        nothing_was_lost(&repo, &dir, "detached");
        assert_eq!(roots(&app, cx).len(), 2);
        let why = crate::i18n::tr("worktree.error.changed");
        let told = crate::i18n::tr_args("worktree.error.kept", &[("error", &why)]);
        assert!(app.read(cx, |a, _| a.alerts.iter().any(|al| al.failed && al.body == told)));
    }

    /// The click ends the programs that ran then. The user is asked about one that began while the job waited.
    #[gpui_kit::test]
    fn a_program_that_starts_after_the_click_is_asked_about(cx: &mut TestAppContext) {
        for label in ["worktree.menu.merge", "worktree.menu.close"] {
            let (repo, app, dir) = ready_to_merge("wt-click-program", cx);
            let before = vim_in(&app, cx, &dir);
            let turn = app.act(cx, |a, _, _| a.worktree_jobs.turn(&repo.work));
            let held = turn.try_lock().expect("no job runs");
            pick(&app, cx, 1, crate::i18n::tr(label));
            let late = vim_in(&app, cx, &dir);
            drop(held);
            test_ui::settle(cx, app.window);
            assert!(dir.join("a.txt").is_file(), "{label}: the folder stays");
            assert!(![before, late].into_iter().any(test_ui::shell_closed), "{label}");
            let (_, detail) = cx.pending_prompt().expect("asked");
            assert_eq!(detail, app.read(cx, |a, _| super::running_detail(&a.busy_tabs(&dir))), "{label}");
            cx.simulate_prompt_answer(crate::i18n::tr("worktree.menu.close"));
            test_ui::settle(cx, app.window);
            assert!(!dir.exists() && test_ui::shell_closed(late), "{label}: the answer was about both");
            assert_eq!(roots(&app, cx), std::slice::from_ref(&repo.work));

            // One that ran at the click ends without a question.
            let dir = app.command(cx, None, &["worktree", "new", "again"]).expect("created")["path"].clone();
            let dir = std::path::PathBuf::from(dir.as_str().expect("a path"));
            vim_in(&app, cx, &dir);
            pick(&app, cx, 1, crate::i18n::tr("worktree.menu.close"));
            assert!(!dir.exists() && !cx.has_pending_prompt(), "{label}");
        }
    }

    /// The question can be open for long. Yes is no answer about a program that it did not name.
    #[gpui_kit::test]
    fn an_answer_ends_only_the_programs_the_question_named(cx: &mut TestAppContext) {
        let repo = repo("wt-answer-program");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let dir = detached(&app, cx);
        commit_in(&dir, "b.txt", "only here\n");
        pick(&app, cx, 1, crate::i18n::tr("worktree.menu.close"));
        assert!(cx.has_pending_prompt(), "the commit is on no branch");
        let late = vim_in(&app, cx, &dir);
        cx.simulate_prompt_answer(crate::i18n::tr("worktree.close_anyway"));
        test_ui::settle(cx, app.window);
        assert!(dir.join("b.txt").is_file() && !test_ui::shell_closed(late), "both stay");
        let (_, detail) = cx.pending_prompt().expect("asked again");
        let named = app.read(cx, |a, _| super::running_detail(&a.busy_tabs(&dir)));
        assert!(detail.ends_with(&named), "{detail}");
        cx.simulate_prompt_answer(crate::i18n::tr("worktree.close_anyway"));
        test_ui::settle(cx, app.window);
        assert!(!dir.exists() && test_ui::shell_closed(late), "now the answer was about it");
    }

    /// The user clicked on what the menu showed. Another branch by the time of the merge is not that.
    #[gpui_kit::test]
    fn a_merge_goes_only_into_the_branch_of_the_click(cx: &mut TestAppContext) {
        for place in ["repository", "worktree"] {
            let (repo, app, dir) = ready_to_merge("wt-click-branch", cx);
            let turn = app.act(cx, |a, _, _| a.worktree_jobs.turn(&repo.work));
            let held = turn.try_lock().expect("no job runs");
            pick(&app, cx, 1, crate::i18n::tr("worktree.menu.merge"));
            let at = if place == "worktree" { &dir } else { &repo.work };
            repo.git(&["-C", at.to_str().expect("utf-8"), "switch", "-q", "-c", "elsewhere"]);
            let head = repo.git(&["rev-parse", "HEAD"]);
            drop(held);
            test_ui::settle(cx, app.window);
            assert_eq!(repo.git(&["rev-parse", "HEAD"]), head, "{place}: nothing was merged");
            nothing_was_lost(&repo, &dir, place);
            assert_eq!(app.read(cx, |a, _| a.alerts[0].body.clone()), crate::i18n::tr("worktree.error.changed"));
        }
    }

    /// Puts an editor tab with text that is not saved into the second workspace.
    fn type_text(a: &mut super::CozzleApp, dir: &std::path::Path) {
        let mut tab = crate::workspace::Tab::new(TabKind::Editor, dir.to_path_buf());
        (tab.file, tab.dirty) = (Some(dir.join("a.txt")), true);
        a.workspaces[1].tabs.push(tab);
    }

    #[gpui_kit::test]
    fn unsaved_text_stops_the_menu_before_anything_starts(cx: &mut TestAppContext) {
        let (repo, app, dir) = ready_to_merge("wt-menu-unsaved", cx);
        let head = repo.git(&["rev-parse", "HEAD"]);
        app.act(cx, |a, _, _| type_text(a, &dir));
        for label in ["worktree.menu.merge", "worktree.menu.close"] {
            app.act(cx, |a, window, cx| {
                match label {
                    "worktree.menu.merge" => a.merge_from_menu(&dir, None, window, cx),
                    _ => a.ask_close_worktree(dir.clone(), window, cx),
                }
                assert!(a.worktree_jobs.busy.is_empty(), "{label}: no job starts");
            });
            let told = crate::i18n::tr_args("worktree.error.unsaved", &[("name", &"a.txt")]);
            assert_eq!(app.read(cx, |a, _| a.alerts[0].body.clone()), told, "{label}");
            assert_eq!(repo.git(&["rev-parse", "HEAD"]), head, "{label}: nothing was merged");
            nothing_was_lost(&repo, &dir, label);
            assert_eq!(roots(&app, cx).len(), 2);
        }
    }

    /// The folder stays when the user types before Git removes it. After that the text is only in the editor.
    #[gpui_kit::test]
    fn text_typed_while_a_worktree_closes_is_asked_about(cx: &mut TestAppContext) {
        let repo = repo("wt-close-typed");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let made = app.command(cx, None, &["worktree", "new", "typed"]).expect("created");
        let dir = std::path::PathBuf::from(made["path"].as_str().expect("a path"));
        app.act(cx, |a, window, cx| {
            a.ask_close_worktree(dir.clone(), window, cx);
            type_text(a, &dir);
        });
        assert!(dir.join("a.txt").is_file() && !cx.has_pending_prompt());
        assert!(app.read(cx, |a, _| a.alerts[0].failed), "the user is told");
        app.act(cx, |a, _, cx| {
            a.close_worktree_workspace(&dir, &repo.work, &super::Closer::User(Vec::new()), cx);
        });
        assert_eq!(roots(&app, cx).len(), 2, "the text stays");
        assert!(cx.has_pending_prompt());
    }

    /// A job for the link and one for the folder would run at the same time.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_repository_opened_through_a_link_has_the_same_turn(cx: &mut TestAppContext) {
        use std::sync::atomic::{AtomicBool, Ordering};
        let repo = repo("wt-link-turn");
        let link = repo.work.with_file_name("link");
        std::os::unix::fs::symlink(&repo.work, &link).unwrap();
        let app = test_ui::open_app(cx, &[&repo.work]);
        let turn = app.act(cx, |a, _, _| a.worktree_jobs.turn(&repo.work));
        let held = turn.try_lock().expect("no job runs");
        let ran = std::sync::Arc::new(AtomicBool::new(false));
        let work = { let ran = ran.clone(); move || ran.store(true, Ordering::Relaxed) };
        app.act(cx, |a, window, cx| a.worktree_job(&link, Vec::new(), work, |_, (), _, _| (), window, cx).detach());
        assert!(!ran.load(Ordering::Relaxed), "it waits");
        drop(held);
        test_ui::settle(cx, app.window);
        assert!(ran.load(Ordering::Relaxed));
    }

    /// A worktree on a detached HEAD, open as the second workspace.
    fn detached(app: &AppWindow, cx: &mut TestAppContext) -> std::path::PathBuf {
        let made = app.command(cx, None, &["worktree", "new", "loose"]).expect("created");
        let dir = std::path::PathBuf::from(made["path"].as_str().expect("a path"));
        let ok = std::process::Command::new("git").arg("-C").arg(&dir).args(["switch", "-q", "--detach"]).status();
        assert!(ok.unwrap().success());
        dir
    }

    #[gpui_kit::test]
    fn closing_a_detached_worktree_offers_a_branch_for_its_own_commits(cx: &mut TestAppContext) {
        let repo = repo("wt-loose-own");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let dir = detached(&app, cx);
        commit_in(&dir, "b.txt", "one\n");
        commit_in(&dir, "b.txt", "two\n");
        let head = repo.git(&["-C", dir.to_str().unwrap(), "rev-parse", "HEAD"]);
        let close = crate::i18n::tr("worktree.menu.close");

        pick(&app, cx, 1, close);
        let (_, detail) = cx.pending_prompt().expect("asked");
        assert_eq!(detail, crate::i18n::tr_args("worktree.close_unsaved", &[("n", &2)]));
        cx.simulate_prompt_answer(crate::i18n::tr("common.cancel"));
        test_ui::settle(cx, app.window);
        assert!(dir.exists(), "cancel keeps it");

        // A commit made while the question is open is asked about again, also when the number stays.
        pick(&app, cx, 1, close);
        repo.git(&["-C", dir.to_str().unwrap(), "commit", "-q", "--amend", "-m", "again"]);
        cx.simulate_prompt_answer(crate::i18n::tr("worktree.close_anyway"));
        test_ui::settle(cx, app.window);
        assert!(dir.exists() && cx.has_pending_prompt());
        let last = repo.git(&["-C", dir.to_str().unwrap(), "rev-parse", "HEAD"]);
        assert_ne!(last, head);

        // The first name is taken by another commit.
        let name = format!("worktree-{}", repo.git(&["rev-parse", "--short", &last]));
        repo.git(&["branch", &name, "HEAD"]);
        cx.simulate_prompt_answer(crate::i18n::tr("worktree.close_branch"));
        test_ui::settle(cx, app.window);
        assert!(!dir.exists());
        assert_eq!(roots(&app, cx), std::slice::from_ref(&repo.work));
        assert_eq!(repo.git(&["rev-parse", &format!("refs/heads/{name}-2")]), last);
    }

    #[gpui_kit::test]
    fn closing_a_detached_worktree_on_a_branch_commit_does_not_ask(cx: &mut TestAppContext) {
        let repo = repo("wt-loose-held");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let dir = detached(&app, cx);
        pick(&app, cx, 1, crate::i18n::tr("worktree.menu.close"));
        assert!(!cx.has_pending_prompt());
        assert!(!dir.exists());
    }

    /// The commit the rebase began on is in no ref, so a branch on HEAD would not keep it.
    #[gpui_kit::test]
    fn a_rebase_stopped_on_a_detached_head_is_not_closed(cx: &mut TestAppContext) {
        let repo = repo("wt-loose-rebase");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let dir = detached(&app, cx);
        commit_in(&dir, "a.txt", "theirs\n");
        repo.commit("a.txt", "ours\n", "ours");
        let onto = repo.git(&["rev-parse", "HEAD"]);
        repo.git_may_fail(&["-C", dir.to_str().unwrap(), "rebase", "-q", &onto]);
        assert_eq!(crate::worktree::unsaved(&dir), Some(0), "HEAD alone looks safe");
        pick(&app, cx, 1, crate::i18n::tr("worktree.menu.close"));
        assert!(!cx.has_pending_prompt());
        assert!(dir.exists());
        assert_eq!(app.read(cx, |a, _| a.alerts[0].title.clone()), crate::i18n::tr("worktree.failed"));
    }

    #[gpui_kit::test]
    fn closing_a_detached_worktree_asks_when_git_cannot_tell(cx: &mut TestAppContext) {
        let repo = repo("wt-loose-broken");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let dir = detached(&app, cx);
        commit_in(&dir, "b.txt", "one\n");
        let parent = repo.git(&["-C", dir.to_str().unwrap(), "rev-parse", "HEAD"]);
        commit_in(&dir, "b.txt", "two\n");
        // Git still reads the status, but cannot walk the history.
        let object = repo.work.join(".git/objects").join(&parent[..2]).join(&parent[2..]);
        std::fs::rename(&object, object.with_extension("gone")).unwrap();
        assert_eq!(crate::worktree::changes(&dir), Some(0));
        assert_eq!(crate::worktree::unsaved(&dir), None);
        pick(&app, cx, 1, crate::i18n::tr("worktree.menu.close"));
        let (_, detail) = cx.pending_prompt().expect("asked");
        assert_eq!(detail, crate::i18n::tr("worktree.close_unknown"));
        assert!(dir.exists());
        cx.simulate_prompt_answer(crate::i18n::tr("worktree.close_anyway"));
        test_ui::settle(cx, app.window);
        assert!(!dir.exists());
    }

    #[gpui_kit::test]
    fn merge_closing_others_merges_one_and_closes_the_rest(cx: &mut TestAppContext) {
        let repo = repo("wt-merge-others");
        let app = fanout_app(cx, &repo);
        // Siblings are the worktrees of one fan-out.
        pick(&app, cx, 0, crate::i18n::tr("worktree.menu.fanout"));
        app.act(cx, |a, window, cx| {
            a.fanout_input.update(cx, |s, cx| s.set_value("try both", window, cx));
            a.commit_fanout(window, cx);
        });
        let keep = app.read(cx, |a, _| a.workspaces[1].root.clone());
        commit_in(&keep, "b.txt", "kept\n");
        pick(&app, cx, 1, crate::i18n::tr("worktree.menu.merge_others"));
        assert_eq!(roots(&app, cx), std::slice::from_ref(&repo.work));
        assert_eq!(std::fs::read_to_string(repo.work.join("b.txt")).unwrap(), "kept\n");
    }
    #[test]
    fn a_required_container_leaves_only_the_agents_it_can_run() {
        use serde_json::json;
        let policy = |value| crate::policy::Policy::from_json(&value).0;
        let required = policy(json!({ "agentContainers": "required" }));
        assert!(super::agent_permitted(&required, "claude") && super::agent_permitted(&required, "codex"));
        assert!(!super::agent_permitted(&required, "kiro-cli"));
        let listed = policy(json!({ "allowedAgents": ["gemini"] }));
        assert!(super::agent_permitted(&listed, "gemini") && !super::agent_permitted(&listed, "claude"));
        assert!(super::agent_permitted(&policy(json!({})), "kiro-cli"));
    }

    #[gpui_kit::test]
    fn new_checks_its_options(cx: &mut TestAppContext) {
        let repo = repo("wt-new-options");
        let app = test_ui::open_app(cx, &[&repo.work]);
        for args in [
            &["worktree", "new", "--agent", "vim"][..],
            &["worktree", "new", "--agent", "aider", "--prompt", "x"],
            &["worktree", "new", "named", "--agent", "claude", "--prompt", "x", "--count", "2"],
            &["worktree", "new", "--run", "ls", "--agent", "claude", "--prompt", "x"],
            &["worktree", "compare", "only-one"],
        ] {
            assert!(app.command_in_background(cx, None, args).is_err(), "{args:?}");
        }
        // Merge, remove and diff need a branch outside a worktree.
        let usage = app.command(cx, None, &["worktree", "diff"]).expect_err("needs a branch");
        assert!(usage.starts_with("worktree merge|remove|diff"), "{usage}");
        assert_eq!(roots(&app, cx).len(), 1);
    }

    #[gpui_kit::test]
    fn take_refuses_the_worktree_it_runs_in(cx: &mut TestAppContext) {
        let repo = repo("wt-take-self");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let made = app.command(cx, None, &["worktree", "new", "self"]).unwrap();
        let tab = made["tab"].as_u64().unwrap() as usize;
        for op in ["merge", "remove"] {
            for args in [&["worktree", op][..], &["worktree", op, ""]] {
                let error = app.command(cx, Some(tab), args).unwrap_err();
                assert!(error.contains("<branch|self>"), "{error}");
            }
        }
        let refused = app.command(cx, Some(tab), &["worktree", "take", "self", "a.txt"]);
        assert!(refused.is_err_and(|e| e.contains("this worktree")));
        // Inside a worktree, merge without a branch means this one.
        let diff = app.command(cx, Some(tab), &["worktree", "diff"]).expect("this worktree");
        assert_eq!(diff, "");
    }

    #[gpui_kit::test]
    fn take_this_file_copies_into_the_repository_or_reports_why_not(cx: &mut TestAppContext) {
        let repo = repo("wt-take-file");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let made = app.command(cx, None, &["worktree", "new", "giver"]).unwrap();
        let dir = std::path::PathBuf::from(made["path"].as_str().unwrap());
        std::fs::write(dir.join("a.txt"), "from the worktree\n").unwrap();
        app.act(cx, |a, window, cx| {
            let ((), programs) = crate::background::programs_of(|| a.take_file(&dir, "a.txt", window, cx));
            assert!(programs.is_empty(), "{programs:?}");
            let here = std::fs::read_to_string(repo.work.join("a.txt")).unwrap();
            assert_eq!(here, "base\n", "the window does not wait");
        });
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "from the worktree\n");
        assert!(app.read(cx, |a, _| a.workspaces[0].repos_stale));
        app.act(cx, |a, window, cx| a.take_file(&repo.work, "a.txt", window, cx));
        let failed = app.read(cx, |a, _| a.alerts.first().map(|al| (al.failed, al.title.clone())));
        assert_eq!(failed, Some((true, crate::i18n::tr("worktree.failed").to_owned())));
    }

    #[gpui_kit::test]
    fn forms_outside_a_repository_are_refused(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("cozzle-ui-wt-forms-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = test_ui::open_app(cx, &[&dir]);
        // The temp folder can sit behind a link.
        let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
        app.act(cx, |a, window, cx| a.ask_worktree_branch(root.clone(), None, window, cx));
        app.act(cx, |a, window, cx| a.ask_fanout(root.clone(), window, cx));
        app.act(cx, |a, window, cx| {
            // Enter with no open form does nothing.
            a.commit_worktree_branch(window, cx);
            a.commit_fanout(window, cx);
        });
        let (asks, alerts) = app.read(cx, |a, _| (a.worktree_ask.is_some() || a.fanout_ask.is_some(), a.alerts.len()));
        assert!(!asks);
        assert_eq!(alerts, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn the_badge_shows_branch_and_changes(cx: &mut TestAppContext) {
        let repo = repo("wt-badge");
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.command(cx, None, &["worktree", "new", "badge"]).unwrap();
        app.act(cx, |a, _, cx| {
            a.workspaces[1].worktree = Some(("badge".into(), 2));
            cx.notify();
        });
        test_ui::settle(cx, app.window);
        let drawn = app.act(cx, |a, _, _| {
            let ws = &a.workspaces[1];
            a.worktree_badge(1, ws).is_some() && a.worktree_badge(0, &a.workspaces[0]).is_none()
        });
        assert!(drawn);
    }

    /// The conflict view opens in the repository's graph tab, reused when there is one.
    #[gpui_kit::test]
    fn merge_conflicts_reuse_the_graph_tab_or_reopen_the_repository(cx: &mut TestAppContext) {
        let repo = repo("wt-conflict-tab");
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.act(cx, |a, window, cx| a.open_tab_here(TabKind::Graph, window, cx));
        let tabs = app.read(cx, |a, _| a.workspaces[0].tabs.len());
        app.act(cx, |a, window, cx| a.show_merge_conflicts(&repo.work, window, cx));
        assert_eq!(app.read(cx, |a, _| a.workspaces[0].tabs.len()), tabs, "the graph tab is reused");
        let elsewhere = test_ui::Repo::new("wt-conflict-other");
        elsewhere.commit("b.txt", "b\n", "b");
        app.act(cx, |a, window, cx| a.show_merge_conflicts(&elsewhere.work, window, cx));
        let (count, shown) = app.read(cx, |a, _| (a.workspaces.len(), a.workspaces[a.active_workspace].root.clone()));
        assert_eq!(count, 2);
        assert_eq!(shown, elsewhere.work);
    }
}
