//! Git 그래프 탭 화면: 검색, 열 머리글, 브랜치/태그 열, 줄기 그림, 고른 커밋의 상세와 체크아웃·브랜치 만들기.
//! 되돌릴 수 없는 동작(reset, 강제 푸시, 브랜치 지우기)은 두지 않는다.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{CozzleApp, copy_entry, copy_entry_owned, icon, separator};
use crate::as_shown::Shown;
use crate::avatar;
use crate::git_ops::{self, NameKind, Op, PullMode, ResetMode, Rewrite};
use crate::graph::{self, Badge, Commit, Detail, Graph, RefKind};
use crate::i18n::{tr, tr_args};
use crate::menu::{self, DrawnAs as _, Menu, item};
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

/// Space between table cells and right padding of each row.
const CELL_GAP: f32 = 12.;
const ROW_PAD_RIGHT: f32 = 16.;
/// The subject takes the remaining width but never less than this; below it the table scrolls.
const SUBJECT_MIN: f32 = 140.;
const COL_MAX: f32 = 1200.;

type Avatars = Rc<HashMap<String, Arc<Image>>>;

/// A table column with a width the user can drag. The subject column fills what is left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Col {
    Refs,
    Graph,
    Author,
    Date,
    Hash,
}

impl Col {
    const ALL: [Col; 5] = [Col::Refs, Col::Graph, Col::Author, Col::Date, Col::Hash];

    fn key(self) -> &'static str {
        match self {
            Col::Refs => "refs",
            Col::Graph => "graph",
            Col::Author => "author",
            Col::Date => "date",
            Col::Hash => "hash",
        }
    }

    fn min(self) -> f32 {
        match self {
            Col::Refs => 60.,
            Col::Graph => 32.,
            Col::Author | Col::Date => 50.,
            Col::Hash => 56.,
        }
    }

    /// `graph` is the width that fits the lanes of the open history.
    fn default_width(self, graph: f32) -> f32 {
        match self {
            Col::Refs => REFS_WIDTH,
            Col::Graph => graph,
            Col::Author => AUTHOR_WIDTH,
            Col::Date => DATE_WIDTH,
            Col::Hash => HASH_WIDTH,
        }
    }

    /// Columns right of the subject are sized from their left edge, so the dragged boundary follows
    /// the pointer while the subject absorbs the difference.
    fn after_subject(self) -> bool {
        matches!(self, Col::Author | Col::Date | Col::Hash)
    }
}

/// Column widths the user dragged, shared by every graph tab and kept in the saved state.
/// `None` is the default width.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Columns([Option<f32>; 5]);

impl Columns {
    fn width(&self, col: Col, graph: f32) -> f32 {
        self.0[col as usize].unwrap_or_else(|| col.default_width(graph))
    }

    fn set(&mut self, col: Col, width: f32) {
        self.0[col as usize] = Some(width.clamp(col.min(), COL_MAX));
    }

    fn reset(&mut self, col: Col) {
        self.0[col as usize] = None;
    }

    /// Narrowest the table gets: below this the tab scrolls sideways instead of squeezing columns.
    fn min_table(&self, graph: f32) -> f32 {
        let fixed: f32 = Col::ALL.iter().map(|&c| self.width(c, graph)).sum();
        fixed + SUBJECT_MIN + CELL_GAP * Col::ALL.len() as f32 + ROW_PAD_RIGHT
    }

    /// Subject width in a table `available` wide. The layout gets it from flex; the state dump and
    /// tests use this.
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    fn subject(&self, graph: f32, available: f32) -> f32 {
        (available - self.min_table(graph) + SUBJECT_MIN).max(SUBJECT_MIN)
    }

    pub(crate) fn to_json(self) -> serde_json::Value {
        Col::ALL
            .iter()
            .filter_map(|&c| Some((c.key().to_owned(), self.0[c as usize]?.into())))
            .collect::<serde_json::Map<_, _>>()
            .into()
    }

    pub(crate) fn from_json(value: &serde_json::Value) -> Self {
        let mut columns = Self::default();
        for c in Col::ALL {
            if let Some(w) = value[c.key()].as_f64().filter(|w| w.is_finite()) {
                columns.set(c, w as f32);
            }
        }
        columns
    }
}

/// The column boundary being dragged.
struct ColResize;

/// Pointer x and column width when a boundary drag started.
#[derive(Clone, Copy)]
struct ColDrag {
    col: Col,
    x: f32,
    width: f32,
}

#[path = "conflict_view.rs"]
mod conflict_view;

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
    /// 검색어가 있으면 커밋마다 맞는지.
    hits: Option<Rc<Vec<bool>>>,
    /// 마지막 git 동작의 결과.
    notice: Option<Result<String, String>>,
    /// 상세 칸에서 방금 해시를 복사한 때. 잠깐 체크 표시를 보인다.
    hash_copied: Option<Instant>,
    /// 이 그래프를 띄운 탭.
    tab: usize,
    /// 탭 폴더 아래에서 찾은 저장소들. 있으면 머리에서 다른 것으로 바꿀 수 있다.
    repos: Vec<Repo>,
    /// 마우스를 올려 이름표를 모두 펼친 줄과 접히는 중인 줄.
    refs_open: Option<usize>,
    refs_closing: Option<usize>,
    refs_fold: Fold,
    /// 툴바가 보일 저장소 상태. 처음 읽기 전에는 None.
    status: Option<git_ops::Status>,
    /// 돌고 있는 git 동작 이름.
    busy: Option<String>,
    /// 당기기 방식을 메뉴에서 고르면 이 탭 동안 기억한다.
    pull_mode: Option<PullMode>,
    /// 툴바 아래의 확인·이름 칸.
    prompt: Option<Prompt>,
    /// Git looks whether the name in the prompt can be used.
    is_checking_name: bool,
    /// 고른 커밋과 작업 트리의 차이. 읽는 중이면 Some(None).
    compare: Option<Option<Result<Vec<graph::FileChange>, String>>>,
    /// 비교하는 다른 쪽(짧은 해시나 브랜치 이름). None이면 작업 트리.
    compare_to: Option<String>,
    /// "비교 대상으로 고르기"로 먼저 고른 커밋. 다른 커밋 메뉴에서 이것과 비교한다.
    compare_base: Option<String>,
    /// 마지막으로 저절로 가져오기를 시작한 때. 탭을 빠르게 오갈 때 다시 가져오지 않게 한다.
    last_fetch: Option<Instant>,
    /// 멈춘 합치기·리베이스 등과 충돌 파일.
    conflict: conflict_view::Ui,
    columns: Rc<std::cell::Cell<Columns>>,
    col_drag: Option<ColDrag>,
    /// Visible table width from the last frame, for the state dump.
    table_width: Rc<std::cell::Cell<f32>>,
}

/// 툴바 아래 한 줄로 묻는 것.
enum Prompt {
    /// 되돌리기 어려운 동작. `text`에 잃는 것을 적는다.
    Confirm {
        text: String,
        button: String,
        op: Op,
        shown: Shown,
    },
    Name {
        purpose: NamePurpose,
        input: Entity<InputState>,
        error: Option<String>,
    },
    /// 합치거나 고칠 커밋 메시지. `pushed`면 강제 푸시가 필요하다고 함께 적는다.
    Message {
        kind: Rewrite,
        hash: String,
        input: Entity<TextareaState>,
        pushed: bool,
        error: Option<String>,
        shown: Shown,
    },
}

#[derive(Clone)]
enum NamePurpose {
    NewBranch,
    BranchAt(String),
    TagAt(String),
    AnnotatedTagAt(String),
    Rename(String),
    /// `stash branch <이름> <stash>`. The name that was shown, and the stash's commit.
    StashBranch(String, String),
}

impl GraphView {
    /// 탭 폴더 아래 저장소가 여럿일 때 보고 있는 저장소 이름. 하나뿐이면 None.
    pub(crate) fn repo_name(&self) -> Option<String> {
        if self.repos.len() < 2 {
            return None;
        }
        Some(self.root.file_name()?.to_string_lossy().into_owned())
    }

