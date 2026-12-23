//! 화면 확인용 입력 주입. 디버그 빌드에서만 들어간다.
//!
//! `COZZLE_TEST_INPUT=<파일>`로 켜면 그 파일에 덧붙는 줄을 읽어 창에 마우스·키 입력을 넣는다.
//! 사용자 커서나 다른 앱을 건드리지 않고 창 안의 끌기·우클릭·단축키를 확인하려고 둔다.
//!
//! 줄 형식(좌표는 창 안 포인트):
//! - `move x y` 누르지 않고 움직이기
//! - `down x y` / `up x y` 왼쪽 버튼, `rdown x y` / `rup x y` 오른쪽 버튼. 끝에 `cmd`를 붙이면 ⌘와 함께(`shift`면 Shift와 함께); `double` makes it the second click of a double-click
//! - `drag x1 y1 x2 y2 steps` 누른 채 프레임마다 한 걸음씩 움직이기
//! - `key cmd-\` 키 누르기
//! - `type 글` 글자를 차례로 입력하기
//! - `ime-mark text` / `ime-commit text` (macOS) what an input method sends the focused view: composed text (empty ends it) / committed text
//! - `page-click x y [text]` (macOS) a left click given straight to the native view there, then committed text. AppKit keeps `os-down` and the keyboard from a page while the window is in the background
//! - `os-key letter code` (macOS) a key press put into the app's event queue, with its virtual key code
//! - `page-keyboard x y` (macOS) make the page there first responder, the step of a click that AppKit leaves out
//!   while the app is in the background
//! - `drop-keyboard` (macOS) leave the keyboard to the window itself, as hiding the view that has it does
//! - `leave-notice x y` (macOS) from now on, AppKit has a message for the window each time the page there is taken out of
//!   it (`app_messages_mac`)
//! - `latin-only on|off` (macOS) limit the app to Latin input sources, as a web engine does for a password field
//! - `load-html url file` (macOS) show the file in the active browser tab as if `url` had served it
//! - `wait ms` 쉬기
//! - `open path [line]` open a file in an editor tab
//! - `sh 명령` 셸 명령 실행
//! - `dump 파일` 화면 상태를 JSON으로 파일에 쓰기(화면을 찍지 않고 확인하려고). 서브에이전트 탭·목록은 `subagents`에
//! - `crash-test panic` / `crash-test hang ms` panic on a new thread / block the UI thread for ms (crash and hang reports)
//! - `draw` 한 프레임 그리기. 창이 가려져 있으면 운영체제가 그리기를 미뤄 배치·스크롤 값이 묵는다.
//! - `scroll x y n` 그 자리에서 휠을 n줄 굴리기(양수면 위로)
//! - `scroll-log dy` / `jump-bottom` 보는 서브에이전트 진행 탭을 dy 포인트 굴리기(양수면 위로) / "맨 아래로" 누르기
//! - `open-subagent 이름` 사이드바 서브에이전트 줄 누르기(리더 옆 칸에 보인다)
//! - `split-tab 탭id right|down` 탭 메뉴의 오른쪽·아래에 나눠 보기 누르기
//! - `open-vault file` create or unlock the login vault (Windows and Linux) with the password in that file
//! - `lock-vault` lock it
//! - `ssh-row test|connect name` press that button in the login's row in Settings > SSH logins; `dump` has the results in `ssh_tests`
//! - `save-login` press Save on the save bar of the browser tab in front
//! - `dump-graph 경로` 보는 그래프 탭의 상태를 JSON으로 써 두기(화면을 찍지 않고 확인하려고)
//! - `menu-pick 이름표` 열린 우클릭 메뉴에서 그 이름표의 항목 누르기
//! - `graph-click 단추` 그래프 탭 툴바 단추(fetch·pull·push…)나 confirm·cancel·name-go 누르기
//! - `dump-restore 파일` 업데이트 복원 상태(탭·터미널 보이는 줄·앞 프로그램·편집 글·업데이트 카드)를 JSON으로 쓰기
//! - `pan x y 픽셀` 그 자리에서 트랙패드로 픽셀만큼 굴리기(양수면 위로)
//! - `hpan x y px` swipe sideways on the trackpad at that point (positive moves the content right)
//! - `dump-files 파일` 파일 목록 줄의 상태 글자·점·도움말을 JSON으로 남기기
//! - `dump-menu 파일` 열린 우클릭 메뉴 항목과 터미널의 고른 글을 JSON으로 남기기
//! - `shot 파일` 창이 그린 한 프레임을 PNG로 쓰기(`shot` 기능으로 빌드했을 때만, 화면 녹화 없이)
//! - `os-move x y` / `os-down x y` / `os-drag x1 y1 x2 y2 steps` / `os-up x y` / `os-rdown x y` / `os-rup x y`(macOS) 운영체제 마우스 이벤트를
//!   앱 이벤트 대기열에 넣기(NSApplication → NSWindow `sendEvent:` → 뷰). 위 `down`·`drag`는 gpui에 바로 넣어
//!   AppKit·gpui 창이 이벤트를 웹뷰 같은 운영체제 뷰와 나누는 단계를 건너뛴다. 실제 마우스와 같은 길로 확인할 때
//!   쓴다. 사용자 커서·다른 앱은 건드리지 않는다. 누름 자리 맨 위 뷰를 로그에 `os-down`으로 적는다

