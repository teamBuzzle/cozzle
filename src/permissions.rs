//! 설정의 "권한" 탭과 처음 켤 때 한 번 보이는 권한 안내.
//!
//! cozzle은 터미널 앱이라 그 안에서 도는 프로그램의 개인정보 접근도 macOS가 cozzle 이름으로 묻는다.
//! 사용 목적 문구는 assets/macos/Info.plist에 있다. 여기서는 상태를 보여 주고 시스템 설정으로 보낸다.
//! macOS가 상태를 알려 주지 않는 것(자동화)은 언제 묻는지만 적는다.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::{tr, tr_args};
use crate::notify;
use crate::theme;

/// 시스템 설정 > 개인정보 보호 및 보안의 각 칸.
pub(crate) const PRIVACY: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_";
const NOTIFICATIONS: &str = "x-apple.systempreferences:com.apple.preference.notifications";

/// 한 권한의 상태. `None`은 macOS가 알려 주지 않아 모른다.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Allowed,
    Denied,
    NotAsked,
}

fn state_label(state: Option<State>) -> (&'static str, Rgba) {
    match state {
        Some(State::Allowed) => (tr("perm.state.allowed"), theme::added()),
        Some(State::Denied) => (tr("perm.state.denied"), theme::deleted()),
        Some(State::NotAsked) => (tr("perm.state.not_asked"), theme::modified()),
        None => (tr("perm.state.unknown"), theme::text_muted()),
    }
}

/// 전체 디스크 접근. 그 권한이 있어야 읽히는 파일을 열어 보고 짐작한다.
fn full_disk_access() -> Option<State> {
    // 시스템 TCC 데이터베이스는 전체 디스크 접근이 있어야 읽힌다. 홈 폴더와 상관없이 늘 있다.
    match std::fs::File::open("/Library/Application Support/com.apple.TCC/TCC.db") {
        Ok(_) => Some(State::Allowed),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Some(State::Denied),
        Err(_) => None,
    }
}

#[cfg(target_os = "macos")]
fn capture(camera: bool) -> Option<State> {
    use objc2::msg_send;
    use objc2::runtime::AnyClass;
    use objc2_foundation::NSString;

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVMediaTypeVideo: &'static NSString;
        static AVMediaTypeAudio: &'static NSString;
    }
    let class = AnyClass::get(c"AVCaptureDevice")?;
    // SAFETY: AVFoundation이 내보내는 상수와 클래스 메서드다.
    let status: isize = unsafe {
        let kind = if camera {
            AVMediaTypeVideo
        } else {
            AVMediaTypeAudio
        };
        msg_send![class, authorizationStatusForMediaType: kind]
    };
    // AVAuthorizationStatus: 0 묻기 전, 1 제한됨, 2 거절, 3 허용.
    match status {
        0 => Some(State::NotAsked),
        3 => Some(State::Allowed),
        _ => Some(State::Denied),
    }
}

#[cfg(not(target_os = "macos"))]
fn capture(_camera: bool) -> Option<State> {
    None
}

/// Ask for camera or microphone access. macOS lists an app in System Settings only after it
/// has asked once, so opening the settings pane first would show nothing to turn on.
#[cfg(target_os = "macos")]
fn request_capture(camera: bool) {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, Bool};
    use objc2_foundation::NSString;

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVMediaTypeVideo: &'static NSString;
        static AVMediaTypeAudio: &'static NSString;
    }
    let Some(class) = AnyClass::get(c"AVCaptureDevice") else {
        return;
    };
    let done = block2::RcBlock::new(|_granted: Bool| {});
    // SAFETY: an AVFoundation class method with its exported media type constant and a block
    // that outlives the call (AVFoundation copies it).
    unsafe {
        let kind = if camera {
            AVMediaTypeVideo
        } else {
            AVMediaTypeAudio
        };
        let _: () = msg_send![class, requestAccessForMediaType: kind, completionHandler: &*done];
    }
}

#[cfg(not(target_os = "macos"))]
fn request_capture(_camera: bool) {}

/// Camera or microphone: ask first, open System Settings only once there is an answer to change.
fn capture_action(id: &'static str, camera: bool, url: String) -> Option<Stateful<Div>> {
    match capture(camera)? {
        State::NotAsked => Some(
            button(id, tr("perm.notify.request")).on_click(move |_, _, _| request_capture(camera)),
        ),
        State::Denied => Some(settings_button(id, url)),
        State::Allowed => None,
    }
}

