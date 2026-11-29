//! cozzle 메인 창: 좌측 워크스페이스, 가운데 탭, 우측 패널, 하단 상태 줄.

use std::path::{Path, PathBuf};

use gpui_cn::terminal::{
    LocalTerminalOptions, Terminal, TerminalEvent, TerminalState, WorkingDirectory,
};
use gpui_kit::component::input::{Editor, EditorState, Input, InputEvent, InputState, Position};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::{tr, tr_args};

use crate::agent_config;
use crate::browser::Browser;
use crate::code_editor;
use crate::graph::{self, Graph, GraphState};
use crate::icons;
use crate::menu::{self, Menu, danger, item, separator, with_keys};
use crate::sessions::{self, Agent, Session};
use crate::settings::{self, Settings};
use crate::shortcuts::{
    self, ClearNotifications, CloseTab, CloseWorkspace, CommandPalette, Commit, CycleDevice,
    DuplicateTab, FocusAddress, FocusLeftPane, FocusRightPane, GoBack, GoForward, NewBrowser,
    NewGraph, NewTerminal, NewWorkspace, NextTab, PreviousTab, Push, Reload, RenameTab, SaveFile,
    SelectTab, SelectWorkspace, ShowAgent, ShowFiles, ShowNotifications, ShowSearch, ShowSettings,
    ShowShortcuts, ShowSourceControl, ToggleInspector, ToggleMarkdownView, ToggleSidebar,
    ToggleSplit, ToggleWorkspace,
};
use crate::theme;
use crate::usage::{self, AgentUsage, Usage};
use crate::workspace::{self as ws_git, Hit, TabKind, Workspace};

#[path = "ai_edits_view.rs"]
mod ai_edits_view;
#[path = "alerts.rs"]
mod alerts;
#[path = "commands.rs"]
mod commands;
#[path = "graph_view.rs"]
pub(crate) mod graph_view;
#[path = "split.rs"]
mod split;
#[path = "subagent_view.rs"]
mod subagent_view;
#[path = "tab_motion.rs"]
mod tab_motion;
use tab_motion::DraggedTab;
#[path = "term_find.rs"]
mod term_find;
#[path = "term_link.rs"]
mod term_link;
#[path = "term_scroll.rs"]
mod term_scroll;

const SIDEBAR_WIDTH: f32 = 240.;
const INSPECTOR_WIDTH: f32 = 304.;
/// 끌어서 바꾸는 사이드바 넓이의 범위.
const SIDE_MIN: f32 = 180.;
/// 우측 패널은 구역 버튼 줄이 들어갈 만큼은 남긴다.
const INSPECTOR_MIN: f32 = 280.;
const SIDE_MAX: f32 = 600.;
/// 이보다 좁게 끌면 사이드바를 닫는다.
const SIDE_SNAP: f32 = 120.;
/// 사이드바를 넓혀도 가운데에 남기는 폭.
const CENTER_MIN: f32 = 320.;
/// 사이드바 가장자리의 끌기 손잡이 폭.
const HANDLE_WIDTH: f32 = 5.;
const BAR_HEIGHT: f32 = 30.;
const ROW_HEIGHT: f32 = 26.;
const STATUS_HEIGHT: f32 = 26.;
const TAB_MIN_WIDTH: f32 = 128.;
/// macOS 신호등 버튼이 차지하는 폭. 그 오른쪽에서 앱 이름을 시작한다.
const TRAFFIC_LIGHT_INSET: f32 = 78.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Panel {
    Files,
    SourceControl,
    Search,
    /// Claude Code·Codex 구성과 세션 기록.
    Agent,
    /// 상단 벨 버튼. 구역 버튼 줄에는 없다.
    Notifications,
    /// 상단 톱니 버튼. 구역 버튼 줄에는 없다.
    Settings,
}

impl Panel {
    /// 세션에 적는 순서.
    const SAVED: [Panel; 6] = [
        Panel::Files,
        Panel::SourceControl,
        Panel::Search,
        Panel::Agent,
        Panel::Notifications,
        Panel::Settings,
    ];
    const ALL: [Panel; 4] = [
        Panel::Files,
        Panel::SourceControl,
        Panel::Search,
        Panel::Agent,
    ];

    fn label(self) -> &'static str {
        match self {
            Panel::Files => tr("shortcuts.show_files"),
            Panel::SourceControl => tr("shortcuts.show_source_control"),
            Panel::Search => tr("shortcuts.show_search"),
            Panel::Agent => tr("shortcuts.show_agent"),
            Panel::Notifications => tr("shortcuts.show_notifications"),
            Panel::Settings => tr("shortcuts.settings"),
        }
    }

    /// 우측 패널 탭 줄에 그리는 아이콘. 이름은 툴팁으로 보인다.
    fn icon(self) -> &'static str {
        match self {
            Panel::Files => "files",
            Panel::SourceControl => "git-branch",
            Panel::Search => "search",
            Panel::Agent => "bot",
            Panel::Notifications => "bell",
            Panel::Settings => "settings",
        }
    }
}

