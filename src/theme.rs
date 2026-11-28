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

/// Git 그래프 줄기 색. 줄기 번호로 돌려 쓴다.
pub const LANE_COLORS: [u32; 6] = [0x0A84FF, 0x30D158, 0xFF9F0A, 0xBF5AF2, 0xFF375F, 0x64D2FF];

/// 터미널 색. Ghostty 테마 형식으로 적어서 Ghostty 설정을 그대로 옮겨 올 수 있게 한다.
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
