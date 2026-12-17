//! Open Remote Folder: the address field at the top of the sidebar, the connection error row with Retry,
//! and the "local only" note in panels that read local files. The ssh side is in `crate::remote`.

use super::*;
use crate::logins_view::Unlock;
use crate::remote::Target;

/// The master password field where a locked login stopped a panel.
pub(super) struct UnlockHere {
    unlock: Unlock,
    error: Option<String>,
    is_opening: bool,
}

/// Whether the panels of `ws` wait for the user to unlock the saved logins. They do not read the server
/// then, and keep what they show.
pub(super) fn waits_for_unlock(ws: &Workspace) -> bool {
    ws.remote.as_ref().is_some_and(crate::ssh_auth::locked_out)
}

impl CozzleApp {
    /// Opens the address field (`user@host:/path`).
    pub(super) fn ask_remote(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !crate::policy::current().remote_workspaces() {
            return self.alert(tr("policy.off"), String::new(), false);
        }
        self.remote_ask = Some(None);
        self.remote_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        let focus = self.remote_input.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        cx.notify();
    }

    /// Enter in the address field: check the address with the local ssh, then open the workspace.
    /// A bad address keeps the field open with the reason under it.
    pub(super) fn commit_remote(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.remote_ask.is_none() {
            return;
        }
        if !crate::policy::current().remote_workspaces() {
            self.remote_ask = None;
            cx.notify();
            return self.alert(tr("policy.off"), String::new(), false);
        }
        let text = self.remote_input.read(cx).value().to_string();
        let target = match Target::parse(&text) {
            Ok(target) => target,
            Err(key) => {
                self.remote_ask = Some(Some(key));
                return cx.notify();
            }
        };
        let asked = target.clone();
        // The user's ssh config can run programs of its own.
        let checked = cx.background_spawn(async move { crate::remote::check(&asked) });
        cx.spawn_in(window, async move |this, cx| {
            let checked = checked.await;
            this.update_in(cx, |this, window, cx| {
                // Not if the user left the field or typed another address meanwhile.
                if this.remote_ask.is_some() && this.remote_input.read(cx).value() == text.as_str() {
                    this.remote_checked(checked.map(|()| target), window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn remote_checked(&mut self, target: Result<Target, &'static str>, window: &mut Window, cx: &mut Context<Self>) {
        let opened = target.and_then(|t| self.open_remote(t).ok_or("remote.error.invalid"));
        match opened {
            Ok(()) => {
                self.remote_ask = None;
                self.focus_active(window, cx);
            }
            Err(key) => self.remote_ask = Some(Some(key)),
        }
        cx.notify();
    }

    /// Opens `target` as a workspace, or shows it if it is already open. None without a runtime folder.
    fn open_remote(&mut self, target: Target) -> Option<()> {
        let root = target.root()?;
        let w = match self.ws_index(&root) {
            Some(w) => w,
            None => {
                self.workspaces.push(Workspace::open_remote(target)?);
                self.workspaces.len() - 1
            }
        };
        self.workspaces[w].open = true;
        // An sftp tab there may be for another login, and an agent's tab may type a command.
        if let Some(tab) = self.workspaces[w].tabs.first().filter(|t| t.ssh.is_none() && t.startup.is_none()) {
            crate::ssh_auth::clicked(tab.id, None);
        }
        self.select_tab(w, 0);
        Some(())
    }

    /// Retry: a new terminal reconnects; the error goes until that one fails too.
    pub(super) fn retry_remote(&mut self, w: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.workspaces[w].remote_error = None;
        self.workspaces[w].open = true;
        self.open_tab(w, TabKind::Shell);
        self.ensure_terminal(window, cx);
        cx.notify();
    }

    /// The address field at the top of the workspace list, with the last error under it.
    pub(super) fn remote_input_row(&self) -> Option<AnyElement> {
        let error = self.remote_ask.as_ref()?;
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .px(px(6.))
                .py(px(4.))
                .child(
                    div()
                        .h(px(ROW_HEIGHT))
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .child(icon("server", 14., theme::text_muted()))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .child(Input::new(&self.remote_input)),
                        ),
                )
                .children(error.map(|key| {
                    div()
                        .pl(px(21.))
                        .text_size(px(theme::TEXT_SMALL))
                        .text_color(theme::deleted())
                        .child(tr(key))
                }))
                .into_any_element(),
        )
    }

    /// Under a remote workspace whose last terminal could not connect: the reason and Retry.
    pub(super) fn remote_error_row(
        &self,
        index: usize,
        ws: &Workspace,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let error = ws.remote_error.as_ref()?;
        Some(
            div()
                .h(px(ROW_HEIGHT))
                .flex()
                .items_center()
                .gap(px(6.))
                .pl(px(20.))
                .pr(px(6.))
                .text_size(px(theme::TEXT_SMALL))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_color(theme::deleted())
                        .child(error.clone()),
                )
                .child(
                    div()
                        .id(("remote-retry", index))
                        .h(px(theme::CONTROL_H))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .rounded(px(theme::RADIUS_CONTROL))
                        .bg(theme::control())
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::control_hover()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.retry_remote(index, window, cx)
                        }))
                        .child(tr("remote.retry")),
                )
                .into_any_element(),
        )
    }
}

/// A remote file read for an editor tab: its text and modification time, or why it failed.
pub(super) type Loaded = Result<(String, Option<std::time::SystemTime>), String>;

/// How often the panels of a remote workspace read the server on their own.
const REMOTE_POLL: std::time::Duration = std::time::Duration::from_secs(10);

impl CozzleApp {
    /// Whether the panel timer should read now: always for a local workspace, every `REMOTE_POLL`
    /// for a remote one. Saves, Git actions and focus read at once regardless.
    pub(super) fn remote_poll_due(&mut self) -> bool {
        let Some(ws) = self.workspaces.get_mut(self.active_workspace) else {
            return true;
        };
        if ws.remote.is_none() {
            return true;
        }
        let polled = &mut ws.remote_files.polled;
        let due = polled.is_none_or(|at| at.elapsed() >= REMOTE_POLL);
        if due {
            *polled = Some(std::time::Instant::now());
        }
        due
    }

