// The Windows release build is a windowed app, so no console window opens behind it. The test program
// stays a console one: `background::tests` starts it to see what console a child gets.
#![cfg_attr(all(windows, not(debug_assertions), not(test)), windows_subsystem = "windows")]
// Code behind macOS-only features (browser dialogs, containers, remote control paths) is unused on
// Linux and Windows; CI runs Clippy with -D warnings on all three.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]
// Tests start their helper programs directly (see clippy.toml).
#![cfg_attr(test, allow(clippy::disallowed_methods))]

// 앱은 답하기만 쓰고, 훅 입력 줄이기는 cozzle-cli가 쓴다.
#[allow(dead_code)]
mod agent_ask;
mod agent_bin;
mod agent_cli;
mod agent_config;
mod agent_files;
// The app writes only the Gemini CLI extension's hooks; `cozzle` uses the rest.
#[allow(dead_code)]
mod agent_hooks;
// 플러그인·짧은 안내는 `cozzle` 명령만 쓴다.
#[allow(dead_code)]
mod agent_skill;
mod cli_usage;
mod agent_mode;
mod agent_state;
mod ai_edits;
mod audit;
mod app;
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod app_borrow;
#[cfg(target_os = "macos")]
mod app_messages_mac;
#[cfg(target_os = "windows")]
mod app_messages_win;
mod as_shown;
mod checkpoints;
mod avatar;
mod background;
mod blame;
mod browser;
mod browser_data;
mod browser_session;
mod browser_design;
#[cfg(target_os = "macos")]
mod browser_nav;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod browser_popup;
#[cfg(target_os = "macos")]
mod browser_world;
// Its protocol parsing is tested on every system.
#[cfg(any(target_os = "windows", chromium, test))]
#[cfg_attr(not(any(target_os = "windows", chromium)), allow(dead_code))]
mod browser_devtools;
#[cfg(target_os = "windows")]
mod browser_world_win;
// Tests of the pure parts run on every system.
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod browser_world_gtk;
// Its tests need no engine, so they run in every build.
#[cfg(any(chromium, all(test, target_os = "macos")))]
#[cfg_attr(not(chromium), allow(dead_code))]
mod cef_clones;
#[cfg(chromium)]
mod cef_runtime;
#[cfg(chromium)]
mod cef_store;
mod chromium_engine;
mod code_editor;
mod dap;
mod editor_agent;
mod conflicts;
mod crash;
mod container;
#[cfg(any(not(target_os = "macos"), test))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod cookie_key;
mod ext_consent;
mod ext_zip;
mod extensions;
#[cfg(target_os = "windows")]
mod extensions_win;
mod file_ops;
mod forge;
mod ghostty;
mod git_gutter;
mod git_guard;
mod git_ops;
mod gitea;
mod github;
mod gitlab;
mod goto;
mod graph;
mod i18n;
mod icons;
mod ipc;
mod js_dialogs;
#[cfg(target_os = "windows")]
mod js_dialogs_win;
mod input_method;
mod key_hints;
mod key_route;
mod logins;
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod login_vault;
mod logins_view;
mod linked_pages;
mod lsp;
mod media;
mod media_edit;
mod media_edit_heif;
mod media_edit_video;
mod media_meta;
mod media_player;
mod media_profile;
mod media_svg;
mod media_video;
mod media_view;
mod menu;
mod menubar;
mod motion;
mod notify;
mod page_shot;
mod pane_tree;
mod permissions;
mod policy;
// 앱은 상태 이름만 쓰고, 출력에서 찾기는 터미널 호스트(cozzle-cli)가 한다.
#[allow(dead_code)]
mod program_status;
mod press_watch;
mod process_info;
mod proxy;
mod pty_client;
#[allow(dead_code)]
mod pty_proto;
// 앱은 환경 변수 이름만 쓰고, 나머지는 cozzle-cli가 쓴다.
#[allow(dead_code)]
mod rebase_todo;
#[cfg(target_os = "windows")]
mod recycle_win;
mod remote;
mod remote_fs;
mod scm;
mod search;
mod session;
#[cfg(any(not(target_os = "macos"), test))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod session_cookies;
mod session_db;
mod sessions;
mod settings;
mod shell_front;
mod shortcuts;
mod safe_dir;
mod sftp;
mod sftp_session;
mod sftp_transfer;
mod sftp_view;
mod ssh_auth;
mod ssh_kind;
mod ssh_known;
mod ssh_logins;
mod ssh_logins_view;
mod ssh_peer;
mod snippets;
mod subagents;
mod syntax;
mod term_activity;
#[cfg(test)]
mod test_home;
#[cfg(all(test, unix))]
mod test_sshd;
#[cfg(debug_assertions)]
mod test_input;
mod theme;
mod update;
mod usage;
mod vim;
mod webmcp;
mod webmcp_form;
mod workspace;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod webkit_env;
mod worktree;

