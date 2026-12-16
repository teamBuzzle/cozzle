//! 화면 움직임. 지속 시간과 가속 곡선을 한 곳에 두고 모두 이것을 쓴다.
//! 빠르고 은은하게: 나타날 때는 감속, 사라질 때는 가속, 자리를 옮길 때는 양끝을 부드럽게.
//! 시스템의 "동작 줄이기"가 켜져 있으면 끝 상태로 바로 그린다.

use std::time::{Duration, Instant};

use gpui_kit::*;

/// 메뉴·팔레트·툴팁이 나타나는 시간.
pub const ENTER: Duration = Duration::from_millis(140);
/// 메뉴·팔레트가 사라지는 시간.
pub const EXIT: Duration = Duration::from_millis(110);
/// 사이드바 넓이, 구역 버튼 배경처럼 자리를 옮기는 시간.
pub const MOVE: Duration = Duration::from_millis(200);
/// 내용이 바뀔 때 새 내용이 떠오르는 시간.
pub const FADE: Duration = Duration::from_millis(120);
/// 마우스를 올리고 뗄 때 배경색이 바뀌는 시간.
pub const HOVER: Duration = Duration::from_millis(90);
/// 방금 바뀐 것을 알리는 점이 한 번 숨 쉬는 시간. 투명도만 바꾼다.
pub const PULSE: Duration = Duration::from_millis(1200);
/// 메뉴가 위에서 내려오는 거리.
const DROP: f32 = 4.;
/// 계속 숨 쉬는 점이 다시 그리는 횟수(초당). 화면 주사율로 돌면 창 전체를 쉬지 않고 다시 그린다.
const BREATHE_FPS: f32 = 12.;
/// Redraws a second of a turning spinner: enough to read as turning, not the display rate.
const SPIN_FPS: f32 = 20.;

/// 일하는 동안 계속 숨 쉬는 점. 앱 하나에 같은 시계를 써 모든 점이 함께 뛰고, 초당 `BREATHE_FPS`번만 다시 그린다.
pub fn breathe() -> Animation {
    Animation::new(PULSE)
        .repeat_synced()
        .with_max_fps(BREATHE_FPS)
        .with_easing(ease_in_out)
}

/// A working spinner's turn: one full turn a second, at a steady speed. Shares the app clock like
/// `breathe`, redrawn `SPIN_FPS` times a second.
pub fn spin() -> Animation {
    Animation::new(Duration::from_secs(1))
        .repeat_synced()
        .with_max_fps(SPIN_FPS)
}

pub fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

pub fn ease_in(t: f32) -> f32 {
    t.powi(3)
}

pub fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 {
        4. * t.powi(3)
    } else {
        1. - (-2. * t + 2.).powi(3) / 2.
    }
}

/// 나타나는 움직임. `with_animation`은 "동작 줄이기"면 끝 상태로 그린다.
pub fn fade_in(duration: Duration) -> Animation {
    Animation::new(duration).with_easing(ease_out)
}

/// 살짝 위에서 내려오며 나타난다. 메뉴·드롭다운·팔레트에 쓴다.
pub fn drop_in<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
) -> AnimationElement<E> {
    element.with_animation(id, fade_in(ENTER), |e, t| {
        e.relative().top(px(-DROP * (1. - t))).opacity(t)
    })
}

/// 살짝 아래에서 떠오르며 나타난다. 창 아래쪽에 뜨는 카드에 쓴다.
pub fn rise_in<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
) -> AnimationElement<E> {
    element.with_animation(id, fade_in(ENTER), |e, t| {
        e.relative().top(px(DROP * (1. - t))).opacity(t)
    })
}

/// 짧게 흐려지며 사라진다. 이미 닫힌 메뉴의 마지막 모습에 쓴다.
pub fn fade_out<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
) -> AnimationElement<E> {
    element.with_animation(id, Animation::new(EXIT).with_easing(ease_in), |e, t| {
        e.opacity(1. - t)
    })
}

/// 새 내용이 떠오른다. `id`가 바뀔 때마다 다시 움직인다.
pub fn appear<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    duration: Duration,
) -> AnimationElement<E> {
    element.with_animation(id, fade_in(duration), |e, t| e.opacity(t))
}

/// 시스템의 "동작 줄이기"를 읽어 앱에 반영한다. 창이 앞으로 올 때마다 다시 읽는다.
pub fn sync_reduce_motion(cx: &mut App) {
    cx.set_reduce_motion(system_reduce_motion());
}

