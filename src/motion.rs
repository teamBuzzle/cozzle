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
/// 탭을 바꿀 때 가운데 내용이 떠오르는 시간.
pub const BLINK: Duration = Duration::from_millis(80);
/// 마우스를 올리고 뗄 때 배경색이 바뀌는 시간.
pub const HOVER: Duration = Duration::from_millis(90);
/// 메뉴가 위에서 내려오는 거리.
const DROP: f32 = 4.;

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
