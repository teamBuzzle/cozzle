//! 단축키. 모든 버튼과 동작이 여기 표 하나에 있다.
//! 설정 패널, 명령 팔레트, 버튼 위 키 표시가 모두 이 표를 읽는다.
//!
//! macOS는 ⌘ 조합을 쓴다. 그 밖의 운영체제는 ⌘를 Ctrl로 바꾸되, 글자·기호 키는
//! Shift를 더해 셸의 Ctrl+W(낱말 지우기)·Ctrl+L(화면 지우기) 같은 키를 빼앗지 않는다.

use gpui_kit::{Action, App, KeyBinding, actions};

use crate::i18n::{tr, tr_args};

actions!(
    cozzle,
    [
        NewTerminal,
        NewBrowser,
        NewGraph,
        CloseTab,
        DuplicateTab,
        CopyTabId,
        RenameTab,
        NextTab,
        PreviousTab,
        NewWorkspace,
        OpenRemote,
        CloseWorkspace,
        ToggleWorkspace,
        ToggleSidebar,
        ToggleInspector,
        ShowFiles,
        ShowSourceControl,
        ShowSearch,
        NextSearchResult,
        PreviousSearchResult,
        ShowAgent,
        ShowNotifications,
        ShowSettings,
        ClearNotifications,
        CommandPalette,
        GoToFile,
        Commit,
        Push,
        FocusAddress,
        Reload,
        GoBack,
        GoForward,
        CycleDevice,
        SaveFile,
        ToggleMarkdownView,
        ToggleSplit,
        SplitRight,
        SplitDown,
        FocusLeftPane,
        FocusRightPane,
        ShowShortcuts,
        About,
        Quit,
        Hide,
        HideOthers,
        ShowAll,
        Minimize,
        Zoom,
        ToggleFullScreen,
        BringAllToFront,
        OpenWiki,
        ReportIssue,
        FindInTerminal,
        FindNext,
        FindPrevious,
        ToggleFindCase,
        ShowDebug,
        DebugStart,
        DebugStop,
        DebugRestart,
        DebugPause,
        DebugStepOver,
        DebugStepInto,
        DebugStepOut,
    ]
);

/// 터미널에 그대로 보낼 글자. ⌘←·⌘→·⌘⌫처럼 macOS 터미널에서 흔히 쓰는 줄 편집 키를
/// 셸이 아는 제어 문자로 바꾼다.
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = cozzle, no_json)]
pub struct TerminalKeys(pub &'static str);

/// (키, 보낼 글자). 터미널에 포커스가 있을 때만 걸린다.
pub fn terminal_key_bindings() -> Vec<KeyBinding> {
    let context = Some(gpui_cn::terminal::KEY_CONTEXT);
    let line_keys: &[(&str, &'static str)] = if cfg!(target_os = "macos") {
        &[
            ("cmd-left", "\x01"),
            ("cmd-right", "\x05"),
            ("cmd-backspace", "\x15"),
            ("alt-left", "\x1bb"),
            ("alt-right", "\x1bf"),
            ("alt-backspace", "\x17"),
        ]
    } else {
        &[("ctrl-left", "\x1bb"), ("ctrl-right", "\x1bf")]
    };
    line_keys
        .iter()
        .map(|(keys, text)| KeyBinding::new(keys, TerminalKeys(text), context))
        .collect()
}

/// 터미널 찾기 줄의 키. 찾기 줄에 포커스가 있을 때만 걸린다.
/// ⇧⌘G는 표의 소스 제어와 같은 키지만 이 자리에서는 이전 찾기가 이긴다.
pub fn find_key_bindings() -> Vec<KeyBinding> {
    let [next, previous, case] = FIND_KEYS;
    let context = Some("TerminalFind");
    vec![
        KeyBinding::new(next, FindNext, context),
        KeyBinding::new(previous, FindPrevious, context),
        KeyBinding::new(case, ToggleFindCase, context),
    ]
}

/// 소스 제어 커밋 칸의 ⌘↩. 여러 줄 칸이 줄바꿈으로 먹기 전에 단축키 표의 커밋으로 보낸다.
/// 칸 키보다 나중에 걸어 같은 깊이에서 이긴다.
pub fn commit_box_key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new(
        if cfg!(target_os = "macos") {
            "cmd-enter"
        } else {
            "ctrl-enter"
        },
        Commit,
        Some("CommitBox > Input"),
    )]
}