use std::path::PathBuf;

use gpui_kit::*;

use app::CozzleApp;

/// 인자로 받은 폴더들을 워크스페이스로 연다. 인자가 없으면 지난 세션을 복원하고,
/// 지난 세션도 없으면 지금 폴더 하나를 연다.
fn workspace_roots() -> Vec<PathBuf> {
    std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .filter_map(|path| dunce::canonicalize(&path).ok())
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

/// 다른 에이전트 세션 안에서 cozzle을 켜면 물려받는 그 세션의 표시·연결 값.
/// 남겨 두면 cozzle 터미널의 Claude Code가 자기를 하위 세션으로 여겨 기록을 남기지 않고, 연결 토큰도 새 나간다.
fn inherited_agent_var(name: &str) -> bool {
    // 사용자가 일부러 주는 설정 값(`CLAUDE_CODE_DISABLE_1M_CONTEXT` 등)은 두고 세션 표시만 지운다.
    matches!(
        name,
        "CLAUDECODE"
            | "CLAUDE_PID"
            | "CLAUDE_EFFORT"
            | "CLAUDE_CODE_ENTRYPOINT"
            | "CLAUDE_CODE_EXECPATH"
            | "CLAUDE_CODE_SESSION_ID"
            | "CLAUDE_CODE_SESSION_ATTENDED"
            | "CLAUDE_CODE_CHILD_SESSION"
            | "CLAUDE_CODE_CHILD_NOTES_DIR"
            | "CLAUDE_CODE_MESSAGING_TOKEN"
            | "CLAUDE_CODE_MESSAGING_SOCKET"
            // cozzle 터미널에서 cozzle을 켜면 바깥 터미널 번호가 앱 안 터미널에 새어 엉뚱한 탭을 가리킨다.
            | "COZZLE_TERM"
    )
}

/// 지난번 창 자리·모양. 그 자리가 지금 연결된 화면과 겹치지 않으면(모니터를 뺐을 때) 쓰지 않는다.
fn restored_bounds(cx: &gpui_kit::App) -> Option<WindowBounds> {
    let w = session::load()?.window?;
    let bounds = Bounds::new(point(px(w.x), px(w.y)), size(px(w.width), px(w.height)));
    let visible = cx.displays().iter().any(|d| {
        let screen = d.bounds();
        screen.intersects(&bounds)
    });
    if !visible {
        return None;
    }
    Some(match w.mode {
        "maximized" => WindowBounds::Maximized(bounds),
        "fullscreen" => WindowBounds::Fullscreen(bounds),
        _ => WindowBounds::Windowed(bounds),
    })
}

fn main() {
    if std::env::args_os().nth(1).is_some_and(|arg| arg == media_svg::ARG) {
        media_svg::run();
    }
    // First, so a panic anywhere after this leaves a local report.
    crash::install("app");
    // Windows started this for a toast click: the running app takes it, or this starts cozzle as usual.
    #[cfg(windows)]
    {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if let [flag, link] = args.as_slice()
            && flag == notify::windows::ARG
            && notify::windows::forward(link)
        {
            return;
        }
    }
    // Only on Windows does an update move the running programs aside.
    if cfg!(windows) {
        update::finish_cut_off_update();
    }
    // 스레드가 생기기 전에 지운다. 터미널·다시 켜기·자식 프로세스 모두 여기서 환경을 물려받는다.
    for (name, _) in std::env::vars_os() {
        if name.to_str().is_some_and(inherited_agent_var) {
            // SAFETY: 아직 다른 스레드가 없다.
            unsafe { std::env::remove_var(&name) };
        }
    }
    // Needs a process with one thread and the final environment.
    #[cfg(chromium)]
    cef_runtime::preload();
    #[cfg(target_os = "linux")]
    webkit_env::apply(settings::Settings::load().browser_safe_rendering);
    // Before any saved-login secret can be in memory.
    #[cfg(target_os = "linux")]
    login_vault::harden_process();
    // After the environment is final: this starts a thread.
    #[cfg(not(target_os = "macos"))]
    login_vault::watch();
    let roots = workspace_roots();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            // Before anything can make a web view.
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            app_borrow::install(cx);
            #[cfg(target_os = "windows")]
            app_messages_win::install();
            #[cfg(target_os = "macos")]
            app_messages_mac::install();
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
            cx.bind_keys(shortcuts::commit_box_key_bindings());
            code_editor::apply_theme(cx);
            syntax::register();
            menubar::init(cx);
            // 번들로 돌면 처음 켤 때 운영체제 알림 권한을 묻는다.
            notify::prepare();
            // The worktree menu and the editor look for programs on the login shell's PATH.
            lsp::servers::warm();
            #[cfg(windows)]
            notify::windows::register();
            #[cfg(target_os = "macos")]
            set_dock_icon();
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("cozzle".into()),
                    appears_transparent: cfg!(target_os = "macos"),
                    traffic_light_position: Some(point(px(12.), px(9.))),
                }),
                // 제목 표시줄 높이의 탭을 끌 때 창이 딸려오지 않게 운영체제 창 끌기를 끈다.
                // 창 이동은 빈 영역에서 cozzle이 직접 한다(app::window_drag).
                is_movable: !cfg!(target_os = "macos"),
                window_bounds: Some(restored_bounds(cx).unwrap_or_else(|| {
                    WindowBounds::Windowed(Bounds::centered(None, size(px(1440.), px(900.)), cx))
                })),
                ..Default::default()
            };
            // 브라우저 탭의 alert·confirm·prompt를 NSAlert로 띄운다.
            // 지난 세션의 브라우저 탭이 창과 함께 열리므로 창보다 먼저 건다.
            #[cfg(target_os = "macos")]
            js_dialogs::install();
            // 페이지가 사용자 키 입력을 가져가는 것은 사용자가 그 페이지를 누를 때만 허락한다.
            #[cfg(target_os = "macos")]
            browser::install_focus_guard();
            // 앱 화면에서 시작한 끌기(나눠 보기 경계·탭)가 브라우저 칸 위에서도 이어지게 하고,
            // ⌥+숫자는 입력기보다 먼저 받는다(key_route).
            #[cfg(target_os = "macos")]
            browser::install_drag_guard();
            #[cfg(target_os = "macos")]
            {
                input_method::source_changed();
                cx.on_keyboard_layout_change(|_| input_method::source_changed()).detach();
            }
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

#[cfg(test)]
mod env_tests {
    #[test]
    fn drops_only_inherited_agent_session_vars() {
        for name in [
            "CLAUDECODE",
            "CLAUDE_CODE_CHILD_SESSION",
            "CLAUDE_CODE_MESSAGING_TOKEN",
            "CLAUDE_PID",
            "COZZLE_TERM",
        ] {
            assert!(super::inherited_agent_var(name), "{name}");
        }
        for name in [
            "CLAUDE_CONFIG_DIR",
            "CLAUDE_CODE_DISABLE_1M_CONTEXT",
            "PATH",
            "CODEX_HOME",
        ] {
            assert!(!super::inherited_agent_var(name), "{name}");
        }
    }
}