pub struct CozzleApp {
    workspaces: Vec<Workspace>,
    active_workspace: usize,
    active_tab: usize,
    panel: Panel,
    /// 새 탭 메뉴를 펼친 워크스페이스.
    new_tab_menu: Option<usize>,
    sessions: Vec<Session>,
    agent_tab: AgentTab,
    /// 보고 있는 워크스페이스의 Claude Code·Codex 구성. 읽기 전이면 `None`.
    agent_config: Option<(PathBuf, Vec<agent_config::Item>)>,
    /// 구성 탭에서 보고 있는 도구.
    agent_tool: agent_config::Tool,
    /// 펼친 구성 묶음. 처음엔 모두 접혀 있다.
    agent_open: std::collections::HashSet<(agent_config::Tool, &'static str)>,
    /// 가려진 같은 이름 항목까지 펼친 줄(도구, 묶음, 이름).
    agent_shadow_open: std::collections::HashSet<(agent_config::Tool, &'static str, String)>,
    usage: Usage,
    /// 탭에서 도는 Claude Code의 작업 상태. 탭 번호로 찾는다.
    agent_states: std::collections::HashMap<usize, crate::agent_state::Tracked>,
    /// 보지 않는 사이 일을 마친 에이전트 탭. 그 탭을 보면 지운다.
    agent_done: std::collections::HashSet<usize>,
    /// 에이전트 탭 작업 폴더의 (브랜치, 떨어진 HEAD인지). 상태와 함께 읽는다.
    tab_branches: std::collections::HashMap<usize, (String, bool)>,
    /// 탭 터미널이 마지막으로 알림을 보낸 때. 입력 대기 알림이 겹치지 않게 본다.
    terminal_notices: std::collections::HashMap<usize, std::time::Instant>,
    search_input: Entity<InputState>,
    /// 마지막 검색의 결과. 검색 중이면 `None`.
    search: Option<Result<Vec<Hit>, String>>,
    searched: bool,
    /// 저장소마다 따로 적는 커밋 메시지 칸. 소스 제어 패널을 그릴 때 만든다.
    commit_inputs: std::collections::HashMap<PathBuf, Entity<InputState>>,
    /// 커밋·올리기가 도는 저장소. 그 묶음의 버튼만 잠근다.
    git_busy: std::collections::HashSet<PathBuf>,
    /// 저장소마다 마지막 커밋·올리기의 결과.
    git_result: std::collections::HashMap<PathBuf, Result<String, String>>,
    /// 기본 접힘(바뀐 게 없으면 접힘)을 뒤집은 저장소 묶음.
    repo_toggled: std::collections::HashSet<PathBuf>,
    /// 마지막으로 만진 저장소 묶음. 단축키가 갈 곳을 정할 때 쓴다.
    last_repo: Option<PathBuf>,
    /// 소스 제어 패널을 열며 커밋 칸에 포커스를 주기로 했는지. 칸은 그릴 때 생긴다.
    focus_commit: bool,
    /// 지금 단축키가 갈 저장소. 패널을 그릴 때 정한다.
    shortcut_target: Option<PathBuf>,
    /// 탭 줄 오른쪽 + 메뉴를 펼쳤는지.
    strip_menu: bool,
    /// 새것이 앞.
    alerts: Vec<Alert>,
    /// 다음 알림 번호. 운영체제 알림을 누르면 이 번호로 목록의 알림을 찾아 읽음으로 칠한다.
    alert_seq: u64,
    /// 보고 있는 워크스페이스의 실제 설정(기본값 ← 사용자 ← 워크스페이스).
    settings: Settings,
    /// `settings`를 어느 워크스페이스 기준으로 셈했는지.
    settings_root: Option<PathBuf>,
    /// 사용자 설정 파일의 값.
    user_settings: Settings,
    user_stamp: Option<std::time::SystemTime>,
    /// 읽은 Ghostty 설정. 파일이 없으면 `None`.
    ghostty: Option<std::sync::Arc<crate::ghostty::Ghostty>>,
    /// Ghostty 설정을 읽을 때 앱이 어두운 모양이었는지. 바뀌면 `light:X,dark:Y` 테마를 다시 고른다.
    ghostty_dark: bool,
    settings_error: Option<String>,
    /// 설정을 바꾼 뒤 몇 초 보이는 한마디.
    settings_notice: Option<SettingsNotice>,
    /// `settings_notice`마다 다른 번호. 늦게 온 지우기가 새 한마디를 지우지 않게 한다.
    settings_notice_seq: usize,
    /// 브라우저 설정의 사이트 데이터 지우기를 한 번 눌러 확인을 기다리는지.
    confirm_clear_site_data: bool,
    /// 설정 > 브라우저의 로그인 정보 묶음.
    logins_panel: Entity<crate::logins_view::LoginsPanel>,
    /// 페이지가 새 창으로 열어 새 탭이 된 것들: (연 탭 id, 새 탭 id, 주소). 오래된 것부터.
    popups: Vec<(usize, usize, String)>,
    /// 지난번 그릴 때 보이던 Git 그래프. 새로 보이게 된 그래프만 가져오게 한다.
    shown_graphs: Vec<EntityId>,
    /// 아무것도 포커스를 갖지 않을 때 단축키를 받는 자리.
    focus: FocusHandle,
    menu: Option<Menu<CozzleApp>>,
    /// 이름을 바꾸는 중인 탭과 입력 칸을 보인 자리.
    renaming: Option<(usize, RenamePlace)>,
    rename_input: Entity<InputState>,
    /// 파일 목록에서 이름을 적는 중인 줄.
    file_edit: Option<FileEdit>,
    file_input: Entity<InputState>,
    /// 파일 목록에서 잘라내거나 복사해 둔 항목. 참이면 잘라내기다.
    file_clip: Option<(PathBuf, bool)>,
    sidebar_hidden: bool,
    inspector_hidden: bool,
    sidebar_width: f32,
    inspector_width: f32,
    /// ⌘(다른 운영체제는 Ctrl)를 누르고 있어 버튼 위에 단축키를 보일지.
    /// 오래 누르고 있는 보조 키(⌘ 또는 ⌥). 그 키를 쓰는 버튼 위에 단축키를 보인다.
    show_hints: Option<&'static str>,
    /// 보조 키를 누를 때마다 올린다. 늦게 끝난 타이머가 지난 누름에 반응하지 않게 한다.
    hint_press: u64,
    palette: Option<Palette>,
    settings_tab: SettingsTab,
    /// cozzle 터미널에 넣는 CLI 환경 변수. 서버를 못 열었으면 비어 있다.
    ipc_env: Vec<(String, String)>,
    /// 에이전트가 도는 동안 잠자기를 막는 프로세스.
    awake: Option<std::process::Child>,
    /// 저장하지 않은 편집 탭이나 프로그램이 도는 터미널을 닫으려 할 때 띄울 확인 창.
    /// 다음 그리기 때 창에 붙인다.
    close_prompt: Option<CloseThen>,
    /// 터미널 찾기 줄. 한 번에 한 탭에만 띄운다.
    find: Option<term_find::TermFind>,
    term_links: term_link::TermLinks,
    term_scroll: term_scroll::TermScroll,
    /// 가운데를 둘로 나눠 보고 있으면 두 칸.
    split: Option<split::Split>,
    /// 벨이 울려 잠깐 밝게 보이는 터미널 탭.
    bell_flash: Option<usize>,
    /// 설정의 셸 인자 칸.
    shell_args_input: Entity<InputState>,
    /// 탭마다 띄운 서브에이전트와 진행 보기.
    sub: subagent_view::Subagents,
    /// 파일 패널 아래 "AI 편집 중" 목록.
    ai: ai_edits_view::AiEdits,
    /// 움직이는 중인 화면 조각.
    anim: Anim,
    /// 탭 끌기와 탭 자리 움직임.
    motion: tab_motion::Motion,
    /// 새 버전 확인과 우측 위 업데이트 카드.
    updater: Entity<crate::update::Updater>,
}

/// 닫힌 뒤 흐려지는 조각과 접고 펴는 움직임. 지속 시간·곡선은 motion.rs.
#[derive(Default)]
struct Anim {
    menu: Option<crate::motion::Leaving<Menu<CozzleApp>>>,
    palette: Option<crate::motion::Leaving<Palette>>,
    /// 직전에 보던 우측 구역. 구역 버튼의 선택 배경이 여기서 미끄러져 온다.
    panel_from: Option<Panel>,
    /// 좌·우 사이드바.
    sides: [crate::motion::Fold; 2],
    /// 접고 펴는 중인 워크스페이스.
    workspace: Option<(usize, crate::motion::Fold)>,
}

/// cozzle 터미널에서 claude·codex를 부르면 cozzle CLI 안내와 권한 옵션을 붙인다.
/// 셸이 사용자 설정을 다 읽은 뒤에 정의되므로 PATH 순서와 상관없이 이긴다.
/// 실행 파일은 `agent-args`가 고른다. PATH에 없으면 알려진 설치 자리(앱 번들 등)의 경로를 낸다.
/// `cozzle` 명령이 실패하면 그냥 실행한다. 앞의 공백은 셸 기록에 남지 않게 하려는 것이다.
fn agent_functions() -> &'static str {
    let shell = std::env::var("SHELL").unwrap_or_default();
    if shell.ends_with("zsh") || shell.ends_with("bash") || shell.ends_with("/sh") {
        concat!(
            " claude() { __cz=$(\"$COZZLE_CLI\" agent-args claude \"$@\") || __cz='command claude \"$@\"'; eval \"$__cz\"; };",
            " codex() { __cz=$(\"$COZZLE_CLI\" agent-args codex \"$@\") || __cz='command codex \"$@\"'; eval \"$__cz\"; };",
            " clear\n"
        )
    } else {
        ""
    }
}

/// 터미널에서 도는 에이전트의 앞 프로세스 번호와 작업 폴더.
type RunningAgent = (Option<u32>, PathBuf);

/// 명령 팔레트. 단축키 표의 모든 동작을 이름으로 찾아 실행한다.
struct Palette {
    input: Entity<InputState>,
    selected: usize,
}

/// 파일 목록에서 이름을 적는 일.
#[derive(Clone, PartialEq)]
enum FileEdit {
    Rename(PathBuf),
    /// `dir` 안에 새 파일(`is_dir`면 폴더)을 만든다.
    Create {
        dir: PathBuf,
        is_dir: bool,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RenamePlace {
    Sidebar,
    Strip,
}

/// 끌고 있는 사이드바 가장자리. `left`면 좌측, 아니면 우측 패널.
#[derive(Clone, Copy)]
struct SideResize {
    left: bool,
}

/// 가장자리를 끄는 동안에는 포인터를 따라다니는 것이 없다.
struct NoPreview;

impl Render for NoPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// 끌어서 정한 넓이. `room`은 다른 쪽과 가운데 최소 폭을 빼고 남은 폭이다.
/// 너무 좁게 끌면 `None`(닫기).
fn side_width(raw: f32, min: f32, room: f32) -> Option<f32> {
    (raw >= SIDE_SNAP).then(|| raw.clamp(min, SIDE_MAX.min(room).max(min)))
}

/// 알림 한 건. 터미널 프로그램의 알림, 비정상 종료, 커밋·올리기 결과.
struct Alert {
    id: u64,
    title: String,
    body: String,
    failed: bool,
    at: std::time::SystemTime,
    /// 누르면 갈 곳. 탭·워크스페이스는 닫혔을 수 있어 누를 때·그릴 때 찾는다.
    target: Option<crate::notify::Target>,
    read: bool,
}

/// 알림을 이만큼만 남긴다.
const MAX_ALERTS: usize = 100;

impl CozzleApp {
    pub fn new(roots: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("app.search.placeholder")));
        cx.subscribe(&search_input, |this, _, event, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.run_search(cx);
            }
        })
        .detach();
        let rename_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("app.tab.rename_placeholder")));
        cx.subscribe_in(
            &rename_input,
            window,
            |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.commit_rename(cx);
                    this.focus_active(window, cx);
                }
                InputEvent::Blur => this.commit_rename(cx),
                _ => {}
            },
        )
        .detach();
        let file_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("app.files.name_placeholder")));
        cx.subscribe_in(
            &file_input,
            window,
            |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.commit_file_edit(window, cx);
                    this.focus_active(window, cx);
                }
                InputEvent::Blur => this.commit_file_edit(window, cx),
                _ => {}
            },
        )
        .detach();
        let settings = Settings::load();
        let shell_args_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("app.terminal_settings.shell_args_placeholder"))
                .default_value(settings.shell_args.clone())
        });
        cx.subscribe(&shell_args_input, |this, input, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let args = input.read(cx).value().trim().to_owned();
                this.write_settings(settings::Scope::User, cx, |s| s.shell_args = args);
            }
        })
        .detach();
        let updater = cx.new(crate::update::Updater::new);
        // 카드가 뜨고 닫힐 때 웹뷰를 숨기고 다시 보이게 다시 그린다.
        cx.observe(&updater, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(
            &updater,
            window,
            |this, updater, event, window, cx| match event {
                crate::update::UpdateEvent::Alert {
                    title,
                    body,
                    failed,
                } => {
                    this.alert_at(
                        Some(crate::notify::Target::Update),
                        title.clone(),
                        body.clone(),
                        *failed,
                    );
                    cx.notify();
                }
                crate::update::UpdateEvent::Later(tag) => {
                    let tag = tag.clone();
                    this.write_settings(settings::Scope::User, cx, |s| s.update_later = Some(tag));
                }
                // 멈출 프로그램을 모아 카드에서 확인받는다. 저장하지 않은 글은 묻지 않고 복원 파일에 남긴다.
                crate::update::UpdateEvent::Restart => {
                    let items = this.interrupted(cx);
                    updater.update(cx, |u, cx| u.ask(items, cx));
                }
                crate::update::UpdateEvent::RestartNow(rerun) => {
                    this.restart_for_update(rerun.clone(), window, cx)
                }
                crate::update::UpdateEvent::RunInTerminal(command) => {
                    let cwd = this.workspaces[this.active_workspace].root.clone();
                    this.open_tab_at(TabKind::Shell, cwd, Some(command.clone()), window, cx);
                }
            },
        )
        .detach();
        let app = Self {
            workspaces: roots.iter().cloned().map(Workspace::open).collect(),
            active_workspace: 0,
            active_tab: 0,
            panel: Panel::Files,
            new_tab_menu: None,
            sessions: Vec::new(),
            agent_tab: AgentTab::Config,
            agent_config: None,
            agent_tool: agent_config::Tool::Claude,
            agent_open: Default::default(),
            agent_shadow_open: Default::default(),
            usage: Usage::default(),
            agent_states: Default::default(),
            agent_done: Default::default(),
            tab_branches: Default::default(),
            terminal_notices: Default::default(),
            search_input,
            search: Some(Ok(Vec::new())),
            searched: false,
            commit_inputs: Default::default(),
            git_busy: Default::default(),
            git_result: Default::default(),
            repo_toggled: Default::default(),
            last_repo: None,
            focus_commit: false,
            shortcut_target: None,
            strip_menu: false,
            alerts: Vec::new(),
            alert_seq: 0,
            settings: settings.clone(),
            settings_root: None,
            user_settings: settings,
            user_stamp: settings::user_stamp(),
            ghostty: None,
            ghostty_dark: true,
            settings_error: None,
            settings_notice: None,
            settings_notice_seq: 0,
            confirm_clear_site_data: false,
            logins_panel: cx.new(|_| crate::logins_view::LoginsPanel::default()),
            popups: Vec::new(),
            shown_graphs: Vec::new(),
            focus: cx.focus_handle(),
            menu: None,
            renaming: None,
            rename_input,
            file_edit: None,
            file_input,
            file_clip: None,
            sidebar_hidden: false,
            inspector_hidden: false,
            sidebar_width: SIDEBAR_WIDTH,
            inspector_width: INSPECTOR_WIDTH,
            show_hints: None,
            hint_press: 0,
            palette: None,
            settings_tab: SettingsTab::Agent,
            ipc_env: Vec::new(),
            awake: None,
            close_prompt: None,
            find: None,
            term_links: Default::default(),
            term_scroll: Default::default(),
            split: None,
            bell_flash: None,
            shell_args_input,
            sub: Default::default(),
            ai: Default::default(),
            anim: Anim::default(),
            motion: Default::default(),
            updater,
        };
        let mut app = app;
        app.load_ghostty(cx);
        app.settings = app.settings_for(usize::MAX);
        // 폴더를 받지 않고 켰으면 지난 세션을 복원한다.
        if roots.is_empty() {
            match crate::session::load() {
                Some(saved) => app.restore_session(&saved),
                None => app
                    .workspaces
                    .extend(std::env::current_dir().ok().map(Workspace::open)),
            }
        }
        // 창 닫기 단추와 종료(⌘Q·메뉴)는 저장하지 않은 탭이 있으면 먼저 묻는다.
        window.on_window_should_close(cx, {
            let this = cx.entity().downgrade();
            move |_, cx| {
                this.update(cx, |this, cx| this.confirm_exit(CloseThen::Window, cx))
                    .unwrap_or(true)
            }
        });
        cx.on_app_quit(|this, cx| {
            this.save_session(cx);
            // 보통으로 끝내면 터미널 호스트의 터미널도 모두 닫는다. 업데이트로 다시 켤 때와 충돌 때만 남는다.
            #[cfg(unix)]
            if !crate::pty_client::DETACH.load(std::sync::atomic::Ordering::Relaxed) {
                crate::pty_client::shutdown();
            }
            async {}
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(10))
                    .await;
                if this.update(cx, |this, cx| this.save_session(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        match crate::ipc::start() {
            Ok(server) => {
                app.ipc_env = server.env;
                let requests = server.requests;
                cx.spawn_in(window, async move |this, cx| {
                    while let Ok((request, reply)) = requests.recv().await {
                        let handled = this.update_in(cx, |this, window, cx| {
                            this.handle_command(request, reply, window, cx)
                        });
                        if handled.is_err() {
                            break;
                        }
                    }
                })
                .detach();
            }
            Err(error) => app.alert(tr("app.alert.cli_server_failed"), error.to_string(), true),
        }
        app.reload_sessions(cx);
        Self::watch_usage(cx);
        #[cfg(debug_assertions)]
        crate::test_input::start(window, cx);
        Self::watch_files(window, cx);
        Self::watch_agent_states(cx);
        cx.observe_window_activation(window, |this, window, cx| {
            crate::motion::sync_reduce_motion(cx);
            // 창이 다시 앞에 오면 보이는 그래프를 가져온다(너무 잦으면 그래프 쪽에서 건너뛴다).
            if window.is_window_active() {
                for view in this.visible_graphs() {
                    view.update(cx, |v, cx| v.auto_fetch(cx));
                }
            }
        })
        .detach();
        // 운영체제 알림을 누르면 cozzle을 앞으로 올리고 그 알림이 가리키는 곳으로 간다(갈 곳 없는 알림은 앞으로만).
        let clicks = crate::notify::clicks();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(click) = clicks.recv().await {
                let shown = this.update_in(cx, |this, window, cx| {
                    this.open_click(click, window, cx);
                    cx.activate(true);
                    window.activate_window();
                    cx.notify();
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
        // ponytail: 파일 감시 없이 몇 초마다 다시 읽는다. 늦게 보이는 게 거슬리면 파일 감시를 붙인다.
        cx.spawn(async move |this, cx| {
            loop {
                let alive = this.update(cx, |this, cx| {
                    this.refresh_marks(cx);
                    this.reload_settings(cx);
                    this.refresh_repos(cx);
                });
                if alive.is_err() {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(3))
                    .await;
            }
        })
        .detach();
        Self::watch_subagents(cx);
        Self::watch_ai_edits(cx);
        Self::watch_agent_config(cx);
        // 업데이트로 다시 켰으면 다시 돌릴 명령·이어 열 세션이 있는 터미널을 보지 않아도 바로 띄운다.
        let restored = roots.is_empty();
        cx.defer_in(window, move |this: &mut Self, window, cx| {
            let start: Vec<(usize, usize)> = this
                .workspaces
                .iter()
                .enumerate()
                .flat_map(|(w, ws)| {
                    ws.tabs
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| {
                            t.startup.is_some() || !t.replay.is_empty() || t.pty.is_some()
                        })
                        .map(move |(t, _)| (w, t))
                })
                .collect();
            for (w, t) in start {
                this.make_terminal(w, t, window, cx);
            }
            // 폴더를 받아 켰으면 복원하지 않았으니 다음 복원을 위해 남겨 둔다.
            if restored {
                crate::session::clear_restore();
            }
        });
        app
    }

    /// 에이전트 구성을 보고 있는 동안 몇 초마다 다시 읽는다. 워크스페이스를 바꿔도 따라간다.
    fn watch_agent_config(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(3))
                    .await;
                if this
                    .update(cx, |this, cx| this.reload_agent_config(cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// 에이전트 패널의 구성 탭이 보일 때만 읽는다. 바뀐 게 없으면 다시 그리지 않는다.
    fn reload_agent_config(&mut self, cx: &mut Context<Self>) {
        if self.panel != Panel::Agent || self.agent_tab != AgentTab::Config {
            return;
        }
        let root = self.workspaces[self.active_workspace].root.clone();
        if self.agent_config.as_ref().is_some_and(|(r, _)| *r != root) {
            self.agent_config = None;
            cx.notify();
        }
        cx.spawn(async move |this, cx| {
            let scan_root = root.clone();
            let items = cx
                .background_spawn(async move { agent_config::load_panel(&scan_root) })
                .await;
            this.update(cx, |this, cx| {
                let next = Some((root, items));
                if this.agent_config != next {
                    this.agent_config = next;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// 파일 목록이 보이면 그 워크스페이스의 Git 상태를 백그라운드에서 다시 읽는다.
    fn refresh_marks(&mut self, cx: &mut Context<Self>) {
        let workspace = self.active_workspace;
        let Some(ws) = self.workspaces.get_mut(workspace) else {
            return;
        };
        if self.panel != Panel::Files || ws.marks_busy {
            return;
        }
        ws.marks_busy = true;
        let root = ws.root.clone();
        cx.spawn(async move |this, cx| {
            let marks = cx
                .background_spawn(async move { ws_git::file_marks(&root) })
                .await;
            this.update(cx, |this, cx| {
                if let Some(ws) = this.workspaces.get_mut(workspace) {
                    ws.marks = marks;
                    ws.marks_busy = false;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn reload_sessions(&self, cx: &mut Context<Self>) {
        let roots: Vec<PathBuf> = self.workspaces.iter().map(|w| w.root.clone()).collect();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_spawn(async move { sessions::load(&roots) })
                .await;
            this.update(cx, |this, cx| {
                this.sessions = loaded;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn set_font_size(&mut self, size: f32, cx: &mut Context<Self>) {
        let size = size.clamp(settings::MIN_FONT_SIZE, settings::MAX_FONT_SIZE);
        self.change_settings(cx, |s| s.terminal_font_size = size);
    }

    /// 설정 화면이 고르고 있는 파일(사용자·워크스페이스)에 설정을 바꿔 쓴다.
    fn change_settings(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        self.write_settings(self.settings_scope(), cx, change);
    }

    /// 화면에 보이는 실제 값에 `change`를 해 보고, 바뀐 키마다 `settings::target`이 정한 파일에 쓴다.
    /// 프로젝트 파일에는 바뀐 키만 남기고, 파일은 프로젝트 값이 처음 생길 때 만든다.
    fn write_settings(
        &mut self,
        scope: settings::Scope,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Settings),
    ) {
        let w = self.active_workspace;
        let before = self.settings_for(w);
        let mut after = before.clone();
        change(&mut after);
        let changes = before.changes(&after);
        let scope = if w < self.workspaces.len() {
            scope
        } else {
            settings::Scope::User
        };
        let targets: Vec<_> = changes
            .iter()
            .map(|(key, value)| (key.clone(), settings::target(scope, key, value)))
            .collect();
        let global: std::collections::BTreeMap<_, _> = changes
            .iter()
            .zip(&targets)
            .filter(|(_, (_, to))| *to != settings::Target::Project)
            .map(|((key, value), _)| (key.clone(), value.clone()))
            .collect();
        let mut error = None;
        if !global.is_empty() {
            self.user_settings = self.user_settings.with_values(&global);
            error = self.user_settings.save().err();
            self.user_stamp = settings::user_stamp();
        }
        let (mut notice, mut project_error) = (None, None);
        if let Some(ws) = self.workspaces.get_mut(w) {
            let existed = ws.settings.exists();
            if scope == settings::Scope::Workspace {
                project_error = ws.settings.update(&ws.root, &changes).err();
                if !existed && ws.settings.exists() {
                    notice = Some((None, scope_words::created()));
                }
            }
            // 고른 곳과 다른 곳에 썼거나, 써도 이 프로젝트 값에 가려 보이지 않을 때 그 줄에 알린다.
            notice = notice.or_else(|| {
                targets.iter().rev().find_map(|(key, to)| match to {
                    settings::Target::Looser => Some((Some(key.clone()), scope_words::saved_all())),
                    settings::Target::Global if ws.settings.has(key) => {
                        Some((Some(key.clone()), scope_words::project_wins()))
                    }
                    _ => None,
                })
            });
        }
        // 저장을 막고 알린다. 모든 프로젝트에 저장할지는 사용자가 설정 화면 위에서 고른다.
        if let Some(e) = project_error {
            let target = self
                .workspaces
                .get(w)
                .map(|ws| crate::notify::Target::Settings(ws.root.clone()));
            self.alert_at(target, scope_words::save_failed(), e.clone(), true);
            error = Some(e);
        }
        self.settings_error = error;
        if let Some((key, text)) = notice {
            self.show_settings_notice(key, text, cx);
        }
        self.apply_settings(cx);
    }

    /// 설정 줄 밑(`key`)이나 화면 위(`None`)에 한마디를 몇 초 띄운다.
    fn show_settings_notice(
        &mut self,
        key: Option<String>,
        text: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.settings_notice_seq += 1;
        let id = self.settings_notice_seq;
        self.settings_notice = Some(SettingsNotice { key, text, id });
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(4))
                .await;
            this.update(cx, |this, cx| {
                if this.settings_notice.as_ref().is_some_and(|n| n.id == id) {
                    this.settings_notice = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// 워크스페이스가 덮어쓴 키를 지워 사용자 값으로 되돌린다.
    fn reset_workspace_setting(&mut self, key: &str, cx: &mut Context<Self>) {
        let ws = &mut self.workspaces[self.active_workspace];
        self.settings_error = ws.settings.reset(&ws.root, key).err();
        if self
            .settings_notice
            .as_ref()
            .is_some_and(|n| n.key.as_deref() == Some(key))
        {
            self.settings_notice = None;
        }
        self.apply_settings(cx);
    }

    /// 워크스페이스 하나의 실제 설정.
    fn settings_for(&self, workspace: usize) -> Settings {
        let s = match self.workspaces.get(workspace) {
            Some(ws) => self.user_settings.with_overlay(&ws.settings),
            None => self.user_settings.clone(),
        };
        s.with_ghostty(self.ghostty.as_ref())
    }

    /// 앱이 지금 어두운 모양인지. Ghostty `light:X,dark:Y` 테마를 고를 때 쓴다.
    fn dark_appearance(cx: &App) -> bool {
        matches!(
            cx.window_appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        )
    }

    /// Ghostty 설정을 읽는다. 첫 글꼴이 설치되어 있지 않으면 설치된 다음 글꼴을 쓰고, 하나도 없으면 기본 글꼴을 쓴다.
    fn load_ghostty(&mut self, cx: &App) {
        self.ghostty_dark = Self::dark_appearance(cx);
        let loaded = crate::ghostty::Env::system(self.ghostty_dark)
            .and_then(|env| crate::ghostty::Ghostty::load(&env));
        self.ghostty = loaded.map(|mut g| {
            if !g.fonts.is_empty() {
                let installed = cx.text_system().all_font_names();
                let first = g.fonts[0].clone();
                g.fonts.retain(|f| installed.contains(f));
                if g.fonts.first() != Some(&first) {
                    g.missing_font = Some(first);
                }
            }
            std::sync::Arc::new(g)
        });
    }

    /// 설정 화면의 "Ghostty 설정 따르기" 스위치.
    pub(crate) fn toggle_follow_ghostty(&mut self, cx: &mut Context<Self>) {
        let following = self.shown().follows_ghostty(self.ghostty.is_some());
        self.change_settings(cx, |s| s.follow_ghostty = Some(!following));
    }

    /// 화면 확인용(디버그 빌드의 `COZZLE_TEST_INPUT`): 열린 우클릭 메뉴 항목과 터미널마다 고른 글·마우스 모드.
    #[cfg(debug_assertions)]
    pub(crate) fn dump_menu_state(&self, cx: &App) -> serde_json::Value {
        use serde_json::json;
        let entries: Vec<_> = self
            .menu
            .iter()
            .flat_map(|m| &m.entries)
            .map(|entry| match entry {
                menu::Entry::Separator => json!("-"),
                menu::Entry::Item {
                    label,
                    keys,
                    disabled,
                    ..
                } => json!({"label": label.as_ref(), "keys": keys.as_ref().map(|k| k.as_ref()), "disabled": disabled}),
            })
            .collect();
        let terminals: Vec<_> = self
            .workspaces
            .iter()
            .flat_map(|ws| &ws.tabs)
            .filter_map(|tab| {
                tab.terminal
                    .as_ref()
                    .map(|t| (tab.id, t.entity_id(), t.read(cx)))
            })
            .map(|(id, entity, t)| {
                let grid = self.term_links.grid(entity);
                let rows: Vec<String> = t.frame().rows.iter().map(|r| r.text.to_string()).collect();
                json!({
                    "tab": id,
                    // (격자 왼쪽 위 x, y, 칸 넓이, 칸 높이) 창 안 포인트.
                    "grid": grid,
                    "rows": rows,
                    "selection": t.selected_text(),
                    "mouseReporting": t.frame().modes.mouse_reporting,
                    "alternateScreen": t.frame().modes.alternate_screen,
                    "scrollOffset": t.frame().scroll.offset,
                })
            })
            .collect();
        json!({"menu": entries, "terminals": terminals})
    }

    /// 화면 확인용(디버그 빌드의 `COZZLE_TEST_INPUT`): 파일 목록의 줄마다 상태 글자(폴더는 점)와 도움말.
    #[cfg(debug_assertions)]
    pub(crate) fn dump_file_rows(&self) -> serde_json::Value {
        use serde_json::json;
        let Some(ws) = self.workspaces.get(self.active_workspace) else {
            return json!([]);
        };
        let rows: Vec<_> = ws
            .file_rows()
            .into_iter()
            .map(|row| {
                let mark = ws.marks.row_mark(&row.path, row.is_dir);
                let own = ws.marks.status(&row.path);
                json!({
                    "name": row.name,
                    "dir": row.is_dir,
                    "letter": mark.filter(|m| !m.1).map(|(c, _)| status_mark(c).0),
                    "dot": mark.is_some_and(|m| m.1),
                    "tip": mark.map(|(c, dot)| tr(if dot { folder_dot_tip(own) } else { status_mark(c).2 })),
                    "dimmed": icons::is_hidden(&row.name) || ws.marks.is_ignored(&row.path),
                })
            })
            .collect();
        json!(rows)
    }

    /// 화면 확인용(디버그 빌드의 `COZZLE_TEST_INPUT`): 터미널 설정 줄과 열린 터미널의 실제 값.
    #[cfg(debug_assertions)]
    pub(crate) fn dump_terminal_state(&self, cx: &App) -> serde_json::Value {
        use serde_json::json;
        let s = self.shown();
        let hex = |c: gpui_cn::terminal::frame::Rgb| format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2);
        let ws = self.workspaces.get(self.active_workspace);
        let all = s.to_json();
        let rows: Vec<_> = settings::GHOSTTY_KEYS
            .iter()
            .map(|key| {
                let tag = if s.from_ghostty.contains(key) {
                    Some("Ghostty")
                } else if ws.is_some_and(|ws| ws.settings.has(key)) {
                    Some("project")
                } else {
                    None
                };
                json!({"key": key, "value": all[*key], "tag": tag})
            })
            .collect();
        let terminals: Vec<_> = ws
            .into_iter()
            .flat_map(|ws| &ws.tabs)
            .filter_map(|tab| tab.terminal.as_ref())
            .map(|t| {
                let state = t.read(cx);
                let (c, a) = (state.colors(), state.appearance());
                json!({
                    "background": hex(c.background()),
                    "foreground": hex(c.foreground()),
                    "cursor": c.cursor().map(hex),
                    "selection": c.selection_background().map(hex),
                    "palette": c.palette()[..16].iter().map(|&p| hex(p)).collect::<Vec<_>>(),
                    "font": a.font_family().map(|f| f.to_string()),
                    "fallbacks": a.font_fallbacks(),
                    "fontSize": f32::from(state.font_size(cx)),
                    "padding": a.padding().map(f32::from),
                    "cursorShape": format!("{:?}", a.cursor_shape()),
                    "cursorBlink": a.cursor_blink(),
                })
            })
            .collect();
        json!({
            "follow": s.follows_ghostty(self.ghostty.is_some()),
            "ghosttyFile": self.ghostty.as_ref().and_then(|g| g.files.first()),
            "ghosttyTheme": s.ghostty_colors().and(s.ghostty.as_ref().and_then(|g| g.theme.clone())),
            "missingFont": self.ghostty.as_ref().and_then(|g| g.missing_font.clone()),
            "rows": rows,
            "terminals": terminals,
        })
    }

    /// 설정 화면의 "Ghostty 설정 다시 읽기".
    fn reload_ghostty(&mut self, cx: &mut Context<Self>) {
        self.load_ghostty(cx);
        self.apply_settings(cx);
    }

    /// 터미널 색: Ghostty 색을 따르면 그 색, 아니면 cozzle 테마.
    fn terminal_colors(s: &Settings) -> gpui_cn::terminal::TerminalColors {
        s.ghostty_colors()
            .cloned()
            .unwrap_or_else(|| theme::terminal_colors(s.theme))
    }

    /// 보고 있는 워크스페이스가 바뀌었으면 그 워크스페이스 값으로 다시 셈한다.
    /// 열린 탭은 워크스페이스마다 제 값으로 맞춰 두었으므로 다시 넣지 않는다.
    fn sync_settings(&mut self) {
        let root = self
            .workspaces
            .get(self.active_workspace)
            .map(|ws| ws.root.clone());
        if root != self.settings_root {
            self.settings = self.settings_for(self.active_workspace);
            self.settings_root = root;
        }
    }

    /// 워크스페이스마다 실제 설정을 셈해 그 워크스페이스의 열린 터미널·브라우저에 넣는다.
    fn apply_settings(&mut self, cx: &mut Context<Self>) {
        // 화면 언어가 바뀌면 메뉴 막대를 다시 세우고 모든 창을 다시 그린다.
        if crate::i18n::set(self.user_settings.language) {
            crate::menubar::rebuild(cx);
            cx.refresh_windows();
        }
        for (w, ws) in self.workspaces.iter().enumerate() {
            let s = self.settings_for(w);
            let (appearance, colors) = (s.appearance(), Self::terminal_colors(&s));
            for tab in &ws.tabs {
                if let Some(terminal) = &tab.terminal {
                    terminal.update(cx, |state, cx| {
                        state.set_appearance(appearance.clone(), cx);
                        state.set_colors(colors.clone(), cx);
                        state.set_font_size(px(s.terminal_font_size), cx);
                    });
                }
                if let Some(browser) = &tab.browser {
                    browser.update(cx, |b, cx| b.apply_settings(&s.browser, cx));
                }
            }
        }
        self.settings_root = None;
        self.sync_settings();
        cx.notify();
    }

    /// 밖에서 바뀐 설정 파일을 다시 읽는다. 몇 초마다, 그리고 설정 화면을 열 때 부른다.
    /// 읽지 못한 워크스페이스 파일은 무시하고 한 번만 알린다.
    fn reload_settings(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        let stamp = settings::user_stamp();
        if stamp != self.user_stamp {
            self.user_settings = Settings::load();
            self.user_stamp = stamp;
            changed = true;
        }
        // Ghostty 설정은 고친 때만 본다. 테마가 밝음·어두움을 따르면 모양이 바뀔 때도 다시 읽는다.
        let dark = Self::dark_appearance(cx);
        let flipped = dark != self.ghostty_dark
            && self.ghostty.as_ref().is_some_and(|g| g.follows_appearance);
        if flipped
            || crate::ghostty::Env::system(dark)
                .is_some_and(|env| crate::ghostty::Ghostty::stale(self.ghostty.as_deref(), &env))
        {
            self.load_ghostty(cx);
            changed = true;
        }
        let mut problems = Vec::new();
        for ws in &mut self.workspaces {
            if ws.settings.stale(&ws.root) {
                let existed = ws.settings.exists();
                ws.settings = settings::Overlay::load(&ws.root);
                if ws.settings.exists() != existed {
                    ws.settings_scope = None;
                }
                changed = true;
            }
            if ws.settings.reported {
                continue;
            }
            ws.settings.reported = true;
            if let Some(error) = &ws.settings.error {
                problems.push((
                    ws.root.clone(),
                    tr_args("app.alert.project_settings_ignored", &[("name", &ws.name)]),
                    error.clone(),
                ));
            } else if !ws.settings.ignored.is_empty() {
                problems.push((
                    ws.root.clone(),
                    tr_args(
                        "app.alert.project_settings_partly_ignored",
                        &[("name", &ws.name)],
                    ),
                    tr_args(
                        "app.alert.user_only_keys",
                        &[("keys", &ws.settings.ignored.join(", "))],
                    ),
                ));
            }
        }
        for (root, title, body) in problems {
            self.alert_at(
                Some(crate::notify::Target::Settings(root)),
                title,
                body,
                true,
            );
        }
        if changed {
            self.apply_settings(cx);
        }
    }

    fn run_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search_input.read(cx).value().trim().to_owned();
        if query.is_empty() || self.search.is_none() {
            return;
        }
        let root = self.workspaces[self.active_workspace].root.clone();
        self.search = None;
        self.searched = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { ws_git::search(&root, &query) })
                .await;
            this.update(cx, |this, cx| {
                this.search = Some(found);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 소스 제어 패널이 보이면 그 워크스페이스의 저장소 상태를 뒤에서 다시 읽는다.
    fn refresh_repos(&mut self, cx: &mut Context<Self>) {
        let workspace = self.active_workspace;
        let Some(ws) = self.workspaces.get_mut(workspace) else {
            return;
        };
        if self.panel != Panel::SourceControl || ws.repos_busy {
            return;
        }
        ws.repos_busy = true;
        ws.repos_stale = false;
        let root = ws.root.clone();
        cx.spawn(async move |this, cx| {
            let read_root = root.clone();
            let repos = cx
                .background_spawn(async move { ws_git::repos(&read_root) })
                .await;
            this.update(cx, |this, cx| {
                if let Some(ws) = this.workspaces.get_mut(workspace)
                    && ws.root == root
                {
                    ws.repos_busy = false;
                    if ws.repos != repos {
                        ws.repos = repos;
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// 소스 제어 패널을 그리기 전에: 상태가 묵었으면 다시 읽고, 저장소마다 커밋 칸을 만든다.
    fn prepare_source_control(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel != Panel::SourceControl {
            return;
        }
        if self.workspaces[self.active_workspace].repos_stale {
            self.refresh_repos(cx);
        }
        let missing: Vec<PathBuf> = self.workspaces[self.active_workspace]
            .repos
            .iter()
            .map(|r| r.path.clone())
            .filter(|p| !self.commit_inputs.contains_key(p))
            .collect();
        for path in missing {
            let input = cx.new(|cx| {
                InputState::new(window, cx).placeholder(tr("app.git.commit_placeholder"))
            });
            let repo = path.clone();
            cx.subscribe(&input, move |this, _, event, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.commit(repo.clone(), cx);
                }
            })
            .detach();
            self.commit_inputs.insert(path, input);
        }
        // 커밋해서 묶음이 접히면 커밋 칸이 화면에서 빠져 키 입력이 갈 곳을 잃는다. 보는 탭으로 돌려준다.
        let ws = &self.workspaces[self.active_workspace];
        let many = ws.repos.len() > 1;
        let hidden_focus = self.commit_inputs.iter().any(|(path, input)| {
            input.read(cx).focus_handle(cx).is_focused(window)
                && ws
                    .repos
                    .iter()
                    .find(|r| &r.path == path)
                    .is_none_or(|r| self.repo_folded(r, many))
        });
        if hidden_focus {
            self.focus_active(window, cx);
        }
        self.shortcut_target = self.shortcut_repo(window, cx);
        if self.focus_commit
            && let Some(input) = self
                .shortcut_target
                .as_ref()
                .and_then(|r| self.commit_inputs.get(r))
        {
            self.focus_commit = false;
            input.read(cx).focus_handle(cx).focus(window, cx);
        }
    }

    /// 소스 제어 패널을 열고 `repo`의 커밋 칸에 포커스를 준다. 그래프 탭의 커밋 단추가 부른다.
    pub(crate) fn focus_commit_box(
        &mut self,
        repo: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.last_repo = Some(repo.clone());
        self.jump_panel(Panel::SourceControl, cx);
        let ws = &self.workspaces[self.active_workspace];
        let many = ws.repos.len() > 1;
        if let Some(r) = ws.repos.iter().find(|r| r.path == repo)
            && self.repo_folded(r, many)
        {
            self.repo_toggled.insert(repo.clone());
        }
        self.prepare_source_control(window, cx);
        match self.commit_inputs.get(&repo) {
            Some(input) => input.read(cx).focus_handle(cx).focus(window, cx),
            // 저장소 목록을 아직 읽는 중이면 다 읽은 뒤 단축키 대상에 포커스를 준다.
            None => self.focus_commit = true,
        }
        cx.notify();
    }

    /// 저장소 묶음이 접혀 있는지. 바뀐 게 없으면 기본으로 접고, 머리를 누르면 뒤집는다.
    /// 저장소가 하나뿐이면 접지 않는다.
    fn repo_folded(&self, repo: &ws_git::Repo, many: bool) -> bool {
        many && (repo.changes.is_empty() != self.repo_toggled.contains(&repo.path))
    }

    /// 커밋·올리기 단축키가 갈 저장소. 포커스가 있는 커밋 칸, 보는 탭이 고른 저장소나 작업 폴더가 든 저장소,
    /// 마지막으로 만진 묶음, 저장소가 하나뿐이면 그것 순으로 정한다.
    fn shortcut_repo(&self, window: &Window, cx: &App) -> Option<PathBuf> {
        let ws = &self.workspaces[self.active_workspace];
        let known = |p: &Path| ws.repos.iter().any(|r| r.path == p);
        if let Some((path, _)) = self
            .commit_inputs
            .iter()
            .find(|(p, input)| known(p) && input.read(cx).focus_handle(cx).is_focused(window))
        {
            return Some(path.clone());
        }
        if let Some(tab) = ws.tabs.get(self.active_tab) {
            if let Some(repo) = tab.repo.as_ref().filter(|r| known(r)) {
                return Some(repo.clone());
            }
            let cwd = tab
                .terminal
                .as_ref()
                .and_then(|t| t.read(cx).cwd().map(Path::to_path_buf))
                .unwrap_or_else(|| tab.cwd.clone());
            if let Some(repo) = ws
                .repos
                .iter()
                .filter(|r| cwd.starts_with(&r.path))
                .max_by_key(|r| r.path.components().count())
            {
                return Some(repo.path.clone());
            }
        }
        if let Some(last) = self.last_repo.as_ref().filter(|r| known(r)) {
            return Some(last.clone());
        }
        (ws.repos.len() == 1).then(|| ws.repos[0].path.clone())
    }

    /// 단축키로 커밋·올리기할 저장소. 정하지 못하면 알리고 None.
    fn target_repo(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<PathBuf> {
        let w = self.active_workspace;
        if self.workspaces[w].repos.is_empty() {
            self.workspaces[w].refresh_git();
        }
        let target = self.shortcut_repo(window, cx);
        if target.is_none() {
            let body = if self.workspaces[w].repos.is_empty() {
                tr("app.git.no_repo_in_workspace")
            } else {
                tr("app.git.many_repos")
            };
            let root = self.workspaces[w].root.clone();
            self.alert_at(
                Some(crate::notify::Target::Git(root)),
                tr("app.git.no_target"),
                body,
                true,
            );
            cx.notify();
        }
        target
    }

    fn commit(&mut self, repo: PathBuf, cx: &mut Context<Self>) {
        self.last_repo = Some(repo.clone());
        let message = self
            .commit_inputs
            .get(&repo)
            .map(|i| i.read(cx).value().trim().to_owned())
            .unwrap_or_default();
        if message.is_empty() {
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
            move |root| ws_git::commit_all(root, &message),
            true,
            cx,
        );
    }

    fn push(&mut self, repo: PathBuf, cx: &mut Context<Self>) {
        self.last_repo = Some(repo.clone());
        self.run_git(repo, ws_git::push, false, cx);
    }

    /// 저장소 하나의 커밋·올리기를 뒤에서 돌리고, 끝나면 상태를 다시 읽는다.
    /// 같은 저장소에서 이미 돌고 있으면 무시한다. 다른 저장소는 따로 돈다.
    fn run_git(
        &mut self,
        repo: PathBuf,
        job: impl FnOnce(&Path) -> Result<String, String> + Send + 'static,
        clear_message: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.git_busy.insert(repo.clone()) {
            return;
        }
        let workspace = self.active_workspace;
        self.git_result.remove(&repo);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let root = repo.clone();
            let result = cx.background_spawn(async move { job(&root) }).await;
            this.update(cx, |this, cx| {
                if clear_message && result.is_ok() {
                    this.clear_commit_message(&repo, cx);
                }
                this.git_busy.remove(&repo);
                let (title, body, failed) = match &result {
                    Ok(out) => (
                        tr("app.git.done"),
                        out.lines().next().unwrap_or(tr("common.done")).to_owned(),
                        false,
                    ),
                    Err(error) => (tr("app.git.failed"), error.clone(), true),
                };
                this.alert_at(
                    Some(crate::notify::Target::Git(repo.clone())),
                    format!("{title} · {}", repo_name(&repo)),
                    body,
                    failed,
                );
                this.git_result.insert(repo, result);
                if let Some(ws) = this.workspaces.get_mut(workspace) {
                    ws.repos_stale = true;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn clear_commit_message(&mut self, repo: &Path, cx: &mut Context<Self>) {
        let Some(input) = self.commit_inputs.get(repo).cloned() else {
            return;
        };
        if let Some(window) = cx.active_window() {
            window
                .update(cx, |_, window, cx| {
                    input.update(cx, |state, cx| state.set_value("", window, cx));
                })
                .ok();
        }
    }

    /// 에이전트가 도는 터미널의 사용량을 지금 한 번, 그 뒤로 15초마다 다시 읽는다.
    /// 기록 끝부분만 읽어 가볍다. Claude 요금제 한도는 usage 쪽에서 5분 동안 기억한다.
    fn watch_usage(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok((claude, codex)) = this.update(cx, |this, cx| this.running_agents(cx))
                else {
                    break;
                };
                let loaded = cx
                    .background_spawn(async move {
                        usage::load(
                            claude.as_ref().map(|(pid, cwd)| (*pid, cwd.as_path())),
                            codex.as_ref().map(|(_, cwd)| cwd.as_path()),
                        )
                    })
                    .await;
                let alive = this
                    .update(cx, |this, cx| {
                        if this.usage != loaded {
                            this.usage = loaded;
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(15))
                    .await;
            }
        })
        .detach();
    }

    /// 탭에서 도는 에이전트의 작업 상태와 작업 폴더 브랜치를 2초마다 읽어 사이드바에 보이고,
    /// 입력 대기로 바뀌면 알린다. 상태 파일 몇 개와 `HEAD`만 읽어 가볍다.
    fn watch_agent_states(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(targets) = this.update(cx, |this, cx| this.agent_tabs(cx)) else {
                    break;
                };
                let (read, branches): (Vec<_>, Vec<_>) = cx
                    .background_spawn(async move {
                        targets
                            .into_iter()
                            .map(|(tab, claude, cwd)| {
                                let state = claude.and_then(crate::agent_state::read);
                                let branch = cwd.and_then(|d| crate::workspace::head_branch(&d));
                                ((tab, claude.map(|_| state)), (tab, branch))
                            })
                            .unzip()
                    })
                    .await;
                let read: Vec<_> = read
                    .into_iter()
                    .filter_map(|(tab, state)| Some((tab, state?)))
                    .collect();
                if this
                    .update(cx, |this, cx| {
                        let branches: std::collections::HashMap<_, _> = branches
                            .into_iter()
                            .filter_map(|(tab, b)| Some((tab, b?)))
                            .collect();
                        if this.tab_branches != branches {
                            this.tab_branches = branches;
                            cx.notify();
                        }
                        this.apply_agent_states(read, cx)
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
            }
        })
        .detach();
    }

    /// 에이전트가 앞에서 도는 터미널 탭의 (탭 번호, Claude Code면 프로세스 번호, 작업 폴더).
    fn agent_tabs(&self, cx: &App) -> Vec<(usize, Option<u32>, Option<PathBuf>)> {
        self.workspaces
            .iter()
            .flat_map(|ws| &ws.tabs)
            .filter_map(|tab| {
                let terminal = tab.terminal.as_ref()?;
                let agent = Self::terminal_agent(terminal, cx)?;
                let state = terminal.read(cx);
                let pid = (agent == sessions::Agent::Claude)
                    .then(|| state.foreground().map(|p| p.pid()))
                    .flatten();
                Some((tab.id, pid, state.cwd().map(Path::to_path_buf)))
            })
            .collect()
    }

    /// 그 탭이 지금 화면에 보이는지(보는 탭이나 나눠 보는 옆 칸).
    fn tab_shown(&self, id: usize) -> bool {
        self.active_tab_id() == Some(id)
            || self
                .split_partner()
                .is_some_and(|(w, t)| self.workspaces[w].tabs[t].id == id)
    }

    fn apply_agent_states(
        &mut self,
        read: Vec<(usize, Option<crate::agent_state::State>)>,
        cx: &mut Context<Self>,
    ) {
        let now = std::time::Instant::now();
        let mut next = std::collections::HashMap::new();
        let mut alerts = Vec::new();
        let before = self.agent_done.clone();
        // 본 탭과 없어진 탭의 마침 표시는 지운다.
        let tabs: Vec<usize> = self
            .workspaces
            .iter()
            .flat_map(|ws| &ws.tabs)
            .map(|t| t.id)
            .collect();
        let mut done = std::mem::take(&mut self.agent_done);
        done.retain(|id| tabs.contains(id) && !self.tab_shown(*id));
        self.agent_done = done;
        for (tab, state) in read {
            // 일하다 멈췄는데 그 탭을 안 보고 있으면 마쳤다고 표시한다. 다시 일하면 지운다.
            if state.is_some() {
                self.agent_done.remove(&tab);
            } else if self.agent_states.contains_key(&tab) && !self.tab_shown(tab) {
                self.agent_done.insert(tab);
            }
            let notice = self.terminal_notices.get(&tab).copied();
            let (tracked, alert) =
                crate::agent_state::step(self.agent_states.get(&tab), state, notice, now);
            if let Some(tracked) = tracked {
                if alert {
                    alerts.push((tab, tracked.state.clone()));
                }
                next.insert(tab, tracked);
            }
        }
        let changed = before != self.agent_done
            || next.len() != self.agent_states.len()
            || next
                .iter()
                .any(|(tab, t)| self.agent_states.get(tab).map(|p| &p.state) != Some(&t.state));
        self.agent_states = next;
        for (tab, state) in alerts {
            let Some((w, _)) = self.find_tab(tab) else {
                continue;
            };
            let body = match state {
                crate::agent_state::State::Waiting(Some(what)) => {
                    tr_args("app.agent.waiting_what", &[("what", &what)])
                }
                _ => tr("app.agent.waiting").to_owned(),
            };
            let title = tr_args(
                "app.agent.waiting_title",
                &[("name", &self.workspaces[w].name)],
            );
            self.alert_at(Some(crate::notify::Target::Tab(tab)), title, body, false);
        }
        if changed {
            cx.notify();
        }
    }

    fn add_workspace(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("app.workspace.open_prompt").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(root) = paths.into_iter().next() else {
                return;
            };
            this.update(cx, |this, cx| {
                this.workspaces.push(Workspace::open(root));
                this.select_tab(this.workspaces.len() - 1, 0);
                this.reload_sessions(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn select_tab(&mut self, workspace: usize, tab: usize) {
        self.active_workspace = workspace;
        self.active_tab = tab;
        self.new_tab_menu = None;
    }

    fn open_tab(&mut self, workspace: usize, kind: TabKind) {
        let cwd = self.new_tab_dir(workspace, kind);
        let ws = &mut self.workspaces[workspace];
        ws.tabs.push(crate::workspace::Tab::new(kind, cwd));
        ws.open = true;
        let index = ws.tabs.len() - 1;
        self.select_tab(workspace, index);
    }

    /// 새 탭의 작업 폴더. 터미널은 설정의 시작 폴더를 따른다.
    fn new_tab_dir(&self, workspace: usize, kind: TabKind) -> PathBuf {
        let ws = &self.workspaces[workspace];
        let current = (workspace == self.active_workspace)
            .then(|| ws.tabs.get(self.active_tab))
            .flatten();
        match (kind, self.settings_for(workspace).start_dir) {
            (TabKind::Shell, "home") => {
                std::env::var_os("HOME").map_or(ws.root.clone(), PathBuf::from)
            }
            (TabKind::Shell, "current") => current.map_or(ws.root.clone(), |t| t.cwd.clone()),
            _ => ws.root.clone(),
        }
    }

    fn close_tab(&mut self, tab: usize) {
        self.close_tabs(self.active_workspace, |i, _| i == tab);
    }

    /// 조건에 맞는 탭을 닫는다. 보던 탭이 닫히면 그 앞 탭을 본다.
    /// 저장하지 않은 편집 탭이나 프로그램이 도는 터미널이 있으면 먼저 묻는다.
    fn close_tabs(&mut self, workspace: usize, close: impl Fn(usize, usize) -> bool) {
        let Some(ws) = self.workspaces.get(workspace) else {
            return;
        };
        let ids: Vec<usize> = ws
            .tabs
            .iter()
            .enumerate()
            .filter(|(i, tab)| close(*i, tab.id))
            .map(|(_, tab)| tab.id)
            .collect();
        let then = CloseThen::Tabs { workspace, ids };
        if self.needs_confirm(&then) {
            self.close_prompt.get_or_insert(then);
        } else if let CloseThen::Tabs { workspace, ids } = then {
            self.close_tabs_now(workspace, |_, id| ids.contains(&id));
        }
    }

    /// 닫히는 탭 중 확인할 탭: (저장하지 않은 편집 탭, 프로그램이 도는 터미널 탭).
    fn tabs_to_confirm(&self, then: &CloseThen) -> (Vec<usize>, Vec<usize>) {
        let confirm_busy = self.settings.confirm_close;
        let tabs: Vec<&crate::workspace::Tab> = match then {
            CloseThen::Tabs { workspace, ids } => self
                .workspaces
                .get(*workspace)
                .map(|ws| ws.tabs.iter().filter(|t| ids.contains(&t.id)).collect())
                .unwrap_or_default(),
            CloseThen::Workspace(w) => self
                .workspaces
                .get(*w)
                .map(|ws| ws.tabs.iter().collect())
                .unwrap_or_default(),
            CloseThen::Quit | CloseThen::Window => self
                .workspaces
                .iter()
                .flat_map(|ws| ws.tabs.iter())
                .collect(),
        };
        let flags: Vec<(usize, bool, bool)> =
            tabs.iter().map(|t| (t.id, t.dirty, t.busy)).collect();
        split_confirm(&flags, confirm_busy)
    }

    fn needs_confirm(&self, then: &CloseThen) -> bool {
        let (dirty, busy) = self.tabs_to_confirm(then);
        !dirty.is_empty() || !busy.is_empty()
    }

    /// 확인 창을 창에 붙인다. 고른 단추에 따라 저장하고 닫거나, 버리고 닫거나, 그만둔다.
    fn show_close_prompt(&mut self, then: CloseThen, window: &mut Window, cx: &mut Context<Self>) {
        let (dirty, busy) = self.tabs_to_confirm(&then);
        let names: Vec<String> = dirty
            .iter()
            .chain(&busy)
            .filter_map(|id| self.find_tab(*id))
            .map(|(w, t)| {
                let tab = &self.workspaces[w].tabs[t];
                tab_name(tab).unwrap_or_else(|| tab.kind.label().into())
            })
            .collect();
        let (message, mut detail, answers) = if dirty.is_empty() {
            (
                tr("app.close.running").to_owned(),
                tr_args("app.close.running_detail", &[("names", &names.join(", "))]),
                vec![
                    PromptButton::ok(tr("common.close")),
                    PromptButton::cancel(tr("common.cancel")),
                ],
            )
        } else {
            let message = match dirty.len() {
                1 => tr_args("app.close.save_one", &[("name", &names[0])]),
                n => tr_args("app.close.save_many", &[("n", &n)]),
            };
            let mut detail = String::new();
            if dirty.len() > 1 {
                detail.push_str(&names[..dirty.len()].join("\n"));
                detail.push_str("\n\n");
            }
            detail.push_str(tr("app.close.lost"));
            (
                message,
                detail,
                vec![
                    PromptButton::ok(tr("common.save")),
                    PromptButton::new(tr("app.close.dont_save")),
                    PromptButton::cancel(tr("common.cancel")),
                ],
            )
        };
        if !dirty.is_empty() && !busy.is_empty() {
            detail.push('\n');
            detail.push_str(&tr_args("app.close.busy_terminals", &[("n", &busy.len())]));
        }
        let asks_save = !dirty.is_empty();
        let answer = window.prompt(PromptLevel::Warning, &message, Some(&detail), &answers, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(choice) = answer.await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.apply_close_answer(then, &dirty, asks_save, choice, window, cx)
            });
        })
        .detach();
    }

    /// 확인 창에서 고른 단추대로 한다. 저장을 골랐는데 하나라도 못 저장하면 닫지 않는다.
    fn apply_close_answer(
        &mut self,
        then: CloseThen,
        dirty: &[usize],
        asks_save: bool,
        choice: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 마지막 단추가 취소다.
        let cancel = if asks_save { 2 } else { 1 };
        if choice >= cancel {
            return;
        }
        if asks_save && choice == 0 {
            for id in dirty {
                if let Err((file, error)) = self.save_tab(*id, cx) {
                    self.alert_at(
                        Some(crate::notify::Target::File(file.clone())),
                        tr("app.close.save_failed"),
                        format!("{} · {error}", display_path(&file)),
                        true,
                    );
                    cx.notify();
                    return;
                }
            }
        }
        match then {
            CloseThen::Tabs { workspace, ids } => {
                self.close_tabs_now(workspace, |_, id| ids.contains(&id))
            }
            CloseThen::Workspace(w) => self.remove_workspace_now(w, cx),
            CloseThen::Quit => {
                self.discard_all();
                cx.quit();
            }
            CloseThen::Window => {
                self.discard_all();
                window.remove_window();
            }
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    /// 저장 안 함을 골랐으니 끝날 때 다시 묻지 않게 고친 표시를 지운다.
    fn discard_all(&mut self) {
        for tab in self.workspaces.iter_mut().flat_map(|ws| ws.tabs.iter_mut()) {
            tab.dirty = false;
            tab.busy = false;
        }
    }

    /// 앱을 끝내거나 창을 닫기 전에 부른다. 확인할 탭이 있으면 창을 띄우고 false.
    pub(super) fn confirm_exit(&mut self, then: CloseThen, cx: &mut Context<Self>) -> bool {
        if !self.needs_confirm(&then) {
            return true;
        }
        self.close_prompt.get_or_insert(then);
        cx.notify();
        false
    }

    /// 조건에 맞는 탭을 묻지 않고 닫는다.
    fn close_tabs_now(&mut self, workspace: usize, close: impl Fn(usize, usize) -> bool) {
        let Some(ws) = self.workspaces.get_mut(workspace) else {
            return;
        };
        let active_id = (workspace == self.active_workspace)
            .then(|| ws.tabs.get(self.active_tab).map(|t| t.id))
            .flatten();
        let mut index = 0;
        let mut first_closed = None;
        ws.tabs.retain(|tab| {
            let keep = !close(index, tab.id);
            if !keep {
                first_closed.get_or_insert(index);
            }
            index += 1;
            keep
        });
        if workspace == self.active_workspace {
            self.active_tab = match active_id.and_then(|id| ws.tabs.iter().position(|t| t.id == id))
            {
                Some(position) => position,
                None => first_closed
                    .unwrap_or(0)
                    .saturating_sub(1)
                    .min(ws.tabs.len().saturating_sub(1)),
            };
        }
    }

    fn active_tab_id(&self) -> Option<usize> {
        Some(
            self.workspaces
                .get(self.active_workspace)?
                .tabs
                .get(self.active_tab)?
                .id,
        )
    }

    fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("app.palette.placeholder")));
        cx.subscribe_in(
            &input,
            window,
            |this, input, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.run_palette(window, cx),
                InputEvent::Change => {
                    if let Some(palette) = &mut this.palette {
                        palette.selected = 0;
                    }
                    let _ = input;
                    cx.notify();
                }
                _ => {}
            },
        )
        .detach();
        let focus = input.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        self.palette = Some(Palette { input, selected: 0 });
        self.close_menu(cx);
        cx.notify();
    }

    /// 팔레트 검색어에 맞는 단축키 표의 줄.
    fn palette_matches(&self, cx: &App) -> Vec<shortcuts::Shortcut> {
        self.palette
            .as_ref()
            .map_or_else(Vec::new, |palette| Self::palette_rows(palette, cx))
    }

    fn palette_rows(palette: &Palette, cx: &App) -> Vec<shortcuts::Shortcut> {
        let query = palette.input.read(cx).value().to_lowercase();
        // `:12`는 보는 편집 탭의 12번째 줄로 간다.
        if let Some(line) = query.strip_prefix(':') {
            return line
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|n| *n > 0)
                .map(|n| {
                    shortcuts::command(
                        &tr_args("app.palette.goto_line", &[("n", &n)]),
                        code_editor::GoToLineNumber(n),
                    )
                })
                .into_iter()
                .collect();
        }
        let words: Vec<&str> = query.split_whitespace().collect();
        shortcuts::table()
            .into_iter()
            .filter(|s| !s.action.partial_eq(&CommandPalette))
            .filter(|s| {
                let label = s.label.to_lowercase();
                words.iter().all(|w| label.contains(w))
            })
            .collect()
    }

    fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(palette) = self.palette.take() {
            self.anim.palette = crate::motion::Leaving::new(palette, cx);
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    fn run_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.palette.as_ref().map_or(0, |p| p.selected);
        let action = self
            .palette_matches(cx)
            .into_iter()
            .nth(selected)
            .map(|s| s.action);
        self.close_palette(window, cx);
        if let Some(action) = action {
            window.dispatch_action(action, cx);
        }
    }

    /// 보조 키 하나만 누르고 일정 시간 버티면 단축키 이름표를 보인다. 떼면 바로 숨긴다.
    fn on_modifiers(&mut self, m: Modifiers, cx: &mut Context<Self>) {
        let (command_name, option_name) = shortcuts::modifier_names();
        let command = if cfg!(target_os = "macos") {
            m.platform
        } else {
            m.control
        };
        let other_command = !cfg!(target_os = "macos") && m.platform;
        let held = match (command, m.alt, m.shift || other_command) {
            (true, false, false) => Some(command_name),
            (false, true, false) => Some(option_name),
            _ => None,
        };
        self.hint_press += 1;
        if self.show_hints.take().is_some() {
            cx.notify();
        }
        let Some(held) = held else { return };
        let press = self.hint_press;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HINT_DELAY).await;
            this.update(cx, |this, cx| {
                if this.hint_press == press {
                    this.show_hints = Some(held);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// 웹뷰가 받은 키를 앱 단축키처럼 처리한다.
    fn page_key(
        &mut self,
        key: &crate::browser::PageKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let command = if cfg!(target_os = "macos") {
            key.cmd
        } else {
            key.ctrl
        };
        let Some(name) = &key.key else {
            let modifiers = Modifiers {
                platform: key.cmd,
                control: key.ctrl,
                alt: key.alt,
                shift: key.shift,
                function: false,
            };
            self.on_modifiers(modifiers, cx);
            return;
        };
        let mut mods = Vec::new();
        if command {
            mods.push(if cfg!(target_os = "macos") {
                "cmd"
            } else {
                "ctrl"
            });
        }
        if key.shift {
            mods.push("shift");
        }
        if key.alt {
            mods.push("alt");
        }
        if key.ctrl && cfg!(target_os = "macos") {
            mods.push("ctrl");
        }
        if let Some(action) = shortcuts::find(&mods, name) {
            window.dispatch_action(action, cx);
        }
    }

    /// 지금 누르고 있는 보조 키로 부르는 동작이면 그 이름표.
    fn held_badge(&self, label: &str) -> Option<Div> {
        shortcuts::held_hint(label, self.show_hints?).map(key_badge)
    }

    fn find_tab(&self, id: usize) -> Option<(usize, usize)> {
        self.workspaces
            .iter()
            .enumerate()
            .find_map(|(w, ws)| ws.tabs.iter().position(|t| t.id == id).map(|t| (w, t)))
    }

    fn tab_mut(&mut self, id: usize) -> Option<&mut crate::workspace::Tab> {
        self.workspaces
            .iter_mut()
            .flat_map(|ws| ws.tabs.iter_mut())
            .find(|t| t.id == id)
    }

    fn open_menu(
        &mut self,
        at: Point<Pixels>,
        entries: Vec<menu::Entry<Self>>,
        cx: &mut Context<Self>,
    ) {
        self.menu = Some(Menu { at, entries });
        cx.notify();
    }

    /// 우클릭 메뉴를 닫는다. 닫힌 메뉴는 잠깐 흐려지며 사라진다.
    fn close_menu(&mut self, cx: &App) {
        if let Some(menu) = self.menu.take() {
            self.anim.menu = crate::motion::Leaving::new(menu, cx);
        }
    }

    fn start_rename(
        &mut self,
        id: usize,
        place: RenamePlace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((w, t)) = self.find_tab(id) else {
            return;
        };
        let tab = &self.workspaces[w].tabs[t];
        let current = tab_name(tab).unwrap_or_else(|| tab_label(tab, cx).to_string());
        self.renaming = Some((id, place));
        self.rename_input.update(cx, |input, cx| {
            input.set_value(current, window, cx);
            input.select_all(window, cx);
        });
        let focus = self.rename_input.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        cx.notify();
    }

    /// 입력한 이름을 붙인다. 비우면 원래 이름으로 돌아간다.
    fn commit_rename(&mut self, cx: &mut Context<Self>) {
        let Some((id, _)) = self.renaming.take() else {
            return;
        };
        let name = self.rename_input.read(cx).value().trim().to_owned();
        // 고치지 않고 나가면 자동 이름("Claude Code")을 굳히지 않는다. 프로그램이 끝나면 돌아가야 한다.
        let unchanged = self.find_tab(id).is_some_and(|(w, t)| {
            let tab = &self.workspaces[w].tabs[t];
            tab.title.is_none() && auto_label(tab, cx) == name.as_str()
        });
        if let Some(tab) = self.tab_mut(id)
            && !unchanged
        {
            tab.title = (!name.is_empty()).then_some(name);
        }
        cx.notify();
    }

    /// 같은 워크스페이스 안에서 탭을 끌어 놓은 자리로 옮긴다.
    /// 미리보기 탭이면 고정 탭으로 바꾼다. 바꿨으면 true.
    fn pin_tab(&mut self, id: usize) -> bool {
        match self.tab_mut(id) {
            Some(tab) if tab.preview => {
                tab.preview = false;
                true
            }
            _ => false,
        }
    }

    fn move_tab(
        &mut self,
        dragged: &DraggedTab,
        workspace: usize,
        to: usize,
        cx: &mut Context<Self>,
    ) {
        if dragged.workspace != workspace || dragged.index == to {
            return;
        }
        let ws = &mut self.workspaces[workspace];
        if dragged.index >= ws.tabs.len() {
            return;
        }
        // 끌어 옮긴 탭은 계속 둘 탭이다.
        ws.tabs[dragged.index].preview = false;
        let active_id = ws.tabs.get(self.active_tab).map(|t| t.id);
        let tab = ws.tabs.remove(dragged.index);
        ws.tabs.insert(to.min(ws.tabs.len()), tab);
        if workspace == self.active_workspace
            && let Some(position) = active_id.and_then(|id| ws.tabs.iter().position(|t| t.id == id))
        {
            self.active_tab = position;
        }
        cx.notify();
    }

    /// 워크스페이스를 닫는다. 저장하지 않은 편집 탭이 있으면 먼저 묻는다.
    fn remove_workspace(&mut self, workspace: usize, cx: &mut Context<Self>) {
        if self.workspaces.len() <= 1 {
            return;
        }
        let then = CloseThen::Workspace(workspace);
        if self.needs_confirm(&then) {
            self.close_prompt.get_or_insert(then);
        } else {
            self.remove_workspace_now(workspace, cx);
        }
        cx.notify();
    }

    /// 사이드바의 닫기 단추. 워크스페이스는 늘 먼저 묻는다(이름, 탭 수, 도는 프로그램 수).
    /// 닫기로 하면 저장 안 한 편집 탭만 저장할지 한 번 더 묻는다.
    fn ask_remove_workspace(
        &mut self,
        workspace: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ws) = self.workspaces.get(workspace) else {
            return;
        };
        let message = tr_args("app.workspace.close_confirm", &[("name", &ws.name)]);
        let detail =
            workspace_close_detail(ws.tabs.len(), ws.tabs.iter().filter(|t| t.busy).count());
        let root = ws.root.clone();
        let answers = [
            PromptButton::ok(tr("app.workspace.close")),
            PromptButton::cancel(tr("common.cancel")),
        ];
        let answer = window.prompt(PromptLevel::Warning, &message, Some(&detail), &answers, cx);
        cx.spawn_in(window, async move |this, cx| {
            if !matches!(answer.await, Ok(0)) {
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                // 묻는 사이 순서가 바뀌었을 수 있어 폴더로 다시 찾는다.
                let Some(w) = this.workspaces.iter().position(|ws| ws.root == root) else {
                    return;
                };
                let then = CloseThen::Workspace(w);
                if this.tabs_to_confirm(&then).0.is_empty() {
                    this.remove_workspace_now(w, cx);
                } else {
                    this.close_prompt.get_or_insert(then);
                }
                this.focus_active(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_workspace_now(&mut self, workspace: usize, cx: &mut Context<Self>) {
        if self.workspaces.len() <= 1 || workspace >= self.workspaces.len() {
            return;
        }
        for tab in &self.workspaces[workspace].tabs {
            if let Some(browser) = &tab.browser {
                browser.update(cx, |b, cx| b.set_shown(false, cx));
            }
        }
        self.workspaces.remove(workspace);
        if self.active_workspace == workspace {
            self.active_workspace = workspace.min(self.workspaces.len() - 1);
            self.active_tab = 0;
        } else if self.active_workspace > workspace {
            self.active_workspace -= 1;
        }
        self.reload_sessions(cx);
    }

    // ── 우클릭 메뉴 내용 ──

    fn tab_menu(
        &self,
        workspace: usize,
        index: usize,
        place: RenamePlace,
        cx: &App,
    ) -> Vec<menu::Entry<Self>> {
        let Some(tab) = self
            .workspaces
            .get(workspace)
            .and_then(|ws| ws.tabs.get(index))
        else {
            return Vec::new();
        };
        let id = tab.id;
        let cwd = tab.cwd.clone();
        let count = self.workspaces[workspace].tabs.len();
        let mut entries = vec![
            item(tr("app.tab.rename"), move |this: &mut Self, window, cx| {
                this.start_rename(id, place, window, cx)
            }),
            item(
                tr("app.tab.duplicate"),
                move |this: &mut Self, window, cx| this.duplicate_tab(id, window, cx),
            ),
        ];
        if let Some(browser) = &tab.browser {
            let browser = browser.clone();
            entries.push(item(tr("app.tab.reload"), move |_: &mut Self, _, cx| {
                browser.read(cx).reload(cx)
            }));
        }
        entries.extend(path_entries(cwd, None, tr("app.menu.copy_cwd")));
        entries.push(separator());
        entries.push(item(
            tr("common.close_tab"),
            move |this: &mut Self, window, cx| {
                if let Some((w, _)) = this.find_tab(id) {
                    this.close_tabs(w, |_, tab| tab == id);
                    this.focus_active(window, cx);
                }
            },
        ));
        if count > 1 {
            entries.push(danger(
                tr("app.tab.close_others"),
                move |this: &mut Self, window, cx| {
                    if let Some((w, _)) = this.find_tab(id) {
                        this.close_tabs(w, |_, tab| tab != id);
                        this.focus_active(window, cx);
                    }
                },
            ));
        }
        if index + 1 < count {
            entries.push(danger(
                tr("app.tab.close_right"),
                move |this: &mut Self, window, cx| {
                    if let Some((w, t)) = this.find_tab(id) {
                        this.close_tabs(w, |i, _| i > t);
                        this.focus_active(window, cx);
                    }
                },
            ));
        }
        entries.extend(self.split_entries(workspace, id));
        let _ = cx;
        entries
    }

    fn duplicate_tab(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((w, t)) = self.find_tab(id) else {
            return;
        };
        let source = &self.workspaces[w].tabs[t];
        // 같은 파일을 두 탭에서 따로 고치면 한쪽 변경이 덮이므로 편집 탭은 복제하지 않는다.
        if matches!(source.kind, TabKind::Editor | TabKind::Subagent) {
            return;
        }
        let mut copy = crate::workspace::Tab::new(source.kind, source.cwd.clone());
        copy.title = source.title.clone();
        copy.repo = source.repo.clone();
        self.workspaces[w].tabs.insert(t + 1, copy);
        self.select_tab(w, t + 1);
        self.focus_active(window, cx);
    }

    fn workspace_menu(&self, workspace: usize) -> Vec<menu::Entry<Self>> {
        let root = self.workspaces[workspace].root.clone();
        let mut entries: Vec<menu::Entry<Self>> = TabKind::ALL
            .into_iter()
            .map(|kind| {
                item(
                    tr_args("app.menu.new_kind_tab", &[("kind", &kind.label())]),
                    move |this: &mut Self, window, cx| {
                        this.open_tab(workspace, kind);
                        this.focus_active(window, cx);
                    },
                )
            })
            .collect();
        entries.extend(path_entries(root, None, tr("common.copy_path")));
        if self.workspaces.len() > 1 {
            entries.push(separator());
            entries.push(danger(
                tr("app.workspace.close"),
                move |this: &mut Self, _, cx| this.remove_workspace(workspace, cx),
            ));
        }
        entries
    }

    /// 파일 목록 우클릭 메뉴. 파일이면 그 파일이 든 폴더에 새로 만들고 붙여 넣는다.
    fn file_menu(&self, path: PathBuf, is_dir: bool) -> Vec<menu::Entry<Self>> {
        let root = self.workspaces[self.active_workspace].root.clone();
        let dir = if is_dir {
            path.clone()
        } else {
            path.parent()
                .map_or_else(|| root.clone(), Path::to_path_buf)
        };
        let mut entries = Vec::new();
        for (label, make_dir) in [
            (tr("app.files.new_file"), false),
            (tr("app.files.new_folder"), true),
        ] {
            let dir = dir.clone();
            entries.push(item(label, move |this: &mut Self, window, cx| {
                let edit = FileEdit::Create {
                    dir: dir.clone(),
                    is_dir: make_dir,
                };
                this.start_file_edit(edit, window, cx)
            }));
        }
        entries.push(separator());
        if !is_dir {
            let file = path.clone();
            entries.push(item(
                tr("app.files.open"),
                move |this: &mut Self, window, cx| {
                    this.open_file_from_menu(&file, false, window, cx)
                },
            ));
            if self.active_split().is_some() {
                let file = path.clone();
                entries.push(item(
                    tr("app.files.open_side"),
                    move |this: &mut Self, window, cx| {
                        this.open_file_from_menu(&file, true, window, cx)
                    },
                ));
            }
            let file = path.clone();
            entries.push(item(
                tr("common.open_default_app"),
                move |_: &mut Self, _, cx| cx.open_with_system(&file),
            ));
        }
        let here = dir.clone();
        entries.push(item(
            tr("app.menu.open_terminal_here"),
            move |this: &mut Self, window, cx| {
                this.open_tab_at(TabKind::Shell, here.clone(), None, window, cx)
            },
        ));
        entries.push(separator());
        for (label, cut) in [(tr("app.files.cut"), true), (tr("common.copy"), false)] {
            let from = path.clone();
            entries.push(item(label, move |this: &mut Self, _, _| {
                this.file_clip = Some((from.clone(), cut));
            }));
        }
        if self.file_clip.is_some() {
            let into = dir.clone();
            entries.push(item(tr("common.paste"), move |this: &mut Self, _, cx| {
                this.paste_file(into.clone(), cx)
            }));
        }
        let from = path.clone();
        entries.push(item(
            tr("app.files.duplicate"),
            move |this: &mut Self, _, cx| {
                let root = this.workspaces[this.active_workspace].root.clone();
                let parent = from
                    .parent()
                    .map_or_else(|| root.clone(), Path::to_path_buf);
                let done = crate::file_ops::paste(&root, &from, &parent, false);
                this.after_file_change(done.map(|_| ()), cx);
            },
        ));
        entries.extend(path_entries(
            path.clone(),
            Some(root),
            tr("common.copy_path"),
        ));
        entries.push(separator());
        let target = path.clone();
        entries.push(item(
            tr("app.files.rename"),
            move |this: &mut Self, window, cx| {
                this.start_file_edit(FileEdit::Rename(target.clone()), window, cx)
            },
        ));
        entries.push(danger(
            tr("app.files.delete"),
            move |this: &mut Self, window, cx| this.confirm_trash(path.clone(), window, cx),
        ));
        entries
    }

    /// 파일 목록 메뉴의 열기. `side`면 나눠 보는 옆 칸에 연다.
    fn open_file_from_menu(
        &mut self,
        path: &Path,
        side: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let other = side
            .then(|| self.active_split().map(|s| 1 - s.active))
            .flatten();
        match self.open_file(path, None, false, window, cx) {
            Ok(id) => {
                if let Some(other) = other
                    && self.find_tab(id).and_then(|(w, t)| self.pane_of(w, t)) != Some(other)
                {
                    self.move_to_pane(id, other, None);
                    self.focus_active(window, cx);
                }
            }
            Err(error) => self.alert_at(
                Some(crate::notify::Target::File(path.to_path_buf())),
                tr("common.open_file_failed"),
                format!("{} · {error}", display_path(path)),
                true,
            ),
        }
        cx.notify();
    }

    /// 파일 목록 줄에 이름 칸을 띄운다. 새로 만들면 그 폴더를 펼친다.
    fn start_file_edit(&mut self, edit: FileEdit, window: &mut Window, cx: &mut Context<Self>) {
        let value = match &edit {
            FileEdit::Rename(path) => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            FileEdit::Create { dir, .. } => {
                let ws = &mut self.workspaces[self.active_workspace];
                if *dir != ws.root {
                    ws.expanded.insert(dir.clone());
                }
                String::new()
            }
        };
        self.file_edit = Some(edit);
        self.file_input.update(cx, |input, cx| {
            input.set_value(value, window, cx);
            input.select_all(window, cx);
        });
        let focus = self.file_input.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        cx.notify();
    }

    /// 적은 이름으로 만들거나 바꾼다. 비우거나 그대로면 아무것도 하지 않는다.
    fn commit_file_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.file_edit.take() else {
            return;
        };
        let name = self.file_input.read(cx).value().trim().to_owned();
        if name.is_empty() {
            cx.notify();
            return;
        }
        let root = self.workspaces[self.active_workspace].root.clone();
        let done = match edit {
            FileEdit::Rename(path) => {
                if path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy() == name)
                {
                    cx.notify();
                    return;
                }
                let real = path.canonicalize().ok();
                crate::file_ops::rename(&root, &path, &name)
                    .map(|to| self.follow_move(&path, real, &to))
            }
            FileEdit::Create { dir, is_dir } => crate::file_ops::create(&root, &dir, &name, is_dir)
                .map(|made| {
                    if !is_dir {
                        self.open_file_from_menu(&made, false, window, cx);
                    }
                }),
        };
        self.after_file_change(done, cx);
    }

    /// 옮기거나 이름을 바꾼 뒤 펼친 폴더·편집 탭·잘라 둔 항목의 경로를 따라 바꾼다.
    /// 편집 탭은 실제 경로를 쓰므로 `from_real`은 옮기기 전에 구해 둔다.
    fn follow_move(&mut self, from: &Path, from_real: Option<PathBuf>, to: &Path) {
        use crate::file_ops::repath;
        let to_real = to.canonicalize().ok();
        for ws in &mut self.workspaces {
            ws.expanded = ws.expanded.drain().map(|p| repath(&p, from, to)).collect();
            let (Some(a), Some(b)) = (&from_real, &to_real) else {
                continue;
            };
            for tab in ws.tabs.iter_mut().filter(|t| t.kind == TabKind::Editor) {
                if let Some(file) = tab.file.as_ref().filter(|f| f.starts_with(a)) {
                    let moved = repath(file, a, b);
                    if let Some(parent) = moved.parent() {
                        tab.cwd = parent.to_path_buf();
                    }
                    tab.file = Some(moved);
                }
            }
        }
        if let Some((clip, _)) = &mut self.file_clip {
            *clip = repath(clip, from, to);
        }
    }

    /// 잘라내거나 복사해 둔 항목을 `dir` 안에 붙여 넣는다. 잘라낸 것은 한 번만 붙는다.
    fn paste_file(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let Some((from, cut)) = self.file_clip.clone() else {
            return;
        };
        let root = self.workspaces[self.active_workspace].root.clone();
        let real = from.canonicalize().ok();
        let done = crate::file_ops::paste(&root, &from, &dir, cut).map(|to| {
            if cut {
                self.file_clip = None;
                self.follow_move(&from, real, &to);
            }
            if dir != root {
                self.workspaces[self.active_workspace].expanded.insert(dir);
            }
        });
        self.after_file_change(done, cx);
    }

    /// 휴지통으로 보낼지 묻는다.
    fn confirm_trash(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let answer = window.prompt(
            PromptLevel::Warning,
            &tr_args("app.files.delete_confirm", &[("name", &name)]),
            Some(tr("app.files.delete_detail")),
            &[tr("app.files.delete"), tr("common.cancel")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update(cx, |this, cx| this.trash_file(&path, cx));
            }
        })
        .detach();
    }

    /// 휴지통으로 보낸다. 그 안의 파일을 연 편집 탭은 닫는다.
    /// 저장하지 않은 탭은 글을 잃지 않게 남긴다(저장하면 파일이 다시 생긴다).
    fn trash_file(&mut self, path: &Path, cx: &mut Context<Self>) {
        let root = self.workspaces[self.active_workspace].root.clone();
        let real = path.canonicalize().ok();
        let done = crate::file_ops::trash(&root, path).map(|()| {
            for w in 0..self.workspaces.len() {
                let ws = &mut self.workspaces[w];
                ws.expanded.retain(|p| !p.starts_with(path));
                let gone: Vec<usize> = ws
                    .tabs
                    .iter()
                    .filter(|t| !t.dirty)
                    .filter(|t| {
                        real.as_ref()
                            .is_some_and(|r| t.file.as_ref().is_some_and(|f| f.starts_with(r)))
                    })
                    .map(|t| t.id)
                    .collect();
                if !gone.is_empty() {
                    self.close_tabs(w, |_, id| gone.contains(&id));
                }
            }
            if self
                .file_clip
                .as_ref()
                .is_some_and(|(c, _)| c.starts_with(path))
            {
                self.file_clip = None;
            }
        });
        self.after_file_change(done, cx);
    }

    /// 파일을 바꾼 뒤: 실패는 알림으로 띄우고, Git 상태를 다시 읽는다. 목록은 그릴 때 다시 읽는다.
    fn after_file_change(&mut self, done: Result<(), String>, cx: &mut Context<Self>) {
        if let Err(error) = done {
            let root = self.workspaces[self.active_workspace].root.clone();
            self.alert_at(
                Some(crate::notify::Target::Workspace(root)),
                tr("app.files.failed"),
                error,
                true,
            );
        }
        self.workspaces[self.active_workspace].repos_stale = true;
        self.refresh_marks(cx);
        cx.notify();
    }

    /// 지금 워크스페이스에 탭을 열고 그 탭으로 간다.
    fn open_tab_at(
        &mut self,
        kind: TabKind,
        cwd: PathBuf,
        startup: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workspace = self.active_workspace;
        let mut tab = crate::workspace::Tab::new(kind, cwd);
        tab.startup = startup;
        let ws = &mut self.workspaces[workspace];
        ws.tabs.push(tab);
        ws.open = true;
        let index = ws.tabs.len() - 1;
        self.select_tab(workspace, index);
        self.focus_active(window, cx);
        cx.notify();
    }

    /// 설정 > 언어 서버의 [설치]: 새 터미널 탭에서 내장 표의 설치 명령을 돌려 출력을 보인다.
    /// 홈 폴더에서 돌려 워크스페이스의 .npmrc·go.work 같은 파일이 설치에 끼지 않게 한다.
    fn install_language_server(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, label, line)) = crate::lsp::install_line(id) else {
            return;
        };
        if self.workspaces.is_empty() {
            return;
        }
        let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from);
        self.open_tab_at(TabKind::Shell, home, Some(format!("{line}\n")), window, cx);
        let tab = &mut self.workspaces[self.active_workspace].tabs[self.active_tab];
        tab.title = Some(tr_args("app.lsp.install_tab", &[("name", &label)]));
        crate::lsp::install_started(id, tab.id);
    }

    /// 터미널 우클릭 메뉴. `link`는 누른 자리의 웹 주소. 단축키가 있는 항목은 키를 함께 적는다.
    fn terminal_menu(
        &self,
        tab: usize,
        terminal: Entity<TerminalState>,
        cwd: PathBuf,
        link: Option<String>,
        cx: &App,
    ) -> Vec<menu::Entry<Self>> {
        let mut entries = Vec::new();
        if let Some(url) = link {
            entries.extend(Self::link_menu(url));
            entries.push(separator());
        }
        let t = terminal.clone();
        entries.push(menu::disabled_if(
            with_keys(
                item(tr("common.copy"), move |_: &mut Self, _, cx| {
                    t.update(cx, |s, cx| s.copy(cx))
                }),
                shortcuts::keys("cmd-c"),
            ),
            !terminal.read(cx).has_selection(),
        ));
        let t = terminal.clone();
        entries.push(with_keys(
            item(tr("common.paste"), move |this: &mut Self, window, cx| {
                // ⌘V와 같다: 이미지는 Ctrl+V, 파일은 따옴표로 감싼 경로, 여러 줄 글은 먼저 묻는다.
                if !this.confirm_paste(&t, window, cx) {
                    t.update(cx, |s, cx| s.paste(cx));
                }
            }),
            shortcuts::keys("cmd-v"),
        ));
        let t = terminal.clone();
        entries.push(with_keys(
            item(tr("common.select_all"), move |_: &mut Self, _, cx| {
                t.update(cx, |s, cx| s.select_all(cx))
            }),
            shortcuts::keys("cmd-a"),
        ));
        let t = terminal.clone();
        entries.push(with_keys(
            item(tr("app.terminal.clear"), move |_: &mut Self, _, cx| {
                t.update(cx, |s, cx| s.clear(cx))
            }),
            shortcuts::keys("cmd-k"),
        ));
        let t = terminal;
        let find = item(tr("term.menu.find"), move |this: &mut Self, window, cx| {
            this.open_find(tab, &t, window, cx)
        });
        entries.push(match shortcuts::hint(tr("shortcuts.find_in_terminal")) {
            Some(keys) => with_keys(find, keys),
            None => find,
        });
        entries.push(separator());
        for (label, down) in [
            (tr("split.menu.split_right"), false),
            (tr("split.menu.split_down"), true),
        ] {
            let cwd = cwd.clone();
            entries.push(item(label, move |this: &mut Self, window, cx| {
                this.split_terminal(tab, cwd.clone(), down, window, cx)
            }));
        }
        let here = cwd.clone();
        entries.push(item(
            tr("term.menu.new_tab_here"),
            move |this: &mut Self, window, cx| {
                this.open_tab_at(TabKind::Shell, here.clone(), None, window, cx)
            },
        ));
        entries.extend(path_entries(cwd, None, tr("app.menu.copy_cwd")));
        entries.push(separator());
        let rename = item(
            tr("shortcuts.rename_tab"),
            move |this: &mut Self, window, cx| {
                this.start_rename(tab, RenamePlace::Strip, window, cx)
            },
        );
        entries.push(match shortcuts::hint(tr("shortcuts.rename_tab")) {
            Some(keys) => with_keys(rename, keys),
            None => rename,
        });
        let close = item(
            tr("common.close_tab"),
            move |this: &mut Self, window, cx| {
                if let Some((w, _)) = this.find_tab(tab) {
                    this.close_tabs(w, |_, id| id == tab);
                    this.focus_active(window, cx);
                }
            },
        );
        entries.push(match shortcuts::hint(tr("common.close_tab")) {
            Some(keys) => with_keys(close, keys),
            None => close,
        });
        entries
    }

    /// 터미널 메뉴의 나눠 보기: 같은 폴더에서 새 터미널을 열어 옆(아래) 칸에 둔다.
    fn split_terminal(
        &mut self,
        tab: usize,
        cwd: PathBuf,
        down: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((w, t)) = self.find_tab(tab) else {
            return;
        };
        if w != self.active_workspace {
            return;
        }
        self.open_tab_at(TabKind::Shell, cwd, None, window, cx);
        let new = self.active_tab_id();
        self.select_tab(w, t);
        if let Some(new) = new
            && let Err(error) = self.split_with(new, down)
        {
            self.alert(tr("split.alert.failed"), error, true);
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    /// 파일을 편집 탭으로 열고 그 탭으로 간다. 이미 열린 파일이면 그 탭으로 간다.
    /// `preview`면 워크스페이스의 미리보기 탭에 바꿔 연다(없으면 미리보기 탭을 새로 만든다).
    /// 고정으로 열면(`preview`가 false) 이미 열린 미리보기 탭도 고정한다.
    /// `line`은 1부터 센다. 연 탭의 id를 돌려준다.
    pub(super) fn open_file(
        &mut self,
        path: &Path,
        line: Option<u32>,
        preview: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<usize, String> {
        let path = path
            .canonicalize()
            .map_err(|e| format!("파일을 찾지 못했습니다: {e}"))?;
        let open = self.workspaces.iter().enumerate().find_map(|(w, ws)| {
            ws.tabs
                .iter()
                .position(|tab| tab.file.as_ref() == Some(&path))
                .map(|t| (w, t))
        });
        let (w, t) = match open {
            Some((w, t)) => {
                if !preview {
                    self.workspaces[w].tabs[t].preview = false;
                }
                (w, t)
            }
            None => {
                let text = ws_git::read_text(&path)?;
                // 파일이 든 워크스페이스에 연다. 어디에도 없으면 지금 워크스페이스.
                let w = self
                    .workspaces
                    .iter()
                    .enumerate()
                    .filter(|(_, ws)| path.starts_with(&ws.root))
                    .max_by_key(|(_, ws)| ws.root.as_os_str().len())
                    .map_or(self.active_workspace, |(w, _)| w);
                let cwd = path
                    .parent()
                    .map_or_else(|| self.workspaces[w].root.clone(), Path::to_path_buf);
                let editor = self.make_editor(&path, text, window, cx);
                let reuse = preview
                    .then(|| self.workspaces[w].tabs.iter().position(|tab| tab.preview))
                    .flatten();
                let ws = &mut self.workspaces[w];
                let t = match reuse {
                    Some(t) => t,
                    None => {
                        ws.tabs
                            .push(crate::workspace::Tab::new(TabKind::Editor, cwd.clone()));
                        ws.tabs.len() - 1
                    }
                };
                let tab = &mut ws.tabs[t];
                tab.cwd = cwd;
                tab.title = None;
                tab.dirty = false;
                tab.preview = preview;
                tab.markdown_view = code_editor::is_markdown(&path);
                tab.modified = ws_git::modified_time(&path);
                tab.editor = Some(editor);
                tab.file = Some(path);
                ws.open = true;
                (w, t)
            }
        };
        self.select_tab(w, t);
        self.focus_active(window, cx);
        if let (Some(line), Some(editor)) = (line, self.workspaces[w].tabs[t].editor.clone()) {
            let position = Position::new(line.saturating_sub(1), 0);
            editor.update(cx, |state, cx| {
                state.set_cursor_position(position, window, cx)
            });
        }
        cx.notify();
        Ok(self.workspaces[w].tabs[t].id)
    }

    /// 파일 글을 담은 코드 편집기. 언어·들여쓰기·스니펫은 code_editor가 고른다.
    fn make_editor(
        &self,
        path: &Path,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<EditorState> {
        let project = self
            .workspaces
            .iter()
            .map(|ws| ws.root.as_path())
            .filter(|root| path.starts_with(root))
            .max_by_key(|root| root.as_os_str().len());
        let editor = code_editor::new_editor(path, project, text, window, cx);
        crate::lsp::attach(&editor, path, project, window, cx);
        cx.subscribe(&editor, |this, editor, event: &InputEvent, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            code_editor::after_change(&editor, cx);
            let tab = this
                .workspaces
                .iter_mut()
                .flat_map(|ws| ws.tabs.iter_mut())
                .find(|tab| tab.editor.as_ref() == Some(&editor));
            if let Some(tab) = tab
                && !tab.dirty
            {
                tab.dirty = true;
                tab.preview = false;
                cx.notify();
            }
        })
        .detach();
        editor
    }

    /// 보이는 편집 탭에 편집기가 없으면(세션 복원) 파일을 읽어 만든다. 못 읽으면 탭을 닫는다.
    fn ensure_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self
            .workspaces
            .get(self.active_workspace)
            .and_then(|ws| ws.tabs.get(self.active_tab))
        else {
            return;
        };
        if tab.kind != TabKind::Editor || tab.editor.is_some() {
            return;
        }
        let (id, file) = (tab.id, tab.file.clone().unwrap_or_default());
        let recovered = tab.recovered.clone();
        let cursor = tab.cursor;
        let read = match recovered.clone() {
            Some(text) => Ok(text),
            None => ws_git::read_text(&file),
        };
        match read {
            Ok(text) => {
                let editor = self.make_editor(&file, text, window, cx);
                if let Some((line, column)) = cursor {
                    editor.update(cx, |state, cx| {
                        state.set_cursor_position(
                            gpui_kit::component::input::Position::new(line, column),
                            window,
                            cx,
                        )
                    });
                }
                if let Some(tab) = self.tab_mut(id) {
                    tab.editor = Some(editor);
                    tab.modified = ws_git::modified_time(&file);
                    // 저장하지 않았던 글은 고친 탭으로 되살린다.
                    tab.dirty = recovered.is_some();
                    tab.recovered = None;
                    tab.cursor = None;
                }
                // 복원한 편집 탭도 열자마자 입력을 받는다.
                self.focus_active(window, cx);
            }
            Err(error) => {
                self.alert_at(
                    Some(crate::notify::Target::File(file.clone())),
                    tr("common.open_file_failed"),
                    format!("{} · {error}", display_path(&file)),
                    true,
                );
                self.close_tabs(self.active_workspace, |_, tab| tab == id);
            }
        }
    }

    /// 편집 탭 파일이 디스크에서 바뀌었는지 2초마다 본다. 고치지 않은 탭은 다시 읽고,
    /// 고치던 탭은 덮어쓰지 않고 알린다.
    fn watch_files(window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
                if this
                    .update_in(cx, |this, window, cx| this.check_files(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn check_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changed: Vec<(usize, PathBuf, std::time::SystemTime, bool)> = self
            .workspaces
            .iter()
            .flat_map(|ws| ws.tabs.iter())
            .filter(|tab| tab.editor.is_some())
            .filter_map(|tab| {
                let file = tab.file.clone()?;
                let now = ws_git::modified_time(&file)?;
                (tab.modified.is_some_and(|seen| seen != now))
                    .then_some((tab.id, file, now, tab.dirty))
            })
            .collect();
        for (id, file, now, dirty) in changed {
            if let Some(tab) = self.tab_mut(id) {
                tab.modified = Some(now);
            }
            if dirty {
                self.alert_at(
                    Some(crate::notify::Target::File(file.clone())),
                    tr("app.alert.file_changed"),
                    tr_args(
                        "app.alert.file_changed_detail",
                        &[("path", &display_path(&file))],
                    ),
                    true,
                );
                continue;
            }
            let (Ok(text), Some(editor)) = (
                ws_git::read_text(&file),
                self.tab_mut(id).and_then(|t| t.editor.clone()),
            ) else {
                continue;
            };
            editor.update(cx, |state, cx| {
                if state.value().as_ref() == text {
                    return;
                }
                let cursor = state.cursor_position();
                state.set_value(text, window, cx);
                state.set_cursor_position(cursor, window, cx);
            });
        }
        cx.notify();
    }

    /// 보는 편집 탭의 글을 파일에 쓴다.
    fn save_file(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.active_tab_id()
            && let Err((file, error)) = self.save_tab(id, cx)
        {
            self.alert_at(
                Some(crate::notify::Target::File(file.clone())),
                tr("app.alert.file_save_failed"),
                format!("{} · {error}", display_path(&file)),
                true,
            );
        }
        cx.notify();
    }

    /// 편집 탭 하나를 저장한다. 저장하면 미리보기 탭도 고정 탭이 된다.
    fn save_tab(&mut self, id: usize, cx: &mut Context<Self>) -> Result<(), (PathBuf, String)> {
        let Some((w, t)) = self.find_tab(id) else {
            return Ok(());
        };
        let tab = &self.workspaces[w].tabs[t];
        let (Some(file), Some(editor)) = (tab.file.clone(), tab.editor.clone()) else {
            return Ok(());
        };
        std::fs::write(&file, editor.read(cx).value().as_bytes())
            .map_err(|error| (file.clone(), error.to_string()))?;
        let tab = &mut self.workspaces[w].tabs[t];
        tab.dirty = false;
        tab.preview = false;
        tab.modified = ws_git::modified_time(&file);
        self.workspaces[w].repos_stale = true;
        Ok(())
    }

    fn show_panel(&mut self, panel: Panel) {
        if panel == Panel::Notifications {
            self.mark_alerts_read();
        }
        if panel != self.panel {
            self.anim.panel_from = Some(self.panel);
        }
        self.panel = panel;
        if panel == Panel::SourceControl {
            self.workspaces[self.active_workspace].repos_stale = true;
        }
    }

    /// 보이는 탭에 터미널이 없으면 만든다. 셸은 탭의 작업 폴더에서 시작한다.
    fn ensure_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (w, t) = (self.active_workspace, self.active_tab);
        if self.make_terminal(w, t, window, cx)
            && let Some(terminal) = self.workspaces[w].tabs[t].terminal.clone()
        {
            let focus = terminal.read(cx).focus_handle().clone();
            focus.focus(window, cx);
        }
    }

    /// 터미널 탭에 셸을 띄운다. 새로 띄웠으면 true.
    /// 셸에는 cozzle CLI 환경 변수를 넣고, claude·codex 함수를 정의해 cozzle 안내를 붙인다.
    pub(super) fn make_terminal(
        &mut self,
        w: usize,
        t: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // 그 탭의 워크스페이스 값을 쓴다. 셸·셸 인자는 사용자 설정에만 있다.
        let s = self.settings_for(w);
        let font = px(s.terminal_font_size);
        let env = self.ipc_env.clone();
        let config = gpui_cn::terminal::TerminalConfig::default()
            .with_colors(Self::terminal_colors(&s))
            .with_appearance(s.appearance());
        let engine = s.engine();
        let (shell, shell_args) = (s.shell, s.shell_args);
        let persistent = cfg!(unix) && s.persistent_terminals;
        let root = self.workspaces.get(w).map(|ws| ws.root.clone());
        let Some(tab) = self.workspaces.get_mut(w).and_then(|ws| ws.tabs.get_mut(t)) else {
            return false;
        };
        if tab.terminal.is_some() || tab.kind != TabKind::Shell {
            return false;
        }
        let mut options = LocalTerminalOptions::default()
            .with_cwd(WorkingDirectory::Path(tab.cwd.clone()))
            .with_engine(engine);
        if let Some(shell) = shell {
            options = options.with_program(shell, shell_args.split_whitespace());
        }
        for (key, value) in &env {
            options = options.with_env(key.clone(), value.clone());
        }
        let mut input = String::new();
        let mut replay_file = None;
        if !env.is_empty() {
            options = options.with_env("COZZLE_TAB", tab.id.to_string());
            // CLI가 이 워크스페이스의 설정 파일을 찾는 자리.
            if let Some(root) = root {
                options = options.with_env("COZZLE_WORKSPACE", root.to_string_lossy().into_owned());
            }
            let functions = agent_functions();
            let replay = std::mem::take(&mut tab.replay);
            let file = (!replay.is_empty() && !functions.is_empty())
                .then(|| {
                    let text = crate::session::replay_text(tr("app.terminal.restored"), &replay);
                    crate::session::write_replay(tab.id, &text)
                })
                .flatten();
            match file.and_then(|f| f.to_str().map(str::to_owned)) {
                // 함수 정의를 지우는 clear 뒤에 옛 화면을 보이고 파일은 바로 지운다.
                Some(file) => {
                    replay_file = Some(PathBuf::from(&file));
                    let quoted = format!("'{}'", file.replace('\'', r"'\''"));
                    input.push_str(functions.trim_end_matches(" clear\n"));
                    input.push_str(&format!(" clear; cat -- {quoted}; rm -f -- {quoted}\n"));
                }
                None => input.push_str(functions),
            }
        }
        if let Some(command) = tab.startup.take() {
            input.push_str(&command);
        }
        if !input.is_empty() {
            options = options.with_input(input);
        }
        let terminal = match Self::host_source(tab, &options, replay_file, persistent) {
            #[cfg(unix)]
            Some(source) => {
                let engine = gpui_cn::terminal::Engine::new(source, options.engine().clone())
                    .with_abnormal_exit_runtime(options.abnormal_exit_runtime());
                cx.new(|cx| TerminalState::new(engine, config, window, cx))
            }
            _ => cx.new(|cx| TerminalState::local(options, config, window, cx)),
        };
        terminal.update(cx, |state, cx| state.set_font_size(font, cx));
        cx.subscribe(&terminal, Self::on_terminal_event).detach();
        cx.observe(&terminal, |_, _, cx| cx.notify()).detach();
        tab.terminal = Some(terminal);
        true
    }

    /// 터미널 호스트에 띄울 터미널. 꺼져 있거나 셸 환경을 만들지 못하면 None(앱 안에서 띄운다).
    /// 지난번 터미널 번호가 있으면 다시 붙고, 그새 끝났으면 복원 입력으로 새로 띄운다.
    #[cfg(unix)]
    fn host_source(
        tab: &mut crate::workspace::Tab,
        options: &LocalTerminalOptions,
        cleanup: Option<PathBuf>,
        persistent: bool,
    ) -> Option<crate::pty_client::HostPty> {
        if !persistent || !crate::pty_client::available() {
            return None;
        }
        let spawn = crate::pty_client::spawn_from(options, std::env::vars())
            .inspect_err(|e| eprintln!("cozzle: 터미널 호스트 환경을 만들지 못했습니다: {e}"))
            .ok()?;
        Some(crate::pty_client::HostPty {
            tab: tab.id,
            attach: tab.pty.take(),
            spawn,
            cleanup,
        })
    }

    #[cfg(not(unix))]
    fn host_source(
        _: &mut crate::workspace::Tab,
        _: &LocalTerminalOptions,
        _: Option<PathBuf>,
        _: bool,
    ) -> Option<()> {
        None
    }

    /// 이 탭 터미널의 호스트 번호. 아직 띄우지 않은 탭은 지난번 번호.
    fn host_session(tab: &crate::workspace::Tab) -> Option<u64> {
        #[cfg(unix)]
        if let Some(id) = crate::pty_client::session_of(tab.id) {
            return Some(id);
        }
        tab.pty
    }

    /// 보이는 브라우저 탭에 페이지가 없으면 만든다.
    fn ensure_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (w, t) = (self.active_workspace, self.active_tab);
        self.make_browser(w, t, window, cx);
    }

    /// 브라우저 탭에 웹뷰를 만든다.
    pub(super) fn make_browser(
        &mut self,
        w: usize,
        t: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<Browser>> {
        let settings = self.settings_for(w).browser;
        let tab = self
            .workspaces
            .get_mut(w)
            .and_then(|ws| ws.tabs.get_mut(t))?;
        if tab.kind != TabKind::Browser {
            return None;
        }
        if let Some(browser) = &tab.browser {
            return Some(browser.clone());
        }
        match Browser::open(&settings, window, cx) {
            Ok(browser) => {
                cx.observe(&browser, |_, _, cx| cx.notify()).detach();
                cx.subscribe_in(
                    &browser,
                    window,
                    |this, _, key: &crate::browser::PageKey, window, cx| {
                        this.page_key(key, window, cx)
                    },
                )
                .detach();
                let opener = tab.id;
                cx.subscribe_in(
                    &browser,
                    window,
                    move |this, _, popup: &crate::browser::Popup, window, cx| {
                        this.open_popup(opener, popup.0.clone(), window, cx)
                    },
                )
                .detach();
                cx.subscribe(
                    &browser,
                    move |this, _, filled: &crate::browser::LoginFilled, cx| {
                        this.note_login_filled(
                            Some(opener),
                            &filled.origin,
                            filled.error.as_deref(),
                            cx,
                        )
                    },
                )
                .detach();
                tab.browser = Some(browser.clone());
                let start = settings.start_page.clone();
                if let Some(url) = tab.url.take().or(start) {
                    browser.update(cx, |b, cx| b.navigate(&url, window, cx));
                }
                Some(browser)
            }
            Err(error) => {
                // 다시 그릴 때마다 실패를 되풀이하지 않게 탭을 터미널로 바꾼다.
                tab.kind = TabKind::Shell;
                let id = tab.id;
                self.alert_at(
                    Some(crate::notify::Target::Tab(id)),
                    tr("app.alert.browser_failed"),
                    error.to_string(),
                    true,
                );
                None
            }
        }
    }

    /// 보는 탭의 웹뷰만 보이게 한다. 운영체제 뷰라 숨기지 않으면 다른 탭 위에 남는다.
    /// gpui로 띄운 메뉴·팔레트가 열려 있으면 웹뷰를 잠깐 숨긴다. 운영체제 뷰는 gpui보다 위에 그려져 덮어 버린다.
    /// 업데이트 카드는 오래 떠 있을 수 있어 페이지를 비우지 않는다(운영체제 알림이 따로 간다).
    fn show_active_browser(&mut self, cx: &mut Context<Self>) {
        let covered = self.strip_menu || self.menu.is_some() || self.palette.is_some();
        for (w, ws) in self.workspaces.iter().enumerate() {
            for (t, tab) in ws.tabs.iter().enumerate() {
                if let Some(browser) = &tab.browser {
                    let shown = self.is_shown(w, t) && !covered;
                    browser.update(cx, |b, cx| b.set_shown(shown, cx));
                }
            }
        }
    }

    /// 보이는 Git 그래프 탭의 커밋을 아직 안 읽었으면 뒤에서 읽는다.
    fn ensure_graph(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self
            .workspaces
            .get_mut(self.active_workspace)
            .and_then(|ws| ws.tabs.get_mut(self.active_tab))
        else {
            return;
        };
        if tab.kind != TabKind::Graph || tab.graph.is_some() {
            return;
        }
        tab.graph = Some(GraphState::Loading);
        let (id, dir, chosen) = (tab.id, tab.cwd.clone(), tab.repo.clone());
        cx.spawn(async move |this, cx| {
            let opened = cx
                .background_spawn(async move { graph::open(&dir, chosen) })
                .await;
            this.update(cx, |this, cx| {
                let tab = this
                    .workspaces
                    .iter_mut()
                    .flat_map(|ws| ws.tabs.iter_mut())
                    .find(|t| t.id == id);
                if let Some(tab) = tab {
                    let app = cx.entity().downgrade();
                    tab.graph = Some(match opened {
                        graph::Opened::Graph {
                            repo,
                            commits,
                            repos,
                        } => GraphState::Ready(cx.new(|cx| {
                            graph_view::GraphView::new(
                                Graph::new(commits),
                                repo,
                                id,
                                repos,
                                app,
                                cx,
                            )
                        })),
                        graph::Opened::Pick(repos) => GraphState::Pick(
                            cx.new(|cx| graph_view::RepoPicker::new(repos, id, app, cx)),
                        ),
                        graph::Opened::NoRepo => GraphState::NoRepo,
                        graph::Opened::Failed(error) => GraphState::Failed(error),
                    });
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// 지금 보이는(보는 탭이거나 나눈 옆 칸) 다 읽은 Git 그래프들.
    fn visible_graphs(&self) -> Vec<Entity<graph_view::GraphView>> {
        self.workspaces
            .iter()
            .enumerate()
            .flat_map(|(w, ws)| ws.tabs.iter().enumerate().map(move |(t, tab)| (w, t, tab)))
            .filter(|&(w, t, _)| self.is_shown(w, t))
            .filter_map(|(_, _, tab)| match &tab.graph {
                Some(GraphState::Ready(view)) => Some(view.clone()),
                _ => None,
            })
            .collect()
    }

    /// 지난번에 안 보이다 이번에 보이게 된 그래프(새로 연 탭, 고른 탭, 다시 보인 칸·워크스페이스)를 가져온다.
    /// 그리는 도중이라 다음 차례에 부른다.
    fn watch_graphs(&mut self, cx: &mut Context<Self>) {
        let shown = self.visible_graphs();
        let ids: Vec<EntityId> = shown.iter().map(|v| v.entity_id()).collect();
        let fresh: Vec<_> = shown
            .into_iter()
            .filter(|v| !self.shown_graphs.contains(&v.entity_id()))
            .collect();
        self.shown_graphs = ids;
        if !fresh.is_empty() {
            cx.defer(move |cx| {
                for view in fresh {
                    view.update(cx, |v, cx| v.auto_fetch(cx));
                }
            });
        }
    }

    /// 그래프 탭이 볼 저장소를 바꾸고 다시 읽는다. 고른 것은 세션에 남는다.
    pub(crate) fn choose_graph_repo(&mut self, tab: usize, repo: PathBuf, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab_mut(tab) {
            tab.repo = Some(repo);
            tab.graph = None;
            cx.notify();
        }
    }

    /// 저장소를 찾지 못한 그래프 탭에서 볼 폴더를 직접 고른다.
    fn pick_graph_folder(&mut self, tab: usize, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("app.graph.open_repo_prompt").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(repo) = paths.into_iter().next() else {
                return;
            };
            this.update(cx, |this, cx| this.choose_graph_repo(tab, repo, cx))
                .ok();
        })
        .detach();
    }

    fn on_terminal_event(
        &mut self,
        terminal: Entity<TerminalState>,
        event: &TerminalEvent,
        cx: &mut Context<Self>,
    ) {
        let found = self.workspaces.iter().enumerate().find_map(|(w, ws)| {
            ws.tabs
                .iter()
                .position(|t| t.terminal.as_ref() == Some(&terminal))
                .map(|t| (w, t))
        });
        let Some((workspace, index)) = found else {
            return;
        };
        match event {
            TerminalEvent::CwdChanged => {
                if let Some(cwd) = terminal.read(cx).cwd() {
                    self.workspaces[workspace].tabs[index].cwd = cwd.to_path_buf();
                }
            }
            TerminalEvent::Notification { title, body } => {
                let title = if title.is_empty() {
                    tr("app.terminal.notification")
                } else {
                    title.as_ref()
                };
                let place = self.workspaces[workspace].name.clone();
                let id = self.workspaces[workspace].tabs[index].id;
                self.terminal_notices.insert(id, std::time::Instant::now());
                self.alert_at(
                    Some(crate::notify::Target::Tab(id)),
                    format!("{title} · {place}"),
                    body.to_string(),
                    false,
                );
            }
            TerminalEvent::ForegroundChanged => {
                let tab = &mut self.workspaces[workspace].tabs[index];
                tab.busy = terminal.read(cx).needs_confirm_close();
                crate::lsp::install_progress(tab.id, tab.busy);
            }
            // 탭 이름이 프로그램이 정한 제목을 따른다.
            TerminalEvent::TitleChanged => {}
            TerminalEvent::Bell => self.ring_bell(self.workspaces[workspace].tabs[index].id, cx),
            TerminalEvent::Failed(error) => {
                let id = self.workspaces[workspace].tabs[index].id;
                self.alert_at(
                    Some(crate::notify::Target::Tab(id)),
                    tr("app.terminal.start_failed"),
                    error.to_string(),
                    true,
                );
            }
            TerminalEvent::Exited(status) => {
                if status.is_abnormal() {
                    let code = status
                        .code()
                        .map_or(tr("app.terminal.signal").into(), |c| c.to_string());
                    // 끝난 탭은 곧 닫히므로 그 워크스페이스로 간다.
                    self.alert_at(
                        Some(crate::notify::Target::Workspace(
                            self.workspaces[workspace].root.clone(),
                        )),
                        tr("app.terminal.abnormal_exit"),
                        tr_args(
                            "app.terminal.exit_code",
                            &[("name", &self.workspaces[workspace].name), ("code", &code)],
                        ),
                        true,
                    );
                }
                let previous = (self.active_workspace, self.active_tab);
                self.active_workspace = workspace;
                self.workspaces[workspace].tabs[index].busy = false;
                self.close_tab(index);
                if previous.0 != workspace {
                    self.active_workspace = previous.0;
                    self.active_tab = previous.1;
                }
            }
            _ => return,
        }
        cx.notify();
    }

    /// ⌘V를 먼저 받는다. 터미널 기본 붙여넣기에 맡길 때만 false.
    /// 줄마다 바로 실행될 수 있는 여러 줄 붙여넣기면 먼저 묻는다.
    /// 프로그램이 붙여넣기를 따로 받으면(bracketed paste) 실행되지 않으니 묻지 않는다.
    fn confirm_paste(
        &mut self,
        terminal: &Entity<TerminalState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(item) = cx.read_from_clipboard() else {
            return false;
        };
        let warn = self.settings.paste_warning && !terminal.read(cx).frame().modes.bracketed_paste;
        match paste_kind(&item, warn) {
            PasteKind::Text => false,
            PasteKind::Paths(paths) => {
                cx.stop_propagation();
                terminal.update(cx, |state, cx| state.paste_text(paths, cx));
                true
            }
            PasteKind::Image => {
                cx.stop_propagation();
                terminal.update(cx, |state, cx| state.send_text("\x16", cx));
                true
            }
            PasteKind::Ask(text, lines) => {
                cx.stop_propagation();
                let answer = window.prompt(
                    PromptLevel::Warning,
                    &tr_args("app.paste.confirm", &[("lines", &lines)]),
                    Some(tr("app.paste.detail")),
                    &[tr("common.paste"), tr("common.cancel")],
                    cx,
                );
                let terminal = terminal.clone();
                cx.spawn(async move |_, cx| {
                    if answer.await == Ok(0) {
                        terminal.update(cx, |state, cx| state.paste_text(text, cx));
                    }
                })
                .detach();
                true
            }
        }
    }

    /// 설정에 따라 소리를 내거나 탭을 잠깐 밝힌다.
    fn ring_bell(&mut self, tab: usize, cx: &mut Context<Self>) {
        match self.settings.bell {
            #[cfg(target_os = "macos")]
            "sound" => objc2_app_kit::NSBeep(),
            "flash" => {
                self.bell_flash = Some(tab);
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(150))
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.bell_flash = None;
                        cx.notify();
                    });
                })
                .detach();
            }
            _ => {}
        }
    }

    fn open_tab_here(&mut self, kind: TabKind, window: &mut Window, cx: &mut Context<Self>) {
        self.strip_menu = false;
        self.open_tab(self.active_workspace, kind);
        // 새 터미널은 다시 그릴 때 만들어지며 그때 포커스를 받는다.
        self.focus_active(window, cx);
        cx.notify();
    }

    /// 지금 워크스페이스 안에서 탭을 앞뒤로 옮긴다. 끝에서 반대쪽으로 돈다.
    fn step_tab(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.workspaces[self.active_workspace].tabs.len() as isize;
        if count == 0 {
            return;
        }
        let next = (self.active_tab as isize + step).rem_euclid(count) as usize;
        self.select_tab(self.active_workspace, next);
        self.focus_active(window, cx);
        cx.notify();
    }

    /// 단축키로 패널을 연다. 이미 열려 있어도 닫지 않고, 우측 패널이 닫혀 있으면 편다.
    fn jump_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if self.inspector_hidden {
            self.inspector_hidden = false;
            self.anim.sides[1].start(cx);
        }
        self.show_panel(panel);
        self.reload_agent_config(cx);
        self.reload_settings(cx);
        cx.notify();
    }

    /// 보는 탭으로 키 입력을 옮긴다. 터미널은 터미널, 브라우저는 주소 칸, 그 밖은 앱 루트.
    /// 숨은 탭의 요소가 포커스를 쥐고 있으면 단축키가 어디에도 닿지 않는다.
    fn focus_active(&self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self
            .workspaces
            .get(self.active_workspace)
            .and_then(|ws| ws.tabs.get(self.active_tab));
        let focus = match tab {
            Some(tab) if tab.terminal.is_some() => tab
                .terminal
                .as_ref()
                .map(|t| t.read(cx).focus_handle().clone()),
            Some(tab) if tab.browser.is_some() => {
                if let Some(browser) = &tab.browser {
                    browser.update(cx, |b, cx| b.focus_address(window, cx));
                }
                return;
            }
            Some(tab) if tab.editor.is_some() && !tab.markdown_view => {
                tab.editor.as_ref().map(|e| e.read(cx).focus_handle(cx))
            }
            _ => self.picker_focus(cx),
        }
        .unwrap_or_else(|| self.focus.clone());
        focus.focus(window, cx);
    }

    /// 화면 확인용(`COZZLE_TEST_INPUT` `menu-pick`): 열린 우클릭 메뉴에서 이름표가 같은 항목을 누른다.
    pub(crate) fn pick_menu(
        &mut self,
        label: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let run = self.menu.as_ref().and_then(|m| {
            m.entries.iter().find_map(|e| match e {
                menu::Entry::Item { label: l, run, .. } if l.as_ref() == label => Some(run.clone()),
                _ => None,
            })
        });
        let Some(run) = run else {
            return false;
        };
        self.close_menu(cx);
        run(self, window, cx);
        cx.notify();
        true
    }

    /// 화면 확인용(디버그 빌드의 `COZZLE_TEST_INPUT` `dump-graph`): 보는 탭의 상태와 열린 메뉴를 JSON으로.
    pub(crate) fn debug_state(&self, cx: &App) -> serde_json::Value {
        let mut state = self.debug_tab_state(cx);
        state["source_control"] = serde_json::json!(self.panel == Panel::SourceControl);
        state["commit_box"] = serde_json::json!(self.last_repo);
        state["menu"] = serde_json::json!(self.menu.as_ref().map(|m| {
            m.entries
                .iter()
                .map(|e| match e {
                    menu::Entry::Item { label, danger, .. } => {
                        serde_json::json!({ "label": label.as_ref(), "danger": danger })
                    }
                    menu::Entry::Separator => serde_json::json!("---"),
                })
                .collect::<Vec<_>>()
        }));
        state
    }

    /// 화면 확인용(`COZZLE_TEST_INPUT` `graph-click`): 보는 그래프 탭의 단추를 누른다.
    pub(crate) fn debug_graph_click(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let view = self
            .workspaces
            .get(self.active_workspace)
            .and_then(|ws| ws.tabs.get(self.active_tab))
            .and_then(|t| match &t.graph {
                Some(GraphState::Ready(view)) => Some(view.clone()),
                _ => None,
            });
        view.is_some_and(|v| v.update(cx, |v, cx| v.debug_click(id, window, cx)))
    }

    fn debug_tab_state(&self, cx: &App) -> serde_json::Value {
        let tab = self
            .workspaces
            .get(self.active_workspace)
            .and_then(|ws| ws.tabs.get(self.active_tab));
        match tab.and_then(|t| t.graph.as_ref()) {
            Some(GraphState::Ready(view)) => {
                serde_json::json!({ "tab": "graph", "graph": view.read(cx).debug_state(cx) })
            }
            Some(_) => serde_json::json!({ "tab": "graph", "graph": null }),
            None => serde_json::json!({
                "tab": tab.map(|t| t.title.clone()),
                "active_tab": self.active_tab,
                "tabs": self.workspaces.get(self.active_workspace).map(|ws| ws.tabs.len()),
            }),
        }
    }

    /// 보는 탭이 저장소 고르기 목록이면 그 목록. ↑↓ Enter가 파일 목록 대신 목록으로 가게 한다.
    fn picker_focus(&self, cx: &App) -> Option<FocusHandle> {
        let tab = self
            .workspaces
            .get(self.active_workspace)?
            .tabs
            .get(self.active_tab)?;
        match &tab.graph {
            Some(GraphState::Pick(picker)) => Some(picker.read(cx).focus_handle(cx)),
            _ => None,
        }
    }

    /// 보는 탭이 터미널이면 그 터미널에 `f`를 한다.
    fn with_terminal(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut TerminalState, &mut Context<TerminalState>),
    ) {
        let terminal = self
            .workspaces
            .get(self.active_workspace)
            .and_then(|ws| ws.tabs.get(self.active_tab))
            .and_then(|tab| tab.terminal.clone());
        if let Some(terminal) = terminal {
            terminal.update(cx, f);
        }
    }

    fn active_browser(&self) -> Option<Entity<Browser>> {
        self.workspaces
            .get(self.active_workspace)?
            .tabs
            .get(self.active_tab)?
            .browser
            .clone()
    }

    fn active_editor(&self) -> Option<Entity<EditorState>> {
        self.workspaces
            .get(self.active_workspace)?
            .tabs
            .get(self.active_tab)?
            .editor
            .clone()
    }

    fn active_cwd(&self) -> Option<&Path> {
        let ws = self.workspaces.get(self.active_workspace)?;
        Some(
            ws.tabs
                .get(self.active_tab)
                .map(|t| t.cwd.as_path())
                .unwrap_or(&ws.root),
        )
    }
}

impl Render for CozzleApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_settings();
        self.sync_split();
        self.settle_drag(cx);
        self.ensure_terminal(window, cx);
        self.ensure_graph(cx);
        self.watch_graphs(cx);
        self.prepare_source_control(window, cx);
        self.ensure_browser(window, cx);
        self.ensure_editor(window, cx);
        if let Some(then) = self.close_prompt.take() {
            cx.defer_in(window, move |this, window, cx| {
                this.show_close_prompt(then, window, cx)
            });
        }
        self.ensure_partner(window, cx);
        self.ensure_subagent_log(cx);
        self.show_active_browser(cx);
        self.update_awake(cx);
        if window.focused(cx).is_none() {
            self.picker_focus(cx)
                .unwrap_or_else(|| self.focus.clone())
                .focus(window, cx);
        }
        if let Some(browser) = self.active_browser() {
            let hints = self.show_hints;
            browser.update(cx, |b, cx| b.set_hints(hints, cx));
        }
        if self.anim.menu.as_ref().is_some_and(|m| m.done()) {
            self.anim.menu = None;
        }
        if self.anim.palette.as_ref().is_some_and(|p| p.done()) {
            self.anim.palette = None;
        }
        // 접고 펴는 동안만 다음 프레임을 부른다.
        if self.anim.sides.iter().any(|f| f.running())
            || self.anim.workspace.is_some_and(|(_, f)| f.running())
        {
            window.request_animation_frame();
        }
        let leaving_menu = self
            .anim
            .menu
            .as_ref()
            .map(|m| menu::render(&m.item, true, |_: &mut Self, _| {}, cx));
        let context_menu = self
            .menu
            .as_ref()
            .map(|m| menu::render(m, false, |this: &mut Self, cx| this.close_menu(cx), cx));
        let leaving_palette = self
            .anim
            .palette
            .as_ref()
            .map(|p| self.render_palette(&p.item, true, cx));
        let palette = self
            .palette
            .as_ref()
            .map(|p| self.render_palette(p, false, cx));
        div()
            .track_focus(&self.focus)
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, cx| {
                this.on_modifiers(event.modifiers, cx)
            }))
            // ⌥+숫자(워크스페이스 고르기)는 터미널이 메타 키나 ¡ 같은 글자로 먼저 가져가므로
            // 자식보다 먼저 받아 처리한다.
            .capture_key_down(cx.listener(|_, event: &KeyDownEvent, window, cx| {
                let k = &event.keystroke;
                let m = k.modifiers;
                if m.alt
                    && !m.platform
                    && !m.control
                    && !m.shift
                    && k.key.len() == 1
                    && k.key.chars().all(|c| c.is_ascii_digit())
                    && let Some(action) = shortcuts::find(&["alt"], &k.key)
                {
                    window.dispatch_action(action, cx);
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.palette.is_some() {
                    let count = this.palette_matches(cx).len().max(1);
                    let key = event.keystroke.key.as_str();
                    if key == "escape" {
                        this.close_palette(window, cx);
                        return;
                    }
                    if let Some(p) = &mut this.palette {
                        match key {
                            "down" => p.selected = (p.selected + 1) % count,
                            "up" => p.selected = (p.selected + count - 1) % count,
                            _ => return,
                        }
                    }
                    cx.notify();
                    return;
                }
                if event.keystroke.key != "escape" {
                    return;
                }
                if this.menu.is_some() {
                    this.close_menu(cx);
                    cx.notify();
                } else if this.renaming.take().is_some() || this.file_edit.take().is_some() {
                    this.focus_active(window, cx);
                    cx.notify();
                }
            }))
            .on_drag_move(cx.listener(Self::drag_side))
            .on_drag_move(cx.listener(Self::drag_ai_edits))
            .size_full()
            .flex()
            .flex_col()
            .map(|root| with_actions(root, cx))
            .bg(theme::background())
            .text_color(theme::text())
            .font_family(theme::UI_FONT)
            .text_size(px(theme::TEXT))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .children(self.side_slot(true, cx))
                    .child(self.render_main(cx))
                    .children(self.side_slot(false, cx)),
            )
            .children(self.render_permissions_intro(cx))
            .child(self.render_status_bar(cx))
            .children(leaving_menu)
            .children(context_menu)
            .children(leaving_palette)
            .children(palette)
            .child(self.updater.clone())
    }
}

impl CozzleApp {
    /// 처음 켤 때 한 번 보이는 권한 안내. 닫으면 설정에 적어 다시 띄우지 않는다.
    fn render_permissions_intro(&self, cx: &Context<Self>) -> Option<Div> {
        if !cfg!(target_os = "macos") || self.settings.permissions_intro_seen {
            return None;
        }
        Some(crate::permissions::intro(
            cx.listener(|this, _, _, cx| {
                this.settings_tab = SettingsTab::Permissions;
                this.jump_panel(Panel::Settings, cx);
                this.dismiss_permissions_intro(cx);
            }),
            cx.listener(|this, _, _, cx| this.dismiss_permissions_intro(cx)),
        ))
    }

    fn dismiss_permissions_intro(&mut self, cx: &mut Context<Self>) {
        // 사용자 전용 항목이라 워크스페이스 화면이어도 사용자 설정에 쓴다.
        self.write_settings(settings::Scope::User, cx, |s| {
            s.permissions_intro_seen = true
        });
        cx.notify();
    }

    /// `leaving`이면 이미 닫힌 팔레트가 흐려지는 모습이라 누름을 받지 않는다.
    fn render_palette(&self, palette: &Palette, leaving: bool, cx: &Context<Self>) -> AnyElement {
        let matches = Self::palette_rows(palette, cx);
        let selected = palette.selected.min(matches.len().saturating_sub(1));
        let card = div()
            .id(if leaving { "palette-out" } else { "palette" })
            .when(!leaving, |d| {
                d.occlude().on_mouse_down_out(
                    cx.listener(|this, _, window, cx| this.close_palette(window, cx)),
                )
            })
            .w(px(560.))
            .max_h(px(440.))
            .flex()
            .flex_col()
            .p(px(6.))
            .rounded(px(10.))
            .bg(theme::sidebar())
            .border_1()
            .border_color(theme::border())
            .shadow_lg()
            .child(Input::new(&palette.input))
            .child(
                div()
                    .id("palette-list")
                    .mt(px(6.))
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .when(matches.is_empty(), |d| {
                        d.child(note(tr("app.palette.empty")))
                    })
                    .children(matches.into_iter().enumerate().map(|(i, s)| {
                        let keys = s.keys();
                        div()
                            .id(("palette-row", i))
                            .h(px(30.))
                            .flex_shrink_0()
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .justify_between()
                            .rounded(px(6.))
                            .when(i == selected, |r| r.bg(theme::accent()))
                            .relative()
                            .child(crate::motion::hover_fill(theme::selection(), 6.))
                            .when(!leaving, |r| {
                                r.on_click(cx.listener(move |this, _, window, cx| {
                                    if let Some(p) = &mut this.palette {
                                        p.selected = i;
                                    }
                                    this.run_palette(window, cx);
                                }))
                            })
                            .child(s.label)
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme::text_secondary())
                                    .child(keys),
                            )
                    })),
            );
        let card = if leaving {
            crate::motion::fade_out(card, "palette-out").into_any_element()
        } else {
            crate::motion::drop_in(card, "palette-in").into_any_element()
        };
        deferred(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .justify_center()
                .pt(px(72.))
                .child(card),
        )
        .with_priority(2)
        .into_any_element()
    }
}

// ── 공통 조각 ────────────────────────────────────────────────

fn icon(name: &str, size: f32, color: Rgba) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(size))
        .flex_shrink_0()
        .text_color(color)
}

/// 사이드바 탭 줄 오른쪽의 Claude Code 상태. 입력 대기는 눈에 띄게, 작업 중은 숨 쉬는 점으로 조용히,
/// 보지 않는 사이 마쳤으면 체크로. 마우스를 올리면 무엇인지 적는다.
fn agent_state_badge(
    tab: usize,
    state: Option<&crate::agent_state::State>,
    done: bool,
) -> Option<AnyElement> {
    use crate::agent_state::State;
    let base = div()
        .id(("agent-state", tab))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .text_size(px(theme::TEXT_CAPTION));
    let badge = match state {
        Some(State::Waiting(what)) => {
            let tip = match what {
                Some(what) => tr_args("agent.state.waiting_tip_what", &[("what", what)]),
                None => tr("agent.state.waiting_tip").to_owned(),
            };
            base.text_color(theme::claude())
                .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone().into())).into())
                .child(div().size(px(6.)).rounded_full().bg(theme::claude()))
                .child(State::Waiting(None).label())
        }
        Some(State::Busy) => {
            // 일하는 동안 점이 숨 쉰다. "동작 줄이기"면 멈춘 채 그린다.
            let dot = div()
                .size(px(6.))
                .rounded_full()
                .bg(theme::text_muted())
                .with_animation(
                    ("agent-busy", tab),
                    Animation::new(crate::motion::PULSE)
                        .repeat()
                        .with_easing(crate::motion::ease_in_out),
                    |d, t| d.opacity(1. - 0.6 * (t * std::f32::consts::PI).sin()),
                );
            base.text_color(theme::text_muted())
                .tooltip(tip(tr("agent.state.busy_tip")))
                .child(dot)
                .child(State::Busy.label())
        }
        None if done => base
            .text_color(theme::added())
            .tooltip(tip(tr("agent.state.done_tip")))
            .child(icon("check", 11., theme::added()))
            .child(tr("agent.state.done")),
        None => return None,
    };
    Some(badge.into_any_element())
}

/// 사이드바 에이전트 탭 줄의 작업 폴더 브랜치. 좁으면 먼저 줄어든다.
fn tab_branch_badge(tab: usize, branch: &(String, bool)) -> impl IntoElement {
    let (name, detached) = branch;
    let text = if *detached {
        tr_args("app.tab.detached_tip", &[("sha", name)])
    } else {
        tr_args("app.tab.branch_tip", &[("branch", name)])
    };
    div()
        .id(("tab-branch", tab))
        .flex_shrink_1()
        .min_w(px(0.))
        .max_w(px(110.))
        .flex()
        .items_center()
        .gap(px(3.))
        .text_size(px(10.))
        .text_color(theme::text_muted())
        .tooltip(move |_, cx| cx.new(|_| Tip(text.clone().into())).into())
        .child(icon("git-branch", 10., theme::text_muted()))
        .child(div().min_w(px(0.)).truncate().child(name.clone()))
}

fn tab_icon(kind: TabKind) -> (&'static str, Rgba) {
    match kind {
        TabKind::Shell => ("square-terminal", theme::text_secondary()),
        TabKind::Browser => ("globe", theme::accent()),
        TabKind::Graph => ("git-graph", theme::graph()),
        TabKind::Editor => ("file-code", theme::text_secondary()),
        TabKind::Subagent => ("bot", theme::claude()),
    }
}

/// 모든 단축키 동작을 앱 루트에 건다. 단축키 표(`shortcuts`)와 짝이다.
fn with_actions(root: Div, cx: &Context<CozzleApp>) -> Div {
    type A = CozzleApp;
    root.on_action(cx.listener(|this: &mut A, _: &NewTerminal, window, cx| {
        this.open_tab_here(TabKind::Shell, window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &NewBrowser, window, cx| {
        this.open_tab_here(TabKind::Browser, window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &NewGraph, window, cx| {
        this.open_tab_here(TabKind::Graph, window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &CloseTab, window, cx| {
        this.close_tab(this.active_tab);
        this.focus_active(window, cx);
        cx.notify();
    }))
    .on_action(cx.listener(|this: &mut A, _: &DuplicateTab, window, cx| {
        if let Some(id) = this.active_tab_id() {
            this.duplicate_tab(id, window, cx);
            cx.notify();
        }
    }))
    .on_action(cx.listener(|this: &mut A, _: &RenameTab, window, cx| {
        if let Some(id) = this.active_tab_id() {
            this.start_rename(id, RenamePlace::Strip, window, cx);
        }
    }))
    .on_action(cx.listener(|this: &mut A, _: &NextTab, window, cx| this.step_tab(1, window, cx)))
    .on_action(
        cx.listener(|this: &mut A, _: &PreviousTab, window, cx| this.step_tab(-1, window, cx)),
    )
    .on_action(cx.listener(|this: &mut A, action: &SelectTab, window, cx| {
        let count = this.workspaces[this.active_workspace].tabs.len();
        if action.0 < count {
            this.select_tab(this.active_workspace, action.0);
            this.focus_active(window, cx);
            cx.notify();
        }
    }))
    .on_action(
        cx.listener(|this: &mut A, action: &SelectWorkspace, window, cx| {
            if action.0 < this.workspaces.len() {
                this.workspaces[action.0].open = true;
                let tab = if action.0 == this.active_workspace {
                    this.active_tab
                } else {
                    0
                };
                this.select_tab(action.0, tab);
                this.focus_active(window, cx);
                cx.notify();
            }
        }),
    )
    .on_action(
        cx.listener(|this: &mut A, action: &shortcuts::TerminalKeys, _, cx| {
            let terminal = this
                .workspaces
                .get(this.active_workspace)
                .and_then(|ws| ws.tabs.get(this.active_tab))
                .and_then(|tab| tab.terminal.clone());
            if let Some(terminal) = terminal {
                terminal.update(cx, |state, cx| state.send_text(action.0, cx));
            }
        }),
    )
    .on_action(cx.listener(|this: &mut A, _: &NewWorkspace, _, cx| this.add_workspace(cx)))
    .on_action(cx.listener(|this: &mut A, _: &shortcuts::Quit, _, cx| {
        if this.confirm_exit(CloseThen::Quit, cx) {
            cx.quit();
        }
    }))
    .on_action(
        cx.listener(|this: &mut A, _: &ToggleMarkdownView, window, cx| {
            let viewing = this
                .workspaces
                .get(this.active_workspace)
                .and_then(|ws| ws.tabs.get(this.active_tab))
                .is_some_and(|tab| tab.markdown_view);
            this.set_markdown_view(!viewing, window, cx);
        }),
    )
    .on_action(cx.listener(
        |this: &mut A, link: &code_editor::OpenMarkdownLink, window, cx| {
            this.open_markdown_link(link, window, cx)
        },
    ))
    .on_action(
        cx.listener(|this: &mut A, _: &code_editor::GoToLine, window, cx| {
            this.open_palette(window, cx);
            if let Some(palette) = &this.palette {
                palette
                    .input
                    .update(cx, |input, cx| input.set_value(":", window, cx));
            }
        }),
    )
    .on_action(cx.listener(
        |this: &mut A, line: &code_editor::GoToLineNumber, window, cx| {
            if let Some(editor) = this.active_editor() {
                code_editor::go_to_line(&editor, line.0, window, cx);
            }
        },
    ))
    .on_action(cx.listener(|this: &mut A, _: &CloseWorkspace, window, cx| {
        this.remove_workspace(this.active_workspace, cx);
        this.focus_active(window, cx);
    }))
    .on_action(cx.listener(|this: &mut A, _: &ToggleWorkspace, _, cx| {
        this.fold_workspace(this.active_workspace, cx);
        cx.notify();
    }))
    .on_action(cx.listener(|this: &mut A, _: &ToggleSidebar, _, cx| {
        this.sidebar_hidden = !this.sidebar_hidden;
        this.anim.sides[0].start(cx);
        cx.notify();
    }))
    .on_action(cx.listener(|this: &mut A, _: &ToggleInspector, _, cx| {
        this.inspector_hidden = !this.inspector_hidden;
        this.anim.sides[1].start(cx);
        cx.notify();
    }))
    .on_action(cx.listener(|this: &mut A, _: &ShowFiles, _, cx| this.jump_panel(Panel::Files, cx)))
    .on_action(
        cx.listener(|this: &mut A, _: &ShowSourceControl, window, cx| {
            this.jump_panel(Panel::SourceControl, cx);
            this.focus_commit = true;
            this.prepare_source_control(window, cx);
        }),
    )
    .on_action(cx.listener(|this: &mut A, _: &ShowSearch, window, cx| {
        this.jump_panel(Panel::Search, cx);
        let focus = this.search_input.read(cx).focus_handle(cx);
        focus.focus(window, cx);
    }))
    .on_action(cx.listener(|this: &mut A, _: &ShowAgent, _, cx| this.jump_panel(Panel::Agent, cx)))
    .on_action(cx.listener(|this: &mut A, _: &ShowNotifications, _, cx| {
        this.jump_panel(Panel::Notifications, cx)
    }))
    .on_action(
        cx.listener(|this: &mut A, _: &ShowSettings, _, cx| this.jump_panel(Panel::Settings, cx)),
    )
    .on_action(
        cx.listener(|this: &mut A, _: &crate::update::CheckForUpdates, _, cx| {
            this.updater.update(cx, |u, cx| u.check(true, cx))
        }),
    )
    .on_action(cx.listener(|this: &mut A, _: &ShowShortcuts, _, cx| {
        this.settings_tab = SettingsTab::Shortcuts;
        this.jump_panel(Panel::Settings, cx)
    }))
    // 메뉴 막대의 복사·붙여넣기·모두 선택. 입력 칸이 먼저 받고, 터미널에 포커스가 있으면 여기까지 올라온다.
    .on_action(
        cx.listener(|this: &mut A, _: &component::input::Copy, _, cx| {
            this.with_terminal(cx, |t, cx| t.copy(cx))
        }),
    )
    .on_action(
        cx.listener(|this: &mut A, _: &component::input::Paste, _, cx| {
            this.with_terminal(cx, |t, cx| t.paste(cx))
        }),
    )
    .on_action(
        cx.listener(|this: &mut A, _: &component::input::SelectAll, _, cx| {
            this.with_terminal(cx, |t, cx| t.select_all(cx))
        }),
    )
    .on_action(cx.listener(|this: &mut A, _: &ClearNotifications, _, cx| {
        this.alerts.clear();
        cx.notify();
    }))
    .on_action(
        cx.listener(|this: &mut A, _: &CommandPalette, window, cx| this.open_palette(window, cx)),
    )
    .on_action(cx.listener(|this: &mut A, _: &Commit, window, cx| {
        if let Some(repo) = this.target_repo(window, cx) {
            this.commit(repo, cx);
        }
    }))
    .on_action(cx.listener(|this: &mut A, _: &Push, window, cx| {
        if let Some(repo) = this.target_repo(window, cx) {
            this.push(repo, cx);
        }
    }))
    .on_action(cx.listener(|this: &mut A, _: &FocusAddress, window, cx| {
        if let Some(browser) = this.active_browser() {
            browser.update(cx, |b, cx| b.focus_address(window, cx));
        }
    }))
    .on_action(cx.listener(|this: &mut A, _: &Reload, _, cx| {
        if let Some(browser) = this.active_browser() {
            browser.read(cx).reload(cx);
        }
    }))
    .on_action(cx.listener(|this: &mut A, _: &GoBack, _, cx| {
        if let Some(browser) = this.active_browser() {
            browser.update(cx, |b, cx| b.back(cx));
        }
    }))
    .on_action(cx.listener(|this: &mut A, _: &GoForward, _, cx| {
        if let Some(browser) = this.active_browser() {
            browser.update(cx, |b, cx| b.forward(cx));
        }
    }))
    .on_action(cx.listener(|this: &mut A, _: &SaveFile, _, cx| this.save_file(cx)))
    .on_action(
        cx.listener(|this: &mut A, _: &FocusLeftPane, window, cx| this.focus_pane(0, window, cx)),
    )
    .on_action(
        cx.listener(|this: &mut A, _: &FocusRightPane, window, cx| this.focus_pane(1, window, cx)),
    )
    .on_action(cx.listener(|this: &mut A, _: &ToggleSplit, window, cx| {
        this.toggle_split();
        this.focus_active(window, cx);
        cx.notify();
    }))
    .on_action(cx.listener(|this: &mut A, _: &CycleDevice, _, cx| {
        if let Some(browser) = this.active_browser() {
            browser.update(cx, |b, cx| b.cycle_device(cx));
        }
    }))
}

/// 보조 키를 이만큼 누르고 있어야 단축키 이름표가 뜬다.
const HINT_DELAY: std::time::Duration = std::time::Duration::from_secs(3);

/// 마우스를 올리면 보이는 이름과 단축키.
struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(6.))
            .bg(theme::sidebar())
            .border_1()
            .border_color(theme::border())
            .text_size(px(12.))
            .text_color(theme::text())
            .font_family(theme::UI_FONT)
            .child(self.0.clone())
            .with_animation(
                "tip-in",
                crate::motion::fade_in(crate::motion::ENTER),
                |d, t| d.opacity(t),
            )
    }
}

/// 버튼 툴팁. 단축키 표에 있는 동작이면 키를 함께 적는다.
pub fn tip(label: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| {
        let text = match shortcuts::hint(label) {
            Some(keys) => format!("{label}   {keys}"),
            None => label.to_owned(),
        };
        cx.new(|_| Tip(text.into())).into()
    }
}

/// 버튼에 툴팁과 ⌘-누름 키 이름표를 붙인다.
fn keyed(button: Stateful<Div>, label: &'static str, held: Option<&'static str>) -> Stateful<Div> {
    button.relative().tooltip(tip(label)).children(
        held.and_then(|held| shortcuts::held_hint(label, held))
            .map(key_badge),
    )
}

/// ⌘를 누르고 있을 때 버튼 위에 뜨는 단축키 이름표.
fn key_badge(keys: String) -> Div {
    div()
        .whitespace_nowrap()
        .absolute()
        .top(px(1.))
        .right(px(1.))
        .px(px(4.))
        .rounded(px(4.))
        .bg(theme::accent())
        .text_color(theme::text())
        .text_size(px(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(keys)
}

/// 에이전트 패널 안의 작은 탭.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AgentTab {
    Config,
    Sessions,
}

impl AgentTab {
    const ALL: [AgentTab; 2] = [AgentTab::Config, AgentTab::Sessions];

    fn label(self) -> &'static str {
        match self {
            AgentTab::Config => tr("app.agent_tab.config"),
            AgentTab::Sessions => tr("app.agent_tab.sessions"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Agent,
    Terminal,
    Language,
    Browser,
    Shortcuts,
    Extensions,
    Permissions,
}

impl SettingsTab {
    const ALL: [SettingsTab; 7] = [
        SettingsTab::Agent,
        SettingsTab::Terminal,
        SettingsTab::Language,
        SettingsTab::Browser,
        SettingsTab::Shortcuts,
        SettingsTab::Extensions,
        SettingsTab::Permissions,
    ];

    fn label(self) -> &'static str {
        match self {
            SettingsTab::Agent => tr("app.settings_tab.agent"),
            SettingsTab::Terminal => tr("app.settings_tab.terminal"),
            SettingsTab::Language => tr("app.settings_tab.language_servers"),
            SettingsTab::Browser => tr("app.settings_tab.browser"),
            SettingsTab::Shortcuts => tr("app.settings_tab.shortcuts"),
            SettingsTab::Extensions => tr("app.settings_tab.extensions"),
            SettingsTab::Permissions => tr("app.settings_tab.permissions"),
        }
    }
}

/// 설정 종류를 고르는 밑줄 탭.
fn settings_tabs(current: SettingsTab, cx: &Context<CozzleApp>) -> Stateful<Div> {
    // 탭 일곱 개가 기본 패널 넓이에 들어가게 6으로 좁힌다. 더 좁으면 옆으로 밀어 본다.
    underline_tabs("settings-tabs").children(SettingsTab::ALL.into_iter().map(|tab| {
        underline_tab(tab.label(), tab == current).on_click(cx.listener(move |this, _, _, cx| {
            this.settings_tab = tab;
            cx.notify();
        }))
    }))
}

/// 밑줄 탭 줄. 설정 화면과 에이전트 패널이 같은 모양을 쓴다.
fn underline_tabs(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .gap(px(6.))
        .overflow_x_scroll()
        .px(px(10.))
        .mb(px(8.))
        .border_b_1()
        .border_color(theme::border())
        .text_size(px(theme::TEXT_SMALL))
}

/// 밑줄 탭 하나. 고른 탭은 강조색 밑줄과 굵은 글자.
fn underline_tab(label: &'static str, on: bool) -> Stateful<Div> {
    div()
        .id(label)
        .flex_shrink_0()
        .py(px(8.))
        .border_b_2()
        .border_color(if on {
            theme::accent()
        } else {
            rgba(0x00000000)
        })
        .text_color(if on {
            theme::text()
        } else {
            theme::text_muted()
        })
        .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
        .hover(|d| d.text_color(theme::text()))
        .child(label)
}

/// 설정 한 줄: 제목, 설명(비면 생략), 오른쪽 스위치.
pub(crate) fn toggle_row(
    id: &'static str,
    title: &'static str,
    detail: &'static str,
    on: bool,
    toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .min_h(px(theme::ROW_H))
        .px(px(10.))
        .py(px(6.))
        .flex()
        .items_center()
        .gap(px(12.))
        .rounded(px(theme::RADIUS_CONTROL))
        .relative()
        .child(crate::motion::hover_fill(
            theme::row_hover(),
            theme::RADIUS_CONTROL,
        ))
        .on_click(toggle)
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(title)
                .when(!detail.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(theme::TEXT_CAPTION))
                            .text_color(theme::text_muted())
                            .child(detail),
                    )
                }),
        )
        .child(crate::motion::switch(on))
}

/// 설정 한 줄: 제목과 오른쪽 값. 누르면 고르는 메뉴를 연다.
/// `note`는 새로 여는 터미널부터 적용되는 것처럼 꼭 알아야 할 짧은 말.
fn choice_row(
    id: &'static str,
    title: &'static str,
    note: Option<&'static str>,
    value: impl Into<SharedString>,
    cx: &Context<CozzleApp>,
    entries: impl Fn(&mut CozzleApp, &mut Context<CozzleApp>) -> Vec<menu::Entry<CozzleApp>> + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(theme::ROW_H))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(theme::RADIUS_CONTROL))
        .relative()
        .child(crate::motion::hover_fill(
            theme::row_hover(),
            theme::RADIUS_CONTROL,
        ))
        .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
            let list = entries(this, cx);
            this.open_menu(event.position(), list, cx);
        }))
        .child(title)
        .children(note.map(|note| {
            div()
                .text_size(px(theme::TEXT_CAPTION))
                .text_color(theme::text_muted())
                .child(note)
        }))
        .child(div().flex_1())
        .child(
            div()
                .h(px(theme::CONTROL_H))
                .pl(px(8.))
                .pr(px(4.))
                .flex()
                .items_center()
                .gap(px(4.))
                .rounded(px(theme::RADIUS_CONTROL))
                .bg(theme::control())
                .text_size(px(theme::TEXT_SMALL))
                .child(div().max_w(px(150.)).truncate().child(value.into()))
                .child(icon("chevrons-up-down", 12., theme::text_secondary())),
        )
}

/// 목록에서 하나를 고르는 설정 줄. `row`는 (id, 제목, 짧은 말).
fn choices_row(
    row: (&'static str, &'static str, Option<&'static str>),
    choices: settings::Choices,
    current: &'static str,
    cx: &Context<CozzleApp>,
    set: fn(&mut Settings, &'static str),
) -> Stateful<Div> {
    let (id, title, note) = row;
    let value = settings::label(choices, current);
    choice_row(id, title, note, value, cx, move |_, _| {
        choices
            .iter()
            .map(|&(key, label)| check_item(tr(label), key == current, move |s| set(s, key)))
            .collect()
    })
}

/// 화면 언어 줄. 언어 이름은 그 언어로 쓴 그대로 보인다("시스템 설정 따르기"만 번역).
/// 제목에 늘 "Language"를 붙여, 모르는 언어로 바꿔도 다시 찾을 수 있게 한다.
fn language_row(current: &'static str, cx: &Context<CozzleApp>) -> Stateful<Div> {
    let name = |key: &'static str, label: &'static str| {
        if key == "system" { tr(label) } else { label }
    };
    let value = settings::LANGUAGES
        .iter()
        .find(|(key, _)| *key == current)
        .map_or(tr("settings.language.system"), |&(key, label)| {
            name(key, label)
        });
    choice_row(
        "language",
        tr("settings.language"),
        None,
        value,
        cx,
        move |_, _| {
            settings::LANGUAGES
                .iter()
                .map(|&(key, label)| {
                    check_item(name(key, label), key == current, move |s| s.language = key)
                })
                .collect()
        },
    )
}

/// 고르는 메뉴의 항목. 지금 값에는 체크를 붙인다.
fn check_item(
    label: impl Into<SharedString>,
    on: bool,
    change: impl Fn(&mut Settings) + 'static,
) -> menu::Entry<CozzleApp> {
    let label = label.into();
    let mark = if on { "✓" } else { "  " };
    item(
        format!("{mark}  {label}"),
        move |this: &mut CozzleApp, _, cx| this.change_settings(cx, &change),
    )
}

/// 설정 한 줄: 제목과 −·+ 단추 사이의 값.
fn stepper_row(
    id: &'static str,
    title: &'static str,
    value: String,
    cx: &Context<CozzleApp>,
    step: fn(&mut CozzleApp, f32, &mut Context<CozzleApp>),
) -> Div {
    let button = |part: usize, label: &'static str, delta: f32| {
        div()
            .id((id, part))
            .size(px(theme::CONTROL_H))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme::RADIUS_CONTROL))
            .bg(theme::control())
            .font_weight(FontWeight::MEDIUM)
            .hover(|s| s.bg(theme::control_hover()))
            .on_click(cx.listener(move |this, _, _, cx| step(this, delta, cx)))
            .child(label)
    };
    div()
        .h(px(theme::ROW_H))
        .px(px(10.))
        .flex()
        .items_center()
        .justify_between()
        .child(title)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(button(0, "−", -1.))
                .child(
                    div()
                        .w(px(36.))
                        .flex()
                        .justify_center()
                        .font_family(theme::mono_font())
                        .child(value),
                )
                .child(button(1, "+", 1.)),
        )
}

/// 설치된 고정폭 글꼴. 처음 고를 때 한 번 찾는다.
fn mono_fonts(cx: &App) -> &'static [String] {
    static FONTS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    FONTS.get_or_init(|| {
        let text = cx.text_system();
        let width = |id, ch| text.advance(id, px(16.), ch).map(|a| a.width).ok();
        text.all_font_names()
            .into_iter()
            // 점으로 시작하는 이름은 운영체제가 숨긴 글꼴이다.
            .filter(|name| !name.starts_with('.'))
            .filter(|name| {
                let id = text.resolve_font(&font(name.clone()));
                match (width(id, 'i'), width(id, 'M')) {
                    (Some(i), Some(m)) => i > px(0.) && (i - m).abs() < px(0.01),
                    _ => false,
                }
            })
            .collect()
    })
}

/// `/etc/shells`에 적힌 셸.
fn system_shells() -> Vec<String> {
    std::fs::read_to_string("/etc/shells")
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with('/'))
        .map(str::to_owned)
        .collect()
}

/// 경로 복사·상대 경로 복사·파일 관리자에서 보기. 메뉴 끝에 붙인다.
fn path_entries(
    path: PathBuf,
    root: Option<PathBuf>,
    copy_label: &'static str,
) -> Vec<menu::Entry<CozzleApp>> {
    let mut entries = vec![separator()];
    let full = path.to_string_lossy().into_owned();
    entries.push(item(copy_label, move |_: &mut CozzleApp, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(full.clone()))
    }));
    if let Some(relative) = root.and_then(|r| {
        path.strip_prefix(r)
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
    }) {
        entries.push(item(
            tr("app.menu.copy_relative_path"),
            move |_: &mut CozzleApp, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(relative.clone()))
            },
        ));
    }
    entries.push(item(
        menu::reveal_label(),
        move |_: &mut CozzleApp, _, cx| cx.reveal_path(&path),
    ));
    entries
}

fn copy_entry_owned(label: String, text: String) -> menu::Entry<CozzleApp> {
    item(label, move |_: &mut CozzleApp, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
    })
}

fn copy_entry(label: &'static str, text: String) -> menu::Entry<CozzleApp> {
    item(label, move |_: &mut CozzleApp, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
    })
}

/// 탭 종류를 여는 단축키.
fn kind_hint(kind: TabKind) -> Option<String> {
    shortcuts::hint(match kind {
        TabKind::Shell => tr("shortcuts.new_terminal_tab"),
        TabKind::Browser => tr("shortcuts.new_browser_tab"),
        TabKind::Graph => tr("shortcuts.new_graph_tab"),
        TabKind::Editor | TabKind::Subagent => return None,
    })
}

/// 사용자가 붙인 이름, 없으면 편집 탭의 파일 이름.
/// 확인한 뒤 할 닫기.
pub(super) enum CloseThen {
    Tabs { workspace: usize, ids: Vec<usize> },
    Workspace(usize),
    Quit,
    Window,
}

/// 닫을 탭 (번호, 저장 안 함, 프로그램이 돎) 중 확인할 탭: (저장 안 한 탭, 프로그램이 도는 탭).
/// 둘 다 비면 묻지 않고 바로 닫는다. 프로그램 확인은 설정으로 끌 수 있다.
fn split_confirm(tabs: &[(usize, bool, bool)], confirm_busy: bool) -> (Vec<usize>, Vec<usize>) {
    let dirty = tabs.iter().filter(|t| t.1).map(|t| t.0).collect();
    let busy = tabs
        .iter()
        .filter(|t| confirm_busy && t.2 && !t.1)
        .map(|t| t.0)
        .collect();
    (dirty, busy)
}

/// 워크스페이스 닫기 확인 창의 설명: 탭 수와, 있으면 도는 프로그램 수.
fn workspace_close_detail(tabs: usize, running: usize) -> String {
    let mut detail = tr_args("app.workspace.close_tabs", &[("n", &tabs)]);
    if running > 0 {
        detail.push(' ');
        detail.push_str(&tr_args("app.workspace.close_running", &[("n", &running)]));
    }
    detail
}

fn tab_name(tab: &crate::workspace::Tab) -> Option<String> {
    tab.title.clone().or_else(|| {
        tab.file
            .as_ref()
            .and_then(|f| f.file_name())
            .map(|n| n.to_string_lossy().into_owned())
    })
}

/// 탭 아이콘. 브라우저는 페이지 파비콘, 터미널은 앞에서 도는 프로그램, 없으면 종류 아이콘.
fn tab_visual(tab: &crate::workspace::Tab, size: f32, cx: &App) -> AnyElement {
    if let Some(favicon) = tab.browser.as_ref().and_then(|b| b.read(cx).favicon(cx)) {
        return img(favicon)
            .size(px(size))
            .flex_shrink_0()
            .into_any_element();
    }
    let program = tab.terminal.as_ref().and_then(|t| {
        let process = t.read(cx).foreground().filter(|p| !p.is_shell())?;
        // 로그인 셸은 argv[0]가 `-zsh`다.
        let argv0 = process.argv().first().map(|a| a.trim_start_matches('-'));
        // 셸이 아닌 이름을 쓴다. `node`로 도는 `claude`처럼 argv[0]가 더 정확할 때가 있다.
        [argv0, Some(process.name())]
            .into_iter()
            .flatten()
            .find_map(crate::icons::program)
    });
    if let Some((name, color)) = program {
        return icon(name, size, rgb(color)).into_any_element();
    }
    let (name, tint) = tab_icon(tab.kind);
    icon(name, size, tint).into_any_element()
}

/// 탭 이름. 저장하지 않은 편집 탭은 앞에 점을 붙인다.
fn tab_label(tab: &crate::workspace::Tab, cx: &App) -> SharedString {
    let name = tab_name(tab)
        .map(SharedString::from)
        .unwrap_or_else(|| auto_label(tab, cx));
    if tab.dirty {
        format!("● {name}").into()
    } else {
        name
    }
}

/// 사용자가 이름을 붙이지 않은 탭의 이름. 브라우저는 페이지 제목, 터미널은 앞에서 도는 프로그램
/// (표에 있는 이름 > 프로그램이 OSC로 정한 제목 > 실행 파일 이름), 없으면 종류.
/// 앞 프로세스는 엔진이 출력 뒤 자기 스레드에서 읽어 두니 여기서는 읽기만 한다.
fn auto_label(tab: &crate::workspace::Tab, cx: &App) -> SharedString {
    if let Some(title) = tab.browser.as_ref().and_then(|b| b.read(cx).title()) {
        return title.to_owned().into();
    }
    if let Some(state) = tab.terminal.as_ref().map(|t| t.read(cx)) {
        let program = state
            .foreground()
            .filter(|p| !p.is_shell())
            .and_then(|p| crate::workspace::program_title(p.name(), p.argv()));
        let osc = crate::workspace::osc_title(state.title());
        match (program, osc) {
            (Some((name, true)), _) => return name.into(),
            (_, Some(osc)) => return osc.to_owned().into(),
            (Some((name, false)), None) => return name.into(),
            (None, None) => {}
        }
    }
    // 하위 저장소가 여럿인 폴더의 그래프는 보고 있는 저장소 이름을 붙인다.
    if let Some(crate::graph::GraphState::Ready(view)) = &tab.graph
        && let Some(repo) = view.read(cx).repo_name()
    {
        return format!("{} · {repo}", tab.kind.label()).into();
    }
    tab.kind.label().into()
}

fn icon_button(id: impl Into<ElementId>, name: &str) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .rounded(px(6.))
        .relative()
        .child(crate::motion::hover_fill(theme::selection(), 6.))
        .child(icon(name, 16., theme::text_secondary()))
}

fn section_label(text: &'static str) -> Div {
    div()
        .px(px(10.))
        .pt(px(8.))
        .pb(px(4.))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::text_muted())
        .child(text)
}

/// 설정 묶음: 둥근 카드에 줄을 담는다. 줄 사이에 선을 긋지 않고 간격으로 가른다.
pub(crate) fn group() -> Div {
    div()
        .mx(px(8.))
        .mb(px(8.))
        .p(px(2.))
        .flex()
        .flex_col()
        .rounded(px(theme::RADIUS_GROUP))
        .bg(theme::group())
}

/// 묶음 카드 위의 제목. 카드 안 글자와 왼쪽 끝을 맞춘다.
pub(crate) fn group_label(text: &'static str) -> Div {
    section_label(text).px(px(20.))
}

fn note(text: &'static str) -> Div {
    div()
        .px(px(10.))
        .py(px(6.))
        .text_size(px(12.))
        .text_color(theme::text_muted())
        .child(text)
}

/// 경로 끝 폴더 이름. 알림에 어느 저장소인지 적을 때 쓴다.
fn repo_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// 커밋·검색 결과 한 줄. 실패면 붉게.
fn status_line(text: String, failed: bool) -> Div {
    div()
        .text_size(px(12.))
        .text_color(if failed {
            theme::deleted()
        } else {
            theme::text_secondary()
        })
        .child(text)
}

/// 창을 끌어 옮길 수 있는 빈 공간. 두 번 누르면 시스템 설정(확대/최소화)대로 창을 바꾼다.
fn drag_area() -> Div {
    div()
        .flex_1()
        .h_full()
        .on_mouse_down(MouseButton::Left, |event: &MouseDownEvent, window, _| {
            if event.click_count == 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        })
}

/// 파일 목록의 Git 상태: (이름 끝에 붙이는 글자, 이름·글자 색, 도움말 풍선의 번역 키).
/// 흔히 쓰는 편집기 표기를 따른다. 수정 노랑, 추가·새 파일·이름 바꿈 초록, 삭제·충돌 빨강, 무시 흐리게.
fn status_mark(code: char) -> (&'static str, Rgba, &'static str) {
    match code {
        'A' => ("A", theme::added(), "files.status.added"),
        'U' => ("U", theme::added(), "files.status.untracked"),
        'R' => ("R", theme::added(), "files.status.renamed"),
        'D' => ("D", theme::deleted(), "files.status.deleted"),
        'C' => ("C", theme::deleted(), "files.status.conflict"),
        'I' => ("I", theme::text_muted(), "files.status.ignored"),
        _ => ("M", theme::modified(), "files.status.modified"),
    }
}

/// 폴더 점의 도움말 풍선. 폴더 자신이 새 폴더면 그 뜻, 아니면 안에 바뀐 것이 있다는 뜻.
fn folder_dot_tip(own: Option<char>) -> &'static str {
    match own {
        Some(code) => status_mark(code).2,
        None => "files.status.contains",
    }
}

fn display_path(path: &Path) -> String {
    let full = path.to_string_lossy().into_owned();
    match std::env::var("HOME") {
        Ok(home) if full.starts_with(&home) => format!("~{}", &full[home.len()..]),
        _ => full,
    }
}

// ── 사이드바 넓이와 접기 ─────────────────────────────────────

impl CozzleApp {
    /// 가장자리를 끄는 동안 넓이를 따라 바꾼다. 창 전체에 걸려 있어 포인터가 어디 있든 받는다.
    fn drag_side(
        &mut self,
        event: &DragMoveEvent<SideResize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let left = event.drag(cx).left;
        let total = f32::from(event.bounds.size.width);
        let x = f32::from(event.event.position.x - event.bounds.origin.x);
        let other = |hidden: bool, width: f32| if hidden { 0. } else { width };
        let (raw, room) = if left {
            let other = other(self.inspector_hidden, self.inspector_width);
            (x, total - other - CENTER_MIN)
        } else {
            let other = other(self.sidebar_hidden, self.sidebar_width);
            (total - x, total - other - CENTER_MIN)
        };
        let min = if left { SIDE_MIN } else { INSPECTOR_MIN };
        let width = side_width(raw, min, room);
        let (hidden, current) = if left {
            (&mut self.sidebar_hidden, &mut self.sidebar_width)
        } else {
            (&mut self.inspector_hidden, &mut self.inspector_width)
        };
        *hidden = width.is_none();
        if let Some(width) = width {
            *current = width;
        }
        cx.notify();
    }

    /// 사이드바 가장자리의 끌기 손잡이. 올리면 얇은 강조선이 보이고, 두 번 누르면 기본 넓이로.
    fn resize_handle(&self, left: bool, cx: &Context<Self>) -> Stateful<Div> {
        let group = if left {
            "sidebar-resize"
        } else {
            "inspector-resize"
        };
        div()
            .id(group)
            .group(group)
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(HANDLE_WIDTH))
            .map(|d| if left { d.right_0() } else { d.left_0() })
            .flex()
            .when(left, |d| d.justify_end())
            .cursor_col_resize()
            .child(
                div()
                    .w(px(2.))
                    .h_full()
                    .group_hover(group, |s| s.bg(theme::accent())),
            )
            .on_drag(SideResize { left }, |_, _, _, cx| cx.new(|_| NoPreview))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    if left {
                        this.sidebar_width = SIDEBAR_WIDTH;
                    } else {
                        this.inspector_width = INSPECTOR_WIDTH;
                    }
                    cx.notify();
                }
            }))
    }

    /// 사이드바를 접고 펴는 아이콘 버튼.
    fn side_toggle(&self, left: bool) -> Stateful<Div> {
        let (id, name, label) = if left {
            (
                "toggle-sidebar",
                "panel-left",
                tr("shortcuts.toggle_sidebar"),
            )
        } else {
            (
                "toggle-inspector",
                "panel-right",
                tr("shortcuts.toggle_inspector"),
            )
        };
        keyed(icon_button(id, name), label, self.show_hints).on_click(move |_, window, cx| {
            if left {
                window.dispatch_action(Box::new(ToggleSidebar), cx);
            } else {
                window.dispatch_action(Box::new(ToggleInspector), cx);
            }
        })
    }

    /// 좌·우 사이드바 자리. 접고 펴는 동안은 넓이만 줄고 늘며, 내용은 제 넓이 그대로 밀려난다.
    fn side_slot(&self, left: bool, cx: &Context<Self>) -> Option<AnyElement> {
        let (hidden, width, fold) = if left {
            (self.sidebar_hidden, self.sidebar_width, self.anim.sides[0])
        } else {
            (
                self.inspector_hidden,
                self.inspector_width,
                self.anim.sides[1],
            )
        };
        let amount = fold.amount(!hidden);
        if amount <= 0. {
            return None;
        }
        let side = if left {
            self.render_sidebar(cx).into_any_element()
        } else {
            self.render_inspector(cx).into_any_element()
        };
        if amount >= 1. {
            return Some(side);
        }
        Some(
            div()
                .w(px(width * amount))
                .flex_shrink_0()
                .flex()
                .overflow_hidden()
                .when(left, |d| d.justify_end())
                .child(side)
                .into_any_element(),
        )
    }

    /// 워크스페이스의 탭 목록을 접거나 편다.
    fn fold_workspace(&mut self, index: usize, cx: &App) {
        let Some(ws) = self.workspaces.get_mut(index) else {
            return;
        };
        ws.open = !ws.open;
        let mut fold = match self.anim.workspace {
            Some((i, fold)) if i == index => fold,
            _ => crate::motion::Fold::default(),
        };
        fold.start(cx);
        self.anim.workspace = Some((index, fold));
    }
}