/// 다음·이전 찾기, 대소문자 구분. macOS 밖은 `host_keys`로 바꾼 키와 같다.
pub(crate) const FIND_KEYS: [&str; 3] = if cfg!(target_os = "macos") {
    ["cmd-g", "cmd-shift-g", "cmd-alt-c"]
} else {
    ["ctrl-shift-g", "ctrl-alt-shift-g", "ctrl-alt-c"]
};

/// N번째 탭(0부터). ⌘1~⌘9는 1~9번째, ⌘0은 10번째.
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = cozzle, no_json)]
pub struct SelectTab(pub usize);

/// N번째 워크스페이스(0부터). ⌥1~⌥0.
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = cozzle, no_json)]
pub struct SelectWorkspace(pub usize);

pub struct Shortcut {
    pub label: String,
    /// macOS 키. 다른 운영체제 키는 여기서 만든다.
    pub(crate) mac: String,
    pub action: Box<dyn Action>,
    /// 설정 패널 목록에 따로 보일지. 번호 키는 한 줄로 묶어 보인다.
    pub listed: bool,
    /// 터미널에 포커스가 있으면 걸지 않는다. F4처럼 터미널 프로그램이 쓰는 키.
    outside_terminal: bool,
}

impl Shortcut {
    pub fn keys(&self) -> String {
        display(&host_keys(&self.mac))
    }
}

fn row(label: &str, mac: &str, action: impl Action) -> Shortcut {
    Shortcut {
        label: label.to_owned(),
        mac: mac.to_owned(),
        action: Box::new(action),
        listed: true,
        outside_terminal: false,
    }
}

/// A palette row for an editor command. `keys` are already this system's keys.
pub fn editor_command(label: &str, keys: &str, action: Box<dyn Action>) -> Shortcut {
    Shortcut {
        label: label.to_owned(),
        mac: keys.to_owned(),
        action,
        listed: false,
        outside_terminal: false,
    }
}

/// 키 없이 명령 팔레트에만 보이는 줄.
pub fn command(label: &str, action: impl Action) -> Shortcut {
    row(label, "", action)
}

/// 숫자 키 순서. 10번째는 0.
const DIGITS: [&str; 10] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];

