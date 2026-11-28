//! 설정의 "권한" 탭과 처음 켤 때 한 번 보이는 권한 안내.
//!
//! Cozzle은 터미널 앱이라 그 안에서 도는 프로그램의 개인정보 접근도 macOS가 Cozzle 이름으로 묻는다.
//! 사용 목적 문구는 assets/macos/Info.plist에 있다. 여기서는 상태를 보여 주고 시스템 설정으로 보낸다.
//! macOS가 상태를 알려 주지 않는 것(자동화)은 언제 묻는지만 적는다.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::notify;
use crate::theme;

/// 시스템 설정 > 개인정보 보호 및 보안의 각 칸.
const PRIVACY: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_";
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
        Some(State::Allowed) => ("허용됨", theme::added()),
        Some(State::Denied) => ("꺼짐", theme::deleted()),
        Some(State::NotAsked) => ("묻기 전", theme::modified()),
        None => ("확인 못 함", theme::text_muted()),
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

fn button(id: &'static str, label: &'static str) -> Stateful<Div> {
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
const UNBUNDLED: &str = "권한·알림은 Cozzle.app으로 실행해야 Cozzle 이름과 아이콘으로 보입니다";
/// 저장소에서 Cozzle.app을 만들어 여는 명령.
const BUNDLE_COMMAND: &str = "scripts/bundle-dev.sh release";

/// .app 번들이 아닌 실행 파일로 도는지(macOS). 그러면 권한 목록에 아이콘 없는 실행 파일이 올라간다.
fn unbundled() -> bool {
    notify::status() == notify::Status::Unbundled
}

fn copy_command_button(id: &'static str, primary: bool) -> Stateful<Div> {
    let base = if primary {
        primary_button(id, "명령 복사")
    } else {
        button(id, "명령 복사")
    };
    base.on_click(|_, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(BUNDLE_COMMAND.into()))
    })
}

fn settings_button(id: &'static str, url: String) -> Stateful<Div> {
    button(id, "설정 열기").on_click(move |_, _, cx| cx.open_url(&url))
}

/// 한 줄: 이름·상태·설명, 오른쪽 버튼.
fn row(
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
            ("운영체제 명령", theme::text_secondary()),
            "에이전트가 끝나거나 입력을 기다릴 때",
        ),
        notify::Status::Legacy => (
            ("이전 방식", theme::text_secondary()),
            "ad-hoc 서명 빌드라 이전 알림 센터로 띄웁니다. 허용은 시스템 설정에서",
        ),
        notify::Status::Unbundled => (
            ("앱 안에만", theme::modified()),
            "실행 파일로 돌아 운영체제 알림을 띄우지 않습니다",
        ),
        status => (
            state_label(Some(match status {
                notify::Status::Allowed => State::Allowed,
                notify::Status::Denied => State::Denied,
                _ => State::NotAsked,
            })),
            "에이전트가 끝나거나 입력을 기다릴 때",
        ),
    };
    let action = match status {
        notify::Status::NotDetermined => {
            Some(button("perm-notify", "권한 요청").on_click(|_, _, _| notify::request()))
        }
        notify::Status::Fallback | notify::Status::Unbundled => None,
        _ => Some(settings_button("perm-notify", NOTIFICATIONS.into())),
    };
    row("알림", Some(state), detail, action)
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
                .child("이 운영체제에서는 따로 허용할 권한이 없습니다"),
        );
    }
    let privacy = |name: &str| format!("{PRIVACY}{name}");
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(10.))
                .pb(px(4.))
                .text_size(px(11.))
                .text_color(theme::text_muted())
                .child("터미널에서 실행한 프로그램의 권한도 Cozzle 이름으로 묻습니다"),
        )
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
                            .child(div().text_color(theme::modified()).child(UNBUNDLED))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(theme::text_muted())
                                    .child(format!("저장소에서 {BUNDLE_COMMAND}")),
                            ),
                    )
                    .child(copy_command_button("perm-bundle", false)),
            )
        })
        .child(notification_row())
        .child(row(
            "전체 디스크 접근",
            Some(state_label(full_disk_access())),
            "선택. 터미널에서 ~/Library 같은 보호된 폴더를 쓸 때",
            Some(settings_button("perm-disk", privacy("AllFiles"))),
        ))
        .child(row(
            "카메라",
            Some(state_label(capture(true))),
            "웹 페이지는 사이트마다 Cozzle이 먼저 묻습니다",
            Some(settings_button("perm-camera", privacy("Camera"))),
        ))
        .child(row(
            "마이크",
            Some(state_label(capture(false))),
            "웹 페이지는 사이트마다 Cozzle이 먼저 묻습니다",
            Some(settings_button("perm-mic", privacy("Microphone"))),
        ))
        .child(row(
            "자동화",
            None,
            "프로그램이 다른 앱을 제어할 때 앱마다 묻습니다",
            Some(settings_button("perm-automation", privacy("Automation"))),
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
        notify::Status::NotDetermined => {
            Some(primary_button("intro-notify", "알림 허용").on_click(|_, _, _| notify::request()))
        }
        notify::Status::Denied => Some(
            primary_button("intro-notify", "알림 설정 열기")
                .on_click(|_, _, cx| cx.open_url(NOTIFICATIONS)),
        ),
        _ => None,
    };
    let open_button = if notify_action.is_some() {
        button("intro-open", "권한 설정")
    } else {
        primary_button("intro-open", "권한 설정")
    };
    let disk = (!unbundled && full_disk_access() != Some(State::Allowed)).then(|| {
        button("intro-disk", "전체 디스크 접근 열기")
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
                        .child("Cozzle에 권한이 필요합니다"),
                )
                .child(div().text_color(theme::text_secondary()).child(if unbundled {
                    format!("{UNBUNDLED}. 저장소에서 {BUNDLE_COMMAND}로 실행하세요.")
                } else {
                    "알림을 허용해야 에이전트가 끝났을 때 알 수 있습니다. 터미널에서 ~/Library 같은 보호된 폴더를 쓰려면 전체 디스크 접근도 허용하세요(선택).".to_owned()
                })),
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
                .child("나중에")
                .on_click(dismiss),
        )
}
