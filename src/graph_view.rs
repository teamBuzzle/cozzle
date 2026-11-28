//! Git 그래프 탭 화면: 검색, 열 머리글, 브랜치/태그 열, 줄기 그림, 고른 커밋의 상세와 체크아웃·브랜치 만들기.
//! 되돌릴 수 없는 동작(reset, 강제 푸시, 브랜치 지우기)은 두지 않는다.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{CozzleApp, copy_entry, copy_entry_owned, icon, separator};
use crate::avatar;
use crate::graph::{self, Badge, Commit, Detail, Graph, RefKind};
use crate::i18n::{tr, tr_args};
use crate::menu::{self, item};
use crate::motion::Fold;
use crate::theme;
use crate::workspace::Repo;

const ROW: f32 = 32.;
const LANE: f32 = 20.;
/// 그림 왼쪽 여백.
const PAD: f32 = 10.;
/// 작은 커밋 점.
const NODE: f32 = 9.;
/// 작성자가 바뀌는 커밋의 점 안 이미지. 바깥에 줄기 색 고리를 두른다.
const AVATAR: f32 = 18.;
const AVATAR_RING: f32 = 2.;
const STROKE: f32 = 2.;
/// 이보다 넓은 줄기는 잘라서 글이 밀려나지 않게 한다.
const MAX_LANES: usize = 8;
/// 브랜치/태그 열. 넘치는 이름표는 `+N`으로 접는다.
const REFS_WIDTH: f32 = 190.;
const AUTHOR_WIDTH: f32 = 130.;
const DATE_WIDTH: f32 = 100.;
const HASH_WIDTH: f32 = 60.;
const DETAIL_HEIGHT: f32 = 280.;
/// 이름표 칸을 펼칠 때 더 늘어날 수 있는 폭.
const REFS_EXPAND: f32 = 560.;
/// 밝은 줄기 색 위에 올리는 글자 색.
const ON_LANE: u32 = 0x111114;

type Avatars = Rc<HashMap<String, Arc<Image>>>;

pub(crate) struct GraphView {
    graph: Rc<Graph>,
    root: PathBuf,
    app: WeakEntity<CozzleApp>,
    selected: Option<usize>,
    /// 고른 커밋의 상세. 읽는 중이면 None.
    detail: Option<Result<Detail, String>>,
    scroll: UniformListScrollHandle,
    /// 소문자 이메일 → 프로필 이미지. 받은 것만 들어 있다.
    avatars: Avatars,
    /// 화면에 처음 그릴 때 만든다(입력 칸은 창이 있어야 만들 수 있다).
    search: Option<Entity<InputState>>,
    branch_input: Option<Entity<InputState>>,
    /// 검색어가 있으면 커밋마다 맞는지.
    hits: Option<Rc<Vec<bool>>>,
    /// 마지막 git 동작의 결과.
    notice: Option<Result<String, String>>,
    /// 이 그래프를 띄운 탭.
    tab: usize,
    /// 탭 폴더 아래에서 찾은 저장소들. 있으면 머리에서 다른 것으로 바꿀 수 있다.
    repos: Vec<Repo>,
    /// 마우스를 올려 이름표를 모두 펼친 줄과 접히는 중인 줄.
    refs_open: Option<usize>,
    refs_closing: Option<usize>,
    refs_fold: Fold,
}