pub fn table() -> Vec<Shortcut> {
    let mut rows = vec![
        row(
            tr("shortcuts.command_palette"),
            "cmd-shift-p",
            CommandPalette,
        ),
        row(tr("shortcuts.go_to_file"), "cmd-p", GoToFile),
        row(tr("shortcuts.new_terminal_tab"), "cmd-t", NewTerminal),
        row(tr("shortcuts.new_browser_tab"), "cmd-shift-b", NewBrowser),
        row(tr("shortcuts.new_graph_tab"), "cmd-shift-h", NewGraph),
        row(tr("common.close_tab"), "cmd-w", CloseTab),
        // ⇧⌘D는 아래로 나누기가 쓴다. 탭 복제는 탭 메뉴·명령 팔레트에 남는다.
        command(tr("shortcuts.duplicate_tab"), DuplicateTab),
        command(tr("shortcuts.copy_tab_id"), CopyTabId),
        row(tr("shortcuts.rename_tab"), "f2", RenameTab),
        row(tr("shortcuts.next_tab"), "cmd-shift-]", NextTab),
        row(tr("shortcuts.previous_tab"), "cmd-shift-[", PreviousTab),
        row(tr("shortcuts.new_workspace"), "cmd-n", NewWorkspace),
        command(tr("shortcuts.open_remote"), OpenRemote),
        row(
            tr("shortcuts.close_workspace"),
            "cmd-shift-w",
            CloseWorkspace,
        ),
        row(
            tr("shortcuts.toggle_workspace"),
            "cmd-alt-[",
            ToggleWorkspace,
        ),
        row(tr("shortcuts.toggle_sidebar"), "cmd-b", ToggleSidebar),
        row(
            tr("shortcuts.toggle_inspector"),
            "cmd-alt-b",
            ToggleInspector,
        ),
        row(tr("shortcuts.show_files"), "cmd-shift-e", ShowFiles),
        row(
            tr("shortcuts.show_source_control"),
            "cmd-shift-g",
            ShowSourceControl,
        ),
        row(tr("shortcuts.show_search"), "cmd-shift-f", ShowSearch),
        Shortcut {
            outside_terminal: true,
            ..row(tr("shortcuts.next_search_result"), "f4", NextSearchResult)
        },
        Shortcut {
            outside_terminal: true,
            ..row(
                tr("shortcuts.previous_search_result"),
                "shift-f4",
                PreviousSearchResult,
            )
        },
        row(tr("shortcuts.show_agent"), "cmd-shift-s", ShowAgent),
        row(
            tr("shortcuts.show_notifications"),
            "cmd-shift-n",
            ShowNotifications,
        ),
        row(
            tr("shortcuts.clear_notifications"),
            "cmd-alt-k",
            ClearNotifications,
        ),
        row(tr("shortcuts.settings"), "cmd-,", ShowSettings),
        row(tr("shortcuts.commit"), "cmd-enter", Commit),
        row(tr("shortcuts.push"), "cmd-alt-p", Push),
        row(tr("shortcuts.focus_address"), "cmd-l", FocusAddress),
        row(tr("shortcuts.reload"), "cmd-r", Reload),
        row(tr("shortcuts.go_back"), "cmd-[", GoBack),
        row(tr("shortcuts.go_forward"), "cmd-]", GoForward),
        row(tr("shortcuts.cycle_device"), "cmd-shift-m", CycleDevice),
        row(tr("shortcuts.save_file"), "cmd-s", SaveFile),
        row(
            tr("shortcuts.toggle_markdown_view"),
            "cmd-shift-v",
            ToggleMarkdownView,
        ),
        row(tr("shortcuts.toggle_split"), "cmd-\\", ToggleSplit),
        row(tr("shortcuts.split_right"), "cmd-d", SplitRight),
        row(tr("shortcuts.split_down"), "cmd-shift-d", SplitDown),
        row(
            tr("shortcuts.focus_left_pane"),
            "cmd-alt-left",
            FocusLeftPane,
        ),
        row(
            tr("shortcuts.focus_right_pane"),
            "cmd-alt-right",
            FocusRightPane,
        ),
        row(tr("shortcuts.find_in_terminal"), "cmd-f", FindInTerminal),
        command(tr("shortcuts.show_debug"), ShowDebug),
    ];
    // Function keys belong to programs in a focused terminal, so these work everywhere else.
    for (label, mac, action) in [
        (tr("shortcuts.debug_start"), "f5", Box::new(DebugStart) as Box<dyn Action>),
        (tr("shortcuts.debug_stop"), "shift-f5", Box::new(DebugStop)),
        (tr("shortcuts.debug_restart"), "cmd-shift-f5", Box::new(DebugRestart)),
        (tr("shortcuts.debug_pause"), "f6", Box::new(DebugPause)),
        (tr("shortcuts.debug_step_over"), "f10", Box::new(DebugStepOver)),
        (tr("shortcuts.debug_step_into"), "f11", Box::new(DebugStepInto)),
        (tr("shortcuts.debug_step_out"), "shift-f11", Box::new(DebugStepOut)),
    ] {
        rows.push(Shortcut {
            label: label.to_owned(),
            mac: mac.to_owned(),
            action,
            listed: true,
            outside_terminal: true,
        });
    }
    // 앱·창 다루기는 macOS 관례 키. 다른 운영체제는 창 관리자가 맡는다.
    if cfg!(target_os = "macos") {
        rows.extend([
            row(tr("shortcuts.quit"), "cmd-q", Quit),
            row(tr("shortcuts.hide"), "cmd-h", Hide),
            row(tr("shortcuts.hide_others"), "cmd-alt-h", HideOthers),
            row(tr("shortcuts.minimize"), "cmd-m", Minimize),
            row(tr("shortcuts.full_screen"), "cmd-ctrl-f", ToggleFullScreen),
        ]);
    }
    for (i, digit) in DIGITS.iter().enumerate() {
        rows.push(Shortcut {
            listed: false,
            ..row(
                &tr_args("shortcuts.select_tab", &[("n", &(i + 1))]),
                &format!("cmd-{digit}"),
                SelectTab(i),
            )
        });
        rows.push(Shortcut {
            listed: false,
            ..row(
                &tr_args("shortcuts.select_workspace", &[("n", &(i + 1))]),
                &format!("alt-{digit}"),
                SelectWorkspace(i),
            )
        });
    }
    rows
}

