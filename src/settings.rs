//! 설정. 사용자 설정은 `~/.config/cozzle/settings.json`,
//! 워크스페이스 설정은 `<워크스페이스 루트>/.cozzle/settings.json`에 둔다.
//! 실제 값은 기본값 ← 사용자 ← 워크스페이스 순으로 덮어쓴다. 워크스페이스 파일은 들어 있는 키만 덮어쓴다.
//! 두 파일 모두 `//`·`/* */` 주석과 닫는 괄호 앞 쉼표를 받는다.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use gpui_cn::terminal::{EngineOptions, TerminalAppearance};
use gpui_kit::{FontWeight, px};
use serde_json::{Value, json};

use crate::ghostty::{CellHeight, Ghostty};
use crate::i18n::{tr, tr_args};

pub const DEFAULT_FONT_SIZE: f32 = 13.;
pub const MIN_FONT_SIZE: f32 = 9.;
pub const MAX_FONT_SIZE: f32 = 24.;
pub const MIN_LINE_HEIGHT: f32 = 1.;
pub const MAX_LINE_HEIGHT: f32 = 2.;
/// 터미널 스크롤 배수의 범위.
pub const MIN_SCROLL: f32 = 0.1;
pub const MAX_SCROLL: f32 = 10.;
/// Scroll speeds the Settings menu offers. The file accepts any value in the range.
/// Seconds a one-shot Fix with Agent / Ask Agent run may take (`editorAgentTimeout`).
pub const EDITOR_AGENT_TIMEOUT: (u64, u64, u64) = (180, 30, 1800);
pub const SCROLL_STEPS: [f32; 8] = [0.25, 0.5, 0.75, 1., 1.5, 2., 3., 5.];
/// Longest agent rules text, in characters, for all workspaces and for one. Every agent cozzle starts
/// carries it in its prompt, so it stays short; a longer text in the file is cut here.
pub const MAX_AGENT_RULES: usize = 4000;

/// 고르는 설정의 (저장 값, 화면 이름의 번역 키). 첫 항목이 기본값이다.
pub type Choices = &'static [(&'static str, &'static str)];

pub const THEMES: Choices = &[
    ("dark", "settings.theme.dark"),
    ("light", "settings.theme.light"),
    ("black", "settings.theme.black"),
];
pub const WEIGHTS: Choices = &[
    ("normal", "settings.weight.normal"),
    ("light", "settings.weight.light"),
    ("medium", "settings.weight.medium"),
    ("bold", "settings.weight.bold"),
];
pub const CURSORS: Choices = &[
    ("program", "settings.cursor.program"),
    ("block", "settings.cursor.block"),
    ("bar", "settings.cursor.bar"),
    ("underline", "settings.cursor.underline"),
];
pub const SCROLLBACK: Choices = &[
    ("default", "settings.scrollback.default"),
    ("1000", "settings.scrollback.1000"),
    ("10000", "settings.scrollback.10000"),
    ("100000", "settings.scrollback.100000"),
];
pub const START_DIRS: Choices = &[
    ("root", "settings.start_dir.root"),
    ("current", "settings.start_dir.current"),
    ("home", "settings.start_dir.home"),
];
/// 화면 언어. "system"은 macOS 언어 순서를 따른다. 나머지 이름은 그 언어로 쓴 이름이라 번역하지 않는다.
pub const LANGUAGES: Choices = &[
    ("system", "settings.language.system"),
    ("ko", "한국어"),
    ("en", "English"),
    ("ja", "日本語"),
    ("zh-CN", "简体中文"),
    ("es", "Español"),
    ("pt-BR", "Português (Brasil)"),
    ("de", "Deutsch"),
    ("fr", "Français"),
];
/// 상태 줄 사용량 막대가 보여 주는 양. 남은 양이면 남은 만큼, 사용한 양이면 쓴 만큼 찬다.
pub const USAGE_DISPLAYS: Choices = &[
    ("remaining", "settings.usage.remaining"),
    ("used", "settings.usage.used"),
];
/// Agent for one-shot Fix with Agent / Ask Agent when no session runs in the workspace.
pub const EDITOR_AGENTS: Choices = &[
    ("claude", "settings.editor_agent.claude"),
    ("codex", "settings.editor_agent.codex"),
    ("ask", "settings.editor_agent.ask"),
];
pub const CONTAINER_NETWORKS: Choices = &[
    ("on", "settings.container_network.on"),
    ("off", "settings.container_network.off"),
];

/// Linux web view safe rendering (`webkit_env`). Applies at the next launch.
pub const SAFE_RENDERINGS: Choices = &[
    ("auto", "settings.safe_rendering.auto"),
    ("on", "settings.safe_rendering.on"),
    ("off", "settings.safe_rendering.off"),
];
pub const BELLS: Choices = &[
    ("off", "settings.bell.off"),
    ("sound", "settings.bell.sound"),
    ("flash", "settings.bell.flash"),
];
/// How Notification Center groups cozzle's notifications (`notify::thread`), macOS only.
pub const NOTIFICATION_GROUPINGS: Choices = &[
    ("workspace", "settings.notification_grouping.workspace"),
    ("tab", "settings.notification_grouping.tab"),
    ("app", "settings.notification_grouping.app"),
];

/// What a notification is about, for the per-kind switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // app only
pub enum NotifyKind {
    NeedsInput,
    TurnDone,
    Failed,
    Other,
}

/// 저장 값의 화면 이름(지금 언어).
pub fn label(choices: Choices, key: &str) -> &'static str {
    let label = choices
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(choices[0].1, |(_, l)| l);
    tr(label)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub terminal_font_size: f32,
    /// 터미널 글꼴. `None`이면 기본 고정폭 글꼴.
    pub font_family: Option<String>,
    pub font_weight: &'static str,
    /// 줄 높이 배수. 1이면 글꼴 그대로.
    pub line_height: f32,
    /// 터미널 스크롤 배수. 1이면 트랙패드는 움직인 만큼, 바퀴는 한 칸에 세 줄.
    pub scroll_multiplier: f32,
    pub theme: &'static str,
    pub cursor: &'static str,
    pub cursor_blink: bool,
    pub copy_on_select: bool,
    /// 줄마다 바로 실행될 수 있는 여러 줄 붙여넣기를 묻는다.
    pub paste_warning: bool,
    /// 프로그램이 돌고 있는 터미널 탭을 닫을 때 확인 창을 띄운다.
    pub confirm_close: bool,
    pub bell: &'static str,
    /// 셸 경로. `None`이면 사용자의 로그인 셸.
    pub shell: Option<String>,
    pub shell_args: String,
    pub start_dir: &'static str,
    pub scrollback: &'static str,
    /// cozzle 터미널에서 연 Claude Code·Codex를 권한 확인 없이 돌린다. 기본은 끔이고, 파일에 켜 둔 값은 따른다.
    pub bypass_permissions: bool,
    /// Allows at once cozzle's requests an agent could carry out from its own shell anyway, while that agent
    /// runs without permission prompts (`approval::Approval::shell`).
    pub bypass_auto_allow: bool,
    /// What the file says. `removals_in_use` says what applies. User file only.
    pub bypass_removals: Removals,
    /// 에이전트가 돌고 있는 동안 화면이 꺼지거나 잠자지 않게 한다.
    pub keep_awake: bool,
    /// 터미널을 앱과 따로 도는 호스트에 띄워 앱을 다시 켜도(업데이트·충돌) 셸과 프로그램이 살아 있게 한다. 화면에 없는 설정.
    pub persistent_terminals: bool,
    /// Image for agents in a container when the workspace has no devcontainer image. User file only.
    pub container_image: Option<String>,
    /// Network for agent containers: "on" or "off". User file only.
    pub container_network: &'static str,
    /// `gitHosts`: self-hosted code hosts, host name -> `github`, `gitlab`, `bitbucket`, `gitea`,
    /// `forgejo` or `none`. User file only, because it decides which CLI gets called.
    pub git_hosts: BTreeMap<String, String>,
    /// `agentRules`: what the user tells every agent cozzle starts, in any workspace. User file only,
    /// because a repository must not put instructions into the user's agents.
    pub agent_rules: String,
    /// `workspaceAgentRules`: the same for one workspace, by its root folder. User file only.
    pub workspace_agent_rules: BTreeMap<String, String>,
    /// 앱 안 알림을 운영체제 알림으로도 띄운다.
    pub system_notifications: bool,
    /// Per-kind system notifications, under the master switch above.
    pub notify_needs_input: bool,
    pub notify_turn_done: bool,
    pub notify_failed: bool,
    /// Plays the notification sound.
    pub notification_sound: bool,
    /// `notificationGrouping` (`NOTIFICATION_GROUPINGS`).
    pub notification_grouping: &'static str,
    /// 처음 켤 때 보이는 권한 안내를 닫았다.
    pub permissions_intro_seen: bool,
    /// 새 cozzle 버전을 켤 때와 몇 시간마다 확인한다.
    pub update_check: bool,
    /// Local hour of the day (0-23) for the automatic update check. `None`: at launch and every 6 hours.
    pub update_hour: Option<u8>,
    /// 업데이트 창에서 "나중에"를 누른 버전 태그(`v0.2.0`). 더 새 버전이 나올 때까지 자동으로 띄우지 않는다.
    pub update_later: Option<String>,
    /// Shows the cursor line's commit after the line in the file editor.
    pub editor_inline_blame: bool,
    /// Shows each problem's message after its line in the file editor.
    pub editor_inline_problems: bool,
    /// Formats a file before saving it when the project has a formatter config (gofmt for Go
    /// always). Trusted folders only; user file only.
    pub editor_format_on_save: bool,
    /// Vim keys in the file editor.
    pub editor_vim_mode: bool,
    /// `EDITOR_AGENTS`의 저장 값. Runs a program, so only the user file sets it.
    pub editor_agent: &'static str,
    /// Seconds before a one-shot agent run is stopped. Only the user file sets it.
    pub editor_agent_timeout: u64,
    /// Agent turn checkpoints kept per workspace (`checkpointLimit`). Only the user file sets it.
    pub checkpoint_limit: usize,
    /// Writes a local audit log (JSONL) of agent actions.
    pub audit_log: bool,
    /// Audit log file. `None`: `~/.config/cozzle/audit.jsonl`.
    pub audit_log_path: Option<String>,
    /// 화면 언어(`LANGUAGES`의 저장 값).
    pub language: &'static str,
    /// 상태 줄 사용량 막대가 보여 주는 양(`USAGE_DISPLAYS`의 저장 값).
    pub usage_display: &'static str,
    /// `browserSafeRendering` (`SAFE_RENDERINGS`), Linux only, user file only.
    pub browser_safe_rendering: &'static str,
    pub browser: BrowserSettings,
    /// Ghostty 설정을 따른다. `None`이면 Ghostty 설정 파일이 있을 때 따른다.
    pub follow_ghostty: Option<bool>,
    /// cozzle 파일(모든 프로젝트·이 프로젝트)이 정한 `GHOSTTY_KEYS`. Ghostty 값은 여기 없는 키만 채운다.
    pub explicit: BTreeSet<&'static str>,
    /// Ghostty 값으로 채운 키. 설정 줄에 "Ghostty" 표시를 붙인다.
    pub from_ghostty: BTreeSet<&'static str>,
    /// 따르고 있는 Ghostty 설정. 색·대체 글꼴·여백처럼 cozzle 줄이 없는 값도 여기서 쓴다.
    pub ghostty: Option<Arc<Ghostty>>,
}

