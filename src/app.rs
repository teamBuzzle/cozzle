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
use crate::media_view::MediaView;
use crate::menu::{self, DrawnAs as _, Menu, danger, item, separator, with_keys};
use crate::sessions::{self, Agent, Session};
use crate::settings::{self, Settings};
use crate::key_hints::{HINT_DELAY, HintEvent, KeyHints, ShownHints};
use crate::shortcuts::{
    self, ClearNotifications, CloseTab, CloseWorkspace, CommandPalette, Commit, CopyTabId, CycleDevice,
    DuplicateTab, FocusAddress, FocusLeftPane, FocusRightPane, GoBack, GoForward, NewBrowser,
    NewGraph, NewTerminal, NewWorkspace, NextSearchResult, NextTab, PreviousSearchResult,
    PreviousTab, Push, Reload, RenameTab, SaveFile, SelectTab, SelectWorkspace, ShowAgent, SplitDown,
    SplitRight,
    ShowFiles, ShowNotifications, ShowSearch, ShowSettings, ShowShortcuts, ShowSourceControl,
    ToggleInspector, ToggleMarkdownView, ToggleSidebar, ToggleSplit, ToggleWorkspace,
};
use crate::theme;
use crate::usage::{self, AgentUsage, Usage};
use crate::pane_tree::Layout;
use crate::workspace::{self as ws_git, TabKind, Workspace};
pub(crate) use settings_view::toggle_row;
use settings_view::{SettingsTab, scope_words};

#[path = "agent_view.rs"]
mod agent_view;
#[path = "ai_edits_view.rs"]
mod ai_edits_view;
#[path = "alerts.rs"]
mod alerts;
#[path = "approval.rs"]
mod approval;
#[path = "asks.rs"]
mod asks;
#[path = "browser_ask_view.rs"]
mod browser_ask_view;
#[path = "browser_popup_view.rs"]
mod browser_popup_view;
#[path = "checkpoints_view.rs"]
mod checkpoints_view;
#[path = "cli_access.rs"]
mod cli_access;
#[path = "commands.rs"]
mod commands;
pub(crate) use commands::base64;
#[path = "editor_agent_view.rs"]
mod editor_agent_view;
#[path = "github_view.rs"]
mod github_view;
#[path = "graph_view.rs"]
pub(crate) mod graph_view;
#[cfg(test)]
#[path = "test_ui.rs"]
pub(crate) mod test_ui;
#[cfg(test)]
#[path = "app_tests.rs"]
mod app_tests;
#[cfg(test)]
#[path = "app_term_tests.rs"]
mod app_term_tests;
#[cfg(test)]
#[path = "app_start_tests.rs"]
mod app_start_tests;
#[cfg(test)]
#[path = "app_action_tests.rs"]
mod app_action_tests;
#[cfg(test)]
#[path = "app_panel_tests.rs"]
mod app_panel_tests;
#[cfg(test)]
#[path = "menu_press_tests.rs"]
mod menu_press_tests;
#[cfg(test)]
#[path = "app_media_tests.rs"]
mod app_media_tests;
#[path = "scm_view.rs"]
mod scm_view;
#[path = "search_view.rs"]
mod search_view;
#[path = "cli_actions.rs"]
mod cli_actions;
#[path = "cli_browser.rs"]
mod cli_browser;
#[path = "cli_computer.rs"]
mod cli_computer;
#[path = "cli_files.rs"]
mod cli_files;
#[path = "cli_git.rs"]
mod cli_git;
#[path = "cli_pr.rs"]
mod cli_pr;
#[path = "cli_read.rs"]
mod cli_read;
#[path = "cli_setup.rs"]
mod cli_setup;
#[path = "cli_work.rs"]
mod cli_work;
#[path = "settings_cli.rs"]
mod settings_cli;
#[path = "settings_view.rs"]
mod settings_view;
#[path = "split.rs"]
mod split;
#[path = "subagent_panel.rs"]
mod subagent_panel;
#[path = "subagent_view.rs"]
mod subagent_view;
#[path = "tab_control.rs"]
mod tab_control;
#[path = "tab_reuse.rs"]
mod tab_reuse;
pub(crate) use tab_control::{is_format_char, one_line};
#[path = "tab_motion.rs"]
mod tab_motion;
use tab_motion::DraggedTab;
#[path = "term_find.rs"]
mod term_find;
#[path = "term_link.rs"]
mod term_link;
#[path = "term_scroll.rs"]
mod term_scroll;
#[path = "terminal_ime.rs"]
mod terminal_ime;
#[path = "image_path.rs"]
pub(crate) mod image_path;
#[path = "term_image.rs"]
mod term_image;
#[path = "lsp_view.rs"]
mod lsp_view;
#[path = "debug_view.rs"]
mod debug_view;
#[path = "problems_view.rs"]
mod problems_view;
use lsp_view::PaletteList;
#[path = "remote_view.rs"]
mod remote_view;
#[path = "sftp_tab.rs"]
mod sftp_tab;
#[path = "ssh_view.rs"]
mod ssh_view;
#[path = "worktree_view.rs"]
mod worktree_view;
#[path = "workspace_order.rs"]
mod workspace_order;
#[path = "background_sessions.rs"]
mod background_sessions;
#[path = "sub_workspace.rs"]
mod sub_workspace;
use workspace_order::DraggedWorkspace;
#[path = "container_view.rs"]
mod container_view;

/// 탭에 알림을 띄운 뒤 이만큼 안에 온 "마쳤다" 터미널 알림은 보내지 않는다.
const DONE_QUIET: std::time::Duration = std::time::Duration::from_secs(90);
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
    Debug,
    /// Problems of the open files (`problems_view.rs`).
    Problems,
}

impl Panel {
    /// 세션에 적는 순서.
    const SAVED: [Panel; 8] = [
        Panel::Files,
        Panel::SourceControl,
        Panel::Search,
        Panel::Agent,
        Panel::Notifications,
        Panel::Settings,
        Panel::Debug,
        Panel::Problems,
    ];
    /// The segmented control of the right bar, always shown.
    const PRIMARY: [Panel; 4] = [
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
            Panel::Debug => tr("shortcuts.show_debug"),
            Panel::Problems => tr("problems.title"),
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
            Panel::Debug => "bug",
            Panel::Problems => "triangle-alert",
            Panel::Settings => "settings",
        }
    }
}

/// The editor tools shown as icons next to the segmented control: Problems only while there are
/// problems, Debug only while a session runs. Both stay in the editor tools menu either way.
fn bar_tools(problems: usize, debugging: bool) -> Vec<Panel> {
    let mut tools = Vec::new();
    if problems > 0 {
        tools.push(Panel::Problems);
    }
    if debugging {
        tools.push(Panel::Debug);
    }
    tools
}

/// A right bar button's icon: a running debug session shows the debug icon at play. The Agent
/// button never shows a working agent: its panel holds configuration and past sessions, and the
/// agent's own tab row already turns.
/// From a segment's center to its changes count: half the 14 px icon plus 1 px.
const CHANGES_COUNT_GAP: f32 = 8.;

fn bar_icon(panel: Panel, debugging: bool) -> &'static str {
    match panel {
        Panel::Debug if debugging => "bug-play",
        _ => panel.icon(),
    }
}

/// The count on a right bar button: the changed files on Changes, nothing for 0.
fn bar_count(panel: Panel, changed: usize) -> Option<usize> {
    (panel == Panel::SourceControl && changed > 0).then_some(changed)
}

