//! 그래프 탭의 충돌 처리 화면: 툴바 아래 진행 띠(동작·단계·수, 이어 가기·건너뛰기·그만두기),
//! 충돌 파일 목록, 파일 하나의 덩어리별 보기. 동작 몸통은 `crate::conflicts`에 있다.

use std::collections::HashMap;
use std::path::Path;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{GraphView, button, icon};
use crate::conflicts::{self, After, Choice, Doc, File, Kind, State, Step};
use crate::git_ops;
use crate::graph;
use crate::i18n::{tr, tr_args};
use crate::theme;

#[derive(Default)]
pub(super) struct Ui {
    pub(super) state: State,
    /// 마지막 동작에서 예전 해결로 푼 파일 수.
    rerere: usize,
    /// 저절로 푼 덩어리 수(파일별). 되돌리면 지운다.
    auto: HashMap<String, usize>,
    /// 덩어리별로 보는 파일.
    pub(super) open: Option<Open>,
    confirm_abort: bool,
    /// 잠금 파일을 다시 만들 명령 안내.
    hint: Option<String>,
}

pub(super) struct Open {
    path: String,
    doc: Option<Result<Doc, String>>,
    /// 구조를 아는 합치기 결과 미리 보기.
    preview: Option<Result<String, String>>,
    /// The file's text when the preview was made.
    seen: String,
    /// `mergiraf`가 PATH에 있는지. 열 때 한 번 본다.
    has_tool: bool,
}

type Task = Box<dyn FnOnce(&Path) -> (Result<String, String>, After) + Send>;