    pub(crate) fn new(
        graph: Graph,
        root: PathBuf,
        tab: usize,
        repos: Vec<Repo>,
        app: WeakEntity<CozzleApp>,
        columns: Rc<std::cell::Cell<Columns>>,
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
            hits: None,
            notice: None,
            hash_copied: None,
            refs_open: None,
            refs_closing: None,
            refs_fold: Fold::default(),
            status: None,
            busy: None,
            pull_mode: None,
            prompt: None,
            is_checking_name: false,
            compare: None,
            compare_to: None,
            compare_base: None,
            last_fetch: None,
            conflict: Default::default(),
            columns,
            col_drag: None,
            table_width: Rc::default(),
        };
        view.load_avatars(cx);
        view.load_status(cx);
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
            .filter(|(e, _)| {
                !e.is_empty() && !self.avatars.contains_key(e) && seen.insert(e.clone())
            })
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
        self.compare = None;
        cx.notify();
        let (root, hash) = (self.root.clone(), self.graph.commits[index].hash.clone());
        cx.spawn(async move |this, cx| {
            let asked = hash.clone();
            let loaded = cx
                .background_spawn(async move { graph::detail(&root, &asked) })
                .await;
            this.update(cx, |this, cx| {
                // A reload can put another commit at the same row while this one was loading.
                let same = this.graph.commits.get(index).is_some_and(|c| c.hash == hash);
                if this.selected == Some(index) && same {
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

    /// 툴바에 보일 저장소 상태를 뒤에서 다시 읽는다.
    fn load_status(&mut self, cx: &mut Context<Self>) {
        self.reload_conflicts(cx);
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_spawn(async move { git_ops::status(&root) })
                .await;
            this.update(cx, |this, cx| {
                this.status = Some(status);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 그래프가 보이게 됐을 때(탭을 열거나 고르거나, 가려졌던 칸·워크스페이스가 다시 보이거나, 창이 다시 앞에 올 때)
    /// 뒤에서 가져오고 그래프·상태를 다시 읽는다. 다른 동작이 돌거나 확인 칸이 열려 있거나 방금 가져왔으면 건너뛴다.
    /// 실패(오프라인·인증)는 툴바 아래 한 줄로만 알린다.
    pub(crate) fn auto_fetch(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let blocked = self.busy.is_some() || self.prompt.is_some();
        if !git_ops::fetch_due(self.last_fetch, now, blocked) {
            return;
        }
        self.last_fetch = Some(now);
        self.busy = Some(tr("graph.action.fetch").into());
        cx.notify();
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let (fetched, commits, status) = cx
                .background_spawn(async move {
                    let fetched = git_ops::quiet_fetch(&root);
                    (fetched, graph::load(&root), git_ops::status(&root))
                })
                .await;
            this.update(cx, |this, cx| {
                this.busy = None;
                this.status = Some(status);
                // 바뀐 것이 없으면 고른 커밋과 상세를 그대로 둔다.
                if let Ok(commits) = commits
                    && commits != this.graph.commits
                {
                    this.replace_graph(commits, cx);
                }
                this.notice = fetched.err().map(Err);
                this.reload_conflicts(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn replace_graph(&mut self, commits: Vec<Commit>, cx: &mut Context<Self>) {
        self.graph = Rc::new(Graph::new(commits));
        self.selected = None;
        self.detail = None;
        self.compare = None;
        self.refs_open = None;
        self.refs_closing = None;
        self.refresh_hits(cx);
        self.load_avatars(cx);
    }

    /// git 동작을 뒤에서 돌리고 그래프와 상태를 다시 읽는다. 성공은 알림으로, 실패는 툴바 아래 한 줄로 보인다.
    /// 다른 동작이 도는 동안에는 받지 않는다.
    fn run_op(&mut self, op: Op, label: String, cx: &mut Context<Self>) {
        self.run_shown(op, label, self.shown(), cx);
    }

    /// The checkout as this view shows it now.
    fn shown(&self) -> Shown {
        let head = self.graph.commits.iter().find(|c| c.badges.iter().any(|b| b.head));
        // The rows can be there before the status is.
        let on_row = || {
            let badge = head?.badges.iter().find(|b| b.head && b.kind == RefKind::Local)?;
            Some(badge.name.clone())
        };
        Shown {
            branch: if self.status.is_some() { self.current_branch() } else { on_row() },
            // An old branch can lie below the rows that were read.
            head: head
                .map(|c| c.hash.clone())
                .or_else(|| self.status.as_ref().and_then(|s| s.head.clone())),
            tip: None,
        }
    }

    /// `run_op`, unless the repository is no longer what `shown` says.
    fn run_shown(&mut self, op: Op, label: String, shown: Shown, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        if let Err(error) = crate::conflicts::check_place(&self.root, &op) {
            self.prompt = None;
            self.notice = Some(Err(error));
            return cx.notify();
        }
        self.busy = Some(label.clone());
        let asked = self.prompt.take();
        self.notice = None;
        cx.notify();
        let (root, tab) = (self.root.clone(), self.tab);
        cx.spawn(async move |this, cx| {
            let (result, commits, status, (state, after, refused)) = cx
                .background_spawn(async move {
                    // Remote actions fetch first and stop with the fetch error when it fails. A repository with
                    // connection settings of its own is not fetched here: the action itself, which the user
                    // started, uses them.
                    let fetched = if op.fetch_first() && !git_ops::connects_its_own_way(&root) {
                        git_ops::quiet_fetch(&root)
                    } else {
                        Ok(())
                    };
                    // 합치는 동작은 충돌을 줄이는 설정으로 돌리고, 멈추면 확실한 덩어리를 저절로 푼다.
                    let needs_remote = op.needs_remote();
                    let (result, after, refused) = match (fetched, shown.settle(&root, op)) {
                        (Err(error), _) if needs_remote => (Err(error), Default::default(), false),
                        (_, Err(error)) => (Err(error), Default::default(), true),
                        (_, Ok(op)) => {
                            let (result, after) = crate::conflicts::run(&root, &op);
                            (result, after, false)
                        }
                    };
                    let state = crate::conflicts::load(&root);
                    (
                        result,
                        graph::load(&root),
                        git_ops::status(&root),
                        (state, after, refused),
                    )
                })
                .await;
            this.update(cx, |this, cx| {
                this.busy = None;
                this.status = Some(status);
                if let Ok(commits) = commits {
                    this.replace_graph(commits, cx);
                }
                // A refusal keeps the commit message that was typed.
                if refused && this.prompt.is_none() && matches!(asked, Some(Prompt::Message { .. })) {
                    this.prompt = asked;
                }
                match result {
                    Ok(out) => {
                        let title = tr_args("graph.done", &[("action", &label)]);
                        this.notice = Some(Ok(title.clone()));
                        this.app
                            .update(cx, |app, cx| {
                                app.alert_at(
                                    Some(crate::notify::Target::Tab(tab)),
                                    title,
                                    out,
                                    false,
                                );
                                cx.notify();
                            })
                            .ok();
                    }
                    // 충돌로 멈췄으면 오류 대신 충돌 띠가 보인다.
                    Err(_) if state.active() && !refused => {}
                    Err(error) => this.notice = Some(Err(error)),
                }
                this.set_conflicts(state, Some(after), cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 되돌리기 어려운 동작은 툴바 아래에 잃는 것을 적고 한 번 더 누르게 한다.
    fn confirm(&mut self, text: String, button: String, op: Op, cx: &mut Context<Self>) {
        self.confirm_shown(text, button, op, self.shown(), cx);
    }

    fn confirm_shown(&mut self, text: String, button: String, op: Op, shown: Shown, cx: &mut Context<Self>) {
        self.prompt = Some(Prompt::Confirm { text, button, op, shown });
        cx.notify();
    }

    /// 이름을 받는 칸을 툴바 아래에 연다.
    fn ask_name(&mut self, purpose: NamePurpose, window: &mut Window, cx: &mut Context<Self>) {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("graph.name.placeholder")));
        if let NamePurpose::Rename(old) = &purpose {
            input.update(cx, |state, cx| state.set_value(old.clone(), window, cx));
        }
        cx.subscribe_in(&input, window, |this, _, event, _, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.submit_name(cx);
            }
        })
        .detach();
        input.read(cx).focus_handle(cx).focus(window, cx);
        self.prompt = Some(Prompt::Name {
            purpose,
            input,
            error: None,
        });
        cx.notify();
    }

    fn submit_name(&mut self, cx: &mut Context<Self>) {
        let Some(Prompt::Name { purpose, input, .. }) = &self.prompt else {
            return;
        };
        if self.is_checking_name {
            return;
        }
        let (purpose, input) = (purpose.clone(), input.clone());
        let name = input.read(cx).value().trim().to_owned();
        let kind = if matches!(
            purpose,
            NamePurpose::TagAt(_) | NamePurpose::AnnotatedTagAt(_)
        ) {
            NameKind::Tag
        } else {
            NameKind::Branch
        };
        self.is_checking_name = true;
        cx.notify();
        let (root, shown) = (self.root.clone(), self.shown());
        let (at, asked) = (root.clone(), name.clone());
        let check = cx.background_spawn(async move { git_ops::check_name(&at, &asked, kind) });
        cx.spawn(async move |this, cx| {
            let checked = check.await;
            this.update(cx, |this, cx| {
                this.is_checking_name = false;
                cx.notify();
                let is_same_repo = this.root == root;
                // The prompt may be closed by now, or another one open.
                let Some(Prompt::Name { error, .. }) =
                    this.prompt.as_mut().filter(|p| is_same_repo && matches!(p, Prompt::Name { input: open, .. } if *open == input))
                else {
                    return;
                };
                match checked {
                    Err(reason) => *error = Some(reason),
                    Ok(()) => this.run_named(purpose, name, shown, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Runs what the name prompt was for. `shown` is the checkout the user saw when they sent the name.
    fn run_named(&mut self, purpose: NamePurpose, name: String, shown: Shown, cx: &mut Context<Self>) {
        let (op, label) = match purpose {
            NamePurpose::NewBranch => (Op::NewBranch(name.clone()), tr("graph.action.branch")),
            NamePurpose::BranchAt(hash) => (
                Op::BranchAt {
                    name: name.clone(),
                    hash,
                },
                tr("graph.action.branch"),
            ),
            NamePurpose::TagAt(hash) => (
                Op::TagAt {
                    name: name.clone(),
                    hash,
                },
                tr("graph.menu.create_tag"),
            ),
            NamePurpose::AnnotatedTagAt(hash) => (
                Op::AnnotatedTagAt {
                    name: name.clone(),
                    hash,
                },
                tr("graph.menu.create_tag"),
            ),
            NamePurpose::Rename(from) => (
                Op::Rename {
                    from,
                    to: name.clone(),
                },
                tr("graph.menu.rename"),
            ),
            NamePurpose::StashBranch(_, stash) => (
                Op::StashBranch {
                    name: name.clone(),
                    stash,
                },
                tr("graph.action.branch"),
            ),
        };
        self.run_shown(op, format!("{} {name}", label.trim_end_matches('…')), shown, cx);
    }

    fn dirty(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.dirty)
    }

    fn current_branch(&self) -> Option<String> {
        self.status.as_ref().and_then(|s| s.branch.clone())
    }

    fn checkout(&mut self, badge: &Badge, cx: &mut Context<Self>) {
        let name = badge.name.clone();
        let op = match badge.kind {
            RefKind::Local => Op::Checkout(name.clone()),
            // 원격 브랜치는 같은 이름의 로컬 브랜치를 만들어 따라가게 한다.
            RefKind::Remote => Op::Track(name.clone()),
            RefKind::Tag => Op::CheckoutDetached(name.clone()),
            RefKind::Detached | RefKind::Stash => return,
        };
        let label = tr_args("graph.menu.checkout_ref", &[("name", &name)]);
        if self.dirty() {
            let text = format!(
                "{} {}",
                tr_args("graph.confirm.checkout_ref", &[("name", &name)]),
                tr("graph.confirm.dirty")
            );
            self.confirm(text, tr("graph.detail.checkout_short").into(), op, cx);
        } else {
            self.run_op(op, label, cx);
        }
    }

    fn checkout_commit(&mut self, hash: String, cx: &mut Context<Self>) {
        let short: String = hash.chars().take(7).collect();
        let mut text = tr_args("graph.confirm.checkout_detached", &[("hash", &short)]);
        if self.dirty() {
            text = format!("{text} {}", tr("graph.confirm.dirty"));
        }
        self.confirm(
            text,
            tr("graph.detail.checkout_short").into(),
            Op::CheckoutDetached(hash),
            cx,
        );
    }

    fn reset(&mut self, mode: ResetMode, hash: String, shown: Shown, cx: &mut Context<Self>) {
        let short: String = hash.chars().take(7).collect();
        let op = Op::Reset { mode, hash };
        let label = tr("graph.menu.reset").to_owned();
        if mode == ResetMode::Hard {
            let branch = shown.branch.clone().unwrap_or_else(|| "HEAD".into());
            let text = tr_args(
                "graph.confirm.reset_hard",
                &[("branch", &branch), ("hash", &short)],
            );
            self.confirm_shown(text, tr("graph.button.reset").into(), op, shown, cx);
        } else {
            self.run_shown(op, label, shown, cx);
        }
    }

    /// 지우기 전에 HEAD에 합쳐졌는지 뒤에서 보고, 안 합쳐졌으면 잃는 커밋을 알리고 강제로 지운다.
    fn delete_branch(&mut self, name: String, cx: &mut Context<Self>) {
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let check = name.clone();
            let (tip, merged) = cx
                .background_spawn(async move {
                    // The tip first: a commit after it makes the question stale, not the answer.
                    (crate::as_shown::tip(&root, &check), git_ops::merged(&root, &check))
                })
                .await;
            this.update(cx, |this, cx| {
                let key = if merged {
                    "graph.confirm.delete_branch"
                } else {
                    "graph.confirm.delete_unmerged"
                };
                let text = tr_args(key, &[("name", &name)]);
                let op = Op::DeleteBranch {
                    name,
                    force: !merged,
                };
                let shown = Shown { tip, ..this.shown() };
                this.confirm_shown(text, tr("graph.button.delete").into(), op, shown, cx);
            })
            .ok();
        })
        .detach();
    }

    /// 상세 패널의 바뀐 파일 목록을 이 커밋과 `to`(없으면 작업 트리)의 차이로 바꾼다.
    fn compare(&mut self, index: usize, to: Option<String>, cx: &mut Context<Self>) {
        self.open(index, cx);
        self.compare = Some(None);
        self.compare_to = to.as_deref().map(|t| {
            if t.len() == 40 {
                short(t)
            } else {
                t.to_owned()
            }
        });
        cx.notify();
        let (root, hash) = (self.root.clone(), self.graph.commits[index].hash.clone());
        cx.spawn(async move |this, cx| {
            let files = cx
                .background_spawn(async move { graph::compare(&root, &hash, to.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                if this.selected == Some(index) && this.compare.is_some() {
                    this.compare = Some(Some(files));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// `compare` for a commit picked in a menu. The rows can have moved since the menu opened.
    fn compare_commit(&mut self, hash: &str, to: Option<String>, cx: &mut Context<Self>) -> bool {
        let Some(index) = self.graph.commits.iter().position(|c| c.hash == hash) else {
            self.notice = Some(Err(tr("graph.error.gone").into()));
            cx.notify();
            return false;
        };
        self.compare(index, to, cx);
        true
    }

    /// Compare Side by Side: select that commit and list its changes against the working tree.
    pub(crate) fn compare_hash(&mut self, hash: &str, cx: &mut Context<Self>) {
        if let Some(index) = self.graph.commits.iter().position(|c| c.hash == hash) {
            self.compare(index, None, cx);
            self.scroll.scroll_to_item(index, ScrollStrategy::Center);
        }
    }

    /// 소스 제어 패널을 열고 이 저장소의 커밋 칸에 포커스를 준다.
    fn open_commit_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (root, app) = (self.root.clone(), self.app.clone());
        // 앱이 이 화면을 그리거나 고치는 도중일 수 있어 다음 차례에 연다.
        window.defer(cx, move |window, cx| {
            app.update(cx, |app, cx| app.focus_commit_box(root, window, cx))
                .ok();
        });
    }

    fn copy_message(&mut self, hash: String, cx: &mut Context<Self>) {
        let root = self.root.clone();
        cx.spawn(async move |_, cx| {
            let message = cx
                .background_spawn(async move { git_ops::message(&root, &hash) })
                .await;
            if let Some(message) = message {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(message)));
            }
        })
        .detach();
    }

    /// 커밋 지우기·합치기·메시지 고치기. 뒤에서 할 수 있는지 먼저 보고, 지우기는 확인을, 나머지는 메시지 칸을 연다.
    fn rewrite(
        &mut self,
        kind: Rewrite,
        hash: String,
        shown: Shown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let plan = cx
                .background_spawn(async move { git_ops::plan_rewrite(&root, kind, &hash) })
                .await;
            this.update_in(cx, |this, window, cx| {
                let plan = match plan {
                    Ok(plan) => plan,
                    Err(error) => {
                        this.notice = Some(Err(error));
                        cx.notify();
                        return;
                    }
                };
                let hash = plan.hash.clone();
                if kind == Rewrite::Drop {
                    let mut text = tr_args("graph.confirm.drop", &[("hash", &short(&hash))]);
                    if plan.pushed {
                        text = format!("{text} {}", tr("graph.confirm.pushed"));
                    }
                    let op = Op::Rewrite {
                        kind,
                        hash,
                        message: None,
                    };
                    this.confirm_shown(text, tr("graph.button.drop").into(), op, shown, cx);
                    return;
                }
                let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 8));
                input.update(cx, |state, cx| {
                    state.set_value(plan.message.clone(), window, cx)
                });
                cx.subscribe(&input, |this, _, event, cx| {
                    if let InputEvent::PressEnter {
                        secondary: true, ..
                    } = event
                    {
                        this.submit_message(cx);
                    }
                })
                .detach();
                input.read(cx).focus_handle(cx).focus(window, cx);
                this.prompt = Some(Prompt::Message {
                    kind,
                    hash,
                    input,
                    pushed: plan.pushed,
                    error: None,
                    shown,
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn submit_message(&mut self, cx: &mut Context<Self>) {
        let Some(Prompt::Message {
            kind, hash, input, shown, ..
        }) = &self.prompt
        else {
            return;
        };
        let message = input.read(cx).value().trim().to_owned();
        if message.is_empty() {
            if let Some(Prompt::Message { error, .. }) = &mut self.prompt {
                *error = Some(tr("graph.error.message_empty").into());
            }
            cx.notify();
            return;
        }
        let (kind, hash, shown) = (*kind, hash.clone(), shown.clone());
        let label = tr(if kind == Rewrite::Squash {
            "graph.button.squash"
        } else {
            "graph.button.reword"
        });
        let op = Op::Rewrite {
            kind,
            hash,
            message: Some(message),
        };
        self.run_shown(op, label.into(), shown, cx);
    }

    /// `hash`가 지금 체크아웃한 커밋에서 닿는(현재 브랜치에 든) 커밋인지. 읽은 그래프 안에서만 본다.
    fn on_head(&self, hash: &str) -> bool {
        let commits: HashMap<&str, &Commit> = self
            .graph
            .commits
            .iter()
            .map(|c| (c.hash.as_str(), c))
            .collect();
        let Some(head) = self
            .graph
            .commits
            .iter()
            .find(|c| c.badges.iter().any(|b| b.head))
        else {
            return false;
        };
        let mut seen = std::collections::HashSet::new();
        let mut todo = vec![head.hash.as_str()];
        while let Some(h) = todo.pop() {
            if h == hash {
                return true;
            }
            if seen.insert(h)
                && let Some(c) = commits.get(h)
            {
                todo.extend(c.parents.iter().map(String::as_str));
            }
        }
        false
    }

    /// 화면 확인용 상태. 줄마다 제목·작성자·점 모양·줄기 색·이미지를 받았는지·이름표·펼침 정도.
    #[cfg_attr(not(debug_assertions), allow(dead_code))] // debug-build test input and state dumps only
    pub(crate) fn debug_state(&self, cx: &App) -> serde_json::Value {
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
            "columns": self.columns_debug(),
            "toolbar": self.actions().iter().map(|a| serde_json::json!({
                "id": a.id, "label": a.label, "enabled": a.enabled,
            })).collect::<Vec<_>>(),
            "pull_mode": format!("{:?}", self.pull_mode()),
            "busy": self.busy,
            "prompt": self.prompt.as_ref().map(|p| match p {
                Prompt::Confirm { text, button, op, .. } => serde_json::json!({
                    "confirm": text, "button": button, "args": op.args().ok(),
                }),
                Prompt::Name { input, error, .. } => serde_json::json!({
                    "name": input.read(cx).value().to_string(), "error": error,
                }),
                Prompt::Message { kind, input, pushed, error, .. } => serde_json::json!({
                    "rewrite": format!("{kind:?}"), "message": input.read(cx).value().to_string(),
                    "pushed": pushed, "error": error,
                }),
            }),
            "status": self.status.as_ref().map(|s| serde_json::json!({
                "branch": s.branch, "upstream": s.upstream, "ahead": s.ahead,
                "behind": s.behind, "stashes": s.stashes, "dirty": s.dirty,
                "remote": s.remote, "web": s.hosting.as_ref().map(crate::forge::Slug::home), "rebasing": s.rebasing,
            })),
            "compare": self.compare.as_ref().map(|c| match c {
                Some(Ok(files)) => serde_json::json!(files.iter().map(|f| f.path.clone()).collect::<Vec<_>>()),
                Some(Err(e)) => serde_json::json!({ "error": e }),
                None => serde_json::json!("loading"),
            }),
            "conflicts": self.conflict_debug(),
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

    /// Column widths for the state dump; `subject` is what the last frame's table gave it.
    #[cfg_attr(not(debug_assertions), allow(dead_code))] // debug-build test input and state dumps only
    fn columns_debug(&self) -> serde_json::Value {
        let (columns, graph) = (self.columns.get(), self.graph_width());
        let table = self.table_width.get();
        let mut widths = serde_json::Map::new();
        for c in Col::ALL {
            widths.insert(c.key().into(), columns.width(c, graph).into());
        }
        widths.insert("subject".into(), columns.subject(graph, table).into());
        serde_json::json!({
            "widths": widths, "table": table, "min_table": columns.min_table(graph),
            "scrolls": table < columns.min_table(graph),
        })
    }

    /// Widths of the dragged columns, indexed by `Col`.
    fn col_widths(&self) -> [f32; 5] {
        let (columns, graph) = (self.columns.get(), self.graph_width());
        Col::ALL.map(|c| columns.width(c, graph))
    }

    fn drag_column(
        &mut self,
        event: &DragMoveEvent<ColResize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.col_drag else {
            return;
        };
        let dx = f32::from(event.event.position.x) - drag.x;
        let width = if drag.col.after_subject() {
            drag.width - dx
        } else {
            drag.width + dx
        };
        let mut columns = self.columns.get();
        columns.set(drag.col, width);
        if columns != self.columns.get() {
            self.columns.set(columns);
            cx.notify();
        }
    }

    /// Column titles on one line each, with a drag handle on every boundary of a sized column.
    /// Double-clicking a handle puts that column back to its default width.
    fn render_header(&self, cols: &[f32; 5], cx: &mut Context<Self>) -> impl IntoElement {
        let cell = |text: &'static str| {
            div()
                .relative()
                .flex_shrink_0()
                .h_full()
                .flex()
                .items_center()
                .text_size(px(11.))
                .text_color(theme::text_muted())
                .child(div().min_w(px(0.)).truncate().child(text))
        };
        let sized = |col: Col, text: &'static str| {
            let width = cols[col as usize];
            let group = SharedString::from(format!("graph-col-{}", col.key()));
            let handle = div()
                .id(group.clone())
                .group(group.clone())
                .absolute()
                .top_0()
                .bottom_0()
                // Centred in the gap between the two cells.
                .map(|d| {
                    let edge = -(CELL_GAP + HANDLE) / 2.;
                    if col.after_subject() {
                        d.left(px(edge))
                    } else {
                        d.right(px(edge))
                    }
                })
                .w(px(HANDLE))
                .flex()
                .justify_center()
                .cursor_col_resize()
                .child(
                    div()
                        .w(px(2.))
                        .h_full()
                        .group_hover(group, |s| s.bg(theme::accent())),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, _| {
                        this.col_drag = Some(ColDrag {
                            col,
                            x: f32::from(event.position.x),
                            width,
                        });
                    }),
                )
                .on_drag(ColResize, |_, _, _, cx| cx.new(|_| super::NoPreview))
                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    if event.click_count() == 2 {
                        let mut columns = this.columns.get();
                        columns.reset(col);
                        this.columns.set(columns);
                        cx.notify();
                    }
                }));
            cell(text).w(px(width)).child(handle)
        };
        div()
            .h(px(26.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(CELL_GAP))
            .pr(px(ROW_PAD_RIGHT))
            .border_b_1()
            .border_color(theme::border())
            .child(sized(Col::Refs, tr("graph.col.refs")).pl(px(12.)))
            .child(sized(Col::Graph, tr("graph.col.graph")).pl(px(PAD)))
            .child(
                cell(tr("graph.col.subject"))
                    .flex_1()
                    .min_w(px(SUBJECT_MIN)),
            )
            .child(sized(Col::Author, tr("graph.col.author")))
            .child(sized(Col::Date, tr("graph.col.date")))
            .child(sized(Col::Hash, tr("graph.col.hash")))
    }
}

/// Width of a column boundary handle.
const HANDLE: f32 = 8.;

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
            cols: self.col_widths(),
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
        // Sideways swipes belong to the table's own sideways scroll, not to the list.
        let mut list = list;
        list.interactivity().base_style.restrict_scroll_to_axis = Some(true);
        let min_table = self.columns.get().min_table(self.graph_width());
        let table_width = self.table_width.clone();
        let table = div()
            .id("graph-table")
            .relative()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .on_drag_move(cx.listener(Self::drag_column))
            .child(
                canvas(
                    move |bounds, _, _| table_width.set(f32::from(bounds.size.width)),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .min_w(px(min_table))
                    .flex()
                    .flex_col()
                    .child(self.render_header(&ctx.cols, cx))
                    .child(list),
            );

        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .child(self.render_toolbar(cx))
            .children(self.render_strip(cx))
            .children(self.render_conflicts(cx))
            // 충돌 띠가 있으면 거기 이어 가기·중단이 있으니 리베이스 알림 줄은 띄우지 않는다.
            .when(!self.has_conflict_banner(), |el| {
                el.children(self.render_rebase_note(cx))
            })
            .map(|el| match self.render_conflict_file(cx) {
                Some(view) => el.child(view),
                None => el
                    .child(table)
                    .when_some(self.selected, |el, index| {
                        el.child(self.render_detail(index, &ctx, cx))
                    }),
            })
            .into_any_element()
    }
}

/// 툴바 단추 하나의 상태. 화면 확인용 덤프에도 쓴다.
struct Action {
    id: &'static str,
    icon: &'static str,
    label: String,
    enabled: bool,
}

/// 검색 칸, 맞은 수, git 동작 단추. 그 아래 줄에 확인·이름 칸·진행·오류를 보인다.
impl GraphView {
    fn pull_mode(&self) -> PullMode {
        self.pull_mode
            .or(self.status.as_ref().and_then(|s| s.pull))
            .unwrap_or(PullMode::Merge)
    }

    fn actions(&self) -> Vec<Action> {
        let s = self.status.clone().unwrap_or_default();
        let idle = self.busy.is_none();
        let count = |label: &str, arrow: &str, n: usize| {
            if n > 0 {
                format!("{label} {arrow}{n}")
            } else {
                label.to_owned()
            }
        };
        let publish = s.branch.is_some() && s.upstream.is_none();
        vec![
            Action {
                id: "fetch",
                icon: "arrow-down-to-line",
                label: tr("graph.action.fetch").into(),
                enabled: idle && s.remote.is_some(),
            },
            Action {
                id: "pull",
                icon: "arrow-down",
                label: count(tr("graph.action.pull"), "↓", s.behind),
                enabled: idle && s.upstream.is_some(),
            },
            Action {
                id: "push",
                icon: "arrow-up",
                label: if publish {
                    tr("graph.action.publish").into()
                } else {
                    count(tr("graph.action.push"), "↑", s.ahead)
                },
                enabled: idle
                    && if publish {
                        s.remote.is_some()
                    } else {
                        s.upstream.is_some() && s.ahead > 0
                    },
            },
            Action {
                id: "branch",
                icon: "git-branch-plus",
                label: tr("graph.action.branch").into(),
                enabled: idle,
            },
            Action {
                id: "stash",
                icon: "archive",
                label: tr("graph.action.stash").into(),
                enabled: idle && s.dirty,
            },
            Action {
                id: "pop",
                icon: "archive-restore",
                label: tr("graph.action.pop").into(),
                enabled: idle && s.stashes > 0,
            },
            Action {
                id: "commit",
                icon: "git-commit-horizontal",
                label: tr("graph.action.commit").into(),
                enabled: true,
            },
        ]
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        if let Some(Prompt::Confirm { op, button, shown, .. }) = self.prompt.take() {
            self.run_shown(op, button, shown, cx);
        }
    }

    /// 화면 확인용(`COZZLE_TEST_INPUT` `graph-click`): 툴바 단추·확인·이름 칸 단추를 누른 것과 같다.
    #[cfg_attr(not(debug_assertions), allow(dead_code))] // debug-build test input and state dumps only
    pub(crate) fn debug_click(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match id {
            "confirm" => self.accept(cx),
            "cancel" => self.prompt = None,
            "name-go" => self.submit_name(cx),
            "message-go" => self.submit_message(cx),
            "rebase-continue" => {
                self.run_op(Op::RebaseContinue, tr("graph.rebase.continue").into(), cx)
            }
            "rebase-abort" => self.run_op(Op::RebaseAbort, tr("graph.rebase.abort").into(), cx),
            _ => match self.actions().iter().find(|a| a.id == id) {
                Some(a) if a.enabled => self.press(id, window, cx),
                _ => return false,
            },
        }
        cx.notify();
        true
    }

    fn press(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.status.clone().unwrap_or_default();
        match id {
            "fetch" => self.run_op(Op::Fetch, tr("graph.action.fetch").into(), cx),
            "pull" => self.run_op(
                Op::Pull(self.pull_mode()),
                tr("graph.action.pull").into(),
                cx,
            ),
            "push" => match (&s.upstream, &s.remote, &s.branch) {
                (None, Some(remote), Some(branch)) => self.run_op(
                    Op::Publish {
                        remote: remote.clone(),
                        branch: branch.clone(),
                    },
                    tr("graph.action.publish").into(),
                    cx,
                ),
                _ => self.run_op(Op::Push, tr("graph.action.push").into(), cx),
            },
            "branch" => self.ask_name(NamePurpose::NewBranch, window, cx),
            "stash" => self.run_op(Op::Stash, tr("graph.action.stash").into(), cx),
            "pop" => self.run_op(Op::Pop, tr("graph.action.pop").into(), cx),
            "commit" => self.open_commit_box(window, cx),
            _ => {}
        }
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self
            .hits
            .as_ref()
            .map(|hits| hits.iter().filter(|h| **h).count());
        let (view, app) = (cx.entity().downgrade(), self.app.clone());
        let mode = self.pull_mode();
        let buttons = self.actions().into_iter().map(|a| {
            let id = a.id;
            let color = if a.enabled {
                theme::text()
            } else {
                theme::text_muted()
            };
            let main = div()
                .id(SharedString::from(format!("graph-{id}")))
                .h(px(26.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(5.))
                .rounded(px(6.))
                .text_size(px(12.))
                .text_color(color)
                .whitespace_nowrap()
                .child(icon(a.icon, 13., color))
                .child(a.label)
                .when(a.enabled, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(theme::control_hover()))
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.press(id, window, cx)),
                        )
                });
            // 당기기는 오른쪽 화살표로 방식을 고른다. 고르면 그 방식으로 바로 당긴다.
            let chooser = (id == "pull" && a.enabled).then(|| {
                let (view, app) = (view.clone(), app.clone());
                let control = ("graph-pull-mode", self.tab);
                let (place, probe) = menu::place_probe();
                div()
                    .id("graph-pull-mode")
                    .h(px(26.))
                    .px(px(3.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::control_hover()))
                    .child(icon("chevron-down", 12., theme::text_muted()))
                    .child(probe)
                    .drawn_as(|| "graph-pull-mode".into())
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        let entries = PullMode::ALL
                            .iter()
                            .map(|&m| {
                                let view = view.clone();
                                let entry = item(
                                    m.label(),
                                    move |_: &mut CozzleApp, _, cx| {
                                        view.update(cx, |v, cx| {
                                            v.pull_mode = Some(m);
                                            v.run_op(
                                                Op::Pull(m),
                                                tr("graph.action.pull").into(),
                                                cx,
                                            );
                                        })
                                        .ok();
                                    },
                                );
                                menu::checked(entry, m == mode)
                            })
                            .collect();
                        let menu = Menu::below_left(place.get(), entries);
                        app.update(cx, |this, cx| this.open_control_menu(control, menu, cx))
                            .ok();
                    })
            });
            div().flex().items_center().child(main).children(chooser)
        });
        // A narrow tab scrolls the toolbar sideways so every button stays reachable.
        div()
            .id("graph-toolbar")
            .overflow_x_scroll()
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
                    .map(|search| div().w(px(260.)).flex_shrink_0().child(Input::new(search))),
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
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .children(buttons),
            )
    }

    /// 툴바 아래 한 줄: 확인, 이름 칸, 진행 중, 마지막 오류 중 하나.
    fn render_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let bar = || {
            div()
                .flex_shrink_0()
                .min_h(px(36.))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(5.))
                .border_t_1()
                .border_color(theme::border())
                .text_size(px(12.))
        };
        let cancel = |cx: &mut Context<Self>| {
            button("graph-prompt-cancel")
                .child(tr("common.cancel"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.prompt = None;
                    cx.notify();
                }))
        };
        if let Some(prompt) = &self.prompt {
            return Some(match prompt {
                Prompt::Confirm {
                    text,
                    button: label,
                    ..
                } => bar()
                    .child(icon("triangle-alert", 14., theme::deleted()))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .whitespace_normal()
                            .child(text.clone()),
                    )
                    .child(cancel(cx))
                    .child(
                        div()
                            .id("graph-confirm")
                            .flex_shrink_0()
                            .h(px(26.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(6.))
                            .bg(theme::deleted())
                            .text_color(rgb(0xFFFFFF))
                            .cursor_pointer()
                            .child(label.clone())
                            .on_click(cx.listener(|this, _, _, cx| this.accept(cx))),
                    )
                    .into_any_element(),
                Prompt::Name {
                    purpose,
                    input,
                    error,
                } => {
                    let (title, go) = match purpose {
                        NamePurpose::NewBranch => (
                            tr("graph.name.new_branch").to_owned(),
                            tr("graph.name.create"),
                        ),
                        NamePurpose::BranchAt(h) => (
                            tr_args("graph.name.branch_at", &[("hash", &short(h))]),
                            tr("graph.name.create"),
                        ),
                        NamePurpose::TagAt(h) | NamePurpose::AnnotatedTagAt(h) => (
                            tr_args("graph.name.tag_at", &[("hash", &short(h))]),
                            tr("graph.name.create"),
                        ),
                        NamePurpose::Rename(n) => (
                            tr_args("graph.name.rename", &[("name", n)]),
                            tr("graph.name.rename_button"),
                        ),
                        NamePurpose::StashBranch(n, _) => (
                            tr_args("graph.name.branch_at", &[("hash", n)]),
                            tr("graph.name.create"),
                        ),
                    };
                    bar()
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(theme::text_secondary())
                                .child(title),
                        )
                        .child(div().w(px(240.)).flex_shrink_0().child(Input::new(input)))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_color(theme::deleted())
                                .children(error.clone()),
                        )
                        .child(cancel(cx))
                        .child(
                            button("graph-name-go")
                                .child(go)
                                .when(self.is_checking_name, |d| d.opacity(0.5))
                                .on_click(cx.listener(|this, _, _, cx| this.submit_name(cx))),
                        )
                        .into_any_element()
                }
                Prompt::Message {
                    kind,
                    hash,
                    input,
                    pushed,
                    error,
                    ..
                } => {
                    let (title, go) = if *kind == Rewrite::Squash {
                        ("graph.message.squash", "graph.button.squash")
                    } else {
                        ("graph.message.reword", "graph.button.reword")
                    };
                    bar()
                        .items_start()
                        .child(
                            div()
                                .w(px(180.))
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .text_color(theme::text_secondary())
                                .child(tr_args(title, &[("hash", &short(hash))]))
                                .when(*pushed, |d| {
                                    d.child(
                                        div()
                                            .text_color(theme::deleted())
                                            .child(tr("graph.confirm.pushed")),
                                    )
                                })
                                .children(
                                    error
                                        .clone()
                                        .map(|e| div().text_color(theme::deleted()).child(e)),
                                ),
                        )
                        .child(div().flex_1().min_w(px(0.)).child(Textarea::new(input)))
                        .child(cancel(cx))
                        .child(
                            button("graph-message-go")
                                .child(tr(go))
                                .on_click(cx.listener(|this, _, _, cx| this.submit_message(cx))),
                        )
                        .into_any_element()
                }
            });
        }
        if let Some(busy) = &self.busy {
            return Some(
                bar()
                    .text_color(theme::text_secondary())
                    .child(icon("loader", 13., theme::text_secondary()))
                    .child(tr_args("graph.busy", &[("action", busy)]))
                    .into_any_element(),
            );
        }
        match &self.notice {
            Some(Err(error)) => {
                // 오류는 앞 두 줄만. 끝 줄이 인증 안내면 그것을 남긴다.
                let lines: Vec<&str> = error.lines().filter(|l| !l.trim().is_empty()).collect();
                let shown = match lines.as_slice() {
                    [] => String::new(),
                    [one] => (*one).to_owned(),
                    [first, .., last] => format!("{first}\n{last}"),
                };
                Some(
                    bar()
                        .text_color(theme::deleted())
                        .child(icon("circle-x", 14., theme::deleted()))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .whitespace_normal()
                                .child(shown),
                        )
                        .child(
                            div()
                                .id("graph-notice-close")
                                .p(px(4.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme::control_hover()))
                                .child(icon("x", 12., theme::text_muted()))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.notice = None;
                                    cx.notify();
                                })),
                        )
                        .into_any_element(),
                )
            }
            _ => None,
        }
    }
}

impl GraphView {
    /// 리베이스가 충돌로 멈춰 있으면 한 줄로 알리고 이어 가기·그만두기를 둔다.
    fn render_rebase_note(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.busy.is_some() || !self.status.as_ref().is_some_and(|s| s.rebasing) {
            return None;
        }
        Some(
            div()
                .flex_shrink_0()
                .min_h(px(36.))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(5.))
                .border_t_1()
                .border_color(theme::border())
                .text_size(px(12.))
                .child(icon("triangle-alert", 14., theme::deleted()))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .whitespace_normal()
                        .child(tr("graph.rebase.stopped")),
                )
                .child(
                    button("graph-rebase-abort")
                        .child(tr("graph.rebase.abort"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.run_op(Op::RebaseAbort, tr("graph.rebase.abort").into(), cx)
                        })),
                )
                .child(
                    button("graph-rebase-continue")
                        .child(tr("graph.rebase.continue"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.run_op(Op::RebaseContinue, tr("graph.rebase.continue").into(), cx)
                        })),
                )
                .into_any_element(),
        )
    }
}

fn short(hash: &str) -> String {
    hash.chars().take(7).collect()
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
        let (place, probe) = menu::place_probe();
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
                .child(probe)
                .drawn_as(|| "graph-repo".into())
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    let entries = repos
                        .iter()
                        .map(|(label, path)| {
                            let is_shown = *path == root;
                            let path = path.clone();
                            let entry = item(
                                label.clone(),
                                move |this: &mut CozzleApp, _, cx| {
                                    this.choose_graph_repo(tab, path.clone(), cx)
                                },
                            );
                            menu::checked(entry, is_shown)
                        })
                        .collect();
                    let menu = Menu::below_left(place.get(), entries);
                    app.update(cx, |this, cx| this.open_control_menu(("graph-repo", tab), menu, cx))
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

/// 목록의 줄을 그릴 때 함께 넘기는 것.
struct RowContext {
    graph: Rc<Graph>,
    avatars: Avatars,
    hits: Option<Rc<Vec<bool>>>,
    selected: Option<usize>,
    /// Column widths, indexed by `Col`.
    cols: [f32; 5],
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
                .child(avatar_circle(
                    commit,
                    avatar_of(&ctx.avatars, commit),
                    AVATAR,
                ))
        } else {
            div().size(px(NODE)).rounded_full().bg(color)
        };
        let size = if with_avatar {
            AVATAR + AVATAR_RING * 2.
        } else {
            NODE
        };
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
        .w(px(ctx.cols[Col::Graph as usize]))
        .h_full()
        .overflow_hidden()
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
        (RefKind::Stash, _) => &["archive"],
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
            let Some(entries) = view
                .upgrade()
                .map(|v| v.read(cx).badge_menu(&menu_badge, &view))
            else {
                return;
            };
            app.update(cx, |this, cx| this.open_menu(event.position, entries, cx))
                .ok();
        })
        .children(icons.iter().map(|name| icon(name, 11., text)))
        .child(div().min_w(px(0.)).truncate().child(badge.name.clone()))
}

