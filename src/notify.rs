//! 운영체제 알림 센터에 알림을 띄운다.
//!
//! macOS는 .app 번들로 돌 때만 cozzle 이름과 아이콘으로 알림을 띄울 수 있다.
//! - 서명한 번들은 UNUserNotificationCenter를 먼저 쓴다. ad-hoc 서명도 서명 식별자(`codesign -dv`의 Identifier)가
//!   번들 id와 같으면 앱으로 받아 준다. 그래서 scripts/bundle-dev.sh와 릴리스가 식별자를 번들 id로 못 박는다.
//! - 그래도 "Notifications are not allowed"로 거절하면(식별자가 `이름-해시`인 옛 번들 등) 그때만 옛
//!   NSUserNotificationCenter로 띄운다.
//! - 실행 파일만 띄운 개발 실행: 다른 앱 이름(osascript는 스크립트 편집기)으로 뜨므로 운영체제 알림은
//!   띄우지 않고 앱 안 알림 목록에만 남긴다.
//!
//! Windows: a toast can call back only into an app registered with a COM activator, which a portable
//! app cannot register. A toast can also open a link, though (protocol activation), and any per-user
//! program can own a link scheme. So cozzle registers `cozzle:` under `HKCU\Software\Classes`, its
//! toasts open `cozzle:` links on a click or an Allow/Deny button, and Windows starts
//! `cozzle.exe --notification <link>`, which hands the link to the running app (`windows::forward`).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 알림을 누르면 갈 곳.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// 알림을 낸 탭 번호. 저장 세션에 남아 다시 켠 뒤에도 같은 탭을 가리킨다.
    Tab(usize),
    /// 파일. 그 파일을 연 탭으로, 없으면 그 파일이 든 워크스페이스의 파일 목록으로 간다.
    File(PathBuf),
    /// 워크스페이스 폴더.
    Workspace(PathBuf),
    /// 저장소 폴더. 그 저장소의 Git 그래프 탭으로, 없으면 소스 제어 패널로 간다.
    Git(PathBuf),
    /// 워크스페이스 폴더의 설정 화면.
    Settings(PathBuf),
    /// 그 워크스페이스 설정 화면의 브라우저 > 로그인 정보.
    Logins(PathBuf),
    /// 업데이트 카드.
    Update,
    /// Shows this file or folder in the file manager.
    Reveal(PathBuf),
    /// The files of the saved SSH login `user@host:port`, in a new tab that signs in.
    ServerFiles(String),
}

/// 누른 운영체제 알림. `alert`는 이번 실행에서 낸 알림일 때만 그 번호가 온다.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Click {
    pub alert: Option<u64>,
    pub target: Option<Target>,
    /// The request whose Deny button was pressed. Answered without bringing the app to the front.
    pub deny: Option<u64>,
}

static CLICKS: OnceLock<(smol::channel::Sender<Click>, smol::channel::Receiver<Click>)> =
    OnceLock::new();

fn clicks_channel() -> &'static (smol::channel::Sender<Click>, smol::channel::Receiver<Click>) {
    CLICKS.get_or_init(smol::channel::unbounded)
}

/// 누른 알림을 받는다. 번들로 돌 때 macOS에서만 온다. 받는 쪽이 갈 곳이 아직 있는지 확인한다.
pub fn clicks() -> smol::channel::Receiver<Click> {
    clicks_channel().1.clone()
}

/// Tests stand in for the notification center: a click as the system would deliver it.
#[cfg(test)]
pub(crate) fn simulate_click(click: Click) {
    clicks_channel().0.try_send(click).ok();
}

/// 이번 실행의 표. 알림 센터에 남은 지난 실행의 알림을 가려낸다(알림 번호는 실행마다 다시 매긴다).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn launch() -> &'static str {
    static LAUNCH: OnceLock<String> = OnceLock::new();
    LAUNCH.get_or_init(|| {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        format!("{}-{nanos}", std::process::id())
    })
}

/// 권한 알림 단추가 실어 온 요청 번호. 이번 실행의 것만 받는다(요청 번호는 실행마다 다시 매긴다).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn decode_ask(text: &str, launch: &str) -> Option<u64> {
    let (from, seq) = text.split_once('\n')?;
    (from == launch).then(|| seq.parse().ok()).flatten()
}

