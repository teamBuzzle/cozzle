//! 단축키. macOS는 ⌘ 조합, 그 밖은 Ctrl+Shift 조합이다.
//! Ctrl 하나만 쓰면 셸의 Ctrl+W(낱말 지우기)·Ctrl+L(화면 지우기) 같은 키를 빼앗는다.

use gpui_kit::{Action, App, KeyBinding, actions};

actions!(
    cozzle,
    [
        NewTerminal,
        NewBrowser,
        NewGraph,
        CloseTab,
        NextTab,
        PreviousTab,
        ShowFiles,
        ShowSourceControl,
        ShowSearch,
        ShowSessions,
        ShowNotifications,
        ShowSettings,
        FocusAddress,
        Reload,
    ]
);

/// (macOS 키, 설명, 동작). 설정 패널과 메뉴가 같은 목록을 보여 준다.
fn table() -> Vec<(&'static str, &'static str, Box<dyn Action>)> {
    vec![
        ("cmd-t", "새 터미널 탭", Box::new(NewTerminal)),
        ("cmd-shift-b", "새 브라우저 탭", Box::new(NewBrowser)),
        ("cmd-shift-h", "새 Git 그래프 탭", Box::new(NewGraph)),
        ("cmd-w", "탭 닫기", Box::new(CloseTab)),
        ("cmd-shift-]", "다음 탭", Box::new(NextTab)),
        ("cmd-shift-[", "이전 탭", Box::new(PreviousTab)),
        ("cmd-shift-e", "파일", Box::new(ShowFiles)),
        ("cmd-shift-g", "소스 제어", Box::new(ShowSourceControl)),
        ("cmd-shift-f", "검색", Box::new(ShowSearch)),
        ("cmd-shift-s", "세션", Box::new(ShowSessions)),
        ("cmd-shift-n", "알림", Box::new(ShowNotifications)),
        ("cmd-,", "설정", Box::new(ShowSettings)),
        ("cmd-l", "브라우저 주소 칸", Box::new(FocusAddress)),
        ("cmd-r", "브라우저 새로 고침", Box::new(Reload)),
    ]
}

/// 이 운영체제에서 쓰는 키. `cmd-t` → `ctrl-shift-t`, `cmd-shift-b` → `ctrl-shift-b`.
fn host_keys(mac: &str) -> String {
    if cfg!(target_os = "macos") {
        return mac.to_owned();
    }
    let key = mac.trim_start_matches("cmd-").trim_start_matches("shift-");
    format!("ctrl-shift-{key}")
}

/// 화면에 적는 모양. macOS는 `⇧⌘B`, 그 밖은 `Ctrl+Shift+B`.
fn display(keys: &str) -> String {
    let parts: Vec<&str> = keys.split('-').collect();
    let (mods, key) = parts.split_at(parts.len() - 1);
    let key = key[0].to_uppercase();
    if cfg!(target_os = "macos") {
        let mut out = String::new();
        if mods.contains(&"shift") {
            out.push('⇧');
        }
        if mods.contains(&"cmd") {
            out.push('⌘');
        }
        out + &key
    } else {
        let mut out: Vec<String> = mods
            .iter()
            .map(|m| {
                let mut c = m.chars();
                c.next()
                    .map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
            })
            .collect();
        out.push(key);
        out.join("+")
    }
}

pub fn bindings(cx: &App) -> Vec<KeyBinding> {
    table()
        .into_iter()
        .filter_map(|(mac, _, action)| {
            KeyBinding::load(&host_keys(mac), action, None, false, None, cx).ok()
        })
        .collect()
}

/// (설명, 화면에 적는 키) 목록.
pub fn list() -> Vec<(&'static str, String)> {
    table()
        .into_iter()
        .map(|(mac, label, _)| (label, display(&host_keys(mac))))
        .collect()
}

/// 한 동작의 화면용 키. 메뉴 옆에 적는다.
pub fn hint(label: &str) -> Option<String> {
    list()
        .into_iter()
        .find(|(l, _)| *l == label)
        .map(|(_, k)| k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_do_not_collide() {
        let mut keys: Vec<String> = table().iter().map(|(mac, ..)| host_keys(mac)).collect();
        let count = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), count);
    }

    #[test]
    fn displays_keys() {
        let shown = display(&host_keys("cmd-shift-b"));
        if cfg!(target_os = "macos") {
            assert_eq!(shown, "⇧⌘B");
            assert_eq!(display("cmd-,"), "⌘,");
        } else {
            assert_eq!(shown, "Ctrl+Shift+B");
        }
    }
}
