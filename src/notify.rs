//! 운영체제 알림 센터에 알림을 띄운다.
//!
//! macOS는 .app 번들로 돌 때만 cozzle 이름과 아이콘으로 알림을 띄울 수 있다.
//! - Developer ID 서명 번들: UNUserNotificationCenter.
//! - ad-hoc 서명 번들(scripts/bundle-dev.sh, 비밀값 없는 릴리스): UNUserNotificationCenter가
//!   "Notifications are not allowed"로 거절하므로 옛 NSUserNotificationCenter로 띄운다(macOS 27에서 확인).
//! - 실행 파일만 띄운 개발 실행: 다른 앱 이름(osascript는 스크립트 편집기)으로 뜨므로 운영체제 알림은
//!   띄우지 않고 앱 안 알림 목록에만 남긴다.

use std::sync::OnceLock;

/// 누른 알림. 그 알림을 낸 탭 번호이고, 탭 없는 알림(알림 테스트 등)은 `None`이다.
pub type Click = Option<usize>;

static CLICKS: OnceLock<(smol::channel::Sender<Click>, smol::channel::Receiver<Click>)> =
    OnceLock::new();

fn clicks_channel() -> &'static (smol::channel::Sender<Click>, smol::channel::Receiver<Click>) {
    CLICKS.get_or_init(smol::channel::unbounded)
}

/// 누른 알림을 받는다. 번들로 돌 때 macOS에서만 온다. 받는 쪽이 탭이 아직 있는지 확인한다.
pub fn clicks() -> smol::channel::Receiver<Click> {
    clicks_channel().1.clone()
}

/// 알림을 띄운다. `tab`은 누르면 돌아갈 탭 번호다. 실패해도 앱 안 알림 목록에는 남으므로 조용히 넘긴다.
pub fn send(title: &str, body: &str, tab: Option<usize>) {
    #[cfg(target_os = "macos")]
    {
        if macos::bundled() {
            macos::send(title, body, tab);
        } else {
            macos::warn_unbundled();
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = tab;
        fallback(title, body);
    }
}

/// 앱을 켤 때 부른다. 번들로 돌면 처음 한 번 운영체제 알림 권한을 묻는다(첫 알림을 기다리지 않게).
pub fn prepare() {
    #[cfg(target_os = "macos")]
    if macos::bundled() {
        macos::prepare();
    }
}

/// 운영체제 알림 권한 상태.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Allowed,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Denied,
    /// 아직 묻지 않았거나 답을 기다린다.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    NotDetermined,
    /// ad-hoc 서명이라 옛 알림 센터로 띄운다. 허용 여부는 macOS가 알려 주지 않는다.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Legacy,
    /// macOS에서 .app 번들이 아닌 실행 파일로 돈다. 운영체제 알림을 띄우지 않는다.
    Unbundled,
    /// macOS 밖. 운영체제 명령으로 띄운다.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Fallback,
}

/// 지금 알림 권한 상태. 화면을 그릴 때 불러도 되게 저장해 둔 값을 돌려주고 뒤에서 새로 읽는다.
pub fn status() -> Status {
    #[cfg(target_os = "macos")]
    {
        if macos::bundled() {
            macos::status()
        } else {
            Status::Unbundled
        }
    }
    #[cfg(not(target_os = "macos"))]
    Status::Fallback
}

/// 알림 권한을 다시 묻는다. 한 번 거절한 뒤에는 macOS가 묻지 않으므로 시스템 설정에서 바꿔야 한다.
pub fn request() {
    #[cfg(target_os = "macos")]
    if macos::bundled() {
        macos::request();
    }
}

/// macOS 밖에서 운영체제 명령으로 띄운다.
#[cfg(not(target_os = "macos"))]
fn fallback(title: &str, body: &str) {
    let (title, body) = (title.to_owned(), body.to_owned());
    // 알림 프로그램이 늦게 끝나도 화면이 멈추지 않게 따로 돌린다.
    std::thread::spawn(move || {
        if let Some(mut command) = fallback_command(&title, &body) {
            let _ = command.status();
        }
    });
}