/// 알림에 실어 보낼 글: 실행 표, 알림 번호, 갈 곳의 종류와 값을 줄마다 쓴다. 경로는 마지막 줄이라 줄바꿈이 있어도 된다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn encode(launch: &str, alert: u64, target: Option<&Target>) -> String {
    let (kind, value) = match target {
        None => ("", String::new()),
        Some(Target::Tab(id)) => ("tab", id.to_string()),
        Some(Target::File(path)) => ("file", path.to_string_lossy().into_owned()),
        Some(Target::Workspace(path)) => ("workspace", path.to_string_lossy().into_owned()),
        Some(Target::Git(path)) => ("git", path.to_string_lossy().into_owned()),
        Some(Target::Settings(path)) => ("settings", path.to_string_lossy().into_owned()),
        Some(Target::Logins(path)) => ("logins", path.to_string_lossy().into_owned()),
        Some(Target::Update) => ("update", String::new()),
        Some(Target::Reveal(path)) => ("reveal", path.to_string_lossy().into_owned()),
        // This text comes back from outside the app, also from notifications of an earlier run, so it must not
        // sign in anywhere. A click in the window's own list does.
        Some(Target::ServerFiles(_)) => ("", String::new()),
    };
    format!("{launch}\n{alert}\n{kind}\n{value}")
}

/// 알림에서 꺼낸 글을 읽는다. 지난 실행의 알림이면 알림 번호만 버린다(탭 번호는 세션에 남아 그대로 뜻이 있다).
/// 다른 데서 온 글일 수 있어 모르는 모양이면 갈 곳 없이 둔다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn decode(text: &str, launch: &str) -> Click {
    let mut parts = text.splitn(4, '\n');
    let (Some(from), Some(alert), Some(kind), Some(value)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Click::default();
    };
    let same = from == launch;
    let path = || (!value.is_empty()).then(|| PathBuf::from(value));
    let target = match kind {
        "tab" => value.parse().ok().map(Target::Tab),
        "file" => path().map(Target::File),
        "workspace" => path().map(Target::Workspace),
        "git" => path().map(Target::Git),
        "settings" => path().map(Target::Settings),
        "logins" => path().map(Target::Logins),
        "update" => Some(Target::Update),
        "reveal" => path().map(Target::Reveal),
        _ => None,
    };
    Click {
        alert: same.then(|| alert.parse().ok()).flatten(),
        target,
        deny: None,
    }
}

/// The Notification Center group of a notification, for a `NOTIFICATION_GROUPINGS` value.
/// `workspace` is the root of the workspace the target is in now. The system stores this text, so it
/// holds a hash of the root, which also stays the same after a restart.
pub fn thread(grouping: &str, target: Option<&Target>, workspace: Option<&Path>) -> String {
    use sha2::Digest as _;
    match (grouping, target, workspace) {
        ("tab", Some(Target::Tab(id)), _) => format!("tab-{id}"),
        ("workspace", _, Some(root)) => {
            let digest = sha2::Sha256::digest(root.as_os_str().as_encoded_bytes());
            let hex: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
            format!("workspace-{hex}")
        }
        _ => "cozzle".to_owned(),
    }
}

