//! 사용자 설정. `~/.config/cozzle/settings.json`에 저장한다.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

pub const DEFAULT_FONT_SIZE: f32 = 13.;
pub const MIN_FONT_SIZE: f32 = 9.;
pub const MAX_FONT_SIZE: f32 = 24.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub terminal_font_size: f32,
    /// Cozzle 터미널에서 연 Claude Code·Codex를 권한 확인 없이 돌린다.
    pub bypass_permissions: bool,
    /// 에이전트가 돌고 있는 동안 화면이 꺼지거나 잠자지 않게 한다.
    pub keep_awake: bool,
    /// 앱 안 알림을 운영체제 알림으로도 띄운다.
    pub system_notifications: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            terminal_font_size: DEFAULT_FONT_SIZE,
            bypass_permissions: true,
            keep_awake: true,
            system_notifications: true,
        }
    }
}

fn path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".config/cozzle/settings.json"))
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
        let size = value["terminalFontSize"]
            .as_f64()
            .map_or(DEFAULT_FONT_SIZE, |s| s as f32)
            .clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        let flag = |key: &str| value[key].as_bool().unwrap_or(true);
        Self {
            terminal_font_size: size,
            bypass_permissions: flag("bypassPermissions"),
            keep_awake: flag("keepAwake"),
            system_notifications: flag("systemNotifications"),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = path().ok_or("홈 폴더를 찾지 못했습니다")?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(&json!({
            "terminalFontSize": self.terminal_font_size,
            "bypassPermissions": self.bypass_permissions,
            "keepAwake": self.keep_awake,
            "systemNotifications": self.system_notifications,
        }))
        .map_err(|e| e.to_string())?;
        fs::write(path, text).map_err(|e| e.to_string())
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
    }
}
