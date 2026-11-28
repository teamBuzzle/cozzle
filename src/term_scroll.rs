//! 터미널 스크롤 빠르기.
//!
//! 터미널은 마우스를 쓰는 프로그램(Claude Code·vim)에 스크롤 이벤트 하나마다 바퀴 한 칸을 보낸다.
//! 트랙패드는 몇 픽셀씩 1초에 수십 번 보내서 프로그램 화면이 몇 배로 빨리 흘렀다.
//! 그래서 터미널보다 먼저 받아 픽셀을 글자 칸 높이로 나눠 모은 뒤, 다 찬 줄 수만큼만 넘긴다.
//! 바퀴(줄 단위)는 한 칸에 `WHEEL_LINES`줄이다. 설정 `terminalScrollMultiplier`를 곱한다.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use super::*;

/// 마우스 바퀴 한 칸이 넘기는 줄 수.
pub const WHEEL_LINES: f32 = 3.;

/// 한 번에 넘기는 가장 많은 줄 수. 빠른 관성 스크롤이 이벤트를 쏟아 내지 않게 한다.
const MAX_LINES: i32 = 64;

/// 줄에 못 미친 스크롤을 모은다.
#[derive(Default, Debug)]
pub struct ScrollLines {
    pending: f32,
}

impl ScrollLines {
    /// 스크롤 하나를 넘길 줄 수로 바꾼다. 양수는 옛 출력 쪽(위)이다. 남은 조각은 다음에 더한다.
    /// 방향이 바뀌면 모은 조각을 버린다.
    pub fn push(&mut self, delta: ScrollDelta, cell_height: f32, multiplier: f32) -> i32 {
        let lines = match delta {
            ScrollDelta::Pixels(p) => f32::from(p.y) / cell_height,
            ScrollDelta::Lines(l) => l.y * WHEEL_LINES,
        } * multiplier;
        if !lines.is_finite() || lines == 0. {
            return 0;
        }
        if self.pending != 0. && self.pending.signum() != lines.signum() {
            self.pending = 0.;
        }
        self.pending += lines;
        let whole = self.pending.trunc();
        self.pending -= whole;
        (whole as i32).clamp(-MAX_LINES, MAX_LINES)
    }
}

/// 터미널마다 모은 스크롤. 창에 건 듣개가 쓰므로 앱 밖에 둔다.
#[derive(Default, Clone)]
pub struct TermScroll {
    lines: Rc<RefCell<HashMap<EntityId, ScrollLines>>>,
    /// 줄 수로 바꾼 스크롤을 터미널에 넘기는 중. 이때는 가로채지 않는다.
    forwarding: Rc<Cell<bool>>,
}

impl CozzleApp {
    /// 터미널 칸보다 먼저 스크롤을 받는 판. 터미널 앞(먼저 그리는 자리)에 둔다.
    pub(super) fn scroll_catcher(&self, terminal: &Entity<TerminalState>) -> impl IntoElement {
        let scroll = self.term_scroll.clone();
        let cells = self.term_links.cell_sizes();
        let multiplier = self.settings.scroll_multiplier;
        let state = terminal.clone();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                let id = state.entity_id();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture
                        || scroll.forwarding.get()
                        || !hitbox.should_handle_scroll(window)
                    {
                        return;
                    }
                    let Some(height) = cells.borrow().get(&id).map(|(cell, _)| cell.height) else {
                        return;
                    };
                    cx.stop_propagation();
                    let lines = scroll.lines.borrow_mut().entry(id).or_default().push(
                        event.delta,
                        f32::from(height),
                        multiplier,
                    );
                    if lines == 0 {
                        return;
                    }
                    let modes = &state.read(cx).frame().modes;
                    // 마우스를 쓰는 프로그램은 이벤트 하나를 바퀴 한 칸으로 받는다(⇧는 터미널이 스크롤).
                    let reporting = modes.mouse_reporting && !event.modifiers.shift;
                    let one = |y: f32| {
                        PlatformInput::Scroll(ScrollEvent {
                            delta: ScrollDelta::Lines(point(0., y)),
                            ..event.clone()
                        })
                    };
                    let events: Vec<PlatformInput> = if reporting {
                        (0..lines.abs())
                            .map(|_| one(lines.signum() as f32))
                            .collect()
                    } else {
                        vec![one(lines as f32)]
                    };
                    let forwarding = scroll.forwarding.clone();
                    window.defer(cx, move |window, cx| {
                        forwarding.set(true);
                        for event in events {
                            window.dispatch_event(event, cx);
                        }
                        forwarding.set(false);
                    });
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::{ScrollLines, WHEEL_LINES};
    use gpui_kit::{ScrollDelta, point, px};

    #[test]
    fn trackpad_pixels_become_lines_by_cell_height() {
        let mut s = ScrollLines::default();
        // 17픽셀 칸: 5픽셀씩 네 번이면 20픽셀, 한 줄 넘기고 3픽셀이 남는다.
        let px5 = ScrollDelta::Pixels(point(px(0.), px(5.)));
        let got: Vec<i32> = (0..4).map(|_| s.push(px5, 17., 1.)).collect();
        assert_eq!(got, [0, 0, 0, 1]);
        // 남은 조각에 이어 더한다: 3 + 14 = 17.
        assert_eq!(
            s.push(ScrollDelta::Pixels(point(px(0.), px(14.))), 17., 1.),
            1
        );
        // 방향이 바뀌면 남은 조각을 버린다.
        assert_eq!(
            s.push(ScrollDelta::Pixels(point(px(0.), px(-16.))), 17., 1.),
            0
        );
        assert_eq!(
            s.push(ScrollDelta::Pixels(point(px(0.), px(-1.))), 17., 1.),
            -1
        );
    }

    #[test]
    fn wheel_notches_and_multiplier() {
        let mut s = ScrollLines::default();
        let notch = ScrollDelta::Lines(point(0., 1.));
        assert_eq!(s.push(notch, 17., 1.), WHEEL_LINES as i32);
        assert_eq!(s.push(ScrollDelta::Lines(point(0., -1.)), 17., 2.), -6);
        assert_eq!(s.push(ScrollDelta::Lines(point(1., 0.)), 17., 1.), 0);
        // 관성 스크롤의 큰 한 번도 64줄에서 끊는다.
        assert_eq!(
            s.push(ScrollDelta::Pixels(point(px(0.), px(5000.))), 17., 1.),
            64
        );
        assert_eq!(s.push(ScrollDelta::Lines(point(0., 0.5)), 17., 0.5), 0);
    }
}