#[cfg(target_os = "macos")]
fn system_reduce_motion() -> bool {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    // SAFETY: NSWorkspace 공유 객체에 읽기 전용 속성을 묻는다. 메인 스레드에서 부른다.
    unsafe {
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        if workspace.is_null() {
            return false;
        }
        msg_send![workspace, accessibilityDisplayShouldReduceMotion]
    }
}

#[cfg(not(target_os = "macos"))]
fn system_reduce_motion() -> bool {
    false
}

/// 접고 펴는 움직임. 상태(펴짐·접힘)는 따로 두고, 바꾼 때만 기억한다.
/// 움직이는 도중에 다시 바꾸면 지금 자리에서 되돌아간다.
#[derive(Clone, Copy, Default)]
pub struct Fold {
    since: Option<Instant>,
}

impl Fold {
    /// 상태를 바꾼 직후에 부른다.
    pub fn start(&mut self, cx: &App) {
        if cx.reduce_motion() {
            self.since = None;
            return;
        }
        let now = Instant::now();
        let left = self
            .since
            .map_or(Duration::ZERO, |since| MOVE.saturating_sub(now - since));
        self.since = Some(now - left);
    }

    pub fn running(&self) -> bool {
        self.since.is_some_and(|since| since.elapsed() < MOVE)
    }

    /// 펴진 정도(0~1). `open`은 바뀐 뒤의 상태다.
    pub fn amount(&self, open: bool) -> f32 {
        let t = self.since.map_or(1., |since| {
            (since.elapsed().as_secs_f32() / MOVE.as_secs_f32()).min(1.)
        });
        let eased = ease_in_out(t);
        if open { eased } else { 1. - eased }
    }
}

/// 닫힌 메뉴가 흐려지는 동안 붙들어 둔다. 다 흐려지면 다음 그리기에서 버린다.
pub struct Leaving<T> {
    pub item: T,
    since: Instant,
}

impl<T> Leaving<T> {
    pub fn new(item: T, cx: &App) -> Option<Self> {
        (!cx.reduce_motion()).then(|| Self {
            item,
            since: Instant::now(),
        })
    }

    pub fn done(&self) -> bool {
        self.since.elapsed() >= EXIT
    }

    /// The opacity now, for what is drawn in many places without an element id of its own.
    pub fn opacity(&self) -> f32 {
        1. - ease_in((self.since.elapsed().as_secs_f32() / EXIT.as_secs_f32()).min(1.))
    }
}

/// 마우스를 올리면 배경이 은은하게 차오르는 칸. 줄의 첫 자식으로 넣는다(부모는 `relative`).
/// gpui의 `hover` 스타일은 바로 바뀌어서, 움직이는 동안만 직접 그린다.
pub fn hover_fill(color: Rgba, radius: f32) -> HoverFill {
    HoverFill { color, radius }
}

pub struct HoverFill {
    color: Rgba,
    radius: f32,
}

#[derive(Clone, Copy)]
struct HoverState {
    hovered: bool,
    since: Option<Instant>,
}

impl IntoElement for HoverFill {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for HoverFill {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some("hover-fill".into())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            position: Position::Absolute,
            inset: Edges {
                top: px(0.).into(),
                right: px(0.).into(),
                bottom: px(0.).into(),
                left: px(0.).into(),
            },
            ..Default::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Hitbox {
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(id) = id else { return };
        let hovered = hitbox.is_hovered(window);
        let reduce = cx.reduce_motion();
        let amount = window.with_element_state(id, |state: Option<HoverState>, _| {
            let mut state = state.unwrap_or(HoverState {
                hovered: false,
                since: None,
            });
            if state.hovered != hovered {
                // 차오르는 도중에 떠나면 지금 자리에서 되돌아간다.
                let now = Instant::now();
                let left = state
                    .since
                    .map_or(Duration::ZERO, |s| HOVER.saturating_sub(now - s));
                state = HoverState {
                    hovered,
                    since: Some(now - left),
                };
            }
            let t = match state.since {
                Some(since) if !reduce => {
                    (since.elapsed().as_secs_f32() / HOVER.as_secs_f32()).min(1.)
                }
                _ => 1.,
            };
            let amount = if hovered { t } else { 1. - t };
            ((amount, t < 1.), state)
        });
        let (amount, moving) = amount;
        if amount > 0. {
            window.paint_quad(
                fill(bounds, self.color.opacity(ease_out(amount))).corner_radii(px(self.radius)),
            );
        }
        if moving {
            window.request_animation_frame();
        }
        let view = window.current_view();
        let hitbox = hitbox.clone();
        window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && hitbox.is_hovered(window) != hovered {
                cx.notify(view);
            }
        });
    }
}