impl GraphView {
    pub(crate) fn new(
        graph: Graph,
        root: PathBuf,
        tab: usize,
        repos: Vec<Repo>,
        app: WeakEntity<CozzleApp>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            graph: Rc::new(graph),
            root,
            tab,
            repos,
            app,
            selected: None,
            detail: None,
            scroll: UniformListScrollHandle::new(),
            avatars: Rc::default(),
            search: None,
            branch_input: None,
            hits: None,
            notice: None,
            refs_open: None,
            refs_closing: None,
            refs_fold: Fold::default(),
        };
        view.load_avatars(cx);
        view
    }

    /// 작성자마다 한 번씩 뒤에서 프로필 이미지를 받는다. 캐시에 있는 것은 한꺼번에, 나머지는 받는 대로 화면에 나온다.
    fn load_avatars(&mut self, cx: &mut Context<Self>) {
        // 커밋은 최근 것부터 오므로 처음 만나는 커밋이 그 작성자의 가장 최근 커밋이다.
        let mut seen = std::collections::HashSet::new();
        let authors: Vec<(String, String)> = self
            .graph
            .commits
            .iter()
            .map(|c| (avatar::normalize(&c.email), c.hash.clone()))
            .filter(|(e, _)| !e.is_empty() && !self.avatars.contains_key(e) && seen.insert(e.clone()))
            .collect();
        if authors.is_empty() {
            return;
        }
        let root = self.root.clone();
        // ponytail: 한 명씩 차례로 받는다. 작성자가 수백 명인 저장소에서 느리면 몇 개씩 나란히 받을 것.
        cx.spawn(async move |this, cx| {
            let (hits, pending) = cx
                .background_spawn(async move { avatar::plan(&root, authors) })
                .await;
            let insert = |this: &mut Self, email: String, (format, bytes): avatar::Avatar| {
                Rc::make_mut(&mut this.avatars)
                    .insert(email, Arc::new(Image::from_bytes(format, bytes)));
            };
            let alive = this.update(cx, |this, cx| {
                for (email, avatar) in hits {
                    insert(this, email, avatar);
                }
                cx.notify();
            });
            if alive.is_err() {
                return;
            }
            for pending in pending {
                let loaded = cx
                    .background_spawn(async move { (avatar::load(&pending), pending.email) })
                    .await;
                let (Some(avatar), email) = loaded else {
                    continue;
                };
                let alive = this.update(cx, |this, cx| {
                    insert(this, email, avatar);
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn ensure_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.is_none() {
            let input = cx
                .new(|cx| InputState::new(window, cx).placeholder(tr("graph.search_placeholder")));
            cx.subscribe(&input, |this, _, event, cx| match event {
                InputEvent::Change => {
                    this.refresh_hits(cx);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.next_hit(cx),
                _ => {}
            })
            .detach();
            self.search = Some(input);
        }
        if self.branch_input.is_none() {
            let input = cx
                .new(|cx| InputState::new(window, cx).placeholder(tr("graph.branch_placeholder")));
            cx.subscribe_in(&input, window, |this, _, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.create_branch(window, cx);
                }
            })
            .detach();
            self.branch_input = Some(input);
        }
    }

    fn refresh_hits(&mut self, cx: &App) {
        let query = self
            .search
            .as_ref()
            .map(|s| s.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        self.hits = (!query.is_empty()).then(|| {
            Rc::new(
                self.graph
                    .commits
                    .iter()
                    .map(|c| graph::matches(c, &query))
                    .collect(),
            )
        });
    }

    /// 같은 줄을 다시 누르면 상세를 닫는다.
    fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.selected == Some(index) {
            self.selected = None;
            cx.notify();
        } else {
            self.open(index, cx);
        }
    }

    fn open(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.selected == Some(index) {
            return;
        }
        self.selected = Some(index);
        self.detail = None;
        cx.notify();
        let (root, hash) = (self.root.clone(), self.graph.commits[index].hash.clone());
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_spawn(async move { graph::detail(&root, &hash) })
                .await;
            this.update(cx, |this, cx| {
                if this.selected == Some(index) {
                    this.detail = Some(loaded);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// 고른 줄 다음의 검색 결과로 옮긴다. 끝이면 처음으로 돌아간다.
    fn next_hit(&mut self, cx: &mut Context<Self>) {
        let Some(hits) = self.hits.clone() else {
            return;
        };
        let start = self.selected.map_or(0, |s| s + 1);
        let found = (start..hits.len())
            .chain(0..start)
            .find(|&i| hits.get(i) == Some(&true));
        if let Some(index) = found {
            self.open(index, cx);
            self.scroll.scroll_to_item(index, ScrollStrategy::Center);
        }
    }

    fn checkout(&mut self, badge: &Badge, cx: &mut Context<Self>) {
        let name = badge.name.clone();
        let args = match badge.kind {
            RefKind::Local => vec!["switch".into(), name.clone()],
            // 원격 브랜치는 같은 이름의 로컬 브랜치를 만들어 따라가게 한다.
            RefKind::Remote => vec!["switch".into(), "--track".into(), name.clone()],
            RefKind::Tag => vec!["switch".into(), "--detach".into(), name.clone()],
            RefKind::Detached => return,
        };
        self.run_git(
            args,
            tr_args("graph.notice.checked_out", &[("name", &name)]),
            cx,
        );
    }

    fn checkout_commit(&mut self, hash: String, cx: &mut Context<Self>) {
        let short: String = hash.chars().take(7).collect();
        self.run_git(
            vec!["switch".into(), "--detach".into(), hash],
            tr_args("graph.notice.checked_out_detached", &[("hash", &short)]),
            cx,
        );
    }

    fn create_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(index), Some(input)) = (self.selected, self.branch_input.clone()) else {
            return;
        };
        let name = input.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        if name.starts_with('-') {
            self.notice = Some(Err(tr("graph.error.branch_dash").into()));
            cx.notify();
            return;
        }
        input.update(cx, |state, cx| state.set_value("", window, cx));
        let hash = self.graph.commits[index].hash.clone();
        let done = tr_args("graph.notice.branch_created", &[("name", &name)]);
        self.run_git(vec!["branch".into(), name, hash], done, cx);
    }

    /// git을 뒤에서 돌리고, 성공하면 그래프를 다시 읽는다.
    fn run_git(&mut self, args: Vec<String>, done: String, cx: &mut Context<Self>) {
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let args: Vec<&str> = args.iter().map(String::as_str).collect();
                    graph::git(&root, &args)?;
                    graph::load(&root)
                })
                .await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(commits) => {
                        this.graph = Rc::new(Graph::new(commits));
                        this.selected = None;
                        this.detail = None;
                        this.refresh_hits(cx);
                        this.notice = Some(Ok(done));
                        this.load_avatars(cx);
                    }
                    Err(error) => this.notice = Some(Err(error)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 화면 확인용 상태. 줄마다 제목·작성자·점 모양·줄기 색·이미지를 받았는지·이름표·펼침 정도.
    pub(crate) fn debug_state(&self) -> serde_json::Value {
        let rows: Vec<serde_json::Value> = self
            .graph
            .commits
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let lane = self.graph.rows[i].lane;
                let color = theme::LANE_COLORS[lane % theme::LANE_COLORS.len()];
                serde_json::json!({
                    "hash": &c.hash[..7.min(c.hash.len())],
                    "subject": c.subject,
                    "author": c.author,
                    "lane": lane,
                    "lane_color": format!("#{color:06X}"),
                    "node": if self.graph.avatar_nodes[i] { "avatar" } else { "dot" },
                    "merge": c.parents.len() > 1,
                    "head": c.badges.iter().any(|b| b.head),
                    "avatar_loaded": self.avatars.contains_key(&avatar::normalize(&c.email)),
                    "refs": c.badges.iter().map(|b| b.name.clone()).collect::<Vec<_>>(),
                    "refs_expanded": self.refs_amount(i),
                })
            })
            .collect();
        serde_json::json!({
            "repo": self.root.display().to_string(),
            "selected": self.selected,
            "notice": self.notice.as_ref().map(|n| match n {
                Ok(t) => serde_json::json!({ "ok": t }),
                Err(t) => serde_json::json!({ "error": t }),
            }),
            "refs_open": self.refs_open,
            "rows": rows,
        })
    }

    /// 이름표 칸에 마우스가 들어오면 펼치고, 나가면 접는다.
    fn hover_refs(&mut self, index: usize, hovered: bool, cx: &mut Context<Self>) {
        if hovered && self.refs_open != Some(index) {
            self.refs_closing = None;
            self.refs_open = Some(index);
        } else if !hovered && self.refs_open == Some(index) {
            self.refs_closing = self.refs_open.take();
        } else {
            return;
        }
        self.refs_fold.start(cx);
        cx.notify();
    }

    /// 이름표 칸이 펼쳐진 정도(0~1).
    fn refs_amount(&self, index: usize) -> f32 {
        if self.refs_open == Some(index) {
            self.refs_fold.amount(true)
        } else if self.refs_closing == Some(index) {
            self.refs_fold.amount(false)
        } else {
            0.
        }
    }

    fn graph_width(&self) -> f32 {
        (LANE * self.graph.lanes.min(MAX_LANES) as f32 + PAD * 2.).max(64.)
    }
}

fn lane_color(lane: usize) -> Rgba {
    rgb(theme::LANE_COLORS[lane % theme::LANE_COLORS.len()])
}

fn faded(color: Rgba, a: f32) -> Rgba {
    Rgba { a, ..color }
}

fn lane_x(left: Pixels, lane: usize) -> Pixels {
    left + px(PAD + LANE * (lane as f32 + 0.5))
}

fn avatar_of(avatars: &Avatars, commit: &Commit) -> Option<Arc<Image>> {
    avatars.get(&avatar::normalize(&commit.email)).cloned()
}

impl Render for GraphView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.graph.commits.is_empty() {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .children(self.repo_switch().map(|b| div().p(px(8.)).child(b)))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(theme::text_muted())
                        .child(tr("graph.empty")),
                )
                .into_any_element();
        }
        self.ensure_inputs(window, cx);
        if self.refs_fold.running() {
            window.request_animation_frame();
        }
        let ctx = Rc::new(RowContext {
            graph: self.graph.clone(),
            avatars: self.avatars.clone(),
            hits: self.hits.clone(),
            selected: self.selected,
            width: self.graph_width(),
            refs: [self.refs_open, self.refs_closing]
                .into_iter()
                .flatten()
                .map(|i| (i, self.refs_amount(i)))
                .collect(),
            view: cx.entity().downgrade(),
            app: self.app.clone(),
        });
        let rows = ctx.clone();
        let list = uniform_list("git-graph", ctx.graph.commits.len(), move |range, _, _| {
            range.map(|i| graph_row(&rows, i)).collect::<Vec<_>>()
        })
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h(px(0.));

        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .child(self.render_toolbar())
            .child(header(ctx.width))
            .child(list)
            .when_some(self.selected, |el, index| {
                el.child(self.render_detail(index, &ctx, cx))
            })
            .into_any_element()
    }
}