/// 메뉴 항목이 그래프 화면의 동작을 부르게 한다.
fn act(
    label: impl Into<SharedString>,
    view: &WeakEntity<GraphView>,
    run: impl Fn(&mut GraphView, &mut Window, &mut Context<GraphView>) + 'static,
) -> menu::Entry<CozzleApp> {
    let view = view.clone();
    item(label, move |_: &mut CozzleApp, window, cx| {
        view.update(cx, |v, cx| run(v, window, cx)).ok();
    })
}

fn act_danger(
    label: impl Into<SharedString>,
    view: &WeakEntity<GraphView>,
    run: impl Fn(&mut GraphView, &mut Window, &mut Context<GraphView>) + 'static,
) -> menu::Entry<CozzleApp> {
    let view = view.clone();
    menu::danger(label, move |_: &mut CozzleApp, window, cx| {
        view.update(cx, |v, cx| run(v, window, cx)).ok();
    })
}

/// `origin/feat/x` → (`origin`, `feat/x`).
fn split_remote(name: &str) -> Option<(String, String)> {
    name.split_once('/')
        .map(|(r, n)| (r.to_owned(), n.to_owned()))
}

/// Opens a page on the code host in a cozzle browser tab.
fn host_entry(host: &crate::forge::Slug, link: crate::forge::Link) -> menu::Entry<CozzleApp> {
    let url = host.link(link);
    item(tr_args("graph.menu.open_on", &[("host", &host.kind.name())]), move |this: &mut CozzleApp, window, cx| {
        this.open_in_browser_tab(url.clone(), window, cx)
    })
}