// ── 좌측: 워크스페이스와 탭 목록 ─────────────────────────────

impl CozzleApp {
    fn render_sidebar(&self, cx: &Context<Self>) -> impl IntoElement {
        let inset = if cfg!(target_os = "macos") {
            TRAFFIC_LIGHT_INSET
        } else {
            14.
        };
        let mut workspaces = Vec::with_capacity(self.workspaces.len());
        for (index, ws) in self.workspaces.iter().enumerate() {
            workspaces.push(self.render_workspace(index, ws, cx));
        }
        div()
            .w(px(self.sidebar_width))
            .flex_shrink_0()
            .relative()
            .flex()
            .flex_col()
            .bg(theme::sidebar())
            .border_r_1()
            .border_color(theme::border())
            .child(
                div()
                    .h(px(BAR_HEIGHT))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .pl(px(inset))
                    .pr(px(8.))
                    // 앱 이름도 끌어 옮기기·두 번 눌러 확대가 되는 제목 줄의 일부다.
                    .child(
                        drag_area()
                            .flex()
                            .items_center()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child("cozzle")),
                    )
                    .child(
                        keyed(
                            icon_button("add-workspace", "plus"),
                            tr("shortcuts.new_workspace"),
                            self.show_hints,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.add_workspace(cx))),
                    )
                    .child(self.side_toggle(true)),
            )
            .child(
                div()
                    .id("workspace-list")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .px(px(8.))
                    .pb(px(8.))
                    .children(workspaces),
            )
            .child(self.resize_handle(true, cx))
    }

    fn render_workspace(
        &self,
        index: usize,
        ws: &Workspace,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let header = div()
            .id(("workspace", index))
            .relative()
            .when(self.show_hints.is_some() && index < 10, |h| {
                h.children(self.held_badge(&tr_args(
                    "shortcuts.select_workspace",
                    &[("n", &(index + 1))],
                )))
            })
            .h(px(ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(4.))
            .rounded(px(6.))
            .relative()
            .child(crate::motion::hover_fill(theme::selection(), 6.))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fold_workspace(index, cx);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let entries = this.workspace_menu(index);
                    this.open_menu(event.position, entries, cx);
                }),
            )
            .child(icon(
                if ws.open {
                    "chevron-down"
                } else {
                    "chevron-right"
                },
                12.,
                theme::text_muted(),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(ws.name.clone()),
            )
            // 하나 남은 워크스페이스는 닫지 않는다(`remove_workspace`).
            .when(self.workspaces.len() > 1, |h| {
                let group = SharedString::from(format!("workspace-header-{index}"));
                h.group(group.clone()).child(
                    div()
                        .id(("close-workspace", index))
                        .flex_none()
                        .size(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.))
                        .tooltip(tip(tr("app.workspace.close")))
                        .invisible()
                        .group_hover(group, |s| s.visible())
                        .hover(|s| s.bg(theme::selection()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.ask_remove_workspace(index, window, cx);
                        }))
                        .child(icon("x", 10., theme::text_muted())),
                )
            });

        // 접고 펴는 동안은 높이를 줄이고 늘린다. 줄 수로 펼친 높이를 어림한다.
        let fold = self
            .anim
            .workspace
            .filter(|&(i, fold)| i == index && fold.running())
            .map(|(_, fold)| fold.amount(ws.open));
        div()
            .flex()
            .flex_col()
            .gap(px(1.))
            .when_some(fold, |d, amount| {
                let mut rows = (ws.tabs.len() + 1) as f32 * (ROW_HEIGHT + 1.);
                if self.new_tab_menu == Some(index) {
                    rows += TabKind::ALL.len() as f32 * (ROW_HEIGHT + 1.);
                }
                for tab in &ws.tabs {
                    rows += self.subagent_rows(index, tab.id, cx).len() as f32 * (ROW_HEIGHT + 1.);
                }
                d.max_h(px(ROW_HEIGHT + rows * amount)).overflow_hidden()
            })
            .child(header)
            .when(ws.open || fold.is_some(), |list| {
                let ids: Vec<usize> = ws.tabs.iter().map(|t| t.id).collect();
                let blocks: Vec<(usize, Div)> = ws
                    .tabs
                    .iter()
                    .enumerate()
                    .map(|(tab_index, tab)| {
                        let current =
                            index == self.active_workspace && tab_index == self.active_tab;
                        let visual = tab_visual(tab, 14., cx);
                        let tab_id = tab.id;
                        let label = tab_label(tab, cx);
                        let renaming = self.renaming == Some((tab_id, RenamePlace::Sidebar));
                        let row_group = SharedString::from(format!("sidebar-tab-{tab_id}"));
                        let row = div()
                            .id(("sidebar-tab", tab_id))
                            .h(px(ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .pl(px(20.))
                            .pr(px(6.))
                            .rounded(px(6.))
                            .when(current, |row| row.bg(theme::selection()))
                            .when(!current, |row| row.hover(|s| s.bg(rgba(0xFFFFFF0F))))
                            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                                this.select_tab(index, tab_index);
                                if event.click_count() >= 2 {
                                    if !this.pin_tab(tab_id) {
                                        this.start_rename(tab_id, RenamePlace::Sidebar, window, cx);
                                    }
                                } else {
                                    this.focus_active(window, cx);
                                }
                                cx.notify();
                            }))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    let entries =
                                        this.tab_menu(index, tab_index, RenamePlace::Sidebar, cx);
                                    this.open_menu(event.position, entries, cx);
                                }),
                            )
                            .on_drag(
                                DraggedTab {
                                    id: tab_id,
                                    workspace: index,
                                    index: tab_index,
                                    pane: self.pane_of(index, tab_index).unwrap_or(0),
                                    place: RenamePlace::Sidebar,
                                    label: label.clone(),
                                },
                                {
                                    let motion = self.motion.preview_source();
                                    move |tab, grab, _, cx| {
                                        motion.preview(tab.label.clone(), grab, cx)
                                    }
                                },
                            )
                            .relative()
                            .when(
                                self.show_hints.is_some()
                                    && index == self.active_workspace
                                    && tab_index < 10,
                                |row| {
                                    row.children(self.held_badge(&tr_args(
                                        "shortcuts.select_tab",
                                        &[("n", &(tab_index + 1))],
                                    )))
                                },
                            )
                            .child(visual)
                            .child(if renaming {
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .child(Input::new(&self.rename_input))
                                    .into_any_element()
                            } else {
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .when(tab.preview, |d| {
                                        d.italic().text_color(theme::text_muted())
                                    })
                                    .child(label)
                                    .into_any_element()
                            })
                            // 나눠 보는 워크스페이스면 탭이 든 칸을 작게 적는다.
                            .children(self.pane_of(index, tab_index).zip(self.split.as_ref()).map(
                                |(pane, split)| {
                                    div()
                                        .flex_shrink_0()
                                        .text_size(px(10.))
                                        .text_color(theme::text_muted())
                                        .child(split::pane_name(split.down, pane))
                                },
                            ))
                            .children(
                                self.tab_branches
                                    .get(&tab_id)
                                    .map(|b| tab_branch_badge(tab_id, b)),
                            )
                            .children(agent_state_badge(
                                tab_id,
                                self.agent_states.get(&tab_id).map(|t| &t.state),
                                self.agent_done.contains(&tab_id) && !current,
                            ))
                            // 닫기 단추는 마우스를 올린 줄과 보는 줄에만 보인다. 자리는 늘 잡아 두어 줄이 흔들리지 않는다.
                            .group(row_group.clone())
                            .child(
                                div()
                                    .id(("sidebar-close-tab", tab_id))
                                    .flex_none()
                                    .size(px(18.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(5.))
                                    .tooltip(tip(tr("common.close_tab")))
                                    .when(!current, |d| {
                                        d.invisible().group_hover(row_group, |s| s.visible())
                                    })
                                    .hover(|s| s.bg(theme::selection()))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        // 도는 프로그램·저장 안 한 글이 있으면 닫기 확인을 거친다.
                                        this.close_tabs(index, |_, id| id == tab_id);
                                        this.focus_active(window, cx);
                                        cx.notify();
                                    }))
                                    .child(icon("x", 10., theme::text_muted())),
                            );
                        let subs = self.subagent_rows(index, tab_id, cx);
                        let block = div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .relative()
                            .child(row)
                            .children(subs);
                        (tab_index, block)
                    })
                    .collect();
                let sizes = self.sidebar_sizes(index, cx);
                let offsets = self
                    .motion
                    .offsets(RenamePlace::Sidebar, index, &ids, &sizes);
                let partner = self.split_partner();
                list.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .relative()
                        .on_drag_move(cx.listener(
                            move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                                let sizes = this.sidebar_sizes(index, cx);
                                let list = tab_motion::List {
                                    place: RenamePlace::Sidebar,
                                    pane: 0,
                                    workspace: index,
                                    start: 0,
                                };
                                this.drag_list(list, &sizes, 1., event, cx)
                            },
                        ))
                        .on_drop(cx.listener(|this, dragged: &DraggedTab, _, cx| {
                            this.drop_on_list(RenamePlace::Sidebar, 0, dragged, cx)
                        }))
                        .children(blocks.into_iter().map(|(tab_index, block)| {
                            let lifted = self.motion.lifted(RenamePlace::Sidebar, ids[tab_index]);
                            let block = block
                                .top(px(offsets[tab_index]))
                                // 나눠 보는 옆 칸의 탭은 은은하게 표시한다.
                                .when(partner == Some((index, tab_index)), |b| {
                                    b.rounded(px(6.)).bg(rgba(0xFFFFFF0A))
                                })
                                .when(lifted, |b| b.rounded(px(6.)).bg(theme::selection()));
                            if lifted {
                                deferred(block).into_any_element()
                            } else {
                                block.into_any_element()
                            }
                        })),
                )
                .child(self.render_new_tab(index, cx))
            })
    }

    fn render_new_tab(&self, workspace: usize, cx: &Context<Self>) -> impl IntoElement {
        let open = self.new_tab_menu == Some(workspace);
        div()
            .flex()
            .flex_col()
            .gap(px(1.))
            .child(
                div()
                    .id(("new-tab", workspace))
                    .relative()
                    .when(
                        self.show_hints.is_some() && workspace == self.active_workspace,
                        |r| r.children(self.held_badge(tr("shortcuts.new_terminal_tab"))),
                    )
                    .h(px(ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .pl(px(20.))
                    .rounded(px(6.))
                    .text_color(theme::text_muted())
                    .relative()
                    .child(crate::motion::hover_fill(rgba(0xFFFFFF0F), 6.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.new_tab_menu = if open { None } else { Some(workspace) };
                        cx.notify();
                    }))
                    .child(icon("plus", 14., theme::text_muted()))
                    .child(tr("app.sidebar.new_tab")),
            )
            .when(open, |menu| {
                menu.children(TabKind::ALL.into_iter().map(|kind| {
                    let (icon_name, tint) = tab_icon(kind);
                    let row = div()
                        .id(SharedString::from(format!(
                            "new-tab-{workspace}-{}",
                            kind.label()
                        )))
                        .h(px(ROW_HEIGHT))
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .pl(px(40.))
                        .rounded(px(6.))
                        .relative()
                        .child(crate::motion::hover_fill(theme::selection(), 6.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_tab(workspace, kind);
                            cx.notify();
                        }))
                        .child(icon(icon_name, 14., tint))
                        .child(kind.label());
                    crate::motion::drop_in(
                        row,
                        SharedString::from(format!("new-tab-in-{workspace}-{}", kind.label())),
                    )
                }))
            })
    }
}