/// 켜기·끄기 스위치가 미끄러지는 시간.
pub const SWITCH: Duration = Duration::from_millis(180);

/// 스위치 크기. 앱의 스위치는 모두 이 크기 하나다.
const SWITCH_W: f32 = 32.;
const SWITCH_H: f32 = 18.;
const KNOB_INSET: f32 = 2.;

/// 켜기·끄기 스위치. 값이 바뀌면 손잡이가 미끄러지고 바탕색이 차오른다.
/// 누르기는 부모가 받는다. 같은 부모 안에 둘 이상 두려면 부모마다 `id`를 따로 준다.
pub fn switch(on: bool) -> Switch {
    Switch { on }
}

pub struct Switch {
    on: bool,
}

#[derive(Clone, Copy)]
struct SwitchState {
    on: bool,
    since: Option<Instant>,
}

/// 두 색 사이. `t`가 0이면 `a`, 1이면 `b`.
fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

impl IntoElement for Switch {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Switch {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some("switch".into())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = px(SWITCH_W).into();
        style.size.height = px(SWITCH_H).into();
        style.flex_shrink = 0.;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let on = self.on;
        let reduce = cx.reduce_motion();
        // 처음 그릴 때는 지금 자리 그대로. 값이 바뀐 뒤에만 움직인다.
        let t = match id {
            Some(id) => window.with_element_state(id, |state: Option<SwitchState>, _| {
                let mut state = state.unwrap_or(SwitchState { on, since: None });
                if state.on != on {
                    // 미끄러지는 도중에 다시 누르면 지금 자리에서 되돌아간다.
                    let now = Instant::now();
                    let left = state
                        .since
                        .map_or(Duration::ZERO, |s| SWITCH.saturating_sub(now - s));
                    state = SwitchState {
                        on,
                        since: Some(now - left),
                    };
                }
                let t = match state.since {
                    Some(since) if !reduce => {
                        (since.elapsed().as_secs_f32() / SWITCH.as_secs_f32()).min(1.)
                    }
                    _ => 1.,
                };
                (t, state)
            }),
            None => 1.,
        };
        if t < 1. {
            window.request_animation_frame();
        }
        // 켜진 정도(0~1).
        let eased = ease_out(t);
        let amount = if on { eased } else { 1. - eased };
        let track = mix(crate::theme::control_off(), crate::theme::accent(), amount);
        window.paint_quad(fill(bounds, track).corner_radii(px(SWITCH_H / 2.)));
        let knob = SWITCH_H - KNOB_INSET * 2.;
        let travel = SWITCH_W - SWITCH_H;
        let origin = point(
            bounds.origin.x + px(KNOB_INSET + travel * amount),
            bounds.origin.y + px(KNOB_INSET),
        );
        let knob_bounds = Bounds::new(origin, size(px(knob), px(knob)));
        // 손잡이 밑의 옅은 그림자.
        window.paint_quad(
            fill(
                Bounds::new(origin + point(px(0.), px(0.5)), knob_bounds.size),
                rgba(0x00000040),
            )
            .corner_radii(px(knob / 2.)),
        );
        window.paint_quad(fill(knob_bounds, rgb(0xFFFFFF)).corner_radii(px(knob / 2.)));
    }
}

/// 사용량 배터리 크기. 몸통 28×13, 꼭지 1.5×4(몸통과 0.5 띄움), 채움은 테두리 안쪽 1 여백.
/// 안에 숫자(최대 "100")가 들어가도록 넓혔다.
const BODY_W: f32 = 28.;
const BATTERY_H: f32 = 13.;
const NUB_GAP: f32 = 0.5;
const NUB_W: f32 = 1.5;
const NUB_H: f32 = 4.;
const INSET: f32 = 1.;
const BATTERY_W: f32 = BODY_W + NUB_GAP + NUB_W;
/// 배터리 안 숫자 크기.
const BATTERY_TEXT: f32 = 9.;

/// 가로 배터리 모양 사용량 막대. 안에 `label`(숫자)을 그린다.
/// `fraction`(0~1)이 바뀌면 지금 자리에서 `MOVE` 동안 새 값으로 간다.
/// 같은 부모 안에 둘 이상 두려면 부모마다 `id`를 따로 준다.
pub fn battery(fraction: f32, color: Rgba, label: impl Into<SharedString>) -> Battery {
    Battery {
        fraction: fraction.clamp(0., 1.),
        color,
        label: label.into(),
    }
}

