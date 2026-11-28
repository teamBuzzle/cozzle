mod app;
mod browser;
mod graph;
mod menu;
mod sessions;
mod settings;
mod shortcuts;
mod theme;
mod usage;
mod workspace;

use std::path::PathBuf;

use gpui_kit::*;

use app::CozzleApp;

/// 인자로 받은 폴더들을 워크스페이스로 연다. 인자가 없으면 지금 폴더 하나를 연다.
fn workspace_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .filter_map(|path| path.canonicalize().ok())
        .filter(|path| path.is_dir())
        .collect();
    if roots.is_empty() {
        roots.extend(std::env::current_dir().ok());
    }
    roots
}

fn main() {
    let roots = workspace_roots();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            gpui_cn::init(cx);
            // 입력 칸 같은 구성요소도 앱처럼 어두운 색을 쓴다.
            gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, cx);
            // 글자 크기는 Cozzle이 모든 터미널에 함께 맞추고 저장한다. ⌘0은 10번째 탭이다.
            let terminal_keys = gpui_cn::terminal::default_key_bindings()
                .into_iter()
                .filter(|binding| !binding.action().name().contains("FontSize"));
            cx.bind_keys(terminal_keys);
            let bindings = shortcuts::bindings(cx);
            cx.bind_keys(bindings);
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Cozzle".into()),
                    appears_transparent: cfg!(target_os = "macos"),
                    traffic_light_position: Some(point(px(14.), px(13.))),
                }),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1440.), px(900.)),
                    cx,
                ))),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| CozzleApp::new(roots, window, cx))
            })
            .expect("Cozzle 창을 열지 못했습니다");
            cx.activate(true);
        });
}