/// 이어진 구분선과 앞뒤 구분선을 뺀다. 조건에 따라 무리가 비어도 메뉴가 깔끔하게.
fn tidy<T>(entries: Vec<menu::Entry<T>>) -> Vec<menu::Entry<T>> {
    let mut out: Vec<menu::Entry<T>> = Vec::with_capacity(entries.len());
    for e in entries {
        let sep = matches!(e, menu::Entry::Separator);
        if sep && matches!(out.last(), None | Some(menu::Entry::Separator)) {
            continue;
        }
        out.push(e);
    }
    while matches!(out.last(), Some(menu::Entry::Separator)) {
        out.pop();
    }
    out
}

impl GraphView {
    /// 이름표가 붙은 커밋 줄.
    fn badge_commit(&self, badge: &Badge) -> Option<String> {
        let at = |c: &&Commit| c.badges.iter().any(|b| b.kind == badge.kind && b.name == badge.name);
        self.graph.commits.iter().find(at).map(|c| c.hash.clone())
    }

    /// 브랜치·태그 이름표 우클릭 메뉴. 지금 상태로 못 하는 항목은 숨기지 않고 흐리게 둔다.
    fn badge_menu(
        &self,
        badge: &Badge,
        view: &WeakEntity<GraphView>,
    ) -> Vec<menu::Entry<CozzleApp>> {
        let mut entries = Vec::new();
        if badge.kind == RefKind::Detached {
            return entries;
        }
        if badge.kind == RefKind::Stash {
            return self.stash_menu(badge, view);
        }
        let shown = self.shown();
        let name = badge.name.clone();
        let s = self.status.clone().unwrap_or_default();
        let current = s.branch.clone();
        let cur = current.clone().unwrap_or_else(|| "HEAD".into());
        let remote = s.remote.clone();
        let tag = badge.kind == RefKind::Tag;
        let local = badge.kind == RefKind::Local;
        let detached = current.is_none().then(|| tr("graph.reason.detached"));

        // 옮기기와 원격 받기.
        if !badge.head {
            let b = badge.clone();
            entries.push(act(
                tr_args("graph.menu.checkout_ref", &[("name", &name)]),
                view,
                move |v, _, cx| v.checkout(&b, cx),
            ));
        }
        if badge.head {
            entries.push(menu::disabled_for(
                act(tr("graph.action.pull"), view, |v, window, cx| {
                    v.press("pull", window, cx)
                }),
                s.upstream.is_none().then(|| tr("graph.reason.no_upstream")),
            ));
        }
        if !tag {
            entries.push(menu::disabled_for(
                act(tr("graph.action.fetch"), view, |v, window, cx| {
                    v.press("fetch", window, cx)
                }),
                remote.is_none().then(|| tr("graph.reason.no_remote")),
            ));
        }
        entries.push(separator());

        // 현재 브랜치에 합치기.
        if !badge.head {
            let (n, at) = (name.clone(), shown.clone());
            entries.push(menu::disabled_for(
                act(
                    tr_args("graph.menu.merge_into", &[("branch", &cur)]),
                    view,
                    move |v, _, cx| {
                        v.run_shown(Op::Merge(n.clone()), tr("graph.button.merge").into(), at.clone(), cx)
                    },
                ),
                detached,
            ));
            if !tag {
                let (n, at) = (name.clone(), shown.clone());
                entries.push(menu::disabled_for(
                    act(
                        tr_args("graph.menu.rebase_onto", &[("branch", &cur)]),
                        view,
                        move |v, _, cx| {
                            v.run_shown(Op::Rebase(n.clone()), tr("graph.button.rebase").into(), at.clone(), cx)
                        },
                    ),
                    detached,
                ));
            }
        }
        entries.push(separator());

        // 원격에 올리기.
        if let Some(remote) = remote.clone()
            && badge.kind != RefKind::Remote
        {
            let (n, r) = (name.clone(), remote.clone());
            entries.push(act(
                tr_args("graph.menu.push", &[("remote", &remote)]),
                view,
                move |v, _, cx| {
                    let op = Op::PushRef {
                        remote: r.clone(),
                        name: n.clone(),
                        tag,
                    };
                    v.run_op(op, tr("graph.action.push").into(), cx)
                },
            ));
            if local {
                let upstream = format!("{remote}/{name}");
                let (n, r) = (name.clone(), remote.clone());
                if badge.synced {
                    entries.push(act(
                        tr_args("graph.menu.set_upstream", &[("upstream", &upstream)]),
                        view,
                        move |v, _, cx| {
                            let op = Op::SetUpstream {
                                branch: n.clone(),
                                upstream: upstream.clone(),
                            };
                            v.run_op(op, tr("graph.button.upstream").into(), cx)
                        },
                    ));
                } else {
                    // 원격에 아직 없으면 올리면서 따라가게 한다.
                    entries.push(act(
                        tr_args("graph.menu.publish", &[("upstream", &upstream)]),
                        view,
                        move |v, _, cx| {
                            let op = Op::Publish {
                                remote: r.clone(),
                                branch: n.clone(),
                            };
                            v.run_op(op, tr("graph.action.publish").into(), cx)
                        },
                    ));
                }
                let (n, r) = (name.clone(), remote.clone());
                entries.push(act_danger(
                    tr("graph.menu.force_push"),
                    view,
                    move |v, _, cx| {
                        let text =
                            tr_args("graph.confirm.force_push", &[("name", &n), ("remote", &r)]);
                        let op = Op::ForcePush {
                            remote: r.clone(),
                            branch: n.clone(),
                        };
                        v.confirm(text, tr("graph.button.force_push").into(), op, cx)
                    },
                ));
            }
        }
        entries.push(separator());

        // 새로 만들기·이름·비교.
        let n = name.clone();
        entries.push(act(
            tr("graph.menu.branch_here"),
            view,
            move |v, window, cx| v.ask_name(NamePurpose::BranchAt(n.clone()), window, cx),
        ));
        if local {
            let n = name.clone();
            entries.push(act(tr("graph.menu.rename"), view, move |v, window, cx| {
                v.ask_name(NamePurpose::Rename(n.clone()), window, cx)
            }));
        }
        if !badge.head
            && let Some(at) = self.badge_commit(badge)
        {
            entries.push(act(
                tr("graph.menu.compare_current"),
                view,
                move |v, _, cx| { v.compare_commit(&at, Some("HEAD".into()), cx); },
            ));
        }
        entries.push(separator());

        // Copy, open on the code host.
        entries.push(copy_entry(
            if tag {
                tr("graph.menu.copy_tag")
            } else {
                tr("graph.menu.copy_branch")
            },
            name.clone(),
        ));
        if let Some(host) = &s.hosting {
            use crate::forge::Link;
            let link = match badge.kind {
                RefKind::Tag => Some(Link::Tag(&name)),
                RefKind::Local if badge.synced => Some(Link::Branch(&name)),
                RefKind::Remote => name.strip_prefix("origin/").map(Link::Branch),
                _ => None,
            };
            if let Some(link) = link {
                entries.push(host_entry(host, link));
            }
        }
        entries.push(separator());

        // 지우기.
        match badge.kind {
            RefKind::Local => {
                let n = name.clone();
                entries.push(menu::disabled_for(
                    act_danger(tr("graph.menu.delete"), view, move |v, _, cx| {
                        v.delete_branch(n.clone(), cx)
                    }),
                    badge.head.then(|| tr("graph.reason.current_branch")),
                ));
            }
            RefKind::Tag => {
                let n = name.clone();
                entries.push(act_danger(
                    tr("graph.menu.delete"),
                    view,
                    move |v, _, cx| {
                        let text = tr_args("graph.confirm.delete_tag", &[("name", &n)]);
                        v.confirm(
                            text,
                            tr("graph.button.delete").into(),
                            Op::DeleteTag(n.clone()),
                            cx,
                        )
                    },
                ));
            }
            _ => {}
        }
        // 원격에서 지우기: 원격 브랜치 이름표, 원격에도 있는 로컬 브랜치, 태그.
        let on_remote = match badge.kind {
            RefKind::Remote => split_remote(&name),
            RefKind::Local if badge.synced => remote.clone().map(|r| (r, name.clone())),
            RefKind::Tag => remote.clone().map(|r| (r, name.clone())),
            _ => None,
        };
        if let Some((r, n)) = on_remote {
            entries.push(act_danger(
                tr_args("graph.menu.delete_remote", &[("remote", &r)]),
                view,
                move |v, _, cx| {
                    let text = tr_args(
                        "graph.confirm.delete_remote",
                        &[("name", &n), ("remote", &r)],
                    );
                    let op = Op::DeleteRemote {
                        remote: r.clone(),
                        name: n.clone(),
                        tag,
                    };
                    v.confirm(text, tr("graph.button.delete").into(), op, cx)
                },
            ));
        }
        tidy(entries)
    }