pub struct Battery {
    fraction: f32,
    color: Rgba,
    label: SharedString,
}

#[derive(Clone, Copy)]
struct BatteryState {
    from: f32,
    to: f32,
    since: Option<Instant>,
}

impl BatteryState {
    fn at(&self, now: Instant, reduce: bool) -> (f32, bool) {
        match self.since {
            Some(since) if !reduce => {
                let t = (now.saturating_duration_since(since).as_secs_f32() / MOVE.as_secs_f32())
                    .min(1.);
                (self.from + (self.to - self.from) * ease_in_out(t), t < 1.)
            }
            _ => (self.to, false),
        }
    }
}

impl IntoElement for Battery {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Battery {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some("battery".into())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = px(BATTERY_W).into();
        style.size.height = px(BATTERY_H).into();
        style.flex_shrink = 0.;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let to = self.fraction;
        let reduce = cx.reduce_motion();
        let now = Instant::now();
        // 처음 그릴 때는 그 값 그대로. 바뀐 뒤에만 움직인다.
        let (shown, moving) = match id {
            Some(id) => window.with_element_state(id, |state: Option<BatteryState>, _| {
                let mut state = state.unwrap_or(BatteryState {
                    from: to,
                    to,
                    since: None,
                });
                if state.to != to {
                    state = BatteryState {
                        from: state.at(now, reduce).0,
                        to,
                        since: Some(now),
                    };
                }
                (state.at(now, reduce), state)
            }),
            None => (to, false),
        };
        if moving {
            window.request_animation_frame();
        }
        // macOS 메뉴 막대 배터리처럼: 둥근 몸통(얇은 테두리) + 오른쪽 꼭지 + 안쪽 채움.
        let body = Bounds::new(bounds.origin, size(px(BODY_W), px(BATTERY_H)));
        let line = crate::theme::text_secondary();
        window.paint_quad(quad(
            body,
            px(3.5),
            transparent_black(),
            px(1.),
            line,
            BorderStyle::Solid,
        ));
        window.paint_quad(
            fill(
                Bounds::new(
                    point(
                        body.origin.x + px(BODY_W + NUB_GAP),
                        bounds.origin.y + px((BATTERY_H - NUB_H) / 2.),
                    ),
                    size(px(NUB_W), px(NUB_H)),
                ),
                line,
            )
            .corner_radii(px(0.75)),
        );
        // 채움은 테두리 안쪽에서 왼쪽부터 `shown`만큼.
        let edge = 1. + INSET;
        let inner_w = BODY_W - 2. * edge;
        let width = inner_w * shown;
        if width > 0.25 {
            window.paint_quad(
                fill(
                    Bounds::new(
                        body.origin + point(px(edge), px(edge)),
                        size(px(width), px(BATTERY_H - 2. * edge)),
                    ),
                    self.color,
                )
                .corner_radii(px(1.5)),
            );
        }
        // 숫자는 몸통 가운데. 채움 위는 어두운 글자, 빈 곳은 보통 글자로 나눠 그려 어느 쪽이든 읽힌다.
        let split = body.origin.x + px(edge + width);
        let font = Font {
            weight: FontWeight::BOLD,
            ..window.text_style().font()
        };
        let shape = |color: Rgba, window: &mut Window| {
            window.text_system().shape_line(
                self.label.clone(),
                px(BATTERY_TEXT),
                &[TextRun {
                    len: self.label.len(),
                    font: font.clone(),
                    color: color.into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }],
                None,
            )
        };
        let parts = [
            (
                rgba(0x000000D9),
                Bounds::from_corners(body.origin, point(split, body.bottom_right().y)),
            ),
            (
                crate::theme::text(),
                Bounds::from_corners(point(split, body.origin.y), body.bottom_right()),
            ),
        ];
        for (color, clip) in parts {
            let line = shape(color, window);
            let origin = point(
                body.origin.x + (px(BODY_W) - line.width()) / 2.,
                body.origin.y,
            );
            window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                let _ = line.paint(origin, px(BATTERY_H), TextAlign::Left, None, window, cx);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ease_in, ease_in_out, ease_out};