/// 검색 칸, 맞은 수, 마지막 git 동작의 결과.
impl GraphView {
    fn render_toolbar(&self) -> impl IntoElement {
        let count = self
            .hits
            .as_ref()
            .map(|hits| hits.iter().filter(|h| **h).count());
        div()
            .h(px(40.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .children(self.repo_switch())
            .children(
                self.search
                    .as_ref()
                    .map(|search| div().w(px(340.)).flex_shrink_0().child(Input::new(search))),
            )
            .children(count.map(|n| {
                div()
                    .flex_shrink_0()
                    .text_size(px(12.))
                    .text_color(if n == 0 {
                        theme::deleted()
                    } else {
                        theme::text_secondary()
                    })
                    .child(if n == 0 {
                        tr("graph.search.no_match").to_owned()
                    } else {
                        tr_args("graph.search.matches", &[("n", &n)])
                    })
            }))
            .child(div().flex_1())
            .children(self.notice.as_ref().map(|notice| {
                let (text, color) = match notice {
                    Ok(text) => (text.clone(), theme::added()),
                    Err(text) => (text.clone(), theme::deleted()),
                };
                div()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(12.))
                    .text_color(color)
                    .child(text)
            }))
    }
}

impl GraphView {
    /// 지금 보는 저장소 이름. 누르면 하위 저장소 중 다른 것으로 바꾸는 메뉴가 뜬다.
    /// 탭 폴더 자체가 저장소라 하위에서 찾은 게 없으면 보이지 않는다.
    fn repo_switch(&self) -> Option<Stateful<Div>> {
        if self.repos.is_empty() {
            return None;
        }
        let label = self
            .repos
            .iter()
            .find(|r| r.path == self.root)
            .map_or_else(|| self.root.display().to_string(), |r| r.rel.clone());
        let (app, tab, root) = (self.app.clone(), self.tab, self.root.clone());
        let repos: Vec<(String, PathBuf)> = self
            .repos
            .iter()
            .map(|r| (format!("{} · {}", r.rel, r.branch), r.path.clone()))
            .collect();
        Some(
            div()
                .id("graph-repo")
                .flex_shrink_0()
                .max_w(px(260.))
                .h(px(26.))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(8.))
                .rounded(px(6.))
                .bg(theme::selection())
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .child(icon("folder-git", 13., theme::text_secondary()))
                .child(div().min_w(px(0.)).truncate().child(label))
                .child(icon("chevron-down", 12., theme::text_muted()))
                .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                    cx.stop_propagation();
                    let entries = repos
                        .iter()
                        .map(|(label, path)| {
                            let mark = if *path == root { "✓" } else { "  " };
                            let path = path.clone();
                            item(
                                format!("{mark} {label}"),
                                move |this: &mut CozzleApp, _, cx| {
                                    this.choose_graph_repo(tab, path.clone(), cx)
                                },
                            )
                        })
                        .collect();
                    app.update(cx, |this, cx| this.open_menu(event.position, entries, cx))
                        .ok();
                }),
        )
    }
}

