// Windows 릴리스 빌드는 창 앱으로 띄워 뒤에 콘솔 창이 같이 뜨지 않게 한다.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod agent_config;
mod agent_state;
mod ai_edits;
mod app;
mod avatar;
mod browser;
mod browser_data;
mod code_editor;
mod extensions;
mod file_ops;
mod ghostty;
mod git_ops;
mod graph;
mod i18n;
mod icons;
mod ipc;
#[cfg(target_os = "macos")]
mod js_dialogs;
mod logins;
mod logins_view;
mod lsp;
mod menu;
mod menubar;
mod motion;
mod notify;
#[cfg(target_os = "macos")]
mod page_shot;
mod permissions;
#[cfg(unix)]
mod pty_client;
#[cfg(unix)]
#[allow(dead_code)]
mod pty_proto;
mod session;
mod sessions;
mod settings;
mod shortcuts;
mod snippets;
mod subagents;
#[cfg(debug_assertions)]
mod test_input;
mod theme;
mod update;
mod usage;
mod workspace;

use std::path::PathBuf;

use gpui_kit::*;

use app::CozzleApp;

/// 인자로 받은 폴더들을 워크스페이스로 연다. 인자가 없으면 지난 세션을 복원하고,
/// 지난 세션도 없으면 지금 폴더 하나를 연다.
fn workspace_roots() -> Vec<PathBuf> {
    std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .filter_map(|path| path.canonicalize().ok())
        .filter(|path| path.is_dir())
        .collect()
}

/// 개발 실행(`cargo run`)은 .app 번들이 아니라 Dock에 기본 아이콘이 뜬다. 실행 중에 아이콘을 바꿔 준다.
#[cfg(target_os = "macos")]
fn set_dock_icon() {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    static ICON: &[u8] = include_bytes!("../assets/icon/cozzle-512.png");
    // SAFETY: 메인 스레드에서 NSApplication이 만들어진 뒤에 부른다. 이미지는 앱이 끝날 때까지 쓰이므로 해제하지 않는다.
    unsafe {
        let data: *mut AnyObject = msg_send![
            class!(NSData),
            dataWithBytes: ICON.as_ptr().cast::<std::ffi::c_void>(),
            length: ICON.len()
        ];
        let image: *mut AnyObject = msg_send![class!(NSImage), alloc];
        let image: *mut AnyObject = msg_send![image, initWithData: data];
        if image.is_null() {
            return;
        }
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, setApplicationIconImage: image];
    }
}

fn main() {
    let roots = workspace_roots();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            // 화면 글의 언어. 메뉴 막대·창을 그리기 전에 정한다.
            i18n::set(settings::Settings::load().language);
            gpui_kit::init(cx);
            gpui_cn::init(cx);
            motion::sync_reduce_motion(cx);
            // 입력 칸 같은 구성요소도 앱처럼 어두운 색을 쓴다.
            gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, cx);
            // ⌘0은 10번째 탭이라 터미널 글자 크기 되돌리기에서 뺀다.
            let terminal_keys = gpui_cn::terminal::default_key_bindings()
                .into_iter()
                .filter(|binding| !binding.action().name().contains("ResetFontSize"));
            cx.bind_keys(terminal_keys);
            cx.bind_keys(shortcuts::terminal_key_bindings());
            cx.bind_keys(shortcuts::find_key_bindings());
            cx.bind_keys(lsp::key_bindings());
            let bindings = shortcuts::bindings(cx);
            cx.bind_keys(bindings);
            // 편집기 키는 앱 키보다 나중에 걸어 같은 키에서 편집기가 이긴다.
            let editor_keys = code_editor::key_bindings(cx);
            cx.bind_keys(editor_keys);
            code_editor::apply_theme(cx);
            menubar::init(cx);
            // 번들로 돌면 처음 켤 때 운영체제 알림 권한을 묻는다.
            notify::prepare();
            #[cfg(target_os = "macos")]
            set_dock_icon();
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("cozzle".into()),
                    appears_transparent: cfg!(target_os = "macos"),
                    traffic_light_position: Some(point(px(14.), px(13.))),
                }),
                // 제목 표시줄 높이의 탭을 끌 때 창이 딸려오지 않게 운영체제 창 끌기를 끈다.
                // 창 이동은 빈 영역에서 cozzle이 직접 한다(app::window_drag).
                is_movable: !cfg!(target_os = "macos"),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1440.), px(900.)),
                    cx,
                ))),
                ..Default::default()
            };
            // 브라우저 탭의 alert·confirm·prompt를 NSAlert로 띄운다.
            // 지난 세션의 브라우저 탭이 창과 함께 열리므로 창보다 먼저 건다.
            #[cfg(target_os = "macos")]
            js_dialogs::install();
            // 켜 둔 확장을 올린다. 지난 세션의 브라우저 탭보다 먼저.
            extensions::start();
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| CozzleApp::new(roots, window, cx))
            })
            .expect("cozzle 창을 열지 못했습니다");
            // 화면 확인용 입력 주입(디버그)으로 띄우면 앞으로 올리지 않는다. 사용자 입력이 섞이지 않게.
            if !(cfg!(debug_assertions) && std::env::var_os("COZZLE_TEST_INPUT").is_some()) {
                cx.activate(true);
            }
        });
}