    #[test]
    fn curves_start_and_end_in_place() {
        for f in [ease_out, ease_in, ease_in_out] {
            assert!(f(0.).abs() < 1e-6);
            assert!((f(1.) - 1.).abs() < 1e-6);
        }
        // 대칭이라 도중에 되돌아가도 자리가 튀지 않는다.
        for t in [0.1, 0.3, 0.5, 0.8] {
            assert!((ease_in_out(1. - t) - (1. - ease_in_out(t))).abs() < 1e-5);
        }
    }
}

/// Motion helpers against a test app (reduce motion on and off) and drawn in a headless window.
#[cfg(test)]
mod ui_tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use gpui_kit::{
        Bounds, Context, IntoElement, ParentElement as _, Pixels, Render, Styled as _,
        TestAppContext, Window, div, px, rgb,
    };

    use super::{BATTERY_H, BATTERY_W, BatteryState, Fold, Leaving, MOVE, SWITCH_H, SWITCH_W};
    use crate::app::test_ui;

    #[gpui_kit::test]
    fn fold_starts_closed_and_runs_while_motion_is_allowed(cx: &mut TestAppContext) {
        let fold = cx.update(|cx| {
            cx.set_reduce_motion(false);
            let mut fold = Fold::default();
            fold.start(cx);
            fold
        });
        assert!(fold.running());
        assert!(fold.amount(true) < 0.5, "opening starts near closed");
        assert!(fold.amount(false) > 0.5, "closing starts near open");
        assert_eq!(Fold::default().amount(true), 1.);
        assert_eq!(Fold::default().amount(false), 0.);
    }

    #[gpui_kit::test]
    fn reduce_motion_jumps_to_the_end(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_reduce_motion(true);
            let mut fold = Fold::default();
            fold.start(cx);
            assert!(!fold.running());
            assert_eq!(fold.amount(true), 1.);
            assert!(Leaving::new((), cx).is_none(), "nothing fades out");
            cx.set_reduce_motion(false);
            let leaving = Leaving::new(7, cx).expect("fades out");
            assert_eq!(leaving.item, 7);
            assert!(!leaving.done());
        });
    }

    #[test]
    fn battery_moves_from_old_to_new_value() {
        let start = Instant::now();
        let state = BatteryState {
            from: 0.2,
            to: 0.8,
            since: Some(start),
        };
        let (at_start, moving) = state.at(start, false);
        assert!((at_start - 0.2).abs() < 1e-6);
        assert!(moving);
        assert_eq!(state.at(start + MOVE, false), (0.8, false));
        assert_eq!(
            state.at(start, true),
            (0.8, false),
            "reduce motion shows the new value"
        );
        let half = state.at(start + MOVE / 2, false).0;
        assert!(0.2 < half && half < 0.8);
    }

    /// Records where each drawn control ended up.
    struct Controls {
        on: bool,
        laid: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    }

    impl Render for Controls {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let laid = self.laid.clone();
            div()
                .flex()
                .items_start()
                .on_children_prepainted(move |bounds, _, _| *laid.borrow_mut() = bounds)
                .child(super::switch(self.on))
                .child(super::battery(
                    if self.on { 1. } else { 0.25 },
                    rgb(0x00ff00),
                    "25",
                ))
                .child(super::hover_fill(rgb(0x334455), 4.))
                .child(super::drop_in(div().w(px(10.)).h(px(10.)), "drop"))
                .child(super::rise_in(div().w(px(10.)).h(px(10.)), "rise"))
                .child(super::fade_out(div().w(px(10.)).h(px(10.)), "fade"))
        }
    }

    #[gpui_kit::test]
    fn switch_and_battery_take_their_fixed_size_while_animating(cx: &mut TestAppContext) {
        let laid = Rc::new(RefCell::new(Vec::new()));
        let probe = laid.clone();
        let (window, view) = test_ui::open(cx, move |_, _| Controls {
            on: false,
            laid: probe,
        });
        test_ui::settle(cx, window);
        // Flip both so the next frames draw them mid-animation.
        test_ui::act(cx, window, &view, |v, _, cx| {
            v.on = true;
            cx.notify();
        });
        cx.executor().advance_clock(Duration::from_millis(50));
        test_ui::settle(cx, window);
        let laid = laid.borrow();
        assert_eq!(laid.len(), 6);
        assert_eq!(
            (laid[0].size.width, laid[0].size.height),
            (px(SWITCH_W), px(SWITCH_H))
        );
        assert_eq!(
            (laid[1].size.width, laid[1].size.height),
            (px(BATTERY_W), px(BATTERY_H))
        );
    }
}