use std::time::Duration;

use gpui_kit::*;

use crate::app::CozzleApp;

pub fn start(window: &mut Window, cx: &mut Context<CozzleApp>) {
    // 릴리스 빌드에서는 환경 변수가 있어도 켜지 않는다(셸 명령까지 실행하는 훅이라).
    if !cfg!(debug_assertions) {
        return;
    }
    let Some(path) = std::env::var_os("COZZLE_TEST_INPUT") else {
        return;
    };
    cx.spawn_in(window, async move |this, cx| {
        let mut done = 0;
        let mut pressed: Option<MouseButton> = None;
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let lines: Vec<String> = text.lines().skip(done).map(str::to_owned).collect();
            done += lines.len();
            for line in lines {
                let words: Vec<&str> = line.split_whitespace().collect();
                let num = |i: usize| {
                    words
                        .get(i)
                        .and_then(|w| w.parse::<f32>().ok())
                        .unwrap_or(0.)
                };
                let at = |i: usize| point(px(num(i)), px(num(i + 1)));
                let held = || Modifiers {
                    platform: words.get(3) == Some(&"cmd"),
                    shift: words.get(3) == Some(&"shift"),
                    ..Default::default()
                };
                let mut events = Vec::new();
                let started = std::time::Instant::now();
                match words.first().copied() {
                    Some("wait") => {
                        cx.background_executor()
                            .timer(Duration::from_millis(num(1) as u64))
                            .await;
                    }
                    Some("dump") => {
                        let target = line[4..].trim().to_owned();
                        let dumped = cx.update(|window, cx| {
                            let selected = gpui_kit::base::TextSelection::selected_text(window, cx);
                            this.read_with(cx, |app, cx| {
                                let mut state = app.test_dump(window, cx);
                                let mut sub = app.subagent_dump(cx);
                                sub["selected_text"] = selected.into();
                                state["subagents"] = sub;
                                #[cfg(debug_assertions)]
                                {
                                    state["ext_agree"] = serde_json::json!(crate::extensions::agree_at());
                                    state["ssh_tests"] = app.ssh_panel.read(cx).debug_tests();
                                }
                                state
                            })
                        });
                        let Ok(Ok(state)) = dumped else { return };
                        // 다 쓴 뒤 이름을 바꿔, 파일이 생기기를 기다리는 스크립트가 반쯤 쓴 글을 읽지 않게 한다.
                        let part = format!("{target}.part");
                        if std::fs::write(&part, state.to_string()).is_ok() {
                            let _ = std::fs::rename(&part, &target);
                        }
                    }
                    Some("dump-restore") => {
                        let path = line["dump-restore".len()..].trim().to_owned();
                        // 그리지 않는(가려진) 창의 터미널도 새 화면을 내게 하고 잠깐 기다린다.
                        let _ = this.update(cx, |app, cx| app.debug_refresh(cx));
                        cx.background_executor()
                            .timer(Duration::from_millis(300))
                            .await;
                        let state = this.update(cx, |app, cx| app.restore_dump(cx));
                        if let Ok(state) = state {
                            let _ = std::fs::write(path, state.to_string());
                        }
                    }
                    // 화면을 녹화하지 않는다. 창이 그린 장면을 다시 그려(화면에 내보내지 않고) 그 픽셀을 PNG로 쓴다.
                    #[cfg(feature = "shot")]
                    Some("shot") => {
                        let target = line["shot".len()..].trim().to_owned();
                        let shot = cx.update(|window, cx| {
                            window.draw(cx).clear(cx);
                            window.render_to_image()
                        });
                        match shot {
                            Ok(Ok(image)) => match image.save(&target) {
                                Ok(()) => {
                                    eprintln!("shot {target}: {}x{}", image.width(), image.height())
                                }
                                Err(err) => eprintln!("shot {target}: {err}"),
                            },
                            Ok(Err(err)) => eprintln!("shot {target}: {err}"),
                            Err(err) => eprintln!("shot {target}: {err}"),
                        }
                    }
                    // Debug only: checks the crash and hang reports (crash.rs).
                    Some("crash-test") => match words.get(1).copied() {
                        // On its own thread: the app keeps running, and no system crash dialog opens.
                        Some("panic") => {
                            let _ = std::thread::Builder::new()
                                .name("crash-test".into())
                                .spawn(|| panic!("crash-test panic"));
                        }
                        Some("hang") => {
                            let ms = num(2) as u64;
                            let _ = cx.update(|_, _| std::thread::sleep(Duration::from_millis(ms)));
                        }
                        other => eprintln!("crash-test: unknown {other:?}"),
                    },
                    Some("draw") => {
                        let _ = cx.update(|window, cx| window.draw(cx).clear(cx));
                    }
                    Some(word @ ("scroll-log" | "jump-bottom")) => {
                        let dy = (word == "scroll-log").then(|| num(1));
                        let _ = cx.update(|_, cx| {
                            this.update(cx, |app, cx| app.debug_scroll_log(dy, cx))
                        });
                    }
                    Some("open-subagent") => {
                        let name = words[1..].join(" ");
                        let _ = cx.update(|window, cx| {
                            this.update(cx, |app, cx| app.open_subagent_named(&name, window, cx))
                        });
                    }
                    Some("split-tab") => {
                        let id = words.get(1).and_then(|w| w.parse().ok()).unwrap_or(0);
                        let down = words.get(2) == Some(&"down");
                        let _ = cx.update(|window, cx| {
                            this.update(cx, |app, cx| app.debug_split_tab(id, down, window, cx))
                        });
                    }
                    Some("scroll") => events.push(PlatformInput::Scroll(ScrollEvent {
                        position: at(1),
                        delta: ScrollDelta::Lines(point(0., num(3))),
                        ..Default::default()
                    })),
                    Some("graph-click") => {
                        let id = line["graph-click".len()..].trim().to_owned();
                        let clicked = cx.update(|window, cx| {
                            this.update(cx, |app, cx| app.debug_graph_click(&id, window, cx))
                        });
                        eprintln!("graph-click {id}: {clicked:?}");
                    }
                    Some("menu-pick") => {
                        let label = line["menu-pick".len()..].trim().to_owned();
                        let picked = cx.update(|window, cx| {
                            this.update(cx, |app, cx| app.pick_menu(&label, window, cx))
                        });
                        eprintln!("menu-pick {label}: {picked:?}");
                    }
                    // Creates or unlocks the login vault (Windows and Linux) with the password in that file.
                    Some("open-vault") => {
                        let file = line["open-vault".len()..].trim().to_owned();
                        let opened = cx.background_executor().spawn(async move {
                            let vault = crate::login_vault::shared();
                            let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
                            if vault.exists() { vault.unlock(text.trim()) } else { vault.create(text.trim()) }
                        });
                        eprintln!("open-vault: {:?}", opened.await);
                    }
                    Some("lock-vault") => crate::login_vault::shared().lock(),
                    #[cfg(debug_assertions)]
                    Some("ssh-row") => {
                        let (action, name) = (words.get(1).copied().unwrap_or_default(), words.get(2..).unwrap_or_default().join(" "));
                        let _ = this.update(cx, |app, cx| {
                            app.ssh_panel.update(cx, |panel, cx| panel.debug_press(action, &name, cx));
                        });
                    }
                    Some("save-login") => {
                        let _ = this.update(cx, |app, cx| {
                            if let Some(browser) = app.active_browser() {
                                browser.update(cx, |b, cx| b.save_offered(cx));
                            }
                        });
                    }
                    Some("dump-graph") => {
                        let target = line["dump-graph".len()..].trim().to_owned();
                        let state = this.update(cx, |app, cx| app.debug_state(cx));
                        let Ok(state) = state else { return };
                        let text = serde_json::to_string_pretty(&state).unwrap_or_default();
                        let _ = std::fs::write(target, text);
                    }
                    Some("open") => {
                        let path = words.get(1).map(std::path::PathBuf::from).unwrap_or_default();
                        let line = words.get(2).and_then(|w| w.parse().ok());
                        let opened = cx.update(|window, cx| {
                            this.update(cx, |app, cx| app.open_file(&path, line, false, window, cx))
                        });
                        eprintln!("open {}: {opened:?}", path.display());
                    }
                    Some("sh") => {
                        let command = line[2..].trim().to_owned();
                        #[allow(clippy::disallowed_methods, reason = "debug builds only")]
                        let _ = std::process::Command::new("sh")
                            .arg("-c")
                            .arg(command)
                            .status();
                    }
                    // 글자 입력은 키 이벤트로는 들어가지 않아(운영체제 입력기가 넣는다) 글쇠마다 입력으로 넣는다.
                    Some("type") => {
                        let text = line[4..].trim_start().to_owned();
                        let sent = cx.update(|window, cx| {
                            for ch in text.chars() {
                                let key: String = if ch == ' ' {
                                    "space".into()
                                } else {
                                    ch.to_string()
                                };
                                let key: &'static str = Box::leak(key.into_boxed_str());
                                if let Ok(keystroke) = Keystroke::parse(key) {
                                    window.dispatch_keystroke(keystroke, cx);
                                }
                            }
                        });
                        if sent.is_err() {
                            return;
                        }
                    }
                    Some("key") => {
                        let source: &'static str = Box::leak(words[1].to_owned().into_boxed_str());
                        if let Ok(keystroke) = Keystroke::parse(source) {
                            events.push(PlatformInput::KeyDown(KeyDownEvent {
                                keystroke: keystroke.clone(),
                                is_held: false,
                                prefer_character_input: false,
                            }));
                            // 키보드 누름(포커스된 단추의 Enter·Space)은 키를 뗄 때 일어난다.
                            events.push(PlatformInput::KeyUp(KeyUpEvent { keystroke }));
                        }
                    }
                    Some("move") => events.push(PlatformInput::MouseMove(MouseMoveEvent {
                        position: at(1),
                        pressed_button: pressed,
                        modifiers: Modifiers::default(),
                    })),
                    Some(word @ ("down" | "rdown")) => {
                        let button = if word == "down" {
                            MouseButton::Left
                        } else {
                            MouseButton::Right
                        };
                        // 실제 커서가 창 위를 지나가도 누르는 자리가 맞게 바로 앞에서 옮겨 둔다.
                        events.push(PlatformInput::MouseMove(MouseMoveEvent {
                            position: at(1),
                            pressed_button: pressed,
                            modifiers: Modifiers::default(),
                        }));
                        pressed = Some(button);
                        events.push(PlatformInput::MouseDown(MouseDownEvent {
                            button,
                            position: at(1),
                            modifiers: held(),
                            click_count: if words.contains(&"double") { 2 } else { 1 },
                            first_mouse: false,
                        }));
                    }
                    Some(word @ ("up" | "rup")) => {
                        events.push(PlatformInput::MouseMove(MouseMoveEvent {
                            position: at(1),
                            pressed_button: pressed,
                            modifiers: Modifiers::default(),
                        }));
                        pressed = None;
                        events.push(PlatformInput::MouseUp(MouseUpEvent {
                            button: if word == "up" {
                                MouseButton::Left
                            } else {
                                MouseButton::Right
                            },
                            position: at(1),
                            modifiers: held(),
                            click_count: if words.contains(&"double") { 2 } else { 1 },
                        }));
                    }
                    Some("drag") => {
                        let (from, to, steps) = (at(1), at(3), num(5).max(1.) as usize);
                        for i in 1..=steps {
                            let t = i as f32 / steps as f32;
                            let position = from + (to - from) * t;
                            let event = PlatformInput::MouseMove(MouseMoveEvent {
                                position,
                                pressed_button: pressed,
                                modifiers: Modifiers::default(),
                            });
                            let sent = cx.update(|window, cx| {
                                window.dispatch_event(event, cx);
                            });
                            if sent.is_err() {
                                return;
                            }
                            cx.background_executor()
                                .timer(Duration::from_millis(16))
                                .await;
                        }
                    }
                    // 운영체제 마우스 이벤트(NSEvent)를 만들어 창의 뷰 계층에 넣는다. 위와 달리 AppKit이
                    // 받는 뷰를 고르고(웹뷰 같은 네이티브 뷰가 위에 있으면 그쪽이 받는다) gpui가 그 이벤트를
                    // 플랫폼 경로로 받으므로, 실제 마우스와 같은 길을 지난다. 사용자 커서는 움직이지 않는다.
                    #[cfg(target_os = "macos")]
                    Some(word @ ("os-move" | "os-down" | "os-up" | "os-rdown" | "os-rup" | "os-drag")) => {
                        let steps: Vec<(native::Kind, Point<Pixels>)> = match word {
                            "os-move" => vec![(native::Kind::Move, at(1))],
                            "os-down" => vec![(native::Kind::Down, at(1))],
                            "os-up" => vec![(native::Kind::Up, at(1))],
                            "os-rdown" => vec![(native::Kind::RightDown, at(1))],
                            "os-rup" => vec![(native::Kind::RightUp, at(1))],
                            _ => {
                                let (from, to, n) = (at(1), at(3), num(5).max(1.) as usize);
                                (1..=n)
                                    .map(|i| {
                                        let t = i as f32 / n as f32;
                                        (native::Kind::Drag, from + (to - from) * t)
                                    })
                                    .collect()
                            }
                        };
                        for (kind, position) in steps {
                            // 앱을 빌리지 않은 채(메인 스레드) 넣는다. 빌린 채 넣으면 gpui가 이벤트를 받지 못한다.
                            native::send(kind, position);
                            cx.background_executor()
                                .timer(Duration::from_millis(16))
                                .await;
                        }
                    }
                    // Outside `cx.update` for the same reason as the `os-` events.
                    #[cfg(target_os = "macos")]
                    Some(word @ ("ime-mark" | "ime-commit")) => {
                        native::compose(line[word.len()..].trim(), word == "ime-commit");
                    }
                    #[cfg(target_os = "macos")]
                    Some("os-key") if words.len() == 3 => native::key(words[1], num(2) as u16),
                    #[cfg(all(debug_assertions, target_os = "macos"))]
                    Some("page-keyboard") => native::give_keyboard(at(1)),
                    #[cfg(all(debug_assertions, target_os = "macos"))]
                    Some("drop-keyboard") => native::drop_keyboard(),
                    #[cfg(all(debug_assertions, target_os = "macos"))]
                    Some("forget-page-presses") => crate::browser::forget_page_presses(),
                    #[cfg(all(debug_assertions, target_os = "macos"))]
                    Some("leave-notice") => native::add_leave_notice(at(1)),
                    #[cfg(all(debug_assertions, target_os = "macos"))]
                    Some("latin-only") => crate::input_method::system::limit_to_ascii(words.get(1) == Some(&"on")),
                    #[cfg(target_os = "macos")]
                    Some("page-click") => {
                        for kind in [native::Kind::Down, native::Kind::Up] {
                            native::deliver(kind, at(1), Some(""));
                            cx.background_executor().timer(Duration::from_millis(50)).await;
                        }
                        if let Some(text) = words.get(3) {
                            native::deliver(native::Kind::Move, at(1), Some(text));
                        }
                    }
                    #[cfg(all(debug_assertions, target_os = "macos"))]
                    Some("load-html") if words.len() == 3 => {
                        let html = std::fs::read_to_string(words[2]).unwrap_or_default();
                        let _ = this.update(cx, |app, cx| {
                            if let Some(browser) = app.active_browser() {
                                browser.read(cx).load_test_html(words[1], &html, cx);
                            }
                        });
                    }
                    // 화면을 찍지 않고 터미널 설정 화면·열린 터미널의 상태를 JSON으로 남긴다.
                    Some("dump-terminal") => {
                        let path = line["dump-terminal".len()..].trim().to_owned();
                        let dumped = this.update(cx, |app, cx| app.dump_terminal_state(cx));
                        if let Ok(value) = dumped {
                            let text = serde_json::to_string_pretty(&value).unwrap_or_default();
                            let _ = std::fs::write(path, text);
                        }
                    }
                    // 트랙패드(픽셀) 스크롤. 양수는 위(옛 출력) 쪽. 줄 단위 바퀴는 `scroll`.
                    Some(cmd @ ("pan" | "hpan")) => {
                        // 스크롤은 포인터 자리의 칸이 받는다. 그 자리로 먼저 옮긴다.
                        events.push(PlatformInput::MouseMove(MouseMoveEvent {
                            position: at(1),
                            pressed_button: pressed,
                            modifiers: Modifiers::default(),
                        }));
                        // `hpan` swipes sideways; positive moves the content right.
                        let d = px(num(3));
                        let delta = if cmd == "hpan" { point(d, px(0.)) } else { point(px(0.), d) };
                        events.push(PlatformInput::Scroll(ScrollEvent {
                            position: at(1),
                            delta: ScrollDelta::Pixels(delta),
                            ..Default::default()
                        }));
                    }
                    // 파일 목록 줄의 상태 글자·점·도움말을 JSON으로 남긴다.
                    Some("dump-files") => {
                        let path = line["dump-files".len()..].trim().to_owned();
                        if let Ok(value) = this.update(cx, |app, _| app.dump_file_rows()) {
                            let text = serde_json::to_string_pretty(&value).unwrap_or_default();
                            let _ = std::fs::write(path, text);
                        }
                    }
                    // 열린 우클릭 메뉴와 터미널의 고른 글을 JSON으로 남긴다.
                    Some("dump-menu") => {
                        let path = line["dump-menu".len()..].trim().to_owned();
                        if let Ok(value) = this.update(cx, |app, cx| app.dump_menu_state(cx)) {
                            let text = serde_json::to_string_pretty(&value).unwrap_or_default();
                            let _ = std::fs::write(path, text);
                        }
                    }
                    // 설정 화면의 "Ghostty 설정 따르기" 스위치를 누른 것과 같다.
                    Some("toggle-ghostty") => {
                        let _ = this.update(cx, |app, cx| app.toggle_follow_ghostty(cx));
                    }
                    _ => {}
                }
                if !events.is_empty() {
                    let sent = cx.update(|window, cx| {
                        for event in events {
                            window.dispatch_event(event, cx);
                        }
                    });
                    if sent.is_err() {
                        return;
                    }
                }
                // How long each command took on the UI thread (`open`, `type`, `draw`), for timing checks.
                eprintln!("took {:.1} ms: {line}", started.elapsed().as_secs_f64() * 1000.);
            }
        }
    })
    .detach();
}

