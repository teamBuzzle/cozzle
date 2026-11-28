//! 운영체제 알림 센터에 알림을 띄운다.
//!
//! macOS는 .app 번들로 돌 때만 알림 센터 API를 쓸 수 있다. 개발 실행 파일이면 osascript로 띄운다.

use std::sync::OnceLock;

/// 알림을 누르면 그 알림을 낸 탭 번호가 온다. 번들로 돌 때 macOS에서만 온다.
static CLICKS: OnceLock<(smol::channel::Sender<usize>, smol::channel::Receiver<usize>)> =
    OnceLock::new();

fn clicks_channel() -> &'static (smol::channel::Sender<usize>, smol::channel::Receiver<usize>) {
    CLICKS.get_or_init(smol::channel::unbounded)
}

/// 누른 알림의 탭 번호를 받는다.
pub fn clicks() -> smol::channel::Receiver<usize> {
    clicks_channel().1.clone()
}

/// 알림을 띄운다. `tab`은 누르면 돌아갈 탭 번호다. 실패해도 앱 안 알림 목록에는 남으므로 조용히 넘긴다.
pub fn send(title: &str, body: &str, tab: Option<usize>) {
    #[cfg(target_os = "macos")]
    if macos::bundled() {
        macos::send(title, body, tab);
        return;
    }
    let _ = tab;
    fallback(title, body);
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
    Allowed,
    Denied,
    /// 아직 묻지 않았거나 답을 기다린다.
    NotDetermined,
    /// 알림 센터를 못 써서(번들 아님, 서명 없음, macOS 밖) 운영체제 명령으로 띄운다.
    Fallback,
}

/// 지금 알림 권한 상태. 화면을 그릴 때 불러도 되게 저장해 둔 값을 돌려주고 뒤에서 새로 읽는다.
pub fn status() -> Status {
    #[cfg(target_os = "macos")]
    if macos::bundled() {
        return macos::status();
    }
    Status::Fallback
}

/// 알림 권한을 다시 묻는다. 한 번 거절한 뒤에는 macOS가 묻지 않으므로 시스템 설정에서 바꿔야 한다.
pub fn request() {
    #[cfg(target_os = "macos")]
    if macos::bundled() {
        macos::request();
    }
}

/// 알림 센터를 못 쓸 때(번들 아님, 서명이 없어 운영체제가 거절 등) 운영체제 명령으로 띄운다.
fn fallback(title: &str, body: &str) {
    let (title, body) = (title.to_owned(), body.to_owned());
    // 알림 프로그램이 늦게 끝나도 화면이 멈추지 않게 따로 돌린다.
    std::thread::spawn(move || {
        if let Some(mut command) = fallback_command(&title, &body) {
            let _ = command.status();
        }
    });
}