/// 보편 키를 하나 더 건다. 표에는 대표 키 하나만 둔다.
fn extra_bindings() -> Vec<(&'static str, Box<dyn Action>)> {
    vec![
        ("ctrl-tab", Box::new(NextTab)),
        ("ctrl-shift-tab", Box::new(PreviousTab)),
    ]
}

/// 이 운영체제에서 쓰는 키.
pub(crate) fn host_keys(mac: &str) -> String {
    if cfg!(target_os = "macos") {
        mac.to_owned()
    } else {
        other_os_keys(mac)
    }
}

/// macOS 키를 다른 OS 키로 바꾼다. ⌘은 Ctrl이 되는데, 글자 키의 Ctrl은 터미널이 쓰므로
/// ⌘X → Ctrl+Shift+X, ⇧⌘X → Ctrl+Alt+Shift+X, ⌥⌘X → Ctrl+Alt+X로 나눠 서로 겹치지 않게 한다.
pub(crate) fn other_os_keys(mac: &str) -> String {
    let Some(rest) = mac.strip_prefix("cmd-") else {
        return mac.to_owned();
    };
    let (shift, key) = match rest.strip_prefix("shift-") {
        Some(key) => (true, key),
        None => (false, rest),
    };
    let (alt, key) = match key.strip_prefix("alt-") {
        Some(key) => (true, key),
        None => (false, key),
    };
    let letter_like = key.chars().count() == 1 && !key.chars().all(|c| c.is_ascii_digit());
    let mut mods = vec!["ctrl"];
    if alt || (letter_like && shift) {
        mods.push("alt");
    }
    if shift || (letter_like && !alt) {
        mods.push("shift");
    }
    format!("{}-{key}", mods.join("-"))
}

/// 화면에 적는 모양. macOS는 `⇧⌘B`, 그 밖은 `Ctrl+Shift+B`.
pub fn display(keys: &str) -> String {
    // `cmd--`처럼 키가 '-'이면 끝의 빈 조각이 키다.
    let (mods, key): (Vec<&str>, String) = match keys.strip_suffix("--") {
        Some(mods) => (mods.split('-').collect(), "-".to_owned()),
        None => {
            let parts: Vec<&str> = keys.split('-').collect();
            let (mods, key) = parts.split_at(parts.len() - 1);
            (mods.to_vec(), key[0].to_owned())
        }
    };
    let key = match key.as_str() {
        "enter" if cfg!(target_os = "macos") => "↩".to_owned(),
        "enter" => "Enter".to_owned(),
        k => k.to_uppercase(),
    };
    if cfg!(target_os = "macos") {
        let mut out = String::new();
        for (name, sign) in [("ctrl", '⌃'), ("alt", '⌥'), ("shift", '⇧'), ("cmd", '⌘')] {
            if mods.contains(&name) {
                out.push(sign);
            }
        }
        out + &key
    } else {
        let mut out: Vec<String> = mods
            .iter()
            .map(|m| match *m {
                "ctrl" => "Ctrl".to_owned(),
                "alt" => "Alt".to_owned(),
                "shift" => "Shift".to_owned(),
                other => other.to_owned(),
            })
            .collect();
        out.push(key);
        out.join("+")
    }
}

pub fn bindings(cx: &App) -> Vec<KeyBinding> {
    let not_terminal = gpui_kit::KeyBindingContextPredicate::parse(&format!(
        "!{}",
        gpui_cn::terminal::KEY_CONTEXT
    ))
    .ok()
    .map(std::rc::Rc::new);
    let main = table().into_iter().map(|s| {
        let context = s.outside_terminal.then(|| not_terminal.clone()).flatten();
        (host_keys(&s.mac), s.action, context)
    });
    let extra = extra_bindings()
        .into_iter()
        .map(|(keys, action)| (host_keys(keys), action, None));
    main.chain(extra)
        .filter_map(|(keys, action, context)| {
            KeyBinding::load(&keys, action, context, false, None, cx).ok()
        })
        .collect()
}