pub(crate) fn button(id: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .px(px(8.))
        .h(px(24.))
        .flex()
        .items_center()
        .rounded(px(6.))
        .bg(theme::selection())
        .text_size(px(12.))
        .hover(|s| s.bg(theme::segment_on()))
        .child(label)
}

/// 꼭 해야 하는 일을 누르게 하는 채운 버튼.
fn primary_button(id: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .px(px(10.))
        .h(px(26.))
        .flex()
        .items_center()
        .rounded(px(6.))
        .bg(theme::accent())
        .text_size(px(12.))
        .text_color(rgb(0xFFFFFF))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|s| s.bg(rgb(0x6BB4FF)))
        .child(label)
}

/// 실행 파일로 돌 때 권한 창·알림이 이름도 아이콘도 없이 보이는 까닭.
fn unbundled_text() -> &'static str {
    tr("perm.unbundled")
}
/// 저장소에서 cozzle.app을 만들어 여는 명령.
const BUNDLE_COMMAND: &str = "scripts/bundle-dev.sh release";

/// .app 번들이 아닌 실행 파일로 도는지(macOS). 그러면 권한 목록에 아이콘 없는 실행 파일이 올라간다.
fn unbundled() -> bool {
    notify::status() == notify::Status::Unbundled
}

fn copy_command_button(id: &'static str, primary: bool) -> Stateful<Div> {
    let base = if primary {
        primary_button(id, tr("perm.copy_command"))
    } else {
        button(id, tr("perm.copy_command"))
    };
    base.on_click(|_, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(BUNDLE_COMMAND.into()))
    })
}

pub(crate) fn settings_button(id: &'static str, url: String) -> Stateful<Div> {
    button(id, tr("perm.open_settings")).on_click(move |_, _, cx| cx.open_url(&url))
}

/// 한 줄: 이름·상태·설명, 오른쪽 버튼.
pub(crate) fn row(
    title: &'static str,
    state: Option<(&'static str, Rgba)>,
    detail: &'static str,
    action: Option<Stateful<Div>>,
) -> Div {
    div()
        .px(px(10.))
        .py(px(6.))
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().flex().gap(px(6.)).child(title).children(
                    state.map(|(label, color)| {
                        div().text_size(px(12.)).text_color(color).child(label)
                    }),
                ))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(theme::text_muted())
                        .child(detail),
                ),
        )
        .children(action)
}

/// 알림 줄의 상태와 버튼.
fn notification_row() -> Div {
    let status = notify::status();
    let (state, detail) = match status {
        notify::Status::Fallback => (
            (tr("perm.notify.os_command"), theme::text_secondary()),
            tr("perm.notify.detail"),
        ),
        notify::Status::Legacy => (
            (tr("perm.notify.legacy"), theme::text_secondary()),
            tr("perm.notify.legacy_detail"),
        ),
        notify::Status::Unbundled => (
            (tr("perm.notify.in_app"), theme::modified()),
            tr("perm.notify.unbundled_detail"),
        ),
        status => (
            state_label(Some(match status {
                notify::Status::Allowed => State::Allowed,
                notify::Status::Denied => State::Denied,
                _ => State::NotAsked,
            })),
            tr("perm.notify.detail"),
        ),
    };
    let action = match status {
        notify::Status::NotDetermined => Some(
            button("perm-notify", tr("perm.notify.request")).on_click(|_, _, _| notify::request()),
        ),
        notify::Status::Fallback | notify::Status::Unbundled => None,
        _ => Some(settings_button("perm-notify", NOTIFICATIONS.into())),
    };
    row(tr("perm.notify.title"), Some(state), detail, action)
}