    /// 치워 둔 변경 이름표 우클릭 메뉴.
    fn stash_menu(
        &self,
        badge: &Badge,
        view: &WeakEntity<GraphView>,
    ) -> Vec<menu::Entry<CozzleApp>> {
        let (name, id) = (badge.name.clone(), badge.stash.clone());
        let run = |key: &'static str, op: fn(String) -> Op| {
            let n = id.clone();
            act(tr(key), view, move |v, _, cx| {
                v.run_op(op(n.clone()), tr(key).into(), cx)
            })
        };
        let mut entries = vec![
            run("graph.menu.stash_apply", Op::StashApply),
            run("graph.menu.stash_pop", Op::StashPop),
        ];
        if let Some(at) = self.badge_commit(badge) {
            let (n, title) = (id.clone(), name.clone());
            entries.push(act(tr("graph.menu.stash_show"), view, move |v, _, cx| {
                if v.compare_commit(&at, Some(n.clone()), cx) {
                    v.compare_to = Some(title.clone());
                }
            }));
        }
        let (n, i) = (name.clone(), id.clone());
        entries.push(act(
            tr("graph.menu.stash_branch"),
            view,
            move |v, window, cx| v.ask_name(NamePurpose::StashBranch(n.clone(), i.clone()), window, cx),
        ));
        let n = id.clone();
        entries.push(act(tr("graph.menu.copy_message"), view, move |v, _, cx| {
            v.copy_message(n.clone(), cx)
        }));
        entries.push(separator());
        let n = name;
        entries.push(act_danger(
            tr("graph.menu.stash_drop"),
            view,
            move |v, _, cx| {
                let text = tr_args("graph.confirm.stash_drop", &[("name", &n)]);
                v.confirm(
                    text,
                    tr("graph.button.delete").into(),
                    Op::StashDrop(id.clone()),
                    cx,
                )
            },
        ));
        entries
    }

    /// 커밋 줄 우클릭 메뉴.
    fn commit_menu(
        &self,
        commit: &Commit,
        view: &WeakEntity<GraphView>,
    ) -> Vec<menu::Entry<CozzleApp>> {
        let shown = self.shown();
        let hash = commit.hash.clone();
        let merge = commit.parents.len() > 1;
        let current = self.current_branch();
        let cur = current.clone().unwrap_or_else(|| "HEAD".into());
        let detached = current.is_none().then(|| tr("graph.reason.detached"));
        let mut entries = Vec::new();

        // 옮기기·만들기.
        let h = hash.clone();
        entries.push(act(
            tr("graph.menu.checkout_commit"),
            view,
            move |v, _, cx| v.checkout_commit(h.clone(), cx),
        ));
        let h = hash.clone();
        entries.push(act(
            tr("graph.menu.branch_here"),
            view,
            move |v, window, cx| v.ask_name(NamePurpose::BranchAt(h.clone()), window, cx),
        ));
        let h = hash.clone();
        entries.push(act(
            tr("graph.menu.create_tag"),
            view,
            move |v, window, cx| v.ask_name(NamePurpose::TagAt(h.clone()), window, cx),
        ));
        let h = hash.clone();
        entries.push(act(
            tr("graph.menu.create_annotated_tag"),
            view,
            move |v, window, cx| v.ask_name(NamePurpose::AnnotatedTagAt(h.clone()), window, cx),
        ));
        entries.push(separator());

        // 현재 브랜치를 바꾸는 동작.
        let (h, at) = (hash.clone(), shown.clone());
        entries.push(act(tr("graph.menu.cherry_pick"), view, move |v, _, cx| {
            let op = Op::CherryPick {
                hash: h.clone(),
                merge,
            };
            v.run_shown(op, tr("graph.menu.cherry_pick").into(), at.clone(), cx)
        }));
        let (h, at) = (hash.clone(), shown.clone());
        entries.push(act(tr("graph.menu.revert"), view, move |v, _, cx| {
            let op = Op::Revert {
                hash: h.clone(),
                merge,
            };
            v.run_shown(op, tr("graph.menu.revert").into(), at.clone(), cx)
        }));
        // 브랜치 끝 커밋이면 그 브랜치를 합친다.
        if let Some(tip) = commit
            .badges
            .iter()
            .find(|b| !b.head && matches!(b.kind, RefKind::Local | RefKind::Remote))
        {
            let (n, at) = (tip.name.clone(), shown.clone());
            entries.push(menu::disabled_for(
                act(
                    tr_args(
                        "graph.menu.merge_ref_into",
                        &[("name", &tip.name), ("branch", &cur)],
                    ),
                    view,
                    move |v, _, cx| {
                        v.run_shown(Op::Merge(n.clone()), tr("graph.button.merge").into(), at.clone(), cx)
                    },
                ),
                detached,
            ));
        }
        let (h, at) = (hash.clone(), shown.clone());
        entries.push(menu::disabled_for(
            act(
                tr_args("graph.menu.rebase_onto", &[("branch", &cur)]),
                view,
                move |v, _, cx| {
                    v.run_shown(Op::Rebase(h.clone()), tr("graph.button.rebase").into(), at.clone(), cx)
                },
            ),
            detached,
        ));
        // 하위 메뉴 대신 같은 자리에 세 가지를 다시 띄운다.
        let (h, v2, seen) = (hash.clone(), view.clone(), shown.clone());
        let app = self.app.clone();
        let reset = item(
            tr("graph.menu.reset"),
            move |_: &mut CozzleApp, window, cx| {
                let at = window.mouse_position();
                let modes = [
                    (ResetMode::Soft, tr("graph.menu.reset_soft")),
                    (ResetMode::Mixed, tr("graph.menu.reset_mixed")),
                    (ResetMode::Hard, tr("graph.menu.reset_hard")),
                ];
                let entries = modes
                    .into_iter()
                    .map(|(mode, label)| {
                        let (h, seen) = (h.clone(), seen.clone());
                        let run =
                            move |v: &mut GraphView,
                                  _: &mut Window,
                                  cx: &mut Context<GraphView>| {
                                v.reset(mode, h.clone(), seen.clone(), cx)
                            };
                        if mode == ResetMode::Hard {
                            act_danger(label, &v2, run)
                        } else {
                            act(label, &v2, run)
                        }
                    })
                    .collect();
                let app = app.clone();
                // 지금 메뉴가 닫힌 뒤에 연다.
                cx.defer(move |cx| {
                    app.update(cx, |this, cx| this.open_menu(at, entries, cx))
                        .ok();
                });
            },
        );
        entries.push(menu::disabled_for(menu::with_keys(reset, "▸"), detached));
        entries.push(separator());

        // 현재 브랜치 기록 고쳐 쓰기. 범위 안 병합 커밋은 누른 뒤 뒤에서 본다.
        let rebasing = self.status.as_ref().is_some_and(|s| s.rebasing);
        let why = |squash: bool| {
            if rebasing {
                Some(tr("graph.reason.rebasing"))
            } else if current.is_none() {
                Some(tr("graph.reason.detached"))
            } else if !self.on_head(&hash) {
                Some(tr("graph.reason.not_on_branch"))
            } else if merge {
                Some(tr("graph.reason.merge_commit"))
            } else if squash && commit.parents.is_empty() {
                Some(tr("graph.reason.no_parent"))
            } else {
                None
            }
        };
        for (kind, label) in [
            (Rewrite::Reword, tr("graph.menu.reword")),
            (Rewrite::Squash, tr("graph.menu.squash")),
            (Rewrite::Drop, tr("graph.menu.drop")),
        ] {
            let (h, at) = (hash.clone(), shown.clone());
            let run = move |v: &mut GraphView, window: &mut Window, cx: &mut Context<GraphView>| {
                v.rewrite(kind, h.clone(), at.clone(), window, cx)
            };
            let entry = if kind == Rewrite::Drop {
                act_danger(label, view, run)
            } else {
                act(label, view, run)
            };
            entries.push(menu::disabled_for(entry, why(kind == Rewrite::Squash)));
        }
        entries.push(separator());

        // 비교.
        let h = hash.clone();
        entries.push(act(tr("graph.menu.compare"), view, move |v, _, cx| {
            v.compare_commit(&h, None, cx);
        }));
        if let Some(base) = self.compare_base.clone().filter(|b| *b != hash) {
            let h = hash.clone();
            entries.push(act(
                tr_args("graph.menu.compare_with_base", &[("hash", &short(&base))]),
                view,
                move |v, _, cx| {
                    v.compare_base = None;
                    v.compare_commit(&h, Some(base.clone()), cx);
                },
            ));
        }
        let h = hash.clone();
        entries.push(act(tr("graph.menu.compare_pick"), view, move |v, _, cx| {
            v.compare_base = Some(h.clone());
            v.notice = Some(Ok(tr_args(
                "graph.notice.compare_pick",
                &[("hash", &short(&h))],
            )));
            cx.notify();
        }));
        entries.push(separator());

        // Copy, open on the code host.
        entries.push(copy_entry(tr("graph.menu.copy_hash"), hash.clone()));
        entries.push(copy_entry(tr("graph.menu.copy_short_hash"), short(&hash)));
        let h = hash.clone();
        entries.push(act(tr("graph.menu.copy_message"), view, move |v, _, cx| {
            v.copy_message(h.clone(), cx)
        }));
        entries.push(copy_entry(
            tr("graph.menu.copy_author"),
            format!("{} <{}>", commit.author, commit.email),
        ));
        if let Some(host) = self.status.as_ref().and_then(|s| s.hosting.as_ref()) {
            entries.push(host_entry(host, crate::forge::Link::Commit(&hash)));
        }
        let refs: Vec<_> = commit
            .badges
            .iter()
            .filter(|b| !matches!(b.kind, RefKind::Detached | RefKind::Stash))
            .collect();
        if !refs.is_empty() {
            entries.push(separator());
            for b in refs {
                if !b.head {
                    let badge = b.clone();
                    entries.push(act(
                        tr_args("graph.menu.checkout_ref", &[("name", &b.name)]),
                        view,
                        move |v, _, cx| v.checkout(&badge, cx),
                    ));
                }
                entries.push(copy_entry_owned(
                    tr_args("graph.menu.copy_ref_name", &[("name", &b.name)]),
                    b.name.clone(),
                ));
            }
        }
        tidy(entries)
    }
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
        .max_w(px(ctx.cols[Col::Refs as usize] + REFS_EXPAND * amount))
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
        .w(px(ctx.cols[Col::Refs as usize]))
        .h_full()
        // 펼친 칸만 줄기 그림보다 나중에 그려 위에 올라온다. 접힌 칸까지 미뤄 그리면 목록 밖으로
        // 잘리지 않아 아래 상세 칸 위에 겹친다.
        .map(|d| {
            if open {
                d.child(deferred(labels).with_priority(1))
            } else {
                d.child(labels)
            }
        })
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
        .gap(px(CELL_GAP))
        .pr(px(ROW_PAD_RIGHT))
        .when(dimmed, |d| d.opacity(0.35))
        .when(selected, |d| d.bg(faded(color, 0.18)))
        .when(!selected, |d| d.hover(|s| s.bg(theme::selection())))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            view.update(cx, |view, cx| view.toggle(index, cx)).ok();
        })
        .on_mouse_down(MouseButton::Right, move |event, _, cx| {
            let Some(entries) = menu_view
                .upgrade()
                .map(|v| v.read(cx).commit_menu(&menu_commit, &menu_view))
            else {
                return;
            };
            app.update(cx, |this, cx| this.open_menu(event.position, entries, cx))
                .ok();
        })
        .child(refs_cell(commit, index, color, ctx))
        .child(lanes(ctx, index))
        .child(
            div()
                .flex_1()
                .min_w(px(SUBJECT_MIN))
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
                .w(px(ctx.cols[Col::Author as usize]))
                .truncate()
                .text_color(theme::text_secondary())
                .child(commit.author.clone()),
        )
        .child(
            div()
                .flex_shrink_0()
                .w(px(ctx.cols[Col::Date as usize]))
                .truncate()
                .text_color(theme::text_muted())
                .child(commit.when.clone()),
        )
        .child(
            div()
                .flex_shrink_0()
                .w(px(ctx.cols[Col::Hash as usize]))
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
            .child({
                let copied = self
                    .hash_copied
                    .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(1500));
                let hash = commit.hash.clone();
                div()
                    .id("graph-detail-copy-hash")
                    .flex_shrink_0()
                    .p(px(4.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::selection()))
                    .tooltip(super::tip(tr("graph.menu.copy_hash")))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(hash.clone()));
                            this.hash_copied = Some(Instant::now());
                            cx.notify();
                            // 체크 표시를 잠깐 보인 뒤 되돌린다.
                            cx.spawn(async move |this, cx| {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_millis(1600))
                                    .await;
                                this.update(cx, |_, cx| cx.notify()).ok();
                            })
                            .detach();
                        }),
                    )
                    .child(if copied {
                        icon("check", 13., theme::added())
                    } else {
                        icon("copy", 13., theme::text_muted())
                    })
            })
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

        let actions = div().flex().items_center().gap(px(6.)).child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_wrap()
                .gap(px(4.))
                .children(commit.badges.iter().map(|b| badge(b, color, ctx))),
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
                let (title, files): (String, &[graph::FileChange]) = match &self.compare {
                    None => (
                        match detail.files.len() {
                            0 => tr("graph.detail.no_files").into(),
                            n => tr_args("graph.detail.files", &[("n", &n)]),
                        },
                        &detail.files,
                    ),
                    Some(None) => (tr("graph.detail.loading").into(), &[]),
                    Some(Some(Err(error))) => (error.clone(), &[]),
                    Some(Some(Ok(changes))) => (
                        match &self.compare_to {
                            None => tr_args("graph.detail.compared", &[("n", &changes.len())]),
                            Some(other) => tr_args(
                                "graph.detail.compared_with",
                                &[("n", &changes.len()), ("other", other)],
                            ),
                        },
                        changes,
                    ),
                };
                // In a worktree compared with the working tree, a file can be taken into the repository.
                let take = (self.compare.is_some() && self.compare_to.is_none())
                    .then(|| crate::worktree::origin_of(&self.root).map(|_| self.root.clone()))
                    .flatten();
                let app = self.app.clone();
                let files = div()
                    .w(px(320.))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(muted(title))
                    .children(files.iter().map(|file| {
                        let row = file_row(file);
                        let Some(from) = take.clone() else {
                            return row;
                        };
                        let (app, path) = (app.clone(), file.path.clone());
                        row.on_mouse_down(MouseButton::Right, move |event, _, cx| {
                            cx.stop_propagation();
                            let (from, path) = (from.clone(), path.clone());
                            let entries = vec![item(
                                tr("worktree.take"),
                                move |this: &mut CozzleApp, window, cx| this.take_file(&from, &path, window, cx),
                            )];
                            app.update(cx, |this, cx| this.open_menu(event.position, entries, cx))
                                .ok();
                        })
                    }));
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