/// Binds every key of the app. For the same key the later binding wins, so the order matters.
pub fn bind_all(cx: &mut App) {
    // ⌘0 is the tenth tab, so it does not reset the terminal's text size.
    let terminal_keys = gpui_cn::terminal::default_key_bindings()
        .into_iter()
        .filter(|binding| !binding.action().name().contains("ResetFontSize"));
    cx.bind_keys(terminal_keys);
    cx.bind_keys(terminal_key_bindings());
    cx.bind_keys(find_key_bindings());
    cx.bind_keys(crate::lsp::key_bindings());
    let keys = bindings(cx);
    cx.bind_keys(keys);
    // After the app's keys, so the editor wins inside an editor.
    let editor_keys = crate::code_editor::key_bindings(cx);
    cx.bind_keys(editor_keys);
    cx.bind_keys(commit_box_key_bindings());
}

/// (설명, 화면에 적는 키). 설정 패널 목록.
pub fn list() -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = table()
        .into_iter()
        .filter(|s| s.listed)
        .map(|s| {
            let keys = s.keys();
            (s.label, keys)
        })
        .collect();
    let range = |first: &str, last: &str| {
        format!(
            "{}…{}",
            display(&host_keys(first)),
            display(&host_keys(last))
        )
    };
    rows.push((tr("shortcuts.tabs_range").into(), range("cmd-1", "cmd-0")));
    rows.push((
        tr("shortcuts.workspaces_range").into(),
        range("alt-1", "alt-0"),
    ));
    rows
}

/// 눌린 키 조합에 걸린 동작. 웹뷰가 키보드를 쥐고 있을 때 앱이 대신 찾는다.
/// `mods`는 "cmd"·"shift"·"alt"·"ctrl" 중 눌린 것, `key`는 "b"·"1"·"[" 같은 키.
pub fn find(mods: &[&str], key: &str) -> Option<Box<dyn Action>> {
    find_with(host_keys, mods, key)
}

fn find_with(host_keys: fn(&str) -> String, mods: &[&str], key: &str) -> Option<Box<dyn Action>> {
    // Palette-only rows have an empty binding, and a page sends an empty key for a click or a scroll.
    if key.is_empty() {
        return None;
    }
    let mut wanted: Vec<&str> = mods.to_vec();
    wanted.sort_unstable();
    let matches = |keys: &str| {
        let (mut have, have_key): (Vec<&str>, &str) = match keys.strip_suffix("--") {
            Some(m) => (m.split('-').collect(), "-"),
            None => {
                let mut parts: Vec<&str> = keys.split('-').collect();
                let k = parts.pop().unwrap_or_default();
                (parts, k)
            }
        };
        have.sort_unstable();
        have == wanted && have_key == key
    };
    table()
        .into_iter()
        .map(|s| (host_keys(&s.mac), s.action))
        .chain(extra_bindings().into_iter().map(|(k, a)| (host_keys(k), a)))
        .find(|(keys, _)| matches(keys))
        .map(|(_, action)| action)
}

/// Whether a shortcut may run from a key a page could have faked (a system without separate script
/// worlds): only moving between tabs and workspaces and focusing the address bar. Commit, push,
/// closing, quitting and everything else need a key the app knows the user pressed.
pub fn safe_from_page(action: &dyn Action) -> bool {
    let any = action.as_any();
    any.is::<SelectTab>()
        || any.is::<SelectWorkspace>()
        || any.is::<NextTab>()
        || any.is::<PreviousTab>()
        || any.is::<FocusAddress>()
}

/// 누르고 있는 보조 키(⌘ 또는 ⌥)를 쓰는 동작이면 그 키. 버튼 위 이름표에 쓴다.
/// ⌘를 누르면 ⌘ 조합만, ⌥를 누르면 ⌘ 없는 ⌥ 조합만 보인다.
pub fn held_hint(label: &str, held: &str) -> Option<String> {
    let command = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    };
    hint(label).filter(|keys| keys.contains(held) && (held == command || !keys.contains(command)))
}

