//! 사용자 설정. `~/.config/cozzle/settings.json`에 저장한다.

use std::fs;
use std::path::PathBuf;

use gpui_cn::terminal::{EngineOptions, TerminalAppearance};
use gpui_kit::FontWeight;
use serde_json::{Value, json};

pub const DEFAULT_FONT_SIZE: f32 = 13.;
pub const MIN_FONT_SIZE: f32 = 9.;
pub const MAX_FONT_SIZE: f32 = 24.;
pub const MIN_LINE_HEIGHT: f32 = 1.;
pub const MAX_LINE_HEIGHT: f32 = 2.;

/// 고르는 설정의 (저장 값, 화면 이름). 첫 항목이 기본값이다.
pub type Choices = &'static [(&'static str, &'static str)];

pub const THEMES: Choices = &[("dark", "어둡게"), ("light", "밝게"), ("black", "검정")];
pub const WEIGHTS: Choices = &[
    ("normal", "보통"),
    ("light", "가늘게"),
    ("medium", "중간"),
    ("bold", "굵게"),
];
pub const CURSORS: Choices = &[
    ("program", "프로그램 설정"),
    ("block", "블록"),
    ("bar", "세로줄"),
    ("underline", "밑줄"),
];
pub const SCROLLBACK: Choices = &[
    ("default", "기본 (10MB)"),
    ("1000", "1천 줄"),
    ("10000", "1만 줄"),
    ("100000", "10만 줄"),
];
pub const START_DIRS: Choices = &[
    ("root", "워크스페이스 루트"),
    ("current", "지금 탭 폴더"),
    ("home", "홈"),
];
pub const BELLS: Choices = &[("off", "끔"), ("sound", "소리"), ("flash", "화면 깜빡임")];
pub const LINKS: Choices = &[
    ("system", "기본 브라우저"),
    ("cozzle", "Cozzle 브라우저 탭"),
];

/// 저장 값의 화면 이름.
pub fn label(choices: Choices, key: &str) -> &'static str {
    choices
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(choices[0].1, |(_, l)| l)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub terminal_font_size: f32,
    /// 터미널 글꼴. `None`이면 기본 고정폭 글꼴.
    pub font_family: Option<String>,
    pub font_weight: &'static str,
    /// 줄 높이 배수. 1이면 글꼴 그대로.
    pub line_height: f32,
    pub theme: &'static str,
    pub cursor: &'static str,
    pub cursor_blink: bool,
    pub copy_on_select: bool,
    /// 줄마다 바로 실행될 수 있는 여러 줄 붙여넣기를 묻는다.
    pub paste_warning: bool,
    /// 프로그램이 돌고 있는 터미널 탭은 한 번 더 닫아야 닫힌다.
    pub confirm_close: bool,
    pub bell: &'static str,
    /// ⌘클릭한 링크를 여는 곳.
    pub links: &'static str,
    /// 셸 경로. `None`이면 사용자의 로그인 셸.
    pub shell: Option<String>,
    pub shell_args: String,
    pub start_dir: &'static str,
    pub scrollback: &'static str,
    /// Cozzle 터미널에서 연 Claude Code·Codex를 권한 확인 없이 돌린다.
    pub bypass_permissions: bool,
    /// 에이전트가 돌고 있는 동안 화면이 꺼지거나 잠자지 않게 한다.
    pub keep_awake: bool,
    /// 앱 안 알림을 운영체제 알림으로도 띄운다.
    pub system_notifications: bool,
    pub browser: BrowserSettings,
}

/// 주소 칸에 주소가 아닌 글을 넣었을 때 찾을 곳.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SearchEngine {
    Google,
    Bing,
    DuckDuckGo,
    Naver,
}