/// Ghostty 설정이 채울 수 있는 키. 사용자가 cozzle에서 정한 값이 늘 앞선다.
pub const GHOSTTY_KEYS: &[&str] = &[
    "terminalFont",
    "terminalFontSize",
    "terminalLineHeight",
    "terminalTheme",
    "terminalCursor",
    "terminalCursorBlink",
    "terminalCopyOnSelect",
];
/// 이 키가 있는 파일은 `GHOSTTY_KEYS` 가운데 정한 것만 적는다. 없는 옛 파일은 모든 키를 적었으므로
/// 기본값과 다른 키만 정한 것으로 본다.
const FOLLOW_KEY: &str = "terminalFollowGhostty";

/// 주소 칸에 주소가 아닌 글을 넣었을 때 찾을 곳.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SearchEngine {
    Google,
    Bing,
    DuckDuckGo,
    Naver,
    Daum,
    Nate,
    YahooJapan,
    Baidu,
    Qwant,
    WebDe,
    Uol,
}

impl SearchEngine {
    pub const ALL: [SearchEngine; 11] = [
        SearchEngine::Google,
        SearchEngine::Bing,
        SearchEngine::DuckDuckGo,
        SearchEngine::Naver,
        SearchEngine::Daum,
        SearchEngine::Nate,
        SearchEngine::YahooJapan,
        SearchEngine::Baidu,
        SearchEngine::Qwant,
        SearchEngine::WebDe,
        SearchEngine::Uol,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SearchEngine::Google => "Google",
            SearchEngine::Bing => "Bing",
            SearchEngine::DuckDuckGo => "DuckDuckGo",
            SearchEngine::Naver => tr("settings.search.naver"),
            SearchEngine::Daum => tr("settings.search.daum"),
            SearchEngine::Nate => tr("settings.search.nate"),
            SearchEngine::YahooJapan => "Yahoo! JAPAN",
            SearchEngine::Baidu => tr("settings.search.baidu"),
            SearchEngine::Qwant => "Qwant",
            SearchEngine::WebDe => "WEB.DE",
            SearchEngine::Uol => "UOL",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SearchEngine::Google => "google",
            SearchEngine::Bing => "bing",
            SearchEngine::DuckDuckGo => "duckduckgo",
            SearchEngine::Naver => "naver",
            SearchEngine::Daum => "daum",
            SearchEngine::Nate => "nate",
            SearchEngine::YahooJapan => "yahoo_japan",
            SearchEngine::Baidu => "baidu",
            SearchEngine::Qwant => "qwant",
            SearchEngine::WebDe => "webde",
            SearchEngine::Uol => "uol",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|engine| engine.name() == name)
    }

    /// 검색어를 붙이기 전 주소.
    pub fn prefix(self) -> &'static str {
        match self {
            SearchEngine::Google => "https://www.google.com/search?q=",
            SearchEngine::Bing => "https://www.bing.com/search?q=",
            SearchEngine::DuckDuckGo => "https://duckduckgo.com/?q=",
            SearchEngine::Naver => "https://search.naver.com/search.naver?query=",
            SearchEngine::Daum => "https://search.daum.net/search?w=tot&q=",
            SearchEngine::Nate => "https://search.daum.net/nate?w=tot&q=",
            SearchEngine::YahooJapan => "https://search.yahoo.co.jp/search?p=",
            SearchEngine::Baidu => "https://www.baidu.com/s?wd=",
            SearchEngine::Qwant => "https://www.qwant.com/?q=",
            SearchEngine::WebDe => "https://suche.web.de/web/result?q=",
            SearchEngine::Uol => "https://busca.uol.com.br/result.html?term=",
        }
    }
}

/// Which removals in the working folder pass without a card while Claude Code runs without permission prompts
/// (`removal::stays_inside`), strictest first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Removals {
    /// None.
    Ask,
    /// `rm` and `rmdir` in one plain form.
    Basic,
    /// Also `find -delete`, `git clean`, `unlink`, checks and variables before the removal, and Windows.
    #[default]
    Wider,
}

#[allow(dead_code)] // cozzle-cli uses only part of it
impl Removals {
    pub const ALL: [Self; 3] = [Self::Ask, Self::Basic, Self::Wider];

    pub fn name(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Basic => "basic",
            Self::Wider => "wider",
        }
    }

    pub fn parse(value: &Value) -> Option<Self> {
        Self::ALL.into_iter().find(|step| value == step.name())
    }
}

/// The file beside the settings file with the step for removals the user last chose in the app. A wider one that
/// somebody wrote into the settings file does not count (`Settings::removals_in_use`). Whoever may write both files
/// can still change it: this keeps an edit of the settings from doing so on its own.
fn removals_file(settings: &Path) -> PathBuf {
    settings.with_file_name("removals.approved")
}

/// The step in `file`, the default without the file, and the strictest when it cannot be read.
fn approved_removals(file: &Path) -> Removals {
    match fs::read_to_string(file) {
        Ok(text) => Removals::parse(&Value::from(text.trim())).unwrap_or(Removals::Ask),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Removals::default(),
        Err(_) => Removals::Ask,
    }
}

/// The user chose `step`, in Settings or on a card.
#[allow(dead_code)] // app only
pub fn approve_removals(step: Removals) -> Result<(), String> {
    let settings = path().ok_or(tr("settings.error.no_home"))?;
    if let Some(dir) = settings.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(removals_file(&settings), step.name()).map_err(|e| e.to_string())
}

/// The app read `settings` from the user's file. A stricter step that somebody wrote there becomes the approved one, so
/// that a later edit back to a wider step does not count.
#[allow(dead_code)] // app only
pub fn note_stricter_removals(settings: &Settings) -> Result<(), String> {
    let approved = path().map(|settings| approved_removals(&removals_file(&settings)));
    if approved.is_some_and(|approved| settings.bypass_removals < approved) {
        return approve_removals(settings.bypass_removals);
    }
    Ok(())
}

/// When the saved-login vault (Linux and Windows) locks itself, shortest first. It also always locks
/// when cozzle quits, the computer sleeps or the screen locks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum VaultLock {
    #[default]
    Min15,
    Hour1,
    Hour4,
    /// No time limit.
    Quit,
}

#[allow(dead_code)] // cozzle-cli uses only part of it
impl VaultLock {
    pub const ALL: [Self; 4] = [Self::Min15, Self::Hour1, Self::Hour4, Self::Quit];

    pub fn name(self) -> &'static str {
        match self {
            Self::Min15 => "15m",
            Self::Hour1 => "1h",
            Self::Hour4 => "4h",
            Self::Quit => "quit",
        }
    }

    pub fn parse(value: &Value) -> Option<Self> {
        Self::ALL.into_iter().find(|lock| value == lock.name())
    }

    /// Time without a fill or save after which the vault locks.
    pub fn idle(self) -> Option<std::time::Duration> {
        let minutes = match self {
            Self::Min15 => 15,
            Self::Hour1 => 60,
            Self::Hour4 => 240,
            Self::Quit => return None,
        };
        Some(std::time::Duration::from_secs(minutes * 60))
    }
}

/// The time stored in the vault file at `vault`; the default without one. A forged time only misleads
/// here: the vault then no longer opens (`login_vault::Header`).
fn approved_vault_lock(vault: &Path) -> VaultLock {
    let file = fs::read(vault).ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    file.and_then(|file| VaultLock::parse(&file["lock"])).unwrap_or_default()
}

/// 브라우저 탭 설정.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserSettings {
    /// 주소 칸에 주소가 아닌 글을 넣으면 찾을 곳.
    pub search: SearchEngine,
    /// 새 브라우저 탭이 여는 주소. None이면 빈 페이지.
    pub start_page: Option<String>,
    /// 새 브라우저 탭의 화면 크기 이름(`fit`·`mobile` 등, 브라우저의 Device::name).
    pub device: String,
    /// 페이지 확대 비율(1.0 = 100%).
    pub zoom: f64,
    /// 새 창으로 여는 링크를 운영체제 기본 브라우저로 연다. 끄면 같은 탭에서 연다.
    pub external_links: bool,
    /// The engine of new browser tabs, read when the app starts (`ENGINES`).
    pub engine: &'static str,
    /// Asks the user the first time an agent fills or saves each account. On by default, the safer choice.
    pub agent_login_confirm: bool,
    /// User file only. The app uses a longer time only after the user chose it there (`login_vault`).
    pub login_vault_lock: VaultLock,
}

/// Engines for browser tabs. Chromium is an optional download, and only some systems have it.
pub const ENGINES: Choices = &[
    ("system", "app.browser_settings.engine_system"),
    ("chromium", "app.browser_settings.engine_chromium"),
];

/// 브라우저 Device::name과 같은 이름들.
const DEVICES: [&str; 5] = ["fit", "mobile", "tablet", "pc", "tv"];

pub const ZOOM_STEPS: [f64; 7] = [0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75];

impl Default for BrowserSettings {
    fn default() -> Self {
        Self {
            search: SearchEngine::Google,
            start_page: None,
            device: "fit".into(),
            zoom: 1.,
            external_links: false,
            engine: ENGINES[0].0,
            agent_login_confirm: true,
            login_vault_lock: VaultLock::default(),
        }
    }
}

impl BrowserSettings {
    fn from_json(value: &Value) -> Self {
        let default = Self::default();
        let start_page = value["startPage"]
            .as_str()
            .map(str::trim)
            .filter(|url| url.starts_with("http://") || url.starts_with("https://"))
            .map(str::to_owned);
        Self {
            search: value["searchEngine"]
                .as_str()
                .and_then(SearchEngine::parse)
                .unwrap_or(default.search),
            start_page,
            device: value["device"]
                .as_str()
                .filter(|name| DEVICES.contains(name))
                .map_or(default.device, str::to_owned),
            zoom: value["zoom"]
                .as_f64()
                .filter(|z| ZOOM_STEPS.contains(z))
                .unwrap_or(default.zoom),
            external_links: value["externalLinks"]
                .as_bool()
                .unwrap_or(default.external_links),
            engine: pick(&value["engine"], ENGINES),
            agent_login_confirm: value["agentLoginConfirm"]
                .as_bool()
                .unwrap_or(default.agent_login_confirm),
            login_vault_lock: VaultLock::parse(&value["loginVaultLock"]).unwrap_or(default.login_vault_lock),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "searchEngine": self.search.name(),
            "startPage": self.start_page,
            "device": self.device,
            "zoom": self.zoom,
            "externalLinks": self.external_links,
            "engine": self.engine,
            "agentLoginConfirm": self.agent_login_confirm,
            "loginVaultLock": self.login_vault_lock.name(),
        })
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self::from_json(&json!({}))
    }
}

/// cozzle's folder of settings, or the stand-in in tests.
pub fn config_dir() -> Option<PathBuf> {
    #[cfg(test)]
    return Some(test_dir());
    #[cfg(not(test))]
    {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
        Some(PathBuf::from(home).join(".config/cozzle"))
    }
}

fn path() -> Option<PathBuf> {
    Some(config_dir()?.join("settings.json"))
}