fn file_row(file: &graph::FileChange) -> Div {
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

#[cfg(test)]
mod tests {
    // `gpui_kit::*`의 `test` 매크로가 `#[test]`를 가리지 않게 하나씩 가져온다.
    use super::{
        AUTHOR_WIDTH, COL_MAX, Col, Columns, SUBJECT_MIN, item, menu, tidy,
    };

    #[test]
    fn columns_clamp_to_minimum_and_reset_to_default() {
        let mut c = Columns::default();
        c.set(Col::Author, 1.);
        assert_eq!(c.width(Col::Author, 80.), Col::Author.min());
        c.set(Col::Graph, 1e9);
        assert_eq!(c.width(Col::Graph, 80.), COL_MAX);
        c.reset(Col::Author);
        assert_eq!(c.width(Col::Author, 80.), AUTHOR_WIDTH);
        // Graph follows the lanes until the user sizes it.
        c.reset(Col::Graph);
        assert_eq!(c.width(Col::Graph, 120.), 120.);
    }

    #[test]
    fn subject_takes_the_rest_but_keeps_its_minimum() {
        let c = Columns::default();
        let min = c.min_table(80.);
        assert_eq!(c.subject(80., min), SUBJECT_MIN);
        assert_eq!(c.subject(80., min + 300.), SUBJECT_MIN + 300.);
        // Narrower than the table: the subject does not shrink, the table scrolls.
        assert_eq!(c.subject(80., 200.), SUBJECT_MIN);
        let mut wide = c;
        wide.set(Col::Hash, 160.);
        assert_eq!(wide.min_table(80.), min + 100.);
    }

    #[test]
    fn columns_survive_a_json_round_trip() {
        let mut c = Columns::default();
        c.set(Col::Refs, 222.);
        c.set(Col::Date, 1.);
        let json = c.to_json();
        assert_eq!(json, serde_json::json!({ "refs": 222.0, "date": 50.0 }));
        assert_eq!(Columns::from_json(&json), c);
        // Bad or missing values fall back to defaults.
        let bad = Columns::from_json(&serde_json::json!({ "refs": "x", "hash": null }));
        assert_eq!(bad, Columns::default());
    }

    #[test]
    fn tidy_drops_empty_groups() {
        let entries: Vec<menu::Entry<()>> = vec![
            menu::separator(),
            item("a", |_, _, _| {}),
            menu::separator(),
            menu::separator(),
            item("b", |_, _, _| {}),
            menu::separator(),
        ];
        let kinds: Vec<bool> = tidy(entries)
            .iter()
            .map(|e| matches!(e, menu::Entry::Separator))
            .collect();
        assert_eq!(kinds, [false, true, false]);
    }
}

/// The graph tab in a headless window over a temporary repository: toolbar actions, prompts,
/// rewrites and conflicts change the repository and the view as the user would see.
#[cfg(test)]
mod ui_tests {
    use std::rc::Rc;

    use gpui_kit::{AnyWindowHandle, Entity, TestAppContext, WeakEntity};
    use serde_json::Value;

    use super::{GraphView, Prompt};
    use crate::app::test_ui::{self, Repo};
    use crate::git_ops::{ResetMode, Rewrite};
    use crate::graph::{self, Commit, Graph};
    use crate::i18n::tr;
    use crate::menu;

    pub(super) type Win = (AnyWindowHandle, Entity<GraphView>);

    pub(super) fn open_graph(cx: &mut TestAppContext, repo: &Repo) -> Win {
        let commits = graph::load(&repo.work).expect("temp repo has a history");
        open_with(cx, Graph::new(commits), repo.work.clone(), Vec::new())
    }

    fn open_with(
        cx: &mut TestAppContext,
        graph: Graph,
        root: std::path::PathBuf,
        repos: Vec<crate::workspace::Repo>,
    ) -> Win {
        let (window, view) = test_ui::open(cx, move |_, cx| {
            GraphView::new(
                graph,
                root,
                0,
                repos,
                WeakEntity::new_invalid(),
                Rc::default(),
                cx,
            )
        });
        test_ui::settle(cx, window);
        (window, view)
    }

    pub(super) fn state(cx: &mut TestAppContext, (_, view): &Win) -> Value {
        cx.update(|cx| view.read(cx).debug_state(cx))
    }

    fn subjects(s: &Value) -> Vec<String> {
        s["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|r| r["subject"].as_str().expect("subject").to_owned())
            .collect()
    }

    fn click(cx: &mut TestAppContext, (window, view): &Win, id: &str) -> bool {
        test_ui::act(cx, *window, view, |v, window, cx| {
            v.debug_click(id, window, cx)
        })
    }

    fn hash(cx: &mut TestAppContext, (_, view): &Win, row: usize) -> String {
        cx.update(|cx| view.read(cx).graph.commits[row].hash.clone())
    }

    /// Types into the open name or message prompt.
    fn type_prompt(cx: &mut TestAppContext, (window, view): &Win, text: &str) {
        test_ui::act(cx, *window, view, |v, window, cx| match &v.prompt {
            Some(Prompt::Name { input, .. }) => {
                input.update(cx, |s, cx| s.set_value(text.to_owned(), window, cx))
            }
            Some(Prompt::Message { input, .. }) => {
                input.update(cx, |s, cx| s.set_value(text.to_owned(), window, cx))
            }
            _ => panic!("no text prompt is open"),
        });
    }

    pub(super) fn two_commits(name: &str) -> Repo {
        let repo = Repo::new(name);
        repo.commit("a.txt", "1\n", "first");
        repo.commit("a.txt", "2\n", "second");
        repo
    }

    fn action<'a>(s: &'a Value, id: &str) -> &'a Value {
        s["toolbar"]
            .as_array()
            .expect("toolbar")
            .iter()
            .find(|a| a["id"] == id)
            .expect("toolbar action")
    }

    #[gpui_kit::test]
    fn shows_every_commit_newest_first_with_the_branch(cx: &mut TestAppContext) {
        let repo = two_commits("graph-rows");
        let w = open_graph(cx, &repo);
        let s = state(cx, &w);
        assert_eq!(subjects(&s), ["second", "first"]);
        assert_eq!(s["status"]["branch"], "main");
        assert_eq!(s["rows"][0]["head"], true);
    }

    #[gpui_kit::test]
    fn push_counts_commits_the_upstream_lacks(cx: &mut TestAppContext) {
        let repo = two_commits("graph-ahead");
        repo.git(&["push", "-q", "-u", "origin", "main"]);
        repo.commit("a.txt", "3\n", "third");
        let w = open_graph(cx, &repo);
        let s = state(cx, &w);
        let push = action(&s, "push");
        assert_eq!(push["enabled"], true);
        assert!(push["label"].as_str().unwrap().ends_with("↑1"), "{push}");
        assert_eq!(action(&s, "stash")["enabled"], false);
        assert_eq!(action(&s, "pop")["enabled"], false);
    }

    #[gpui_kit::test]
    fn push_offers_publish_and_shows_a_refused_push_under_the_toolbar(cx: &mut TestAppContext) {
        let repo = two_commits("graph-publish");
        let w = open_graph(cx, &repo);
        let s = state(cx, &w);
        assert_eq!(action(&s, "push")["label"], tr("graph.action.publish"));
        assert_eq!(action(&s, "push")["enabled"], true);
        // Hardened git refuses the file transport, so this publish fails like an offline one.
        assert!(click(cx, &w, "push"));
        let s = state(cx, &w);
        assert!(s["notice"]["error"].is_string(), "{}", s["notice"]);
        assert_eq!(s["busy"], Value::Null);
        assert_eq!(s["status"]["upstream"], Value::Null);
    }

    /// The fetch before an action stops for such a repository; the action the user started does not.
    #[gpui_kit::test]
    fn a_repository_with_its_own_connection_settings_can_still_be_pushed(cx: &mut TestAppContext) {
        let repo = two_commits("graph-own-connection");
        repo.git(&["config", "http.proxy", "http://127.0.0.1:9"]);
        let w = open_graph(cx, &repo);
        assert!(click(cx, &w, "push"));
        let s = state(cx, &w);
        assert!(s["notice"]["ok"].is_string(), "{}", s["notice"]);
        assert_eq!(s["status"]["upstream"], "origin/main");
    }

    #[gpui_kit::test]
    fn disabled_toolbar_action_does_nothing(cx: &mut TestAppContext) {
        let repo = two_commits("graph-disabled");
        let w = open_graph(cx, &repo);
        assert!(!click(cx, &w, "pop"));
        assert!(!click(cx, &w, "no-such-button"));
        assert_eq!(state(cx, &w)["prompt"], Value::Null);
    }

    #[gpui_kit::test]
    fn new_branch_prompt_creates_and_switches(cx: &mut TestAppContext) {
        let repo = two_commits("graph-branch");
        let w = open_graph(cx, &repo);
        assert!(click(cx, &w, "branch"));
        assert_eq!(state(cx, &w)["prompt"]["name"], "");
        type_prompt(cx, &w, "feature");
        assert!(click(cx, &w, "name-go"));
        let s = state(cx, &w);
        assert_eq!(s["status"]["branch"], "feature");
        assert_eq!(s["prompt"], Value::Null);
        assert!(s["notice"]["ok"].is_string(), "{}", s["notice"]);
    }

    #[gpui_kit::test]
    fn invalid_branch_name_keeps_the_prompt_with_an_error(cx: &mut TestAppContext) {
        let repo = two_commits("graph-badname");
        let w = open_graph(cx, &repo);
        click(cx, &w, "branch");
        type_prompt(cx, &w, "bad..name");
        click(cx, &w, "name-go");
        let s = state(cx, &w);
        assert!(s["prompt"]["error"].is_string(), "{}", s["prompt"]);
        assert_eq!(s["status"]["branch"], "main");
    }

    #[gpui_kit::test]
    fn stash_then_pop_round_trips_local_changes(cx: &mut TestAppContext) {
        let repo = two_commits("graph-stash");
        std::fs::write(repo.work.join("a.txt"), "dirty\n").unwrap();
        let w = open_graph(cx, &repo);
        assert_eq!(state(cx, &w)["status"]["dirty"], true);
        assert!(click(cx, &w, "stash"));
        let s = state(cx, &w);
        assert_eq!(
            (s["status"]["dirty"].clone(), s["status"]["stashes"].clone()),
            (false.into(), 1.into())
        );
        assert!(click(cx, &w, "pop"));
        let s = state(cx, &w);
        assert_eq!(
            (s["status"]["dirty"].clone(), s["status"]["stashes"].clone()),
            (true.into(), 0.into())
        );
        assert_eq!(
            std::fs::read_to_string(repo.work.join("a.txt")).unwrap(),
            "dirty\n"
        );
    }

    #[gpui_kit::test]
    fn clicking_a_row_again_closes_its_detail(cx: &mut TestAppContext) {
        let repo = two_commits("graph-toggle");
        let w = open_graph(cx, &repo);
        let (window, view) = (w.0, w.1.clone());
        test_ui::act(cx, window, &view, |v, _, cx| v.toggle(1, cx));
        assert_eq!(state(cx, &w)["selected"], 1);
        cx.update(|cx| assert!(matches!(view.read(cx).detail, Some(Ok(_)))));
        test_ui::act(cx, window, &view, |v, _, cx| v.toggle(1, cx));
        assert_eq!(state(cx, &w)["selected"], Value::Null);
    }

    #[gpui_kit::test]
    fn search_selects_the_next_matching_commit(cx: &mut TestAppContext) {
        let repo = two_commits("graph-search");
        let w = open_graph(cx, &repo);
        let (window, view) = (w.0, w.1.clone());
        test_ui::act(cx, window, &view, |v, window, cx| {
            let search = v.search.clone().expect("made on first draw");
            search.update(cx, |s, cx| s.set_value("FIRST".to_owned(), window, cx));
            v.refresh_hits(cx);
            v.next_hit(cx);
        });
        assert_eq!(state(cx, &w)["selected"], 1);
        cx.update(|cx| {
            assert_eq!(view.read(cx).hits.as_deref(), Some(&vec![false, true]));
        });
    }

    #[gpui_kit::test]
    fn hard_reset_waits_for_confirmation(cx: &mut TestAppContext) {
        let repo = two_commits("graph-reset");
        let w = open_graph(cx, &repo);
        let first = hash(cx, &w, 1);
        let (window, view) = (w.0, w.1.clone());
        test_ui::act(cx, window, &view, |v, _, cx| {
            v.reset(ResetMode::Hard, first.clone(), v.shown(), cx)
        });
        let s = state(cx, &w);
        assert_eq!(
            (&s["prompt"]["args"][0], &s["prompt"]["args"][1]),
            (&"reset".into(), &"--hard".into())
        );
        assert_eq!(
            subjects(&s).len(),
            2,
            "nothing runs before the confirmation"
        );
        assert!(click(cx, &w, "confirm"));
        assert_eq!(subjects(&state(cx, &w)), ["first"]);
    }

    #[gpui_kit::test]
    fn cancel_drops_the_confirmation(cx: &mut TestAppContext) {
        let repo = two_commits("graph-cancel");
        let w = open_graph(cx, &repo);
        let first = hash(cx, &w, 1);
        let (window, view) = (w.0, w.1.clone());
        test_ui::act(cx, window, &view, |v, _, cx| {
            v.checkout_commit(first.clone(), cx)
        });
        assert!(state(cx, &w)["prompt"]["confirm"].is_string());
        click(cx, &w, "cancel");
        let s = state(cx, &w);
        assert_eq!(s["prompt"], Value::Null);
        assert_eq!(s["status"]["branch"], "main");
    }

    #[gpui_kit::test]
    fn checking_out_a_commit_detaches_head(cx: &mut TestAppContext) {
        let repo = two_commits("graph-detach");
        let w = open_graph(cx, &repo);
        let first = hash(cx, &w, 1);
        let (window, view) = (w.0, w.1.clone());
        test_ui::act(cx, window, &view, |v, _, cx| {
            v.checkout_commit(first.clone(), cx)
        });
        click(cx, &w, "confirm");
        assert_eq!(state(cx, &w)["status"]["branch"], Value::Null);
        assert_eq!(repo.git(&["rev-parse", "HEAD"]), first);
    }

    #[gpui_kit::test]
    fn deleting_an_unmerged_branch_asks_to_force(cx: &mut TestAppContext) {
        let repo = two_commits("graph-delete");
        repo.git(&["switch", "-q", "-c", "side"]);
        repo.commit("b.txt", "b\n", "side work");
        repo.git(&["switch", "-q", "main"]);
        repo.git(&["branch", "merged"]);
        let w = open_graph(cx, &repo);
        let (window, view) = (w.0, w.1.clone());
        test_ui::act(cx, window, &view, |v, _, cx| {
            v.delete_branch("side".into(), cx)
        });
        assert_eq!(state(cx, &w)["prompt"]["args"][1], "-D");
        click(cx, &w, "cancel");
        test_ui::act(cx, window, &view, |v, _, cx| {
            v.delete_branch("merged".into(), cx)
        });
        assert_eq!(state(cx, &w)["prompt"]["args"][1], "-d");
        click(cx, &w, "confirm");
        assert_eq!(repo.git(&["branch", "--list", "merged"]), "");
    }

    #[gpui_kit::test]
    fn reword_opens_the_message_and_refuses_an_empty_one(cx: &mut TestAppContext) {
        let repo = two_commits("graph-reword");
        let w = open_graph(cx, &repo);
        let head = hash(cx, &w, 0);
        let (window, view) = (w.0, w.1.clone());
        test_ui::act(cx, window, &view, |v, window, cx| {
            v.rewrite(Rewrite::Reword, head.clone(), v.shown(), window, cx)
        });
        let s = state(cx, &w);
        assert_eq!(s["prompt"]["message"], "second");
        assert_eq!(s["prompt"]["pushed"], false);
        type_prompt(cx, &w, "  ");
        click(cx, &w, "message-go");
        let s = state(cx, &w);
        assert_eq!(s["prompt"]["error"], tr("graph.error.message_empty"));
        assert_eq!(subjects(&s), ["second", "first"]);
    }

    #[gpui_kit::test]
    fn dropping_a_commit_asks_first(cx: &mut TestAppContext) {
        let repo = two_commits("graph-drop");
        let w = open_graph(cx, &repo);
        let head = hash(cx, &w, 0);
        let (window, view) = (w.0, w.1.clone());
        test_ui::act(cx, window, &view, |v, window, cx| {
            v.rewrite(Rewrite::Drop, head.clone(), v.shown(), window, cx)
        });
        let s = state(cx, &w);
        assert_eq!(s["prompt"]["button"], tr("graph.button.drop"));
        assert_eq!(subjects(&s), ["second", "first"]);
    }

    #[gpui_kit::test]
    fn squashing_the_root_commit_reports_why_it_cannot(cx: &mut TestAppContext) {
        let repo = two_commits("graph-squash-root");
        let w = open_graph(cx, &repo);
        let root = hash(cx, &w, 1);
        let (window, view) = (w.0, w.1.clone());
        test_ui::act(cx, window, &view, |v, window, cx| {
            v.rewrite(Rewrite::Squash, root.clone(), v.shown(), window, cx)
        });
        let s = state(cx, &w);
        assert_eq!(s["notice"]["error"], tr("graph.reason.no_parent"));
        assert_eq!(s["prompt"], Value::Null);
    }

    #[gpui_kit::test]
    fn compare_lists_files_changed_since_a_commit(cx: &mut TestAppContext) {
        let repo = two_commits("graph-compare");
        repo.commit("b.txt", "b\n", "third");
        let w = open_graph(cx, &repo);
        let first = hash(cx, &w, 2);
        let (window, view) = (w.0, w.1.clone());
        test_ui::act(cx, window, &view, |v, _, cx| v.compare_hash(&first, cx));
        let s = state(cx, &w);
        assert_eq!(s["selected"], 2);
        assert_eq!(s["compare"], serde_json::json!(["a.txt", "b.txt"]));
    }

    #[gpui_kit::test]
    fn hovering_refs_opens_that_row_only(cx: &mut TestAppContext) {
        let repo = two_commits("graph-hover");
        let w = open_graph(cx, &repo);
        let (window, view) = (w.0, w.1.clone());
        test_ui::act(cx, window, &view, |v, _, cx| v.hover_refs(0, true, cx));
        assert_eq!(state(cx, &w)["refs_open"], 0);
        test_ui::act(cx, window, &view, |v, _, cx| v.hover_refs(0, false, cx));
        let s = state(cx, &w);
        assert_eq!(s["refs_open"], Value::Null);
        cx.update(|cx| assert_eq!(view.read(cx).refs_closing, Some(0)));
    }

    fn fake(i: usize, parents: Vec<String>) -> Commit {
        Commit {
            hash: format!("{i:040x}"),
            parents,
            refs: Vec::new(),
            badges: Vec::new(),
            author: format!("author {}", i % 7),
            email: String::new(),
            when: "2026-01-01".into(),
            subject: format!("commit {i}"),
        }
    }

    #[gpui_kit::test]
    fn draws_an_empty_graph_outside_any_repository(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("cozzle-ui-empty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let w = open_with(cx, Graph::new(Vec::new()), dir.clone(), Vec::new());
        let s = state(cx, &w);
        assert_eq!(s["rows"], serde_json::json!([]));
        assert_eq!(s["status"]["branch"], Value::Null);
        assert_eq!(action(&s, "fetch")["enabled"], false);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn draws_a_long_history_with_many_lanes(cx: &mut TestAppContext) {
        // Every tenth commit merges one a few rows down, so a second line runs beside the main one.
        let commits: Vec<Commit> = (0..600)
            .map(|i| {
                let mut parents = vec![format!("{:040x}", i + 1)];
                if i % 10 == 0 {
                    parents.push(format!("{:040x}", i + 5));
                }
                if i == 599 {
                    parents.clear();
                }
                fake(i, parents)
            })
            .collect();
        let dir = std::env::temp_dir();
        let w = open_with(cx, Graph::new(commits), dir, Vec::new());
        let s = state(cx, &w);
        assert_eq!(subjects(&s).len(), 600);
        assert_eq!(s["rows"][0]["merge"], true);
        let view = w.1.clone();
        assert!(
            cx.update(|cx| view.read(cx).graph.lanes) >= 2,
            "merge lines run beside the main line"
        );
    }

    #[gpui_kit::test]
    fn names_the_repository_only_when_the_tab_holds_several(cx: &mut TestAppContext) {
        let (one, two) = (two_commits("graph-repo-a"), two_commits("graph-repo-b"));
        let w = open_graph(cx, &one);
        let view = w.1.clone();
        assert_eq!(cx.update(|cx| view.read(cx).repo_name()), None);
        let mut repos = crate::workspace::repos(&one.work);
        repos.extend(crate::workspace::repos(&two.work));
        assert_eq!(repos.len(), 2);
        let commits = graph::load(&one.work).expect("history");
        let w = open_with(cx, Graph::new(commits), one.work.clone(), repos);
        let view = w.1.clone();
        assert_eq!(
            cx.update(|cx| view.read(cx).repo_name()).as_deref(),
            Some("work")
        );
    }

    fn reasons(entries: &[menu::Entry<crate::app::CozzleApp>]) -> Vec<(String, Option<String>)> {
        entries
            .iter()
            .filter_map(|e| match e {
                menu::Entry::Item { label, reason, .. } => {
                    Some((label.to_string(), reason.as_ref().map(|r| r.to_string())))
                }
                menu::Entry::Separator => None,
            })
            .collect()
    }

    #[gpui_kit::test]
    fn commit_menu_explains_why_rewrites_are_unavailable(cx: &mut TestAppContext) {
        let repo = two_commits("graph-menu");
        let w = open_graph(cx, &repo);
        let view = w.1.clone();
        let entries = cx.update(|cx| {
            let v = view.read(cx);
            let weak = view.downgrade();
            (
                reasons(&v.commit_menu(&v.graph.commits[0], &weak)),
                reasons(&v.commit_menu(&v.graph.commits[1], &weak)),
            )
        });
        let reason = |list: &[(String, Option<String>)], key: &'static str| {
            list.iter()
                .find(|(l, _)| l == tr(key))
                .expect(key)
                .1
                .clone()
        };
        assert_eq!(reason(&entries.0, "graph.menu.reword"), None);
        // The root commit has no parent to squash into.
        assert_eq!(
            reason(&entries.1, "graph.menu.squash").as_deref(),
            Some(tr("graph.reason.no_parent"))
        );
    }

    #[gpui_kit::test]
    fn badge_menus_fit_each_kind_of_ref(cx: &mut TestAppContext) {
        let repo = two_commits("graph-badges");
        repo.git(&["branch", "feature", "HEAD~1"]);
        repo.git(&["tag", "v1"]);
        std::fs::write(repo.work.join("a.txt"), "3\n").unwrap();
        repo.git(&["stash", "push", "-q", "-m", "wip"]);
        let w = open_graph(cx, &repo);
        let view = w.1.clone();
        let menus = cx.update(|cx| {
            let v = view.read(cx);
            let weak = view.downgrade();
            v.graph
                .commits
                .iter()
                .flat_map(|c| c.badges.iter())
                .map(|b| (b.kind, b.head, reasons(&v.badge_menu(b, &weak))))
                .collect::<Vec<_>>()
        });
        let menu = |kind: graph::RefKind, head: bool| {
            menus
                .iter()
                .find(|(k, h, _)| *k == kind && *h == head)
                .map(|(_, _, m)| m.clone())
                .unwrap_or_else(|| panic!("a {kind:?} badge"))
        };
        let has = |m: &[(String, Option<String>)], key: &'static str| m.iter().any(|(l, _)| l == tr(key));
        let reason = |m: &[(String, Option<String>)], key: &'static str| {
            m.iter().find(|(l, _)| l == tr(key)).and_then(|(_, r)| r.clone())
        };
        let head = menu(graph::RefKind::Local, true);
        // A branch with no upstream: pull is there but says why it cannot run.
        assert_eq!(reason(&head, "graph.action.pull").as_deref(), Some(tr("graph.reason.no_upstream")));
        assert!(has(&head, "graph.action.fetch"));
        let other = menu(graph::RefKind::Local, false);
        assert!(!has(&other, "graph.action.pull"), "only the checked out branch pulls");
        let tag = menu(graph::RefKind::Tag, false);
        assert!(!has(&tag, "graph.action.fetch"));
        let stash = menu(graph::RefKind::Stash, false);
        assert!(has(&stash, "graph.menu.stash_apply") && has(&stash, "graph.menu.stash_drop"));
    }

    // ---- Menus run from the whole app window, as a right click would ----

    use crate::app::test_ui::AppWindow;
    use crate::app::CozzleApp;
    use crate::graph::{GraphState, RefKind};
    use crate::workspace::TabKind;

    /// The app on `repo` with a Git graph tab shown, and that tab's graph view.
    pub(super) fn in_app(cx: &mut TestAppContext, repo: &Repo) -> (AppWindow, Win) {
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.act(cx, |a, window, cx| a.open_tab_here(crate::workspace::TabKind::Graph, window, cx));
        let mut view = None;
        test_ui::wait_until(cx, app.window, |cx| {
            view = app.read(cx, |a, _| match &a.workspaces[0].tabs[a.active_tab].graph {
                Some(GraphState::Ready(v)) => Some(v.clone()),
                _ => None,
            });
            view.is_some()
        });
        let view = view.expect("the graph loaded");
        let window = app.window;
        (app, (window, view))
    }

    /// Runs the entry labelled `label` of `entries` as a click in the menu would.
    fn run(
        app: &AppWindow,
        cx: &mut TestAppContext,
        entries: impl FnOnce(&mut TestAppContext) -> Vec<menu::Entry<CozzleApp>>,
        label: &str,
    ) {
        let run = entries(cx)
            .into_iter()
            .find_map(|e| match e {
                menu::Entry::Item { label: l, run, disabled: false, .. } if l.as_ref() == label => Some(run),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no enabled menu entry {label}"));
        app.act(cx, move |a, window, cx| run(a, window, cx));
    }

    fn commit_menu(cx: &mut TestAppContext, (_, view): &Win, row: usize) -> Vec<menu::Entry<CozzleApp>> {
        cx.update(|cx| {
            let v = view.read(cx);
            v.commit_menu(&v.graph.commits[row], &view.downgrade())
        })
    }

    fn badge_menu(cx: &mut TestAppContext, (_, view): &Win, kind: RefKind, name: &str) -> Vec<menu::Entry<CozzleApp>> {
        cx.update(|cx| {
            let v = view.read(cx);
            let badge = v
                .graph
                .commits
                .iter()
                .flat_map(|c| c.badges.iter())
                .find(|b| b.kind == kind && b.name == name)
                .unwrap_or_else(|| panic!("a {kind:?} badge {name}"))
                .clone();
            v.badge_menu(&badge, &view.downgrade())
        })
    }

    fn clipboard(cx: &mut TestAppContext) -> Option<String> {
        cx.read_from_clipboard().and_then(|c| c.text())
    }

    #[gpui_kit::test]
    fn commit_menu_creates_branches_and_tags_at_that_commit(cx: &mut TestAppContext) {
        let repo = two_commits("graph-menu-names");
        let (app, w) = in_app(cx, &repo);
        let first = hash(cx, &w, 1);
        for (key, name) in [
            ("graph.menu.branch_here", "at-first"),
            ("graph.menu.create_tag", "light"),
            ("graph.menu.create_annotated_tag", "heavy"),
        ] {
            run(&app, cx, |cx| commit_menu(cx, &w, 1), tr(key));
            type_prompt(cx, &w, name);
            assert!(click(cx, &w, "name-go"));
            assert_eq!(state(cx, &w)["prompt"], Value::Null, "{key}");
        }
        assert_eq!(repo.git(&["rev-parse", "at-first"]), first);
        assert_eq!(repo.git(&["cat-file", "-t", "light"]), "commit");
        assert_eq!(repo.git(&["cat-file", "-t", "heavy"]), "tag");
        // A finished action is also reported to the app.
        assert!(app.read(cx, |a, _| !a.alerts.is_empty()));
    }

    #[gpui_kit::test]
    fn commit_menu_cherry_picks_and_reverts_onto_the_current_branch(cx: &mut TestAppContext) {
        let repo = two_commits("graph-menu-pick");
        repo.git(&["switch", "-q", "-c", "side"]);
        repo.commit("b.txt", "b\n", "side work");
        repo.git(&["switch", "-q", "main"]);
        let (app, w) = in_app(cx, &repo);
        let side = state(cx, &w)["rows"]
            .as_array()
            .unwrap()
            .iter()
            .position(|r| r["subject"] == "side work")
            .expect("the side commit is listed");
        run(&app, cx, |cx| commit_menu(cx, &w, side), tr("graph.menu.cherry_pick"));
        assert_eq!(repo.git(&["log", "-1", "--format=%s"]), "side work");
        assert!(repo.work.join("b.txt").exists());
        run(&app, cx, |cx| commit_menu(cx, &w, 0), tr("graph.menu.revert"));
        assert!(repo.git(&["log", "-1", "--format=%s"]).starts_with("Revert"));
        assert!(!repo.work.join("b.txt").exists());
    }

    #[gpui_kit::test]
    fn commit_menu_merges_a_branch_tip_into_the_current_branch(cx: &mut TestAppContext) {
        let repo = two_commits("graph-menu-merge");
        repo.git(&["switch", "-q", "-c", "topic"]);
        repo.commit("t.txt", "t\n", "topic work");
        repo.git(&["switch", "-q", "main"]);
        repo.commit("m.txt", "m\n", "main work");
        let (app, w) = in_app(cx, &repo);
        let row = state(cx, &w)["rows"].as_array().unwrap().iter().position(|r| r["subject"] == "topic work").unwrap();
        let label = crate::i18n::tr_args("graph.menu.merge_ref_into", &[("name", &"topic"), ("branch", &"main")]);
        run(&app, cx, |cx| commit_menu(cx, &w, row), &label);
        assert!(repo.work.join("t.txt").exists());
        assert_eq!(repo.git(&["rev-list", "--count", "--merges", "HEAD"]), "1");
    }

    #[gpui_kit::test]
    fn reset_opens_its_modes_and_soft_keeps_the_changes_staged(cx: &mut TestAppContext) {
        let repo = two_commits("graph-menu-reset");
        let (app, w) = in_app(cx, &repo);
        let first = hash(cx, &w, 1);
        run(&app, cx, |cx| commit_menu(cx, &w, 1), tr("graph.menu.reset"));
        // The modes come up as a second menu in the same place.
        assert!(app.act(cx, |a, window, cx| a.pick_menu(tr("graph.menu.reset_soft"), window, cx)));
        assert_eq!(repo.git(&["rev-parse", "HEAD"]), first);
        assert_eq!(repo.git(&["diff", "--cached", "--name-only"]), "a.txt");
    }

    #[gpui_kit::test]
    fn commit_menu_compares_with_the_working_tree_or_a_picked_commit(cx: &mut TestAppContext) {
        let repo = two_commits("graph-menu-compare");
        repo.commit("b.txt", "b\n", "third");
        let (app, w) = in_app(cx, &repo);
        run(&app, cx, |cx| commit_menu(cx, &w, 2), tr("graph.menu.compare"));
        assert_eq!(state(cx, &w)["compare"], serde_json::json!(["a.txt", "b.txt"]));
        // Pick the newest commit, then compare the oldest with it.
        run(&app, cx, |cx| commit_menu(cx, &w, 0), tr("graph.menu.compare_pick"));
        assert!(state(cx, &w)["notice"]["ok"].is_string());
        let base = hash(cx, &w, 0);
        let label = crate::i18n::tr_args("graph.menu.compare_with_base", &[("hash", &&base[..7])]);
        run(&app, cx, |cx| commit_menu(cx, &w, 2), &label);
        assert_eq!(state(cx, &w)["compare"], serde_json::json!(["a.txt", "b.txt"]));
        cx.update(|cx| assert_eq!(w.1.read(cx).compare_base, None, "the pick is used once"));
    }

    #[gpui_kit::test]
    fn commit_menu_copies_hash_author_message_and_ref_names(cx: &mut TestAppContext) {
        let repo = two_commits("graph-menu-copy");
        repo.git(&["tag", "v1"]);
        let (app, w) = in_app(cx, &repo);
        let head = hash(cx, &w, 0);
        run(&app, cx, |cx| commit_menu(cx, &w, 0), tr("graph.menu.copy_hash"));
        assert_eq!(clipboard(cx), Some(head.clone()));
        run(&app, cx, |cx| commit_menu(cx, &w, 0), tr("graph.menu.copy_short_hash"));
        assert_eq!(clipboard(cx), Some(head[..7].to_owned()));
        run(&app, cx, |cx| commit_menu(cx, &w, 0), tr("graph.menu.copy_author"));
        assert_eq!(clipboard(cx).as_deref(), Some("Test Author <author@example.invalid>"));
        run(&app, cx, |cx| commit_menu(cx, &w, 0), tr("graph.menu.copy_message"));
        assert_eq!(clipboard(cx).as_deref(), Some("second"));
        let label = crate::i18n::tr_args("graph.menu.copy_ref_name", &[("name", &"v1")]);
        run(&app, cx, |cx| commit_menu(cx, &w, 0), &label);
        assert_eq!(clipboard(cx).as_deref(), Some("v1"));
    }

    #[gpui_kit::test]
    fn commit_menu_checks_out_a_ref_on_that_commit(cx: &mut TestAppContext) {
        let repo = two_commits("graph-menu-ref");
        repo.git(&["branch", "other", "HEAD~1"]);
        let (app, w) = in_app(cx, &repo);
        let label = crate::i18n::tr_args("graph.menu.checkout_ref", &[("name", &"other")]);
        run(&app, cx, |cx| commit_menu(cx, &w, 1), &label);
        assert_eq!(repo.git(&["branch", "--show-current"]), "other");
        // The detached checkout asks first.
        run(&app, cx, |cx| commit_menu(cx, &w, 0), tr("graph.menu.checkout_commit"));
        assert!(state(cx, &w)["prompt"]["confirm"].is_string());
    }

    #[gpui_kit::test]
    fn commit_menu_rewrites_go_through_the_view(cx: &mut TestAppContext) {
        let repo = two_commits("graph-menu-rewrite");
        let (app, w) = in_app(cx, &repo);
        run(&app, cx, |cx| commit_menu(cx, &w, 0), tr("graph.menu.reword"));
        assert_eq!(state(cx, &w)["prompt"]["rewrite"], "Reword");
        click(cx, &w, "cancel");
        run(&app, cx, |cx| commit_menu(cx, &w, 0), tr("graph.menu.drop"));
        assert_eq!(state(cx, &w)["prompt"]["button"], tr("graph.button.drop"));
        click(cx, &w, "cancel");
        run(&app, cx, |cx| commit_menu(cx, &w, 0), tr("graph.menu.squash"));
        assert_eq!(state(cx, &w)["prompt"]["rewrite"], "Squash");
        assert_eq!(state(cx, &w)["prompt"]["message"], "first\n\nsecond");
    }

    #[gpui_kit::test]
    fn badge_menu_checks_out_merges_and_rebases_other_branches(cx: &mut TestAppContext) {
        let repo = two_commits("graph-badge-merge");
        repo.git(&["switch", "-q", "-c", "topic"]);
        repo.commit("t.txt", "t\n", "topic work");
        repo.git(&["switch", "-q", "main"]);
        let (app, w) = in_app(cx, &repo);
        let merge = crate::i18n::tr_args("graph.menu.merge_into", &[("branch", &"main")]);
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Local, "topic"), &merge);
        assert!(repo.work.join("t.txt").exists(), "{}", state(cx, &w)["notice"]);
        let checkout = crate::i18n::tr_args("graph.menu.checkout_ref", &[("name", &"topic")]);
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Local, "topic"), &checkout);
        assert_eq!(repo.git(&["branch", "--show-current"]), "topic");
        // topic is behind main now: rebasing it onto main fast-forwards it.
        let rebase = crate::i18n::tr_args("graph.menu.rebase_onto", &[("branch", &"topic")]);
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Local, "main"), &rebase);
        assert_eq!(repo.git(&["rev-parse", "topic"]), repo.git(&["rev-parse", "main"]));
    }

    #[gpui_kit::test]
    fn dirty_checkout_from_a_badge_asks_first(cx: &mut TestAppContext) {
        let repo = two_commits("graph-badge-dirty");
        repo.git(&["branch", "other"]);
        std::fs::write(repo.work.join("a.txt"), "dirty\n").unwrap();
        let (app, w) = in_app(cx, &repo);
        let checkout = crate::i18n::tr_args("graph.menu.checkout_ref", &[("name", &"other")]);
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Local, "other"), &checkout);
        let s = state(cx, &w);
        assert!(s["prompt"]["confirm"].as_str().unwrap().contains(tr("graph.confirm.dirty")));
        assert_eq!(s["prompt"]["args"], serde_json::json!(["switch", "other"]));
        assert!(click(cx, &w, "confirm"));
        assert_eq!(repo.git(&["branch", "--show-current"]), "other");
    }

    #[gpui_kit::test]
    fn tag_badge_checks_out_detached_and_deletes_after_confirming(cx: &mut TestAppContext) {
        let repo = two_commits("graph-badge-tag");
        repo.git(&["tag", "v1", "HEAD~1"]);
        let (app, w) = in_app(cx, &repo);
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Tag, "v1"), tr("graph.menu.copy_tag"));
        assert_eq!(clipboard(cx).as_deref(), Some("v1"));
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Tag, "v1"), tr("graph.menu.delete"));
        assert_eq!(state(cx, &w)["prompt"]["args"], serde_json::json!(["tag", "-d", "--", "v1"]));
        assert!(click(cx, &w, "confirm"));
        assert_eq!(repo.git(&["tag", "--list"]), "");
        repo.git(&["tag", "v2", "HEAD~1"]);
        let (app, w) = in_app(cx, &repo);
        let checkout = crate::i18n::tr_args("graph.menu.checkout_ref", &[("name", &"v2")]);
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Tag, "v2"), &checkout);
        assert_eq!(repo.git(&["rev-parse", "HEAD"]), repo.git(&["rev-parse", "v2^{commit}"]));
        assert!(repo.git_ok(&["symbolic-ref", "-q", "HEAD"]).is_none(), "HEAD is detached");
    }

    #[gpui_kit::test]
    fn local_badge_renames_branches_and_compares_with_head(cx: &mut TestAppContext) {
        let repo = two_commits("graph-badge-rename");
        repo.git(&["branch", "old", "HEAD~1"]);
        let (app, w) = in_app(cx, &repo);
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Local, "old"), tr("graph.menu.rename"));
        assert_eq!(state(cx, &w)["prompt"]["name"], "old", "the old name is filled in");
        type_prompt(cx, &w, "new");
        click(cx, &w, "name-go");
        assert_eq!(repo.git(&["branch", "--list", "--format=%(refname:short)", "new"]), "new");
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Local, "new"), tr("graph.menu.compare_current"));
        assert_eq!(state(cx, &w)["compare"], serde_json::json!(["a.txt"]));
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Local, "new"), tr("graph.menu.branch_here"));
        type_prompt(cx, &w, "from-new");
        click(cx, &w, "name-go");
        assert_eq!(repo.git(&["rev-parse", "from-new"]), repo.git(&["rev-parse", "new"]));
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Local, "new"), tr("graph.menu.delete"));
        assert!(click(cx, &w, "confirm"));
        assert_eq!(repo.git(&["branch", "--list", "new"]), "");
    }

    #[gpui_kit::test]
    fn remote_actions_on_badges_stop_when_the_remote_cannot_be_reached(cx: &mut TestAppContext) {
        let repo = two_commits("graph-badge-remote");
        repo.git(&["push", "-q", "-u", "origin", "main"]);
        repo.git(&["branch", "local-only"]);
        let (app, w) = in_app(cx, &repo);
        // The automatic fetch never follows a local path remote, so actions that fetch first stop there.
        let push = crate::i18n::tr_args("graph.menu.push", &[("remote", &"origin")]);
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Local, "local-only"), &push);
        assert!(state(cx, &w)["notice"]["error"].is_string());
        let publish = crate::i18n::tr_args("graph.menu.publish", &[("upstream", &"origin/local-only")]);
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Local, "local-only"), &publish);
        assert!(state(cx, &w)["notice"]["error"].is_string());
        assert!(repo.git_ok(&["rev-parse", "-q", "--verify", "refs/remotes/origin/local-only"]).is_none());
        // A fetch the user asks for follows the remote as configured; only the automatic one is limited.
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Local, "main"), tr("graph.action.fetch"));
        assert!(state(cx, &w)["notice"]["ok"].is_string());
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Local, "main"), tr("graph.action.pull"));
        assert!(state(cx, &w)["notice"]["error"].is_string());
    }

    #[gpui_kit::test]
    fn synced_branch_menu_tracks_force_pushes_and_deletes_on_the_remote_after_asking(cx: &mut TestAppContext) {
        let repo = two_commits("graph-badge-synced");
        repo.git(&["push", "-q", "origin", "main"]);
        let (app, w) = in_app(cx, &repo);
        let track = crate::i18n::tr_args("graph.menu.set_upstream", &[("upstream", &"origin/main")]);
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Local, "main"), &track);
        assert_eq!(repo.git(&["rev-parse", "--abbrev-ref", "main@{u}"]), "origin/main");
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Local, "main"), tr("graph.menu.force_push"));
        assert_eq!(state(cx, &w)["prompt"]["args"][1], "--force-with-lease");
        click(cx, &w, "cancel");
        let delete = crate::i18n::tr_args("graph.menu.delete_remote", &[("remote", &"origin")]);
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Local, "main"), &delete);
        assert_eq!(state(cx, &w)["prompt"]["args"], serde_json::json!(["push", "origin", "--delete", "refs/heads/main"]));
        click(cx, &w, "cancel");
    }

    #[gpui_kit::test]
    fn remote_branch_badge_tracks_it_locally_and_deletes_it_on_the_remote(cx: &mut TestAppContext) {
        let repo = two_commits("graph-badge-remote-branch");
        repo.git(&["push", "-q", "origin", "HEAD~1:refs/heads/rem"]);
        let (app, w) = in_app(cx, &repo);
        let delete = crate::i18n::tr_args("graph.menu.delete_remote", &[("remote", &"origin")]);
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Remote, "origin/rem"), &delete);
        assert_eq!(state(cx, &w)["prompt"]["args"], serde_json::json!(["push", "origin", "--delete", "refs/heads/rem"]));
        click(cx, &w, "cancel");
        let checkout = crate::i18n::tr_args("graph.menu.checkout_ref", &[("name", &"origin/rem")]);
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Remote, "origin/rem"), &checkout);
        assert_eq!(repo.git(&["branch", "--show-current"]), "rem");
        assert_eq!(repo.git(&["rev-parse", "--abbrev-ref", "rem@{u}"]), "origin/rem");
    }

    #[gpui_kit::test]
    fn stash_menu_applies_shows_branches_and_drops(cx: &mut TestAppContext) {
        let repo = two_commits("graph-stash-menu");
        std::fs::write(repo.work.join("a.txt"), "wip\n").unwrap();
        repo.git(&["stash", "push", "-q", "-m", "wip"]);
        let (app, w) = in_app(cx, &repo);
        let stash = "stash@{0}";
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Stash, stash), tr("graph.menu.copy_message"));
        assert!(clipboard(cx).is_some_and(|m| m.contains("wip")));
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Stash, stash), tr("graph.menu.stash_show"));
        assert_eq!(state(cx, &w)["compare"], serde_json::json!(["a.txt"]));
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Stash, stash), tr("graph.menu.stash_apply"));
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "wip\n");
        repo.git(&["checkout", "-q", "--", "a.txt"]);
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Stash, stash), tr("graph.menu.stash_drop"));
        let id = repo.git(&["rev-parse", "stash@{0}"]);
        assert_eq!(state(cx, &w)["prompt"]["args"], serde_json::json!(["stash", "drop", id]));
        click(cx, &w, "cancel");
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Stash, stash), tr("graph.menu.stash_branch"));
        type_prompt(cx, &w, "from-stash");
        click(cx, &w, "name-go");
        assert_eq!(repo.git(&["branch", "--show-current"]), "from-stash");
        assert_eq!(repo.git(&["stash", "list"]), "");
    }

    fn notice(cx: &mut TestAppContext, w: &Win) -> String {
        state(cx, w)["notice"]["error"].as_str().unwrap_or_default().to_owned()
    }

    #[gpui_kit::test]
    fn dropping_a_stash_hits_the_one_shown_after_the_list_moved(cx: &mut TestAppContext) {
        let repo = two_commits("graph-stash-moved");
        std::fs::write(repo.work.join("a.txt"), "old\n").unwrap();
        repo.git(&["stash", "push", "-q", "-m", "old"]);
        let (app, w) = in_app(cx, &repo);
        let drop = tr("graph.menu.stash_drop");
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Stash, "stash@{0}"), drop);
        // An agent stashes while the question is open: the old one is stash@{1} now.
        std::fs::write(repo.work.join("a.txt"), "new\n").unwrap();
        repo.git(&["stash", "push", "-q", "-m", "new"]);
        assert!(click(cx, &w, "confirm"));
        let left = repo.git(&["stash", "list"]);
        assert!(left.contains("new") && left.lines().count() == 1, "{left}");
        // Dropped elsewhere meanwhile: nothing else goes in its place.
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Stash, "stash@{0}"), drop);
        repo.git(&["stash", "drop", "-q"]);
        std::fs::write(repo.work.join("a.txt"), "third\n").unwrap();
        repo.git(&["stash", "push", "-q", "-m", "third"]);
        assert!(click(cx, &w, "confirm"));
        assert_eq!(notice(cx, &w), tr("graph.error.gone"));
        assert!(repo.git(&["stash", "list"]).contains("third"));
    }

    #[gpui_kit::test]
    fn reset_and_rewrite_stop_when_another_branch_is_checked_out(cx: &mut TestAppContext) {
        let repo = two_commits("graph-branch-moved");
        let (_app, w) = in_app(cx, &repo);
        let (first, second) = (hash(cx, &w, 1), hash(cx, &w, 0));
        let changed = crate::i18n::tr_args("graph.error.branch_changed", &[("was", &"main"), ("now", &"side")]);
        let (window, view) = (w.0, w.1.clone());
        let reset = |v: &mut GraphView, cx: &mut gpui_kit::Context<GraphView>| v.reset(ResetMode::Hard, first.clone(), v.shown(), cx);
        test_ui::act(cx, window, &view, |v, _, cx| reset(v, cx));
        repo.git(&["switch", "-q", "-c", "side"]);
        click(cx, &w, "confirm");
        assert_eq!(notice(cx, &w), changed);
        for (kind, go) in [(Rewrite::Drop, "confirm"), (Rewrite::Reword, "message-go")] {
            repo.git(&["switch", "-q", "main"]);
            test_ui::act(cx, window, &view, |v, _, cx| v.load_status(cx));
            test_ui::act(cx, window, &view, |v, window, cx| v.rewrite(kind, second.clone(), v.shown(), window, cx));
            repo.git(&["switch", "-q", "side"]);
            click(cx, &w, go);
            assert_eq!(notice(cx, &w), changed, "{kind:?}");
        }
        assert_eq!(state(cx, &w)["prompt"]["message"], "second", "a typed message stays");
        assert_eq!(repo.git(&["rev-parse", "main", "side"]), format!("{second}\n{second}"));
        // The same branch with a commit the question did not know.
        test_ui::act(cx, window, &view, |v, _, cx| reset(v, cx));
        repo.commit("a.txt", "3\n", "third");
        click(cx, &w, "confirm");
        assert_eq!(notice(cx, &w), crate::i18n::tr_args("graph.error.head_moved", &[("branch", &"side")]));
        assert_eq!(repo.git(&["log", "-1", "--format=%s"]), "third");
    }

    #[gpui_kit::test]
    fn a_menu_entry_stops_when_the_view_shows_another_branch(cx: &mut TestAppContext) {
        let repo = two_commits("graph-menu-moved");
        repo.git(&["switch", "-q", "-c", "topic"]);
        repo.commit("t.txt", "t\n", "topic work");
        repo.git(&["switch", "-q", "main"]);
        let (app, w) = in_app(cx, &repo);
        let merge = crate::i18n::tr_args("graph.menu.merge_into", &[("branch", &"main")]);
        let open = badge_menu(cx, &w, RefKind::Local, "topic");
        repo.git(&["switch", "-q", "-c", "side"]);
        test_ui::act(cx, w.0, &w.1, |v, _, cx| v.load_status(cx));
        assert_eq!(state(cx, &w)["status"]["branch"], "side");
        run(&app, cx, |_| open, &merge);
        assert!(notice(cx, &w).contains("side"));
        assert_eq!(repo.git(&["rev-parse", "side"]), repo.git(&["rev-parse", "main"]));
    }

    #[gpui_kit::test]
    fn deleting_a_branch_stops_when_it_got_new_commits(cx: &mut TestAppContext) {
        let repo = two_commits("graph-delete-moved");
        repo.git(&["switch", "-q", "-c", "work"]);
        repo.commit("w.txt", "1\n", "known");
        repo.git(&["switch", "-q", "main"]);
        let (_app, w) = in_app(cx, &repo);
        test_ui::act(cx, w.0, &w.1, |v, _, cx| v.delete_branch("work".into(), cx));
        repo.git(&["switch", "-q", "work"]);
        repo.commit("w.txt", "2\n", "unseen");
        repo.git(&["switch", "-q", "main"]);
        assert!(click(cx, &w, "confirm"));
        assert_eq!(notice(cx, &w), crate::i18n::tr_args("graph.error.head_moved", &[("branch", &"work")]));
        assert_eq!(repo.git(&["log", "-1", "--format=%s", "work"]), "unseen");
    }

    #[gpui_kit::test]
    fn a_detached_checkout_counts_as_another_place(cx: &mut TestAppContext) {
        let repo = two_commits("graph-detached-moved");
        repo.git(&["switch", "-q", "--detach"]);
        let (_app, w) = in_app(cx, &repo);
        let shown = cx.update(|cx| w.1.read(cx).shown());
        let pick = || super::Op::CherryPick { hash: shown.head.clone().unwrap(), merge: false };
        assert!(shown.settle(&repo.work, pick()).is_ok());
        repo.git(&["switch", "-q", "--detach", "HEAD~1"]);
        assert!(shown.settle(&repo.work, pick()).is_err());
    }

    #[gpui_kit::test]
    fn the_shown_checkout_is_known_without_rows_or_status(cx: &mut TestAppContext) {
        let repo = two_commits("graph-shown");
        let (_app, w) = in_app(cx, &repo);
        let want = cx.update(|cx| w.1.read(cx).shown());
        assert_eq!((want.branch.as_deref(), want.head.clone()), (Some("main"), Some(hash(cx, &w, 0))));
        test_ui::act(cx, w.0, &w.1, |v, _, _| {
            let status = v.status.take();
            assert_eq!(v.shown(), want, "from the rows");
            v.status = status;
            let rows = std::mem::replace(&mut v.graph, Rc::new(Graph::new(Vec::new())));
            assert_eq!(v.shown(), want, "from the status, when HEAD lies below the rows");
            v.graph = rows;
        });
    }

    #[gpui_kit::test]
    fn comparing_from_a_menu_finds_its_commit_after_a_reload(cx: &mut TestAppContext) {
        let repo = two_commits("graph-compare-moved");
        let (app, w) = in_app(cx, &repo);
        let (old, new) = (commit_menu(cx, &w, 1), commit_menu(cx, &w, 0));
        repo.git(&["reset", "-q", "--hard", "HEAD~1"]);
        let commits = graph::load(&repo.work).unwrap();
        test_ui::act(cx, w.0, &w.1, |v, _, cx| v.replace_graph(commits, cx));
        run(&app, cx, |_| old, tr("graph.menu.compare"));
        cx.update(|cx| assert_eq!(w.1.read(cx).selected, Some(0)));
        run(&app, cx, |_| new, tr("graph.menu.compare"));
        assert_eq!(notice(cx, &w), tr("graph.error.gone"));
    }

    #[gpui_kit::test]
    fn stash_pop_from_the_menu_restores_and_removes_it(cx: &mut TestAppContext) {
        let repo = two_commits("graph-stash-pop");
        std::fs::write(repo.work.join("a.txt"), "wip\n").unwrap();
        repo.git(&["stash", "push", "-q"]);
        let (app, w) = in_app(cx, &repo);
        run(&app, cx, |cx| badge_menu(cx, &w, RefKind::Stash, "stash@{0}"), tr("graph.menu.stash_pop"));
        assert_eq!(std::fs::read_to_string(repo.work.join("a.txt")).unwrap(), "wip\n");
        assert_eq!(repo.git(&["stash", "list"]), "");
    }

    #[gpui_kit::test]
    fn commit_button_opens_the_source_control_commit_box(cx: &mut TestAppContext) {
        let repo = two_commits("graph-commit-box");
        let (app, w) = in_app(cx, &repo);
        assert!(click(cx, &w, "commit"));
        test_ui::settle(cx, app.window);
        assert!(app.read(cx, |a, _| a.panel == crate::app::Panel::SourceControl));
    }

    #[gpui_kit::test]
    fn repo_picker_chooses_with_the_keyboard(cx: &mut TestAppContext) {
        let base = std::env::temp_dir().join(format!("cozzle-ui-picker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for name in ["one", "two"] {
            let dir = base.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let git = |args: &[&str]| {
                let ok = std::process::Command::new("git").arg("-C").arg(&dir).args(args).status().unwrap();
                assert!(ok.success());
            };
            git(&["init", "-q", "-b", "main"]);
            git(&["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", name]);
        }
        let app = test_ui::open_app(cx, &[&base]);
        app.act(cx, |a, window, cx| a.open_tab_here(TabKind::Graph, window, cx));
        let picking = |cx: &mut TestAppContext| {
            app.read(cx, |a, _| matches!(a.workspaces[0].tabs[a.active_tab].graph, Some(GraphState::Pick(_))))
        };
        test_ui::wait_until(cx, app.window, |cx| picking(cx));
        app.keys(cx, "down");
        app.keys(cx, "up");
        app.keys(cx, "down");
        app.keys(cx, "enter");
        test_ui::wait_until(cx, app.window, |cx| {
            app.read(cx, |a, _| matches!(a.workspaces[0].tabs[a.active_tab].graph, Some(GraphState::Ready(_))))
        });
        let chosen = app.read(cx, |a, _| a.workspaces[0].tabs[a.active_tab].repo.clone());
        assert!(chosen.is_some_and(|p| p.ends_with("two")), "the second repository");
        let _ = std::fs::remove_dir_all(&base);
    }
}