/// 운영체제 마우스 이벤트를 앱 이벤트 대기열에 넣는다. 실제 마우스처럼 NSWindow가 이벤트를 나누고,
/// 누른 뒤의 끌기·뗌은 누른 뷰가 받는다.
#[cfg(target_os = "macos")]
mod native {
    use gpui_kit::{Pixels, Point};
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::{NSPoint, NSRect};

    #[derive(Clone, Copy)]
    pub enum Kind {
        Move,
        Down,
        Drag,
        Up,
        RightDown,
        RightUp,
    }

    /// 가장 큰 창(이 앱의 주 창).
    fn main_window() -> Option<Retained<AnyObject>> {
        // SAFETY: 메인 스레드에서 AppKit 객체를 읽기만 한다.
        unsafe {
            let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
            let windows: Retained<AnyObject> = msg_send![&app, windows];
            let count: usize = msg_send![&windows, count];
            let area = |w: &AnyObject| {
                let f: NSRect = msg_send![w, frame];
                f.size.width * f.size.height
            };
            (0..count)
                .map(|i| -> Retained<AnyObject> { msg_send![&windows, objectAtIndex: i] })
                .max_by(|a, b| area(a).total_cmp(&area(b)))
        }
    }

    /// What an input method sends the focused view: marked (composed) text or committed text.
    pub fn compose(text: &str, commit: bool) {
        let Some(window) = main_window() else {
            return;
        };
        let text = objc2_foundation::NSString::from_str(text);
        let none = objc2_foundation::NSRange::new(isize::MAX as usize, 0);
        let end = objc2_foundation::NSRange::new(text.length(), 0);
        // SAFETY: main thread; gpui's view is the first responder and implements NSTextInputClient.
        unsafe {
            let view: Option<Retained<AnyObject>> = msg_send![&window, firstResponder];
            let Some(view) = view else {
                return;
            };
            if commit {
                let _: () = msg_send![&view, insertText: &*text, replacementRange: none];
            } else {
                let _: () =
                    msg_send![&view, setMarkedText: &*text, selectedRange: end, replacementRange: none];
            }
        }
    }