impl GraphView {
    /// 충돌 상태를 뒤에서 다시 읽는다. 열린 파일도 다시 읽는다.
    pub(super) fn reload_conflicts(&mut self, cx: &mut Context<Self>) {
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let state = cx
                .background_spawn(async move { conflicts::load(&root) })
                .await;
            this.update(cx, |this, cx| this.set_conflicts(state, None, cx))
                .ok();
        })
        .detach();
    }

    /// 새 상태와 방금 끝난 동작의 결과를 받는다.
    pub(super) fn set_conflicts(
        &mut self,
        state: State,
        after: Option<After>,
        cx: &mut Context<Self>,
    ) {
        // Counts from an earlier step: its files may hold the user's own edits by now.
        let old = &self.conflict.state;
        if (state.op, state.step, &state.at) != (old.op, old.step, &old.at) {
            self.conflict.auto.clear();
            self.conflict.confirm_abort = false;
            if let Some(open) = &mut self.conflict.open {
                open.preview = None;
            }
        }
        if let Some(after) = after {
            self.conflict.rerere = after.rerere;
            for (path, n) in after.auto {
                *self.conflict.auto.entry(path).or_default() += n;
            }
        }
        if !state.active() {
            self.conflict = Ui::default();
        } else {
            self.conflict.state = state;
        }
        self.load_conflict_doc(cx);
        cx.notify();
    }

    fn load_conflict_doc(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.conflict.open.as_ref().map(|o| o.path.clone()) else {
            return;
        };
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let rel = path.clone();
            let doc = cx
                .background_spawn(async move {
                    let text = conflicts::read(&root, &rel)?;
                    conflicts::parse(&text)
                        .ok_or_else(|| tr("conflicts.error.unreadable").to_owned())
                })
                .await;
            this.update(cx, |this, cx| {
                if let Some(open) = &mut this.conflict.open
                    && open.path == path
                {
                    open.doc = Some(doc);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// 편집기의 링크·목록에서 파일 하나를 덩어리별로 본다. 저장소 밖 경로면 false.
    pub(crate) fn open_conflict(&mut self, file: &Path, cx: &mut Context<Self>) -> bool {
        let root = dunce::canonicalize(&self
            .root)
            .unwrap_or_else(|_| self.root.clone());
        let Ok(rel) = file
            .strip_prefix(&root)
            .or_else(|_| file.strip_prefix(&self.root))
        else {
            return false;
        };
        self.show_conflict(rel.to_string_lossy().replace('\\', "/"), cx);
        true
    }

    fn show_conflict(&mut self, path: String, cx: &mut Context<Self>) {
        self.conflict.open = Some(Open {
            path,
            doc: None,
            preview: None,
            seen: String::new(),
            has_tool: conflicts::mergiraf().is_some(),
        });
        self.load_conflict_doc(cx);
        cx.notify();
    }

    /// 충돌 동작을 뒤에서 돌리고 그래프·상태·충돌을 다시 읽는다.
    fn conflict_task(&mut self, label: String, task: Task, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        if let Err(error) = conflicts::check_local(&self.root) {
            self.conflict.confirm_abort = false;
            self.notice = Some(Err(error));
            return cx.notify();
        }
        self.busy = Some(label.clone());
        self.notice = None;
        self.conflict.confirm_abort = false;
        cx.notify();
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let (result, after, commits, status, state) = cx
                .background_spawn(async move {
                    let (result, after) = task(&root);
                    let state = conflicts::load(&root);
                    (
                        result,
                        after,
                        graph::load(&root),
                        git_ops::status(&root),
                        state,
                    )
                })
                .await;
            this.update(cx, |this, cx| {
                this.busy = None;
                this.status = Some(status);
                if let Ok(commits) = commits
                    && commits != this.graph.commits
                {
                    this.replace_graph(commits, cx);
                }
                this.notice = Some(match result {
                    Ok(_) => Ok(tr_args("graph.done", &[("action", &label)])),
                    Err(error) => Err(error),
                });
                this.set_conflicts(state, Some(after), cx);
            })
            .ok();
        })
        .detach();
    }

    fn file_task(
        &mut self,
        label: &str,
        path: &str,
        f: fn(&Path, &str) -> Result<String, String>,
        cx: &mut Context<Self>,
    ) {
        let rel = path.to_owned();
        self.conflict_task(
            label.to_owned(),
            Box::new(move |root| (f(root, &rel), After::default())),
            cx,
        );
    }

    fn take(&mut self, path: &str, choice: Choice, cx: &mut Context<Self>) {
        let rel = path.to_owned();
        self.conflict_task(
            choice_label(choice).to_owned(),
            Box::new(move |root| (conflicts::take_file(root, &rel, choice), After::default())),
            cx,
        );
    }

    fn take_hunk(&mut self, index: usize, raw: String, choice: Choice, cx: &mut Context<Self>) {
        let Some(rel) = self.conflict.open.as_ref().map(|o| o.path.clone()) else {
            return;
        };
        self.conflict_task(
            choice_label(choice).to_owned(),
            Box::new(move |root| {
                let r =
                    conflicts::apply_hunk(root, &rel, index, &raw, choice).map(|_| String::new());
                (r, After::default())
            }),
            cx,
        );
    }

    fn undo_auto(&mut self, path: &str, cx: &mut Context<Self>) {
        self.conflict.auto.remove(path);
        self.file_task(
            tr("conflicts.file.undo_auto"),
            path,
            conflicts::undo_auto,
            cx,
        );
    }

    fn take_lockfile(&mut self, path: &str, command: &'static str, cx: &mut Context<Self>) {
        let rel = path.to_owned();
        self.conflict_task(
            tr("conflicts.file.lockfile").to_owned(),
            Box::new(move |root| {
                let r = conflicts::take_lockfile(root, &rel)
                    .map(|_| tr_args("conflicts.lockfile.hint", &[("command", &command)]));
                (r, After::default())
            }),
            cx,
        );
        // 다시 만들 명령은 알림 대신 한 줄로 남긴다(성공 알림이 덮지 않게 뒤에서 바꾼다).
        if self.busy.is_some() {
            self.conflict.hint = Some(tr_args("conflicts.lockfile.hint", &[("command", &command)]));
        }
    }

    fn step(&mut self, step: Step, cx: &mut Context<Self>) {
        let Some(op) = self.conflict.state.op else {
            return;
        };
        let label = match step {
            Step::Continue => tr("conflicts.action.continue"),
            Step::Skip => tr("conflicts.action.skip"),
            Step::Abort => tr("conflicts.action.abort"),
        };
        self.conflict_task(
            label.to_owned(),
            Box::new(move |root| conflicts::step(root, op, step)),
            cx,
        );
    }

    /// 열린 파일을 편집기로 연다. `line`은 1부터.
    fn edit_at(
        &self,
        path: &str,
        line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (file, app) = (self.root.join(path), self.app.clone());
        window.defer(cx, move |window, cx| {
            app.update(cx, |app, cx| {
                if let Err(error) = app.open_file(&file, line.map(|l| l as u32), false, window, cx)
                {
                    app.alert_at(None, tr("common.open_file_failed"), error, true);
                }
            })
            .ok();
        });
    }

    fn try_syntax(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.conflict.open else {
            return;
        };
        open.preview = None;
        let (root, rel, path) = (self.root.clone(), open.path.clone(), open.path.clone());
        self.busy = Some(tr("conflicts.syntax.try").into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (seen, merged) = cx
                .background_spawn(async move {
                    let seen = conflicts::read(&root, &rel).unwrap_or_default();
                    (seen, conflicts::syntax_merge(&root, &rel))
                })
                .await;
            this.update(cx, |this, cx| {
                this.busy = None;
                if let Some(open) = this.conflict.open.as_mut().filter(|o| o.path == path) {
                    (open.seen, open.preview) = (seen, Some(merged));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn apply_syntax(&mut self, cx: &mut Context<Self>) {
        let Some(Open {
            path,
            preview: Some(Ok(text)),
            seen,
            ..
        }) = &self.conflict.open
        else {
            return;
        };
        let (rel, text, seen) = (path.clone(), text.clone(), seen.clone());
        if let Some(open) = &mut self.conflict.open {
            open.preview = None;
        }
        self.conflict_task(
            tr("conflicts.syntax.apply").to_owned(),
            Box::new(move |root| {
                let r = conflicts::write_merged(root, &rel, &seen, &text).map(|_| String::new());
                (r, After::default())
            }),
            cx,
        );
    }

    /// 화면 확인용 덤프.
    #[cfg_attr(not(debug_assertions), allow(dead_code))] // debug-build test input and state dumps only
    pub(super) fn conflict_debug(&self) -> serde_json::Value {
        let s = &self.conflict.state;
        serde_json::json!({
            "op": s.op.map(|o| format!("{o:?}")),
            "step": s.step,
            "files": s.files.iter().map(|f| serde_json::json!({
                "path": f.path, "kind": format!("{:?}", f.kind), "hunks": f.hunks,
                "auto": self.conflict.auto.get(&f.path),
            })).collect::<Vec<_>>(),
            "rerere": self.conflict.rerere,
            "open": self.conflict.open.as_ref().map(|o| serde_json::json!({
                "path": o.path,
                "hunks": o.doc.as_ref().and_then(|d| d.as_ref().ok()).map(|d| d.hunks().count()),
            })),
        })
    }

    /// 툴바 아래 충돌 띠와 파일 목록. 진행 중인 동작도 충돌도 없으면 None.
    /// 충돌 띠가 떠 있는지. 떠 있으면 그 띠에 이어 가기·중단이 있다.
    pub(super) fn has_conflict_banner(&self) -> bool {
        self.conflict.state.op.is_some()
    }

    pub(super) fn render_conflicts(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = &self.conflict.state;
        let op = s.op?;
        let idle = self.busy.is_none();
        let mut facts = vec![op.label().to_owned()];
        if let Some((n, m)) = s.step {
            facts.push(tr_args("conflicts.banner.step", &[("n", &n), ("m", &m)]));
        }
        facts.push(if s.files.is_empty() {
            tr("conflicts.banner.none").to_owned()
        } else {
            tr_args("conflicts.banner.files", &[("n", &s.files.len())])
        });
        if self.conflict.rerere > 0 {
            facts.push(tr_args(
                "conflicts.banner.rerere",
                &[("n", &self.conflict.rerere)],
            ));
        }
        let auto: usize = self.conflict.auto.values().sum();
        if auto > 0 {
            facts.push(tr_args("conflicts.banner.auto", &[("n", &auto)]));
        }
        let step_button = |id: &'static str, step: Step, primary: bool, cx: &mut Context<Self>| {
            op.can(step).then(|| {
                let label = match step {
                    Step::Continue => tr("conflicts.action.continue"),
                    Step::Skip => tr("conflicts.action.skip"),
                    Step::Abort => tr("conflicts.action.abort"),
                };
                button(id)
                    .when(primary, |b| b.bg(theme::accent()).text_color(rgb(0xFFFFFF)))
                    .child(label)
                    .when(idle, |b| {
                        b.cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if step == Step::Abort {
                                    this.conflict.confirm_abort = true;
                                    cx.notify();
                                } else {
                                    this.step(step, cx);
                                }
                            }))
                    })
            })
        };
        let bar = div()
            .flex_shrink_0()
            .min_h(px(36.))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(5.))
            .border_t_1()
            .border_color(theme::border())
            .bg(theme::sidebar())
            .text_size(px(12.))
            .child(icon("triangle-alert", 14., theme::modified()))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .child(facts.join(" · ")),
            );
        let bar = if self.conflict.confirm_abort {
            bar.child(
                div()
                    .flex_shrink_0()
                    .text_color(theme::deleted())
                    .child(tr_args("conflicts.confirm.abort", &[("op", &op.label())])),
            )
            .child(
                button("conflict-abort-cancel")
                    .child(tr("common.cancel"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.conflict.confirm_abort = false;
                        cx.notify();
                    })),
            )
            .child(
                button("conflict-abort-go")
                    .bg(theme::deleted())
                    .text_color(rgb(0xFFFFFF))
                    .child(tr("conflicts.action.abort"))
                    .on_click(cx.listener(|this, _, _, cx| this.step(Step::Abort, cx))),
            )
        } else {
            bar.children(step_button(
                "conflict-continue",
                Step::Continue,
                s.files.is_empty(),
                cx,
            ))
            .children(step_button("conflict-skip", Step::Skip, false, cx))
            .children(step_button("conflict-abort", Step::Abort, false, cx))
        };
        let rows = s
            .files
            .iter()
            .enumerate()
            .map(|(i, f)| self.file_row(i, f, cx));
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .child(bar)
                .children(self.conflict.hint.clone().map(|hint| {
                    div()
                        .px(px(34.))
                        .pb(px(4.))
                        .bg(theme::sidebar())
                        .text_size(px(12.))
                        .text_color(theme::text_secondary())
                        .font_family(theme::mono_font())
                        .child(hint)
                }))
                .when(!s.files.is_empty(), |d| {
                    d.child(
                        div()
                            .id("conflict-files")
                            .max_h(px(180.))
                            .overflow_y_scroll()
                            .bg(theme::sidebar())
                            .pb(px(4.))
                            .children(rows),
                    )
                })
                .into_any_element(),
        )
    }

    fn file_row(&self, i: usize, f: &File, cx: &mut Context<Self>) -> AnyElement {
        let idle = self.busy.is_none();
        let path = f.path.clone();
        let act = |id: &'static str,
                   label: &'static str,
                   cx: &mut Context<Self>,
                   run: fn(&mut Self, &str, &mut Window, &mut Context<Self>)| {
            let path = path.clone();
            div()
                .id((id, i))
                .flex_shrink_0()
                .h(px(22.))
                .px(px(7.))
                .flex()
                .items_center()
                .rounded(px(5.))
                .text_size(px(11.))
                .text_color(if idle {
                    theme::text()
                } else {
                    theme::text_muted()
                })
                .bg(theme::segment_track())
                .when(idle, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(theme::segment_on()))
                        .on_click(
                            cx.listener(move |this, _, window, cx| run(this, &path, window, cx)),
                        )
                })
                .child(label)
        };
        let mut actions = Vec::new();
        actions.push(act(
            "cf-open",
            tr("conflicts.file.open"),
            cx,
            |this, p, w, cx| this.edit_at(p, None, w, cx),
        ));
        if f.kind.textual() {
            if f.hunks.is_some_and(|n| n > 0) {
                actions.push(act(
                    "cf-view",
                    tr("conflicts.file.view"),
                    cx,
                    |this, p, _, cx| this.show_conflict(p.to_owned(), cx),
                ));
                actions.push(act(
                    "cf-both",
                    tr("conflicts.take.both"),
                    cx,
                    |this, p, _, cx| this.take(p, Choice::OursThenTheirs, cx),
                ));
            }
            actions.push(act(
                "cf-ours",
                tr("conflicts.take.ours"),
                cx,
                |this, p, _, cx| this.take(p, Choice::Ours, cx),
            ));
            actions.push(act(
                "cf-theirs",
                tr("conflicts.take.theirs"),
                cx,
                |this, p, _, cx| this.take(p, Choice::Theirs, cx),
            ));
            if conflicts::lockfile_command(&f.path).is_some() {
                actions.push(act(
                    "cf-lock",
                    tr("conflicts.file.lockfile"),
                    cx,
                    |this, p, _, cx| {
                        if let Some(command) = conflicts::lockfile_command(p) {
                            this.take_lockfile(p, command, cx)
                        }
                    },
                ));
            }
            if self.conflict.auto.contains_key(&f.path) {
                actions.push(act(
                    "cf-undo",
                    tr("conflicts.file.undo_auto"),
                    cx,
                    |this, p, _, cx| this.undo_auto(p, cx),
                ));
            }
            actions.push(act(
                "cf-mark",
                tr("conflicts.file.mark"),
                cx,
                |this, p, _, cx| {
                    this.file_task(tr("conflicts.file.mark"), p, conflicts::mark_resolved, cx)
                },
            ));
        } else {
            if f.kind != Kind::BothDeleted {
                actions.push(act(
                    "cf-keep",
                    tr("conflicts.file.keep"),
                    cx,
                    |this, p, _, cx| {
                        this.file_task(tr("conflicts.file.keep"), p, conflicts::keep, cx)
                    },
                ));
            }
            actions.push(act(
                "cf-delete",
                tr("conflicts.file.delete"),
                cx,
                |this, p, _, cx| {
                    this.file_task(tr("conflicts.file.delete"), p, conflicts::delete, cx)
                },
            ));
        }
        let mut notes = vec![f.kind.label().to_owned()];
        if let Some(n) = f.hunks.filter(|n| *n > 0) {
            notes.push(tr_args("conflicts.file.hunks", &[("n", &n)]));
        }
        if let Some(n) = self.conflict.auto.get(&f.path) {
            notes.push(tr_args("conflicts.file.auto", &[("n", n)]));
        }
        div()
            .id(("conflict-file", i))
            .h(px(28.))
            .px(px(34.))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .child(
                div()
                    .min_w(px(0.))
                    .flex_shrink(1.)
                    .truncate()
                    .font_family(theme::mono_font())
                    .child(f.path.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_color(theme::text_muted())
                    .child(notes.join(" · ")),
            )
            .children(actions)
            .into_any_element()
    }

    /// 파일 하나의 덩어리별 보기. 그래프 목록 자리에 그린다.
    pub(super) fn render_conflict_file(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.conflict.open.as_ref()?;
        let idle = self.busy.is_none();
        let path = open.path.clone();
        let back = button("conflict-back")
            .cursor_pointer()
            .child(tr("conflicts.view.back"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.conflict.open = None;
                cx.notify();
            }));
        let hunks: Vec<conflicts::Hunk> = match &open.doc {
            Some(Ok(doc)) => doc.hunks().cloned().collect(),
            _ => Vec::new(),
        };
        let done = matches!(&open.doc, Some(Ok(_))) && hunks.is_empty();
        let has_tool = open.has_tool;
        let head = div()
            .flex_shrink_0()
            .h(px(40.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .border_t_1()
            .border_color(theme::border())
            .text_size(px(12.))
            .child(back)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .font_family(theme::mono_font())
                    .child(path.clone()),
            )
            .when(!hunks.is_empty(), |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .text_color(theme::text_muted())
                        .child(tr_args("conflicts.file.hunks", &[("n", &hunks.len())])),
                )
            })
            .when(!done && has_tool, |d| {
                d.child(
                    button("conflict-syntax")
                        .child(tr("conflicts.syntax.try"))
                        .when(idle, |b| {
                            b.cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.try_syntax(cx)))
                        }),
                )
            })
            .when(!done && !has_tool, |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .text_color(theme::text_muted())
                        .child(tr("conflicts.syntax.missing")),
                )
            })
            .when(done, |d| {
                let path = path.clone();
                d.child(
                    div()
                        .flex_shrink_0()
                        .text_color(theme::added())
                        .child(tr("conflicts.view.done")),
                )
                .child(
                    button("conflict-mark")
                        .bg(theme::accent())
                        .text_color(rgb(0xFFFFFF))
                        .child(tr("conflicts.file.mark"))
                        .when(idle, |b| {
                            b.cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.conflict.open = None;
                                    this.file_task(
                                        tr("conflicts.file.mark"),
                                        &path,
                                        conflicts::mark_resolved,
                                        cx,
                                    )
                                }))
                        }),
                )
            });
        let body = div()
            .id("conflict-hunks")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .px(px(12.))
            .pb(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.));
        let body = match (&open.preview, &open.doc) {
            (Some(Ok(text)), _) => body.child(
                section(
                    tr("conflicts.syntax.preview"),
                    text.clone(),
                    theme::accent(),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .pt(px(6.))
                        .child(
                            button("conflict-syntax-apply")
                                .cursor_pointer()
                                .child(tr("conflicts.syntax.apply"))
                                .on_click(cx.listener(|this, _, _, cx| this.apply_syntax(cx))),
                        )
                        .child(
                            button("conflict-syntax-cancel")
                                .cursor_pointer()
                                .child(tr("common.cancel"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(open) = &mut this.conflict.open {
                                        open.preview = None;
                                    }
                                    cx.notify();
                                })),
                        ),
                ),
            ),
            (_, None) => body.child(
                div()
                    .pt(px(12.))
                    .text_color(theme::text_muted())
                    .child(tr("conflicts.view.loading")),
            ),
            (_, Some(Err(error))) => body.child(
                div()
                    .pt(px(12.))
                    .text_color(theme::deleted())
                    .child(error.clone()),
            ),
            (preview, Some(Ok(_))) => body
                .children(preview.as_ref().and_then(|p| p.as_ref().err()).map(|e| {
                    div()
                        .pt(px(8.))
                        .text_size(px(12.))
                        .text_color(theme::deleted())
                        .child(e.clone())
                }))
                .children(
                    hunks
                        .into_iter()
                        .enumerate()
                        .map(|(i, h)| self.hunk_card(i, h, cx)),
                ),
        };
        Some(
            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .child(head)
                .child(body)
                .into_any_element(),
        )
    }

    fn hunk_card(&self, i: usize, h: conflicts::Hunk, cx: &mut Context<Self>) -> AnyElement {
        let idle = self.busy.is_none();
        let path = self
            .conflict
            .open
            .as_ref()
            .map(|o| o.path.clone())
            .unwrap_or_default();
        let line = h.line;
        let pick = |id: &'static str,
                    label: &'static str,
                    choice: Option<Choice>,
                    cx: &mut Context<Self>| {
            let (raw, path) = (h.raw.clone(), path.clone());
            div()
                .id((id, i))
                .h(px(22.))
                .px(px(7.))
                .flex()
                .items_center()
                .rounded(px(5.))
                .text_size(px(11.))
                .bg(theme::segment_track())
                .when(idle, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(theme::segment_on()))
                        .on_click(cx.listener(move |this, _, window, cx| match choice {
                            Some(c) => this.take_hunk(i, raw.clone(), c, cx),
                            None => this.edit_at(&path, Some(line), window, cx),
                        }))
                })
                .child(label)
        };
        let label = |name: &str, tag: &str| {
            if tag.is_empty() {
                name.to_owned()
            } else {
                format!("{name} · {tag}")
            }
        };
        div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(6.))
            .pt(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .text_color(theme::text_secondary())
                            .child(tr_args("conflicts.view.line", &[("n", &line)])),
                    )
                    .child(pick(
                        "ch-ours",
                        tr("conflicts.take.ours"),
                        Some(Choice::Ours),
                        cx,
                    ))
                    .child(pick(
                        "ch-theirs",
                        tr("conflicts.take.theirs"),
                        Some(Choice::Theirs),
                        cx,
                    ))
                    .child(pick(
                        "ch-both",
                        tr("conflicts.take.both"),
                        Some(Choice::OursThenTheirs),
                        cx,
                    ))
                    .child(pick(
                        "ch-both2",
                        tr("conflicts.take.both_theirs"),
                        Some(Choice::TheirsThenOurs),
                        cx,
                    ))
                    .child(pick("ch-edit", tr("conflicts.view.edit"), None, cx)),
            )
            .child(section(
                label(tr("conflicts.view.current"), &h.ours_label),
                h.ours.clone(),
                theme::added(),
            ))
            .children(
                h.base
                    .clone()
                    .map(|b| section(tr("conflicts.view.base").to_owned(), b, theme::text_muted())),
            )
            .child(section(
                label(tr("conflicts.view.incoming"), &h.theirs_label),
                h.theirs.clone(),
                theme::accent(),
            ))
            .into_any_element()
    }
}