/// 탭 폴더가 저장소가 아니고 하위 저장소가 여럿일 때 하나를 고르는 목록. ↑↓ Enter로도 고른다.
pub(crate) struct RepoPicker {
    repos: Vec<Repo>,
    selected: usize,
    focus: FocusHandle,
    /// 처음 보일 때 한 번만 포커스를 가져온다.
    focused: bool,
    tab: usize,
    app: WeakEntity<CozzleApp>,
}

impl RepoPicker {
    pub(crate) fn new(
        repos: Vec<Repo>,
        tab: usize,
        app: WeakEntity<CozzleApp>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            repos,
            selected: 0,
            focus: cx.focus_handle(),
            focused: false,
            tab,
            app,
        }
    }

    fn choose(&self, index: usize, cx: &mut Context<Self>) {
        let Some(repo) = self.repos.get(index) else {
            return;
        };
        let (tab, path) = (self.tab, repo.path.clone());
        self.app
            .update(cx, |app, cx| app.choose_graph_repo(tab, path, cx))
            .ok();
    }
}

impl Focusable for RepoPicker {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for RepoPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focused {
            self.focused = true;
            self.focus.focus(window, cx);
        }
        let count = self.repos.len();
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                match event.keystroke.key.as_str() {
                    "down" => this.selected = (this.selected + 1) % count,
                    "up" => this.selected = (this.selected + count - 1) % count,
                    "enter" => this.choose(this.selected, cx),
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .items_center()
            .pt(px(40.))
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("graph.pick.title")),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child(tr_args("graph.pick.count", &[("count", &count)])),
            )
            .child(
                div()
                    .id("repo-picker")
                    .mt(px(16.))
                    .w(px(560.))
                    .max_w_full()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .px(px(12.))
                    .pb(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(self.repos.iter().enumerate().map(|(i, repo)| {
                        div()
                            .id(("repo", i))
                            .flex_shrink_0()
                            .h(px(48.))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .px(px(12.))
                            .rounded(px(8.))
                            .when(i == self.selected, |d| d.bg(theme::selection()))
                            .hover(|s| s.bg(rgba(0xFFFFFF0F)))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| this.choose(i, cx)))
                            .child(icon("folder-git", 16., theme::text_secondary()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(repo.name.clone()),
                                    )
                                    // 바로 아래 폴더면 이름과 같으니 경로를 다시 적지 않는다.
                                    .when(repo.rel != repo.name, |d| {
                                        d.child(
                                            div()
                                                .truncate()
                                                .text_size(px(11.))
                                                .text_color(theme::text_muted())
                                                .child(repo.rel.clone()),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .max_w(px(180.))
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .text_size(px(12.))
                                    .text_color(theme::text_secondary())
                                    .child(icon("git-branch", 12., theme::text_secondary()))
                                    .child(
                                        div().min_w(px(0.)).truncate().child(repo.branch.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .w(px(96.))
                                    .text_right()
                                    .text_size(px(11.))
                                    .text_color(theme::text_muted())
                                    .child(repo.when.clone()),
                            )
                    })),
            )
    }
}

/// 열 머리글. 줄과 같은 폭을 쓴다.
fn header(graph_width: f32) -> impl IntoElement {
    let cell = |text: &'static str| {
        div()
            .flex_shrink_0()
            .text_size(px(11.))
            .text_color(theme::text_muted())
            .child(text)
    };
    div()
        .h(px(26.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(12.))
        .pr(px(16.))
        .border_b_1()
        .border_color(theme::border())
        .child(cell(tr("graph.col.refs")).w(px(REFS_WIDTH)).pl(px(12.)))
        .child(cell(tr("graph.col.graph")).w(px(graph_width)).pl(px(PAD)))
        .child(cell(tr("graph.col.subject")).flex_1().min_w(px(0.)))
        .child(cell(tr("graph.col.author")).w(px(AUTHOR_WIDTH)))
        .child(cell(tr("graph.col.date")).w(px(DATE_WIDTH)))
        .child(cell(tr("graph.col.hash")).w(px(HASH_WIDTH)))
}

/// 목록의 줄을 그릴 때 함께 넘기는 것.
struct RowContext {
    graph: Rc<Graph>,
    avatars: Avatars,
    hits: Option<Rc<Vec<bool>>>,
    selected: Option<usize>,
    width: f32,
    /// 이름표 칸이 펼쳐진 줄과 펼쳐진 정도.
    refs: Vec<(usize, f32)>,
    view: WeakEntity<GraphView>,
    app: WeakEntity<CozzleApp>,
}

/// 작성자 원. 프로필 이미지가 있으면 그것을, 없으면 작성자마다 같은 색 바탕에 이니셜을 보인다.
fn avatar_circle(commit: &Commit, image: Option<Arc<Image>>, size: f32) -> Div {
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded_full()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .bg(author_color(&commit.email))
        .map(|d| match image {
            Some(image) => d.child(img(image).size(px(size)).rounded_full()),
            // 작은 원에는 한 글자만 넣는다.
            None => {
                let initials = graph::initials(&commit.author);
                let text = if size < 24. {
                    initials.chars().take(1).collect()
                } else {
                    initials
                };
                d.text_size(px((size * 0.5).round().max(10.)))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(ON_LANE))
                    .child(text)
            }
        })
}

/// 이메일로 정하는 작성자 색. 같은 사람은 어느 줄에서나 같은 색이다.
fn author_color(email: &str) -> Rgba {
    let hash = avatar::normalize(email)
        .bytes()
        .fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    lane_color(hash as usize)
}

/// 한 줄의 줄기 그림과 커밋 점. 줄기는 굵은 곡선, 커밋은 줄기 색 점이고 작성자가 바뀌는 곳에만 이미지를 넣는다.
fn lanes(ctx: &RowContext, index: usize) -> impl IntoElement {
    let commit = &ctx.graph.commits[index];
    let row = ctx.graph.rows[index].clone();
    let lane = row.lane;
    let visible = |l: usize| l < MAX_LANES;
    let color = lane_color(lane);
    let head = commit.badges.iter().any(|b| b.head);

    let lines = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (top, bottom) = (bounds.top(), bounds.bottom());
            let mid = top + (bottom - top) / 2.;
            let segments = row
                .top
                .iter()
                .map(|&(a, b)| (a, b, top, mid, a))
                .chain(row.bottom.iter().map(|&(a, b)| (a, b, mid, bottom, b)));
            for (from, to, y0, y1, tint) in segments {
                if !visible(from) || !visible(to) {
                    continue;
                }
                let (x0, x1) = (lane_x(bounds.left(), from), lane_x(bounds.left(), to));
                let mut path = PathBuilder::stroke(px(STROKE));
                path.move_to(point(x0, y0));
                if from == to {
                    path.line_to(point(x1, y1));
                } else {
                    // 위아래가 수직으로 이어지는 S자 곡선.
                    let half = (y1 - y0) / 2.;
                    path.cubic_bezier_to(point(x1, y1), point(x0, y0 + half), point(x1, y1 - half));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, lane_color(tint));
                }
            }
        },
    )
    .absolute()
    .inset_0();

    let with_avatar = ctx.graph.avatar_nodes[index];
    let dot = visible(lane).then(|| {
        let node = if with_avatar {
            div()
                .size(px(AVATAR + AVATAR_RING * 2.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(color)
                .child(avatar_circle(commit, avatar_of(&ctx.avatars, commit), AVATAR))
        } else {
            div().size(px(NODE)).rounded_full().bg(color)
        };
        let size = if with_avatar { AVATAR + AVATAR_RING * 2. } else { NODE };
        // 지금 체크아웃한 커밋은 2px 띄운 밝은 고리를 하나 더 두른다.
        let outer = if head { size + 8. } else { size };
        div()
            .absolute()
            .left(px(PAD + LANE * (lane as f32 + 0.5) - outer / 2.))
            .top(px((ROW - outer) / 2.))
            .size(px(outer))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .when(head, |d| d.border_2().border_color(theme::text()))
            .child(node)
    });

    div()
        .relative()
        .flex_shrink_0()
        .w(px(ctx.width))
        .h_full()
        .child(lines)
        .children(dot)
}

/// 브랜치·태그 이름표. 줄기 색으로 칠하고, 로컬·원격·태그를 아이콘으로 가린다. 우클릭하면 체크아웃·이름 복사.
fn badge(badge: &Badge, color: Rgba, ctx: &RowContext) -> impl IntoElement {
    let icons: &[&str] = match (badge.kind, badge.synced) {
        (RefKind::Local, true) => &["laptop", "cloud"],
        (RefKind::Local, false) => &["laptop"],
        (RefKind::Remote, _) => &["cloud"],
        (RefKind::Tag, _) => &["tag"],
        (RefKind::Detached, _) => &["circle-dot"],
    };
    let text = if badge.head {
        rgb(ON_LANE)
    } else {
        theme::text()
    };
    let (menu_badge, view, app) = (badge.clone(), ctx.view.clone(), ctx.app.clone());
    div()
        .flex_shrink_0()
        .max_w_full()
        .min_w(px(0.))
        .h(px(20.))
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(6.))
        .rounded(px(5.))
        .border_1()
        .border_color(color)
        .bg(if badge.head {
            color
        } else {
            faded(color, 0.22)
        })
        .text_size(px(11.))
        .text_color(text)
        .when(badge.head, |d| d.font_weight(FontWeight::BOLD))
        .on_mouse_down(MouseButton::Right, move |event, _, cx| {
            cx.stop_propagation();
            let entries = badge_menu(&menu_badge, &view);
            app.update(cx, |this, cx| this.open_menu(event.position, entries, cx))
                .ok();
        })
        .children(icons.iter().map(|name| icon(name, 11., text)))
        .child(div().min_w(px(0.)).truncate().child(badge.name.clone()))
}