// ── 가운데: 탭 줄과 본문 ─────────────────────────────────────

impl CozzleApp {
    /// 탭 줄. 나눠 보면 칸마다 하나씩 그린다. `range`는 그 칸의 탭 자리, `ends`는
    /// 왼쪽 끝(사이드바 펴기 단추)과 오른쪽 끝(우측 패널 펴기 단추)에 닿는지.
    fn render_strip(
        &self,
        pane: usize,
        range: std::ops::Range<usize>,
        ends: [bool; 2],
        cx: &Context<Self>,
    ) -> AnyElement {
        let ws = &self.workspaces[self.active_workspace];
        let workspace = self.active_workspace;
        // 탭 줄 + 버튼 아래로 펼치는 탭 종류 메뉴.
        let menu_here =
            self.strip_menu && self.active_split().is_none_or(|split| split.active == pane);
        let strip_menu = menu_here.then(|| {
            let menu = div()
                .id("strip-menu")
                .w(px(180.))
                .p(px(4.))
                .flex()
                .flex_col()
                .gap(px(1.))
                .rounded(px(8.))
                .bg(theme::sidebar())
                .border_1()
                .border_color(theme::border())
                .shadow_lg()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.strip_menu = false;
                    cx.notify();
                }))
                .children(TabKind::ALL.into_iter().map(|kind| {
                    let (icon_name, tint) = tab_icon(kind);
                    div()
                        .id(SharedString::from(format!("strip-menu-{}", kind.label())))
                        .h(px(ROW_HEIGHT))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(8.))
                        .rounded(px(5.))
                        .relative()
                        .child(crate::motion::hover_fill(theme::selection(), 5.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.strip_menu = false;
                            this.open_tab(workspace, kind);
                            cx.notify();
                        }))
                        .child(icon(icon_name, 14., tint))
                        .child(div().flex_1().child(kind.label()))
                        .children(kind_hint(kind).map(|keys| {
                            div()
                                .text_size(px(11.))
                                .text_color(theme::text_muted())
                                .child(keys)
                        }))
                }));
            // drop_in은 위치를 relative로 바꾸므로 떠 있는 자리는 바깥 칸이 잡는다.
            div()
                .absolute()
                .top(px(BAR_HEIGHT + 4.))
                .right(px(6.))
                .child(crate::motion::drop_in(menu, "strip-menu-in"))
        });

        let strip = div()
            .relative()
            .h(px(BAR_HEIGHT))
            .flex_shrink_0()
            .flex()
            .bg(theme::tab_strip())
            // 좌측을 접으면 신호등 버튼 자리를 창 끌기 영역으로 비우고 펴기 버튼을 둔다.
            .when(self.sidebar_hidden && ends[0], |s| {
                s.child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .pr(px(4.))
                        .border_b_1()
                        .border_color(theme::border())
                        .when(cfg!(target_os = "macos"), |d| {
                            d.child(drag_area().flex_none().w(px(TRAFFIC_LIGHT_INSET)))
                        })
                        .when(!cfg!(target_os = "macos"), |d| d.pl(px(4.)))
                        .child(self.side_toggle(true)),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .relative()
                    .child(self.motion.strip_meter(pane))
                    .on_drag_move(cx.listener(
                        move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                            let range = this.pane_range(pane);
                            let count = range.len();
                            let slot = (f32::from(event.bounds.size.width) / count.max(1) as f32)
                                .max(TAB_MIN_WIDTH);
                            let list = tab_motion::List {
                                place: RenamePlace::Strip,
                                pane,
                                workspace: this.active_workspace,
                                start: range.start,
                            };
                            this.drag_list(list, &vec![1.; count], slot, event, cx)
                        },
                    ))
                    .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                        this.drop_on_list(RenamePlace::Strip, pane, dragged, cx)
                    }))
                    .children(self.motion.insert_marker(pane))
                    .children({
                        let ids: Vec<usize> = ws.tabs[range.clone()].iter().map(|t| t.id).collect();
                        let offsets = self.motion.offsets(
                            RenamePlace::Strip,
                            workspace,
                            &ids,
                            &vec![1.; ids.len()],
                        );
                        let slot = self.motion.slot_width(pane, ids.len());
                        let partner = self.split_partner().map(|(_, t)| t);
                        let tabs: Vec<AnyElement> = ws.tabs[range.clone()]
                            .iter()
                            .enumerate()
                            .map(|(local, tab)| {
                                let index = range.start + local;
                                let current = index == self.active_tab;
                                // 나눠 보는 옆 칸의 탭도 보이는 탭처럼 밝게 둔다.
                                let shown = current || partner == Some(index);
                                let visual = tab_visual(tab, 13., cx);
                                let tab_id = tab.id;
                                let label = tab_label(tab, cx);
                                let renaming = self.renaming == Some((tab_id, RenamePlace::Strip));
                                let lifted = self.motion.lifted(RenamePlace::Strip, tab_id);
                                let grow = self.motion.grow(tab_id);
                                let element = div()
                                    .id(("tab", tab_id))
                                    .flex_1()
                                    .min_w(px(TAB_MIN_WIDTH * grow))
                                    .map(|mut t| {
                                        t.style().flex_grow = Some(grow);
                                        t
                                    })
                                    .when(grow < 1., |t| t.opacity(grow).overflow_hidden())
                                    .relative()
                                    .left(px(offsets[local] * slot))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(6.))
                                    .px(px(30.))
                                    .border_l_1()
                                    .border_color(theme::border())
                                    .bg(if lifted {
                                        theme::selection()
                                    } else if shown {
                                        theme::background()
                                    } else {
                                        theme::tab_inactive()
                                    })
                                    .when(!shown, |t| t.border_b_1())
                                    // 보는 칸의 탭은 진하게, 옆 칸에 보이는 탭은 한 단계 흐리게 적어 포커스를 가린다.
                                    .text_color(if current {
                                        theme::text()
                                    } else if shown {
                                        rgb(0xC7C7CC)
                                    } else {
                                        rgb(0xAEAEB2)
                                    })
                                    .when(current, |t| t.font_weight(FontWeight::SEMIBOLD))
                                    .on_click(cx.listener(
                                        move |this, event: &ClickEvent, window, cx| {
                                            this.select_tab(workspace, index);
                                            if event.click_count() >= 2 {
                                                if !this.pin_tab(tab_id) {
                                                    this.start_rename(
                                                        tab_id,
                                                        RenamePlace::Strip,
                                                        window,
                                                        cx,
                                                    );
                                                }
                                            } else {
                                                this.focus_active(window, cx);
                                            }
                                            cx.notify();
                                        },
                                    ))
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                            let entries = this.tab_menu(
                                                workspace,
                                                index,
                                                RenamePlace::Strip,
                                                cx,
                                            );
                                            this.open_menu(event.position, entries, cx);
                                        }),
                                    )
                                    .on_drag(
                                        DraggedTab {
                                            id: tab_id,
                                            workspace,
                                            index,
                                            pane,
                                            place: RenamePlace::Strip,
                                            label: label.clone(),
                                        },
                                        {
                                            let motion = self.motion.preview_source();
                                            move |tab, grab, _, cx| {
                                                motion.preview(tab.label.clone(), grab, cx)
                                            }
                                        },
                                    )
                                    .when(self.show_hints.is_some() && index < 10, |t| {
                                        t.children(self.held_badge(&tr_args(
                                            "shortcuts.select_tab",
                                            &[("n", &(index + 1))],
                                        )))
                                    })
                                    .child(visual)
                                    .child(if renaming {
                                        div()
                                            .w(px(140.))
                                            .child(Input::new(&self.rename_input))
                                            .into_any_element()
                                    } else {
                                        div()
                                            .min_w(px(0.))
                                            .truncate()
                                            .when(tab.preview, |d| {
                                                d.italic().text_color(theme::text_muted())
                                            })
                                            .child(label)
                                            .into_any_element()
                                    })
                                    .child(
                                        div()
                                            .id(("close-tab", index))
                                            .tooltip(tip(tr("common.close_tab")))
                                            .absolute()
                                            .right(px(6.))
                                            .size(px(20.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(5.))
                                            .invisible()
                                            .group_hover("tab-strip", |s| s.visible())
                                            .hover(|s| s.bg(theme::selection()))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.close_tab(index);
                                                this.focus_active(window, cx);
                                                cx.notify();
                                            }))
                                            .child(icon("x", 10., theme::text_muted())),
                                    );
                                // 끄는 탭은 비켜 가는 다른 탭 위에 그린다.
                                if lifted {
                                    deferred(element).into_any_element()
                                } else {
                                    element.into_any_element()
                                }
                            })
                            .collect();
                        self.motion.saw_tabs(ids.into_iter());
                        tabs
                    }),
            )
            .child(
                keyed(
                    div().id("strip-new-tab"),
                    tr("shortcuts.new_terminal_tab"),
                    self.show_hints,
                )
                .w(px(BAR_HEIGHT))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .border_l_1()
                .border_b_1()
                .border_color(theme::border())
                .hover(|s| s.bg(theme::selection()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    // 이 칸의 + 단추면 이 칸을 보는 칸으로 삼아 새 탭이 이 칸에 생기게 한다.
                    if this.active_split().is_some_and(|s| s.active != pane) {
                        this.focus_pane(pane, window, cx);
                    }
                    this.strip_menu = !this.strip_menu;
                    cx.notify();
                }))
                .child(icon("plus", 14., theme::text_muted())),
            )
            .when(self.inspector_hidden && ends[1], |s| {
                s.child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .px(px(5.))
                        .border_l_1()
                        .border_b_1()
                        .border_color(theme::border())
                        .child(self.side_toggle(false)),
                )
            })
            .group("tab-strip")
            .when(menu_here, |s| s.children(strip_menu.map(deferred)));
        strip.into_any_element()
    }

    fn render_main(&self, cx: &Context<Self>) -> impl IntoElement {
        let strip = self.active_split().is_none().then(|| {
            let count = self.workspaces[self.active_workspace].tabs.len();
            self.render_strip(0, 0..count, [true, true], cx)
        });

        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .relative()
            // 보지 않는 터미널도 본문 뒤에 투명하게 그려 둔다. 실제로 그려야 다음 화면이
            // 만들어져서, CLI의 `tab read`가 백그라운드 터미널도 읽을 수 있다.
            .children(self.hidden_terminals())
            .children(strip)
            .child(self.render_body(cx))
    }

    /// 탭을 바꿔도 크기가 그대로이게 본문과 같은 자리(탭 줄 아래 전부)에 그린다.
    /// 크기가 다르면 바꿀 때마다 줄 수가 바뀌어 셸·에이전트가 SIGWINCH로 화면을 다시 그린다.
    fn hidden_terminals(&self) -> Option<Div> {
        let terminals: Vec<_> = self
            .workspaces
            .iter()
            .enumerate()
            .flat_map(|(w, ws)| ws.tabs.iter().enumerate().map(move |(t, tab)| (w, t, tab)))
            .filter(|&(w, t, _)| !self.is_shown(w, t))
            .filter_map(|(_, _, tab)| tab.terminal.clone())
            .collect();
        (!terminals.is_empty()).then(|| {
            div()
                .absolute()
                .top(px(BAR_HEIGHT))
                .left_0()
                .right_0()
                .bottom_0()
                .opacity(0.)
                .children(terminals.into_iter().map(|terminal| {
                    div().absolute().size_full().child(Terminal::new(
                        ("hidden-terminal", terminal.entity_id()),
                        &terminal,
                    ))
                }))
        })
    }

    fn render_tab_body(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let ws = &self.workspaces[self.active_workspace];
        let Some(tab) = ws.tabs.get(index) else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme::text_muted())
                .child(tr("app.tab.empty"))
                .into_any_element();
        };

        if let Some(browser) = &tab.browser {
            return div()
                .flex_1()
                .min_h(px(0.))
                .child(browser.clone())
                .into_any_element();
        }
        if let Some(editor) = &tab.editor {
            let markdown = tab.file.as_deref().is_some_and(code_editor::is_markdown);
            let body = if markdown && tab.markdown_view {
                let base = tab.file.as_deref().and_then(Path::parent);
                div()
                    .size_full()
                    .px(px(32.))
                    .pt(px(16.))
                    .text_size(px(14.))
                    .child(code_editor::markdown_view(
                        tab.id,
                        editor.read(cx).value(),
                        base.map(Path::to_path_buf).unwrap_or_default(),
                        ws.root.clone(),
                        tab.remote_images_allowed(),
                    ))
                    .into_any_element()
            } else {
                Editor::new(editor)
                    .bordered(false)
                    .font_family(theme::mono_font())
                    .size_full()
                    .into_any_element()
            };
            return code_editor::with_actions(div(), editor)
                .flex_1()
                .min_h(px(0.))
                .relative()
                .flex()
                .flex_col()
                .children(crate::lsp::trust_banner(editor))
                .child(body)
                .when(markdown, |d| {
                    let ask_remote = tab.markdown_view
                        && !tab.remote_images_allowed()
                        && code_editor::has_remote_images(&editor.read(cx).value());
                    d.child(self.render_markdown_switch(tab.markdown_view, ask_remote, cx))
                })
                .into_any_element();
        }
        if tab.kind == TabKind::Subagent {
            return self.render_subagent(tab, cx);
        }
        if let Some(terminal) = &tab.terminal {
            let (menu_terminal, tab_id) = (terminal.clone(), tab.id);
            let paste_terminal = terminal.clone();
            return div()
                .flex_1()
                .min_h(px(0.))
                .relative()
                // 바깥에서 먼저 받는다. 터미널은 마우스를 쓰는 프로그램(Claude Code·vim)에 우클릭을 넘기고 멈춰서
                // 안쪽에서 받으면 메뉴가 열리지 않는다.
                .capture_any_mouse_down(cx.listener(
                    move |this, event: &MouseDownEvent, window, cx| {
                        if event.button != MouseButton::Right || this.term_links.forwarding.get() {
                            return;
                        }
                        cx.stop_propagation();
                        this.terminal_right_click(tab_id, &menu_terminal, event, window, cx);
                    },
                ))
                .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, _, cx| {
                    if event.button == MouseButton::Right && !this.term_links.forwarding.get() {
                        cx.stop_propagation();
                    }
                }))
                .capture_action(cx.listener(
                    move |this, _: &gpui_cn::terminal::actions::Paste, window, cx| {
                        this.confirm_paste(&paste_terminal, window, cx);
                    },
                ))
                .child(self.scroll_catcher(terminal))
                .child(Terminal::new(("terminal", terminal.entity_id()), terminal))
                // 밝은 테마에서도 보이게 버즐 블루로 덮는다.
                .when(self.bell_flash == Some(tab.id), |d| {
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .bg(rgba(0x4DA3FF40)),
                    )
                })
                .map(|d| self.with_links(d, terminal, cx))
                .map(|d| self.with_find(d, tab.id, terminal, cx))
                .into_any_element();
        }
        let message = |text: String| {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme::text_muted())
                .child(text)
                .into_any_element()
        };
        let id = tab.id;
        // 저장소를 못 찾았거나 못 읽었으면 볼 폴더를 직접 고르게 한다.
        let with_open = |text: String| {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .text_color(theme::text_muted())
                .child(text)
                .child(
                    div()
                        .id("graph-open-folder")
                        .h(px(28.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .bg(theme::selection())
                        .text_color(theme::text())
                        .cursor_pointer()
                        .child(tr("app.graph.open_other"))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.pick_graph_folder(id, cx)),
                        ),
                )
                .into_any_element()
        };
        match &tab.graph {
            Some(GraphState::Ready(view)) => view.clone().into_any_element(),
            Some(GraphState::Pick(picker)) => picker.clone().into_any_element(),
            Some(GraphState::NoRepo) => with_open(tr("app.git.no_repo").into()),
            Some(GraphState::Failed(error)) => {
                with_open(tr_args("app.graph.read_failed", &[("error", &error)]))
            }
            Some(GraphState::Loading) | None => message(tr("app.graph.loading").into()),
        }
    }
}

