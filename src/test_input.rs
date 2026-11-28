//! 화면 확인용 입력 주입. 디버그 빌드에서만 들어간다.
//!
//! `COZZLE_TEST_INPUT=<파일>`로 켜면 그 파일에 덧붙는 줄을 읽어 창에 마우스·키 입력을 넣는다.
//! 사용자 커서나 다른 앱을 건드리지 않고 창 안의 끌기·우클릭·단축키를 확인하려고 둔다.
//!
//! 줄 형식(좌표는 창 안 포인트):
//! - `move x y` 누르지 않고 움직이기
//! - `down x y` / `up x y` 왼쪽 버튼, `rdown x y` / `rup x y` 오른쪽 버튼
//! - `drag x1 y1 x2 y2 steps` 누른 채 프레임마다 한 걸음씩 움직이기
//! - `key cmd-\` 키 누르기
//! - `type 글` 글자를 차례로 입력하기
//! - `wait ms` 쉬기
//! - `sh 명령` 셸 명령 실행
//! - `dump 파일` 화면 상태를 JSON으로 파일에 쓰기(화면을 찍지 않고 확인하려고)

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
                let mut events = Vec::new();
                match words.first().copied() {
                    Some("wait") => {
                        cx.background_executor()
                            .timer(Duration::from_millis(num(1) as u64))
                            .await;
                    }
                    Some("dump") => {
                        let target = line[4..].trim().to_owned();
                        let state = this.update(cx, |app, cx| app.test_dump(cx));
                        let Ok(state) = state else { return };
                        let _ = std::fs::write(target, state.to_string());
                    }
                    Some("sh") => {
                        let command = line[2..].trim().to_owned();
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
                                keystroke,
                                is_held: false,
                                prefer_character_input: false,
                            }));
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
                            modifiers: Modifiers::default(),
                            click_count: 1,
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
                            modifiers: Modifiers::default(),
                            click_count: 1,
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
                    // 화면을 찍지 않고 터미널 설정 화면·열린 터미널의 상태를 JSON으로 남긴다.
                    Some("dump-terminal") => {
                        let path = line["dump-terminal".len()..].trim().to_owned();
                        let dumped = this.update(cx, |app, cx| app.dump_terminal_state(cx));
                        if let Ok(value) = dumped {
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
            }
        }
    })
    .detach();
}