/// 이름과 글 한 덩어리. 왼쪽 띠 색으로 어느 쪽인지 가린다.
fn section(title: impl Into<SharedString>, text: String, color: Rgba) -> Div {
    let text = text.trim_end_matches(['\n', '\r']).replace("\r\n", "\n");
    div()
        .flex()
        .flex_col()
        .border_l(px(2.))
        .border_color(color)
        .pl(px(8.))
        .child(
            div()
                .text_size(px(11.))
                .text_color(theme::text_muted())
                .child(title.into()),
        )
        .child(
            div()
                .font_family(theme::mono_font())
                .text_size(px(12.))
                .whitespace_normal()
                .children(
                    text.lines()
                        .map(|l| div().min_h(px(16.)).child(l.to_owned()))
                        .collect::<Vec<_>>(),
                ),
        )
}

fn choice_label(choice: Choice) -> &'static str {
    match choice {
        Choice::Ours => tr("conflicts.take.ours"),
        Choice::Theirs => tr("conflicts.take.theirs"),
        Choice::OursThenTheirs => tr("conflicts.take.both"),
        Choice::TheirsThenOurs => tr("conflicts.take.both_theirs"),
    }
}

/// Conflicts in a graph tab over a temporary repository stopped in a merge.
#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;
    use serde_json::Value;

    use super::super::ui_tests::{open_graph, state, two_commits};
    use crate::app::test_ui;
    use crate::conflicts::{self, Choice, Step};
    use crate::i18n::tr;

    #[gpui_kit::test]
    fn merge_conflict_is_resolved_by_taking_a_side_then_marking_it(cx: &mut TestAppContext) {
        let repo = two_commits("graph-conflict");
        repo.git(&["switch", "-q", "-c", "side"]);
        repo.commit("a.txt", "side\n", "side change");
        repo.git(&["switch", "-q", "main"]);
        repo.commit("a.txt", "main\n", "main change");
        repo.git_may_fail(&["merge", "-q", "--no-edit", "side"]);
        let w = open_graph(cx, &repo);
        let c = state(cx, &w)["conflicts"].clone();
        assert_eq!(c["op"], "Merge");
        assert_eq!(c["files"][0]["path"], "a.txt");
        let (window, view) = (w.0, w.1.clone());
        let file = repo.work.join("a.txt");
        assert!(test_ui::act(cx, window, &view, |v, _, cx| v.open_conflict(&file, cx)));
        assert_eq!(state(cx, &w)["conflicts"]["open"]["hunks"], 1);
        test_ui::act(cx, window, &view, |v, _, cx| {
            v.take("a.txt", Choice::Theirs, cx)
        });
        // Taking a side removes the markers; the file stays listed until it is marked resolved.
        let s = state(cx, &w);
        assert_eq!(s["conflicts"]["files"][0]["hunks"], 0, "{}", s["notice"]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "side\n");
        test_ui::act(cx, window, &view, |v, _, cx| {
            v.file_task(
                tr("conflicts.file.mark"),
                "a.txt",
                conflicts::mark_resolved,
                cx,
            )
        });
        let s = state(cx, &w);
        assert_eq!(
            s["conflicts"]["files"],
            serde_json::json!([]),
            "{}",
            s["notice"]
        );
        test_ui::act(cx, window, &view, |v, _, cx| v.step(Step::Abort, cx));
        assert_eq!(state(cx, &w)["conflicts"]["op"], Value::Null);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "main\n");
    }

    #[gpui_kit::test]
    fn a_file_outside_the_repository_is_not_opened_as_a_conflict(cx: &mut TestAppContext) {
        let repo = two_commits("graph-outside");
        let w = open_graph(cx, &repo);
        let (window, view) = (w.0, w.1.clone());
        let outside = std::env::temp_dir().join("elsewhere.txt");
        assert!(!test_ui::act(cx, window, &view, |v, _, cx| v.open_conflict(&outside, cx)));
        assert_eq!(state(cx, &w)["conflicts"]["open"], Value::Null);
    }

    type Win = super::super::ui_tests::Win;

    fn dump(cx: &mut TestAppContext, w: &Win) -> Value {
        state(cx, w)["conflicts"].clone()
    }

    fn with_view<R>(cx: &mut TestAppContext, w: &Win, f: impl FnOnce(&mut super::GraphView, &mut gpui_kit::Window, &mut gpui_kit::Context<super::GraphView>) -> R) -> R {
        let (window, view) = (w.0, w.1.clone());
        test_ui::act(cx, window, &view, f)
    }

    /// `main` and `side` changed the same line of `file`; the merge of `side` stopped on it.
    fn stopped_merge(name: &str, file: &str) -> test_ui::Repo {
        let repo = two_commits(name);
        repo.commit(file, "base\n", "add file");
        repo.git(&["switch", "-q", "-c", "side"]);
        repo.commit(file, "side\n", "side change");
        repo.git(&["switch", "-q", "main"]);
        repo.commit(file, "main\n", "main change");
        repo.git_may_fail(&["merge", "-q", "--no-edit", "side"]);
        repo
    }

    #[gpui_kit::test]
    fn one_hunk_takes_a_side_and_a_stale_hunk_is_refused(cx: &mut TestAppContext) {
        let repo = stopped_merge("graph-hunk", "h.txt");
        let w = open_graph(cx, &repo);
        let file = repo.work.join("h.txt");
        assert!(with_view(cx, &w, |v, _, cx| v.open_conflict(&file, cx)));
        // A hunk the view saw before the file changed is not applied.
        with_view(cx, &w, |v, _, cx| v.take_hunk(0, "stale".into(), Choice::Ours, cx));
        assert!(state(cx, &w)["notice"]["error"].is_string());
        let raw = cx.update(|cx| {
            let v = w.1.read(cx);
            let doc = v.conflict.open.as_ref().and_then(|o| o.doc.clone()).expect("read").expect("parsed");
            doc.hunks().next().expect("a hunk").raw.clone()
        });
        with_view(cx, &w, |v, _, cx| v.take_hunk(0, raw, Choice::TheirsThenOurs, cx));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "side\nmain\n");
        // The open file is read again: no hunks left, so the view offers to mark it resolved.
        assert_eq!(dump(cx, &w)["open"]["hunks"], 0);
        repo.git_may_fail(&["merge", "--abort"]);
    }

    #[gpui_kit::test]
    fn both_sides_and_ours_rewrite_the_whole_file(cx: &mut TestAppContext) {
        let repo = stopped_merge("graph-both", "b.txt");
        let w = open_graph(cx, &repo);
        with_view(cx, &w, |v, _, cx| v.take("b.txt", Choice::OursThenTheirs, cx));
        assert_eq!(std::fs::read_to_string(repo.work.join("b.txt")).unwrap(), "main\nside\n");
        let s = state(cx, &w);
        assert_eq!(s["notice"]["ok"], crate::i18n::tr_args("graph.done", &[("action", &tr("conflicts.take.both"))]));
        repo.git_may_fail(&["merge", "--abort"]);
    }

    #[gpui_kit::test]
    fn a_lockfile_takes_the_incoming_version_and_shows_how_to_rebuild_it(cx: &mut TestAppContext) {
        let repo = stopped_merge("graph-lock", "Cargo.lock");
        let w = open_graph(cx, &repo);
        let command = conflicts::lockfile_command("Cargo.lock").expect("a known lockfile");
        with_view(cx, &w, |v, _, cx| v.take_lockfile("Cargo.lock", command, cx));
        assert_eq!(std::fs::read_to_string(repo.work.join("Cargo.lock")).unwrap(), "side\n");
        let hint = cx.update(|cx| w.1.read(cx).conflict.hint.clone());
        assert!(hint.is_some_and(|h| h.contains(command)));
        repo.git_may_fail(&["merge", "--abort"]);
    }

    #[gpui_kit::test]
    fn what_merges_is_refused_on_a_server_with_a_notice(cx: &mut TestAppContext) {
        use crate::git_ops::{Op, PullMode};
        let repo = two_commits("graph-server");
        let w = open_graph(cx, &repo);
        let target = crate::remote::Target::parse("me@server.invalid:/srv/app").expect("a target");
        let root = target.root().expect("a runtime folder");
        for op in [Op::Merge("side".into()), Op::Rebase("side".into()), Op::Pull(PullMode::Merge), Op::Pop] {
            let root = root.clone();
            with_view(cx, &w, move |v, _, cx| {
                // Only while the action starts: the view would ask the server for its commits.
                let own = std::mem::replace(&mut v.root, root);
                let ((), programs) = crate::background::programs_of(|| v.run_op(op.clone(), "an action".into(), cx));
                v.root = own;
                assert!(programs.is_empty() && v.busy.is_none(), "{op:?}: {programs:?}");
                assert_eq!(v.notice.take(), Some(Err(tr("remote.unsupported").to_owned())), "{op:?}");
            });
        }
        type Press = fn(&mut super::GraphView, &mut gpui_kit::Context<super::GraphView>);
        let buttons: [(&str, Press); 3] = [
            ("take a side", |v, cx| v.take("a.txt", Choice::Ours, cx)),
            ("take the lockfile", |v, cx| v.take_lockfile("Cargo.lock", "cargo update", cx)),
            ("undo", |v, cx| v.undo_auto("a.txt", cx)),
        ];
        for (name, press) in buttons {
            let root = root.clone();
            with_view(cx, &w, move |v, _, cx| {
                let own = std::mem::replace(&mut v.root, root);
                let ((), programs) = crate::background::programs_of(|| press(v, cx));
                v.root = own;
                assert!(programs.is_empty() && v.busy.is_none() && v.conflict.hint.is_none(), "{name}: {programs:?}");
                assert_eq!(v.notice.take(), Some(Err(tr("remote.unsupported").to_owned())), "{name}");
            });
        }
    }

    /// Adjacent lines changed on each side: git stops, the app solves it, and undo brings the markers back.
    #[gpui_kit::test]
    fn sure_hunks_are_solved_after_a_merge_and_can_be_undone(cx: &mut TestAppContext) {
        let repo = two_commits("graph-auto");
        repo.commit("n.txt", "1\n2\n3\n", "numbers");
        repo.git(&["switch", "-q", "-c", "side"]);
        repo.commit("n.txt", "1\n2\n3x\n", "3x");
        repo.git(&["switch", "-q", "main"]);
        repo.commit("n.txt", "1\n2x\n3\n", "2x");
        let w = open_graph(cx, &repo);
        with_view(cx, &w, |v, _, cx| v.run_op(crate::git_ops::Op::Merge("side".into()), "merge".into(), cx));
        let c = dump(cx, &w);
        assert_eq!(c["op"], "Merge");
        assert_eq!(c["files"][0]["auto"], 1, "{c}");
        assert_eq!(std::fs::read_to_string(repo.work.join("n.txt")).unwrap(), "1\n2x\n3x\n");
        with_view(cx, &w, |v, _, cx| v.undo_auto("n.txt", cx));
        let c = dump(cx, &w);
        assert_eq!(c["files"][0]["hunks"], 1);
        assert_eq!(c["files"][0]["auto"], Value::Null);
        with_view(cx, &w, |v, _, cx| v.step(Step::Abort, cx));
        assert_eq!(dump(cx, &w)["op"], Value::Null);
    }

    #[gpui_kit::test]
    fn a_stopped_rebase_shows_its_step_and_skips_the_commit(cx: &mut TestAppContext) {
        let repo = stopped_merge("graph-rebase", "r.txt");
        repo.git_may_fail(&["merge", "--abort"]);
        repo.git(&["switch", "-q", "side"]);
        repo.git_may_fail(&["rebase", "main"]);
        let w = open_graph(cx, &repo);
        let c = dump(cx, &w);
        assert_eq!(c["op"], "Rebase");
        assert_eq!(c["step"], serde_json::json!([1, 1]));
        with_view(cx, &w, |v, _, cx| v.step(Step::Skip, cx));
        assert_eq!(dump(cx, &w)["op"], Value::Null);
        assert_eq!(repo.git(&["rev-parse", "HEAD"]), repo.git(&["rev-parse", "main"]));
    }

    #[gpui_kit::test]
    fn a_file_deleted_on_one_side_is_kept_or_deleted(cx: &mut TestAppContext) {
        let repo = stopped_merge("graph-deleted", "d.txt");
        repo.git_may_fail(&["merge", "--abort"]);
        repo.git(&["rm", "-q", "d.txt"]);
        repo.git(&["commit", "-q", "-m", "drop d"]);
        repo.git_may_fail(&["merge", "-q", "--no-edit", "side"]);
        let w = open_graph(cx, &repo);
        assert_eq!(dump(cx, &w)["files"][0]["kind"], "DeletedByUs");
        with_view(cx, &w, |v, _, cx| v.file_task(tr("conflicts.file.keep"), "d.txt", conflicts::keep, cx));
        assert_eq!(dump(cx, &w)["files"], serde_json::json!([]));
        assert_eq!(std::fs::read_to_string(repo.work.join("d.txt")).unwrap(), "side\n");
        repo.git_may_fail(&["merge", "--abort"]);
    }

    #[gpui_kit::test]
    fn a_second_action_waits_for_the_first(cx: &mut TestAppContext) {
        let repo = stopped_merge("graph-busy", "w.txt");
        let w = open_graph(cx, &repo);
        with_view(cx, &w, |v, _, cx| {
            v.busy = Some("running".into());
            v.take("w.txt", Choice::Ours, cx);
        });
        assert!(std::fs::read_to_string(repo.work.join("w.txt")).unwrap().contains("<<<<<<<"));
        repo.git_may_fail(&["merge", "--abort"]);
    }

    #[gpui_kit::test]
    fn the_banner_and_file_view_draw_every_state(cx: &mut TestAppContext) {
        let repo = stopped_merge("graph-draw", "v.txt");
        let w = open_graph(cx, &repo);
        let file = repo.work.join("v.txt");
        // Each change is drawn by the next frame `act` makes; the dump checks what changed.
        with_view(cx, &w, |v, _, cx| {
            v.conflict.rerere = 2;
            v.conflict.auto.insert("v.txt".into(), 1);
            v.conflict.hint = Some("cargo update".into());
            v.open_conflict(&file, cx)
        });
        assert_eq!(dump(cx, &w)["rerere"], 2);
        with_view(cx, &w, |v, _, cx| {
            v.conflict.confirm_abort = true;
            cx.notify();
        });
        // A preview that failed sits above the hunks; one that worked replaces them.
        with_view(cx, &w, |v, _, cx| {
            v.conflict.open.as_mut().expect("open").preview = Some(Err("no".into()));
            cx.notify();
        });
        with_view(cx, &w, |v, _, cx| {
            let open = v.conflict.open.as_mut().expect("open");
            open.preview = Some(Ok("merged\n".into()));
            open.has_tool = true;
            v.busy = Some("busy".into());
            cx.notify();
        });
        with_view(cx, &w, |v, _, cx| {
            v.busy = None;
            v.conflict.open.as_mut().expect("open").doc = Some(Err("unreadable".into()));
            v.conflict.open.as_mut().expect("open").preview = None;
            cx.notify();
        });
        with_view(cx, &w, |v, _, cx| {
            v.conflict.open.as_mut().expect("open").doc = None;
            cx.notify();
        });
        assert_eq!(dump(cx, &w)["open"]["path"], "v.txt");
        repo.git_may_fail(&["merge", "--abort"]);
    }

    #[gpui_kit::test]
    fn a_previewed_syntax_merge_is_written_and_its_absence_is_reported(cx: &mut TestAppContext) {
        let repo = stopped_merge("graph-syntax", "s.txt");
        let w = open_graph(cx, &repo);
        let file = repo.work.join("s.txt");
        with_view(cx, &w, |v, _, cx| v.open_conflict(&file, cx));
        // Nothing to apply before a preview worked.
        with_view(cx, &w, |v, _, cx| v.apply_syntax(cx));
        assert!(std::fs::read_to_string(&file).unwrap().contains("<<<<<<<"));
        with_view(cx, &w, |v, _, cx| {
            let open = v.conflict.open.as_mut().expect("open");
            (open.preview, open.seen) = (Some(Ok("merged\n".into())), "an earlier text\n".into());
            v.apply_syntax(cx);
        });
        assert!(std::fs::read_to_string(&file).unwrap().contains("<<<<<<<"), "the file changed since the preview");
        with_view(cx, &w, |v, _, cx| {
            let open = v.conflict.open.as_mut().expect("open");
            (open.preview, open.seen) = (Some(Ok("merged\n".into())), std::fs::read_to_string(&file).unwrap());
            v.apply_syntax(cx);
        });
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "merged\n");
        assert!(cx.update(|cx| w.1.read(cx).conflict.open.as_ref().is_some_and(|o| o.preview.is_none())));
        repo.git_may_fail(&["merge", "--abort"]);
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn trying_a_syntax_merge_previews_what_the_tool_wrote(cx: &mut TestAppContext) {
        let repo = stopped_merge("graph-syntax-try", "t.txt");
        let tool = fake_mergiraf(&repo, "echo merged > \"$6\"");
        conflicts::FAKE_MERGIRAF.with(|f| *f.borrow_mut() = Some(tool));
        let w = open_graph(cx, &repo);
        let file = repo.work.join("t.txt");
        with_view(cx, &w, |v, _, cx| v.open_conflict(&file, cx));
        with_view(cx, &w, |v, _, cx| v.try_syntax(cx));
        let preview = cx.update(|cx| w.1.read(cx).conflict.open.as_ref().and_then(|o| o.preview.clone()));
        conflicts::FAKE_MERGIRAF.with(|f| *f.borrow_mut() = None);
        assert_eq!(preview, Some(Ok("merged\n".to_owned())));
        assert!(std::fs::read_to_string(&file).unwrap().contains("<<<<<<<"), "a preview writes nothing");
        repo.git_may_fail(&["merge", "--abort"]);
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_preview_stays_with_the_file_it_was_made_for(cx: &mut TestAppContext) {
        let repo = stopped_merge("graph-syntax-moved", "t.txt");
        let tool = fake_mergiraf(&repo, "echo merged > \"$6\"");
        conflicts::FAKE_MERGIRAF.with(|f| *f.borrow_mut() = Some(tool));
        let w = open_graph(cx, &repo);
        let (file, other) = (repo.work.join("t.txt"), repo.work.join("a.txt"));
        with_view(cx, &w, |v, _, cx| v.open_conflict(&file, cx));
        let preview = with_view(cx, &w, |v, _, cx| {
            v.try_syntax(cx);
            // The user opens another file before the tool answers.
            let open = v.conflict.open.as_mut().unwrap();
            open.path = other.file_name().unwrap().to_string_lossy().into_owned();
            open.preview.clone()
        });
        assert_eq!(preview, None);
        let preview = cx.update(|cx| w.1.read(cx).conflict.open.as_ref().and_then(|o| o.preview.clone()));
        conflicts::FAKE_MERGIRAF.with(|f| *f.borrow_mut() = None);
        assert_eq!(preview, None);
        repo.git_may_fail(&["merge", "--abort"]);
    }

    #[gpui_kit::test]
    fn solved_hunk_counts_end_with_their_rebase_step(cx: &mut TestAppContext) {
        let repo = two_commits("graph-auto-step");
        let w = open_graph(cx, &repo);
        let at = |step| conflicts::State {
            op: Some(conflicts::Operation::Rebase),
            step: Some((step, 3)),
            ..Default::default()
        };
        let solved = || conflicts::After { rerere: 0, auto: vec![("n.txt".into(), 1)] };
        with_view(cx, &w, |v, _, cx| {
            v.set_conflicts(at(1), Some(solved()), cx);
            v.set_conflicts(at(1), None, cx);
            assert_eq!(v.conflict.auto.get("n.txt"), Some(&1));
            v.set_conflicts(at(2), None, cx);
            assert!(v.conflict.auto.is_empty(), "Undo would restore a file edited since");
            // Picks have no number, only their commit.
            let pick = |at: &str| conflicts::State {
                op: Some(conflicts::Operation::CherryPick),
                at: Some(at.into()),
                ..Default::default()
            };
            v.set_conflicts(pick("a"), Some(solved()), cx);
            v.conflict.confirm_abort = true;
            assert_eq!(v.conflict.auto.get("n.txt"), Some(&1));
            v.set_conflicts(pick("b"), None, cx);
            assert!(v.conflict.auto.is_empty() && !v.conflict.confirm_abort);
        });
    }

    /// A stand-in `mergiraf` that runs `script` with git's arguments (`merge base ours theirs -o out -p path`).
    #[cfg(unix)]
    fn fake_mergiraf(repo: &test_ui::Repo, script: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt as _;
        let path = repo.work.join(".git").join("fake-mergiraf");
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[gpui_kit::test]
    fn edit_opens_the_conflicted_file_in_an_editor_tab(cx: &mut TestAppContext) {
        let repo = stopped_merge("graph-edit", "e.txt");
        let (app, w) = super::super::ui_tests::in_app(cx, &repo);
        with_view(cx, &w, |v, window, cx| v.edit_at("e.txt", Some(3), window, cx));
        test_ui::settle(cx, app.window);
        let opened = app.read(cx, |a, _| {
            a.workspaces[0].tabs.iter().any(|t| t.file.as_ref().is_some_and(|p| p.ends_with("e.txt")))
        });
        assert!(opened);
        repo.git_may_fail(&["merge", "--abort"]);
    }
}