impl SearchEngine {
    pub const ALL: [SearchEngine; 4] = [
        SearchEngine::Google,
        SearchEngine::Bing,
        SearchEngine::DuckDuckGo,
        SearchEngine::Naver,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SearchEngine::Google => "Google",
            SearchEngine::Bing => "Bing",
            SearchEngine::DuckDuckGo => "DuckDuckGo",
            SearchEngine::Naver => "네이버",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SearchEngine::Google => "google",
            SearchEngine::Bing => "bing",
            SearchEngine::DuckDuckGo => "duckduckgo",
            SearchEngine::Naver => "naver",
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
        }
    }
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
}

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
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "searchEngine": self.search.name(),
            "startPage": self.start_page,
            "device": self.device,
            "zoom": self.zoom,
            "externalLinks": self.external_links,
        })
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self::from_json(&json!({}))
    }
}

fn path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".config/cozzle/settings.json"))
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

impl Settings {
    /// 파일이 없거나 깨졌으면 기본값을 쓴다.
    pub fn load() -> Self {
        path()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .map(|value| Self::from_json(&value))
            .unwrap_or_default()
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
            theme: pick(&value["terminalTheme"], THEMES),
            cursor: pick(&value["terminalCursor"], CURSORS),
            cursor_blink: flag("terminalCursorBlink", true),
            copy_on_select: flag("terminalCopyOnSelect", false),
            paste_warning: flag("terminalPasteWarning", true),
            confirm_close: flag("terminalConfirmClose", true),
            bell: pick(&value["terminalBell"], BELLS),
            links: pick(&value["terminalLinks"], LINKS),
            shell: text(&value["terminalShell"]),
            shell_args: text(&value["terminalShellArgs"]).unwrap_or_default(),
            start_dir: pick(&value["terminalStartDir"], START_DIRS),
            scrollback: pick(&value["terminalScrollback"], SCROLLBACK),
            bypass_permissions: flag("bypassPermissions", true),
            keep_awake: flag("keepAwake", true),
            system_notifications: flag("systemNotifications", true),
            browser: BrowserSettings::from_json(&value["browser"]),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = path().ok_or("홈 폴더를 찾지 못했습니다")?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(&self.to_json()).map_err(|e| e.to_string())?;
        fs::write(path, text).map_err(|e| e.to_string())
    }

    fn to_json(&self) -> Value {
        json!({
            "terminalFontSize": self.terminal_font_size,
            "terminalFont": self.font_family,
            "terminalFontWeight": self.font_weight,
            // f32를 그대로 쓰면 1.3999…처럼 적힌다.
            "terminalLineHeight": (f64::from(self.line_height) * 10.).round() / 10.,
            "terminalTheme": self.theme,
            "terminalCursor": self.cursor,
            "terminalCursorBlink": self.cursor_blink,
            "terminalCopyOnSelect": self.copy_on_select,
            "terminalPasteWarning": self.paste_warning,
            "terminalConfirmClose": self.confirm_close,
            "terminalBell": self.bell,
            "terminalLinks": self.links,
            "terminalShell": self.shell,
            "terminalShellArgs": self.shell_args,
            "terminalStartDir": self.start_dir,
            "terminalScrollback": self.scrollback,
            "bypassPermissions": self.bypass_permissions,
            "keepAwake": self.keep_awake,
            "systemNotifications": self.system_notifications,
            "browser": self.browser.to_json(),
        })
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
        appearance
    }

    /// 새 터미널에만 적용되는 스크롤백 한도.
    pub fn engine(&self) -> EngineOptions {
        EngineOptions::default().with_scrollback_lines(self.scrollback.parse().ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            search: SearchEngine::Naver,
            start_page: Some("https://buzzle.tools".into()),
            device: "mobile".into(),
            zoom: 1.25,
            external_links: true,
        };
        assert_eq!(BrowserSettings::from_json(&browser.to_json()), browser);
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
        }));
        assert_eq!((s.theme, s.cursor), ("dark", "bar"));
        assert_eq!(s.engine().scrollback_lines(), Some(10_000));
        assert_eq!(Settings::default().engine().scrollback_lines(), None);
        assert_eq!((s.shell, s.line_height), (None, MAX_LINE_HEIGHT));
        assert_eq!(label(BELLS, "flash"), "화면 깜빡임");
        let changed = Settings {
            font_family: Some("Menlo".into()),
            bell: "sound",
            line_height: 1.4,
            ..Settings::default()
        };
        assert_eq!(Settings::from_json(&changed.to_json()), changed);
    }
}
