//! 우측 검색 패널: 검색·바꾸기 칸, 대소문자·낱말·정규식 단추, 포함·제외 칸, 파일별로 묶은 결과.
//! 찾기·바꾸기 자체는 `crate::search`가 뒤에서 한다. 입력이 멈추고 잠깐 뒤에 찾고,
//! 새로 찾기 시작하면 앞의 검색은 세대 번호가 바뀌어 스스로 멈춘다.

use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui_kit::component::input::{Input, InputEvent, InputState, RopeExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{CozzleApp, copy_entry, display_path, icon, item, path_entries, separator, tip};
use crate::i18n::{tr, tr_args};
use crate::icons;
use crate::search::{self, Found, Options, Query, Target};
use crate::theme;

/// 입력이 이만큼 멈추면 찾는다.
const DEBOUNCE: Duration = Duration::from_millis(300);
const ROW: f32 = 22.;

pub(super) struct SearchUi {
    pub(super) query: Entity<InputState>,
    replace: Entity<InputState>,
    include: Entity<InputState>,
    exclude: Entity<InputState>,
    case: bool,
    word: bool,
    regex: bool,
    /// .gitignore로 무시된 파일도 찾는다.
    ignored: bool,
    show_replace: bool,
    show_filters: bool,
    /// 최근 검색의 세대. 뒤에서 도는 검색은 이 값이 바뀌면 멈춘다.
    generation: Arc<AtomicU64>,
    running: bool,
    /// 마지막으로 끝난 검색. 검색어·glob 오류면 `Err`.
    result: Option<Result<Done, String>>,
    /// 접은 파일(결과 안 번호).
    collapsed: HashSet<usize>,
    /// 고른 맞은 곳(파일, 그 안 번호).
    selected: Option<(usize, usize)>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
}

struct Done {
    root: PathBuf,
    options: Options,
    found: Found,
}

#[derive(Clone, Copy)]
enum Row {
    File(usize),
    Hit(usize, usize),
}

impl SearchUi {
    pub(super) fn new(window: &mut Window, cx: &mut Context<CozzleApp>) -> Self {
        let input = |key: &'static str, window: &mut Window, cx: &mut Context<CozzleApp>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(tr(key)))
        };
        let query = input("app.search.placeholder", window, cx);
        let replace = input("app.search.replace_placeholder", window, cx);
        let include = input("app.search.include", window, cx);
        let exclude = input("app.search.exclude", window, cx);
        for field in [&query, &include, &exclude] {
            cx.subscribe(field, |this, _, event: &InputEvent, cx| match event {
                InputEvent::Change => this.schedule_search(cx),
                InputEvent::PressEnter { .. } => this.run_search(cx),
                _ => {}
            })
            .detach();
        }
        // 바꿀 글은 결과 줄의 미리보기만 바꾼다.
        cx.subscribe(&replace, |_, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        })
        .detach();
        Self {
            query,
            replace,
            include,
            exclude,
            case: false,
            word: false,
            regex: false,
            ignored: false,
            show_replace: false,
            show_filters: false,
            generation: Arc::new(AtomicU64::new(0)),
            running: false,
            result: None,
            collapsed: HashSet::new(),
            selected: None,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
        }
    }

    fn options(&self, cx: &App) -> Options {
        Options {
            query: Query {
                text: self.query.read(cx).value().to_string(),
                case: self.case,
                word: self.word,
                regex: self.regex,
            },
            include: self.include.read(cx).value().to_string(),
            exclude: self.exclude.read(cx).value().to_string(),
            ignored: self.ignored,
        }
    }

    fn found(&self) -> Option<&Done> {
        self.result.as_ref().and_then(|r| r.as_ref().ok())
    }

    fn rows(&self) -> Vec<Row> {
        let Some(done) = self.found() else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for (f, file) in done.found.files.iter().enumerate() {
            rows.push(Row::File(f));
            if !self.collapsed.contains(&f) {
                rows.extend((0..file.hits.len()).map(|h| Row::Hit(f, h)));
            }
        }
        rows
    }
}

/// 맞은 곳 목록에서 `step`만큼 옮긴 자리. 끝에서는 처음으로 돈다.
fn step_hit(files: &[usize], at: Option<(usize, usize)>, step: isize) -> Option<(usize, usize)> {
    let total: usize = files.iter().sum();
    if total == 0 {
        return None;
    }
    let flat = |(f, h): (usize, usize)| files[..f].iter().sum::<usize>() + h;
    let next = match at {
        Some(at) => (flat(at) as isize + step).rem_euclid(total as isize) as usize,
        None if step >= 0 => 0,
        None => total - 1,
    };
    let mut left = next;
    for (f, &count) in files.iter().enumerate() {
        if left < count {
            return Some((f, left));
        }
        left -= count;
    }
    None
}