    /// Shows that the saved logins got locked, and reads the server again once they are unlocked.
    pub(super) fn follow_vault_lock(&mut self, cx: &mut Context<Self>) {
        let Some(ws) = self.workspaces.get_mut(self.active_workspace) else {
            return;
        };
        let locked = waits_for_unlock(ws);
        if ws.remote_files.locked == locked {
            return;
        }
        ws.remote_files.locked = locked;
        if !locked {
            ws.remote_files.error = None;
            ws.remote_files.polled = None;
            ws.repos_stale = true;
            for tab in &mut ws.tabs {
                if matches!(tab.graph, Some(GraphState::NoRepo | GraphState::Failed(_))) {
                    tab.graph = None;
                }
            }
            self.remote_unlock = None;
            self.remote_loads.retain(|_, read| !matches!(read, Some(Err(_))));
            self.retry_search(cx);
        }
        cx.notify();
    }

    /// "Saved logins are locked" with Unlock, or the master password field after a click on it. None
    /// while workspace `w` can sign in.
    pub(super) fn locked_row(&self, id: &'static str, w: usize, cx: &Context<Self>) -> Option<AnyElement> {
        self.workspaces.get(w).filter(|ws| waits_for_unlock(ws))?;
        let Some(here) = &self.remote_unlock else {
            let (text, label) = (tr("logins.vault.locked_here"), tr("logins.vault.unlock"));
            return Some(status_row((id, w), text, theme::text_muted(), label, cx, Self::ask_unlock));
        };
        let open = cx.listener(|this, _: &ClickEvent, window, cx| this.unlock_here(window, cx));
        let root = div().px(px(6.)).py(px(6.)).flex().flex_col().gap(px(6.)).text_size(px(theme::TEXT_SMALL));
        let error = here.error.clone().map(|e| div().text_color(theme::deleted()).child(e));
        Some(here.unlock.render(root, open).children(error).into_any_element())
    }

    /// Opens the master password field in the panels that wait for it.
    pub(super) fn ask_unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let unlock = Unlock::new(window, cx);
        unlock.focus(window, cx);
        self.remote_unlock = Some(UnlockHere { unlock, error: None, is_opening: false });
        cx.notify();
    }

