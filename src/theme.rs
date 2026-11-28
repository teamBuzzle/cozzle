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