impl CozzleApp {
    /// 마크다운 탭 오른쪽 위의 "보기 | 편집" 전환.
    /// `ask_remote`면 원격 이미지를 이 문서에서 불러올지 묻는 단추를 앞에 둔다.
    fn render_markdown_switch(
        &self,
        viewing: bool,
        ask_remote: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let remote = ask_remote.then(|| {
            div()
                .id("remote-images")
                .h(px(26.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(7.))
                .bg(theme::segment_track())
                .text_size(px(12.))
                .text_color(theme::text_secondary())
                .hover(|s| s.bg(theme::segment_on()))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(id) = this.active_tab_id()
                        && let Some(tab) = this.tab_mut(id)
                    {
                        tab.remote_images = tab.file.clone();
                    }
                    cx.notify();
                }))
                .child(tr("app.markdown.remote_images"))
        });
        let switch = div()
            .flex()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(7.))
            .bg(theme::segment_track())
            .children(
                [
                    (tr("app.markdown.view"), true),
                    (tr("app.markdown.edit"), false),
                ]
                .into_iter()
                .map(|(label, view)| {
                    let on = view == viewing;
                    div()
                        .id(label)
                        .h(px(22.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(5.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if on {
                            rgb(0xFFFFFF)
                        } else {
                            theme::text_secondary()
                        })
                        .when(on, |s| s.bg(theme::segment_on()))
                        .tooltip(tip(tr("shortcuts.toggle_markdown_view")))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_markdown_view(view, window, cx);
                        }))
                        .child(label)
                }),
            );
        div()
            .absolute()
            .top(px(8.))
            .right(px(16.))
            .flex()
            .gap(px(6.))
            .children(remote)
            .child(switch)
    }

    /// 보는 마크다운 탭을 문서 보기(`true`) 또는 편집으로 바꾼다.
    fn set_markdown_view(&mut self, view: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.active_tab_id() else {
            return;
        };
        if let Some(tab) = self.tab_mut(id)
            && tab.file.as_deref().is_some_and(code_editor::is_markdown)
        {
            tab.markdown_view = view;
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    /// 마크다운 링크. 웹 주소는 열 곳을 고르는 메뉴를 띄우고(⌘클릭이면 바로 기본 브라우저),
    /// 상대 경로는 문서 폴더 기준 파일을 편집 탭으로 연다.
    fn open_markdown_link(
        &mut self,
        link: &code_editor::OpenMarkdownLink,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match code_editor::classify_link(&link.url, &link.base) {
            code_editor::Link::Web(url) if window.modifiers().platform => cx.open_url(&url),
            code_editor::Link::Web(url) => {
                self.open_menu(window.mouse_position(), Self::link_menu(url), cx)
            }
            code_editor::Link::Mail(url) => cx.open_url(&url),
            code_editor::Link::File(path) => {
                // 워크스페이스 밖 파일은 문서 링크로 열지 않는다.
                let inside = path.canonicalize().is_ok_and(|path| {
                    self.workspaces.iter().any(|ws| {
                        ws.root
                            .canonicalize()
                            .is_ok_and(|root| path.starts_with(root))
                    })
                });
                let result = if inside {
                    self.open_file(&path, None, true, window, cx).map(|_| ())
                } else {
                    Err(tr("app.link.outside").to_owned())
                };
                if let Err(error) = result {
                    self.alert_at(
                        Some(crate::notify::Target::File(path.clone())),
                        tr("app.link.open_failed"),
                        format!("{} · {error}", display_path(&path)),
                        true,
                    );
                }
            }
            code_editor::Link::Ignore => {}
        }
        cx.notify();
    }
}

// ── 우측: 파일·소스 제어·검색·세션 ───────────────────────────

impl CozzleApp {
    fn render_inspector(&self, cx: &Context<Self>) -> impl IntoElement {
        // 선택 배경은 버튼마다 두지 않고 하나를 직전 구역에서 지금 구역으로 미끄러뜨린다.
        // 알림·설정은 줄에 없으니 배경을 감추고, 거기서 돌아오면 제자리에서 떠오른다.
        let slot = |panel: Panel| Panel::ALL.iter().position(|&p| p == panel);
        let count = Panel::ALL.len();
        let thumb = slot(self.panel).map(|to| {
            let from = self.anim.panel_from.and_then(slot);
            let id = ("segment-thumb", from.unwrap_or(count) * (count + 1) + to);
            let thumb = div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(relative(1. / count as f32))
                .rounded(px(5.))
                .bg(theme::segment_on());
            match from {
                Some(from) => thumb
                    .with_animation(
                        id,
                        Animation::new(crate::motion::MOVE).with_easing(crate::motion::ease_in_out),
                        move |d, t| {
                            let at = from as f32 + (to as f32 - from as f32) * t;
                            d.left(relative(at / count as f32))
                        },
                    )
                    .into_any_element(),
                None => crate::motion::appear(
                    thumb.left(relative(to as f32 / count as f32)),
                    id,
                    crate::motion::FADE,
                )
                .into_any_element(),
            }
        });
        let segments =
            div()
                .flex_1()
                .min_w(px(0.))
                .p(px(2.))
                .rounded(px(7.))
                .bg(theme::segment_track())
                .child(div().relative().flex().children(thumb).children(
                    Panel::ALL.into_iter().map(|panel| {
                        let on = panel == self.panel;
                        div()
                            .id(panel.label())
                            .relative()
                            .when(self.show_hints.is_some(), |d| {
                                d.children(self.held_badge(panel.label()))
                            })
                            .flex_1()
                            .h(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if on {
                                rgb(0xFFFFFF)
                            } else {
                                theme::text_secondary()
                            })
                            .tooltip(tip(panel.label()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.jump_panel(panel, cx);
                            }))
                            .child(icon(
                                panel.icon(),
                                14.,
                                if on {
                                    rgb(0xFFFFFF)
                                } else {
                                    theme::text_secondary()
                                },
                            ))
                    }),
                ));

        let toggle = |panel: Panel| {
            cx.listener(
                move |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                    let next = if this.panel == panel {
                        Panel::Files
                    } else {
                        panel
                    };
                    this.show_panel(next);
                    cx.notify();
                },
            )
        };
        let bell = keyed(
            icon_button("notifications", "bell"),
            tr("shortcuts.show_notifications"),
            self.show_hints,
        )
        .relative()
        .when(self.panel == Panel::Notifications, |b| {
            b.bg(theme::selection())
        })
        .on_click(toggle(Panel::Notifications))
        .when(self.has_unread(), |b| {
            b.child(
                div()
                    .absolute()
                    .top(px(5.))
                    .right(px(5.))
                    .size(px(7.))
                    .rounded_full()
                    .bg(theme::badge())
                    .border_2()
                    .border_color(theme::inspector()),
            )
        });
        let gear = keyed(
            icon_button("settings", "settings"),
            tr("shortcuts.settings"),
            self.show_hints,
        )
        .when(self.panel == Panel::Settings, |b| b.bg(theme::selection()))
        .on_click(toggle(Panel::Settings));

        let body: AnyElement = match self.panel {
            Panel::Files => self.render_files(cx).into_any_element(),
            Panel::SourceControl => self.render_changes(cx).into_any_element(),
            Panel::Search => self.render_search(cx).into_any_element(),
            Panel::Agent => self.render_agent(cx).into_any_element(),
            Panel::Notifications => self.render_alerts(cx).into_any_element(),
            Panel::Settings => self.render_settings(cx).into_any_element(),
        };

        div()
            .w(px(self.inspector_width))
            .flex_shrink_0()
            .relative()
            .flex()
            .flex_col()
            .bg(theme::inspector())
            .border_l_1()
            .border_color(theme::border())
            .child(
                div()
                    .h(px(BAR_HEIGHT))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .pl(px(10.))
                    .pr(px(8.))
                    .child(segments)
                    .child(div().w(px(4.)))
                    .child(bell)
                    .child(gear)
                    .child(self.side_toggle(false)),
            )
            .child(
                div()
                    .id("inspector-body")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .px(px(8.))
                    .pb(px(8.))
                    .child(crate::motion::appear(
                        div().child(body),
                        ("panel-body", self.panel as usize),
                        crate::motion::FADE,
                    )),
            )
            .when(self.panel == Panel::Files, |d| {
                d.children(self.render_ai_edits(cx))
            })
            .child(self.resize_handle(false, cx))
    }

    fn render_files(&self, cx: &Context<Self>) -> impl IntoElement {
        let workspace = self.active_workspace;
        let rows = self.workspaces[workspace].file_rows();
        let marks = &self.workspaces[workspace].marks;
        let root = &self.workspaces[workspace].root;
        // 새로 만들 이름 칸은 그 폴더 줄 바로 아래(워크스페이스 폴더면 맨 위)에 둔다.
        let creating = match &self.file_edit {
            Some(FileEdit::Create { dir, is_dir }) => Some((dir.clone(), *is_dir)),
            _ => None,
        };
        let new_row = |depth: usize, is_dir: bool| {
            let (icon_name, tint) = if is_dir {
                icons::folder("", true)
            } else {
                icons::file("")
            };
            div()
                .h(px(24.))
                .flex()
                .items_center()
                .gap(px(6.))
                .pl(px(4. + depth as f32 * 14.))
                .pr(px(6.))
                .child(div().w(px(10.)).flex_shrink_0())
                .child(icon(icon_name, 14., rgb(tint)))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(Input::new(&self.file_input)),
                )
                .into_any_element()
        };
        let top = creating
            .as_ref()
            .filter(|(dir, _)| dir == root)
            .map(|(_, is_dir)| new_row(0, *is_dir));

        div().flex().flex_col().gap(px(1.)).children(top).children(
            rows.into_iter().enumerate().flat_map(|(index, row)| {
                let below = creating
                    .as_ref()
                    .filter(|(dir, _)| row.is_dir && *dir == row.path)
                    .map(|(_, is_dir)| new_row(row.depth + 1, *is_dir));
                let renaming = self.file_edit == Some(FileEdit::Rename(row.path.clone()));
                // 파일은 상태 글자, 바뀐 것이 든 폴더는 점. 무시가 시작된 줄은 I.
                let mark = marks.row_mark(&row.path, row.is_dir);
                let own = marks.status(&row.path);
                let dim = icons::is_hidden(&row.name) || marks.is_ignored(&row.path);
                let path = row.path.clone();
                let (menu_path, is_dir) = (row.path.clone(), row.is_dir);
                let (icon_name, tint) = if row.is_dir {
                    icons::folder(&row.name, row.expanded)
                } else {
                    icons::file(&row.name)
                };
                let element = div()
                    .id(("file", index))
                    .when(dim, |r| r.opacity(0.5))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            let entries = this.file_menu(menu_path.clone(), is_dir);
                            this.open_menu(event.position, entries, cx);
                        }),
                    )
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pl(px(4. + row.depth as f32 * 14.))
                    .pr(px(6.))
                    .rounded(px(6.))
                    .relative()
                    .child(crate::motion::hover_fill(rgba(0xFFFFFF0F), 6.))
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        // 이름 칸을 누른 것은 줄을 누른 것으로 보지 않는다.
                        if this.file_edit == Some(FileEdit::Rename(path.clone())) {
                            return;
                        }
                        if is_dir {
                            this.workspaces[workspace].toggle_dir(&path);
                            this.refresh_marks(cx);
                        } else if let Err(error) =
                            this.open_file(&path, None, event.click_count() < 2, window, cx)
                        {
                            this.alert_at(
                                Some(crate::notify::Target::File(path.clone())),
                                tr("common.open_file_failed"),
                                format!("{} · {error}", display_path(&path)),
                                true,
                            );
                        }
                        cx.notify();
                    }))
                    .child(div().w(px(10.)).flex_shrink_0().when(row.is_dir, |d| {
                        d.child(icon(
                            if row.expanded {
                                "chevron-down"
                            } else {
                                "chevron-right"
                            },
                            10.,
                            theme::text_muted(),
                        ))
                    }))
                    .child(icon(icon_name, 14., rgb(tint)))
                    .child(if renaming {
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(Input::new(&self.file_input))
                    } else {
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_color(mark.map_or(rgb(0xE5E5EA), |(code, _)| status_mark(code).1))
                            .child(row.name)
                    })
                    .when_some(mark, |r, (code, dot)| {
                        let (letter, color, key) = status_mark(code);
                        let tip_key = if dot { folder_dot_tip(own) } else { key };
                        let mark = div()
                            .id(("file-status", index))
                            .flex_shrink_0()
                            .tooltip(tip(tr(tip_key)));
                        // 폴더도 점 대신 글자를 붙여 뜻이 보이게 한다.
                        r.child(
                            mark.text_size(px(theme::TEXT_CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(color)
                                .child(letter),
                        )
                    });
                std::iter::once(element.into_any_element()).chain(below)
            }),
        )
    }

    /// 워크스페이스 안의 저장소마다 묶음 하나. 바뀐 게 있는 저장소가 위, 없는 것은 접혀 아래.
    fn render_changes(&self, cx: &Context<Self>) -> impl IntoElement {
        let ws = &self.workspaces[self.active_workspace];
        let many = ws.repos.len() > 1;
        let mut repos: Vec<&ws_git::Repo> = ws.repos.iter().collect();
        repos.sort_by_key(|r| r.changes.is_empty());
        let target = self
            .shortcut_target
            .as_ref()
            .and_then(|p| ws.repos.iter().find(|r| &r.path == p));
        div()
            .flex()
            .flex_col()
            .pb(px(8.))
            .when(ws.repos.is_empty(), |d| {
                d.child(note(if ws.repos_stale || ws.repos_busy {
                    tr("app.git.loading_repos")
                } else {
                    tr("app.git.no_repo")
                }))
            })
            .when(many, |d| {
                d.child(
                    div()
                        .px(px(10.))
                        .pt(px(8.))
                        .text_size(px(11.))
                        .text_color(theme::text_muted())
                        .child(match target {
                            Some(repo) => {
                                tr_args("app.git.shortcut_target", &[("repo", &repo.rel)])
                            }
                            None => tr("app.git.shortcut_target_none").into(),
                        }),
                )
            })
            .children(repos.into_iter().enumerate().map(|(ix, repo)| {
                let is_target = target.is_some_and(|t| t.path == repo.path);
                self.render_repo(ix, repo, many, is_target, cx)
            }))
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
        let name = repo.name.clone();
        let button =
            |id: &'static str, label: &'static str, primary: bool, action: &'static str| {
                // 단축키가 이 저장소로 가면 툴팁에 키도 보인다.
                let keys = is_target.then(|| shortcuts::hint(action)).flatten();
                let text = match keys {
                    Some(keys) => format!("{label} · {name}   {keys}"),
                    None => format!("{label} · {name}"),
                };
                div()
                    .id((id, ix))
                    .flex_1()
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .font_weight(FontWeight::MEDIUM)
                    .bg(if primary {
                        theme::accent()
                    } else {
                        theme::selection()
                    })
                    .text_color(theme::text())
                    .when(busy, |b| b.opacity(0.5))
                    .tooltip(move |_, cx| cx.new(|_| Tip(text.clone().into())).into())
                    .child(label)
            };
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
                    .flex_shrink_0()
                    .max_w(px(140.))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(repo.rel.clone()),
            )
            .child(icon("git-branch", 11., theme::text_muted()))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(11.))
                    .text_color(theme::text_secondary())
                    .child(repo.branch.clone()),
            )
            .when(repo.ahead > 0 || repo.behind > 0, |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(theme::text_secondary())
                        .child(format!("↑{} ↓{}", repo.ahead, repo.behind)),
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
        let (commit_path, push_path) = (path.clone(), path.clone());
        div()
            .flex()
            .flex_col()
            .pt(px(6.))
            .child(header)
            .when(!folded, |d| {
                d.child(
                    div()
                        .px(px(10.))
                        .pt(px(4.))
                        .pb(px(4.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .children(self.commit_inputs.get(&path).map(Input::new))
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(
                                    button(
                                        "repo-commit",
                                        tr("shortcuts.commit"),
                                        true,
                                        tr("shortcuts.commit"),
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| this.commit(commit_path.clone(), cx),
                                    )),
                                )
                                .child(
                                    button(
                                        "repo-push",
                                        tr("app.git.push"),
                                        false,
                                        tr("shortcuts.push"),
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| this.push(push_path.clone(), cx),
                                    )),
                                ),
                        )
                        .when(busy, |d| {
                            d.child(status_line(tr("app.git.running").into(), false))
                        })
                        .children(self.git_result.get(&path).map(|result| match result {
                            Ok(out) => status_line(
                                out.lines().next().unwrap_or(tr("common.done")).to_owned(),
                                false,
                            ),
                            Err(error) => status_line(error.clone(), true),
                        })),
                )
                .children(
                    repo.changes
                        .iter()
                        .map(|change| self.render_change(repo, change, cx)),
                )
            })
    }

    fn render_change(
        &self,
        repo: &ws_git::Repo,
        change: &ws_git::Change,
        cx: &Context<Self>,
    ) -> Div {
        let color = match change.code {
            'A' | '?' => theme::added(),
            'D' => theme::deleted(),
            _ => theme::modified(),
        };
        let file = repo.path.join(&change.path);
        let root = repo.path.clone();
        div()
            .h(px(26.))
            .mx(px(4.))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(6.))
            .rounded(px(6.))
            .hover(|s| s.bg(rgba(0xFFFFFF0F)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let mut entries = Vec::new();
                    if file.is_file() {
                        let open = file.clone();
                        entries.push(item(
                            tr("common.open_default_app"),
                            move |_: &mut Self, _, cx| cx.open_with_system(&open),
                        ));
                    }
                    entries.extend(path_entries(
                        file.clone(),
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
                    .child(change.path.clone()),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color)
                    .child(change.title()),
            )
    }

    fn render_alerts(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_label(tr("shortcuts.show_notifications")))
                    .when(!self.alerts.is_empty(), |row| {
                        row.child(
                            keyed(
                                div().id("clear-alerts"),
                                tr("shortcuts.clear_notifications"),
                                self.show_hints,
                            )
                            .px(px(8.))
                            .py(px(2.))
                            .mt(px(4.))
                            .rounded(px(5.))
                            .text_size(px(11.))
                            .text_color(theme::text_secondary())
                            .hover(|s| s.bg(theme::selection()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.alerts.clear();
                                cx.notify();
                            }))
                            .child(tr("app.clear_all")),
                        )
                    }),
            )
            .when(self.alerts.is_empty(), |d| {
                d.child(note(tr("app.alerts.empty")))
            })
            .children(self.alerts.iter().enumerate().map(|(index, alert)| {
                let text = if alert.body.is_empty() {
                    alert.title.clone()
                } else {
                    format!("{}\n{}", alert.title, alert.body)
                };
                // 알림마다 다른 이름이라 새 알림만 떠오른다.
                let stamp = alert
                    .at
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(index, |d| d.as_nanos() as usize);
                // 갈 곳이 아직 있는 알림만 누를 수 있다. 닫혀 갈 곳이 없어졌으면 그렇다고 적는다.
                let target = alert
                    .target
                    .clone()
                    .filter(|t| alerts::resolve(t, &self.workspaces).is_some());
                let gone = match (&alert.target, &target) {
                    (Some(crate::notify::Target::Tab(_)), None) => {
                        Some(tr("app.alerts.tab_closed"))
                    }
                    (Some(_), None) => Some(tr("app.alerts.gone")),
                    _ => None,
                };
                let row = div()
                    .id(("alert", stamp))
                    .rounded(px(6.))
                    .relative()
                    .when_some(target, |row, target| {
                        row.cursor_pointer()
                            .child(crate::motion::hover_fill(rgba(0xFFFFFF0F), 6.))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.go_to(&target, window, cx);
                            }))
                    })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            let entries = vec![
                                copy_entry(tr("app.alerts.copy_text"), text.clone()),
                                separator(),
                                danger(tr("app.alerts.clear_one"), move |this: &mut Self, _, _| {
                                    if index < this.alerts.len() {
                                        this.alerts.remove(index);
                                    }
                                }),
                            ];
                            this.open_menu(event.position, entries, cx);
                        }),
                    )
                    .px(px(10.))
                    .py(px(6.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap(px(8.))
                            .child(
                                div()
                                    .min_w(px(0.))
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if alert.failed {
                                        theme::deleted()
                                    } else {
                                        theme::text()
                                    })
                                    .child(alert.title.clone()),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(11.))
                                    .text_color(theme::text_muted())
                                    .child(sessions::time_ago(alert.at)),
                            ),
                    )
                    .when(!alert.body.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme::text_secondary())
                                .child(alert.body.clone()),
                        )
                    })
                    .when_some(gone, |d, gone| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme::text_muted())
                                .child(gone),
                        )
                    });
                crate::motion::drop_in(row, ("alert-in", stamp))
            }))
    }

    fn render_settings(&self, cx: &Context<Self>) -> impl IntoElement {
        let s = self.shown();
        div()
            .flex()
            .flex_col()
            .child(settings_tabs(self.settings_tab, cx))
            .child(self.render_scope_switch(cx))
            .child(crate::motion::appear(
                div()
                    .flex()
                    .flex_col()
                    .map(|panel| match self.settings_tab {
                        SettingsTab::Agent => panel
                            .child(group().child(self.scoped(
                                "language",
                                language_row(s.language, cx),
                                cx,
                            )))
                            .child(group().child(self.scoped(
                                "usageDisplay",
                                choices_row(
                                    ("usage-display", tr("app.settings.usage_display"), None),
                                    settings::USAGE_DISPLAYS,
                                    s.usage_display,
                                    cx,
                                    |s, v| s.usage_display = v,
                                ),
                                cx,
                            )))
                            .child(
                                group()
                                    .child(self.scoped(
                                        "bypassPermissions",
                                        toggle_row(
                                            "bypass-permissions",
                                            tr("app.settings.bypass"),
                                            tr("app.settings.bypass_detail"),
                                            s.bypass_permissions,
                                            cx.listener(|this, _, _, cx| {
                                                this.change_settings(cx, |s| {
                                                    s.bypass_permissions = !s.bypass_permissions
                                                })
                                            }),
                                        ),
                                        cx,
                                    ))
                                    .child(self.scoped(
                                        "keepAwake",
                                        toggle_row(
                                            "keep-awake",
                                            tr("app.settings.keep_awake"),
                                            tr("app.settings.keep_awake_detail"),
                                            s.keep_awake,
                                            cx.listener(|this, _, _, cx| {
                                                this.change_settings(cx, |s| {
                                                    s.keep_awake = !s.keep_awake
                                                })
                                            }),
                                        ),
                                        cx,
                                    ))
                                    .child(self.scoped(
                                        "systemNotifications",
                                        toggle_row(
                                            "system-notifications",
                                            tr("app.settings.system_notifications"),
                                            tr("app.settings.system_notifications_detail"),
                                            s.system_notifications,
                                            cx.listener(|this, _, _, cx| {
                                                this.change_settings(cx, |s| {
                                                    s.system_notifications = !s.system_notifications
                                                })
                                            }),
                                        ),
                                        cx,
                                    ))
                                    .child(self.scoped(
                                        "updateCheck",
                                        toggle_row(
                                            "update-check",
                                            tr("app.settings.update_check"),
                                            tr("app.settings.update_check_detail"),
                                            s.update_check,
                                            cx.listener(|this, _, _, cx| {
                                                this.change_settings(cx, |s| {
                                                    s.update_check = !s.update_check
                                                })
                                            }),
                                        ),
                                        cx,
                                    )),
                            )
                            .child(
                                div().px(px(18.)).flex().child(
                                    div()
                                        .id("notify-test")
                                        .h(px(theme::CONTROL_H))
                                        .px(px(10.))
                                        .flex()
                                        .items_center()
                                        .rounded(px(theme::RADIUS_CONTROL))
                                        .text_size(px(theme::TEXT_SMALL))
                                        .bg(theme::control())
                                        .hover(|s| s.bg(theme::control_hover()))
                                        .child(tr("app.settings.notify_test"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.alert(
                                                tr("app.settings.notify_test_title"),
                                                tr("app.settings.notify_test_body"),
                                                false,
                                            );
                                            cx.notify();
                                        })),
                                ),
                            )
                            .children(self.settings_error.clone().map(|e| {
                                status_line(
                                    tr_args("common.settings_save_failed", &[("error", &e)]),
                                    true,
                                )
                                .px(px(10.))
                            })),
                        SettingsTab::Terminal => panel
                            .child(self.render_terminal_settings(cx))
                            .children(self.settings_error.clone().map(|e| {
                                status_line(
                                    tr_args("common.settings_save_failed", &[("error", &e)]),
                                    true,
                                )
                                .px(px(10.))
                            })),
                        SettingsTab::Extensions => panel.child(crate::extensions::settings_panel()),
                        SettingsTab::Language => {
                            let tabs: Vec<usize> = self
                                .workspaces
                                .iter()
                                .flat_map(|ws| ws.tabs.iter().map(|t| t.id))
                                .collect();
                            let install = cx.listener(|this, id: &&'static str, window, cx| {
                                this.install_language_server(id, window, cx)
                            });
                            panel.child(crate::lsp::settings_panel(
                                &tabs,
                                std::rc::Rc::new(move |id, window, cx| install(&id, window, cx)),
                            ))
                        }
                        SettingsTab::Permissions => {
                            panel.child(crate::permissions::settings_panel())
                        }
                        SettingsTab::Browser => panel.child(self.render_browser_settings(cx)),
                        SettingsTab::Shortcuts => panel.children(
                            shortcuts::list()
                                .into_iter()
                                .chain(code_editor::key_list())
                                .map(|(label, keys)| {
                                    div()
                                        .h(px(24.))
                                        .px(px(10.))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .text_size(px(12.))
                                        .child(
                                            div().text_color(theme::text_secondary()).child(label),
                                        )
                                        .child(
                                            div()
                                                .px(px(6.))
                                                .rounded(px(4.))
                                                .bg(theme::selection())
                                                .text_size(px(11.))
                                                .child(keys),
                                        )
                                }),
                        ),
                    }),
                SharedString::from(format!("settings-{}", self.settings_tab.label())),
                crate::motion::FADE,
            ))
    }

    /// 터미널 설정: 글꼴·모양·동작·셸 묶음.
    fn render_terminal_settings(&self, cx: &Context<Self>) -> Div {
        let s = self.shown();
        let font = s
            .font_family
            .clone()
            .unwrap_or_else(|| tr("app.terminal_settings.default_font").into());
        let shell = s
            .shell
            .clone()
            .unwrap_or_else(|| tr("app.terminal_settings.login_shell").into());
        let toggle = |id: &'static str, title: &'static str, on: bool, flip: fn(&mut Settings)| {
            toggle_row(
                id,
                title,
                "",
                on,
                cx.listener(move |this, _, _, cx| this.change_settings(cx, flip)),
            )
        };
        let following = s.follows_ghostty(self.ghostty.is_some());
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let ghostty_file = self
            .ghostty
            .as_ref()
            .and_then(|g| g.files.first())
            .map(
                |p| match home.as_ref().and_then(|h| p.strip_prefix(h).ok()) {
                    Some(rest) => format!("~/{}", rest.display()),
                    None => p.display().to_string(),
                },
            );
        let caption = || {
            div()
                .px(px(10.))
                .pb(px(6.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(theme::TEXT_CAPTION))
                .text_color(theme::text_muted())
        };
        div()
            .flex()
            .flex_col()
            .child(
                group()
                    .child(self.scoped(
                        "terminalFollowGhostty",
                        toggle_row(
                            "follow-ghostty",
                            tr("app.terminal_settings.ghostty_follow"),
                            "",
                            following,
                            cx.listener(|this, _, _, cx| this.toggle_follow_ghostty(cx)),
                        ),
                        cx,
                    ))
                    .child(
                        caption()
                            .child(div().min_w(px(0.)).truncate().child(
                                ghostty_file.unwrap_or_else(|| {
                                    tr("app.terminal_settings.ghostty_none").into()
                                }),
                            ))
                            .child(
                                div()
                                    .id("ghostty-reload")
                                    .flex_shrink_0()
                                    .text_color(theme::accent())
                                    .hover(|d| d.underline())
                                    .on_click(cx.listener(|this, _, _, cx| this.reload_ghostty(cx)))
                                    .child(tr("app.terminal_settings.ghostty_reload")),
                            ),
                    )
                    .children(
                        self.ghostty
                            .as_ref()
                            .and_then(|g| g.missing_font.clone())
                            .filter(|_| following)
                            .map(|font| {
                                caption().child(tr_args(
                                    "app.terminal_settings.ghostty_missing_font",
                                    &[("font", &font)],
                                ))
                            }),
                    ),
            )
            .child(group_label(tr("app.terminal_settings.font")))
            .child(
                group()
                    .child(self.scoped(
                        "terminalFont",
                        choice_row(
                            "terminal-font",
                            tr("app.terminal_settings.font"),
                            None,
                            font,
                            cx,
                            |this, cx| {
                                let current = this.shown().font_family.clone();
                                let mut entries = vec![check_item(
                                    tr("app.terminal_settings.default_font"),
                                    current.is_none(),
                                    |s| s.font_family = None,
                                )];
                                entries.extend(mono_fonts(cx).iter().map(|name| {
                                    let family = name.clone();
                                    check_item(
                                        name.clone(),
                                        current.as_ref() == Some(name),
                                        move |s| s.font_family = Some(family.clone()),
                                    )
                                }));
                                entries
                            },
                        ),
                        cx,
                    ))
                    .child(self.scoped(
                        "terminalFontSize",
                        stepper_row(
                            "font-size",
                            tr("app.terminal_settings.font_size"),
                            format!("{:.0}", s.terminal_font_size),
                            cx,
                            |this, delta, cx| {
                                this.set_font_size(this.shown().terminal_font_size + delta, cx)
                            },
                        ),
                        cx,
                    ))
                    .child(self.scoped(
                        "terminalFontWeight",
                        choices_row(
                            ("font-weight", tr("app.terminal_settings.font_weight"), None),
                            settings::WEIGHTS,
                            s.font_weight,
                            cx,
                            |s, v| s.font_weight = v,
                        ),
                        cx,
                    ))
                    .child(self.scoped(
                        "terminalLineHeight",
                        stepper_row(
                            "line-height",
                            tr("app.terminal_settings.line_height"),
                            format!("{:.1}", s.line_height),
                            cx,
                            |this, delta, cx| {
                                this.change_settings(cx, |s| {
                                    // 0.1씩 움직인다. 부동소수 오차가 쌓이지 않게 반올림한다.
                                    let next = ((s.line_height + delta * 0.1) * 10.).round() / 10.;
                                    s.line_height = next.clamp(
                                        settings::MIN_LINE_HEIGHT,
                                        settings::MAX_LINE_HEIGHT,
                                    );
                                })
                            },
                        ),
                        cx,
                    )),
            )
            .child(group_label(tr("app.terminal_settings.appearance")))
            .child(
                group()
                    .child(self.scoped(
                        "terminalTheme",
                        match s.ghostty_colors() {
                            // Ghostty 색을 따르면 Ghostty 테마 이름을 보인다. 고르면 cozzle 테마가 앞선다.
                            Some(_) => {
                                let name = s
                                    .ghostty
                                    .as_ref()
                                    .and_then(|g| g.theme.clone())
                                    .unwrap_or_else(|| "Ghostty".into());
                                choice_row(
                                    "terminal-theme",
                                    tr("app.terminal_settings.theme"),
                                    None,
                                    name,
                                    cx,
                                    |_, _| {
                                        settings::THEMES
                                            .iter()
                                            .map(|&(key, label)| {
                                                check_item(tr(label), false, move |s| {
                                                    s.theme = key;
                                                    s.explicit.insert("terminalTheme");
                                                })
                                            })
                                            .collect()
                                    },
                                )
                            }
                            None => choices_row(
                                ("terminal-theme", tr("app.terminal_settings.theme"), None),
                                settings::THEMES,
                                s.theme,
                                cx,
                                |s, v| s.theme = v,
                            ),
                        },
                        cx,
                    ))
                    .child(self.scoped(
                        "terminalCursor",
                        choices_row(
                            (
                                "cursor-shape",
                                tr("app.terminal_settings.cursor_shape"),
                                None,
                            ),
                            settings::CURSORS,
                            s.cursor,
                            cx,
                            |s, v| s.cursor = v,
                        ),
                        cx,
                    ))
                    .child(self.scoped(
                        "terminalCursorBlink",
                        toggle(
                            "cursor-blink",
                            tr("app.terminal_settings.cursor_blink"),
                            s.cursor_blink,
                            |s| s.cursor_blink = !s.cursor_blink,
                        ),
                        cx,
                    )),
            )
            .child(group_label(tr("app.terminal_settings.behavior")))
            .child(
                group()
                    .child(self.scoped(
                        "terminalCopyOnSelect",
                        toggle(
                            "copy-on-select",
                            tr("app.terminal_settings.copy_on_select"),
                            s.copy_on_select,
                            |s| s.copy_on_select = !s.copy_on_select,
                        ),
                        cx,
                    ))
                    .child(self.scoped(
                        "terminalPasteWarning",
                        toggle(
                            "paste-warning",
                            tr("app.terminal_settings.paste_warning"),
                            s.paste_warning,
                            |s| s.paste_warning = !s.paste_warning,
                        ),
                        cx,
                    ))
                    .child(self.scoped(
                        "terminalConfirmClose",
                        toggle(
                            "confirm-close",
                            tr("app.terminal_settings.confirm_close"),
                            s.confirm_close,
                            |s| s.confirm_close = !s.confirm_close,
                        ),
                        cx,
                    ))
                    .child(self.scoped(
                        "terminalBell",
                        choices_row(
                            ("bell", tr("app.terminal_settings.bell"), None),
                            settings::BELLS,
                            s.bell,
                            cx,
                            |s, v| s.bell = v,
                        ),
                        cx,
                    )),
            )
            .child(group_label(tr("app.terminal_settings.shell")))
            .child(
                group()
                    .child(self.scoped(
                        "terminalShell",
                        choice_row(
                            "shell",
                            tr("app.terminal_settings.shell"),
                            Some(tr("app.terminal_settings.new_tabs_only")),
                            shell,
                            cx,
                            |this, _| {
                                let current = this.shown().shell.clone();
                                let mut entries = vec![check_item(
                                    tr("app.terminal_settings.login_shell"),
                                    current.is_none(),
                                    |s| s.shell = None,
                                )];
                                entries.extend(system_shells().into_iter().map(|path| {
                                    let on = current.as_ref() == Some(&path);
                                    let chosen = path.clone();
                                    check_item(path, on, move |s| s.shell = Some(chosen.clone()))
                                }));
                                entries
                            },
                        ),
                        cx,
                    ))
                    .when(s.shell.is_some(), |d| {
                        d.child(
                            self.scoped(
                                "terminalShellArgs",
                                div()
                                    .px(px(10.))
                                    .py(px(4.))
                                    .flex()
                                    .items_center()
                                    .gap(px(12.))
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .child(tr("app.terminal_settings.shell_args")),
                                    )
                                    .child(
                                        div().flex_1().child(Input::new(&self.shell_args_input)),
                                    ),
                                cx,
                            ),
                        )
                    })
                    .child(self.scoped(
                        "terminalStartDir",
                        choices_row(
                            ("start-dir", tr("app.terminal_settings.start_dir"), None),
                            settings::START_DIRS,
                            s.start_dir,
                            cx,
                            |s, v| s.start_dir = v,
                        ),
                        cx,
                    ))
                    .child(self.scoped(
                        "terminalScrollback",
                        choices_row(
                            (
                                "scrollback",
                                tr("app.terminal_settings.scrollback"),
                                Some(tr("app.terminal_settings.new_tabs_only")),
                            ),
                            settings::SCROLLBACK,
                            s.scrollback,
                            cx,
                            |s, v| s.scrollback = v,
                        ),
                        cx,
                    )),
            )
    }

    fn render_search(&self, cx: &Context<Self>) -> impl IntoElement {
        let body: AnyElement = match &self.search {
            None => note(tr("app.search.searching")).into_any_element(),
            Some(Err(error)) => status_line(error.clone(), true)
                .px(px(10.))
                .into_any_element(),
            Some(Ok(hits)) if hits.is_empty() && self.searched => {
                note(tr("app.search.empty")).into_any_element()
            }
            Some(Ok(hits)) => {
                let mut rows: Vec<AnyElement> = Vec::new();
                let mut last_path: Option<&str> = None;
                for hit in hits {
                    if last_path != Some(hit.path.as_str()) {
                        last_path = Some(hit.path.as_str());
                        rows.push(
                            div()
                                .px(px(10.))
                                .pt(px(8.))
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(hit.path.clone())
                                .into_any_element(),
                        );
                    }
                    let file = self.workspaces[self.active_workspace].root.join(&hit.path);
                    let root = self.workspaces[self.active_workspace].root.clone();
                    let place = format!("{}:{}", hit.path, hit.line);
                    let line_text = hit.text.clone();
                    rows.push(
                        div()
                            .h(px(22.))
                            .px(px(10.))
                            .rounded(px(6.))
                            .hover(|s| s.bg(rgba(0xFFFFFF0F)))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    let open = file.clone();
                                    let mut entries = vec![
                                        item(
                                            tr("common.open_default_app"),
                                            move |_: &mut Self, _, cx| cx.open_with_system(&open),
                                        ),
                                        separator(),
                                        copy_entry(tr("app.search.copy_place"), place.clone()),
                                        copy_entry(tr("app.search.copy_line"), line_text.clone()),
                                    ];
                                    entries.extend(path_entries(
                                        file.clone(),
                                        Some(root.clone()),
                                        tr("common.copy_path"),
                                    ));
                                    this.open_menu(event.position, entries, cx);
                                }),
                            )
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .w(px(32.))
                                    .text_color(theme::text_muted())
                                    .font_family(theme::mono_font())
                                    .child(hit.line.to_string()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_color(theme::text_secondary())
                                    .child(hit.text.clone()),
                            )
                            .into_any_element(),
                    );
                }
                div().flex().flex_col().children(rows).into_any_element()
            }
        };
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(10.))
                    .pt(px(10.))
                    .child(Input::new(&self.search_input)),
            )
            .child(body)
    }

    fn render_agent(&self, cx: &Context<Self>) -> impl IntoElement {
        let tabs = underline_tabs("agent-tabs")
            .mt(px(4.))
            .children(AgentTab::ALL.into_iter().map(|tab| {
                underline_tab(tab.label(), tab == self.agent_tab).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.agent_tab = tab;
                        match tab {
                            AgentTab::Config => this.reload_agent_config(cx),
                            AgentTab::Sessions => this.reload_sessions(cx),
                        }
                        cx.notify();
                    },
                ))
            }));
        let body = match self.agent_tab {
            AgentTab::Config => self.render_agent_config(cx).into_any_element(),
            AgentTab::Sessions => self.render_sessions(cx).into_any_element(),
        };
        div().flex().flex_col().child(tabs).child(body)
    }

    /// 고른 도구(Claude Code·Codex)가 이 폴더에서 읽는 것을 묶음별로 보인다. 묶음은 처음엔 접혀 있다.
    fn render_agent_config(&self, cx: &Context<Self>) -> Div {
        use agent_config::{Tool, text};
        let switch = div()
            .flex()
            .gap(px(2.))
            .p(px(2.))
            .mx(px(10.))
            .mb(px(6.))
            .rounded(px(theme::RADIUS_CONTROL))
            .bg(theme::segment_track())
            .children([Tool::Claude, Tool::Codex].into_iter().map(|tool| {
                let on = tool == self.agent_tool;
                div()
                    .id(SharedString::from(format!("agent-tool-{tool:?}")))
                    .flex_1()
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .text_size(px(theme::TEXT_CAPTION))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if on {
                        rgb(0xFFFFFF)
                    } else {
                        theme::text_secondary()
                    })
                    .when(on, |s| s.bg(theme::segment_on()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.agent_tool = tool;
                        cx.notify();
                    }))
                    .child(tool.label())
            }));
        let root = div().flex().flex_col().child(switch);
        let Some((ws_root, items)) = &self.agent_config else {
            return root.child(note(text::loading()));
        };
        let tool = self.agent_tool;
        let groups = agent_config::panel_groups(items, tool);
        if groups.is_empty() {
            return root.child(note(text::empty()));
        }
        let mut list = div().flex().flex_col().gap(px(1.)).px(px(4.));
        for group in groups {
            let label = group.label;
            let open = self.agent_open.contains(&(tool, label));
            list = list.child(
                div()
                    .id(SharedString::from(format!("agent-group-{tool:?}-{label}")))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(6.))
                    .rounded(px(theme::RADIUS_CONTROL))
                    .relative()
                    .child(crate::motion::hover_fill(rgba(0xFFFFFF0F), 6.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.agent_open.remove(&(tool, label)) {
                            this.agent_open.insert((tool, label));
                        }
                        cx.notify();
                    }))
                    .child(icon(
                        if open {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        },
                        10.,
                        theme::text_muted(),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(theme::TEXT))
                            .font_weight(FontWeight::MEDIUM)
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(px(theme::TEXT_CAPTION))
                            .text_color(theme::text_muted())
                            .child(group.rows.len().to_string()),
                    ),
            );
            if !open {
                continue;
            }
            for row in group.rows {
                let key = (tool, label, row.item.name.clone());
                let shadow_open = self.agent_shadow_open.contains(&key);
                let overrides = (!row.shadowed.is_empty()).then(|| key.clone());
                list = list.child(self.agent_config_row(
                    row.item,
                    overrides,
                    shadow_open,
                    ws_root,
                    cx,
                ));
                if shadow_open {
                    for item in row.shadowed {
                        list = list.child(
                            self.agent_config_row(item, None, false, ws_root, cx)
                                .pl(px(34.))
                                .opacity(0.6),
                        );
                    }
                }
            }
        }
        root.child(list)
    }

    /// 이름과 범위 태그, 짧으면 설명 한 줄. 누르면 파일을 연다.
    /// `overrides`가 있으면 같은 이름을 가린 줄이라 "덮어씀"을 누르면 가려진 것을 펼친다.
    fn agent_config_row(
        &self,
        config: &agent_config::Item,
        overrides: Option<(agent_config::Tool, &'static str, String)>,
        shadow_open: bool,
        root: &Path,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        use agent_config::text;
        let (path, menu_path, root) = (config.path.clone(), config.path.clone(), root.to_owned());
        let id = format!(
            "agent-config-{:?}-{:?}-{}",
            config.scope,
            config.kind,
            config.path.display()
        );
        let tag = |label: &'static str| {
            div()
                .flex_shrink_0()
                .text_size(px(theme::TEXT_CAPTION))
                .text_color(theme::text_muted())
                .child(label)
        };
        div()
            .id(SharedString::from(format!("{id}-{}", config.name)))
            .flex()
            .flex_col()
            .pl(px(22.))
            .pr(px(6.))
            .py(px(4.))
            .rounded(px(theme::RADIUS_CONTROL))
            .relative()
            .child(crate::motion::hover_fill(rgba(0xFFFFFF0F), 6.))
            .on_click(
                cx.listener(move |this, _, window, cx| this.open_config_file(&path, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let open = menu_path.clone();
                    let mut entries = vec![item(
                        tr("app.agent_config.open"),
                        move |this: &mut Self, window, cx| this.open_config_file(&open, window, cx),
                    )];
                    entries.extend(path_entries(
                        menu_path.clone(),
                        Some(root.clone()),
                        tr("common.copy_path"),
                    ));
                    this.open_menu(event.position, entries, cx);
                }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(theme::TEXT_SMALL))
                            .child(config.short_name()),
                    )
                    .when_some(overrides, |d, key| {
                        d.child(
                            div()
                                .id(SharedString::from(format!("{id}-overrides")))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(2.))
                                .text_size(px(theme::TEXT_CAPTION))
                                .text_color(theme::text_secondary())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if !this.agent_shadow_open.remove(&key) {
                                        this.agent_shadow_open.insert(key.clone());
                                    }
                                    cx.notify();
                                }))
                                .child(text::overrides())
                                .child(icon(
                                    if shadow_open {
                                        "chevron-down"
                                    } else {
                                        "chevron-right"
                                    },
                                    9.,
                                    theme::text_muted(),
                                )),
                        )
                    })
                    .child(tag(text::scope(config.scope))),
            )
            .when_some(config.short_detail(), |d, detail| {
                d.child(
                    div()
                        .text_size(px(theme::TEXT_CAPTION))
                        .text_color(theme::text_muted())
                        .truncate()
                        .child(detail.to_owned()),
                )
            })
    }

    fn open_config_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = self.open_file(path, None, true, window, cx) {
            self.alert_at(
                Some(crate::notify::Target::File(path.to_path_buf())),
                tr("common.open_file_failed"),
                format!("{} · {error}", display_path(path)),
                true,
            );
        }
        cx.notify();
    }

    fn render_sessions(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(1.))
            .when(self.sessions.is_empty(), |d| {
                d.child(note(tr("app.sessions.empty")))
            })
            .children(self.sessions.iter().map(|session| {
                let color = match session.agent {
                    Agent::Claude => theme::claude(),
                    Agent::Codex => theme::codex(),
                };
                let mut meta = format!("{} · {}", session.agent.label(), session.workspace);
                if let Some(branch) = &session.branch {
                    meta.push_str(" · ");
                    meta.push_str(branch);
                }
                if let Some(count) = session.messages {
                    meta.push_str(" · ");
                    meta.push_str(&tr_args("app.sessions.messages", &[("count", &count)]));
                }
                let menu_session = session.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .px(px(8.))
                    .py(px(7.))
                    .rounded(px(6.))
                    .hover(|s| s.bg(rgba(0xFFFFFF0F)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            let session = menu_session.clone();
                            let mut entries = Vec::new();
                            if let Some(command) = session.resume_command() {
                                let cwd = session.cwd.clone();
                                entries.push(item(
                                    tr("app.sessions.resume"),
                                    move |this: &mut Self, window, cx| {
                                        this.open_tab_at(
                                            TabKind::Shell,
                                            cwd.clone(),
                                            Some(command.clone()),
                                            window,
                                            cx,
                                        )
                                    },
                                ));
                                entries.push(separator());
                            }
                            entries.push(copy_entry(
                                tr("app.sessions.copy_title"),
                                session.title.clone(),
                            ));
                            entries
                                .push(copy_entry(tr("app.sessions.copy_id"), session.id.clone()));
                            this.open_menu(event.position, entries, cx);
                        }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(div().size(px(7.)).flex_shrink_0().rounded_full().bg(color))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(session.title.clone()),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(11.))
                                    .text_color(theme::text_muted())
                                    .child(sessions::time_ago(session.modified)),
                            ),
                    )
                    .child(
                        div()
                            .pl(px(13.))
                            .text_size(px(11.))
                            .text_color(theme::text_muted())
                            .truncate()
                            .child(meta),
                    )
            }))
    }
}

