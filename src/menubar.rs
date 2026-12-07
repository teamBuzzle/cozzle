//! 운영체제 메뉴 막대(macOS 화면 맨 위). 메뉴 이름과 항목 글자가 모두 여기 있다.
//! 항목 옆 단축키는 `shortcuts`에서 건 키를 gpui가 찾아 적는다.
//! macOS 밖에서는 gpui가 메뉴를 들고만 있고 그리지 않는다.

use gpui_cn::terminal::actions::{DecreaseFontSize, IncreaseFontSize};
use gpui_kit::component::input;
use gpui_kit::*;

use crate::i18n::{tr, tr_args};
use crate::shortcuts::*;

const WIKI: &str = "https://github.com/teamBuzzle/cozzle/wiki";
pub(crate) const NEW_ISSUE: &str = "https://github.com/teamBuzzle/cozzle/issues/new/choose";

/// 창이 없어도 듣는 동작을 걸고 메뉴를 세운다. 단축키를 모두 건 뒤에 부른다.
pub fn init(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &BringAllToFront, cx| cx.activate(true));
    cx.on_action(|_: &OpenWiki, cx| cx.open_url(WIKI));
    cx.on_action(|_: &ReportIssue, cx| cx.open_url(NEW_ISSUE));
    cx.on_action(|_: &Minimize, cx| with_window(cx, |window, _| window.minimize_window()));
    cx.on_action(|_: &Zoom, cx| with_window(cx, |window, _| window.zoom_window()));
    cx.on_action(|_: &ToggleFullScreen, cx| {
        with_window(cx, |window, _| window.toggle_fullscreen())
    });
    cx.on_action(|_: &About, _| about());
    cx.set_menus(menus());
}

/// 화면 언어가 바뀌면 메뉴 글자를 새 언어로 다시 세운다.
pub fn rebuild(cx: &mut App) {
    cx.set_menus(menus());
}

/// 정보 창. macOS 표준 정보 패널에 이름·버전·저작권·저장소 링크를 넘긴다.
/// 그 밖의 운영체제는 아직 정보 창이 없다.
#[cfg(target_os = "macos")]
fn about() {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::NSString;

    const REPO: &str = "https://github.com/teamBuzzle/cozzle";
    let ns = NSString::from_str;
    // SAFETY: 메뉴 동작은 메인 스레드에서 돈다. 만든 객체는 autorelease되거나 패널이 붙잡는다.
    unsafe {
        let url: *mut AnyObject = msg_send![class!(NSURL), URLWithString: &*ns(REPO)];
        let link_key = ns("NSLink");
        let attrs: *mut AnyObject =
            msg_send![class!(NSDictionary), dictionaryWithObject: url, forKey: &*link_key];
        let credits: *mut AnyObject = msg_send![class!(NSAttributedString), alloc];
        let credits: *mut AnyObject =
            msg_send![credits, initWithString: &*ns(REPO), attributes: attrs];
        let keys = [
            ns("ApplicationName"),
            ns("ApplicationVersion"),
            ns("Version"),
            ns("Copyright"),
            ns("Credits"),
            ns("ApplicationIcon"),
        ];
        let values = [
            ns("cozzle"),
            ns(env!("CARGO_PKG_VERSION")),
            ns(""),
            ns(tr("menu.about.copyright")),
        ];
        let key_ptrs: Vec<*const AnyObject> = keys
            .iter()
            .map(|k| (&**k as *const NSString).cast())
            .collect();
        let mut value_ptrs: Vec<*const AnyObject> = values
            .iter()
            .map(|v| (&**v as *const NSString).cast())
            .collect();
        value_ptrs.push(credits);
        // 번들 없이 띄우면 패널이 폴더 아이콘을 쓴다. main이 Dock에 건 아이콘을 넘긴다.
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let icon: *mut AnyObject = msg_send![app, applicationIconImage];
        if !icon.is_null() {
            value_ptrs.push(icon);
        }
        let options: *mut AnyObject = msg_send![
            class!(NSDictionary),
            dictionaryWithObjects: value_ptrs.as_ptr(),
            forKeys: key_ptrs.as_ptr(),
            // 아이콘을 못 얻었으면 마지막 키(아이콘)를 뺀다.
            count: value_ptrs.len()
        ];
        let _: () = msg_send![app, orderFrontStandardAboutPanelWithOptions: options];
        let _: () = msg_send![credits, release];
    }
}

#[cfg(not(target_os = "macos"))]
fn about() {}

fn with_window(cx: &mut App, f: impl FnOnce(&mut Window, &mut App)) {
    if let Some(window) = cx.active_window() {
        window.update(cx, |_, window, cx| f(window, cx)).ok();
    }
}