    /// A key press for the app's window, through the app's event queue like a real one.
    pub fn key(letter: &str, code: u16) {
        let Some(window) = main_window() else {
            return;
        };
        let letter = objc2_foundation::NSString::from_str(letter);
        let none: Option<&AnyObject> = None;
        // SAFETY: main thread; the class method gets its documented arguments.
        unsafe {
            let number: isize = msg_send![&window, windowNumber];
            let event: Option<Retained<AnyObject>> = msg_send![
                class!(NSEvent),
                keyEventWithType: 10usize,
                location: NSPoint::new(0., 0.),
                modifierFlags: 0usize,
                timestamp: 0f64,
                windowNumber: number,
                context: none,
                characters: &*letter,
                charactersIgnoringModifiers: &*letter,
                isARepeat: false,
                keyCode: code
            ];
            if let Some(event) = event {
                let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
                let _: () = msg_send![&app, postEvent: &*event, atStart: false];
            }
        }
    }

    #[cfg(debug_assertions)]
    pub fn drop_keyboard() {
        let nobody: Option<&AnyObject> = None;
        if let Some(window) = main_window() {
            // SAFETY: main thread; nil is a documented argument.
            let _: bool = unsafe { msg_send![&window, makeFirstResponder: nobody] };
        }
    }

    #[cfg(debug_assertions)]
    pub fn give_keyboard(position: Point<Pixels>) {
        if let Some((window, page)) = view_at(position) {
            crate::browser::give_keyboard_in_test(&window, &page);
        }
    }