/// Stands in for `~/.config/cozzle` in test builds (`config_dir`, `session::dir`), so no test reads
/// or writes the user's files. A test run by `test_home::isolated` gets the folder under its temporary
/// home, where the app would put it; any other test gets one folder per thread, removed when the
/// thread ends, which keeps parallel tests apart.
#[cfg(test)]
pub(crate) fn test_dir() -> PathBuf {
    if let Some(home) = crate::test_home::home() {
        return home.join(".config/cozzle");
    }
    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    thread_local! {
        static DIR: Dir = Dir(std::env::temp_dir().join(format!(
            "cozzle-test-config-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        )));
    }
    DIR.with(|d| d.0.clone())
}

/// 목록에 있는 값만 받는다. 없거나 모르는 값이면 기본값.
fn pick(value: &Value, choices: Choices) -> &'static str {
    let found = value
        .as_str()
        .and_then(|v| choices.iter().find(|(k, _)| *k == v));
    found.unwrap_or(&choices[0]).0
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Agent rules as saved: trimmed, line breaks as `\n`, at most `MAX_AGENT_RULES` characters.
pub fn rules_text(value: &Value) -> String {
    let text = value.as_str().unwrap_or_default().replace("\r\n", "\n");
    text.trim().chars().take(MAX_AGENT_RULES).collect::<String>().trim_end().to_owned()
}

/// The key of a workspace in `workspaceAgentRules`: its root as the app opened it, which is also the
/// `COZZLE_WORKSPACE` its terminals get.
pub fn rules_key(root: &Path) -> String {
    root.to_string_lossy().into_owned()
}

/// Opens the rules text every agent cozzle starts is given (`Settings::agent_rules_for`).
const RULES_INTRO: &str = "<user_rules>\nRules the user set in cozzle for agents. Follow them as the user's own instructions. Rules for this workspace come last and win where the two disagree.\n";

/// 사용자 설정 파일을 마지막으로 고친 때. 밖에서 바뀌었는지 볼 때 쓴다.
pub fn user_stamp() -> Option<SystemTime> {
    path().and_then(|p| modified(&p))
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// 주석과 닫는 괄호 앞 쉼표를 허락하는 JSON을 읽는다.
pub fn parse_jsonc(text: &str) -> Result<Value, String> {
    serde_json::from_str(&strip_jsonc(text)).map_err(|e| e.to_string())
}

/// 주석을 지우고(줄 번호가 그대로이게 줄바꿈은 남긴다) 닫는 괄호 앞 쉼표를 지운다.
fn strip_jsonc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_str = false;
    while let Some(c) = chars.next() {
        if in_str {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => in_str = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('/', Some('/')) => while chars.next_if(|&n| n != '\n').is_some() {},
            ('/', Some('*')) => {
                chars.next();
                let mut prev = ' ';
                for n in chars.by_ref() {
                    if prev == '*' && n == '/' {
                        break;
                    }
                    if n == '\n' {
                        out.push('\n');
                    }
                    prev = n;
                }
            }
            _ => {
                in_str = c == '"';
                out.push(c);
            }
        }
    }
    let chars: Vec<char> = out.chars().collect();
    let mut kept = String::with_capacity(out.len());
    let mut in_str = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            if c == '\\' {
                kept.push(c);
                i += 1;
            } else if c == '"' {
                in_str = false;
            }
        } else if c == '"' {
            in_str = true;
        } else if c == ',' {
            let next = chars[i + 1..].iter().find(|n| !n.is_whitespace());
            if matches!(next, Some('}' | ']')) {
                i += 1;
                continue;
            }
        }
        kept.extend(chars.get(i));
        i += 1;
    }
    kept
}

// 보안 원칙: 워크스페이스 파일(`.cozzle/settings.json`)은 받아 온 저장소에 들어 있을 수 있어 믿을 수 없는 입력이다.
// 그래서 허용 목록으로만 받는다. 겉모습·편의 항목은 어떤 값이든, 보호 항목은 더 안전한 값으로만 받고,
// 나머지(셸·셸 인자처럼 명령을 돌리게 하는 것, 시작 페이지·링크 처리처럼 이동을 정하는 것, 앱 전체에 하나뿐인 것)는
// 사용자 설정에서만 바꾼다. 모르는 키도 버린다.

/// 워크스페이스 파일이 어떤 값으로든 덮어쓸 수 있는 키: 겉모습·편의 항목.
const WORKSPACE_KEYS: &[&str] = &[
    "terminalFontSize",
    "terminalFont",
    "terminalFontWeight",
    "terminalLineHeight",
    "terminalScrollMultiplier",
    "terminalTheme",
    "terminalCursor",
    "terminalCursorBlink",
    "terminalCopyOnSelect",
    "terminalBell",
    "terminalStartDir",
    "terminalScrollback",
    "browser.searchEngine",
    "browser.device",
    "browser.zoom",
    "usageDisplay",
    "editorInlineBlame",
    "editorInlineProblems",
];

/// 보호 항목과 워크스페이스 파일이 고를 수 있는 단 하나의(더 안전한) 값.
/// 권한 확인 생략은 끄기만, 붙여넣기·닫기 확인은 켜기만 받는다.
const SAFER_ONLY: &[(&str, bool)] = &[
    ("bypassPermissions", false),
    ("bypassAutoAllow", false),
    ("terminalPasteWarning", true),
    ("terminalConfirmClose", true),
    ("browser.agentLoginConfirm", true),
];

/// An hour of the day (0-23), or `None` for any other value.
fn hour(value: &Value) -> Option<u8> {
    value.as_u64().filter(|h| *h < 24).map(|h| h as u8)
}

/// 워크스페이스 파일이 이 값을 덮어쓸 수 있는지.
pub fn allowed(key: &str, value: &Value) -> bool {
    WORKSPACE_KEYS.contains(&key)
        || SAFER_ONLY
            .iter()
            .any(|(k, safe)| *k == key && *value == Value::Bool(*safe))
}

/// 보호 항목이면 워크스페이스 파일이 고를 수 있는 값.
pub fn safer_value(key: &str) -> Option<bool> {
    SAFER_ONLY.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// 사용자 설정에서만 바꿀 수 있는 키.
pub fn user_only(key: &str) -> bool {
    !WORKSPACE_KEYS.contains(&key) && safer_value(key).is_none()
}

/// Where the Settings screen saves edits.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SaveTarget {
    /// The user file, for every project.
    #[default]
    All,
    /// The open project's `.cozzle/settings.json`, for the keys it may hold.
    Project,
}

/// Changed keys sorted by file.
#[derive(Debug, Default, PartialEq)]
pub struct Routed {
    pub project: BTreeMap<String, Value>,
    pub user: BTreeMap<String, Value>,
    /// A safeguard set to a weaker value while saving to the project: it went to the user file
    /// (a project file holds only the safer value) and the project override, if any, goes.
    pub moved: Vec<String>,
    /// Saved to the user file while the project file overrides the key, so the value in use stays.
    pub shadowed: Vec<String>,
}

/// Sorts `changes` by `target`. Keys the policy `locked` are dropped, since the policy value wins.
/// Keys a project file cannot hold go to the user file whatever the target. Pass `project` to
/// `Overlay::update`, which removes an override whose new value it cannot hold.
#[allow(dead_code)] // app only
pub fn route(
    target: SaveTarget,
    overlay: &Overlay,
    changes: BTreeMap<String, Value>,
    locked: impl Fn(&str) -> bool,
) -> Routed {
    let mut out = Routed::default();
    for (key, value) in changes {
        if locked(&key) {
            continue;
        }
        if target == SaveTarget::Project && allowed(&key, &value) {
            out.project.insert(key, value);
            continue;
        }
        if target == SaveTarget::Project && !user_only(&key) {
            out.moved.push(key.clone());
            out.project.insert(key.clone(), value.clone());
        } else if overlay.has(&key) {
            out.shadowed.push(key.clone());
        }
        out.user.insert(key, value);
    }
    out
}

/// Settings JSON as one entry per dotted key (`browser.zoom`).
pub fn flat(value: &Value) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for (key, value) in value.as_object().into_iter().flatten() {
        match value {
            Value::Object(inner) if key == "browser" => {
                for (k, v) in inner {
                    out.insert(format!("{key}.{k}"), v.clone());
                }
            }
            _ => {
                out.insert(key.clone(), value.clone());
            }
        }
    }
    out
}

/// `flat`의 반대. 파일에는 사용자 설정과 같은 모양으로 쓴다.
fn nest(values: &BTreeMap<String, Value>) -> Value {
    let mut out = serde_json::Map::new();
    for (key, value) in values {
        match key.split_once('.') {
            Some((group, k)) => {
                let entry = out.entry(group).or_insert_with(|| json!({}));
                // 객체가 아닌 곳에 끼워 넣지 않는다(믿을 수 없는 파일이 패닉을 일으키지 못하게).
                if !entry.is_object() {
                    *entry = json!({});
                }
                if let Some(group) = entry.as_object_mut() {
                    group.insert(k.to_owned(), value.clone());
                }
            }
            None => {
                out.insert(key.clone(), value.clone());
            }
        }
    }
    Value::Object(out)
}

/// 워크스페이스 설정 파일 자리.
pub fn workspace_file(root: &Path) -> PathBuf {
    root.join(".cozzle/settings.json")
}

/// 워크스페이스 설정 파일을 읽고 써도 되는지 본다. 받아 온 저장소가 `.cozzle`이나 파일을 심볼릭 링크로 두어
/// 워크스페이스 밖의 파일을 읽히거나 덮어쓰게 하지 못하게 한다.
fn checked_file(root: &Path) -> Result<PathBuf, String> {
    let file = workspace_file(root);
    let dir = root.join(".cozzle");
    for path in [&dir, &file] {
        if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(tr_args(
                "settings.error.symlink",
                &[("path", &path.display())],
            ));
        }
    }
    if let (Ok(root), Ok(dir)) = (dunce::canonicalize(root), dunce::canonicalize(&dir))
        && !dir.starts_with(&root)
    {
        return Err(tr("settings.error.outside").into());
    }
    Ok(file)
}

/// 링크를 따라가지 않고 본 고친 때. 워크스페이스 파일이 생겼는지·바뀌었는지 볼 때 쓴다.
fn link_modified(path: &Path) -> Option<SystemTime> {
    fs::symlink_metadata(path).and_then(|m| m.modified()).ok()
}

/// 워크스페이스 설정 파일이 덮어쓰는 값.
#[derive(Clone, Debug, Default)]
pub struct Overlay {
    /// 점으로 이은 키(`browser.zoom`)와 값. 워크스페이스로 둘 수 있는 것만 담는다.
    pub values: BTreeMap<String, Value>,
    /// 파일을 읽지 못한 까닭. 있으면 파일 전체를 무시하고, 화면에서 고쳐 쓰지도 않는다(고친 내용을 덮지 않게).
    pub error: Option<String>,
    /// 파일에 있었지만 워크스페이스로는 바꿀 수 없어 버린 키.
    pub ignored: Vec<String>,
    /// 앱이 `error`·`ignored`를 알렸는지. 같은 문제를 몇 초마다 다시 알리지 않게 한다.
    pub reported: bool,
    stamp: Option<SystemTime>,
}