fn badge_menu(badge: &Badge, view: &WeakEntity<GraphView>) -> Vec<menu::Entry<CozzleApp>> {
    let mut entries = Vec::new();
    if !badge.head && badge.kind != RefKind::Detached {
        let (badge, view) = (badge.clone(), view.clone());
        entries.push(item(
            tr_args("graph.menu.checkout_ref", &[("name", &badge.name)]),
            move |_: &mut CozzleApp, _, cx| {
                view.update(cx, |v, cx| v.checkout(&badge, cx)).ok();
            },
        ));
    }
    if badge.kind != RefKind::Detached {
        let label = if badge.kind == RefKind::Tag {
            tr("graph.menu.copy_tag")
        } else {
            tr("graph.menu.copy_branch")
        };
        entries.push(copy_entry(label, badge.name.clone()));
    }
    entries
}

/// 커밋 줄 우클릭 메뉴: 복사, 이 커밋 체크아웃, 여기서 브랜치 만들기, 이 줄 브랜치 체크아웃.
fn commit_menu(
    commit: &Commit,
    index: usize,
    view: &WeakEntity<GraphView>,
) -> Vec<menu::Entry<CozzleApp>> {
    let mut entries = vec![
        copy_entry(tr("graph.menu.copy_hash"), commit.hash.clone()),
        copy_entry(
            tr("graph.menu.copy_short_hash"),
            commit.hash.chars().take(7).collect(),
        ),
        copy_entry(tr("graph.menu.copy_subject"), commit.subject.clone()),
        separator(),
    ];
    let (hash, v) = (commit.hash.clone(), view.clone());
    entries.push(item(
        tr("graph.menu.checkout_commit"),
        move |_: &mut CozzleApp, _, cx| {
            v.update(cx, |v, cx| v.checkout_commit(hash.clone(), cx))
                .ok();
        },
    ));
    let v = view.clone();
    entries.push(item(
        tr("graph.menu.branch_here"),
        move |_: &mut CozzleApp, window, cx| {
            v.update(cx, |v, cx| {
                v.open(index, cx);
                if let Some(input) = &v.branch_input {
                    let focus = input.read(cx).focus_handle(cx);
                    focus.focus(window, cx);
                }
            })
            .ok();
        },
    ));
    let refs: Vec<_> = commit
        .badges
        .iter()
        .filter(|b| b.kind != RefKind::Detached)
        .collect();
    if !refs.is_empty() {
        entries.push(separator());
        for b in refs {
            if !b.head {
                let (badge, v) = (b.clone(), view.clone());
                entries.push(item(
                    tr_args("graph.menu.checkout_ref", &[("name", &b.name)]),
                    move |_: &mut CozzleApp, _, cx| {
                        v.update(cx, |v, cx| v.checkout(&badge, cx)).ok();
                    },
                ));
            }
            entries.push(copy_entry_owned(
                tr_args("graph.menu.copy_ref_name", &[("name", &b.name)]),
                b.name.clone(),
            ));
        }
    }
    entries
}