// ── 하단 상태 줄 ─────────────────────────────────────────────

impl CozzleApp {
    /// 이 터미널에서 지금 도는 에이전트.
    /// Claude Code 네이티브 설치본은 실행 파일 이름이 버전(`~/.local/share/claude/versions/2.1.332`)이라
    /// 프로세스 이름은 `2.1.332`다. 그래서 이름 대신 인자 0과 그 경로도 본다.
    fn terminal_agent(terminal: &Entity<TerminalState>, cx: &App) -> Option<sessions::Agent> {
        let process = terminal.read(cx).foreground()?;
        std::iter::once(process.name())
            .chain(process.argv().iter().map(String::as_str))
            .find_map(sessions::agent_of_word)
    }

    /// 다시 켤 때 복원할 상태를 저장한다.
    fn save_session(&self, cx: &App) {
        crate::browser_data::save_session_cookies();
        crate::session::save(&self.saved_state(cx));
    }

    /// 다시 켤 때 복원할 상태.
    fn saved_state(&self, cx: &App) -> crate::session::Saved {
        let workspaces: Vec<crate::session::SavedWorkspace> = self
            .workspaces
            .iter()
            .map(|ws| crate::session::SavedWorkspace {
                root: ws.root.clone(),
                open: ws.open,
                tabs: ws
                    .tabs
                    .iter()
                    .map(|tab| {
                        let cwd = tab
                            .terminal
                            .as_ref()
                            .and_then(|t| t.read(cx).cwd().map(Path::to_path_buf))
                            .unwrap_or_else(|| tab.cwd.clone());
                        let resume = tab.terminal.as_ref().and_then(|t| {
                            let agent = Self::terminal_agent(t, cx)?;
                            let pid = t.read(cx).foreground().map(|p| p.pid());
                            Some((agent, sessions::resume_id(agent, pid, &cwd)?))
                        });
                        crate::session::SavedTab {
                            kind: tab.kind,
                            title: tab.title.clone(),
                            url: tab
                                .browser
                                .as_ref()
                                .map(|b| b.read(cx).url(cx))
                                .filter(|u| u.starts_with("http")),
                            file: tab.file.clone(),
                            repo: tab.repo.clone(),
                            cwd,
                            resume,
                            preview: tab.preview,
                            cursor: tab.editor.as_ref().map(|e| {
                                let at = e.read(cx).cursor_position();
                                (at.line, at.character)
                            }),
                            restore: Default::default(),
                            pty: Self::host_session(tab),
                        }
                    })
                    .collect(),
            })
            .collect();
        crate::session::Saved {
            workspaces,
            active_workspace: self.active_workspace,
            active_tab: self.active_tab,
            split: self.saved_split(),
            sidebar: Some(crate::session::Side {
                width: self.sidebar_width,
                hidden: self.sidebar_hidden,
            }),
            inspector: Some(crate::session::Side {
                width: self.inspector_width,
                hidden: self.inspector_hidden,
            }),
            panel: Panel::SAVED.iter().position(|&p| p == self.panel),
            settings_tab: SettingsTab::ALL
                .iter()
                .position(|&t| t == self.settings_tab),
            ai_edits_height: self.ai.height,
        }
    }

