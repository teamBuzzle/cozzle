//! "Checkpoints" under the Files panel: the active tab's agent turns, with what changed since each and
//! a restore. What a checkpoint is lives in `checkpoints.rs`.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::approval::{Approval, Decision};
use super::*;
use crate::checkpoints::{self as cp, Change, Checkpoint};

/// Checkpoints of a workspace and the files changed since each (None while unknown).
enum Listing {
    NotRepo,
    /// Newest first, and the files changed since each by id.
    List(Vec<Checkpoint>, HashMap<String, Option<usize>>),
}

#[derive(Default)]
pub(super) struct Checkpoints {
    lists: HashMap<PathBuf, Listing>,
    folded: bool,
    /// Checkpoint whose restore waits for the second click.
    confirm: Option<String>,
    /// Checkpoint whose changed files are shown, and the files (None while reading).
    open: Option<(String, Option<Result<Vec<Change>, String>>)>,
    /// A restore is running.
    busy: bool,
    /// Tabs already told that a turn started without a checkpoint.
    missed: HashSet<usize>,
}

/// With more changed files than this, nobody reads the list, so an agent cannot ask for the restore.
const CARD_FILES: usize = 1000;

impl CozzleApp {
    /// The root of a tab's workspace on this computer.
    pub(super) fn tab_root(&self, tab: usize) -> Option<PathBuf> {
        let (w, _) = self.find_tab(tab)?;
        let ws = &self.workspaces[w];
        // An SSH workspace's files are on the other host.
        ws.remote.is_none().then(|| ws.root.clone())
    }

    /// `Tab::key`, which names the tab's checkpoints across restarts.
    fn tab_key(&self, tab: usize) -> Option<String> {
        let (w, t) = self.find_tab(tab)?;
        Some(self.workspaces[w].tabs[t].key.clone())
    }

    /// A turn started without a checkpoint. The hook that asked is silent, so the app says it: in the log each
    /// time, and once per tab in Notifications.
    pub(super) fn checkpoint_missed(&mut self, tab: Option<usize>, why: &str) {
        eprintln!("cozzle: no checkpoint for this turn: {why}");
        if let Some(tab) = tab.filter(|tab| self.find_tab(*tab).is_some())
            && self.checkpoints.missed.insert(tab)
        {
            self.alert_at(Some(crate::notify::Target::Tab(tab)), tr("app.checkpoints.missed"), why, true);
        }
    }

