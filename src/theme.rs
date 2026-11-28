//! macOS 다크 모드에 맞춘 색과 글꼴.

use gpui_kit::{Rgba, rgb, rgba};

pub fn background() -> Rgba {
    rgb(0x1A1A1C)
}
pub fn sidebar() -> Rgba {
    rgb(0x262628)
}
pub fn inspector() -> Rgba {
    rgb(0x232325)
}
pub fn tab_strip() -> Rgba {
    rgb(0x19191B)
}
pub fn tab_inactive() -> Rgba {
    rgb(0x232325)
}
pub fn border() -> Rgba {
    rgba(0xFFFFFF14)
}
pub fn selection() -> Rgba {
    rgba(0xFFFFFF1F)
}
pub fn segment_track() -> Rgba {
    rgba(0x7676803D)
}
pub fn segment_on() -> Rgba {
    rgba(0xFFFFFF2E)
}
/// 꺼진 스위치의 바탕.
pub fn control_off() -> Rgba {
    rgba(0x78788052)
}

pub fn text() -> Rgba {
    rgb(0xF2F2F7)
}
pub fn text_secondary() -> Rgba {
    rgb(0xC7C7CC)
}
pub fn text_muted() -> Rgba {
    rgb(0x98989F)
}

pub fn accent() -> Rgba {
    rgb(0x4DA3FF)
}
pub fn claude() -> Rgba {
    rgb(0xFF9F6B)
}
pub fn codex() -> Rgba {
    rgb(0x5EDBA8)
}
pub fn graph() -> Rgba {
    rgb(0xC38BFF)
}
pub fn modified() -> Rgba {
    rgb(0xFFD60A)
}
pub fn added() -> Rgba {
    rgb(0x7EE08F)
}
pub fn deleted() -> Rgba {
    rgb(0xFF8A80)
}
pub fn badge() -> Rgba {
    rgb(0xFF453A)
}

pub const UI_FONT: &str = ".SystemUIFont";

pub fn mono_font() -> &'static str {
    if cfg!(target_os = "macos") {
        "Menlo"
    } else if cfg!(target_os = "windows") {
        "Consolas"
    } else {
        "DejaVu Sans Mono"
    }
}

/// Git 그래프 줄기 색. 줄기 번호로 돌려 쓴다. 어두운 바탕에서 서로 잘 갈리는 선명한 색.
pub const LANE_COLORS: [u32; 10] = [
    0x1FB6D9, 0x3D8BFF, 0xA66CFF, 0xE05CD0, 0xFF4F8B, 0xFF6B4A, 0xFFB23F, 0xE8D84A, 0x7FD650,
    0x3FD9A8,
];

/// 터미널 색 테마. 터미널 엔진의 테마 형식(키 = 값)으로 적는다.
const DARK: &str = "\
background = #1a1a1c
foreground = #f2f2f7
cursor-color = #f2f2f7
";

const BLACK: &str = "\
background = #000000
foreground = #ffffff
cursor-color = #ffffff
";

/// 밝은 바탕에서 읽히게 기본 16색도 어둡게 바꾼다.
const LIGHT: &str = "\
background = #ffffff
foreground = #1d1d1f
cursor-color = #1d1d1f
selection-background = #b4d5fe
palette = 0=#1d1d1f
palette = 1=#c41a16
palette = 2=#1a7f37
palette = 3=#8a6100
palette = 4=#0b4fd8
palette = 5=#a90d91
palette = 6=#1b7c83
palette = 7=#8e8e93
palette = 8=#6e6e73
palette = 9=#e0301e
palette = 10=#2da44e
palette = 11=#a5791a
palette = 12=#2e6bf0
palette = 13=#c43fb0
palette = 14=#2a9ba6
palette = 15=#636366
";

/// `settings::THEMES`의 저장 값으로 고른다.
pub fn terminal_colors(theme: &str) -> gpui_cn::terminal::TerminalColors {
    let text = match theme {
        "light" => LIGHT,
        "black" => BLACK,
        _ => DARK,
    };
    gpui_cn::terminal::TerminalColors::from_ghostty_theme(text)
        .expect("터미널 테마는 올바른 형식이다")
}

#[cfg(test)]
mod tests {
    #[test]
    fn terminal_themes_parse() {
        for (theme, _) in crate::settings::THEMES {
            super::terminal_colors(theme);
        }
    }
}