    /// 화면 확인용(디버그 `dump`): 그리지 않는 터미널도 새 화면을 한 장 내게 한다.
    #[cfg(debug_assertions)]
    pub(crate) fn debug_refresh(&self, cx: &mut App) {
        for terminal in self
            .workspaces
            .iter()
            .flat_map(|ws| &ws.tabs)
            .filter_map(|t| t.terminal.clone())
        {
            terminal.update(cx, |s, cx| {
                s.set_visible(false, cx);
                s.set_visible(true, cx);
            });
        }
    }

    /// 화면 확인용 상태(디버그 `dump-restore`). 화면을 찍지 않고 탭·터미널 줄·편집 글을 본다.
    #[cfg(debug_assertions)]
    pub(crate) fn restore_dump(&self, cx: &App) -> serde_json::Value {
        let tabs = |ws: &Workspace| -> Vec<serde_json::Value> {
            ws.tabs
                .iter()
                .map(|tab| {
                    let terminal = tab.terminal.as_ref().map(|t| t.read(cx));
                    serde_json::json!({
                        "id": tab.id,
                        "kind": crate::session::kind_name(tab.kind),
                        "title": tab.title,
                        "cwd": terminal.and_then(|t| t.cwd()).unwrap_or(&tab.cwd),
                        "url": tab.browser.as_ref().map(|b| b.read(cx).url(cx)),
                        "file": tab.file,
                        "dirty": tab.dirty,
                        "recovered": tab.recovered,
                        "foreground": terminal.and_then(|t| t.foreground()).map(|p| p.argv().to_vec()),
                        "rows": terminal.map(|t| t.frame().rows.iter().map(|r| r.text.trim_end().to_owned()).collect::<Vec<_>>()),
                        "editor": tab.editor.as_ref().map(|e| e.read(cx).value().to_string()),
                        "cursor": tab.editor.as_ref().map(|e| { let p = e.read(cx).cursor_position(); [p.line, p.character] }),
                    })
                })
                .collect()
        };
        serde_json::json!({
            "version": env!("CARGO_PKG_VERSION"),
            "pid": std::process::id(),
            "update": self.updater.read(cx).debug_stage(),
            "activeWorkspace": self.active_workspace,
            "activeTab": self.active_tab,
            "split": self.split.is_some(),
            "panel": Panel::SAVED.iter().position(|&p| p == self.panel),
            "settingsTab": SettingsTab::ALL.iter().position(|&t| t == self.settings_tab),
            "workspaces": self.workspaces.iter().map(|ws| serde_json::json!({
                "name": ws.name,
                "root": ws.root,
                "tabs": tabs(ws),
            })).collect::<Vec<_>>(),
        })
    }

    /// 업데이트로 다시 켜면 멈출 터미널 프로그램.
    fn interrupted(&self, cx: &App) -> Vec<crate::update::Interrupted> {
        let mut out = Vec::new();
        for ws in &self.workspaces {
            for tab in &ws.tabs {
                // 호스트에 띄운 터미널은 다시 켜도 그대로 돈다.
                let Some(terminal) = tab
                    .terminal
                    .as_ref()
                    .filter(|_| Self::host_session(tab).is_none())
                else {
                    continue;
                };
                let Some(process) = terminal.read(cx).foreground().filter(|p| !p.is_shell()) else {
                    continue;
                };
                let program = crate::workspace::program_title(process.name(), process.argv())
                    .map_or_else(|| process.name().to_owned(), |(name, _)| name);
                // ponytail: 앱의 PATH로 찾는다. 못 찾으면 절대 경로 그대로 다시 돌린다(그래도 돈다).
                let on_path = |name: &str| {
                    std::env::split_paths(&std::env::var_os("PATH")?)
                        .map(|dir| dir.join(name))
                        .find(|p| p.is_file())
                };
                let rerun = match Self::terminal_agent(terminal, cx) {
                    Some(_) => None,
                    None => {
                        crate::workspace::rerun_command(process.argv(), on_path).or_else(|| {
                            crate::workspace::rerun_command(&[process.name().to_owned()], on_path)
                        })
                    }
                };
                out.push(crate::update::Interrupted {
                    tab: tab.id,
                    place: format!(
                        "{} · {}",
                        ws.name,
                        tab_name(tab).unwrap_or_else(|| tab.kind.label().into())
                    ),
                    program,
                    checked: rerun.is_some(),
                    rerun,
                });
            }
        }
        out
    }