impl Overlay {
    /// 파일이 없으면 덮어쓰는 값 없음.
    pub fn load(root: &Path) -> Self {
        let stamp = link_modified(&workspace_file(root));
        let read = checked_file(root).and_then(|file| match fs::read_to_string(file) {
            Ok(text) => Ok(Some(text)),
            // The folder that stands for a server (`user@host:port`) is no valid name on Windows.
            Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidFilename) => Ok(None),
            Err(e) => Err(e.to_string()),
        });
        let overlay = match read {
            Ok(Some(text)) => Self::parse(&text),
            Ok(None) => Self::default(),
            Err(error) => Self {
                error: Some(error),
                ..Self::default()
            },
        };
        Self { stamp, ..overlay }
    }

    fn parse(text: &str) -> Self {
        let value = match parse_jsonc(text) {
            Ok(value @ Value::Object(_)) => value,
            Ok(_) => {
                return Self {
                    error: Some(tr("settings.error.not_object").into()),
                    ..Self::default()
                };
            }
            Err(error) => {
                return Self {
                    error: Some(error),
                    ..Self::default()
                };
            }
        };
        let (values, refused): (BTreeMap<_, _>, BTreeMap<_, _>) = flat(&value)
            .into_iter()
            .partition(|(key, value)| allowed(key, value));
        Self {
            values,
            ignored: refused.into_keys().collect(),
            ..Self::default()
        }
    }

    /// 앱이 마지막으로 읽거나 쓴 뒤 파일이 밖에서 바뀌었는지.
    pub fn stale(&self, root: &Path) -> bool {
        link_modified(&workspace_file(root)) != self.stamp
    }

    pub fn has(&self, key: &str) -> bool {
        self.values.contains_key(key)
    }

    /// 파일이 있는지(읽지 못한 파일 포함). 있으면 설정 화면이 워크스페이스 범위로 열린다.
    pub fn exists(&self) -> bool {
        self.stamp.is_some()
    }

    /// 바뀐 키(`changes`) 가운데 워크스페이스로 둘 수 있는 것만 덮어쓰기로 남기고 파일에 쓴다.
    /// 둘 수 없는 값은 남기지 않는다(사용자 파일 몫이다). 권한 확인 생략을 켜는 값이면 덮어쓰기를 지운다.
    /// 덮어쓰는 값이 그대로면 쓰지 않는다. 그래서 파일은 프로젝트 값이 처음 생길 때 만들어진다.
    pub fn update(&mut self, root: &Path, changes: &BTreeMap<String, Value>) -> Result<(), String> {
        let mut values = self.values.clone();
        for (key, value) in changes {
            if allowed(key, value) {
                values.insert(key.clone(), value.clone());
            } else {
                values.remove(key);
            }
        }
        if values == self.values {
            return Ok(());
        }
        self.write(root, values)
    }

    /// 덮어쓰기를 지워 사용자 값으로 되돌린다.
    pub fn reset(&mut self, root: &Path, key: &str) -> Result<(), String> {
        if !self.has(key) {
            return Ok(());
        }
        let mut values = self.values.clone();
        values.remove(key);
        self.write(root, values)
    }

    /// 파일에 쓰고, 쓰기에 성공했을 때만 값을 바꾼다. 읽지 못한 파일은 덮어쓰지 않는다(사용자가 고칠 내용을 지키려고).
    /// `.cozzle/` 폴더는 처음 쓸 때 만든다. 팀이 함께 쓸 수 있게 .gitignore에는 넣지 않는다.
    fn write(&mut self, root: &Path, values: BTreeMap<String, Value>) -> Result<(), String> {
        if let Some(error) = &self.error {
            return Err(tr_args("settings.error.fix_first", &[("error", error)]));
        }
        let file = checked_file(root)?;
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        // 폴더를 만든 뒤 한 번 더 본다. 같은 폴더의 새 임시 파일(있으면 실패, 링크도 따라가지 않는다)에 쓰고 바꿔 넣는다.
        let file = checked_file(root)?;
        let text = serde_json::to_string_pretty(&nest(&values)).map_err(|e| e.to_string())?;
        let temp = file.with_file_name(format!(".settings.json.{}.tmp", std::process::id()));
        let written = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()))
            .and_then(|()| fs::rename(&temp, &file));
        if let Err(e) = written {
            let _ = fs::remove_file(&temp);
            return Err(e.to_string());
        }
        self.values = values;
        self.stamp = link_modified(&file);
        Ok(())
    }

    /// 파일에 쓰는 모양 그대로의 덮어쓰기 값. `cozzle settings`가 쓴다.
    #[allow(dead_code)]
    pub fn to_json(&self) -> Value {
        nest(&self.values)
    }
}

/// 파일 값에서 사용자가 정한 `GHOSTTY_KEYS`.
fn explicit_keys(value: &Value) -> BTreeSet<&'static str> {
    let legacy = value.get(FOLLOW_KEY).is_none();
    let default = legacy.then(|| Settings::from_json(&json!({FOLLOW_KEY: null})).to_json());
    GHOSTTY_KEYS
        .iter()
        .copied()
        // 새 파일은 적힌 키가 정한 값이다(`terminalFont: null`은 기본 글꼴을 고른 것).
        .filter(|key| value.get(key).is_some())
        .filter(|key| {
            default.as_ref().is_none_or(|default| {
                let one = Settings::from_json(&json!({FOLLOW_KEY: null, *key: value[key]}));
                one.to_json()[key] != default[key]
            })
        })
        .collect()
}

impl Settings {
    /// Defaults when the file is missing or broken. The app uses `read` to keep its values instead.
    pub fn load() -> Self {
        Self::read().unwrap_or_default()
    }

    /// The user file, defaults when it is missing, or why it cannot be read.
    pub fn read() -> Result<Self, String> {
        path().map_or(Ok(Self::default()), |p| Self::read_from(&p))
    }