impl CozzleApp {
    /// 입력이 멈추면 찾는다. 그 사이 다시 입력하면 세대가 바뀌어 앞의 예약은 버린다.
    fn schedule_search(&mut self, cx: &mut Context<Self>) {
        let generation = self.search.generation.fetch_add(1, Ordering::SeqCst) + 1;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            this.update(cx, |this, cx| {
                if this.search.generation.load(Ordering::SeqCst) == generation {
                    this.start_search(generation, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// 바로 찾는다(Enter, 단추를 바꿨을 때, 바꾼 뒤).
    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {
        let generation = self.search.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.start_search(generation, cx);
    }

    /// Searches again when the last search failed, such as while the saved logins were locked.
    pub(super) fn retry_search(&mut self, cx: &mut Context<Self>) {
        if matches!(self.search.result, Some(Err(_))) {
            self.run_search(cx);
        }
    }

    fn start_search(&mut self, generation: u64, cx: &mut Context<Self>) {
        let options = self.search.options(cx);
        if options.query.text.is_empty() || self.workspaces.is_empty() {
            self.search.running = false;
            self.search.result = None;
            self.search.selected = None;
            cx.notify();
            return;
        }
        let root = self.workspaces[self.active_workspace].root.clone();
        let current = self.search.generation.clone();
        self.search.running = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (root, options, found) = cx
                .background_spawn(async move {
                    let found = search::search(&root, &options, || {
                        current.load(Ordering::SeqCst) != generation
                    });
                    (root, options, found)
                })
                .await;
            this.update(cx, |this, cx| {
                let ui = &mut this.search;
                if ui.generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                ui.running = false;
                ui.selected = None;
                ui.collapsed.clear();
                ui.result = Some(found.map(|found| Done {
                    root,
                    options,
                    found,
                }));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 파일 목록의 "폴더에서 찾기": 포함 칸을 그 폴더로 채우고 검색 칸으로 간다.
    pub(super) fn find_in_folder(
        &mut self,
        dir: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = &self.workspaces[self.active_workspace].root;
        let rel = dir
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let value = if rel.is_empty() {
            String::new()
        } else {
            format!("{rel}/")
        };
        self.search.show_filters = true;
        self.search
            .include
            .update(cx, |s, cx| s.set_value(value, window, cx));
        self.jump_panel(super::Panel::Search, cx);
        let focus = self.search.query.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        self.run_search(cx);
    }

    /// F4·⇧F4: 다음·이전 맞은 곳을 연다.
    pub(super) fn step_search(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(done) = self.search.found() else {
            return;
        };
        let counts: Vec<usize> = done.found.files.iter().map(|f| f.hits.len()).collect();
        let Some((f, h)) = step_hit(&counts, self.search.selected, step) else {
            return;
        };
        self.search.collapsed.remove(&f);
        self.open_search_hit(f, h, false, window, cx);
    }

    /// 맞은 곳을 열고 그 글자를 고른다.
    fn open_search_hit(
        &mut self,
        f: usize,
        h: usize,
        preview: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(done) = self.search.found() else {
            return;
        };
        let (Some(file), Some(hit)) = (
            done.found.files.get(f),
            done.found.files.get(f).and_then(|file| file.hits.get(h)),
        ) else {
            return;
        };
        let path = done.root.join(&file.path);
        let (line, start, end) = (hit.line, hit.start, hit.end);
        self.search.selected = Some((f, h));
        if let Some(index) = self
            .search
            .rows()
            .iter()
            .position(|r| matches!(r, Row::Hit(rf, rh) if (*rf, *rh) == (f, h)))
        {
            self.search
                .scroll
                .scroll_to_item(index, ScrollStrategy::Center);
        }
        match self.open_file(&path, Some(line as u32), preview, window, cx) {
            Ok(id) => {
                let editor = self
                    .find_tab(id)
                    .and_then(|(w, t)| self.workspaces[w].tabs[t].editor.clone());
                if let Some(editor) = editor {
                    editor.update(cx, |state, cx| {
                        let row = line.saturating_sub(1);
                        let begin = state.text().line_start_offset(row) + start;
                        state.set_selected_range(begin..begin + (end - start), cx);
                    });
                }
            }
            Err(error) => self.alert(
                tr("common.open_file_failed"),
                format!("{} · {error}", display_path(&path)),
                true,
            ),
        }
        cx.notify();
    }

    /// 모두 바꾸기: 몇 곳·몇 파일인지 묻고 바꾼다.
    fn confirm_replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(done) = self.search.found() else {
            return;
        };
        let (total, files) = (done.found.total, done.found.files.len());
        if total == 0 {
            return;
        }
        let targets: Vec<(String, Target)> = done
            .found
            .files
            .iter()
            .map(|f| (f.path.clone(), Target::All))
            .collect();
        let with = self.search.replace.read(cx).value().to_string();
        let answer = window.prompt(
            PromptLevel::Warning,
            &tr_args(
                "app.search.replace_confirm",
                &[("n", &total), ("files", &files)],
            ),
            Some(&tr_args("app.search.replace_with", &[("text", &with)])),
            &[tr("app.search.replace_all"), tr("common.cancel")],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                this.update_in(cx, |this, window, cx| this.replace(targets, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// 파일들을 뒤에서 바꾼다. 저장하지 않은 편집 탭의 파일은 덮어쓰지 않고 알린다.
    /// 끝나면 고치지 않은 열린 탭을 다시 읽고 다시 찾는다.
    fn replace(
        &mut self,
        targets: Vec<(String, Target)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(done) = self.search.found() else {
            return;
        };
        let regex = match search::build_regex(&done.options.query) {
            Ok(regex) => regex,
            Err(error) => return self.alert(tr("app.search.replace_failed"), error, true),
        };
        let root = done.root.clone();
        let expand = done.options.query.regex;
        let with = self.search.replace.read(cx).value().to_string();
        let dirty = self.dirty_files();
        let (skipped, targets): (Vec<_>, Vec<_>) = targets.into_iter().partition(|(rel, _)| {
            dunce::canonicalize(root.join(rel))
                .is_ok_and(|real| dirty.contains(&real))
        });
        if !skipped.is_empty() {
            let list: Vec<&str> = skipped.iter().map(|(rel, _)| rel.as_str()).collect();
            self.alert(tr("app.search.unsaved_skipped"), list.join("\n"), true);
        }
        cx.spawn_in(window, async move |this, cx| {
            let failures = cx
                .background_spawn(async move {
                    targets
                        .iter()
                        .filter_map(|(rel, target)| {
                            search::replace_file(&root, rel, &regex, &with, expand, *target, None)
                                .err()
                                .map(|e| format!("{rel} · {e}"))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                if !failures.is_empty() {
                    this.alert(tr("app.search.replace_failed"), failures.join("\n"), true);
                }
                this.after_replace(window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Files open with unsaved edits; a replacement on disk would be lost under them.
    pub(super) fn dirty_files(&self) -> HashSet<PathBuf> {
        let tabs = self.workspaces.iter().flat_map(|ws| ws.tabs.iter());
        tabs.filter(|tab| tab.dirty).filter_map(|tab| tab.file.clone()).collect()
    }

    pub(super) fn after_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A tab whose file changed sees the new modified time and reads it again.
        self.check_files(window, cx);
        for ws in &mut self.workspaces {
            ws.repos_stale = true;
        }
        self.refresh_marks(cx);
        self.run_search(cx);
    }

    fn search_toggle(
        &self,
        id: &'static str,
        name: &'static str,
        label: &'static str,
        on: bool,
        flip: fn(&mut SearchUi),
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .size(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .rounded(px(4.))
            .when(on, |d| d.bg(theme::selection()))
            .hover(|s| s.bg(theme::row_hover()))
            .tooltip(tip(label))
            .on_click(cx.listener(move |this, _, _, cx| {
                flip(&mut this.search);
                this.run_search(cx);
            }))
            .child(icon(
                name,
                14.,
                if on {
                    theme::accent()
                } else {
                    theme::text_secondary()
                },
            ))
    }

    fn search_button(
        &self,
        id: &'static str,
        name: &'static str,
        label: &'static str,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .rounded(px(4.))
            .hover(|s| s.bg(theme::row_hover()))
            .tooltip(tip(label))
            .child(icon(name, 14., theme::text_secondary()))
    }

    pub(super) fn render_search(&self, cx: &Context<Self>) -> impl IntoElement {
        let ui = &self.search;
        let fold = self
            .search_button(
                "search-show-replace",
                if ui.show_replace {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                tr("app.search.toggle_replace"),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.search.show_replace = !this.search.show_replace;
                cx.notify();
            }));
        let toggles = div()
            .flex()
            .gap(px(1.))
            .child(self.search_toggle(
                "search-case",
                "case-sensitive",
                tr("app.search.match_case"),
                ui.case,
                |s| s.case = !s.case,
                cx,
            ))
            .child(self.search_toggle(
                "search-word",
                "whole-word",
                tr("app.search.whole_word"),
                ui.word,
                |s| s.word = !s.word,
                cx,
            ))
            .child(self.search_toggle(
                "search-regex",
                "regex",
                tr("app.search.use_regex"),
                ui.regex,
                |s| s.regex = !s.regex,
                cx,
            ));
        let has_hits = ui.found().is_some_and(|d| d.found.total > 0);
        let query_row = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(fold)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(Input::new(&ui.query).suffix(toggles)),
            )
            .child(
                self.search_button(
                    "search-filters",
                    "ellipsis",
                    tr("app.search.toggle_filters"),
                )
                .when(ui.show_filters, |d| d.bg(theme::selection()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.search.show_filters = !this.search.show_filters;
                    cx.notify();
                })),
            );
        let replace_row = ui.show_replace.then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .pl(px(24.))
                .pr(px(24.))
                .child(
                    div().flex_1().min_w(px(0.)).child(
                        Input::new(&ui.replace).suffix(
                            self.search_button(
                                "search-replace-all",
                                "replace-all",
                                tr("app.search.replace_all"),
                            )
                            .when(!has_hits, |d| d.opacity(0.4))
                            .on_click(cx.listener(
                                |this, _, window, cx| this.confirm_replace_all(window, cx),
                            )),
                        ),
                    ),
                )
        });
        let locked = self.locked_row("search-unlock", self.active_workspace, cx);
        let error = match &ui.result {
            _ if locked.is_some() => locked.map(|row| div().child(row)),
            Some(Err(error)) => Some(
                div()
                    .pl(px(24.))
                    .text_size(px(theme::TEXT_CAPTION))
                    .text_color(theme::deleted())
                    .child(error.clone()),
            ),
            _ => None,
        };
        let filters = ui.show_filters.then(|| {
            let eye = div()
                .id("search-ignored")
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .when(ui.ignored, |d| d.bg(theme::selection()))
                .hover(|s| s.bg(theme::row_hover()))
                .tooltip(tip(tr("app.search.search_ignored")))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.search.ignored = !this.search.ignored;
                    this.run_search(cx);
                }))
                .child(icon(
                    if ui.ignored { "eye" } else { "eye-off" },
                    14.,
                    if ui.ignored {
                        theme::accent()
                    } else {
                        theme::text_secondary()
                    },
                ));
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .pl(px(24.))
                .pr(px(24.))
                .child(Input::new(&ui.include))
                .child(Input::new(&ui.exclude).suffix(eye))
        });

        let summary: Option<String> = match &ui.result {
            _ if ui.running => Some(tr("app.search.searching").into()),
            Some(Ok(done)) if done.found.total == 0 => Some(tr("app.search.empty").into()),
            Some(Ok(done)) => {
                let mut text = tr_args(
                    "app.search.summary",
                    &[("n", &done.found.total), ("files", &done.found.files.len())],
                );
                if done.found.capped {
                    text.push_str(" · ");
                    text.push_str(&tr_args(
                        "app.search.capped",
                        &[("n", &search::MAX_MATCHES)],
                    ));
                }
                Some(text)
            }
            _ => None,
        };
        let all_folded = ui.found().is_some_and(|d| {
            !d.found.files.is_empty() && ui.collapsed.len() == d.found.files.len()
        });
        let summary_row = summary.map(|text| {
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .pl(px(10.))
                .pr(px(2.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_size(px(theme::TEXT_CAPTION))
                        .text_color(theme::text_muted())
                        .child(text),
                )
                .when(has_hits, |d| {
                    d.child(
                        self.search_button(
                            "search-fold-all",
                            if all_folded {
                                "list-chevrons-up-down"
                            } else {
                                "list-chevrons-down-up"
                            },
                            if all_folded {
                                tr("app.search.expand_all")
                            } else {
                                tr("app.search.collapse_all")
                            },
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let ui = &mut this.search;
                            if all_folded {
                                ui.collapsed.clear();
                            } else if let Some(done) = ui.found() {
                                let all = 0..done.found.files.len();
                                ui.collapsed = all.collect();
                            }
                            cx.notify();
                        })),
                    )
                })
                .child(
                    self.search_button("search-clear", "x", tr("app.search.clear"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.search.generation.fetch_add(1, Ordering::SeqCst);
                            this.search.running = false;
                            this.search.result = None;
                            this.search.selected = None;
                            this.search
                                .query
                                .update(cx, |s, cx| s.set_value("", window, cx));
                            cx.notify();
                        })),
                )
        });

        let count = ui.rows().len();
        let list = uniform_list(
            "search-results",
            count,
            cx.processor(|this: &mut Self, range: Range<usize>, _, cx| this.search_rows(range, cx)),
        )
        .track_scroll(&ui.scroll)
        .flex_1()
        .min_h(px(0.));

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(4.))
            .pt(px(8.))
            .child(query_row)
            .children(replace_row)
            .children(error)
            .children(filters)
            .children(summary_row)
            .child(
                div()
                    .id("search-list")
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .track_focus(&ui.focus)
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        match event.keystroke.key.as_str() {
                            "down" => this.step_search_selection(1, cx),
                            "up" => this.step_search_selection(-1, cx),
                            "enter" => {
                                if let Some((f, h)) = this.search.selected {
                                    this.open_search_hit(f, h, false, window, cx);
                                }
                            }
                            _ => return,
                        }
                        cx.stop_propagation();
                    }))
                    .child(list),
            )
    }

    /// 결과 목록에서 위·아래 키로 고른 줄만 옮긴다. Enter로 연다.
    fn step_search_selection(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(done) = self.search.found() else {
            return;
        };
        let counts: Vec<usize> = done
            .found
            .files
            .iter()
            .enumerate()
            .map(|(f, file)| {
                if self.search.collapsed.contains(&f) {
                    0
                } else {
                    file.hits.len()
                }
            })
            .collect();
        self.search.selected = step_hit(&counts, self.search.selected, step);
        if let Some((f, h)) = self.search.selected
            && let Some(index) = self
                .search
                .rows()
                .iter()
                .position(|r| matches!(r, Row::Hit(rf, rh) if (*rf, *rh) == (f, h)))
        {
            self.search
                .scroll
                .scroll_to_item(index, ScrollStrategy::Center);
        }
        cx.notify();
    }

    fn search_rows(&self, range: Range<usize>, cx: &Context<Self>) -> Vec<AnyElement> {
        let rows = self.search.rows();
        let Some(done) = self.search.found() else {
            return Vec::new();
        };
        let with = self
            .search
            .show_replace
            .then(|| self.search.replace.read(cx).value().to_string());
        rows[range.start.min(rows.len())..range.end.min(rows.len())]
            .iter()
            .map(|row| match *row {
                Row::File(f) => self.search_file_row(done, f, cx),
                Row::Hit(f, h) => self.search_hit_row(done, f, h, with.as_deref(), cx),
            })
            .collect()
    }

    fn search_file_row(&self, done: &Done, f: usize, cx: &Context<Self>) -> AnyElement {
        let file = &done.found.files[f];
        let (dir, name) = match file.path.rsplit_once('/') {
            Some((dir, name)) => (dir.to_owned(), name.to_owned()),
            None => (String::new(), file.path.clone()),
        };
        let (icon_name, tint) = icons::file(&name);
        let folded = self.search.collapsed.contains(&f);
        let path = done.root.join(&file.path);
        let root = done.root.clone();
        let group: SharedString = format!("search-file-{f}").into();
        let rel = file.path.clone();
        div()
            .id(("search-file", f))
            .group(group.clone())
            .h(px(ROW))
            .pl(px(2.))
            .pr(px(4.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(6.))
            .text_size(px(theme::TEXT_SMALL))
            .hover(|s| s.bg(theme::row_hover()))
            .on_click(cx.listener(move |this, _, window, cx| {
                if !this.search.collapsed.remove(&f) {
                    this.search.collapsed.insert(f);
                }
                this.search.focus.focus(window, cx);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let open = path.clone();
                    let mut entries = vec![
                        item(tr("app.files.open"), move |this: &mut Self, window, cx| {
                            if let Err(error) = this.open_file(&open, None, false, window, cx) {
                                this.alert(tr("common.open_file_failed"), error, true);
                            }
                        }),
                        separator(),
                    ];
                    entries.extend(path_entries(
                        path.clone(),
                        Some(root.clone()),
                        tr("common.copy_path"),
                    ));
                    this.open_menu(event.position, entries, cx);
                }),
            )
            .child(icon(
                if folded {
                    "chevron-right"
                } else {
                    "chevron-down"
                },
                10.,
                theme::text_muted(),
            ))
            .child(icon(icon_name, 14., rgb(tint)))
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(px(180.))
                    .truncate()
                    .text_color(theme::text())
                    .child(name),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(theme::TEXT_CAPTION))
                    .text_color(theme::text_muted())
                    .child(dir),
            )
            .when(self.search.show_replace, |d| {
                d.child(
                    self.search_button(
                        "search-replace-file",
                        "replace-all",
                        tr("app.search.replace_file"),
                    )
                    .invisible()
                    .group_hover(group.clone(), |s| s.visible())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.replace(vec![(rel.clone(), Target::All)], window, cx);
                    })),
                )
            })
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(6.))
                    .rounded_full()
                    .bg(theme::segment_track())
                    .text_size(px(theme::TEXT_CAPTION))
                    .text_color(theme::text_secondary())
                    .child(file.hits.len().to_string()),
            )
            .into_any_element()
    }

    fn search_hit_row(
        &self,
        done: &Done,
        f: usize,
        h: usize,
        with: Option<&str>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let file = &done.found.files[f];
        let hit = &file.hits[h];
        let selected = self.search.selected == Some((f, h));
        // 미리보기: 앞 + 맞은 글 + (바꿀 글) + 뒤. 맞은 글을 칠하고, 바꿀 글이 있으면 지운 듯 긋는다.
        let mut text = hit.before.clone();
        let matched = text.len()..text.len() + hit.matched.len();
        text.push_str(&hit.matched);
        let mut highlights = vec![(
            matched,
            HighlightStyle {
                background_color: Some(rgba(0xF5A62359).into()),
                color: Some(theme::text().into()),
                strikethrough: with.map(|_| StrikethroughStyle {
                    thickness: px(1.),
                    color: Some(theme::text_secondary().into()),
                }),
                ..Default::default()
            },
        )];
        if let Some(with) = with {
            let added = text.len()..text.len() + with.len();
            text.push_str(with);
            highlights.push((
                added,
                HighlightStyle {
                    background_color: Some(rgba(0x30D15840).into()),
                    color: Some(theme::text().into()),
                    ..Default::default()
                },
            ));
        }
        text.push_str(&hit.after);
        let path = done.root.join(&file.path);
        let root = done.root.clone();
        let place = format!("{}:{}", file.path, hit.line);
        let line = hit.line;
        let rel = file.path.clone();
        let start = hit.start;
        let group: SharedString = format!("search-hit-{f}-{h}").into();
        div()
            .id(("search-hit", f * 1_000_000 + h))
            .group(group.clone())
            .h(px(ROW))
            .pl(px(28.))
            .pr(px(4.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(6.))
            .text_size(px(theme::TEXT_SMALL))
            .when(selected, |d| d.bg(theme::selection()))
            .hover(|s| s.bg(theme::row_hover()))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.open_search_hit(f, h, event.click_count() < 2, window, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let open = path.clone();
                    // 결과 줄은 앞뒤를 잘라 보이므로 복사할 줄은 파일에서 다시 읽는다.
                    let line_text = std::fs::read_to_string(&path)
                        .ok()
                        .and_then(|t| t.lines().nth(line - 1).map(|l| l.trim().to_owned()))
                        .unwrap_or_default();
                    let mut entries = vec![
                        item(tr("common.open_default_app"), move |_: &mut Self, _, cx| {
                            cx.open_with_system(&open)
                        }),
                        separator(),
                        copy_entry(tr("app.search.copy_place"), place.clone()),
                        copy_entry(tr("app.search.copy_line"), line_text),
                    ];
                    entries.extend(path_entries(
                        path.clone(),
                        Some(root.clone()),
                        tr("common.copy_path"),
                    ));
                    this.open_menu(event.position, entries, cx);
                }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_color(theme::text_secondary())
                    .child(StyledText::new(text).with_highlights(highlights)),
            )
            .when(with.is_some(), |d| {
                d.child(
                    self.search_button("search-replace-one", "replace", tr("app.search.replace"))
                        .invisible()
                        .group_hover(group.clone(), |s| s.visible())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.replace(
                                vec![(rel.clone(), Target::One { line, start })],
                                window,
                                cx,
                            );
                        })),
                )
            })
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(theme::TEXT_CAPTION))
                    .text_color(theme::text_muted())
                    .font_family(theme::mono_font())
                    .child(line.to_string()),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::step_hit;

    #[test]
    fn step_wraps_across_files() {
        let files = [2, 0, 1];
        assert_eq!(step_hit(&files, None, 1), Some((0, 0)));
        assert_eq!(step_hit(&files, None, -1), Some((2, 0)));
        assert_eq!(step_hit(&files, Some((0, 1)), 1), Some((2, 0)));
        assert_eq!(step_hit(&files, Some((2, 0)), 1), Some((0, 0)));
        assert_eq!(step_hit(&files, Some((0, 0)), -1), Some((2, 0)));
        assert_eq!(step_hit(&[0, 0], None, 1), None);
    }
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::{Focusable as _, TestAppContext};

    use super::super::test_ui::{self, AppWindow};
    use crate::i18n::tr;
    use crate::shortcuts::{NextSearchResult, PreviousSearchResult, ShowSearch};

    /// A folder with two files that hold `needle`, open on the Search panel.
    fn open(cx: &mut TestAppContext, repo: &test_ui::Repo) -> AppWindow {
        std::fs::write(repo.work.join("one.txt"), "needle\nhay\nneedle\n").unwrap();
        std::fs::write(repo.work.join("two.txt"), "hay\nNeedle\n").unwrap();
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.dispatch(cx, ShowSearch);
        app
    }

    fn search(app: &AppWindow, cx: &mut TestAppContext, text: &str) {
        let text = text.to_owned();
        app.act(cx, move |a, window, cx| {
            a.search.query.update(cx, |s, cx| s.set_value(text, window, cx));
            a.run_search(cx);
        });
    }

    /// (file, hits) of the last search.
    fn hits(app: &AppWindow, cx: &mut TestAppContext) -> Vec<(String, usize)> {
        app.read(cx, |a, _| {
            a.search
                .found()
                .map(|d| d.found.files.iter().map(|f| (f.path.clone(), f.hits.len())).collect())
                .unwrap_or_default()
        })
    }

    #[gpui_kit::test]
    fn finds_every_hit_ignoring_case_by_default(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("search-find");
        let app = open(cx, &repo);
        search(&app, cx, "needle");
        let mut found = hits(&app, cx);
        found.sort();
        assert_eq!(found, [("one.txt".to_owned(), 2), ("two.txt".to_owned(), 1)]);
    }

    #[gpui_kit::test]
    fn case_switch_narrows_the_hits(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("search-case");
        let app = open(cx, &repo);
        app.act(cx, |a, _, _| a.search.case = true);
        search(&app, cx, "Needle");
        assert_eq!(hits(&app, cx), [("two.txt".to_owned(), 1)]);
    }

    #[gpui_kit::test]
    fn a_bad_regex_shows_an_error_instead_of_results(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("search-regex");
        let app = open(cx, &repo);
        app.act(cx, |a, _, _| a.search.regex = true);
        search(&app, cx, "(unclosed");
        assert!(app.read(cx, |a, _| matches!(a.search.result, Some(Err(_)))));
        // What made it fail is gone.
        app.act(cx, |a, _, cx| {
            a.search.regex = false;
            a.retry_search(cx);
        });
        test_ui::settle(cx, app.window);
        assert!(app.read(cx, |a, _| matches!(a.search.result, Some(Ok(_)))));
    }

    #[gpui_kit::test]
    fn empty_query_clears_the_results(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("search-empty");
        let app = open(cx, &repo);
        search(&app, cx, "needle");
        search(&app, cx, "");
        assert!(app.read(cx, |a, _| a.search.result.is_none() && !a.search.running));
    }

    #[gpui_kit::test]
    fn next_and_previous_result_open_each_hit_in_an_editor(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("search-step");
        let app = open(cx, &repo);
        search(&app, cx, "needle");
        app.dispatch(cx, NextSearchResult);
        let first = app.read(cx, |a, _| a.search.selected);
        assert_eq!(first, Some((0, 0)));
        let opened = app.read(cx, |a, _| {
            let ws = &a.workspaces[a.active_workspace];
            ws.tabs[a.active_tab].file.clone()
        });
        assert!(opened.is_some_and(|f| f.ends_with(hits(&app, cx)[0].0.as_str())));
        app.dispatch(cx, PreviousSearchResult);
        assert_eq!(app.read(cx, |a, _| a.search.selected), Some((1, 0)), "wraps to the last hit");
        app.dispatch(cx, PreviousSearchResult);
        assert_eq!(app.read(cx, |a, _| a.search.selected), Some((0, 1)));
    }

    #[gpui_kit::test]
    fn replace_all_rewrites_files_after_confirming(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("search-replace");
        let app = open(cx, &repo);
        search(&app, cx, "needle");
        app.act(cx, |a, window, cx| {
            a.search.replace.update(cx, |s, cx| s.set_value("pin", window, cx));
            a.confirm_replace_all(window, cx);
        });
        cx.simulate_prompt_answer(tr("app.search.replace_all"));
        test_ui::settle(cx, app.window);
        assert_eq!(std::fs::read_to_string(repo.work.join("one.txt")).unwrap(), "pin\nhay\npin\n");
        assert_eq!(std::fs::read_to_string(repo.work.join("two.txt")).unwrap(), "hay\npin\n");
        assert!(hits(&app, cx).is_empty(), "searched again after replacing");
    }

    #[gpui_kit::test]
    fn shortcuts_still_work_after_leaving_the_search_field(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("search-leave");
        let app = open(cx, &repo);
        app.dispatch(cx, crate::shortcuts::ShowAgent);
        app.keys(cx, &crate::shortcuts::host_keys("cmd-shift-n"));
        assert_eq!(app.read(cx, |a, _| a.panel), super::super::Panel::Notifications);
    }

    #[gpui_kit::test]
    fn find_in_folder_limits_the_search_to_that_folder(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("search-folder");
        std::fs::create_dir_all(repo.work.join("sub")).unwrap();
        std::fs::write(repo.work.join("sub/three.txt"), "needle\n").unwrap();
        let app = open(cx, &repo);
        let sub = repo.work.join("sub");
        app.act(cx, |a, window, cx| {
            a.search.query.update(cx, |s, cx| s.set_value("needle", window, cx));
            a.find_in_folder(&sub, window, cx);
        });
        assert_eq!(hits(&app, cx), [("sub/three.txt".to_owned(), 1)]);
        assert!(app.read(cx, |a, _| a.search.show_filters));
    }
    #[gpui_kit::test]
    fn typing_searches_after_a_pause_and_enter_searches_at_once(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("search-type");
        let app = open(cx, &repo);
        app.act(cx, |a, window, cx| {
            let focus = a.search.query.read(cx).focus_handle(cx);
            focus.focus(window, cx);
        });
        cx.simulate_input(app.window, "needle");
        assert!(hits(&app, cx).is_empty(), "waits for the pause");
        cx.executor().advance_clock(super::DEBOUNCE * 2);
        test_ui::settle(cx, app.window);
        assert_eq!(hits(&app, cx).len(), 2);
        // Enter searches again with the new options.
        app.act(cx, |a, window, cx| {
            a.search.case = true;
            let focus = a.search.query.read(cx).focus_handle(cx);
            focus.focus(window, cx);
        });
        app.keys(cx, "enter");
        // The input also reports a change on Enter, so the fresh search lands after the pause.
        cx.executor().advance_clock(super::DEBOUNCE * 2);
        test_ui::settle(cx, app.window);
        assert_eq!(hits(&app, cx), [("one.txt".to_owned(), 2)]);
        // The replace field only redraws the preview.
        app.act(cx, |a, window, cx| {
            a.search.show_replace = true;
            let focus = a.search.replace.read(cx).focus_handle(cx);
            focus.focus(window, cx);
        });
        cx.simulate_input(app.window, "pin");
        assert_eq!(app.read(cx, |a, cx| a.search.replace.read(cx).value().to_string()), "pin");
        assert_eq!(hits(&app, cx), [("one.txt".to_owned(), 2)], "replacing text does not search");
    }

    #[gpui_kit::test]
    fn arrow_keys_move_through_the_results_and_enter_opens_one(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("search-keys");
        let app = open(cx, &repo);
        search(&app, cx, "needle");
        app.act(cx, |a, window, cx| {
            a.search.show_filters = true;
            a.search.focus.focus(window, cx);
        });
        app.keys(cx, "down");
        assert_eq!(app.read(cx, |a, _| a.search.selected), Some((0, 0)));
        app.keys(cx, "down");
        app.keys(cx, "down");
        assert_eq!(app.read(cx, |a, _| a.search.selected), Some((1, 0)));
        app.keys(cx, "up");
        assert_eq!(app.read(cx, |a, _| a.search.selected), Some((0, 1)));
        // A folded file's hits are skipped.
        app.act(cx, |a, _, _| {
            a.search.collapsed.insert(0);
        });
        app.keys(cx, "up");
        assert_eq!(app.read(cx, |a, _| a.search.selected), Some((1, 0)));
        app.act(cx, |a, _, _| {
            a.search.collapsed.clear();
            a.search.selected = Some((0, 1));
        });
        app.act(cx, |a, window, cx| a.search.focus.focus(window, cx));
        app.keys(cx, "enter");
        let opened = app.read(cx, |a, _| {
            a.workspaces[a.active_workspace].tabs[a.active_tab].file.clone()
        });
        assert!(opened.is_some_and(|f| f.ends_with("one.txt")));
    }

    #[gpui_kit::test]
    fn nothing_to_step_or_replace_without_hits(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("search-none");
        let app = open(cx, &repo);
        app.dispatch(cx, NextSearchResult);
        assert_eq!(app.read(cx, |a, _| a.search.selected), None);
        search(&app, cx, "absent");
        assert!(app.read(cx, |a, _| a.search.found().is_some_and(|d| d.found.total == 0)));
        app.dispatch(cx, NextSearchResult);
        app.act(cx, |a, window, cx| {
            a.step_search_selection(1, cx);
            a.confirm_replace_all(window, cx);
        });
        assert_eq!(app.read(cx, |a, _| a.search.selected), None);
        assert!(!cx.has_pending_prompt(), "no question for zero hits");
    }

    #[gpui_kit::test]
    fn a_hit_whose_file_is_gone_reports_it(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("search-gone");
        let app = open(cx, &repo);
        search(&app, cx, "needle");
        let first = hits(&app, cx)[0].0.clone();
        std::fs::remove_file(repo.work.join(&first)).unwrap();
        app.dispatch(cx, NextSearchResult);
        let titles = app.read(cx, |a, _| a.alerts.iter().map(|al| al.title.clone()).collect::<Vec<_>>());
        assert!(titles.iter().any(|t| t == tr("common.open_file_failed")), "{titles:?}");
    }

    #[gpui_kit::test]
    fn replacing_leaves_unsaved_tabs_alone(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("search-dirty");
        let app = open(cx, &repo);
        search(&app, cx, "needle");
        app.dispatch(cx, NextSearchResult);
        app.act(cx, |a, _, _| {
            let ws = a.active_workspace;
            let tab = a.active_tab;
            a.workspaces[ws].tabs[tab].dirty = true;
        });
        let open = app.read(cx, |a, _| {
            a.workspaces[a.active_workspace].tabs[a.active_tab].file.clone().unwrap()
        });
        app.act(cx, |a, window, cx| {
            a.search.replace.update(cx, |s, cx| s.set_value("pin", window, cx));
            a.confirm_replace_all(window, cx);
        });
        cx.simulate_prompt_answer(tr("app.search.replace_all"));
        test_ui::settle(cx, app.window);
        assert!(std::fs::read_to_string(&open).unwrap().contains("needle"), "the unsaved file is kept");
        let others: Vec<String> = hits(&app, cx).into_iter().map(|(f, _)| f).collect();
        assert_eq!(others.len(), 1, "only the unsaved file still matches");
        assert!(open.ends_with(&others[0]));
    }

    #[gpui_kit::test]
    fn a_huge_result_stops_at_the_cap(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("search-cap");
        std::fs::write(repo.work.join("many.txt"), "needle\n".repeat(crate::search::MAX_MATCHES + 10)).unwrap();
        let app = open(cx, &repo);
        search(&app, cx, "needle");
        assert!(app.read(cx, |a, _| a.search.found().is_some_and(|d| d.found.capped)));
    }
}