    /// The window and its view at that point.
    #[cfg(debug_assertions)]
    fn view_at(position: Point<Pixels>) -> Option<(Retained<AnyObject>, Retained<AnyObject>)> {
        let window = main_window()?;
        // SAFETY: main thread; reads the view at a point of the window's content.
        let view = unsafe {
            let content: Option<Retained<AnyObject>> = msg_send![&window, contentView];
            let content = content?;
            let frame: NSRect = msg_send![&content, frame];
            let at = NSPoint::new(f32::from(position.x) as f64, frame.size.height - f32::from(position.y) as f64);
            let view: Option<Retained<AnyObject>> = msg_send![&content, hitTest: at];
            view?
        };
        Some((window, view))
    }

    #[cfg(debug_assertions)]
    objc2::define_class!(
        // SAFETY: NSView asks nothing of a subclass that this one lacks, and it has no `Drop`.
        #[unsafe(super(objc2_app_kit::NSView))]
        #[name = "CozzleLeaveNotice"]
        struct LeaveNotice;

        impl LeaveNotice {
            #[unsafe(method(viewWillMoveToWindow:))]
            fn will_move(&self, _to: Option<&objc2_app_kit::NSWindow>) {
                if let Some(window) = self.window() {
                    window.becomeKeyWindow();
                }
            }
        }
    );