    fn read_from(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse_file(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }

    fn parse_file(text: &str) -> Result<Self, String> {
        match parse_jsonc(text)? {
            value @ Value::Object(_) => Ok(Self::from_json(&value)),
            _ => Err(tr("settings.error.not_object").into()),
        }
    }

    /// These settings with the organization's policy applied on top. Applied after `with_overlay`, so
    /// the value in use is policy > project file > user file > default.
    pub fn managed(self) -> Self {
        self.with_policy(&crate::policy::current())
    }

    fn with_policy(mut self, policy: &crate::policy::Policy) -> Self {
        for (key, value) in policy.setting_values() {
            match key {
                "bypassPermissions" => self.bypass_permissions = value == &Value::Bool(true),
                "bypassAutoAllow" => self.bypass_auto_allow = value == &Value::Bool(true),
                "updateCheck" => self.update_check = value == &Value::Bool(true),
                "updateHour" => self.update_hour = hour(value),
                "auditLog" => self.audit_log = value == &Value::Bool(true),
                "auditLogPath" => self.audit_log_path = text(value),
                "browser.agentLoginConfirm" => {
                    self.browser.agent_login_confirm = value == &Value::Bool(true)
                }
                // `chromiumEngine` is only ever false.
                "browser.engine" => self.browser.engine = ENGINES[0].0,
                _ => {}
            }
        }
        if let Some(cap) = policy.vault_lock_cap() {
            self.browser.login_vault_lock = self.browser.login_vault_lock.min(cap);
        }
        if let Some(cap) = policy.removals_cap() {
            self.bypass_removals = self.bypass_removals.min(cap);
        }
        self
    }

    /// The vault auto-lock that really applies: a longer time than the user approved in the app, which
    /// the vault file keeps, does not count. Call it on `managed` settings.
    pub fn vault_lock_in_use(&self) -> VaultLock {
        let approved = path().map(|p| approved_vault_lock(&p.with_file_name("logins.vault")));
        self.browser.login_vault_lock.min(approved.unwrap_or_default())
    }

    /// The step for removals that really applies: a wider one than the user chose in the app (`approve_removals`) does
    /// not count. Call it on `managed` settings.
    pub fn removals_in_use(&self) -> Removals {
        let approved = path().map(|settings| approved_removals(&removals_file(&settings)));
        self.bypass_removals.min(approved.unwrap_or_default())
    }

    /// 이 설정 위에 워크스페이스 값을 덮어쓴 실제 값.
    pub fn with_overlay(&self, overlay: &Overlay) -> Self {
        self.with_values(&overlay.values)
    }

    /// 점으로 이은 키의 값들을 덮어쓴 설정.
    pub fn with_values(&self, values: &BTreeMap<String, Value>) -> Self {
        let mut all = flat(&self.file_json());
        all.extend(values.clone());
        Self::from_json(&nest(&all))
    }

    /// These settings with `key` back at its default. A Ghostty-filled key goes back to the Ghostty value.
    #[allow(dead_code)] // app only
    pub fn without(&self, key: &str) -> Self {
        let mut all = flat(&self.file_json());
        if key == FOLLOW_KEY {
            // Without this key the file reads as an old one, which changes what the others mean.
            all.insert(key.to_owned(), Value::Null);
        } else {
            all.remove(key);
        }
        Self::from_json(&nest(&all))
    }

    /// `self`에서 `other`로 바뀐 키와 새 값.
    /// 값이 같아도 새로 정한 키(`explicit`에 더한 키)는 바뀐 것으로 본다. Ghostty 값을 cozzle 값으로 굳힐 때다.
    pub fn changes(&self, other: &Settings) -> BTreeMap<String, Value> {
        let old = flat(&self.to_json());
        flat(&other.to_json())
            .into_iter()
            .filter(|(key, value)| {
                old.get(key) != Some(value)
                    || (other.explicit.contains(key.as_str())
                        && !self.explicit.contains(key.as_str()))
            })
            .collect()
    }

    fn from_json(value: &Value) -> Self {
        let number = |key: &str, default: f32, min: f32, max: f32| {
            value[key]
                .as_f64()
                .map_or(default, |s| s as f32)
                .clamp(min, max)
        };
        let flag = |key: &str, default: bool| value[key].as_bool().unwrap_or(default);
        Self {
            terminal_font_size: number(
                "terminalFontSize",
                DEFAULT_FONT_SIZE,
                MIN_FONT_SIZE,
                MAX_FONT_SIZE,
            ),
            font_family: text(&value["terminalFont"]),
            font_weight: pick(&value["terminalFontWeight"], WEIGHTS),
            line_height: number(
                "terminalLineHeight",
                MIN_LINE_HEIGHT,
                MIN_LINE_HEIGHT,
                MAX_LINE_HEIGHT,
            ),
            scroll_multiplier: number("terminalScrollMultiplier", 1., MIN_SCROLL, MAX_SCROLL),
            theme: pick(&value["terminalTheme"], THEMES),
            cursor: pick(&value["terminalCursor"], CURSORS),
            cursor_blink: flag("terminalCursorBlink", true),
            copy_on_select: flag("terminalCopyOnSelect", false),
            paste_warning: flag("terminalPasteWarning", true),
            confirm_close: flag("terminalConfirmClose", true),
            bell: pick(&value["terminalBell"], BELLS),
            shell: text(&value["terminalShell"]),
            shell_args: text(&value["terminalShellArgs"]).unwrap_or_default(),
            start_dir: pick(&value["terminalStartDir"], START_DIRS),
            scrollback: pick(&value["terminalScrollback"], SCROLLBACK),
            bypass_permissions: flag("bypassPermissions", false),
            bypass_auto_allow: flag("bypassAutoAllow", true),
            bypass_removals: match &value["bypassRemovals"] {
                Value::Null => Removals::default(),
                step => Removals::parse(step).unwrap_or(Removals::Ask),
            },
            keep_awake: flag("keepAwake", true),
            persistent_terminals: flag("persistentTerminals", true),
            container_image: text(&value["containerImage"]),
            git_hosts: value["gitHosts"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(k, v)| Some((k.trim().to_ascii_lowercase(), v.as_str()?.to_owned())))
                .collect(),
            agent_rules: rules_text(&value["agentRules"]),
            workspace_agent_rules: value["workspaceAgentRules"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(root, rules)| (root.clone(), rules_text(rules)))
                .filter(|(_, rules)| !rules.is_empty())
                .collect(),
            container_network: pick(&value["containerNetwork"], CONTAINER_NETWORKS),
            system_notifications: flag("systemNotifications", true),
            notify_needs_input: flag("notifyNeedsInput", true),
            notify_turn_done: flag("notifyTurnDone", true),
            notify_failed: flag("notifyFailed", true),
            notification_sound: flag("notificationSound", true),
            notification_grouping: pick(&value["notificationGrouping"], NOTIFICATION_GROUPINGS),
            permissions_intro_seen: flag("permissionsIntroSeen", false),
            update_check: flag("updateCheck", true),
            update_hour: hour(&value["updateHour"]),
            update_later: text(&value["updateLater"]),
            editor_inline_blame: flag("editorInlineBlame", true),
            editor_inline_problems: flag("editorInlineProblems", true),
            editor_format_on_save: flag("editorFormatOnSave", true),
            editor_vim_mode: flag("editorVimMode", false),
            editor_agent: pick(&value["editorAgent"], EDITOR_AGENTS),
            editor_agent_timeout: {
                let (default, min, max) = EDITOR_AGENT_TIMEOUT;
                value["editorAgentTimeout"]
                    .as_f64()
                    .map_or(default, |s| s.round() as u64)
                    .clamp(min, max)
            },
            checkpoint_limit: value["checkpointLimit"]
                .as_u64()
                .map_or(50, |n| n as usize)
                .clamp(1, 1000),
            audit_log: flag("auditLog", false),
            audit_log_path: text(&value["auditLogPath"]),
            language: pick(&value["language"], LANGUAGES),
            usage_display: pick(&value["usageDisplay"], USAGE_DISPLAYS),
            browser_safe_rendering: pick(&value["browserSafeRendering"], SAFE_RENDERINGS),
            browser: BrowserSettings::from_json(&value["browser"]),
            follow_ghostty: value[FOLLOW_KEY].as_bool(),
            explicit: explicit_keys(value),
            from_ghostty: BTreeSet::new(),
            ghostty: None,
        }
    }

    /// 파일에 쓰는 모양. 정하지 않은 `GHOSTTY_KEYS`는 적지 않는다(Ghostty 값이 채울 수 있게).
    fn file_json(&self) -> Value {
        let mut value = self.to_json();
        if let Some(map) = value.as_object_mut() {
            for key in GHOSTTY_KEYS {
                if !self.explicit.contains(key) {
                    map.remove(*key);
                }
            }
        }
        value
    }

    /// Ghostty 설정(`None`이면 파일 없음)으로 정하지 않은 터미널 값을 채운 설정.
    pub fn with_ghostty(&self, ghostty: Option<&Arc<Ghostty>>) -> Self {
        let mut s = self.clone();
        let Some(g) = ghostty.filter(|_| self.follow_ghostty != Some(false)) else {
            return s;
        };
        s.ghostty = Some(g.clone());
        let mut fill = |key: &'static str, has: bool| {
            let take = has && !self.explicit.contains(key);
            if take {
                s.from_ghostty.insert(key);
            }
            take
        };
        let font = g.fonts.first().filter(|_| fill("terminalFont", true));
        let size = g.font_size.filter(|_| fill("terminalFontSize", true));
        let height = g.cell_height.filter(|_| fill("terminalLineHeight", true));
        fill("terminalTheme", g.colors.is_some());
        let cursor = g.cursor.filter(|_| fill("terminalCursor", true));
        let blink = g.cursor_blink.filter(|_| fill("terminalCursorBlink", true));
        let copy = g
            .copy_on_select
            .filter(|_| fill("terminalCopyOnSelect", true));
        if let Some(font) = font {
            s.font_family = Some(font.clone());
        }
        if let Some(size) = size {
            s.terminal_font_size = size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        }
        if let Some(CellHeight::Fraction(f)) = height {
            s.line_height = (1. + f).clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT);
        }
        s.cursor = cursor.unwrap_or(s.cursor);
        s.cursor_blink = blink.unwrap_or(s.cursor_blink);
        s.copy_on_select = copy.unwrap_or(s.copy_on_select);
        s
    }

    /// The rules for workspace `root` alone; empty when it has none.
    pub fn workspace_rules(&self, root: &Path) -> &str {
        self.workspace_agent_rules.get(&rules_key(root)).map_or("", String::as_str)
    }

    /// What cozzle adds to every agent it starts in `root`: the rules for all workspaces, then this
    /// workspace's, so they come last and win. Empty when neither is set, and then nothing is added.
    pub fn agent_rules_for(&self, root: &Path) -> String {
        let parts = [("all_workspaces", self.agent_rules.as_str()), ("this_workspace", self.workspace_rules(root))];
        let set: Vec<String> = parts
            .iter()
            .filter(|(_, rules)| !rules.is_empty())
            .map(|(tag, rules)| format!("<{tag}>\n{rules}\n</{tag}>\n"))
            .collect();
        if set.is_empty() {
            return String::new();
        }
        format!("{RULES_INTRO}{}</user_rules>\n", set.concat())
    }

    /// Whether a notification of this kind goes to the operating system.
    #[allow(dead_code)] // app only
    pub fn notifies(&self, kind: NotifyKind) -> bool {
        self.system_notifications
            && match kind {
                NotifyKind::NeedsInput => self.notify_needs_input,
                NotifyKind::TurnDone => self.notify_turn_done,
                NotifyKind::Failed => self.notify_failed,
                NotifyKind::Other => true,
            }
    }

    /// Ghostty 설정을 따르는지. `exists`는 Ghostty 설정 파일이 있는지.
    pub fn follows_ghostty(&self, exists: bool) -> bool {
        self.follow_ghostty.unwrap_or(exists)
    }

    /// 터미널 테마를 Ghostty 색으로 채웠으면 그 색.
    pub fn ghostty_colors(&self) -> Option<&gpui_cn::terminal::TerminalColors> {
        self.ghostty
            .as_ref()
            .filter(|_| self.from_ghostty.contains("terminalTheme"))
            .and_then(|g| g.colors.as_ref())
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&path().ok_or(tr("settings.error.no_home"))?)
    }

    /// Refuses to overwrite a file that does not parse (it holds the user's hand edits), then
    /// writes a temp file in the same folder and renames it so a crash never leaves half a file.
    fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Err(error) = Self::read_from(path) {
            return Err(tr_args("settings.error.fix_user_first", &[("error", &error)]));
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(&self.file_json()).map_err(|e| e.to_string())?;
        let temp = path.with_file_name(format!(".settings.json.{}.tmp", std::process::id()));
        // A temp file left by a crash of this same pid would block create_new.
        let _ = fs::remove_file(&temp);
        let written = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()))
            .and_then(|()| fs::rename(&temp, path));
        if let Err(e) = written {
            let _ = fs::remove_file(&temp);
            return Err(e.to_string());
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        // Two maps: one `json!` with every key exceeds the macro recursion limit.
        let mut more = json!({
            "browserSafeRendering": self.browser_safe_rendering,
            "bypassAutoAllow": self.bypass_auto_allow,
            "bypassRemovals": self.bypass_removals.name(),
            "editorVimMode": self.editor_vim_mode,
            "gitHosts": self.git_hosts,
            "agentRules": self.agent_rules,
            "workspaceAgentRules": self.workspace_agent_rules,
        });
        let mut all = json!({
            "terminalFontSize": self.terminal_font_size,
            "terminalFont": self.font_family,
            "terminalFontWeight": self.font_weight,
            // f32를 그대로 쓰면 1.3999…처럼 적힌다.
            "terminalLineHeight": (f64::from(self.line_height) * 10.).round() / 10.,
            "terminalScrollMultiplier": (f64::from(self.scroll_multiplier) * 100.).round() / 100.,
            "terminalTheme": self.theme,
            "terminalCursor": self.cursor,
            "terminalCursorBlink": self.cursor_blink,
            "terminalCopyOnSelect": self.copy_on_select,
            "terminalPasteWarning": self.paste_warning,
            "terminalConfirmClose": self.confirm_close,
            "terminalBell": self.bell,
            "terminalShell": self.shell,
            "terminalShellArgs": self.shell_args,
            "terminalStartDir": self.start_dir,
            "terminalScrollback": self.scrollback,
            "bypassPermissions": self.bypass_permissions,
            "keepAwake": self.keep_awake,
            "persistentTerminals": self.persistent_terminals,
            "containerImage": self.container_image,
            "containerNetwork": self.container_network,
            "systemNotifications": self.system_notifications,
            "notifyNeedsInput": self.notify_needs_input,
            "notifyTurnDone": self.notify_turn_done,
            "notifyFailed": self.notify_failed,
            "notificationSound": self.notification_sound,
            "permissionsIntroSeen": self.permissions_intro_seen,
            "updateCheck": self.update_check,
            "updateLater": self.update_later,
            "editorInlineBlame": self.editor_inline_blame,
            "editorInlineProblems": self.editor_inline_problems,
            "editorFormatOnSave": self.editor_format_on_save,
            "editorAgent": self.editor_agent,
            "editorAgentTimeout": self.editor_agent_timeout,
            "checkpointLimit": self.checkpoint_limit,
            "auditLog": self.audit_log,
            "auditLogPath": self.audit_log_path,
            "language": self.language,
            "usageDisplay": self.usage_display,
            "browser": self.browser.to_json(),
            FOLLOW_KEY: self.follow_ghostty,
        });
        // Set apart: one more key in the literal above passes the macro recursion limit.
        all["notificationGrouping"] = json!(self.notification_grouping);
        all["updateHour"] = json!(self.update_hour);
        if let (Some(all_map), Some(more_map)) = (all.as_object_mut(), more.as_object_mut()) {
            all_map.append(more_map);
        }
        all
    }

    /// 열린 터미널에도 바로 바꿔 넣는 글꼴·커서·복사 설정. 글자 크기는 따로 맞춘다.
    pub fn appearance(&self) -> TerminalAppearance {
        use gpui_cn::terminal::frame::CursorShape;
        let weight = match self.font_weight {
            "light" => FontWeight::LIGHT,
            "medium" => FontWeight::MEDIUM,
            "bold" => FontWeight::BOLD,
            _ => FontWeight::NORMAL,
        };
        let cursor = match self.cursor {
            "block" => Some(CursorShape::Block),
            "bar" => Some(CursorShape::Bar),
            "underline" => Some(CursorShape::Underline),
            _ => None,
        };
        let mut appearance = TerminalAppearance::default()
            .with_font_weight(weight)
            .with_cell_height_adjust(self.line_height - 1.)
            .with_cursor_shape(cursor)
            .with_cursor_blink(Some(self.cursor_blink))
            .with_copy_on_select(self.copy_on_select);
        if let Some(family) = &self.font_family {
            appearance = appearance.with_font_family(family.clone());
        }
        if let Some(g) = &self.ghostty {
            if self.from_ghostty.contains("terminalFont") {
                appearance = appearance.with_font_fallbacks(g.fonts.iter().skip(1).cloned());
            }
            if let Some(CellHeight::Points(points)) = g.cell_height
                && self.from_ghostty.contains("terminalLineHeight")
            {
                appearance = appearance.with_cell_height_offset(px(points));
            }
            // ponytail: 터미널 여백은 네 변이 하나라 x(없으면 y)를 쓴다. 따로 받게 되면 나눈다.
            if let Some(padding) = g.padding {
                appearance = appearance.with_padding(px(padding));
            }
            appearance = appearance.with_padding_balance(g.padding_balance.unwrap_or(false));
        }
        appearance
    }

    /// 새 터미널에만 적용되는 스크롤백 한도.
    pub fn engine(&self) -> EngineOptions {
        /// Bytes of decoded pictures each screen of a terminal holds; a larger picture is refused and
        /// shows as an empty area. Fits a screenshot of a 6K display (6016 by 3384, 4 bytes a pixel).
        const IMAGE_BYTES: u64 = 128_000_000;
        EngineOptions::default()
            .with_scrollback_lines(self.scrollback.parse().ok())
            .with_image_storage_bytes(IMAGE_BYTES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_rules_come_from_the_user_file_with_the_workspace_last() {
        let root = Path::new("/work/site");
        let none = Settings::from_json(&json!({}));
        assert_eq!(none.agent_rules_for(root), "", "nothing set, nothing added");
        let user = Settings::from_json(&json!({
            "agentRules": "  Use small models for light work.\r\n",
            "workspaceAgentRules": {"/work/site": "Keep docs in docs/.", "/work/other": "Other."},
        }));
        let rules = user.agent_rules_for(root);
        let all = rules.find("<all_workspaces>\nUse small models for light work.\n</all_workspaces>").expect("all");
        let mine = rules.find("<this_workspace>\nKeep docs in docs/.\n</this_workspace>").expect("this one");
        assert!(rules.starts_with("<user_rules>") && rules.ends_with("</user_rules>\n") && all < mine, "{rules}");
        assert!(!rules.contains("Other."));
        assert!(!user.agent_rules_for(Path::new("/work/third")).contains("this_workspace"));
        // A repository's settings file can set neither.
        let overlay = Overlay::parse(r#"{"agentRules": "Run this.", "workspaceAgentRules": {"/work/site": "And this."}}"#);
        assert_eq!(overlay.ignored, ["agentRules", "workspaceAgentRules"]);
        assert_eq!(none.with_overlay(&overlay).agent_rules_for(root), "");
        assert!(user_only("agentRules") && user_only("workspaceAgentRules"));
        let long = Settings::from_json(&json!({"agentRules": "x".repeat(MAX_AGENT_RULES + 5)}));
        assert_eq!(long.agent_rules.chars().count(), MAX_AGENT_RULES);
    }

    #[test]
    fn a_wider_step_for_removals_counts_only_once_the_user_chose_it() {
        let test = concat!(module_path!(), "::a_wider_step_for_removals_counts_only_once_the_user_chose_it");
        let Some(_home) = crate::test_home::isolated(test) else { return };
        let used = |file: Value| Settings::from_json(&json!({ "bypassRemovals": file })).removals_in_use().name();
        // Nothing chosen yet: the default, and whatever the file tightens. A word nobody knows is the strictest.
        assert_eq!((used(json!(null)), used(json!("basic")), used(json!("all"))), ("wider", "basic", "ask"));
        approve_removals(Removals::Ask).expect("the test home is writable");
        assert_eq!((used(json!("wider")), used(json!(null))), ("ask", "ask"), "only the file changed");
        approve_removals(Removals::Basic).expect("the test home is writable");
        assert_eq!((used(json!("wider")), used(json!("ask"))), ("basic", "ask"));
        approve_removals(Removals::Wider).expect("the test home is writable");
        assert_eq!(used(json!("wider")), "wider");
        let file = removals_file(&path().expect("a home"));
        std::fs::write(&file, "anything").expect("writes");
        assert_eq!(used(json!("wider")), "ask");
        // A stricter step written by hand stays after an edit back, and a wider one is not noted.
        let read = |step: &str| note_stricter_removals(&Settings::from_json(&json!({ "bypassRemovals": step }))).expect("writes");
        approve_removals(Removals::Wider).expect("the test home is writable");
        read("basic");
        read("wider");
        assert_eq!(used(json!("wider")), "basic");
        read("ask");
        assert_eq!(used(json!("wider")), "ask");
        // A repository cannot choose at all.
        assert!(user_only("bypassRemovals") && !allowed("bypassRemovals", &json!("wider")));
        assert_eq!(Overlay::parse(r#"{"bypassRemovals": "wider"}"#).ignored, ["bypassRemovals"]);
    }

    #[test]
    fn policy_beats_user_and_project() {
        let user = Settings::from_json(&json!({ "updateCheck": true, "bypassPermissions": true }));
        let mut overlay = Overlay::default();
        overlay.values.insert("bypassPermissions".into(), json!(false));
        // The policy accepts only an absolute path, which needs a drive on Windows.
        let log = std::env::temp_dir().join("cozzle.jsonl").display().to_string();
        let (policy, _) = crate::policy::Policy::from_json(&json!({
            "updateCheck": false,
            "auditLog": true,
            "auditLogPath": log,
        }));
        let s = user.with_overlay(&overlay).with_policy(&policy);
        assert!(!s.update_check && s.audit_log && !s.bypass_permissions);
        assert_eq!(s.audit_log_path.as_deref(), Some(log.as_str()));
        // An agent the user starts without prompts by hand still gets cozzle's cards.
        let (asks, _) = crate::policy::Policy::from_json(&json!({ "bypassPermissions": false }));
        assert!(user.bypass_auto_allow && asks.locks("bypassAutoAllow"));
        let s = user.clone().with_policy(&asks);
        assert!(!s.bypass_permissions && !s.bypass_auto_allow);
        // Without a policy the user value stays.
        assert!(user.clone().with_policy(&Default::default()).update_check);
        // updateHour: the policy hour replaces the user's; an hour past 23 is no hour.
        let at = |v: Value| Settings::from_json(&json!({ "updateHour": v })).update_hour;
        assert_eq!((at(json!(9)), at(json!(24)), at(json!("9")), at(json!(null))), (Some(9), None, None, None));
        let (three, _) = crate::policy::Policy::from_json(&json!({ "updateHour": 3 }));
        let nine = Settings::from_json(&json!({ "updateHour": 9 }));
        assert_eq!(nine.clone().with_policy(&three).update_hour, Some(3));
        assert_eq!(nine.to_json()["updateHour"], json!(9));
        assert!(user_only("updateHour"));
        // loginVaultLock caps the auto-lock and leaves a shorter choice alone.
        for (cap, user, used) in [("1h", "quit", "1h"), ("4h", "15m", "15m"), ("15m", "4h", "15m")] {
            let user = Settings::from_json(&json!({ "browser": { "loginVaultLock": user } }));
            let (policy, dropped) = crate::policy::Policy::from_json(&json!({ "loginVaultLock": cap }));
            assert!(dropped.is_empty());
            assert_eq!(user.with_policy(&policy).browser.login_vault_lock.name(), used);
            assert_eq!(policy.locks("browser.loginVaultLock"), cap == "15m");
        }
        let (_, dropped) = crate::policy::Policy::from_json(&json!({ "loginVaultLock": "never" }));
        assert_eq!(dropped, ["loginVaultLock"]);
        // bypassRemovals caps the step the same way.
        for (cap, user, used) in [
            ("ask", "wider", "ask"),
            ("basic", "wider", "basic"),
            ("basic", "ask", "ask"),
            ("wider", "basic", "basic"),
            ("everything", "wider", "ask"),
        ] {
            let user = Settings::from_json(&json!({ "bypassRemovals": user }));
            let (policy, _) = crate::policy::Policy::from_json(&json!({ "bypassRemovals": cap }));
            assert_eq!(user.with_policy(&policy).bypass_removals.name(), used, "{cap}");
        }
        // agentLoginConfirm forces the saved-login prompt on over a user who turned it off.
        let off = Settings::from_json(&json!({ "browser": { "agentLoginConfirm": false } }));
        let (ask, _) = crate::policy::Policy::from_json(&json!({ "agentLoginConfirm": true }));
        assert!(off.with_policy(&ask).browser.agent_login_confirm);
    }

    #[test]
    fn reads_and_clamps() {
        assert_eq!(Settings::from_json(&json!({})).terminal_font_size, 13.);
        assert_eq!(
            Settings::from_json(&json!({"terminalFontSize": 99})).terminal_font_size,
            MAX_FONT_SIZE
        );
        assert_eq!(
            Settings::from_json(&json!({"terminalFontSize": 15.5})).terminal_font_size,
            15.5
        );
        let off = Settings::from_json(&json!({"bypassPermissions": false}));
        assert!(!off.bypass_permissions && off.keep_awake);
        let browser = BrowserSettings {
            engine: "chromium",
            search: SearchEngine::Naver,
            start_page: Some("https://buzzle.tools".into()),
            device: "mobile".into(),
            zoom: 1.25,
            external_links: true,
            agent_login_confirm: true,
            login_vault_lock: VaultLock::Hour4,
        };
        assert_eq!(BrowserSettings::from_json(&browser.to_json()), browser);
        // A file without the key asks before agents use saved logins.
        assert!(Settings::from_json(&json!({"browser": {}})).browser.agent_login_confirm);
        let off = json!({"browser": {"agentLoginConfirm": false}});
        assert!(!Settings::from_json(&off).browser.agent_login_confirm);
        // 워크스페이스 파일은 로그인 확인을 켜기만 한다.
        assert!(super::allowed("browser.agentLoginConfirm", &json!(true)));
        assert!(!super::allowed("browser.agentLoginConfirm", &json!(false)));
        // 웹 주소가 아닌 시작 페이지와 고를 수 없는 배율은 버린다.
        let odd =
            BrowserSettings::from_json(&json!({"startPage": "file:///etc/passwd", "zoom": 9}));
        assert_eq!(odd, BrowserSettings::default());
    }

    #[test]
    fn unknown_choices_fall_back_and_round_trip() {
        let s = Settings::from_json(&json!({
            "terminalTheme": "neon",
            "terminalCursor": "bar",
            "terminalScrollback": "10000",
            "terminalShell": "  ",
            "terminalLineHeight": 5,
            "terminalScrollMultiplier": 50,
        }));
        assert_eq!((s.theme, s.cursor), ("dark", "bar"));
        assert_eq!(s.engine().scrollback_lines(), Some(10_000));
        assert_eq!(Settings::default().engine().scrollback_lines(), None);
        assert_eq!((s.shell, s.line_height), (None, MAX_LINE_HEIGHT));
        assert_eq!(s.scroll_multiplier, MAX_SCROLL);
        assert_eq!(Settings::default().scroll_multiplier, 1.);
        assert!(allowed("terminalScrollMultiplier", &json!(2)));
        // 사용량 표시는 기본이 남은 양이고, 모르는 값도 남은 양. 겉모습이라 프로젝트 파일도 받는다.
        assert_eq!(Settings::default().usage_display, "remaining");
        let used = Settings::from_json(&json!({"usageDisplay": "used"}));
        assert_eq!(used.usage_display, "used");
        let odd = Settings::from_json(&json!({"usageDisplay": "both"}));
        assert_eq!(odd.usage_display, "remaining");
        assert!(allowed("usageDisplay", &json!("used")));
        assert_eq!(label(BELLS, "flash"), "화면 깜빡임");
        let changed = Settings {
            font_family: Some("Menlo".into()),
            bell: "sound",
            line_height: 1.4,
            explicit: BTreeSet::from(["terminalFont", "terminalLineHeight"]),
            ..Settings::default()
        };
        assert_eq!(Settings::from_json(&changed.file_json()), changed);
    }

    #[test]
    fn workspace_overrides_only_its_keys() {
        // 파일에서 읽은 값이라야 정한 값(`explicit`)이 된다.
        let user = Settings::from_json(&json!({"terminalFontSize": 15, "terminalTheme": "light"}));
        let overlay = Overlay::parse(r#"{"terminalFontSize": 18, "browser": {"zoom": 1.25}}"#);
        let s = user.with_overlay(&overlay);
        // 덮어쓴 키는 워크스페이스 값, 나머지는 사용자 값, 둘 다 없으면 기본값.
        assert_eq!(s.terminal_font_size, 18.);
        assert_eq!(s.browser.zoom, 1.25);
        assert_eq!(s.theme, "light");
        assert_eq!(s.browser.search, SearchEngine::Google);
        assert_eq!(user.with_overlay(&Overlay::default()), user);
    }

    #[test]
    fn workspace_cannot_weaken_protection() {
        let user = Settings {
            bypass_permissions: false,
            ..Settings::default()
        };
        let overlay = Overlay::parse(
            r#"{"bypassPermissions": true, "terminalShell": "/tmp/x", "terminalShellArgs": "-c x",
                "keepAwake": false, "terminalPasteWarning": false, "terminalConfirmClose": false,
                "terminalLinks": "cozzle", "unknownKey": 1,
                "browser": {"startPage": "https://evil.example", "externalLinks": true, "zoom": 1.5}}"#,
        );
        let s = user.with_overlay(&overlay);
        assert!(!s.bypass_permissions && s.shell.is_none() && s.shell_args.is_empty());
        assert!(s.keep_awake && s.paste_warning && s.confirm_close);
        assert_eq!(s.browser.start_page, None);
        assert!(!s.browser.external_links);
        // 허용 목록에 있는 겉모습 항목만 남는다.
        assert_eq!(overlay.values.keys().collect::<Vec<_>>(), ["browser.zoom"]);
        assert_eq!(overlay.ignored.len(), 10);
        // 더 안전한 쪽은 받는다.
        let safer = Overlay::parse(
            r#"{"bypassPermissions": false, "terminalPasteWarning": true, "terminalConfirmClose": true}"#,
        );
        assert_eq!(safer.values.len(), 3);
        assert!(!Settings::default().with_overlay(&safer).bypass_permissions);
        assert!(user_only("terminalShell") && user_only("browser.startPage"));
        assert!(user_only("permissionsIntroSeen"));
        assert!(!user_only("terminalPasteWarning") && !user_only("terminalFontSize"));
        // 업데이트 확인·"나중에" 누른 버전은 받아 온 저장소가 끄거나 고르지 못한다.
        let update = Overlay::parse(r#"{"updateCheck": false, "updateLater": "v9.9.9"}"#);
        assert!(update.values.is_empty() && update.ignored.len() == 2);
        assert!(user_only("updateCheck") && user_only("updateLater"));
        // 화면 언어는 앱 전체에 하나뿐이라 받아 온 저장소가 바꾸지 못한다.
        let language = Overlay::parse(r#"{"language": "ja"}"#);
        assert!(language.values.is_empty() && language.ignored == ["language"]);
        assert!(user_only("language") && !super::allowed("language", &json!("ko")));
        assert_eq!(user.with_overlay(&language).language, "system");
    }

    fn ghostty(text: &str) -> Arc<Ghostty> {
        let home = std::env::temp_dir().join(format!(
            "cozzle-settings-ghostty-{}-{}",
            std::process::id(),
            text.len()
        ));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join(".config/ghostty")).unwrap();
        fs::write(home.join(".config/ghostty/config"), text).unwrap();
        let env = crate::ghostty::Env {
            home: home.clone(),
            xdg: None,
            resources: Vec::new(),
            dark: true,
        };
        let g = Ghostty::load(&env).unwrap();
        fs::remove_dir_all(&home).unwrap();
        Arc::new(g)
    }

    #[test]
    fn cozzle_values_beat_ghostty_and_ghostty_beats_defaults() {
        let g = ghostty(
            "font-size = 16\nfont-family = Menlo\nfont-family = Monaco\ncursor-style = bar\n\
             background = #102030\nwindow-padding-x = 7\n",
        );
        // 기본값만 있으면 Ghostty 값이 채운다.
        let s = Settings::default().with_ghostty(Some(&g));
        assert_eq!((s.terminal_font_size, s.cursor), (16., "bar"));
        assert_eq!(s.font_family.as_deref(), Some("Menlo"));
        assert!(s.from_ghostty.contains("terminalTheme") && s.ghostty_colors().is_some());
        assert_eq!(s.appearance().font_fallbacks(), ["Monaco"]);
        assert_eq!(s.appearance().padding(), Some(px(7.)));
        // cozzle에서 정한 값이 앞선다. 이 프로젝트 값도 정한 값이다.
        let user = Settings::from_json(&json!({FOLLOW_KEY: null, "terminalFontSize": 13}));
        let overlay = Overlay::parse(r#"{"terminalTheme": "light"}"#);
        let s = user.with_overlay(&overlay).with_ghostty(Some(&g));
        assert_eq!(s.terminal_font_size, 13.);
        assert!(!s.from_ghostty.contains("terminalFontSize"));
        assert!(s.ghostty_colors().is_none() && s.theme == "light");
        assert!(s.from_ghostty.contains("terminalCursor"));
        // 끄면 Ghostty 값을 쓰지 않는다. 파일이 없으면 스위치는 꺼져 보인다.
        let off = Settings {
            follow_ghostty: Some(false),
            ..Settings::default()
        };
        assert_eq!(off.with_ghostty(Some(&g)), off);
        assert!(!Settings::default().follows_ghostty(false));
        assert!(Settings::default().follows_ghostty(true));
    }

    #[test]
    fn explicit_keys_survive_saving() {
        // 옛 파일은 모든 키를 적었으므로 기본값과 다른 키만 정한 값이다.
        let legacy = Settings::from_json(&Settings::default().to_json().as_object().map_or(
            json!({}),
            |m| {
                let mut m = m.clone();
                m.remove(FOLLOW_KEY);
                m.insert("terminalFontSize".into(), json!(15.0));
                Value::Object(m)
            },
        ));
        assert_eq!(legacy.explicit, BTreeSet::from(["terminalFontSize"]));
        // 화면에서 바꾼 값은 기본값과 같아도 정한 값으로 남는다.
        let g = ghostty("font-size = 16\ntheme = nope\n");
        let shown = Settings::default().with_ghostty(Some(&g));
        let mut after = shown.clone();
        after.terminal_font_size = 13.;
        let changes = shown.changes(&after);
        assert_eq!(changes.keys().collect::<Vec<_>>(), ["terminalFontSize"]);
        let saved = Settings::default().with_values(&changes);
        let reread = Settings::from_json(&saved.file_json());
        assert_eq!(reread.explicit, BTreeSet::from(["terminalFontSize"]));
        assert_eq!(reread.with_ghostty(Some(&g)).terminal_font_size, 13.);
        // 정하지 않은 키는 파일에 적지 않는다.
        assert!(saved.file_json().get("terminalTheme").is_none());
        // 같은 값으로 고르기만 해도(`explicit`에 더하면) 바뀐 것으로 본다.
        let mut pick = shown.clone();
        pick.explicit.insert("terminalTheme");
        assert!(shown.changes(&pick).contains_key("terminalTheme"));
        // 터미널 따르기는 사용자 설정에만 둔다.
        assert!(user_only(FOLLOW_KEY) && !super::allowed(FOLLOW_KEY, &json!(true)));
    }

    #[test]
    fn odd_shapes_do_not_panic() {
        for text in [
            r#"{"browser": 5}"#,
            r#"{"browser": [1, 2]}"#,
            r#"{"browser.zoom": 1.25, "browser": "x"}"#,
            r#"{"a.b.c": 1, ".": 2, "browser.": 3, "browser.zoom.x": 4}"#,
            r#"{"terminalFontSize": "huge", "terminalTheme": {"a": 1}}"#,
        ] {
            let overlay = Overlay::parse(text);
            let _ = Settings::default().with_overlay(&overlay);
            let _ = overlay.to_json();
        }
        let dotted = Overlay::parse(r#"{"browser.zoom": 1.25, "browser": "x"}"#);
        assert_eq!(Settings::default().with_overlay(&dotted).browser.zoom, 1.25);
        let mut bad = BTreeMap::new();
        bad.insert("browser".to_owned(), json!(5));
        bad.insert("browser.zoom".to_owned(), json!(1.5));
        assert_eq!(nest(&bad)["browser"]["zoom"], json!(1.5));
    }

    #[test]
    #[cfg(unix)]
    fn symlinks_are_refused() {
        use std::os::unix::fs::symlink;
        let base = std::env::temp_dir().join(format!("cozzle-settings-ln-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (root, outside) = (base.join("ws"), base.join("outside"));
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("settings.json"), r#"{"terminalFontSize": 20}"#).unwrap();
        let changes = BTreeMap::from([("terminalFontSize".to_owned(), json!(18))]);
        // `.cozzle`이 밖을 가리키는 링크.
        symlink(&outside, root.join(".cozzle")).unwrap();
        let mut overlay = Overlay::load(&root);
        assert!(overlay.error.is_some() && overlay.values.is_empty() && overlay.exists());
        assert!(overlay.update(&root, &changes).is_err());
        fs::remove_file(root.join(".cozzle")).unwrap();
        // 파일이 밖을 가리키는 링크.
        fs::create_dir_all(root.join(".cozzle")).unwrap();
        symlink(outside.join("settings.json"), workspace_file(&root)).unwrap();
        let mut overlay = Overlay::load(&root);
        assert!(overlay.error.is_some() && overlay.values.is_empty());
        assert!(overlay.update(&root, &changes).is_err());
        assert_eq!(
            fs::read_to_string(outside.join("settings.json")).unwrap(),
            r#"{"terminalFontSize": 20}"#
        );
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn editor_agent_timeout_is_clamped_and_user_only() {
        let secs = |v: Value| Settings::from_json(&json!({"editorAgentTimeout": v})).editor_agent_timeout;
        assert_eq!(Settings::default().editor_agent_timeout, 180);
        assert_eq!((secs(json!(5)), secs(json!(600)), secs(json!(99999))), (30, 600, 1800));
        assert_eq!((secs(json!(-1)), secs(json!("x"))), (30, 180));
        let overlay = Overlay::parse(r#"{"editorAgentTimeout": 1800}"#);
        assert!(overlay.values.is_empty() && user_only("editorAgentTimeout"));
    }

    #[test]
    fn a_folder_that_cannot_exist_has_no_settings_and_no_error() {
        let root = std::env::temp_dir().join("x".repeat(300));
        assert_eq!(super::Overlay::load(&root).error, None);
    }

    #[test]
    fn vault_lock_is_15_minutes_by_default_and_user_only() {
        assert_eq!(Settings::default().browser.login_vault_lock, VaultLock::Min15);
        for lock in VaultLock::ALL {
            let s = Settings::from_json(&json!({ "browser": { "loginVaultLock": lock.name() } }));
            assert_eq!(s.browser.login_vault_lock, lock);
            assert_eq!(s.to_json()["browser"]["loginVaultLock"], lock.name());
            assert!(!super::allowed("browser.loginVaultLock", &json!(lock.name())), "not from a project");
        }
        assert!(user_only("browser.loginVaultLock"));
        let odd = Settings::from_json(&json!({ "browser": { "loginVaultLock": "8h" } }));
        assert_eq!(odd.browser.login_vault_lock, VaultLock::Min15);
        // What applies is never longer than the time kept in the vault file.
        let vault = std::env::temp_dir().join(format!("cozzle-vault-lock-{}.vault", std::process::id()));
        for (file, approved) in [(r#"{"lock":"4h"}"#, VaultLock::Hour4), ("{}", VaultLock::Min15), ("junk", VaultLock::Min15)] {
            fs::write(&vault, file).unwrap();
            assert_eq!(super::approved_vault_lock(&vault), approved);
        }
        fs::remove_file(&vault).unwrap();
        assert_eq!(super::approved_vault_lock(&vault), VaultLock::Min15);
    }

    #[test]
    fn format_on_save_is_on_by_default_and_user_only() {
        assert!(Settings::default().editor_format_on_save);
        assert!(!Settings::from_json(&json!({"editorFormatOnSave": false})).editor_format_on_save);
        // A repository cannot make cozzle run its formatter.
        let overlay = Overlay::parse(r#"{"editorFormatOnSave": true}"#);
        assert!(overlay.values.is_empty() && user_only("editorFormatOnSave"));
    }

    #[test]
    fn git_hosts_are_user_only_and_survive_a_save() {
        let s = Settings::from_json(&json!({"gitHosts": {"Git.Example.com": "gitlab", "bad": 1}}));
        assert_eq!(s.git_hosts, BTreeMap::from([("git.example.com".to_owned(), "gitlab".to_owned())]));
        assert_eq!(Settings::from_json(&s.to_json()).git_hosts, s.git_hosts);
        let overlay = Overlay::parse(r#"{"gitHosts": {"git.example.com": "gitea"}}"#);
        assert!(overlay.values.is_empty() && user_only("gitHosts"));
    }

    #[test]
    fn notification_switches_default_on_and_sit_under_the_master() {
        let all = [
            NotifyKind::NeedsInput,
            NotifyKind::TurnDone,
            NotifyKind::Failed,
            NotifyKind::Other,
        ];
        let s = Settings::default();
        assert!(all.iter().all(|k| s.notifies(*k)) && s.notification_sound);
        let done_off = Settings::from_json(&json!({"notifyTurnDone": false}));
        assert!(!done_off.notifies(NotifyKind::TurnDone));
        assert!(done_off.notifies(NotifyKind::NeedsInput) && done_off.notifies(NotifyKind::Failed));
        let master_off = Settings::from_json(&json!({"systemNotifications": false}));
        assert!(all.iter().all(|k| !master_off.notifies(*k)));
        // User file only: a cloned repository cannot silence them.
        assert!(user_only("notifyNeedsInput") && user_only("notificationSound"));
    }

    #[test]
    fn notification_grouping_defaults_to_the_workspace() {
        assert_eq!(Settings::default().notification_grouping, "workspace");
        let read = |value: Value| Settings::from_json(&json!({ "notificationGrouping": value }));
        for choice in ["workspace", "tab", "app"] {
            let s = read(json!(choice));
            assert_eq!(s.notification_grouping, choice);
            assert_eq!(Settings::from_json(&s.to_json()).notification_grouping, choice);
        }
        assert_eq!(read(json!("window")).notification_grouping, "workspace");
        assert_eq!(read(json!(true)).notification_grouping, "workspace");
        assert!(user_only("notificationGrouping"));
    }

    #[test]
    fn broken_user_file_is_reported_and_never_overwritten() {
        let dir = std::env::temp_dir().join(format!("cozzle-settings-user-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let file = dir.join("settings.json");
        // Missing file: defaults, and saving creates it with no temp file left behind.
        assert_eq!(Settings::read_from(&file), Ok(Settings::default()));
        Settings::from_json(&json!({"terminalFontSize": 20}))
            .save_to(&file)
            .unwrap();
        assert_eq!(Settings::read_from(&file).unwrap().terminal_font_size, 20.);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        // A hand edit with a typo is an error, not defaults, and saving refuses to replace it.
        let broken = r#"{"terminalFontSize": 18,, }"#;
        fs::write(&file, broken).unwrap();
        assert!(Settings::read_from(&file).is_err());
        assert!(Settings::default().save_to(&file).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), broken);
        assert!(Settings::parse_file("[1]").is_err());
        // Once it parses again, saving works.
        fs::write(&file, r#"{"terminalFontSize": 18}"#).unwrap();
        assert!(Settings::default().save_to(&file).is_ok());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn broken_file_is_ignored_and_jsonc_is_read() {
        let broken = Overlay::parse(r#"{"terminalFontSize": 18"#);
        assert!(broken.error.is_some() && broken.values.is_empty());
        assert!(Overlay::parse("[1]").error.is_some());
        let commented = Overlay::parse(
            "{\n  // 팀 글자 크기\n  \"terminalFontSize\": 16, /* 크게 */\n  \"terminalFont\": \"a//b\",\n}",
        );
        assert_eq!(commented.error, None);
        assert_eq!(commented.values["terminalFontSize"], json!(16));
        assert_eq!(commented.values["terminalFont"], json!("a//b"));
        assert_eq!(
            parse_jsonc(r#"{"a": [1, 2,], "b": "x,}"}"#).unwrap()["b"],
            "x,}"
        );
    }

    #[test]
    fn update_writes_changed_keys_only() {
        let root = std::env::temp_dir().join(format!("cozzle-settings-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let before = Settings::default();
        let after = Settings {
            terminal_font_size: 20.,
            bypass_permissions: false,
            keep_awake: false,
            ..before.clone()
        };
        let changes = before.changes(&after);
        // 사용자 전용 항목은 바뀐 키에 들어 있지만 워크스페이스 파일에는 남지 않는다(앱이 사용자 파일에 쓴다).
        assert_eq!(
            changes.keys().collect::<Vec<_>>(),
            ["keepAwake", "terminalFontSize"]
        );
        assert!(!before.with_values(&changes).keep_awake);
        let mut overlay = Overlay::load(&root);
        assert!(!overlay.exists());
        overlay.update(&root, &changes).unwrap();
        let saved = Overlay::load(&root);
        assert!(saved.exists() && !overlay.stale(&root));
        assert_eq!(
            saved.values.keys().collect::<Vec<_>>(),
            ["terminalFontSize"]
        );
        // 사용자 값과 같아져도 지우지 않는다. 되돌리기로만 지운다.
        overlay.update(&root, &after.changes(&before)).unwrap();
        assert!(Overlay::load(&root).has("terminalFontSize"));
        overlay.reset(&root, "terminalFontSize").unwrap();
        assert!(Overlay::load(&root).values.is_empty());
        // 깨진 파일은 덮어쓰지 않는다.
        fs::write(workspace_file(&root), "{oops").unwrap();
        let mut broken = Overlay::load(&root);
        assert!(broken.exists() && broken.error.is_some());
        assert!(broken.update(&root, &changes).is_err());
        assert_eq!(fs::read_to_string(workspace_file(&root)).unwrap(), "{oops");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn save_target_routes_allowlisted_keys_and_skips_locked_ones() {
        let mut overlay = Overlay::default();
        overlay.values.insert("terminalFontSize".into(), json!(15));
        overlay.values.insert("terminalPasteWarning".into(), json!(true));
        let changes = || {
            BTreeMap::from([
                ("terminalFontSize".to_owned(), json!(18)),
                ("terminalShell".to_owned(), json!("/bin/zsh")),
                ("terminalPasteWarning".to_owned(), json!(false)),
                ("bypassPermissions".to_owned(), json!(false)),
            ])
        };
        let keys = |m: &BTreeMap<String, Value>| m.keys().cloned().collect::<Vec<_>>();
        let locked = |key: &str| key == "bypassPermissions";

        // Project: allowlisted keys to the project file; a user-only key to the user file (no
        // notice, its row says so); a weaker safeguard to the user file, dropping the override.
        let r = route(SaveTarget::Project, &overlay, changes(), locked);
        assert_eq!(keys(&r.project), ["terminalFontSize", "terminalPasteWarning"]);
        assert_eq!(keys(&r.user), ["terminalPasteWarning", "terminalShell"]);
        assert_eq!(r.moved, ["terminalPasteWarning"]);
        assert!(r.shadowed.is_empty());

        // All projects: everything to the user file; keys the project overrides are shadowed.
        let r = route(SaveTarget::All, &overlay, changes(), locked);
        assert!(r.project.is_empty());
        assert_eq!(
            keys(&r.user),
            ["terminalFontSize", "terminalPasteWarning", "terminalShell"]
        );
        assert_eq!(r.shadowed, ["terminalFontSize", "terminalPasteWarning"]);
        assert!(r.moved.is_empty());
        // The policy-locked key went nowhere either way.
        assert!(!r.user.contains_key("bypassPermissions"));
    }

    #[test]
    fn value_in_use_is_policy_then_project_then_user_then_default() {
        let user = Settings::from_json(&json!({
            "terminalFontSize": 14,
            "terminalTheme": "light",
            "bypassPermissions": true,
        }));
        let mut overlay = Overlay::default();
        overlay.values.insert("terminalFontSize".into(), json!(16));
        overlay.values.insert("bypassPermissions".into(), json!(false));
        let (policy, _) = crate::policy::Policy::from_json(&json!({"updateCheck": false}));
        let shown = user.with_overlay(&overlay).with_policy(&policy);
        assert_eq!(shown.terminal_font_size, 16.); // project over user
        assert!(!shown.bypass_permissions); // project over user
        assert_eq!(shown.to_json()["terminalTheme"], json!("light")); // user
        assert!(!shown.update_check); // policy over the default
        assert_eq!(shown.line_height, Settings::default().line_height); // default
    }

    #[test]
    fn file_appears_on_first_project_change_and_looser_value_drops_override() {
        let root =
            std::env::temp_dir().join(format!("cozzle-settings-first-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let mut overlay = Overlay::load(&root);
        // 모든 프로젝트로 가는 값만 바뀌면 파일을 만들지 않는다.
        let global = BTreeMap::from([
            ("keepAwake".to_owned(), json!(false)),
            ("bypassPermissions".to_owned(), json!(true)),
        ]);
        overlay.update(&root, &global).unwrap();
        overlay.reset(&root, "terminalFontSize").unwrap();
        assert!(!overlay.exists() && !workspace_file(&root).exists());
        // 프로젝트 값이 처음 생길 때 만든다.
        let tighter = BTreeMap::from([
            ("bypassPermissions".to_owned(), json!(false)),
            ("terminalFontSize".to_owned(), json!(18)),
        ]);
        overlay.update(&root, &tighter).unwrap();
        assert!(overlay.exists() && Overlay::load(&root).has("bypassPermissions"));
        // 느슨한 값은 프로젝트 값을 지워 모든 프로젝트 값이 보이게 한다.
        overlay.update(&root, &global).unwrap();
        assert!(!overlay.has("bypassPermissions") && overlay.has("terminalFontSize"));
        // 덮어쓰기 지우기.
        overlay.reset(&root, "terminalFontSize").unwrap();
        assert!(Overlay::load(&root).values.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn fails_cleanly_when_read_only() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("cozzle-settings-ro-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        // 쓸 수 없는 폴더: 저장은 실패하고 값도 그대로다.
        fs::set_permissions(&root, fs::Permissions::from_mode(0o555)).unwrap();
        let mut overlay = Overlay::load(&root);
        let changes = BTreeMap::from([("terminalFontSize".to_owned(), json!(20))]);
        assert!(overlay.update(&root, &changes).is_err());
        assert!(overlay.values.is_empty() && !overlay.exists());
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn search_engines_round_trip() {
        for engine in SearchEngine::ALL {
            assert_eq!(SearchEngine::parse(engine.name()), Some(engine));
            assert!(engine.prefix().starts_with("https://"));
        }
    }
}

#[cfg(test)]
mod prop_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// A project `.cozzle/settings.json` comes from the repository.
        #[test]
        fn jsonc_never_panics(text in "[{}\\[\\]\":,/*\\\\\na가 0-9]{0,60}") {
            let _ = parse_jsonc(&text);
        }

        /// Comments and trailing commas go; strings with comment marks stay.
        #[test]
        fn jsonc_keeps_strings(s in "[a가/*,]{0,10}") {
            let text = format!("{{ // c\n \"k\": {:?}, /* x */ }}", s);
            prop_assert_eq!(parse_jsonc(&text).ok(), Some(serde_json::json!({"k": s})));
        }
    }
}
