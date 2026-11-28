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

/// 터미널 색. 터미널 엔진의 테마 형식(키 = 값)으로 적는다.
const TERMINAL_THEME: &str = "\
background = #1a1a1c
foreground = #f2f2f7
cursor-color = #f2f2f7
";

pub fn terminal_config() -> gpui_cn::terminal::TerminalConfig {
    let colors = gpui_cn::terminal::TerminalColors::from_ghostty_theme(TERMINAL_THEME)
        .expect("기본 터미널 테마는 올바른 형식이다");
    gpui_cn::terminal::TerminalConfig::default().with_colors(colors)
}

#[cfg(test)]
mod tests {
    #[test]
    fn terminal_theme_parses() {
        super::terminal_config();
    }
}