    #[cfg(debug_assertions)]
    pub fn add_leave_notice(position: Point<Pixels>) {
        let (Some((_, page)), Some(mtm)) = (view_at(position), objc2::MainThreadMarker::new()) else {
            return;
        };
        // SAFETY: NSView's own initializer, then a view added to another on the main thread.
        unsafe {
            let notice: Retained<LeaveNotice> =
                msg_send![<LeaveNotice as objc2::MainThreadOnly>::alloc(mtm), initWithFrame: NSRect::ZERO];
            let _: () = msg_send![&page, addSubview: &*notice];
        }
    }

    /// 마우스 이벤트(NSEvent)를 앱 이벤트 대기열 끝에 넣는다(`NSApp postEvent:atStart:`). 실제 마우스처럼
    /// NSApplication → NSWindow `sendEvent:`(gpui가 웹뷰 같은 운영체제 뷰와 나누는 곳) → 뷰 길을 지난다.
    /// 뷰 메서드를 바로 부르면 그 나누는 단계를 건너뛴다. Quartz 이벤트(CGEventPost*)는 손쉬운 사용 권한을
    /// 묻고, HID로 보내면 사용자 커서가 움직여 쓰지 않는다.
    pub fn send(kind: Kind, position: Point<Pixels>) {
        deliver(kind, position, None);
    }