/// 브랜치/태그 열 한 칸. 첫 이름표만 보이고 나머지는 `+N`으로 접는다.
/// 넘치는 칸에 마우스를 올리면 그 자리에서 오른쪽으로 펼쳐 모든 이름표를 줄기 그림 위에 보인다.
fn refs_cell(commit: &Commit, index: usize, color: Rgba, ctx: &RowContext) -> impl IntoElement {
    let more = commit.badges.len().saturating_sub(1);
    let amount = ctx
        .refs
        .iter()
        .find(|(i, _)| *i == index)
        .map_or(0., |(_, a)| *a);
    let open = amount > 0.;
    let view = ctx.view.clone();
    let labels = div()
        .id(("graph-refs", index))
        .absolute()
        .left_0()
        .top(px((ROW - 26.) / 2.))
        .h(px(26.))
        .max_w(px(REFS_WIDTH + REFS_EXPAND * amount))
        .pl(px(12.))
        .pr(px(if open { 6. } else { 0. }))
        .flex()
        .items_center()
        .gap(px(4.))
        .overflow_hidden()
        .rounded(px(6.))
        .when(open, |d| {
            d.bg(theme::background())
                .border_1()
                .border_color(faded(theme::border(), amount))
                .shadow_lg()
        })
        .when(more > 0, |d| {
            d.on_hover(move |hovered, _, cx| {
                view.update(cx, |v, cx| v.hover_refs(index, *hovered, cx))
                    .ok();
            })
        })
        .map(|d| {
            if open {
                d.children(commit.badges.iter().map(|b| badge(b, color, ctx)))
            } else {
                d.children(commit.badges.first().map(|b| badge(b, color, ctx)))
            }
        })
        .when(more > 0 && !open, |d| {
            d.child(
                div()
                    .flex_shrink_0()
                    .h(px(20.))
                    .px(px(5.))
                    .flex()
                    .items_center()
                    .rounded(px(5.))
                    .bg(faded(color, 0.22))
                    .text_size(px(11.))
                    .text_color(theme::text_secondary())
                    .child(format!("+{more}")),
            )
        });
    div()
        .relative()
        .flex_shrink_0()
        .w(px(REFS_WIDTH))
        .h_full()
        // 펼친 칸은 줄기 그림보다 나중에 그려 위에 올라온다.
        .child(deferred(labels).with_priority(1))
}