    /// Takes a checkpoint at the start of a turn in `tab`. `reply` answers the hook that asked.
    pub(super) fn take_checkpoint(
        &mut self,
        tab: usize,
        prompt: String,
        reply: Option<crate::ipc::Reply>,
        cx: &mut Context<Self>,
    ) {
        let (Some(root), Some(key)) = (self.tab_root(tab), self.tab_key(tab)) else {
            if let Some(reply) = reply {
                reply.try_send(Err("no local workspace".into())).ok();
            }
            return;
        };
        let limit = self.settings.checkpoint_limit;
        cx.spawn(async move |this, cx| {
            let work = root.clone();
            let taken = cx
                .background_spawn(async move { cp::take(&work, &key, &prompt, limit) })
                .await;
            if let Some(reply) = reply {
                let answer = match &taken {
                    Ok(Some(c)) => Ok(c.to_json()),
                    Ok(None) => Ok(json!({ "skipped": "not a Git repository" })),
                    Err(e) => Err(e.clone()),
                };
                reply.try_send(answer).ok();
            }
            this.update(cx, |this, cx| {
                if let Err(error) = &taken {
                    this.checkpoint_missed(Some(tab), error);
                }
                if matches!(taken, Ok(None)) {
                    this.checkpoints.lists.insert(root, Listing::NotRepo);
                    cx.notify();
                } else {
                    this.refresh_checkpoints(root, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Rereads a workspace's checkpoints and how many files changed since each.
    pub(super) fn refresh_checkpoints(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let work = root.clone();
            let listed = cx
                .background_spawn(async move {
                    let list = cp::list(&work);
                    let counts = cp::counts(&work, &list);
                    let counts = list.iter().map(|c| c.id.clone()).zip(counts).collect();
                    (list, counts)
                })
                .await;
            this.update(cx, |this, cx| {
                this.checkpoints
                    .lists
                    .insert(root, Listing::List(listed.0, listed.1));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A turn ended in `tab`: the counts are stale.
    pub(super) fn checkpoint_turn_ended(&mut self, tab: usize, cx: &mut Context<Self>) {
        if let Some(root) = self.tab_root(tab)
            && matches!(self.checkpoints.lists.get(&root), Some(Listing::List(..)))
        {
            self.refresh_checkpoints(root, cx);
        }
    }

    fn toggle_checkpoint_changes(&mut self, root: PathBuf, id: String, cx: &mut Context<Self>) {
        if self
            .checkpoints
            .open
            .as_ref()
            .is_some_and(|(o, _)| *o == id)
        {
            self.checkpoints.open = None;
            cx.notify();
            return;
        }
        self.checkpoints.open = Some((id.clone(), None));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let key = id.clone();
            let files = cx
                .background_spawn(async move { cp::changes(&root, &key) })
                .await;
            this.update(cx, |this, cx| {
                if let Some((open, slot)) = &mut this.checkpoints.open
                    && *open == id
                {
                    *slot = Some(files);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Restores files to checkpoint `id`; files created since go to the Trash.
    fn restore_checkpoint(
        &mut self,
        root: PathBuf,
        id: String,
        tab: usize,
        reply: Option<crate::ipc::Reply>,
        cx: &mut Context<Self>,
    ) {
        let key = self.tab_key(tab).filter(|_| !self.checkpoints.busy);
        let Some(key) = key else {
            if let Some(reply) = reply {
                reply.try_send(Err("a restore is running".into())).ok();
            }
            return;
        };
        self.checkpoints.busy = true;
        self.checkpoints.confirm = None;
        self.checkpoints.open = None;
        let limit = self.settings.checkpoint_limit;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let work = root.clone();
            let done = cx
                .background_spawn(async move {
                    let top = work.clone();
                    cp::restore(&work, &id, &key, limit, |path| {
                        crate::file_ops::trash(&top, path)
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                this.checkpoints.busy = false;
                let target = Some(crate::notify::Target::Tab(tab));
                match &done {
                    Ok(r) => {
                        let n = r.files.to_string();
                        let key = if r.committed_since {
                            "app.checkpoints.restored_commits"
                        } else {
                            "app.checkpoints.restored"
                        };
                        this.alert_at(target, tr_args(key, &[("n", &n)]), String::new(), false);
                    }
                    Err(e) => this.alert_at(target, tr("app.checkpoints.failed"), e.clone(), true),
                }
                if let Some(reply) = reply {
                    reply
                        .try_send(done.map(|r| {
                            json!({
                                "files": r.files,
                                "committed_since": r.committed_since,
                                "undo": r.before.id,
                            })
                        }))
                        .ok();
                }
                this.refresh_checkpoints(root, cx);
            })
            .ok();
        })
        .detach();
    }

    /// `cozzle checkpoint list|diff <id>|restore <id>` (and `take`, sent by the Claude Code hook).
    pub(super) fn checkpoint_command(
        &mut self,
        args: &[String],
        prompt: Option<&String>,
        caller: Option<(usize, usize)>,
        reply: &crate::ipc::Reply,
        cx: &mut Context<Self>,
    ) -> Option<Result<Value, String>> {
        const USAGE: &str = "checkpoint list|diff <id>|restore <id>";
        let tab = caller.map(|(w, t)| self.workspaces[w].tabs[t].id);
        let root = match tab.and_then(|t| self.tab_root(t)) {
            Some(root) => root,
            None => return Some(Err("run it in a local workspace terminal".into())),
        };
        let word = |i: usize| args.get(i).map(String::as_str);
        match (word(1), word(2)) {
            (Some("take"), _) => {
                let tab = tab?;
                self.take_checkpoint(
                    tab,
                    prompt.cloned().unwrap_or_default(),
                    Some(reply.clone()),
                    cx,
                );
                None
            }
            (Some("list"), _) => {
                let reply = reply.clone();
                let mine = tab.and_then(|t| self.tab_key(t)).unwrap_or_default();
                cx.background_spawn(async move {
                    let list = cp::list(&root);
                    let counts = cp::counts(&root, &list);
                    let items: Vec<Value> = list
                        .iter()
                        .zip(counts)
                        .map(|(c, n)| {
                            let mut v = c.to_json();
                            v["files_changed_since"] = json!(n);
                            v["this_tab"] = json!(c.tab == mine);
                            v
                        })
                        .collect();
                    reply.try_send(Ok(Value::Array(items))).ok();
                })
                .detach();
                None
            }
            (Some("diff"), Some(id)) => {
                let (reply, id) = (reply.clone(), id.to_owned());
                cx.background_spawn(async move {
                    let files = cp::changes(&root, &id).map(|files| {
                        files
                            .iter()
                            .map(|f| json!({ "status": f.status.to_string(), "path": f.path }))
                            .collect::<Vec<_>>()
                            .into()
                    });
                    reply.try_send(files).ok();
                })
                .detach();
                None
            }
            (Some("restore"), Some(id)) => {
                self.ask_restore(root, id.to_owned(), tab?, reply.clone(), cx);
                None
            }
            _ => Some(Err(USAGE.into())),
        }
    }

    /// An agent asked to restore checkpoint `id`: the user answers on the ask card before anything changes. The
    /// card names every file; when the list is another one by the time of the answer, it asks again.
    fn ask_restore(
        &mut self,
        root: PathBuf,
        id: String,
        tab: usize,
        reply: crate::ipc::Reply,
        cx: &mut Context<Self>,
    ) {
        let sender = super::approval::Caller::now(Some(tab)).sender();
        cx.spawn(async move |this, cx| {
            let (at, asked_for) = (root.clone(), id.clone());
            let find = async move { cp::list(&at).into_iter().find(|c| c.id == asked_for) };
            let Some(checkpoint) = cx.background_spawn(find).await else {
                reply.try_send(Err(format!("no checkpoint {id}"))).ok();
                return;
            };
            let changes = {
                let root = root.clone();
                move || cp::changes(&root, &id)
            };
            let mut asked: Option<Vec<Change>> = None;
            let error = loop {
                let files = match cx.background_spawn({ let changes = changes.clone(); async move { changes() } }).await {
                    Ok(files) if files.len() > CARD_FILES => {
                        break format!("{} files changed since; ask the user to restore it in the side panel", files.len());
                    }
                    Ok(files) => files,
                    Err(error) => break error,
                };
                if asked.as_ref() == Some(&files) {
                    this.update(cx, |this, cx| this.restore_checkpoint(root, checkpoint.id, tab, Some(reply), cx)).ok();
                    return;
                }
                let decision = this.update(cx, |this, cx| {
                    let when = crate::sessions::time_ago(at_time(checkpoint.at_ms));
                    // The agent wrote the prompt in the title; the id and the files say what would really change.
                    let mut lines = vec![format!("{} · {when}", checkpoint_title(&checkpoint)), checkpoint.id.clone()];
                    lines.extend(files.iter().map(change_line));
                    let title = tr_args("app.ask.card_restore", &[("agent", &this.asker(Some(tab), cx))]);
                    let asking = reply.clone();
                    // The agent could write the files back from its own shell.
                    let approval = Approval { kind: "cozzle-checkpoint:", title, lines, shell: true };
                    this.ask_user_for(approval, Some(tab), sender, move || !asking.is_closed(), cx)
                });
                let Ok(decision) = decision else { return };
                match decision.await {
                    Decision::AllowedByMode => {
                        let lines = [format!("checkpoint restore {}", checkpoint.id)];
                        this.update(cx, |this, cx| this.note_allowed_by_mode(Some(tab), &lines, cx)).ok();
                        asked = Some(files);
                    }
                    Decision::Allowed | Decision::AllowedForTab => asked = Some(files),
                    Decision::Denied => break "the user declined the restore".to_owned(),
                    Decision::Unanswered => break "not answered".to_owned(),
                }
            };
            reply.try_send(Err(error)).ok();
        })
        .detach();
    }

    /// The section for the active tab: its checkpoints, or why there are none. Hidden for tabs without any.
    pub(super) fn render_checkpoints(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let tab = self.active_tab_id()?;
        let root = self.tab_root(tab)?;
        let key = self.tab_key(tab)?;
        let (mine, earlier, counts) = match self.checkpoints.lists.get(&root)? {
            Listing::NotRepo => (Vec::new(), Vec::new(), None),
            Listing::List(list, counts) => {
                let open: Vec<&str> = self
                    .workspaces
                    .iter()
                    .flat_map(|ws| &ws.tabs)
                    .map(|t| t.key.as_str())
                    .collect();
                let (mine, earlier) = cp::by_tab(list, &key, &open);
                if mine.is_empty() && earlier.is_empty() {
                    return None;
                }
                (mine, earlier, Some(counts))
            }
        };
        let files = |c: &Checkpoint| counts.and_then(|n| n.get(&c.id).copied().flatten());
        let total = mine.len() + earlier.len();
        let folded = self.checkpoints.folded;
        let header = div()
            .id("checkpoints-head")
            .h(px(26.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(6.))
            .rounded(px(6.))
            .relative()
            .child(crate::motion::hover_fill(theme::row_hover(), 6.))
            .on_click(cx.listener(|this, _, _, cx| {
                this.checkpoints.folded = !this.checkpoints.folded;
                cx.notify();
            }))
            .child(icon(
                if folded {
                    "chevron-right"
                } else {
                    "chevron-down"
                },
                10.,
                theme::text_muted(),
            ))
            .child(
                div()
                    .flex_1()
                    .text_size(px(theme::TEXT_CAPTION))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::text_muted())
                    .child(tr("app.checkpoints.title")),
            )
            .child(
                div()
                    .text_size(px(theme::TEXT_CAPTION))
                    .text_color(theme::text_muted())
                    .child(total.to_string()),
            );
        let body =
            if total == 0 {
                div()
                    .px(px(6.))
                    .py(px(4.))
                    .text_size(px(theme::TEXT_CAPTION))
                    .text_color(theme::text_muted())
                    .child(tr("app.checkpoints.not_repo"))
                    .into_any_element()
            } else {
                div()
                    .id("checkpoints-rows")
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .children(
                        mine.iter()
                            .enumerate()
                            .map(|(i, c)| self.checkpoint_row(i, &root, tab, c, files(c), cx)),
                    )
                    // Checkpoints of tabs that are gone (closed, or lost in a restart), never under another tab.
                    .when(!earlier.is_empty(), |d| {
                        d.child(
                            div()
                                .px(px(6.))
                                .pt(px(6.))
                                .text_size(px(theme::TEXT_CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text_muted())
                                .child(tr("app.checkpoints.earlier")),
                        )
                    })
                    .children(earlier.iter().enumerate().map(|(i, c)| {
                        self.checkpoint_row(mine.len() + i, &root, tab, c, files(c), cx)
                    }))
                    .into_any_element()
            };
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .px(px(8.))
                .pt(px(4.))
                .pb(px(8.))
                .border_t_1()
                .border_color(theme::border())
                .child(header)
                .when(!folded, |d| d.child(body))
                .into_any_element(),
        )
    }

    fn checkpoint_row(
        &self,
        i: usize,
        root: &Path,
        tab: usize,
        c: &Checkpoint,
        files: Option<usize>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let confirming = self.checkpoints.confirm.as_deref() == Some(c.id.as_str());
        let open = self.checkpoints.open.as_ref().filter(|(o, _)| *o == c.id);
        let busy = self.checkpoints.busy;
        let meta = format!(
            "{} · {}",
            crate::sessions::time_ago(at_time(c.at_ms)),
            match files {
                Some(n) => tr_args("app.checkpoints.files", &[("n", &n)]),
                None => "…".into(),
            }
        );
        let (r1, id1) = (root.to_path_buf(), c.id.clone());
        let (r2, id2) = (root.to_path_buf(), c.id.clone());
        let id3 = c.id.clone();
        let unchanged = files == Some(0);
        let actions = if confirming {
            let n = files.unwrap_or(0).to_string();
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .flex_1()
                        .text_color(theme::text())
                        .child(tr_args("app.checkpoints.confirm", &[("n", &n)])),
                )
                .child(
                    link(("ckpt-yes", i), tr("app.checkpoints.restore_now"), true).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.restore_checkpoint(r2.clone(), id2.clone(), tab, None, cx)
                        }),
                    ),
                )
                .child(
                    link(("ckpt-no", i), tr("common.cancel"), false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.checkpoints.confirm = None;
                            cx.notify();
                        },
                    )),
                )
        } else {
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    link(("ckpt-diff", i), tr("app.checkpoints.changes"), false).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.toggle_checkpoint_changes(r1.clone(), id1.clone(), cx)
                        }),
                    ),
                )
                .when(!busy && !unchanged, |d| {
                    d.child(
                        link(("ckpt-restore", i), tr("app.checkpoints.restore"), false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.checkpoints.confirm = Some(id3.clone());
                                cx.notify();
                            }),
                        ),
                    )
                })
        };
        let changed = open.map(|(_, files)| match files {
            None => caption("…".into()).into_any_element(),
            Some(Err(e)) => caption(e.clone()).into_any_element(),
            Some(Ok(list)) if list.is_empty() => {
                caption(tr("app.checkpoints.no_changes").into()).into_any_element()
            }
            Some(Ok(list)) => div()
                .flex()
                .flex_col()
                .children(list.iter().enumerate().map(|(j, f)| {
                    let color = match f.status {
                        'A' => theme::added(),
                        'D' => theme::deleted(),
                        _ => theme::text_secondary(),
                    };
                    let path = root.join(&f.path);
                    let gone = f.status == 'A' && !path.exists() || f.status == 'D';
                    div()
                        .id(SharedString::from(format!("ckpt-file-{i}-{j}")))
                        .flex()
                        .gap(px(6.))
                        .px(px(4.))
                        .rounded(px(4.))
                        .relative()
                        .text_size(px(theme::TEXT_CAPTION))
                        .child(
                            div()
                                .w(px(10.))
                                .text_color(color)
                                .child(f.status.to_string()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .text_color(theme::text())
                                .child(div().truncate().child(f.path.clone()))
                                .children(to_trash(f).map(|note| div().text_color(theme::text_muted()).child(note))),
                        )
                        .when(!gone, |d| {
                            d.child(crate::motion::hover_fill(theme::row_hover(), 4.))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_file(&path, None, true, window, cx).ok();
                                    cx.notify();
                                }))
                        })
                }))
                .into_any_element(),
        });
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(6.))
            .py(px(4.))
            .rounded(px(6.))
            .when(confirming, |d| d.bg(theme::row_hover()))
            .child(
                div()
                    .truncate()
                    .text_size(px(theme::TEXT_SMALL))
                    .text_color(theme::text())
                    .child(checkpoint_title(c)),
            )
            .child(
                div()
                    .text_size(px(theme::TEXT_CAPTION))
                    .text_color(theme::text_muted())
                    .child(meta),
            )
            .child(div().text_size(px(theme::TEXT_CAPTION)).child(actions))
            .children(changed)
            .into_any_element()
    }
}