    fn unlock_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(here) = self.remote_unlock.as_mut().filter(|here| !here.is_opening) else {
            return;
        };
        let work = match here.unlock.open(window, cx) {
            Ok(work) => work,
            Err(error) => {
                here.error = Some(error);
                return cx.notify();
            }
        };
        here.is_opening = true;
        here.error = None;
        cx.spawn(async move |this, cx| {
            let opened = work.await;
            this.update(cx, |this, cx| {
                if let Some(here) = &mut this.remote_unlock {
                    here.is_opening = false;
                    here.error = opened.err();
                }
                this.follow_vault_lock(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The window came back: a remote workspace reads the server now instead of at the next poll.
    pub(super) fn refresh_remote_on_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ws) = self.workspaces.get_mut(self.active_workspace) else {
            return;
        };
        if ws.remote.is_none() {
            return;
        }
        ws.remote_files.polled = Some(std::time::Instant::now());
        ws.repos_stale = true;
        self.refresh_marks(cx);
        self.refresh_repos(cx);
        self.check_remote_files(window, cx);
    }

    /// Reads the remote file list (the root and the open folders) in one background round trip.
    pub(super) fn refresh_remote_files(&mut self, cx: &mut Context<Self>) {
        let Some(ws) = self.workspaces.get_mut(self.active_workspace) else {
            return;
        };
        if ws.remote.is_none() {
            return;
        }
        if ws.remote_files.busy {
            ws.remote_files.again = true;
            return;
        }
        ws.remote_files.busy = true;
        let (root, dirs) = (ws.root.clone(), ws.remote_dirs());
        cx.spawn(async move |this, cx| {
            let listed = cx
                .background_spawn(async move { crate::remote_fs::list_dirs(&dirs) })
                .await;
            this.update(cx, |this, cx| {
                let Some(w) = this.ws_index(&root) else {
                    return;
                };
                let files = &mut this.workspaces[w].remote_files;
                files.busy = false;
                match listed {
                    Ok(dirs) => {
                        files.dirs = dirs;
                        files.error = None;
                    }
                    Err(error) => files.error = Some(error),
                }
                let again = std::mem::take(&mut files.again);
                if again && w == this.active_workspace {
                    this.refresh_remote_files(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Above a remote file list: reading, or why it failed with Retry. None once it is read.
    pub(super) fn remote_files_status(&self, w: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let ws = &self.workspaces[w];
        ws.remote.as_ref()?;
        if let Some(row) = self.locked_row("files-unlock", w, cx) {
            return Some(row);
        }
        if let Some(error) = &ws.remote_files.error {
            return Some(error_row(("remote-files-retry", w), error, cx, move |this, cx| {
                this.workspaces[w].remote_files.error = None;
                this.workspaces[w].repos_stale = true;
                this.refresh_marks(cx);
                this.refresh_repos(cx);
            }));
        }
        (!ws.remote_files.dirs.contains_key(&ws.root)).then(loading_row)
    }

    /// Source Control of a remote workspace that cannot reach the server: the reason and Retry
    /// instead of "no repository".
    pub(super) fn remote_repos_status(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let w = self.active_workspace;
        let ws = &self.workspaces[w];
        ws.remote.as_ref()?;
        if let Some(row) = self.locked_row("scm-unlock", w, cx) {
            return Some(row);
        }
        let error = ws.remote_files.error.as_ref()?;
        Some(error_row(("remote-scm-retry", w), error, cx, move |this, cx| {
            this.workspaces[w].remote_files.error = None;
            this.workspaces[w].repos_stale = true;
            this.refresh_repos(cx);
        }))
    }

    /// Reads a remote file for editor tab `id` in the background; the tab shows Loading meanwhile.
    pub(super) fn load_remote_editor(
        &mut self,
        id: usize,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A finished read is installed here, during a frame like a local file, so the editor can
        // take focus.
        match self.remote_loads.get(&id) {
            Some(Some(Ok(_))) => {
                if let Some(Some(Ok((text, modified)))) = self.remote_loads.remove(&id) {
                    self.install_editor(id, &file, text, modified, false, window, cx);
                }
                return;
            }
            Some(_) => return,
            None => {}
        }
        self.remote_loads.insert(id, None);
        cx.spawn(async move |this, cx| {
            let path = file.clone();
            let read = cx
                .background_spawn(async move { crate::remote_fs::read_text(&path) })
                .await;
            this.update(cx, |this, cx| {
                // The tab may have closed, or a preview tab may show another file by now.
                let same = this
                    .tab_mut(id)
                    .is_some_and(|t| t.file.as_ref() == Some(&file) && t.editor.is_none());
                if same {
                    this.remote_loads.insert(id, Some(read));
                } else {
                    this.remote_loads.remove(&id);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Replaces an editor's text with the remote file, read in the background.
    pub(super) fn reload_remote(
        &mut self,
        id: usize,
        editor: &Entity<EditorState>,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = editor.clone();
        cx.spawn_in(window, async move |this, cx| {
            let path = file.clone();
            let read = cx
                .background_spawn(async move { crate::remote_fs::read_text(&path) })
                .await;
            this.update_in(cx, |this, window, cx| {
                match read {
                    Ok((text, modified)) => {
                        editor.update(cx, |state, cx| {
                            if state.value().as_ref() != text {
                                let cursor = state.cursor_position();
                                state.set_value(text, window, cx);
                                state.set_cursor_position(cursor, window, cx);
                            }
                        });
                        if let Some(tab) = this.tab_mut(id) {
                            tab.dirty = false;
                            tab.file_notice = None;
                            tab.modified = modified;
                            tab.unchecked = false;
                        }
                    }
                    Err(error) => this.alert_at(
                        Some(crate::notify::Target::File(file.clone())),
                        tr("common.open_file_failed"),
                        format!("{} · {error}", display_path(&file)),
                        true,
                    ),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Saves an editor tab to the server in the background. The tab counts as saved only if its text
    /// is still what was sent. Restored text asks the server first and warns instead if the file changed.
    /// Dropping the task stops the save.
    pub(super) fn save_remote(
        &mut self,
        id: usize,
        file: PathBuf,
        text: String,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let mut base = None;
        if let Some(tab) = self.tab_mut(id) {
            tab.preview = false;
            base = tab.modified.filter(|_| tab.unchecked);
        }
        let Some(root) = self.find_tab(id).map(|(w, _)| self.workspaces[w].root.clone()) else {
            return Task::ready(());
        };
        cx.spawn(async move |this, cx| {
            let (path, bytes) = (file.clone(), text.clone());
            let written = cx
                .background_spawn(async move {
                    if let Some(base) = base {
                        let now = crate::remote_fs::mtimes(std::slice::from_ref(&path)).map_err(|e| (e.clone(), e))?;
                        if let Some(now) = now.first().copied().flatten().filter(|now| *now != base) {
                            return Ok(Err(now));
                        }
                    }
                    crate::remote_fs::write(&root, &path, bytes.as_bytes()).map(Ok)
                })
                .await;
            this.update(cx, |this, cx| {
                let Some((w, t)) = this.find_tab(id) else {
                    return;
                };
                let current = this.workspaces[w].tabs[t]
                    .editor
                    .as_ref()
                    .map(|e| e.read(cx).value().to_string())
                    .or_else(|| this.workspaces[w].tabs[t].recovered.clone());
                let tab = &mut this.workspaces[w].tabs[t];
                match written {
                    Ok(Err(now)) => this.warn_remote_changed(id, &file, now),
                    Ok(Ok(modified)) => {
                        tab.file_notice = None;
                        tab.modified = modified;
                        tab.unchecked = false;
                        if current.as_deref() == Some(text.as_str()) {
                            tab.dirty = false;
                            tab.recovered = None;
                        }
                        let ws = &mut this.workspaces[w];
                        ws.repos_stale = true;
                        if w == this.active_workspace {
                            this.refresh_marks(cx);
                        }
                    }
                    Err((reason, raw)) => {
                        tab.file_notice = Some(ws_git::FileNotice::SaveFailed {
                            reason: reason.clone(),
                            raw,
                        });
                        tab.notice_details = false;
                        this.alert_at(
                            Some(crate::notify::Target::File(file.clone())),
                            tr("app.alert.file_save_failed"),
                            format!("{} · {reason}", display_path(&file)),
                            true,
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
    }

    /// Puts the "changed on disk" notice on a tab with unsaved edits, once per change.
    fn warn_remote_changed(&mut self, id: usize, file: &Path, now: std::time::SystemTime) {
        let Some(tab) = self.tab_mut(id) else {
            return;
        };
        tab.unchecked = false;
        if tab.modified.replace(now) == Some(now) {
            return;
        }
        tab.file_notice = Some(ws_git::FileNotice::Changed);
        self.alert_at(
            Some(crate::notify::Target::File(file.to_path_buf())),
            tr("app.alert.file_changed"),
            tr_args("app.alert.file_changed_detail", &[("path", &display_path(file))]),
            true,
        );
    }

    /// Asks the server whether files open in remote editor tabs changed, in one round trip per host.
    /// Unchanged tabs reload; tabs with unsaved edits get the "changed on disk" notice instead.
    pub(super) fn check_remote_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.remote_checking {
            return;
        }
        let open: Vec<(usize, PathBuf, std::time::SystemTime)> = self
            .workspaces
            .iter()
            .flat_map(|ws| ws.tabs.iter())
            .filter(|tab| tab.editor.is_some())
            .filter_map(|tab| {
                let file = tab.file.clone()?;
                let seen = tab.modified?;
                crate::remote::locate(&file).map(|_| (tab.id, file, seen))
            })
            .collect();
        if open.is_empty() {
            return;
        }
        self.remote_checking = true;
        cx.spawn_in(window, async move |this, cx| {
            let files: Vec<PathBuf> = open.iter().map(|(_, f, _)| f.clone()).collect();
            let times = cx
                .background_spawn(async move {
                    let mut hosts: Vec<(String, Vec<usize>)> = Vec::new();
                    for (i, file) in files.iter().enumerate() {
                        let host = crate::remote::locate(file).map(|t| t.destination());
                        let host = host.unwrap_or_default();
                        match hosts.iter_mut().find(|(h, _)| *h == host) {
                            Some((_, list)) => list.push(i),
                            None => hosts.push((host, vec![i])),
                        }
                    }
                    let mut times = vec![None; files.len()];
                    for (_, list) in hosts {
                        let paths: Vec<PathBuf> = list.iter().map(|i| files[*i].clone()).collect();
                        // An unreachable host leaves its tabs as they are until the next check.
                        if let Ok(found) = crate::remote_fs::mtimes(&paths) {
                            for (i, time) in list.into_iter().zip(found) {
                                times[i] = time;
                            }
                        }
                    }
                    times
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.remote_checking = false;
                for ((id, file, seen), now) in open.into_iter().zip(times) {
                    let (Some(now), Some(tab)) = (now, this.tab_mut(id)) else {
                        continue;
                    };
                    tab.unchecked = false;
                    if now == seen {
                        continue;
                    }
                    if tab.dirty {
                        this.warn_remote_changed(id, &file, now);
                    } else if let Some(editor) = tab.editor.clone() {
                        tab.modified = Some(now);
                        this.reload_remote(id, &editor, file, window, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn loading_row() -> AnyElement {
    div()
        .h(px(ROW_HEIGHT))
        .px(px(6.))
        .flex()
        .items_center()
        .text_size(px(theme::TEXT_SMALL))
        .text_color(theme::text_muted())
        .child(tr("remote.loading"))
        .into_any_element()
}

/// A failed read of the server: the reason and Retry.
fn error_row(
    id: (&'static str, usize),
    error: &str,
    cx: &Context<CozzleApp>,
    retry: impl Fn(&mut CozzleApp, &mut Context<CozzleApp>) + 'static,
) -> AnyElement {
    let retry = move |this: &mut CozzleApp, _: &mut Window, cx: &mut Context<CozzleApp>| retry(this, cx);
    status_row(id, error, theme::deleted(), tr("remote.retry"), cx, retry)
}

/// Why a panel cannot read the server, and the button that helps.
fn status_row(
    id: (&'static str, usize),
    text: &str,
    color: Rgba,
    label: &'static str,
    cx: &Context<CozzleApp>,
    action: impl Fn(&mut CozzleApp, &mut Window, &mut Context<CozzleApp>) + 'static,
) -> AnyElement {
    div()
        .min_h(px(ROW_HEIGHT))
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(6.))
        .text_size(px(theme::TEXT_SMALL))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_color(color)
                .child(text.to_owned()),
        )
        .child(
            div()
                .id(id)
                .h(px(theme::CONTROL_H))
                .px(px(8.))
                .flex()
                .flex_shrink_0()
                .items_center()
                .rounded(px(theme::RADIUS_CONTROL))
                .bg(theme::control())
                .cursor_pointer()
                .hover(|s| s.bg(theme::control_hover()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    action(this, window, cx);
                    cx.notify();
                }))
                .child(label),
        )
        .into_any_element()
}

/// An editor tab whose remote file is being read, or could not be: Loading, or the reason and Retry.
pub(super) fn load_body(id: usize, error: Option<&str>, cx: &Context<CozzleApp>) -> AnyElement {
    let body = match error {
        None => loading_row(),
        Some(error) => error_row(("remote-load-retry", id), error, cx, move |this, _| {
            // The next frame's `ensure_editor` reads again.
            this.remote_loads.remove(&id);
        }),
    };
    div()
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .child(div().max_w(px(420.)).child(body))
        .into_any_element()
}

#[cfg(all(test, unix))]
#[path = "remote_view_tests.rs"]
mod tests;