fn menus() -> Vec<Menu> {
    use MenuItem as I;
    let sep = I::separator;
    let tabs = (0..9).map(|i| {
        I::action(
            tr_args("shortcuts.select_tab", &[("n", &(i + 1))]),
            SelectTab(i),
        )
    });
    vec![
        // 첫 메뉴 이름은 macOS가 앱 이름으로 바꿔 적는다.
        Menu::new("cozzle").items([
            I::action(tr("menu.app.about"), About),
            I::action(tr("menu.app.check_updates"), crate::update::CheckForUpdates),
            sep(),
            I::action(tr("menu.app.settings"), ShowSettings),
            sep(),
            I::os_submenu(tr("menu.app.services"), SystemMenuType::Services),
            sep(),
            I::action(tr("shortcuts.hide"), Hide),
            I::action(tr("shortcuts.hide_others"), HideOthers),
            I::action(tr("menu.app.show_all"), ShowAll),
            sep(),
            I::action(tr("shortcuts.quit"), Quit),
        ]),
        Menu::new(tr("menu.file.title")).items([
            I::action(tr("menu.file.new_terminal_tab"), NewTerminal),
            I::action(tr("shortcuts.new_browser_tab"), NewBrowser),
            I::action(tr("shortcuts.new_graph_tab"), NewGraph),
            sep(),
            I::action(tr("menu.file.open_workspace"), NewWorkspace),
            I::action(tr("shortcuts.open_remote"), OpenRemote),
            I::action(tr("shortcuts.close_workspace"), CloseWorkspace),
            sep(),
            I::action(tr("common.save"), SaveFile),
            sep(),
            I::action(tr("common.close_tab"), CloseTab),
        ]),
        // 웹뷰는 cut: 같은 표준 명령을 직접 받고, 터미널·입력 칸은 gpui 동작으로 받는다.
        Menu::new(tr("menu.edit.title")).items([
            I::os_action(tr("menu.edit.undo"), input::Undo, OsAction::Undo),
            I::os_action(tr("menu.edit.redo"), input::Redo, OsAction::Redo),
            sep(),
            I::os_action(tr("menu.edit.cut"), input::Cut, OsAction::Cut),
            I::os_action(tr("common.copy"), input::Copy, OsAction::Copy),
            I::os_action(tr("common.paste"), input::Paste, OsAction::Paste),
            I::os_action(
                tr("common.select_all"),
                input::SelectAll,
                OsAction::SelectAll,
            ),
            sep(),
            I::action(tr("menu.edit.find"), input::Search),
            I::action(tr("menu.edit.replace"), input::Replace),
        ]),
        Menu::new(tr("menu.view.title")).items([
            I::action(tr("shortcuts.command_palette"), CommandPalette),
            sep(),
            I::action(tr("shortcuts.toggle_sidebar"), ToggleSidebar),
            I::action(tr("shortcuts.toggle_inspector"), ToggleInspector),
            I::action(tr("shortcuts.toggle_workspace"), ToggleWorkspace),
            I::action(tr("shortcuts.toggle_split"), ToggleSplit),
            I::action(tr("shortcuts.split_right"), SplitRight),
            I::action(tr("shortcuts.split_down"), SplitDown),
            I::action(tr("shortcuts.focus_left_pane"), FocusLeftPane),
            I::action(tr("shortcuts.focus_right_pane"), FocusRightPane),
            sep(),
            I::action(tr("shortcuts.show_files"), ShowFiles),
            I::action(tr("shortcuts.show_source_control"), ShowSourceControl),
            I::action(tr("shortcuts.show_search"), ShowSearch),
            I::action(tr("shortcuts.show_agent"), ShowAgent),
            I::action(tr("shortcuts.show_notifications"), ShowNotifications),
            sep(),
            I::action(tr("menu.view.font_larger"), IncreaseFontSize),
            I::action(tr("menu.view.font_smaller"), DecreaseFontSize),
            // 전체 화면 항목은 macOS가 이 메뉴 끝에 스스로 붙인다.
        ]),
        Menu::new(tr("menu.go.title")).items([
            I::action(tr("shortcuts.next_tab"), NextTab),
            I::action(tr("shortcuts.previous_tab"), PreviousTab),
            I::submenu(Menu::new(tr("menu.go.tabs")).items(tabs)),
            sep(),
            I::action(tr("shortcuts.duplicate_tab"), DuplicateTab),
            I::action(tr("shortcuts.rename_tab"), RenameTab),
            sep(),
            I::action(tr("shortcuts.go_back"), GoBack),
            I::action(tr("shortcuts.go_forward"), GoForward),
            I::action(tr("shortcuts.reload"), Reload),
            I::action(tr("shortcuts.focus_address"), FocusAddress),
            I::action(tr("shortcuts.cycle_device"), CycleDevice),
        ]),
        Menu::new(tr("menu.window.title")).items([
            I::action(tr("menu.window.minimize"), Minimize),
            I::action(tr("menu.window.zoom"), Zoom),
            sep(),
            I::action(tr("menu.window.bring_all_to_front"), BringAllToFront),
        ]),
        Menu::new(tr("menu.help.title")).items([
            I::action(tr("menu.help.wiki"), OpenWiki),
            I::action(tr("menu.help.report_issue"), ReportIssue),
            sep(),
            I::action(tr("menu.help.shortcuts"), ShowShortcuts),
        ]),
    ]
}