/// macOS 밖에서 알림을 띄우는 명령. 제목·내용은 인자나 환경 변수로만 넘겨 스크립트에 섞이지 않게 한다.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn fallback_command(title: &str, body: &str) -> Option<std::process::Command> {
    if cfg!(target_os = "linux") {
        let mut command = std::process::Command::new("notify-send");
        command.args(["--app-name=cozzle", "--", title, body]);
        Some(command)
    } else if cfg!(target_os = "windows") {
        // 제목·내용은 환경 변수로 넘기고 PowerShell 안에서 XML로 이스케이프한다.
        let script = concat!(
            "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null;",
            "$x = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02);",
            "$t = $x.GetElementsByTagName('text');",
            "$t.Item(0).InnerText = $env:COZZLE_NOTIFY_TITLE;",
            "$t.Item(1).InnerText = $env:COZZLE_NOTIFY_BODY;",
            "$id = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe';",
            "[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($id).Show([Windows.UI.Notifications.ToastNotification]::new($x))",
        );
        let mut command = std::process::Command::new("powershell");
        command
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("COZZLE_NOTIFY_TITLE", title)
            .env("COZZLE_NOTIFY_BODY", body);
        Some(command)
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
// NSUserNotificationCenter는 deprecated지만 ad-hoc 서명 번들에서 cozzle 이름으로 띄우는 유일한 길이다.
#[allow(deprecated)]
mod macos {
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Once, OnceLock};
    use std::time::Instant;

    /// 사용자가 알림을 허용하지 않았는지.
    static REFUSED: AtomicBool = AtomicBool::new(false);
    /// 운영체제가 서명 때문에 UNUserNotificationCenter를 거절했는지(ad-hoc 서명). 그러면 옛 알림 센터로 띄운다.
    static LEGACY: AtomicBool = AtomicBool::new(false);
    /// 마지막으로 읽은 `UNAuthorizationStatus`. 아직 못 읽었으면 -1.
    static AUTHORIZATION: AtomicIsize = AtomicIsize::new(-1);

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{ClassType, class, define_class, msg_send};
    use objc2_foundation::{
        NSDictionary, NSError, NSString, NSUserNotification, NSUserNotificationCenter,
        NSUserNotificationCenterDelegate, NSUserNotificationDefaultSoundName,
    };
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent,
        UNNotification, UNNotificationPresentationOptions, UNNotificationRequest,
        UNNotificationResponse, UNNotificationSettings, UNNotificationSound,
        UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };

    /// 알림 userInfo에 탭 번호를 넣는 키.
    const TAB_KEY: &str = "cozzle.tab";

    /// .app 번들 안에서 돌아 번들 식별자가 있는지. 없으면 알림 센터 API가 프로세스를 죽인다.
    pub fn bundled() -> bool {
        // SAFETY: NSBundle 클래스 메서드와 읽기 전용 속성만 부른다.
        unsafe {
            let bundle: *mut AnyObject = msg_send![class!(NSBundle), mainBundle];
            if bundle.is_null() {
                return false;
            }
            let id: *mut AnyObject = msg_send![bundle, bundleIdentifier];
            !id.is_null()
        }
    }

    /// 실행 파일로 돌 때 왜 운영체제 알림이 없는지 한 번만 알린다.
    pub fn warn_unbundled() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            eprintln!(
                "cozzle: .app 번들이 아닌 실행 파일이라 운영체제 알림을 띄우지 않습니다(다른 앱 이름으로 뜨므로). \
                 앱 안 알림 목록에는 남습니다. cozzle 이름으로 받으려면 scripts/bundle-dev.sh로 실행하세요."
            );
        });
    }

    /// 화면 확인용 입력 주입(디버그)으로 띄웠으면 소리를 내지 않는다.
    fn quiet() -> bool {
        cfg!(debug_assertions) && std::env::var_os("COZZLE_TEST_INPUT").is_some()
    }

    /// 탭 번호를 담은 userInfo.
    fn user_info(tab: Option<usize>) -> Option<Retained<NSDictionary<NSString, AnyObject>>> {
        let value = NSString::from_str(&tab?.to_string());
        let info = NSDictionary::<NSString, NSString>::from_slices(
            &[&*NSString::from_str(TAB_KEY)],
            &[&*value],
        );
        // SAFETY: NSString은 AnyObject다. 값 타입만 넓힌다.
        Some(unsafe { Retained::cast_unchecked(info) })
    }

    /// userInfo에서 탭 번호를 읽는다. 다른 데서 온 값일 수 있어 숫자가 아니면 버린다.
    fn tab_of(info: &NSDictionary<NSString, AnyObject>) -> Option<usize> {
        let value = info.objectForKey(&NSString::from_str(TAB_KEY))?;
        value.downcast::<NSString>().ok()?.to_string().parse().ok()
    }

    define_class!(
        // SAFETY: NSObject를 이을 때 따로 지킬 것이 없고 Drop도 없다.
        #[unsafe(super(NSObject))]
        #[name = "CozzleNotificationDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            /// cozzle이 앞에 있어도 띄운다. 띄울지는 보내기 전에 이미 골랐다.
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present(
                &self,
                _center: &UNUserNotificationCenter,
                _notification: &UNNotification,
                handler: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
            ) {
                handler.call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List
                    | UNNotificationPresentationOptions::Sound,));
            }

            /// 누르면 그 알림을 낸 탭으로 간다.
            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(
                &self,
                _center: &UNUserNotificationCenter,
                response: &UNNotificationResponse,
                handler: &block2::DynBlock<dyn Fn()>,
            ) {
                let info = response.notification().request().content().userInfo();
                // SAFETY: cozzle이 넣은 userInfo는 NSString 키다. 다른 키는 tab_of가 못 찾을 뿐이다.
                let info: Retained<NSDictionary<NSString, AnyObject>> =
                    unsafe { Retained::cast_unchecked(info) };
                super::clicks_channel().0.try_send(tab_of(&info)).ok();
                handler.call(());
            }
        }

        unsafe impl NSUserNotificationCenterDelegate for Delegate {
            /// cozzle이 앞에 있어도 띄운다.
            #[unsafe(method(userNotificationCenter:shouldPresentNotification:))]
            fn should_present(
                &self,
                _center: &NSUserNotificationCenter,
                _notification: &NSUserNotification,
            ) -> bool {
                true
            }

            /// 누르면 그 알림을 낸 탭으로 간다.
            #[unsafe(method(userNotificationCenter:didActivateNotification:))]
            fn did_activate(
                &self,
                _center: &NSUserNotificationCenter,
                notification: &NSUserNotification,
            ) {
                let tab = notification.userInfo().and_then(|info| tab_of(&info));
                super::clicks_channel().0.try_send(tab).ok();
            }
        }
    );

    fn delegate() -> &'static Delegate {
        static DELEGATE: OnceLock<usize> = OnceLock::new();
        let ptr = *DELEGATE.get_or_init(|| {
            // SAFETY: 빈 NSObject 하위 클래스를 만든다.
            let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::class(), new] };
            // 알림 센터는 대리자를 약하게 잡으므로 앱이 끝날 때까지 남긴다.
            Retained::into_raw(delegate) as usize
        });
        // SAFETY: 위에서 놓아 준 적 없는 객체다.
        unsafe { &*(ptr as *const Delegate) }
    }

    fn center() -> Retained<UNUserNotificationCenter> {
        static SETUP: Once = Once::new();
        let center = UNUserNotificationCenter::currentNotificationCenter();
        SETUP.call_once(|| {
            center.setDelegate(Some(ProtocolObject::from_ref(delegate())));
            authorize(&center);
        });
        center
    }

    fn legacy_center() -> Retained<NSUserNotificationCenter> {
        static SETUP: Once = Once::new();
        let center = NSUserNotificationCenter::defaultUserNotificationCenter();
        SETUP.call_once(|| {
            // SAFETY: 대리자는 앱이 끝날 때까지 남는다.
            unsafe { center.setDelegate(Some(ProtocolObject::from_ref(delegate()))) };
        });
        center
    }

    /// 권한을 묻는다. 이미 답했으면 macOS가 다시 묻지 않고 그 답을 바로 준다.
    fn authorize(center: &UNUserNotificationCenter) {
        let done = RcBlock::new(|granted: Bool, error: *mut NSError| {
            // SAFETY: 알림 센터가 넘긴 오류 객체를 읽기만 한다.
            let error = unsafe { error.as_ref() };
            if let Some(error) = error {
                // ad-hoc 서명 번들은 묻지도 않고 이 오류로 거절된다. 옛 알림 센터는 받아 준다.
                if !LEGACY.swap(true, Ordering::Relaxed) {
                    eprintln!(
                        "cozzle: 알림 센터가 이 서명을 거절해 옛 알림 센터로 띄웁니다: {}",
                        error.localizedDescription()
                    );
                }
            } else {
                REFUSED.store(!granted.as_bool(), Ordering::Relaxed);
            }
            refresh(true);
        });
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &done,
        );
    }

    pub fn prepare() {
        center();
    }

    pub fn request() {
        authorize(&center());
    }

    /// 저장해 둔 권한 상태를 새로 읽는다. `now`가 아니면 2초에 한 번만 읽는다.
    fn refresh(now: bool) {
        static START: OnceLock<Instant> = OnceLock::new();
        static LAST: AtomicU64 = AtomicU64::new(0);
        let elapsed = START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1;
        let last = LAST.load(Ordering::Relaxed);
        if !now && last != 0 && elapsed - last < 2000 {
            return;
        }
        LAST.store(elapsed, Ordering::Relaxed);
        let done = RcBlock::new(|settings: std::ptr::NonNull<UNNotificationSettings>| {
            // SAFETY: 알림 센터가 넘긴 설정 객체를 읽기만 한다.
            let status = unsafe { settings.as_ref() }.authorizationStatus();
            AUTHORIZATION.store(status.0, Ordering::Relaxed);
        });
        center().getNotificationSettingsWithCompletionHandler(&done);
    }

    pub fn status() -> super::Status {
        use super::Status;
        if LEGACY.load(Ordering::Relaxed) {
            return Status::Legacy;
        }
        refresh(false);
        match UNAuthorizationStatus(AUTHORIZATION.load(Ordering::Relaxed)) {
            UNAuthorizationStatus::Denied => Status::Denied,
            UNAuthorizationStatus::Authorized
            | UNAuthorizationStatus::Provisional
            | UNAuthorizationStatus::Ephemeral => Status::Allowed,
            _ => Status::NotDetermined,
        }
    }

    pub fn send(title: &str, body: &str, tab: Option<usize>) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        if LEGACY.load(Ordering::Relaxed) {
            send_legacy(title, body, tab);
            return;
        }
        if REFUSED.load(Ordering::Relaxed) {
            // 사용자가 끈 알림은 띄우지 않는다. 앱 안 알림 목록에는 남는다.
            return;
        }
        let center = center();
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        if !quiet() {
            content.setSound(Some(&UNNotificationSound::defaultSound()));
        }
        if let Some(info) = user_info(tab) {
            // SAFETY: 키·값 모두 NSString이라 plist로 옮길 수 있다.
            unsafe { content.setUserInfo(&Retained::cast_unchecked(info)) };
        }
        let id = format!("cozzle-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&id),
            &content,
            None,
        );
        let (title, body) = (title.to_owned(), body.to_owned());
        let done = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: 알림 센터가 넘긴 오류 객체를 읽기만 한다.
            if unsafe { error.as_ref() }.is_some() && !REFUSED.load(Ordering::Relaxed) {
                // 권한 응답보다 먼저 보낸 첫 알림이 서명 때문에 거절된 경우. 옛 알림 센터로 띄운다.
                LEGACY.store(true, Ordering::Relaxed);
                send_legacy(&title, &body, tab);
            }
        });
        center.addNotificationRequest_withCompletionHandler(&request, Some(&done));
    }

    /// 옛 NSUserNotificationCenter로 띄운다. 처음이면 macOS가 cozzle 이름으로 허용을 묻는다.
    fn send_legacy(title: &str, body: &str, tab: Option<usize>) {
        let notification = NSUserNotification::new();
        notification.setTitle(Some(&NSString::from_str(title)));
        notification.setInformativeText(Some(&NSString::from_str(body)));
        if !quiet() {
            // SAFETY: Foundation이 내보내는 상수다.
            notification.setSoundName(Some(unsafe { NSUserNotificationDefaultSoundName }));
        }
        if let Some(info) = user_info(tab) {
            // SAFETY: 키·값 모두 NSString이라 plist로 옮길 수 있다.
            unsafe { notification.setUserInfo(Some(&info)) };
        }
        legacy_center().deliverNotification(&notification);
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn tab_round_trips_through_user_info() {
            let info = super::user_info(Some(12)).unwrap();
            assert_eq!(super::tab_of(&info), Some(12));
            assert!(super::user_info(None).is_none());
        }

        #[test]
        fn ignores_foreign_user_info() {
            use objc2_foundation::{NSDictionary, NSString};
            let info = NSDictionary::<NSString, NSString>::from_slices(
                &[&*NSString::from_str(super::TAB_KEY)],
                &[&*NSString::from_str("../12")],
            );
            // SAFETY: NSString은 AnyObject다.
            let info = unsafe { objc2::rc::Retained::cast_unchecked(info) };
            assert_eq!(super::tab_of(&info), None);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn passes_text_as_arguments() {
        let title = "\" & do shell script \"touch /tmp/x\" & \"";
        let Some(command) = super::fallback_command(title, "-e body") else {
            return;
        };
        let args: Vec<String> = command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        // 제목·내용은 스크립트 조각이 아닌 따로 된 인자(Windows는 환경 변수)로만 들어간다.
        assert!(!args.iter().any(|a| a != title && a.contains("touch")));
        if cfg!(target_os = "linux") {
            let dash = args.iter().position(|a| a == "--").unwrap();
            assert_eq!(args[dash + 1..], [title.to_owned(), "-e body".to_owned()]);
        }
    }
}
