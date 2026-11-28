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
    use std::sync::Once;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{ClassType, class, define_class, msg_send};
    use objc2_foundation::{NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
        UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
        UNNotificationSound, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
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
            let done = RcBlock::new(|_granted: Bool, _error: *mut NSError| {});
            center.requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
                &done,
            );
        });
        center
    }

    pub fn send(title: &str, body: &str, tab: Option<usize>) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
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
        center.addNotificationRequest_withCompletionHandler(&request, None);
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