fn at_time(ms: u64) -> std::time::SystemTime {
    std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms)
}

/// What a restore sends to the Trash for this change, although the change itself does not say so.
fn to_trash(change: &Change) -> Option<String> {
    let path = change.unseen.as_ref()?;
    Some(tr_args("app.checkpoints.to_trash", &[("path", &path.display())]))
}

/// The line of the card for one change.
fn change_line(change: &Change) -> String {
    let line = format!("{} {}", change.status, change.path);
    match to_trash(change) {
        Some(note) => format!("{line} · {note}"),
        None => line,
    }
}

fn checkpoint_title(c: &Checkpoint) -> String {
    if c.before_restore {
        tr("app.checkpoints.before_restore").into()
    } else if c.prompt.is_empty() {
        tr("app.checkpoints.no_prompt").into()
    } else {
        c.prompt.clone()
    }
}

fn caption(text: String) -> Div {
    div()
        .px(px(4.))
        .text_size(px(theme::TEXT_CAPTION))
        .text_color(theme::text_muted())
        .child(text)
}

/// A text action. `strong` is the confirming one.
fn link(id: impl Into<ElementId>, label: &str, strong: bool) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .text_color(if strong {
            theme::accent()
        } else {
            theme::text_secondary()
        })
        .when(strong, |d| d.font_weight(FontWeight::SEMIBOLD))
        .hover(|s| s.text_color(theme::text()))
        .child(label.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{Checkpoint, at_time, checkpoint_title};
    use crate::i18n::tr;

    fn checkpoint(prompt: &str, before_restore: bool) -> Checkpoint {
        Checkpoint {
            id: "t/1".into(),
            commit: "c".into(),
            tab: "t".into(),
            at_ms: 1,
            prompt: prompt.into(),
            before_restore,
            head: None,
        }
    }

    #[test]
    fn title_prefers_the_restore_mark_then_the_prompt() {
        assert_eq!(
            checkpoint_title(&checkpoint("fix it", true)),
            tr("app.checkpoints.before_restore")
        );
        assert_eq!(checkpoint_title(&checkpoint("fix it", false)), "fix it");
        assert_eq!(
            checkpoint_title(&checkpoint("", false)),
            tr("app.checkpoints.no_prompt")
        );
    }

    #[test]
    fn time_counts_milliseconds_from_the_epoch() {
        let at = at_time(1_500)
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        assert_eq!(at, std::time::Duration::from_millis(1_500));
    }
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;

    use super::super::test_ui::{self, AppWindow};
    use super::Listing;
    use crate::agent_ask::Choice;
    use crate::i18n::tr;

    /// A repository with one commit, open in the app; returns the window and its first tab's id.
    fn open(cx: &mut TestAppContext, repo: &test_ui::Repo) -> (AppWindow, usize) {
        repo.commit("a.txt", "one\n", "first");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        (app, tab)
    }

    /// Runs `checkpoint <args>` from `tab` and waits for the answer.
    fn checkpoint(app: &AppWindow, cx: &mut TestAppContext, tab: usize, args: &[&str]) -> Result<serde_json::Value, String> {
        let mut all = vec!["checkpoint"];
        all.extend_from_slice(args);
        let rx = app.command_later(cx, Some(tab), &all);
        test_ui::settle(cx, app.window);
        rx.try_recv().expect("answered")
    }

    fn take(app: &AppWindow, cx: &mut TestAppContext, tab: usize, prompt: &str) -> String {
        let taken = checkpoint(app, cx, tab, &["take", "--prompt", prompt]).expect("taken");
        taken["id"].as_str().expect("an id").to_owned()
    }

    #[gpui_kit::test]
    fn take_lists_the_checkpoint_under_its_tab(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-take");
        let (app, tab) = open(cx, &repo);
        let id = take(&app, cx, tab, "fix the bug");
        let listed = app.read(cx, |a, _| match a.checkpoints.lists.get(&a.workspaces[0].root) {
            Some(Listing::List(list, _)) => list.iter().map(|c| c.id.clone()).collect::<Vec<_>>(),
            _ => Vec::new(),
        });
        assert_eq!(listed, std::slice::from_ref(&id));
        let list = checkpoint(&app, cx, tab, &["list"]).unwrap();
        assert_eq!(list[0]["id"], id.as_str());
        assert_eq!(list[0]["this_tab"], true);
        assert_eq!(list[0]["files_changed_since"], 0);
    }

    #[gpui_kit::test]
    fn diff_lists_files_changed_since_the_checkpoint(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-diff");
        let (app, tab) = open(cx, &repo);
        let id = take(&app, cx, tab, "edit");
        std::fs::write(repo.work.join("a.txt"), "two\n").unwrap();
        let diff = checkpoint(&app, cx, tab, &["diff", &id]).unwrap();
        assert_eq!(diff[0]["path"], "a.txt");
        assert!(checkpoint(&app, cx, tab, &["diff", "no-such-id"]).is_err());
    }

    #[gpui_kit::test]
    fn restore_waits_for_the_user_and_puts_the_file_back(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-restore");
        let (app, tab) = open(cx, &repo);
        let id = take(&app, cx, tab, "edit");
        std::fs::write(repo.work.join("a.txt"), "agent broke it\n").unwrap();
        let rx = app.command_later(cx, Some(tab), &["checkpoint", "restore", &id]);
        test_ui::settle(cx, app.window);
        assert!(rx.try_recv().is_err(), "nothing changes before the user answers");
        let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("an ask card");
        app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
        test_ui::settle(cx, app.window);
        let done = rx.try_recv().expect("answered").expect("restored");
        assert_eq!(done["files"], 1);
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "one\n");
        assert!(app.read(cx, |a, _| !a.alerts[0].failed));
    }

    #[gpui_kit::test]
    fn declined_restore_leaves_files_alone(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-deny");
        let (app, tab) = open(cx, &repo);
        let id = take(&app, cx, tab, "edit");
        std::fs::write(repo.work.join("a.txt"), "keep me\n").unwrap();
        let rx = app.command_later(cx, Some(tab), &["checkpoint", "restore", &id]);
        test_ui::settle(cx, app.window);
        let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("an ask card");
        app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Deny, cx));
        assert!(rx.try_recv().expect("answered").is_err());
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "keep me\n");
    }

    #[gpui_kit::test]
    fn restore_of_an_unknown_checkpoint_fails_and_the_window_does_not_wait(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-unknown");
        let (app, tab) = open(cx, &repo);
        for id in ["nope", "ab/1"] {
            let refused = app.command_in_background(cx, Some(tab), &["checkpoint", "restore", id]);
            assert_eq!(refused, Err(format!("no checkpoint {id}")));
        }
        assert!(app.command(cx, Some(tab), &["checkpoint", "bogus"]).is_err());
        assert!(app.read(cx, |a, _| a.asks.is_empty()));
    }

    #[gpui_kit::test]
    fn without_a_calling_tab_checkpoints_are_refused(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-nocaller");
        let (app, _) = open(cx, &repo);
        let unproved = app.command_with_key(cx, None, None, &["checkpoint", "list"]);
        assert!(unproved.try_recv().expect("answered").is_err());
    }

    #[gpui_kit::test]
    fn take_outside_git_is_skipped(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("cozzle-ui-cp-plain-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = test_ui::open_app(cx, &[&dir]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let taken = checkpoint(&app, cx, tab, &["take", "--prompt", "x"]).unwrap();
        assert!(taken["skipped"].is_string());
        assert!(app.read(cx, |a, _| matches!(a.checkpoints.lists.get(&a.workspaces[0].root), Some(Listing::NotRepo))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn changes_open_and_close_under_a_checkpoint(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-changes");
        let (app, tab) = open(cx, &repo);
        let id = take(&app, cx, tab, "edit");
        std::fs::write(repo.work.join("a.txt"), "two\n").unwrap();
        let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
        app.act(cx, |a, _, cx| a.toggle_checkpoint_changes(root.clone(), id.clone(), cx));
        let files = app.read(cx, |a, _| match &a.checkpoints.open {
            Some((_, Some(Ok(files)))) => files.iter().map(|f| f.path.clone()).collect::<Vec<_>>(),
            _ => Vec::new(),
        });
        assert_eq!(files, ["a.txt"]);
        app.act(cx, |a, _, cx| a.toggle_checkpoint_changes(root, id, cx));
        assert!(app.read(cx, |a, _| a.checkpoints.open.is_none()));
    }
    /// The checkpoint counts of the workspace: id -> files changed since.
    fn counts(app: &AppWindow, cx: &mut TestAppContext) -> Vec<Option<usize>> {
        app.read(cx, |a, _| match a.checkpoints.lists.get(&a.workspaces[0].root) {
            Some(Listing::List(list, counts)) => list.iter().map(|c| counts.get(&c.id).copied().flatten()).collect(),
            _ => Vec::new(),
        })
    }

    #[gpui_kit::test]
    fn a_turn_end_recounts_the_changed_files(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-turn");
        let (app, tab) = open(cx, &repo);
        take(&app, cx, tab, "edit");
        assert_eq!(counts(&app, cx), [Some(0)]);
        std::fs::write(repo.work.join("a.txt"), "two\n").unwrap();
        app.act(cx, |a, _, cx| a.checkpoint_turn_ended(tab, cx));
        test_ui::settle(cx, app.window);
        assert_eq!(counts(&app, cx), [Some(1)]);
        let listed = checkpoint(&app, cx, tab, &["list"]).unwrap();
        assert_eq!(listed[0]["files_changed_since"], 1);
        assert_eq!(listed[0]["this_tab"], true);
    }

    #[gpui_kit::test]
    fn a_tab_that_is_gone_takes_nothing(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-gone");
        let (app, _) = open(cx, &repo);
        let (tx, rx) = smol::channel::unbounded();
        app.act(cx, |a, _, cx| a.take_checkpoint(9_999, "x".into(), Some(tx), cx));
        assert!(rx.try_recv().expect("answered").is_err());
        app.act(cx, |a, _, cx| a.take_checkpoint(9_999, "x".into(), None, cx));
        assert!(app.read(cx, |a, _| a.checkpoints.lists.is_empty()));
    }

    #[gpui_kit::test]
    fn a_turn_without_a_checkpoint_is_told_once_per_tab(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-missed");
        let (app, tab) = open(cx, &repo);
        // Git cannot write the checkpoint's ref below a file.
        std::fs::write(repo.work.join(".git/refs/cozzle"), "").expect("writes");
        let told = |cx: &mut TestAppContext| {
            app.read(cx, |a, _| a.alerts.iter().filter(|al| al.failed && al.title == tr("app.checkpoints.missed")).count())
        };
        for _ in 0..2 {
            checkpoint(&app, cx, tab, &["take"]).expect_err("no ref");
            assert_eq!(told(cx), 1);
        }
        app.act(cx, |a, _, _| a.checkpoint_missed(Some(9_999), "a tab that is gone"));
        app.act(cx, |a, _, _| a.checkpoint_missed(None, "no tab"));
        assert_eq!(told(cx), 1);
    }

    #[gpui_kit::test]
    fn one_restore_at_a_time_and_a_failed_one_is_reported(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-busy");
        let (app, tab) = open(cx, &repo);
        let id = take(&app, cx, tab, "edit");
        let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
        let (tx, rx) = smol::channel::unbounded();
        app.act(cx, |a, _, cx| {
            a.checkpoints.busy = true;
            a.restore_checkpoint(root.clone(), id.clone(), tab, Some(tx), cx);
        });
        assert!(rx.try_recv().expect("answered").is_err_and(|e| e.contains("running")));
        app.act(cx, |a, _, cx| {
            a.checkpoints.busy = false;
            a.restore_checkpoint(root.clone(), "missing".into(), tab, None, cx);
        });
        test_ui::settle(cx, app.window);
        let failed = app.read(cx, |a, _| a.alerts.iter().any(|al| al.failed && al.title == tr("app.checkpoints.failed")));
        assert!(failed);
    }

    #[gpui_kit::test]
    fn restoring_past_a_commit_says_so(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-commit");
        let (app, tab) = open(cx, &repo);
        let id = take(&app, cx, tab, "edit");
        repo.commit("a.txt", "committed\n", "second");
        let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
        app.act(cx, |a, _, cx| a.restore_checkpoint(root, id, tab, None, cx));
        test_ui::settle(cx, app.window);
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "one\n");
        let title = app.read(cx, |a, _| a.alerts.first().map(|al| al.title.clone()));
        assert_eq!(title, Some(crate::i18n::tr_args("app.checkpoints.restored_commits", &[("n", &"1")])));
    }

    #[gpui_kit::test]
    fn a_restore_asks_again_when_the_files_changed(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-list");
        let (app, tab) = open(cx, &repo);
        let id = take(&app, cx, tab, "edit");
        std::fs::write(repo.work.join("a.txt"), "two\n").unwrap();
        let rx = app.command_later(cx, Some(tab), &["checkpoint", "restore", &id]);
        test_ui::settle(cx, app.window);
        let allow = |cx: &mut TestAppContext| {
            let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("an ask card");
            app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
            test_ui::settle(cx, app.window);
        };
        std::fs::write(repo.work.join("b.txt"), "new\n").unwrap();
        allow(cx);
        assert!(rx.try_recv().is_err(), "the card did not name b.txt");
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "two\n");
        allow(cx);
        assert!(rx.try_recv().expect("answered").is_ok());
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "one\n");
    }

    /// Git ignores them by now, so the change alone says that they are deleted.
    #[gpui_kit::test]
    fn the_card_names_what_goes_to_the_trash_and_asks_again_for_more(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-unseen");
        // Nothing is restored here. If it were, it must not reach the user's Trash.
        let bin = repo.work.with_file_name("bin");
        std::fs::create_dir(&bin).unwrap();
        crate::file_ops::FAKE_TRASH.set(Some(bin));
        let (app, tab) = open(cx, &repo);
        let at = |name: &str| repo.work.join(name);
        std::fs::create_dir(at("deep")).unwrap();
        for name in ["deep/b.txt", "late.txt", "notes.txt"] {
            std::fs::write(at(name), "early\n").unwrap();
        }
        let id = take(&app, cx, tab, "edit");
        std::fs::write(at(".gitignore"), "deep\nlate.txt\nnotes.txt\n").unwrap();
        std::fs::remove_dir_all(at("deep")).unwrap();
        std::fs::remove_file(at("late.txt")).unwrap();
        // One in the place of a folder, and one in its own.
        for name in ["deep", "notes.txt"] {
            std::fs::write(at(name), "mine\n").unwrap();
        }
        let line = |path: &str, trash: &str| {
            format!("D {path} · {}", crate::i18n::tr_args("app.checkpoints.to_trash", &[("path", &trash)]))
        };
        let card = |cx: &mut TestAppContext| app.read(cx, |a, _| a.asks.last().map(|a| (a.seq, a.ask.detail.clone()))).expect("a card");
        let rx = app.command_later(cx, Some(tab), &["checkpoint", "restore", &id]);
        test_ui::settle(cx, app.window);
        let (seq, detail) = card(cx);
        for named in [line("deep/b.txt", "deep"), line("notes.txt", "notes.txt")] {
            assert!(detail.contains(&named), "{named} in {detail}");
        }
        assert!(detail.contains("D late.txt") && !detail.contains(&line("late.txt", "late.txt")), "{detail}");
        std::fs::write(at("late.txt"), "mine\n").unwrap();
        app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
        test_ui::settle(cx, app.window);
        assert!(rx.try_recv().is_err(), "the answer was not about late.txt");
        let (seq, detail) = card(cx);
        assert!(detail.contains(&line("late.txt", "late.txt")), "{detail}");
        app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Deny, cx));
        test_ui::settle(cx, app.window);
        for name in ["deep", "late.txt", "notes.txt"] {
            assert_eq!(std::fs::read_to_string(at(name)).unwrap(), "mine\n", "{name}");
        }
    }

    #[gpui_kit::test]
    fn a_hook_event_does_not_end_a_restore_question(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-settled");
        let (app, tab) = open(cx, &repo);
        let id = take(&app, cx, tab, "edit");
        std::fs::write(repo.work.join("a.txt"), "keep\n").unwrap();
        let rx = app.command_later(cx, Some(tab), &["checkpoint", "restore", &id]);
        test_ui::settle(cx, app.window);
        test_ui::settle(cx, app.window);
        let detail = app.read(cx, |a, _| a.asks.last().map(|a| a.ask.detail.clone())).expect("a card");
        assert!(detail.contains(&id) && detail.ends_with("M a.txt"), "{detail}");
        let settle = crate::agent_ask::settles(&serde_json::json!({
            "session_id": "cozzle-checkpoint",
            "hook_event_name": "SessionEnd",
        }))
        .expect("a session end settles");
        app.act(cx, |a, _, cx| a.settle_asks(&settle, tab, cx));
        test_ui::settle(cx, app.window);
        assert!(rx.try_recv().is_err(), "a hook event ends no card of cozzle's own");
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "keep\n");
    }

    #[gpui_kit::test]
    fn the_section_draws_confirm_changes_and_earlier_tabs(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("cp-draw");
        let (app, tab) = open(cx, &repo);
        let id = take(&app, cx, tab, "edit");
        // A checkpoint of a tab that is gone is listed under "earlier".
        app.act(cx, |a, _, _| a.workspaces[0].tabs[0].key = "another".into());
        let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
        app.act(cx, |a, _, cx| a.refresh_checkpoints(root.clone(), cx));
        test_ui::settle(cx, app.window);
        let states: [Option<Result<Vec<crate::checkpoints::Change>, String>>; 3] =
            [None, Some(Err("bad".into())), Some(Ok(Vec::new()))];
        for open in states {
            app.act(cx, |a, _, cx| {
                a.checkpoints.confirm = Some(id.clone());
                a.checkpoints.open = Some((id.clone(), open));
                cx.notify();
            });
            test_ui::settle(cx, app.window);
        }
        let rendered = app.act(cx, |a, _, cx| a.render_checkpoints(cx).is_some());
        assert!(rendered, "an earlier tab's checkpoint keeps the section");
        app.act(cx, |a, _, cx| {
            a.checkpoints.folded = true;
            cx.notify();
        });
        test_ui::settle(cx, app.window);
        assert!(app.act(cx, |a, _, cx| a.render_checkpoints(cx).is_some()));
    }
}