fn graph_row(ctx: &RowContext, index: usize) -> AnyElement {
    let commit = &ctx.graph.commits[index];
    let color = lane_color(ctx.graph.rows[index].lane);
    let selected = ctx.selected == Some(index);
    let dimmed = ctx
        .hits
        .as_ref()
        .is_some_and(|hits| hits.get(index) != Some(&true));
    let merge = commit.parents.len() > 1;
    let (view, menu_view, app) = (ctx.view.clone(), ctx.view.clone(), ctx.app.clone());
    let menu_commit = commit.clone();

    div()
        .id(index)
        .h(px(ROW))
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.))
        .pr(px(16.))
        .when(dimmed, |d| d.opacity(0.35))
        .when(selected, |d| d.bg(faded(color, 0.18)))
        .when(!selected, |d| d.hover(|s| s.bg(theme::selection())))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            view.update(cx, |view, cx| view.toggle(index, cx)).ok();
        })
        .on_mouse_down(MouseButton::Right, move |event, _, cx| {
            let entries = commit_menu(&menu_commit, index, &menu_view);
            app.update(cx, |this, cx| this.open_menu(event.position, entries, cx))
                .ok();
        })
        .child(refs_cell(commit, index, color, ctx))
        .child(lanes(ctx, index))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .truncate()
                .text_color(if merge {
                    theme::text_muted()
                } else {
                    theme::text()
                })
                .child(commit.subject.clone()),
        )
        .child(
            div()
                .flex_shrink_0()
                .w(px(AUTHOR_WIDTH))
                .truncate()
                .text_color(theme::text_secondary())
                .child(commit.author.clone()),
        )
        .child(
            div()
                .flex_shrink_0()
                .w(px(DATE_WIDTH))
                .truncate()
                .text_color(theme::text_muted())
                .child(commit.when.clone()),
        )
        .child(
            div()
                .flex_shrink_0()
                .w(px(HASH_WIDTH))
                .font_family(theme::mono_font())
                .text_size(px(11.))
                .text_color(theme::text_muted())
                .child(commit.hash[..7.min(commit.hash.len())].to_owned()),
        )
        .into_any_element()
}

