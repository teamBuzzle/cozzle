//! 운영체제 메뉴 막대(macOS 화면 맨 위). 메뉴 이름과 항목 글자가 모두 여기 있다.
//! 항목 옆 단축키는 `shortcuts`에서 건 키를 gpui가 찾아 적는다.
//! macOS 밖에서는 gpui가 메뉴를 들고만 있고 그리지 않는다.

use gpui_cn::terminal::actions::{DecreaseFontSize, IncreaseFontSize};
use gpui_kit::component::input;
use gpui_kit::*;

use crate::shortcuts::*;

const WIKI: &str = "https://github.com/teamBuzzle/cozzle/wiki";
const NEW_ISSUE: &str = "https://github.com/teamBuzzle/cozzle/issues/new/choose";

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
            ns("Cozzle"),
            ns(env!("CARGO_PKG_VERSION")),
            ns(""),
            ns("© team Buzzle · MIT 라이선스"),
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
    let tabs = (0..9).map(|i| I::action(format!("{}번째 탭", i + 1), SelectTab(i)));
    vec![
        // 첫 메뉴 이름은 macOS가 앱 이름으로 바꿔 적는다.
        Menu::new("Cozzle").items([
            I::action("Cozzle에 관하여", About),
            I::action("업데이트 확인…", crate::update::CheckForUpdates),
            sep(),
            I::action("설정…", ShowSettings),
            sep(),
            I::os_submenu("서비스", SystemMenuType::Services),
            sep(),
            I::action("Cozzle 가리기", Hide),
            I::action("기타 가리기", HideOthers),
            I::action("모두 보기", ShowAll),
            sep(),
            I::action("Cozzle 종료", Quit),
        ]),
        Menu::new("파일").items([
            I::action("새 터미널 탭", NewTerminal),
            I::action("새 브라우저 탭", NewBrowser),
            I::action("새 Git 그래프 탭", NewGraph),
            sep(),
            I::action("워크스페이스 열기…", NewWorkspace),
            I::action("워크스페이스 닫기", CloseWorkspace),
            sep(),
            I::action("저장", SaveFile),
            sep(),
            I::action("탭 닫기", CloseTab),
        ]),
        // 웹뷰는 cut: 같은 표준 명령을 직접 받고, 터미널·입력 칸은 gpui 동작으로 받는다.
        Menu::new("편집").items([
            I::os_action("실행 취소", input::Undo, OsAction::Undo),
            I::os_action("다시 실행", input::Redo, OsAction::Redo),
            sep(),
            I::os_action("잘라내기", input::Cut, OsAction::Cut),
            I::os_action("복사", input::Copy, OsAction::Copy),
            I::os_action("붙여넣기", input::Paste, OsAction::Paste),
            I::os_action("모두 선택", input::SelectAll, OsAction::SelectAll),
            sep(),
            I::action("찾기", input::Search),
            I::action("찾아 바꾸기", input::Replace),
        ]),
        Menu::new("보기").items([
            I::action("명령 팔레트", CommandPalette),
            sep(),
            I::action("왼쪽 사이드바 접기·펴기", ToggleSidebar),
            I::action("오른쪽 패널 접기·펴기", ToggleInspector),
            I::action("워크스페이스 접기·펴기", ToggleWorkspace),
            I::action("화면 나누기·합치기", ToggleSplit),
            I::action("왼쪽(위) 칸으로", FocusLeftPane),
            I::action("오른쪽(아래) 칸으로", FocusRightPane),
            sep(),
            I::action("파일", ShowFiles),
            I::action("소스 제어", ShowSourceControl),
            I::action("검색", ShowSearch),
            I::action("에이전트", ShowAgent),
            I::action("알림", ShowNotifications),
            sep(),
            I::action("터미널 글자 크게", IncreaseFontSize),
            I::action("터미널 글자 작게", DecreaseFontSize),
            // 전체 화면 항목은 macOS가 이 메뉴 끝에 스스로 붙인다.
        ]),
        Menu::new("이동").items([
            I::action("다음 탭", NextTab),
            I::action("이전 탭", PreviousTab),
            I::submenu(Menu::new("탭으로 가기").items(tabs)),
            sep(),
            I::action("탭 복제", DuplicateTab),
            I::action("탭 이름 바꾸기", RenameTab),
            sep(),
            I::action("브라우저 뒤로", GoBack),
            I::action("브라우저 앞으로", GoForward),
            I::action("브라우저 새로 고침", Reload),
            I::action("브라우저 주소 칸", FocusAddress),
            I::action("브라우저 화면 크기 바꾸기", CycleDevice),
        ]),
        Menu::new("창").items([
            I::action("최소화", Minimize),
            I::action("확대/축소", Zoom),
            sep(),
            I::action("모두 앞으로 가져오기", BringAllToFront),
        ]),
        Menu::new("도움말").items([
            I::action("Cozzle 위키", OpenWiki),
            I::action("문제 제보…", ReportIssue),
            sep(),
            I::action("단축키 보기", ShowShortcuts),
        ]),
    ]
}