    /// 업데이트로 다시 켠다. 터미널 스크롤백 끝·저장하지 않은 글·다시 돌릴 명령을 restore.json에 남기고 끝낸다.
    /// 복원 파일을 못 쓰면 끝내지 않는다(저장하지 않은 글을 잃지 않게).
    fn restart_for_update(
        &mut self,
        rerun: Vec<(usize, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let terminals: Vec<(usize, Entity<TerminalState>)> = self
            .workspaces
            .iter()
            .flat_map(|ws| &ws.tabs)
            .filter_map(|t| Some((t.id, t.terminal.clone()?)))
            .collect();
        cx.spawn_in(window, async move |this, cx| {
            let mut scrollback = std::collections::HashMap::new();
            for (id, terminal) in terminals {
                let lines = term_find::tail(&terminal, crate::session::SCROLLBACK_LINES, cx).await;
                scrollback.insert(id, lines);
            }
            let _ = this.update(cx, |this, cx| {
                let mut saved = this.saved_state(cx);
                for (ws, saved_ws) in this.workspaces.iter().zip(&mut saved.workspaces) {
                    for (tab, saved_tab) in ws.tabs.iter().zip(&mut saved_ws.tabs) {
                        let restore = &mut saved_tab.restore;
                        restore.scrollback = scrollback.remove(&tab.id).unwrap_or_default();
                        if tab.dirty {
                            restore.buffer =
                                tab.editor.as_ref().map(|e| e.read(cx).value().to_string());
                        }
                        if saved_tab.resume.is_none() {
                            restore.rerun = rerun
                                .iter()
                                .find(|(id, _)| *id == tab.id)
                                .map(|(_, c)| c.clone());
                        }
                    }
                }
                match crate::session::save_with_restore(&saved) {
                    Ok(()) => {
                        this.discard_all();
                        // 터미널 호스트의 셸은 끝내지 않고 둔다. 다시 켠 앱이 다시 붙는다.
                        #[cfg(unix)]
                        crate::pty_client::DETACH.store(true, std::sync::atomic::Ordering::Relaxed);
                        cx.quit();
                    }
                    Err(error) => {
                        this.alert_at(
                            Some(crate::notify::Target::Update),
                            tr("app.alert.restore_failed"),
                            error.to_string(),
                            true,
                        );
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn restore_session(&mut self, saved: &crate::session::Saved) {
        if let Some(&panel) = saved.panel.and_then(|i| Panel::SAVED.get(i)) {
            self.panel = panel;
        }
        if let Some(&tab) = saved.settings_tab.and_then(|i| SettingsTab::ALL.get(i)) {
            self.settings_tab = tab;
        }
        if let Some(side) = saved.sidebar {
            self.sidebar_width = side.width.clamp(SIDE_MIN, SIDE_MAX);
            self.sidebar_hidden = side.hidden;
        }
        if let Some(side) = saved.inspector {
            self.inspector_width = side.width.clamp(INSPECTOR_MIN, SIDE_MAX);
            self.inspector_hidden = side.hidden;
        }
        self.ai.height = saved.ai_edits_height;
        let saved_split = saved.split.as_ref();
        let mut split_ids = [None, None];
        let mut second_ids = std::collections::BTreeSet::new();
        for (w, ws) in saved.workspaces.iter().enumerate() {
            if !ws.root.is_dir() {
                continue;
            }
            let mut workspace = Workspace::open(ws.root.clone());
            workspace.open = ws.open;
            if !ws.tabs.is_empty() {
                workspace.tabs = ws
                    .tabs
                    .iter()
                    .enumerate()
                    // 그새 지워진 파일의 편집 탭·서브에이전트 보기는 되살리지 않는다.
                    // 저장하지 않은 글이 있는 편집 탭은 파일이 없어도 되살린다.
                    .filter(|(_, saved)| {
                        !matches!(saved.kind, TabKind::Editor | TabKind::Subagent)
                            || saved.file.as_ref().is_some_and(|f| f.is_file())
                            || (saved.kind == TabKind::Editor && saved.restore.buffer.is_some())
                    })
                    .map(|(index, saved)| {
                        let cwd = if saved.cwd.is_dir() {
                            saved.cwd.clone()
                        } else {
                            ws.root.clone()
                        };
                        let mut tab = crate::workspace::Tab::new(saved.kind, cwd);
                        tab.title = saved.title.clone();
                        tab.url = saved.url.clone();
                        tab.file = saved.file.clone();
                        tab.preview = saved.preview;
                        tab.markdown_view =
                            saved.file.as_deref().is_some_and(code_editor::is_markdown);
                        tab.repo = saved.repo.clone();
                        tab.startup = saved
                            .resume
                            .as_ref()
                            .and_then(|(agent, id)| crate::session::resume_command(*agent, id))
                            .or_else(|| saved.restore.rerun.as_ref().map(|c| format!("{c}\n")));
                        tab.replay = saved.restore.scrollback.clone();
                        tab.recovered = saved.restore.buffer.clone();
                        tab.cursor = saved.cursor;
                        tab.pty = saved.pty;
                        if let Some(split) = saved_split.filter(|s| s.workspace == w) {
                            for (pane, &at) in split.panes.iter().enumerate() {
                                if at == index {
                                    split_ids[pane] = Some(tab.id);
                                }
                            }
                            if split.second.contains(&index) {
                                second_ids.insert(tab.id);
                            }
                        }
                        tab
                    })
                    .collect();
            }
            self.workspaces.push(workspace);
        }
        if self.workspaces.is_empty() {
            self.workspaces
                .extend(std::env::current_dir().ok().map(Workspace::open));
        }
        self.active_workspace = saved
            .active_workspace
            .min(self.workspaces.len().saturating_sub(1));
        let tabs = self
            .workspaces
            .get(self.active_workspace)
            .map_or(0, |ws| ws.tabs.len());
        self.active_tab = saved.active_tab.min(tabs.saturating_sub(1));
        if let (Some(split), [Some(first), Some(second)]) = (saved_split, split_ids) {
            self.split = Some(split::Split::new(
                [first, second],
                second_ids,
                split.active,
                split.down,
                split.ratio,
            ));
        }
    }

    /// 에이전트가 돌고 설정이 켜져 있으면 잠자기를 막고, 아니면 푼다.
    /// macOS는 caffeinate, Linux는 systemd-inhibit를 쓴다. cozzle이 죽으면 함께 끝난다.
    // ponytail: Windows는 아직 막지 않는다. 필요하면 SetThreadExecutionState를 부를 것.
    fn update_awake(&mut self, cx: &App) {
        let (claude, codex) = self.running_agents(cx);
        let need = self.settings.keep_awake && (claude.is_some() || codex.is_some());
        if need == self.awake.is_some() {
            return;
        }
        if let Some(mut child) = self.awake.take() {
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        let pid = std::process::id().to_string();
        let command = if cfg!(target_os = "macos") {
            std::process::Command::new("caffeinate")
                .args(["-dims", "-w", &pid])
                .spawn()
        } else if cfg!(target_os = "linux") {
            std::process::Command::new("systemd-inhibit")
                .args([
                    "--what=idle:sleep",
                    "--who=cozzle",
                    "--why=에이전트 작업 중",
                    "sleep",
                    "infinity",
                ])
                .spawn()
        } else {
            return;
        };
        self.awake = command.ok();
    }

    /// cozzle 터미널에서 지금 도는 에이전트의 (프로세스 번호, 작업 폴더). (Claude Code, Codex)
    /// 여러 터미널에서 돌면 지금 보고 있는 탭을 먼저 고른다.
    fn running_agents(&self, cx: &App) -> (Option<RunningAgent>, Option<RunningAgent>) {
        let active = self
            .workspaces
            .get(self.active_workspace)
            .and_then(|ws| ws.tabs.get(self.active_tab));
        let mut found = (None, None);
        for tab in active
            .into_iter()
            .chain(self.workspaces.iter().flat_map(|ws| &ws.tabs))
        {
            let Some(terminal) = &tab.terminal else {
                continue;
            };
            let slot = match Self::terminal_agent(terminal, cx) {
                Some(sessions::Agent::Claude) => &mut found.0,
                Some(sessions::Agent::Codex) => &mut found.1,
                None => continue,
            };
            if slot.is_none() {
                let state = terminal.read(cx);
                *slot = Some((
                    state.foreground().map(|p| p.pid()),
                    state
                        .cwd()
                        .map_or_else(|| tab.cwd.clone(), Path::to_path_buf),
                ));
            }
        }
        found
    }

    fn render_status_bar(&self, cx: &App) -> impl IntoElement {
        let (claude, codex) = self.running_agents(cx);
        let (claude_on, codex_on) = (claude.is_some(), codex.is_some());
        let now = unix_now();
        let used = self.settings.usage_display == "used";
        let agent = |name: &'static str, color: Rgba, usage: &AgentUsage| {
            let model = usage.model.as_deref().map(display_model);
            let hint = usage::missing_model_window(usage).map(|family| {
                let mut family = family.to_owned();
                family[..1].make_ascii_uppercase();
                tr_args("app.usage.model_hint", &[("model", &family)])
            });
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                // 점 대신 탭에서 쓰는 그 프로그램 아이콘을 쓴다.
                .child(icon(
                    crate::icons::program(&name.to_ascii_lowercase()).map_or("terminal", |i| i.0),
                    12.,
                    color,
                ))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text())
                        .child(name),
                )
                .children(model.map(|model| {
                    // 자기 한도를 상태 줄에서 못 읽는 모델(Fable 등)은 확인할 곳만 도움말로 알린다.
                    div()
                        .id(SharedString::from(format!("usage-model-{name}")))
                        .text_color(theme::text_muted())
                        .child(model)
                        .when_some(hint, |d, hint| {
                            d.tooltip(move |_, cx| cx.new(|_| Tip(hint.clone().into())).into())
                        })
                }))
                .children(gauges(usage, now, used).into_iter().map(|g| {
                    let tip = g.tip.clone();
                    div()
                        .id(SharedString::from(format!("usage-{name}-{}", g.label)))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(div().text_color(theme::text_muted()).child(g.label))
                        // 숫자는 배터리 안에. 색은 모드와 상관없이 남은 양으로 정한다.
                        .child(crate::motion::battery(
                            (g.value / 100.) as f32,
                            theme::gauge(g.left),
                            format!("{:.0}", g.value),
                        ))
                        .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone().into())).into())
                }))
        };
        div()
            .h(px(STATUS_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(24.))
            .px(px(14.))
            .bg(theme::sidebar())
            .border_t_1()
            .border_color(theme::border())
            .text_size(px(11.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(24.))
                    // 에이전트가 cozzle 터미널에서 돌 때만 보인다.
                    .when(claude_on, |d| {
                        d.child(agent("Claude", theme::claude(), &self.usage.claude))
                    })
                    .when(codex_on, |d| {
                        d.child(agent("Codex", theme::codex(), &self.usage.codex))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_w(px(0.))
                    .child(icon("folder", 13., theme::accent()))
                    .child(
                        div()
                            .font_family(theme::mono_font())
                            .text_color(theme::text_secondary())
                            .truncate()
                            .child(self.active_cwd().map(display_path).unwrap_or_default()),
                    ),
            )
    }
}

/// 상태 줄의 사용량 하나: 짧은 이름, 남은 비율(%), 보일 값(%, 남은 양 또는 사용한 양),
/// 도움말(이름·보일 값·초기화까지). 도움말은 어느 쪽 값인지 밝힌다.
struct Gauge {
    label: String,
    left: f64,
    value: f64,
    tip: String,
}

/// 한도 순서대로, 끝에 컨텍스트. `used`면 사용한 양을 보인다.
fn gauges(usage: &AgentUsage, now: u64, used: bool) -> Vec<Gauge> {
    let (window_key, context_key, arg) = if used {
        ("app.usage.window_used", "app.usage.context_used", "used")
    } else {
        ("app.usage.window_left", "app.usage.context_left", "left")
    };
    let percent = |value: f64| format!("{value:.0}");
    let mut out: Vec<Gauge> = usage
        .limits
        .iter()
        .map(|limit| {
            let label = limit.label();
            let value = usage::shown(limit.left, used);
            let mut tip = tr_args(window_key, &[("window", &label), (arg, &percent(value))]);
            if let Some(at) = limit.resets_at {
                tip = format!("{tip} · {}", usage::resets_in(at, now));
            }
            Gauge {
                label,
                left: limit.left,
                value,
                tip,
            }
        })
        .collect();
    if let Some(left) = usage.context_left {
        let value = usage::shown(left, used);
        out.push(Gauge {
            label: tr("app.usage.context").into(),
            left,
            value,
            tip: tr_args(context_key, &[(arg, &percent(value))]),
        });
    }
    out
}

fn display_model(model: &str) -> String {
    model.trim_start_matches("claude-").to_owned()
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl CozzleApp {
    /// `COZZLE_TEST_INPUT`의 `dump`: 상태 줄 왼쪽에 그리는 에이전트와 남은 양 막대.
    #[cfg(debug_assertions)]
    pub(crate) fn dump_status_bar(&self, cx: &App) -> serde_json::Value {
        let (claude, codex) = self.running_agents(cx);
        let now = unix_now();
        let used = self.settings.usage_display == "used";
        let hex = |c: Rgba| {
            format!(
                "#{:02X}{:02X}{:02X}",
                (c.r * 255.).round() as u8,
                (c.g * 255.).round() as u8,
                (c.b * 255.).round() as u8
            )
        };
        let agent = |name: &str, on: bool, usage: &AgentUsage| {
            serde_json::json!({
                "agent": name,
                "visible": on,
                "model": usage.model.as_deref().map(display_model),
                "model_hint": usage::missing_model_window(usage),
                "gauges": gauges(usage, now, used).iter().map(|g| serde_json::json!({
                    "label": g.label,
                    "percent": format!("{:.0}", g.value),
                    "fill": (g.value / 100.).clamp(0., 1.),
                    "color": hex(theme::gauge(g.left)),
                    "tip": g.tip,
                })).collect::<Vec<_>>(),
            })
        };
        serde_json::json!([
            agent("Claude", claude.is_some(), &self.usage.claude),
            agent("Codex", codex.is_some(), &self.usage.codex),
        ])
    }
}

/// 설정의 브라우저 탭.
impl CozzleApp {
    /// 브라우저 설정을 바꿔 저장하고 열린 브라우저 탭에 반영한다.
    fn set_browser_settings(
        &mut self,
        change: impl FnOnce(&mut crate::settings::BrowserSettings),
        cx: &mut Context<Self>,
    ) {
        self.change_settings(cx, |s| change(&mut s.browser));
    }

    /// 열린 브라우저 탭 아무거나. 사이트 데이터는 모든 탭이 같은 저장소라 하나로 지운다.
    fn any_browser(&self) -> Option<Entity<Browser>> {
        self.workspaces
            .iter()
            .flat_map(|ws| &ws.tabs)
            .find_map(|tab| tab.browser.clone())
    }

    fn clear_site_data(&mut self, cx: &mut Context<Self>) {
        self.confirm_clear_site_data = false;
        match self.any_browser() {
            Some(browser) => match browser.read(cx).clear_site_data(cx) {
                Ok(()) => self.alert(
                    tr("app.site_data.cleared"),
                    tr("app.site_data.cleared_detail"),
                    false,
                ),
                Err(error) => self.alert(tr("app.site_data.clear_failed"), error.to_string(), true),
            },
            None => self.alert(
                tr("app.site_data.clear_failed"),
                tr("app.site_data.need_browser"),
                true,
            ),
        }
        cx.notify();
    }

    fn render_browser_settings(&self, cx: &Context<Self>) -> Div {
        use crate::browser::Device;
        use crate::settings::{SearchEngine, ZOOM_STEPS};

        let browser = &self.shown().browser;
        let row = |title: &'static str| {
            div()
                .px(px(10.))
                .py(px(6.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(title)
        };
        let chip = |id: SharedString, label: SharedString, on: bool| {
            div()
                .id(id)
                .h(px(26.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .text_size(px(12.))
                .when(on, |d| d.bg(theme::accent()))
                .when(!on, |d| {
                    d.bg(theme::selection())
                        .hover(|s| s.bg(theme::segment_on()))
                })
                .child(label)
        };
        let chips = || div().flex().flex_wrap().gap(px(4.));

        let search = chips().children(SearchEngine::ALL.into_iter().map(|engine| {
            chip(
                format!("search-{}", engine.name()).into(),
                engine.label().into(),
                engine == browser.search,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_browser_settings(|b| b.search = engine, cx)
            }))
        }));

        let current = self
            .active_browser()
            .map(|b| b.read(cx).url(cx))
            .filter(|url| url.starts_with("http://") || url.starts_with("https://"));
        let start = chips()
            .child(
                chip(
                    "start-blank".into(),
                    tr("app.browser_settings.blank_page").into(),
                    browser.start_page.is_none(),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.set_browser_settings(|b| b.start_page = None, cx)
                })),
            )
            .children(
                browser
                    .start_page
                    .clone()
                    .map(|url| chip("start-url".into(), url.into(), true)),
            )
            .children(
                current
                    .filter(|url| browser.start_page.as_ref() != Some(url))
                    .map(|url| {
                        chip(
                            "start-current".into(),
                            tr("app.browser_settings.use_current").into(),
                            false,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let url = url.clone();
                            this.set_browser_settings(|b| b.start_page = Some(url), cx)
                        }))
                    }),
            );

        let device = chips().children(Device::ALL.into_iter().map(|device| {
            chip(
                format!("default-device-{}", device.name()).into(),
                device.label().into(),
                device.name() == browser.device,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_browser_settings(|b| b.device = device.name().into(), cx)
            }))
        }));

        let zoom = chips().children(ZOOM_STEPS.into_iter().map(|step| {
            chip(
                format!("zoom-{step}").into(),
                format!("{:.0}%", step * 100.).into(),
                (step - browser.zoom).abs() < 0.001,
            )
            .on_click(
                cx.listener(move |this, _, _, cx| this.set_browser_settings(|b| b.zoom = step, cx)),
            )
        }));

        let clear = if self.confirm_clear_site_data {
            chips()
                .child(
                    chip(
                        "clear-site-data-confirm".into(),
                        tr("app.clear_all").into(),
                        false,
                    )
                    .bg(theme::deleted())
                    .on_click(cx.listener(|this, _, _, cx| this.clear_site_data(cx))),
                )
                .child(
                    chip(
                        "clear-site-data-cancel".into(),
                        tr("common.cancel").into(),
                        false,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.confirm_clear_site_data = false;
                        cx.notify();
                    })),
                )
        } else {
            chips().child(
                chip(
                    "clear-site-data".into(),
                    tr("app.site_data.clear").into(),
                    false,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.confirm_clear_site_data = true;
                    cx.notify();
                })),
            )
        };

        div()
            .flex()
            .flex_col()
            .child(self.scoped(
                "browser.searchEngine",
                row(tr("app.browser_settings.search_engine")).child(search),
                cx,
            ))
            .child(self.scoped(
                "browser.startPage",
                row(tr("app.browser_settings.start_page")).child(start),
                cx,
            ))
            .child(self.scoped(
                "browser.device",
                row(tr("app.browser_settings.device")).child(device),
                cx,
            ))
            .child(self.scoped(
                "browser.zoom",
                row(tr("app.browser_settings.zoom")).child(zoom),
                cx,
            ))
            .child(self.scoped(
                "browser.externalLinks",
                toggle_row(
                    "external-links",
                    tr("app.browser_settings.external_links"),
                    "",
                    browser.external_links,
                    cx.listener(|this, _, _, cx| {
                        this.set_browser_settings(|b| b.external_links = !b.external_links, cx)
                    }),
                ),
                cx,
            ))
            .child(self.logins_panel.clone())
            .child(self.scoped(
                "browser.agentLoginConfirm",
                toggle_row(
                    "agent-login-confirm",
                    tr("app.browser_settings.agent_login_confirm"),
                    tr("app.browser_settings.agent_login_confirm_detail"),
                    browser.agent_login_confirm,
                    cx.listener(|this, _, _, cx| {
                        this.set_browser_settings(
                            |b| b.agent_login_confirm = !b.agent_login_confirm,
                            cx,
                        )
                    }),
                ),
                cx,
            ))
            .child(
                row(tr("app.site_data.title"))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme::text_muted())
                            .child(if self.confirm_clear_site_data {
                                tr("app.site_data.confirm_detail")
                            } else {
                                tr("app.site_data.detail")
                            }),
                    )
                    .child(clear),
            )
            .children(self.settings_error.clone().map(|e| {
                status_line(
                    tr_args("common.settings_save_failed", &[("error", &e)]),
                    true,
                )
                .px(px(10.))
            }))
    }
}

/// 설정 범위 화면의 말. 다른 곳(번역 키)으로 옮기기 쉽게 한 곳에 둔다.
/// 범위 이름은 둘뿐이다: "이 프로젝트"(`.cozzle/settings.json`)와 "모든 프로젝트"(`~/.config/cozzle/settings.json`).
mod scope_words {
    use crate::i18n::tr;

    pub fn save_to() -> &'static str {
        tr("app.scope_words.save_to")
    }
    pub fn project() -> &'static str {
        tr("app.scope_words.project")
    }
    pub fn all() -> &'static str {
        tr("app.scope_words.all")
    }
    pub fn reset() -> &'static str {
        tr("app.scope_words.reset")
    }
    pub fn created() -> &'static str {
        tr("app.scope_words.created")
    }
    pub fn show() -> &'static str {
        tr("app.scope_words.show")
    }
    pub fn saved_all() -> &'static str {
        tr("app.scope_words.saved_all")
    }
    pub fn project_wins() -> &'static str {
        tr("app.scope_words.project_wins")
    }
    pub fn save_failed() -> &'static str {
        tr("app.scope_words.save_failed")
    }
    pub fn read_failed() -> &'static str {
        tr("app.scope_words.read_failed")
    }
    pub fn save_to_all() -> &'static str {
        tr("app.scope_words.save_to_all")
    }
}

/// 설정을 바꾼 뒤 몇 초 보이는 한마디. `key`가 없으면 화면 위(파일을 만듦)에 보인다.
struct SettingsNotice {
    key: Option<String>,
    text: &'static str,
    id: usize,
}

/// 설정의 사용자·워크스페이스 범위.
impl CozzleApp {
    /// 바꾼 값을 저장할 곳. 워크스페이스가 열려 있으면 기본은 이 프로젝트(`.cozzle/settings.json`)다.
    fn settings_scope(&self) -> settings::Scope {
        let Some(ws) = self.workspaces.get(self.active_workspace) else {
            return settings::Scope::User;
        };
        ws.settings_scope.unwrap_or(settings::Scope::Workspace)
    }

    /// 저장할 곳만 바꾼다. 파일은 만들지 않는다(프로젝트 값이 처음 생길 때 만든다).
    fn choose_settings_scope(&mut self, scope: settings::Scope, cx: &mut Context<Self>) {
        self.reload_settings(cx);
        self.settings_error = None;
        if let Some(ws) = self.workspaces.get_mut(self.active_workspace) {
            ws.settings_scope = Some(scope);
        }
        cx.notify();
    }

    /// 설정 화면에 보일 값. 저장할 곳과 상관없이 늘 실제로 쓰이는 값(프로젝트 값이 앞선다).
    fn shown(&self) -> &Settings {
        &self.settings
    }

    /// 설정 화면 맨 위: 바꾼 값을 저장할 곳을 고르는 단추와, 파일을 만들었거나 못 쓸 때의 한 줄.
    fn render_scope_switch(&self, cx: &Context<Self>) -> Div {
        use scope_words as w;
        let Some(ws) = self.workspaces.get(self.active_workspace) else {
            return div();
        };
        if self.settings_tab == SettingsTab::Permissions {
            return div();
        }
        // 단축키·확장·언어는 설정 파일 범위가 없다. 늘 모든 프로젝트다.
        let locked = matches!(
            self.settings_tab,
            SettingsTab::Shortcuts | SettingsTab::Extensions | SettingsTab::Language
        );
        let scope = self.settings_scope();
        let control = if locked {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(theme::TEXT_SMALL))
                .text_color(theme::text_muted())
                .child(icon("lock", 12., theme::text_muted()))
                .child(w::all())
        } else {
            let name = ws.name.clone();
            div().child(
                div()
                    .id("save-target")
                    .h(px(theme::CONTROL_H))
                    .pl(px(8.))
                    .pr(px(4.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .rounded(px(theme::RADIUS_CONTROL))
                    .bg(theme::control())
                    .hover(|d| d.bg(theme::control_hover()))
                    .text_size(px(theme::TEXT_SMALL))
                    .child(match scope {
                        settings::Scope::Workspace => w::project(),
                        settings::Scope::User => w::all(),
                    })
                    .child(icon("chevrons-up-down", 12., theme::text_secondary()))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        let entry = |to: settings::Scope, label: String| {
                            let mark = if scope == to { "✓" } else { "  " };
                            item(format!("{mark}  {label}"), move |this: &mut Self, _, cx| {
                                this.choose_settings_scope(to, cx)
                            })
                        };
                        let entries = vec![
                            entry(
                                settings::Scope::Workspace,
                                format!("{} · {name}", w::project()),
                            ),
                            entry(settings::Scope::User, w::all().into()),
                        ];
                        this.open_menu(event.position(), entries, cx);
                    })),
            )
        };
        let created = self
            .settings_notice
            .as_ref()
            .filter(|n| n.key.is_none() && !locked)
            .map(|n| {
                let root = ws.root.clone();
                crate::motion::appear(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(theme::TEXT_CAPTION))
                        .text_color(theme::text_secondary())
                        .child(n.text)
                        .child(
                            div()
                                .id("settings-file-show")
                                .text_color(theme::accent())
                                .hover(|d| d.underline())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let file = settings::workspace_file(&root);
                                    if let Err(e) = this.open_file(&file, None, false, window, cx) {
                                        this.settings_error = Some(e);
                                    }
                                    cx.notify();
                                }))
                                .child(w::show()),
                        ),
                    ("settings-notice", n.id),
                    crate::motion::FADE,
                )
            });
        // 프로젝트 파일을 읽거나 쓰지 못하면 저장을 막고, 모든 프로젝트에 저장할지는 사용자가 고르게 한다.
        let problem = (scope == settings::Scope::Workspace && !locked)
            .then(|| {
                ws.settings
                    .error
                    .clone()
                    .map(|e| format!("{}: {e}", w::read_failed()))
                    .or_else(|| self.settings_error.clone())
            })
            .flatten();
        div()
            .px(px(18.))
            .pt(px(6.))
            .pb(px(4.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .h(px(theme::ROW_H))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    // 파일을 만들면 몇 초 동안 제목 자리에 알린다. 아래 줄이 밀리지 않는다.
                    .child(created.map_or_else(
                        || {
                            div()
                                .text_size(px(theme::TEXT_SMALL))
                                .text_color(theme::text_secondary())
                                .child(w::save_to())
                                .into_any_element()
                        },
                        IntoElement::into_any_element,
                    ))
                    .child(control),
            )
            .children(problem.map(|e| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(status_line(e, true))
                    .child(
                        div()
                            .id("save-to-user")
                            .text_size(px(theme::TEXT_CAPTION))
                            .text_color(theme::accent())
                            .hover(|d| d.underline())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.choose_settings_scope(settings::Scope::User, cx)
                            }))
                            .child(w::save_to_all()),
                    )
            }))
    }

    /// 설정 한 줄 밑에 그 값이 어디서 왔는지 붙인다. `key`는 settings.json의 키(브라우저는 `browser.zoom`처럼).
    /// 이 프로젝트 값이면 파란 점과 "이 프로젝트". 지우기는 마우스를 올리면 보인다(모든 프로젝트에 저장 중이면 늘 보인다).
    /// 프로젝트 파일에 둘 수 없는 항목은 자물쇠와 "모든 프로젝트".
    fn scoped(&self, key: &'static str, row: impl IntoElement, cx: &Context<Self>) -> Div {
        use scope_words as w;
        let base = div().flex().flex_col().child(row);
        let line = || {
            div()
                .px(px(10.))
                .mt(px(-4.))
                .pb(px(6.))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(theme::TEXT_CAPTION))
        };
        let notice_here = self
            .settings_notice
            .as_ref()
            .is_some_and(|n| n.key.as_deref() == Some(key));
        // Ghostty 값으로 채운 줄. cozzle에서 정한 값(이 프로젝트 포함)이 있으면 이 표시는 없다.
        if self.shown().from_ghostty.contains(key) && !notice_here {
            return base.child(
                line()
                    .text_color(theme::accent())
                    .child(
                        div()
                            .flex_shrink_0()
                            .size(px(6.))
                            .rounded_full()
                            .bg(theme::accent()),
                    )
                    .child("Ghostty"),
            );
        }
        let Some(ws) = self.workspaces.get(self.active_workspace) else {
            return base;
        };
        if settings::user_only(key) {
            return base.child(
                line()
                    .gap(px(4.))
                    .text_color(theme::text_muted())
                    .child(icon("lock", 11., theme::text_muted()))
                    .child(w::all()),
            );
        }
        let overridden = ws.settings.has(key);
        let notice = self
            .settings_notice
            .as_ref()
            .filter(|n| n.key.as_deref() == Some(key));
        if !overridden && notice.is_none() {
            return base;
        }
        let always = self.settings_scope() == settings::Scope::User || notice.is_some();
        // 프로젝트 값이 있는 줄의 한마디("이 프로젝트 값이 우선")는 "이 프로젝트" 자리에 바꿔 넣는다.
        let label = |text: &'static str| match notice {
            Some(n) => crate::motion::appear(
                div().child(text),
                ("settings-notice", n.id),
                crate::motion::FADE,
            )
            .into_any_element(),
            None => div().child(text).into_any_element(),
        };
        let tag = line()
            .when(overridden, |d| {
                d.text_color(theme::accent())
                    .child(
                        div()
                            .flex_shrink_0()
                            .size(px(6.))
                            .rounded_full()
                            .bg(theme::accent()),
                    )
                    .child(label(notice.map_or(w::project(), |n| n.text)))
                    .child(
                        div()
                            .id(key)
                            .ml(px(2.))
                            .text_color(theme::text_muted())
                            .hover(|d| d.text_color(theme::text()).underline())
                            .when(!always, |d| d.invisible().group_hover(key, |s| s.visible()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.reset_workspace_setting(key, cx)
                            }))
                            .child(w::reset()),
                    )
            })
            .when(!overridden, |d| {
                d.text_color(theme::text_secondary())
                    .children(notice.map(|n| label(n.text)))
            });
        base.group(key).child(tag)
    }
}

/// 클립보드를 터미널에 어떻게 붙일지.
#[derive(Debug, PartialEq)]
enum PasteKind {
    /// 글: 터미널 기본 붙여넣기.
    Text,
    /// 여러 줄 글: 먼저 묻는다(글, 줄 수).
    Ask(String, usize),
    /// 파일: 셸에서 쓸 수 있게 따옴표로 감싼 경로.
    Paths(String),
    /// 이미지: Ctrl+V를 보내 앞 프로그램(Claude Code 등)이 클립보드 이미지를 직접 읽게 한다.
    Image,
}

/// 글자가 없는 클립보드(스크린샷 이미지, Finder에서 복사한 파일)는 터미널 기본 붙여넣기가 아무것도
/// 보내지 않아 따로 붙인다. `warn`이면 두 줄 이상 글은 먼저 묻는다.
/// `ClipboardItem::text`는 글이 없으면 파일 경로를 구분 없이 이어 붙여 돌려주므로 글 항목이 있는지로 가른다.
fn paste_kind(item: &ClipboardItem, warn: bool) -> PasteKind {
    let has_text = item
        .entries()
        .iter()
        .any(|e| matches!(e, ClipboardEntry::String(s) if !s.text().is_empty()));
    let text = item.text().filter(|_| has_text);
    let Some(text) = text else {
        let mut paths = Vec::new();
        let mut image = false;
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(_) => image = true,
                ClipboardEntry::ExternalPaths(list) => paths.extend(
                    list.paths()
                        .iter()
                        .map(|p| shell_quote(&p.to_string_lossy())),
                ),
                ClipboardEntry::String(_) => {}
            }
        }
        return match (paths.is_empty(), image) {
            (false, _) => PasteKind::Paths(paths.join(" ")),
            (true, true) => PasteKind::Image,
            (true, false) => PasteKind::Text,
        };
    };
    let lines = text.trim_end().lines().count();
    if warn && lines >= 2 {
        PasteKind::Ask(text, lines)
    } else {
        PasteKind::Text
    }
}

/// 셸이 한 낱말로 읽게 작은따옴표로 감싼다.
fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn closes_idle_tabs_without_asking() {
        // (번호, 저장 안 함, 프로그램이 돎). 쉬는 셸은 돎이 아니다(터미널이 정한다).
        let tabs = [(1, false, false), (2, true, true), (3, false, true)];
        assert_eq!(super::split_confirm(&tabs[..1], true), (vec![], vec![]));
        assert_eq!(super::split_confirm(&tabs, true), (vec![2], vec![3]));
        // 프로그램 확인을 끄면 저장 안 한 탭만 묻는다.
        assert_eq!(super::split_confirm(&tabs, false), (vec![2], vec![]));
        // 테스트 언어는 한국어다(`i18n::set` 전).
        assert_eq!(super::workspace_close_detail(3, 0), "탭 3개가 닫힙니다.");
        assert_eq!(
            super::workspace_close_detail(3, 1),
            "탭 3개가 닫힙니다. 그중 1개에서 도는 프로그램도 멈춥니다."
        );
    }

    #[test]
    fn quotes_paths_for_the_shell() {
        assert_eq!(super::shell_quote("/a b/it's.png"), r"'/a b/it'\''s.png'");
    }

    #[test]
    fn git_status_letters_colors_and_tips() {
        use super::{folder_dot_tip, status_mark};
        use crate::theme;
        let got: Vec<_> = "MAUDRCI"
            .chars()
            .map(|c| {
                let (letter, color, key) = status_mark(c);
                (letter, color, key)
            })
            .collect();
        assert_eq!(
            got,
            [
                ("M", theme::modified(), "files.status.modified"),
                ("A", theme::added(), "files.status.added"),
                ("U", theme::added(), "files.status.untracked"),
                ("D", theme::deleted(), "files.status.deleted"),
                ("R", theme::added(), "files.status.renamed"),
                ("C", theme::deleted(), "files.status.conflict"),
                ("I", theme::text_muted(), "files.status.ignored"),
            ]
        );
        assert_eq!(folder_dot_tip(None), "files.status.contains");
        assert_eq!(folder_dot_tip(Some('U')), "files.status.untracked");
        // 모든 도움말 키에 글이 있다(없으면 키가 그대로 보인다).
        for key in got.iter().map(|g| g.2).chain(["files.status.contains"]) {
            assert_ne!(crate::i18n::tr(key), key);
        }
    }

    #[test]
    fn picks_how_to_paste_the_clipboard() {
        use super::{PasteKind, paste_kind};
        use gpui_kit::{ClipboardEntry, ClipboardItem, ExternalPaths, Image, ImageFormat};
        let text = ClipboardItem::new_string("a\nb\n".into());
        assert_eq!(paste_kind(&text, true), PasteKind::Ask("a\nb\n".into(), 2));
        assert_eq!(paste_kind(&text, false), PasteKind::Text);
        let one = ClipboardItem::new_string("ls\n".into());
        assert_eq!(paste_kind(&one, true), PasteKind::Text);
        let image = ClipboardItem::from(Image::from_bytes(ImageFormat::Png, vec![1]));
        assert_eq!(paste_kind(&image, true), PasteKind::Image);
        let files = ClipboardItem::from(ClipboardEntry::ExternalPaths(ExternalPaths(
            ["/a b.png".into(), "/c".into()].into_iter().collect(),
        )));
        assert_eq!(
            paste_kind(&files, true),
            PasteKind::Paths("'/a b.png' '/c'".into())
        );
    }

    // `gpui_kit::*`의 `test`와 겹치지 않게 필요한 것만 가져온다.
    use super::{INSPECTOR_MIN, SIDE_MAX, SIDE_MIN, SIDE_SNAP, side_width};

    #[test]
    fn side_width_clamps_and_snaps() {
        assert_eq!(side_width(300., SIDE_MIN, 1000.), Some(300.));
        assert_eq!(side_width(150., SIDE_MIN, 1000.), Some(SIDE_MIN));
        assert_eq!(side_width(150., INSPECTOR_MIN, 1000.), Some(INSPECTOR_MIN));
        assert_eq!(side_width(900., SIDE_MIN, 1000.), Some(SIDE_MAX));
        // 창이 좁으면 가운데 자리를 남긴다. 그래도 최소 넓이 밑으로는 줄이지 않는다.
        assert_eq!(side_width(500., SIDE_MIN, 400.), Some(400.));
        assert_eq!(side_width(500., SIDE_MIN, 100.), Some(SIDE_MIN));
        assert_eq!(side_width(SIDE_SNAP - 1., SIDE_MIN, 1000.), None);
    }
}