/// 보조 키 이름: (명령 키, 옵션 키). 화면에 적는 모양과 같다.
pub fn modifier_names() -> (&'static str, &'static str) {
    if cfg!(target_os = "macos") {
        ("⌘", "⌥")
    } else {
        ("Ctrl", "Alt")
    }
}

/// 한 동작의 화면용 키. 버튼 위에 적는다.
/// 표 밖의 키(터미널의 ⌘C·⌘V 등)를 이 운영체제의 모양으로 적는다. `mac`은 macOS 키.
pub fn keys(mac: &str) -> String {
    display(&host_keys(mac))
}

pub fn hint(label: &str) -> Option<String> {
    table()
        .into_iter()
        .find(|s| s.label == label)
        .map(|s| s.keys())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_keys_cannot_commit_push_or_close() {
        assert!(safe_from_page(&SelectTab(1)));
        assert!(safe_from_page(&FocusAddress));
        for action in [
            Box::new(Commit) as Box<dyn Action>,
            Box::new(Push),
            Box::new(CloseTab),
            Box::new(CloseWorkspace),
            Box::new(Quit),
            Box::new(NewTerminal),
        ] {
            assert!(!safe_from_page(&*action), "{}", action.name());
        }
    }

    #[test]
    fn keys_do_not_collide() {
        // macOS 키와 다른 OS로 바꾼 키 모두 겹치지 않아야 한다.
        for convert in [str::to_owned as fn(&str) -> String, other_os_keys] {
            let mut keys: Vec<String> = table()
                .iter()
                // Palette-only rows have no key.
                .filter(|s| !s.mac.is_empty())
                .map(|s| convert(&s.mac))
                .chain(extra_bindings().iter().map(|(k, _)| convert(k)))
                .collect();
            let count = keys.len();
            keys.sort();
            keys.dedup();
            assert_eq!(keys.len(), count, "단축키가 겹칩니다");
        }
    }

    #[test]
    fn find_keys_follow_the_host_rule() {
        let mac = ["cmd-g", "cmd-shift-g", "cmd-alt-c"];
        for (key, mac) in FIND_KEYS.iter().zip(mac) {
            assert_eq!(*key, host_keys(mac));
        }
    }

    #[test]
    fn every_label_is_unique() {
        let mut labels: Vec<String> = table().into_iter().map(|s| s.label).collect();
        let count = labels.len();
        labels.sort();
        labels.dedup();
        assert_eq!(labels.len(), count);
    }

    #[test]
    fn finds_actions_by_chord() {
        if cfg!(target_os = "macos") {
            assert!(find(&["cmd"], "1").is_some());
            assert!(find(&["shift", "cmd"], "b").is_some());
            assert!(find(&["alt"], "2").is_some());
            assert!(find(&["cmd"], "j").is_none());
            assert!(find(&["cmd"], "\\").is_some());
        }
    }

    #[test]
    fn an_empty_key_runs_nothing_on_any_system() {
        // Windows and Linux share one table.
        for convert in [str::to_owned as fn(&str) -> String, other_os_keys] {
            for held in 0..16 {
                let names = ["cmd", "shift", "alt", "ctrl"].into_iter().enumerate();
                let mods: Vec<&str> = names.filter(|(bit, _)| held & (1 << bit) != 0).map(|(_, m)| m).collect();
                assert!(find_with(convert, &mods, "").is_none(), "{mods:?}");
            }
        }
        assert!(find_with(other_os_keys, &["ctrl"], "1").is_some(), "keys still work");
    }

    #[test]
    fn displays_keys() {
        if cfg!(target_os = "macos") {
            assert_eq!(display("cmd-shift-b"), "⇧⌘B");
            assert_eq!(display("cmd-,"), "⌘,");
            assert_eq!(display("cmd--"), "⌘-");
            assert_eq!(display("cmd-enter"), "⌘↩");
            assert_eq!(display("cmd-alt-p"), "⌥⌘P");
        }
    }
}