/// 알림을 띄운다. `alert`·`target`은 눌렀을 때 읽음으로 칠할 알림과 갈 곳이다.
/// `ask`는 권한 요청 번호다. 있으면 허용·거부 단추를 단다(이번 실행에서만 답할 수 있다).
/// 실패해도 앱 안 알림 목록에는 남으므로 조용히 넘긴다.
/// `sound` plays the system notification sound and `thread` is the group (`thread`), both macOS only.
pub fn send(
    title: &str,
    body: &str,
    alert: u64,
    target: Option<&Target>,
    ask: Option<u64>,
    sound: bool,
    thread: &str,
) {
    #[cfg(target_os = "macos")]
    {
        if macos::bundled() {
            let ask = ask.map(|seq| format!("{}\n{seq}", launch()));
            macos::send(
                title,
                body,
                &encode(launch(), alert, target),
                thread,
                ask.as_deref(),
                sound,
            );
        } else {
            macos::warn_unbundled();
        }
    }
    #[cfg(target_os = "linux")]
    {
        // The sound switch is macOS only; elsewhere the system's own notification sound rules apply.
        // `notify-send` has no way to name a group.
        let _ = (sound, thread);
        linux::send(title, body, encode(launch(), alert, target), ask);
    }
    #[cfg(windows)]
    {
        // A toast group needs a visible title, which would show the project name.
        let _ = (sound, thread);
        windows::send(title, body, &encode(launch(), alert, target), ask);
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

/// Linux: `notify-send --wait` with actions. Clicking the notification goes where it points, like
/// on macOS, and a permission notification gets a Deny button. The chosen action comes
/// back on stdout. A notify-send too old for actions fails, and the plain notification is shown.
#[cfg(target_os = "linux")]
mod linux {
    pub fn send(title: &str, body: &str, click: String, ask: Option<u64>) {
        let (title, body) = (title.to_owned(), body.to_owned());
        std::thread::spawn(move || {
            let output = command(&title, &body, ask)
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output();
            match output {
                Ok(out) if out.status.success() => {
                    let chosen = String::from_utf8_lossy(&out.stdout);
                    if let Some(click) = super::action_click(&chosen, &click, ask) {
                        super::clicks_channel().0.try_send(click).ok();
                    }
                }
                _ => super::fallback(&title, &body),
            }
        });
    }

    pub fn command(title: &str, body: &str, ask: Option<u64>) -> std::process::Command {
        let mut command = crate::background::command("notify-send");
        command.args(["--app-name=cozzle", "--wait", "--action=default=cozzle"]);
        if ask.is_some() {
            command.arg(format!("--action=deny={}", crate::i18n::tr("app.ask.deny")));
        }
        command.args(["--", title, body]);
        command
    }
}

/// What the user chose on a notification with actions (`notify-send --wait` prints the action key;
/// a Windows toast link names it). Dismissed or timed out prints nothing: no click.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
fn action_click(chosen: &str, click: &str, ask: Option<u64>) -> Option<Click> {
    let mut out = decode(click, launch());
    match chosen.trim() {
        "default" => {}
        "deny" if ask.is_some() => out.deny = ask,
        _ => return None,
    }
    Some(out)
}

const LINK_SCHEME: &str = "cozzle:";

/// The link a Windows toast opens for `chosen` (`default` or `deny`): this run's secret, the
/// permission request number and the click (`encode`) in hex, so Windows passes it on unchanged.
#[cfg_attr(not(windows), allow(dead_code))]
fn link(chosen: &str, secret: &str, ask: Option<u64>, click: &str) -> String {
    let ask = ask.map(|seq| seq.to_string()).unwrap_or_default();
    let hex: String = click.bytes().map(|b| format!("{b:02x}")).collect();
    format!("{LINK_SCHEME}{chosen}/{secret}/{ask}/{hex}")
}

/// The click a toast link carries, if it has this run's secret. Any web page or program can open a
/// `cozzle:` link, but only cozzle's own toasts know the secret.
#[cfg_attr(not(windows), allow(dead_code))]
fn click_from_link(link: &str, secret: &str) -> Option<Click> {
    let mut parts = link.strip_prefix(LINK_SCHEME)?.splitn(4, '/');
    let (chosen, sent, ask, hex) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    if secret.is_empty() || !crate::pty_proto::same_token(sent, secret) {
        return None;
    }
    let ask = match ask {
        "" => None,
        seq => Some(seq.parse().ok()?),
    };
    action_click(chosen, &unhex(hex.trim_end_matches('/'))?, ask)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn unhex(hex: &str) -> Option<String> {
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect::<Option<Vec<u8>>>()?;
    String::from_utf8(bytes).ok()
}

/// A Windows toast: title and body, the link a click opens, and the link of the Deny button.
#[cfg_attr(not(windows), allow(dead_code))]
fn toast_xml(title: &str, body: &str, open: Option<&str>, deny: Option<&str>) -> String {
    let launch = open
        .map(|link| format!(r#" activationType="protocol" launch="{}""#, xml_text(link)))
        .unwrap_or_default();
    let actions = deny
        .map(|link| {
            format!(
                r#"<actions><action activationType="protocol" content="{}" arguments="{}"/></actions>"#,
                xml_text(crate::i18n::tr("app.ask.deny")),
                xml_text(link)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<toast{launch}><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual>{actions}</toast>"#,
        xml_text(title),
        xml_text(body)
    )
}

/// Text for an XML element or attribute. Control characters other than tab and newline are not
/// allowed in XML and would make Windows refuse the whole toast, so they are left out.
#[cfg_attr(not(windows), allow(dead_code))]
fn xml_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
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
        let mut command = crate::background::command("notify-send");
        command.args(["--app-name=cozzle", "--", title, body]);
        Some(command)
    } else if cfg!(windows) {
        Some(toast_command(&toast_xml(title, body, None, None)))
    } else {
        None
    }
}

/// Shows a toast. The XML goes in an environment variable, so no text becomes part of the script.
#[cfg_attr(not(windows), allow(dead_code))]
fn toast_command(xml: &str) -> std::process::Command {
    let script = concat!(
        "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null;",
        "[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] > $null;",
        "$x = [Windows.Data.Xml.Dom.XmlDocument]::new();",
        "$x.LoadXml($env:COZZLE_TOAST_XML);",
        "$id = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe';",
        "[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($id).Show([Windows.UI.Notifications.ToastNotification]::new($x))",
    );
    let mut command = crate::background::command("powershell");
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("COZZLE_TOAST_XML", xml);
    command
}

/// Windows toast links (see the module comment).
#[cfg(windows)]
pub mod windows {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Whether `cozzle:` links reach this cozzle. Without it a toast that opens one would only show
    /// Windows' "no app for this link" dialog, so toasts then carry no links.
    static REGISTERED: AtomicBool = AtomicBool::new(false);
    const SCHEME_KEY: &str = r"Software\Classes\cozzle";
    const COMMAND_KEY: &str = r"Software\Classes\cozzle\shell\open\command";
    /// The argument Windows starts `cozzle.exe` with for a toast link.
    pub const ARG: &str = "--notification";

    /// This run's link secret.
    fn secret() -> &'static str {
        static SECRET: OnceLock<String> = OnceLock::new();
        SECRET.get_or_init(|| {
            let mut bytes = [0u8; 16];
            // Without a secret no link is accepted (`click_from_link`), so toasts just lose their links.
            if getrandom::fill(&mut bytes).is_err() {
                return String::new();
            }
            bytes.iter().map(|b| format!("{b:02x}")).collect()
        })
    }

    pub fn send(title: &str, body: &str, click: &str, ask: Option<u64>) {
        let secret = secret();
        let xml = if REGISTERED.load(Ordering::Relaxed) && !secret.is_empty() {
            let link = |chosen| super::link(chosen, secret, ask, click);
            let deny = ask.map(|_| link("deny"));
            super::toast_xml(title, body, Some(&link("default")), deny.as_deref())
        } else {
            super::toast_xml(title, body, None, None)
        };
        // 알림 프로그램이 늦게 끝나도 화면이 멈추지 않게 따로 돌린다.
        std::thread::spawn(move || {
            let _ = super::toast_command(&xml).status();
        });
    }

    /// A link the running app received from `forward`. One without this run's secret (a toast from an
    /// earlier run, or a link from elsewhere) only brings cozzle forward.
    pub fn receive(link: &str) {
        let click = super::click_from_link(link, secret()).unwrap_or_default();
        super::clicks_channel().0.try_send(click).ok();
    }

    /// Makes `cozzle:` links start this `cozzle.exe`, for the current user only (no administrator).
    /// Each start writes it again, so a moved or updated cozzle stays the one that opens them.
    pub fn register() {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let command = format!("\"{}\" {ARG} \"%1\"", exe.display());
        let done = set_value(SCHEME_KEY, None, "URL:cozzle")
            && set_value(SCHEME_KEY, Some("URL Protocol"), "")
            && set_value(COMMAND_KEY, None, &command);
        REGISTERED.store(done, Ordering::Relaxed);
    }

    /// Writes a text value for the current user.
    pub fn set_value(key: &str, name: Option<&str>, value: &str) -> bool {
        use windows_sys::Win32::Foundation::ERROR_SUCCESS;
        use windows_sys::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, REG_SZ, RegCloseKey, RegCreateKeyW, RegSetValueExW,
        };
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (key, name, data) = (wide(key), name.map(wide), wide(value));
        let Ok(size) = u32::try_from(data.len() * 2) else {
            return false;
        };
        let mut handle: HKEY = std::ptr::null_mut();
        // SAFETY: every string is NUL-terminated UTF-16 that outlives the calls; the key handle is
        // checked and closed here.
        unsafe {
            if RegCreateKeyW(HKEY_CURRENT_USER, key.as_ptr(), &raw mut handle) != ERROR_SUCCESS {
                return false;
            }
            let name = name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr());
            let set = RegSetValueExW(handle, name, 0, REG_SZ, data.as_ptr().cast(), size);
            RegCloseKey(handle);
            set == ERROR_SUCCESS
        }
    }

    /// Deletes a value of the current user.
    pub fn delete_value(key: &str, name: &str) {
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyValueW};
        let [key, name] = [key, name].map(|s| s.encode_utf16().chain([0]).collect::<Vec<u16>>());
        // SAFETY: both strings are NUL-terminated UTF-16 that outlive the call.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
    }

    /// `cozzle.exe --notification <link>`, started by Windows for a toast click: hands the link to the
    /// running app (its address and token are in its `app-<pid>.json`, as for the `cozzle` command) and says
    /// whether an app answered. If none did, this process starts cozzle as usual.
    pub fn forward(link: &str) -> bool {
        use std::io::{BufRead, Write};
        // Windows lets the process a toast click started bring a window forward; pass that on to
        // the app, which shows the place the toast points to.
        // SAFETY: a plain call with a constant.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                windows_sys::Win32::UI::WindowsAndMessaging::ASFW_ANY,
            )
        };
        let Some(app) = crate::pty_proto::read_endpoint() else {
            return false;
        };
        let Ok(mut stream) = std::net::TcpStream::connect(&app.addr) else {
            return false;
        };
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
        // The token goes first: the app checks it before reading the rest (`ipc::read_request`).
        let line = format!(
            "{{\"token\":{},\"args\":{}}}\n",
            serde_json::Value::from(app.token),
            serde_json::json!([super::FORWARD_COMMAND, link])
        );
        if stream.write_all(line.as_bytes()).is_err() {
            return false;
        }
        let mut answer = String::new();
        let _ = std::io::BufReader::new(stream).read_line(&mut answer);
        serde_json::from_str::<serde_json::Value>(&answer).is_ok()
    }
}