/// 설정의 "권한" 탭.
pub fn settings_panel() -> Div {
    if !cfg!(target_os = "macos") {
        return div().child(
            div()
                .px(px(10.))
                .py(px(6.))
                .text_size(px(12.))
                .text_color(theme::text_muted())
                .child(tr("perm.none_needed")),
        );
    }
    let privacy = |name: &str| format!("{PRIVACY}{name}");
    div()
        .flex()
        .flex_col()
        .when(unbundled(), |d| {
            d.child(
                div()
                    .px(px(10.))
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_color(theme::modified()).child(unbundled_text()))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(theme::text_muted())
                                    .child(tr_args(
                                        "perm.bundle_hint",
                                        &[("command", &BUNDLE_COMMAND)],
                                    )),
                            ),
                    )
                    .child(copy_command_button("perm-bundle", false)),
            )
        })
        .child(notification_row())
        .child(row(
            tr("perm.disk.title"),
            Some(state_label(full_disk_access())),
            tr("perm.disk.detail"),
            Some(settings_button("perm-disk", privacy("AllFiles"))),
        ))
        .child(row(
            tr("perm.camera.title"),
            Some(state_label(capture(true))),
            tr("perm.capture.detail"),
            capture_action("perm-camera", true, privacy("Camera")),
        ))
        .child(row(
            tr("perm.mic.title"),
            Some(state_label(capture(false))),
            tr("perm.capture.detail"),
            capture_action("perm-mic", false, privacy("Microphone")),
        ))
        // No button: cozzle itself never controls other apps, so it is not listed under
        // Automation until a program in a terminal asks, and macOS asks per app at that moment.
        .child(row(
            tr("perm.automation.title"),
            None,
            tr("perm.automation.detail"),
            None,
        ))
}

/// 처음 켤 때 한 번 보이는 안내 띠. `open`은 권한 탭으로, `dismiss`는 다시 안 뜨게 닫는다.
pub fn intro(
    open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    // 실행 파일로 돌면 무엇을 허용해도 아이콘 없는 실행 파일로 올라가므로 번들로 실행하라는 것이 먼저다.
    let unbundled = unbundled();
    // 알림을 아직 묻지 않았거나 꺼 두었으면 그것이 주 버튼이다. 아니면 권한 설정이 주 버튼이다.
    let notify_action = match notify::status() {
        notify::Status::Unbundled => Some(copy_command_button("intro-bundle", true)),
        notify::Status::NotDetermined => Some(
            primary_button("intro-notify", tr("perm.intro.allow_notifications"))
                .on_click(|_, _, _| notify::request()),
        ),
        notify::Status::Denied => Some(
            primary_button("intro-notify", tr("perm.intro.open_notifications"))
                .on_click(|_, _, cx| cx.open_url(NOTIFICATIONS)),
        ),
        _ => None,
    };
    let open_button = if notify_action.is_some() {
        button("intro-open", tr("perm.intro.open_permissions"))
    } else {
        primary_button("intro-open", tr("perm.intro.open_permissions"))
    };
    let disk = (!unbundled && full_disk_access() != Some(State::Allowed)).then(|| {
        button("intro-disk", tr("perm.intro.open_disk"))
            .on_click(|_, _, cx| cx.open_url(&format!("{PRIVACY}AllFiles")))
    });
    div()
        .flex_shrink_0()
        .w_full()
        .px(px(14.))
        .py(px(10.))
        .flex()
        .items_center()
        .gap(px(10.))
        // 창 너비를 다 쓰는 띠. 반투명이면 뒤 검은 바탕이 비쳐 불투명한 강조 남색으로 칠하고 위에만 강조색 선을 둔다.
        .bg(rgb(0x14263A))
        .border_t_1()
        .border_color(rgba(0x4DA3FF59))
        .text_size(px(12.))
        .child(
            svg()
                .path("icons/shield-alert.svg")
                .size(px(20.))
                .flex_shrink_0()
                .text_color(theme::accent()),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .child(tr("perm.intro.title")),
                )
                .child(
                    div()
                        .text_color(theme::text_secondary())
                        .child(if unbundled {
                            tr_args("perm.intro.unbundled_body", &[("command", &BUNDLE_COMMAND)])
                        } else {
                            tr("perm.intro.body").to_owned()
                        }),
                ),
        )
        .children(notify_action)
        .children(disk)
        .child(open_button.on_click(open))
        .child(
            div()
                .id("intro-later")
                .flex_shrink_0()
                .px(px(6.))
                .h(px(24.))
                .flex()
                .items_center()
                .text_color(theme::text_secondary())
                .hover(|s| s.text_color(theme::text()))
                .child(tr("perm.intro.later"))
                .on_click(dismiss),
        )
}