pub struct CozzleApp {
    workspaces: Vec<Workspace>,
    active_workspace: usize,
    active_tab: usize,
    panel: Panel,
    /// 새 탭 메뉴를 펼친 워크스페이스.
    new_tab_menu: Option<usize>,
    sessions: Vec<Session>,
    /// Goes up with each `reload_sessions`, so a read that finishes late does not replace a newer one.
    sessions_seq: usize,
    agent_section: AgentSection,
    /// The Agent panel's search field: filters configuration items or sessions.
    agent_search: Entity<InputState>,
    /// The agents' configuration in the workspace in view. `None` until it is read.
    agent_config: Option<(PathBuf, Vec<agent_config::Item>)>,
    /// A read of `agent_config` is running.
    agent_config_busy: bool,
    /// The Agent panel's tabs (`agent_config::tabs`), read together with `agent_config`.
    agent_tabs: Vec<agent_config::Tool>,
    /// When each agent last wrote a session. A change reads the session list again.
    agent_used: Vec<(agent_config::Tool, std::time::SystemTime)>,
    /// The tab the user picked, or the first one found (`shown_agent`).
    agent_tool: Option<agent_config::Tool>,
    /// 가려진 같은 이름 항목까지 펼친 줄(도구, 묶음, 이름).
    agent_shadow_open: std::collections::HashSet<(agent_config::Tool, &'static str, String)>,
    /// Agent panel scope cards expanded past their first rows by "Show all".
    agent_show_all: std::collections::HashSet<(
        agent_config::Tool,
        agent_config::Section,
        agent_config::Scope,
    )>,
    usage: Usage,
    /// When the prompt cache of the Claude Code in a tab runs out (unix seconds), by tab id.
    cache_ends: std::collections::HashMap<usize, u64>,
    /// 탭에서 도는 에이전트(Claude Code·Codex)의 작업 상태. 탭 번호로 찾는다.
    agent_states: std::collections::HashMap<usize, crate::agent_state::Tracked>,
    /// Tab id → the background work of its agent.
    agent_tasks: std::collections::HashMap<usize, Vec<crate::agent_state::Task>>,
    /// Container tabs whose hooks tell of a turn while the title says that nothing works, and since when.
    title_rests: std::collections::HashMap<usize, std::time::Instant>,
    /// Tabs at rest whose agent still says "working" (a teammate is in its team).
    held_working: std::collections::HashSet<usize>,
    /// 에이전트 탭의 터미널 출력 흐름. 상태를 알리지 않는 에이전트의 작업 중을 가늠한다.
    agent_streams: std::collections::HashMap<usize, crate::agent_state::Streaming>,
    /// 보지 않는 사이 일을 마친 에이전트 탭. 그 탭을 보면 지운다.
    agent_done: std::collections::HashSet<usize>,
    /// 에이전트 탭 작업 폴더의 (브랜치, 떨어진 HEAD인지). 상태와 함께 읽는다.
    tab_branches: std::collections::HashMap<usize, (String, bool)>,
    /// 탭 터미널이 마지막으로 알림을 보낸 때. 입력 대기 알림이 겹치지 않게 본다.
    terminal_notices: std::collections::HashMap<usize, std::time::Instant>,
    /// Agents without cozzle hooks that asked for the user (notification or bell): when, and the text.
    attention: std::collections::HashMap<usize, (std::time::Instant, Option<String>)>,
    /// 탭을 가리키는 알림을 마지막으로 띄운 때. 마쳤다는 터미널 알림이 겹치지 않게 본다.
    tab_alerts: std::collections::HashMap<usize, std::time::Instant>,
    /// Browser tabs whose web view could not be made, with the reason. They show it with **Retry**
    /// instead of trying again on every frame.
    browser_failed: std::collections::HashMap<usize, String>,
    /// Every browser page that may still live, also of tabs closed meanwhile (`closed_pages`).
    pages: Vec<WeakEntity<Browser>>,
    /// Browser tabs where an agent waits for the user to act (`cozzle browser ask`), by tab id.
    browser_asks: std::collections::HashMap<usize, browser_ask_view::BrowserAsk>,
    /// The question on a mark (`cozzle browser draw --ask`), by browser tab id.
    mark_asks: std::collections::HashMap<usize, String>,
    /// cozzle 훅이 상태를 알리는 탭. 이 탭의 터미널 알림은 훅과 같은 일이라 버린다.
    hooked_tabs: std::collections::HashSet<usize>,
    /// 탭마다 마지막으로 본 끝난 차례(`Stop` 훅이 적은 때). 같은 차례를 두 번 알리지 않는다.
    turns_seen: std::collections::HashMap<usize, u64>,
    /// 앱을 켠 때(밀리초). 그 전에 끝난 차례는 알리지 않는다.
    started_ms: u64,
    /// Tabs whose last Busy came from a hook or OSC 7501 report, not only from output.
    busy_reported: std::collections::HashSet<usize>,
    /// Teammate tabs of agent teams, by tab id: whether each has finished (`teammate_state`).
    team_turns: std::collections::HashMap<usize, crate::agent_state::TeamTurn>,
    /// 창이 앞에 있는지. 앞에 있고 탭이 보이면 그 탭의 알림은 울리지 않고 읽음으로 둔다.
    window_active: bool,
    /// 지금 기다림을 사용자가 이미 본 탭. 대기 테두리를 지운다. 기다림이 끝나면 뺀다.
    /// 앱에서 답할 수 있는 권한·질문 요청(`asks`). 오래된 것이 앞이다.
    asks: Vec<asks::PendingAsk>,
    ask_seq: u64,
    /// Terminal tabs where a request ended but its prompt may still be up or come up.
    ask_doubt: Vec<(usize, asks::Prompt)>,
    /// Requests cozzle raised itself so far, for `own_ask_key`.
    own_asks: u64,
    /// The request card on top and since when (`asks::settled`).
    ask_top: std::cell::Cell<Option<(u64, std::time::Instant)>>,
    /// The request whose text was visible to its end on the card, and the card body's scroll.
    ask_seen: std::rc::Rc<std::cell::Cell<Option<u64>>>,
    ask_scroll: gpui_kit::ScrollHandle,
    /// Keys of requests that resolved lately, so a hook that asks again gets no new card.
    asks_gone: Vec<(String, std::time::Instant)>,
    /// The request card, focusable so Esc closes it.
    ask_focus: FocusHandle,
    /// Where bottom-right cards and their buttons were drawn (debug builds, for the state dump).
    corner_probes: std::rc::Rc<std::cell::RefCell<Vec<(String, Bounds<Pixels>)>>>,
    /// 우측 검색 패널.
    search: search_view::SearchUi,
    /// Debugger sessions, breakpoints and the Debug panel.
    debug: debug_view::DebugUi,
    /// 저장소마다 따로 적는 커밋 메시지 칸. 소스 제어 패널을 그릴 때 만든다.
    commit_inputs:
        std::collections::HashMap<PathBuf, Entity<gpui_kit::component::input::TextareaState>>,
    /// 소스 제어 패널의 비교 보기·접은 묶음·새 브랜치 칸.
    scm: scm_view::ScmView,
    /// Pull requests, issues and the issue agent queue (`github_view`).
    github: github_view::GithubView,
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
    /// A Commit or Push shortcut waits for the repositories of its workspace.
    is_finding_repos: bool,
    /// 탭 줄 오른쪽 + 메뉴를 펼쳤는지.
    strip_menu: bool,
    /// The control whose menu the current press closed, until that press ends. The click of the same
    /// press must not open the menu again.
    shut_by_press: Option<ElementId>,
    /// 새것이 앞.
    alerts: Vec<Alert>,
    /// Notifications shows only this sub-workspace of the workspace in view (`alert_filter`).
    alert_sub: Option<String>,
    /// 다음 알림 번호. 운영체제 알림을 누르면 이 번호로 목록의 알림을 찾아 읽음으로 칠한다.
    alert_seq: u64,
    /// 보고 있는 워크스페이스의 실제 설정(기본값 ← 사용자 ← 워크스페이스).
    settings: Settings,
    /// `settings`를 어느 워크스페이스 기준으로 셈했는지.
    settings_root: Option<PathBuf>,
    /// 사용자 설정 파일의 값.
    pub(crate) user_settings: Settings,
    user_stamp: Option<std::time::SystemTime>,
    /// Why the user file did not parse. While set, `user_settings` keeps the last good values and
    /// `Settings::save` refuses to overwrite the file.
    user_file_error: Option<String>,
    /// `user_file_error` was alerted, so the 3 s reload does not repeat it.
    user_file_reported: bool,
    /// 읽은 Ghostty 설정. 파일이 없으면 `None`.
    ghostty: Option<std::sync::Arc<crate::ghostty::Ghostty>>,
    /// Ghostty 설정을 읽을 때 앱이 어두운 모양이었는지. 바뀌면 `light:X,dark:Y` 테마를 다시 고른다.
    ghostty_dark: bool,
    pub(crate) settings_error: Option<String>,
    /// The last frame showed the settings of computer use.
    pub(crate) computer_card_shown: bool,
    /// 설정을 바꾼 뒤 몇 초 보이는 한마디.
    settings_notice: Option<SettingsNotice>,
    /// `settings_notice`마다 다른 번호. 늦게 온 지우기가 새 한마디를 지우지 않게 한다.
    settings_notice_seq: usize,
    /// 브라우저 설정의 사이트 데이터 지우기를 한 번 눌러 확인을 기다리는지.
    confirm_clear_site_data: bool,
    /// 설정 > 브라우저의 로그인 정보 묶음.
    logins_panel: Entity<crate::logins_view::LoginsPanel>,
    pub(crate) ssh_panel: Entity<crate::ssh_logins_view::SshPanel>,
    /// 지난번 그릴 때 보이던 Git 그래프. 새로 보이게 된 그래프만 가져오게 한다.
    shown_graphs: Vec<EntityId>,
    /// 편집기의 충돌 띠에서 새로 연 그래프 탭이 다 읽히면 덩어리별로 볼 파일.
    pending_conflict: Option<PathBuf>,
    /// 아무것도 포커스를 갖지 않을 때 단축키를 받는 자리.
    focus: FocusHandle,
    menu: Option<Menu<CozzleApp>>,
    /// 이름을 바꾸는 중인 탭과 입력 칸을 보인 자리.
    renaming: Option<(usize, RenamePlace)>,
    /// The sub-workspace being renamed in the sidebar: its workspace and its name. Shares `rename_input`.
    renaming_sub: Option<(usize, String)>,
    rename_input: Entity<InputState>,
    /// 파일 목록에서 이름을 적는 중인 줄.
    file_edit: Option<FileEdit>,
    file_input: Entity<InputState>,
    /// 새 worktree의 브랜치 이름을 적는 중인 (워크스페이스 폴더, 원래 저장소, 띄울 에이전트).
    worktree_ask: Option<(PathBuf, PathBuf, Option<&'static str>)>,
    worktree_input: Entity<InputState>,
    worktree_jobs: worktree_view::Jobs,
    /// Open Remote Folder's address field is open; inside, the locale key of the last error.
    remote_ask: Option<Option<&'static str>>,
    remote_input: Entity<InputState>,
    /// Editor tabs of remote files being read, by tab id: None while reading, then the result.
    remote_loads: std::collections::HashMap<usize, Option<remote_view::Loaded>>,
    /// Remote editor files are being checked for changes on the server.
    remote_checking: bool,
    /// The master password field under "Saved logins are locked" of a remote workspace.
    remote_unlock: Option<remote_view::UnlockHere>,
    /// The "Try with Several Agents" form under a repository workspace, and its task field.
    fanout_ask: Option<worktree_view::FanOut>,
    fanout_input: Entity<InputState>,
    /// Worktree workspaces picked with ⌘-click (Ctrl-click) for Compare Side by Side.
    compare_pick: Vec<PathBuf>,
    /// Graph tabs opened by Compare Side by Side: tab id → commit to compare the working tree with.
    pending_compare: std::collections::HashMap<usize, String>,
    /// Fix with Agent / Ask Agent card in an editor, and its question field.
    agent_card: Option<editor_agent_view::AgentCard>,
    agent_input: Entity<InputState>,
    /// 파일 목록에서 잘라내거나 복사해 둔 항목. 참이면 잘라내기다.
    file_clip: Option<(PathBuf, bool)>,
    /// Files and folders on their way to the Trash. Their rows show it.
    trashing: std::collections::HashSet<PathBuf>,
    sidebar_hidden: bool,
    inspector_hidden: bool,
    sidebar_width: f32,
    inspector_width: f32,
    /// Git graph column widths, shared by every graph tab.
    graph_columns: std::rc::Rc<std::cell::Cell<graph_view::Columns>>,
    /// Whether the held modifier's shortcuts show on the buttons that use it.
    key_hints: KeyHints,
    /// Ends the wait for `key_hints`; dropped when the wait is cancelled.
    hint_wait: Option<Task<()>>,
    /// Hints that just went, kept while they fade.
    leaving_hints: Option<crate::motion::Leaving<&'static str>>,
    palette: Option<Palette>,
    /// The rename the palette previews, applied by `ApplyRename`.
    pending_rename: Option<crate::lsp::nav::WorkspaceEdit>,
    /// The `content_id` of each file of it that the user allowed a command to change. None: they apply it themselves.
    rename_seen: Option<std::collections::HashMap<PathBuf, String>>,
    /// Places jumped from in editor tabs.
    history: crate::goto::History,
    settings_tab: SettingsTab,
    /// 설정 찾기 칸.
    settings_search: Entity<InputState>,
    /// "고급"을 펼친 설정 분류.
    settings_advanced: std::collections::HashSet<SettingsTab>,
    /// 설정 화면 컨트롤의 키보드 포커스 손잡이.
    settings_focus: settings_view::SettingsFocus,
    /// cozzle 터미널에 넣는 CLI 환경 변수. 서버를 못 열었으면 비어 있다.
    ipc_env: Vec<(String, String)>,
    /// 에이전트가 일하는 동안 잠자기를 막는 프로세스와, 일이 멈춘 때(멈춘 뒤 잠시 더 둔다).
    awake: Option<std::process::Child>,
    awake_idle: Option<std::time::Instant>,
    /// The organization's policy is being read again.
    policy_reading: bool,
    /// When the Git status of the panel in view is read next.
    git_poll: crate::git_watch::Poll<(PathBuf, Panel)>,
    /// The workspace `git_poll` follows the changes of.
    git_watched: Option<PathBuf>,
    /// Whether any part of the window can be seen, as far as the system tells (`WindowVisibility`).
    is_window_seen: bool,
    /// 끝내는 중. 셸이 끝나도 탭을 닫지 않아 저장 세션에 남는다.
    quitting: bool,
    /// 저장하지 않은 편집 탭이나 프로그램이 도는 터미널을 닫으려 할 때 띄울 확인 창.
    /// 다음 그리기 때 창에 붙인다.
    close_prompt: Option<CloseThen>,
    /// Counts the close questions: a new one withdraws a close that still waits for a server.
    close_asks: usize,
    /// 터미널 찾기 줄. 한 번에 한 탭에만 띄운다.
    find: Option<term_find::TermFind>,
    term_links: term_link::TermLinks,
    term_scroll: term_scroll::TermScroll,
    /// 칸 그리기에 쓰는 지난 프레임 값. 칸 트리는 워크스페이스마다 `layout`에 있다.
    split_ui: split::PaneUi,
    /// 벨이 울려 잠깐 밝게 보이는 터미널 탭.
    bell_flash: Option<usize>,
    /// Short message in the bottom-right corner, and when it was shown.
    toast: Option<(String, std::time::Instant)>,
    /// When the toast that no longer hides the web pages was shown (`toast_hides_pages`).
    toast_behind_pages: Option<std::time::Instant>,
    /// 설정의 셸 인자 칸.
    shell_args_input: Entity<InputState>,
    container_image_input: Entity<InputState>,
    /// Settings fields of the agent rules: `None` for all workspaces, else one per workspace root
    /// (`prepare_rules_inputs`).
    rules_inputs: std::collections::HashMap<Option<PathBuf>, Entity<gpui_kit::component::input::TextareaState>>,
    /// Answers about a repository's devcontainer image or build this run: (workspace root, exact image
    /// reference or build command, agreed).
    container_consent: Vec<(PathBuf, String, bool)>,
    /// 탭마다 띄운 서브에이전트와 진행 보기.
    sub: subagent_view::Subagents,
    background: background_sessions::Background,
    /// 파일 패널 아래 "AI 편집 중" 목록.
    ai: ai_edits_view::AiEdits,
    checkpoints: checkpoints_view::Checkpoints,
    /// 지난번에 그린 창 자리·모양. 세션에 적어 다시 켤 때 그대로 연다.
    window_state: Option<crate::session::SavedWindow>,
    /// 움직이는 중인 화면 조각.
    anim: Anim,
    /// 탭 끌기와 탭 자리 움직임.
    motion: tab_motion::Motion,
    /// The terminal tab whose `cozzle` command runs now, also when it had to wait for the user (`run_for`). A tab
    /// the command opens joins its sub-workspace.
    calling_tab: Option<usize>,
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

/// A bell this soon after the user typed in the tab answers the key, not a wait.
const BELL_AFTER_KEY: std::time::Duration = std::time::Duration::from_secs(1);

/// cozzle 터미널에서 claude·codex를 부르면 cozzle CLI 안내와 권한 옵션을 붙인다.
/// 입출력이 모두 터미널인지는 `$(…)` 안에서는 알 수 없어 함수가 먼저 보고 넘긴다.
/// 셸이 사용자 설정을 다 읽은 뒤에 정의되므로 PATH 순서와 상관없이 이긴다.
/// 실행 파일은 `agent-args`가 고른다. PATH에 없으면 알려진 설치 자리(앱 번들 등)의 경로를 낸다.
/// `cozzle` 명령이 실패하면 그냥 실행한다. 앞의 공백은 셸 기록에 남지 않게 하려는 것이다.
/// 같은 줄에서 rc가 PATH 앞에 붙인 폴더보다 앱 bin(`cozzle`, tmux 흉내)을 앞에 두고,
/// 진짜 tmux 밖이면 에이전트 팀이 칸을 cozzle 탭으로 띄우게 tmux 표시를 준다(tmux_shim).
/// rc를 읽은 뒤에 주므로 "tmux 밖이면 tmux를 켠다" 같은 rc 설정은 그대로 돈다.
/// Programs that see the mark wrap OSC in tmux passthrough, and the terminal host unwraps it (pty_host).
/// Claude Code draws images only in terminals it knows by name, and in tmux only after asking tmux, so
/// its own variables say that images work here: one for mods, one for the conversation.
/// Every agent in `agent_cli` gets a wrapper, as far as `shell`, the one this tab runs, takes the name.
/// The variables are a line of their own: macOS drops what a typed line has over 1024 bytes, its end too.
fn agent_functions(shell: &str) -> String {
    let Some(wrappers) = crate::agent_cli::shell_functions(shell) else {
        return String::new();
    };
    format!(
        "{}{}{wrappers} clear\n",
        " [ -n \"$COZZLE_BIN\" ] && PATH=\"$COZZLE_BIN:$PATH\";",
        " [ -z \"$TMUX\" ] && export CLAUDE_CODE_FORCE_TERMINAL_IMAGES=\"${CLAUDE_CODE_FORCE_TERMINAL_IMAGES:-1}\" CLAUDE_CODE_IMAGE_THUMBNAILS=\"${CLAUDE_CODE_IMAGE_THUMBNAILS:-1}\" && [ -n \"$COZZLE_TERM\" ] && export TMUX=\"cozzle,$$,0\" TMUX_PANE=\"%$COZZLE_TAB\" CLAUDE_CODE_TMUX_TRUECOLOR=1\n",
    )
}

/// `functions` that show the old screen in `file` after their `clear`, and delete the file. The path is
/// typed once, in a variable the wrappers use anyway, to keep the line short.
fn with_old_screen(functions: &str, file: &str) -> String {
    let quoted = file.replace('\'', r"'\''");
    let functions = functions.trim_end_matches(" clear\n");
    format!("{functions} __cz='{quoted}'; clear; cat -- \"$__cz\"; rm -f -- \"$__cz\"\n")
}

/// 터미널에서 도는 에이전트의 앞 프로세스 번호와 작업 폴더.
type RunningAgent = (Option<u32>, PathBuf);

/// 명령 팔레트. 단축키 표의 모든 동작을 이름으로 찾아 실행한다.
struct Palette {
    input: Entity<InputState>,
    selected: usize,
    list: PaletteList,
    /// What an empty list says.
    empty: &'static str,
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

/// What every terminal tab starts from.
fn terminal_options(cwd: PathBuf, engine: gpui_cn::terminal::EngineOptions) -> LocalTerminalOptions {
    LocalTerminalOptions::default()
        .with_cwd(WorkingDirectory::Path(cwd))
        .with_engine(engine)
        // `ssh` passes TERM on, and few servers know this engine's own entry. A shell there then prints its
        // prompt once more, further right, at every resize.
        .with_env("TERM", "xterm-256color")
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
    /// 권한·질문 요청(`asks`)을 알린 알림이면 그 요청 번호. 답하면 읽음으로 칠한다.
    ask: Option<u64>,
    /// A tab's "needs input" notification: dropped when that wait ends.
    wait: bool,
}

/// 알림을 이만큼만 남긴다.
const MAX_ALERTS: usize = 100;

/// The pages that still live although no open tab has them, and forgets those that are gone. A running
/// command (`browser wait`, a login request) keeps the page of a tab the user closed. Its web view is a
/// native view, so without hiding it, it would stay on screen under the tabs in view.
fn closed_pages<T: 'static>(pages: &mut Vec<WeakEntity<T>>, open: &[EntityId]) -> Vec<Entity<T>> {
    pages.retain(|page| page.is_upgradable());
    pages.iter().filter(|page| !open.contains(&page.entity_id())).filter_map(WeakEntity::upgrade).collect()
}

/// Ends the shell or the linked page of a closing tab. Dropping them does not, or not at once.
fn end_tab(tab: &crate::workspace::Tab, cx: &mut App) {
    if let Some(terminal) = &tab.terminal {
        terminal.update(cx, |state, cx| state.close(cx));
    }
    if let Some(browser) = &tab.browser {
        browser.update(cx, |browser, cx| browser.end_linked_page(cx));
    }
}

impl CozzleApp {
    pub fn new(roots: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let restored = roots.is_empty();
        let mut app = Self::build(roots, window, cx);
        app.start(restored, window, cx);
        app
    }

    /// The window's state from `roots` and the user settings file, with nothing started: no session
    /// restore, quit hooks, CLI server, timers, watchers or terminals. Tests open the app with this alone.
    fn build(roots: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = search_view::SearchUi::new(window, cx);
        let debug = debug_view::DebugUi::new(window, cx);
        // A focused field that is no longer drawn (its panel was switched away) would take every
        // shortcut with it; the keys go back to the tab instead.
        cx.on_focus_lost(window, |this, window, cx| this.focus_active(window, cx))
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
        let worktree_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("worktree.branch_placeholder")));
        cx.subscribe_in(
            &worktree_input,
            window,
            |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.commit_worktree_branch(window, cx),
                // 다른 곳을 누르면 만들지 않고 닫는다.
                InputEvent::Blur => {
                    this.worktree_ask = None;
                    cx.notify();
                }
                _ => {}
            },
        )
        .detach();
        let remote_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("remote.placeholder")));
        cx.subscribe_in(&remote_input, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.commit_remote(window, cx),
            InputEvent::Blur => {
                this.remote_ask = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        let fanout_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("worktree.fanout.placeholder")));
        cx.subscribe_in(&fanout_input, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.commit_fanout(window, cx);
            }
        })
        .detach();
        let agent_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("editor.agent.placeholder")));
        cx.subscribe_in(&agent_input, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.agent_question_sent(window, cx);
            }
        })
        .detach();
        let (settings, user_file_error) = match Settings::read() {
            Ok(settings) => {
                let error = settings::note_stricter_removals(&settings).err();
                (settings, error)
            }
            Err(error) => (Settings::default(), Some(error)),
        };
        crate::audit::configure(&settings.clone().managed());
        let shell_args_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("app.terminal_settings.shell_args_placeholder"))
                .default_value(settings.shell_args.clone())
        });
        cx.subscribe(&shell_args_input, |this, input, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let args = input.read(cx).value().trim().to_owned();
                // Leaving the field without a change must not push settings to every terminal again.
                if args != this.user_settings.shell_args {
                    this.write_settings(cx, |s| s.shell_args = args);
                }
            }
        })
        .detach();
        let container_image_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("app.settings.container_image_placeholder"))
                .default_value(settings.container_image.clone().unwrap_or_default())
        });
        cx.subscribe(&container_image_input, |this, input, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let image = input.read(cx).value().trim().to_owned();
                let image = (!image.is_empty()).then_some(image);
                if image != this.user_settings.container_image {
                    this.write_settings(cx, |s| s.container_image = image);
                }
            }
        })
        .detach();
        let settings_search =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("app.settings.search")));
        let agent_search =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("agent.config.search")));
        for search in [&settings_search, &agent_search] {
            cx.subscribe(search, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
        }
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
                    this.write_settings(cx, |s| s.update_later = Some(tag));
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
            sessions_seq: 0,
            agent_section: AgentSection::Config(agent_config::Section::Instructions),
            agent_search,
            agent_config: None,
            agent_config_busy: false,
            agent_tabs: Vec::new(),
            agent_used: Vec::new(),
            agent_tool: None,
            agent_shadow_open: Default::default(),
            agent_show_all: Default::default(),
            usage: Usage::default(),
            cache_ends: std::collections::HashMap::new(),
            agent_states: Default::default(),
            agent_tasks: Default::default(),
            title_rests: Default::default(),
            held_working: Default::default(),
            agent_streams: Default::default(),
            agent_done: Default::default(),
            background: Default::default(),
            tab_branches: Default::default(),
            terminal_notices: Default::default(),
            attention: Default::default(),
            tab_alerts: Default::default(),
            browser_failed: Default::default(),
            pages: Vec::new(),
            browser_asks: Default::default(),
            mark_asks: Default::default(),
            hooked_tabs: Default::default(),
            turns_seen: Default::default(),
            busy_reported: Default::default(),
            team_turns: Default::default(),
            started_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64),
            window_active: false,
            asks: Vec::new(),
            ask_seq: 0,
            ask_doubt: Default::default(),
            own_asks: 0,
            ask_top: Default::default(),
            ask_seen: Default::default(),
            ask_scroll: Default::default(),
            asks_gone: Vec::new(),
            ask_focus: cx.focus_handle(),
            corner_probes: Default::default(),
            search,
            debug,
            commit_inputs: Default::default(),
            scm: Default::default(),
            github: Default::default(),
            git_busy: Default::default(),
            git_result: Default::default(),
            repo_toggled: Default::default(),
            last_repo: None,
            focus_commit: false,
            shortcut_target: None,
            is_finding_repos: false,
            strip_menu: false,
            shut_by_press: None,
            alerts: Vec::new(),
            alert_sub: None,
            alert_seq: 0,
            settings: settings.clone(),
            settings_root: None,
            user_settings: settings,
            user_stamp: settings::user_stamp(),
            user_file_error,
            user_file_reported: false,
            ghostty: None,
            ghostty_dark: true,
            settings_error: None,
            computer_card_shown: false,
            settings_notice: None,
            settings_notice_seq: 0,
            confirm_clear_site_data: false,
            logins_panel: cx.new(|_| crate::logins_view::LoginsPanel::default()),
            ssh_panel: cx.new(|_| crate::ssh_logins_view::SshPanel::default()),
            shown_graphs: Vec::new(),
            pending_conflict: None,
            focus: cx.focus_handle(),
            menu: None,
            renaming: None,
            renaming_sub: None,
            rename_input,
            file_edit: None,
            file_input,
            worktree_ask: None,
            worktree_jobs: Default::default(),
            worktree_input,
            remote_ask: None,
            remote_input,
            remote_loads: Default::default(),
            remote_checking: false,
            remote_unlock: None,
            fanout_ask: None,
            fanout_input,
            compare_pick: Vec::new(),
            pending_compare: Default::default(),
            agent_card: None,
            agent_input,
            file_clip: None,
            trashing: Default::default(),
            sidebar_hidden: false,
            inspector_hidden: false,
            sidebar_width: SIDEBAR_WIDTH,
            inspector_width: INSPECTOR_WIDTH,
            graph_columns: Default::default(),
            key_hints: KeyHints::default(),
            hint_wait: None,
            leaving_hints: None,
            palette: None,
            pending_rename: None,
            rename_seen: None,
            history: Default::default(),
            settings_tab: SettingsTab::General,
            settings_search,
            settings_advanced: Default::default(),
            settings_focus: Default::default(),
            ipc_env: Vec::new(),
            awake: None,
            awake_idle: None,
            policy_reading: false,
            git_poll: Default::default(),
            git_watched: None,
            is_window_seen: window.is_visible(),
            quitting: false,
            close_prompt: None,
            close_asks: 0,
            find: None,
            term_links: Default::default(),
            term_scroll: Default::default(),
            split_ui: Default::default(),
            bell_flash: None,
            toast: None,
            toast_behind_pages: None,
            shell_args_input,
            container_image_input,
            rules_inputs: Default::default(),
            container_consent: Vec::new(),
            sub: Default::default(),
            ai: Default::default(),
            checkpoints: Default::default(),
            window_state: None,
            anim: Anim::default(),
            motion: Default::default(),
            calling_tab: None,
            updater,
        };
        Self::watch_hint_keys(window, cx);
        cx.observe_window_visibility(window, |this, visibility, _, cx| {
            this.is_window_seen = visibility.is_visible();
            this.refresh_git_if_due(cx);
        })
        .detach();
        let mut app = app;
        app.settings = app.settings_for(usize::MAX);
        app
    }

    /// Connects the built window to the user's environment: Ghostty config, the last session (when
    /// `restored`), quit hooks, session saves, the CLI server, crash reports, watchers and terminals.
    fn start(&mut self, restored: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.load_ghostty(cx);
        self.settings = self.settings_for(usize::MAX);
        // 폴더를 받지 않고 켰으면 지난 세션을 복원한다.
        // The app file comes first: it tells other apps that this one is running and holds the texts it claims.
        let server = crate::ipc::start();
        if restored {
            if let Err(error) = crate::session::claim_texts() {
                eprintln!("cozzle: restore.json was not updated: {error}");
            }
            if let Some(saved) = crate::session::load() {
                self.restore_session(&saved);
            }
            self.ensure_workspace();
            self.open_texts_without_tab();
        }
        // On macOS the close button hides cozzle, like ⌘H: agents go on, and the Dock icon brings everything
        // back. Elsewhere it quits, like the menu, and asks first in the same cases. The window itself never
        // closes: nothing could open it again, and the quit hook below needs its state.
        window.on_window_should_close(cx, {
            let this = cx.entity().downgrade();
            move |window, cx| {
                if cfg!(target_os = "macos") {
                    window.dispatch_action(Box::new(shortcuts::Hide), cx);
                } else if this.update(cx, |this, cx| this.confirm_exit(cx)).unwrap_or(true) {
                    cx.quit();
                }
                false
            }
        });
        cx.on_app_quit(|this, cx| {
            // Stop and remove agent containers; their config volumes stay.
            for ws in &mut this.workspaces {
                for tab in &mut ws.tabs {
                    tab.container.take();
                }
            }
            crate::browser_data::save_session_cookies_at_quit();
            this.save_for_quit(cx);
            // Sleep is not held back past the app.
            if let Some(mut child) = this.awake.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            // CLI가 끝난 앱의 주소를 찾지 않게 앱 파일을 지운다(새로 켠 앱이 적었으면 둔다).
            crate::pty_proto::remove_endpoint(std::process::id());
            crate::ssh_auth::stop();
            // 보통으로 끝내면 터미널 호스트의 터미널도 모두 닫는다. 업데이트로 다시 켤 때와 충돌 때만 남는다.
            if !crate::pty_client::DETACH.load(std::sync::atomic::Ordering::Relaxed) {
                crate::pty_client::shutdown();
            }
            // Last, and before the run loop ends: the engine needs it to close its pages.
            #[cfg(chromium)]
            crate::cef_runtime::shut_down();
            async {}
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(10))
                    .await;
                let saved = this.update(cx, |this, cx| {
                    this.save_session(cx);
                    this.forget_settled_texts();
                });
                if saved.is_err() {
                    break;
                }
            }
        })
        .detach();
        self.start_ssh(window, cx);
        match server {
            Ok(server) => {
                self.ipc_env = server.env;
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
            Err(error) => self.alert(tr("app.alert.cli_server_failed"), error.to_string(), true),
        }
        #[cfg(chromium)]
        self.check_chromium(cx);
        // Reports a crash or hang of an earlier run left. Nothing is uploaded.
        if let Some((count, newest)) = crate::crash::take_new() {
            self.push_alert(
                Some(crate::notify::Target::Reveal(newest)),
                tr("app.alert.crash_report").into(),
                tr_args(
                    "app.alert.crash_report_body",
                    &[("count", &count), ("url", &crate::menubar::NEW_ISSUE)],
                ),
                true,
            );
        }
        let waiting = crate::extensions::waiting_for_consent();
        if !waiting.is_empty() {
            self.settings_tab = SettingsTab::Extensions;
            let root = self.workspaces.get(self.active_workspace).map(|ws| ws.root.clone());
            self.push_alert(
                root.map(crate::notify::Target::Settings),
                tr("app.alert.extensions").into(),
                tr_args("app.alert.extensions_body", &[("names", &waiting.join(", "))]),
                false,
            );
        }
        self.reload_sessions(cx);
        Self::watch_usage(cx);
        #[cfg(debug_assertions)]
        crate::test_input::start(window, cx);
        Self::watch_files(window, cx);
        Self::watch_agent_states(cx);
        Self::watch_worktrees(cx);
        // 붙잡은 권한·질문 요청의 연결이 끊겼는지(터미널에서 답함) 0.25초마다 본다.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(250))
                    .await;
                // Also the UI thread's heartbeat for the hang watchdog.
                crate::crash::tick();
                #[cfg(target_os = "macos")]
                let must_draw = crate::press_watch::tick();
                #[cfg(not(target_os = "macos"))]
                let must_draw = false;
                let ticked = this.update(cx, |this, cx| {
                    if must_draw {
                        cx.notify();
                    }
                    this.tick_asks(cx)
                });
                if ticked.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self::watch_typing(cx);
        // Vim keys run before any shortcut, so ⌘ and Ctrl shortcuts still reach the app.
        let weak = cx.weak_entity();
        cx.intercept_keystrokes(move |event, window, cx| {
            let Some(this) = weak.upgrade() else {
                return;
            };
            let app = this.read(cx);
            if !app.settings.editor_vim_mode {
                return;
            }
            let Some(editor) = app
                .active_editor()
                .filter(|e| e.read(cx).focus_handle(cx).is_focused(window))
            else {
                return;
            };
            if !crate::vim::takes(&editor, &event.keystroke) {
                return;
            }
            let was_insert = crate::vim::status(&editor).is_some_and(|(m, _)| m == crate::vim::Mode::Insert);
            let indent = crate::code_editor::indent(editor.entity_id());
            let effects = crate::vim::handle(&editor, &indent, &event.keystroke, window, cx);
            // Esc that leaves insert mode still closes a completion menu; elsewhere vim keeps it.
            if !was_insert {
                cx.stop_propagation();
            }
            for effect in effects {
                use crate::vim::Effect;
                if matches!(effect, Effect::Save | Effect::SaveQuit) {
                    window.dispatch_action(Box::new(SaveFile), cx);
                }
                if matches!(effect, Effect::Quit | Effect::SaveQuit) {
                    window.dispatch_action(Box::new(CloseTab), cx);
                }
            }
            this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            crate::motion::sync_reduce_motion(cx);
            // Not left to the next frame: a hidden window draws none, and its alerts must not count as seen.
            this.window_active = window.is_window_active();
            // 창이 다시 앞에 오면 보이는 그래프를 가져온다(너무 잦으면 그래프 쪽에서 건너뛴다).
            if window.is_window_active() {
                this.reread_policy(cx);
                this.refresh_computer_card(cx);
                for view in this.visible_graphs() {
                    view.update(cx, |v, cx| v.auto_fetch(cx));
                }
                this.refresh_remote_on_focus(window, cx);
                this.git_poll.changed();
                this.refresh_git_if_due(cx);
                this.github_stale(None, false);
            }
            // 창이 돌아오면 보이는 탭의 알림·대기 테두리를 본 것으로 칠하게 다시 그린다.
            cx.notify();
        })
        .detach();
        // Keys seen before the input method: each uses up the held modifier, and an ⌥+digit runs its action.
        let keys = crate::key_route::early_keys();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(digit) = keys.recv().await {
                let done = this.update_in(cx, |this, window, cx| {
                    // The modifiers held now: the release may have come before this message.
                    this.hint_event(HintEvent::Input(window.modifiers()), cx);
                    let Some(digit) = digit else { return };
                    if let Some(action) = shortcuts::find(&["alt"], &digit.to_string()) {
                        window.dispatch_action(action, cx);
                    }
                });
                if done.is_err() {
                    break;
                }
            }
        })
        .detach();
        // 운영체제 알림을 누르면 cozzle을 앞으로 올리고 그 알림이 가리키는 곳으로 간다(갈 곳 없는 알림은 앞으로만).
        let clicks = crate::notify::clicks();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(click) = clicks.recv().await {
                // 알림의 거부 단추는 앱을 앞으로 가져오지 않고 뒤에서 답한다.
                if let Some(seq) = click.deny {
                    if this
                        .update(cx, |this, cx| this.deny_from_notification(seq, cx))
                        .is_err()
                    {
                        break;
                    }
                    continue;
                }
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
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let alive = this.update_in(cx, |this, window, cx| {
                    this.follow_vault_lock(cx);
                    this.refresh_git_if_due(cx);
                    this.reload_settings(cx);
                    this.github_tick(cx);
                    this.run_issue_queue(window, cx);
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
        Self::watch_background_sessions(cx);
        Self::watch_ai_edits(cx);
        Self::watch_agent_config(cx);
        // 업데이트로 다시 켰으면 다시 돌릴 명령·이어 열 세션이 있는 터미널을 보지 않아도 바로 띄운다.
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
    }

    /// IT may have pushed a new policy while the app was in the background. Until it is read, the last known one
    /// counts.
    fn reread_policy(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.policy_reading, true) {
            return;
        }
        let before = crate::policy::current();
        let read = cx.background_spawn(async { crate::policy::reload() });
        cx.spawn(async move |this, cx| {
            let policy = read.await;
            this.update(cx, |this, cx| {
                this.policy_reading = false;
                if policy != before {
                    crate::extensions::apply_policy();
                    this.apply_settings(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// 에이전트 구성을 보고 있는 동안 몇 초마다 다시 읽는다. 워크스페이스를 바꿔도 따라간다.
    fn watch_agent_config(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(3))
                    .await;
                let read = this.update(cx, |this, cx| {
                    if !this.inspector_hidden {
                        this.reload_agent_config(cx);
                    }
                });
                if read.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Reads the agents' configuration and which of them have a tab, only while the Agent panel is
    /// in view. Draws again only when something changed.
    fn reload_agent_config(&mut self, cx: &mut Context<Self>) {
        if self.panel != Panel::Agent {
            return;
        }
        let root = self.workspaces[self.active_workspace].root.clone();
        if self.agent_config.as_ref().is_some_and(|(r, _)| *r != root) {
            self.agent_config = None;
            cx.notify();
        }
        // One read at a time: a slow read must not pile up behind the timer.
        if std::mem::replace(&mut self.agent_config_busy, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let scan_root = root.clone();
            let (items, used) = cx
                .background_spawn(async move {
                    let used = crate::agent_files::Homes::new()
                        .map(|homes| crate::agent_files::last_used(&homes, &scan_root));
                    (agent_config::load_panel(&scan_root), used.unwrap_or_default())
                })
                .await;
            this.update(cx, |this, cx| {
                this.agent_config_busy = false;
                // The user may have moved to another workspace while this was read.
                if this.workspaces[this.active_workspace].root != root {
                    return this.reload_agent_config(cx);
                }
                let tabs = agent_config::tabs(&items, &used, &this.open_agents(cx), |id| {
                    crate::policy::current().agent_allowed(id)
                });
                let next = Some((root, items));
                if this.agent_config != next || this.agent_tabs != tabs {
                    this.agent_config = next;
                    this.agent_tabs = tabs;
                    cx.notify();
                }
                // Keep the tab in view when another agent becomes the first one.
                this.agent_tool = this.shown_agent();
                if this.agent_used != used {
                    this.agent_used = used;
                    this.reload_sessions(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Whether the user can see a panel with the Git status. No Git runs for the panels otherwise. The next look at
    /// them then reads at once, because what was asked for or changed meanwhile was not read.
    fn check_git_shown(&mut self) -> bool {
        let has_git = matches!(self.panel, Panel::Files | Panel::SourceControl);
        let is_shown = has_git && !self.inspector_hidden && self.is_window_seen;
        if !is_shown {
            self.git_poll.is_due(None, std::time::Instant::now());
            if let Some(ws) = self.workspaces.get_mut(self.active_workspace) {
                ws.remote_files.polled = None;
            }
        }
        is_shown
    }

    /// Reads the Git status for the panel in view when something changed (`git_watch`).
    fn refresh_git_if_due(&mut self, cx: &mut Context<Self>) {
        if !self.check_git_shown() {
            return;
        }
        let Some(ws) = self.workspaces.get(self.active_workspace) else {
            return;
        };
        let is_due = if ws.remote.is_some() {
            // Read over the network, so less often.
            self.remote_poll_due()
        } else {
            let (root, panel) = (ws.root.clone(), self.panel);
            self.watch_git(&root, cx);
            self.git_poll.is_due(Some((root, panel)), std::time::Instant::now())
        };
        if is_due {
            self.refresh_marks(cx);
            self.refresh_repos(cx);
        }
    }

    /// Follows the changes in `root` instead of those in the workspace shown before.
    fn watch_git(&mut self, root: &Path, cx: &mut Context<Self>) {
        if self.git_watched.as_deref() == Some(root) {
            return;
        }
        let root = root.to_path_buf();
        self.git_watched = Some(root.clone());
        cx.spawn(async move |this, cx| {
            let of = root.clone();
            let dirs = cx.background_spawn(async move { ws_git::watch_dirs(&of) }).await;
            let Some(real) = dirs.first().cloned() else { return };
            let (tx, changes) = smol::channel::unbounded();
            let is_followed = this.update(cx, |this, _| {
                let is_current = this.git_watched.as_ref() == Some(&root);
                if is_current {
                    this.git_poll.follow(dirs, move |paths| drop(tx.try_send(paths)));
                }
                is_current
            });
            if !is_followed.unwrap_or(false) {
                return;
            }
            // Ends when another workspace is followed: that drops the sender.
            while let Ok(paths) = changes.recv().await {
                let noted = this.update(cx, |this, _| {
                    let Some(w) = this.ws_index(&root) else { return };
                    let marks = &this.workspaces[w].marks;
                    let is_ignored =
                        |path: &Path| path.strip_prefix(&real).is_ok_and(|rel| marks.is_ignored(&root.join(rel)));
                    if paths.iter().any(|path| crate::git_watch::matters(path) && !is_ignored(path)) {
                        this.git_poll.changed();
                    }
                });
                if noted.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// 파일 목록이 보이면 그 워크스페이스의 Git 상태를 백그라운드에서 다시 읽는다.
    fn refresh_marks(&mut self, cx: &mut Context<Self>) {
        let Some(ws) = self.workspaces.get_mut(self.active_workspace) else {
            return;
        };
        if self.panel != Panel::Files || remote_view::waits_for_unlock(ws) || !self.check_git_shown() {
            return;
        }
        let Some(ws) = self.workspaces.get_mut(self.active_workspace) else {
            return;
        };
        if ws.remote.is_some() {
            self.refresh_remote_files(cx);
        }
        let Some(ws) = self.workspaces.get_mut(self.active_workspace) else {
            return;
        };
        if ws.marks_busy {
            self.git_poll.changed();
            return;
        }
        ws.marks_busy = true;
        let root = ws.root.clone();
        let started = std::time::Instant::now();
        cx.spawn(async move |this, cx| {
            let read_root = root.clone();
            let marks = cx
                .background_spawn(async move { ws_git::file_marks(&read_root) })
                .await;
            this.update(cx, |this, cx| {
                this.git_poll.done(started.elapsed());
                // The list may have shifted while reading, so the folder finds the workspace again.
                if let Some(w) = this.ws_index(&root) {
                    let ws = &mut this.workspaces[w];
                    ws.marks = marks;
                    ws.marks_busy = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Where the workspace opened on `root` is now. Work that waits (a background read, a prompt) keeps
    /// the folder and asks again here, because a position goes stale when workspaces are added or closed.
    pub(super) fn ws_index(&self, root: &Path) -> Option<usize> {
        self.workspaces.iter().position(|ws| ws.root == root)
    }

    /// Where the workspace the user was asked about is now. One folder can be open twice, so its tabs `ids`
    /// find it, and the folder only when none of them is left.
    fn closing_index(&self, root: &Path, ids: &[usize]) -> Option<usize> {
        let by_tab = ids.iter().find_map(|id| self.find_tab(*id)).map(|(w, _)| w);
        by_tab.or_else(|| self.ws_index(root))
    }

    fn reload_sessions(&mut self, cx: &mut Context<Self>) {
        let roots: Vec<PathBuf> = self.workspaces.iter().map(|w| w.root.clone()).collect();
        self.sessions_seq += 1;
        let seq = self.sessions_seq;
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_spawn(async move { crate::agent_files::load(&roots) })
                .await;
            this.update(cx, |this, cx| {
                // A read started earlier can finish later; only the newest one counts.
                if this.sessions_seq == seq {
                    this.sessions = loaded;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn set_font_size(&mut self, size: f32, cx: &mut Context<Self>) {
        let size = size.clamp(settings::MIN_FONT_SIZE, settings::MAX_FONT_SIZE);
        self.change_settings(cx, |s| s.terminal_font_size = size);
    }

    /// Changes a setting from the Settings screen. See `write_settings` for where it is saved.
    pub(crate) fn change_settings(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        self.write_settings(cx, change);
    }

    /// Applies `change` to the values in use and saves each changed key where the save target says
    /// (`settings::route`). Without an open project everything goes to the user file.
    fn write_settings(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        let w = self.active_workspace;
        let before = self.settings_for(w);
        let mut after = before.clone();
        change(&mut after);
        let target = self.workspaces.get(w).map_or(settings::SaveTarget::All, |ws| ws.save_target);
        self.save_changes(w, target, before.changes(&after), cx);
    }

    /// Saves `changes` (`settings.json` keys) for workspace `w` and applies them. The Settings screen and
    /// `cozzle settings set` both end here. A failed save is left in `settings_error`.
    fn save_changes(
        &mut self,
        w: usize,
        target: settings::SaveTarget,
        changes: std::collections::BTreeMap<String, serde_json::Value>,
        cx: &mut Context<Self>,
    ) {
        let policy = crate::policy::current();
        let empty = settings::Overlay::default();
        let overlay = self.workspaces.get(w).map_or(&empty, |ws| &ws.settings);
        let routed = settings::route(target, overlay, changes, |key| policy.locks(key));
        let mut error = None;
        if !routed.user.is_empty() {
            self.user_settings = self.user_settings.with_values(&routed.user);
            error = self.user_settings.save().err();
            self.user_stamp = settings::user_stamp();
        }
        let mut created = false;
        if !routed.project.is_empty()
            && let Some(ws) = self.workspaces.get_mut(w)
        {
            let existed = ws.settings.exists();
            let saved = ws.settings.update(&ws.root, &routed.project);
            created = !existed && ws.settings.exists();
            if let Err(e) = saved {
                let target = Some(crate::notify::Target::Settings(ws.root.clone()));
                self.alert_at(target, scope_words::save_failed(), e.clone(), true);
                error = Some(e);
            }
        }
        self.settings_error = error;
        // Say so when a change landed somewhere other than the target picked, or did not take effect.
        if created {
            self.show_settings_notice(None, scope_words::created(), cx);
        } else if let Some(key) = routed.moved.last() {
            self.show_settings_notice(Some(key.clone()), scope_words::saved_all(), cx);
        } else if let Some(key) = routed.shadowed.last() {
            self.show_settings_notice(Some(key.clone()), scope_words::project_wins(), cx);
        }
        self.apply_settings(cx);
    }

    /// Picks where the Settings screen saves while this project is open.
    fn set_save_target(&mut self, target: settings::SaveTarget, cx: &mut Context<Self>) {
        if let Some(ws) = self.workspaces.get_mut(self.active_workspace) {
            ws.save_target = target;
        }
        cx.notify();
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
        s.managed().with_ghostty(self.ghostty.as_ref())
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

    /// 화면 확인용(디버그 빌드의 `COZZLE_TEST_INPUT`): 열린 우클릭 메뉴 항목, 터미널마다 고른 글·마우스 모드,
    /// 기본 브라우저로 열려던 주소.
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
                    checked,
                    keys,
                    disabled,
                    reason,
                    ..
                } => json!({"label": label.as_ref(), "checked": checked, "keys": keys.as_ref().map(|k| k.as_ref()), "disabled": disabled, "reason": reason.as_ref().map(|r| r.as_ref())}),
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
        let opened = term_link::OPENED.lock().unwrap().clone();
        json!({"menu": entries, "terminals": terminals, "opened": opened, "preview": self.dump_image_preview()})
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
        crate::audit::configure(&self.user_settings.clone().managed());
        // 화면 언어가 바뀌면 메뉴 막대를 다시 세우고 모든 창을 다시 그린다.
        if crate::i18n::set(self.user_settings.language) {
            gpui_kit::component::set_locale(crate::i18n::current());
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
            self.user_stamp = stamp;
            match Settings::read() {
                Ok(settings) => {
                    self.user_settings = settings;
                    self.user_file_error = settings::note_stricter_removals(&self.user_settings).err();
                    self.user_file_reported = false;
                    changed = true;
                }
                // Keep the last good values; applying defaults would let the next change save them over the file.
                Err(error) => self.user_file_error = Some(error),
            }
        }
        if let Some(error) = self.user_file_error.clone().filter(|_| !self.user_file_reported) {
            self.user_file_reported = true;
            self.alert(tr("app.alert.user_settings_ignored"), error, true);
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
                ws.settings = settings::Overlay::load(&ws.root);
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

    /// 소스 제어 패널이 보이면 그 워크스페이스의 저장소 상태를 뒤에서 다시 읽는다.
    fn refresh_repos(&mut self, cx: &mut Context<Self>) {
        let Some(ws) = self.workspaces.get_mut(self.active_workspace) else {
            return;
        };
        if self.panel != Panel::SourceControl || remote_view::waits_for_unlock(ws) || !self.check_git_shown() {
            return;
        }
        let Some(ws) = self.workspaces.get_mut(self.active_workspace) else {
            return;
        };
        if ws.repos_busy {
            self.git_poll.changed();
            return;
        }
        let started = std::time::Instant::now();
        ws.repos_busy = true;
        ws.repos_stale = false;
        let root = ws.root.clone();
        let remote = ws.remote.is_some();
        cx.spawn(async move |this, cx| {
            let read_root = root.clone();
            let read = cx
                .background_spawn(async move {
                    // Git failures look like "no repository", so first check the server answers.
                    if remote {
                        crate::remote_fs::list_dirs(std::slice::from_ref(&read_root))?;
                    }
                    Ok::<_, String>(ws_git::repos(&read_root))
                })
                .await;
            this.update(cx, |this, cx| {
                this.git_poll.done(started.elapsed());
                if let Some(w) = this.ws_index(&root) {
                    let ws = &mut this.workspaces[w];
                    ws.repos_busy = false;
                    let repos = match read {
                        Ok(repos) => {
                            if remote {
                                ws.remote_files.error = None;
                            }
                            repos
                        }
                        Err(error) => {
                            ws.remote_files.error = Some(error);
                            cx.notify();
                            return;
                        }
                    };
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
        self.prepare_commit_inputs(window, cx);
        self.prepare_github(window, cx);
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

    /// Runs `act` on the repository that a Commit or Push shortcut is for. When the workspace's repositories are
    /// not known yet, they are read in the background first.
    fn on_target_repo(
        &mut self,
        act: fn(&mut Self, PathBuf, &mut Context<Self>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = &mut self.workspaces[self.active_workspace];
        // A server's list fills on its own.
        if !ws.repos.is_empty() || ws.remote.is_some() {
            if let Some(repo) = self.target_repo(window, cx) {
                act(self, repo, cx);
            }
            return;
        }
        if std::mem::replace(&mut self.is_finding_repos, true) {
            return;
        }
        (ws.repos_busy, ws.repos_stale) = (true, false);
        let (root, at) = (ws.root.clone(), ws.root.clone());
        let viewing = self.active_tab_id();
        cx.notify();
        let read = cx.background_spawn(async move { ws_git::repos(&at) });
        cx.spawn_in(window, async move |this, cx| {
            let repos = read.await;
            this.update_in(cx, |this, window, cx| {
                this.is_finding_repos = false;
                cx.notify();
                let Some(w) = this.ws_index(&root) else {
                    return;
                };
                let ws = &mut this.workspaces[w];
                (ws.repos, ws.repos_busy) = (repos, false);
                // The tab in view decides which repository it is, so another one by now must not.
                let is_same_view = w == this.active_workspace && this.active_tab_id() == viewing;
                if !is_same_view {
                    return;
                }
                if let Some(repo) = this.target_repo(window, cx) {
                    act(this, repo, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The repository a Commit or Push shortcut goes to. Tells the user when there is none.
    fn target_repo(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<PathBuf> {
        let w = self.active_workspace;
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

    /// 커밋 단추·단축키. 올린 것이 있으면 그것만, 없으면 모든 변경을 커밋한다.
    fn commit(&mut self, repo: PathBuf, cx: &mut Context<Self>) {
        self.commit_then(repo, scm_view::Then::Nothing, false, cx);
    }

    fn push(&mut self, repo: PathBuf, cx: &mut Context<Self>) {
        self.last_repo = Some(repo.clone());
        self.run_git(repo, crate::scm::push, false, cx);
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
        self.spawn_git(repo, job, clear_message, true, cx);
    }

    /// 올리기·내리기·되돌리기처럼 자주 누르는 동작. 성공은 알리지 않고 목록만 다시 읽는다.
    fn run_git_quiet(
        &mut self,
        repo: PathBuf,
        job: impl FnOnce(&Path) -> Result<String, String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.spawn_git(repo, job, false, false, cx);
    }

    fn spawn_git(
        &mut self,
        repo: PathBuf,
        job: impl FnOnce(&Path) -> Result<String, String> + Send + 'static,
        clear_message: bool,
        loud: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.git_busy.insert(repo.clone()) {
            return;
        }
        let shown_root = self.workspaces.get(self.active_workspace).map(|ws| ws.root.clone());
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
                // A push or any other action can change the pull request and its checks.
                this.github_stale(Some(&repo), true);
                let (title, body, failed) = match &result {
                    Ok(out) => (
                        tr("app.git.done"),
                        out.lines().next().unwrap_or(tr("common.done")).to_owned(),
                        false,
                    ),
                    Err(error) => (tr("app.git.failed"), error.clone(), true),
                };
                if loud || failed {
                    this.alert_at(
                        Some(crate::notify::Target::Git(repo.clone())),
                        format!("{title} · {}", repo_name(&repo)),
                        body,
                        failed,
                    );
                    this.git_result.insert(repo, result);
                }
                if let Some(w) = shown_root.and_then(|root| this.ws_index(&root)) {
                    this.workspaces[w].repos_stale = true;
                    this.git_poll.changed();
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
    /// 기록 끝부분만 읽어 가볍다. Plan limits a new read lacks keep their last known value.
    fn watch_usage(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(((claude, codex), other, tabs)) = this.update(cx, |this, cx| {
                    (this.running_agents(cx), this.running_other_agent(cx), this.agent_tabs(cx))
                }) else {
                    break;
                };
                let (mut loaded, cache_ends) = cx
                    .background_spawn(async move {
                        // Claude Code is the deep agent with a pid.
                        let claudes = tabs.into_iter().filter(|(_, _, _, _, is_deep, _)| *is_deep);
                        let cache_ends = claudes
                            .filter_map(|(tab, pid, cwd, ..)| Some((tab, usage::cache_ends(pid?, &cwd?)?)))
                            .collect();
                        let loaded = usage::load(
                            claude.as_ref().map(|(pid, cwd)| (*pid, cwd.as_path())),
                            codex.as_ref().map(|(_, cwd)| cwd.as_path()),
                            other,
                        );
                        (loaded, cache_ends)
                    })
                    .await;
                let alive = this
                    .update(cx, |this, cx| {
                        if this.cache_ends != cache_ends {
                            this.cache_ends = cache_ends;
                            cx.notify();
                        }
                        usage::keep_known_limits(&this.usage, &mut loaded, unix_now());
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
                            .map(|(tab, pid, cwd, teammate, deep, status)| {
                                // Claude Code is the deep agent with a pid; another agent's pid is
                                // there for its own hooks (`agent_hooks`).
                                let claude = pid.filter(|_| deep);
                                let disowned = claude.is_some_and(crate::subagents::disowned);
                                let pid = pid.filter(|_| !disowned);
                                let report = agent_report(tab, pid, status && !disowned);
                                let branch = cwd.and_then(|d| crate::workspace::head_branch(&d));
                                ((tab, report, teammate, deep, disowned), (tab, branch))
                            })
                            .unzip()
                    })
                    .await;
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
                        this.apply_agent_states(read, cx);
                        this.update_awake(cx);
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

    /// Terminal tabs with an agent in front: (tab, pid of Claude Code or of another agent with cozzle
    /// hooks, working folder, agent team teammate, Claude Code or Codex rather than another agent from
    /// the table, the agent reports its state with OSC 7501).
    fn agent_tabs(&self, cx: &App) -> Vec<(usize, Option<u32>, Option<PathBuf>, bool, bool, bool)> {
        self.workspaces
            .iter()
            .flat_map(|ws| &ws.tabs)
            .filter_map(|tab| {
                let terminal = tab.terminal.as_ref()?;
                // The host sees only the runtime client; the agent's state comes over the tab's channel.
                if tab.container.is_some() {
                    return Some((tab.id, None, None, false, true, false));
                }
                let cli = Self::terminal_cli(terminal, cx)?;
                let agent = cli.deep;
                let state = terminal.read(cx);
                let fg = state.foreground();
                let hooked = agent == Some(sessions::Agent::Claude)
                    || cli.hooks != crate::agent_cli::Hooks::None;
                let pid = hooked.then(|| self.recording_pid(terminal, cx)).flatten();
                let teammate = fg.is_some_and(|p| crate::agent_state::is_teammate(p.argv()));
                Some((
                    tab.id,
                    pid,
                    state.cwd().map(Path::to_path_buf),
                    teammate,
                    agent.is_some(),
                    cli.program_status(),
                ))
            })
            .collect()
    }

    /// 그 탭이 지금 화면에 보이는지(어느 칸이든).
    fn tab_shown(&self, id: usize) -> bool {
        // Called per alert on every frame: only the viewed workspace can show a tab, so look only there.
        let ws = &self.workspaces[self.active_workspace];
        ws.tabs
            .iter()
            .position(|t| t.id == id)
            .is_some_and(|t| t == self.active_tab || ws.layout.shows(id))
    }

    /// `Report::end_by_title` for a container tab. The title is read after the hooks, so it is never the older one.
    fn end_turn_by_title(
        &mut self,
        tab: usize,
        report: &mut crate::agent_state::Report,
        now: std::time::Instant,
        cx: &App,
    ) -> bool {
        let terminal = self.tab_ref(tab).filter(|tab| tab.container.is_some()).and_then(|tab| tab.terminal.as_ref());
        let says_rest = terminal.is_some_and(|terminal| crate::agent_state::title_rests(terminal.read(cx).title()));
        let is_busy = report.state == Some(Some(crate::agent_state::State::Busy));
        let is_asked = self.asks.iter().any(|ask| ask.tab == Some(tab));
        if !says_rest || !is_busy || is_asked {
            self.title_rests.remove(&tab);
            return false;
        }
        let since = *self.title_rests.entry(tab).or_insert(now);
        report.end_by_title(now.duration_since(since))
    }

    fn apply_agent_states(
        &mut self,
        read: Vec<(usize, crate::agent_state::Report, bool, bool, bool)>,
        cx: &mut Context<Self>,
    ) {
        let now = std::time::Instant::now();
        let mut next = std::collections::HashMap::new();
        let mut streams = std::collections::HashMap::new();
        let mut alerts = Vec::new();
        let mut tasks = std::collections::HashMap::new();
        let before = self.agent_done.clone();
        // 본 탭과 없어진 탭의 마침 표시는 지운다.
        let tabs: std::collections::HashSet<usize> = self
            .workspaces
            .iter()
            .flat_map(|ws| &ws.tabs)
            .map(|t| t.id)
            .collect();
        let mut done = std::mem::take(&mut self.agent_done);
        done.retain(|id| tabs.contains(id) && !self.tab_shown(*id));
        self.agent_done = done;
        let mut finished = Vec::new();
        self.hooked_tabs.clear();
        self.held_working.clear();
        let others: std::collections::HashSet<usize> =
            read.iter().filter(|r| !r.3).map(|r| r.0).collect();
        self.attention.retain(|tab, _| others.contains(tab));
        self.busy_reported.retain(|tab| tabs.contains(tab));
        let turns_before = std::mem::take(&mut self.team_turns);
        for tab in self.workspaces.iter().flat_map(|ws| &ws.tabs).filter(|tab| tab.team_lead().is_some()) {
            let mut turn = turns_before.get(&tab.id).copied().unwrap_or_default();
            match read.iter().find(|r| r.0 == tab.id) {
                Some((_, report, ..)) => turn.step(report, false),
                None => turn.step(&Default::default(), self.at_shell(tab.id, cx)),
            }
            self.team_turns.insert(tab.id, turn);
        }
        self.title_rests.retain(|tab, _| tabs.contains(tab));
        for (tab, mut report, teammate, deep, disowned) in read {
            // An older Claude Code on a session a newer process owns: that session's events belong
            // to the owner's tab, so this tab shows no state, finished turn or terminal notification.
            if disowned {
                self.hooked_tabs.insert(tab);
                self.agent_done.remove(&tab);
                continue;
            }
            let is_ended_by_title = self.end_turn_by_title(tab, &mut report, now, cx);
            if !report.tasks.is_empty() {
                tasks.insert(tab, report.tasks.clone());
            }
            let times = crate::term_activity::times(tab);
            // Other agents report nothing; they wait only while their own notification or bell
            // stands unanswered. Typing in the tab answers it.
            if !deep
                && let Some((at, _)) = self.attention.get(&tab)
                && times.typed.is_some_and(|t| t > *at)
            {
                self.attention.remove(&tab);
            }
            let is_certain = report.is_certain() || is_ended_by_title;
            let reported = if deep || report.exact {
                report.state
            } else if report.hooked {
                crate::agent_state::settle_stale(report.state, times.output, now)
            } else {
                self.attention.get(&tab).map(|(_, what)| {
                    Some(crate::agent_state::State::Waiting {
                        what: what.clone(),
                        asks: true,
                    })
                })
            };
            if report.hooked {
                self.hooked_tabs.insert(tab);
            }
            // 끝난 차례는 한 번만 알린다. 처음 보는 기록은 앱을 켜기 전 것이면 알리지 않는다.
            if let Some(done) = report.finished {
                let seen = self
                    .turns_seen
                    .insert(tab, done.at)
                    .unwrap_or(self.started_ms)
                    .max(self.attached_since(tab).unwrap_or(0));
                // Only a turn some prompt of this app run led to: a resumed or woken session replays old work.
                if crate::agent_state::turn_is_news(&done, seen, teammate, self.started_ms) {
                    finished.push((tab, done));
                }
            }
            let stream = if is_certain {
                Default::default()
            } else {
                crate::agent_state::stream_step(
                    self.agent_streams.get(&tab).copied().unwrap_or_default(),
                    times.output,
                    times.input,
                    now,
                )
            };
            streams.insert(tab, stream);
            let busy_reported = matches!(reported, Some(Some(crate::agent_state::State::Busy)));
            let unreported = reported.is_none();
            let state = crate::agent_state::decide(reported, &stream, now);
            if state.is_none() && crate::pty_client::program_status(tab).is_some_and(|(word, _)| word == "working") {
                self.held_working.insert(tab);
            }
            // 일하다 멈췄는데 그 탭을 안 보고 있으면 마쳤다고 표시한다. 다시 일하면 지운다.
            // Busy that only the output heuristic saw (a redraw, a status line tick) is not work done.
            if state.is_some() {
                self.agent_done.remove(&tab);
            } else if (deep || report.hooked || report.exact)
                && self.agent_states.contains_key(&tab)
                && (self.busy_reported.contains(&tab) || unreported)
                && !self.tab_shown(tab)
                // A command can be left that nothing names, so "finished" could be wrong.
                && !is_ended_by_title
                // Its row under the lead says so, and its turn is not news (`turn_is_news`).
                && !teammate
            {
                self.agent_done.insert(tab);
            }
            if busy_reported {
                self.busy_reported.insert(tab);
            } else if state.is_none() || self.tab_shown(tab) {
                // In view, the end of the turn was seen, also while background work is left.
                self.busy_reported.remove(&tab);
            }
            // 훅이 없는 탭(Codex, 훅 전에 띄운 Claude Code)은 일하다 멈추면 끝난 것으로 본다.
            // Only for Claude Code, Codex and agents that report their state with OSC 7501: other
            // agents' quiet output is not a finished turn.
            if (deep || report.exact)
                && !report.hooked
                && !teammate
                // The user has typed in this app run; output alone never makes a turn.
                && times.typed.is_some()
                && !state.as_ref().is_some_and(crate::agent_state::State::in_turn)
                && self.agent_states.get(&tab).is_some_and(|t| {
                    t.state == crate::agent_state::State::Busy
                        && now.duration_since(t.since()) >= crate::agent_state::POLL_TURN_MIN
                })
            {
                finished.push((
                    tab,
                    crate::agent_state::Finished {
                        at: 0,
                        message: None,
                        background: 0,
                        waits: false,
                        prompt: 0,
                    },
                ));
            }
            let notice = self.terminal_notices.get(&tab).copied();
            let (tracked, alert) =
                crate::agent_state::step(self.agent_states.get(&tab), state, notice, now);
            // 앱 카드로 이미 알린 요청(PermissionRequest 훅)이면 같은 기다림을 다시 알리지 않는다.
            let alert = alert && !self.asks.iter().any(|a| a.tab == Some(tab));
            if let Some(tracked) = tracked {
                if alert {
                    alerts.push((tab, tracked.state.clone()));
                }
                next.insert(tab, tracked);
            }
        }
        let changed = before != self.agent_done
            || tasks != self.agent_tasks
            || turns_before != self.team_turns
            || next.len() != self.agent_states.len()
            || next
                .iter()
                .any(|(tab, t)| self.agent_states.get(tab).map(|p| &p.state) != Some(&t.state));
        // Turn starts and ends. Hooked tabs get their checkpoint from the `UserPromptSubmit` hook, which
        // runs before the agent does anything; the others from here, up to one poll late. The hook of a
        // background session takes none, since it does not know the tab that shows it.
        let busy = |t: &crate::agent_state::Tracked| t.state == crate::agent_state::State::Busy;
        let started: Vec<usize> = next
            .iter()
            .filter(|(tab, t)| {
                let was_in_turn = self.agent_states.get(*tab).is_some_and(|t| t.state.in_turn());
                let hook_does_it = self.hooked_tabs.contains(*tab) && !self.shows_background(**tab);
                busy(t) && !was_in_turn && !hook_does_it
            })
            .map(|(tab, _)| *tab)
            .collect();
        let ended: Vec<usize> = self
            .agent_states
            .iter()
            .filter(|(tab, t)| busy(t) && !next.get(*tab).is_some_and(|t| t.state.in_turn()))
            .map(|(tab, _)| *tab)
            .collect();
        for tab in started {
            self.take_checkpoint(tab, String::new(), None, cx);
        }
        for tab in ended {
            self.checkpoint_turn_ended(tab, cx);
        }
        self.agent_states = next;
        self.agent_tasks = tasks;
        self.agent_streams = streams;
        // A "needs input" notification is no longer true once that wait ends: drop it.
        let states = &self.agent_states;
        self.alerts.retain(|a| match (a.wait, &a.target) {
            (true, Some(crate::notify::Target::Tab(tab))) => states.get(tab).is_some_and(|t| {
                matches!(t.state, crate::agent_state::State::Waiting { asks: true, .. })
            }),
            _ => true,
        });
        for (tab, state) in alerts {
            if self.find_tab(tab).is_none() {
                continue;
            }
            let what = match &state {
                crate::agent_state::State::Waiting { what, .. } => what.as_deref(),
                crate::agent_state::State::Busy | crate::agent_state::State::Background => None,
            };
            let body = crate::agent_state::waiting_body(what);
            let title = tr_args(
                "app.agent.waiting_title",
                &[("name", &self.alert_source(tab, cx))],
            );
            let target = Some(crate::notify::Target::Tab(tab));
            let kind = settings::NotifyKind::NeedsInput;
            self.alert_full(target, title, body, false, None, kind);
            if let Some(alert) = self.alerts.first_mut() {
                alert.wait = true;
            }
        }
        // Per-tab records of closed tabs go here, on the same two-second beat.
        self.turns_seen.retain(|tab, _| tabs.contains(tab));
        self.terminal_notices.retain(|tab, _| tabs.contains(tab));
        self.tab_alerts.retain(|tab, _| tabs.contains(tab));
        self.browser_failed.retain(|tab, _| tabs.contains(tab));
        // A notification about a closed tab cannot be opened: keep it in the list, but not as unread.
        for alert in &mut self.alerts {
            if let Some(crate::notify::Target::Tab(id)) = alert.target
                && !tabs.contains(&id)
            {
                alert.read = true;
            }
        }
        crate::term_activity::retain(|tab| tabs.contains(&tab));
        let panes = self
            .workspaces
            .iter()
            .flat_map(|ws| ws.layout.panes())
            .map(|pane| pane.id)
            .collect();
        self.motion.prune(&tabs, &panes);
        for (tab, done) in finished {
            self.issue_turn_done(tab);
            if self.find_tab(tab).is_none() {
                continue;
            }
            // 같은 차례를 터미널 알림(Codex의 "차례 끝" 등)으로 이미 알렸으면 넘긴다.
            if self
                .tab_alerts
                .get(&tab)
                .is_some_and(|at| now.duration_since(*at) < DONE_QUIET)
                && done.at == 0
            {
                continue;
            }
            let title = tr_args(
                "app.agent.done_title",
                &[("name", &self.alert_source(tab, cx))],
            );
            let body = crate::agent_state::done_body(&done);
            let target = Some(crate::notify::Target::Tab(tab));
            self.alert_full(target, title, body, false, None, settings::NotifyKind::TurnDone);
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

    /// Opens a tab for the user's own click, menu or key, so it may sign in with a saved SSH login.
    fn open_tab(&mut self, workspace: usize, kind: TabKind) {
        let cwd = self.new_tab_dir(workspace, kind);
        let ws = &mut self.workspaces[workspace];
        ws.tabs.push(crate::workspace::Tab::new(kind, cwd));
        ws.open = true;
        let index = ws.tabs.len() - 1;
        crate::ssh_auth::clicked(ws.tabs[index].id, None);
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

    fn close_tab(&mut self, tab: usize, cx: &mut Context<Self>) {
        self.close_tabs(self.active_workspace, |i, _| i == tab, cx);
    }

    /// 조건에 맞는 탭을 닫는다. 보던 탭이 닫히면 그 앞 탭을 본다.
    /// 저장하지 않은 편집 탭이나 프로그램이 도는 터미널이 있으면 먼저 묻는다.
    fn close_tabs(&mut self, workspace: usize, close: impl Fn(usize, usize) -> bool, cx: &mut Context<Self>) {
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
        let then = CloseThen::Tabs {
            root: ws.root.clone(),
            ids,
        };
        if self.needs_confirm(&then) {
            self.close_prompt.get_or_insert(then);
        } else if let CloseThen::Tabs { ids, .. } = then {
            self.close_tabs_now(workspace, |_, id| ids.contains(&id), cx);
        }
    }

    /// 닫히는 탭 중 확인할 탭: (저장하지 않은 편집 탭, 프로그램이 도는 터미널 탭).
    fn tabs_to_confirm(&self, then: &CloseThen) -> (Vec<usize>, Vec<usize>) {
        let confirm_busy = self.settings.confirm_close;
        let tabs: Vec<&crate::workspace::Tab> = match then {
            CloseThen::Tabs { root, ids } => self
                .closing_index(root, ids)
                .map(|w| &self.workspaces[w])
                .map(|ws| ws.tabs.iter().filter(|t| ids.contains(&t.id)).collect())
                .unwrap_or_default(),
            CloseThen::Workspace { root, ids } => self
                .closing_index(root, ids)
                .map(|w| self.workspaces[w].tabs.iter().collect())
                .unwrap_or_default(),
            CloseThen::Quit => self
                .workspaces
                .iter()
                .flat_map(|ws| ws.tabs.iter())
                .collect(),
        };
        // Closing the tab of a background session ends nothing.
        let is_busy = |t: &crate::workspace::Tab| t.busy && !self.shows_background(t.id);
        let flags: Vec<(usize, bool, bool)> = tabs.iter().map(|t| (t.id, t.dirty, is_busy(t))).collect();
        split_confirm(&flags, confirm_busy)
    }

    fn needs_confirm(&self, then: &CloseThen) -> bool {
        let (dirty, busy) = self.tabs_to_confirm(then);
        !dirty.is_empty() || !busy.is_empty()
    }

    /// 확인 창을 창에 붙인다. 고른 단추에 따라 저장하고 닫거나, 버리고 닫거나, 그만둔다.
    fn show_close_prompt(&mut self, then: CloseThen, window: &mut Window, cx: &mut Context<Self>) {
        self.close_asks += 1;
        let (dirty, busy) = self.tabs_to_confirm(&then);
        let exiting = matches!(then, CloseThen::Quit);
        // 끝낼 때는 저장부터 묻고, 일하는 터미널은 그다음에 따로 묻는다.
        if exiting && dirty.is_empty() {
            return self.end_work_and_exit(false, window, cx);
        }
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
        if !dirty.is_empty() && !busy.is_empty() && !exiting {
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
            // Saving both texts of one file would lose the first.
            let texts: Vec<_> = dirty
                .iter()
                .filter_map(|id| self.find_tab(*id).map(|(w, t)| (&self.workspaces[w].tabs[t].file, self.unsaved(*id, cx).buffer)))
                .collect();
            let clash = (1..texts.len()).rev().find(|i| texts[..*i].iter().any(|a| a.0 == texts[*i].0 && a.1 != texts[*i].1));
            if let Some((file, (w, t))) = clash.and_then(|i| Some((texts[i].0.clone()?, self.find_tab(dirty[i])?))) {
                self.select_tab(w, t);
                self.alert_at(
                    Some(crate::notify::Target::File(file.clone())),
                    tr("app.close.save_failed"),
                    format!("{} · {}", display_path(&file), tr("app.close.two_texts")),
                    true,
                );
                cx.notify();
                return;
            }
            let mut saves = Vec::new();
            for id in dirty {
                match self.start_save(*id, cx) {
                    Ok(save) => saves.extend(save),
                    Err((file, error)) => {
                        // What was already sent to a server is still written.
                        saves.into_iter().for_each(Task::detach);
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
            if !saves.is_empty() {
                return self.close_after(then, dirty.to_vec(), saves, window, cx);
            }
        }
        self.close_now(then, asks_save && choice != 0, window, cx);
        self.focus_active(window, cx);
    }

    /// Closes what was asked about once `saves` have written the tabs `dirty` to their servers.
    fn close_after(
        &mut self,
        then: CloseThen,
        dirty: Vec<usize>,
        saves: Vec<Task<()>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (asks, busy) = (self.close_asks, self.tabs_to_confirm(&then).1);
        // A server can take up to a minute to fail; without a word that looks like a hang.
        let at = std::time::Instant::now();
        let notice = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
            let _ = this.update(cx, |this, cx| {
                this.toast = Some((tr("app.close.saving").into(), at));
                cx.notify();
            });
            // It can stay for long, and where it hides the web pages they must come back.
            cx.background_executor().timer(tab_control::TOAST_FOR).await;
            let _ = this.update(cx, |this, cx| {
                this.toast_behind_pages = Some(at);
                cx.notify();
            });
        });
        cx.spawn_in(window, async move |this, cx| {
            for save in saves {
                save.await;
            }
            drop(notice);
            let _ = this.update_in(cx, |this, window, cx| {
                this.toast.take_if(|(_, shown)| *shown == at);
                cx.notify();
                // If the tabs are gone, the user has closed them.
                if this.close_asks != asks || dirty.iter().all(|id| this.find_tab(*id).is_none()) {
                    return;
                }
                // A failed save, or an edit made meanwhile, leaves its tab unsaved.
                let (unsaved, running) = this.tabs_to_confirm(&then);
                if unsaved.iter().any(|id| dirty.contains(id)) {
                    return;
                }
                // The answer did not cover what began during the wait. A quit asks about programs itself.
                let is_new = !matches!(then, CloseThen::Quit) && running.iter().any(|id| !busy.contains(id));
                if is_new || !unsaved.is_empty() {
                    this.close_prompt.get_or_insert(then);
                    return;
                }
                // The user may be typing elsewhere by now.
                let shown = this.active_tab_id();
                this.close_now(then, false, window, cx);
                if this.active_tab_id() != shown {
                    this.focus_active(window, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Closes what was asked about. `drops_text`: the user chose not to save.
    fn close_now(&mut self, then: CloseThen, drops_text: bool, window: &mut Window, cx: &mut Context<Self>) {
        match then {
            CloseThen::Tabs { root, ids } => {
                if let Some(w) = self.closing_index(&root, &ids) {
                    self.close_tabs_now(w, |_, id| ids.contains(&id), cx);
                }
            }
            CloseThen::Workspace { root, ids } => {
                if let Some(w) = self.closing_index(&root, &ids) {
                    self.remove_workspace_now(w, cx);
                }
            }
            // 저장은 끝났다. 일하는 터미널이 있으면 이어서 묻는다.
            CloseThen::Quit => {
                self.end_work_and_exit(drops_text, window, cx);
            }
        }
        cx.notify();
    }

    /// The second step of a quit: asks about working terminals if there are any. `drops_text`: the user
    /// chose not to save, which counts only once cozzle really quits.
    fn end_work_and_exit(&mut self, drops_text: bool, window: &mut Window, cx: &mut Context<Self>) {
        let work = self.exit_work(cx);
        if work.is_empty() && self.exit_worktrees().is_empty() {
            self.finish_exit(false, drops_text, cx);
        } else {
            self.show_quit_prompt(&work, drops_text, window, cx);
        }
    }

    /// For the restart of an update, whose restore file already holds the unsaved text.
    fn discard_all(&mut self) {
        for tab in self.workspaces.iter_mut().flat_map(|ws| ws.tabs.iter_mut()) {
            tab.recovered = None;
            tab.dirty = false;
            tab.busy = false;
        }
    }

    /// 앱을 끝내기 전에 부른다. 저장하지 않은 탭이나 일하는 터미널이 있으면 창을 띄우고 false.
    /// 묻는 창이 2초 안에 뜨지 않으면(화면이 멈춤) 저장할 글이 없을 때만 그냥 끝낸다. 갇히지 않게.
    pub(super) fn confirm_exit(&mut self, cx: &mut Context<Self>) -> bool {
        let dirty = !self.tabs_to_confirm(&CloseThen::Quit).0.is_empty();
        if !dirty && self.exit_work(cx).is_empty() && self.exit_worktrees().is_empty() {
            self.quitting = true;
            return true;
        }
        self.close_prompt.get_or_insert(CloseThen::Quit);
        if !dirty {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if this.close_prompt.is_some() {
                        this.quitting = true;
                        cx.quit();
                    }
                });
            })
            .detach();
        }
        cx.notify();
        false
    }

    /// 끄면 잃을 것이 있는 터미널 탭: 일하거나 답을 기다리는 에이전트, 에이전트 없는 탭의 앞 프로그램.
    /// 프로그램 확인을 끈 설정이면 묻지 않는다.
    fn exit_work(&self, cx: &App) -> Vec<usize> {
        if self.settings.confirm_close { self.working_tabs(cx) } else { Vec::new() }
    }

    /// The names of the worktrees that Git merges or closes now. Quitting asks about them like about `exit_work`:
    /// it loses nothing, but the rest of the steps would not run.
    fn exit_worktrees(&self) -> Vec<String> {
        if self.settings.confirm_close { self.closing_worktrees() } else { Vec::new() }
    }

    fn working_tabs(&self, cx: &App) -> Vec<usize> {
        self.workspaces
            .iter()
            .flat_map(|ws| &ws.tabs)
            .filter(|tab| !self.shows_background(tab.id))
            .filter(|tab| {
                tab.terminal.as_ref().is_some_and(|terminal| {
                    let is_agent = Self::terminal_agent(terminal, cx).is_some();
                    let state = self.agent_states.get(&tab.id).map(|t| &t.state);
                    // A teammate inside the lead's process has no state of its own.
                    let has_agents = is_agent && self.runs_subagents(tab.id);
                    has_agents || crate::agent_state::holds_work(is_agent, state, tab.busy)
                })
            })
            .map(|tab| tab.id)
            .collect()
    }

    /// 일하는 터미널이 있을 때 끝내기 확인: 모두 끝내고 종료 / 백그라운드에서 계속 / 취소.
    /// 백그라운드는 터미널 호스트에 든 터미널이 있을 때만 보인다(앱 안 터미널은 앱과 함께 끝난다).
    fn show_quit_prompt(
        &mut self,
        work: &[usize],
        drops_text: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let names: Vec<String> = work
            .iter()
            .filter_map(|id| self.find_tab(*id))
            .map(|(w, t)| {
                let tab = &self.workspaces[w].tabs[t];
                tab_name(tab).unwrap_or_else(|| tab.kind.label().into())
            })
            .chain(self.exit_worktrees())
            .collect();
        let background = work
            .iter()
            .any(|id| crate::pty_client::session_of(*id).is_some());
        let mut answers = vec![PromptButton::ok(tr("app.quit.end_all"))];
        if background {
            answers.push(PromptButton::new(tr("app.quit.background")));
        }
        answers.push(PromptButton::cancel(tr("common.cancel")));
        let cancel = answers.len() - 1;
        let answer = window.prompt(
            PromptLevel::Warning,
            tr("app.quit.title"),
            Some(&names.join(", ")),
            &answers,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let Ok(choice) = answer.await else {
                return;
            };
            if choice >= cancel {
                return;
            }
            let _ = this.update(cx, |this, cx| this.finish_exit(choice == 1, drops_text, cx));
        })
        .detach();
    }

    /// 앱을 끝낸다. `background`면 업데이트 때처럼 터미널 호스트의 셸을 살려 두고,
    /// 다음에 켠 앱이 다시 붙는다.
    fn finish_exit(&mut self, background: bool, drops_text: bool, cx: &mut Context<Self>) {
        self.quitting = true;
        if background {
            crate::pty_client::DETACH.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if drops_text {
            for tab in self.workspaces.iter_mut().flat_map(|ws| ws.tabs.iter_mut()) {
                tab.dirty = false;
                tab.recovered = None;
            }
        }
        cx.quit();
    }

    /// Closes the matching tabs without asking.
    fn close_tabs_now(&mut self, workspace: usize, close: impl Fn(usize, usize) -> bool, cx: &mut Context<Self>) {
        let Some(ws) = self.workspaces.get(workspace) else {
            return;
        };
        let closed: Vec<usize> = ws
            .tabs
            .iter()
            .enumerate()
            .filter(|(i, tab)| close(*i, tab.id))
            .map(|(_, tab)| tab.id)
            .collect();
        self.leave_closing_popup(workspace, &closed);
        let Some(ws) = self.workspaces.get_mut(workspace) else {
            return;
        };
        let active_id = (workspace == self.active_workspace)
            .then(|| ws.tabs.get(self.active_tab).map(|t| t.id))
            .flatten();
        // The teammates of an agent (tmux_shim) and the pop-ups over a page close with their leader.
        let mut index: usize = 0;
        let mut first_closed = None;
        ws.tabs.retain(|tab| {
            let keep = !closed.contains(&tab.id)
                && !tab.leader.is_some_and(|leader| closed.contains(&leader));
            if !keep {
                first_closed.get_or_insert(index);
                end_tab(tab, cx);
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
        // The panes pick the tab to go on with. Callers move the keyboard to it right away.
        self.sync_workspace(workspace);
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
                    this.palette_changed(window, cx);
                    cx.notify();
                }
                _ => {}
            },
        )
        .detach();
        let focus = input.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        let editor = self.active_editor().is_some();
        self.palette = Some(lsp_view::new_palette(input, editor));
        self.close_menu(cx);
        cx.notify();
    }

    /// 팔레트 검색어에 맞는 단축키 표의 줄.
    fn palette_matches(&self, cx: &App) -> Vec<lsp_view::Row> {
        self.palette
            .as_ref()
            .map_or_else(Vec::new, |palette| Self::palette_rows(palette, cx))
    }

    fn palette_rows(palette: &Palette, cx: &App) -> Vec<lsp_view::Row> {
        let query = palette.input.read(cx).value().to_lowercase();
        let editor = match &palette.list {
            PaletteList::Commands { editor } => *editor,
            PaletteList::Rows(rows) | PaletteList::Symbols { rows, .. } => {
                return lsp_view::filter(rows, &query);
            }
            PaletteList::Rename(_) => return Vec::new(),
            PaletteList::Files { root, files } => return lsp_view::file_rows(root, files, &query),
        };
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
                    .into()
                })
                .into_iter()
                .collect();
        }
        let words: Vec<&str> = query.split_whitespace().collect();
        shortcuts::table()
            .into_iter()
            .chain(editor.then(code_editor::palette_commands).into_iter().flatten())
            .filter(|s| !s.action.partial_eq(&CommandPalette))
            .filter(|s| {
                let label = s.label.to_lowercase();
                words.iter().all(|w| label.contains(w))
            })
            .map(Into::into)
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
        if matches!(self.palette.as_ref().map(|p| &p.list), Some(PaletteList::Rename(_))) {
            self.request_rename(window, cx);
            return;
        }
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

    /// Moves the shortcut hints on (`key_hints`) and starts or drops the wait.
    fn hint_event(&mut self, event: HintEvent, cx: &mut Context<Self>) {
        let before = self.key_hints;
        self.key_hints = before.next(event);
        if self.key_hints == before {
            return;
        }
        self.hint_wait = matches!(self.key_hints, KeyHints::Waiting(_)).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(HINT_DELAY).await;
                this.update(cx, |this, cx| this.hint_event(HintEvent::Waited, cx)).ok();
            })
        });
        match (before, self.key_hints) {
            (_, KeyHints::Shown(_)) => self.leaving_hints = None,
            (KeyHints::Shown(modifier), _) => {
                // A window that is no longer in front may not draw the rest of a fade.
                let is_leaving_window = matches!(event, HintEvent::WindowActive(false));
                self.leaving_hints = (!is_leaving_window)
                    .then(|| crate::motion::Leaving::new(modifier, cx))
                    .flatten();
            }
            _ => return,
        }
        cx.notify();
    }

    /// Reports every key, before any handler can stop it, and window switches to the hints.
    fn watch_hint_keys(window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        cx.intercept_keystrokes(move |event, _, cx| {
            let input = HintEvent::Input(event.keystroke.modifiers);
            weak.update(cx, |this, cx| this.hint_event(input, cx)).ok();
        })
        .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            this.hint_event(HintEvent::WindowActive(window.is_window_active()), cx);
        })
        .detach();
    }

    /// Reports clicks, drags and scrolls anywhere in the window to the hints. Painted first, so no
    /// other view can stop the event before.
    fn hint_input_watch(cx: &Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let used = move |modifiers: Modifiers, cx: &mut App| {
            weak.update(cx, |this, cx| this.hint_event(HintEvent::Input(modifiers), cx)).ok();
        };
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let (click, drag, scroll) = (used.clone(), used.clone(), used);
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        click(event.modifiers, cx);
                    }
                });
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.pressed_button.is_some() {
                        drag(event.modifiers, cx);
                    }
                });
                window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                    // Fingers resting on a trackpad send scrolls that move nothing.
                    let moved = event.delta.pixel_delta(px(1.)) != Point::default();
                    if phase == DispatchPhase::Capture && moved {
                        scroll(event.modifiers, cx);
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    /// The hints to draw now, fading ones included.
    fn shown_hints(&self) -> Option<ShownHints> {
        if let KeyHints::Shown(modifier) = self.key_hints {
            return Some(ShownHints { modifier, opacity: 1. });
        }
        let leaving = self.leaving_hints.as_ref().filter(|l| !l.done())?;
        Some(ShownHints { modifier: leaving.item, opacity: leaving.opacity() })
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
        let modifiers = Modifiers {
            platform: key.cmd,
            control: key.ctrl,
            alt: key.alt,
            shift: key.shift,
            function: false,
        };
        let Some(name) = &key.key else {
            self.hint_event(HintEvent::Modifiers(modifiers), cx);
            return;
        };
        self.hint_event(HintEvent::Input(modifiers), cx);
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
        if let Some(action) = shortcuts::find(&mods, name)
            && (key.trusted || shortcuts::safe_from_page(&*action))
        {
            window.dispatch_action(action, cx);
        }
    }

    /// 지금 누르고 있는 보조 키로 부르는 동작이면 그 이름표.
    fn held_badge(&self, label: &str) -> Option<Div> {
        key_badge(label, self.shown_hints()?)
    }

    /// `held_badge` of the number key that goes to tab `t` of the workspace in view.
    fn number_badge(&self, t: usize) -> Option<Div> {
        self.shown_hints()?;
        self.held_badge(&tr_args("shortcuts.select_tab", &[("n", &self.tab_number(t)?)]))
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
        self.menu = Some(Menu::new(at, entries));
        cx.notify();
    }

    /// Opens the menu of `control`, a button or row pressed with the left button. A second press on it
    /// closes the menu and leaves it closed.
    fn open_control_menu(
        &mut self,
        control: impl Into<ElementId>,
        mut menu: Menu<Self>,
        cx: &mut Context<Self>,
    ) {
        let control = control.into();
        if self.is_shut_by_press(&control) {
            return;
        }
        menu.control = Some(control);
        self.menu = Some(menu);
        cx.notify();
    }

    fn is_shut_by_press(&self, control: &ElementId) -> bool {
        self.shut_by_press.as_ref() == Some(control)
    }

    /// Forgets `shut_by_press` when its press ends, wherever the button is released. Painted before
    /// the menus, so a new press clears it before a menu notes that press.
    fn menu_press_watch(cx: &Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let forget = move |cx: &mut App| {
            weak.update(cx, |this, _| this.shut_by_press = None).ok();
        };
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let on_down = forget.clone();
                window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        on_down(cx);
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        // After the click, and after an action the click dispatched (itself deferred).
                        let forget = forget.clone();
                        cx.defer(move |cx| cx.defer(move |cx| forget(cx)));
                    }
                });
            },
        )
        .absolute()
        .size_0()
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
        self.renaming_sub = None;
        self.type_name(current, tr("app.tab.rename_placeholder"), window, cx);
    }

    /// Puts the keyboard in the rename field with `current` selected.
    fn type_name(&mut self, current: String, placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.rename_input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx);
            input.set_value(current, window, cx);
            input.select_all(window, cx);
        });
        let focus = self.rename_input.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        cx.notify();
    }

    /// 입력한 이름을 붙인다. 비우면 원래 이름으로 돌아간다.
    fn commit_rename(&mut self, cx: &mut Context<Self>) {
        let name = self.rename_input.read(cx).value().trim().to_owned();
        if let Some((w, old)) = self.renaming_sub.take() {
            self.name_sub(w, &old, &name, cx);
        }
        let Some((id, _)) = self.renaming.take() else {
            return;
        };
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
        if dragged.workspace != workspace {
            return;
        }
        let ws = &mut self.workspaces[workspace];
        // 끄는 사이 에이전트가 탭을 열거나 닫아 자리가 밀렸을 수 있어 id로 찾는다.
        let Some(from) = ws.tabs.iter().position(|t| t.id == dragged.id) else {
            return;
        };
        if from == to {
            return;
        }
        // 끌어 옮긴 탭은 계속 둘 탭이다.
        ws.tabs[from].preview = false;
        let active_id = ws.tabs.get(self.active_tab).map(|t| t.id);
        let tab = ws.tabs.remove(from);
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
        let Some(ws) = self.workspaces.get(workspace) else {
            return;
        };
        let ids = ws.tabs.iter().map(|t| t.id).collect();
        let then = CloseThen::Workspace { root: ws.root.clone(), ids };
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
            workspace_close_detail(ws.tabs.len(), ws.tabs.iter().filter(|t| t.busy && !self.shows_background(t.id)).count());
        let (root, ids) = (ws.root.clone(), ws.tabs.iter().map(|t| t.id).collect::<Vec<_>>());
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
                // The order may have changed while asking.
                let Some(w) = this.closing_index(&root, &ids) else {
                    return;
                };
                let then = CloseThen::Workspace { root, ids };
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
            end_tab(tab, cx);
        }
        self.workspaces.remove(workspace);
        // These hold a position in the list, which has just shifted.
        self.anim.workspace = None;
        self.new_tab_menu = None;
        self.close_menu(cx);
        if self.active_workspace == workspace {
            // The neighbour shows the tab it showed last, not its first one.
            self.show_workspace(workspace.min(self.workspaces.len() - 1));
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
        // "Others" and "to the right" are the tabs the user sees next to it: those of its sub-workspace.
        let mates = self.workspaces[workspace].order_in(place, tab.sub.as_deref());
        let place_among = mates.iter().position(|&t| t == index).unwrap_or(0);
        let mut entries = self.tab_agent_entries(workspace, index, cx);
        entries.extend([
            item(tr("app.tab.rename"), move |this: &mut Self, window, cx| {
                this.start_rename(id, place, window, cx)
            }),
            item(
                tr("app.tab.duplicate"),
                move |this: &mut Self, window, cx| this.duplicate_tab(id, window, cx),
            ),
        ]);
        if let Some(browser) = &tab.browser {
            let browser = browser.clone();
            entries.push(item(tr("app.tab.reload"), move |_: &mut Self, _, cx| {
                browser.read(cx).reload(cx);
            }));
        }
        entries.extend(self.files_entry(workspace));
        entries.extend(path_entries(cwd, None, tr("app.menu.copy_cwd")));
        entries.push(item(tr("shortcuts.copy_tab_id"), move |this: &mut Self, _, cx| {
            this.copy_tab_id(id, cx)
        }));
        entries.push(separator());
        entries.push(item(
            tr("common.close_tab"),
            move |this: &mut Self, window, cx| {
                if let Some((w, _)) = this.find_tab(id) {
                    this.close_tabs(w, |_, tab| tab == id, cx);
                    this.focus_active(window, cx);
                }
            },
        ));
        if mates.len() > 1 {
            entries.push(danger(
                tr("app.tab.close_others"),
                move |this: &mut Self, window, cx| {
                    if let Some((w, t)) = this.find_tab(id) {
                        let mates = this.workspaces[w].section(this.workspaces[w].tabs[t].sub.as_deref());
                        this.close_tabs(w, |i, _| i != t && mates.contains(&i), cx);
                        this.focus_active(window, cx);
                    }
                },
            ));
        }
        if place_among + 1 < mates.len() {
            entries.push(danger(
                tr("app.tab.close_right"),
                move |this: &mut Self, window, cx| {
                    if let Some((w, t)) = this.find_tab(id) {
                        let mut mates = this.workspaces[w].order_in(place, this.workspaces[w].tabs[t].sub.as_deref());
                        let after = mates.iter().position(|&i| i == t).map_or(mates.len(), |at| at + 1);
                        mates.drain(..after);
                        this.close_tabs(w, |i, _| mates.contains(&i), cx);
                        this.focus_active(window, cx);
                    }
                },
            ));
        }
        entries.extend(self.split_entries(workspace, id));
        entries.extend(self.move_to_sub_entries(workspace, index));
        let _ = cx;
        entries
    }

    /// The agent terminal tab that last drove tab (w, t) through `cozzle` and is still open, with the
    /// agent's name.
    pub(super) fn tab_owner(&self, w: usize, t: usize) -> Option<(usize, &'static str)> {
        let tab = self.workspaces.get(w)?.tabs.get(t)?;
        tab.agents.iter().rev().find(|(id, _)| self.find_tab(*id).is_some()).copied()
    }

    /// Top of a tab's menu: which agent works on it, and a jump to that agent's tab. A terminal
    /// running an agent shows its own agent; a tab no agent touched shows nothing.
    fn tab_agent_entries(&self, w: usize, t: usize, cx: &App) -> Vec<menu::Entry<Self>> {
        let tab = &self.workspaces[w].tabs[t];
        let own = tab.terminal.as_ref().and_then(|term| Self::terminal_cli(term, cx));
        if let Some(cli) = own {
            return vec![menu::info(cli.label), separator()];
        }
        let Some((owner, agent)) = self.tab_owner(w, t) else {
            return Vec::new();
        };
        let Some((ow, ot)) = self.find_tab(owner) else {
            return Vec::new();
        };
        // The owner tab's own name and id; the agent kind only stands in for an empty title.
        let mut title = tab_label(&self.workspaces[ow].tabs[ot], cx).trim().to_string();
        if title.is_empty() {
            title = crate::agent_cli::by_id(agent).map_or(agent, |cli| cli.label).to_string();
        }
        let mut label = tr_args("app.tab.owner", &[("tab", &title), ("id", &owner)]);
        if ow != w {
            label = format!("{label} ({})", self.workspaces[ow].name);
        }
        vec![
            menu::info(label),
            item(tr("app.tab.owner_jump"), move |this: &mut Self, window, cx| {
                if let Some((w, t)) = this.find_tab(owner) {
                    this.select_tab(w, t);
                    this.focus_active(window, cx);
                }
            }),
            separator(),
        ]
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
        (copy.sub, copy.placed) = (source.sub.clone(), true);
        copy.repo = source.repo.clone();
        copy.browser_session = source.browser_session.clone();
        copy.ssh = source.ssh.as_ref().filter(|s| s.own_login().is_some()).map(|s| crate::workspace::SshTab {
            sftp: s.sftp.clone(),
            login: s.login.clone(),
            ..Default::default()
        });
        crate::ssh_auth::clicked(copy.id, copy.ssh.as_ref().and_then(|s| s.own_login()));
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
                        this.open_tab_in(workspace, None, kind);
                        this.focus_active(window, cx);
                    },
                )
            })
            .collect();
        entries.push(item(tr("sub.menu.new"), move |this: &mut Self, window, cx| {
            this.start_new_sub(workspace, window, cx)
        }));
        entries.extend(self.files_entry(workspace));
        entries.extend(self.container_entries(workspace));
        entries.extend(self.worktree_entries(workspace));
        entries.extend(path_entries(root, None, tr("common.copy_path")));
        entries.extend(self.workspace_order_entries(workspace));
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
            if self.is_split() {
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
        let folder = dir.clone();
        entries.push(item(
            tr("app.files.find_in_folder"),
            move |this: &mut Self, window, cx| this.find_in_folder(&folder, window, cx),
        ));
        let here = dir.clone();
        entries.push(item(
            tr("app.menu.open_terminal_here"),
            move |this: &mut Self, window, cx| {
                this.open_terminal_at(here.clone(), window, cx)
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
            entries.push(item(tr("common.paste"), move |this: &mut Self, window, cx| {
                this.paste_file(into.clone(), window, cx)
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
                this.after_file_change(&root, done.map(|_| ()), cx);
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
        let other = side.then(|| self.other_pane()).flatten();
        match self.open_file(path, None, false, window, cx) {
            Ok(id) => {
                if let Some(other) = other
                    && self.layout().pane_of(id) != Some(other)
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
        let target = match &edit {
            FileEdit::Rename(path) => path.clone(),
            FileEdit::Create { dir, .. } => dir.join(&name),
        };
        if self.is_trashing(&target) {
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
                let real = dunce::canonicalize(&path).ok();
                crate::file_ops::rename(&root, &path, &name)
                    .map(|to| self.follow_move(&path, real, &to, window, cx))
            }
            FileEdit::Create { dir, is_dir } => crate::file_ops::create(&root, &dir, &name, is_dir)
                .map(|made| {
                    if !is_dir {
                        self.open_file_from_menu(&made, false, window, cx);
                    }
                }),
        };
        self.after_file_change(&root, done, cx);
    }

    /// 옮기거나 이름을 바꾼 뒤 펼친 폴더·편집 탭·잘라 둔 항목의 경로를 따라 바꾼다.
    /// 편집 탭은 실제 경로를 쓰므로 `from_real`은 옮기기 전에 구해 둔다.
    fn follow_move(
        &mut self,
        from: &Path,
        from_real: Option<PathBuf>,
        to: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::file_ops::repath;
        let to_real = dunce::canonicalize(to).ok();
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
                    let is_picture = crate::remote::locate(&moved).is_none() && crate::media::is_svg(&moved);
                    match tab.media.clone() {
                        // An SVG that became another kind of text.
                        Some(_) if tab.editor.is_some() && !is_picture => {
                            tab.media = None;
                            tab.markdown_view = false;
                        }
                        Some(media) => media.update(cx, |media, cx| {
                            media.set_path(&moved);
                            media.reload(cx);
                        }),
                        None if tab.editor.is_some() && is_picture => {
                            tab.media = Some(cx.new(|cx| MediaView::new(&moved, window, cx)));
                        }
                        None => {}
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
    fn paste_file(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some((from, cut)) = self.file_clip.clone() else {
            return;
        };
        let root = self.workspaces[self.active_workspace].root.clone();
        let to = dir.join(from.file_name().unwrap_or_default());
        if cut && self.is_trashing(&from) || self.is_trashing(&to) {
            return;
        }
        let real = dunce::canonicalize(&from).ok();
        let done = crate::file_ops::paste(&root, &from, &dir, cut).map(|to| {
            if cut {
                self.file_clip = None;
                self.follow_move(&from, real, &to, window, cx);
            }
            if dir != root {
                self.workspaces[self.active_workspace].expanded.insert(dir);
            }
        });
        self.after_file_change(&root, done, cx);
    }

    /// Whether `path`, something in it or a folder it is in is on its way to the Trash. Nothing else may move it
    /// or put a file there until that is done, or the Trash could take something the user did not mean.
    fn is_trashing(&self, path: &Path) -> bool {
        self.trashing.iter().any(|gone| path.starts_with(gone) || gone.starts_with(path))
    }

    /// Asks before `path` goes to the Trash.
    fn confirm_trash(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_trashing(&path) {
            return;
        }
        let root = self.workspaces[self.active_workspace].root.clone();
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
                // A failure is shown as a notification.
                let _ = this.update(cx, |this, cx| this.trash_file(&root, &path, || Ok(()), cx).detach());
            }
        })
        .detach();
    }

    /// Sends `path` in the workspace `root` to the Trash in the background, right after `check` passed there.
    fn trash_file(
        &mut self,
        root: &Path,
        path: &Path,
        check: impl FnOnce() -> Result<(), String> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        if self.is_trashing(path) {
            return Task::ready(Err(already_trashing(path)));
        }
        self.trashing.insert(path.to_path_buf());
        cx.notify();
        let (root, path) = (root.to_path_buf(), path.to_path_buf());
        cx.spawn(async move |this, cx| {
            let (at, gone) = (root.clone(), path.clone());
            let (real, done) = cx
                .background_spawn(async move {
                    // Editor tabs hold the real path, which nothing finds afterwards.
                    let real = dunce::canonicalize(&gone).ok();
                    (real, check().and_then(|()| crate::file_ops::trash(&at, &gone)))
                })
                .await;
            this.update(cx, |this, cx| {
                this.trashing.remove(&path);
                if done.is_ok() {
                    this.forget_file(&path, real.as_deref(), cx);
                }
                this.after_file_change(&root, done.clone(), cx);
            })
            .ok();
            done
        })
    }

    /// `path` went to the Trash: closes the editor tabs of the files in it (`real` is where it was). A tab with
    /// unsaved text stays, so that no text is lost; saving it makes the file again.
    fn forget_file(&mut self, path: &Path, real: Option<&Path>, cx: &mut Context<Self>) {
        for w in 0..self.workspaces.len() {
            let ws = &mut self.workspaces[w];
            ws.expanded.retain(|p| !p.starts_with(path));
            let was_in_it = |file: &PathBuf| real.is_some_and(|real| file.starts_with(real));
            let gone: Vec<usize> = ws
                .tabs
                .iter()
                .filter(|t| !t.dirty && t.file.as_ref().is_some_and(was_in_it))
                .map(|t| t.id)
                .collect();
            if !gone.is_empty() {
                self.close_tabs(w, |_, id| gone.contains(&id), cx);
            }
        }
        if self.file_clip.as_ref().is_some_and(|(c, _)| c.starts_with(path)) {
            self.file_clip = None;
        }
    }

    /// After a file in the workspace `root` changed: a failure becomes a notification, and the Git status is
    /// read again. The list itself is read when it is drawn.
    fn after_file_change(&mut self, root: &Path, done: Result<(), String>, cx: &mut Context<Self>) {
        if let Err(error) = done {
            self.alert_at(
                Some(crate::notify::Target::Workspace(root.to_path_buf())),
                tr("app.files.failed"),
                error,
                true,
            );
        }
        if let Some(w) = self.ws_index(root) {
            self.workspaces[w].repos_stale = true;
        }
        self.refresh_marks(cx);
        cx.notify();
    }

    /// A terminal in `cwd`, from the user's own menu click.
    fn open_terminal_at(&mut self, cwd: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tab_at(TabKind::Shell, cwd, None, window, cx);
        if let Some(id) = self.active_tab_id() {
            crate::ssh_auth::clicked(id, None);
        }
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

    /// The file problem bar above an editor: changed on disk, or a failed save.
    fn render_file_notice(
        &self,
        tab: &crate::workspace::Tab,
        editor: &Entity<EditorState>,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        use crate::lsp::{banner_button, bar};
        let id = tab.id;
        if tab.file_notice.is_none() && code_editor::read_only(editor, cx) {
            let max = (ws_git::MAX_EDIT_BYTES / 1024 / 1024).to_string();
            return Some(bar("file-read-only", tr_args("app.file_notice.read_only", &[("max", &max)]), None));
        }
        match tab.file_notice.as_ref()? {
            ws_git::FileNotice::Changed => {
                let editor = editor.clone();
                Some(
                    bar("file-changed", tr("app.file_notice.changed"), None)
                        .child(
                            banner_button("file-reload", tr("app.file_notice.reload"), true)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.reload_tab(id, &editor, window, cx)
                                })),
                        )
                        .child(
                            banner_button("file-keep", tr("app.file_notice.keep"), false)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(tab) = this.tab_mut(id) {
                                        tab.file_notice = None;
                                    }
                                    cx.notify();
                                })),
                        ),
                )
            }
            ws_git::FileNotice::SaveFailed { reason, raw } => {
                let open = tab.notice_details;
                let locked = self.workspaces.get(self.active_workspace).is_some_and(remote_view::waits_for_unlock);
                let details = if open {
                    tr("app.file_notice.hide_details")
                } else {
                    tr("app.file_notice.details")
                };
                Some(
                    bar(
                        "file-save-failed",
                        format!("{} · {reason}", tr("app.alert.file_save_failed")),
                        open.then(|| raw.clone()),
                    )
                    .when(locked, |d| {
                        d.child(banner_button("file-unlock", tr("logins.vault.unlock"), true).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.jump_panel(Panel::Files, cx);
                                this.ask_unlock(window, cx);
                            }),
                        ))
                    })
                    .when(!locked, |d| d.child(
                        banner_button("file-retry", tr("lsp.notice.retry"), true).on_click(
                            cx.listener(move |this, _, _, cx| {
                                if let Err((file, error)) = this.save_tab(id, cx) {
                                    this.alert_at(
                                        Some(crate::notify::Target::File(file.clone())),
                                        tr("app.alert.file_save_failed"),
                                        format!("{} · {error}", display_path(&file)),
                                        true,
                                    );
                                }
                                cx.notify();
                            }),
                        ),
                    ))
                    .child(banner_button("file-details", details, false).on_click(
                        cx.listener(move |this, _, _, cx| {
                            if let Some(tab) = this.tab_mut(id) {
                                tab.notice_details = !tab.notice_details;
                            }
                            cx.notify();
                        }),
                    )),
                )
            }
        }
    }

    /// Replaces an editor's text with the file on disk, dropping unsaved changes.
    fn reload_tab(
        &mut self,
        id: usize,
        editor: &Entity<EditorState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = self.tab_mut(id).and_then(|t| t.file.clone()) else {
            return;
        };
        if crate::remote::locate(&file).is_some() {
            return self.reload_remote(id, editor, file, window, cx);
        }
        match ws_git::read_text(&file) {
            Ok(text) => {
                editor.update(cx, |state, cx| {
                    let cursor = state.cursor_position();
                    state.set_value(text, window, cx);
                    state.set_cursor_position(cursor, window, cx);
                });
                if let Some(tab) = self.tab_mut(id) {
                    tab.dirty = false;
                    tab.file_notice = None;
                    tab.modified = ws_git::modified_time(&file);
                }
            }
            Err(error) => self.alert_at(
                Some(crate::notify::Target::File(file.clone())),
                tr("common.open_file_failed"),
                format!("{} · {error}", display_path(&file)),
                true,
            ),
        }
        cx.notify();
    }

    /// The language server bar above an editor, with Install and Settings wired to the app.
    fn render_lsp_notice(
        &self,
        editor: &Entity<EditorState>,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let install = cx.listener(|this, id: &&'static str, window, cx| {
            this.install_language_server(id, window, cx)
        });
        let settings = cx.listener(|this, _: &(), _, cx| {
            this.settings_tab = SettingsTab::Language;
            this.jump_panel(Panel::Settings, cx);
        });
        crate::lsp::notice(
            editor,
            std::rc::Rc::new(move |id, window, cx| install(&id, window, cx)),
            std::rc::Rc::new(move |window, cx| settings(&(), window, cx)),
        )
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
                this.open_terminal_at(here.clone(), window, cx)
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
                    this.close_tabs(w, |_, id| id == tab, cx);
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
        let Some((w, _)) = self.find_tab(tab) else {
            return;
        };
        if w != self.active_workspace {
            return;
        }
        self.sync_split();
        let Some(pane) = self.layout().pane_of(tab) else {
            return;
        };
        let new = self.push_terminal(w, cwd);
        self.place_with(new, tab);
        crate::ssh_auth::clicked(new, None);
        self.with_layout(w, |l| l.split_pane(pane, down, new, false));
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
        // A remote file is read in the background once its tab shows (`ensure_editor`).
        let remote = crate::remote::locate(path).is_some();
        let path = if remote {
            path.to_path_buf()
        } else {
            dunce::canonicalize(path)
                .map_err(|e| format!("파일을 찾지 못했습니다: {e}"))?
        };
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
                let is_media = !remote && crate::media::is_media(&path);
                let text = if remote {
                    None
                } else if is_media {
                    // A viewer says itself what is wrong with a file; only an SVG has text to edit.
                    read_svg_text(&path)
                } else {
                    Some(ws_git::read_text(&path)?)
                };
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
                let media = is_media.then(|| self.make_viewer(&path, window, cx));
                let editor = text.map(|text| self.make_editor(&path, text, window, cx));
                let previewing = self.workspaces[w].tabs.iter().find(|tab| tab.preview).map(|tab| tab.id);
                let reuse = previewing.filter(|_| preview).and_then(|id| {
                    // It may be in a sub-workspace the user left. It comes along to where a new tab would open.
                    let sub = self.current_sub(w).map(str::to_owned);
                    self.move_to_sub(id, sub.as_deref());
                    Some(self.find_tab(id)?.1)
                });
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
                tab.markdown_view = has_preview(&path);
                tab.modified = if remote {
                    None
                } else {
                    ws_git::modified_time(&path)
                };
                tab.editor = editor;
                tab.media = media;
                tab.file = Some(path);
                if remote {
                    tab.file_notice = None;
                    tab.cursor = line.map(|l| (l.saturating_sub(1), 0));
                }
                let id = tab.id;
                ws.open = true;
                self.remote_loads.remove(&id);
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
        let read_only = text.len() as u64 > ws_git::MAX_EDIT_BYTES;
        let editor = code_editor::new_editor(path, project, text, window, cx);
        // Language servers run here and cannot read a server's files; a read-only file needs none.
        if crate::remote::locate(path).is_none() && !read_only {
            crate::lsp::attach(&editor, path, project, window, cx);
        }
        crate::blame::attach(&editor, path, cx);
        crate::git_gutter::attach(&editor, path, cx);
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
        if tab.kind != TabKind::Editor || tab.editor.is_some() || tab.media.is_some() {
            return;
        }
        let (id, file) = (tab.id, tab.file.clone().unwrap_or_default());
        let recovered = tab.recovered.clone();
        // Recovered text was based on the file as it was then, so `check_files` warns if it changed since.
        let based_on = tab.modified.filter(|_| recovered.is_some());
        if crate::remote::locate(&file).is_none() && crate::media::is_media(&file) {
            let media = self.make_viewer(&file, window, cx);
            let modified = based_on.or_else(|| ws_git::modified_time(&file));
            if let Some(tab) = self.tab_mut(id) {
                tab.media = Some(media);
                tab.modified = modified;
            }
            let is_recovered = recovered.is_some();
            match recovered.or_else(|| read_svg_text(&file)) {
                Some(text) => self.install_editor(id, &file, text, modified, is_recovered, window, cx),
                None => self.focus_active(window, cx),
            }
            return;
        }
        if recovered.is_none() && crate::remote::locate(&file).is_some() {
            return self.load_remote_editor(id, file, window, cx);
        }
        let read = match recovered.clone() {
            Some(text) => Ok(text),
            None => ws_git::read_text(&file),
        };
        match read {
            Ok(text) => {
                let is_remote = crate::remote::locate(&file).is_some();
                // Without a time nothing would ever warn that the file on the server changed.
                let unknown = is_remote.then_some(std::time::UNIX_EPOCH);
                let modified = based_on.or_else(|| ws_git::modified_time(&file)).or(unknown);
                self.install_editor(id, &file, text, modified, recovered.is_some(), window, cx);
                if is_remote {
                    if let Some(tab) = self.tab_mut(id) {
                        tab.unchecked = true;
                    }
                    self.check_remote_files(window, cx);
                }
            }
            Err(error) => {
                self.alert_at(
                    Some(crate::notify::Target::File(file.clone())),
                    tr("common.open_file_failed"),
                    format!("{} · {error}", display_path(&file)),
                    true,
                );
                self.close_tabs(self.active_workspace, |_, tab| tab == id, cx);
                // This runs while the window draws, after the panes were matched to the tabs; match
                // them again so the tab strip does not read the closed tab's place.
                self.sync_split();
            }
        }
    }

    /// Gives editor tab `id` its editor with `text`. `recovered` text was unsaved, so the tab stays dirty.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn install_editor(
        &mut self,
        id: usize,
        file: &Path,
        text: String,
        modified: Option<std::time::SystemTime>,
        recovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(cursor) = self.tab_mut(id).map(|t| t.cursor) else {
            return;
        };
        let editor = self.make_editor(file, text, window, cx);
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
            tab.modified = modified;
            // 저장하지 않았던 글은 고친 탭으로 되살린다.
            tab.dirty = recovered;
            tab.recovered = None;
            tab.cursor = None;
        }
        // 복원한 편집 탭도 열자마자 입력을 받는다.
        if self.active_tab_id() == Some(id) {
            self.focus_active(window, cx);
        }
    }

    /// 편집 탭 파일이 디스크에서 바뀌었는지 2초마다 본다. 고치지 않은 탭은 다시 읽고,
    /// 고치던 탭은 덮어쓰지 않고 알린다.
    fn watch_files(window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            for tick in 1usize.. {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
                if this
                    .update_in(cx, |this, window, cx| {
                        this.check_files(window, cx);
                        // Files on a server are asked about less often.
                        if tick % 5 == 0 {
                            this.check_remote_files(window, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn make_viewer(&self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> Entity<MediaView> {
        let media = cx.new(|cx| MediaView::new(path, window, cx));
        cx.subscribe_in(&media, window, |this, _, key: &crate::browser::PageKey, window, cx| {
            this.page_key(key, window, cx)
        })
        .detach();
        media
    }

    fn check_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changed: Vec<(usize, PathBuf, std::time::SystemTime, bool)> = self
            .workspaces
            .iter()
            .flat_map(|ws| ws.tabs.iter())
            .filter(|tab| tab.editor.is_some() || tab.media.is_some())
            .filter_map(|tab| {
                let file = tab.file.clone()?;
                let now = ws_git::modified_time(&file)?;
                // A viewer also waits for a file that was missing.
                (tab.modified.map_or(tab.media.is_some(), |seen| seen != now))
                    .then_some((tab.id, file, now, tab.dirty))
            })
            .collect();
        if !changed.is_empty() {
            cx.notify();
        }
        for (id, file, now, dirty) in changed {
            if let Some(tab) = self.tab_mut(id) {
                tab.modified = Some(now);
                if dirty {
                    tab.file_notice = Some(ws_git::FileNotice::Changed);
                }
                if let Some(media) = tab.media.clone() {
                    media.update(cx, |media, cx| media.reload(cx));
                }
                if tab.editor.is_none() {
                    continue;
                }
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
    }

    /// 보는 편집 탭의 글을 파일에 쓴다.
    fn save_file(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.active_tab_id() {
            self.save_tab_or_alert(id, cx);
        }
    }

    fn save_tab_or_alert(&mut self, id: usize, cx: &mut Context<Self>) {
        if let Err((file, error)) = self.save_tab(id, cx) {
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
        if let Some(save) = self.start_save(id, cx)? {
            save.detach();
        }
        Ok(())
    }

    /// Like `save_tab`. A file on a server is written by the returned task, which puts a failure on the tab.
    fn start_save(&mut self, id: usize, cx: &mut Context<Self>) -> Result<Option<Task<()>>, (PathBuf, String)> {
        let Some((w, t)) = self.find_tab(id) else {
            return Ok(None);
        };
        let tab = &self.workspaces[w].tabs[t];
        // Text that came back has no editor until its tab is looked at.
        let is_unopened = tab.editor.is_none();
        let text = tab.editor.as_ref().map(|e| e.read(cx).value().to_string()).or_else(|| tab.recovered.clone());
        let (Some(file), Some(text)) = (tab.file.clone(), text) else {
            return Ok(None);
        };
        if crate::remote::locate(&file).is_some() {
            if is_unopened {
                let tab = &mut self.workspaces[w].tabs[t];
                tab.unchecked = true;
                tab.modified.get_or_insert(std::time::UNIX_EPOCH);
            }
            return Ok(Some(self.save_remote(id, file, text, cx)));
        }
        // `check_files` asks only about opened tabs.
        let now = ws_git::modified_time(&file);
        if is_unopened && now.is_some() && now != tab.modified {
            let tab = &mut self.workspaces[w].tabs[t];
            tab.modified = now;
            tab.file_notice = Some(ws_git::FileNotice::Changed);
            return Err((file, tr("app.file_notice.changed").into()));
        }
        if let Err(error) = std::fs::write(&file, text.as_bytes()) {
            let reason = ws_git::io_reason(&error);
            let tab = &mut self.workspaces[w].tabs[t];
            tab.file_notice = Some(ws_git::FileNotice::SaveFailed {
                reason: reason.clone(),
                raw: error.to_string(),
            });
            tab.notice_details = false;
            return Err((file, reason));
        }
        crate::lsp::saved(&file);
        let tab = &mut self.workspaces[w].tabs[t];
        tab.file_notice = None;
        tab.dirty = false;
        tab.recovered = None;
        tab.preview = false;
        tab.modified = ws_git::modified_time(&file);
        if let Some(media) = tab.media.clone() {
            media.update(cx, |media, cx| media.reload(cx));
        }
        self.workspaces[w].repos_stale = true;
        self.git_poll.changed();
        Ok(None)
    }

    fn show_panel(&mut self, panel: Panel) {
        if panel != self.panel {
            self.anim.panel_from = Some(self.panel);
        }
        self.panel = panel;
        if panel == Panel::Debug && self.debug.session.is_none() {
            self.debug.notice = None;
            self.reload_debug_configs();
        }
        if panel == Panel::SourceControl {
            self.workspaces[self.active_workspace].repos_stale = true;
        }
    }

    /// The right bar's ⋯ menu: Problems with its count and Debug with its state, which also
    /// reach the panels while their icons are hidden.
    fn open_editor_tools(
        &mut self,
        place: Bounds<Pixels>,
        problems: usize,
        debugging: bool,
        cx: &mut Context<Self>,
    ) {
        let open = |panel: Panel| {
            item(panel.label(), move |this: &mut Self, _, cx| {
                this.jump_panel(panel, cx)
            })
        };
        let mut problems_entry = open(Panel::Problems);
        if problems > 0 {
            problems_entry = with_keys(problems_entry, problems.to_string());
        }
        let mut debug_entry = open(Panel::Debug);
        if debugging {
            debug_entry = with_keys(debug_entry, tr("debug.state.running"));
        }
        let entries = vec![
            menu::info(tr("app.editor_tools")),
            problems_entry,
            debug_entry,
        ];
        self.open_control_menu("editor-tools", Menu::below_left(place, entries), cx);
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
        let remote = self.workspaces.get(w).and_then(|ws| ws.remote.clone());
        // The CLI bridge is not forwarded to a remote host: no cozzle env, agent functions or replay file.
        let local = remote.is_none() && self.workspaces.get(w).and_then(|ws| ws.tabs.get(t)).is_some_and(|t| t.ssh.is_none());
        let env = if !local {
            Vec::new()
        } else {
            self.ipc_env.clone()
        };
        let config = gpui_cn::terminal::TerminalConfig::default()
            .with_colors(Self::terminal_colors(&s))
            .with_appearance(s.appearance());
        let engine = s.engine();
        let (shell, shell_args) = (s.shell, s.shell_args);
        let shell_name = shell.clone().or_else(|| std::env::var("SHELL").ok()).unwrap_or_default();
        let persistent = s.persistent_terminals;
        let root = self.workspaces.get(w).map(|ws| ws.root.clone());
        let starts = |tab: &crate::workspace::Tab| tab.terminal.is_none() && tab.kind == TabKind::Shell;
        if !self.workspaces.get(w).and_then(|ws| ws.tabs.get(t)).is_some_and(starts) {
            return false;
        }
        // None: it is being decided in the background, a card asks the user first, or they said no.
        let Some(ssh) = self.ssh_launch(w, t, persistent, window, cx) else {
            return false;
        };
        let Some(tab) = self.workspaces.get_mut(w).and_then(|ws| ws.tabs.get_mut(t)) else {
            return false;
        };
        // A container tab runs the runtime directly: no host shell, cozzle env or terminal host
        // (its container goes with the tab, not with a restart).
        let container = tab.container.as_ref().map(|c| c.script.clone());
        let attach_only = ssh.as_ref().is_some_and(|s| s.attach_only);
        let (env, persistent) = if container.is_some() {
            (Vec::new(), false)
        } else {
            (env, persistent && !ssh.as_ref().is_some_and(|s| s.in_app))
        };
        let mut options = terminal_options(tab.cwd.clone(), engine);
        if let Some(script) = container {
            options = options.with_program(PathBuf::from("/bin/sh"), ["-c".to_owned(), script]);
        } else if let Some(launch) = ssh {
            options = options.with_program(launch.program, launch.args);
            for (key, value) in launch.env {
                options = options.with_env(key, value);
            }
            // sftp keeps the project folder, for its local files. A terminal on a login starts nowhere local.
            let is_login_terminal = tab.ssh.as_ref().is_some_and(|s| s.login.is_some());
            if remote.is_some() || is_login_terminal {
                options = options.with_cwd(WorkingDirectory::Home);
            }
            if let Some(dir) = launch.cwd {
                options = options.with_cwd(WorkingDirectory::Path(dir));
            }
        } else if let Some(shell) = shell {
            options = options.with_program(shell, shell_args.split_whitespace());
        }
        for (key, value) in &env {
            options = options.with_env(key.clone(), value.clone());
        }
        for (key, value) in std::mem::take(&mut tab.env) {
            options = options.with_env(key, value);
        }
        let mut input = String::new();
        let mut replay_file = None;
        if !env.is_empty() {
            options = options.with_env("COZZLE_TAB", tab.id.to_string());
            options = options.with_env("COZZLE_TAB_KEY", tab.input_key.clone());
            // CLI가 이 워크스페이스의 설정 파일을 찾는 자리.
            if let Some(root) = root {
                options = options.with_env("COZZLE_WORKSPACE", root.to_string_lossy().into_owned());
            }
            let functions = agent_functions(&shell_name);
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
                    input.push_str(&with_old_screen(&functions, &file));
                }
                None => input.push_str(&functions),
            }
        }
        if let Some(command) = tab.startup.take() {
            input.push_str(&command);
        }
        if !input.is_empty() {
            options = options.with_input(input);
        }
        // 출력이 오고 간 때를 적는 원천으로 감싼다(`term_activity`).
        let id = tab.id;
        // Tests never start a shell or connect to the user's terminal host.
        #[cfg(test)]
        let terminal = {
            let _ = (replay_file, persistent, attach_only);
            let source = crate::term_activity::Tap {
                tab: id,
                inner: test_ui::FakePty(id),
            };
            let engine = gpui_cn::terminal::Engine::new(source, options.engine().clone())
                .with_abnormal_exit_runtime(test_ui::failed_start_time())
                .with_input(options.input().to_vec());
            cx.new(|cx| TerminalState::new(crate::term_activity::Typing { tab: id, size: tab.size, cx: Some(cx.to_async()), inner: engine }, config, window, cx))
        };
        #[cfg(not(test))]
        let terminal = match Self::host_source(tab, &options, replay_file, persistent, attach_only) {
            Some(inner) => {
                let source = crate::term_activity::Tap { tab: id, inner };
                let engine = gpui_cn::terminal::Engine::new(source, options.engine().clone())
                    .with_abnormal_exit_runtime(options.abnormal_exit_runtime());
                cx.new(|cx| TerminalState::new(crate::term_activity::Typing { tab: id, size: tab.size, cx: Some(cx.to_async()), inner: engine }, config, window, cx))
            }
            // The terminal host went away just now: the next frame starts over, and asks.
            None if attach_only => {
                tab.pty = None;
                return false;
            }
            None => {
                let inner = gpui_cn::terminal::LocalPty::new(options.clone());
                let source = crate::term_activity::Tap { tab: id, inner };
                // TerminalState::local과 같은 엔진이다.
                let engine = gpui_cn::terminal::Engine::new(source, options.engine().clone())
                    .with_abnormal_exit_runtime(options.abnormal_exit_runtime())
                    .with_input(options.input().to_vec());
                cx.new(|cx| TerminalState::new(crate::term_activity::Typing { tab: id, size: tab.size, cx: Some(cx.to_async()), inner: engine }, config, window, cx))
            }
        };
        terminal.update(cx, |state, cx| state.set_font_size(font, cx));
        cx.subscribe(&terminal, Self::on_terminal_event).detach();
        cx.observe(&terminal, |_, _, cx| cx.notify()).detach();
        tab.terminal = Some(terminal);
        true
    }

    /// 터미널 호스트에 띄울 터미널. 꺼져 있거나 셸 환경을 만들지 못하면 None(앱 안에서 띄운다).
    /// 지난번 터미널 번호가 있으면 다시 붙고, 그새 끝났으면 복원 입력으로 새로 띄운다.
    #[cfg_attr(test, allow(dead_code))]
    fn host_source(
        tab: &mut crate::workspace::Tab,
        options: &LocalTerminalOptions,
        cleanup: Option<PathBuf>,
        persistent: bool,
        attach_only: bool,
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
            spawn: (!attach_only).then_some(spawn),
            cleanup,
        })
    }

    /// 이 탭 터미널의 호스트 번호. 아직 띄우지 않은 탭은 지난번 번호.
    fn host_session(tab: &crate::workspace::Tab) -> Option<u64> {
        if let Some(id) = crate::pty_client::session_of(tab.id) {
            return Some(id);
        }
        tab.pty
    }

    /// 보이는 브라우저 탭에 페이지가 없으면 만든다.
    /// 새로 만들었으면 주소 칸에 키 입력을 준다(터미널처럼, 사용자가 연 탭만 여기서 만들어진다).
    fn ensure_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (w, t) = (self.active_workspace, self.active_tab);
        let fresh = self
            .workspaces
            .get(w)
            .and_then(|ws| ws.tabs.get(t))
            .is_some_and(|tab| tab.kind == TabKind::Browser && tab.browser.is_none());
        if let Some(browser) = self.make_browser(w, t, window, cx).filter(|_| fresh) {
            browser.update(cx, |b, cx| b.focus_address(window, cx));
        }
    }

    /// 브라우저 탭에 웹뷰를 만든다.
    pub(super) fn make_browser(
        &mut self,
        w: usize,
        t: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<Browser>> {
        self.make_browser_from(w, t, None, window, cx)
    }

    /// `make_browser` for a tab whose page exists already: another page opened it.
    pub(super) fn make_browser_from(
        &mut self,
        w: usize,
        t: usize,
        page: Option<crate::browser::LinkedPage>,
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
        if self.browser_failed.contains_key(&tab.id) {
            return None;
        }
        let is_linked = page.is_some();
        let made = match page {
            Some(page) => Browser::adopt(page, &settings, window, cx),
            None => Browser::open(&settings, tab.browser_session.as_deref(), window, cx),
        };
        match made {
            Ok(browser) => {
                browser.read(cx).set_tab(tab.id);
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
                    move |this, _, event: &crate::browser::PopupEvent, window, cx| {
                        this.popup_event(opener, event, window, cx)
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
                cx.subscribe(
                    &browser,
                    move |this, _, saved: &crate::browser::LoginSaved, cx| {
                        this.note_login_saved(opener, saved, cx)
                    },
                )
                .detach();
                cx.subscribe(&browser, move |this, _, design: &crate::browser::Design, cx| {
                    this.design_note(opener, design, cx)
                })
                .detach();
                tab.browser = Some(browser.clone());
                self.pages.push(browser.downgrade());
                // It opens what its opener asked for, which can be nothing at all.
                if is_linked {
                    return Some(browser);
                }
                let start = settings.start_page.clone();
                let drawings = std::mem::take(&mut tab.drawings);
                if let Some(url) = tab.url.take().or(start) {
                    browser.update(cx, |b, cx| {
                        b.restore_drawings(&url, drawings);
                        b.navigate(&url, cx)
                    });
                }
                Some(browser)
            }
            Err(error) => {
                // The tab keeps its place and shows the reason with Retry; the rest of the app goes on.
                let id = tab.id;
                eprintln!("cozzle: browser: could not create the web view: {error}");
                self.browser_failed.insert(id, error.to_string());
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

    /// Shows only the web views of the tabs in view. They are native views, so one that is not hidden stays
    /// over or under the other tabs. The page of a closed tab is hidden here too, while something keeps it alive.
    /// On macOS and Linux menus and the palette are drawn above the page and take its clicks, so an open menu
    /// hides no page. On Windows the web view covers them, so it is hidden while one is open.
    /// The request cards and the toast in the corner (`render_corner`) hide it there too, until they close (a
    /// toast that stays only at first, `toast_hides_pages`). So does the update card, but only when the sidebar
    /// has no place for it (`update_in_sidebar`).
    fn show_active_browser(&mut self, cx: &mut Context<Self>) {
        let tabs = self.workspaces.iter().flat_map(|ws| &ws.tabs);
        let open: Vec<EntityId> = tabs.filter_map(|tab| tab.browser.as_ref().map(Entity::entity_id)).collect();
        for browser in closed_pages(&mut self.pages, &open) {
            browser.update(cx, |b, cx| b.set_shown(false, cx));
        }
        let covered = !OVERLAYS_ABOVE_PAGE
            && (self.strip_menu
                || self.menu.is_some()
                || self.palette.is_some()
                || self.toast_hides_pages()
                || (self.updater.read(cx).shown() && !self.update_in_sidebar())
                || self.asks.iter().any(|a| self.ask_card_shown(a)));
        self.release_chosen_popups();
        for (w, ws) in self.workspaces.iter().enumerate() {
            for (t, tab) in ws.tabs.iter().enumerate() {
                if let Some(browser) = &tab.browser {
                    let in_view = self.is_shown(w, t);
                    let panel = self.panel_over(w, t).and_then(|p| ws.tabs[p].browser.as_ref()).map(Entity::downgrade);
                    browser.update(cx, |b, cx| {
                        b.set_is_panel(tab.leader.is_some(), cx);
                        b.set_panel(panel, cx);
                        if !in_view {
                            b.close_page_tools();
                        }
                        let under_list = !OVERLAYS_ABOVE_PAGE && b.page_tools_open();
                        b.set_shown(in_view && !covered && !under_list, cx)
                    });
                }
                if let Some(media) = &tab.media {
                    media.read(cx).set_shown(self.is_shown(w, t), covered, cx);
                }
            }
        }
    }

    /// 충돌 표시가 남은 파일 위의 띠. 누르면 Git 그래프의 덩어리별 보기로 간다.
    fn render_conflict_link(
        &self,
        file: Option<&Path>,
        editor: &Entity<EditorState>,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let file = file?.to_path_buf();
        let n = crate::conflicts::count_in(&editor.read(cx).value());
        (n > 0).then(|| {
            div()
                .id("conflict-link")
                .flex_shrink_0()
                .px(px(10.))
                .py(px(5.))
                .flex()
                .items_center()
                .gap(px(8.))
                .bg(theme::sidebar())
                .border_b_1()
                .border_color(theme::border())
                .text_size(px(12.))
                .child(icon("triangle-alert", 13., theme::modified()))
                .child(
                    div()
                        .flex_1()
                        .child(tr_args("conflicts.editor.count", &[("n", &n)])),
                )
                .child(
                    div()
                        .id("conflict-link-go")
                        .flex_shrink_0()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .bg(theme::accent())
                        .text_color(rgb(0xFFFFFF))
                        .child(tr("conflicts.editor.open"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.show_conflicts(file.clone(), window, cx)
                        })),
                )
        })
    }

    /// 이 워크스페이스의 그래프 탭에서 파일의 충돌 보기를 연다. 맞는 그래프 탭이 없으면 그 폴더로 새로 연다.
    fn show_conflicts(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let file = dunce::canonicalize(&file).unwrap_or(file);
        let w = self.active_workspace;
        let views: Vec<(usize, Entity<graph_view::GraphView>)> = self.workspaces[w]
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(t, tab)| match &tab.graph {
                Some(GraphState::Ready(view)) => Some((t, view.clone())),
                _ => None,
            })
            .collect();
        let found = views
            .into_iter()
            .find(|(_, view)| view.update(cx, |v, cx| v.open_conflict(&file, cx)));
        if let Some((t, _)) = found {
            self.select_tab(w, t);
        } else {
            let dir = file
                .parent()
                .map_or_else(|| self.workspaces[w].root.clone(), Path::to_path_buf);
            let ws = &mut self.workspaces[w];
            ws.tabs
                .push(crate::workspace::Tab::new(TabKind::Graph, dir));
            let index = ws.tabs.len() - 1;
            self.select_tab(w, index);
            self.pending_conflict = Some(file);
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    /// 보이는 Git 그래프 탭의 커밋을 아직 안 읽었으면 뒤에서 읽는다.
    fn ensure_graph(&mut self, cx: &mut Context<Self>) {
        if self.workspaces.get(self.active_workspace).is_some_and(remote_view::waits_for_unlock) {
            return;
        }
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
                        } => {
                            let view = cx.new(|cx| {
                                graph_view::GraphView::new(
                                    Graph::new(commits),
                                    repo,
                                    id,
                                    repos,
                                    app,
                                    this.graph_columns.clone(),
                                    cx,
                                )
                            });
                            if let Some(file) = this.pending_conflict.take() {
                                view.update(cx, |v, cx| v.open_conflict(&file, cx));
                            }
                            if let Some(hash) = this.pending_compare.remove(&id) {
                                view.update(cx, |v, cx| v.compare_hash(&hash, cx));
                            }
                            GraphState::Ready(view)
                        }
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
            // A remote shell reports remote paths; they must not point local features at local files.
            TerminalEvent::CwdChanged if self.workspaces[workspace].tabs[index].shows_server(self.workspaces[workspace].remote.is_some()) => return,
            TerminalEvent::CwdChanged => {
                if let Some(cwd) = terminal.read(cx).cwd() {
                    self.workspaces[workspace].tabs[index].cwd = cwd.to_path_buf();
                }
            }
            TerminalEvent::Notification { title, body } => {
                use crate::agent_state::{Kind, kind, localize};
                let id = self.workspaces[workspace].tabs[index].id;
                let now = std::time::Instant::now();
                // 훅이 붙은 탭의 터미널 알림은 훅(끝난 차례·묻는 알림)과 같은 일이다. 로그인 성공 같은 알림은 알릴 것이 없다.
                if self.hooked_tabs.contains(&id) || kind(body) == Kind::Quiet || kind(title) == Kind::Quiet
                {
                    return;
                }
                // The reminder Claude Code sends after a minute idle asks nothing and finished nothing.
                if crate::agent_state::is_idle_reminder(body) || crate::agent_state::is_idle_reminder(title) {
                    return;
                }
                // 마쳤다는 알림(Claude Code가 오래 쉬면 보내는 "입력을 기다린다" 포함)은 그 탭에 방금
                // 다른 알림을 띄웠으면 보내지 않는다. 쉬는 알림은 마친 지 60초 뒤에 오므로 그보다 넉넉히 본다.
                let done = kind(body) == Kind::Done || kind(title) == Kind::Done;
                if done
                    && self
                        .tab_alerts
                        .get(&id)
                        .is_some_and(|at| now.duration_since(*at) < DONE_QUIET)
                {
                    return;
                }
                let notify = match (kind(body), kind(title)) {
                    (Kind::Done, _) | (_, Kind::Done) => settings::NotifyKind::TurnDone,
                    (Kind::Permission | Kind::Answer, _) | (_, Kind::Permission | Kind::Answer) => {
                        settings::NotifyKind::NeedsInput
                    }
                    _ => settings::NotifyKind::Other,
                };
                let title = if title.is_empty() {
                    tr("app.terminal.notification").to_owned()
                } else {
                    localize(title)
                };
                let place = self.alert_source(id, cx);
                self.terminal_notices.insert(id, now);
                if Self::terminal_cli(&terminal, cx).is_some_and(|c| c.deep.is_none()) {
                    let what = [body.as_ref(), title.as_str()]
                        .into_iter()
                        .find(|t| !t.trim().is_empty());
                    self.attention
                        .insert(id, (now, what.map(crate::agent_state::clip)));
                }
                self.alert_full(
                    Some(crate::notify::Target::Tab(id)),
                    format!("{title} · {place}"),
                    localize(body),
                    false,
                    None,
                    notify,
                );
            }
            TerminalEvent::ForegroundChanged => {
                self.image_program_changed(&terminal, cx);
                let tab = &mut self.workspaces[workspace].tabs[index];
                tab.busy = terminal.read(cx).needs_confirm_close();
                crate::lsp::install_progress(tab.id, tab.busy);
                let id = tab.id;
                self.note_attached(id, terminal.read(cx).foreground().map(|p| p.argv()));
            }
            // 탭 이름이 프로그램이 정한 제목을 따른다.
            TerminalEvent::TitleChanged => {}
            TerminalEvent::Bell => {
                let id = self.workspaces[workspace].tabs[index].id;
                // An agent without cozzle hooks rings for the user; a bell right after a key is a typo.
                let now = std::time::Instant::now();
                let typed = crate::term_activity::times(id)
                    .typed
                    .is_some_and(|t| now.duration_since(t) < BELL_AFTER_KEY);
                if !typed && Self::terminal_cli(&terminal, cx).is_some_and(|c| c.deep.is_none()) {
                    self.attention.entry(id).or_insert((now, None));
                }
                self.ring_bell(id, cx)
            }
            TerminalEvent::Failed(error) => {
                let id = self.workspaces[workspace].tabs[index].id;
                self.alert_at(
                    Some(crate::notify::Target::Tab(id)),
                    tr("app.terminal.start_failed"),
                    error.to_string(),
                    true,
                );
            }
            TerminalEvent::Focused => {
                crate::term_activity::note_input(self.workspaces[workspace].tabs[index].id);
                return;
            }
            // 끝내는 중에 셸이 끝나도(exit 0) 탭을 닫지 않는다. 닫으면 저장 세션에서 빠진다.
            TerminalEvent::Exited(_) if self.quitting => return,
            TerminalEvent::Exited(status) => {
                let id = self.workspaces[workspace].tabs[index].id;
                crate::ssh_auth::ended(id, status.code());
                let typed = crate::term_activity::times(id).typed;
                if let Some(route) = crate::ssh_kind::closed(id, status.code(), typed) {
                    self.look_into_closed_ssh(route, cx);
                }
                if status.is_abnormal() && self.workspaces[workspace].remote.is_some() {
                    let key = crate::remote::exit_key(status.code());
                    self.workspaces[workspace].remote_error = Some(tr(key).to_owned());
                }
                if status.is_abnormal() {
                    let title = if self.workspaces[workspace].tabs[index].container.is_some() {
                        tr(crate::container::exit_key(status.code()))
                    } else {
                        tr("app.terminal.abnormal_exit")
                    };
                    let code = status
                        .code()
                        .map_or(tr("app.terminal.signal").into(), |c| c.to_string());
                    // 끝난 탭은 곧 닫히므로 그 워크스페이스로 간다.
                    self.alert_at(
                        Some(crate::notify::Target::Workspace(
                            self.workspaces[workspace].root.clone(),
                        )),
                        title,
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
                self.close_tab(index, cx);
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
        let agent = Self::terminal_agent(terminal, cx).is_some();
        match paste_kind(&item, warn, agent) {
            PasteKind::Text => false,
            PasteKind::Paths(paths) => {
                cx.stop_propagation();
                self.paste_paths(terminal, &paths, window, cx);
                true
            }
            PasteKind::Image => {
                cx.stop_propagation();
                terminal.update(cx, |state, cx| crate::term_activity::send_text(state, "\x16", cx));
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
                        #[allow(clippy::disallowed_methods, reason = "the user pastes")]
                        terminal.update(cx, |state, cx| state.paste_text(text, cx));
                    }
                })
                .detach();
                true
            }
        }
    }

    /// Puts the paths of copied or dropped files at the prompt, quoted and separated by spaces. Never
    /// sends Enter. Each path is its own paste: Codex attaches an image only when a paste is one path.
    /// A remote or container tab gets the same local paths. When one name cannot be quoted safely,
    /// nothing is typed and a message names the file.
    fn paste_paths(
        &self,
        terminal: &Entity<TerminalState>,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut App,
    ) {
        let shell = terminal.read(cx).foreground().map_or("".into(), |p| quoting_shell(p.name(), p.argv()));
        let mut words = Vec::new();
        for path in paths {
            let Some(word) = quoted_path(&path.to_string_lossy(), &shell) else {
                let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
                let place = match Quoting::of(&shell) {
                    Quoting::Unknown => tr("ws.tab.shell").to_owned(),
                    _ => program_name(&shell),
                };
                let answer = window.prompt(
                    PromptLevel::Warning,
                    &tr_args("app.paste.unsafe_name", &[("shell", &place)]),
                    Some(&name.escape_debug().to_string()),
                    &[tr("common.ok")],
                    cx,
                );
                // The message stays up until it is answered; OK is the only answer.
                cx.spawn(async move |_| answer.await).detach();
                return;
            };
            words.push(word);
        }
        terminal.update(cx, |state, cx| {
            for (i, word) in words.into_iter().enumerate() {
                if i > 0 {
                    crate::term_activity::paste_text(state, " ", cx);
                }
                crate::term_activity::paste_text(state, word, cx);
            }
        });
    }

    /// Files dropped from the OS file manager on the terminal of tab `id`.
    fn drop_files(&mut self, id: usize, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        let Some((w, t)) = self.find_tab(id) else {
            return;
        };
        let Some(terminal) = self.workspaces[w].tabs[t].terminal.clone() else {
            return;
        };
        self.paste_paths(&terminal, paths, window, cx);
        match self.layout().pane_of(id) {
            Some(pane) if pane != self.layout().focused => self.focus_pane(pane, window, cx),
            _ => self.focus_active(window, cx),
        }
        cx.notify();
    }

    /// Takes files dropped over a terminal and marks it while they are dragged over it.
    fn file_drop_area(id: usize, cx: &Context<Self>) -> AnyElement {
        div()
            .id(("file-drop", id))
            .absolute()
            .inset_0()
            .drag_over::<ExternalPaths>(|style, _, _, _| tab_motion::drop_look(style))
            // A program that reads the mouse must not see the drag as its own.
            .on_drag_move(|event: &DragMoveEvent<ExternalPaths>, _, cx| {
                if event.bounds.contains(&event.event.position) {
                    cx.stop_propagation();
                }
            })
            .on_drop(cx.listener(move |this, files: &ExternalPaths, window, cx| {
                this.drop_files(id, files.paths(), window, cx);
            }))
            .into_any_element()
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
        let tabs = self.tabs_in_view();
        if tabs.is_empty() {
            return;
        }
        let at = tabs.iter().position(|&t| t == self.active_tab).unwrap_or(0) as isize;
        let next = tabs[(at + step).rem_euclid(tabs.len() as isize) as usize];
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
            Some(tab) if tab.files.is_some() => tab.files.as_ref().map(|f| f.read(cx).focus_target(cx)),
            Some(tab) if shown_media(tab).is_some() => {
                shown_media(tab).map(|m| m.read(cx).focus.clone())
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
    #[cfg_attr(not(debug_assertions), allow(dead_code))] // debug-build test input and state dumps only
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
    #[cfg_attr(not(debug_assertions), allow(dead_code))] // debug-build test input and state dumps only
    pub(crate) fn debug_state(&self, cx: &App) -> serde_json::Value {
        let mut state = self.debug_tab_state(cx);
        state["source_control"] = serde_json::json!(self.panel == Panel::SourceControl);
        state["commit_box"] = serde_json::json!(self.last_repo);
        state["menu"] = serde_json::json!(self.menu.as_ref().map(|m| {
            m.entries
                .iter()
                .map(|e| match e {
                    menu::Entry::Item { label, checked, danger, .. } => {
                        serde_json::json!({ "label": label.as_ref(), "checked": checked, "danger": danger })
                    }
                    menu::Entry::Separator => serde_json::json!("---"),
                })
                .collect::<Vec<_>>()
        }));
        state
    }

    /// 화면 확인용(`COZZLE_TEST_INPUT` `graph-click`): 보는 그래프 탭의 단추를 누른다.
    #[cfg_attr(not(debug_assertions), allow(dead_code))] // debug-build test input and state dumps only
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

    #[cfg_attr(not(debug_assertions), allow(dead_code))] // debug-build test input and state dumps only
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
                "files": tab.and_then(|t| t.files.as_ref()).map(|f| f.read(cx).debug_json()),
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

    pub(crate) fn active_browser(&self) -> Option<Entity<Browser>> {
        self.workspaces
            .get(self.active_workspace)?
            .tabs
            .get(self.active_tab)?
            .browser
            .clone()
    }

    /// The vim mode name and the keys typed so far, while a file editor tab is shown.
    fn vim_status(&self) -> Option<(String, String)> {
        if !self.settings.editor_vim_mode {
            return None;
        }
        let editor = self.active_editor()?;
        let (mode, typed) = crate::vim::status(&editor).unwrap_or((crate::vim::Mode::Normal, String::new()));
        let key = match mode {
            crate::vim::Mode::Normal => "app.vim.normal",
            crate::vim::Mode::Insert => "app.vim.insert",
            crate::vim::Mode::Visual => "app.vim.visual",
            crate::vim::Mode::VisualLine => "app.vim.visual_line",
        };
        Some((tr(key).to_string(), typed))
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

/// gpui의 deferred 그림(메뉴·팔레트)이 운영체제 웹뷰 위에 그려지는지. gpui-webview가 창 합성을
/// 쓰는 경우(gpui-fast, macOS·Linux)다.
pub(crate) const OVERLAYS_ABOVE_PAGE: bool =
    gpui_kit::GPUI_FAST && cfg!(any(target_os = "macos", target_os = "linux"));

impl Render for CozzleApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::press_watch::drawn();
        self.window_state = Some(saved_window(window.window_bounds()));
        self.sync_settings();
        self.note_computer_card();
        self.sync_split();
        self.window_active = window.is_window_active();
        self.mark_seen_alerts();
        self.settle_drag(cx);
        // The focused request card went away (resolved elsewhere): give keys back to the view.
        if self.ask_focus.is_focused(window) && !self.asks.iter().any(|a| self.ask_card_shown(a))
        {
            self.focus_active(window, cx);
        }
        self.run_issue_queue(window, cx);
        self.ensure_terminal(window, cx);
        self.ensure_graph(cx);
        self.ensure_files(window, cx);
        self.watch_graphs(cx);
        // A panel that just came into view reads now, not at the next tick. A server is asked only by the timer.
        if self.workspaces.get(self.active_workspace).is_some_and(|ws| ws.remote.is_none()) {
            self.refresh_git_if_due(cx);
        }
        self.prepare_source_control(window, cx);
        self.prepare_rules_inputs(window, cx);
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
            let hints = self.shown_hints();
            browser.update(cx, |b, cx| b.set_hints(hints, cx));
        }
        if self.anim.menu.as_ref().is_some_and(|m| m.done()) {
            self.anim.menu = None;
        }
        if self.anim.palette.as_ref().is_some_and(|p| p.done()) {
            self.anim.palette = None;
        }
        if self.leaving_hints.as_ref().is_some_and(|h| h.done()) {
            self.leaving_hints = None;
        }
        // 접고 펴는 동안만 다음 프레임을 부른다.
        if self.anim.sides.iter().any(|f| f.running())
            || self.anim.workspace.is_some_and(|(_, f)| f.running())
            || self.leaving_hints.is_some()
        {
            window.request_animation_frame();
        }
        let leaving_menu = self
            .anim
            .menu
            .as_ref()
            .map(|m| menu::render(&m.item, true, |_: &mut Self, _| {}, |_, _| {}, cx));
        let context_menu = self.menu.as_ref().map(|m| {
            let control = m.control.clone();
            let press_outside = move |this: &mut Self, cx: &mut Context<Self>| {
                this.shut_by_press = control.clone();
                this.close_menu(cx);
            };
            menu::render(m, false, |this: &mut Self, cx| this.close_menu(cx), press_outside, cx)
        });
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
            // 터미널 밖에서만 거는 단축키(F4 등)가 기댈 바깥 맥락.
            .key_context("Cozzle")
            // 포커스가 터미널·편집기 밖에 있을 때 ⌘F는 보이는 설정의 찾기 칸으로 간다.
            .on_action(
                cx.listener(|this, _: &shortcuts::FindInTerminal, window, cx| {
                    if this.panel == Panel::Settings && !this.inspector_hidden {
                        this.focus_settings_search(window, cx);
                    }
                }),
            )
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, cx| {
                this.hint_event(HintEvent::Modifiers(event.modifiers), cx)
            }))
            // ⌥+숫자(워크스페이스 고르기)는 터미널이 메타 키나 ¡ 같은 글자로 먼저 가져가므로
            // 자식보다 먼저 받아 처리한다.
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let k = &event.keystroke;
                // 메뉴가 열려 있으면 화살표·Enter·Esc는 터미널이나 입력 칸보다 메뉴가 먼저 받는다.
                if let Some(menu) = &mut this.menu
                    && !k.modifiers.modified()
                {
                    match k.key.as_str() {
                        "down" | "up" => menu.step(k.key == "down"),
                        "enter" => {
                            let run = menu.chosen();
                            this.close_menu(cx);
                            if let Some(run) = run {
                                run(this, window, cx);
                            }
                        }
                        "escape" => this.close_menu(cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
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
                } else if this.renaming.take().is_some()
                    || this.renaming_sub.take().is_some()
                    || this.file_edit.take().is_some()
                    || this.worktree_ask.take().is_some()
                    || this.remote_ask.take().is_some()
                    || this.fanout_ask.take().is_some()
                {
                    this.focus_active(window, cx);
                    cx.notify();
                }
            }))
            .on_drag_move(cx.listener(Self::drag_side))
            .on_drag_move(cx.listener(Self::drag_ai_edits))
            .on_drag_move(cx.listener(Self::drag_split))
            .size_full()
            .flex()
            .flex_col()
            .map(|root| with_actions(root, cx))
            .map(|root| lsp_view::with_actions(root, cx))
            .map(|root| debug_view::with_actions(root, cx))
            .bg(theme::background())
            .text_color(theme::text())
            .font_family(theme::UI_FONT)
            .text_size(px(theme::TEXT))
            .when(cfg!(target_os = "macos"), |root| {
                root.child(crate::press_watch::first_listener()).child(crate::press_watch::last_listener())
            })
            .child(Self::hint_input_watch(cx))
            .child(Self::menu_press_watch(cx))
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
            .children(self.render_image_preview(cx))
            .children(leaving_menu)
            .children(context_menu)
            .children(leaving_palette)
            .children(palette)
            .children(self.render_corner(cx))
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
        self.write_settings(cx, |s| {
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
                        d.child(note(palette.empty))
                    })
                    .children(matches.into_iter().enumerate().map(|(i, s)| {
                        let keys = s.detail;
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
                            .gap(px(12.))
                            .child(div().min_w(px(0.)).truncate().child(s.label))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .max_w(px(260.))
                                    .truncate()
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

pub(crate) fn icon(name: &str, size: f32, color: Rgba) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(size))
        .flex_shrink_0()
        .text_color(color)
}

/// The icon that means "working". Drawn turning by `spinner`.
const SPINNER: &str = "loader-circle";

/// What a command gets that is about a file on its way to the Trash. In the window its row shows it.
fn already_trashing(path: &Path) -> String {
    format!("already on its way to the Trash: {}", path.display())
}

/// A turning `SPINNER`. Reduced motion draws it still (`with_animation` shows the last frame).
fn spinner(id: impl Into<ElementId>, size: f32, color: Rgba) -> AnimationElement<Svg> {
    icon(SPINNER, size, color).with_animation(id, crate::motion::spin(), |s, t| {
        s.with_transformation(Transformation::rotate(percentage(t)))
    })
}

/// What the agent `pid` in terminal tab `tab` says about its state now. Reads files. `status`: it reports its
/// state with OSC 7501.
fn agent_report(tab: usize, pid: Option<u32>, status: bool) -> crate::agent_state::Report {
    let mut report = pid.map(crate::agent_state::read).unwrap_or_default();
    if pid.is_none()
        && let Some(contained) = crate::container::state_report(tab)
    {
        report = contained;
    }
    // A state the agent reported with OSC 7501 comes before hooks and session files.
    let told = status.then(|| crate::pty_client::program_status(tab)).flatten();
    let live = told.as_ref().and_then(|_| crate::pty_client::program_tasks(tab));
    report.settle(told.as_ref().map(|(word, kind)| (word.as_str(), kind.as_deref())), live.as_deref())
}

/// 탭의 읽지 않은 알림 수 배지. 9를 넘으면 `9+`.
fn unread_badge(n: usize) -> Div {
    div()
        .flex_none()
        .min_w(px(16.))
        .h(px(16.))
        .px(px(4.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(theme::badge())
        .text_size(px(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::text())
        .child(alerts::badge_text(n))
}

/// The icon an agent tab row starts with in place of the tab's own icon while its agent has a
/// state to show: working a spinner, needs input a raised hand, finished unseen a check.
fn agent_state_icon(state: Option<&crate::agent_state::State>, done: bool) -> Option<&'static str> {
    use crate::agent_state::State;
    match state {
        Some(State::Busy) => Some(SPINNER),
        Some(State::Background) => Some("clock"),
        Some(State::Waiting { .. }) => Some("hand"),
        None if done => Some("check"),
        None => None,
    }
}

/// The agent state drawn as the row's leading icon (`agent_state_icon`). The tooltip says which.
fn agent_state_mark(
    tab: usize,
    state: Option<&crate::agent_state::State>,
    tasks: &[crate::agent_state::Task],
    done: bool,
    size: f32,
) -> Option<AnyElement> {
    use crate::agent_state::State;
    let name = agent_state_icon(state, done)?;
    let base = div()
        .id(("agent-state", tab))
        .flex_none()
        .flex()
        .items_center()
        .justify_center();
    let mark = match state {
        Some(State::Waiting { what, .. }) => {
            let tip = match what {
                Some(what) => tr_args(
                    "agent.state.waiting_tip_what",
                    &[("what", &crate::agent_state::localize(what))],
                ),
                None => tr("agent.state.waiting_tip").to_owned(),
            };
            base.tooltip(move |_, cx| cx.new(|_| Tip(tip.clone().into())).into())
                .child(icon(name, size, theme::modified()))
        }
        Some(State::Background) => {
            let tip = subagent_view::tasks_tip(tasks);
            base.tooltip(move |_, cx| cx.new(|_| Tip(tip.clone().into())).into())
                .child(icon(name, size, theme::text_muted()))
        }
        Some(State::Busy) => base
            .tooltip(tip(tr("agent.state.busy_tip")))
            .child(spinner(("agent-busy", tab), size, theme::accent())),
        None => base
            .tooltip(tip(tr("agent.state.done_tip")))
            .child(icon(name, size, theme::text_muted())),
    };
    Some(mark.into_any_element())
}

/// A cookie, not a person: the tab has its own cookies, and a person reads as "your profile".
const SESSION_ICON: &str = "cookie";
/// Wide enough for the label in every language plus a short name.
const SESSION_BADGE_MAX_W: f32 = 140.;

/// What the sidebar writes next to the icon. The session name alone ("qa") says nothing, so the
/// label says what it names; the name comes last, so a narrow sidebar cuts the name, not the meaning.
fn browser_session_label(name: &str) -> String {
    tr_args("browser.session.badge", &[("name", &name)])
}

/// The quiet mark of a browser tab in a named session: the session icon, with the label when
/// `labeled` (the sidebar row; the tab strip has no room for it). Muted text, never a colored dot.
fn browser_session_badge(tab: usize, name: &str, labeled: bool) -> impl IntoElement {
    let text = tr_args("browser.session.tip", &[("name", &name)]);
    div()
        .id(("browser-session", tab))
        .flex_shrink_1()
        .min_w(px(0.))
        .max_w(px(SESSION_BADGE_MAX_W))
        .flex()
        .items_center()
        .gap(px(3.))
        .text_size(px(10.))
        .text_color(theme::text_muted())
        .tooltip(move |_, cx| cx.new(|_| Tip(text.clone().into())).into())
        .child(icon(SESSION_ICON, 10., theme::text_muted()))
        .when(labeled, |d| {
            d.child(div().min_w(px(0.)).truncate().child(browser_session_label(name)))
        })
}

/// The working folder's branch on a sidebar agent tab row. It shrinks first when the row is narrow.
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
        TabKind::Files => ("folder-sync", theme::text_secondary()),
    }
}

/// 모든 단축키 동작을 앱 루트에 건다. 단축키 표(`shortcuts`)와 짝이다.
fn with_actions(root: Div, cx: &Context<CozzleApp>) -> Div {
    type A = CozzleApp;
    root.on_action(cx.listener(
        |this: &mut A, fix: &code_editor::FixWithAgent, window, cx| {
            this.fix_with_agent(fix.0, window, cx)
        },
    ))
    .on_action(cx.listener(|this: &mut A, _: &code_editor::AskAgent, window, cx| {
        this.ask_agent(window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &NewTerminal, window, cx| {
        this.open_tab_here(TabKind::Shell, window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &NewBrowser, window, cx| {
        this.open_tab_here(TabKind::Browser, window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &NewGraph, window, cx| {
        this.open_tab_here(TabKind::Graph, window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &CloseTab, window, cx| {
        if let Some(popup) = this.focused_popup(window, cx) {
            return this.close_popup(popup, window, cx);
        }
        this.close_tab(this.active_tab, cx);
        this.focus_active(window, cx);
        cx.notify();
    }))
    .on_action(cx.listener(|this: &mut A, _: &DuplicateTab, window, cx| {
        if let Some(id) = this.active_tab_id() {
            this.duplicate_tab(id, window, cx);
            cx.notify();
        }
    }))
    .on_action(cx.listener(|this: &mut A, _: &CopyTabId, _, cx| {
        if let Some(id) = this.active_tab_id() {
            this.copy_tab_id(id, cx);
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
        if let Some(&tab) = this.tabs_in_view().get(action.0) {
            this.select_tab(this.active_workspace, tab);
            this.focus_active(window, cx);
            cx.notify();
        }
    }))
    .on_action(
        cx.listener(|this: &mut A, action: &SelectWorkspace, window, cx| {
            if action.0 < this.workspaces.len() {
                this.workspaces[action.0].open = true;
                if action.0 != this.active_workspace {
                    this.show_workspace(action.0);
                }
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
                #[allow(clippy::disallowed_methods, reason = "a key of the user")]
                terminal.update(cx, |state, cx| state.send_text(action.0, cx));
            }
        }),
    )
    .on_action(cx.listener(|this: &mut A, _: &NewWorkspace, _, cx| this.add_workspace(cx)))
    .on_action(cx.listener(|this: &mut A, _: &shortcuts::OpenRemote, window, cx| {
        this.ask_remote(window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &shortcuts::Quit, _, cx| {
        if this.confirm_exit(cx) {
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
        let focus = this.search.query.read(cx).focus_handle(cx);
        focus.focus(window, cx);
    }))
    .on_action(
        cx.listener(|this: &mut A, _: &NextSearchResult, window, cx| {
            this.step_search(1, window, cx)
        }),
    )
    .on_action(
        cx.listener(|this: &mut A, _: &PreviousSearchResult, window, cx| {
            this.step_search(-1, window, cx)
        }),
    )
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
        this.clear_alerts();
        cx.notify();
    }))
    .on_action(
        cx.listener(|this: &mut A, _: &CommandPalette, window, cx| this.open_palette(window, cx)),
    )
    .on_action(cx.listener(|this: &mut A, _: &Commit, window, cx| this.on_target_repo(A::commit, window, cx)))
    .on_action(cx.listener(|this: &mut A, _: &Push, window, cx| this.on_target_repo(A::push, window, cx)))
    .on_action(cx.listener(|this: &mut A, _: &FocusAddress, window, cx| {
        if let Some(browser) = this.active_browser() {
            browser.update(cx, |b, cx| b.focus_address(window, cx));
        }
    }))
    .on_action(cx.listener(|this: &mut A, _: &Reload, window, cx| {
        if let Some(browser) = this.focused_browser(window, cx) {
            browser.read(cx).reload(cx);
        }
    }))
    .on_action(cx.listener(|this: &mut A, _: &GoBack, window, cx| {
        if let Some(browser) = this.focused_browser(window, cx) {
            browser.update(cx, |b, cx| b.back(cx));
        }
    }))
    .on_action(cx.listener(|this: &mut A, _: &GoForward, window, cx| {
        if let Some(browser) = this.focused_browser(window, cx) {
            browser.update(cx, |b, cx| b.forward(cx));
        }
    }))
    .on_action(cx.listener(|this: &mut A, _: &SaveFile, window, cx| this.save_formatted(window, cx)))
    .on_action(
        cx.listener(|this: &mut A, _: &FocusLeftPane, window, cx| this.step_pane(-1, window, cx)),
    )
    .on_action(
        cx.listener(|this: &mut A, _: &FocusRightPane, window, cx| this.step_pane(1, window, cx)),
    )
    .on_action(cx.listener(|this: &mut A, _: &SplitRight, window, cx| {
        this.split_new_terminal(false, window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &SplitDown, window, cx| {
        this.split_new_terminal(true, window, cx)
    }))
    .on_action(cx.listener(|this: &mut A, _: &ToggleSplit, window, cx| {
        this.toggle_split(cx);
        this.focus_active(window, cx);
        cx.notify();
    }))
    .on_action(cx.listener(|this: &mut A, _: &CycleDevice, _, cx| {
        if let Some(browser) = this.active_browser() {
            browser.update(cx, |b, cx| b.cycle_device(cx));
        }
    }))
}

/// 마우스를 올리면 보이는 이름과 단축키.
pub(crate) struct Tip(pub(crate) SharedString);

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
fn keyed(button: Stateful<Div>, label: &'static str, held: Option<ShownHints>) -> Stateful<Div> {
    button.relative().tooltip(tip(label)).children(
        held.and_then(|held| key_badge(label, held)),
    )
}

/// `keyed` with a state after the label in the tooltip, such as how many are unread.
fn keyed_with_tip(
    button: Stateful<Div>,
    label: &'static str,
    state: Option<String>,
    held: Option<ShownHints>,
) -> Stateful<Div> {
    let Some(state) = state else {
        return keyed(button, label, held);
    };
    let text = match shortcuts::hint(label) {
        Some(keys) => format!("{label} · {state}   {keys}"),
        None => format!("{label} · {state}"),
    };
    button
        .relative()
        .tooltip(move |_, cx| cx.new(|_| Tip(text.clone().into())).into())
        .children(held.and_then(|held| key_badge(label, held)))
}

/// The shortcut label over a button while its modifier is held. Out of the layout, so nothing moves.
pub(crate) fn key_badge(label: &str, held: ShownHints) -> Option<Div> {
    let keys = shortcuts::held_hint(label, held.modifier)?;
    Some(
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
            .opacity(held.opacity)
            .child(keys),
    )
}

/// The section picked on the Agent panel's left rail.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AgentSection {
    Config(agent_config::Section),
    Sessions,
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
        TabKind::Editor | TabKind::Subagent | TabKind::Files => return None,
    })
}

/// 사용자가 붙인 이름, 없으면 편집 탭의 파일 이름.
/// 확인한 뒤 할 닫기.
/// Workspaces are named by folder: the prompt stays open while the list can shift (`ws_index`).
pub(super) enum CloseThen {
    Tabs { root: PathBuf, ids: Vec<usize> },
    /// `ids` are its tabs when the user was asked.
    Workspace { root: PathBuf, ids: Vec<usize> },
    /// ⌘Q, the menu or the window's close button.
    Quit,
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
    if tab.container.is_some() {
        return icon("container", size, theme::accent()).into_any_element();
    }
    if let Some(favicon) = tab.browser.as_ref().and_then(|b| b.read(cx).favicon(cx)) {
        return img(favicon)
            .size(px(size))
            .flex_shrink_0()
            .into_any_element();
    }
    let program = tab.terminal.as_ref().and_then(|t| {
        let process = t.read(cx).foreground().filter(|p| !p.is_shell())?;
        // 로그인 셸은 argv[0]가 `-zsh`다.
        if let Some(agent) = crate::agent_cli::detect(process.name(), process.argv()) {
            return Some(agent.icon);
        }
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
fn saved_window(bounds: WindowBounds) -> crate::session::SavedWindow {
    let (b, mode) = match bounds {
        WindowBounds::Windowed(b) => (b, "windowed"),
        WindowBounds::Maximized(b) => (b, "maximized"),
        WindowBounds::Fullscreen(b) => (b, "fullscreen"),
    };
    crate::session::SavedWindow {
        x: f32::from(b.origin.x),
        y: f32::from(b.origin.y),
        width: f32::from(b.size.width),
        height: f32::from(b.size.height),
        mode,
    }
}

/// A tab's tooltip: its name, whether it has unsaved changes, the id `cozzle tab` commands take, and
/// whether the prompt cache of its Claude Code ran out (`cache_end`).
fn tab_id_tip(
    label: &str,
    id: usize,
    dirty: bool,
    cache_end: Option<u64>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let label = label.to_owned();
    move |_, cx| {
        let text = tab_tip_text(&label, id, dirty, is_past(cache_end));
        cx.new(|_| Tip(text.into())).into()
    }
}

fn tab_tip_text(label: &str, id: usize, dirty: bool, is_cold: bool) -> String {
    let id_tip = tr_args("app.tab.id_tip", &[("id", &id)]);
    let unsaved = dirty.then(|| tr("app.tab.unsaved"));
    let cold = is_cold.then(|| tr("app.tab.cache_cold"));
    let parts = [Some(label), unsaved, Some(&id_tip), cold];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// Whether `at` (unix seconds) is known and over.
fn is_past(at: Option<u64>) -> bool {
    at.is_some_and(|at| at <= unix_now())
}

fn tab_label(tab: &crate::workspace::Tab, cx: &App) -> SharedString {
    let name = tab_name(tab)
        .map(SharedString::from)
        .unwrap_or_else(|| auto_label(tab, cx));
    // The unsaved mark stays under status-dots.md section 3: the user must save or discard (1), a
    // word in every tab would be noisier (2), and the tab tooltip says "Unsaved" (3, `tab_id_tip`).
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
    tinted_icon_button(id, name, theme::text_secondary())
}

/// An app control (bell, settings, panel toggle): dimmer than the work tools beside it.
fn quiet_icon_button(id: impl Into<ElementId>, name: &str) -> Stateful<Div> {
    tinted_icon_button(id, name, theme::text_muted())
}

fn tinted_icon_button(id: impl Into<ElementId>, name: &str, color: Rgba) -> Stateful<Div> {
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
        .child(icon(name, 16., color))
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
/// 설정 내용 칸 넓이를 다 써서 좁은 패널에서도 이름이 덜 꺾인다.
pub(crate) fn group() -> Div {
    div()
        .mb(px(10.))
        .p(px(2.))
        .flex()
        .flex_col()
        .rounded(px(theme::RADIUS_GROUP))
        .bg(theme::group())
}

/// 묶음 카드 위의 제목. 카드 안 글자(안쪽 여백 2 + 테두리 1 + 줄 10)와 왼쪽 끝을 맞춘다.
pub(crate) fn group_label(text: &'static str) -> Div {
    section_label(text).px(px(13.))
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

/// Whether a text file also has a rendered view, with the "View | Edit" switch.
fn has_preview(path: &Path) -> bool {
    code_editor::is_markdown(path) || crate::media::is_svg(path) && crate::remote::locate(path).is_none()
}

/// The viewer an image file's tab shows now, or None while an SVG is edited as text.
fn shown_media(tab: &crate::workspace::Tab) -> Option<&Entity<MediaView>> {
    tab.media.as_ref().filter(|_| tab.editor.is_none() || tab.markdown_view)
}

fn read_svg_text(path: &Path) -> Option<String> {
    crate::media::is_svg(path).then(|| ws_git::read_text(path).ok()).flatten()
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
        // The right toggle sits with the other dim app controls of the right bar.
        let button = if left {
            icon_button(id, name)
        } else {
            quiet_icon_button(id, name)
        };
        keyed(button, label, self.shown_hints()).on_click(move |_, window, cx| {
            if left {
                window.dispatch_action(Box::new(ToggleSidebar), cx);
            } else {
                window.dispatch_action(Box::new(ToggleInspector), cx);
            }
        })
    }

    /// The place of the left or right sidebar. While it slides, it keeps its full width in the layout and
    /// only its content moves: a width that changes each frame would resize every terminal each frame.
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
                .w(px(width))
                .flex_shrink_0()
                .flex()
                .when(!left, |d| d.justify_end())
                .child(
                    div()
                        .w(px(width * amount))
                        .flex_shrink_0()
                        .flex()
                        .overflow_hidden()
                        .when(left, |d| d.justify_end())
                        .child(side),
                )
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
                            self.shown_hints(),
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
                    .track_scroll(&self.motion.workspace_list)
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .px(px(8.))
                    .pb(px(8.))
                    .on_drag_move(cx.listener(|this, event: &DragMoveEvent<DraggedWorkspace>, _, cx| {
                        this.drag_workspace(event, cx)
                    }))
                    .on_drop(cx.listener(|this, dragged: &DraggedWorkspace, _, cx| {
                        this.drop_workspace(dragged, cx)
                    }))
                    .children(self.remote_input_row())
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
            .when(self.shown_hints().is_some() && index < 10, |h| {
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
            .on_click(cx.listener(move |this, _, window, cx| {
                // ⌘-click (Ctrl-click) picks worktrees for Compare Side by Side instead of folding.
                let m = window.modifiers();
                if (m.platform || m.control) && this.pick_for_compare(index) {
                    cx.notify();
                    return;
                }
                this.fold_workspace(index, cx);
                cx.notify();
            }))
            .when(
                self.compare_pick.contains(&ws.root) || self.is_dragged_workspace(index),
                |h| h.bg(theme::selection()),
            )
            .on_drag(
                DraggedWorkspace { index, root: ws.root.clone(), label: ws.name.clone().into() },
                |dragged, grab, _, cx| {
                    tab_motion::DragPreview::shown(dragged.label.clone(), grab, cx)
                },
            )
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
            .children(self.worktree_progress(index, ws))
            .children(self.worktree_badge(index, ws))
            // 탭 줄처럼 보고 있는 워크스페이스는 늘, 다른 것은 마우스를 올리면 닫기 단추를 보인다.
            // 하나 남은 워크스페이스는 닫지 않으므로(`remove_workspace`) 흐리게 두고 까닭을 알린다.
            .map(|h| {
                let group = SharedString::from(format!("workspace-header-{index}"));
                let last = self.workspaces.len() <= 1;
                let current = index == self.active_workspace;
                h.group(group.clone()).child(
                    div()
                        .id(("close-workspace", index))
                        .flex_none()
                        .size(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.))
                        .tooltip(tip(if last {
                            tr("app.workspace.close_last")
                        } else {
                            tr("app.workspace.close")
                        }))
                        .when(!current, |d| {
                            d.invisible().group_hover(group, |s| s.visible())
                        })
                        .when(!last, |d| {
                            d.hover(|s| s.bg(theme::selection())).on_click(cx.listener(
                                move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.ask_remove_workspace(index, window, cx);
                                },
                            ))
                        })
                        .when(last, |d| d.opacity(0.4))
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
            .relative()
            .flex()
            .flex_col()
            .gap(px(1.))
            .when_some(fold, |d, amount| {
                let is_row = |t: &&crate::workspace::Tab| ws.is_unfolded(t) && ws.team_lead(t).is_none();
                let shown = || ws.tabs.iter().filter(is_row);
                let mut rows = shown().count() + ws.subs.len() + 1;
                if self.new_tab_menu == Some(index) {
                    rows += TabKind::ALL.len();
                }
                let subs: usize = shown().map(|t| self.subagent_row_count(t.id, cx)).sum();
                let subs = subs + self.background_row_count(index, cx);
                d.max_h(px(ROW_HEIGHT + fold_height(rows, subs) * amount))
                    .overflow_hidden()
            })
            // worktree는 원래 저장소 아래에 들여 보인다.
            .when(ws.worktree_of.is_some(), |d| d.pl(px(12.)))
            .child(header)
            .children(self.remote_error_row(index, ws, cx))
            .children(self.worktree_input_row(ws))
            .children(self.fanout_row(ws, cx))
            .children(self.workspace_drop_line(index))
            .when(ws.open || fold.is_some(), |list| {
                list.child(self.render_tab_list(index, None, cx))
                    .children(self.background_rows(index, cx))
                    .child(self.render_new_tab(index, cx))
                    .children(ws.subs.iter().map(|sub| self.render_sub(index, sub, cx)))
            })
    }

    /// The tabs of a workspace that are in the sub-workspace `sub`, or directly in the workspace.
    fn render_tab_list(&self, index: usize, sub: Option<&str>, cx: &Context<Self>) -> Div {
        let ws = &self.workspaces[index];
        let section = ws.rows(sub);
        let name = sub.map(str::to_owned);
        let ids: Vec<usize> = section.iter().map(|&t| ws.tabs[t].id).collect();
        let blocks: Vec<Div> = section
            .iter()
            .enumerate()
            .map(|(place, &tab_index)| {
                let tab = &ws.tabs[tab_index];
                let current =
                    index == self.active_workspace && tab_index == self.active_tab;
                let visual = tab_visual(tab, 14., cx);
                let tab_id = tab.id;
                let label = tab_label(tab, cx);
                let renaming = self.renaming == Some((tab_id, RenamePlace::Sidebar));
                let row_group = SharedString::from(format!("sidebar-tab-{tab_id}"));
                let unread = self.tab_unread(tab_id);
                let row = div()
                    .id(("sidebar-tab", tab_id))
                    .tooltip(tab_id_tip(&label, tab_id, tab.dirty, self.cache_ends.get(&tab_id).copied()))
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
                            index: place,
                            pane: self.workspaces[index].layout.pane_of(tab_id).unwrap_or(0),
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
                    .when(index == self.active_workspace, |row| row.children(self.number_badge(tab_index)))
                    .child(
                        agent_state_mark(
                            tab_id,
                            self.agent_states.get(&tab_id).map(|t| &t.state),
                            self.tasks_of(tab_id),
                            self.agent_done.contains(&tab_id) && !current,
                            14.,
                        )
                        .or_else(|| self.browser_ask_icon(tab_id, 14.))
                        .unwrap_or(visual),
                    )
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
                    .children(
                        self.tab_branches
                            .get(&tab_id)
                            .map(|b| tab_branch_badge(tab_id, b)),
                    )
                    .children(tab.browser_session.as_deref().map(|s| browser_session_badge(tab_id, s, true)))
                    .children(self.browser_ask_badge(tab_id))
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
                            .relative()
                            .tooltip(tip(tr("common.close_tab")))
                            // 읽지 않은 알림 수와 닫기 단추는 같은 자리다. 포인터를 올리면 닫기 단추가 된다.
                            .children((unread > 0).then(|| {
                                unread_badge(unread).group_hover(row_group.clone(), |s| s.invisible())
                            }))
                            .when(!current || unread > 0, |d| {
                                d.invisible().group_hover(row_group, |s| s.visible())
                            })
                            .hover(|s| s.bg(theme::selection()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                // 도는 프로그램·저장 안 한 글이 있으면 닫기 확인을 거친다.
                                this.close_tabs(index, |_, id| id == tab_id, cx);
                                this.focus_active(window, cx);
                                cx.notify();
                            }))
                            .child(icon("x", 10., theme::text_muted())),
                    );
                let subs = self.subagent_rows(index, tab_id, cx);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .relative()
                    .child(row)
                    .children(subs)
            })
            .collect();
        let sizes = self.sidebar_sizes(index, sub, cx);
        let offsets = self
            .motion
            .offsets(RenamePlace::Sidebar, index, &ids, &sizes);
        let dropped_in = name.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(1.))
            .relative()
            .on_drag_move(cx.listener(
                move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                    // A tab slides only within its own list; another list takes it on the drop.
                    if this.sub_of(event.drag(cx).id) != name.as_deref() {
                        return;
                    }
                    let sizes = this.sidebar_sizes(index, name.as_deref(), cx);
                    let list = tab_motion::List {
                        place: RenamePlace::Sidebar,
                        pane: 0,
                        workspace: index,
                        start: 0,
                        scrolled: 0.,
                    };
                    this.drag_list(list, &sizes, 1., event, cx)
                },
            ))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.drop_on_sub(index, dropped_in.as_deref(), dragged, cx)
            }))
            .children(blocks.into_iter().enumerate().map(|(place, block)| {
                let tab_index = section[place];
                let lifted = self.motion.lifted(RenamePlace::Sidebar, ids[place]);
                let block = block
                    .top(px(offsets[place]))
                    // 나눠 보는 옆 칸의 탭은 은은하게 표시한다.
                    .when(
                        tab_index != self.active_tab
                            && self.is_shown(index, tab_index),
                        |b| b.rounded(px(6.)).bg(rgba(0xFFFFFF0A)),
                    )
                    .when(lifted, |b| b.rounded(px(6.)).bg(theme::selection()));
                if lifted {
                    deferred(block).into_any_element()
                } else {
                    block.into_any_element()
                }
            }))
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
                        self.shown_hints().is_some() && workspace == self.active_workspace,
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
                    .when(!self.workspaces[workspace].subs.is_empty(), |row| {
                        self.takes_tabs(row, workspace, None, cx)
                    })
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
                            this.open_tab_in(workspace, None, kind);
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

/// Width of the scroll buttons at the ends of an overflowing tab strip.
const STRIP_SCROLL_BUTTON: f32 = 24.;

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
        let workspace = self.active_workspace;
        // 탭 줄 + 버튼 아래로 펼치는 탭 종류 메뉴.
        let menu_here = self.strip_menu && self.layout().focused == pane;
        // 칸이 둘 이상일 때만 포커스 칸을 따로 표시한다.
        let many = self.is_split();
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
                .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                    this.shut_by_press = Some(("strip-new-tab", pane).into());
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

        let overflows = self.motion.strip_overflows(pane, range.len());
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
                // The meter measures the whole tab area, scroll buttons included, so whether the
                // tabs overflow does not depend on whether the buttons were shown last frame.
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .relative()
                    .child(self.motion.strip_meter(pane))
                    .when(overflows, |d| d.child(self.strip_scroll_button(pane, false, cx)))
                    .child(self.render_strip_tabs(pane, range, many, cx))
                    .when(overflows, |d| d.child(self.strip_scroll_button(pane, true, cx))),
            )
            .child(
                keyed(
                    div().id("strip-new-tab"),
                    tr("shortcuts.new_terminal_tab"),
                    self.shown_hints(),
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
                .drawn_as(|| format!("strip-new-tab-{pane}"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    // 이 칸의 + 단추면 이 칸을 보는 칸으로 삼아 새 탭이 이 칸에 생기게 한다.
                    if this.layout().focused != pane {
                        this.focus_pane(pane, window, cx);
                    }
                    let is_shut = this.is_shut_by_press(&("strip-new-tab", pane).into());
                    this.strip_menu = !this.strip_menu && !is_shut;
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
            .when(menu_here, |s| s.children(strip_menu.map(deferred)));
        strip.into_any_element()
    }

    /// A scroll button at one end of an overflowing tab strip; dimmed when that end is reached.
    fn strip_scroll_button(&self, pane: usize, forward: bool, cx: &Context<Self>) -> Stateful<Div> {
        let (at_start, at_end) = self.motion.strip_at_ends(pane);
        let at_this_end = if forward { at_end } else { at_start };
        let (id, name, label) = if forward {
            ("strip-scroll-right", "chevron-right", "app.strip.scroll_right")
        } else {
            ("strip-scroll-left", "chevron-left", "app.strip.scroll_left")
        };
        div()
            .id((id, pane))
            .tooltip(tip(tr(label)))
            .w(px(STRIP_SCROLL_BUTTON))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .border_b_1()
            .when(forward, |d| d.border_l_1())
            .border_color(theme::border())
            .bg(theme::tab_inactive())
            .hover(|s| s.bg(theme::selection()))
            .when(at_this_end, |d| d.opacity(0.4))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.motion.scroll_strip_page(pane, forward);
                cx.notify();
            }))
            .child(icon(name, 12., theme::text_muted()))
    }

    /// The scrolling row of tabs of one pane's strip.
    fn render_strip_tabs(
        &self,
        pane: usize,
        range: std::ops::Range<usize>,
        many: bool,
        cx: &Context<Self>,
    ) -> Div {
        let ws = &self.workspaces[self.active_workspace];
        let workspace = self.active_workspace;
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .relative()
            .on_drag_move(cx.listener(
                move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                    let range = this.pane_range(pane);
                    let count = range.len();
                    let (slot, _) =
                        tab_motion::fit_tabs(f32::from(event.bounds.size.width), count);
                    let list = tab_motion::List {
                        place: RenamePlace::Strip,
                        pane,
                        workspace: this.active_workspace,
                        start: range.start,
                        scrolled: this.motion.strip_scrolled(pane),
                    };
                    this.drag_list(list, &vec![1.; count], slot, event, cx)
                },
            ))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.drop_on_list(RenamePlace::Strip, pane, dragged, cx)
            }))
            .child({
                let ids: Vec<usize> = ws.tabs[range.clone()].iter().map(|t| t.id).collect();
                let offsets = self.motion.offsets(
                    RenamePlace::Strip,
                    workspace,
                    &ids,
                    &vec![1.; ids.len()],
                );
                let (slot, fit) = self.motion.slot(pane, ids.len());
                let shown_id = self.layout().pane(pane).and_then(|p| p.active);
                let pane_shown = shown_id.filter(|id| ids.contains(id));
                let scroll = self.motion.strip_scroll(pane, &ids, pane_shown);
                let tabs: Vec<AnyElement> = ws.tabs[range.clone()]
                    .iter()
                    .enumerate()
                    .map(|(local, tab)| {
                        let index = range.start + local;
                        let current = index == self.active_tab;
                        // 다른 칸에 보이는 탭도 보이는 탭처럼 밝게 둔다.
                        let shown = current || Some(tab.id) == shown_id;
                        let visual = tab_visual(tab, 13., cx);
                        let tab_id = tab.id;
                        let label = tab_label(tab, cx);
                        let renaming = self.renaming == Some((tab_id, RenamePlace::Strip));
                        let lifted = self.motion.lifted(RenamePlace::Strip, tab_id);
                        let grow = self.motion.grow(tab_id);
                        let group = SharedString::from(format!("strip-tab-{tab_id}"));
                        let unread = self.tab_unread(tab_id);
                        let element = div()
                            .id(("tab", tab_id))
                            .tooltip(tab_id_tip(&label, tab_id, tab.dirty, self.cache_ends.get(&tab_id).copied()))
                            .group(group.clone())
                            .flex_1()
                            .min_w(px(tab_motion::TAB_MIN_WIDTH * grow))
                            .map(|mut t| {
                                t.style().flex_grow = Some(grow);
                                t
                            })
                            .when(grow < 1., |t| t.opacity(grow).overflow_hidden())
                            .relative()
                            .left(px(offsets[local] * slot))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            // Wide: the name in the middle. Narrow: icon at the left, the name
                            // truncated after it, and the right end kept for the close button.
                            .map(|t| match fit {
                                tab_motion::TabFit::Full => t.justify_center().px(px(30.)),
                                tab_motion::TabFit::Narrow => t.pl(px(10.)).pr(px(28.)),
                            })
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
                            // 칸이 둘 이상이면 키보드가 있는 칸의 탭 위에 강조선을 둔다.
                            .when(current && many, |t| {
                                t.child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .right_0()
                                        .h(px(2.))
                                        .bg(theme::accent()),
                                )
                            })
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
                            .children(self.number_badge(index))
                            .child(div().flex_none().flex().child(self.browser_ask_icon(tab_id, 13.).unwrap_or(visual)))
                            .children(tab.browser_session.as_deref().map(|s| browser_session_badge(tab_id, s, false)))
                            .when(renaming, |t| {
                                t.child(
                                    div().w(px(140.)).child(Input::new(&self.rename_input)),
                                )
                            })
                            .when(!renaming, |t| {
                                t.child(
                                    div()
                                        .min_w(px(0.))
                                        .truncate()
                                        .when(tab.preview, |d| {
                                            d.italic().text_color(theme::text_muted())
                                        })
                                        .child(label),
                                )
                            })
                            // The unread count sits where the close button goes; hovering the tab
                            // swaps it for the close button. The shown tab always has the button.
                            .when(unread > 0 && !current, |t| {
                                t.child(
                                    div()
                                        .absolute()
                                        .right(px(6.))
                                        .size(px(20.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .group_hover(group.clone(), |s| s.invisible())
                                        .child(unread_badge(unread)),
                                )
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
                                    .drawn_as(|| format!("close-tab-{index}"))
                                    // Always on the shown tab, on others only under the pointer.
                                    .when(!current, |d| {
                                        d.invisible().group_hover(group, |s| s.visible())
                                    })
                                    .hover(|s| s.bg(theme::selection()))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.close_tab(index, cx);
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
                // When tabs at their minimum width overflow, the row scrolls sideways (wheel, trackpad,
                // scroll buttons) instead of hiding or overlapping tabs.
                div()
                    .id(("strip-tabs", pane))
                    .size_full()
                    .flex()
                    .overflow_x_scroll()
                    .track_scroll(&scroll)
                    .children(tabs)
            })
            .children(self.motion.insert_marker(pane))
    }

    fn render_main(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .relative()
            // 보지 않는 터미널도 본문 뒤에 투명하게 그려 둔다. 실제로 그려야 다음 화면이
            // 만들어져서, CLI의 `tab read`가 백그라운드 터미널도 읽을 수 있다.
            .children(self.hidden_terminals())
            .child(self.render_body(cx))
    }

    /// Draws each one where its own workspace shows it: its pane, below the tab strip. With any other
    /// size, every switch would resize the terminal, and the program redraws on SIGWINCH. A remote
    /// shell that does not know `TERM` then prints its prompt again, further down and to the right.
    fn hidden_terminals(&self) -> Option<Div> {
        let area = self.pane_area();
        let terminals: Vec<_> = self
            .workspaces
            .iter()
            .enumerate()
            .flat_map(|(w, ws)| {
                let (panes, _) = ws.layout.geometry(area);
                ws.tabs.iter().enumerate().filter_map(move |(t, tab)| {
                    let terminal = tab.terminal.clone().filter(|_| !self.is_shown(w, t))?;
                    let pane = ws.layout.pane_of(tab.id);
                    let rect = panes.iter().find(|(id, _)| Some(*id) == pane).map(|(_, r)| *r);
                    // A lone pane fills the body, also before the body was first measured.
                    Some((terminal, rect.filter(|_| panes.len() > 1)))
                })
            })
            .collect();
        (!terminals.is_empty()).then(|| {
            div()
                .absolute()
                .inset_0()
                .opacity(0.)
                .children(terminals.into_iter().map(|(terminal, rect)| {
                    div()
                        .absolute()
                        .map(|d| match rect {
                            Some(r) => d
                                .left(px(r.x - area.x))
                                .top(px(r.y - area.y + BAR_HEIGHT))
                                .w(px(r.w))
                                .h(px(r.h - BAR_HEIGHT)),
                            None => d.top(px(BAR_HEIGHT)).left_0().right_0().bottom_0(),
                        })
                        .child(Terminal::new(
                            ("hidden-terminal", terminal.entity_id()),
                            &terminal,
                        ))
                }))
        })
    }

    /// The body of a tab. Every split draws its body through this one function.
    fn render_tab_body(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        self.render_tab_body_inner(index, cx)
    }

    /// A browser tab whose web view could not be made: why, how to fix it on Linux, and Retry.
    fn render_browser_failed(&self, id: usize, error: &str, cx: &Context<Self>) -> AnyElement {
        let title = if cfg!(target_os = "linux") {
            tr("browser.failed.webkit")
        } else {
            tr("app.alert.browser_failed")
        };
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .when(cfg!(target_os = "linux"), |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::text_muted())
                        .child(tr("browser.failed.webkit_hint")),
                )
            })
            .child(
                div()
                    .max_w(px(480.))
                    .text_size(px(11.))
                    .text_color(theme::text_muted())
                    .child(error.to_owned()),
            )
            .child(
                div()
                    .id("browser-retry")
                    .px(px(10.))
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .bg(theme::selection())
                    .text_size(px(12.))
                    .hover(|s| s.bg(theme::segment_on()))
                    .child(tr("browser.failed.retry"))
                    .on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.browser_failed.remove(&id);
                        if let Some((w, t)) = this.find_tab(id) {
                            this.make_browser(w, t, window, cx);
                        }
                        cx.notify();
                    },
                )),
            )
            .into_any_element()
    }

    fn render_tab_body_inner(&self, index: usize, cx: &Context<Self>) -> AnyElement {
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
            let popup = self.panel_over(self.active_workspace, index).map(|p| ws.tabs[p].id);
            return div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .children(self.render_browser_ask(tab.id, cx))
                .children(popup.and_then(|popup| self.render_browser_ask(popup, cx)))
                .child(div().flex_1().min_h(px(0.)).child(browser.clone()))
                .into_any_element();
        }
        if tab.editor.is_none()
            && let Some(state) = self.remote_loads.get(&tab.id)
        {
            let error = state.as_ref().and_then(|r| r.as_ref().err());
            return remote_view::load_body(tab.id, error.map(String::as_str), cx);
        }
        if let Some(error) = self.browser_failed.get(&tab.id) {
            return self.render_browser_failed(tab.id, error, cx);
        }
        if let Some(media) = shown_media(tab) {
            let can_edit = tab.editor.is_some();
            return div()
                .flex_1()
                .min_h(px(0.))
                .relative()
                .child(media.clone())
                .when(can_edit, |d| d.child(self.render_markdown_switch(true, false, cx)))
                .into_any_element();
        }
        if let Some(editor) = &tab.editor {
            let markdown = tab.file.as_deref().is_some_and(has_preview);
            let markdown_shown = markdown && tab.markdown_view;
            let body = if markdown_shown {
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
                let menu_editor = editor.clone();
                Editor::new(editor)
                    .readonly(code_editor::read_only(editor, cx))
                    .context_menu(move |menu, _, cx| lsp_view::context_menu(&menu_editor, menu, cx))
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
                .children(self.render_file_notice(tab, editor, cx))
                .children(self.render_lsp_notice(editor, cx))
                .children(self.render_conflict_link(tab.file.as_deref(), editor, cx))
                .child(
                    div()
                        .flex_1()
                        .min_h(px(0.))
                        .relative()
                        .child(body)
                        .when(!markdown_shown && self.settings.editor_inline_blame, |d| {
                            d.children(crate::blame::overlay(editor))
                        })
                        .when(!markdown_shown, |d| d.children(crate::git_gutter::overlay(editor)))
                        .when(!markdown_shown, |d| {
                            d.children(tab.file.as_deref().and_then(|f| self.debug_marks(f, editor)))
                        })
                        .children(self.render_agent_card(tab.id, cx))
                        .when(!markdown_shown, |d| {
                            crate::lsp::INLINE_PROBLEMS
                                .with(|c| c.set(self.settings.editor_inline_problems));
                            d.children(crate::lsp::overlay(editor))
                        }),
                )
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
        if let Some(files) = &tab.files {
            return div().flex_1().min_h(px(0.)).child(files.clone()).into_any_element();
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
                .child(terminal_ime::ComposingTerminal::new(terminal))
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
                .child(Self::file_drop_area(tab.id, cx))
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
        if let Some(waiting) = self.render_ssh_waiting(tab, cx) {
            return waiting;
        }
        let is_ready = matches!(tab.graph, Some(GraphState::Ready(_)));
        if tab.kind == TabKind::Graph
            && !is_ready
            && let Some(row) = self.locked_row("graph-unlock", self.active_workspace, cx)
        {
            return div().flex_1().p(px(12.)).child(row).into_any_element();
        }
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
            && tab.file.as_deref().is_some_and(has_preview)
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
                self.open_link_menu(url, window.mouse_position(), cx)
            }
            code_editor::Link::Mail(url) => cx.open_url(&url),
            code_editor::Link::File(path) => {
                // 워크스페이스 밖 파일은 문서 링크로 열지 않는다.
                let inside = dunce::canonicalize(&path).is_ok_and(|path| {
                    self.workspaces.iter().any(|ws| {
                        dunce::canonicalize(&ws.root)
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
        // One selection background slides from the last primary panel to the current one. The
        // other panels are not in the segmented control, so the background hides and comes back
        // in place.
        let slot = |panel: Panel| Panel::PRIMARY.iter().position(|&p| p == panel);
        let count = Panel::PRIMARY.len();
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
        let ws = &self.workspaces[self.active_workspace];
        let changed: usize = ws.repos.iter().map(|r| r.changes.len()).sum();
        let problems: usize = self
            .workspace_problems(self.active_workspace, cx)
            .iter()
            .map(|f| f.problems.len())
            .sum();
        let debugging = self.debug.session.is_some();
        let segments =
            div()
                .flex_1()
                .min_w(px(0.))
                .p(px(2.))
                .rounded(px(7.))
                .bg(theme::segment_track())
                .child(div().relative().flex().children(thumb).children(
                    Panel::PRIMARY.into_iter().map(|panel| {
                        let on = panel == self.panel;
                        let color = if on {
                            rgb(0xFFFFFF)
                        } else {
                            theme::text_secondary()
                        };
                        div()
                            .id(panel.label())
                            .relative()
                            .when(self.shown_hints().is_some(), |d| {
                                d.children(self.held_badge(panel.label()))
                            })
                            .flex_1()
                            .h(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.))
                            .tooltip(tip(panel.label()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.jump_panel(panel, cx);
                            }))
                            .child(icon(bar_icon(panel, debugging), 14., color))
                            .when_some(bar_count(panel, changed), |d, n| {
                                // A plain count beside the icon box, placed from the segment's
                                // center: a pill badge is wider than the room next to the icon
                                // and covered the glyph.
                                d.child(
                                    div()
                                        .absolute()
                                        .left(relative(0.5))
                                        .ml(px(CHANGES_COUNT_GAP))
                                        .top(px(3.))
                                        .text_size(px(10.))
                                        .line_height(px(10.))
                                        .whitespace_nowrap()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(color)
                                        .child(alerts::badge_text(n)),
                                )
                            })
                    }),
                ));

        let tools = bar_tools(problems, debugging).into_iter().map(|panel| {
            let name = bar_icon(panel, debugging);
            keyed(icon_button(panel.label(), name), panel.label(), self.shown_hints())
                .when(self.panel == panel, |b| b.bg(theme::selection()))
                .on_click(cx.listener(move |this, _, _, cx| this.jump_panel(panel, cx)))
                .when(panel == Panel::Problems, |b| {
                    b.child(
                        unread_badge(problems)
                            .absolute()
                            .top(px(0.))
                            .right(px(-2.)),
                    )
                })
        });
        let (place, probe) = menu::place_probe();
        let more = icon_button("editor-tools", "ellipsis")
            .child(probe)
            .drawn_as(|| "editor-tools".into())
            .tooltip(tip(tr("app.editor_tools")))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_editor_tools(place.get(), problems, debugging, cx)
            }));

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
        let unread = self.unread_count();
        let bell = keyed_with_tip(
            quiet_icon_button("notifications", "bell"),
            tr("shortcuts.show_notifications"),
            (unread > 0).then(|| tr_args("app.alerts.unread", &[("n", &unread)])),
            self.shown_hints(),
        )
        .relative()
        .when(self.panel == Panel::Notifications, |b| {
            b.bg(theme::selection())
        })
        .on_click(toggle(Panel::Notifications))
        // Kept under status-dots.md section 3: unread notifications wait for the user (1), a count
        // on this small button would be noisier, and each tab already shows its own count (2), and
        // the tooltip says how many are unread (3).
        .when(unread > 0, |b| {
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
            quiet_icon_button("settings", "settings"),
            tr("shortcuts.settings"),
            self.shown_hints(),
        )
        .when(self.panel == Panel::Settings, |b| b.bg(theme::selection()))
        .on_click(toggle(Panel::Settings));

        let body: AnyElement = match self.panel {
            Panel::Files => self.render_files(cx).into_any_element(),
            Panel::SourceControl => self.render_changes(cx).into_any_element(),
            Panel::Search => self.render_search(cx).into_any_element(),
            Panel::Agent => self.render_agent(cx).into_any_element(),
            Panel::Notifications => self.render_alerts(cx).into_any_element(),
            Panel::Debug => self.render_debug(cx).into_any_element(),
            Panel::Problems => self.render_problems(cx).into_any_element(),
            Panel::Settings => self.render_settings(cx).into_any_element(),
        };

        let self_scrolls = matches!(self.panel, Panel::Search | Panel::Settings | Panel::Agent);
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
                    .children(tools)
                    .child(more)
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
                    .px(px(8.))
                    .pb(px(8.))
                    // 검색 결과는 수만 줄이라 목록이 보이는 줄만 그리며 스스로 굴린다.
                    // 설정은 분류 막대와 찾기 칸을 세워 두고 내용만 굴린다.
                    .when(!self_scrolls, |d| d.overflow_y_scroll())
                    .when(self_scrolls, |d| d.flex().flex_col())
                    .child(crate::motion::appear(
                        div()
                            .when(self_scrolls, |d| d.flex_1().min_h(px(0.)).flex().flex_col())
                            .child(body),
                        ("panel-body", self.panel as usize),
                        crate::motion::FADE,
                    )),
            )
            .when(self.panel == Panel::Files, |d| {
                d.children(self.render_ai_edits(cx))
                    .children(self.render_checkpoints(cx))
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

        div()
            .flex()
            .flex_col()
            .gap(px(1.))
            .children(self.remote_files_status(workspace, cx))
            .children(top)
            .children(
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
                    .child(if self.trashing.contains(&row.path) {
                        spinner(("file-busy", index), 14., theme::text_secondary()).into_any_element()
                    } else {
                        icon(icon_name, 14., rgb(tint)).into_any_element()
                    })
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
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .children(self.render_alert_filter(cx))
                            .when(self.shown_alerts().any(|a| !a.read), |row| {
                                row.child(
                                    div()
                                        .id("read-alerts")
                                        .px(px(8.))
                                        .py(px(2.))
                                        .mt(px(4.))
                                        .rounded(px(5.))
                                        .text_size(px(11.))
                                        .text_color(theme::text_secondary())
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme::selection()))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.mark_alerts_read();
                                            cx.notify();
                                        }))
                                        .child(tr("app.alerts.mark_all_read")),
                                )
                            })
                            .when(self.shown_alerts().next().is_some(), |row| {
                                row.child(
                                    keyed(
                                        div().id("clear-alerts"),
                                        tr("shortcuts.clear_notifications"),
                                        self.shown_hints(),
                                    )
                                    .px(px(8.))
                                    .py(px(2.))
                                    .mt(px(4.))
                                    .rounded(px(5.))
                                    .text_size(px(11.))
                                    .text_color(theme::text_secondary())
                                    .hover(|s| s.bg(theme::selection()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.clear_alerts();
                                        cx.notify();
                                    }))
                                    .child(tr("app.clear_all")),
                                )
                            }),
                    ),
            )
            .children(self.render_inbox(cx))
            .when(self.shown_alerts().next().is_none(), |d| {
                d.child(note(tr("app.alerts.empty")))
            })
            .children(self.shown_alerts().enumerate().map(|(index, alert)| {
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
                let (id, unread) = (alert.id, !alert.read);
                // 누르면 읽음으로 칠하고, 갈 곳이 있으면 그리로 간다.
                let clickable = unread || target.is_some();
                let row = div()
                    .id(("alert", stamp))
                    .rounded(px(6.))
                    .relative()
                    .when(clickable, |row| {
                        row.cursor_pointer()
                            .child(crate::motion::hover_fill(rgba(0xFFFFFF0F), 6.))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.mark_alert_read(id);
                                match &target {
                                    Some(target) => this.go_to(target, window, cx),
                                    None => cx.notify(),
                                }
                            }))
                    })
                    // 읽지 않은 알림은 왼쪽 강조 막대와 진한 제목, 읽은 알림은 흐린 글로 가른다.
                    .when(unread, |row| {
                        row.child(
                            div()
                                .absolute()
                                .left_0()
                                .top(px(6.))
                                .bottom(px(6.))
                                .w(px(3.))
                                .rounded(px(2.))
                                .bg(theme::accent()),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            let entries = vec![
                                copy_entry(tr("app.alerts.copy_text"), text.clone()),
                                separator(),
                                danger(tr("app.alerts.clear_one"), move |this: &mut Self, _, _| {
                                    this.alerts.retain(|a| a.id != id);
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
                                    .when(unread, |d| d.font_weight(FontWeight::SEMIBOLD))
                                    .text_color(match (alert.failed, unread) {
                                        (true, _) => theme::deleted(),
                                        (false, true) => theme::text(),
                                        (false, false) => theme::text_muted(),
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
                                .text_color(if unread {
                                    theme::text_secondary()
                                } else {
                                    theme::text_muted()
                                })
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

    /// 이름과 범위 태그, 짧으면 설명 한 줄. 누르면(또는 Enter) 파일을 연다.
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
        let row_id = config_row_id(config);
        let row = div()
            .id(SharedString::from(row_id.clone()))
            .flex()
            .flex_col()
            .gap(px(2.))
            .pl(px(22.))
            .pr(px(6.))
            .py(px(4.))
            .rounded(px(theme::RADIUS_CONTROL))
            .relative()
            .cursor_pointer()
            .child(crate::motion::hover_fill(theme::row_hover(), theme::RADIUS_CONTROL))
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
                            .text_color(theme::text())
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
                                    if shadow_open { "chevron-down" } else { "chevron-right" },
                                    10.,
                                    theme::text_muted(),
                                )),
                        )
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(theme::TEXT_CAPTION))
                            .text_color(theme::text_muted())
                            .child(text::scope(config.scope)),
                    ),
            )
            .when_some(config.short_detail(), |d, detail| {
                d.child(
                    div()
                        .text_size(px(theme::TEXT_CAPTION))
                        .text_color(theme::text_muted())
                        .truncate()
                        .child(detail.to_owned()),
                )
            });
        settings_view::focusable(row, &self.settings_focus(&row_id, cx))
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

    /// Resumes `session` in a new terminal tab in its own folder: the primary action of a session
    /// row (click, Enter) and the first entry of its menu. Does nothing for an id the shell could
    /// misread.
    fn resume_session(&mut self, session: &Session, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(command) = session.resume_command() {
            self.open_tab_at(TabKind::Shell, session.cwd.clone(), Some(command), window, cx);
        }
    }

    /// Past sessions of `tool` whose title, folder or branch contains `query`.
    fn render_sessions(&self, tool: agent_config::Tool, query: &str, cx: &Context<Self>) -> impl IntoElement {
        let shown: Vec<&Session> = self
            .sessions
            .iter()
            .filter(|s| agent_view::session_matches(s, tool, query))
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(1.))
            .when(shown.is_empty(), |d| {
                d.child(note(tr("app.sessions.empty")))
            })
            .children(shown.into_iter().map(|session| self.session_row(session, cx)))
    }

    /// Agent icon, title and the resume mark; below, when, where and how long. Click or Enter
    /// resumes; the right-click menu keeps resume and the copy actions.
    fn session_row(&self, session: &Session, cx: &Context<Self>) -> AnyElement {
        let (icon_name, color) =
            crate::agent_cli::by_id(session.agent).map_or(("terminal", 0x8E8E93), |cli| cli.icon);
        let mut meta = format!("{} · {}", sessions::time_ago(session.modified), session.workspace);
        if let Some(branch) = &session.branch {
            meta.push_str(" · ");
            meta.push_str(branch);
        }
        if let Some(count) = session.messages {
            meta.push_str(" · ");
            meta.push_str(&tr_args("app.sessions.messages", &[("count", &count)]));
        }
        let resumable = session.resume_command().is_some();
        let (menu_session, click_session) = (session.clone(), session.clone());
        let row_id = session_row_id(session);
        let row = div()
            .id(SharedString::from(row_id.clone()))
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(6.))
            .py(px(5.))
            .rounded(px(theme::RADIUS_CONTROL))
            .relative()
            .when(resumable, |d| {
                d.cursor_pointer()
                    .child(crate::motion::hover_fill(theme::row_hover(), theme::RADIUS_CONTROL))
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let session = menu_session.clone();
                    let mut entries = Vec::new();
                    if session.resume_command().is_some() {
                        let resume = session.clone();
                        entries.push(item(
                            tr("app.sessions.resume"),
                            move |this: &mut Self, window, cx| this.resume_session(&resume, window, cx),
                        ));
                        entries.push(separator());
                    }
                    entries.push(copy_entry(
                        tr("app.sessions.copy_title"),
                        session.title.clone(),
                    ));
                    entries.push(copy_entry(tr("app.sessions.copy_id"), session.id.clone()));
                    this.open_menu(event.position, entries, cx);
                }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(icon(icon_name, 12., rgb(color)))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(theme::TEXT_SMALL))
                            .text_color(theme::text())
                            .child(session.title.clone()),
                    )
                    .when(resumable, |d| d.child(icon("play", 12., theme::text_muted()))),
            )
            .child(
                div()
                    .pl(px(18.))
                    .text_size(px(theme::TEXT_CAPTION))
                    .text_color(theme::text_muted())
                    .truncate()
                    .child(meta),
            );
        if !resumable {
            return row.into_any_element();
        }
        let row = row
            .tooltip(tip(tr("app.sessions.resume")))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.resume_session(&click_session, window, cx)
            }));
        settings_view::focusable(row, &self.settings_focus(&row_id, cx)).into_any_element()
    }
}

/// The element and focus id of an Agent panel config row.
fn config_row_id(config: &agent_config::Item) -> String {
    format!(
        "agent-config-{:?}-{:?}-{}-{}",
        config.scope,
        config.kind,
        config.path.display(),
        config.name
    )
}

/// The element and focus id of an Agent panel session row.
/// The address a browser tab saves: its page's, else the address it has not opened yet (a restored
/// tab never shown). Only web addresses are saved, so a blank page never replaces a real one.
fn saved_url(page: Option<String>, pending: Option<&str>) -> Option<String> {
    let is_web = |u: &str| u.starts_with("http");
    page.filter(|u| is_web(u))
        .or_else(|| pending.filter(|u| is_web(u)).map(str::to_owned))
}

fn session_row_id(session: &Session) -> String {
    format!("agent-session-{}", session.id)
}

// ── 하단 상태 줄 ─────────────────────────────────────────────

impl CozzleApp {
    /// 이 터미널에서 지금 도는 에이전트.
    /// Claude Code 네이티브 설치본은 실행 파일 이름이 버전(`~/.local/share/claude/versions/2.1.332`)이라
    /// 프로세스 이름은 `2.1.332`다. 그래서 이름 대신 인자 0과 그 경로도 본다.
    fn terminal_agent(terminal: &Entity<TerminalState>, cx: &App) -> Option<sessions::Agent> {
        Self::terminal_cli(terminal, cx)?.deep
    }

    /// Any agent from the `agent_cli` table running in front of this terminal.
    fn terminal_cli(
        terminal: &Entity<TerminalState>,
        cx: &App,
    ) -> Option<&'static crate::agent_cli::Cli> {
        let process = terminal.read(cx).foreground()?;
        crate::agent_cli::detect(process.name(), process.argv())
    }

    /// Saves the state to restore on the next start. Runs every few seconds, so only reading the state
    /// happens here; finding each agent's session id (Codex walks its whole session folder) and the
    /// write run in the background.
    fn save_session(&self, cx: &App) {
        crate::browser_data::save_session_cookies(cx);
        let (mut saved, asks) = self.snapshot(cx);
        let stamp = crate::session::stamp();
        cx.background_spawn(async move {
            fill_resume(&mut saved, asks, &crate::subagents::owns_session);
            crate::session::save_at(&saved, stamp);
        })
        .detach();
    }

    /// The state to restore on the next start, complete. Reads session files, so this is for quitting and
    /// restarting only. It waits for no program: which process owns a session is what was last seen.
    fn saved_state(&self, cx: &App) -> crate::session::Saved {
        let (mut saved, asks) = self.snapshot(cx);
        fill_resume(&mut saved, asks, &crate::subagents::owned_when_last_seen);
        saved
    }

    /// The last save before cozzle ends. A quit from the Dock, a log out and a shutdown ask nothing, so
    /// text that is still unsaved goes to the restore file for the next start.
    fn save_for_quit(&self, cx: &App) {
        let mut saved = self.saved_state(cx);
        attach_restore(&mut saved, |id, _| self.unsaved(id, cx));
        // Without unsaved text this leaves what an update's restart just wrote.
        if let Err(error) = crate::session::save_with_restore(&saved) {
            eprintln!("cozzle: unsaved text was not kept: {error}");
        }
    }

    /// Drops the kept copy of each restored text that was saved or discarded since.
    fn forget_settled_texts(&self) {
        let is_unsaved = |file: &Path| {
            let mut tabs = self.workspaces.iter().flat_map(|ws| &ws.tabs);
            tabs.any(|tab| tab.file.as_deref() == Some(file) && (tab.dirty || tab.recovered.is_some()))
        };
        if let Err(error) = crate::session::forget_texts(is_unsaved) {
            eprintln!("cozzle: restore.json was not updated: {error}");
        }
    }

    /// A text whose tab is not in the session: another app saved the session last, its folder is gone, or the
    /// file had two texts.
    fn open_texts_without_tab(&mut self) {
        for (file, root, text) in crate::session::claimed_texts() {
            let mut tabs = self.workspaces.iter().flat_map(|ws| &ws.tabs);
            if tabs.any(|tab| tab.file.as_ref() == Some(&file) && tab.recovered == text.buffer) {
                continue;
            }
            let inside = self.workspaces.iter().enumerate().filter(|(_, ws)| file.starts_with(&ws.root));
            let mut w = inside.max_by_key(|(_, ws)| ws.root.as_os_str().len()).map(|(w, _)| w);
            // A file on a server can be saved only from a workspace on that server.
            if w.is_none()
                && crate::remote::locate(&file).is_some()
                && let Some(target) = root.as_deref().or(file.parent()).and_then(crate::remote::locate)
                && let Some(mut workspace) = Workspace::open_remote(target)
            {
                workspace.tabs.clear();
                self.workspaces.push(workspace);
                w = Some(self.workspaces.len() - 1);
            }
            let w = w.unwrap_or(self.active_workspace);
            let mut tab = crate::workspace::Tab::new(TabKind::Editor, self.workspaces[w].root.clone());
            tab.markdown_view = has_preview(&file);
            tab.file = Some(file);
            tab.recovered = text.buffer;
            tab.dirty = true;
            tab.modified = text.modified;
            self.workspaces[w].tabs.push(tab);
        }
    }

    /// The unsaved text of tab `id`, also when it came back from the last run and was not looked at yet.
    fn unsaved(&self, id: usize, cx: &App) -> crate::session::Restore {
        let none = crate::session::Restore::default();
        let Some(tab) = self.find_tab(id).map(|(w, t)| &self.workspaces[w].tabs[t]) else {
            return none;
        };
        let edited = tab.editor.as_ref().filter(|_| tab.dirty).map(|e| e.read(cx).value().to_string());
        let Some(text) = edited.or_else(|| tab.recovered.clone()) else {
            return none;
        };
        crate::session::Restore {
            buffer: Some(text),
            // A time the file never has brings the warning back.
            modified: match tab.file_notice {
                Some(ws_git::FileNotice::Changed) => Some(std::time::UNIX_EPOCH),
                _ => tab.modified,
            },
            ..none
        }
    }

    /// 저장할 탭 목록에서의 자리. 저장하지 않는 팀원 탭을 빼고 세며, 팀원 탭이면 그 리더 자리.
    pub(super) fn saved_index(&self, w: usize, t: usize) -> usize {
        let Some(ws) = self.workspaces.get(w) else {
            return t;
        };
        let t = match ws.tabs.get(t).and_then(|tab| tab.leader) {
            Some(leader) => ws.tabs.iter().position(|tab| tab.id == leader).unwrap_or(t),
            None => t,
        };
        let last = ws.tabs.iter().filter(|tab| tab.is_saved()).count().saturating_sub(1);
        // A tab that is not saved gives its place to the next one, or to the last.
        saved_position(ws.tabs.iter().map(|tab| !tab.is_saved()), t).min(last)
    }

    /// The state to restore, without the agent session ids, and the lookups that fill them in
    /// (`fill_resume`).
    fn snapshot(&self, cx: &App) -> (crate::session::Saved, Vec<ResumeAsk>) {
        let mut asks = Vec::new();
        let workspaces: Vec<crate::session::SavedWorkspace> = self
            .workspaces
            .iter()
            .enumerate()
            .map(|(w, ws)| crate::session::SavedWorkspace {
                root: ws.root.clone(),
                remote: ws.remote.as_ref().map(crate::remote::Target::spec),
                open: ws.open,
                subs: ws.subs.iter().map(|sub| (sub.name.clone(), sub.open)).collect(),
                layout: Some(self.saved_layout(w)),
                tabs: ws
                    .tabs
                    .iter()
                    .filter(|tab| tab.is_saved())
                    .enumerate()
                    .map(|(t, tab)| {
                        let cwd = tab
                            .terminal
                            .as_ref()
                            .and_then(|t| t.read(cx).cwd().map(Path::to_path_buf))
                            .unwrap_or_else(|| tab.cwd.clone());
                        if let Some(terminal) = &tab.terminal
                            && let Some(agent) = Self::terminal_agent(terminal, cx)
                        {
                            let pid = terminal.read(cx).foreground().map(|p| p.pid());
                            // Its session lives elsewhere; resuming here would make a second copy.
                            let front = terminal.read(cx).foreground();
                            if !front.is_some_and(|p| background_sessions::is_attach(p.argv())) {
                                asks.push((w, t, agent, pid));
                            }
                        }
                        let cont = tab
                            .terminal
                            .as_ref()
                            .and_then(|t| Self::terminal_cli(t, cx))
                            .filter(|c| c.deep.is_none() && c.resume_command().is_some())
                            .map(|c| c.id);
                        // The session that agent's hooks reported, so a restart continues it rather than the latest.
                        let cont_id = cont
                            .and(tab.terminal.as_ref())
                            .and_then(|t| t.read(cx).foreground().map(|p| p.pid()))
                            .and_then(crate::agent_state::hook_session);
                        crate::session::SavedTab {
                            id: Some(tab.id),
                            key: Some(tab.key.clone()),
                            kind: tab.kind,
                            title: tab.title.clone(),
                            sub: tab.sub.clone(),
                            url: saved_url(
                                tab.browser.as_ref().map(|b| b.read(cx).url(cx)),
                                tab.url.as_deref(),
                            ),
                            browser_session: tab.browser_session.clone(),
                            drawings: tab
                                .browser
                                .as_ref()
                                .map_or_else(|| tab.drawings.clone(), |b| b.read(cx).drawings().to_vec()),
                            file: tab.file.clone(),
                            repo: tab.repo.clone(),
                            cwd,
                            resume: None,
                            cont,
                            cont_id,
                            preview: tab.preview,
                            cursor: tab.editor.as_ref().map(|e| {
                                let at = e.read(cx).cursor_position();
                                (at.line, at.character)
                            }),
                            restore: Default::default(),
                            pty: Self::host_session(tab),
                            size: crate::term_activity::times(tab.id).size.or(tab.size),
                            spawned_by: tab.spawned_by,
                            grants: tab.grants.clone(),
                            agents: tab.agents.clone(),
                            ssh: tab.ssh.as_ref().map(|s| crate::session::SavedSsh {
                                declined: s.declined,
                                sftp: s.sftp.as_ref().map(crate::ssh_logins::SshLogin::dest),
                                login: s.login.as_ref().map(crate::ssh_logins::SshLogin::dest),
                            }).unwrap_or_default(),
                            used: crate::workspace::Use {
                                user: tab.used.user || tab.browser.as_ref().is_some_and(|b| b.read(cx).touched),
                                ..tab.used.clone()
                            },
                        }
                    })
                    .collect(),
            })
            .collect();
        let saved = crate::session::Saved {
            workspaces,
            active_workspace: self.active_workspace,
            active_tab: self.saved_index(self.active_workspace, self.active_tab),
            split: None,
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
            graph_columns: Some(self.graph_columns.get().to_json()),
            window: self.window_state,
        };
        (saved, asks)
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
                        "cursor": tab.editor.as_ref().map(|e| { let p = e.read(cx).cursor_position(); [p.line, p.character] }),                    })
                })
                .collect()
        };
        serde_json::json!({
            "version": env!("CARGO_PKG_VERSION"),
            "pid": std::process::id(),
            "update": self.updater.read(cx).debug_stage(),
            "activeWorkspace": self.active_workspace,
            "activeTab": self.active_tab,
            "split": self.is_split(),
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
                let rerun = match Self::terminal_cli(terminal, cx) {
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
                attach_restore(&mut saved, |id, resumes| {
                    crate::session::Restore {
                        scrollback: scrollback.remove(&id).unwrap_or_default(),
                        rerun: (!resumes)
                            .then(|| rerun.iter().find(|(tab, _)| *tab == id))
                            .flatten()
                            .map(|(_, c)| c.clone()),
                        ..this.unsaved(id, cx)
                    }
                });
                match crate::session::save_with_restore(&saved) {
                    Ok(()) => {
                        this.discard_all();
                        // 터미널 호스트의 셸은 끝내지 않고 둔다. 다시 켠 앱이 다시 붙는다.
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
        if let Some(columns) = &saved.graph_columns {
            self.graph_columns
                .set(graph_view::Columns::from_json(columns));
        }
        // 예전 파일의 두 칸 나누기(워크스페이스 하나).
        let saved_split = saved.split.as_ref();
        // 저장한 탭 id를 그대로 쓴다. 이미 만든 탭과 겹치거나 두 번 나온 id는 새 id로 둔다.
        let floor = crate::workspace::Tab::next_id();
        let mut used = std::collections::HashSet::new();
        if let Some(max) = saved
            .workspaces
            .iter()
            .flat_map(|ws| &ws.tabs)
            .filter_map(|t| t.id)
            .max()
        {
            crate::workspace::Tab::reserve_ids(max);
        }
        // The id of the tab that was in view. Workspaces and tabs that are not brought back shift the
        // saved positions, so the saved numbers cannot be used as they are.
        let mut viewed = None;
        // A remote workspace comes back without a local folder; its terminals reconnect over ssh.
        let remote_of = |ws: &crate::session::SavedWorkspace| {
            ws.remote
                .as_deref()
                .and_then(|spec| crate::remote::Target::parse(spec).ok())
        };
        let ssh_logins = crate::ssh_logins::load();
        let saved_login = |dest: &Option<String>| ssh_logins.iter().find(|l| dest.as_ref() == Some(&l.dest())).cloned();
        let restorable = |ws: &crate::session::SavedWorkspace| match &ws.remote {
            Some(_) => remote_of(ws).and_then(|t| t.root()).is_some(),
            None => ws.root.is_dir(),
        };
        let first_restored = self.workspaces.len();
        for (w, ws) in saved.workspaces.iter().enumerate() {
            if !restorable(ws) {
                continue;
            }
            let mut workspace = match remote_of(ws).and_then(Workspace::open_remote) {
                Some(remote) => remote,
                None => Workspace::open(ws.root.clone()),
            };
            let is_remote = workspace.remote.is_some();
            workspace.open = ws.open;
            for (name, open) in &ws.subs {
                if let Ok(name) = workspace.new_sub_name(name) {
                    workspace.subs.push(ws_git::Sub { name, open: *open, shown: Vec::new() });
                }
            }
            let mut ids = std::collections::HashMap::new();
            if !ws.tabs.is_empty() {
                workspace.tabs = ws
                    .tabs
                    .iter()
                    .enumerate()
                    // 서브에이전트 기록 탭은 그때만 보는 것이라 되살리지 않는다.
                    // 그새 지워진 파일의 편집 탭도 되살리지 않되, 저장하지 않은 글이 있으면 되살린다.
                    .filter(|(_, saved)| {
                        saved.kind != TabKind::Subagent
                            // Without its login a tab on a saved login would come back as a local shell.
                            && (saved.ssh.sftp.is_none() || saved_login(&saved.ssh.sftp).is_some())
                            && (saved.ssh.login.is_none() || saved_login(&saved.ssh.login).is_some())
                            && (saved.kind != TabKind::Editor
                                || saved.file.as_ref().is_some_and(|f| f.is_file())
                                // A remote file is checked when its tab loads.
                                || saved.file.as_deref().is_some_and(|f| {
                                    crate::remote::locate(f).is_some()
                                })
                                || saved.restore.buffer.is_some())
                    })
                    .map(|(index, saved)| {
                        let cwd = if saved.cwd.is_dir() && !is_remote {
                            saved.cwd.clone()
                        } else {
                            workspace.root.clone()
                        };
                        let mut tab = crate::workspace::Tab::new(saved.kind, cwd);
                        if let Some(id) = saved.id.filter(|id| *id >= floor && used.insert(*id)) {
                            tab.id = id;
                        }
                        if let Some(key) = &saved.key {
                            tab.key = key.clone();
                        }
                        tab.title = saved.title.clone();
                        tab.sub = saved.sub.clone().filter(|name| workspace.subs.iter().any(|s| s.name == *name));
                        tab.placed = true;
                        tab.url = saved.url.clone();
                        tab.browser_session = saved.browser_session.clone();
                        tab.drawings = saved.drawings.clone();
                        tab.file = saved.file.clone();
                        tab.preview = saved.preview;
                        tab.markdown_view =
                            saved.file.as_deref().is_some_and(has_preview);
                        tab.repo = saved.repo.clone();
                        if saved.ssh != Default::default() {
                            tab.ssh = Some(crate::workspace::SshTab {
                                declined: saved.ssh.declined,
                                sftp: saved_login(&saved.ssh.sftp),
                                login: saved_login(&saved.ssh.login),
                                ..Default::default()
                            });
                        }
                        tab.startup = saved
                            .resume
                            .as_ref()
                            .and_then(|(agent, id)| crate::session::resume_command(*agent, id))
                            .or_else(|| {
                                saved
                                    .cont
                                    .and_then(crate::agent_cli::by_id)
                                    .and_then(|c| c.resume_session_command(saved.cont_id.as_deref()))
                            })
                            .or_else(|| saved.restore.rerun.as_ref().map(|c| format!("{c}\n")))
                            // Text for a local shell would be typed on the server.
                            .filter(|_| !is_remote && tab.ssh.is_none());
                        tab.replay = saved.restore.scrollback.clone();
                        tab.recovered = saved.restore.buffer.clone();
                        tab.dirty = tab.recovered.is_some();
                        tab.preview &= !tab.dirty;
                        tab.modified = saved.restore.modified;
                        tab.cursor = saved.cursor;
                        tab.pty = saved.pty;
                        tab.size = saved.size;
                        tab.spawned_by = saved.spawned_by;
                        tab.grants = saved.grants.clone();
                        tab.agents = saved.agents.clone();
                        tab.used = saved.used.clone();
                        ids.insert(index, tab.id);
                        tab
                    })
                    .collect();
            }
            // 칸 트리는 저장한 순서(자리)로 적혀 있다. 되살리지 않은 탭은 빠진다.
            let id = |at: usize| ids.get(&at).copied();
            if let Some(layout) = ws.layout.as_ref().and_then(|v| Layout::from_json(v, id)) {
                workspace.layout = layout;
            } else if let Some(split) = saved_split.filter(|s| s.workspace == w) {
                let (second, first): (Vec<(usize, usize)>, Vec<_>) = (0..ws.tabs.len())
                    .filter_map(|at| Some((at, id(at)?)))
                    .partition(|(at, _)| split.second.contains(at));
                let tabs = |list: Vec<(usize, usize)>| -> Vec<usize> {
                    list.into_iter().map(|(_, t)| t).collect()
                };
                workspace.layout = Layout::two_panes(
                    tabs(first),
                    tabs(second),
                    split.panes.map(|at| id(at).unwrap_or(usize::MAX)),
                    split.active,
                    split.down,
                    split.ratio,
                );
            }
            if w == saved.active_workspace {
                viewed = id(saved.active_tab);
            }
            self.workspaces.push(workspace);
        }
        // A creator that did not come back under its saved id is gone, and that id may name another tab.
        for tab in self.workspaces[first_restored..].iter_mut().flat_map(|ws| ws.tabs.iter_mut()) {
            tab.spawned_by = tab.spawned_by.filter(|id| used.contains(id));
            tab.agents.retain(|(id, _)| used.contains(id));
            tab.used.by = tab.used.by.filter(|id| used.contains(id));
        }
        self.ensure_workspace();
        let kept = saved.workspaces.iter().map(restorable);
        let w = restored_position(kept, saved.active_workspace).min(self.workspaces.len() - 1);
        let tab =
            viewed.and_then(|id| self.workspaces[w].tabs.iter().position(|t| t.id == id));
        match tab {
            Some(t) => self.select_tab(w, t),
            // The viewed tab did not come back: keep what the pane layout shows instead of moving focus.
            None => self.show_workspace(w),
        }
    }

    /// Keeps the rule that a window always has a workspace: the views index
    /// `workspaces[active_workspace]` without checking.
    fn ensure_workspace(&mut self) {
        if self.workspaces.is_empty() {
            let root = std::env::current_dir()
                .ok()
                .or_else(sessions::home_dir)
                .unwrap_or_else(|| PathBuf::from("/"));
            self.workspaces.push(Workspace::open(root));
        }
    }

    /// 에이전트가 일하고 설정이 켜져 있으면 잠자기를 막고, 일이 멈추고 30초 뒤 푼다.
    /// 답을 기다리는 것은 일이 아니다. 설정을 끄면 바로 푼다.
    /// macOS uses caffeinate, Linux systemd-inhibit and Windows a PowerShell helper calling
    /// SetThreadExecutionState. Each ends when cozzle dies.
    /// 앱을 끄고 백그라운드에서 계속하면 터미널 호스트가 이어 맡는다(`pty_host`).
    /// Runs on every frame and every agent state reading, because a hidden window draws no frames.
    fn update_awake(&mut self, cx: &App) {
        let working = self
            .agent_states
            .values()
            .any(|t| crate::agent_state::keeps_awake(Some(&t.state)))
            // A teammate inside the lead's process has no state of its own.
            || self.agent_tabs(cx).iter().any(|(tab, ..)| self.runs_subagents(*tab));
        let on = self.awake.is_some();
        let (need, idle) = if self.settings.keep_awake {
            crate::agent_state::awake_step(on, working, self.awake_idle, std::time::Instant::now())
        } else {
            (false, None)
        };
        self.awake_idle = idle;
        if need == on {
            return;
        }
        if let Some(mut child) = self.awake.take() {
            // Killed here, so that nothing holds sleep back when cozzle quits right now. Only its end is awaited in
            // the background, which leaves no zombie.
            let _ = child.kill();
            cx.background_spawn(async move { child.wait() }).detach();
            return;
        }
        let pid = std::process::id().to_string();
        let command = if cfg!(target_os = "macos") {
            crate::background::command("caffeinate")
                .args(["-dims", "-w", &pid])
                .spawn()
        } else if cfg!(target_os = "linux") {
            crate::agent_state::linux_inhibit("idle:sleep", std::process::id()).spawn()
        } else if cfg!(windows) {
            crate::agent_state::windows_awake(true, std::process::id()).spawn()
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
                    self.recording_pid(terminal, cx),
                    state
                        .cwd()
                        .map_or_else(|| tab.cwd.clone(), Path::to_path_buf),
                ));
            }
        }
        found
    }

    /// The first agent other than Claude Code and Codex whose cozzle hooks report usage, in the
    /// active tab first: (its table id, its pid).
    fn running_other_agent(&self, cx: &App) -> Option<(&'static str, u32)> {
        let active = self
            .workspaces
            .get(self.active_workspace)
            .and_then(|ws| ws.tabs.get(self.active_tab));
        active
            .into_iter()
            .chain(self.workspaces.iter().flat_map(|ws| &ws.tabs))
            .find_map(|tab| {
                let terminal = tab.terminal.as_ref()?;
                let cli = Self::terminal_cli(terminal, cx)
                    .filter(|c| c.deep.is_none() && c.hooks != crate::agent_cli::Hooks::None)?;
                Some((cli.id, terminal.read(cx).foreground()?.pid()))
            })
    }

    fn render_status_bar(&self, cx: &App) -> impl IntoElement {
        let (claude, codex) = self.running_agents(cx);
        let (claude_on, codex_on) = (claude.is_some(), codex.is_some());
        let other = self
            .usage
            .other
            .as_ref()
            .and_then(|(id, usage)| Some((crate::agent_cli::by_id(id)?, usage)));
        let now = unix_now();
        let used = self.settings.usage_display == "used";
        let agent = |name: &'static str, color: Rgba, usage: &AgentUsage| {
            let icon_name = crate::icons::program(&name.to_ascii_lowercase()).map_or("terminal", |i| i.0);
            Self::status_agent(name, icon_name, color, usage, now, used, true)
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
                    })
                    // Another agent's own hooks report only model and context, not plan limits.
                    .children(other.map(|(cli, usage)| {
                        Self::status_agent(cli.label, cli.icon.0, rgb(cli.icon.1), usage, now, used, false)
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_w(px(0.))
                    .children(self.vim_status().map(|(mode, typed)| {
                        div()
                            .mr(px(18.))
                            .flex()
                            .gap(px(6.))
                            .font_family(theme::mono_font())
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme::accent())
                                    .child(mode),
                            )
                            .child(div().text_color(theme::text_secondary()).child(typed))
                    }))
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

    /// One agent in the status bar: icon, name, model and gauges. `limits`: the agent reports plan
    /// limits, so the name explains in a tooltip when none are known.
    fn status_agent(
        name: &'static str,
        icon_name: &'static str,
        color: Rgba,
        usage: &AgentUsage,
        now: u64,
        used: bool,
        limits: bool,
    ) -> AnyElement {
        {
            let model = model_label(usage);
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
                .child(icon(icon_name, 12., color))
                // No limits known: nothing in their place (a permanent label is noise for API key
                // sign-ins); the name's tooltip says why.
                .child(
                    div()
                        .id(SharedString::from(format!("usage-name-{name}")))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text())
                        .child(name)
                        .when(limits && usage.limits.is_empty(), |d| {
                            d.tooltip(|_, cx| {
                                cx.new(|_| Tip(tr("app.usage.no_limits_tip").into())).into()
                            })
                        }),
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
                .into_any_element()
        }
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
    // Limits kept from an earlier report say how old they are.
    let as_of = usage
        .limits_at
        .filter(|at| now.saturating_sub(*at) >= usage::LIMITS_FRESH.as_secs())
        .map(|at| {
            let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(at);
            tr_args("app.usage.as_of", &[("ago", &sessions::time_ago(at))])
        });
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
            if let Some(as_of) = &as_of {
                tip = format!("{tip} · {as_of}");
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

/// An agent session id still to look up for a saved tab: (workspace, position in the saved tabs,
/// agent, pid of the terminal's foreground process).
type ResumeAsk = (usize, usize, sessions::Agent, Option<u32>);

/// Looks up the session each agent tab resumes. Reads session files, so not for the UI thread
/// outside quitting. `owns`: whether a process owns a session (`sessions::resume_ids`).
fn fill_resume(saved: &mut crate::session::Saved, asks: Vec<ResumeAsk>, owns: &dyn Fn(u32, &str) -> bool) {
    let tabs: Vec<(sessions::Agent, Option<u32>, &Path)> = asks
        .iter()
        .map(|(w, t, agent, pid)| (*agent, *pid, saved.workspaces[*w].tabs[*t].cwd.as_path()))
        .collect();
    let ids = sessions::resume_ids(&tabs, owns);
    for ((w, t, agent, _), id) in asks.into_iter().zip(ids) {
        saved.workspaces[w].tabs[t].resume = id.map(|id| (agent, id));
    }
}

/// Fills in what each saved tab hands to the restarted app, found by tab id. The saved list leaves out
/// agent-team teammate tabs, so it does not line up with the open tabs by position.
/// `restore` gets the tab id and whether the tab resumes an agent session.
fn attach_restore(
    saved: &mut crate::session::Saved,
    mut restore: impl FnMut(usize, bool) -> crate::session::Restore,
) {
    for tab in saved.workspaces.iter_mut().flat_map(|ws| &mut ws.tabs) {
        if let Some(id) = tab.id {
            tab.restore = restore(id, tab.resume.is_some());
        }
    }
}

/// Height of a workspace's folding part in the sidebar: tab-sized rows and the shorter subagent rows,
/// each with the gap after it.
fn fold_height(rows: usize, subagent_rows: usize) -> f32 {
    rows as f32 * (ROW_HEIGHT + 1.) + subagent_rows as f32 * (subagent_view::SUB_ROW_HEIGHT + 1.)
}

/// Where saved item `at` lands once the items that are not brought back (`kept` false) are dropped.
/// An item that is itself dropped lands on the one that took its place.
fn restored_position(kept: impl Iterator<Item = bool>, at: usize) -> usize {
    kept.take(at).filter(|kept| *kept).count()
}

/// 저장하지 않는 탭(`skipped`가 참)을 빼고 셌을 때 `t`번째 탭의 자리.
fn saved_position(skipped: impl Iterator<Item = bool>, t: usize) -> usize {
    skipped.take(t).filter(|skip| !skip).count()
}

/// 상태 줄의 모델 글: 상태 줄이 준 이름(없으면 모델 ID), 노력 단계, 빠른 모드면 ⚡.
fn model_label(usage: &AgentUsage) -> Option<String> {
    let mut label = usage
        .model_name
        .clone()
        .or_else(|| usage.model.as_deref().map(display_model))?;
    if let Some(effort) = &usage.effort {
        label = format!("{label} {effort}");
    }
    if usage.fast {
        label.push_str(" ⚡");
    }
    Some(label)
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
                "model": model_label(usage),
                "limits_known": !usage.limits.is_empty(),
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
        let mut out = vec![
            agent("Claude", claude.is_some(), &self.usage.claude),
            agent("Codex", codex.is_some(), &self.usage.codex),
        ];
        if let Some((id, usage)) = &self.usage.other {
            out.push(agent(id, true, usage));
        }
        serde_json::Value::Array(out)
    }
}

/// 설정의 브라우저 탭.
impl CozzleApp {
    /// One open browser tab per store, with its session (None: the default store). The tabs of a
    /// store share it, so one tab clears it.
    #[cfg(not(target_os = "macos"))]
    fn store_browsers(&self) -> Vec<(Option<String>, Entity<Browser>)> {
        let mut stores: Vec<(Option<String>, Entity<Browser>)> = Vec::new();
        for tab in self.workspaces.iter().flat_map(|ws| &ws.tabs) {
            let is_new_store = !stores.iter().any(|(session, _)| *session == tab.browser_session);
            if let (Some(browser), true) = (&tab.browser, is_new_store) {
                stores.push((tab.browser_session.clone(), browser.clone()));
            }
        }
        stores
    }

    /// Clears the default store and every separate session: a sign-in kept in a session is site
    /// data too. The answer gets each problem, and closes once everything is done.
    fn clear_stores(&mut self, cx: &App) -> Result<smol::channel::Receiver<String>, String> {
        let (left, problems) = smol::channel::unbounded();
        #[cfg(target_os = "macos")]
        let open = {
            let _ = cx;
            Vec::new()
        };
        // Open stores are cleared through a tab, the other sessions are deleted.
        #[cfg(not(target_os = "macos"))]
        let open = {
            let stores = self.store_browsers();
            if !stores.iter().any(|(session, _)| session.is_none()) {
                return Err(tr("app.site_data.need_browser").to_owned());
            }
            for (_, browser) in &stores {
                // Done only when the web view says so, as on macOS: until then a save would find the old cookies.
                let left = left.clone();
                browser.read(cx).clear_site_data(cx, move |cleared| {
                    if let Err(error) = cleared {
                        left.try_send(error).ok();
                    }
                });
            }
            stores.into_iter().filter_map(|(session, _)| session).collect::<Vec<_>>()
        };
        #[cfg(chromium)]
        if let Err(error) = self.clear_chromium(cx) {
            left.try_send(error).ok();
        }
        crate::browser_session::clear_all(&open, left);
        Ok(problems)
    }

    /// Deletes every store of the Chromium engine. Its tabs lose their page and open it again when they are
    /// next shown or used, as after a restart.
    #[cfg(chromium)]
    fn clear_chromium(&mut self, cx: &App) -> Result<(), String> {
        for tab in self.workspaces.iter_mut().flat_map(|ws| &mut ws.tabs) {
            if let Some(browser) = tab.browser.take_if(|b| b.read(cx).is_chromium()) {
                let browser = browser.read(cx);
                tab.url = Some(browser.url(cx)).filter(|url| !url.is_empty());
                tab.drawings = browser.drawings().to_vec();
            }
        }
        crate::cef_runtime::delete_stores(|_| true)
    }

    /// What the question before clearing says.
    fn site_data_question() -> String {
        let question = tr("app.site_data.confirm_detail");
        #[cfg(chromium)]
        if crate::cef_runtime::requested() {
            return format!("{question}. {}", tr("app.site_data.chromium_reload"));
        }
        question.to_owned()
    }

    /// Clears all site data, then tells the result in the app and answers `reply`.
    fn clear_site_data(&mut self, reply: Option<crate::ipc::Reply>, cx: &mut Context<Self>) -> Result<(), String> {
        self.confirm_clear_site_data = false;
        cx.notify();
        let problems = match self.clear_stores(cx) {
            Ok(problems) => problems,
            Err(error) => {
                self.alert(tr("app.site_data.clear_failed"), error.clone(), true);
                return Err(error);
            }
        };
        cx.spawn(async move |this, cx| {
            let timer = cx.background_executor().timer(crate::browser_session::DELETE_TIMEOUT);
            let forget = crate::browser_data::forget_all_session_cookies;
            let cleared = crate::browser_session::finish(problems, timer, forget).await;
            this.update(cx, |this, cx| {
                match cleared.clone() {
                    Ok(()) => this.alert(tr("app.site_data.cleared"), tr("app.site_data.cleared_detail"), false),
                    Err(error) => this.alert(tr("app.site_data.clear_failed"), error, true),
                }
                cx.notify();
            })
            .ok();
            if let Some(reply) = reply {
                reply.try_send(cleared.map(|()| serde_json::json!({ "cleared": true }))).ok();
            }
        })
        .detach();
        Ok(())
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
    /// 설정 화면에 보일 값. 저장할 곳과 상관없이 늘 실제로 쓰이는 값(프로젝트 값이 앞선다).
    fn shown(&self) -> &Settings {
        &self.settings
    }
}

/// 클립보드를 터미널에 어떻게 붙일지.
#[derive(Debug, PartialEq)]
enum PasteKind {
    /// 글: 터미널 기본 붙여넣기.
    Text,
    /// 여러 줄 글: 먼저 묻는다(글, 줄 수).
    Ask(String, usize),
    /// Files: their paths, not quoted yet.
    Paths(Vec<PathBuf>),
    /// 이미지: Ctrl+V를 보내 앞 프로그램(Claude Code 등)이 클립보드 이미지를 직접 읽게 한다.
    /// 에이전트가 앞에 있을 때만. 셸에서 Ctrl+V는 다음 키를 그대로 넣으라는 뜻이라 보내지 않는다.
    Image,
}

/// 글자가 없는 클립보드(스크린샷 이미지, Finder에서 복사한 파일)는 터미널 기본 붙여넣기가 아무것도
/// 보내지 않아 따로 붙인다. `warn`이면 두 줄 이상 글은 먼저 묻는다. `agent`는 앞 프로그램이 에이전트인지.
/// `ClipboardItem::text`는 글이 없으면 파일 경로를 구분 없이 이어 붙여 돌려주므로 글 항목이 있는지로 가른다.
fn paste_kind(item: &ClipboardItem, warn: bool, agent: bool) -> PasteKind {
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
                ClipboardEntry::ExternalPaths(list) => paths.extend_from_slice(list.paths()),
                ClipboardEntry::String(_) => {}
            }
        }
        return match (paths.is_empty(), image) {
            (false, _) => PasteKind::Paths(paths),
            (true, true) if agent => PasteKind::Image,
            (true, _) => PasteKind::Text,
        };
    };
    let lines = text.trim_end().lines().count();
    if warn && lines >= 2 {
        PasteKind::Ask(text, lines)
    } else {
        PasteKind::Text
    }
}

/// The quoting rules of a shell.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Quoting {
    /// Single quotes, and `$'…'` for control characters.
    AnsiC,
    /// Single quotes only.
    Posix,
    Cmd,
    PowerShell,
    Nu,
    /// Not a shell cozzle knows.
    Unknown,
}

impl Quoting {
    fn of(shell: &str) -> Self {
        match program_name(shell).as_str() {
            "bash" | "zsh" | "ksh" => Self::AnsiC,
            "sh" | "dash" | "fish" => Self::Posix,
            "cmd" => Self::Cmd,
            "powershell" | "pwsh" => Self::PowerShell,
            "nu" => Self::Nu,
            _ => Self::Unknown,
        }
    }
}

/// Whose quoting a path typed to the program in front must follow: that program, when it is a shell cozzle
/// knows and it reads the line itself. Everything else gives "", the rule for an unknown reader, because it
/// may hand the line to any shell (ssh, tmux, a wrapper script).
fn quoting_shell(name: &str, argv: &[String]) -> String {
    // Windows does not tell the arguments, but there `name` is the innermost program.
    let (first, rest) = argv.split_first().map_or(("", argv), |(a, rest)| (a.as_str(), rest));
    // An agent reads the path as text, with the quotes of the system's usual shell. Only the program itself
    // counts: `ssh claude` is no agent.
    let is_node = [name, first].iter().any(|w| program_name(w).starts_with("node"));
    let script = rest.iter().position(|a| !a.starts_with('-')).filter(|_| is_node);
    let program = &argv[..script.map_or(argv.len().min(1), |i| i + 2)];
    if Quoting::of(name) == Quoting::Unknown && crate::agent_cli::detect(name, program).is_some() {
        return if cfg!(windows) { "pwsh" } else { "sh" }.into();
    }
    // A shell that runs a script or `-c` command does not read the line; what it started does.
    let reads_line = cfg!(windows) && argv.is_empty() || crate::shell_front::interactive(argv);
    if reads_line && Quoting::of(name) != Quoting::Unknown { name.into() } else { String::new() }
}

/// `C:\Windows\System32\cmd.exe` → `cmd`.
fn program_name(program: &str) -> String {
    let file = program.rsplit(['/', '\\']).next().unwrap_or(program).to_lowercase();
    file.strip_suffix(".exe").unwrap_or(&file).to_owned()
}

/// One path as one literal word for `shell` (a program name or path), or None when that shell has no
/// safe way to write it. File names are untrusted: a name must not end the word, expand, or reach the
/// line editor as a key.
fn quoted_path(path: &str, shell: &str) -> Option<String> {
    let quoting = Quoting::of(shell);
    if path.chars().any(char::is_control) {
        if quoting != Quoting::AnsiC {
            return None;
        }
        let octal: String = path
            .bytes()
            .map(|b| match b {
                b'\'' | b'\\' | 0..=0x1f | 0x7f.. => format!("\\{b:03o}"),
                _ => char::from(b).to_string(),
            })
            .collect();
        return Some(format!("$'{octal}'"));
    }
    match quoting {
        Quoting::AnsiC | Quoting::Posix => {
            // Backslashes go outside the quotes: fish reads `\'` inside them as an escape.
            let parts: Vec<String> = path
                .split('\\')
                .map(|part| format!("'{}'", part.replace('\'', r"'\''")))
                .collect();
            Some(parts.join(r"\\"))
        }
        // `%NAME%` expands inside double quotes before the line is parsed, and a value can hold a quote
        // (`%CMDCMDLINE%` does). `!NAME!` expands after parsing, so it cannot add a command.
        Quoting::Cmd => {
            let is_safe = !path.contains('"') && path.matches('%').count() < 2;
            is_safe.then(|| format!("\"{path}\""))
        }
        Quoting::PowerShell => {
            // PowerShell ends a string at curly single quotes too.
            let is_quote = |c: char| matches!(c, '\'' | '\u{2018}'..='\u{201b}');
            let doubled: String = path
                .chars()
                .flat_map(|c| std::iter::repeat_n(c, if is_quote(c) { 2 } else { 1 }))
                .collect();
            Some(format!("'{doubled}'"))
        }
        // Nushell has no escapes in single quotes and does not expand `$` in plain double quotes.
        Quoting::Nu if path.contains('\'') => {
            Some(format!("\"{}\"", path.replace('\\', r"\\").replace('"', "\\\"")))
        }
        Quoting::Nu => Some(format!("'{path}'")),
        // Single quotes keep spaces together and `\` literal in POSIX shells, fish, Nushell and PowerShell;
        // in double quotes `\` is an escape in most of them. Command Prompt has no single quotes: a name
        // with a space becomes two words there, and with no active character left neither can run.
        // A `\` before the closing quote would escape it in fish.
        Quoting::Unknown => {
            let is_active = |c: char| {
                matches!(
                    c,
                    '\'' | '"' | '`' | '$' | '%' | '!' | ';' | '&' | '|' | '<' | '>' | '^' | '\u{2018}'..='\u{201f}'
                )
            };
            let is_safe = !path.contains(is_active) && !path.ends_with('\\');
            is_safe.then(|| format!("'{path}'"))
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_session_badge_says_what_the_name_is() {
        // Tests run with the Korean table.
        let label = super::browser_session_label("qa");
        assert_eq!(label, "로그인 따로 · qa");
        // The name is last, so truncation in a narrow sidebar keeps the meaning.
        assert!(label.ends_with("qa") && label != "qa");
    }

    #[test]
    fn a_browser_tab_saves_its_real_address() {
        use super::saved_url;
        let real = "https://example.com/a";
        // A tab never shown since the restart has no page yet: it saves the address it will open.
        assert_eq!(saved_url(None, Some(real)).as_deref(), Some(real));
        // A page that ended or still loads shows its last address, never a blank one.
        assert_eq!(saved_url(Some("about:blank".into()), Some(real)).as_deref(), Some(real));
        assert_eq!(saved_url(Some(String::new()), None), None);
        assert_eq!(saved_url(Some("https://b.test/".into()), Some(real)).as_deref(), Some("https://b.test/"));
    }

    #[test]
    fn saved_position_skips_teammates() {
        // 리더, 팀원, 팀원, 다른 탭.
        let skipped = [false, true, true, false];
        assert_eq!(super::saved_position(skipped.into_iter(), 3), 1);
        assert_eq!(super::saved_position(skipped.into_iter(), 0), 0);
    }

    fn saved_with_tabs(ids: &[usize]) -> crate::session::Saved {
        let tab = |id: &usize| crate::session::SavedTab {
            id: Some(*id),
            key: None,
            kind: crate::workspace::TabKind::Editor,
            cwd: "/tmp".into(),
            title: None,
            sub: None,
            url: None,
            browser_session: None,
            drawings: Vec::new(),
            file: None,
            repo: None,
            resume: None,
            cont: None,
            cont_id: None,
            preview: false,
            cursor: None,
            restore: Default::default(),
            pty: None,
            size: None,
            spawned_by: None,
            grants: Vec::new(),
            agents: Vec::new(),
            ssh: Default::default(),
            used: Default::default(),
        };
        crate::session::Saved {
            workspaces: vec![crate::session::SavedWorkspace {
                root: "/tmp".into(),
                remote: None,
                open: true,
                layout: None,
                tabs: ids.iter().map(tab).collect(),
                subs: Vec::new(),
            }],
            active_workspace: 0,
            active_tab: 0,
            split: None,
            sidebar: None,
            inspector: None,
            panel: None,
            settings_tab: None,
            ai_edits_height: None,
            graph_columns: None,
            window: None,
        }
    }

    #[test]
    fn restore_follows_tab_ids_past_a_teammate_tab() {
        // Open tabs are 1, 2 (teammate, not saved) and 3. Pairing by position gave tab 3 the data of tab 2.
        let mut saved = saved_with_tabs(&[1, 3]);
        super::attach_restore(&mut saved, |id, _| crate::session::Restore {
            buffer: Some(format!("text of {id}")),
            ..Default::default()
        });
        let buffers: Vec<_> = saved.workspaces[0]
            .tabs
            .iter()
            .map(|t| t.restore.buffer.clone().unwrap())
            .collect();
        assert_eq!(buffers, ["text of 1", "text of 3"]);
    }

    #[test]
    fn restored_position_skips_what_did_not_come_back() {
        // Saved workspaces 0..4, where the folders of 0 and 2 are gone.
        let kept = [false, true, false, true];
        assert_eq!(super::restored_position(kept.into_iter(), 3), 1);
        assert_eq!(super::restored_position(kept.into_iter(), 1), 0);
        // The viewed one is gone: the next kept one takes its place.
        assert_eq!(super::restored_position(kept.into_iter(), 2), 1);
    }

    #[test]
    fn fold_height_uses_the_shorter_subagent_rows() {
        let tab = super::ROW_HEIGHT + 1.;
        let sub = super::subagent_view::SUB_ROW_HEIGHT + 1.;
        assert_eq!(super::fold_height(3, 0), 3. * tab);
        assert_eq!(super::fold_height(2, 4), 2. * tab + 4. * sub);
    }

    #[test]
    fn model_label_prefers_status_line() {
        let mut usage = super::AgentUsage {
            model: Some("claude-opus-5-5".into()),
            ..Default::default()
        };
        assert_eq!(super::model_label(&usage).as_deref(), Some("opus-5-5"));
        usage.model_name = Some("Opus 5.5".into());
        usage.effort = Some("medium".into());
        usage.fast = true;
        assert_eq!(
            super::model_label(&usage).as_deref(),
            Some("Opus 5.5 medium \u{26a1}")
        );
        assert_eq!(super::model_label(&super::AgentUsage::default()), None);
    }

    #[test]
    fn kept_limits_say_how_old_they_are() {
        let now = super::unix_now();
        let mut usage = super::AgentUsage {
            limits: vec![crate::usage::Limit {
                kind: crate::usage::LimitKind::Window(300),
                left: 70.0,
                resets_at: None,
            }],
            limits_at: Some(now - 60),
            ..Default::default()
        };
        let tip = |usage: &super::AgentUsage| super::gauges(usage, now, false)[0].tip.clone();
        assert!(!tip(&usage).contains("기준"), "{}", tip(&usage));
        usage.limits_at = Some(now - 20 * 60);
        assert!(tip(&usage).ends_with("20분 전 기준"), "{}", tip(&usage));
        usage.limits[0].resets_at = Some(now - 1);
        usage.limits_at = None;
        assert!(tip(&usage).ends_with("초기화됨, 다음 답에서 새 값이 와요"), "{}", tip(&usage));
    }

    #[test]
    fn closes_idle_tabs_without_asking() {
        // (번호, 저장 안 함, 프로그램이 돎). 쉬는 셸은 돎이 아니다(터미널이 정한다).
        let tabs = [(1, false, false), (2, true, true), (3, false, true)];
        assert_eq!(super::split_confirm(&tabs[..1], true), (vec![], vec![]));
        assert_eq!(super::split_confirm(&tabs, true), (vec![2], vec![3]));
        // 프로그램 확인을 끄면 저장 안 한 탭만 묻는다.
        assert_eq!(super::split_confirm(&tabs, false), (vec![2], vec![]));
        // 테스트 언어는 한국어다(`i18n::set` 전).
        assert_eq!(super::workspace_close_detail(3, 0), "탭 3개가 닫혀요.");
        assert_eq!(
            super::workspace_close_detail(3, 1),
            "탭 3개가 닫혀요. 그중 1개에서 도는 프로그램도 멈춰요."
        );
    }

    /// macOS keeps 1024 bytes of a typed line and drops the rest, so a longer one never runs.
    #[test]
    fn no_line_typed_into_a_new_shell_is_too_long() {
        const LIMIT: usize = 1024 - 100;
        let file = format!("/Users/{}/Library/Caches/cozzle/{}.txt", "long-name".repeat(14), "f".repeat(40));
        for shell in ["/bin/zsh", "/bin/bash", "/bin/sh", "/bin/dash"] {
            let functions = super::agent_functions(shell);
            let restored = super::with_old_screen(&functions, &file);
            assert!(restored.ends_with("; rm -f -- \"$__cz\"\n") && functions.ends_with(" clear\n"), "{shell}");
            for line in functions.lines().chain(restored.lines()) {
                assert!(line.len() < LIMIT, "{shell}: {} bytes: {line}", line.len());
                // Shells that leave such lines out of their history leave out each of them.
                assert!(line.starts_with(' '), "{line}");
            }
        }
        assert!(super::with_old_screen(" clear\n", "/it's").contains(r"__cz='/it'\''s';"));
    }

    #[test]
    fn quotes_paths_for_the_shell() {
        use super::quoted_path;
        let q = |path: &str, shell: &str| quoted_path(path, shell).unwrap_or_else(|| "refused".into());
        assert_eq!(q("/a b/it's.png", "/bin/zsh"), r"'/a b/it'\''s.png'");
        assert_eq!(q("/a\\", "fish"), r"'/a'\\''");
        // Decomposed Korean stays as the file system spells it.
        assert_eq!(q("/\u{1112}\u{1161}.png", "zsh"), "'/\u{1112}\u{1161}.png'");
        assert_eq!(q(r"C:\a&b $(x)!.png", r"C:\Windows\System32\cmd.exe"), r#""C:\a&b $(x)!.png""#);
        assert_eq!(q(r"C:\50%.png", "cmd"), r#""C:\50%.png""#);
        assert_eq!(q(r"C:\%CMDCMDLINE%&calc", "cmd"), "refused");
        assert_eq!(q("C:\\it's\u{2019}$(x)", "pwsh.exe"), "'C:\\it''s\u{2019}\u{2019}$(x)'");
        assert_eq!(q(r#"/it's "$(x)"\"#, "nu"), r#""/it's \"$(x)\"\\""#);
        // Control characters, C1 ones included: only where the shell can spell them.
        assert_eq!(q("/a\n'\u{1b}\u{85}b", "zsh"), r"$'/a\012\047\033\302\205b'");
        for shell in ["sh", "fish", "cmd.exe", "powershell.exe", "pwsh", "nu", "csh"] {
            for name in ["C:\\a\u{85}&calc", "/a\nb", "/\u{3}b", "/\u{7f}b"] {
                assert_eq!(q(name, shell), "refused", "{shell}: {name:?}");
            }
        }
        // Where the shell is not known, only names that hold in all of them.
        for shell in ["", "csh", "ssh", "wsl.exe"] {
            assert_eq!(q("/a b (1).png", shell), "'/a b (1).png'");
            assert_eq!(q(r"C:\a b.png", shell), r"'C:\a b.png'");
            for name in ["/$(x)", "/`x`", "/50%", "/it's", "/\"", "/a;b", "/a&b", "/a|b", "/a!b", "/\u{2019}", "/a\\"] {
                assert_eq!(q(name, shell), "refused", "{shell}: {name}");
            }
        }
    }

    #[test]
    fn only_a_shell_that_reads_the_line_sets_the_quoting() {
        let of = |argv: &[&str]| {
            let words: Vec<String> = argv.iter().map(|a| (*a).to_owned()).collect();
            super::quoting_shell(argv[0].trim_start_matches('-'), &words)
        };
        for argv in [&["-zsh"][..], &["bash", "--posix"], &["fish", "-l"], &["nu", "--execute", "use ghostty *"]] {
            assert_eq!(of(argv), argv[0].trim_start_matches('-'));
        }
        // A container tab is `sh -c …`; a wrapper script may run ssh.
        for argv in [
            &["sh", "-c", "docker run x"][..], &["bash", "-lc", "ssh h"], &["bash", "/bin/wrapper"], &["bash", "-x", "w"],
            &["fish", "--command=ssh h"], &["ssh", "claude"], &["ssh", "h", "codex"], &["vim", "codex"], &["tmux"],
            &["node", "server.js", "claude"], &["elvish"], &["csh"], &["tcsh"], &["xonsh"], &["no-such-program"],
        ] {
            assert_eq!(of(argv), "", "{argv:?}");
        }
        // Agents read text, whatever started them.
        let agent = if cfg!(windows) { "pwsh" } else { "sh" };
        for argv in [&["claude"][..], &["codex", "resume"], &["node", "--no-warnings", "/opt/bin/codex"]] {
            assert_eq!(of(argv), agent, "{argv:?}");
        }
        // Without arguments only Windows is sure.
        assert_eq!(super::quoting_shell("pwsh.exe", &[]), if cfg!(windows) { "pwsh.exe" } else { "" });
    }

    /// Names that try to end the word, expand or run `echo`.
    const HOSTILE: &[&str] = &[
        "/-rf", "/a b", "/it's", "/$(echo x)", "/`echo x`", "/a;echo x", "/a&echo x&", "/a\\", "/\\'; echo x; '",
        "/'; echo x; '", "/\u{2019}; echo x; \u{2018}", "/\"; echo x; \"", "/!!*?~#|<>{}[]", "/%PATH%!PATH!",
        "/\u{1112}\u{1161}\u{11ab}.png", "/a\necho x\n", "/\u{3}echo x\r", "/\u{1b}[201~'", "/\u{85}&echo x",
    ];

    /// Every installed shell reads a hostile name back as one literal word and runs none of it.
    #[cfg(unix)]
    #[test]
    fn hostile_file_names_stay_one_word_in_real_shells() {
        for shell in ["sh", "dash", "bash", "zsh", "fish", "nu"] {
            for name in HOSTILE {
                let Some(word) = super::quoted_path(name, shell) else {
                    assert!(name.chars().any(char::is_control), "{shell} refused {name:?}");
                    continue;
                };
                assert!(!word.chars().any(char::is_control), "{word:?}");
                let (line, wanted) = match shell {
                    "nu" => (format!("print -n {word} {word}"), None),
                    _ => (format!("printf '[%s]' {word} {word}"), Some(format!("[{name}][{name}]"))),
                };
                let Ok(out) = std::process::Command::new(shell).args(["-c", &line]).output() else {
                    break;
                };
                let got = String::from_utf8_lossy(&out.stdout).into_owned();
                // Nushell puts a space or nothing between the words, depending on its version.
                let is_literal = match wanted {
                    Some(wanted) => got == wanted,
                    None => got == format!("{name}{name}") || got == format!("{name} {name}"),
                };
                assert!(is_literal, "{shell}: {word} gave {got:?}");
            }
        }
    }

    #[test]
    fn hostile_file_names_stay_one_string_in_powershell() {
        for shell in ["pwsh", "powershell"] {
            let words: Vec<_> = HOSTILE
                .iter()
                .filter_map(|name| Some((name, super::quoted_path(name, shell)?)))
                .collect();
            assert!(words.len() >= 14);
            // Code units, so the console's encoding does not matter.
            let script: String = words
                .iter()
                .map(|(_, w)| format!("[Console]::Out.WriteLine(({w}.ToCharArray() | % {{ [int]$_ }}) -join ',');"))
                .collect();
            let mut command = std::process::Command::new(shell);
            command.args(["-NoProfile", "-NonInteractive", "-EncodedCommand"]).arg(base64_utf16(&script));
            let Ok(out) = command.output() else {
                continue;
            };
            let units = |s: &str| s.encode_utf16().map(|u| u.to_string()).collect::<Vec<_>>().join(",");
            let wanted: Vec<String> = words.iter().map(|(name, _)| units(name)).collect();
            let got = String::from_utf8_lossy(&out.stdout).into_owned();
            assert_eq!(got.lines().collect::<Vec<_>>(), wanted, "{shell}: {}", String::from_utf8_lossy(&out.stderr));
        }
    }

    /// What PowerShell's `-EncodedCommand` takes.
    fn base64_utf16(text: &str) -> String {
        const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - chunk.len()));
            for i in 0..4 {
                let digit = TABLE[(n >> (18 - 6 * i)) as usize & 63];
                out.push(if i <= chunk.len() { char::from(digit) } else { '=' });
            }
        }
        out
    }

    /// Typed at a prompt, as cozzle types it: a batch file expands `%` differently.
    #[cfg(windows)]
    #[test]
    fn hostile_file_names_run_nothing_in_cmd() {
        use std::io::Write as _;
        for delayed in ["/v:off", "/v:on"] {
            let mut child = std::process::Command::new("cmd.exe")
                .args(["/d", "/q", delayed])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .expect("cmd starts");
            let mut input = child.stdin.take().expect("piped");
            for name in HOSTILE.iter().chain(&[r"C:\a&echo x&", r"C:\50%&echo x&", r"C:\!CMDCMDLINE!&echo x&"]) {
                if let Some(word) = super::quoted_path(name, "cmd.exe") {
                    writeln!(input, "rem {word}\r\necho {word}\r").expect("cmd reads");
                }
            }
            writeln!(input, "echo the end\r\nexit\r").expect("cmd reads");
            drop(input);
            let out = child.wait_with_output().expect("cmd ends");
            let out = String::from_utf8_lossy(&out.stdout).into_owned();
            assert!(out.contains("the end"), "{out}");
            // A name that ran `echo x` leaves `x` alone on a line (after the prompt, if any).
            let ran = out.lines().any(|l| matches!(l.trim().rsplit('>').next(), Some("x" | "x&" | "x\"")));
            assert!(!ran, "{delayed}: {out}");
        }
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
        assert_eq!(paste_kind(&text, true, false), PasteKind::Ask("a\nb\n".into(), 2));
        assert_eq!(paste_kind(&text, false, false), PasteKind::Text);
        let one = ClipboardItem::new_string("ls\n".into());
        assert_eq!(paste_kind(&one, true, false), PasteKind::Text);
        let image = ClipboardItem::from(Image::from_bytes(ImageFormat::Png, vec![1]));
        assert_eq!(paste_kind(&image, true, true), PasteKind::Image);
        // 셸에는 Ctrl+V를 보내지 않는다.
        assert_eq!(paste_kind(&image, true, false), PasteKind::Text);
        let files = ClipboardItem::from(ClipboardEntry::ExternalPaths(ExternalPaths(
            ["/a b.png".into(), "/c".into()].into_iter().collect(),
        )));
        assert_eq!(
            paste_kind(&files, true, false),
            PasteKind::Paths(vec!["/a b.png".into(), "/c".into()])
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