    /// `send`, or with `direct` given to the view at `position` itself: a left press, a release, or
    /// for a move the text.
    pub fn deliver(kind: Kind, position: Point<Pixels>, direct: Option<&str>) {
        let Some(window) = main_window() else {
            eprintln!("os 입력: 창이 없습니다");
            return;
        };
        // SAFETY: 메인 스레드에서 AppKit 값을 읽고 만든 이벤트를 앱 대기열에 넣는다.
        unsafe {
            let content: Option<Retained<AnyObject>> = msg_send![&window, contentView];
            let Some(content) = content else {
                return;
            };
            let frame: NSRect = msg_send![&content, frame];
            // 창 좌표는 왼쪽 아래가 원점이다.
            let at = NSPoint::new(
                f32::from(position.x) as f64,
                frame.size.height - f32::from(position.y) as f64,
            );
            // 그 자리 맨 위의 뷰(AppKit이 누름을 줄 뷰).
            let none: Option<&AnyObject> = None;
            let parent: Option<Retained<AnyObject>> = msg_send![&content, superview];
            let local: NSPoint = match &parent {
                Some(p) => msg_send![p, convertPoint: at, fromView: none],
                None => at,
            };
            let target: Option<Retained<AnyObject>> = msg_send![&content, hitTest: local];
            if let (Kind::Down | Kind::RightDown, Some(target)) = (kind, &target) {
                let name: Retained<AnyObject> = msg_send![target, className];
                let name: *const std::ffi::c_char = msg_send![&name, UTF8String];
                let name = std::ffi::CStr::from_ptr(name).to_string_lossy();
                eprintln!("os-down {position:?}: {name}");
            }
            let event_type: usize = match kind {
                Kind::Move => 5,
                Kind::Down => 1,
                Kind::Drag => 6,
                Kind::Up => 2,
                Kind::RightDown => 3,
                Kind::RightUp => 4,
            };
            let number: isize = msg_send![&window, windowNumber];
            let info: Retained<AnyObject> = msg_send![class!(NSProcessInfo), processInfo];
            let time: f64 = msg_send![&info, systemUptime];
            let pressure: f32 = if matches!(kind, Kind::Move | Kind::Up | Kind::RightUp) { 0. } else { 1. };
            let event: Option<Retained<AnyObject>> = msg_send![
                class!(NSEvent),
                mouseEventWithType: event_type,
                location: at,
                modifierFlags: 0usize,
                timestamp: time,
                windowNumber: number,
                context: none,
                eventNumber: 0isize,
                clickCount: 1isize,
                pressure: pressure
            ];
            let number = if matches!(kind, Kind::RightDown | Kind::RightUp) { 1 } else { 0 };
            let Some(event) = event.and_then(|e| crate::browser::with_button(e, number)) else {
                return;
            };
            if let (Some(text), Some(target)) = (direct, &target) {
                match kind {
                    Kind::Down => {
                        let _: () = msg_send![target, mouseDown: &*event];
                    }
                    Kind::Up => {
                        let _: () = msg_send![target, mouseUp: &*event];
                    }
                    _ => {
                        let text = objc2_foundation::NSString::from_str(text);
                        let none = objc2_foundation::NSRange::new(isize::MAX as usize, 0);
                        let _: () = msg_send![target, insertText: &*text, replacementRange: none];
                    }
                }
                return;
            }
            // 단추 없는 움직임은 AppKit이 실제 커서로 추적 영역을 따져 그 영역 주인 모두에게 보내므로, 대기열에
            // 넣으면 아무 뷰도 받지 않는다. 창 전체 추적 영역을 둔 앱 뷰와 그 자리 뷰(웹뷰 등)에 바로 준다.
            if let Kind::Move = kind {
                let _: () = msg_send![&content, mouseMoved: &*event];
                if let Some(target) = target.filter(|t| !std::ptr::eq(&**t, &*content)) {
                    let _: () = msg_send![&target, mouseMoved: &*event];
                }
                return;
            }
            let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![&app, postEvent: &*event, atStart: false];
        }
    }
}