/// 번들이 아닐 때 알림을 띄우는 명령. 제목·내용은 명령 인자로만 넘겨 스크립트에 섞이지 않게 한다.
fn fallback_command(title: &str, body: &str) -> Option<std::process::Command> {
    if cfg!(target_os = "macos") {
        let mut command = std::process::Command::new("osascript");
        command
            .args(["-e", "on run argv"])
            .args([
                "-e",
                "display notification (item 2 of argv) with title (item 1 of argv)",
            ])
            .args(["-e", "end run", "--", title, body]);
        Some(command)
    } else if cfg!(target_os = "linux") {
        let mut command = std::process::Command::new("notify-send");
        command.args(["--app-name=Cozzle", "--", title, body]);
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
mod macos {
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Once, OnceLock};
    use std::time::Instant;

    /// 운영체제가 알림 센터 사용을 거절했는지. 서명 없는 빌드는 사용자에게 묻지도 않고 거절된다.
    static REFUSED: AtomicBool = AtomicBool::new(false);
    /// 사용자가 아니라 운영체제가 오류로 거절했는지(서명 없는 빌드).
    static UNSIGNED: AtomicBool = AtomicBool::new(false);
    /// 마지막으로 읽은 `UNAuthorizationStatus`. 아직 못 읽었으면 -1.
    static AUTHORIZATION: AtomicIsize = AtomicIsize::new(-1);

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{ClassType, class, define_class, msg_send};
    use objc2_foundation::{NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent,
        UNNotification, UNNotificationPresentationOptions, UNNotificationRequest,
        UNNotificationResponse, UNNotificationSettings, UNNotificationSound,
        UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };

    /// 알림 이름 앞머리. 뒤에 탭 번호와 일련번호가 붙는다.
    const PREFIX: &str = "cozzle-tab-";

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

    define_class!(
        // SAFETY: NSObject를 이을 때 따로 지킬 것이 없고 Drop도 없다.
        #[unsafe(super(NSObject))]
        #[name = "CozzleNotificationDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            /// Cozzle이 앞에 있어도 띄운다. 띄울지는 보내기 전에 이미 골랐다.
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
                let id = response.notification().request().identifier().to_string();
                if let Some(tab) = parse_tab(&id) {
                    super::clicks_channel().0.try_send(tab).ok();
                }
                handler.call(());
            }
        }
    );

    fn parse_tab(id: &str) -> Option<usize> {
        id.strip_prefix(PREFIX)?.split('-').next()?.parse().ok()
    }

    fn center() -> Retained<UNUserNotificationCenter> {
        static SETUP: Once = Once::new();
        let center = UNUserNotificationCenter::currentNotificationCenter();
        SETUP.call_once(|| {
            // SAFETY: 빈 NSObject 하위 클래스를 만든다.
            let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::class(), new] };
            center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            // 알림 센터는 대리자를 약하게 잡으므로 앱이 끝날 때까지 남긴다.
            std::mem::forget(delegate);
            authorize(&center);
        });
        center
    }

    /// 권한을 묻는다. 이미 답했으면 macOS가 다시 묻지 않고 그 답을 바로 준다.
    fn authorize(center: &UNUserNotificationCenter) {
        let done = RcBlock::new(|granted: Bool, error: *mut NSError| {
            REFUSED.store(!granted.as_bool(), Ordering::Relaxed);
            // SAFETY: 알림 센터가 넘긴 오류 객체를 읽기만 한다.
            let error = unsafe { error.as_ref() };
            UNSIGNED.store(error.is_some(), Ordering::Relaxed);
            if !granted.as_bool() {
                let reason = error
                    .map(|e| e.localizedDescription().to_string())
                    .unwrap_or_else(|| "사용자가 허용하지 않음".to_owned());
                eprintln!("Cozzle: 운영체제 알림 권한이 없습니다: {reason}");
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
        refresh(false);
        if UNSIGNED.load(Ordering::Relaxed) {
            return Status::Fallback;
        }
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
        if REFUSED.load(Ordering::Relaxed) {
            super::fallback(title, body);
            return;
        }
        let center = center();
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        content.setSound(Some(&UNNotificationSound::defaultSound()));
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let id = match tab {
            Some(tab) => format!("{PREFIX}{tab}-{serial}"),
            None => format!("cozzle-{serial}"),
        };
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&id),
            &content,
            None,
        );
        let (fallback_title, fallback_body) = (title.to_owned(), body.to_owned());
        let done = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: 알림 센터가 넘긴 오류 객체를 읽기만 한다.
            if unsafe { error.as_ref() }.is_some() {
                // 권한 응답보다 먼저 보낸 첫 알림이 거절된 경우 등. 놓치지 않게 다른 방법으로 띄운다.
                REFUSED.store(true, Ordering::Relaxed);
                super::fallback(&fallback_title, &fallback_body);
            }
        });
        center.addNotificationRequest_withCompletionHandler(&request, Some(&done));
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn reads_tab_from_id() {
            assert_eq!(super::parse_tab("cozzle-tab-12-3"), Some(12));
            assert_eq!(super::parse_tab("cozzle-4"), None);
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
        if !cfg!(target_os = "windows") {
            let dash = args.iter().position(|a| a == "--").unwrap();
            assert_eq!(args[dash + 1..], [title.to_owned(), "-e body".to_owned()]);
        }
    }
}