/// The app command `windows::forward` sends. Hidden: not in the guide.
#[cfg_attr(not(windows), allow(dead_code))]
pub const FORWARD_COMMAND: &str = "notification";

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
    use objc2_foundation::{NSArray, NSSet};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent,
        UNNotification, UNNotificationAction, UNNotificationActionOptions,
        UNNotificationCategory, UNNotificationCategoryOptions,
        UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
        UNNotificationSettings, UNNotificationSound, UNUserNotificationCenter,
        UNUserNotificationCenterDelegate,
    };

    /// 알림 userInfo에 갈 곳(`super::encode`)을 넣는 키.
    const CLICK_KEY: &str = "cozzle.click";
    /// 권한 알림의 요청 번호(`super::decode_ask`)를 넣는 키.
    const ASK_KEY: &str = "cozzle.ask";
    /// 거부 단추를 단 알림 종류와 단추 이름.
    const PERMISSION: &str = "permission";
    const DENY: &str = "cozzle.deny";

    /// 권한 알림 종류. 단추는 앱을 앞으로 가져오지 않는다(Foreground 없음). 거부는 위험 표시.
    fn categories() -> objc2::rc::Retained<NSSet<UNNotificationCategory>> {
        let action = |id: &str, title: &str, options| {
            UNNotificationAction::actionWithIdentifier_title_options(
                &NSString::from_str(id),
                &NSString::from_str(title),
                options,
            )
        };
        let deny = action(DENY, crate::i18n::tr("app.ask.deny"), UNNotificationActionOptions::Destructive);
        let category = UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
            &NSString::from_str(PERMISSION),
            &NSArray::from_retained_slice(&[deny]),
            &NSArray::new(),
            UNNotificationCategoryOptions::empty(),
        );
        NSSet::from_retained_slice(&[category])
    }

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

    /// 갈 곳(과 권한 요청 번호)을 담은 userInfo.
    fn user_info(click: &str, ask: Option<&str>) -> Retained<NSDictionary<NSString, AnyObject>> {
        let (click_key, ask_key) = (NSString::from_str(CLICK_KEY), NSString::from_str(ASK_KEY));
        let click = NSString::from_str(click);
        let ask = ask.map(NSString::from_str);
        let mut keys = vec![&*click_key];
        let mut values = vec![&*click];
        if let Some(ask) = &ask {
            keys.push(&*ask_key);
            values.push(&**ask);
        }
        let info = NSDictionary::<NSString, NSString>::from_slices(&keys, &values);
        // SAFETY: NSString은 AnyObject다. 값 타입만 넓힌다.
        unsafe { Retained::cast_unchecked(info) }
    }

    /// userInfo에서 갈 곳을 읽는다. 이전 버전이 낸 알림처럼 키가 없으면 갈 곳 없이 앞으로만 올린다.
    fn click_of(info: &NSDictionary<NSString, AnyObject>) -> super::Click {
        info.objectForKey(&NSString::from_str(CLICK_KEY))
            .and_then(|value| value.downcast::<NSString>().ok())
            .map_or_else(super::Click::default, |value| {
                super::decode(&value.to_string(), super::launch())
            })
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

            /// 누르면 그 알림이 가리키는 곳으로 간다.
            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(
                &self,
                _center: &UNUserNotificationCenter,
                response: &UNNotificationResponse,
                handler: &block2::DynBlock<dyn Fn()>,
            ) {
                let info = response.notification().request().content().userInfo();
                // SAFETY: cozzle이 넣은 userInfo는 NSString 키다. 다른 키는 click_of가 못 찾을 뿐이다.
                let info: Retained<NSDictionary<NSString, AnyObject>> =
                    unsafe { Retained::cast_unchecked(info) };
                let mut click = click_of(&info);
                let action = response.actionIdentifier().to_string();
                if action == DENY {
                    click.deny = info
                        .objectForKey(&NSString::from_str(ASK_KEY))
                        .and_then(|v| v.downcast::<NSString>().ok())
                        .and_then(|v| super::decode_ask(&v.to_string(), super::launch()));
                }
                super::clicks_channel().0.try_send(click).ok();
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

            /// 누르면 그 알림이 가리키는 곳으로 간다.
            #[unsafe(method(userNotificationCenter:didActivateNotification:))]
            fn did_activate(
                &self,
                _center: &NSUserNotificationCenter,
                notification: &NSUserNotification,
            ) {
                let click = notification
                    .userInfo()
                    .map_or_else(super::Click::default, |info| click_of(&info));
                super::clicks_channel().0.try_send(click).ok();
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
            center.setNotificationCategories(&categories());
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

    pub fn send(
        title: &str,
        body: &str,
        click: &str,
        thread: &str,
        ask: Option<&str>,
        sound: bool,
    ) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        if LEGACY.load(Ordering::Relaxed) {
            send_legacy(title, body, click, sound);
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
        content.setThreadIdentifier(&NSString::from_str(thread));
        if ask.is_some() {
            content.setCategoryIdentifier(&NSString::from_str(PERMISSION));
        }
        if sound && !quiet() {
            content.setSound(Some(&UNNotificationSound::defaultSound()));
        }
        // SAFETY: 키·값 모두 NSString이라 plist로 옮길 수 있다.
        unsafe { content.setUserInfo(&Retained::cast_unchecked(user_info(click, ask))) };
        let id = format!("cozzle-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&id),
            &content,
            None,
        );
        let (title, body, click) = (title.to_owned(), body.to_owned(), click.to_owned());
        let done = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: 알림 센터가 넘긴 오류 객체를 읽기만 한다.
            if unsafe { error.as_ref() }.is_some() && !REFUSED.load(Ordering::Relaxed) {
                // 권한 응답보다 먼저 보낸 첫 알림이 서명 때문에 거절된 경우. 옛 알림 센터로 띄운다.
                LEGACY.store(true, Ordering::Relaxed);
                send_legacy(&title, &body, &click, sound);
            }
        });
        center.addNotificationRequest_withCompletionHandler(&request, Some(&done));
    }

    /// 옛 NSUserNotificationCenter로 띄운다. 처음이면 macOS가 cozzle 이름으로 허용을 묻는다.
    fn send_legacy(title: &str, body: &str, click: &str, sound: bool) {
        let notification = NSUserNotification::new();
        notification.setTitle(Some(&NSString::from_str(title)));
        notification.setInformativeText(Some(&NSString::from_str(body)));
        if sound && !quiet() {
            // SAFETY: Foundation이 내보내는 상수다.
            notification.setSoundName(Some(unsafe { NSUserNotificationDefaultSoundName }));
        }
        // SAFETY: 키·값 모두 NSString이라 plist로 옮길 수 있다.
        unsafe { notification.setUserInfo(Some(&user_info(click, None))) };
        legacy_center().deliverNotification(&notification);
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn click_round_trips_through_user_info() {
            let click = super::super::encode(
                super::super::launch(),
                7,
                Some(&super::super::Target::Tab(12)),
            );
            let read = super::click_of(&super::user_info(&click, Some("x\n1")));
            assert_eq!(read.alert, Some(7));
            assert_eq!(read.target, Some(super::super::Target::Tab(12)));
        }

        #[test]
        fn ignores_foreign_user_info() {
            use objc2_foundation::{NSDictionary, NSString};
            // 이전 버전이 탭 번호만 넣던 키는 읽지 않는다.
            let info = NSDictionary::<NSString, NSString>::from_slices(
                &[&*NSString::from_str("cozzle.tab")],
                &[&*NSString::from_str("12")],
            );
            // SAFETY: NSString은 AnyObject다.
            let info = unsafe { objc2::rc::Retained::cast_unchecked(info) };
            assert_eq!(super::click_of(&info), super::super::Click::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Click, Target, action_click, decode, encode, launch};
    #[cfg(target_os = "macos")]
    use super::{Status, clicks, prepare, request};
    use std::path::PathBuf;

    #[test]
    fn targets_round_trip_in_the_same_launch() {
        for target in [
            None,
            Some(Target::Tab(3)),
            Some(Target::File(PathBuf::from("/a b/줄\n바꿈.rs"))),
            Some(Target::Workspace(PathBuf::from("/ws"))),
            Some(Target::Git(PathBuf::from("/ws/repo"))),
            Some(Target::Settings(PathBuf::from("/ws"))),
            Some(Target::Logins(PathBuf::from("/ws"))),
            Some(Target::Update),
        ] {
            let click = decode(&encode("L", 9, target.as_ref()), "L");
            assert_eq!(
                click,
                Click {
                    alert: Some(9),
                    target,
                    deny: None,
                }
            );
        }
    }

    #[test]
    fn stale_launch_keeps_targets_but_not_alert_ids() {
        // 다시 켠 뒤에는 같은 알림 번호가 다른 알림일 수 있어 버린다. 탭 번호는 세션에 남아 그대로 쓴다.
        assert_eq!(
            decode(&encode("old", 9, Some(&Target::Tab(3))), "new"),
            Click {
                alert: None,
                target: Some(Target::Tab(3)),
                deny: None,
            }
        );
        let file = Target::File(PathBuf::from("/ws/a.rs"));
        assert_eq!(
            decode(&encode("old", 9, Some(&file)), "new"),
            Click {
                alert: None,
                target: Some(file),
                deny: None,
            }
        );
    }

    #[test]
    fn ask_numbers_only_from_this_launch() {
        assert_eq!(super::decode_ask("L\n7", "L"), Some(7));
        assert_eq!(super::decode_ask("old\n7", "L"), None);
        assert_eq!(super::decode_ask("L\nx", "L"), None);
        assert_eq!(super::decode_ask("7", "L"), None);
    }

    #[test]
    fn reveal_target_round_trips() {
        let target = Target::Reveal(PathBuf::from("/ws/out dir"));
        assert_eq!(decode(&encode("L", 1, Some(&target)), "L").target, Some(target));
        // A path target without a path goes nowhere.
        assert_eq!(decode("L\n1\nreveal\n", "L").target, None);
    }

    /// The click comes from outside the app and would sign in.
    #[test]
    fn a_system_notification_never_opens_server_files() {
        let target = Target::ServerFiles("me@box.test:22".into());
        let click = decode(&encode("L", 1, Some(&target)), "L");
        assert_eq!((click.alert, click.target), (Some(1), None));
    }

    #[test]
    fn groups_follow_the_setting() {
        let ws = PathBuf::from("/Users/me/secret-project");
        let targets = [
            Target::Tab(4),
            Target::File(ws.join("a.rs")),
            Target::Workspace(ws.clone()),
            Target::Git(ws.clone()),
            Target::Settings(ws.clone()),
            Target::Logins(ws.clone()),
        ];
        for target in &targets {
            let key = |grouping| super::thread(grouping, Some(target), Some(&ws));
            // A fixed value: the key must be the same in every run, and holds no path or name.
            assert_eq!(key("workspace"), "workspace-e469745da9d43d26");
            assert_eq!(key("tab"), if *target == Target::Tab(4) { "tab-4" } else { "cozzle" });
            assert_eq!(key("app"), "cozzle");
        }
        let other = super::thread("workspace", Some(&Target::Tab(4)), Some(&PathBuf::from("/other")));
        assert_ne!(other, "workspace-e469745da9d43d26");
        // Without a workspace (an update, a closed tab, a test notification): the general group.
        for target in [None, Some(&Target::Update), Some(&Target::Tab(4))] {
            assert_eq!(super::thread("workspace", target, None), "cozzle");
        }
    }

    #[test]
    fn launch_mark_is_stable_within_a_run() {
        let mark = launch();
        assert_eq!(mark, launch());
        assert!(mark.starts_with(&format!("{}-", std::process::id())), "{mark}");
    }

    /// A test binary is not an app bundle, so macOS reports in-app only and other systems use
    /// their notification command.
    #[test]
    fn plain_executable_has_no_system_notifications() {
        let want = if cfg!(target_os = "macos") {
            super::Status::Unbundled
        } else {
            super::Status::Fallback
        };
        assert_eq!(super::status(), want);
    }

    /// A plain test executable on macOS must not touch the notification center (it would abort
    /// the process) and leaves only the in-app list: nothing is sent and no click arrives.
    #[cfg(target_os = "macos")]
    #[test]
    fn unbundled_process_sends_nothing() {
        prepare();
        request();
        super::send("t", "b", 1, Some(&Target::Update), Some(2), false, "cozzle");
        super::send("t", "b", 2, None, None, true, "cozzle");
        assert_eq!(super::status(), Status::Unbundled);
        assert!(clicks().try_recv().is_err());
    }

    #[test]
    fn foreign_text_goes_nowhere() {
        for text in [
            "",
            "12",
            "L\nx\ntab\n../1",
            "L\n1\nfile\n",
            "L\n1\nnope\n/x",
        ] {
            assert_eq!(decode(text, "L").target, None, "{text:?}");
        }
    }

    #[test]
    fn notification_actions_become_clicks() {
        let click = encode(launch(), 7, Some(&Target::Tab(3)));
        let open = action_click("default\n", &click, None).unwrap();
        assert_eq!((open.alert, open.target, open.deny), (Some(7), Some(Target::Tab(3)), None));
        assert_eq!(action_click("deny\n", &click, Some(9)).unwrap().deny, Some(9));
        // No notification approves anything, not even one an older version left behind.
        assert_eq!(action_click("allow", &click, Some(9)), None);
        // Dismissed, timed out, or an answer without a pending request: nothing happens.
        assert_eq!(action_click("", &click, Some(9)), None);
        assert_eq!(action_click("deny", &click, None), None);
    }

    #[test]
    fn toast_links_need_this_runs_secret() {
        let click = encode(launch(), 7, Some(&Target::File(PathBuf::from("C:\\a b\\x.rs"))));
        let open = super::link("default", "s3cret", None, &click);
        assert!(open.starts_with("cozzle:default/s3cret//"));
        assert!(open.bytes().all(|b| b.is_ascii_alphanumeric() || b":/".contains(&b)));
        let got = super::click_from_link(&open, "s3cret").unwrap();
        assert_eq!((got.alert, got.target), (Some(7), Some(Target::File(PathBuf::from("C:\\a b\\x.rs")))));
        let deny = super::link("deny", "s3cret", Some(4), &click);
        assert_eq!(super::click_from_link(&deny, "s3cret").unwrap().deny, Some(4));
        // A link without the secret, or with another, does nothing; nor does a run without a secret.
        assert_eq!(super::click_from_link(&deny, "other"), None);
        assert_eq!(super::click_from_link(&deny.replace("s3cret", ""), ""), None);
        assert_eq!(super::click_from_link("cozzle:deny/s3cret/4/zz", "s3cret"), None);
        assert_eq!(super::click_from_link("https://x/deny/s3cret/4/", "s3cret"), None);
    }

    #[test]
    fn toast_text_cannot_change_the_toast() {
        let xml = super::toast_xml("<a href=\"x\">&", "'\u{1b}[31mred", Some("cozzle:o&k"), Some("cozzle:d"));
        assert!(xml.contains("<text>&lt;a href=&quot;x&quot;&gt;&amp;</text><text>&apos;[31mred</text>"), "{xml}");
        assert!(xml.contains(r#"launch="cozzle:o&amp;k""#));
        assert_eq!(xml.matches("<action ").count(), 1);
        let plain = super::toast_xml("t", "b", None, None);
        assert!(!plain.contains("launch") && !plain.contains("<actions>"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_actions_keep_text_as_arguments() {
        let title = "--action=x=y";
        let command = super::linux::command(title, "body", Some(1));
        let args: Vec<String> = command.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        let dash = args.iter().position(|a| a == "--").unwrap();
        assert_eq!(args[dash + 1..], [title.to_owned(), "body".to_owned()]);
        assert!(args.iter().any(|a| a.starts_with("--action=deny=")));
        assert!(!args.iter().any(|a| a.starts_with("--action=allow=")));
    }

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