fn button(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(6.))
        .bg(theme::segment_track())
        .text_size(px(12.))
        .text_color(theme::text())
        .hover(|s| s.bg(theme::segment_on()))
}

impl GraphView {
    /// 고른 커밋의 해시·작성자·날짜·이름표·전체 메시지·바뀐 파일, 체크아웃과 브랜치 만들기.
    fn render_detail(
        &self,
        index: usize,
        ctx: &RowContext,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let commit = &self.graph.commits[index];
        let color = lane_color(self.graph.rows[index].lane);
        let muted = |text: String| div().text_color(theme::text_muted()).child(text);
        let ok_detail = self.detail.as_ref().and_then(|d| d.as_ref().ok());

        let top = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(avatar_circle(commit, avatar_of(&self.avatars, commit), 32.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(commit.subject.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .text_size(px(11.))
                            .text_color(theme::text_secondary())
                            .child(commit.author.clone())
                            .when_some(ok_detail, |d, detail| {
                                d.child(muted(format!("<{}>", detail.email)))
                                    .child(muted(detail.date.clone()))
                            })
                            .when(commit.parents.len() > 1, |d| {
                                d.child(muted(tr("graph.detail.merge").into()))
                            }),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .font_family(theme::mono_font())
                    .text_size(px(11.))
                    .text_color(theme::text_secondary())
                    .child(commit.hash.clone()),
            )
            .child(
                div()
                    .id("graph-detail-close")
                    .flex_shrink_0()
                    .p(px(4.))
                    .rounded(px(4.))
                    .hover(|s| s.bg(theme::selection()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            this.selected = None;
                            cx.notify();
                        }),
                    )
                    .child(icon("x", 14., theme::text_muted())),
            );

        let hash = commit.hash.clone();
        let actions = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_wrap()
                    .gap(px(4.))
                    .children(commit.badges.iter().map(|b| badge(b, color, ctx))),
            )
            .child(
                button("graph-checkout")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            this.checkout_commit(hash.clone(), cx)
                        }),
                    )
                    .child(tr("graph.detail.checkout")),
            )
            .children(
                self.branch_input
                    .as_ref()
                    .map(|input| div().w(px(200.)).flex_shrink_0().child(Input::new(input))),
            )
            .child(
                button("graph-branch")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                            this.create_branch(window, cx)
                        }),
                    )
                    .child(tr("graph.detail.create_branch")),
            );

        let body: AnyElement = match &self.detail {
            None => muted(tr("graph.detail.loading").into()).into_any_element(),
            Some(Err(error)) => {
                muted(tr_args("graph.detail.load_failed", &[("error", error)])).into_any_element()
            }
            Some(Ok(detail)) => {
                let message = detail
                    .message
                    .split_once('\n')
                    .map(|(_, rest)| rest.trim().to_owned())
                    .unwrap_or_default();
                let files = div()
                    .w(px(320.))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(muted(match detail.files.len() {
                        0 => tr("graph.detail.no_files").into(),
                        n => tr_args("graph.detail.files", &[("n", &n)]),
                    }))
                    .children(detail.files.iter().map(file_row));
                div()
                    .flex()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_color(theme::text_secondary())
                            .whitespace_normal()
                            .when(message.is_empty(), |d| {
                                d.text_color(theme::text_muted())
                                    .child(tr("graph.detail.no_body"))
                            })
                            .children(
                                message
                                    .lines()
                                    .map(|l| div().min_h(px(16.)).child(l.to_owned())),
                            ),
                    )
                    .child(files)
                    .into_any_element()
            }
        };

        div()
            .h(px(DETAIL_HEIGHT))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(14.))
            .border_t_2()
            .border_color(color)
            .bg(theme::inspector())
            .child(top)
            .child(actions)
            .child(
                div()
                    .id("graph-detail-body")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .text_size(px(12.))
                    .child(body),
            )
    }
}

fn file_row(file: &graph::FileChange) -> impl IntoElement {
    let count = |n: Option<u32>, sign: &str, color: Rgba| {
        div()
            .flex_shrink_0()
            .text_color(color)
            .child(n.map_or(tr("graph.detail.binary").into(), |n| format!("{sign}{n}")))
    };
    div()
        .flex()
        .gap(px(6.))
        .font_family(theme::mono_font())
        .text_size(px(11.))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .truncate()
                .text_color(theme::text_secondary())
                .child(file.path.clone()),
        )
        .child(count(file.added, "+", theme::added()))
        .when(file.deleted.is_some(), |d| {
            d.child(count(file.deleted, "−", theme::deleted()))
        })
}
